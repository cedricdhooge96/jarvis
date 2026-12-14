//! The final review of the Review desk (F1, F2, F13): an ended review item that the search lists
//! again comes back as a fresh review item that waits for its Start card, in the live Reviews
//! batch and in a new one alike. Nothing of the old request acts on it: no take over, no send
//! confirmed or not sent, no Start. The user's own skip stays ended.

use super::review_start::{HEAD, review_row, searched, settle};
use super::*;

use crate::domain::pr_facts::PrRead;
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::review_items::{ReviewStart, TakeOver, WITHDRAWN};
use crate::domain::review_write::PendingSend;

const REVIEW: &str = "acme-api-1";

fn item_of(state: &HudState) -> &crate::domain::Item {
    &state.items[&item_id(REVIEW)]
}

fn review_of(state: &HudState) -> &crate::domain::review_items::RequestedReview {
    item_of(state).requested_review.as_ref().unwrap()
}

fn review_mut(state: &mut HudState) -> &mut crate::domain::review_items::RequestedReview {
    super::review_start::review_mut(state, REVIEW)
}

/// acme-api-1, listed by the live Reviews batch `b1` and opened by its first Start.
fn started() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (_, mut state, inbox) = searched(vec![review_row("acme/api", 1)], true);
    review_mut(&mut state).started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: now(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    (state, inbox)
}

/// A confirmed Approve of [`HEAD`] whose read has not come.
fn confirmed() -> PendingSend {
    serde_json::from_value(json!({
        "head": HEAD, "event": "approve", "body": "", "phase": "confirmed"
    }))
    .unwrap()
}

fn taken_over() -> TakeOver {
    TakeOver {
        at: now(),
        head: HEAD.to_owned(),
        pushed: false,
        before_push: None,
        issue_step: crate::domain::review_items::IssueStep::NotRun,
        issue: None,
        worker_waits: false,
    }
}

/// An open read of the PR in which the user (`dev-a`) has no review: with the item unlisted,
/// the request was withdrawn.
fn open_read() -> PrRead {
    read_of_edited_case("ready to merge", |_| {})
}

fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 1,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap()
}

/// A poll's change whose rows lack the item and whose search no longer lists it.
fn dropped_by_the_search() -> BoardChange {
    let mut change = change(Vec::new());
    change.unlisted.insert(item_id(REVIEW));
    change
}

/// The rows of the open start card `card` of `state`.
fn rows_of(state: &HudState, card: &str) -> Vec<String> {
    let Question::Start { rows, .. } = &state.questions[&qid(card)] else {
        panic!("{:?}", state.questions.get(&qid(card)));
    };
    rows.iter().map(|row| row.item.to_string()).collect()
}

/// `started`, withdrawn: the search dropped it and the read found no review of the user.
fn withdrawn() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = started();
    let unlisted = changed(&state, &inbox, dropped_by_the_search())
        .state
        .unwrap();
    let ended = read_pr(&unlisted, &inbox, open_read()).state.unwrap();
    assert_eq!(item_of(&ended).class, Class::Skipped);
    assert_eq!(item_of(&ended).next.as_deref(), Some(WITHDRAWN));
    (ended, inbox)
}

/// F1: the author asks the user again after a withdraw, in the same live batch: the item is a
/// fresh review item, and the next start card lists it.
#[test]
fn a_request_withdrawn_and_asked_again_in_the_live_batch_gets_a_start_card_row() {
    let (ended, inbox) = withdrawn();

    let again = changed(&ended, &inbox, change(vec![review_row("acme/api", 1)]))
        .state
        .unwrap();

    assert_eq!(item_of(&again).class, Class::InReview);
    let review = review_of(&again);
    assert_eq!(review.started, None, "the old Start does not open it");
    assert!(!review.pr_ended);
    let card = settle(&again, &inbox).unwrap();
    let [asked] = card.asked.as_slice() else {
        panic!("one card: {:?}", card.asked);
    };
    assert_eq!(rows_of(&card.state.unwrap(), asked.as_str()), [REVIEW]);
}

