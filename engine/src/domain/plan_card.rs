//! The Plan card (user-flow spec §5.5 PLAN, boards 5.2, 5.3, 5.9): what the `plan` Question
//! shows of an Item's Work plan, and what the user answers on it.
//!
//! The card's short fields, which the Item's flow's step 5 sets with their order and the word
//! limit (P4 Task 9, board 5.4: Feature's six, Outcome, Approach, Changes, Not doing, Done when,
//! You decide, at 120 words; Quick fix's Done when, Changes, Not doing at 57), a footer (the
//! size, the risk, the files, the word count and the plan reviewer's verdict) and the agent's
//! layer behind "+ Detail". The user answers Approve (with a pick per "You decide" point),
//! Change (with a text to the planner) or Stop: the `planAnswer` inbox doc.
//!
//! This module owns the card: the planner's plan text read into one in its flow's shape
//! ([`card_of`], [`PlanShape`], the cases in `fixtures/port-cases/plan.json`), the field a
//! planner did not fill ([`NOT_GIVEN`], "none"), each field's heading ([`heading`]), the
//! Question it is asked as (`<item>-plan-<k>`), its open cards, and the decisions an Approve's
//! picks take ([`decisions`], [`default_decisions`]). The answer itself is taken by
//! `answers::take_plan_answer`; the reviewer's verdict becomes the card's [`PlanReview`] in
//! `plan_review`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
#[cfg(test)]
use super::flow::{FEATURE_PLAN_FIELDS, FEATURE_PLAN_WORDS};
use super::flow::{PlanField, ResolvedFlow};
use super::hold::answered;
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::plan_claims;
use super::plan_files::PlanOverlap;
use super::question::Question;

/// The most "You decide" points a card has (spec §5.5).
pub const MAX_DECIDE_POINTS: usize = 3;

/// One "You decide" point: an open question of the plan, its answers and the one Approve takes
/// when the user picks none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct DecidePoint {
    /// The open question.
    pub question: String,
    /// The answers to pick from.
    pub answers: Vec<String>,
    /// The index in `answers` of the answer Approve takes by default.
    pub default: usize,
}

/// The plan reviewer's verdict, as the card's footer and strip show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PlanReview {
    /// The reviewer approved the plan, with `minor` small findings.
    Approve {
        /// The count of minor findings.
        minor: u32,
    },
    /// The reviewer doubts the plan: the card's gold strip lists the points.
    Doubt {
        /// What the reviewer doubts.
        points: Vec<String>,
    },
    /// No review came: the card's strip says why.
    NoReview {
        /// Why no review came.
        reason: String,
    },
}

/// The agent's layer of the plan, behind "+ Detail" (board 5.3): each section a list of
/// (label, text) lines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PlanDetail {
    /// The code map: a file or folder and what changes there.
    pub code_map: Vec<(String, String)>,
    /// The steps, in order.
    pub steps: Vec<(String, String)>,
    /// The tests, one per "Done when" line.
    pub tests: Vec<(String, String)>,
    /// What the agent always does and never does.
    pub always_never: Vec<(String, String)>,
    /// The risks.
    pub risks: Vec<(String, String)>,
    /// The alternatives the planner rejected, and why.
    pub rejected: Vec<(String, String)>,
    /// The claims the approach depends on (issue #92, `claims`): each line's label its mark,
    /// `measured` or `assumed`. Empty in a card stored before it.
    #[serde(default)]
    pub claims: Vec<(String, String)>,
    /// The plan reviewer's findings.
    pub findings: Vec<(String, String)>,
}

