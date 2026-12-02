//! User-flow P4 Task 5 (D13, D14, Review Focus 4): own steps at the five points of a code flow.
//! A command runs like a Check and its fail is a fix round to the session first, then the
//! step's If it fails; no `Push` or `OpenPr` follows a Stop. An agent step to the session sends
//! `step:` and waits for `READY:`; a fresh agent's FAIL is a fix round; a gate asks and waits; a
//! review own step runs its own reviewers. Own steps at one point run in the flow's order, wait
//! while paused, run once after a restart, and are marks of the strip by their real state.

use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::flow::StepKey;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::item::{Item, OwnPhase};
use crate::domain::own_step::FreshVerdict;
use crate::domain::review::{Finding, ReviewResult, ReviewerRun, Severity};
use crate::domain::rules::in_context_guarded;
use crate::domain::step_strip::{Mark, StepStrip, strip, waits_on_you};

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const FIXED: &str = "4b5c6d7";
const FLOWS_DOC: &str = "1793500000000-flows-acme--demo";

/// An own step `id` at `point` of `kind` named `name`, its settings Automatic and Stop, with
/// `extra` over them.
fn own(id: &str, point: &str, kind: &Value, name: &str, extra: &Value) -> Value {
    let mut settings = json!({"on": true, "decides": "automatic", "model": null,
        "instructions": null, "prompt": null, "runWhen": {"kind": "always"},
        "ifFails": "stop", "options": {"kind": "none"}});
    for (field, value) in extra.as_object().unwrap() {
        settings[field] = value.clone();
    }
    json!({"id": id, "point": point, "kind": kind, "name": name, "settings": settings})
}

fn lint() -> Value {
    json!({"kind": "command", "command": "npm run lint"})
}

/// `inbox` with acme/demo's Feature holding the own steps `steps`.
fn with_own(inbox: &mut BTreeMap<InboxId, InboxDoc>, steps: &Value) {
    super::flow_steps::set_step(inbox, "feature", "implement", &json!({}));
    let doc_id = id(FLOWS_DOC);
    let mut doc = serde_json::to_value(&inbox[&doc_id]).unwrap();
    doc["layer"]["flows"]["feature"]["own"] = steps.clone();
    inbox.insert(doc_id, serde_json::from_value(doc).unwrap());
}

/// acme-demo-15's Worker running in a repository with a Check, its Feature holding `steps`.
fn running_with(steps: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = super::checks::running_checked();
    with_own(&mut inbox, steps);
    (flows_set_before_the_start(&state, &inbox), inbox)
}

/// [`running_with`], the Item with no escalation left (no rating, no route): a fail past its
/// rounds takes the step's If it fails at once.
fn running_with_no_escalation(steps: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running_with(steps);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = None;
    item.route = None;
    (state, inbox)
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

fn step(id: &str) -> crate::domain::OwnStepId {
    crate::domain::OwnStepId::new(id).unwrap()
}

fn own_command(id: &str, sha: &str) -> Work {
    Work::RunOwnCommand {
        item: item_id(ITEM),
        step: step(id),
        sha: sha.to_owned(),
    }
}

fn run_checks(sha: &str) -> Work {
    Work::RunChecks {
        item: item_id(ITEM),
        sha: sha.to_owned(),
        round: 0,
    }
}

fn push(sha: &str) -> Work {
    Work::Push {
        item: item_id(ITEM),
        sha: sha.to_owned(),
        expect: None,
        onto: "worktree-gh-15".to_owned(),
    }
}

fn own_ran(id: &str, sha: &str, result: ChecksResult) -> WorkResult {
    super::result(
        START,
        WorkOutcome::OwnCommandRan {
            item: item_id(ITEM),
            step: step(id),
            sha: sha.to_owned(),
            result,
            ignored: None,
        },
    )
}

fn lint_failed() -> ChecksResult {
    ChecksResult::Failed {
        command: "npm run lint".to_owned(),
        code: Some(1),
        tail: "2 errors".to_owned(),
    }
}

fn fresh(id: &str, sha: Option<&str>, outcome: Result<FreshVerdict, String>) -> WorkResult {
    super::result(
        START,
        WorkOutcome::FreshAgentAnswered {
            item: item_id(ITEM),
            step: step(id),
            sha: sha.map(str::to_owned),
            outcome,
        },
    )
}

/// `state`'s Worker after its resume landed: working, nothing pending.
fn resumed(mut state: HudState) -> HudState {
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;
    worker.state = WorkerState::Working;
    state
}

fn ended(text: &str) -> WorkResult {
    polled(ended_row(), text, None)
}

/// The text the Worker's session resumes with in `patch` (after its stop).
fn resumed_with(patch: &Patch) -> String {
    match stop_of(patch).1 {
        Some(Work::Resume { text, .. }) => text.clone(),
        other => panic!("a resume: {other:?}"),
    }
}

/// Whether `patch` publishes (a push or a PR's open).
fn publishes(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::Push { .. } | Work::OpenPr { .. }))
}

fn phase_of(state: &HudState, id: &str) -> Option<OwnPhase> {
    item_of(state)
        .own_runs
        .iter()
        .find(|run| run.step == step(id))
        .map(|run| run.phase.clone())
}

/// The state after `READY: <SHA>` and the checks' pass at [`SHA`].
fn checks_passed(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let checking = apply_at(state, inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();
    apply_at(
        &checking,
        inbox,
        &super::checks::ran(SHA, ChecksResult::Passed),
    )
    .unwrap()
}

#[test]
fn a_failing_command_is_a_fix_round_first() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({})
    )]));

    let ready = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();
    assert_eq!(ready.work, [own_command("o1", SHA)]);
    let running = ready.state.unwrap();
    assert_eq!(
        item_of(&running).next.as_deref(),
        Some("runs Lint at 3f9a2c1")
    );

    let failed = apply_at(&running, &inbox, &own_ran("o1", SHA, lint_failed())).unwrap();
    assert!(
        resumed_with(&failed)
            .starts_with("fix: the step Lint ran `npm run lint`, which failed at 3f9a2c1 (exit 1)"),
        "{}",
        resumed_with(&failed)
    );
    let fixing = failed.state.unwrap();
    assert_eq!(
        lines_of(&fixing, ITEM, "Lint failed: npm run lint (round 1)"),
        1
    );
    assert_eq!(phase_of(&fixing, "o1"), Some(OwnPhase::Fixing));

    // The session's fix runs the command again, at its commit; its pass goes on to the Checks.
    let again = apply_at(&resumed(fixing), &inbox, &ended(&format!("FIXED: {FIXED}"))).unwrap();
    assert_eq!(again.work, [own_command("o1", FIXED)]);
    let passed = apply_at(
        &again.state.unwrap(),
        &inbox,
        &own_ran("o1", FIXED, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(passed.work, [run_checks(FIXED)]);
    assert_eq!(
        lines_of(&passed.state.unwrap(), ITEM, "Lint passed at 4b5c6d7"),
        1
    );
}

/// Spec §9.5 Done when, Review Focus 4: an own command that fails past its fix rounds stops the
/// PR: the Item blocks, and no `Push` or `OpenPr` ever goes out.
#[test]
fn an_own_command_step_that_fails_stops_the_pr() {
    let (state, inbox) = running_with_no_escalation(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({})
    )]));
    let shas = ["a1a1a1a", "b2b2b2b", "c3c3c3c"];
    let mut patch = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();
    let mut at = SHA;
    for next_sha in shas {
        assert!(!publishes(&patch), "{:?}", patch.work);
        let failed = apply_at(
            &patch.state.unwrap(),
            &inbox,
            &own_ran("o1", at, lint_failed()),
        )
        .unwrap();
        assert!(!publishes(&failed), "{:?}", failed.work);
        patch = apply_at(
            &resumed(failed.state.unwrap()),
            &inbox,
            &ended(&format!("FIXED: {next_sha}")),
        )
        .unwrap();
        assert_eq!(patch.work, [own_command("o1", next_sha)]);
        at = next_sha;
    }

    let stopped = apply_at(
        &patch.state.unwrap(),
        &inbox,
        &own_ran("o1", at, lint_failed()),
    )
    .unwrap();

    assert!(!publishes(&stopped), "{:?}", stopped.work);
    assert!(
        !stopped
            .work
            .iter()
            .any(|work| matches!(work, Work::RunChecks { .. } | Work::Resume { .. })),
        "{:?}",
        stopped.work
    );
    let blocked = stopped.state.unwrap();
    let item = item_of(&blocked);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some("Lint still fails: npm run lint"));
    assert_eq!(worker_of(&blocked, ITEM).state, WorkerState::Failed);
    // No built-in step's If it fails reads the block (step 7's would retry the Worker).
    assert_eq!(super::super::if_fails::failed_step(item), None);
}

