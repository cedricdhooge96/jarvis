//! The Reviews start card (the Review desk, Task 6a): the Reviews batch's `start` Question,
//! one row per review item that waits on the user ([`rows`]). No token is spent and nothing
//! connects before Start lists an item at its head ([`opened`]): a review item is never rated,
//! asks no rate card, reads no Setup, clones nothing and starts no Worker unless taken over.
//!
//! The card is not a sprint batch's card. Its rows are reads, not Worker starts
//! (`StartRow.review`); it is asked whenever a row exists that no answered card listed at its
//! head and request round (`RequestedReview.listed_at`), and then lists every row ([`card`]).
//! Its Not now and a row left out at Start leave the item where it was: no left-out line, no
//! skip, and the next card lists it again; only a new row asks that card. The first card rings
//! one `notify`; one that replaces an open card rings none.

use std::collections::BTreeMap;

use super::flow::named_flow;
use super::quick_read;
use super::review_items::{ReviewListing, ReviewStart, is_review_item};
use super::review_write::ReviewEvent;
use super::start_card::{self, Admission, GateStep};
use super::{
    Class, HudState, InboxDoc, InboxId, Item, ItemId, Question, QuestionId, RepoName, Source,
    StartRow, Timestamp,
};

/// The note's words before the repositories whose fast lane approves by itself.
const APPROVES_IN: &str = " Then approves the fast lane in ";

/// Whether the batch `state` views is the Reviews batch.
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

/// Whether `item` may connect its repository or wait for a clone: any Item but a review item
/// Start has not opened. Task 6c reads the Setup of an opened one.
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
/// not ended), not taken over, and never started, asked again (a new request round), or at a
/// new head, unless the user's verdict asked for changes (§7.1: then the author's new request
/// is what asks the user again, not a push alone).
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
        Some(_) => false,
    };
    item.batch.as_ref() == Some(batch)
        && !review.draft
        && !matches!(item.class, Class::Done | Class::Skipped)
        && review.taken_over.is_none()
        && waits
}

/// The row of review item `id` (`item`): a read on the Review request flow, unrated, on no
/// machine, offering no other flow.
fn row(id: &ItemId, item: &Item) -> StartRow {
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
    }
}

/// The Reviews start card's rows in `state` (the Reviews batch's view): one per review item of
/// the batch that waits on the user ([`wants_a_row`]), in Item order. None in another batch.
#[must_use]
pub(crate) fn rows(state: &HudState) -> Vec<StartRow> {
    let Some(batch) = state.workspace.live().filter(|_| is_reviews(state)) else {
        return Vec::new();
    };
    state
        .items
        .iter()
        .filter(|(_, item)| wants_a_row(item, &batch.id))
        .map(|(id, item)| row(id, item))
        .collect()
}

/// Whether no answered card listed review item `item` at its current head and request round.
fn is_new(item: &Item) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review.listed_at.as_ref()
            != Some(&ReviewListing {
                head: review.head.clone(),
                request: review.request,
            })
    })
}

