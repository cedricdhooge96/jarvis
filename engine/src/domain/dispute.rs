//! A review dispute (issue #31): the Worker disputes a blocking **Finding** of the Review step,
//! and the user rules on it.
//!
//! The Worker signals a dispute with a block above its `FIXED:` line, after the PR text: a line
//! `Dispute R<k>: <why the finding is wrong, with its evidence>` and the lines up to the next
//! block (`worker::WorkerResult::Fixed`'s `disputes`; the `Reply <key>:` blocks read as before).
//! Such an end is no fix round: each disputed finding of the review's last round asks its
//! dispute card at once (the `choice` `dispute-<item>-<k>` with its [`DisputeFacts`]), and the
//! Item waits on the cards. The user answers each one:
//!
//! - [`DROP`]: a [`Waiver`] on the Item, kept at the reviewed commit, for the whole Item (issue
//!   #80). Each review run reads where each waiver stands ([`moved`]: the finding's line moves
//!   with the lines above it; a change at its place marks it [`Waiver::changed`]), the reviewer
//!   prompt names each one with its key (`review_decisions::reviewer_data`), and a finding that
//!   names it (`Decided W<k>`) or sits at the place of one whose code did not change
//!   ([`waives`]: the same file, its line within [`WINDOW`]) does not block. Only a finding that
//!   reopens it (`Reopens W<k>: <the fact that changed>`) ends it, and that finding blocks.
//! - [`APPLY`]: the finding goes back to the Worker with the ruling.
//! - Any other text: the user's answer goes to the Worker and to the next review run (a
//!   [`ReviewerNote`]), which then runs the reviewers afresh, never the known findings; every
//!   later run reads it too, as one of the user's decisions (issue #80).
//!
//! Once every card of the end is answered ([`Disputes::settle`]): with only drops the Item goes
//! on to the Checks and the Review at the end's commit (the same commit gets its known findings
//! back, less the dropped ones); else the Worker's session resumes with one `fix: review at`
//! message of the rulings ([`ruled_text`]). Neither counts as a review round.
//!
//! Pure: the rules that ask the cards and take their answers are `rules`'; `work::review` reads
//! where each waiver stands (`git diff -U0`) and fills the prompt
//! (`review_decisions::reviewer_data`).

use serde::{Deserialize, Serialize};

use super::fix_round;
use super::follow;
use super::ids::{ItemId, QuestionId, Timestamp};
use super::question::{DisputeFacts, Question};
use super::review::{Finding, MAX_FINDING_CHARS};
use super::worker::{ThreadKey, sha12};

/// The id prefix of a dispute card: `dispute-<item>-<k>`.
pub const CARD_LEAD: &str = "dispute-";

/// The option that drops the finding.
pub const DROP: &str = "Worker is right: drop this finding";

/// The option that sends the finding back to the Worker.
pub const APPLY: &str = "Reviewer is right: apply it";

/// What [`DROP`] does, as an example.
pub const DROP_NOTE: &str = "The finding no longer blocks on this Item, and the Item goes on. \
                             For example: the review passes at this commit and after the next \
                             ones. Only a change to the facts it rests on makes it block again.";

/// What [`APPLY`] does, as an example.
pub const APPLY_NOTE: &str = "The worker gets the finding back with your ruling and fixes it. \
                              For example: it changes the code at this place, then the checks \
                              and the review run again.";

/// What an answer in the user's own words does, as the card's evidence says it.
pub const OWN_WORDS: &str = "Or answer in your own words: the worker and the next review read \
                             your answer.";

/// The card's question.
pub const CARD_QUESTION: &str = "The worker disputes a review finding. Who is right?";

/// The note of a clarify on a dispute card: refused, the card stays as it was asked.
pub const NO_CLARIFY: &str = "this card takes one of its options or your own answer: no clarify";

/// The block of an Item whose rulings found no session to resume.
pub const NO_SESSION: &str = "no session to send your rulings to";

/// The note of an empty answer to a dispute card.
pub const EMPTY_ANSWER: &str = "answer with one of its options or your own words";