/// Before the PR: a command whose fix rounds are 0 stops the PR at its first fail.
#[test]
fn a_failing_command_before_the_pr_stops_the_pr() {
    let (state, inbox) = running_with_no_escalation(&json!([own(
        "o1",
        "beforePr",
        &lint(),
        "Lint",
        &json!({"options": {"kind": "checks", "fixRounds": 0}})
    )]));

    let passed = checks_passed(&state, &inbox);
    assert_eq!(passed.work, [own_command("o1", SHA)]);
    let stopped = apply_at(
        &passed.state.unwrap(),
        &inbox,
        &own_ran("o1", SHA, lint_failed()),
    )
    .unwrap();

    assert!(!publishes(&stopped), "{:?}", stopped.work);
    assert_eq!(item_of(&stopped.state.unwrap()).class, Class::Blocked);
}

/// Review Focus 4 (D3): the user's RETRY after the flow's command was fixed runs the fixed
/// command, on the Item's new copy of its flow.
#[test]
fn the_users_retry_runs_the_fixed_command() {
    let typo = json!([own(
        "o1",
        "beforePr",
        &json!({"kind": "command", "command": "npm run lint-typo"}),
        "Lint",
        &json!({"options": {"kind": "checks", "fixRounds": 0}})
    )]);
    let (state, mut inbox) = running_with_no_escalation(&typo);
    let passed = checks_passed(&state, &inbox);
    let blocked = apply_at(
        &passed.state.unwrap(),
        &inbox,
        &own_ran("o1", SHA, lint_failed()),
    )
    .unwrap()
    .state
    .unwrap();
    with_own(
        &mut inbox,
        &json!([own("o1", "beforePr", &lint(), "Lint", &json!({}))]),
    );
    let (doc_id, retry) = command("retry", Some(ITEM));

    let again = taken_patch(&blocked, &inbox, &doc_id, &retry);

    assert_eq!(again.work, [own_command("o1", SHA)]);
    let next = again.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Todo);
    let copy = item_of(&next).flow_run.clone().unwrap();
    assert_eq!(
        serde_json::to_value(&copy.own[0].kind).unwrap()["command"],
        "npm run lint"
    );
    // Its pass now publishes.
    let pushed = apply_at(&next, &inbox, &own_ran("o1", SHA, ChecksResult::Passed)).unwrap();
    assert_eq!(pushed.work, [push(SHA)]);
}

#[test]
fn a_command_after_ci_green_runs_at_the_pr_head() {
    let (state, mut inbox) = super::pr_reads::in_review();
    with_own(
        &mut inbox,
        &json!([own("o1", "afterCiGreen", &lint(), "Lint", &json!({}))]),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let mut ready = super::pr_reads::open_case("ready to merge");
    ready.merge_methods.squash = true;
    let head = crate::domain::worker::sha12(&ready.head).to_owned();

    let read = apply_at(&state, &inbox, &super::pr_reads::open(ready.clone())).unwrap();

    assert_eq!(read.work, [own_command("o1", &head)]);
    assert!(
        read.asked.is_empty(),
        "no MERGE? before it: {:?}",
        read.asked
    );
    let running = read.state.unwrap();
    // A read while it runs waits.
    let meanwhile = apply_at(&running, &inbox, &super::pr_reads::open(ready.clone()));
    assert!(
        meanwhile
            .as_ref()
            .is_none_or(|patch| patch.work.is_empty() && patch.asked.is_empty()),
        "{meanwhile:?}"
    );
    // Its pass reads the PR again, which asks MERGE?.
    let passed = apply_at(
        &running,
        &inbox,
        &own_ran("o1", &head, ChecksResult::Passed),
    )
    .unwrap();
    assert!(
        passed
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        passed.work
    );
    let merging = apply_at(
        &passed.state.unwrap(),
        &inbox,
        &super::pr_reads::open(ready),
    )
    .unwrap();
    assert_eq!(merging.asked.len(), 1, "MERGE?: {:?}", merging.work);
}

#[test]
fn a_session_agent_step_sends_step_and_waits_for_ready() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &json!({"kind": "sessionAgent", "text": "Update the docs."}),
        "Docs",
        &json!({})
    )]));

    let sent = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();

    assert!(
        resumed_with(&sent).starts_with("step: Docs: Update the docs."),
        "{}",
        resumed_with(&sent)
    );
    assert!(
        !sent
            .work
            .iter()
            .any(|work| matches!(work, Work::RunChecks { .. })),
        "{:?}",
        sent.work
    );
    let waiting = sent.state.unwrap();
    assert_eq!(phase_of(&waiting, "o1"), Some(OwnPhase::Sent));
    assert_eq!(lines_of(&waiting, ITEM, "step sent: Docs"), 1);

    let done = apply_at(
        &resumed(waiting),
        &inbox,
        &ended(&format!("Docs updated.\nREADY: {FIXED}")),
    )
    .unwrap();

    assert_eq!(done.work, [run_checks(FIXED)]);
    assert_eq!(lines_of(&done.state.unwrap(), ITEM, "Docs passed"), 1);
}

#[test]
fn a_fresh_agent_fail_becomes_a_fix_round() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "beforePr",
        &json!({"kind": "freshAgent", "text": "Check the README names every flag."}),
        "Docs check",
        &json!({})
    )]));
    let passed = checks_passed(&state, &inbox);
    assert_eq!(
        passed.work,
        [Work::AskFreshAgent {
            item: item_id(ITEM),
            step: step("o1"),
            sha: Some(SHA.to_owned()),
        }]
    );

    let failed = apply_at(
        &passed.state.unwrap(),
        &inbox,
        &fresh(
            "o1",
            Some(SHA),
            Ok(FreshVerdict::Fail("README misses --dry-run".to_owned())),
        ),
    )
    .unwrap();

    assert!(
        resumed_with(&failed)
            .starts_with("fix: the step Docs check found a problem: README misses --dry-run"),
        "{}",
        resumed_with(&failed)
    );
    // The fix's commit is checked, then the agent asked again; its PASS publishes.
    let fixed = apply_at(
        &resumed(failed.state.unwrap()),
        &inbox,
        &ended(&format!("FIXED: {FIXED}")),
    )
    .unwrap();
    assert_eq!(fixed.work, [run_checks(FIXED)]);
    let checked = apply_at(
        &fixed.state.unwrap(),
        &inbox,
        &super::checks::ran(FIXED, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(
        checked.work,
        [Work::AskFreshAgent {
            item: item_id(ITEM),
            step: step("o1"),
            sha: Some(FIXED.to_owned()),
        }]
    );
    let pass = apply_at(
        &checked.state.unwrap(),
        &inbox,
        &fresh("o1", Some(FIXED), Ok(FreshVerdict::Pass)),
    )
    .unwrap();
    assert_eq!(pass.work, [push(FIXED)]);
}

/// A call that gave no verdict is no FAIL: no fix round, the step's If it fails (Stop).
#[test]
fn a_fresh_agent_that_did_not_answer_takes_if_fails() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "beforePr",
        &json!({"kind": "freshAgent", "text": "Check it."}),
        "Check",
        &json!({})
    )]));
    let passed = checks_passed(&state, &inbox);

    let failed = apply_at(
        &passed.state.unwrap(),
        &inbox,
        &fresh("o1", Some(SHA), Err("no last line".to_owned())),
    )
    .unwrap();

    assert!(!publishes(&failed));
    assert!(
        !failed
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. } | Work::Resume { .. })),
        "{:?}",
        failed.work
    );
    let blocked = failed.state.unwrap();
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some("Check did not run: no last line")
    );
}

