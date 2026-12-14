//! Bounded resources, Task 11: the engine runs the QA dev server (`Work::ServeQa`), and stops it
//! at the QA card's answer (`Work::StopQa`), when the Item leaves its QA step
//! (`qa_port::qa_servers_wanted`) and at its clean up. A production preview, or more instances,
//! is the one QA serve the session still does.

use std::path::PathBuf;

use super::checks::{ran, ready};
use super::*;
use crate::domain::checks::{ChecksResult, HELD_BY_THE_GUARD};
use crate::domain::flow_step::FlowStep;
use crate::domain::qa::{QaOutcome, QaPlan};
use crate::domain::qa_port::qa_servers_wanted;
use crate::domain::qa_preview::{QaServe, QaServeMode};
use crate::domain::question::QaTest;
use crate::domain::relay::{WAITS_FOR_QA_PLAN, WAITS_FOR_YOUR_QA};
use crate::domain::rules::in_context_guarded;
use crate::domain::worker::followed_workers;

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const URL: &str = "http://localhost:4111/";

/// acme-demo-15's Worker on port 4111 in a repository with a Check and a dev server, with the
/// Setup's `more` rows over them.
fn running_with(more: Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let rows = crate::domain::examples::merged(
        crate::domain::examples::merged(
            crate::domain::examples::dev_rows(4111),
            json!({"checks": ["npm test"]}),
        ),
        more,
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

/// The Item of `running_with(more)` after `READY: <SHA>` and its checks' pass (`guarded`:
/// under the write guard): that patch.
fn passed_with(more: Value, guarded: bool) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running_with(more);
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let patch = in_context_guarded(&now(), &[], guarded, |ctx| {
        apply(&checking, &inbox, &ran(SHA, ChecksResult::Passed), ctx)
    })
    .unwrap();
    (patch, inbox)
}

fn served(outcome: Result<String, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::QaServed {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            outcome,
        },
    )
}

/// The engine's QA server listens at [`URL`]: that patch.
fn at_the_qa_line() -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (passed, inbox) = passed_with(json!({}), false);
    let state = passed.state.unwrap();
    let patch = apply_at(&state, &inbox, &served(Ok(URL.to_owned()))).unwrap();
    (patch.state.clone().unwrap(), inbox, patch)
}

fn plan(serve: Option<QaServe>) -> QaPlan {
    QaPlan {
        question: "Test the sort: 1 test".to_owned(),
        evidence: "The diff sorts by name.".to_owned(),
        login: String::new(),
        tests: vec![QaTest {
            id: "QA1".to_owned(),
            criterion: "A1".to_owned(),
            role: "developer".to_owned(),
            title: "the list is sorted".to_owned(),
            steps: vec!["Open /".to_owned()],
            expected: "the names in order".to_owned(),
            result: None,
            kept: None,
            why: None,
            automated: None,
            by: None,
        }],
        serve,
    }
}

/// The QA author's `plan` landed on the Item at its engine-served `QA:` line, the Setup's
/// `rows` over the dev server's: that patch and its card.
fn card_with(plan: QaPlan, rows: Value) -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, inbox, _) = at_the_qa_line();
    let state = with_rows(
        &state,
        crate::domain::examples::merged(crate::domain::examples::dev_rows(4111), rows),
    );
    let outcome = result(
        START,
        WorkOutcome::Qa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            url: URL.to_owned(),
            sha: SHA.to_owned(),
            round: 1,
            outcome: QaOutcome::Plan(plan),
        },
    );
    let patch = apply_at(&state, &inbox, &outcome).unwrap();
    (patch.state.clone().unwrap(), inbox, patch)
}

fn stops_the_qa_server(work: &[Work]) -> bool {
    work.iter()
        .any(|work| matches!(work, Work::StopQa { item, .. } if *item == item_id(ITEM)))
}