/// How many lines around a waived finding's line its place covers.
pub const WINDOW: u32 = 3;

/// The start of the history line of a dispute: "the worker disputes R<k>: <finding>".
const DISPUTES: &str = "the worker disputes ";

/// The user's ruling on one disputed finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Ruling {
    /// "Worker is right: drop this finding".
    Drop,
    /// "Reviewer is right: apply it".
    Apply,
    /// The user's own words.
    Answer {
        /// The answer, trimmed.
        text: String,
    },
}

impl Ruling {
    /// The ruling an answer's `text` reads as: an option (in any case), else its own words;
    /// none when it is empty.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            None
        } else if text.eq_ignore_ascii_case(DROP) {
            Some(Self::Drop)
        } else if text.eq_ignore_ascii_case(APPLY) {
            Some(Self::Apply)
        } else {
            Some(Self::Answer {
                text: text.to_owned(),
            })
        }
    }

    /// Its words in the history: "drop", "apply", or "answer: <text>".
    fn word(&self) -> String {
        match self {
            Self::Drop => "drop".to_owned(),
            Self::Apply => "apply".to_owned(),
            Self::Answer { text } => format!(
                "answer: {}",
                fix_round::cut(&text.replace('\n', " "), MAX_FINDING_CHARS)
            ),
        }
    }
}

/// One finding the Worker disputed, its card and the user's ruling once given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dispute {
    /// The finding's key in the round's text, `R<k>`.
    pub key: String,
    /// The finding.
    pub finding: Finding,
    /// The Worker's reason, with its evidence.
    pub reason: String,
    /// Its card.
    pub question: QuestionId,
    /// The user's ruling; none while the card waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruling: Option<Ruling>,
}

/// The disputes of one Worker end that wait for, or got, the user's rulings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisputedEnd {
    /// The commit the end named (`FIXED: <sha>`).
    pub sha: String,
    /// The commit the disputed findings were found at.
    pub reviewed: String,
    /// The disputes, in the end's order.
    pub disputes: Vec<Dispute>,
}

/// A finding the user dropped: it no longer blocks on the Item (issue #80), until a reviewer
/// reopens it for a fact the change altered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiver {
    /// The finding, its line the one at `sha`.
    pub finding: Finding,
    /// The Worker's reason, which the reviewer reads.
    pub reason: String,
    /// The commit its place is read at (12 characters).
    pub sha: String,
    /// Whether the user skipped the Review step with this finding open (issue #140) instead of
    /// dropping it on a dispute card: there is no Worker reason, and the reviewers read so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// Whether the code at its place changed since the ruling (or a read of it failed): the
    /// reviewers read so, and its place no longer waives a finding by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

impl Waiver {
    /// Whether it waives `finding`: the same file, and lines within [`WINDOW`] of each other (a
    /// finding with no line only one with none).
    #[must_use]
    pub fn waives(&self, finding: &Finding) -> bool {
        let waived = &self.finding;
        waived.path == finding.path
            && match (waived.line, finding.line) {
                (0, 0) => true,
                (0, _) | (_, 0) => false,
                (a, b) => a.abs_diff(b) <= WINDOW,
            }
    }

    /// The waiver at `sha`, its finding at `line` there.
    #[must_use]
    pub fn moved_to(&self, sha: &str, line: u32) -> Self {
        Self {
            finding: Finding {
                line,
                ..self.finding.clone()
            },
            reason: self.reason.clone(),
            sha: sha12(sha).to_owned(),
            skipped: self.skipped,
            changed: self.changed,
        }
    }

    /// The waiver whose place changed since the ruling: kept as it was, marked.
    #[must_use]
    pub fn changed(&self) -> Self {
        Self {
            changed: true,
            ..self.clone()
        }
    }
}

/// The user's own answer to a disputed finding, which the next review run reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewerNote {
    /// The finding.
    pub finding: Finding,
    /// The Worker's reason.
    pub reason: String,
    /// The user's answer.
    pub answer: String,
    /// Whether a review run read it: only an unread one makes the next run a fresh one; every
    /// run reads it as a decision (issue #80).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read: bool,
}

