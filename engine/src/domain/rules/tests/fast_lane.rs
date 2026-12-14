//! Review desk Task 13: the fast lane. A row the facts let in gets no Review card; a held row
//! gets its card, and the lane says why; the user's "Not in the lane" holds a row and reads its
//! PR, whose read asks the card.

use super::*;

use crate::domain::fast_lane::{Lane, LaneHold, lane};
use crate::domain::item::Item;
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::pr_facts::{PrRead, fetched_at};
use crate::domain::review_card::card_id;
use crate::domain::review_items::{RequestedReview, ReviewStart};
use crate::domain::review_write::{PendingSend, ReviewEvent, SendPhase};

const REVIEW: &str = "acme-api-482";
/// The head of the shared case "ready to merge" (its checks passed), which every read below is
/// made of.
const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";

/// An open Reviews batch `b1` holding Dependabot's patch bump #482 at [`HEAD`], read by rule
/// there and opened there by Start; its author `author` (a teammate's PR has no bot commit).
fn opened_by(author: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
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
    let review = item.requested_review.as_mut().unwrap();
    review.head = HEAD.to_owned();
    review.changes.as_mut().unwrap().head = HEAD.to_owned();
    review.read.as_mut().unwrap().head = HEAD.to_owned();
    if author != "dependabot[bot]" {
        review.author = author.to_owned();
        review.author_is_bot = false;
        review.changes.as_mut().unwrap().bot_commits_only = false;
    }
    review.started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: Timestamp::new("2026-11-01T11:00:00.000Z").unwrap(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    state.items.insert(item_id(REVIEW), item);
    (state, inbox)
}

fn review_of(state: &HudState) -> &RequestedReview {
    state.items[&item_id(REVIEW)]
        .requested_review
        .as_ref()
        .unwrap()
}

fn lane_of(state: &HudState) -> Option<Lane> {
    lane(&state.items[&item_id(REVIEW)])
}

/// A read of #482 at [`HEAD`], its checks as `edit` leaves them.
fn read_with(edit: impl FnOnce(&mut Value)) -> PrRead {
    let read = read_of_edited_case("ready to merge", |pr| {
        pr["headRefOid"] = json!(HEAD);
        edit(pr);
    });
    fetched_at(read, now())
}

/// What one read `read` of #482 commits.
fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

fn card() -> QuestionId {
    card_id(&item_id(REVIEW), HEAD)
}

fn reads_its_pr(work: &[Work]) -> bool {
    work.iter()
        .any(|work| matches!(work, Work::ReadPr { item, .. } if item.as_str() == REVIEW))
}

/// The checks of the read made running: one check still runs.
fn running_checks(pr: &mut Value) {
    let contexts = pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"]
        .as_array_mut()
        .unwrap();
    contexts[0]["status"] = json!("IN_PROGRESS");
    contexts[0]["conclusion"] = Value::Null;
}

/// A green read of a trusted bot's bump asks no card, and the lane holds the row.
#[test]
fn a_lane_row_gets_no_review_card() {
    let (state, inbox) = opened_by("dependabot[bot]");

    let patch = read_pr(&state, &inbox, read_with(|_| {}));

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&card()));
    assert_eq!(review_of(&next).checks.as_ref().unwrap().head, HEAD);
    assert_eq!(lane_of(&next), Some(Lane::In));
}

/// A teammate's bump is held: its card is asked, and the lane says why.
#[test]
fn a_held_row_gets_a_review_card_with_its_reason() {
    let (state, inbox) = opened_by("teammate-a");

    let patch = read_pr(&state, &inbox, read_with(|_| {}));

    assert_eq!(patch.asked, [card()]);
    assert_eq!(
        lane_of(&patch.state.unwrap()),
        Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
    );
}

/// A bump whose checks still run is held with its card; a later read that finds them green
/// puts it in the lane, and its unanswered card goes.
#[test]
fn a_held_row_that_turns_green_leaves_its_card() {
    let (state, inbox) = opened_by("dependabot[bot]");
    let patch = read_pr(&state, &inbox, read_with(running_checks));
    assert_eq!(patch.asked, [card()]);
    let held = patch.state.unwrap();
    assert_eq!(lane_of(&held), Some(Lane::Held(LaneHold::ChecksNotGreen)));

    let green = read_pr(&held, &inbox, read_with(|_| {}));

    let next = green.state.unwrap();
    assert_eq!(lane_of(&next), Some(Lane::In));
    assert!(
        !next.questions.contains_key(&card()),
        "{:?}",
        next.questions
    );
}

