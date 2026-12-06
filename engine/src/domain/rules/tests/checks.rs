//! P1 Task 9: Jarvis runs the checks (user-flow spec §6.2 step 8, §10 rule 6).

use super::*;
use crate::domain::Item;
use crate::domain::checks::{CHECKS_AGAIN, ChecksResult, HELD_BY_THE_GUARD, NO_CHECKS_SET};
use crate::domain::flow_step::FlowStep;
use crate::domain::relay::WAITS_FOR_QA_PLAN;
use crate::domain::rules::in_context_guarded;
use std::path::PathBuf;

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const FIXED_SHA: &str = "4b5c6d7";
const URL: &str = "http://127.0.0.1:4111/sort";

/// acme/demo's Setup with one Check, `npm test`.
fn checked(state: &HudState) -> HudState {
    with_rows(state, json!({"checks": ["npm test"]}))
}

/// acme-demo-15's Worker running in a repository with a Check.
pub(super) fn running_checked() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    (checked(&state), inbox)
}

pub(super) fn ready(sha: &str) -> WorkResult {
    polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {sha}"),
        None,
    )
}

pub(super) fn ran(sha: &str, result: ChecksResult) -> WorkResult {
    super::result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM),
            sha: sha.to_owned(),
            result,
            ignored: None,
            changed: None,
        },
    )
}

pub(super) fn failed(tail: &str) -> ChecksResult {
    ChecksResult::Failed {
        command: "npm test".to_owned(),
        code: Some(1),
        tail: tail.to_owned(),
    }
}

fn run_checks(sha: &str, round: u8) -> Work {
    Work::RunChecks {
        item: item_id(ITEM),
        sha: sha.to_owned(),
        round,
    }
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

/// The state after `READY: <SHA>` in a repository with a Check: its checks run.
pub(super) fn checking() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running_checked();
    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    (patch.state.unwrap(), inbox)
}

/// `state`'s Worker after its fix round's resume landed: working, nothing pending.
fn resumed_fix(mut state: HudState) -> HudState {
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

/// The text the Worker's session resumes with in `patch` (after its stop).
fn resumed_with(patch: &Patch) -> &str {
    match stop_of(patch).1 {
        Some(Work::Resume { text, .. }) => text,
        other => panic!("a resume: {other:?}"),
    }
}

/// Whether `patch` starts a new Worker (an escalation): a dispatch, after a stop or alone.
fn starts_a_worker(patch: &Patch) -> bool {
    patch.work.iter().any(|work| match work {
        Work::Dispatch { .. } => true,
        Work::Stop { then, .. } => matches!(then.as_deref(), Some(Work::Dispatch { .. })),
        _ => false,
    })
}

#[test]
fn ready_runs_the_checks() {
    let (state, inbox) = running_checked();

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(patch.work, vec![run_checks(SHA, 0), turn_end_stop()]);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.step, Some(FlowStep::Checks));
    assert_eq!(item.next.as_deref(), Some("runs the checks at 3f9a2c1"));
    assert_eq!(lines_of(&next, ITEM, "ready at 3f9a2c1"), 1);
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
}

#[test]
fn a_fail_is_a_fix_round_with_the_tail() {
    let (state, inbox) = checking();

    let patch = apply_at(
        &state,
        &inbox,
        &ran(SHA, failed("FAIL sort.test.ts\nexpected 1")),
    )
    .unwrap();

    assert_eq!(
        resumed_with(&patch),
        "fix: the check `npm test` failed at 3f9a2c1 (exit 1). Its last lines:\nFAIL \
         sort.test.ts\nexpected 1"
    );
    assert_eq!(stop_of(&patch).0, "fake-acme-demo-15");
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "check failed: npm test (round 1)"), 1);
    let item = item_of(&next);
    assert_eq!(item.step, Some(FlowStep::FixRound));
    assert_eq!(item.class, Class::Todo);
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
}

