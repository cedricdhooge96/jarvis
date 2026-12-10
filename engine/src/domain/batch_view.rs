//! What one batch, or the loose group, sees of the state (user-flow P3 Task 3): any number of
//! batches are open at once, and the rules of one batch run on its view.
//!
//! The rules (`rules`, `gate`, `dispatch`, …) are written for one batch at a time. So each doc
//! and each result is decided on a [`view`] of its [`Focus`], and the view's new state is
//! [`merge`]d back:
//!
//! - a batch's view holds its Items (`item.batch` is the batch), the Questions of those Items,
//!   the Questions the batch asks itself (`<batch id>-<k>`, a start card), and the Questions of
//!   no Item and no batch (a setup card), which every view shares; its workspace holds that one
//!   batch;
//! - the loose group's view holds the loose Items (no batch: a close makes every Item of the
//!   batch that has not ended loose, Ruling R16) and the running Items of a batch that is done
//!   (the loose group follows them; the others stay as they were, in their ended batch's view,
//!   which only a doc about them is decided on), with a stand-in batch ([`BatchId::LOOSE`], [`loose_batch`]) that never
//!   reaches the store: its source is the list of those Items' issues, it passes no batch start
//!   card (a held loose Item asks its own, `<item>-start-<k>`, owned by its Item's view), and it
//!   is open while the workspace is. It also holds each request's issue draft (the Question
//!   `draft`, D12): its Item will be loose.
//!
//! Everything the batches share stays whole in each view: the connected repositories, the
//! session logs, the trust, the usage, the pause and the Question and batch ids. A view never
//! sees another batch's Items: a request number of one batch is counted on its own Items (the
//! machines' agents at once on the whole workspace, P3 Task 7). The facts the batches
//! share are read on the whole state (Ruling R11, `rules::views`): a Worker port another batch
//! holds is busy, and a child another batch merged counts for an umbrella (its merge reads the
//! umbrella, and the close reads `WorkContext::workspace`).
//!
//! §10 rule 8 ([`claim_batch`]): an Item is in at most one batch. A loose Item a new batch's
//! source names joins it; an Item of another open batch stays there, and the new batch lists it
//! "in batch <name>" without counting it.
//!
//! Each reader is told the issues the other groups hold ([`issues_elsewhere`]): an umbrella
//! whose children are in another group is an umbrella still.

use std::collections::{BTreeMap, BTreeSet};

use indexmap::IndexMap;

use super::HudState;
use super::board::IssueKey;
use super::ids::{BatchId, ItemId, QuestionId, Timestamp};
use super::item::{Class, Item, has_live_worker};
use super::question::Question;
use super::workspace::{Batch, BatchState, NewItems, Source};

/// Whose rules decide a doc or a result.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Focus {
    /// One open (booting or open) batch.
    Batch(BatchId),
    /// The loose group: the loose Items and those of a batch that ended.
    Loose,
}

impl Focus {
    /// The id of the task that does this focus's I/O: the batch's, or [`BatchId::LOOSE`].
    #[must_use]
    pub(crate) fn task(&self) -> BatchId {
        match self {
            Self::Batch(batch) => batch.clone(),
            Self::Loose => BatchId::loose(),
        }
    }

    /// The focus of the task `batch`.
    #[must_use]
    pub(crate) fn of_task(batch: &BatchId) -> Self {
        if batch.is_loose() {
            Self::Loose
        } else {
            Self::Batch(batch.clone())
        }
    }
}

/// Who owns a Question.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    /// One focus.
    Of(Focus),
    /// Every view: a Question of no Item and no batch (a setup card), or of an Item the state
    /// no longer holds.
    Shared,
}

/// The focus Item `item` of `state` is in: its batch while that batch is open; the loose group
/// for a loose Item and for a running Item of a batch that ended (a live Worker, or a PR a
/// Worker of it made, and not ended: it stays in its batch until it is done); none for any other
/// Item of a batch that ended (one its start card never let start, a PR it only followed), which
/// stays as it was.
#[must_use]
pub(crate) fn focus_of_item(state: &HudState, item: &Item) -> Option<Focus> {
    let Some(batch) = &item.batch else {
        return Some(Focus::Loose);
    };
    let open = state
        .workspace
        .batches
        .get(batch)
        .is_some_and(Batch::is_live);
    if open {
        return Some(Focus::Batch(batch.clone()));
    }
    let running = (has_live_worker(item) || (item.pr.is_some() && item.worker.is_some()))
        && !matches!(item.class, Class::Done | Class::Skipped);
    running.then_some(Focus::Loose)
}

