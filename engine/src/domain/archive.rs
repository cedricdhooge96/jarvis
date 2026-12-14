//! The archive of ended work (bounded resources, Task 5; spec §5 PR): 30 days after its newest
//! line, work that ended leaves the live state, so a long-running Jarvis's `store.json` and
//! snapshot stay small. The store writes it first to `archive/archive.jsonl`
//! (`store::archive`); only then does the same commit take it out of the state.
//!
//! - **What is due** ([`due`]): a **done batch** that moves whole, or a **loose** Item that
//!   moves alone, as does an ended review item of the open Reviews batch whose PR ended on
//!   GitHub (the Review desk, Task 19a: that batch never ends, so it never moves whole),
//!   unless it belongs to the batch's newest round (its Start card is the newest one): the
//!   round and its report are derived from the items, so they stay until a newer Start.
//!   An Item is ready when it is over for good ([`clean_up::over`], Task 4's one
//!   predicate: it ended (Done, Skipped or left blocked), has no live Worker, is not in its
//!   clean up step, and each record of it has its `cleaned_at`), and
//!   - no record of it has a `kept_at` (a kept worktree stays visible),
//!   - its own Worker does not have `start_unconfirmed` (its worktree is the sweep's, which
//!     must still see the Item), and
//!   - no open Question names it (a card the user never answered is never deleted silently),
//!     and
//!   - no work of it waits in the pause or the usage hold (`Paused.held`, `UsageHeld.held`):
//!     held work is handed out later, never lost silently.
//!
//!   A batch is due when it is done, every Item of it is ready, no open card of the batch
//!   itself (its start or rate card, `batch_remove::goes_with`, that no inbox doc answered)
//!   stays, and its newest line is
//!   [`ARCHIVE_DAYS`] old: the newest history line of its Items, or its `doneAt` when that is
//!   newer. An Item that moves alone is due when it is ready and its own newest line is that old. An Item
//!   with no history line has no age, and stays. A batch that is not done (open, booting or
//!   closed: its Remove is the user's) never moves.
//! - **What moves** ([`entries`], [`take_out`]): the batch, its [`BatchReport`] (derived at the
//!   moment, so the HUD's report row ends with the batch) and its Items whole, or the loose
//!   Items; and out of the state, through the cut a batch's Remove makes
//!   ([`batch_remove::drop_items`]): the batch, its Items, their Questions, the cards of the
//!   batch, the inbox docs of those cards and what waits on them. The records of the Items
//!   (`sessionLogs`) stay: they have their own clock (`log_purge`). `workspace.questionIds` and
//!   `batchIds` stay too, so no id comes back.
//!
//! Pure: no I/O. The Board commit names [`due`] in its `Patch`; the store does the rest.

use std::collections::{BTreeMap, BTreeSet};

use super::batch_remove;
use super::batch_report::{self, BatchReport};
use super::clean_up;
use super::ids::{BatchId, InboxId, ItemId, QuestionId};
use super::inbox::InboxDoc;
use super::review_round;
use super::workspace::{BatchState, Source};
use super::{Batch, HudState, Item, Timestamp};

/// How many days after its newest line ended work moves to the archive.
pub(crate) const ARCHIVE_DAYS: u64 = 30;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// What moves to the archive: each batch whole (its Items go with it), and the loose Items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Due {
    /// The done batches.
    pub batches: Vec<BatchId>,
    /// The Items that move alone: loose ones, and the ended review items of the open Reviews
    /// batch. An Item of a due batch is not listed here.
    pub items: Vec<ItemId>,
}

impl Due {
    /// Whether nothing is due.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.batches.is_empty() && self.items.is_empty()
    }

    /// Adds what `other` names.
    pub(crate) fn extend(&mut self, other: Self) {
        self.batches.extend(other.batches);
        self.items.extend(other.items);
    }
}

/// What the store writes as one archive line: a batch with its report and its Items, or the
/// Items that move alone.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    /// The batch and its report; none for Items that move alone.
    pub batch: Option<(Batch, BatchReport)>,
    /// The Items, in the state's order.
    pub items: Vec<(ItemId, Item)>,
}

impl Entry {
    /// The part of the due set this entry holds.
    #[must_use]
    pub(crate) fn due(&self) -> Due {
        match &self.batch {
            Some((batch, _)) => Due {
                batches: vec![batch.id.clone()],
                items: Vec::new(),
            },
            None => Due {
                batches: Vec::new(),
                items: self.items.iter().map(|(id, _)| id.clone()).collect(),
            },
        }
    }
}