#[test]
fn a_gate_asks_and_waits() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "beforePr",
        &json!({"kind": "gate", "question": "Ship it?"}),
        "Ship",
        &json!({})
    )]));

    let passed = checks_passed(&state, &inbox);

    assert!(!publishes(&passed), "{:?}", passed.work);
    let [qid] = passed.asked.as_slice() else {
        panic!("the gate: {:?}", passed.asked)
    };
    assert!(qid.as_str().starts_with("acme-demo-15-gate-o1-"), "{qid:?}");
    let asked = passed.state.unwrap();
    match &asked.questions[qid] {
        Question::Confirm {
            question, options, ..
        } => {
            assert!(question.starts_with("Ship it?"), "{question}");
            assert_eq!(options, &["Go on", "Stop"]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(item_of(&asked).next.as_deref(), Some("asks you at Ship"));

    let (doc_id, doc) = answer_to(&asked, qid, "Go on");
    let go = taken_patch(&asked, &inbox, &doc_id, &doc);
    assert_eq!(go.work, [push(SHA)]);

    let (doc_id, doc) = answer_to(&asked, qid, "Stop");
    let stop = taken_patch(&asked, &inbox, &doc_id, &doc);
    assert!(!publishes(&stop));
    let stopped = stop.state.unwrap();
    assert_eq!(item_of(&stopped).class, Class::Blocked);
    assert_eq!(item_of(&stopped).next.as_deref(), Some("stopped at Ship"));
    // RETRY asks the gate again.
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&stopped, &inbox, &doc_id, &retry);
    assert_eq!(again.asked.len(), 1, "{:?}", again.work);
}

#[test]
fn an_own_review_step_runs_its_reviewers() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "beforePr",
        &json!({"kind": "review", "review": {
            "reviewers": [{"kind": "claude", "class": null, "effort": null}],
            "blocksOn": ["critical"], "fixRounds": 1}}),
        "Second look",
        &json!({})
    )]));
    let passed = checks_passed(&state, &inbox);
    assert_eq!(
        passed.work,
        [Work::RunOwnReview {
            item: item_id(ITEM),
            step: step("o1"),
            sha: SHA.to_owned(),
        }]
    );
    let reviewing = passed.state.unwrap();
    let reviewed = |findings: Vec<Finding>| {
        super::result(
            START,
            WorkOutcome::OwnReviewed {
                item: item_id(ITEM),
                step: step("o1"),
                sha: SHA.to_owned(),
                result: ReviewResult {
                    reviewers: vec![ReviewerRun::Ran {
                        name: "claude".to_owned(),
                        findings,
                    }],
                },
            },
        )
    };

    // A finding of a severity it does not block on passes.
    let minor = apply_at(
        &reviewing,
        &inbox,
        &reviewed(vec![Finding::new(
            Severity::Minor,
            "src/a.ts",
            3,
            "A name.",
        )]),
    )
    .unwrap();
    assert_eq!(minor.work, [push(SHA)]);
    // A blocking one is a fix round.
    let critical = apply_at(
        &reviewing,
        &inbox,
        &reviewed(vec![Finding::new(
            Severity::Critical,
            "src/a.ts",
            3,
            "It drops rows.",
        )]),
    )
    .unwrap();
    assert!(
        resumed_with(&critical).starts_with("fix: review at 3f9a2c1"),
        "{}",
        resumed_with(&critical)
    );
}

#[test]
fn own_steps_at_one_point_run_in_order() {
    let (state, inbox) = running_with(&json!([
        own("o1", "afterImplement", &lint(), "Lint", &json!({})),
        own(
            "o2",
            "afterImplement",
            &json!({"kind": "command", "command": "npm run types"}),
            "Types",
            &json!({})
        ),
    ]));

    let first = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();
    assert_eq!(first.work, [own_command("o1", SHA)]);
    let second = apply_at(
        &first.state.unwrap(),
        &inbox,
        &own_ran("o1", SHA, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(second.work, [own_command("o2", SHA)]);
    let checks = apply_at(
        &second.state.unwrap(),
        &inbox,
        &own_ran("o2", SHA, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(checks.work, [run_checks(SHA)]);
}

#[test]
fn an_own_command_waits_while_paused() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({})
    )]));
    let (doc_id, pause) = command("pause", None);
    let paused = taken_patch(&state, &inbox, &doc_id, &pause).state.unwrap();

    let held = apply_at(&paused, &inbox, &super::checks::ready(SHA)).unwrap();

    assert!(held.work.is_empty(), "{:?}", held.work);
    let waiting = held.state.unwrap();
    assert_eq!(
        waiting.workspace.paused.as_ref().unwrap().held,
        [own_command("o1", SHA)]
    );
    let (doc_id, resume) = command("resume", None);
    let resumed = taken_patch(&waiting, &inbox, &doc_id, &resume);
    assert_eq!(resumed.work, [own_command("o1", SHA)]);
}

#[test]
fn an_own_command_runs_once_after_a_restart() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({})
    )]));
    let running = apply_at(&state, &inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let reconcile = super::result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows: vec![ended_row()],
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                std::path::PathBuf::from("/code/demo"),
            )]),
            again: false,
        },
    );

    let patch = apply_at(&running, &inbox, &reconcile).unwrap();

    let sent: Vec<&Work> = patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::RunOwnCommand { .. }))
        .collect();
    assert_eq!(sent, [&own_command("o1", SHA)]);
    // Its result lands once: a second result of the same run changes nothing.
    let passed = apply_at(&running, &inbox, &own_ran("o1", SHA, ChecksResult::Passed)).unwrap();
    let next = passed.state.unwrap();
    assert_eq!(
        apply_at(&next, &inbox, &own_ran("o1", SHA, ChecksResult::Passed)),
        None
    );
}

/// A read: the write guard does not hold an own command; a fresh agent is a "would run" line.
#[test]
fn an_own_command_runs_under_the_guard() {
    let (state, inbox) = running_with(&json!([
        own("o1", "afterImplement", &lint(), "Lint", &json!({})),
        own(
            "o2",
            "afterImplement",
            &json!({"kind": "freshAgent", "text": "Check it."}),
            "Check",
            &json!({})
        ),
    ]));

    let ready = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &super::checks::ready(SHA), ctx)
    })
    .unwrap();
    assert_eq!(ready.work, [own_command("o1", SHA)]);
    let passed = in_context_guarded(&now(), &[], true, |ctx| {
        apply(
            &ready.state.unwrap(),
            &inbox,
            &own_ran("o1", SHA, ChecksResult::Passed),
            ctx,
        )
    })
    .unwrap();

    assert_eq!(passed.work, [run_checks(SHA)]);
    assert_eq!(lines_of(&passed.state.unwrap(), ITEM, "would run Check"), 1);
}

/// Task 4's carry: an own step set to Ask me asks its card first: Run it runs it, Skip it goes
/// on with its line.
#[test]
fn ask_me_on_an_own_step_asks_before_it_runs() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({"decides": "askMe"})
    )]));

    let ready = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();

    assert!(ready.work.is_empty(), "{:?}", ready.work);
    let [qid] = ready.asked.as_slice() else {
        panic!("one card: {:?}", ready.asked)
    };
    assert!(qid.as_str().starts_with("acme-demo-15-ask-o1-"), "{qid:?}");
    let asked = ready.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, qid, "Run it");
    assert_eq!(
        taken_patch(&asked, &inbox, &doc_id, &doc).work,
        [own_command("o1", SHA)]
    );
    let (doc_id, doc) = answer_to(&asked, qid, "Skip it");
    let skipped = taken_patch(&asked, &inbox, &doc_id, &doc);
    assert_eq!(skipped.work, [run_checks(SHA)]);
    assert_eq!(
        lines_of(
            &skipped.state.unwrap(),
            ITEM,
            "skipped Lint: you skipped it"
        ),
        1
    );
}

