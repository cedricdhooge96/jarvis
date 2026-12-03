//! The user's decisions that the Review step's reviewers read (issue #80), and how a reviewer's
//! finding about one is judged.
//!
//! A point that the user decided stays decided for the Item, after any commit, until a change
//! alters a fact that the decision rests on. The reviewers read each decision as data, with a
//! key ([`reviewer_data`]):
//!
//! - `D<k>`, the [`Decision`]s of [`of_item`], in this order: the answers to the rating's
//!   Questions, the plan approval and each "You decide" point of the approved Work plan (as
//!   defaults when the plan reviewer approved it, D8), the user's own answers to the
//!   findings that the Worker disputed (`dispute::ReviewerNote`), the user's taken "Message the
//!   agent" docs of the Item (issue #140, in the inbox's order), and the section "Where this
//!   differs from the approved plan" of the agent's kept PR text (`Worker.pr_text`,
//!   `publish::differs_from_plan`, issue #140), the record of the scope changes the user
//!   approved, its lines indented under its key;
//! - `W<k>`, each finding that the user dropped (`dispute::Waiver`), in the Item's order, with a
//!   note when the code at its place changed since the ruling. A Skip this step on the Review's
//!   failure card (issue #140) is such a ruling too: each blocking finding of the failed run
//!   becomes a waiver marked `skipped` (`rules::if_fails::rule_on_failed_review`), worded "the
//!   user skipped the Review step with this finding open and went on".
//!
//! The frame (`engine/prompts/review.frame.md`) tells a reviewer that a decided point is no
//! finding. A finding that names a key ([`tag_of`]) is judged by [`judge`]:
//!
//! - its text ends with `Decided <key>.`: it does not block and is not in the PR's notes (a
//!   history line names it);
//! - its text holds `Reopens <key>: <the fact that changed>`: it counts as any finding, and a
//!   `W<k>` key ends that ruling (the waiver goes; the rules write a line).
//!
//! Either way the tag leaves the finding's text, so no stored finding (the record, a fix round's
//! text, a dispute card, a later waiver) carries a key that a later run would read again.
//!
//! A finding with no key, or with a key that names nothing, counts as any finding; the place of
//! a waiver whose code did not change still waives it (`dispute::split`).
//!
//! Pure: `stdio::actor` builds the review order with [`of_item`], `work::review` fills the
//! prompt with [`reviewer_data`], and `rules` judges the findings with [`judge`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::HudState;
use super::dispute::{ReviewerNote, Waiver};
use super::fix_round;
use super::ids::{InboxId, ItemId};
use super::inbox::InboxDoc;
use super::planner::{PlanApprover, WorkPlan};
use super::publish;
use super::question::Question;
use super::repo_asks::taken_answer_doc;
use super::review::{Finding, MAX_FINDING_CHARS};

/// The word of a finding that names a decision and does not block: `Decided <key>.`.
pub const DECIDED: &str = "Decided ";

/// The word of a finding that names a decision whose facts the change altered:
/// `Reopens <key>: <the fact that changed>`.
pub const REOPENS: &str = "Reopens ";

/// Where a decision comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The user's answer to a rating Question.
    Rating,
    /// The user's Approve of the Work plan above it.
    PlanApproval,
    /// The user's pick on a "You decide" point of the Plan card.
    PlanPoint,
    /// A "You decide" point's default: the plan reviewer approved the plan, no card was asked.
    PlanDefault,
    /// The user's own answer to a finding that the Worker disputed.
    Answer,
    /// The user's "Message the agent" words to the Item's agent (issue #140).
    Message,
    /// The section of the agent's PR text that records where the change differs from the
    /// approved plan (issue #140, `publish::differs_from_plan`): the scope changes the user
    /// approved.
    PlanDifferences,
}

/// One decision on the Item: a question and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// Where it comes from.
    pub source: Source,
    /// The question (a disputed finding's summary, for [`Source::Answer`]; empty for
    /// [`Source::PlanApproval`], [`Source::Message`] and [`Source::PlanDifferences`]).
    pub question: String,
    /// The answer (the user's words, for [`Source::Message`]; the section's lines, one per
    /// line, for [`Source::PlanDifferences`]).
    pub answer: String,
}