#[test]
fn a_pass_after_a_fix_goes_on() {
    let (state, inbox) = checking();
    let fixing = apply_at(&state, &inbox, &ran(SHA, failed("boom")))
        .unwrap()
        .state
        .unwrap();
    let fixed = polled(
        ended_row(),
        &format!("Fixed the sort.\nFIXED: {FIXED_SHA}"),
        None,
    );

    let again = apply_at(&resumed_fix(fixing), &inbox, &fixed).unwrap();

    assert_eq!(again.work, vec![run_checks(FIXED_SHA, 1), turn_end_stop()]);
    let checking_again = again.state.unwrap();
    let passed = apply_at(
        &checking_again,
        &inbox,
        &ran(FIXED_SHA, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(
        passed.work,
        vec![Work::Push {
            item: item_id(ITEM),
            sha: FIXED_SHA.to_owned(),
            expect: None,
            onto: "worktree-gh-15".to_owned(),
        }]
    );
    let next = passed.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "checks passed at 4b5c6d7"), 1);
    // After a `READY:` end, the publish (Ruling R2; P1 Task 10).
    let item = item_of(&next);
    assert_eq!(item.step, Some(FlowStep::Publish));
    assert_eq!(item.next.as_deref(), Some(crate::domain::publish::PUSHES));
    assert_eq!(item.class, Class::Todo);
}

/// The state at its `n`th fail in a row: `n - 1` fail lines in its history, its checks
/// running at [`SHA`].
pub(super) fn at_fail(n: usize) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = checking();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    for round in 1..n {
        item.add_line(&now(), format!("check failed: npm test (round {round})"));
    }
    (state, inbox)
}

#[test]
fn a_program_not_found_blocks_at_once() {
    let (state, inbox) = checking();
    let reason = "pnpm not found on this machine's PATH (host local)";

    let patch = apply_at(
        &state,
        &inbox,
        &ran(SHA, ChecksResult::NotRun(reason.to_owned())),
    )
    .unwrap();

    assert_eq!(patch.work, Vec::new());
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("checks did not run: pnpm not found on this machine's PATH (host local)")
    );
    assert!(
        !item
            .history
            .values()
            .any(|line| line.starts_with("check failed")),
        "no fix round: {:?}",
        item.history
    );
}

#[test]
fn no_checks_says_nothing_tested_and_goes_on() {
    let (state, inbox) = running();

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(
        patch.work,
        vec![
            Work::Push {
                item: item_id(ITEM),
                sha: SHA.to_owned(),
                expect: None,
                onto: "worktree-gh-15".to_owned(),
            },
            turn_end_stop()
        ]
    );
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, NO_CHECKS_SET), 1);
    assert_eq!(item_of(&next).step, Some(FlowStep::Publish));
}

#[test]
fn retry_after_a_block_runs_the_checks_again() {
    let (state, inbox) = checking();
    let blocked = apply_at(
        &state,
        &inbox,
        &ran(SHA, ChecksResult::NotRun("host down".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    assert_eq!(patch.work, vec![run_checks(SHA, 0)]);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.step, Some(FlowStep::Checks));
    assert_eq!(item.next.as_deref(), Some("runs the checks at 3f9a2c1"));
    assert_eq!(lines_of(&next, ITEM, CHECKS_AGAIN), 1);
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
}

#[test]
fn under_the_guard_checks_still_run() {
    let (state, inbox) = running_checked();

    let patch = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &ready(SHA), ctx)
    })
    .unwrap();

    assert_eq!(patch.work, vec![run_checks(SHA, 0), turn_end_stop()]);
    assert!(!patch.work[0].held_by_the_guard());
    assert!(patch.work[0].runs_a_worker());
    // A fail under the guard is a "would send fix" line, no resume.
    let checking = patch.state.unwrap();
    let failed = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&checking, &inbox, &ran(SHA, failed("boom")), ctx)
    })
    .unwrap();
    assert_eq!(failed.work, Vec::new());
    let next = failed.state.unwrap();
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "would send fix: check failed: npm test (round 1)"
        ),
        1
    );
    // Held: the checks no longer run, so no reconcile runs them again.
    assert_eq!(item_of(&next).next.as_deref(), Some(HELD_BY_THE_GUARD));
    assert_eq!(crate::domain::checks::running_at(item_of(&next)), None);
}

