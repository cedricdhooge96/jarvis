//! User-flow P4 Task 4 (D11, D3): after a step's fix rounds and its one escalation, its "If it
//! fails" decides: Stop, Retry once, Ask me (the failure card) or Skip; the user's RETRY reads
//! the flow again, the automatic Retry keeps the Item's copy.

use super::*;
use crate::domain::Item;
use crate::domain::checks::CHECKS_AGAIN;
use crate::domain::flow::FLOW_READ_AGAIN;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::rules::if_fails::{is_fail_card, retried_line};

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const STILL_FAIL: &str = "checks still fail: npm test";
const FLOWS_DOC: &str = "1793500000000-flows-acme--demo";

fn run_checks() -> Work {
    Work::RunChecks {
        item: item_id(ITEM),
        sha: SHA.to_owned(),
        round: 0,
    }
}

fn failed_checks() -> WorkResult {
    super::checks::ran(SHA, super::checks::failed("boom"))
}

/// `inbox` with the Feature's Checks failing `way` (`stop`, `retry`, `askMe`, `skip`).
fn checks_fail(inbox: &mut BTreeMap<InboxId, InboxDoc>, way: &str) {
    super::flow_steps::set_step(inbox, "feature", "checks", &json!({"ifFails": way}));
}

/// acme-demo-15 at its fourth failed check in a row with no escalation left, its Checks failing
/// `way` since before its start (D3).
fn at_the_last_fail(way: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = super::checks::at_fail_with_no_escalation(4);
    checks_fail(&mut inbox, way);
    (flows_set_before_the_start(&state, &inbox), inbox)
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

/// The failure card `patch` asked, and the state it asked in.
fn fail_card_of(patch: &Patch) -> (QuestionId, HudState) {
    let state = patch.state.clone().unwrap();
    let cards: Vec<&QuestionId> = patch
        .asked
        .iter()
        .filter(|qid| is_fail_card(qid, &state.questions[*qid]))
        .collect();
    let [qid] = cards.as_slice() else {
        panic!("one failure card: {:?}", patch.asked);
    };
    ((*qid).clone(), state)
}

fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    answer: &str,
) -> Patch {
    let (doc_id, doc) = answer_to(state, qid, answer);
    taken_patch(state, inbox, &doc_id, &doc)
}

#[test]
fn if_fails_stop_blocks() {
    let (state, inbox) = at_the_last_fail("stop");

    let patch = apply_at(&state, &inbox, &failed_checks()).unwrap();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Blocked);
    assert_eq!(item_of(&next).next.as_deref(), Some(STILL_FAIL));
}

#[test]
fn if_fails_retry_runs_once_more_then_stops() {
    let (state, inbox) = at_the_last_fail("retry");

    let retried = apply_at(&state, &inbox, &failed_checks()).unwrap();

    assert_eq!(retried.work, [run_checks()]);
    let again = retried.state.unwrap();
    assert_eq!(item_of(&again).class, Class::Todo);
    assert_eq!(
        lines_of(&again, ITEM, &retried_line(BuiltInStep::Checks)),
        1
    );
    assert_eq!(lines_of(&again, ITEM, CHECKS_AGAIN), 1);
    // One more run, not a new chain of fix rounds (review m1): its first fail stops.
    let stopped = apply_at(&again, &inbox, &failed_checks()).unwrap();
    assert!(stopped.work.is_empty(), "{:?}", stopped.work);
    let next = stopped.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Blocked);
    assert_eq!(item_of(&next).next.as_deref(), Some(STILL_FAIL));
}

/// Review m2: the step's pass ends the spent Retry, so a later fail retries once more.
#[test]
fn a_pass_ends_the_spent_retry() {
    let (state, inbox) = at_the_last_fail("retry");
    let again = apply_at(&state, &inbox, &failed_checks())
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&again).retried_steps, [BuiltInStep::Checks]);

    let passed = apply_at(
        &again,
        &inbox,
        &super::checks::ran(SHA, crate::domain::checks::ChecksResult::Passed),
    )
    .unwrap();

    assert_eq!(item_of(&passed.state.unwrap()).retried_steps, []);
}

/// Task 4 re-review (carried to P4 Task 5): step 7's pass (the Worker's `READY:`) ends its
/// spent Retry, as the Checks' pass ends theirs.
#[test]
fn step_7s_pass_ends_its_spent_retry() {
    let (mut state, inbox) = super::checks::running_checked();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .retried_steps
        .push(BuiltInStep::Implement);

    let ready = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();

    assert_eq!(item_of(&ready.state.unwrap()).retried_steps, []);
}

/// Review m5: a Retry that cannot run (no session to run the Checks in) writes no line and
/// spends nothing: the block stands.
#[test]
fn a_retry_that_cannot_run_leaves_the_block() {
    let (mut state, inbox) = at_the_last_fail("retry");
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .session_id = None;

    let patch = apply_at(&state, &inbox, &failed_checks()).unwrap();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Blocked);
    assert_eq!(item_of(&next).retried_steps, []);
    assert_eq!(lines_of(&next, ITEM, &retried_line(BuiltInStep::Checks)), 0);
}

