//! Bounded resources, Task 12: a Worker's session stops when its turn ends (its result line
//! lands), so an idle session holds no memory. The next round resumes it by its session id.

use super::*;
use crate::domain::checks::{qa_serve_line, qa_server_line};
use crate::domain::flow_step::FlowStep;
use crate::domain::qa_preview::SERVE_SENT;

const ITEM: &str = "acme-demo-15";
const JOB: &str = "fake-acme-demo-15";
const SESSION: &str = "session-acme-demo-15";
const QUESTION: &str = "QUESTION: Which schema?";

/// The bare stops of the Worker's job in `work`: the turn end's stop.
fn bare_stops(work: &[Work]) -> usize {
    work.iter()
        .filter(|work| {
            matches!(work, Work::Stop { item, id, then: None } if *item == item_id(ITEM) && id == JOB)
        })
        .count()
}

fn lands(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, text: &str) -> Patch {
    apply_at(state, inbox, &polled(ended_row(), text, None)).expect("the turn's end is acted on")
}

/// `state` with a history line on acme-demo-15.
fn with_line(mut state: HudState, line: &str) -> HudState {
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), line.to_owned());
    state
}

#[test]
fn a_ready_line_stops_the_session() {
    let (state, inbox) = running();

    let patch = lands(&state, &inbox, READY_TAIL);

    assert_eq!(bare_stops(&patch.work), 1, "{:?}", patch.work);
    // The Worker keeps its session id: the next round resumes it as today.
    let worker = worker_of(patch.state.as_ref().unwrap(), ITEM);
    assert_eq!(worker.session_id.as_deref(), Some(SESSION));
    assert_eq!(worker.id.as_deref(), Some(JOB));
}

#[test]
fn a_question_line_stops_the_session() {
    let (state, inbox) = running();

    let patch = lands(&state, &inbox, QUESTION);

    assert_eq!(patch.asked.len(), 1, "the card asks");
    assert_eq!(bare_stops(&patch.work), 1, "{:?}", patch.work);
}

#[test]
fn a_qa_line_after_the_engine_started_its_server_stops_the_session() {
    // The engine serves the QA (Task 11): the session does not, so it may stop.
    let (state, inbox) = serving_qa();
    let state = with_line(state, &qa_server_line("4f2c1ab"));

    let patch = lands(&state, &inbox, "Ready.\nREADY: 4f2c1ab");

    assert_eq!(bare_stops(&patch.work), 1, "{:?}", patch.work);
}

#[test]
fn a_blocked_line_stops_the_session() {
    let (state, inbox) = running();

    let patch = lands(&state, &inbox, "BLOCKED: the migration conflicts with #4");

    // The blocker's read goes beside the stop: the proposal's Yes or No decides what follows,
    // and a session that waits for nobody holds memory for nothing.
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadBlocker { .. })),
        "{:?}",
        patch.work
    );
    assert_eq!(bare_stops(&patch.work), 1, "{:?}", patch.work);
}

#[test]
fn a_usage_cut_does_not_stop_the_session() {
    let (state, inbox) = running();
    for text in [
        "The account reached its usage limit.\nBLOCKED: usage limit",
        "You've hit your 5-hour limit · resets 3pm",
    ] {
        let patch = lands(&state, &inbox, text);

        assert_eq!(bare_stops(&patch.work), 0, "{text}: {:?}", patch.work);
    }
}

#[test]
fn a_permission_wait_does_not_stop_the_session() {
    let (state, inbox) = running();
    let held = held_on(&state, &inbox, &install());
    assert_eq!(bare_stops(&held.work), 0, "{:?}", held.work);
    let held = held.state.unwrap();
    permission_of(&held);

    // A result line while the card is open: the call still waits for the user.
    let patch = lands(&held, &inbox, READY_TAIL);

    assert_eq!(bare_stops(&patch.work), 0, "{:?}", patch.work);
}