/// Ruling R8: own steps take If it fails: Retry runs once more by itself, Skip goes on, Ask me
/// asks the failure card.
#[test]
fn an_own_step_takes_if_fails() {
    let at_the_fail = |way: &str| {
        let (state, inbox) = running_with_no_escalation(&json!([own(
            "o1",
            "beforePr",
            &lint(),
            "Lint",
            &json!({"ifFails": way, "options": {"kind": "checks", "fixRounds": 0}})
        )]));
        let passed = checks_passed(&state, &inbox);
        let failed = apply_at(
            &passed.state.unwrap(),
            &inbox,
            &own_ran("o1", SHA, lint_failed()),
        )
        .unwrap();
        (failed, inbox)
    };
    let (retried, inbox) = at_the_fail("retry");
    assert_eq!(retried.work, [own_command("o1", SHA)]);
    let once_more = retried.state.unwrap();
    assert_eq!(
        lines_of(
            &once_more,
            ITEM,
            "Lint failed: it runs once more (If it fails: Retry)"
        ),
        1
    );
    let stopped = apply_at(&once_more, &inbox, &own_ran("o1", SHA, lint_failed())).unwrap();
    assert_eq!(item_of(&stopped.state.unwrap()).class, Class::Blocked);

    let (skipped, _) = at_the_fail("skip");
    assert_eq!(skipped.work, [push(SHA)]);

    let (asked, inbox) = at_the_fail("askMe");
    let [qid] = asked.asked.as_slice() else {
        panic!("the failure card: {:?}", asked.asked)
    };
    assert!(qid.as_str().starts_with("fail-acme-demo-15-"), "{qid:?}");
    let blocked = asked.state.unwrap();
    let (doc_id, doc) = answer_to(&blocked, qid, "Skip this step");
    assert_eq!(
        taken_patch(&blocked, &inbox, &doc_id, &doc).work,
        [push(SHA)]
    );
}

/// acme-demo-15's strip in `state`.
fn strip_of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> StepStrip {
    let item = item_of(state);
    let (flow, verdicts) =
        crate::domain::flow::item_verdicts(state, inbox, Some(&item_id(ITEM)), item);
    strip(
        item,
        (&flow, &verdicts),
        waits_on_you(state, inbox, &item_id(ITEM)),
        None,
        None,
    )
}

/// Each mark of `strip` as `(number, mark)`, from step 7 to step 8.
fn marks_7_to_8(strip: &StepStrip) -> Vec<(String, Mark)> {
    let at = |key: &StepKey| {
        strip
            .marks
            .iter()
            .position(|mark| mark.key == *key)
            .unwrap()
    };
    let from = at(&StepKey::BuiltIn(BuiltInStep::Implement));
    let to = at(&StepKey::BuiltIn(BuiltInStep::Checks));
    strip.marks[from..=to]
        .iter()
        .map(|mark| (mark.number.clone(), mark.mark))
        .collect()
}

/// D14, Task 3's m7: own steps are marks of the strip, numbered by their place, by their real
/// state: never done before they ran.
#[test]
fn own_steps_are_marks_7a_7b_in_the_strip() {
    let (state, inbox) = running_with(&json!([
        own("o1", "afterImplement", &lint(), "Lint", &json!({})),
        own(
            "o2",
            "afterImplement",
            &json!({"kind": "command", "command": "npm run types"}),
            "Types",
            &json!({})
        ),
    ]));
    let pairs = |marks: &[(&str, Mark)]| -> Vec<(String, Mark)> {
        marks.iter().map(|(n, m)| ((*n).to_owned(), *m)).collect()
    };
    // Before they ran: next, never done.
    let before = marks_7_to_8(&strip_of(&state, &inbox));
    assert_eq!(
        &before[1..],
        pairs(&[("7a", Mark::Next), ("7b", Mark::Next), ("8", Mark::Next)])
    );
    let first = apply_at(&state, &inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        marks_7_to_8(&strip_of(&first, &inbox)),
        pairs(&[
            ("7", Mark::Done),
            ("7a", Mark::Current),
            ("7b", Mark::Next),
            ("8", Mark::Next)
        ])
    );
    let second = apply_at(&first, &inbox, &own_ran("o1", SHA, ChecksResult::Passed))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        marks_7_to_8(&strip_of(&second, &inbox)),
        pairs(&[
            ("7", Mark::Done),
            ("7a", Mark::Done),
            ("7b", Mark::Current),
            ("8", Mark::Next)
        ])
    );
}

/// D14: a step added before the others takes the first number; the marks keep their ids, so a
/// done step stays done under its new number.
#[test]
fn a_step_added_before_keeps_the_done_marks_of_the_others() {
    let (state, mut inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({})
    )]));
    let first = apply_at(&state, &inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let mut passed = apply_at(&first, &inbox, &own_ran("o1", SHA, ChecksResult::Passed))
        .unwrap()
        .state
        .unwrap();
    with_own(
        &mut inbox,
        &json!([
            own(
                "o2",
                "afterImplement",
                &json!({"kind": "gate", "question": "Go?"}),
                "Look",
                &json!({})
            ),
            own("o1", "afterImplement", &lint(), "Lint", &json!({})),
        ]),
    );
    // The Item reads the flow again (D3: its RETRY or a new batch's first start).
    passed.items.get_mut(&item_id(ITEM)).unwrap().flow_run = None;

    let marks = strip_of(&passed, &inbox).marks;

    let of = |id: &str| {
        marks
            .iter()
            .find(|mark| mark.key == StepKey::Own(step(id)))
            .map(|mark| (mark.number.clone(), mark.mark))
            .unwrap()
    };
    assert_eq!(of("o2"), ("7a".to_owned(), Mark::Next));
    assert_eq!(of("o1"), ("7b".to_owned(), Mark::Done));
}

/// The work plan of [`planned_past_gate`], approved by the user.
fn approved_plan() -> crate::domain::planner::WorkPlan {
    crate::domain::planner::WorkPlan {
        text: "1. Add the filter.".to_owned(),
        rounds: 0,
        reviewing: None,
        approved: Some(crate::domain::planner::PlanApprover::User),
        shortened: false,
        tools_sent_back: false,
        decisions: Vec::new(),
        resume_working: false,
        resume_landed_at: None,
        revising: None,
        planner_ran_on: None,
    }
}

/// acme-demo-15 past the gate, planned first with its plan approved, its Feature holding
/// `steps`: the commit that settles the batch starts its Worker.
fn planned_past_gate(steps: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = past_gate();
    with_own(&mut inbox, steps);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let rating = item.rating.as_mut().unwrap();
    rating.plan = crate::domain::rating::PlanNeed::Needed;
    rating.plan_reason = "Two areas change.".to_owned();
    item.plan = Some(approved_plan());
    (state, inbox)
}

fn first_starts(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| match work {
            Work::Dispatch { kind, .. } => *kind == crate::domain::worker::StartKind::First,
            Work::Stop {
                then: Some(then), ..
            } => matches!(
                then.as_ref(),
                Work::Dispatch {
                    kind: crate::domain::worker::StartKind::First,
                    ..
                }
            ),
            _ => false,
        })
        .count()
}