/// What an Item keeps of its review disputes (engine-only): the open end's disputes, the
/// findings the user dropped, and the user's answers, which every review run reads.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Disputes {
    /// The disputes of the Worker's last end, while a card waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<DisputedEnd>,
    /// The dropped findings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waivers: Vec<Waiver>,
    /// The user's own answers to disputed findings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<ReviewerNote>,
}

/// What the user's rulings of one end come to ([`Disputes::settle`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// Only drops: the Item goes on at the end's commit.
    GoesOn {
        /// The end's commit.
        sha: String,
    },
    /// The Worker's session resumes with this text.
    ToTheWorker {
        /// The `fix: review at` message of the rulings.
        text: String,
    },
}

impl Disputes {
    /// Whether it holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end.is_none() && self.waivers.is_empty() && self.answers.is_empty()
    }

    /// The open dispute whose card is `question`, while it waits for its ruling.
    #[must_use]
    pub fn waiting(&mut self, question: &QuestionId) -> Option<&mut Dispute> {
        self.end
            .as_mut()?
            .disputes
            .iter_mut()
            .find(|dispute| dispute.question == *question && dispute.ruling.is_none())
    }

    /// Whether a card of the open end still waits.
    #[must_use]
    pub fn any_waits(&self) -> bool {
        self.end
            .as_ref()
            .is_some_and(|end| end.disputes.iter().any(|dispute| dispute.ruling.is_none()))
    }

    /// The open end, every card ruled: each drop kept as a [`Waiver`] at the reviewed commit
    /// (one of the same place replaced), each own answer kept for the next review run, and what
    /// follows. None while a card waits, or with no open end.
    pub fn settle(&mut self) -> Option<Settled> {
        if self.any_waits() {
            return None;
        }
        let end = self.end.take()?;
        let mut to_worker = Vec::new();
        for dispute in end.disputes {
            match dispute.ruling {
                Some(Ruling::Drop) => {
                    self.waivers
                        .retain(|waiver| !waiver.waives(&dispute.finding));
                    self.waivers.push(Waiver {
                        finding: dispute.finding,
                        reason: dispute.reason,
                        sha: sha12(&end.reviewed).to_owned(),
                        skipped: false,
                        changed: false,
                    });
                }
                Some(Ruling::Answer { ref text }) => {
                    self.answers.push(ReviewerNote {
                        finding: dispute.finding.clone(),
                        reason: dispute.reason.clone(),
                        answer: text.clone(),
                        read: false,
                    });
                    to_worker.push(dispute);
                }
                Some(Ruling::Apply) => to_worker.push(dispute),
                None => {}
            }
        }
        if to_worker.is_empty() {
            Some(Settled::GoesOn { sha: end.sha })
        } else {
            Some(Settled::ToTheWorker {
                text: ruled_text(&end.reviewed, &to_worker),
            })
        }
    }

    /// The Review step skipped on the failure card with `findings` (its blocking ones) open, at
    /// `sha` (issue #140): each is kept as a [`Waiver`] marked `skipped`, one of the same place
    /// replaced, as a drop's is. The user ruled on them by going on.
    pub fn skip_review(&mut self, findings: &[Finding], sha: &str) {
        for finding in findings {
            self.waivers.retain(|waiver| !waiver.waives(finding));
            self.waivers.push(Waiver {
                finding: finding.clone(),
                reason: String::new(),
                sha: sha12(sha).to_owned(),
                skipped: true,
                changed: false,
            });
        }
    }

    /// The waivers in force at `sha` after a review run read them (`read`, each moved to its
    /// line at `sha` or marked changed; none when the run read none: a known result, a stopped
    /// run), and the findings of the waivers the read found newly changed. With a read, the
    /// waivers are the read's (it keeps each one, in order); without one, they stay. In force:
    /// the ones at `sha` whose code did not change, whose place still waives a finding.
    pub fn read_at(&mut self, sha: &str, read: Option<Vec<Waiver>>) -> (Vec<Waiver>, Vec<Finding>) {
        let mut changed = Vec::new();
        if let Some(read) = read {
            for after in read.iter().filter(|after| after.changed) {
                let was_changed = self.waivers.iter().any(|before| {
                    before.changed
                        && before.finding.path == after.finding.path
                        && before.finding.text == after.finding.text
                });
                if !was_changed {
                    changed.push(after.finding.clone());
                }
            }
            self.waivers = read;
        }
        let in_force = self
            .waivers
            .iter()
            .filter(|waiver| !waiver.changed && super::checks::same_commit(&waiver.sha, sha))
            .cloned()
            .collect();
        (in_force, changed)
    }

    /// Ends the waivers at `indexes` (0-based, a reviewer reopened each): each one ended, in
    /// order.
    pub fn reopen(&mut self, indexes: &[usize]) -> Vec<Waiver> {
        let ended: Vec<Waiver> = indexes
            .iter()
            .filter_map(|index| self.waivers.get(*index).cloned())
            .collect();
        let mut index = 0;
        self.waivers.retain(|_| {
            let keep = !indexes.contains(&index);
            index += 1;
            keep
        });
        ended
    }
}

