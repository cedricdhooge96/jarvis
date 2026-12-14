//! Review desk Task 15: APPROVE n asks one confirm card over the lane rows; its Confirm sends
//! each row's approval through the one review write, checked at its read against the head and
//! the lane; on Automatic a lane row is approved by itself, once, with no card.

use super::*;

use crate::domain::batch_view::{Focus, focus_of_question};
use crate::domain::fast_lane::{HeadChecks, Lane, LaneHold, lane};
use crate::domain::item::Item;
use crate::domain::lane_approval::{LaneFacts, NO_LANE_ROWS, NOT_THE_REVIEWS_BATCH, OPEN_ALREADY};
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::pr_facts::{CheckCounts, PrRead, fetched_at};
use crate::domain::quick_read::{QuickRead, ReadRisk};
use crate::domain::review_card::card_id;
use crate::domain::review_items::{RequestedReview, ReviewStart};
use crate::domain::review_write::{
    HEAD_MOVED, ReviewEvent, SendError, SendOutcome, SendPhase, lost_at_restart,
};
use crate::domain::workspace::Paused;

/// Dependabot's bump in acme/api.
const API: &str = "acme-api-482";
/// Dependabot's bump in acme/web-app.
const WEB: &str = "acme-web-app-77";
/// The head of the shared case "ready to merge" (its checks passed), which every read below is
/// made of.
const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";
/// A later push.
const MOVED: &str = "4444444444444444444444444444444444444444";

/// Dependabot's patch bump `n` in `repo` at [`HEAD`], in batch `b1`, read by rule there, opened
/// there by Start (`automatic` as its card said) and its checks read green: a lane row.
fn lane_row(repo: &str, n: u32, automatic: bool) -> Item {
    let mut item: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.batch = Some(first_batch());
    item.repo = repo.to_owned();
    item.n = crate::domain::ItemNumber::Int(n);
    item.pr.as_mut().unwrap().number = n;
    let review = item.requested_review.as_mut().unwrap();
    review.head = HEAD.to_owned();
    review.changes.as_mut().unwrap().head = HEAD.to_owned();
    review.read.as_mut().unwrap().head = HEAD.to_owned();
    review.started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: Timestamp::new("2026-11-01T11:00:00.000Z").unwrap(),
        automatic,
        answered: false,
        kept: false,
        by_rule: false,
    });
    review.checks = Some(HeadChecks {
        head: HEAD.to_owned(),
        counts: CheckCounts {
            pass: 2,
            ..CheckCounts::default()
        },
        truncated: false,
    });
    item
}

/// An open Reviews batch `b1` holding the lane rows of `rows` (`(repo, n, automatic)`).
fn desk(rows: &[(&str, u32, bool)]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state.items.clear();
    state.questions.clear();
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    for (repo, n, automatic) in rows {
        let id = item_id(&format!("{}-{n}", repo.replace('/', "-")));
        state.items.insert(id, lane_row(repo, *n, *automatic));
    }
    (state, inbox)
}

/// The two rows of acme/api and acme/web-app, both on Ask me.
fn two_rows() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    desk(&[("acme/api", 482, false), ("acme/web-app", 77, false)])
}

/// `inbox` with `repo`'s Review request flow on Automatic for each step of `steps`
/// (`sendReview`, `merge`), in its own layer, as the desktop sets it: newer than the layer the
/// running batch's inbox holds, which it replaces.
fn automatic_in(inbox: &mut BTreeMap<InboxId, InboxDoc>, repo: &str, steps: &[&str]) {
    let steps: serde_json::Map<String, Value> = steps
        .iter()
        .map(|step| ((*step).to_owned(), json!({"decides": "automatic"})))
        .collect();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": repo,
        "layer": {"flows": {"review-request": {"steps": steps}}},
        "at": "2026-11-01T11:30:00.000Z", "doneAt": "2026-11-01T11:30:00.000Z", "note": null
    }))
    .unwrap();
    let id = id(&format!("1793532600000-flows-{}", repo.replace('/', "")));
    inbox.insert(id, doc);
}

fn review_of<'a>(state: &'a HudState, item: &str) -> &'a RequestedReview {
    state.items[&item_id(item)]
        .requested_review
        .as_ref()
        .unwrap()
}

fn review_mut<'a>(state: &'a mut HudState, item: &str) -> &'a mut RequestedReview {
    state
        .items
        .get_mut(&item_id(item))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
}

fn lane_of(state: &HudState, item: &str) -> Option<Lane> {
    lane(&state.items[&item_id(item)])
}

fn lines(state: &HudState, item: &str) -> Vec<String> {
    state.items[&item_id(item)]
        .lines_since(None)
        .map(str::to_owned)
        .collect()
}

/// The `batchSettings` doc of APPROVE n on batch `batch`.
fn approve_lane_on(batch: &str) -> (InboxId, InboxDoc) {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": batch, "newItems": null, "close": false,
        "approveLane": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400500-batchSettings-a"), doc)
}

fn note_of_settings(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::BatchSettings { note, .. } => note.as_deref(),
        _ => Some("another kind"),
    }
}

/// The confirm card's id.
fn card() -> QuestionId {
    qid("b1-approve-1")
}

fn facts_of(state: &HudState) -> &LaneFacts {
    match &state.questions[&card()] {
        Question::Choice {
            lane: Some(facts), ..
        } => facts,
        other => panic!("{other:?}"),
    }
}

/// APPROVE n taken on `state`: its patch, and the state and inbox it leaves.
fn approve_lane(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = approve_lane_on("b1");
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox.clone());
    let next = patch.state.clone().unwrap_or_else(|| state.clone());
    (patch, next, inbox)
}

/// `answer` taken on the confirm card of `state`.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    answer: &str,
) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = answer_to(state, &card(), answer);
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox.clone());
    let next = patch.state.clone().unwrap_or_else(|| state.clone());
    (patch, next, inbox)
}

/// APPROVE n and its Confirm on `state`.
fn confirmed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (_, asked, inbox) = approve_lane(state, inbox);
    let rows = facts_of(&asked).rows.len();
    answered(&asked, &inbox, &format!("Confirm {rows}"))
}

/// A read of `item`'s PR #`number` at `head`, its checks as `edit` leaves them.
fn read_of(head: &str, edit: impl FnOnce(&mut Value)) -> PrRead {
    let read = read_of_edited_case("ready to merge", |pr| {
        pr["headRefOid"] = json!(head);
        edit(pr);
    });
    fetched_at(read, now())
}