/// Ruling R8: step 7 takes If it fails. The Worker's own failure after its escalation (here no
/// escalation is left) asks the failure card, with no Skip: step 7 is Required.
#[test]
fn step_7_fails_into_its_card() {
    let (mut state, mut inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = None;
    item.route = None;
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "implement",
        &json!({"ifFails": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let ended = polled(ended_row(), "BLOCKED: the API key is missing", None);

    let (no, _) = through_the_no(&state, &inbox, &ended);

    let (qid, blocked) = fail_card_of(&no);
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    match &blocked.questions[&qid] {
        Question::Choice {
            options, question, ..
        } => {
            assert!(
                question.starts_with("Implement, tests first failed: "),
                "{question}"
            );
            assert_eq!(options, &["Retry", "Leave it blocked"]);
        }
        other => panic!("{other:?}"),
    }
}

/// Ruling R8: a step with no failure path takes no If it fails but Stop: a doc that sets one
/// is refused; step 7 takes no Skip.
#[test]
fn if_fails_is_stop_on_a_step_with_no_failure_path() {
    let (_, mut inbox) = running();
    super::flow_steps::set_step(&mut inbox, "feature", "claim", &json!({"ifFails": "retry"}));
    let doc = &inbox[&id(FLOWS_DOC)];
    let refused = crate::domain::flow::refusal(&crate::domain::HudState::default(), doc, &inbox)
        .unwrap_or_default();
    assert!(
        refused.contains("step 4 Claim on the board has no failure path"),
        "{refused}"
    );
    let (_, mut inbox) = running();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "implement",
        &json!({"ifFails": "skip"}),
    );
    let refused = crate::domain::flow::refusal(
        &crate::domain::HudState::default(),
        &inbox[&id(FLOWS_DOC)],
        &inbox,
    )
    .unwrap_or_default();
    assert!(
        refused.contains("cannot be skipped when it fails"),
        "{refused}"
    );
}

#[test]
fn if_fails_ask_me_asks_retry_skip_or_leave_it_blocked() {
    let (state, inbox) = at_the_last_fail("askMe");

    let patch = apply_at(&state, &inbox, &failed_checks()).unwrap();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let (qid, blocked) = fail_card_of(&patch);
    assert!(qid.as_str().starts_with("fail-acme-demo-15-"), "{qid:?}");
    match &blocked.questions[&qid] {
        Question::Choice {
            question, options, ..
        } => {
            assert_eq!(question, "Checks failed: checks still fail: npm test");
            assert_eq!(options, &["Retry", "Skip this step", "Leave it blocked"]);
        }
        other => panic!("a choice: {other:?}"),
    }
    assert_eq!(item_of(&blocked).class, Class::Blocked);

    let left = answered(&blocked, &inbox, &qid, "Leave it blocked");
    // Bounded resources, Task 3: the Item ends, so its worktree is cleaned up.
    let cleaned = left.work.iter().any(|work| match work {
        Work::Stop { then, .. } => matches!(then.as_deref(), Some(Work::CleanUp { .. })),
        other => matches!(other, Work::CleanUp { .. }),
    });
    assert!(cleaned, "{:?}", left.work);
    let left = left.state.unwrap();
    assert!(item_of(&left).left_blocked);

    let retry = answered(&blocked, &inbox, &qid, "Retry");
    assert_eq!(retry.work, [run_checks()]);
    let retrying = retry.state.unwrap();
    assert_eq!(lines_of(&retrying, ITEM, FLOW_READ_AGAIN), 1);

    let skipped = answered(&blocked, &inbox, &qid, "Skip this step");
    assert!(
        skipped
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { sha, .. } if sha == SHA)),
        "{:?}",
        skipped.work
    );
    assert_eq!(
        lines_of(
            &skipped.state.unwrap(),
            ITEM,
            "skipped Checks: checks still fail: npm test"
        ),
        1
    );
}

#[test]
fn if_fails_skip_goes_on_with_a_history_line() {
    let (state, inbox) = at_the_last_fail("skip");

    let patch = apply_at(&state, &inbox, &failed_checks()).unwrap();

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { sha, .. } if sha == SHA)),
        "{:?}",
        patch.work
    );
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "skipped Checks: checks still fail: npm test"),
        1
    );
    assert_eq!(item_of(&next).class, Class::Todo);
}

/// §10 rule 6: the fix rounds, then the one escalation, then If it fails.
#[test]
fn escalation_comes_before_if_fails() {
    let (state, mut inbox) = super::checks::at_fail(4);
    checks_fail(&mut inbox, "askMe");
    let state = flows_set_before_the_start(&state, &inbox);

    let patch = apply_at(&state, &inbox, &failed_checks()).unwrap();

    assert!(
        patch.work.iter().any(|work| match work {
            Work::Dispatch { .. } => true,
            Work::Stop { then, .. } => matches!(then.as_deref(), Some(Work::Dispatch { .. })),
            _ => false,
        }),
        "an escalation: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert!(
        !patch
            .asked
            .iter()
            .any(|qid| is_fail_card(qid, &next.questions[qid])),
        "{:?}",
        patch.asked
    );
    assert_ne!(item_of(&next).class, Class::Blocked);
}

