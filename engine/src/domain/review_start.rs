//! The Reviews start card (the Review desk, Task 6a): the Reviews batch's `start` Question,
//! one row per review item that waits on the user ([`rows`]). No token is spent and nothing
//! connects before Start lists an item at its head ([`opened`]): a review item is never rated,
//! asks no rate card, reads no Setup, clones nothing and starts no Worker unless taken over.
//!
//! The card is not a sprint batch's card. Its rows are reads, not Worker starts
//! (`StartRow.review`). A new row (a PR no answered card listed in its request round,
//! `RequestedReview.listed_at`) asks a card over every row ([`card`]); a push alone asks none,
//! so a rebase after Not now rings nothing: its row joins the open card in place, or waits for
//! the next card. Its Not now and a row left out at Start leave the item where it was: no
//! left-out line, no skip, and the next card lists it again. The first card rings one
//! `notify`; one that replaces an open card rings none. The batch never ends, so an answered
//! card goes once a new card is asked or answered: its facts live on the items, and only the
//! first Start's card stays, which `start_card::passed` reads. Each row says how Start reads its
//! PR ([`read_of`], `StartRow.read`), and the card names the repositories whose Send review step
//! is Automatic as its own fact (`StartAutomatic`), which Start reads back for each row.

use std::collections::BTreeMap;

use super::fast_lane::step_is_automatic;
use super::flow::named_flow;
use super::flow_step::BuiltInStep;
use super::quick_read;
use super::review_items::{ReviewListing, ReviewStart, is_review_item};
use super::review_write::ReviewEvent;
use super::start_card::{self, Admission, CardExtra, GateStep};
use super::{
    Class, HudState, InboxDoc, InboxId, Item, ItemId, Question, QuestionId, RepoName, Source,
    StartAutomatic, StartRead, StartRow, Timestamp,
};

#[must_use]
pub(crate) fn is_reviews(state: &HudState) -> bool {
    state
        .workspace
        .live()
        .is_some_and(|batch| batch.source == Source::Reviews {})
}

/// Whether Start listed review item `item` at its current head and request round: the one
/// test before any read, Setup read, clone, approval or merge of it. False for any other Item.
#[must_use]
pub(crate) fn opened(item: &Item) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review
            .started
            .as_ref()
            .is_some_and(|start| start.head == review.head && start.request == review.request)
    })
}

/// Whether the user answered the round Start opened `item` at (its head and request round):
/// its Review card, or a review on GitHub. A new request round at the same head is a new
/// round, unanswered until its own card; the desk reads this, never the verdict's commit.
#[must_use]
pub(crate) fn round_answered(item: &Item) -> bool {
    opened(item)
        && item
            .requested_review
            .as_ref()
            .and_then(|review| review.started.as_ref())
            .is_some_and(|start| start.answered)
}

/// Whether `item` counts for its repository's connect: any Item but a review item Start has not
/// opened. An opened one's repository is connected by `review_connect::steps`.
#[must_use]
pub(crate) fn may_connect(item: &Item) -> bool {
    !is_review_item(item) || opened(item)
}

/// Whether the dispatch may start a Worker for `item`: never for a review item that is not
/// taken over, as Jarvis never pushes to a teammate's PR.
#[must_use]
pub(crate) fn may_start_a_worker(item: &Item) -> bool {
    item.requested_review
        .as_ref()
        .is_none_or(|review| review.taken_over.is_some())
}

/// Where a review item of the Reviews batch stands with its cards: admitted while Start opened
/// it, else waiting for a card. Never left out: a card that did not start it lists it again.
/// None for an Item that is no review item, or a batch that is not the Reviews batch.
#[must_use]
pub(crate) fn admission(state: &HudState, item: &Item) -> Option<Admission> {
    (is_reviews(state) && is_review_item(item)).then(|| {
        if opened(item) {
            Admission::Admitted
        } else {
            Admission::WaitsForAGate
        }
    })
}