/// `findings` split by `waivers`: the ones no waiver waives, and the ones one does.
#[must_use]
pub fn split(findings: Vec<Finding>, waivers: &[Waiver]) -> (Vec<Finding>, Vec<Finding>) {
    findings
        .into_iter()
        .partition(|finding| !waivers.iter().any(|waiver| waiver.waives(finding)))
}

/// Whether `findings` has one `waivers` waives.
#[must_use]
pub fn waives(waivers: &[Waiver], finding: &Finding) -> bool {
    waivers.iter().any(|waiver| waiver.waives(finding))
}

/// Where the line `line` of a file is after the change `diff` (`git diff -U0` of that file from
/// the waiver's commit to the reviewed one): none when a hunk touches the lines within
/// [`WINDOW`] of it (the code at that place changed), or, for `line` 0 (no line), when any hunk
/// does; else the line, moved by the lines the hunks above it added or removed. A file deleted
/// or renamed away is a hunk over every line.
#[must_use]
pub fn moved(diff: &str, line: u32) -> Option<u32> {
    let low = line.saturating_sub(WINDOW).max(1);
    let high = line.saturating_add(WINDOW);
    let mut shift: i64 = 0;
    for hunk in diff.lines().filter_map(hunk_of) {
        if line == 0 {
            return None;
        }
        let (start, count, new_count) = hunk;
        // A pure insertion after line `start` touches no old line; it sits between `start`
        // and `start + 1`.
        let (first, last) = if count == 0 {
            (start + 1, start)
        } else {
            (start, start + count - 1)
        };
        let touches = if count == 0 {
            start >= low && start < high
        } else {
            first <= high && last >= low
        };
        if touches {
            return None;
        }
        if last < low {
            shift += i64::from(new_count) - i64::from(count);
        }
    }
    u32::try_from(i64::from(line) + shift).ok()
}

/// A `@@ -<start>[,<count>] +<start>[,<count>] @@` line's old start, old count and new count.
fn hunk_of(line: &str) -> Option<(u32, u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let range = |text: &str| -> Option<(u32, u32)> {
        match text.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((text.parse().ok()?, 1)),
        }
    };
    let (start, count) = range(old)?;
    let (_, new_count) = range(new)?;
    Some((start, count, new_count))
}

/// The finding a dispute's key names in the round's `blocking` findings (`[R1]` is the first);
/// none for another key.
#[must_use]
pub(crate) fn finding_of<'a>(key: &ThreadKey, blocking: &'a [Finding]) -> Option<&'a Finding> {
    let index: usize = key.to_string().strip_prefix('R')?.parse().ok()?;
    blocking.get(index.checked_sub(1)?)
}