/// The decisions on Item `id`, in [`reviewer_data`]'s key order (see the module's doc); empty
/// when the state holds no such Item.
#[must_use]
pub fn of_item(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<Decision> {
    let Some(item) = state.items.get(id) else {
        return Vec::new();
    };
    let mut decisions = rating_answers(state, inbox, id);
    if let Some(plan) = item.plan.as_ref().filter(|plan| plan.is_approved()) {
        decisions.extend(plan_decisions(plan));
    }
    decisions.extend(item.disputes.answers.iter().map(answer_decision));
    decisions.extend(messages(inbox, id));
    decisions.extend(
        item.worker
            .as_ref()
            .and_then(|worker| worker.pr_text.as_deref())
            .and_then(publish::differs_from_plan)
            .map(|lines| Decision {
                source: Source::PlanDifferences,
                question: String::new(),
                answer: lines.join("\n"),
            }),
    );
    decisions
}

/// The user's taken "Message the agent" docs to Item `id`, in the inbox's order (issue #140).
fn messages<'a>(
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    id: &'a ItemId,
) -> impl Iterator<Item = Decision> + 'a {
    inbox.values().filter_map(move |doc| match doc {
        InboxDoc::Message {
            item,
            text,
            done_at: Some(_),
            ..
        } if item == id && !text.trim().is_empty() => Some(Decision {
            source: Source::Message,
            question: String::new(),
            answer: text.trim().to_owned(),
        }),
        _ => None,
    })
}

/// The taken answers to Item `id`'s rating Questions, in the rating's order: a `choice` of the
/// Item whose text is one of its rating's Questions, answered with no clarify and no note.
fn rating_answers(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<Decision> {
    let Some(rating) = state.items.get(id).and_then(|item| item.rating.as_ref()) else {
        return Vec::new();
    };
    rating
        .questions
        .iter()
        .filter_map(|asked| {
            state.questions.iter().find_map(|(question_id, question)| {
                if !matches!(question, Question::Choice { .. })
                    || question.item() != Some(id)
                    || question.text() != asked.question
                {
                    return None;
                }
                let (_, doc) = taken_answer_doc(question_id, question, inbox)?;
                let InboxDoc::Answer { answer, .. } = doc else {
                    return None;
                };
                Some(Decision {
                    source: Source::Rating,
                    question: asked.question.clone(),
                    answer: answer.trim().to_owned(),
                })
            })
        })
        .collect()
}

/// The approved `plan`'s decisions: the user's Approve, then each point's pick; with the plan
/// reviewer's approval, each point's default and no Approve of the user.
fn plan_decisions(plan: &WorkPlan) -> Vec<Decision> {
    let by_user = plan.approved == Some(PlanApprover::User);
    let approval = by_user.then(|| Decision {
        source: Source::PlanApproval,
        question: String::new(),
        answer: String::new(),
    });
    let point = if by_user {
        Source::PlanPoint
    } else {
        Source::PlanDefault
    };
    approval
        .into_iter()
        .chain(plan.decisions.iter().map(|decision| Decision {
            source: point.clone(),
            question: decision.question.clone(),
            answer: decision.answer.clone(),
        }))
        .collect()
}

/// The user's own answer `note` to a disputed finding, as a decision.
fn answer_decision(note: &ReviewerNote) -> Decision {
    Decision {
        source: Source::Answer,
        question: format!(
            "{} (the agent's reason: {})",
            note.finding.summary(),
            one_line(&note.reason)
        ),
        answer: note.answer.clone(),
    }
}

/// How much of the PR text's section [`Source::PlanDifferences`] the reviewers read.
const MAX_SECTION_CHARS: usize = 4_000;

/// `text` on one line, cut to [`MAX_FINDING_CHARS`].
fn one_line(text: &str) -> String {
    fix_round::cut(&text.replace('\n', " "), MAX_FINDING_CHARS)
}

/// What the reviewers read of the user's `decisions` (keys `D<k>`) and of the findings the user
/// dropped, `waivers` (keys `W<k>`), above the diff; empty with neither.
#[must_use]
pub fn reviewer_data(decisions: &[Decision], waivers: &[Waiver]) -> String {
    if decisions.is_empty() && waivers.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "The user's decisions on this Item. Each one holds after any commit, until a change \
         alters a fact it rests on:\n",
    );
    for (k, decision) in decisions.iter().enumerate() {
        let question = one_line(&decision.question);
        let answer = one_line(&decision.answer);
        let line = match decision.source {
            Source::Rating => {
                format!("Asked before the work: {question} The user answered: {answer}")
            }
            Source::PlanApproval => "The user approved the plan above: each risk, limit and \
                                     choice it names is decided."
                .to_owned(),
            Source::PlanPoint => {
                format!("A point of the plan: {question} The user picked: {answer}")
            }
            Source::PlanDefault => format!(
                "A point of the plan: {question} Its default, which the plan reviewer approved \
                 (not the user): {answer}"
            ),
            Source::Answer => {
                format!("The agent disputed the finding: {question} The user answered: {answer}")
            }
            Source::Message => format!("The user wrote to the agent: {answer}"),
            Source::PlanDifferences => {
                let section: Vec<String> = fix_round::cut(&decision.answer, MAX_SECTION_CHARS)
                    .lines()
                    .map(|line| format!("  {line}"))
                    .collect();
                format!(
                    "The agent's PR text records where the change differs from the approved \
                     plan, as the user approved it (\"{}\"):\n{}",
                    publish::DIFFERS_FROM_PLAN,
                    section.join("\n")
                )
            }
        };
        let _ = writeln!(text, "- [D{}] {line}", k + 1);
    }
    for (k, waiver) in waivers.iter().enumerate() {
        let changed = if waiver.changed {
            " The code at its place changed since the ruling."
        } else {
            ""
        };
        let key = k + 1;
        let summary = waiver.finding.summary();
        let _ = if waiver.skipped {
            writeln!(
                text,
                "- [W{key}] The user skipped the Review step with this finding open and went \
                 on: {summary}.{changed}"
            )
        } else {
            writeln!(
                text,
                "- [W{key}] The user dropped the finding: {summary} (the agent's reason: {}).\
                 {changed}",
                one_line(&waiver.reason)
            )
        };
    }
    text
}