/// Whether review item `item` of `batch` waits on the user for a card's row: open (no draft,
/// not ended), not taken over, and never started, asked again (a new request round), at a
/// new head, unless the user's verdict asked for changes (§7.1: then the author's new request
/// is what asks the user again, not a push alone), or its quick read of the head failed and
/// the user has not answered the round (the next card's Start is its retry,
/// `quick_read::read_of_head`).
fn wants_a_row(item: &Item, batch: &super::BatchId) -> bool {
    let Some(review) = item.requested_review.as_ref() else {
        return false;
    };
    let waits = match &review.started {
        None => true,
        Some(start) if start.request != review.request => true,
        Some(start) if start.head != review.head => !review
            .verdict
            .as_ref()
            .is_some_and(|verdict| verdict.event == ReviewEvent::RequestChanges),
        // A failed read's row retries the read, but a round the user answered (on its card or
        // on GitHub) needs no retry: its Start would only ask a second card of the round.
        Some(start) => super::quick_read::failed_at_head(review) && !start.answered,
    };
    item.batch.as_ref() == Some(batch)
        && !review.draft
        && !matches!(item.class, Class::Done | Class::Skipped)
        && review.taken_over.is_none()
        && waits
}

/// How Start reads review item `item`'s PR at `now`: the read of its head kept, else a read by
/// rule, else a new quick read. The one rule of the row's Read column, the note's counts and
/// the Start record's `kept` and `by_rule`.
#[must_use]
pub(crate) fn read_of(item: &Item, now: &Timestamp) -> StartRead {
    if quick_read::kept(item) {
        StartRead::Kept
    } else if quick_read::by_rule(item, now).is_some() {
        StartRead::ByRule
    } else {
        StartRead::New
    }
}

/// No Tier, machine or flow choice: Start reads the PR and starts no Worker, and a review item
/// may take no other flow than Review request.
fn row(id: &ItemId, item: &Item, now: &Timestamp) -> StartRow {
    StartRow {
        item: id.clone(),
        title: item.title.clone(),
        flow: named_flow(item),
        flows: Vec::new(),
        tier: None,
        host: None,
        size: None,
        risk: None,
        question_first: false,
        in_batch: None,
        follows: None,
        resumes: false,
        starts_now: false,
        waits: None,
        usage_above: None,
        assigned_to: Vec::new(),
        review: true,
        read: Some(read_of(item, now)),
        new_row: is_new(item),
    }
}

/// The Reviews start card's rows in `state` (the Reviews batch's view) at `now`: one per review
/// item of the batch that waits on the user ([`wants_a_row`]), in Item order. None in another
/// batch.
#[must_use]
pub(crate) fn rows(state: &HudState, now: &Timestamp) -> Vec<StartRow> {
    let Some(batch) = state.workspace.live().filter(|_| is_reviews(state)) else {
        return Vec::new();
    };
    state
        .items
        .iter()
        .filter(|(_, item)| wants_a_row(item, &batch.id))
        .map(|(id, item)| row(id, item, now))
        .collect()
}

/// Whether no answered card listed review item `item` in its current request round: a new PR,
/// or the author's new request. A push alone is no new row.
fn is_new(item: &Item) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review
            .listed_at
            .as_ref()
            .is_none_or(|listed| listed.request != review.request)
    })
}