/// A worktree not at the agent's commit is a fix round of its own, counted.
#[test]
fn an_uncommitted_worktree_is_a_counted_fix_round() {
    let (state, inbox) = checking();
    let dirty = ChecksResult::Uncommitted {
        head: "1111222233334444".to_owned(),
        dirty: Vec::new(),
    };

    let patch = apply_at(&state, &inbox, &ran(SHA, dirty)).unwrap();

    assert_eq!(
        resumed_with(&patch),
        "fix: commit your work; HEAD is 1111222233334444, not 3f9a2c1"
    );
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "check failed: uncommitted work (round 1)"),
        1
    );
}

/// A run at a commit the Item no longer checks (a newer end, a resume) changes nothing.
#[test]
fn a_late_run_changes_nothing() {
    let (state, inbox) = checking();

    assert_eq!(
        apply_at(&state, &inbox, &ran("9999999", ChecksResult::Passed)),
        None
    );
}

/// `READY:` after the QA of a commit that passed its checks runs nothing again.
#[test]
fn ready_after_a_passed_commit_goes_on() {
    let (mut state, inbox) = running_checked();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), "checks passed at 3f9a2c1".to_owned());

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(
        patch.work,
        vec![
            Work::Push {
                item: item_id(ITEM),
                sha: SHA.to_owned(),
                expect: None,
                onto: "worktree-gh-15".to_owned(),
            },
            turn_end_stop()
        ]
    );
    assert_eq!(item_of(&patch.state.unwrap()).step, Some(FlowStep::Publish));
}

/// P1 Task 11 (Task 9's note): a checks block on an Item with a PR is one rule, as the checks'
/// escalation step blocks it: `blocked`, its PR still read as a Run's block (a later read writes
/// its facts and keeps the reason; a merge by hand still ends it), and `retry` runs the checks
/// again and makes it `in-review` again.
#[test]
fn a_checks_block_on_a_pr_is_blocked_until_retry() {
    let (mut state, inbox) = running_checked();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.pr = Some(crate::domain::item::Pr::opened(151));
    item.class = Class::InReview;
    let fixed = polled(ended_row(), &format!("FIXED: {SHA}"), None);
    let checking = apply_at(&state, &inbox, &fixed).unwrap().state.unwrap();
    assert_eq!(item_of(&checking).class, Class::InReview);

    let patch = apply_at(
        &checking,
        &inbox,
        &ran(SHA, ChecksResult::NotRun("gone".to_owned())),
    )
    .unwrap();

    let blocked = patch.state.unwrap();
    let reason = Some("checks did not run: gone");
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(item_of(&blocked).next.as_deref(), reason);
    assert!(crate::domain::carry::blocked_by_the_batch(item_of(
        &blocked
    )));
    let read = super::result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 151,
            read: Ok(crate::domain::pr_facts::examples::read_of_case(
                "a person's open thread",
            )),
        },
    );
    let after_read = apply_at(&blocked, &inbox, &read).map_or(blocked.clone(), |patch| {
        assert!(
            patch.work.is_empty(),
            "no step on a block: {:?}",
            patch.work
        );
        patch.state.unwrap_or_else(|| blocked.clone())
    });
    assert_eq!(
        item_of(&after_read).next.as_deref(),
        reason,
        "the reason stays"
    );
    assert_eq!(item_of(&after_read).class, Class::Blocked);
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&after_read, &inbox, &doc_id, &retry);
    assert!(
        matches!(again.work.as_slice(), [Work::RunChecks { .. }]),
        "{:?}",
        again.work
    );
    assert_eq!(item_of(&again.state.unwrap()).class, Class::InReview);
}