/// What one read `read` of `item`'s PR commits.
fn read_pr(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &str,
    read: PrRead,
) -> Patch {
    let number = state.items[&item_id(item)].pr.as_ref().unwrap().number;
    let outcome = WorkOutcome::PrRead {
        item: item_id(item),
        number,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

/// A green read of `item`'s PR at [`HEAD`]: its patch and the state it leaves.
fn read_green(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &str,
) -> (Patch, HudState) {
    let patch = read_pr(state, inbox, item, read_of(HEAD, |_| {}));
    let next = patch.state.clone().unwrap_or_else(|| state.clone());
    (patch, next)
}

/// What GitHub's answer `result` to `item`'s approval at [`HEAD`] commits.
fn review_sent(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &str,
    result: Result<SendOutcome, SendError>,
) -> HudState {
    let outcome = WorkOutcome::ReviewSent {
        item: item_id(item),
        commit: HEAD.to_owned(),
        event: ReviewEvent::Approve,
        result,
    };
    let patch = apply_at(
        state,
        inbox,
        &crate::domain::rules::tests::result(START, outcome),
    )
    .unwrap();
    patch.state.unwrap_or_else(|| state.clone())
}

fn approved_at_head() -> SendOutcome {
    SendOutcome::Sent {
        commit: HEAD.to_owned(),
        at: None,
        left_at: now(),
    }
}

/// The items `work` reads the PR of, in order.
fn reads(work: &[Work]) -> Vec<&str> {
    work.iter()
        .filter_map(|work| match work {
            Work::ReadPr { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect()
}

/// The approvals `work` sends: each item and the commit it names.
fn approvals(work: &[Work]) -> Vec<(&str, &str)> {
    work.iter()
        .filter_map(|work| match work {
            Work::SubmitReview {
                item,
                commit,
                event: ReviewEvent::Approve,
                body,
                ..
            } => {
                assert_eq!(body, "", "a lane approval has no text");
                Some((item.as_str(), commit.as_str()))
            }
            _ => None,
        })
        .collect()
}

/// APPROVE n asks one card in NEEDS YOU that lists every row, none left out, with what a
/// Confirm sends.
#[test]
fn approve_lane_asks_one_confirm_card_listing_every_row() {
    let (state, inbox) = two_rows();

    let (patch, next, inbox) = approve_lane(&state, &inbox);

    assert_eq!(patch.asked, [card()]);
    let doc = &inbox[&approve_lane_on("b1").0];
    assert_eq!(note_of_settings(doc), None);
    let Question::Choice {
        item,
        options,
        evidence,
        lane: Some(facts),
        ..
    } = &next.questions[&card()]
    else {
        panic!("{:?}", next.questions)
    };
    assert_eq!(item, &None);
    assert_eq!(options, &["Back", "Confirm 2"]);
    assert_eq!(
        evidence,
        "acme/api #482 Bump serde from 1.0.210 to 1.0.215\n\
         acme/web-app #77 Bump serde from 1.0.210 to 1.0.215"
    );
    assert!(!evidence.contains("more"));
    let rows: Vec<(&str, &str)> = facts
        .rows
        .iter()
        .map(|row| (row.item.as_str(), row.head.as_str()))
        .collect();
    assert_eq!(rows, [(API, HEAD), (WEB, HEAD)]);
    assert_eq!(
        facts.line,
        "2 approvals with no text go to GitHub, in 2 repositories, each for the commit Jarvis \
         read."
    );
    assert!(reads(&patch.work).is_empty(), "nothing is read at the ask");
    assert!(
        approvals(&patch.work).is_empty(),
        "nothing is sent at the ask"
    );
}

/// The card has no Item: its id makes it the Reviews batch's, so it shows under its chip.
#[test]
fn the_confirm_card_belongs_to_its_batch() {
    let (state, inbox) = two_rows();

    let (_, next, _) = approve_lane(&state, &inbox);

    assert_eq!(
        focus_of_question(&next, &card()),
        Some(Focus::Batch(first_batch()))
    );
}

/// APPROVE n is the Reviews batch's alone.
#[test]
fn approve_lane_on_another_batch_asks_nothing() {
    let (mut state, inbox) = two_rows();
    state
        .workspace
        .batches
        .get_mut(&first_batch())
        .unwrap()
        .source = crate::domain::Source::List {
        refs: vec!["acme/api#482".to_owned()],
    };

    let (patch, _, inbox) = approve_lane(&state, &inbox);

    assert_eq!(patch.asked, [] as [QuestionId; 0]);
    assert_eq!(
        note_of_settings(&inbox[&approve_lane_on("b1").0]),
        Some(NOT_THE_REVIEWS_BATCH)
    );
}

#[test]
fn back_sends_nothing() {
    let (state, inbox) = two_rows();
    let (_, asked, inbox) = approve_lane(&state, &inbox);

    let (patch, next, inbox) = answered(&asked, &inbox, "Back");

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert_eq!(review_of(&next, API).pending_send, None);
    assert_eq!(lane_of(&next, API), Some(Lane::In));
    // The card is answered: APPROVE n asks a new one.
    let (again, _, _) = approve_lane(&next, &inbox);
    assert_eq!(again.asked, [qid("b1-approve-2")]);
}

#[test]
fn a_dismiss_of_the_confirm_card_approves_nothing() {
    let (state, inbox) = two_rows();
    let (_, asked, inbox) = approve_lane(&state, &inbox);
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "dismiss", "question": card().as_str(),
        "questionAskedAt": asked.questions[&card()].asked_at(),
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let doc_id = id("1793534400600-dismiss-d");

    let patch = taken_patch(&asked, &inbox, &doc_id, &doc);

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&card()));
    assert_eq!(review_of(&next, API).pending_send, None);
}

/// The card takes one of its options, as the Failure card: a free answer and a clarify are
/// refused, and the card stays open.
#[test]
fn a_free_answer_to_the_confirm_card_approves_nothing() {
    let (state, inbox) = two_rows();
    let (_, asked, inbox) = approve_lane(&state, &inbox);

    let (patch, next, inbox) = answered(&asked, &inbox, "yes, approve them all");

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let doc = patch.inbox.values().next().unwrap();
    assert_eq!(
        note_of_any(doc),
        Some(crate::domain::answers::ONE_OF_ITS_OPTIONS)
    );
    assert_eq!(review_of(&next, API).pending_send, None);
    // Still open: the right option still confirms.
    let (confirm, _, _) = answered(&next, &inbox, "Confirm 2");
    assert_eq!(reads(&confirm.work), [API, WEB]);
}

#[test]
fn a_second_approve_lane_asks_no_second_card() {
    let (state, inbox) = two_rows();
    let (_, asked, inbox) = approve_lane(&state, &inbox);

    let (patch, next, inbox) = approve_lane(&asked, &inbox);

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert_eq!(next.questions.len(), 1);
    let (doc_id, _) = approve_lane_on("b1");
    assert_eq!(note_of_settings(&inbox[&doc_id]), Some(OPEN_ALREADY));
}

#[test]
fn approve_lane_with_no_lane_row_asks_nothing() {
    let (mut state, inbox) = two_rows();
    for item in [API, WEB] {
        review_mut(&mut state, item).checks = None;
    }

    let (patch, _, inbox) = approve_lane(&state, &inbox);

    assert_eq!(patch.asked, [] as [QuestionId; 0]);
    assert_eq!(
        note_of_settings(&inbox[&approve_lane_on("b1").0]),
        Some(NO_LANE_ROWS)
    );
}

/// Confirm reads each PR first; each read sends one approval with no text, at the head it read.
#[test]
fn confirm_sends_one_approval_per_row_at_the_head_it_read() {
    let (state, inbox) = two_rows();

    let (patch, confirmed, inbox) = confirmed(&state, &inbox);

    assert_eq!(reads(&patch.work), [API, WEB]);
    assert!(
        approvals(&patch.work).is_empty(),
        "only reads at the confirm"
    );
    let send = review_of(&confirmed, API).pending_send.as_ref().unwrap();
    assert!(send.lane);
    assert_eq!(send.event, ReviewEvent::Approve);
    // The row stays in the lane while its own approval goes.
    assert_eq!(lane_of(&confirmed, API), Some(Lane::In));

    let (read, _) = read_green(&confirmed, &inbox, API);

    assert_eq!(approvals(&read.work), [(API, HEAD)]);
}

/// Review Focus 4: a push after the ask: the approval would name a head nobody read, so it is
/// not sent, and the row goes back to the next start card.
#[test]
fn a_row_whose_head_moved_is_not_approved() {
    let (state, inbox) = two_rows();
    let (_, confirmed, inbox) = confirmed(&state, &inbox);

    let read = read_pr(&confirmed, &inbox, API, read_of(MOVED, |_| {}));

    assert!(approvals(&read.work).is_empty(), "{:?}", read.work);
    let next = read.state.unwrap();
    assert!(lines(&next, API).contains(&HEAD_MOVED.to_owned()));
    let review = review_of(&next, API);
    assert_eq!(review.pending_send, None);
    assert_eq!(review.unsent, None, "a lane approval keeps no text");
}

/// At the read the checks are no longer green: not approved, and the row goes to ONE AT A
/// TIME with its reason and its card.
#[test]
fn a_row_whose_checks_turned_red_goes_to_one_at_a_time() {
    let (state, inbox) = two_rows();
    let (_, confirmed, inbox) = confirmed(&state, &inbox);

    let read = read_pr(
        &confirmed,
        &inbox,
        API,
        read_of(HEAD, |pr| {
            pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][0]["conclusion"] =
                json!("FAILURE");
        }),
    );

    assert!(approvals(&read.work).is_empty(), "{:?}", read.work);
    let next = read.state.unwrap();
    assert!(
        lines(&next, API).contains(&"not approved: checks not green".to_owned()),
        "{:?}",
        lines(&next, API)
    );
    assert_eq!(review_of(&next, API).pending_send, None);
    assert_eq!(
        lane_of(&next, API),
        Some(Lane::Held(LaneHold::ChecksNotGreen))
    );
    assert_eq!(read.asked, [card_id(&item_id(API), HEAD)]);
}

/// "Not in the lane" between the ask and the Confirm: the row is in the set but is not
/// approved, with its reason.
#[test]
fn a_row_taken_out_after_the_ask_is_not_approved() {
    let (state, inbox) = two_rows();
    let (_, asked, inbox) = approve_lane(&state, &inbox);
    let (doc_id, doc) = command("outOfLane", Some(API));
    let out = taken_patch(&asked, &inbox, &doc_id, &doc).state.unwrap();

    let (patch, next, _) = answered(&out, &inbox, "Confirm 2");

    assert_eq!(reads(&patch.work), [WEB]);
    assert!(lines(&next, API).contains(&"not approved: taken out by you".to_owned()));
    assert_eq!(review_of(&next, API).pending_send, None);
}

/// The set is fixed at the ask: a row that enters the lane later waits for the next APPROVE n.
#[test]
fn a_row_that_enters_after_the_ask_is_not_in_the_set() {
    let (mut state, inbox) = two_rows();
    review_mut(&mut state, WEB).checks = None;
    let (_, asked, inbox) = approve_lane(&state, &inbox);
    assert_eq!(facts_of(&asked).rows.len(), 1);
    let (_, entered) = read_green(&asked, &inbox, WEB);
    assert_eq!(lane_of(&entered, WEB), Some(Lane::In));

    let (patch, next, _) = answered(&entered, &inbox, "Confirm 1");

    assert_eq!(reads(&patch.work), [API]);
    assert_eq!(review_of(&next, WEB).pending_send, None);
}

/// One approval GitHub refuses: the other is approved and leaves the lane; the failed row stays
/// in the lane with its reason, and the card says "1 approved, 1 failed".
#[test]
fn a_partial_failure_keeps_failed_rows_in_the_lane() {
    let (state, inbox) = two_rows();
    let (_, confirmed, inbox) = confirmed(&state, &inbox);
    let (_, read) = read_green(&confirmed, &inbox, API);
    let (_, read) = read_green(&read, &inbox, WEB);
    assert_eq!(facts_of(&read).result, None, "both still on their way");

    let one = review_sent(&read, &inbox, API, Ok(approved_at_head()));
    let both = review_sent(
        &one,
        &inbox,
        WEB,
        Err(SendError::Refused("Something went wrong".to_owned())),
    );

    assert_eq!(lane_of(&both, WEB), Some(Lane::In));
    let failed = review_of(&both, WEB);
    assert_eq!(failed.pending_send, None);
    assert_eq!(failed.unsent, None);
    assert!(
        lines(&both, WEB).contains(&"could not send the review: Something went wrong".to_owned())
    );
    assert_eq!(
        facts_of(&both).result.as_deref(),
        Some("1 approved, 1 failed")
    );
}

/// An approval GitHub took answers the row's round: it leaves the lane, so no later APPROVE n
/// or Automatic approves it again.
#[test]
fn an_approved_row_leaves_the_lane() {
    let (state, inbox) = two_rows();
    let (_, confirmed, inbox) = confirmed(&state, &inbox);
    let (_, read) = read_green(&confirmed, &inbox, API);

    let next = review_sent(&read, &inbox, API, Ok(approved_at_head()));

    let review = review_of(&next, API);
    assert_eq!(review.approved_head.as_deref(), Some(HEAD));
    assert!(review.started.as_ref().unwrap().answered);
    assert_eq!(lane_of(&next, API), Some(Lane::Out));
    assert!(
        !next.questions.contains_key(&card_id(&item_id(API), HEAD)),
        "an answered round asks no card"
    );
}

/// An engine restart after the Confirm, before the read: the read sends the approval once, and
/// a second read sends nothing more.
#[test]
fn a_restart_between_confirm_and_the_read_sends_once() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, mut confirmed, inbox) = confirmed(&state, &inbox);
    let item = confirmed.items.get_mut(&item_id(API)).unwrap();
    lost_at_restart(item, false, &now());
    assert_eq!(
        review_of(&confirmed, API)
            .pending_send
            .as_ref()
            .unwrap()
            .phase,
        SendPhase::Confirmed
    );

    let (first, after) = read_green(&confirmed, &inbox, API);
    let (second, _) = read_green(&after, &inbox, API);

    assert_eq!(approvals(&first.work), [(API, HEAD)]);
    assert!(approvals(&second.work).is_empty(), "{:?}", second.work);
}