/// The text of the resume in `work`, alone or after its Stop.
fn resume_text(work: &[Work]) -> Option<String> {
    work.iter().find_map(|work| match work {
        Work::Stop { then, .. } => match then.as_deref() {
            Some(Work::Resume { text, .. }) => Some(text.clone()),
            _ => None,
        },
        Work::Resume { text, .. } => Some(text.clone()),
        _ => None,
    })
}

/// A pass with a dev server starts the engine's QA server in the Item's worktree on the
/// Worker's port; no `qa-serve:` message goes to the session, which waits idle.
#[test]
fn checks_that_pass_serve_qa_from_the_engine() {
    let (patch, _) = passed_with(
        json!({"serverEnv": [{"name": "BASE_URL", "value": "http://localhost:{port}"}]}),
        false,
    );

    assert_eq!(
        patch.work,
        vec![Work::ServeQa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            host: Some(local()),
            worktree: PathBuf::from(".claude/worktrees/gh-15"),
            port: 4111,
            sha: SHA.to_owned(),
            env: vec![crate::domain::qa_port::ServerEnvValue {
                name: "BASE_URL".to_owned(),
                value: "http://localhost:{port}".to_owned(),
            }],
        }]
    );
    assert_eq!(resume_text(&patch.work), None);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "QA server starts at 3f9a2c1"), 1);
    assert_eq!(lines_of(&next, ITEM, "qa-serve sent at 3f9a2c1"), 0);
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.step, Some(FlowStep::Qa));
    // The HUD's WORKING · QA PLAN while the engine starts the server (no new `next` text).
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_QA_PLAN));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
    assert!(
        qa_servers_wanted(&next).contains(&(item_id(ITEM), crate::domain::qa_port::QaKind::Item))
    );
}

/// Under the write guard no server starts: the "would" line, and the checks' hold.
#[test]
fn under_the_guard_no_qa_server_starts() {
    let (patch, _) = passed_with(json!({}), true);

    assert_eq!(patch.work, Vec::new());
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "would start the QA server at 3f9a2c1"),
        1
    );
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(HELD_BY_THE_GUARD)
    );
}

/// The server's address writes the same `QA:` line a Worker's `QA:` end writes, and the QA
/// goes on from it as before: the dev servers' check first, then the author.
#[test]
fn the_qa_served_url_writes_the_qa_line() {
    let (state, _, patch) = at_the_qa_line();

    assert_eq!(lines_of(&state, ITEM, &format!("QA: {URL} @ {SHA}")), 1);
    assert_eq!(
        patch.work,
        vec![Work::Serve {
            repo: RepoName::new("acme/demo").unwrap(),
            host: Some(local()),
            parts: Vec::new(),
        }]
    );
    let item = &state.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_QA_PLAN));
    assert_eq!(item.step, Some(FlowStep::Qa));
    assert_eq!(
        crate::domain::qa::qa_line_of(item),
        Some((URL.to_owned(), SHA.to_owned()))
    );
}

/// A late address, for an Item that no longer waits for its server, changes nothing.
#[test]
fn a_late_qa_server_changes_nothing() {
    let (state, inbox, _) = at_the_qa_line();

    assert_eq!(apply_at(&state, &inbox, &served(Ok(URL.to_owned()))), None);
}

/// The QA card's answer goes to the session as before, and the engine's QA server stops.
#[test]
fn an_answered_qa_card_stops_the_qa_server() {
    let (state, mut inbox, asked) = card_with(plan(None), json!({}));
    let qid = asked.asked[0].clone();
    assert_eq!(
        state.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_YOUR_QA)
    );
    assert!(!stops_the_qa_server(&asked.work), "{:?}", asked.work);
    let (doc, answer) = answer_to(&state, &qid, "QA1 PASS");
    inbox.insert(doc, answer);

    // The answer's read of the Worker's ended tail: its `READY:` end, read again.
    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(
        resume_text(&patch.work).as_deref(),
        Some("qa: pass\nQA1 PASS")
    );
    assert!(stops_the_qa_server(&patch.work), "{:?}", patch.work);
}