/// Task 9's note (a): an escalation for a fix round on a PR starts a new session whose first
/// failing check counts as round 1: the checks passed before the round, which starts the count.
#[test]
fn an_escalated_fix_sessions_first_failed_check_is_round_1() {
    let (mut state, inbox) = running_checked();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.pr = Some(crate::domain::item::Pr::opened(151));
    item.class = Class::InReview;
    for line in [
        "check failed: npm test (round 1)",
        "check failed: npm test (round 2)",
        "checks passed at 1a2b3c4",
        "fix sent: checks build @ 0a0a0a0a0a0a",
        "retried on opus/high: round limit: checks still red after two fixes",
    ] {
        let at = item.history.keys().last().copied().unwrap_or_default() + 1;
        item.history.insert(at, line.to_owned());
    }
    let fixed = polled(ended_row(), &format!("FIXED: {SHA}"), None);
    let checking = apply_at(&state, &inbox, &fixed).unwrap().state.unwrap();

    let failed = apply_at(
        &checking,
        &inbox,
        &ran(
            SHA,
            ChecksResult::Failed {
                command: "npm test".to_owned(),
                code: Some(1),
                tail: "1 failing\n".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert!(
        item_of(&failed)
            .history
            .values()
            .any(|line| line == "check failed: npm test (round 1)"
                && item_of(&failed).history.values().last() == Some(line)),
        "{:?}",
        item_of(&failed).history
    );
}

/// A message queued while the checks run waits for them; once they passed, the next read of
/// the same ended turn delivers it.
#[test]
fn the_queue_waits_for_the_checks() {
    let (state, mut inbox) = running_checked();
    let message: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": "Also check the empty list.",
        "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400500-message-m"), message);

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    assert_eq!(patch.work, vec![run_checks(SHA, 0), turn_end_stop()]);
    let checking = patch.state.unwrap();
    assert_eq!(apply_at(&checking, &inbox, &ready(SHA)), None, "still held");

    let passed = apply_at(&checking, &inbox, &ran(SHA, ChecksResult::Passed))
        .unwrap()
        .state
        .unwrap();
    // The publish holds it too (P1 Task 10); once the PR is open it goes.
    assert_eq!(
        apply_at(&passed, &inbox, &ready(SHA)),
        None,
        "held while it pushes"
    );
    let pushed = super::result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM),
            outcome: crate::domain::publish::PushOutcome::Pushed {
                branch: "gh-15".to_owned(),
                head: "3f9a2c1d4e5f".to_owned(),
                committed_on: None,
                template: None,
            },
        },
    );
    let opening = apply_at(&passed, &inbox, &pushed).unwrap().state.unwrap();
    let opened = super::result(
        START,
        WorkOutcome::PrOpened {
            item: item_id(ITEM),
            branch: "gh-15".to_owned(),
            opened: Ok(crate::domain::publish::PrOpening::Created {
                number: 40,
                url: "https://github.com/acme/demo/pull/40".to_owned(),
            }),
            reviewers: None,
            ai: None,
            moved: None,
            assigned: None,
            project: None,
        },
    );
    let published = apply_at(&opening, &inbox, &opened).unwrap().state.unwrap();
    let delivered = apply_at(&published, &inbox, &ready(SHA)).unwrap();

    assert!(
        matches!(stop_of(&delivered).1, Some(Work::Resume { docs, .. }) if docs.len() == 1),
        "{:?}",
        delivered.work
    );
}

/// A reconcile after a restart runs again the checks the engine died in.
#[test]
fn a_reconcile_runs_the_checks_again() {
    let (state, inbox) = checking();
    let rows = crate::domain::agents::parse_rows(
        &json!([{"id": "fake-acme-demo-15", "sessionId": "session-acme-demo-15",
            "name": "gh-15", "cwd": "/code/demo", "kind": "background", "startedAt": 2_000,
            "status": "idle", "state": "done"}])
        .to_string(),
    )
    .unwrap()
    .rows;
    let reconcile = super::result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows,
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: true,
        },
    );

    let patch = apply_at(&state, &inbox, &reconcile).unwrap();

    assert!(patch.work.contains(&run_checks(SHA, 0)), "{:?}", patch.work);
}

/// The Item at its `n`th fail in a row with no escalation left (no rating, no route).
pub(super) fn at_fail_with_no_escalation(n: usize) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = at_fail(n);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = None;
    item.route = None;
    (state, inbox)
}