/// F4: a row started under Ask me stays on the card after its repository switched to
/// Automatic: the switch approves no row of an earlier Start.
#[test]
fn a_row_started_on_ask_me_stays_in_the_confirm_set_after_a_switch_to_automatic() {
    let (state, mut inbox) = desk(&[("acme/api", 482, false)]);
    automatic_in(&mut inbox, "acme/api", &["sendReview"]);

    let (patch, next, _) = approve_lane(&state, &inbox);

    assert_eq!(patch.asked, [card()]);
    assert_eq!(facts_of(&next).rows[0].item, item_id(API));
}

// Send review on Automatic.

/// A model read of low risk proposing an approval, of `head`.
fn low_read(head: &str) -> QuickRead {
    QuickRead {
        head: head.to_owned(),
        summary: "A patch bump of serde.".to_owned(),
        risk: ReadRisk::Low,
        proposed: Some(ReviewEvent::Approve),
        draft: None,
        by_rule: false,
        over_cap: false,
        error: None,
        at: now(),
    }
}

/// What the quick read `outcome` of `item` at [`HEAD`] commits.
fn read_ends(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &str,
    outcome: Result<QuickRead, String>,
) -> Patch {
    let outcome = WorkOutcome::QuickRead {
        item: item_id(item),
        head: HEAD.to_owned(),
        outcome,
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

/// A lane row of acme/api, Start on Automatic, whose quick read is still to come.
fn automatic_desk() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = desk(&[("acme/api", 482, true)]);
    review_mut(&mut state, API).read = None;
    automatic_in(&mut inbox, "acme/api", &["sendReview"]);
    (state, inbox)
}

#[test]
fn on_automatic_a_lane_row_is_approved_when_its_read_ends() {
    let (state, inbox) = automatic_desk();

    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)));

    assert_eq!(reads(&landed.work), [API]);
    assert!(landed.asked.is_empty(), "no card: {:?}", landed.asked);
    let next = landed.state.unwrap();
    assert!(review_of(&next, API).pending_send.as_ref().unwrap().lane);
    let (read, _) = read_green(&next, &inbox, API);
    assert_eq!(approvals(&read.work), [(API, HEAD)]);
}