/// A plan that needs a production preview still asks the session (the exception), after the
/// engine's QA server gives up the port.
#[test]
fn a_preview_qa_still_asks_the_session() {
    let preview = QaServe {
        mode: QaServeMode::Preview,
        instances: 1,
        why: "The cache runs only in a production build.".to_owned(),
        state: None,
    };
    let (state, _, patch) = card_with(
        plan(Some(preview)),
        json!({"previewServer": {"build": "npm run build", "start": "npm run start"}}),
    );

    let stop = patch
        .work
        .iter()
        .position(|work| matches!(work, Work::StopQa { .. }));
    let resume = patch
        .work
        .iter()
        .position(|work| matches!(work, Work::Stop { .. } | Work::Resume { .. }));
    assert!(
        matches!((stop, resume), (Some(stop), Some(resume)) if stop < resume),
        "{:?}",
        patch.work
    );
    let text = resume_text(&patch.work).unwrap();
    assert!(
        text.starts_with("qa-serve: the QA plan needs a production preview"),
        "{text}"
    );
    // While it serves, its session holds its Worker's build place, idle or not.
    let followed = followed_workers(&state);
    assert!(
        followed
            .iter()
            .any(|worker| worker.item == item_id(ITEM) && worker.serves_qa),
        "{followed:?}"
    );
}

/// A plan on the dev server alone: the session serves nothing, and holds no place for it.
#[test]
fn a_dev_plan_asks_the_session_nothing() {
    let (state, _, patch) = card_with(plan(None), json!({}));

    assert_eq!(resume_text(&patch.work), None, "{:?}", patch.work);
    assert!(
        followed_workers(&state)
            .iter()
            .all(|worker| !worker.serves_qa)
    );
}

/// A server that did not start goes the way the Worker's `BLOCKED:` end of its QA serve goes
/// once its blocker read names no issue (`blocked_end`): the block's line, then the
/// escalation, a fresh session one class up that can fix what keeps the server down.
#[test]
fn a_qa_server_that_fails_to_start_goes_the_failed_round_way() {
    let (passed, inbox) = passed_with(json!({}), false);
    let state = passed.state.unwrap();

    let patch = apply_at(&state, &inbox, &served(Err("exited 1".to_owned()))).unwrap();

    let next = patch.state.clone().unwrap();
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "blocked: the QA server did not start: exited 1"
        ),
        1
    );
    assert!(
        patch.work.iter().any(|work| match work {
            Work::Dispatch { .. } => true,
            Work::Stop { then, .. } => matches!(then.as_deref(), Some(Work::Dispatch { .. })),
            _ => false,
        }),
        "{:?}",
        patch.work
    );
}

/// The Item leaves its QA step at its next `READY:` (after `qa: pass`): its server is no longer
/// wanted, and the executor stops it.
#[test]
fn the_qa_server_is_not_wanted_once_the_item_leaves_its_qa() {
    let (state, inbox, _) = at_the_qa_line();
    assert!(
        qa_servers_wanted(&state).contains(&(item_id(ITEM), crate::domain::qa_port::QaKind::Item))
    );
    let mut answered = state.clone();
    answered
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;

    let after = apply_at(
        &answered,
        &inbox,
        &polled(
            ended_row(),
            &format!("Title: Sort the list\n\nQA passed.\nREADY: {SHA}"),
            None,
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert!(
        !qa_servers_wanted(&after).contains(&(item_id(ITEM), crate::domain::qa_port::QaKind::Item))
    );
}

/// While the engine starts the QA server of a new round, the Item's newest `QA:` line is an
/// earlier round's: the repository's dev server coming up asks no author for that old line.
#[test]
fn a_starting_qa_server_asks_no_author_for_an_earlier_qa_line() {
    let (passed, inbox) = passed_with(json!({}), false);
    let mut state = passed.state.unwrap();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .history
        .insert(1, "QA: http://localhost:4111/ @ 1a2b3c4".to_owned());
    let up = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Ok(4111),
        },
    );

    let patch = apply_at(&state, &inbox, &up).unwrap_or_default();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Qa { .. })),
        "{:?}",
        patch.work
    );
}