/// What the `plan` Question shows (board 5.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PlanCard {
    /// The card's title, the Item's.
    pub title: String,
    /// Outcome: what is true when the work is done.
    pub outcome: String,
    /// Approach: how the agent does it.
    pub approach: String,
    /// Changes: what changes.
    pub changes: Vec<String>,
    /// Not doing: what the work leaves out.
    pub not_doing: Vec<String>,
    /// Done when: how the user knows it is done.
    pub done_when: Vec<String>,
    /// You decide: at most [`MAX_DECIDE_POINTS`] open points.
    pub decide: Vec<DecidePoint>,
    /// The size, in the rating's word; none when not given.
    pub size: Option<String>,
    /// The risk, in the rating's word; none when not given.
    pub risk: Option<String>,
    /// The count of files the plan touches; none when not given.
    pub files: Option<u32>,
    /// The fields the card shows, in their order: its flow's step 5's (board 5.4).
    pub fields: Vec<PlanField>,
    /// About how many words the card's fields hold together: its flow's step 5's.
    pub word_limit: u16,
    /// The words of the card's fields.
    pub words: u32,
    /// The plan reviewer's verdict.
    pub review: PlanReview,
    /// The agent's layer.
    pub detail: PlanDetail,
    /// The other Items of the batch whose plan changes a file this plan changes too (issue
    /// #94, `plan_files::overlaps`): the card offers Run after, Run at the same time and
    /// Change the plan. Empty in a card stored before it.
    #[serde(default)]
    pub overlaps: Vec<PlanOverlap>,
}

/// The user's verdict on a Plan card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PlanVerdictOfUser {
    /// The Worker starts with the plan and the picks.
    Approve,
    /// The planner writes the plan again with the user's text.
    Change,
    /// No Worker starts: the Item stops.
    Stop,
}

/// What a field the planner did not fill shows (board 5.4).
pub const NOT_GIVEN: &str = "none";

/// The shape of a flow's plan card (step 5's options, board 5.4): its fields in order and about
/// how many words they hold together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanShape<'a> {
    /// The fields, in the card's order.
    pub fields: &'a [PlanField],
    /// About how many words the fields hold together.
    pub word_limit: u16,
}

impl<'a> PlanShape<'a> {
    /// Feature's: the six fields, 120 words.
    #[cfg(test)]
    pub const FEATURE: PlanShape<'static> = PlanShape {
        fields: &FEATURE_PLAN_FIELDS,
        word_limit: FEATURE_PLAN_WORDS,
    };

    /// The shape `flow`'s step 5 sets (the Item's copy of its flow, `flowRun`, else its flow
    /// as resolved now: the caller's choice). Never an id check (Ruling R21): a copy of Quick
    /// fix leads with Done when as Quick fix does.
    #[must_use]
    pub fn of(flow: &'a ResolvedFlow) -> Self {
        Self {
            fields: flow.plan_fields(),
            word_limit: flow.plan_word_limit(),
        }
    }

    /// Whether a card of `words` words is over the limit.
    #[must_use]
    pub fn over(&self, words: u32) -> bool {
        words > u32::from(self.word_limit)
    }
}

/// The heading of `field` in a plan's text and on the card: `## <heading>`.
#[must_use]
pub fn heading(field: PlanField) -> &'static str {
    match field {
        PlanField::Outcome => "Outcome",
        PlanField::Approach => "Approach",
        PlanField::Changes => "Changes",
        PlanField::NotDoing => "Not doing",
        PlanField::DoneWhen => "Done when",
        PlanField::YouDecide => "You decide",
        PlanField::Risks => "Risks",
        PlanField::Steps => "Steps",
    }
}