#[test]
fn on_automatic_nothing_is_approved_before_start() {
    let (mut state, inbox) = automatic_desk();
    review_mut(&mut state, API).started = None;

    let (patch, next) = read_green(&state, &inbox, API);

    assert_eq!(approvals(&patch.work), [] as [(&str, &str); 0]);
    assert!(reads(&patch.work).is_empty(), "{:?}", patch.work);
    assert_eq!(review_of(&next, API).pending_send, None);
}

#[test]
fn on_automatic_a_failed_read_approves_nothing() {
    let (state, inbox) = automatic_desk();

    let landed = read_ends(&state, &inbox, API, Err("the call timed out".to_owned()));

    let next = landed.state.unwrap();
    assert_eq!(review_of(&next, API).pending_send, None);
    assert_eq!(lane_of(&next, API), Some(Lane::Held(LaneHold::ReadFailed)));
}

#[test]
fn on_automatic_a_moved_head_is_not_approved() {
    let (state, inbox) = automatic_desk();
    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)))
        .state
        .unwrap();

    let read = read_pr(&landed, &inbox, API, read_of(MOVED, |_| {}));

    assert!(approvals(&read.work).is_empty(), "{:?}", read.work);
    let next = read.state.unwrap();
    assert!(lines(&next, API).contains(&HEAD_MOVED.to_owned()));
    assert_eq!(review_of(&next, API).pending_send, None);
}

/// A Start made while the repository was on Ask me: a later switch to Automatic sends nothing
/// by itself.
#[test]
fn a_switch_to_automatic_approves_no_row_of_an_earlier_start() {
    let (mut state, inbox) = automatic_desk();
    review_mut(&mut state, API)
        .started
        .as_mut()
        .unwrap()
        .automatic = false;

    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)));

    assert!(reads(&landed.work).is_empty(), "{:?}", landed.work);
    assert_eq!(review_of(&landed.state.unwrap(), API).pending_send, None);
}

