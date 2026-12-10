//! Review desk Task 10: the review write. A confirmed send reads the PR, goes once at the head
//! that read found, and every outcome is told; a send in flight at a restart is decided by one
//! read of the user's review on GitHub, never sent again.

use super::*;

use crate::domain::item::Item;
use crate::domain::pr_facts::PrRead;
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::review_items::{REVIEWED_ON_GITHUB, RequestedReview};
use crate::domain::review_write::{
    LOST_NOT_FOUND, PendingSend, ReviewEvent, SendOutcome, SendPhase, approval_elsewhere,
};
use crate::domain::workspace::Paused;

const REVIEW: &str = "acme-api-482";
/// The head of the shared case "ready to merge", which every read below is made of.
const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";
const OLDER: &str = "0f9e8d7c6b5a0f9e8d7c6b5a0f9e8d7c6b5a0f9e";

/// An open Reviews batch `b1` that holds the sample review item #482 with `send` pending.
fn sending(send: Option<PendingSend>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state.items.clear();
    state.questions.clear();
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    let mut item: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.batch = Some(first_batch());
    item.requested_review.as_mut().unwrap().pending_send = send;
    state.items.insert(item_id(REVIEW), item);
    (state, inbox)
}

fn send(event: ReviewEvent, phase: SendPhase) -> PendingSend {
    PendingSend {
        head: HEAD.to_owned(),
        event,
        body: "The export drops the last row.".to_owned(),
        threads: Vec::new(),
        phase,
        lane: false,
        draft: false,
    }
}

fn review_of(state: &HudState) -> &RequestedReview {
    state.items[&item_id(REVIEW)]
        .requested_review
        .as_ref()
        .unwrap()
}

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item_id(REVIEW)]
        .lines_since(None)
        .map(str::to_owned)
        .collect()
}

/// A read of #482 with the user's (`dev-a`) own latest review `state` on `commit`, if any.
fn read_with_mine(mine: Option<(&str, &str)>) -> PrRead {
    read_of_edited_case("ready to merge", |pr| {
        if let Some((state, commit)) = mine {
            pr["latestReviews"]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "state": state, "submittedAt": "2026-11-01T11:00:00.000Z",
                    "author": {"login": "dev-a", "__typename": "User", "id": "U_dev_a"},
                    "commit": {"oid": commit},
                }));
        }
    })
}

/// What one read `read` of #482 commits; a read that changes nothing is an empty patch.
fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