/// The reconcile of the local machine with acme/demo's clone (an engine restart's first
/// connect).
fn reconcile() -> WorkResult {
    result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows: Vec::new(),
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: false,
        },
    )
}

fn serves_again(work: &[Work]) -> bool {
    work.iter().any(|work| {
        matches!(work, Work::ServeQa { item, port: 4111, sha, .. }
            if *item == item_id(ITEM) && sha == SHA)
    })
}

/// Fix round 1, C1: the engine died while it started the QA server (the line "QA server starts
/// at", no `QA:` line yet): the reconcile starts it again, so the Item does not wait for ever.
#[test]
fn a_reconcile_starts_again_a_qa_server_whose_start_the_engine_died_in() {
    let (passed, inbox) = passed_with(json!({}), false);
    let state = passed.state.unwrap();

    let patch = apply_at(&state, &inbox, &reconcile()).unwrap();

    assert!(serves_again(&patch.work), "{:?}", patch.work);
    let served = apply_at(&state, &inbox, &served(Ok(URL.to_owned()))).unwrap();
    assert_eq!(
        lines_of(&served.state.unwrap(), ITEM, &format!("QA: {URL} @ {SHA}")),
        1
    );
}

/// Fix round 1, I1: an engine restart ended the QA server of an open QA card: the reconcile
/// starts it again on the card's port. Once it listens nothing changes (no second `QA:` line,
/// no author); a start that fails writes a line the user sees.
#[test]
fn a_reconcile_starts_the_qa_server_of_an_open_card_again_quietly() {
    let (state, inbox, _) = card_with(plan(None), json!({}));

    let patch = apply_at(&state, &inbox, &reconcile()).unwrap();

    assert!(serves_again(&patch.work), "{:?}", patch.work);
    assert!(
        apply_at(&state, &inbox, &served(Ok(URL.to_owned()))).is_none(),
        "a quiet restore"
    );
    let failed = apply_at(&state, &inbox, &served(Err("exited 1".to_owned()))).unwrap();
    assert!(failed.work.is_empty(), "{:?}", failed.work);
    let failed = failed.state.unwrap();
    assert_eq!(
        lines_of(&failed, ITEM, "the QA server did not start again: exited 1"),
        1
    );
    assert_eq!(
        failed.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_YOUR_QA)
    );
}

/// Fix round 1, I1: an Item that left its QA gets no QA server again at a reconcile.
#[test]
fn a_reconcile_starts_no_qa_server_for_an_item_past_its_qa() {
    let (state, inbox, _) = card_with(plan(None), json!({}));
    let mut state = state;
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), format!("ready at {SHA}"));

    let work = apply_at(&state, &inbox, &reconcile())
        .map(|patch| patch.work)
        .unwrap_or_default();

    assert!(!serves_again(&work), "{work:?}");
}

/// Fix round 1, I4 (ruling R15): a dev command that names no port (its port in its own
/// config) cannot be put on the QA port by the engine: the session serves the QA, as before.
#[test]
fn a_dev_command_with_no_port_word_asks_the_session() {
    let rows = json!({"devServer": {"command": "npm run dev", "port": 4100, "workerPorts": 4111}});

    let (patch, _) = passed_with(rows, false);

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ServeQa { .. })),
        "{:?}",
        patch.work
    );
    assert!(
        resume_text(&patch.work).is_some_and(|text| text.starts_with("qa-serve:")),
        "{:?}",
        patch.work
    );
    assert_eq!(
        lines_of(&patch.state.unwrap(), ITEM, "qa-serve sent at 3f9a2c1"),
        1
    );
}

/// The engine-served QA card of acme-demo-15 answered with `verdict`: the state once the answer
/// reached the Worker.
fn answered(verdict: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox, asked) = card_with(plan(None), json!({}));
    let (doc, answer) = answer_to(&state, &asked.asked[0], verdict);
    inbox.insert(doc, answer);
    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    assert!(stops_the_qa_server(&patch.work), "{:?}", patch.work);
    // The answer is taken.
    inbox.extend(patch.inbox.clone());
    (patch.state.unwrap(), inbox)
}