/// The work of `state` that is due at `now` (see the module head), a card judged open or
/// answered by `inbox`.
#[must_use]
pub(crate) fn due(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, now: &Timestamp) -> Due {
    let Ok(now_ms) = u64::try_from(now.epoch_millis()) else {
        return Due::default();
    };
    let cutoff = now_ms.saturating_sub(ARCHIVE_DAYS * DAY_MS);
    let old = |newest: Option<u64>| newest.is_some_and(|at| at <= cutoff);
    let mut due = Due::default();
    for batch in state.workspace.batches.values() {
        if batch.state != BatchState::Done {
            continue;
        }
        let own: Vec<(&ItemId, &Item)> = state
            .items
            .iter()
            .filter(|(_, item)| item.batch.as_ref() == Some(&batch.id))
            .collect();
        if !own.iter().all(|(id, item)| ready(state, id, item)) {
            continue;
        }
        // A card of the batch itself (its start or rate card) is open: the move would delete
        // it with the batch (final review I2). An answered one goes with it, as at a Remove.
        let items: BTreeSet<ItemId> = own.iter().map(|(id, _)| (*id).clone()).collect();
        if state.questions.iter().any(|(id, question)| {
            batch_remove::goes_with(id, question, &batch.id, &items)
                && !super::hold::answered(id, question, inbox)
        }) {
            continue;
        }
        let done = batch
            .done_at
            .as_ref()
            .and_then(|at| u64::try_from(at.epoch_millis()).ok());
        let newest = own
            .iter()
            .filter_map(|(_, item)| newest_line(item))
            .chain(done)
            .max();
        if old(newest) {
            due.batches.push(batch.id.clone());
        }
    }
    let newest_rounds: BTreeMap<&BatchId, &QuestionId> = state
        .workspace
        .batches
        .keys()
        .filter_map(|batch| Some((batch, &review_round::newest_start(state, batch)?.card)))
        .collect();
    for (id, item) in &state.items {
        if moves_alone(state, item)
            && !in_newest_round(item, &newest_rounds)
            && ready(state, id, item)
            && old(newest_line(item))
        {
            due.items.push(id.clone());
        }
    }
    due
}

/// Whether `item` of `state` moves alone, not with its batch: a loose Item, or a review item
/// of an open Reviews batch whose PR ended on GitHub. That batch never ends by itself, so
/// without this its ended review items would grow the store and the snapshot without end (the
/// Review desk, Task 19a); one the user skipped on a PR that still asks for the review stays,
/// as the next search would make it a new item.
fn moves_alone(state: &HudState, item: &Item) -> bool {
    match &item.batch {
        None => true,
        Some(batch) => {
            item.requested_review
                .as_ref()
                .is_some_and(|review| review.pr_ended)
                && state.workspace.batches.get(batch).is_some_and(|batch| {
                    batch.is_live() && matches!(batch.source, Source::Reviews {})
                })
        }
    }
}

/// Whether review item `item` belongs to its batch's newest round (`newest_rounds`, each
/// batch's newest Start card): the round and its report are derived from the items in the
/// state, so the archive keeps them until a newer Start, or the report would shrink or fall
/// back to an older round.
fn in_newest_round(item: &Item, newest_rounds: &BTreeMap<&BatchId, &QuestionId>) -> bool {
    let started = item
        .requested_review
        .as_ref()
        .and_then(|review| review.started.as_ref());
    item.batch
        .as_ref()
        .and_then(|batch| newest_rounds.get(batch))
        .zip(started)
        .is_some_and(|(newest, started)| **newest == started.card)
}

/// The key of Item `item`'s newest history line, in epoch milliseconds.
fn newest_line(item: &Item) -> Option<u64> {
    item.history.keys().next_back().copied()
}

/// Whether Item `id` may move: see the module head.
fn ready(state: &HudState, id: &ItemId, item: &Item) -> bool {
    clean_up::over(&state.session_logs, id, item)
        && !state
            .session_logs
            .iter()
            .any(|record| record.item == *id && record.kept_at.is_some())
        && !item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.start_unconfirmed)
        && !state
            .questions
            .values()
            .any(|question| question.item() == Some(id))
        && !holds_work_of(state, id)
}