#[test]
fn three_fails_escalate_once_then_block() {
    // The third fail is still a fix round in the same session.
    let (third, inbox) = at_fail(3);
    let patch = apply_at(&third, &inbox, &ran(SHA, failed("boom"))).unwrap();
    assert!(resumed_with(&patch).starts_with("fix: the check `npm test`"));
    assert!(!starts_a_worker(&patch));

    // The fourth: the Item's escalation, a fresh session one class up.
    let (fourth, inbox) = at_fail(4);
    let escalated = apply_at(&fourth, &inbox, &ran(SHA, failed("boom"))).unwrap();
    assert!(starts_a_worker(&escalated), "{:?}", escalated.work);
    let next = escalated.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "escalated for the checks: npm test"),
        1
    );
    assert_eq!(lines_of(&next, ITEM, "check failed: npm test (round 4)"), 1);
    // No longer at the checks: a second outcome of the same run changes nothing.
    assert_eq!(crate::domain::checks::running_at(item_of(&next)), None);
    assert_eq!(apply_at(&next, &inbox, &ran(SHA, failed("boom"))), None);
    // Under the write guard the escalation is a "would start" line, and no start.
    let guarded = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&fourth, &inbox, &ran(SHA, failed("boom")), ctx)
    })
    .unwrap();
    assert!(!starts_a_worker(&guarded), "{:?}", guarded.work);
    assert_eq!(
        crate::domain::checks::running_at(item_of(guarded.state.as_ref().unwrap())),
        None
    );

    // With no escalation left, the fourth fail blocks with RETRY's reason.
    let (spent, inbox) = at_fail_with_no_escalation(4);
    let blocked = apply_at(&spent, &inbox, &ran(SHA, failed("boom"))).unwrap();
    assert!(!starts_a_worker(&blocked), "{:?}", blocked.work);
    let next = blocked.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some("checks still fail: npm test"));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);
}

/// Ruling R27: the escalated session gets its own three fix rounds.
#[test]
fn the_escalated_session_gets_its_own_rounds() {
    let (mut state, inbox) = at_fail(4);
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), "escalated for the checks: npm test".to_owned());

    let patch = apply_at(&state, &inbox, &ran(SHA, failed("boom"))).unwrap();

    assert!(resumed_with(&patch).starts_with("fix: the check `npm test`"));
    assert!(!starts_a_worker(&patch));
    // The session's first fail: round 1 again (the first session's round 1 is there too).
    assert_eq!(
        lines_of(
            &patch.state.unwrap(),
            ITEM,
            "check failed: npm test (round 1)"
        ),
        2
    );
}

/// A `retry` after "checks still fail" starts the count again: the next fail is round 1.
#[test]
fn a_retry_counts_the_rounds_again() {
    let (spent, inbox) = at_fail_with_no_escalation(4);
    let blocked = apply_at(&spent, &inbox, &ran(SHA, failed("boom")))
        .unwrap()
        .state
        .unwrap();
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&blocked, &inbox, &doc_id, &retry)
        .state
        .unwrap();

    let patch = apply_at(&again, &inbox, &ran(SHA, failed("boom"))).unwrap();

    assert!(resumed_with(&patch).starts_with("fix: the check"));
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "check failed: npm test (round 1)"), 2);
}

/// acme-demo-15's Worker on port 4111 in a repository with a Check and a dev server.
fn running_served() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let rows = crate::domain::examples::merged(
        crate::domain::examples::dev_rows(4111),
        json!({"checks": ["npm test"]}),
    );
    let mut state = with_rows(&state, rows);
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .port = Some(4111);
    (state, inbox)
}

/// The served Item after `READY: <SHA>` and its pass: asked to serve.
fn asked_to_serve() -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running_served();
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    (
        apply_at(&checking, &inbox, &ran(SHA, ChecksResult::Passed)).unwrap(),
        inbox,
    )
}

/// The port and commit of the engine's QA server `patch` starts (bounded resources, Task 11).
fn serves_qa_at(patch: &Patch) -> Option<(u16, &str)> {
    patch.work.iter().find_map(|work| match work {
        Work::ServeQa { port, sha, .. } => Some((*port, sha.as_str())),
        _ => None,
    })
}