/// Whose view holds Item `item`: its focus ([`focus_of_item`]), or, for an Item a batch that
/// ended keeps as it was, that batch's (a doc about it is decided there, with no batch live).
fn home_of_item(state: &HudState, item: &Item) -> Focus {
    focus_of_item(state, item)
        .or_else(|| item.batch.clone().map(Focus::Batch))
        .unwrap_or(Focus::Loose)
}

/// Whose view holds the Item `id` (see [`home_of_item`]); none when `state` has no such Item.
#[must_use]
pub(crate) fn focus_of(state: &HudState, id: &ItemId) -> Option<Focus> {
    state.items.get(id).map(|item| home_of_item(state, item))
}

/// Who owns the Question `id`: its Item's focus; a start card's batch; an issue draft's loose
/// group; the batch whose id is
/// its prefix (`b2-1`, `run-3`, a rate card's `b2-rate-1`, a confirm card's `b2-approve-1`) or
/// the loose group (`loose-1`); else
/// every view.
fn owner_of_question(state: &HudState, id: &QuestionId, question: &Question) -> Owner {
    if let Some(item) = question.item() {
        return state
            .items
            .get(item)
            .map_or(Owner::Shared, |item| Owner::Of(home_of_item(state, item)));
    }
    if let Question::Start {
        batch: Some(batch), ..
    } = question
    {
        return Owner::Of(Focus::of_task(batch));
    }
    // A request's issue draft is the loose group's (D12): its Item will be loose.
    if let Question::Draft { .. } = question {
        return Owner::Of(Focus::Loose);
    }
    let Some((prefix, _)) = id.as_str().rsplit_once('-') else {
        return Owner::Shared;
    };
    if prefix == BatchId::LOOSE {
        return Owner::Of(Focus::Loose);
    }
    // A batch's rate card, `<batch>-rate-<k>` (P3 Task 4a), and the Reviews batch's confirm
    // card of APPROVE n, `<batch>-approve-<k>` (the Review desk, Task 15), are its batch's.
    let prefix = prefix
        .strip_suffix("-rate")
        .or_else(|| prefix.strip_suffix("-approve"))
        .unwrap_or(prefix);
    if BatchId::is_batch_form(prefix) {
        return BatchId::new(prefix).map_or(Owner::Shared, |batch| Owner::Of(Focus::Batch(batch)));
    }
    Owner::Shared
}

/// The focus of the Question `id` in `state`: the batch or the loose group that asked it; none
/// for a shared one, or one `state` does not hold.
#[must_use]
pub(crate) fn focus_of_question(state: &HudState, id: &QuestionId) -> Option<Focus> {
    let question = state.questions.get(id)?;
    match owner_of_question(state, id, question) {
        Owner::Of(focus) => Some(focus),
        Owner::Shared => None,
    }
}

/// Whether `state` holds no focus at all: no open batch and no loose Item, so no Board commit is
/// to come (a connect then reads its Setup at once, P5-C10).
#[must_use]
pub(crate) fn nothing_open(state: &HudState) -> bool {
    foci(state).is_empty()
}

/// The open batches, in the order they began, then the loose group when it holds an Item.
#[must_use]
pub(crate) fn foci(state: &HudState) -> Vec<Focus> {
    let mut foci: Vec<Focus> = state
        .workspace
        .batches
        .values()
        .filter(|batch| batch.is_live())
        .map(|batch| Focus::Batch(batch.id.clone()))
        .collect();
    if state
        .items
        .values()
        .any(|item| focus_of_item(state, item) == Some(Focus::Loose))
    {
        foci.push(Focus::Loose);
    }
    foci
}

/// The issues of the loose group's Items its poll watches: each `owner/repo#n` of an Item in
/// the loose view that has an issue (an Add work link's too, Ruling R13: a change of its issue
/// is read as a batch's is), in the state's order.
#[must_use]
pub(crate) fn loose_refs(state: &HudState) -> Vec<String> {
    state
        .items
        .values()
        .filter(|item| focus_of_item(state, item) == Some(Focus::Loose))
        .filter_map(Item::issue_key)
        .map(|key| key.to_string())
        .collect()
}

/// The issues of every Item of `state` that `focus`'s view does not hold: the other open
/// batches', the loose group's, and those of batches that ended (Ruling R11, I3). A reader
/// classifies an umbrella whose children are there as an umbrella.
#[must_use]
pub(crate) fn issues_elsewhere(state: &HudState, focus: &Focus) -> BTreeSet<IssueKey> {
    state
        .items
        .values()
        .filter(|item| home_of_item(state, item) != *focus)
        .filter_map(Item::issue_key)
        .collect()
}