/// A search that still lists a PR whose end a read just found does not bring the item back:
/// only a listing after the search dropped it is a new request, or each poll would end and
/// revive it.
#[test]
fn a_pr_closed_while_the_search_still_lists_it_stays_ended() {
    let (state, inbox) = started();
    let ended = read_pr(&state, &inbox, PrRead::Closed).state.unwrap();
    assert_eq!(item_of(&ended).class, Class::Skipped);

    let polled = changed(&ended, &inbox, change(vec![review_row("acme/api", 1)]));

    let after = polled.state.as_ref().unwrap_or(&ended);
    assert_eq!(item_of(after).class, Class::Skipped);
    assert!(review_of(after).pr_ended);
}

/// The PR closed, left the search, then opened again and asks the user: it comes back.
#[test]
fn a_pr_closed_and_opened_again_comes_back_in_the_live_batch() {
    let (state, inbox) = started();
    let ended = read_pr(&state, &inbox, PrRead::Closed).state.unwrap();
    let gone = changed(&ended, &inbox, dropped_by_the_search());
    assert_eq!(
        gone.work,
        Vec::<Work>::new(),
        "an ended item's PR is not read"
    );
    let gone = gone.state.unwrap();

    let again = changed(&gone, &inbox, change(vec![review_row("acme/api", 1)]))
        .state
        .unwrap();

    assert_eq!(item_of(&again).class, Class::InReview);
}

/// The user's own skip ends the item for good in the live batch, whatever the search lists.
#[test]
fn the_users_skip_stays_ended_in_the_live_batch() {
    let (mut state, inbox) = started();
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    item.class = Class::Skipped;
    item.requested_review.as_mut().unwrap().unlisted = true;

    let polled = changed(&state, &inbox, change(vec![review_row("acme/api", 1)]));

    let after = polled.state.as_ref().unwrap_or(&state);
    assert_eq!(item_of(after).class, Class::Skipped);
}

/// `ended` (in the closed batch `b1`) and a new Reviews batch `b2` whose search lists the PR
/// again: the state after its Board commit.
fn listed_by_a_new_batch(ended: &HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>) -> HudState {
    let closed = close_batch(ended);
    let doc = start_doc(&json!({"type": "reviews"}));
    let Some(Taking::Begins { patch, .. }) =
        take_at(&closed, &id("1793534400800-new-batch-b"), &doc)
    else {
        panic!("a new Reviews batch begins");
    };
    inbox.extend(patch.inbox);
    let booting = patch.state.unwrap();
    let read = WorkResult {
        batch: BatchId::new("b2").unwrap(),
        outcome: board(vec![review_row("acme/api", 1)]),
    };
    apply_at(&booting, inbox, &read).unwrap().state.unwrap()
}

/// F2: a taken-over item that ended (the user's skip) and that a new batch lists comes back
/// with no take over, so no follow pushes to the bot's branch; its line says the take over
/// ended, and the new batch's start card lists it.
#[test]
fn a_new_batch_drops_the_take_over_of_an_item_it_lists_again() {
    let (mut state, mut inbox) = started();
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    item.class = Class::Skipped;
    item.route = Some(crate::domain::routing::Route::of_step(
        crate::domain::routing::Tier::new(
            crate::domain::routing::ModelClass::C2,
            crate::domain::routing::Effort::High,
        ),
        &crate::domain::repo_settings::bounds_of(&inbox, "acme/api"),
    ));
    let review = item.requested_review.as_mut().unwrap();
    review.taken_over = Some(taken_over());
    review.lane_outcome = None;

    let again = listed_by_a_new_batch(&state, &mut inbox);

    let item = item_of(&again);
    assert_eq!(item.batch, Some(BatchId::new("b2").unwrap()));
    assert_eq!(item.class, Class::InReview);
    assert_eq!(review_of(&again).taken_over, None);
    assert_eq!(item.route, None, "a new take over climbs its own route");
    assert!(
        item.history
            .values()
            .any(|line| line == crate::domain::take_over::LISTED_AGAIN),
        "{:?}",
        item.history
    );
    let settled = WorkResult {
        batch: BatchId::new("b2").unwrap(),
        outcome: WorkOutcome::Settled,
    };
    let card = apply_at(&again, &inbox, &settled).unwrap();
    let [asked] = card.asked.as_slice() else {
        panic!("one card: {:?}", card.asked);
    };
    assert_eq!(rows_of(&card.state.unwrap(), asked.as_str()), [REVIEW]);
}