/// GitHub refused the approval Automatic sent: it is not sent again by itself on that head;
/// the row stays in the lane and waits for APPROVE n.
#[test]
fn on_automatic_a_failed_approval_is_not_sent_again_by_itself() {
    let (state, inbox) = automatic_desk();
    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)))
        .state
        .unwrap();
    let (_, read) = read_green(&landed, &inbox, API);
    let failed = review_sent(
        &read,
        &inbox,
        API,
        Err(SendError::Refused("Something went wrong".to_owned())),
    );

    let (again, after) = read_green(&failed, &inbox, API);

    assert!(approvals(&again.work).is_empty(), "{:?}", again.work);
    assert!(reads(&again.work).is_empty(), "{:?}", again.work);
    assert_eq!(review_of(&after, API).pending_send, None);
    assert_eq!(lane_of(&after, API), Some(Lane::In));
    let (asked, _, _) = approve_lane(&after, &inbox);
    assert_eq!(asked.asked, [card()]);
}

/// The pause holds the approval Automatic sends, as every review write.
#[test]
fn the_pause_holds_an_automatic_lane_approval() {
    let (mut state, inbox) = automatic_desk();
    state.workspace.paused = Some(Paused {
        at: now(),
        held: Vec::new(),
        before: BTreeMap::new(),
    });
    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)))
        .state
        .unwrap();

    let (read, next) = read_green(&landed, &inbox, API);

    assert!(approvals(&read.work).is_empty(), "{:?}", read.work);
    let held = &next.workspace.paused.as_ref().unwrap().held;
    assert_eq!(approvals(held), [(API, HEAD)]);
}

/// Automatic in acme/api only: its row is approved by itself, and acme/web-app's row is the
/// confirm card's only row.
#[test]
fn automatic_in_one_repository_leaves_the_other_on_the_card() {
    let (state, mut inbox) = desk(&[("acme/api", 482, true), ("acme/web-app", 77, false)]);
    automatic_in(&mut inbox, "acme/api", &["sendReview"]);

    let (patch, next, _) = approve_lane(&state, &inbox);

    assert_eq!(reads(&patch.work), [API], "acme/api's row goes by itself");
    let rows: Vec<&str> = facts_of(&next)
        .rows
        .iter()
        .map(|row| row.item.as_str())
        .collect();
    assert_eq!(rows, [WEB]);
}

/// The start card says before Start which repositories approve the lane by themselves, and
/// those whose bot PRs then merge; Start reads it back for each row.
#[test]
fn on_automatic_the_start_card_says_so() {
    let (mut state, mut inbox) = two_rows();
    for item in [API, WEB] {
        let review = review_mut(&mut state, item);
        review.started = None;
        review.listed_at = None;
    }
    automatic_in(&mut inbox, "acme/api", &["sendReview", "merge"]);
    let mut after = crate::domain::batch_view::view(&state, &Focus::Batch(first_batch()));

    crate::domain::review_start::card(&mut after, &inbox, &now());

    let (note, automatic) = after
        .questions
        .values()
        .find_map(|question| match question {
            Question::Start {
                note, automatic, ..
            } => Some((note.clone(), automatic.clone())),
            _ => None,
        })
        .unwrap();
    let api = RepoName::new("acme/api").unwrap();
    assert_eq!(
        automatic,
        Some(crate::domain::StartAutomatic {
            approves_in: vec![api.clone()],
            merges_in: vec![api],
        })
    );
    // The fact is its own field: the note says only the reads.
    assert_eq!(note.as_deref(), Some("2 new: 2 reads kept"));
}

/// Board R.2: a repository whose Merge step is Automatic is named for its merges whatever its
/// Send review step says, but Start approves nothing by itself there: its row's Start record is
/// not automatic.
#[test]
fn on_automatic_merge_alone_the_card_names_the_merge_and_start_approves_nothing() {
    let (mut state, mut inbox) = two_rows();
    for item in [API, WEB] {
        let review = review_mut(&mut state, item);
        review.started = None;
        review.listed_at = None;
    }
    automatic_in(&mut inbox, "acme/api", &["sendReview"]);
    automatic_in(&mut inbox, "acme/web-app", &["merge"]);
    let mut after = crate::domain::batch_view::view(&state, &Focus::Batch(first_batch()));

    crate::domain::review_start::card(&mut after, &inbox, &now());

    let (id, question) = after
        .questions
        .iter()
        .find(|(_, question)| matches!(question, Question::Start { .. }))
        .map(|(id, question)| (id.clone(), question.clone()))
        .unwrap();
    let Question::Start { automatic, .. } = &question else {
        panic!();
    };
    assert_eq!(
        automatic,
        &Some(crate::domain::StartAutomatic {
            approves_in: vec![RepoName::new("acme/api").unwrap()],
            merges_in: vec![RepoName::new("acme/web-app").unwrap()],
        })
    );
    crate::domain::review_start::answered(&mut after, (&id, &question), true, &[], &now());
    let automatic_of = |item: &str| review_of(&after, item).started.as_ref().unwrap().automatic;
    assert!(automatic_of(API));
    assert!(
        !automatic_of(WEB),
        "Merge on Automatic approves nothing by itself"
    );
}

/// A held row of an Automatic repository is approved by nobody: it asks its card.
#[test]
fn on_automatic_a_held_row_still_asks_its_card() {
    let (mut state, inbox) = automatic_desk();
    review_mut(&mut state, API).read = Some(low_read(HEAD));
    review_mut(&mut state, API).checks = None;

    let read = read_pr(
        &state,
        &inbox,
        API,
        read_of(HEAD, |pr| {
            pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][0]["conclusion"] =
                json!("FAILURE");
        }),
    );

    assert_eq!(approvals(&read.work), [] as [(&str, &str); 0]);
    assert_eq!(read.asked, [card_id(&item_id(API), HEAD)]);
    assert_eq!(review_of(&read.state.unwrap(), API).pending_send, None);
}

/// The second sentence names each repository whose Merge step is Automatic, and how many
/// trusted bots' PRs of the set then merge there.
#[test]
fn the_confirm_line_names_the_bot_prs_that_then_merge() {
    let (mut state, mut inbox) = desk(&[
        ("acme/api", 482, false),
        ("acme/web-app", 77, false),
        ("acme/web-app", 78, false),
        ("acme/engine-core", 9, false),
    ]);
    let teammates = review_mut(&mut state, "acme-engine-core-9");
    teammates.author = "teammate-a".to_owned();
    teammates.author_is_bot = false;
    let changes = teammates.changes.as_mut().unwrap();
    changes.kind = crate::domain::change_facts::ChangeKind::Docs;
    changes.bot_commits_only = false;
    automatic_in(&mut inbox, "acme/web-app", &["merge"]);
    automatic_in(&mut inbox, "acme/engine-core", &["merge"]);

    let (_, next, _) = approve_lane(&state, &inbox);

    assert_eq!(
        facts_of(&next).line,
        "4 approvals with no text go to GitHub, in 3 repositories, each for the commit Jarvis \
         read. Then the 2 bot PRs in acme/web-app merge by their Merge step."
    );
}