/// The dispute card of Item `item`'s finding `finding`, found at `sha`, which the Worker
/// disputes with `reason`: "The worker disputes a review finding. Who is right?", the options
/// [`DROP`] and [`APPLY`] with their examples, no recommendation (the engine has no ground to
/// take a side), and the free answer.
#[must_use]
pub fn card(
    item: &ItemId,
    finding: &Finding,
    reason: &str,
    sha: &str,
    now: &Timestamp,
) -> Question {
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question: CARD_QUESTION.to_owned(),
        recommended: None,
        evidence: OWN_WORDS.to_owned(),
        why: None,
        options: vec![DROP.to_owned(), APPLY.to_owned()],
        notes: Some(vec![DROP_NOTE.to_owned(), APPLY_NOTE.to_owned()]),
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: Some(DisputeFacts {
            severity: finding.severity,
            place: finding.place(),
            finding: finding.text.clone(),
            reviewers: finding.reviewers.clone(),
            reason: reason.to_owned(),
            sha: sha12(sha).to_owned(),
        }),
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// The id prefix of Item `item`'s dispute cards: `dispute-<item>`.
#[must_use]
pub fn card_prefix(item: &ItemId) -> String {
    format!("{CARD_LEAD}{}", item.as_str())
}

/// Whether `question` (id `id`) is a dispute card: a `choice` with its facts whose id is
/// `dispute-<its item id>-<k>`.
#[must_use]
pub fn is_card(id: &QuestionId, question: &Question) -> bool {
    let Question::Choice {
        item: Some(item),
        dispute: Some(_),
        ..
    } = question
    else {
        return false;
    };
    id.as_str()
        .strip_prefix(&format!("{}-", card_prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
}

/// The history line of a dispute of `key`: "the worker disputes R<k>: <finding>".
#[must_use]
pub fn disputed_line(key: &str, finding: &Finding) -> String {
    format!("{DISPUTES}{key}: {}", finding.summary())
}

/// The history line of a dispute whose key names no finding of the round: "the worker disputes
/// <key>: no such finding".
#[must_use]
pub fn unknown_line(key: &str) -> String {
    format!("{DISPUTES}{key}: no such finding")
}

/// The history line of the user's ruling on `key`: "you ruled on R<k>: drop" (`apply`,
/// `answer: <text>`).
#[must_use]
pub fn ruled_line(key: &str, ruling: &Ruling) -> String {
    format!("you ruled on {key}: {}", ruling.word())
}

/// The history line of a review that passed over `n` findings the user dropped, at `sha`.
#[must_use]
pub fn waived_line(n: usize, sha: &str) -> String {
    let findings = if n == 1 { "finding" } else { "findings" };
    format!(
        "review passes over {n} {findings} you dropped at {}",
        sha12(sha)
    )
}

/// The history line of a waiver whose place changed: "the code at <place> changed: the
/// reviewer checks your dropped finding again". It still holds (issue #80).
#[must_use]
pub fn changed_line(finding: &Finding) -> String {
    format!(
        "the code at {} changed: the reviewer checks your dropped finding again",
        finding.place()
    )
}

/// The Worker's message of the rulings on `disputes` (each an apply or an own answer) at the
/// reviewed commit `sha`: "fix: review at <sha12>. The administrator ruled on your disputes:",
/// then one line per finding, fenced as data as a round's findings are.
#[must_use]
pub fn ruled_text(sha: &str, disputes: &[Dispute]) -> String {
    let head = format!(
        "fix: review at {}. The administrator ruled on your disputes. Fix each finding the \
         reviewer is right about; for an answer, do what it says. Then end with 'FIXED: <short \
         commit SHA>' as after any 'fix: review at' message.",
        sha12(sha)
    );
    let lines: Vec<String> = disputes
        .iter()
        .map(|dispute| {
            let finding = &dispute.finding;
            let ruling = match &dispute.ruling {
                Some(Ruling::Answer { text }) => format!("The administrator answers: {text}"),
                _ => "The reviewer is right: apply it.".to_owned(),
            };
            format!(
                "[{}] {} {} {} {ruling}",
                dispute.key,
                finding.severity.word(),
                finding.place(),
                fix_round::cut(&finding.text.replace('\n', " "), MAX_FINDING_CHARS),
            )
        })
        .collect();
    follow::with_data(head, &lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::review::Severity;

    fn finding(line: u32) -> Finding {
        Finding::new(
            Severity::Important,
            "CHANGELOG.md",
            line,
            "the entry belongs in 1.4.0",
        )
    }

    fn waiver(line: u32) -> Waiver {
        Waiver {
            finding: finding(line),
            reason: "v1.4.0 is tagged".to_owned(),
            sha: "3f9a2c1".to_owned(),
            skipped: false,
            changed: false,
        }
    }

    /// The card is the HUD's sample (`fixtures/samples/question-choice-dispute.json`), so the
    /// engine and the HUD share its words.
    #[test]
    fn the_card_is_the_huds_sample() {
        let sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice-dispute.json"
        ))
        .unwrap();
        let finding = Finding {
            reviewers: vec!["claude".to_owned()],
            ..Finding::new(
                Severity::Important,
                "CHANGELOG.md",
                12,
                "The entry belongs under 1.4.0, the version this change ships in.",
            )
        };

        let card = card(
            &crate::domain::examples::item_id("acme-demo-15"),
            &finding,
            "v1.4.0 is tagged: `git tag --list v1.4.0` prints it, so the entry goes under 1.5.0 \
             (CHANGELOG.md:3).",
            "3f9a2c1d4e5f60718293",
            &crate::domain::examples::at("2026-11-01T12:00:00.000Z"),
        );

        assert_eq!(serde_json::to_value(&card).unwrap(), sample);
        let id = QuestionId::new("dispute-acme-demo-15-2").unwrap();
        assert!(is_card(&id, &card));
        assert!(!is_card(
            &QuestionId::new("review-acme-demo-15-2").unwrap(),
            &card
        ));
    }

    #[test]
    fn an_answer_reads_as_its_option_or_as_own_words() {
        assert_eq!(
            Ruling::read(" worker is right: drop this finding "),
            Some(Ruling::Drop)
        );
        assert_eq!(Ruling::read(APPLY), Some(Ruling::Apply));
        assert_eq!(
            Ruling::read("Put it in 1.5.0."),
            Some(Ruling::Answer {
                text: "Put it in 1.5.0.".to_owned()
            })
        );
        assert_eq!(Ruling::read("  "), None);
    }

    #[test]
    fn a_waiver_waives_a_finding_near_its_place_only() {
        let dropped = waiver(12);
        assert!(dropped.waives(&finding(12)));
        assert!(dropped.waives(&finding(15)));
        assert!(!dropped.waives(&finding(16)));
        assert!(!dropped.waives(&Finding::new(Severity::Important, "README.md", 12, "x")));
        assert!(!dropped.waives(&finding(0)));
        assert!(waiver(0).waives(&finding(0)));
    }

    #[test]
    fn a_change_away_from_the_place_moves_its_line() {
        // Two lines added above (old 3, none; new 3 and 4), one removed below.
        let diff = "diff --git a/CHANGELOG.md b/CHANGELOG.md\n@@ -2,0 +3,2 @@\n+a\n+b\n@@ -30 +31,0 @@\n-c\n";
        assert_eq!(moved(diff, 12), Some(14));
        assert_eq!(moved("", 12), Some(12));
    }

    #[test]
    fn a_change_at_the_place_lapses_it() {
        assert_eq!(moved("@@ -14 +14 @@\n-a\n+b\n", 12), None);
        assert_eq!(moved("@@ -8,2 +8,0 @@\n", 12), None);
        assert_eq!(moved("@@ -11,0 +12 @@\n+x\n", 12), None);
        // No line: any change to the file.
        assert_eq!(moved("@@ -40 +40 @@\n", 0), None);
        assert_eq!(moved("", 0), Some(0));
    }

    #[test]
    fn a_key_names_the_rounds_finding() {
        let blocking = [finding(12), finding(40)];
        let key = |text: &str| ThreadKey::new(text).unwrap();
        assert_eq!(finding_of(&key("R2"), &blocking), Some(&blocking[1]));
        assert_eq!(finding_of(&key("R3"), &blocking), None);
        assert_eq!(finding_of(&key("R0"), &blocking), None);
        assert_eq!(finding_of(&key("T1"), &blocking), None);
    }

    fn end(rulings: Vec<Option<Ruling>>) -> Disputes {
        Disputes {
            end: Some(DisputedEnd {
                sha: "4b5c6d7".to_owned(),
                reviewed: "3f9a2c1".to_owned(),
                disputes: rulings
                    .into_iter()
                    .enumerate()
                    .map(|(k, ruling)| Dispute {
                        key: format!("R{}", k + 1),
                        finding: finding(12 + u32::try_from(k).unwrap() * 20),
                        reason: "v1.4.0 is tagged".to_owned(),
                        question: QuestionId::new(format!("dispute-acme-demo-15-{}", k + 1))
                            .unwrap(),
                        ruling,
                    })
                    .collect(),
            }),
            ..Disputes::default()
        }
    }

    #[test]
    fn drops_alone_go_on_at_the_ends_commit() {
        let mut disputes = end(vec![Some(Ruling::Drop)]);
        assert_eq!(
            disputes.settle(),
            Some(Settled::GoesOn {
                sha: "4b5c6d7".to_owned()
            })
        );
        assert_eq!(disputes.waivers, vec![waiver(12)]);
        assert!(disputes.end.is_none());
    }

    #[test]
    fn an_answer_goes_to_the_worker_and_to_the_next_review() {
        let mut disputes = end(vec![
            Some(Ruling::Drop),
            Some(Ruling::Answer {
                text: "Put it in 1.5.0.".to_owned(),
            }),
        ]);
        let Some(Settled::ToTheWorker { text }) = disputes.settle() else {
            panic!("to the worker");
        };
        assert!(text.starts_with("fix: review at 3f9a2c1."), "{text}");
        assert!(
            text.contains("[R2] Important CHANGELOG.md:32 the entry belongs in 1.4.0 The administrator answers: Put it in 1.5.0."),
            "{text}"
        );
        assert!(!text.contains("[R1]"), "{text}");
        assert_eq!(disputes.answers.len(), 1);
        assert!(!disputes.answers[0].read);
        assert_eq!(disputes.waivers.len(), 1);
    }

    #[test]
    fn a_card_that_waits_settles_nothing() {
        let mut disputes = end(vec![Some(Ruling::Drop), None]);
        assert_eq!(disputes.settle(), None);
        assert!(disputes.end.is_some());
    }

    /// Issue #80: a read keeps each waiver; one whose place changed is marked, named once, and
    /// no longer in force by its place.
    #[test]
    fn a_read_keeps_a_changed_waiver_and_names_it_once() {
        let mut disputes = Disputes {
            waivers: vec![waiver(12)],
            ..Disputes::default()
        };
        let (in_force, changed) = disputes.read_at("4b5c6d7", Some(vec![waiver(12).changed()]));
        assert_eq!(in_force, Vec::new());
        assert_eq!(changed, vec![finding(12)]);
        assert_eq!(disputes.waivers, vec![waiver(12).changed()]);

        let (_, again) = disputes.read_at("4b5c6d7", Some(vec![waiver(12).changed()]));
        assert_eq!(again, Vec::new());

        let mut disputes = Disputes {
            waivers: vec![waiver(12)],
            ..Disputes::default()
        };
        // No read (a known result at the same commit): the waivers at that commit hold.
        let (in_force, changed) = disputes.read_at("3f9a2c1", None);
        assert_eq!(in_force, vec![waiver(12)]);
        assert_eq!(changed, Vec::new());
    }

    #[test]
    fn a_reopen_ends_only_the_named_waivers() {
        let mut disputes = Disputes {
            waivers: vec![waiver(12), waiver(40), waiver(80)],
            ..Disputes::default()
        };
        assert_eq!(disputes.reopen(&[1]), vec![waiver(40)]);
        assert_eq!(disputes.waivers, vec![waiver(12), waiver(80)]);
    }
}