/// D3: the user's RETRY on a blocked Item takes a new copy of its flow.
#[test]
fn the_users_retry_reads_the_flow_again() {
    let (state, inbox) = at_the_last_fail("stop");
    let blocked = apply_at(&state, &inbox, &failed_checks())
        .unwrap()
        .state
        .unwrap();
    let mut changed = inbox.clone();
    checks_fail(&mut changed, "retry");
    let copy = |state: &HudState| item_of(state).flow_run.clone().unwrap();
    assert_eq!(
        crate::domain::flow::if_fails_of(&copy(&blocked), BuiltInStep::Checks),
        crate::domain::flow::IfFails::Stop
    );

    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&blocked, &changed, &doc_id, &retry);

    assert_eq!(patch.work, [run_checks()]);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, FLOW_READ_AGAIN), 1);
    assert_eq!(
        crate::domain::flow::if_fails_of(&copy(&next), BuiltInStep::Checks),
        crate::domain::flow::IfFails::Retry
    );
}

/// D3: If it fails' own Retry keeps the copy of the first start.
#[test]
fn the_automatic_retry_keeps_the_flow() {
    let (state, inbox) = at_the_last_fail("retry");
    let mut changed = inbox.clone();
    checks_fail(&mut changed, "stop");
    let was = item_of(&state).flow_run.clone();

    let patch = apply_at(&state, &changed, &failed_checks()).unwrap();

    assert_eq!(patch.work, [run_checks()]);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, FLOW_READ_AGAIN), 0);
    assert_eq!(item_of(&next).flow_run, was);
}

/// Review Focus 4 (D3): the user fixes an own command of the flow after a block; the RETRY's new
/// copy holds the fixed command, which the own step runs (P4 Task 5 runs own steps).
#[test]
fn a_fixed_own_command_runs_after_retry() {
    let own = |command: &str| {
        json!([{"id": "o1", "point": "afterImplement",
            "kind": {"kind": "command", "command": command}, "name": "Lint",
            "settings": {"on": true, "decides": "automatic", "model": null,
                "instructions": null, "prompt": null, "runWhen": {"kind": "always"},
                "ifFails": "stop", "options": {"kind": "none"}}}])
    };
    let with_own = |inbox: &mut BTreeMap<InboxId, InboxDoc>, command: &str| {
        checks_fail(inbox, "stop");
        let mut doc = serde_json::to_value(&inbox[&id(FLOWS_DOC)]).unwrap();
        doc["layer"]["flows"]["feature"]["own"] = own(command);
        inbox.insert(id(FLOWS_DOC), serde_json::from_value(doc).unwrap());
    };
    let (state, mut inbox) = super::checks::at_fail_with_no_escalation(4);
    with_own(&mut inbox, "npm run lint-typo");
    let state = flows_set_before_the_start(&state, &inbox);
    let blocked = apply_at(&state, &inbox, &failed_checks())
        .unwrap()
        .state
        .unwrap();
    let command_of = |state: &HudState| {
        let flow = item_of(state).flow_run.clone().unwrap();
        serde_json::to_value(&flow.own[0].kind).unwrap()["command"].clone()
    };
    assert_eq!(command_of(&blocked), "npm run lint-typo");
    with_own(&mut inbox, "npm run lint");

    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    assert_eq!(command_of(patch.state.as_ref().unwrap()), "npm run lint");
}

/// D3 at a live first start: the Item keeps the flow it started on; a later flows doc does not
/// change it, and a board read again keeps the copy.
#[test]
fn a_first_start_keeps_its_flow_through_a_board_read() {
    let (state, mut inbox) = past_gate();
    assert_eq!(item_of(&state).flow_run, None);
    let started = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    let copy = item_of(&started)
        .flow_run
        .clone()
        .expect("frozen at the start");
    checks_fail(&mut inbox, "askMe");

    let read = apply_at(&started, &inbox, &board_again()).unwrap();

    let next = read.state.unwrap_or(started);
    assert_eq!(item_of(&next).flow_run.as_ref(), Some(&copy));
    assert_eq!(
        crate::domain::flow::if_fails_of(
            &crate::domain::flow::of_item(&next, &inbox, item_of(&next)),
            BuiltInStep::Checks
        ),
        crate::domain::flow::IfFails::Stop
    );
}

/// The failure card is the HUD's sample (`question-choice-fail.json`).
#[test]
fn the_failure_card_is_the_huds_sample() {
    let sample: Question = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-choice-fail.json"
    ))
    .unwrap();
    let (state, inbox) = at_the_last_fail("askMe");
    let patch = apply_at(&state, &inbox, &failed_checks()).unwrap();

    let (qid, blocked) = fail_card_of(&patch);

    assert_eq!(blocked.questions[&qid], sample);
}