/// The card of the planner's plan `text` for the Item titled `title`, in its flow's `shape`,
/// with the reviewer's verdict `review` (the caller adds the reviewer's findings to the
/// detail).
///
/// The plan's shape (the planner's prompt, `engine/prompts/plan.md`): the card's fields under their
/// `##` headings ([`heading`]) in `shape`'s order, then `## Size` (`small|medium|large, <n>
/// files, risk low|medium|high`) and `## Detail` with its `###` sections (Risks and Steps are
/// the detail's sections, under `##` when the card shows them; `### Claims` read by
/// `plan_claims::detail_lines`, issue #92). Total: a field the text does
/// not give says [`NOT_GIVEN`] (Risks and Steps as one line), a text in no shape gives a card
/// of [`NOT_GIVEN`], and `words` counts only the words the planner gave in `shape`'s fields. A
/// "You decide" bullet is `<question> — <answer> (default) / <answer>`: with no `(default)` its
/// first answer is the default, a bullet with no answer is no point, and at most
/// [`MAX_DECIDE_POINTS`] count.
#[must_use]
pub fn card_of(text: &str, title: &str, review: PlanReview, shape: PlanShape<'_>) -> PlanCard {
    let sections = Sections::of(text);
    let outcome = sections.prose("outcome");
    let approach = sections.prose("approach");
    let changes = sections.items("changes");
    let not_doing = sections.items("not doing");
    let done_when = sections.items("done when");
    let decide: Vec<DecidePoint> = sections
        .items("you decide")
        .iter()
        .filter_map(|line| decide_point(line))
        .take(MAX_DECIDE_POINTS)
        .collect();
    let lines = |items: &[String]| items.iter().map(|item| word_count(item)).sum::<u32>();
    let labelled_words = |name: &str| -> u32 {
        sections
            .items(name)
            .iter()
            .map(|item| word_count(item))
            .sum()
    };
    let words = shape
        .fields
        .iter()
        .map(|field| match field {
            PlanField::Outcome => word_count(&outcome),
            PlanField::Approach => word_count(&approach),
            PlanField::Changes => lines(&changes),
            PlanField::NotDoing => lines(&not_doing),
            PlanField::DoneWhen => lines(&done_when),
            PlanField::YouDecide => decide
                .iter()
                .map(|point| word_count(&point.question) + lines(&point.answers))
                .sum(),
            PlanField::Risks => labelled_words("risks"),
            PlanField::Steps => labelled_words("steps"),
        })
        .sum();
    let (size, files, risk) = size_line(&sections.prose("size"));
    let given = |text: String| {
        if text.is_empty() {
            NOT_GIVEN.to_owned()
        } else {
            text
        }
    };
    let given_items = |items: Vec<String>| {
        if items.is_empty() {
            vec![NOT_GIVEN.to_owned()]
        } else {
            items
        }
    };
    let labelled = |name: &str| -> Vec<(String, String)> {
        sections
            .items_numbered(name)
            .into_iter()
            .map(|(k, line)| match line.split_once(": ") {
                Some((label, rest)) if !label.trim().is_empty() => {
                    (label.trim().to_owned(), rest.trim().to_owned())
                }
                _ => (k, line),
            })
            .collect()
    };
    // Risks and Steps on the card are the detail's sections: one the planner left empty reads
    // "none" there.
    let on_card = |name: &str, field: PlanField| -> Vec<(String, String)> {
        let lines = labelled(name);
        if lines.is_empty() && shape.fields.contains(&field) {
            vec![("1".to_owned(), NOT_GIVEN.to_owned())]
        } else {
            lines
        }
    };
    PlanCard {
        title: title.to_owned(),
        outcome: given(outcome),
        approach: given(approach),
        changes: given_items(changes),
        not_doing: given_items(not_doing),
        done_when: given_items(done_when),
        decide,
        size,
        risk,
        files,
        fields: shape.fields.to_vec(),
        word_limit: shape.word_limit,
        words,
        review,
        detail: PlanDetail {
            code_map: labelled("code map"),
            steps: on_card("steps", PlanField::Steps),
            tests: labelled("tests"),
            always_never: labelled("always and never"),
            risks: on_card("risks", PlanField::Risks),
            rejected: labelled("rejected"),
            claims: plan_claims::detail_lines(text),
            findings: Vec::new(),
        },
        overlaps: Vec::new(),
    }
}

/// The words of `text`: its runs of non-space.
fn word_count(text: &str) -> u32 {
    u32::try_from(text.split_whitespace().count()).unwrap_or(u32::MAX)
}

/// A plan's sections: each `##` or `###` heading's name, lower case, and its lines. A `###`
/// section is the detail's whatever its parent; text above the first heading belongs to none.
struct Sections<'a> {
    sections: Vec<(String, Vec<&'a str>)>,
}

impl<'a> Sections<'a> {
    fn of(text: &'a str) -> Self {
        let mut sections: Vec<(String, Vec<&'a str>)> = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            let heading = trimmed
                .strip_prefix("### ")
                .or_else(|| trimmed.strip_prefix("## "));
            match heading {
                Some(name) => sections.push((name.trim().to_lowercase(), Vec::new())),
                None => {
                    if let Some((_, lines)) = sections.last_mut()
                        && !trimmed.is_empty()
                    {
                        lines.push(trimmed);
                    }
                }
            }
        }
        Self { sections }
    }