/// Ruling R28 (spec §6.2: step 8, then 10): with a dev server, the pass serves the commit; the
/// engine starts the QA server itself (bounded resources, Task 11), the session waits.
#[test]
fn a_pass_with_a_dev_server_starts_the_qa_server() {
    let (patch, _) = asked_to_serve();

    assert_eq!(serves_qa_at(&patch), Some((4111, SHA)));
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "QA server starts at 3f9a2c1"), 1);
    assert_eq!(item_of(&next).step, Some(FlowStep::Qa));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
}

/// Issue #7: in a repository whose only dev server is the Part `packages/ui`'s, a pass whose
/// change touches the Part serves it on its port; one whose change touches no Part with a
/// server skips the QA and goes to the publish.
#[test]
fn a_pass_that_touches_a_part_with_a_dev_server_starts_the_qa_server() {
    let (state, inbox) = running();
    let mut state = with_rows(
        &state,
        json!({"parts": [{"path": "packages/ui", "checks": ["npm test"],
            "devServer": {"command": "node server.mjs --port 6006", "port": 6006, "workerPorts": 6106}}]}),
    );
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .port = Some(6106);
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let ran_on = |paths: &[&str]| {
        super::result(
            START,
            WorkOutcome::ChecksRan {
                item: item_id(ITEM),
                sha: SHA.to_owned(),
                result: ChecksResult::Passed,
                ignored: None,
                changed: Some(paths.iter().map(|path| (*path).to_owned()).collect()),
            },
        )
    };

    let in_part = apply_at(&checking, &inbox, &ran_on(&["packages/ui/Button.tsx"])).unwrap();
    assert_eq!(serves_qa_at(&in_part), Some((6106, SHA)));

    let outside = apply_at(&checking, &inbox, &ran_on(&["README.md"])).unwrap();
    assert!(
        outside
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { .. })),
        "{:?}",
        outside.work
    );
    assert_eq!(
        lines_of(&outside.state.unwrap(), ITEM, "QA server starts at 3f9a2c1"),
        0
    );
}

/// Its `QA:` end at the passed commit goes to today's QA path, with no second run.
#[test]
fn a_qa_end_after_the_serve_goes_to_the_qa() {
    let (patch, inbox) = asked_to_serve();
    let served = resumed_fix(patch.state.unwrap());
    let qa = polled(ended_row(), &format!("QA: {URL} @ {SHA}"), None);

    let at_qa = apply_at(&served, &inbox, &qa).unwrap();

    assert!(
        !at_qa
            .work
            .iter()
            .any(|work| matches!(work, Work::RunChecks { .. })),
        "{:?}",
        at_qa.work
    );
    assert!(
        at_qa
            .work
            .iter()
            .any(|work| matches!(work, Work::Serve { .. })),
        "{:?}",
        at_qa.work
    );
    let next = at_qa.state.unwrap();
    assert_eq!(item_of(&next).next.as_deref(), Some(WAITS_FOR_QA_PLAN));
    assert_eq!(lines_of(&next, ITEM, &format!("QA: {URL} @ {SHA}")), 1);
}

/// A `QA:` end at another commit (a QA fail's fix) runs the checks again first, then the QA.
#[test]
fn a_moved_sha_runs_the_checks_again_first() {
    let (patch, inbox) = asked_to_serve();
    let served = resumed_fix(patch.state.unwrap());
    let qa = polled(ended_row(), &format!("QA: {URL} @ {FIXED_SHA}"), None);

    let moved = apply_at(&served, &inbox, &qa).unwrap();
    assert_eq!(moved.work, vec![run_checks(FIXED_SHA, 0), turn_end_stop()]);
    let passed = apply_at(
        &moved.state.unwrap(),
        &inbox,
        &ran(FIXED_SHA, ChecksResult::Passed),
    )
    .unwrap();

    assert!(
        passed
            .work
            .iter()
            .any(|work| matches!(work, Work::Serve { .. })),
        "{:?}",
        passed.work
    );
    assert_eq!(
        item_of(&passed.state.unwrap()).next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );
}