/// `n` and its word, `s` added for any number but one.
fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// `repos` in words: `a`, `a and b`, `a, b and c`.
fn listed(repos: &[&RepoName]) -> String {
    match repos {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!(
            "{} and {last}",
            rest.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The Reviews start card's note: how many rows, of them `kept` with a read at their head and
/// `by_rule` read by rule, the rest quick reads (a count of none is left out), e.g. "27 new: 3
/// reads kept, 4 by rule, 20 quick reads"; then each repository in `automatic_in` (its Send
/// review step Automatic) "Then approves the fast lane in <repos>.", and each of those also in
/// `merges_in` (its Merge step Automatic too) "Then the bot PRs in <repos> merge by their Merge
/// step.". Start reads this note back for each item's `automatic`.
#[must_use]
pub(crate) fn note(
    rows: &[StartRow],
    kept: usize,
    by_rule: usize,
    automatic_in: &[RepoName],
    merges_in: &[RepoName],
) -> String {
    let quick = rows.len().saturating_sub(kept).saturating_sub(by_rule);
    let parts: Vec<String> = [
        (kept > 0).then(|| counted(kept, "read kept", "reads kept")),
        (by_rule > 0).then(|| format!("{by_rule} by rule")),
        (quick > 0).then(|| counted(quick, "quick read", "quick reads")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut note = format!("{} new: {}", rows.len(), parts.join(", "));
    let automatic: Vec<&RepoName> = automatic_in.iter().collect();
    if !automatic.is_empty() {
        note = format!("{note}{APPROVES_IN}{}.", listed(&automatic));
    }
    let merges: Vec<&RepoName> = automatic_in
        .iter()
        .filter(|repo| merges_in.contains(repo))
        .collect();
    if !merges.is_empty() {
        note = format!(
            "{note} Then the bot PRs in {} merge by their Merge step.",
            listed(&merges)
        );
    }
    note
}

/// Whether the card's `note` named `repo` as approving the fast lane by itself.
fn approves_in(note: Option<&str>, repo: &RepoName) -> bool {
    let Some((_, after)) = note.and_then(|note| note.split_once(APPROVES_IN)) else {
        return false;
    };
    let names = after.split_once(". Then ").map_or_else(
        || after.strip_suffix('.').unwrap_or(after),
        |(names, _)| names,
    );
    names
        .split(", ")
        .flat_map(|part| part.split(" and "))
        .any(|name| name == repo.as_str())
}

/// The note of a card over `rows` in `state` at `now`: the reads kept and by rule counted on
/// the items' change facts, nothing stored. No repository approves by itself yet (Task 15
/// passes them).
fn card_note(state: &HudState, rows: &[StartRow], now: &Timestamp) -> String {
    let items: Vec<&Item> = rows
        .iter()
        .filter_map(|row| state.items.get(&row.item))
        .collect();
    let kept = items.iter().filter(|item| quick_read::kept(item)).count();
    let by_rule = items
        .iter()
        .filter(|item| !quick_read::kept(item) && quick_read::by_rule(item, now).is_some())
        .count();
    note(rows, kept, by_rule, &[], &[])
}

/// The Reviews batch's card in `state` (its view) at `now`, from a Settled before or past the
/// first Start. With no row, an open card goes ([`GateStep::NoRows`]). With a new row ([`is_new`])
/// a card over every row is asked: an open one that lists the same items is kept, refreshed;
/// another replaces it with no `notify`. With no new row an open card is refreshed and none is
/// asked ([`GateStep::Kept`]).
pub(crate) fn card(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> GateStep {
    let rows = rows(state);
    let open: Vec<QuestionId> = start_card::replaceable_gates(state, inbox)
        .into_iter()
        .filter(|id| matches!(state.questions[id], Question::Start { .. }))
        .collect();
    if rows.is_empty() {
        for id in open {
            state.questions.remove(&id);
        }
        return GateStep::NoRows;
    }
    let new = rows
        .iter()
        .any(|row| state.items.get(&row.item).is_some_and(is_new));
    if !new && open.is_empty() {
        return GateStep::Kept;
    }
    let note = card_note(state, &rows, now);
    start_card::ask(state, inbox, rows, Some(note), now)
}

/// What an answer to the Reviews start card `card` (`asked`) does to `state` at `now`: each
/// review item it lists is listed at its head and request round; Start (`start`) opens each
/// one not `left_out`, which takes its Start record. Nothing else moves: Not now and a row left
/// out keep the item as it was, for the next card.
pub(crate) fn answered(
    state: &mut HudState,
    (card, asked): (&QuestionId, &Question),
    start: bool,
    left_out: &[ItemId],
    now: &Timestamp,
) {
    let Question::Start { rows, note, .. } = asked else {
        return;
    };
    for row in rows.iter().filter(|row| row.in_batch.is_none()) {
        let Some(item) = state.items.get_mut(&row.item) else {
            continue;
        };
        let repo = item.repo_name();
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
                automatic: repo.is_some_and(|repo| approves_in(note.as_deref(), &repo)),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(name: &str) -> RepoName {
        RepoName::new(name).unwrap()
    }

    /// Start reads each repository back from the note, and no name inside another.
    #[test]
    fn start_reads_back_the_repositories_that_approve_by_themselves() {
        let note = note(
            &[],
            0,
            0,
            &[
                repo("acme/api"),
                repo("acme/web.app"),
                repo("acme/engine-core"),
            ],
            &[repo("acme/api")],
        );
        for name in ["acme/api", "acme/web.app", "acme/engine-core"] {
            assert!(approves_in(Some(&note), &repo(name)), "{name}: {note}");
        }
        assert!(!approves_in(Some(&note), &repo("acme/web")));
        assert!(!approves_in(
            Some("2 new: 2 quick reads"),
            &repo("acme/api")
        ));
        assert!(!approves_in(None, &repo("acme/api")));
    }
}
