//! What a person did by hand during a batch (issue #154, the report's "Done by hand" section).
//!
//! The quality rule: when a run ends, Jarvis lists each step a person did outside its flow, so
//! that each step gets a row in the root-cause table. A step is one of:
//!
//! - **a message** the user sent to an Item's agent from the HUD (a `message` doc);
//! - **a Retry** the user pressed (a `retry` command doc; the end card's and the failure card's
//!   Retry are answers of Jarvis's own flow, not this);
//! - **a Skip** the user pressed (a `skip` command doc);
//! - **an answer in the user's own words** to a Worker's `choice` Question, which is none of
//!   its options (an answer to a `text` Question is its one way, and a clarify is no answer);
//! - **a commit of someone else** on an Item's own PR: a head the reads found that no push of
//!   Jarvis made (`Pr.headsSeen` against the `pushed <branch> at <head12>` lines and the fix
//!   rounds' heads). The PR facts carry no author, so this is the head's proof, not a login;
//! - **a merge of someone else** of an Item's own PR: a read found it merged and Jarvis had sent
//!   no merge of it (`Pr.mergeSent`, [`note_merge`]).
//!
//! It is derived on each snapshot with the report ([`steps`]), from the whole inbox and the
//! Items; only the two PR facts are recorded (`Pr.headsSeen`, `Pr.mergeSent` and
//! `Pr.mergedByHandAt`, engine-only), as no earlier line says who pushed or merged. An Item's
//! own PR is one a Worker of Jarvis opened (`follow::is_own`); another's is not a "Jarvis PR".

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::answers::answers;
use super::follow;
use super::ids::{InboxId, ItemId, Timestamp};
use super::inbox::{CommandType, InboxDoc};
use super::item::{Item, Pr, SeenHead};
use super::question::Question;
use super::worker::asker;

/// What kind of step a person did by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum HandStep {
    /// A message to the Item's agent.
    Message,
    /// A Retry.
    Retry,
    /// A Skip.
    Skip,
    /// An answer in the user's own words to a Worker's question with options.
    Answer,
    /// A commit of someone else on the Item's PR.
    Commit,
    /// A merge of someone else of the Item's PR.
    Merge,
}

/// One step a person did by hand: a row of the report's "Done by hand" section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ByHand {
    /// The Item.
    pub item: ItemId,
    /// The kind of step.
    pub step: HandStep,
    /// What was done, in a short line.
    pub what: String,
    /// When.
    pub at: Timestamp,
}

/// The most characters of a user's words a row quotes.
const QUOTE_CHARS: usize = 120;

/// `text` on one line, cut to [`QUOTE_CHARS`] with an ellipsis.
fn quoted(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= QUOTE_CHARS {
        return line;
    }
    let cut: String = line.chars().take(QUOTE_CHARS - 1).collect();
    format!("{cut}…")
}

/// Whether `asked` is a Worker's `choice` that `answer` answers in the user's own words: it
/// has options and the answer is none of them (trimmed, in any case).
fn is_a_free_answer(asked: &Question, answer: &str) -> bool {
    let Question::Choice {
        evidence, options, ..
    } = asked
    else {
        return false;
    };
    let answer = answer.trim();
    asker(evidence).is_some()
        && !options.is_empty()
        && !answer.is_empty()
        && !options
            .iter()
            .any(|option| option.trim().eq_ignore_ascii_case(answer))
}

/// The heads (12 characters) Jarvis pushed onto Item `item`'s PR: each `pushed <branch> at
/// <head12>` line (`publish::pushed_line`) and each fix round's head.
fn pushed_heads(item: &Item, pr: &Pr) -> BTreeSet<String> {
    let twelve = |head: &str| head.chars().take(12).collect::<String>();
    let from_lines = item.history.values().filter_map(|line| {
        let rest = line.strip_prefix("pushed ")?;
        rest.rsplit_once(" at ").map(|(_, head)| twelve(head))
    });
    let from_rounds = pr
        .rounds
        .iter()
        .filter_map(|round| round.head.as_deref().map(twelve));
    from_lines.chain(from_rounds).collect()
}