/// The loose group's stand-in batch: [`BatchId::LOOSE`], open, its source the list of the loose
/// issues (`refs`), boarded, begun
/// at `workspace.looseBeganAt`. It lives only in a view.
#[must_use]
pub(crate) fn loose_batch(state: &HudState, refs: Vec<String>) -> Batch {
    let repos = state
        .items
        .values()
        .filter(|item| focus_of_item(state, item) == Some(Focus::Loose))
        .map(|item| item.repo.clone())
        .collect();
    Batch {
        id: BatchId::loose(),
        name: LOOSE_NAME.to_owned(),
        mark: LOOSE_MARK.to_owned(),
        source: Source::List { refs },
        iteration: None,
        state: BatchState::Open,
        new_items: NewItems::Start,
        repos,
        began_at: state.workspace.loose_began_at.unwrap_or_default(),
        done_at: None,
        boarded: true,
        board_awaited: false,
        board_error: None,
        elsewhere: BTreeMap::new(),
        usage_marks: None,
        pace: super::rating_pace::RatePace::default(),
        status_options: Vec::new(),
    }
}

/// The loose group's name.
const LOOSE_NAME: &str = "Loose";

/// The loose group's mark under its cells (D4).
const LOOSE_MARK: &str = "LOOSE";

/// What `focus` sees of `state` (see the module head).
#[must_use]
pub(crate) fn view(state: &HudState, focus: &Focus) -> HudState {
    let items: IndexMap<ItemId, Item> = state
        .items
        .iter()
        .filter(|(_, item)| home_of_item(state, item) == *focus)
        .map(|(id, item)| (id.clone(), item.clone()))
        .collect();
    let questions: BTreeMap<QuestionId, Question> = state
        .questions
        .iter()
        .filter(
            |(id, question)| match owner_of_question(state, id, question) {
                Owner::Of(owner) => owner == *focus,
                Owner::Shared => true,
            },
        )
        .map(|(id, question)| (id.clone(), question.clone()))
        .collect();
    let mut workspace = state.workspace.clone();
    workspace.batches = match focus {
        Focus::Batch(batch) => state
            .workspace
            .batches
            .get(batch)
            .map(|batch| (batch.id.clone(), batch.clone()))
            .into_iter()
            .collect(),
        Focus::Loose => {
            let loose = loose_batch(state, loose_refs(state));
            IndexMap::from([(loose.id.clone(), loose)])
        }
    };
    HudState {
        workspace,
        items,
        questions,
        repos: state.repos.clone(),
        session_logs: state.session_logs.clone(),
        flow_files: state.flow_files.clone(),
        seeded: state.seeded.clone(),
    }
}

/// `state` with what the rules made of `focus`'s view: `before` is the view they were given,
/// `after` what they returned. An Item or Question `before` held and `after` does not is
/// deleted; each `after` holds is written (an Item keeps its place; a new one goes last). The
/// workspace is `after`'s, its batches `state`'s with the focus's batch as `after` left it; the
/// loose group's stand-in batch is dropped, and a loose Item `after` wrote
/// in it is loose again (no batch). The repositories, the session logs and the flow files are
/// `after`'s.
#[must_use]
pub(crate) fn merge(
    state: &HudState,
    focus: &Focus,
    before: &HudState,
    after: &HudState,
) -> HudState {
    let mut next = state.clone();
    for id in before.items.keys() {
        if !after.items.contains_key(id) {
            next.items.shift_remove(id);
        }
    }
    // An Item of another view is never written over by this one.
    let own: Vec<(&ItemId, &Item)> = after
        .items
        .iter()
        .filter(|(id, _)| before.items.contains_key(*id) || !state.items.contains_key(*id))
        .collect();
    // The view's order is its dispatch order: kept in place while it agrees with the state's,
    // else its Items move, in its order, after the others.
    let in_place: Vec<&ItemId> = next
        .items
        .keys()
        .filter(|id| own.iter().any(|(mine, _)| mine == id))
        .chain(
            own.iter()
                .map(|(id, _)| *id)
                .filter(|id| !next.items.contains_key(*id)),
        )
        .collect();
    if !in_place.iter().copied().eq(own.iter().map(|(id, _)| *id)) {
        for (id, _) in &own {
            next.items.shift_remove(*id);
        }
    }
    for (id, item) in own {
        let mut item = item.clone();
        if item.batch.as_ref().is_some_and(BatchId::is_loose) {
            item.batch = None;
        }
        next.items.insert(id.clone(), item);
    }
    for id in before.questions.keys() {
        if !after.questions.contains_key(id) {
            next.questions.remove(id);
        }
    }
    for (id, question) in &after.questions {
        next.questions.insert(id.clone(), question.clone());
    }
    let batches = std::mem::take(&mut next.workspace.batches);
    next.workspace = after.workspace.clone();
    next.workspace.batches = batches;
    match focus {
        Focus::Batch(batch) => {
            if let Some(written) = after.workspace.batches.get(batch) {
                next.workspace
                    .batches
                    .insert(batch.clone(), written.clone());
            }
        }
        Focus::Loose => {}
    }
    next.repos.clone_from(&after.repos);
    next.session_logs.clone_from(&after.session_logs);
    next.flow_files.clone_from(&after.flow_files);
    next
}