// Task 15 fix round 1.

/// A read of #482 at [`HEAD`] that holds the user's (`dev-a`) own latest review `state` there.
fn read_with_mine(state: &str) -> PrRead {
    read_of(HEAD, |pr| {
        pr["latestReviews"]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "state": state, "submittedAt": "2026-11-01T11:59:00.000Z",
                "author": {"login": "dev-a", "__typename": "User", "id": "U_dev_a"},
                "commit": {"oid": HEAD},
            }));
    })
}

/// Finding 1: the user asked for changes on GitHub after the lane read: the read that would send
/// the approval sees that review first, so nothing overrides what the user said.
#[test]
fn a_change_request_on_github_before_the_send_is_not_overridden() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, confirmed, inbox) = confirmed(&state, &inbox);

    let read = read_pr(&confirmed, &inbox, API, read_with_mine("CHANGES_REQUESTED"));

    assert_eq!(approvals(&read.work), [] as [(&str, &str); 0]);
    let next = read.state.unwrap();
    assert!(
        lines(&next, API).contains(&"not approved: no longer in the fast lane".to_owned()),
        "{:?}",
        lines(&next, API)
    );
    assert_eq!(review_of(&next, API).pending_send, None);
}

/// The pause holding #482's approval, sent by its Confirm: the state once the read held it.
fn held_by_the_pause(
    state: HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let mut state = state;
    state.workspace.paused = Some(Paused {
        at: now(),
        held: Vec::new(),
        before: BTreeMap::new(),
    });
    let (_, confirmed, inbox) = confirmed(&state, inbox);
    let (_, held) = read_green(&confirmed, &inbox, API);
    assert_eq!(
        approvals(&held.workspace.paused.as_ref().unwrap().held),
        [(API, HEAD)]
    );
    (held, inbox)
}

/// The `resume` command taken on `state`.
fn resumed_on(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, doc) = command("resume", None);
    taken_patch(state, inbox, &doc_id, &doc)
}

/// Finding 2: "Not in the lane" while the pause held the approval: Resume sends nothing.
#[test]
fn a_row_taken_out_during_the_pause_is_not_approved_at_resume() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (held, inbox) = held_by_the_pause(state, &inbox);
    let (doc_id, doc) = command("outOfLane", Some(API));
    let out = taken_patch(&held, &inbox, &doc_id, &doc).state.unwrap();

    let resumed = resumed_on(&out, &inbox);

    assert_eq!(approvals(&resumed.work), [] as [(&str, &str); 0]);
    let next = resumed.state.unwrap();
    assert_eq!(review_of(&next, API).pending_send, None);
    assert!(lines(&next, API).contains(&"not approved: taken out by you".to_owned()));
}

/// Finding 2: the checks turned red while the pause held the approval.
#[test]
fn a_row_whose_checks_turned_red_during_the_pause_is_not_approved_at_resume() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (held, inbox) = held_by_the_pause(state, &inbox);
    let red =
        read_pr(
            &held,
            &inbox,
            API,
            read_of(HEAD, |pr| {
                pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][0]
                    ["conclusion"] = json!("FAILURE");
            }),
        )
        .state
        .unwrap();

    let resumed = resumed_on(&red, &inbox);

    assert_eq!(approvals(&resumed.work), [] as [(&str, &str); 0]);
    let next = resumed.state.unwrap();
    assert_eq!(review_of(&next, API).pending_send, None);
    assert!(lines(&next, API).contains(&"not approved: checks not green".to_owned()));
}

/// Finding 2: an approval Automatic sent, held by the pause while Send review went back to Ask
/// me: Resume sends nothing.
#[test]
fn an_automatic_approval_held_while_send_review_went_back_to_ask_me_is_not_sent() {
    let (mut state, mut inbox) = automatic_desk();
    state.workspace.paused = Some(Paused {
        at: now(),
        held: Vec::new(),
        before: BTreeMap::new(),
    });
    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)))
        .state
        .unwrap();
    let (_, held) = read_green(&landed, &inbox, API);
    assert_eq!(
        approvals(&held.workspace.paused.as_ref().unwrap().held),
        [(API, HEAD)]
    );
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/api",
        "layer": {"flows": {"review-request": {"steps": {"sendReview": {"decides": "askMe"}}}}},
        "at": "2026-11-01T11:45:00.000Z", "doneAt": "2026-11-01T11:45:00.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793533500000-flows-askme"), doc);

    let resumed = resumed_on(&held, &inbox);

    assert_eq!(approvals(&resumed.work), [] as [(&str, &str); 0]);
    let next = resumed.state.unwrap();
    assert_eq!(review_of(&next, API).pending_send, None);
    assert!(
        lines(&next, API).contains(&"not approved: Send review is on Ask me now".to_owned()),
        "{:?}",
        lines(&next, API)
    );
}

/// Finding 3: an Approve of an earlier round is no sign that this lane send went: a refused
/// send leaves the row in the lane, its round not answered.
#[test]
fn a_refused_lane_send_is_not_taken_for_an_older_approval() {
    let (mut state, inbox) = desk(&[("acme/api", 482, false)]);
    review_mut(&mut state, API).verdict = Some(crate::domain::review_items::SentVerdict {
        event: ReviewEvent::Approve,
        commit: MOVED.to_owned(),
        at: None,
        on_github: false,
    });
    let (_, confirmed, inbox) = confirmed(&state, &inbox);
    let (_, read) = read_green(&confirmed, &inbox, API);

    let refused = review_sent(
        &read,
        &inbox,
        API,
        Err(SendError::Refused("Something went wrong".to_owned())),
    );

    assert!(!review_of(&refused, API).started.as_ref().unwrap().answered);
    assert_eq!(lane_of(&refused, API), Some(Lane::In));
    assert_eq!(facts_of(&refused).result.as_deref(), Some("1 failed"));
}

/// The confirm card's JSON with its volatile `askedAt` left out.
fn without_asked_at(question: &Question) -> Value {
    let mut value = serde_json::to_value(question).unwrap();
    value.as_object_mut().unwrap().remove("askedAt");
    value
}