/// The reconcile of `host` with acme/demo's clone.
fn reconcile_on(host: HostName) -> WorkResult {
    result(
        START,
        WorkOutcome::Reconciled {
            host,
            rows: Vec::new(),
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: true,
        },
    )
}

/// Fix round 2, I5 (ruling R19): the answer writes the line "QA answered at <sha12>", so a
/// reconcile before the Worker's `READY:` starts no QA server for the answered card.
#[test]
fn a_reconcile_starts_no_qa_server_for_an_answered_qa_card() {
    let (state, inbox) = answered("QA1 FAIL: the names are not sorted");
    assert_eq!(lines_of(&state, ITEM, "QA answered at 3f9a2c1"), 1);

    let work = apply_at(&state, &inbox, &reconcile())
        .map(|patch| patch.work)
        .unwrap_or_default();

    assert!(!serves_again(&work), "{work:?}");
}

/// Fix round 2, I5 (ruling R19): an answered card's QA server is no longer wanted, so the
/// executor stops it whatever stopped first.
#[test]
fn an_answered_qa_card_is_not_a_wanted_qa_server() {
    let (open, _, _) = card_with(plan(None), json!({}));
    assert!(
        qa_servers_wanted(&open).contains(&(item_id(ITEM), crate::domain::qa_port::QaKind::Item))
    );

    let (state, _) = answered("QA1 PASS");

    assert!(
        !qa_servers_wanted(&state).contains(&(item_id(ITEM), crate::domain::qa_port::QaKind::Item))
    );
}

/// Fix round 2 (ruling R19): after the fix round, the new commit's QA server is wanted again,
/// and a reconcile starts it again.
#[test]
fn a_new_qa_line_after_the_fix_round_is_wanted_again() {
    const FIXED: &str = "5a6b7c8";
    let (state, inbox) = answered("QA1 FAIL: the names are not sorted");
    // The fix round's resume landed and runs, then ends `READY:` at the fixed commit.
    let mut state = state;
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;
    worker.state = WorkerState::Working;
    let fixed = polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {FIXED}"),
        None,
    );
    // The card's Setup sets no Check: the `READY:` goes to the QA at once.
    let passed = apply_at(&state, &inbox, &fixed).unwrap();
    assert!(
        passed
            .work
            .iter()
            .any(|work| matches!(work, Work::ServeQa { sha, .. } if sha == FIXED)),
        "{:?}",
        passed.work
    );
    let served = result(
        START,
        WorkOutcome::QaServed {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            sha: FIXED.to_owned(),
            outcome: Ok(URL.to_owned()),
        },
    );
    let state = apply_at(&passed.state.unwrap(), &inbox, &served)
        .unwrap()
        .state
        .unwrap();

    assert!(
        qa_servers_wanted(&state).contains(&(item_id(ITEM), crate::domain::qa_port::QaKind::Item))
    );
    let work = apply_at(&state, &inbox, &reconcile()).unwrap().work;
    assert!(
        work.iter()
            .any(|work| matches!(work, Work::ServeQa { sha, .. } if sha == FIXED)),
        "{work:?}"
    );
}

/// Minor 3: a Worker on another machine gets its QA server again on that machine.
#[test]
fn a_remote_workers_reconcile_starts_its_qa_server_there() {
    let remote = HostName::new("acme-box").unwrap();
    let (state, inbox, _) = card_with(plan(None), json!({}));
    let mut state = state;
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .host = Some(remote.clone());

    let work = apply_at(&state, &inbox, &reconcile_on(remote.clone()))
        .unwrap()
        .work;

    assert!(
        work.iter().any(|work| matches!(work,
            Work::ServeQa { item, host, port: 4111, .. }
                if *item == item_id(ITEM) && host.as_ref() == Some(&remote))),
        "{work:?}"
    );
}
