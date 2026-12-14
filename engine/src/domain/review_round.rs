//! The review round (the Review desk, Task 19a; design §5.13 and §8 item 2): the one Reviews
//! batch never ends, so its report is cut per round, not per batch.
//!
//! - **A round** ([`review_round_of`]) runs from a Reviews start card's Start to the moment no
//!   review item of that Start waits on the user. An item belongs to the round of the card
//!   that started it (`ReviewStart.card`), so a row that enters or leaves the fast lane after
//!   APPROVE n stays in its round; a later Start of it moves it to that Start's round. The
//!   batch's round is its newest one. It is derived on each read, never stored: design §8 item
//!   2 rejected a round object (and a batch per round) for one batch with counts per round.
//! - **Waits on the user** ([`waits_on_you`], the one rule): an open Question of the item, a
//!   Review card due, or a verdict still to come (Start covers the PR's head, the search still
//!   lists it, not answered, not taken over, no draft PR, no send in flight, not a lane row that
//!   approves by itself). Whatever waits on others (the
//!   author after a change request, CI, a taken-over PR's Worker, the repository's Merge step)
//!   does not hold the round open.
//! - **The round's report** ([`report`]): the outcomes of its items ([`outcome`]: the verdict
//!   the user sent, taken over, or an end before any), the bot PRs Jarvis's Merge step merged
//!   (`RequestedReview.mergedByMergeStep`), and the kept and by-rule reads the start card
//!   counted at the press (`ReviewStart.kept`, `byRule`), with its line.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::batch_report::{self, ReportOutcome};
use super::clean_up::ended;
use super::fast_lane::{approves_by_itself, in_lane};
use super::ids::{BatchId, InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::review_card;
use super::review_items::{ReviewStart, trusted_bot_login};
use super::review_start::opened;
use super::review_write::ReviewEvent;
use super::step_strip::{self, Waits};
use super::workspace::Source;
use super::{Class, HudState, Item};

/// The newest round of a Reviews batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRound {
    /// The start card whose Start opened it.
    pub card: QuestionId,
    /// When its Start was pressed.
    pub started_at: Timestamp,
    /// Its review items, in the state's order.
    pub items: Vec<ItemId>,
    /// Nothing of it waits on the user any more.
    pub ended: bool,
    /// Its items that came to an outcome ([`outcome`]): the "x" of the HUD's "x/y".
    pub ended_items: u32,
}

/// What a Reviews batch's round came to (design §5.13), on its report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RoundReport {
    /// When its Start was pressed.
    pub started_at: Timestamp,
    /// Its items the user approved.
    pub approved: u32,
    /// Its items the user asked changes of.
    pub changes_asked: u32,
    /// Its items the user commented on.
    pub commented: u32,
    /// Its items the user took over.
    pub taken_over: u32,
    /// Its items whose PR merged before the user's verdict.
    pub merged: u32,
    /// Its items that ended with no verdict: closed, withdrawn, or skipped.
    pub skipped: u32,
    /// Its trusted bots' PRs that Jarvis's Merge step merged.
    pub bot_merged: u32,
    /// The reads the start card kept at the press.
    pub kept: u32,
    /// The reads the start card counted as by rule at the press.
    pub by_rule: u32,
    /// The counts in words: "14 approved, 1 changes asked, …".
    pub line: String,
}

/// The newest round of Reviews batch `batch` of `state` (see the module head); none for any
/// other batch, and before its first Start.
#[must_use]
pub fn review_round_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) -> Option<ReviewRound> {
    state
        .workspace
        .batches
        .get(batch)
        .filter(|batch| matches!(batch.source, Source::Reviews {}))?;
    let own = || {
        state
            .items
            .iter()
            .filter(move |(_, item)| item.batch.as_ref() == Some(batch))
    };
    let newest = newest_start(state, batch)?;
    let items: Vec<(&ItemId, &Item)> = own()
        .filter(|(_, item)| start_of(item).is_some_and(|start| start.card == newest.card))
        .collect();
    let ended = !items
        .iter()
        .any(|(id, item)| waits_on_you(state, inbox, id, item));
    Some(ReviewRound {
        card: newest.card.clone(),
        started_at: newest.at.clone(),
        items: items.iter().map(|(id, _)| (*id).clone()).collect(),
        ended,
        ended_items: count(
            items
                .iter()
                .filter(|(_, item)| outcome(item).is_some())
                .count(),
        ),
    })
}

/// The Start of the newest round of `batch` in `state`: the newest `started` its items hold.
/// The archive keeps that round's items, so the round and its report stay whole.
#[must_use]
pub(crate) fn newest_start<'a>(state: &'a HudState, batch: &BatchId) -> Option<&'a ReviewStart> {
    state
        .items
        .values()
        .filter(|item| item.batch.as_ref() == Some(batch))
        .filter_map(start_of)
        .max_by(|a, b| (a.at.epoch_millis(), &a.card).cmp(&(b.at.epoch_millis(), &b.card)))
}

