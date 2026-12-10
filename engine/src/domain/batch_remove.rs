//! A closed batch's Remove (issue #14): a `batchSettings` doc with `remove`, taken only for a
//! closed batch ([`NOT_CLOSED`]; a closed batch takes nothing else, [`ONLY_REMOVE`]).
//!
//! It deletes, from the store and so from the HUD ([`removed`]): the batch from
//! `workspace.batches`; each Item that stays in it (`item.batch` is its id: an ended one, or one
//! a close kept, `dropQuestions`); every Question of those Items and every card of the batch
//! (`<batch>-<k>`, `<batch>-rate-<k>`, a `start` card naming it); the batch's inbox docs (its
//! `newBatch`, its `batchSettings` docs, the Remove itself included, and each answer, dismiss,
//! approval or plan answer to a Question it deletes or to one of the batch's cards); the batch's
//! keys of `workspace.questionIds`, the work the pause or the usage hold keeps for those Items, the
//! entries of another batch's `elsewhere` list and the seed's mark. Its report is derived from
//! the batch on each snapshot, so it goes with it. `workspace.batchIds` stays: a new batch never
//! takes the old id, and so no card id of it comes back.
//!
//! A Remove never writes to GitHub and sends no work. While an Item it would delete keeps a
//! worktree (a live Worker, or a session record whose clean up never landed: `log_purge`'s clock
//! never started) it is refused ([`refusal`], "#123 keeps a worktree: clean it up first") and
//! nothing changes: without its Item the record would be dropped and the worktree left behind
//! with no clean up. A record whose clean up landed keeps its own clock and outlives the Item,
//! as `log_purge` says. A record with no landed session of an Item that ended (a failed or
//! taken-back start's, left to the sweep: Ruling R7 of bounded resources) does not refuse it:
//! the record stays, and `clean_up::leftovers` lists it.
//!
//! Pure: no I/O.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::clean_up;
use super::dispatch::who;
use super::ids::{BatchId, InboxId, ItemId, QuestionId};
use super::inbox::InboxDoc;
use super::item::{Item, has_live_worker};
use super::question::Question;

/// The note of a Remove of a batch that is not closed.
pub(crate) const NOT_CLOSED: &str = "close the batch first: only a closed batch is removed";

/// The note of any other change of a closed batch.
pub(crate) const ONLY_REMOVE: &str = "the batch is closed: it takes only remove";

/// The end of the refusal's note after the Item that keeps a worktree (`#123`).
pub(crate) const KEEPS_A_WORKTREE_END: &str = " keeps a worktree: clean it up first";

/// Why batch `batch` of `state` may not be removed: the Items it would delete that keep a
/// worktree, named as a card names them ("#123 keeps a worktree: clean it up first"; "#123, #140
/// keep a worktree: clean them up first"); `None` when it may.
#[must_use]
pub(crate) fn refusal(state: &HudState, batch: &BatchId) -> Option<String> {
    let keeping: Vec<String> = state
        .items
        .iter()
        .filter(|(_, item)| item.batch.as_ref() == Some(batch))
        .filter(|(id, item)| keeps_a_worktree(state, id, item))
        .map(|(_, item)| who(item))
        .collect();
    match keeping.as_slice() {
        [] => None,
        [one] => Some(format!("{one}{KEEPS_A_WORKTREE_END}")),
        many => Some(format!(
            "{} keep a worktree: clean them up first",
            many.join(", ")
        )),
    }
}

/// Whether Item `id` keeps a worktree: a live Worker, or a session record of it whose clean up
/// never landed (its clock never started, `log_purge`). A record with no landed session of an
/// Item that ended (a failed or taken-back start's, which the rules leave to the sweep: Ruling
/// R7 of bounded resources) does not hold the Remove: it stays, and `clean_up::leftovers` still
/// lists it.
fn keeps_a_worktree(state: &HudState, id: &ItemId, item: &Item) -> bool {
    // A running deep review may still make its worktree: its outcome must find the item to
    // clean it up.
    has_live_worker(item)
        || super::deep_review::runs(item)
        || state.session_logs.iter().any(|record| {
            record.item == *id
                && record.cleaned_at.is_none()
                && !(record.sessions.is_empty() && clean_up::ended(item))
        })
}