    /// The lines of the first section `name`; none when the text has no such section.
    fn lines(&self, name: &str) -> &[&'a str] {
        self.sections
            .iter()
            .find(|(heading, _)| heading == name)
            .map_or(&[], |(_, lines)| lines.as_slice())
    }

    /// Section `name` as one text: its lines joined by a space, a bullet's mark dropped.
    fn prose(&self, name: &str) -> String {
        self.lines(name)
            .iter()
            .map(|line| unbulleted(line).map_or(*line, |(_, text)| text))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Section `name` as a list: one item per bullet (`-`, `*` or `<n>.`), a line that is no
    /// bullet joined to the item before it (or the first item when none is before it).
    fn items(&self, name: &str) -> Vec<String> {
        self.items_numbered(name)
            .into_iter()
            .map(|(_, item)| item)
            .collect()
    }

    /// [`Sections::items`] with each item's label when it has no `<key>: `: its number, the
    /// planner's own (`2.`) or its place in the list.
    fn items_numbered(&self, name: &str) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> = Vec::new();
        for line in self.lines(name) {
            match unbulleted(line) {
                Some((number, text)) => {
                    let k = number.unwrap_or_else(|| (items.len() + 1).to_string());
                    items.push((k, text.to_owned()));
                }
                None => match items.last_mut() {
                    Some((_, item)) => {
                        item.push(' ');
                        item.push_str(line);
                    }
                    None => items.push(("1".to_owned(), (*line).to_owned())),
                },
            }
        }
        items
    }
}

/// A bullet line's number (for `<n>.`) and text; none for a line that is no bullet.
fn unbulleted(line: &str) -> Option<(Option<String>, &str)> {
    if let Some(text) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some((None, text.trim()));
    }
    let (number, text) = line.split_once(". ")?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (Some(number.to_owned()), text.trim()))
}

/// The mark of a "You decide" answer that Approve takes when the user picks none.
const DEFAULT_MARK: &str = "(default)";

/// One "You decide" bullet, `<question> — <answer> (default) / <answer>`; none with no answer.
fn decide_point(line: &str) -> Option<DecidePoint> {
    let (question, answers) = line.split_once(" — ").or_else(|| line.split_once(" -- "))?;
    let mut default = None;
    let answers: Vec<String> = answers
        .split(" / ")
        .map(str::trim)
        .filter(|answer| !answer.is_empty())
        .enumerate()
        .map(|(k, answer)| match answer.strip_suffix(DEFAULT_MARK) {
            Some(marked) => {
                default.get_or_insert(k);
                marked.trim().to_owned()
            }
            None => answer.to_owned(),
        })
        .collect();
    let question = question.trim();
    (!answers.is_empty() && !question.is_empty()).then(|| DecidePoint {
        question: question.to_owned(),
        answers,
        default: default.unwrap_or(0),
    })
}

/// The `## Size` line `small|medium|large, <n> files, risk low|medium|high`: its size, its
/// count of files and its risk, each none when not given.
fn size_line(line: &str) -> (Option<String>, Option<u32>, Option<String>) {
    let (mut size, mut files, mut risk) = (None, None, None);
    for part in line.split(',').map(|part| part.trim().to_lowercase()) {
        if matches!(part.as_str(), "small" | "medium" | "large") {
            size = Some(part);
        } else if let Some(word) = part.strip_prefix("risk ") {
            let word = word.trim();
            if matches!(word, "low" | "medium" | "high") {
                risk = Some(word.to_owned());
            }
        } else if let Some(n) = part
            .strip_suffix(" files")
            .or_else(|| part.strip_suffix(" file"))
        {
            files = n.trim().parse().ok();
        }
    }
    (size, files, risk)
}

/// One of the user's decisions on Approve: a "You decide" point's question and the answer
/// picked. Engine-only: the Item's plan keeps them, and its staged file lists them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDecision {
    /// The point's question.
    pub question: String,
    /// The answer the user picked (or left at its default).
    pub answer: String,
}