/// "Not in the lane" holds the row with its reason, and reads the PR for its card.
#[test]
fn out_of_lane_holds_the_row_with_its_reason() {
    let (state, inbox) = opened_by("dependabot[bot]");
    let in_lane = read_pr(&state, &inbox, read_with(|_| {})).state.unwrap();
    let (doc_id, doc) = command("outOfLane", Some(REVIEW));

    let patch = taken_patch(&in_lane, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(reads_its_pr(&patch.work), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(review_of(&next).lane_out_by_you);
    assert_eq!(lane_of(&next), Some(Lane::Held(LaneHold::TakenOutByYou)));
    let mut inbox = inbox.clone();
    inbox.insert(doc_id, doc);
    let read = read_pr(&next, &inbox, read_with(|_| {}));
    assert_eq!(read.asked, [card()]);
}

/// Only a review item Start opened can leave the lane: any other is noted, and nothing moves.
#[test]
fn out_of_lane_of_a_row_start_did_not_open_is_noted() {
    let (mut state, inbox) = opened_by("dependabot[bot]");
    state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
        .started = None;
    let (doc_id, doc) = command("outOfLane", Some(REVIEW));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::fast_lane::NOT_ON_THE_DESK)
    );
    assert!(!review_of(patch.state.as_ref().unwrap_or(&state)).lane_out_by_you);
}

/// A Request changes the user confirmed whose send was not sent: the round is answered, the
/// text kept.
fn unsent(state: &mut HudState) {
    let review = state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap();
    review.started.as_mut().unwrap().answered = true;
    review.unsent = Some(PendingSend {
        head: HEAD.to_owned(),
        event: ReviewEvent::RequestChanges,
        body: "The lock file drops a checksum.".to_owned(),
        threads: Vec::new(),
        phase: SendPhase::Confirmed,
        lane: false,
        automatic: false,
        draft: false,
        guarded: false,
        sending_at: None,
        left_at: None,
        lost_at: None,
    });
}

/// The user's unsent text always comes back on a card: green checks put no such row in the
/// lane, where nothing would ask it again and the PR could be approved by itself.
#[test]
fn an_unsent_row_read_green_is_asked_its_card_with_its_text() {
    let (mut state, inbox) = opened_by("dependabot[bot]");
    unsent(&mut state);

    let patch = read_pr(&state, &inbox, read_with(|_| {}));

    assert_eq!(patch.asked, [card()]);
    let next = patch.state.unwrap();
    assert!(matches!(
        &next.questions[&card()],
        Question::Review {
            unsent: Some(_),
            ..
        }
    ));
    assert_eq!(lane_of(&next), Some(Lane::Out));
}

/// An open card with the user's unsent text stays when a read finds the checks green.
#[test]
fn an_open_unsent_card_stays_on_a_green_read() {
    let (mut state, inbox) = opened_by("dependabot[bot]");
    unsent(&mut state);
    let carded = read_pr(&state, &inbox, read_with(running_checks));
    assert_eq!(carded.asked, [card()]);

    let green = read_pr(&carded.state.unwrap(), &inbox, read_with(|_| {}));

    let next = green.state.unwrap();
    assert!(next.questions.contains_key(&card()), "{:?}", next.questions);
}

/// A lane row whose next read finds a failed check leaves the lane and is asked its card.
#[test]
fn a_lane_row_whose_checks_turn_red_is_asked_its_card() {
    let (state, inbox) = opened_by("dependabot[bot]");
    let in_lane = read_pr(&state, &inbox, read_with(|_| {})).state.unwrap();
    assert_eq!(lane_of(&in_lane), Some(Lane::In));

    let red = read_pr(
        &in_lane,
        &inbox,
        read_with(|pr| {
            pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][0]["conclusion"] =
                json!("FAILURE");
        }),
    );

    assert_eq!(red.asked, [card()]);
    assert_eq!(
        lane_of(&red.state.unwrap()),
        Some(Lane::Held(LaneHold::ChecksNotGreen))
    );
}

/// A second "Not in the lane" is noted and changes nothing.
#[test]
fn out_of_lane_twice_is_noted() {
    let (state, inbox) = opened_by("dependabot[bot]");
    let (doc_id, doc) = command("outOfLane", Some(REVIEW));
    let out = taken_patch(&state, &inbox, &doc_id, &doc).state.unwrap();

    let again = taken_patch(&out, &inbox, &doc_id, &doc);

    assert_eq!(
        note_of_any(&again.inbox[&doc_id]),
        Some(crate::domain::fast_lane::ALREADY_OUT)
    );
}