/// `n` with the word `one` for one, else `many`.
fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The Reviews start card's note: of its rows, `new` ones no answered card listed and the rest
/// waiting since an earlier card; then `kept` with a read at their head, `by_rule` read by rule
/// and the rest quick reads (a count of none is left out), e.g. "27 new: 3 reads kept, 4 by
/// rule, 20 quick reads" or "1 new, 26 waiting: 27 quick reads".
#[must_use]
pub(crate) fn note(rows: &[StartRow], new: usize, kept: usize, by_rule: usize) -> String {
    let waiting = rows.len().saturating_sub(new);
    let quick = rows.len().saturating_sub(kept).saturating_sub(by_rule);
    let head: Vec<String> = [
        (new > 0).then(|| format!("{new} new")),
        (waiting > 0).then(|| format!("{waiting} waiting")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let parts: Vec<String> = [
        (kept > 0).then(|| counted(kept, "read kept", "reads kept")),
        (by_rule > 0).then(|| format!("{by_rule} by rule")),
        (quick > 0).then(|| counted(quick, "quick read", "quick reads")),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("{}: {}", head.join(", "), parts.join(", "))
}

/// What a card over `rows` in `state` (with `inbox`) holds beside them: its note, the reads
/// kept and by rule counted from the rows' `read` (nothing stored); the rows' repositories
/// whose Send review step is Automatic now (their lane approves by itself after Start) and
/// those whose Merge step is (the bot PRs the user approves there merge), none when neither;
/// and the time of the batch's newest Start ([`last_start`]).
fn card_extra(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    rows: &[StartRow],
) -> CardExtra {
    let items: Vec<&Item> = rows
        .iter()
        .filter_map(|row| state.items.get(&row.item))
        .collect();
    let mut repos: Vec<RepoName> = Vec::new();
    for repo in items.iter().filter_map(|item| item.repo_name()) {
        if !repos.contains(&repo) {
            repos.push(repo);
        }
    }
    let automatic = |step: BuiltInStep| -> Vec<RepoName> {
        repos
            .iter()
            .filter(|repo| step_is_automatic(state, inbox, repo, step))
            .cloned()
            .collect()
    };
    let approves_in = automatic(BuiltInStep::SendReview);
    let merges_in = automatic(BuiltInStep::Merge);
    let new = rows.iter().filter(|row| row.new_row).count();
    let reads = |read: StartRead| rows.iter().filter(|row| row.read == Some(read)).count();
    let note = note(rows, new, reads(StartRead::Kept), reads(StartRead::ByRule));
    let automatic = (!approves_in.is_empty() || !merges_in.is_empty()).then_some(StartAutomatic {
        approves_in,
        merges_in,
    });
    CardExtra {
        note: Some(note),
        automatic,
        since: last_start(state),
    }
}

/// When the Reviews batch's newest Start was pressed: the newest `started` of its items. Only
/// the first Start's card is kept, so the items, not the cards, hold the time.
fn last_start(state: &HudState) -> Option<Timestamp> {
    let batch = state.workspace.live()?.id.clone();
    state
        .items
        .values()
        .filter(|item| item.batch.as_ref() == Some(&batch))
        .filter_map(|item| item.requested_review.as_ref()?.started.as_ref())
        .map(|start| start.at.clone())
        .max()
}

/// Takes the Reviews batch's answered cards out of `state` but the first Start's: the items
/// hold what each decided (`listed_at`, `started`), and the batch never ends to drop them.
pub(crate) fn drop_answered_cards(state: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    for id in start_card::answered_but_the_first_start(state, inbox) {
        state.questions.remove(&id);
    }
}

/// The Reviews batch's card in `state` (its view) at `now`, from a Settled before or past the
/// first Start. With no row, an open card goes ([`GateStep::NoRows`]). With a new row
/// ([`is_new`]) the open card does not list, a card over every row is asked: an open one that lists the same items is kept,
/// refreshed; another replaces it with no `notify`; then the answered cards go
/// ([`drop_answered_cards`]). With no new row nothing rings ([`GateStep::Kept`]): an open card
/// takes the rows in place, its id and `askedAt` kept, and with none the rows wait.
pub(crate) fn card(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> GateStep {
    let rows = rows(state, now);
    let mut open: Vec<QuestionId> = start_card::replaceable_gates(state, inbox)
        .into_iter()
        .filter(|id| matches!(state.questions[id], Question::Start { .. }))
        .collect();
    if rows.is_empty() {
        for id in open {
            state.questions.remove(&id);
        }
        return GateStep::NoRows;
    }
    let extra = card_extra(state, inbox, &rows);
    let on_the_open_card = |item: &ItemId| {
        open.iter().any(|id| {
            matches!(&state.questions[id], Question::Start { rows, .. }
                if rows.iter().any(|row| row.item == *item))
        })
    };
    let new = rows
        .iter()
        .any(|row| !on_the_open_card(&row.item) && state.items.get(&row.item).is_some_and(is_new));
    if new {
        let step = start_card::ask(state, inbox, rows, extra, now);
        drop_answered_cards(state, inbox);
        return step;
    }
    let Some(kept) = open.pop() else {
        return GateStep::Kept;
    };
    for older in open {
        state.questions.remove(&older);
    }
    if let Some(Question::Start {
        rows: open_rows,
        note: open_note,
        automatic: open_automatic,
        since: open_since,
        ..
    }) = state.questions.get_mut(&kept)
    {
        *open_rows = rows;
        *open_note = extra.note;
        *open_automatic = extra.automatic;
        *open_since = extra.since;
    }
    GateStep::Kept
}

/// What an answer to the Reviews start card `card` (`asked`) does to `state` at `now`: each
/// review item it lists that still waits on the user (a row since the ask may have gone back
/// to draft, ended or been taken over) is listed at its head and request round; Start
/// (`start`) opens each one not `left_out`, which takes its Start record with the read the
/// card's note counted for it, kept or by rule. Nothing else moves:
/// Not now and a row left out keep the item as it was, for the next card.
pub(crate) fn answered(
    state: &mut HudState,
    (card, asked): (&QuestionId, &Question),
    start: bool,
    left_out: &[ItemId],
    now: &Timestamp,
) {
    let Question::Start {
        rows, automatic, ..
    } = asked
    else {
        return;
    };
    let Some(batch) = state.workspace.live().map(|batch| batch.id.clone()) else {
        return;
    };
    for row in rows.iter().filter(|row| row.in_batch.is_none()) {
        let Some(item) = state
            .items
            .get_mut(&row.item)
            .filter(|item| wants_a_row(item, &batch))
        else {
            continue;
        };
        let repo = item.repo_name();
        // The counts the card's note showed before the press: the round's report shows them
        // after, and a later read or head would count otherwise.
        let read = read_of(item, now);
        let Some(review) = item.requested_review.as_mut() else {
            continue;
        };
        review.listed_at = Some(ReviewListing {
            head: review.head.clone(),
            request: review.request,
        });
        if start && !left_out.contains(&row.item) {
            review.started = Some(ReviewStart {
                head: review.head.clone(),
                request: review.request,
                card: card.clone(),
                at: now.clone(),
                automatic: repo.is_some_and(|repo| {
                    automatic
                        .as_ref()
                        .is_some_and(|automatic| automatic.approves_in.contains(&repo))
                }),
                answered: false,
                kept: read == StartRead::Kept,
                by_rule: read == StartRead::ByRule,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::review_items::SentVerdict;

    const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";

    /// The sample review item, opened at [`HEAD`] in request round 0 and answered there with an
    /// Approve of that head.
    fn answered_item() -> Item {
        let mut item: Item = serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        let at = Timestamp::new("2026-12-07T09:30:00.000Z").unwrap();
        let review = item.requested_review.as_mut().unwrap();
        review.started = Some(ReviewStart {
            head: HEAD.to_owned(),
            request: 0,
            card: QuestionId::new("b3-1").unwrap(),
            at: at.clone(),
            automatic: false,
            answered: true,
            kept: false,
            by_rule: false,
        });
        review.verdict = Some(SentVerdict {
            event: ReviewEvent::Approve,
            commit: HEAD.to_owned(),
            at: Some(at),
            on_github: false,
        });
        item
    }

    #[test]
    fn the_round_start_opened_and_the_user_answered_is_answered() {
        assert!(round_answered(&answered_item()));
    }

    /// F6: the author asks again with no push. The verdict still names the head, but the new
    /// request round waits for its own card.
    #[test]
    fn a_new_request_round_at_the_same_head_is_not_answered() {
        let mut item = answered_item();
        item.requested_review.as_mut().unwrap().request = 1;

        assert!(!round_answered(&item));
    }
}