/// The note of an Approve whose picks do not fit the card: not one pick per point, or a pick
/// past a point's answers. The card is asked again.
pub(crate) const PICKS_DO_NOT_FIT: &str = "the picks do not fit the card";

/// The most bytes of the user's note on Approve (issue #87), as a step's "Your instructions".
pub(crate) const MAX_NOTE: usize = 4 * 1024;

/// The note of an Approve whose note is over [`MAX_NOTE`]. The card is asked again.
pub(crate) const NOTE_TOO_LONG: &str = "the note is over 4 KiB: shorten it, or use Change";

/// The decisions an Approve with `picks` takes on `card`: one per "You decide" point, in its
/// order, each the answer at its pick.
///
/// # Errors
///
/// [`PICKS_DO_NOT_FIT`] when `picks` is not one pick per point or a pick is past its point's
/// answers.
pub(crate) fn decisions(
    card: &PlanCard,
    picks: &[usize],
) -> Result<Vec<PlanDecision>, &'static str> {
    if picks.len() != card.decide.len() {
        return Err(PICKS_DO_NOT_FIT);
    }
    card.decide
        .iter()
        .zip(picks)
        .map(|(point, &pick)| {
            point
                .answers
                .get(pick)
                .map(|answer| PlanDecision {
                    question: point.question.clone(),
                    answer: answer.clone(),
                })
                .ok_or(PICKS_DO_NOT_FIT)
        })
        .collect()
}

/// The decisions of an approve that picks nothing (the plan reviewer's on a step 5 set to
/// Automatic, D8): each "You decide" point's default answer.
#[must_use]
pub(crate) fn default_decisions(card: &PlanCard) -> Vec<PlanDecision> {
    card.decide
        .iter()
        .filter_map(|point| {
            Some(PlanDecision {
                question: point.question.clone(),
                answer: point.answers.get(point.default)?.clone(),
            })
        })
        .collect()
}

/// The prefix Item `item`'s Plan cards are asked under (`<item id>-plan`; the asking adds
/// `-<k>`), as the HUD's fixtures name it (`acme-demo-101-plan-1`).
#[must_use]
pub(crate) fn card_prefix(item: &ItemId) -> String {
    format!("{}-plan", item.as_str())
}

/// The Plan card `card` of Item `item`, asked at `now`.
#[must_use]
pub(crate) fn plan_question(item: &ItemId, card: PlanCard, now: &Timestamp) -> Question {
    Question::Plan {
        item: Some(item.clone()),
        repo: None,
        card,
        asked_at: now.clone(),
    }
}

/// Whether `question` is a Plan card.
#[must_use]
pub(crate) fn is_plan_card(question: &Question) -> bool {
    matches!(question, Question::Plan { .. })
}