/// The steps found so far, kept only for the Items of the batch and the time it ran.
struct Found<'a> {
    own: &'a BTreeSet<&'a ItemId>,
    from: u64,
    until: Option<u64>,
    steps: Vec<ByHand>,
}

impl Found<'_> {
    /// Adds a step of `item` at `at`, unless the Item is not the batch's or `at` is outside the
    /// time the batch ran.
    fn add(&mut self, item: &ItemId, step: HandStep, what: String, at: &Timestamp) {
        let ms = u64::try_from(at.epoch_millis()).unwrap_or_default();
        if self.own.contains(item) && ms >= self.from && self.until.is_none_or(|end| ms <= end) {
            self.steps.push(ByHand {
                item: item.clone(),
                step,
                what,
                at: at.clone(),
            });
        }
    }
}

/// The steps the inbox's docs are: a message, a Retry, a Skip, an answer in the user's own
/// words.
fn doc_steps(found: &mut Found<'_>, state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    for doc in inbox.values() {
        match doc {
            InboxDoc::Message { item, text, at, .. } => found.add(
                item,
                HandStep::Message,
                format!("Sent the agent a message: \"{}\"", quoted(text)),
                at,
            ),
            InboxDoc::Command {
                command: CommandType::Retry,
                item: Some(item),
                at,
                ..
            } => found.add(item, HandStep::Retry, "Pressed Retry".to_owned(), at),
            InboxDoc::Command {
                command: CommandType::Skip,
                item: Some(item),
                at,
                ..
            } => found.add(item, HandStep::Skip, "Skipped the Item".to_owned(), at),
            InboxDoc::Answer {
                question,
                answer,
                clarify: false,
                at,
                ..
            } => {
                let asked = state
                    .questions
                    .get(question)
                    .filter(|asked| answers(doc, question, asked))
                    .filter(|asked| is_a_free_answer(asked, answer));
                if let Some(item) = asked.and_then(Question::item) {
                    found.add(
                        item,
                        HandStep::Answer,
                        format!(
                            "Answered in own words, none of the options: \"{}\"",
                            quoted(answer)
                        ),
                        at,
                    );
                }
            }
            _ => {}
        }
    }
}

/// The steps the Items' own PRs show: a head Jarvis did not push, a merge it did not send.
fn pr_steps(found: &mut Found<'_>, state: &HudState) {
    let own = found.own;
    for &item_id in own {
        let Some((item, pr)) = state
            .items
            .get(item_id)
            .and_then(|item| Some((item, item.pr.as_ref()?)))
            .filter(|(item, _)| follow::is_own(item, None))
        else {
            continue;
        };
        let pushed = pushed_heads(item, pr);
        for seen in pr
            .heads_seen
            .iter()
            .filter(|seen| !pushed.contains(&seen.head))
        {
            found.add(
                item_id,
                HandStep::Commit,
                format!(
                    "Someone else pushed a commit to PR #{} ({})",
                    pr.number, seen.head
                ),
                &seen.at,
            );
        }
        if let Some(at) = pr.merged_by_hand_at.as_ref() {
            found.add(
                item_id,
                HandStep::Merge,
                format!("Someone else merged PR #{}", pr.number),
                at,
            );
        }
    }
}

/// The steps a person did by hand on the Items `own` of a batch of `state`, oldest first, in
/// `window`: at or after its start (the batch's `beganAt`, ms) and, with an end, at or before
/// it (a done batch's `doneAt`). The inbox is the whole inbox: it keeps every doc.
#[must_use]
pub(crate) fn steps(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    own: &BTreeSet<&ItemId>,
    window: (u64, Option<u64>),
) -> Vec<ByHand> {
    let mut found = Found {
        own,
        from: window.0,
        until: window.1,
        steps: Vec::new(),
    };
    doc_steps(&mut found, state, inbox);
    pr_steps(&mut found, state);
    let mut steps = found.steps;
    steps.sort_by_key(|step| (step.at.epoch_millis(), step.item.clone()));
    steps
}