/// Whether `id` is one of batch `batch`'s own cards: `<batch>-<k>` or `<batch>-rate-<k>`. No
/// Item's id is of a batch's form, so no Item's Question is one.
fn is_card_of(id: &str, batch: &BatchId) -> bool {
    id.strip_prefix(batch.as_str())
        .and_then(|rest| rest.strip_prefix('-'))
        .map(|rest| {
            rest.strip_prefix("rate-")
                .or_else(|| rest.strip_prefix("approve-"))
                .unwrap_or(rest)
        })
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `question` (`id`) goes with batch `batch` and the Items `items`: one of the batch's
/// cards, a start card naming it, or a Question of one of the Items. The archive reads it too
/// (`archive::due`): a batch with such an open card does not move.
pub(crate) fn goes_with(
    id: &QuestionId,
    question: &Question,
    batch: &BatchId,
    items: &BTreeSet<ItemId>,
) -> bool {
    is_card_of(id.as_str(), batch)
        || matches!(question, Question::Start { batch: Some(of), .. } if of == batch)
        || question.item().is_some_and(|item| items.contains(item))
}

/// `state` without batch `batch` and all that goes with it (see the module head), and the inbox
/// docs of `inbox` it deletes. The caller checks [`refusal`] first.
#[must_use]
pub(crate) fn removed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) -> (HudState, BTreeSet<InboxId>) {
    let mut next = state.clone();
    let items: BTreeSet<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| item.batch.as_ref() == Some(batch))
        .map(|(id, _)| id.clone())
        .collect();
    let questions: BTreeSet<QuestionId> = next
        .questions
        .iter()
        .filter(|(id, question)| goes_with(id, question, batch, &items))
        .map(|(id, _)| id.clone())
        .collect();
    next.workspace.batches.shift_remove(batch);
    // Its cards' ids are never asked again (`batchIds` keeps the batch's id from coming back).
    next.workspace
        .question_ids
        .retain(|prefix, _| prefix.strip_suffix("-rate").unwrap_or(prefix) != batch.as_str());
    drop_items(&mut next, &items, &questions);
    let dropped: BTreeSet<InboxId> = inbox
        .iter()
        .filter(|(_, doc)| names(doc, batch, &questions))
        .map(|(id, _)| id.clone())
        .collect();
    if let Some(mark) = next.seeded.as_mut() {
        mark.batches.remove(batch);
        mark.inbox.retain(|id| !dropped.contains(id));
    }
    (next, dropped)
}

/// Takes the Items `items` and the Questions `questions` out of `next`, and what waits on them:
/// each other batch's `elsewhere` entry, the work the pause or the usage hold keeps for them and
/// the seed's marks. `workspace.questionIds` stays, so no Question id of an Item comes back. The
/// one cut of a batch's Remove ([`removed`]) and of the archive (`archive::take_out`).
pub(crate) fn drop_items(
    next: &mut HudState,
    items: &BTreeSet<ItemId>,
    questions: &BTreeSet<QuestionId>,
) {
    next.items.retain(|id, _| !items.contains(id));
    next.questions.retain(|id, _| !questions.contains(id));
    for other in next.workspace.batches.values_mut() {
        other.elsewhere.retain(|id, _| !items.contains(id));
    }
    let held_for = |work: &super::rules::Work| work.item().is_some_and(|id| items.contains(id));
    if let Some(paused) = next.workspace.paused.as_mut() {
        paused.held.retain(|work| !held_for(work));
        paused.before.retain(|id, _| !items.contains(id));
    }
    let usage = &mut next.workspace.usage_held;
    usage.held.retain(|work| !held_for(work));
    usage.before.retain(|id, _| !items.contains(id));
    if let Some(mark) = next.seeded.as_mut() {
        mark.items.retain(|id| !items.contains(id));
        mark.questions.retain(|id| !questions.contains(id));
    }
}

/// Whether the inbox doc `doc` goes with batch `batch`: its `newBatch`, a `batchSettings` doc of
/// it, or a reply to one of `questions` or to one of its cards.
fn names(doc: &InboxDoc, batch: &BatchId, questions: &BTreeSet<QuestionId>) -> bool {
    match doc {
        InboxDoc::NewBatch { batch: made, .. } => made.as_ref() == Some(batch),
        InboxDoc::BatchSettings { batch: of, .. } => of == batch,
        InboxDoc::Request { .. } => false,
        other => other
            .question()
            .is_some_and(|id| questions.contains(id) || is_card_of(id.as_str(), batch)),
    }
}

#[cfg(test)]
mod tests {
    use super::is_card_of;
    use crate::domain::ids::BatchId;

    #[test]
    fn a_batchs_cards_are_its_start_and_rate_cards() {
        let b1 = BatchId::new("b1").unwrap();
        for card in ["b1-1", "b1-12", "b1-rate-3"] {
            assert!(is_card_of(card, &b1), "{card}");
        }
        for other in [
            "b12-1",
            "b1",
            "b1-",
            "b1-rate-",
            "b1-x",
            "acme-b1-1",
            "b2-rate-1",
        ] {
            assert!(!is_card_of(other, &b1), "{other}");
        }
    }
}