/// The ids of Item `item`'s open Plan cards: no answer to it taken (`hold::answered`).
#[must_use]
pub(crate) fn open_cards(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Vec<QuestionId> {
    state
        .questions
        .iter()
        .filter(|(id, question)| {
            question.item() == Some(item)
                && is_plan_card(question)
                && !answered(id, question, inbox)
        })
        .map(|(id, _)| id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::{NOT_GIVEN, PlanCard, PlanReview, PlanShape, card_of};
    use crate::domain::FlowId;
    use crate::domain::flow::{self, PlanField};

    #[derive(Deserialize)]
    struct Case {
        name: String,
        title: String,
        text: String,
        card: PlanCard,
    }

    #[derive(Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }

    fn case(name: &str) -> Case {
        let cases: Cases =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/plan.json")).unwrap();
        cases
            .cases
            .into_iter()
            .find(|case| case.name.starts_with(name))
            .unwrap_or_else(|| panic!("no case {name}"))
    }

    fn approve() -> PlanReview {
        PlanReview::Approve { minor: 0 }
    }

    fn assert_case(name: &str) {
        let case = case(name);
        assert_eq!(
            card_of(&case.text, &case.title, approve(), PlanShape::FEATURE),
            case.card,
            "{}",
            case.name
        );
    }

    #[test]
    fn a_full_plan_text_gives_the_six_fields_and_the_detail() {
        assert_case("a full plan text");
    }

    #[test]
    fn a_missing_field_reads_none() {
        assert_case("a missing field");
        assert_case("a plan in no shape");
    }

    /// A plan with every field a flow could list, Risks and Steps under `##`.
    const EVERY_FIELD: &str = "## Done when\n- The filter keeps its value.\n\n## Changes\n- \
        src/filter.ts keeps it.\n\n## Not doing\n- No new filter.\n\n## Outcome\nIt keeps \
        its value.\n\n## Approach\nStore it.\n\n## Risks\n- low: none known\n\n## Size\n\
        small, 1 file, risk low";

    /// Board 5.4: the card carries its flow's fields in its step 5's order, and its limit; the
    /// words count only those fields.
    #[test]
    fn the_card_shows_the_flows_fields_in_its_order() {
        let feature = card_of(EVERY_FIELD, "t", approve(), PlanShape::FEATURE);
        assert_eq!(
            feature.fields,
            [
                PlanField::Outcome,
                PlanField::Approach,
                PlanField::Changes,
                PlanField::NotDoing,
                PlanField::DoneWhen,
                PlanField::YouDecide
            ]
        );
        assert_eq!(feature.word_limit, 120);

        let fields = [PlanField::Risks, PlanField::DoneWhen, PlanField::Steps];
        let card = card_of(
            EVERY_FIELD,
            "t",
            approve(),
            PlanShape {
                fields: &fields,
                word_limit: 40,
            },
        );
        assert_eq!(card.fields, fields);
        assert_eq!(card.word_limit, 40);
        // Risks (3: "low", "none known" as one line of 3 words), Done when (5), Steps (none).
        assert_eq!(card.words, 3 + 5);
        assert_eq!(
            card.detail.risks,
            [("low".to_owned(), "none known".to_owned())]
        );
        assert_eq!(card.detail.steps, [("1".to_owned(), NOT_GIVEN.to_owned())]);
    }

    /// Issue #92: the detail shows each claim the approach depends on with its mark.
    #[test]
    fn the_detail_shows_each_claim_with_its_mark() {
        let text = format!(
            "{EVERY_FIELD}\n\n## Detail\n\n### Claims\n- **assumed**: The app exits without its \
             secret (measure: `SECRET= npm start`)\n- measured: The config reads SECRET \
             (`src/config.ts:3`)\n- None\n"
        );
        let card = card_of(&text, "t", approve(), PlanShape::FEATURE);
        assert_eq!(
            card.detail.claims,
            [
                (
                    "assumed".to_owned(),
                    "The app exits without its secret (measure: `SECRET= npm start`)".to_owned()
                ),
                (
                    "measured".to_owned(),
                    "The config reads SECRET (`src/config.ts:3`)".to_owned()
                ),
            ]
        );
    }

    /// Board 5.4, D8: Quick fix's card leads with Done when, then Changes and Not doing, at
    /// about 57 words; its words count those three only.
    #[test]
    fn quick_fix_leads_with_done_when() {
        let quick = flow::resolve_or_feature(&FlowId::quick_fix(), &[]);
        let card = card_of(EVERY_FIELD, "t", approve(), PlanShape::of(&quick));
        assert_eq!(
            card.fields,
            [PlanField::DoneWhen, PlanField::Changes, PlanField::NotDoing]
        );
        assert_eq!(card.word_limit, 57);
        assert_eq!(card.words, 5 + 3 + 3);
    }

    /// Board 5.4: a field the planner left empty, or did not write, reads "none".
    #[test]
    fn an_empty_field_reads_none() {
        let text = "## Outcome\nIt keeps its value.\n\n## Approach\n\n## Changes\n\n## Done \
                    when\n- It keeps it.";
        let card = card_of(text, "t", approve(), PlanShape::FEATURE);
        assert_eq!(NOT_GIVEN, "none");
        assert_eq!(card.approach, "none");
        assert_eq!(card.changes, ["none"]);
        assert_eq!(card.not_doing, ["none"]);
        assert_eq!(card.words, 4 + 3);
    }

    #[test]
    fn a_decide_point_without_default_takes_the_first() {
        assert_case("a decide point without default");
    }
}