/// A sample of `fixtures/samples/`, its `askedAt` left out.
fn sample(text: &str) -> Value {
    let mut value: Value = serde_json::from_str(text).unwrap();
    value.as_object_mut().unwrap().remove("askedAt");
    value
}

/// Finding 4: the HUD's samples are what the engine asks: a card over Dependabot's bump in
/// acme/api (whose Merge step is Automatic) and a row in acme/web-app, then that card once one
/// approval went and one was refused.
#[test]
fn the_card_is_the_huds_sample() {
    let (state, mut inbox) = two_rows();
    automatic_in(&mut inbox, "acme/api", &["merge"]);
    let (_, asked, inbox) = approve_lane(&state, &inbox);

    assert_eq!(
        without_asked_at(&asked.questions[&card()]),
        sample(include_str!(
            "../../../../../fixtures/samples/question-choice-lane.json"
        ))
    );

    let (_, confirmed, inbox) = answered(&asked, &inbox, "Confirm 2");
    let (_, read) = read_green(&confirmed, &inbox, API);
    let (_, read) = read_green(&read, &inbox, WEB);
    let one = review_sent(&read, &inbox, API, Ok(approved_at_head()));
    let settled = review_sent(
        &one,
        &inbox,
        WEB,
        Err(SendError::Refused("Something went wrong".to_owned())),
    );
    assert_eq!(
        without_asked_at(&settled.questions[&card()]),
        sample(include_str!(
            "../../../../../fixtures/samples/question-choice-lane-settled.json"
        ))
    );
}

/// Minor f: a Start of an older head said Automatic; the head now in the lane on its facts was
/// never started, so nothing approves it.
#[test]
fn an_automatic_start_of_an_older_head_approves_nothing() {
    let (mut state, inbox) = automatic_desk();
    review_mut(&mut state, API).started.as_mut().unwrap().head = MOVED.to_owned();

    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)));
    let (read, _) = read_green(&state, &inbox, API);

    for work in [&landed.work, &read.work] {
        assert_eq!(reads(work), [] as [&str; 0]);
        assert_eq!(approvals(work), [] as [(&str, &str); 0]);
    }
}

/// Minor d: a row the Confirm found out of the lane is counted apart from a failed send.
#[test]
fn the_result_counts_rows_not_approved_apart() {
    let (state, inbox) = two_rows();
    let (_, asked, inbox) = approve_lane(&state, &inbox);
    let (doc_id, doc) = command("outOfLane", Some(WEB));
    let out = taken_patch(&asked, &inbox, &doc_id, &doc).state.unwrap();
    let (_, confirmed, inbox) = answered(&out, &inbox, "Confirm 2");
    let (_, read) = read_green(&confirmed, &inbox, API);

    let settled = review_sent(&read, &inbox, API, Ok(approved_at_head()));

    assert_eq!(
        facts_of(&settled).result.as_deref(),
        Some("1 approved, 1 not approved")
    );
}

/// Minor g: a second device's answer, noted superseded, picked no option: Back stays the
/// card's answer, and no result is written.
#[test]
fn a_superseded_confirm_picks_nothing() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, asked, mut inbox) = approve_lane(&state, &inbox);
    let (_, mut late) = answer_to(&asked, &card(), "Confirm 1");
    if let InboxDoc::Answer { done_at, note, .. } = &mut late {
        *done_at = Some(now());
        *note = Some(crate::domain::answers::SUPERSEDED.to_owned());
    }
    inbox.insert(id("1793534400200-answer-late"), late);

    let (patch, next, _) = answered(&asked, &inbox, "Back");

    assert_eq!(reads(&patch.work), [] as [&str; 0]);
    assert_eq!(facts_of(&next).result, None);
}

/// Minor h: closing the Reviews batch takes its confirm card with it, and a Remove names it.
#[test]
fn the_confirm_card_goes_with_its_batch() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, asked, inbox) = approve_lane(&state, &inbox);
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null, "close": true,
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let closed = taken_patch(&asked, &inbox, &id("1793534400700-batchSettings-c"), &close);

    assert!(!closed.state.unwrap().questions.contains_key(&card()));
    assert!(crate::domain::batch_remove::goes_with(
        &card(),
        &asked.questions[&card()],
        &first_batch(),
        &std::collections::BTreeSet::new(),
    ));
}

/// Minor i: the next APPROVE n keeps a confirmed card whose approvals are still on their way,
/// so its result line is still written.
#[test]
fn a_confirmed_card_in_flight_stays_at_the_next_approve_n() {
    let (mut state, inbox) = two_rows();
    review_mut(&mut state, WEB).checks = None;
    let (_, asked, inbox) = approve_lane(&state, &inbox);
    let (_, confirmed, inbox) = answered(&asked, &inbox, "Confirm 1");
    let (_, entered) = read_green(&confirmed, &inbox, WEB);

    let (patch, next, _) = approve_lane(&entered, &inbox);

    assert_eq!(patch.asked, [qid("b1-approve-2")]);
    assert!(next.questions.contains_key(&card()), "{:?}", next.questions);
}

// Task 15 fix round 2.

/// An earlier round's approval at the same head ends nothing of a new Confirm: the PR closed
/// while this one was on its way, so the card counts it not approved.
#[test]
fn an_older_outcome_at_the_same_head_is_not_this_confirms() {
    let (mut state, inbox) = desk(&[("acme/api", 482, false)]);
    review_mut(&mut state, API).lane_outcome = Some(crate::domain::lane_approval::LaneOutcome {
        head: HEAD.to_owned(),
        end: crate::domain::lane_approval::LaneEnd::Approved,
        reason: None,
    });
    let (_, confirmed, inbox) = confirmed(&state, &inbox);

    let closed = read_pr(&confirmed, &inbox, API, PrRead::Closed);

    let next = closed.state.unwrap();
    assert_eq!(facts_of(&next).result.as_deref(), Some("1 not approved"));
}