/// After the plan: a fresh agent reads the approved plan before the first start, which waits
/// for its PASS.
#[test]
fn a_fresh_agent_after_the_plan_holds_the_first_start() {
    let (state, inbox) = planned_past_gate(&json!([own(
        "o1",
        "afterPlan",
        &json!({"kind": "freshAgent", "text": "Does the plan cover the migration?"}),
        "Plan check",
        &json!({})
    )]));

    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(first_starts(&settled), 0, "{:?}", settled.work);
    assert!(
        settled.work.contains(&Work::AskFreshAgent {
            item: item_id(ITEM),
            step: step("o1"),
            sha: None,
        }),
        "{:?}",
        settled.work
    );
    let checking = settled.state.unwrap();
    let pass = apply_at(
        &checking,
        &inbox,
        &fresh("o1", None, Ok(FreshVerdict::Pass)),
    )
    .unwrap();
    assert_eq!(first_starts(&pass), 1, "{:?}", pass.work);
    // A FAIL after the plan has no session: If it fails (Stop) blocks, and the start is taken
    // back.
    let fail = apply_at(
        &checking,
        &inbox,
        &fresh(
            "o1",
            None,
            Ok(FreshVerdict::Fail("no migration step".to_owned())),
        ),
    )
    .unwrap();
    assert_eq!(first_starts(&fail), 0, "{:?}", fail.work);
    let blocked = fail.state.unwrap();
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some("Plan check still fails: no migration step")
    );
    assert!(item_of(&blocked).worker.is_none(), "its place is free");
}

/// After the merge: a fresh agent runs before step 14's follow-up; its FAIL takes the
/// step-14-off path (a merged Item cannot block, Ruling R7).
#[test]
fn a_fresh_agent_after_the_merge_runs_before_step_14() {
    let (state, mut inbox) = super::pr_reads::in_review();
    with_own(
        &mut inbox,
        &json!([own(
            "o1",
            "afterMerge",
            &json!({"kind": "freshAgent", "text": "Is the changelog updated?"}),
            "Changelog",
            &json!({})
        )]),
    );
    let state = flows_set_before_the_start(&state, &inbox);

    let merged = apply_at(&state, &inbox, &super::pr_reads::merged_of(31, &[15])).unwrap();

    assert_eq!(
        merged.work,
        [Work::AskFreshAgent {
            item: item_id(ITEM),
            step: step("o1"),
            sha: None,
        }]
    );
    let checking = merged.state.unwrap();
    assert_eq!(item_of(&checking).class, Class::InReview);
    // Its PASS reads the PR again, whose merged read follows the merge up.
    let pass = apply_at(
        &checking,
        &inbox,
        &fresh("o1", None, Ok(FreshVerdict::Pass)),
    )
    .unwrap();
    assert!(
        pass.work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        pass.work
    );
    let followed = apply_at(
        &pass.state.unwrap(),
        &inbox,
        &super::pr_reads::merged_of(31, &[15]),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&followed).class, Class::Done);
    assert_eq!(lines_of(&followed, ITEM, "Changelog passed"), 1);
    // Its FAIL: the step-14-off path, done.
    let fail = apply_at(
        &checking,
        &inbox,
        &fresh("o1", None, Ok(FreshVerdict::Fail("no entry".to_owned()))),
    )
    .unwrap();
    let off = apply_at(
        &fail.state.unwrap(),
        &inbox,
        &super::pr_reads::merged_of(31, &[15]),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&off).class, Class::Done);
    assert!(
        off.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| line.starts_with("skipped After the merge: Changelog still fails")),
        "{:?}",
        off.items[&item_id(ITEM)].history
    );
}

// The Task 16 review's engine carries: a loose Item's cards with no batch live, and Ruling R10
// of P4 (the Ask me and failure cards take no free answer and no clarify).

/// `state` with acme-demo-15 as `shape`: `"loose"` (in no batch) or `"ended"` (its batch
/// done), and no batch live.
fn with_no_batch_live(mut state: HudState, shape: &str) -> HudState {
    for batch in state.workspace.batches.values_mut() {
        batch.state = crate::domain::workspace::BatchState::Done;
    }
    if shape == "loose" {
        state.items.get_mut(&item_id(ITEM)).unwrap().batch = None;
    }
    assert!(state.workspace.live().is_none());
    state
}

/// acme-demo-15 at its built-in step 8's Ask me card: the patch, the card.
fn at_the_checks_ask_me_card() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, mut inbox) = super::checks::running_checked();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "checks",
        &json!({"decides": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let patch = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();
    let qid = patch.asked[0].clone();
    (patch.state.unwrap(), inbox, qid)
}

/// acme-demo-15 blocked by its built-in Checks with the failure card asked.
fn at_the_checks_failure_card() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, mut inbox) = super::checks::running_checked();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "checks",
        &json!({"ifFails": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let checking = apply_at(&state, &inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let failed = apply_at(
        &checking,
        &inbox,
        &super::checks::ran(SHA, ChecksResult::NotRun("the host is gone".to_owned())),
    )
    .unwrap();
    let qid = failed.asked[0].clone();
    (failed.state.unwrap(), inbox, qid)
}

/// acme-demo-15 at its own step's gate before the PR.
fn at_the_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "beforePr",
        &json!({"kind": "gate", "question": "Ship it?"}),
        "Ship",
        &json!({})
    )]));
    let passed = checks_passed(&state, &inbox);
    let qid = passed.asked[0].clone();
    (passed.state.unwrap(), inbox, qid)
}

/// The Task 16 review: a loose Item's Ask me card and failure card, and an own step's card,
/// are answered with no batch live (loose work runs with none), as is a running Item's of a
/// batch that ended.
#[test]
fn a_loose_items_cards_are_answered_with_no_batch_live() {
    for shape in ["loose", "ended"] {
        let (state, inbox, qid) = at_the_checks_ask_me_card();
        let state = with_no_batch_live(state, shape);
        let (doc_id, doc) = answer_to(&state, &qid, "Run it");
        let run = taken_patch(&state, &inbox, &doc_id, &doc);
        assert_eq!(run.work, [run_checks(SHA)], "{shape}");

        let (state, inbox, qid) = at_the_checks_failure_card();
        let state = with_no_batch_live(state, shape);
        let (doc_id, doc) = answer_to(&state, &qid, "Leave it blocked");
        let left = taken_patch(&state, &inbox, &doc_id, &doc);
        assert!(item_of(&left.state.unwrap()).left_blocked, "{shape}");

        let (state, inbox, qid) = at_the_gate();
        let state = with_no_batch_live(state, shape);
        let (doc_id, doc) = answer_to(&state, &qid, "Go on");
        assert_eq!(
            taken_patch(&state, &inbox, &doc_id, &doc).work,
            [push(SHA)],
            "{shape}"
        );
    }
}