fn review_sent(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (commit, event): (&str, ReviewEvent),
    outcome: Result<SendOutcome, crate::domain::review_write::SendError>,
) -> Patch {
    let outcome = WorkOutcome::ReviewSent {
        item: item_id(REVIEW),
        commit: commit.to_owned(),
        event,
        result: outcome,
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap()
}

fn submits(work: &[Work]) -> usize {
    work.iter()
        .filter(|work| matches!(work, Work::SubmitReview { .. }))
        .count()
}

/// A send cut off by a restart (or whose answer was lost), and that GitHub shows no review of: nothing
/// is sent, and the user's text stays for the card that asks again.
#[test]
fn a_send_lost_at_a_restart_asks_the_card_again_with_its_text() {
    let (state, inbox) = sending(Some(send(ReviewEvent::Comment, SendPhase::Lost)));

    let patch = read_pr(&state, &inbox, read_with_mine(None));

    assert_eq!(submits(&patch.work), 0);
    let next = patch.state.unwrap();
    let review = review_of(&next);
    assert_eq!(review.pending_send, None);
    assert_eq!(
        review.unsent.as_ref().map(|unsent| unsent.body.as_str()),
        Some("The export drops the last row.")
    );
    assert_eq!(review.verdict, None);
    assert!(lines(&next).contains(&LOST_NOT_FOUND.to_owned()));
}

/// The review went out before a crash: the read finds it at that commit, and it is the item's
/// verdict as Jarvis sent it, its approval of the head too.
#[test]
fn a_review_sent_before_a_crash_is_recorded_from_githubs_read() {
    let (state, inbox) = sending(Some(send(ReviewEvent::Approve, SendPhase::Lost)));

    let patch = read_pr(&state, &inbox, read_with_mine(Some(("APPROVED", HEAD))));

    assert_eq!(submits(&patch.work), 0);
    let next = patch.state.unwrap();
    let review = review_of(&next);
    let verdict = review.verdict.as_ref().unwrap();
    assert_eq!(
        (verdict.event, verdict.commit.as_str()),
        (ReviewEvent::Approve, HEAD)
    );
    assert!(!verdict.on_github, "Jarvis sent it");
    assert_eq!(review.approved_head.as_deref(), Some(HEAD));
    assert_eq!(review.pending_send, None);
    let lines = lines(&next);
    assert!(lines.contains(&"approved PR #482 at a1b2c3d4e5f6".to_owned()));
    assert!(!lines.contains(&REVIEWED_ON_GITHUB.to_owned()));
}

/// A Request changes in flight at a restart is not sent again, whatever the read finds.
#[test]
fn a_change_request_in_flight_at_a_restart_is_not_sent_again() {
    let (state, inbox) = sending(Some(send(ReviewEvent::RequestChanges, SendPhase::Lost)));

    for mine in [None, Some(("CHANGES_REQUESTED", HEAD))] {
        let patch = read_pr(&state, &inbox, read_with_mine(mine));
        assert_eq!(submits(&patch.work), 0, "{mine:?}");
    }
}

/// The fast lane's confirm under the write guard: a "would" line, and the next run without
/// the guard reads the PR and sends nothing by itself.
#[test]
fn a_guarded_lane_confirm_is_not_sent_at_the_next_run_without_the_guard() {
    let mut lane = send(ReviewEvent::Approve, SendPhase::Confirmed);
    lane.lane = true;
    let (state, inbox) = sending(Some(lane));
    let read = read_pr(&state, &inbox, read_with_mine(None));
    assert_eq!(submits(&read.work), 1);
    let read = read.state.unwrap();

    let guarded = review_sent(
        &read,
        &inbox,
        (HEAD, ReviewEvent::Approve),
        Ok(SendOutcome::Guarded),
    )
    .state
    .unwrap();
    let next_run = read_pr(&guarded, &inbox, read_with_mine(None));

    assert_eq!(submits(&next_run.work), 0);
    assert_eq!(review_of(&guarded).pending_send, None);
    assert_eq!(review_of(&guarded).verdict, None);
    assert!(lines(&guarded).contains(&"would approve PR #482 at a1b2c3d4e5f6".to_owned()));
}

/// The pause holds every review write: the send waits in the pause's held work, and a read
/// while it waits decides nothing of it.
#[test]
fn the_pause_holds_a_review_send() {
    let (mut state, inbox) = sending(Some(send(ReviewEvent::Approve, SendPhase::Confirmed)));
    state.workspace.paused = Some(Paused {
        at: now(),
        held: Vec::new(),
        before: BTreeMap::new(),
    });

    let patch = read_pr(&state, &inbox, read_with_mine(None));

    assert_eq!(submits(&patch.work), 0, "nothing goes out");
    let held = patch.state.unwrap();
    let paused = held.workspace.paused.as_ref().unwrap();
    assert_eq!(submits(&paused.held), 1);
    let again = read_pr(&held, &inbox, read_with_mine(None));
    let again = again.state.unwrap_or(held);
    assert_eq!(
        review_of(&again)
            .pending_send
            .as_ref()
            .map(|send| send.phase),
        Some(SendPhase::Sending)
    );
}

/// An approval Jarvis sent holds the head only while GitHub shows it: dismissed, it merges
/// nothing.
#[test]
fn a_dismissed_approval_of_yours_merges_nothing() {
    let (state, inbox) = sending(Some(send(ReviewEvent::Approve, SendPhase::Sending)));
    let approved = review_sent(
        &state,
        &inbox,
        (HEAD, ReviewEvent::Approve),
        Ok(SendOutcome::Sent {
            commit: HEAD.to_owned(),
            at: Some(Timestamp::new("2026-11-01T11:00:00.000Z").unwrap()),
        }),
    )
    .state
    .unwrap();
    assert_eq!(review_of(&approved).approved_head.as_deref(), Some(HEAD));

    let dismissed = read_pr(&approved, &inbox, read_with_mine(Some(("DISMISSED", HEAD))));

    assert_eq!(review_of(&dismissed.state.unwrap()).approved_head, None);
}

/// GitHub put the approval on an older commit (a push landed between the head read and the
/// send): the user is told, and nothing merges on it.
#[test]
fn an_approval_that_landed_after_a_push_is_told_and_merges_nothing() {
    let (state, inbox) = sending(Some(send(ReviewEvent::Approve, SendPhase::Sending)));

    let patch = review_sent(
        &state,
        &inbox,
        (HEAD, ReviewEvent::Approve),
        Ok(SendOutcome::Sent {
            commit: OLDER.to_owned(),
            at: None,
        }),
    );

    let next = patch.state.unwrap();
    let review = review_of(&next);
    assert_eq!(review.approved_head, None);
    assert_eq!(review.verdict.as_ref().unwrap().commit, OLDER);
    assert!(lines(&next).contains(&approval_elsewhere(OLDER)));
}