/// A restart while the pause held the approval: Resume before the Board commit drops the held
/// send, and that commit makes it `Lost` with no time it left. It never left, so the read that
/// finds no review counts it not approved, not failed.
#[test]
fn a_lane_send_cut_off_by_a_restart_while_paused_is_not_approved() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (mut held, inbox) = held_by_the_pause(state, &inbox);
    held.workspace.paused = None;
    let item = held.items.get_mut(&item_id(API)).unwrap();
    lost_at_restart(
        item,
        false,
        &Timestamp::new("2026-11-01T10:00:00.000Z").unwrap(),
    );
    let send = review_of(&held, API).pending_send.as_ref().unwrap();
    assert_eq!((send.phase, send.left_at.as_ref()), (SendPhase::Lost, None));

    let (_, next) = read_green(&held, &inbox, API);

    assert_eq!(review_of(&next, API).pending_send, None);
    assert_eq!(facts_of(&next).result.as_deref(), Some("1 not approved"));
}

/// A read that finds the PR back in draft approves nothing.
#[test]
fn a_read_of_a_draft_approves_nothing() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, confirmed, inbox) = confirmed(&state, &inbox);

    let read = read_pr(
        &confirmed,
        &inbox,
        API,
        read_of(HEAD, |pr| pr["isDraft"] = json!(true)),
    );

    assert_eq!(approvals(&read.work), [] as [(&str, &str); 0]);
    assert_eq!(review_of(&read.state.unwrap(), API).pending_send, None);
}

// Task 17a fix round 1: the user's deep review takes a row out of the lane.

/// `item`'s deep review, running at [`HEAD`] or (`ready`) with a draft there.
fn with_deep(state: &mut HudState, item: &str, ready: bool) {
    use crate::domain::review_items::{DeepReview, DeepState, ReviewDraft};
    review_mut(state, item).deep = Some(DeepReview {
        head: HEAD.to_owned(),
        state: if ready {
            DeepState::Ready
        } else {
            DeepState::Running
        },
        draft: ready.then(|| ReviewDraft {
            summary: "1 finding, 1 of them blocking.".to_owned(),
            threads: Vec::new(),
            proposed: ReviewEvent::RequestChanges,
            findings: None,
            reviewers: None,
            checks: None,
        }),
        qa: None,
        worktree: "gh-482-deep".to_owned(),
        diff_lines: None,
        machine: None,
    });
}

#[test]
fn on_automatic_a_row_whose_deep_review_runs_is_not_approved() {
    let (mut state, inbox) = automatic_desk();
    with_deep(&mut state, API, false);

    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)));

    let next = landed.state.unwrap_or(state);
    assert_eq!(review_of(&next, API).pending_send, None);
    let (read, _) = read_green(&next, &inbox, API);
    assert_eq!(approvals(&read.work), [] as [(&str, &str); 0]);
}

#[test]
fn approve_n_leaves_out_a_row_whose_deep_review_runs() {
    let (mut state, inbox) = two_rows();
    with_deep(&mut state, API, false);

    let (_, next, _) = approve_lane(&state, &inbox);

    let rows: Vec<&str> = facts_of(&next)
        .rows
        .iter()
        .map(|row| row.item.as_str())
        .collect();
    assert_eq!(rows, [WEB]);
}

#[test]
fn a_lane_row_with_a_deep_draft_at_its_head_gets_its_card() {
    let (mut state, inbox) = desk(&[("acme/api", 482, false)]);
    with_deep(&mut state, API, true);

    let (read, _) = read_green(&state, &inbox, API);

    assert_eq!(read.asked, [card_id(&item_id(API), HEAD)]);
}

/// A failed deep review at the head keeps the row out: the user asked for a closer look, and
/// a failure answers nothing.
#[test]
fn on_automatic_a_row_whose_deep_review_failed_is_not_approved() {
    let (mut state, inbox) = automatic_desk();
    with_deep(&mut state, API, false);
    review_mut(&mut state, API).deep.as_mut().unwrap().state =
        crate::domain::review_items::DeepState::Failed;

    let landed = read_ends(&state, &inbox, API, Ok(low_read(HEAD)));

    let next = landed.state.unwrap_or(state);
    assert_eq!(review_of(&next, API).pending_send, None);
    let (read, _) = read_green(&next, &inbox, API);
    assert_eq!(approvals(&read.work), [] as [(&str, &str); 0]);
}

/// Task 16 round 2: why the row's newest lane approval failed, as its item keeps it (board R.7's
/// after-Confirm desk draws it under the row).
fn failure_of(state: &HudState, item: &str) -> Option<String> {
    crate::domain::lane_approval::failure(&state.items[&item_id(item)]).map(str::to_owned)
}

/// A refusal of GitHub stays on the row with GitHub's words, while the row stays in the lane.
#[test]
fn a_refused_lane_approval_keeps_githubs_words_on_its_row() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, confirmed, inbox) = confirmed(&state, &inbox);
    let (_, read) = read_green(&confirmed, &inbox, API);

    let refused = review_sent(
        &read,
        &inbox,
        API,
        Err(SendError::Refused(
            "Review Can not approve your own pull request".to_owned(),
        )),
    );

    assert_eq!(lane_of(&refused, API), Some(Lane::In));
    assert_eq!(
        failure_of(&refused, API).as_deref(),
        Some("could not send the review: Review Can not approve your own pull request")
    );
}

/// An approval GitHub put on another commit failed for this head: the row says where it went.
#[test]
fn an_approval_put_on_another_commit_says_so_on_its_row() {
    let (state, inbox) = desk(&[("acme/api", 482, false)]);
    let (_, confirmed, inbox) = confirmed(&state, &inbox);
    let (_, read) = read_green(&confirmed, &inbox, API);

    let elsewhere = review_sent(
        &read,
        &inbox,
        API,
        Ok(SendOutcome::Sent {
            commit: MOVED.to_owned(),
            at: None,
            left_at: now(),
        }),
    );

    assert_eq!(
        failure_of(&elsewhere, API).as_deref(),
        Some("GitHub put the approval on 444444444444: nothing merges")
    );
}

/// An approved row carries no failure.
#[test]
fn only_a_failed_lane_approval_has_a_failure() {
    let (state, inbox) = two_rows();
    let (_, confirmed, inbox) = confirmed(&state, &inbox);
    let (_, read) = read_green(&confirmed, &inbox, API);
    let (_, read) = read_green(&read, &inbox, WEB);
    let approved = review_sent(&read, &inbox, API, Ok(approved_at_head()));
    let refused = review_sent(
        &approved,
        &inbox,
        WEB,
        Err(SendError::Refused("Something went wrong".to_owned())),
    );
    assert_eq!(failure_of(&refused, API), None);
    assert!(failure_of(&refused, WEB).is_some());
}