/// Ruling R10 of P4: a card of fixed options (the Ask me card, the failure card, an own step's
/// card) refuses a free answer and a clarify with a clear reason; it is not asked again under a
/// new id, no Item parks, and the card still takes one of its options after.
#[test]
fn a_fixed_card_refuses_a_free_answer_and_a_clarify() {
    use crate::domain::answers::ONE_OF_ITS_OPTIONS;
    for (state, inbox, qid, option) in [
        {
            let (state, inbox, qid) = at_the_checks_ask_me_card();
            (state, inbox, qid, "Run it")
        },
        {
            let (state, inbox, qid) = at_the_checks_failure_card();
            (state, inbox, qid, "Leave it blocked")
        },
        {
            let (state, inbox, qid) = at_the_gate();
            (state, inbox, qid, "Go on")
        },
    ] {
        let (free_id, free) = answer_to(&state, &qid, "Maybe later, the API is down.");
        let mut clarify = serde_json::to_value(&free).unwrap();
        clarify["clarify"] = json!(true);
        let clarify: InboxDoc = serde_json::from_value(clarify).unwrap();
        for doc in [free, clarify] {
            let refused = taken_patch(&state, &inbox, &free_id, &doc);

            assert!(refused.asked.is_empty(), "{qid:?}: {:?}", refused.asked);
            assert!(refused.work.is_empty(), "{qid:?}: {:?}", refused.work);
            let note = refused
                .inbox
                .values()
                .find_map(|doc| note_of_any(doc).map(str::to_owned));
            assert_eq!(note.as_deref(), Some(ONE_OF_ITS_OPTIONS), "{qid:?}");
            let next = refused.state.as_ref().unwrap_or(&state);
            assert!(next.questions.contains_key(&qid), "the card stays: {qid:?}");
            let mut later = inbox.clone();
            later.extend(refused.inbox.clone());
            assert!(
                crate::domain::park::parked(next, &later).is_empty(),
                "no Item parks: {qid:?}"
            );
            // The card still takes one of its options.
            let (doc_id, answer) = answer_to(next, &qid, option);
            let mut answer = serde_json::to_value(&answer).unwrap();
            answer["at"] = json!("2026-11-01T12:00:05.000Z");
            let answer: InboxDoc = serde_json::from_value(answer).unwrap();
            let doc_id = InboxId::new(format!("{}2", doc_id.as_str())).unwrap();
            let taken = taken_patch(next, &later, &doc_id, &answer);
            assert!(
                taken
                    .inbox
                    .values()
                    .all(|doc| note_of_any(doc) != Some(crate::domain::answers::SUPERSEDED)),
                "{qid:?}: {:?}",
                taken.inbox
            );
        }
    }
}

// Fix round 1 of Task 5 (review C1, C2, I1): a late result after the user's Skip or Stop the
// agent moves nothing; Leave it blocked asks no new card.

/// Review C1: a command's result that lands after the user's Skip publishes nothing, and a
/// restart sends no command of a skipped Item.
#[test]
fn a_late_own_result_after_a_skip_publishes_nothing() {
    let (state, inbox) = running_with(&json!([own("o1", "beforePr", &lint(), "Lint", &json!({}))]));
    let running = checks_passed(&state, &inbox).state.unwrap();
    let (doc_id, skip) = command("skip", Some(ITEM));
    let skipped = taken_patch(&running, &inbox, &doc_id, &skip).state.unwrap();

    let late = apply_at(&skipped, &inbox, &own_ran("o1", SHA, ChecksResult::Passed));

    assert!(
        late.as_ref().is_none_or(|patch| patch.work.is_empty()),
        "{late:?}"
    );
    assert_eq!(item_of(&skipped).own_runs, []);
    assert_eq!(
        crate::domain::rules::own_steps::sent_again(
            &skipped,
            &inbox,
            (&item_id(ITEM), item_of(&skipped)),
            &local()
        ),
        []
    );
}

/// Review C2: a command's result that lands after Stop the agent pushes nothing and resumes
/// no session; the step's record is failed "stopped by you", so RETRY runs it again.
#[test]
fn a_late_own_result_after_stop_the_agent_sends_nothing() {
    let (state, inbox) = running_with(&json!([own("o1", "beforePr", &lint(), "Lint", &json!({}))]));
    let running = checks_passed(&state, &inbox).state.unwrap();
    let (doc_id, stop) = command("stopAgent", Some(ITEM));
    let stopped = taken_patch(&running, &inbox, &doc_id, &stop).state.unwrap();

    for result in [ChecksResult::Passed, lint_failed()] {
        let late = apply_at(&stopped, &inbox, &own_ran("o1", SHA, result));
        assert!(
            late.as_ref().is_none_or(|patch| patch.work.is_empty()),
            "{late:?}"
        );
    }
    assert!(matches!(
        phase_of(&stopped, "o1"),
        Some(OwnPhase::Failed { asks: false, .. })
    ));
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&stopped, &inbox, &doc_id, &retry);
    assert_eq!(again.work, [own_command("o1", SHA)]);
}

/// Review I1: Leave it blocked on an own step's failure card asks no new card.
#[test]
fn leave_it_blocked_on_an_own_failure_card_asks_no_new_card() {
    let (state, inbox) = running_with_no_escalation(&json!([own(
        "o1",
        "beforePr",
        &lint(),
        "Lint",
        &json!({"ifFails": "askMe", "options": {"kind": "checks", "fixRounds": 0}})
    )]));
    let passed = checks_passed(&state, &inbox);
    let failed = apply_at(
        &passed.state.unwrap(),
        &inbox,
        &own_ran("o1", SHA, lint_failed()),
    )
    .unwrap();
    let qid = failed.asked[0].clone();
    let blocked = failed.state.unwrap();
    let (doc_id, doc) = answer_to(&blocked, &qid, "Leave it blocked");

    let left = taken_patch(&blocked, &inbox, &doc_id, &doc);

    assert!(left.asked.is_empty(), "{:?}", left.asked);
    let next = left.state.unwrap();
    assert!(item_of(&next).left_blocked);
    // RETRY still runs the step.
    let (doc_id, retry) = command("retry", Some(ITEM));
    assert_eq!(
        taken_patch(&next, &inbox, &doc_id, &retry).work,
        [own_command("o1", SHA)]
    );
}

// Fix round 1 of Task 5: Rulings R12 to R14 of P4, the review's I4 and M3.

/// Ruling R13 of P4: past its rounds a command's fail takes the Item's one escalation, as a
/// Check's does; the escalated session's commit runs the step again, and its next spent rounds
/// take If it fails. A run that could not run takes none.
#[test]
fn an_own_step_escalates_like_the_checks() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({"options": {"kind": "checks", "fixRounds": 0}})
    )]));
    let running = apply_at(&state, &inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();

    let failed = apply_at(&running, &inbox, &own_ran("o1", SHA, lint_failed())).unwrap();

    let escalates = failed.work.iter().any(|work| {
        matches!(work, Work::Stop { then: Some(then), .. }
        if matches!(then.as_ref(), Work::Dispatch {
            kind: crate::domain::worker::StartKind::Escalation { .. }, ..
        }))
    });
    assert!(escalates, "{:?}", failed.work);
    let after = failed.state.unwrap();
    assert_eq!(
        lines_of(&after, ITEM, "escalated for Lint: npm run lint"),
        1
    );
    assert_ne!(item_of(&after).class, Class::Blocked);
    // The escalated session lands and ends on a commit: the command runs again there.
    let landed = apply_at(&after, &inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();
    let again = apply_at(&resumed(landed), &inbox, &ended(&format!("READY: {FIXED}"))).unwrap();
    assert_eq!(again.work, [own_command("o1", FIXED)]);
    // Its next spent rounds take If it fails (Stop): no second escalation.
    let stopped = apply_at(
        &again.state.unwrap(),
        &inbox,
        &own_ran("o1", FIXED, lint_failed()),
    )
    .unwrap();
    assert!(!publishes(&stopped));
    assert_eq!(item_of(&stopped.state.unwrap()).class, Class::Blocked);

    // A run that could not run takes no escalation.
    let not_run = apply_at(
        &running,
        &inbox,
        &own_ran(
            "o1",
            SHA,
            ChecksResult::NotRun("lint: not found".to_owned()),
        ),
    )
    .unwrap();
    assert_eq!(item_of(&not_run.state.unwrap()).class, Class::Blocked);
}

/// `in_review()`'s PR #31 merged, its Feature holding `steps`: the merged read's patch.
fn merged_with(steps: &Value) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = super::pr_reads::in_review();
    with_own(&mut inbox, steps);
    let state = flows_set_before_the_start(&state, &inbox);
    (
        apply_at(&state, &inbox, &super::pr_reads::merged_of(31, &[15])).unwrap(),
        inbox,
    )
}