/// A `QA:` end with no `qa-serve:` before it (an old prompt, an old store) reads as `READY:`.
#[test]
fn a_qa_end_without_a_serve_reads_as_ready() {
    let (state, inbox) = running_checked();
    let qa = polled(ended_row(), &format!("QA: {URL} @ {SHA}"), None);

    let patch = apply_at(&state, &inbox, &qa).unwrap();

    assert_eq!(patch.work, vec![run_checks(SHA, 0), turn_end_stop()]);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "ready at 3f9a2c1"), 1);
    assert_eq!(lines_of(&next, ITEM, &format!("QA: {URL} @ {SHA}")), 0);
}

/// `READY:` after `qa: pass` at the commit its QA ran on goes to the publish, not to a second
/// serve.
#[test]
fn ready_after_its_qa_goes_to_the_publish() {
    let (patch, inbox) = asked_to_serve();
    let mut served = resumed_fix(patch.state.unwrap());
    served
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), format!("QA: {URL} @ {SHA}"));

    let after_qa = polled(
        ended_row(),
        &format!("Title: Sort the list\n\nQA passed.\nREADY: {SHA}"),
        None,
    );
    let done = apply_at(&served, &inbox, &after_qa).unwrap();

    assert_eq!(
        done.work,
        vec![
            Work::Push {
                item: item_id(ITEM),
                sha: SHA.to_owned(),
                expect: None,
                onto: "worktree-gh-15".to_owned(),
            },
            turn_end_stop()
        ]
    );
    assert_eq!(item_of(&done.state.unwrap()).step, Some(FlowStep::Publish));
}

/// Under the write guard a fail is held (the checks no longer run, a reconcile runs none);
/// `retry` notes the hold while the guard is on, and runs the checks once it is off.
#[test]
fn a_guarded_fail_is_held_until_a_retry_past_the_guard() {
    let (state, inbox) = checking();
    let held = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &ran(SHA, failed("boom")), ctx)
    })
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&held).next.as_deref(), Some(HELD_BY_THE_GUARD));
    assert_eq!(crate::domain::checks::running_at(item_of(&held)), None);
    let (doc_id, retry) = command("retry", Some(ITEM));

    let guarded = taken_guarded(&held, &inbox, &doc_id, &retry);
    assert_eq!(
        note_of_any(&guarded.inbox[&doc_id]),
        Some(HELD_BY_THE_GUARD)
    );
    assert_eq!(guarded.work, Vec::new());

    let lifted = taken_patch(&held, &inbox, &doc_id, &retry);
    assert_eq!(lifted.work, vec![run_checks(SHA, 0)]);
}

/// Ruling R29 (spec §10 rule 6): failing checks escalate at most once. The escalated session
/// gets its own three rounds, then the block with RETRY, never a second escalation; a `retry`
/// after the block starts a fresh count, with one escalation again.
#[test]
fn failing_checks_escalate_at_most_once() {
    let (mut state, inbox) = at_fail(4);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.add_line(&now(), "escalated for the checks: npm test".to_owned());
    for round in 1..=3 {
        item.add_line(&now(), format!("check failed: npm test (round {round})"));
    }

    let blocked = apply_at(&state, &inbox, &ran(SHA, failed("boom"))).unwrap();

    assert!(!starts_a_worker(&blocked), "{:?}", blocked.work);
    let next = blocked.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some("checks still fail: npm test"));

    // A retry after the block: a fresh count, so the next session's fourth fail escalates.
    let (doc_id, retry) = command("retry", Some(ITEM));
    let mut again = taken_patch(&next, &inbox, &doc_id, &retry).state.unwrap();
    let item = again.items.get_mut(&item_id(ITEM)).unwrap();
    for round in 1..=3 {
        item.add_line(&now(), format!("check failed: npm test (round {round})"));
    }
    let escalated = apply_at(&again, &inbox, &ran(SHA, failed("boom"))).unwrap();
    assert!(starts_a_worker(&escalated), "{:?}", escalated.work);
}