/// A decision's key: `D<k>` (the `k`-th of [`of_item`]) or `W<k>` (the `k`-th waiver), `k` from
/// 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// `D<k>`.
    Decision(usize),
    /// `W<k>`.
    Waiver(usize),
}

impl Key {
    /// The key a word reads as (`D2`, `W1`); none for another word or `k` 0.
    #[must_use]
    pub fn read(word: &str) -> Option<Self> {
        let (lead, k) = word.split_at_checked(1)?;
        let k: usize = k.parse().ok().filter(|k| *k > 0)?;
        match lead {
            "D" => Some(Self::Decision(k)),
            "W" => Some(Self::Waiver(k)),
            _ => None,
        }
    }

    /// Its word: `D<k>` or `W<k>`.
    #[must_use]
    pub fn word(self) -> String {
        match self {
            Self::Decision(k) => format!("D{k}"),
            Self::Waiver(k) => format!("W{k}"),
        }
    }

    /// Whether it names one of `decisions` decisions or of `waivers` waivers.
    fn names_one(self, decisions: usize, waivers: usize) -> bool {
        match self {
            Self::Decision(k) => k <= decisions,
            Self::Waiver(k) => k <= waivers,
        }
    }
}

/// What a finding's text says of a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tag {
    /// `Decided <key>.` at its end: the decision settles it.
    Decided(Key),
    /// `Reopens <key>: <fact>`: the change altered the fact.
    Reopens(Key, String),
}

/// The tag of a finding's `text`: `Reopens <key>: <fact>` anywhere in it, else `Decided <key>`
/// (a full stop after it allowed) at its end; none with neither.
#[must_use]
pub fn tag_of(text: &str) -> Option<Tag> {
    if let Some(at) = text.find(REOPENS) {
        let rest = &text[at + REOPENS.len()..];
        if let Some((word, fact)) = rest.split_once(':')
            && let Some(key) = Key::read(word.trim())
        {
            return Some(Tag::Reopens(key, fact.trim().to_owned()));
        }
    }
    let end = text.trim_end().trim_end_matches('.');
    let at = end.rfind(DECIDED)?;
    Key::read(end[at + DECIDED.len()..].trim()).map(Tag::Decided)
}

/// What [`judge`] made of a review run's findings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Judged {
    /// The findings that count: no key, a key that names nothing, or a reopen.
    pub findings: Vec<Finding>,
    /// The findings a decision settles, each with its key: they do not block.
    pub held: Vec<(Finding, Key)>,
    /// The waivers a finding reopened (0-based, each once, in order), with the fact that
    /// changed.
    pub reopened: Vec<(usize, String)>,
}

/// `findings` judged against the Item's `decisions` decisions and `waivers` waivers, the keys
/// the reviewers read (see the module's doc).
#[must_use]
pub fn judge(findings: Vec<Finding>, decisions: usize, waivers: usize) -> Judged {
    let mut judged = Judged::default();
    for finding in findings {
        match tag_of(&finding.text).filter(|tag| match tag {
            Tag::Decided(key) | Tag::Reopens(key, _) => key.names_one(decisions, waivers),
        }) {
            Some(Tag::Decided(key)) => judged.held.push((untagged(finding), key)),
            Some(Tag::Reopens(Key::Waiver(k), fact)) => {
                if !judged.reopened.iter().any(|(index, _)| *index == k - 1) {
                    judged.reopened.push((k - 1, fact));
                }
                judged.findings.push(untagged(finding));
            }
            Some(Tag::Reopens(Key::Decision(_), _)) => judged.findings.push(untagged(finding)),
            None => judged.findings.push(finding),
        }
    }
    judged
}