/// Ruling R12 of P4: after the merge, If it fails: Ask me asks the failure card with Retry and
/// Skip this step (no Leave it blocked), and the Item does not block; Skip follows the merge up.
#[test]
fn after_the_merge_the_failure_card_offers_retry_and_skip() {
    let (merged, inbox) = merged_with(&json!([own(
        "o1",
        "afterMerge",
        &json!({"kind": "freshAgent", "text": "Is the changelog updated?"}),
        "Changelog",
        &json!({"ifFails": "askMe"})
    )]));
    let failed = apply_at(
        &merged.state.unwrap(),
        &inbox,
        &fresh("o1", None, Ok(FreshVerdict::Fail("no entry".to_owned()))),
    )
    .unwrap();

    let [qid] = failed.asked.as_slice() else {
        panic!("the failure card: {:?}", failed.asked)
    };
    let asked = failed.state.unwrap();
    assert_ne!(item_of(&asked).class, Class::Blocked);
    match &asked.questions[qid] {
        Question::Choice { options, .. } => assert_eq!(options, &["Retry", "Skip this step"]),
        other => panic!("{other:?}"),
    }
    // A PR read meanwhile follows nothing up: the card keeps step 14 open.
    let meanwhile = apply_at(&asked, &inbox, &super::pr_reads::merged_of(31, &[15]));
    assert!(
        meanwhile
            .as_ref()
            .is_none_or(|patch| patch
                .state
                .as_ref()
                .is_none_or(|next| item_of(next).class != Class::Done)),
        "{meanwhile:?}"
    );
    let (doc_id, doc) = answer_to(&asked, qid, "Retry");
    assert_eq!(
        taken_patch(&asked, &inbox, &doc_id, &doc).work,
        [Work::AskFreshAgent {
            item: item_id(ITEM),
            step: step("o1"),
            sha: None,
        }]
    );
    let (doc_id, doc) = answer_to(&asked, qid, "Skip this step");
    let skipped = taken_patch(&asked, &inbox, &doc_id, &doc);
    let followed = apply_at(
        &skipped.state.unwrap(),
        &inbox,
        &super::pr_reads::merged_of(31, &[15]),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&followed).class, Class::Done);
    assert_eq!(lines_of(&followed, ITEM, crate::domain::follow::MERGED), 1);
}

/// Ruling R12 of P4: after the merge the own Ask me card offers Run it and Skip it, no Stop;
/// a gate's Stop takes the step-14-off path with its line.
#[test]
fn after_the_merge_the_own_ask_me_card_has_no_stop() {
    let (merged, inbox) = merged_with(&json!([own(
        "o1",
        "afterMerge",
        &json!({"kind": "freshAgent", "text": "Check it."}),
        "Check",
        &json!({"decides": "askMe"})
    )]));
    let [qid] = merged.asked.as_slice() else {
        panic!("the Ask me card: {:?}", merged.asked)
    };
    let asked = merged.state.unwrap();
    match &asked.questions[qid] {
        Question::Confirm { options, .. } => assert_eq!(options, &["Run it", "Skip it"]),
        other => panic!("{other:?}"),
    }
    let (doc_id, doc) = answer_to(&asked, qid, "Stop");
    let refused = taken_patch(&asked, &inbox, &doc_id, &doc);
    assert!(refused.work.is_empty(), "{:?}", refused.work);

    let (merged, inbox) = merged_with(&json!([own(
        "o1",
        "afterMerge",
        &json!({"kind": "gate", "question": "Close the issue?"}),
        "Close",
        &json!({})
    )]));
    let qid = merged.asked[0].clone();
    let asked = merged.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, &qid, "Stop");
    let stopped = taken_patch(&asked, &inbox, &doc_id, &doc);
    let off = apply_at(
        &stopped.state.unwrap(),
        &inbox,
        &super::pr_reads::merged_of(31, &[15]),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&off).class, Class::Done);
    assert!(
        off.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| line.starts_with("skipped After the merge: stopped at Close")),
        "{:?}",
        off.items[&item_id(ITEM)].history
    );
}