/// F13: the user confirmed an Approve, and the batch closed before its read came. The close
/// forgets the send; a new batch that lists the PR again and reads it sends nothing.
#[test]
fn a_send_confirmed_before_the_close_is_never_sent_by_a_later_batch() {
    let (mut state, mut inbox) = started();
    review_mut(&mut state).pending_send = Some(confirmed());
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let closed = taken_patch(
        &state,
        &inbox,
        &id("1793534400500-batch-settings-a"),
        &close,
    )
    .state
    .unwrap();
    assert_eq!(item_of(&closed).class, Class::Skipped);
    assert_eq!(review_of(&closed).pending_send, None);

    let again = listed_by_a_new_batch(&closed, &mut inbox);
    assert_eq!(review_of(&again).pending_send, None);
    let read = read_pr(
        &again,
        &inbox,
        read_of_edited_case("ready to merge", |pr| {
            pr["headRefOid"] = json!(HEAD);
        }),
    );

    assert!(
        !read
            .work
            .iter()
            .any(|work| matches!(work, Work::SubmitReview { .. })),
        "{:?}",
        read.work
    );
}

/// F13's other path: the item ended while its send was held `Sending`. The revived item keeps
/// no send, so the user's next answer is not refused as a send in flight.
#[test]
fn a_held_send_does_not_outlive_its_items_end() {
    let (mut state, mut inbox) = started();
    let mut sending = confirmed();
    sending.phase = crate::domain::review_write::SendPhase::Sending;
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    item.class = Class::Skipped;
    let review = item.requested_review.as_mut().unwrap();
    review.pending_send = Some(sending);
    review.unsent = Some(confirmed());

    let again = listed_by_a_new_batch(&state, &mut inbox);

    assert_eq!(review_of(&again).pending_send, None);
    assert_eq!(review_of(&again).unsent, None);
}

/// A reopened PR usually stays in the search, so a listing alone never brings its item back.
/// The ended item's PR is read as a followed PR's is: a read that finds it open again makes it
/// a fresh row; a read that finds it still closed changes nothing.
#[test]
fn a_pr_closed_and_reopened_while_it_stays_listed_comes_back() {
    let (state, inbox) = started();
    let ended = read_pr(&state, &inbox, PrRead::Closed).state.unwrap();
    let polled = changed(&ended, &inbox, change(vec![review_row("acme/api", 1)]));
    let listed = polled.state.unwrap_or(ended);
    assert_eq!(item_of(&listed).class, Class::Skipped);
    assert!(
        crate::domain::probe::followed_prs(&listed).contains_key(&item_id(REVIEW)),
        "its PR is read for a reopen"
    );
    let still_closed = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 1,
        read: Ok(PrRead::Closed),
    };
    assert_eq!(
        apply_at(&listed, &inbox, &result(START, still_closed)),
        None
    );

    let again = read_pr(&listed, &inbox, open_read()).state.unwrap();

    assert_eq!(item_of(&again).class, Class::InReview);
    assert_eq!(review_of(&again).started, None);
    assert!(!review_of(&again).pr_ended);
    let card = settle(&again, &inbox).unwrap();
    let [asked] = card.asked.as_slice() else {
        panic!("one card: {:?}", card.asked);
    };
    assert_eq!(rows_of(&card.state.unwrap(), asked.as_str()), [REVIEW]);
}

/// A withdrawn request is no PR end: its PR is not read for a reopen, and only a listing after
/// the search dropped it brings it back.
#[test]
fn a_withdrawn_items_pr_is_not_read_for_a_reopen() {
    let (ended, _) = withdrawn();

    assert!(!crate::domain::probe::followed_prs(&ended).contains_key(&item_id(REVIEW)));
}