/// Ruling R30: after a QA fail the agent commits and ends `READY:`; the checks run on the new
/// commit (no serve before them), then the engine's QA server serves it.
#[test]
fn a_qa_fail_ready_runs_the_checks_then_serves_again() {
    let (patch, inbox) = asked_to_serve();
    let mut asked = resumed_fix(patch.state.unwrap());
    asked
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), format!("QA: {URL} @ {SHA}"));
    let after_fail = polled(
        ended_row(),
        &format!("Title: Sort the list\n\nFixed QA2.\nREADY: {FIXED_SHA}"),
        None,
    );

    let checking = apply_at(&asked, &inbox, &after_fail).unwrap();
    assert_eq!(
        checking.work,
        vec![run_checks(FIXED_SHA, 0), turn_end_stop()]
    );
    let passed = apply_at(
        &checking.state.unwrap(),
        &inbox,
        &ran(FIXED_SHA, ChecksResult::Passed),
    )
    .unwrap();

    assert_eq!(
        serves_qa_at(&passed),
        Some((4111, FIXED_SHA)),
        "{:?}",
        passed.work
    );
}

/// Fix round 2 (C): a repository with a dev server whose Worker has no port skips the QA with
/// one line, then publishes.
#[test]
fn a_worker_with_no_port_skips_the_qa_with_its_line() {
    let (mut state, inbox) = running_served();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .port = None;
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();

    let passed = apply_at(&checking, &inbox, &ran(SHA, ChecksResult::Passed)).unwrap();

    assert_eq!(
        passed.work,
        vec![Work::Push {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            expect: None,
            onto: "worktree-gh-15".to_owned(),
        }]
    );
    let next = passed.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "QA skipped: the Worker has no port"),
        1
    );
    assert_eq!(item_of(&next).step, Some(FlowStep::Publish));
}

/// Fix round 2 (C): "no checks set" is written once per commit: not again at its `QA:` end.
#[test]
fn no_checks_set_is_written_once_per_commit() {
    let (state, inbox) = running();
    let mut state = with_rows(&state, crate::domain::examples::dev_rows(4111));
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .port = Some(4111);
    let served = resumed_fix(
        apply_at(&state, &inbox, &ready(SHA))
            .unwrap()
            .state
            .unwrap(),
    );
    let qa = polled(ended_row(), &format!("QA: {URL} @ {SHA}"), None);

    let at_qa = apply_at(&served, &inbox, &qa).unwrap().state.unwrap();

    assert_eq!(lines_of(&at_qa, ITEM, NO_CHECKS_SET), 1);
    assert_eq!(item_of(&at_qa).next.as_deref(), Some(WAITS_FOR_QA_PLAN));
}

/// Ruling R46 (review I2): a run's read of the worktree's ignored files lands on the Item, for
/// its Worker's worktree: what was there before the commands is the agent's, what they wrote
/// the engine's. A run whose read failed keeps the engine's and trusts no list of the agent's.
#[test]
fn a_run_keeps_the_ignored_files_the_agent_left() {
    let (state, inbox) = checking();
    let read = crate::domain::clean_up::IgnoredRead {
        before: vec![".env.local".to_owned()],
        after: Some(vec![".env.local".to_owned(), ".eslintcache".to_owned()]),
    };
    let landed = super::result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            result: failed("boom"),
            ignored: Some(read),
            changed: None,
        },
    );

    let next = apply_at(&state, &inbox, &landed).unwrap().state.unwrap();

    let kept = item_of(&next).checked_ignored.as_ref().unwrap();
    assert_eq!(kept.worktree, "gh-15");
    assert_eq!(kept.agents, [".env.local"]);
    assert_eq!(kept.engines, [".eslintcache"]);
    assert!(!kept.unsure);
    // Engine-only: the field never reaches the HUD's bindings, and an old store reads it as none.
    let mut old = serde_json::to_value(item_of(&next)).unwrap();
    old.as_object_mut().unwrap().remove("checkedIgnored");
    let read: Item = serde_json::from_value(old).unwrap();
    assert_eq!(read.checked_ignored, None);

    let unread = apply_at(&state, &inbox, &ran(SHA, failed("boom")))
        .unwrap()
        .state
        .unwrap();
    assert!(item_of(&unread).checked_ignored.as_ref().unwrap().unsure);
}