/// Ruling R14 of P4: the after-implement point runs on every agent commit, a PR's fix round's
/// too; the before-PR point only before the first publish.
#[test]
fn after_implement_runs_on_a_prs_fix_round_commit() {
    let (mut state, inbox) = running_with(&json!([
        own("o1", "afterImplement", &lint(), "Lint", &json!({})),
        own(
            "o2",
            "beforePr",
            &json!({"kind": "command", "command": "npm run e2e"}),
            "E2E",
            &json!({})
        ),
    ]));
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.pr = Some(crate::domain::item::Pr::opened(31));
    item.class = Class::InReview;

    let fixed = apply_at(&state, &inbox, &ended(&format!("FIXED: {SHA}"))).unwrap();

    assert_eq!(fixed.work, [own_command("o1", SHA)]);
    let checking = apply_at(
        &fixed.state.unwrap(),
        &inbox,
        &own_ran("o1", SHA, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(checking.work, [run_checks(SHA)]);
    let passed = apply_at(
        &checking.state.unwrap(),
        &inbox,
        &super::checks::ran(SHA, ChecksResult::Passed),
    )
    .unwrap();
    assert!(
        !passed.work.contains(&own_command("o2", SHA)),
        "before the PR: the first publish only: {:?}",
        passed.work
    );
}

/// Review I4: after CI is green, a failing command is a fix round to the session and a PR read
/// meanwhile neither merges nor asks MERGE?; a session step sends `step:`; a review step runs
/// its reviewers at the head.
#[test]
fn own_steps_after_ci_green_fix_send_and_review_at_the_head() {
    let mut ready = super::pr_reads::open_case("ready to merge");
    ready.merge_methods.squash = true;
    let head = crate::domain::worker::sha12(&ready.head).to_owned();
    let at_green = |steps: &Value| {
        let (state, mut inbox) = super::pr_reads::in_review();
        with_own(&mut inbox, steps);
        let state = flows_set_before_the_start(&state, &inbox);
        let read = apply_at(&state, &inbox, &super::pr_reads::open(ready.clone())).unwrap();
        (read, inbox)
    };

    let (read, inbox) = at_green(&json!([own(
        "o1",
        "afterCiGreen",
        &lint(),
        "Lint",
        &json!({})
    )]));
    let failed = apply_at(
        &read.state.unwrap(),
        &inbox,
        &own_ran("o1", &head, lint_failed()),
    )
    .unwrap();
    assert!(
        resumed_text_of(&failed).is_some_and(|text| text.starts_with("fix: the step Lint ran")),
        "{:?}",
        failed.work
    );
    let fixing = failed.state.unwrap();
    let meanwhile = apply_at(&fixing, &inbox, &super::pr_reads::open(ready.clone()));
    assert!(
        meanwhile.as_ref().is_none_or(|patch| patch.asked.is_empty()
            && !patch
                .work
                .iter()
                .any(|work| matches!(work, Work::Merge { .. }))),
        "{meanwhile:?}"
    );

    let (read, _) = at_green(&json!([own(
        "o1",
        "afterCiGreen",
        &json!({"kind": "sessionAgent", "text": "Update the changelog."}),
        "Changelog",
        &json!({})
    )]));
    assert!(
        resumed_text_of(&read).is_some_and(|text| text.starts_with("step: Changelog:")),
        "{:?}",
        read.work
    );
    assert!(read.asked.is_empty(), "no MERGE? yet: {:?}", read.asked);

    let (read, _) = at_green(&json!([own(
        "o1",
        "afterCiGreen",
        &json!({"kind": "review", "review": {
            "reviewers": [{"kind": "claude", "class": null, "effort": null}],
            "blocksOn": ["critical"], "fixRounds": 1}}),
        "Second look",
        &json!({})
    )]));
    assert_eq!(
        read.work,
        [Work::RunOwnReview {
            item: item_id(ITEM),
            step: step("o1"),
            sha: head.clone(),
        }]
    );
}

/// The text a session resumes with in `patch`: a resume, alone or after a stop.
fn resumed_text_of(patch: &Patch) -> Option<String> {
    patch.work.iter().find_map(|work| match work {
        Work::Resume { text, .. } => Some(text.clone()),
        Work::Stop {
            then: Some(then), ..
        } => match then.as_ref() {
            Work::Resume { text, .. } => Some(text.clone()),
            _ => None,
        },
        _ => None,
    })
}

/// Review I4: a gate after the plan holds the first start; Go on releases it, Stop frees the
/// agent place.
#[test]
fn a_gate_after_the_plan_holds_the_first_start() {
    let (state, inbox) = planned_past_gate(&json!([own(
        "o1",
        "afterPlan",
        &json!({"kind": "gate", "question": "Start it?"}),
        "Go",
        &json!({})
    )]));

    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(first_starts(&settled), 0, "{:?}", settled.work);
    let qid = settled
        .asked
        .iter()
        .find(|qid| qid.as_str().starts_with("acme-demo-15-gate-o1-"))
        .unwrap_or_else(|| panic!("the gate: {:?}", settled.asked))
        .clone();
    let asked = settled.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, &qid, "Go on");
    assert_eq!(first_starts(&taken_patch(&asked, &inbox, &doc_id, &doc)), 1);
    let (doc_id, doc) = answer_to(&asked, &qid, "Stop");
    let stopped = taken_patch(&asked, &inbox, &doc_id, &doc);
    assert_eq!(first_starts(&stopped), 0, "{:?}", stopped.work);
    let blocked = stopped.state.unwrap();
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert!(item_of(&blocked).worker.is_none(), "its place is free");
}

/// Review M3: an own card on an Item that ended takes no answer (only a card after the merge
/// does), and the merge drops a gate after CI is green with its card.
#[test]
fn an_ended_items_own_card_takes_no_answer() {
    let mut ready = super::pr_reads::open_case("ready to merge");
    ready.merge_methods.squash = true;
    let (state, mut inbox) = super::pr_reads::in_review();
    with_own(
        &mut inbox,
        &json!([own(
            "o1",
            "afterCiGreen",
            &json!({"kind": "gate", "question": "Merge it?"}),
            "Look",
            &json!({})
        )]),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let read = apply_at(&state, &inbox, &super::pr_reads::open(ready)).unwrap();
    let qid = read.asked[0].clone();
    let mut done = read.state.unwrap();
    done.items.get_mut(&item_id(ITEM)).unwrap().class = Class::Done;

    let (doc_id, doc) = answer_to(&done, &qid, "Stop");
    let stop = taken_patch(&done, &inbox, &doc_id, &doc);
    assert_eq!(
        stop.state
            .as_ref()
            .map_or(Class::Done, |next| item_of(next).class),
        Class::Done
    );

    let mut asked = done.clone();
    asked.items.get_mut(&item_id(ITEM)).unwrap().class = Class::InReview;
    let merged = apply_at(&asked, &inbox, &super::pr_reads::merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    assert!(!merged.questions.contains_key(&qid));
    assert_eq!(item_of(&merged).own_runs, []);
}

// Fix round 2 of Task 5: Stop the agent closes an own card; the ceiling card's block is read
// as a built-in step's block.

/// The questions of acme-demo-15 open in `state`.
fn open_cards(state: &HudState) -> Vec<&str> {
    state
        .questions
        .iter()
        .filter(|(_, question)| question.item() == Some(&item_id(ITEM)))
        .map(|(qid, _)| qid.as_str())
        .collect()
}

/// Stop the agent while an own card is open (review I1 of round 1): the card goes, so no
/// answer is left that closes nothing, and the user's RETRY asks exactly `new` cards (one for
/// a gate; none for an Ask me card or a failure card, which RETRY grants and runs).
fn stop_closes_the_card_and_retry_asks(
    (state, inbox, qid): (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId),
    new: usize,
) {
    assert_eq!(open_cards(&state), [qid.as_str()]);
    let (doc_id, stop) = command("stopAgent", Some(ITEM));
    let stopped = taken_patch(&state, &inbox, &doc_id, &stop);
    let stopped = stopped.state.expect("Stop the agent changed the state");
    assert_eq!(open_cards(&stopped), Vec::<&str>::new(), "{qid:?}");

    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&stopped, &inbox, &doc_id, &retry);
    assert_eq!(again.asked.len(), new, "{qid:?}: {:?}", again.asked);
    let asked = again.state.expect("RETRY changed the state");
    assert_eq!(
        open_cards(&asked),
        again
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        "{qid:?}"
    );
}

#[test]
fn stop_the_agent_closes_an_own_gate_card() {
    stop_closes_the_card_and_retry_asks(at_the_gate(), 1);
}

#[test]
fn stop_the_agent_closes_an_own_ask_me_card() {
    let (state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({"decides": "askMe"})
    )]));
    let ready = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();
    let qid = ready.asked[0].clone();

    stop_closes_the_card_and_retry_asks((ready.state.unwrap(), inbox, qid), 0);
}

/// No path leaves an own failure card open beside a live Worker today (a block fails the
/// Worker, the after-merge card follows a done one), so the Worker is made live here: whatever
/// the Worker's state, the record's card goes with Stop the agent.
#[test]
fn stop_the_agent_closes_an_own_failure_card() {
    let (state, inbox) = running_with_no_escalation(&json!([own(
        "o1",
        "beforePr",
        &lint(),
        "Lint",
        &json!({"ifFails": "askMe", "options": {"kind": "checks", "fixRounds": 0}})
    )]));
    let passed = checks_passed(&state, &inbox).state.unwrap();
    let failed = apply_at(&passed, &inbox, &own_ran("o1", SHA, lint_failed())).unwrap();
    let qid = failed.asked[0].clone();
    let mut asked = failed.state.unwrap();
    asked
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;

    stop_closes_the_card_and_retry_asks((asked, inbox, qid), 0);
}

/// An Item on its route's last cell under the default ceiling (`c3/high`), after-implement
/// holding a Lint with no fix round: its first fail asks the ceiling card.
fn at_the_ceiling_card() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, inbox) = running_with(&json!([own(
        "o1",
        "afterImplement",
        &lint(),
        "Lint",
        &json!({"options": {"kind": "checks", "fixRounds": 0}})
    )]));
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let cell = crate::domain::examples::cell("c3/high");
    item.rating.as_mut().unwrap().tier = cell;
    let mut route = crate::domain::routing::Route::new(cell, &bounds);
    route.start_made(&bounds, &now());
    route.start_landed();
    item.tier = Some(route.current());
    item.route = Some(route);
    let running = apply_at(&state, &inbox, &super::checks::ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let failed = apply_at(&running, &inbox, &own_ran("o1", SHA, lint_failed())).unwrap();
    let [qid] = failed.asked.as_slice() else {
        panic!("the ceiling card: {:?} {:?}", failed.asked, failed.work)
    };
    assert!(qid.as_str().starts_with("ceiling-"), "{qid:?}");
    (failed.state.clone().unwrap(), inbox, qid.clone())
}

/// After the ceiling card of an own step's escalation, the Item is blocked and its record is no
/// longer Fixing (no session fixes it): the block reads as a built-in step's ceiling block does,
/// the Worker's own failure, step 7's If it fails. A Try once's session that ends on a commit
/// runs the step again.
#[test]
fn the_ceiling_card_of_an_own_step_leaves_a_block_step_7_reads() {
    let (blocked, inbox, qid) = at_the_ceiling_card();

    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_ne!(phase_of(&blocked, "o1"), Some(OwnPhase::Fixing));
    assert_eq!(
        crate::domain::rules::if_fails::failed_step(item_of(&blocked)),
        Some(BuiltInStep::Implement)
    );
    // Try once: the session lands, ends on a commit and the step runs there again.
    let (doc_id, doc) = answer_to(&blocked, &qid, "Try once on fable/high");
    let tried = taken_patch(&blocked, &inbox, &doc_id, &doc);
    let landed = apply_at(&tried.state.unwrap(), &inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();
    let again = apply_at(&resumed(landed), &inbox, &ended(&format!("READY: {FIXED}"))).unwrap();
    assert_eq!(again.work, [own_command("o1", FIXED)]);
}