#[test]
fn a_session_that_serves_a_preview_is_not_stopped() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.step = Some(FlowStep::Qa);
    let serving = with_line(state, &format!("{SERVE_SENT}4f2c1ab: a production preview"));
    // The same Item with no serve sent: the control, so the serve is what keeps it.
    let (mut idle, _) = running();
    idle.items.get_mut(&item_id(ITEM)).unwrap().step = Some(FlowStep::Qa);

    let kept = lands(&serving, &inbox, READY_TAIL);
    let stopped = lands(&idle, &inbox, READY_TAIL);

    assert_eq!(bare_stops(&kept.work), 0, "{:?}", kept.work);
    assert_eq!(bare_stops(&stopped.work), 1, "{:?}", stopped.work);
}

#[test]
fn a_session_that_serves_the_qa_by_its_own_message_is_not_stopped_when_its_card_opens() {
    // Ruling R15: a dev command with no port word keeps the session path (`qa-serve:`).
    let (state, inbox) = serving_qa();
    let qa = "Ready for a hand test.\nQA: http://127.0.0.1:4110/sign-in @ 4f2c1ab";

    let patch = lands(&state, &inbox, qa);

    assert_eq!(bare_stops(&patch.work), 0, "{:?}", patch.work);
    assert!(
        state.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| line == &qa_serve_line("4f2c1ab"))
    );
}

#[test]
fn a_session_that_serves_its_own_qa_is_not_stopped_while_its_card_is_open() {
    // Ruling R21: its QA card is open (`next` waits for the user's QA), so it may be asked to
    // restart its server: no result line stops it.
    let (mut state, inbox) = serving_qa();
    state.items.get_mut(&item_id(ITEM)).unwrap().next =
        Some(crate::domain::relay::WAITS_FOR_YOUR_QA.to_owned());

    for text in [READY_TAIL, QUESTION] {
        let patch = lands(&state, &inbox, text);

        assert_eq!(bare_stops(&patch.work), 0, "{text}: {:?}", patch.work);
    }
}

#[test]
fn a_session_that_served_its_own_qa_is_stopped_at_a_later_result_line() {
    // Ruling R21: the card is answered (`next` is no longer the card's): the session stops at
    // its next end, a review's fix round `FIXED:` as a `READY:`.
    let (state, inbox) = serving_qa();

    for text in [READY_TAIL, "Fixed it.\nFIXED: 4b5c6d7"] {
        let patch = lands(&state, &inbox, text);

        assert_eq!(bare_stops(&patch.work), 1, "{text}: {:?}", patch.work);
    }
}

#[test]
fn a_session_with_a_resume_in_flight_is_not_stopped() {
    let (mut state, inbox) = running();
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = Some(crate::domain::item::PendingWork::Resume {
        stop: None,
        session_id: SESSION.to_owned(),
        text: "go on".to_owned(),
        since: None,
        rule: None,
        docs: Vec::new(),
    });

    let patch = lands(&state, &inbox, READY_TAIL);

    assert_eq!(bare_stops(&patch.work), 0, "{:?}", patch.work);
}

#[test]
fn a_repeated_end_stops_the_session_once() {
    let (state, inbox) = running();
    let first = lands(&state, &inbox, QUESTION);
    let next = first.state.unwrap();

    // The same text read again, the row stopped now: acted on already, nothing sent.
    let again = apply_at(&next, &inbox, &polled(stopped_row(), QUESTION, None));

    assert!(again.is_none_or(|patch| bare_stops(&patch.work) == 0));
}

#[test]
fn the_next_round_resumes_a_stopped_session() {
    let (state, mut inbox) = running();
    let asked = lands(&state, &inbox, QUESTION);
    assert_eq!(bare_stops(&asked.work), 1);
    let stopped = asked.state.unwrap();
    // The user writes to the Worker; its row is stopped, so no second stop goes before it.
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": "Use the new one.", "attachments": [],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400500-message-m"), doc);

    let patch = apply_at(&stopped, &inbox, &polled(stopped_row(), QUESTION, None)).unwrap();

    assert!(
        matches!(
            patch.work.as_slice(),
            [Work::Resume { session_id, .. }] if session_id == SESSION
        ),
        "{:?}",
        patch.work
    );
    assert_eq!(
        worker_of(&patch.state.unwrap(), ITEM).state,
        WorkerState::Working
    );
}