/// Notes on `item` that a read found its PR #`number` merged (issue #154): when the PR is the
/// Item's own and Jarvis sent no merge of it ([`Pr::merge_sent`]), someone else merged it.
pub(crate) fn note_merge(item: &mut Item, number: u32, now: &Timestamp) {
    if !follow::is_own(item, None) {
        return;
    }
    if let Some(pr) = item
        .pr
        .as_mut()
        .filter(|pr| pr.number == number && !pr.merge_sent && pr.merged_by_hand_at.is_none())
    {
        pr.merged_by_hand_at = Some(now.clone());
    }
}

/// Notes on `item`'s PR the head a read found (`head12`, at `now`), unless it is the last one
/// noted: [`steps`] judges each against Jarvis's own pushes once the batch ends, as a push
/// and the read of its head can come in either order.
pub(crate) fn note_head(item: &mut Item, head12: &str, now: &Timestamp) {
    let Some(pr) = item.pr.as_mut() else { return };
    if pr.heads_seen.last().is_some_and(|seen| seen.head == head12) {
        return;
    }
    pr.heads_seen.push(SeenHead {
        head: head12.to_owned(),
        at: now.clone(),
    });
    let extra = pr.heads_seen.len().saturating_sub(Pr::SEEN_HEADS);
    pr.heads_seen.drain(..extra);
}

#[cfg(test)]
mod tests {
    use super::{Pr, QUOTE_CHARS, note_head, note_merge, quoted};
    use crate::domain::Item;
    use crate::domain::ids::Timestamp;

    fn at(text: &str) -> Timestamp {
        Timestamp::new(text).unwrap()
    }

    /// The sample Item with `opened`, its PR's opened line, or none.
    fn item(opened: Option<&str>) -> Item {
        let mut item: Item =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        item.history.clear();
        if let Some(line) = opened {
            item.history.insert(1_793_179_680_000, line.to_owned());
        }
        item
    }

    #[test]
    fn a_quote_is_one_line_and_cut_with_an_ellipsis() {
        assert_eq!(quoted("keep  the\nfooter"), "keep the footer");
        let long = "word ".repeat(60);
        let cut = quoted(&long);
        assert_eq!(cut.chars().count(), QUOTE_CHARS);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn a_head_is_noted_once_and_the_newest_are_kept() {
        let mut item = item(None);
        let now = at("2026-10-28T10:00:00.000Z");
        note_head(&mut item, "aaaaaaaaaaaa", &now);
        note_head(&mut item, "aaaaaaaaaaaa", &now);
        assert_eq!(item.pr.as_ref().unwrap().heads_seen.len(), 1);
        for k in 0..(Pr::SEEN_HEADS + 5) {
            note_head(&mut item, &format!("{k:012}"), &now);
        }
        let seen = &item.pr.as_ref().unwrap().heads_seen;
        assert_eq!(seen.len(), Pr::SEEN_HEADS);
        assert_eq!(
            seen.last().unwrap().head,
            format!("{:012}", Pr::SEEN_HEADS + 4)
        );
    }

    #[test]
    fn a_merge_is_noted_on_an_own_pr_with_no_merge_sent_and_only_once() {
        let opened = "PR #120 opened: https://github.com/acme/demo/pull/120";
        let first = at("2026-10-28T10:00:00.000Z");
        let mut own = item(Some(opened));
        note_merge(&mut own, 120, &first);
        note_merge(&mut own, 120, &at("2026-10-28T11:00:00.000Z"));
        assert_eq!(
            own.pr.as_ref().unwrap().merged_by_hand_at,
            Some(first.clone())
        );
        let mut sent = item(Some(opened));
        sent.pr.as_mut().unwrap().merge_sent = true;
        note_merge(&mut sent, 120, &first);
        assert_eq!(sent.pr.as_ref().unwrap().merged_by_hand_at, None);
        let mut other = item(Some("found PR #120 open"));
        note_merge(&mut other, 120, &first);
        assert_eq!(other.pr.as_ref().unwrap().merged_by_hand_at, None);
        let mut moved = item(Some(opened));
        note_merge(&mut moved, 121, &first);
        assert_eq!(moved.pr.as_ref().unwrap().merged_by_hand_at, None);
    }
}