/// Whether the pause or the usage hold holds work of Item `id` (final review I3): it is handed
/// out later, so the Item must still be there.
fn holds_work_of(state: &HudState, id: &ItemId) -> bool {
    let workspace = &state.workspace;
    workspace
        .paused
        .iter()
        .flat_map(|paused| &paused.held)
        .chain(&workspace.usage_held.held)
        .any(|work| work.item() == Some(id))
}

/// The archive lines of `due` on `state`, one per batch, then one for the loose Items (none when
/// there are none), each batch's report derived on `state` with the whole `inbox`.
#[must_use]
pub(crate) fn entries(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    due: &Due,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    for id in &due.batches {
        let Some(batch) = state.workspace.batches.get(id) else {
            continue;
        };
        let items = state
            .items
            .iter()
            .filter(|(_, item)| item.batch.as_ref() == Some(id))
            .map(|(item, row)| (item.clone(), row.clone()))
            .collect();
        entries.push(Entry {
            batch: Some((
                batch.clone(),
                batch_report::report(state, inbox, batch, None),
            )),
            items,
        });
    }
    let loose: Vec<(ItemId, Item)> = state
        .items
        .iter()
        .filter(|(id, _)| due.items.contains(id))
        .map(|(id, item)| (id.clone(), item.clone()))
        .collect();
    if !loose.is_empty() {
        entries.push(Entry {
            batch: None,
            items: loose,
        });
    }
    entries
}

/// Takes `due` out of `state` (see the module head), and returns the inbox docs of `inbox` that
/// go with it, for the caller to delete. The caller wrote [`entries`] first.
#[must_use]
pub(crate) fn take_out(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    due: &Due,
) -> BTreeSet<InboxId> {
    let mut dropped = BTreeSet::new();
    for batch in &due.batches {
        let (next, docs) = batch_remove::removed(state, inbox, batch);
        *state = next;
        dropped.extend(docs);
    }
    let items: BTreeSet<ItemId> = state
        .items
        .iter()
        .filter(|(id, _)| due.items.contains(id))
        .map(|(id, _)| id.clone())
        .collect();
    if !items.is_empty() {
        let questions: BTreeSet<_> = state
            .questions
            .iter()
            .filter(|(_, question)| question.item().is_some_and(|id| items.contains(id)))
            .map(|(id, _)| id.clone())
            .collect();
        batch_remove::drop_items(state, &items, &questions);
    }
    dropped
}

/// What the tests of the archive, the store's and the rules' share.
#[cfg(test)]
pub(crate) mod examples {
    use super::*;
    use crate::domain::log_purge::SessionLogs;

    pub(crate) const DAY: i64 = 24 * 60 * 60 * 1000;
    /// 2026-11-01T00:00:00Z.
    pub(crate) const THEN: i64 = 1_793_491_200_000;

    pub(crate) fn id(text: &str) -> ItemId {
        ItemId::new(text).unwrap()
    }

    pub(crate) fn now_after(days: i64) -> Timestamp {
        Timestamp::from_epoch_millis(THEN + days * DAY)
    }

    /// An Item of `class` in `batch` whose newest line is at `THEN`.
    pub(crate) fn item(n: u32, class: &str, batch: Option<&str>) -> Item {
        let mut item = crate::domain::carry::examples::item("acme/demo", n, class);
        item.batch = batch.map(|id| BatchId::new(id).unwrap());
        item.history.insert(
            u64::try_from(THEN - 1000).unwrap(),
            "an older line".to_owned(),
        );
        item.history
            .insert(u64::try_from(THEN).unwrap(), "the newest line".to_owned());
        item
    }

    pub(crate) fn record(item: &str, cleaned: bool) -> SessionLogs {
        serde_json::from_value(serde_json::json!({
            "item": item, "repo": "acme/demo", "name": "gh-1", "sessions": ["s1"],
            "cleanedAt": cleaned.then_some(1_u64)
        }))
        .unwrap()
    }

    /// A done batch `b1` whose Items #1 (done) and #2 (skipped) ended, each cleaned up.
    pub(crate) fn done_batch() -> HudState {
        let mut state = HudState::default();
        state
            .items
            .insert(id("acme-demo-1"), item(1, "done", Some("b1")));
        state
            .items
            .insert(id("acme-demo-2"), item(2, "skipped", Some("b1")));
        state.session_logs = vec![record("acme-demo-1", true), record("acme-demo-2", true)];
        let mut batch: Batch =
            serde_json::from_str(include_str!("../../../fixtures/samples/batch.json")).unwrap();
        batch.state = BatchState::Done;
        batch.done_at = Some(Timestamp::from_epoch_millis(THEN));
        state.workspace.batches.insert(batch.id.clone(), batch);
        state
    }