/// The newest round of each Reviews batch of `state` that had a Start.
#[must_use]
pub fn rounds_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> BTreeMap<BatchId, ReviewRound> {
    state
        .workspace
        .batches
        .keys()
        .filter_map(|id| Some((id.clone(), review_round_of(state, inbox, id)?)))
        .collect()
}

fn start_of(item: &Item) -> Option<&ReviewStart> {
    item.requested_review.as_ref()?.started.as_ref()
}

/// Whether review item `id` (`item`) of `state` holds its round open: it waits on the user
/// (see the module head). An ended item waits on nobody.
#[must_use]
pub fn waits_on_you(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> bool {
    let Some(review) = item.requested_review.as_ref().filter(|_| !ended(item)) else {
        return false;
    };
    let answered = review.started.as_ref().is_some_and(|start| start.answered);
    // A row between Start and its card (its quick read runs) still owes the user's verdict: an
    // end there would report a round the user has not seen yet. Only while the user can act on
    // it: a push before the verdict (Start no longer covers the head) or a row the search lost
    // would hold the round with no card to answer.
    let verdict_to_come = !answered
        && opened(item)
        && !review.unlisted
        && review.taken_over.is_none()
        && !review.draft
        && review.pending_send.is_none()
        && !(in_lane(item) && approves_by_itself(state, inbox, item));
    verdict_to_come
        || review_card::due(item)
        || step_strip::waits_on_you(state, inbox, id) != Waits::Nothing
}

/// What review item `item` came to in its round: taken over (whatever its PR did after), the
/// verdict the user sent in it, else its end before any; none while it has not.
#[must_use]
pub fn outcome(item: &Item) -> Option<ReportOutcome> {
    let review = item.requested_review.as_ref()?;
    if review.taken_over.is_some() {
        return Some(ReportOutcome::TakenOver);
    }
    let answered = review.started.as_ref().is_some_and(|start| start.answered);
    if let Some(verdict) = review.verdict.as_ref().filter(|_| answered) {
        return Some(match verdict.event {
            ReviewEvent::Approve => ReportOutcome::Approved,
            ReviewEvent::RequestChanges => ReportOutcome::ChangesAsked,
            ReviewEvent::Comment => ReportOutcome::Commented,
        });
    }
    batch_report::outcome_of(item, false)
}

/// Why a row of the round says more than its outcome: a taken-over PR that merged.
#[must_use]
pub fn reason(item: &Item, outcome: ReportOutcome) -> Option<String> {
    (outcome == ReportOutcome::TakenOver && item.class == Class::Done).then(|| "merged".to_owned())
}

/// Each item of `round` in `state` with what it came to.
#[must_use]
pub fn outcomes<'a>(
    state: &'a HudState,
    round: &ReviewRound,
) -> Vec<(&'a ItemId, &'a Item, Option<ReportOutcome>)> {
    round
        .items
        .iter()
        .filter_map(|id| state.items.get_key_value(id))
        .map(|(id, item)| (id, item, outcome(item)))
        .collect()
}

/// The report of `round` over its `each` ([`outcomes`]).
#[must_use]
pub fn report(
    round: &ReviewRound,
    each: &[(&ItemId, &Item, Option<ReportOutcome>)],
) -> RoundReport {
    let tally = |wanted: ReportOutcome| {
        count(
            each.iter()
                .filter(|(.., outcome)| *outcome == Some(wanted))
                .count(),
        )
    };
    let starts = || each.iter().filter_map(|(_, item, _)| start_of(item));
    let bot_merged = count(
        each.iter()
            .filter_map(|(_, item, _)| item.requested_review.as_ref())
            .filter(|review| {
                review.merged_by_merge_step
                    && review.taken_over.is_none()
                    && trusted_bot_login(review).is_some()
            })
            .count(),
    );
    let mut report = RoundReport {
        started_at: round.started_at.clone(),
        approved: tally(ReportOutcome::Approved),
        changes_asked: tally(ReportOutcome::ChangesAsked),
        commented: tally(ReportOutcome::Commented),
        taken_over: tally(ReportOutcome::TakenOver),
        merged: tally(ReportOutcome::Merged),
        skipped: tally(ReportOutcome::Skipped),
        bot_merged,
        kept: count(starts().filter(|start| start.kept).count()),
        by_rule: count(starts().filter(|start| start.by_rule).count()),
        line: String::new(),
    };
    report.line = line(&report);
    report
}

/// The round's counts in words, each count with none left out.
fn line(report: &RoundReport) -> String {
    let mut parts: Vec<String> = [
        (report.approved, "approved"),
        (report.changes_asked, "changes asked"),
        (report.commented, "commented"),
        (report.taken_over, "taken over"),
        (report.merged, "merged"),
        (report.skipped, "skipped"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, word)| format!("{n} {word}"))
    .collect();
    match report.bot_merged {
        0 => {}
        1 => parts.push("1 bot PR merged by its repository's Merge step".to_owned()),
        n => parts.push(format!(
            "{n} bot PRs merged by their repository's Merge step"
        )),
    }
    if parts.is_empty() {
        "nothing reviewed".to_owned()
    } else {
        parts.join(", ")
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