/// What [`claim_batch`] decides for an Item a batch's source names (§10 rule 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Claimed {
    /// The Item joins the batch: it is new, loose, or of a batch that ended.
    Joins,
    /// The Item stays in another open batch, named here: the batch lists it "in batch <name>"
    /// and does not count it.
    InBatch(String),
}

/// Whether the Item `item` that batch `batch`'s source names joins it (§10 rule 8): an Item of
/// another open batch stays there ([`Claimed::InBatch`] with that batch's name); a new Item, a
/// loose one, one of a batch that ended or one already in `batch` joins.
#[must_use]
pub(crate) fn claim_batch(state: &HudState, item: &ItemId, batch: &BatchId) -> Claimed {
    let other = state
        .items
        .get(item)
        .and_then(|item| item.batch.as_ref())
        .filter(|of| *of != batch)
        .and_then(|of| state.workspace.batches.get(of))
        .filter(|of| of.is_live());
    match other {
        Some(other) => Claimed::InBatch(other.name.clone()),
        None => Claimed::Joins,
    }
}

/// The history line of a loose Item that joins batch `name`.
#[must_use]
pub(crate) fn joined_line(name: &str) -> String {
    format!("joined {name}")
}

/// The history line of an Item a closed batch `name` made loose.
#[must_use]
pub(crate) fn left_closed_line(name: &str) -> String {
    format!("left {name}: closed")
}

/// Whether an Item of a batch that closes becomes loose (Ruling R16): it has not ended (not
/// `done`, not skipped, not left blocked by the user's end card, P3 Task 6). One not started
/// ([`was_started`]) waits for the user's Yes (R12); a running one goes on as loose work. An
/// Item that ended stays in the closed batch, for its report, unless its Worker is live: an
/// Item with a live Worker always leaves, so none stays in a closed batch (issue #14).
#[must_use]
pub(crate) fn leaves_on_close(item: &Item) -> bool {
    has_live_worker(item)
        || (!matches!(item.class, Class::Done | Class::Skipped)
            && !super::batch_report::is_left_blocked(item))
}

/// Whether `item` was started: it has a live Worker, or a PR a Worker of it made (a PR it only
/// follows is not a start). A closed batch's Item that was started goes on as loose work
/// without the user's Yes (Ruling R16).
#[must_use]
pub(crate) fn was_started(item: &Item) -> bool {
    has_live_worker(item) || (item.pr.is_some() && item.worker.is_some())
}

/// `now` as epoch milliseconds, for a `beganAt`.
#[must_use]
pub(crate) fn millis_of(now: &Timestamp) -> u64 {
    u64::try_from(now.epoch_millis()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Review desk F23: a Review card names its Item, so the Reviews batch's view sees it.
    #[test]
    fn a_review_card_belongs_to_the_reviews_batch() {
        let mut item: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        item["batch"] = json!("b1");
        let card: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-review.json"
        ))
        .unwrap();
        let state: HudState = serde_json::from_value(json!({
            "items": {"acme-api-482": item},
            "questions": {"review-acme-api-482-3f1c9a526f1e": card},
            "workspace": {"batches": {"b1": {
                "id": "b1", "name": "Reviews", "mark": "R", "source": {"type": "reviews"},
                "iteration": null, "state": "open", "newItems": "ask", "repos": [],
                "beganAt": 1_793_534_400_000_u64
            }}}
        }))
        .unwrap();
        let id = QuestionId::new("review-acme-api-482-3f1c9a526f1e").unwrap();

        assert_eq!(
            focus_of_question(&state, &id),
            Some(Focus::Batch(BatchId::new("b1").unwrap()))
        );
    }
}