    pub(crate) fn batch_id() -> BatchId {
        BatchId::new("b1").unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::examples::{DAY, THEN, batch_id, done_batch, id, item, now_after, record};
    use super::*;
    use crate::domain::item::{Worker, WorkerState};

    /// A batch that ended moves whole once its newest line is 30 days old, and not a day before.
    #[test]
    fn a_done_batch_moves_whole_after_thirty_days() {
        let state = done_batch();
        assert_eq!(
            due(&state, &BTreeMap::new(), &now_after(29)),
            Due::default()
        );
        let late = due(&state, &BTreeMap::new(), &now_after(30));
        assert_eq!(
            late,
            Due {
                batches: vec![batch_id()],
                items: Vec::new()
            }
        );

        let mut next = state.clone();
        let dropped = take_out(&mut next, &BTreeMap::new(), &late);
        assert!(dropped.is_empty());
        assert!(next.items.is_empty(), "both Items went with the batch");
        assert!(next.workspace.batches.is_empty(), "the batch went");
        assert_eq!(
            next.session_logs.len(),
            2,
            "the records have their own clock"
        );
    }

    /// One Item that is not over keeps the whole batch: a live Worker, a clean up that did not
    /// land, an Item that did not end, an open Question and an unconfirmed start.
    #[test]
    fn a_batch_with_one_item_still_running_stays() {
        let late = now_after(60);
        let blocked = |change: &dyn Fn(&mut HudState)| {
            let mut state = done_batch();
            change(&mut state);
            assert_eq!(due(&state, &BTreeMap::new(), &late), Due::default());
        };
        blocked(&|state| {
            state.items[&id("acme-demo-2")].worker = Some(Worker::new(WorkerState::Working, None));
        });
        blocked(&|state| state.session_logs[1].cleaned_at = None);
        blocked(&|state| state.items[&id("acme-demo-2")].class = crate::domain::Class::InReview);
        blocked(&|state| {
            // A card the user never answered is never deleted silently.
            let card = crate::domain::carry::examples::question(Some("acme-demo-2"));
            state.questions.insert(
                crate::domain::QuestionId::new("acme-demo-2-1").unwrap(),
                card,
            );
        });
        blocked(&|state| {
            let mut worker = Worker::new(WorkerState::Failed, None);
            worker.start_unconfirmed = true;
            state.items[&id("acme-demo-2")].worker = Some(worker);
        });
        // An open batch never moves, whatever its Items; nor does a closed one.
        for not_done in [BatchState::Open, BatchState::Closed] {
            blocked(&|state| state.workspace.batches[&batch_id()].state = not_done);
        }
        // A batch that is only ready now: the one Item that ended last sets its age.
        let mut fresh = done_batch();
        fresh.items[&id("acme-demo-2")]
            .history
            .insert(u64::try_from(THEN + 20 * DAY).unwrap(), "later".to_owned());
        assert_eq!(
            due(&fresh, &BTreeMap::new(), &now_after(40)),
            Due::default()
        );
        assert_eq!(
            due(&fresh, &BTreeMap::new(), &now_after(50)).batches,
            [batch_id()]
        );
    }

    /// An open card of the batch itself (its start or rate card, `<batch>-<k>`) keeps the batch:
    /// the move would delete it with the batch (final review I2).
    #[test]
    fn an_open_card_of_the_batch_keeps_it() {
        let mut state = done_batch();
        state.questions.insert(
            crate::domain::QuestionId::new("b1-3").unwrap(),
            crate::domain::carry::examples::question(None),
        );
        assert_eq!(
            due(&state, &BTreeMap::new(), &now_after(60)),
            Due::default()
        );

        let mut rate = done_batch();
        rate.questions.insert(
            crate::domain::QuestionId::new("b1-rate-2").unwrap(),
            crate::domain::carry::examples::question(None),
        );
        assert_eq!(due(&rate, &BTreeMap::new(), &now_after(60)), Due::default());

        // A card the user answered goes with the batch, as at its Remove.
        let asked = state.questions[&crate::domain::QuestionId::new("b1-3").unwrap()]
            .asked_at()
            .clone();
        let answer: InboxDoc = serde_json::from_value(serde_json::json!({
            "kind": "answer", "question": "b1-3", "questionAskedAt": asked,
            "answer": "Yes", "clarify": false, "attachments": [],
            "at": "2026-10-01T00:01:00.000Z", "doneAt": "2026-10-01T00:01:01.000Z",
            "note": null}))
        .unwrap();
        let answered = BTreeMap::from([(InboxId::new("1793534400000-answer-a1").unwrap(), answer)]);
        assert_eq!(due(&state, &answered, &now_after(60)).batches, [batch_id()]);
    }

    /// Work the pause or the usage hold holds for an Item keeps it, and its batch: the move
    /// would lose the work silently (final review I3).
    #[test]
    fn held_work_keeps_its_item() {
        let held = || {
            vec![crate::domain::rules::Work::StopQa {
                item: id("acme-demo-2"),
                target: crate::domain::qa_port::QaFor::Item,
            }]
        };
        let mut paused = done_batch();
        paused.workspace.paused = Some(crate::domain::workspace::Paused {
            at: now_after(1),
            held: held(),
            before: BTreeMap::new(),
        });
        assert_eq!(
            due(&paused, &BTreeMap::new(), &now_after(60)),
            Due::default()
        );

        let mut usage = done_batch();
        usage.workspace.usage_held.held = held();
        assert_eq!(
            due(&usage, &BTreeMap::new(), &now_after(60)),
            Due::default()
        );

        let mut loose = done_batch();
        loose.items.insert(id("acme-demo-3"), item(3, "done", None));
        loose.session_logs.push(record("acme-demo-3", true));
        loose.workspace.usage_held.held = vec![crate::domain::rules::Work::StopQa {
            item: id("acme-demo-3"),
            target: crate::domain::qa_port::QaFor::Item,
        }];
        assert_eq!(
            due(&loose, &BTreeMap::new(), &now_after(60)).items,
            Vec::<ItemId>::new()
        );
    }

    /// A loose Item that ended moves alone, and one that has not ended stays.
    #[test]
    fn a_loose_ended_item_moves_alone() {
        let mut state = done_batch();
        state.items.insert(id("acme-demo-3"), item(3, "done", None));
        state.items.insert(id("acme-demo-4"), item(4, "todo", None));
        state.session_logs.push(record("acme-demo-3", true));
        // The batch is open: only the loose Item is due.
        state.workspace.batches[&batch_id()].state = BatchState::Open;
        let late = due(&state, &BTreeMap::new(), &now_after(31));
        assert_eq!(
            late,
            Due {
                batches: Vec::new(),
                items: vec![id("acme-demo-3")]
            }
        );

        let mut next = state.clone();
        let _ = take_out(&mut next, &BTreeMap::new(), &late);
        let left: Vec<_> = next.items.keys().map(ItemId::as_str).collect();
        assert_eq!(left, ["acme-demo-1", "acme-demo-2", "acme-demo-4"]);
        assert!(next.workspace.batches.contains_key(&batch_id()));

        // An Item that left blocked ended too; one with no line has no age.
        state.items[&id("acme-demo-4")].left_blocked = true;
        assert_eq!(due(&state, &BTreeMap::new(), &now_after(31)).items.len(), 2);
        state.items[&id("acme-demo-3")].history.clear();
        assert_eq!(
            due(&state, &BTreeMap::new(), &now_after(31)).items,
            [id("acme-demo-4")]
        );
    }

    /// A kept worktree keeps its Item (and its batch): it stays visible.
    #[test]
    fn a_kept_worktree_keeps_its_item() {
        let mut state = done_batch();
        state.items.insert(id("acme-demo-3"), item(3, "done", None));
        let mut kept = record("acme-demo-3", false);
        kept.kept_at = Some(5);
        state.session_logs.push(kept);
        assert_eq!(
            due(&state, &BTreeMap::new(), &now_after(90)).items,
            Vec::<ItemId>::new()
        );
        // A kept record that is also cleaned up (a second record landed) still blocks.
        state.session_logs[2].cleaned_at = Some(6);
        assert_eq!(
            due(&state, &BTreeMap::new(), &now_after(90)).items,
            Vec::<ItemId>::new()
        );

        let mut in_batch = done_batch();
        let mut kept = record("acme-demo-2", false);
        kept.kept_at = Some(5);
        in_batch.session_logs[1] = kept;
        assert_eq!(
            due(&in_batch, &BTreeMap::new(), &now_after(90)),
            Due::default()
        );
    }
}