/// `finding` with its tag's words out of its text: `Reopens <key>:` (the fact stays), or the
/// `Decided <key>` at its end.
fn untagged(finding: Finding) -> Finding {
    let text = &finding.text;
    let cut = if let Some(at) = text.find(REOPENS)
        && let Some((word, _)) = text[at + REOPENS.len()..].split_once(':')
        && Key::read(word.trim()).is_some()
    {
        let after = at + REOPENS.len() + word.len() + 1;
        format!("{} {}", &text[..at], &text[after..])
    } else {
        let end = text.trim_end().trim_end_matches('.');
        end.rfind(DECIDED)
            .map_or_else(|| text.clone(), |at| end[..at].to_owned())
    };
    Finding {
        text: cut.trim().to_owned(),
        ..finding
    }
}

/// The history line of a finding that a decision settles: "review holds to your decision
/// <key>: <severity> <place> <text>".
#[must_use]
pub fn held_line(key: Key, finding: &Finding) -> String {
    format!(
        "review holds to your decision {}: {}",
        key.word(),
        finding.summary()
    )
}

/// The history line of a dropped finding that a reviewer reopened: "the reviewer reopens your
/// dropped finding at <place>: <fact>".
#[must_use]
pub fn reopened_line(waiver: &Waiver, fact: &str) -> String {
    format!(
        "the reviewer reopens your dropped finding at {}: {}",
        waiver.finding.place(),
        fix_round::cut(&fact.replace('\n', " "), MAX_FINDING_CHARS)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::review::Severity;

    fn finding(text: &str) -> Finding {
        Finding::new(Severity::Important, "deploy.ts", 40, text)
    }

    fn waiver(changed: bool) -> Waiver {
        Waiver {
            finding: Finding::new(Severity::Important, "CHANGELOG.md", 12, "the entry is late"),
            reason: "v1.4.0 is tagged".to_owned(),
            sha: "3f9a2c1".to_owned(),
            skipped: false,
            changed,
        }
    }

    #[test]
    fn the_reviewer_reads_each_decision_with_its_key() {
        let decisions = [
            Decision {
                source: Source::Rating,
                question: "Which column first?".to_owned(),
                answer: "Date".to_owned(),
            },
            Decision {
                source: Source::PlanApproval,
                question: String::new(),
                answer: String::new(),
            },
            Decision {
                source: Source::PlanPoint,
                question: "Who confirms the production value?".to_owned(),
                answer: "A person, before the merge".to_owned(),
            },
        ];

        let data = reviewer_data(&decisions, &[waiver(false), waiver(true)]);

        assert!(
            data.contains(
                "- [D1] Asked before the work: Which column first? The user answered: Date\n"
            ),
            "{data}"
        );
        assert!(
            data.contains("- [D2] The user approved the plan above"),
            "{data}"
        );
        assert!(
            data.contains(
                "- [D3] A point of the plan: Who confirms the production value? The user \
                 picked: A person, before the merge\n"
            ),
            "{data}"
        );
        assert!(
            data.contains(
                "- [W1] The user dropped the finding: Important CHANGELOG.md:12 the entry is \
                 late (the agent's reason: v1.4.0 is tagged).\n"
            ),
            "{data}"
        );
        assert!(
            data.contains("(the agent's reason: v1.4.0 is tagged). The code at its place changed since the ruling.\n"),
            "{data}"
        );
        assert_eq!(reviewer_data(&[], &[]), "");
    }

    #[test]
    fn a_finding_names_a_decision_by_its_tag() {
        assert_eq!(
            tag_of("A person must confirm it. Decided D3."),
            Some(Tag::Decided(Key::Decision(3)))
        );
        assert_eq!(
            tag_of("Same point. Decided W1"),
            Some(Tag::Decided(Key::Waiver(1)))
        );
        assert_eq!(
            tag_of("Reopens W1: the release moved to 1.5.0. The entry is late."),
            Some(Tag::Reopens(
                Key::Waiver(1),
                "the release moved to 1.5.0. The entry is late.".to_owned()
            ))
        );
        assert_eq!(tag_of("Decided D0."), None);
        assert_eq!(tag_of("It was Decided D2 in the plan, but it breaks"), None);
        assert_eq!(tag_of("no tag"), None);
    }

    #[test]
    fn a_decided_finding_does_not_count_and_a_reopen_ends_its_waiver() {
        let judged = judge(
            vec![
                finding("Confirm the value by hand. Decided D2."),
                finding("Reopens W1: the tag moved. The entry is late."),
                finding("Decided D9."),
                finding("A new bug."),
            ],
            2,
            1,
        );

        assert_eq!(
            judged.held,
            vec![(finding("Confirm the value by hand."), Key::Decision(2))]
        );
        assert_eq!(
            judged.reopened,
            vec![(0, "the tag moved. The entry is late.".to_owned())]
        );
        assert_eq!(
            judged.findings,
            vec![
                finding("the tag moved. The entry is late."),
                finding("Decided D9."),
                finding("A new bug."),
            ]
        );
    }
}
