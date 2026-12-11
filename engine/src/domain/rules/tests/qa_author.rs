use super::*;
use crate::domain::qa::{QA_AUTHOR_FAILED, QUEUED_QA_ANSWER_DROPPED, QaOutcome, QaPlan, TunnelKey};
use crate::domain::question::{QaEnv, QaTest};
use crate::domain::relay::{WAITS_FOR_QA_PLAN, WAITS_FOR_YOUR_QA, sent_to};

const ITEM: &str = "acme-demo-15";
const URL: &str = "http://127.0.0.1:4110/migrations";
const SHA: &str = "4f2c1ab";

/// acme/demo's Setup rows with a dev server: its Items' `QA:` lines wait for it.
fn dev_rows() -> Value {
    crate::domain::examples::dev_rows(4110)
}

/// acme/demo's Setup rows with no dev server (the defaults).
fn no_dev() -> Value {
    json!({})
}

/// [`apply`] with acme/demo's Setup on `rows`.
fn apply_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    rows: &Value,
) -> Option<Patch> {
    let now = now();
    apply(
        &with_rows(state, rows.clone()),
        inbox,
        result,
        &WorkContext {
            wake: Wake { now: &now },
            clones: &[],
            write_guard: false,
            ports: &crate::domain::dispatch::PortFacts::default(),
            windows: None,
            workspace: None,
            machines: &[],
            failed_clones: &[],
            idle_sessions: &[],
        },
    )
}

fn qa_work(url: &str) -> Work {
    Work::Qa {
        target: crate::domain::qa_port::QaFor::Item,
        item: item_id(ITEM),
        url: url.to_owned(),
        sha: SHA.to_owned(),
    }
}

fn serve() -> Work {
    Work::Serve {
        repo: RepoName::new("acme/demo").unwrap(),
        // The machine its Worker runs on (P3 Task 7).
        host: Some(crate::domain::HostName::new("local").unwrap()),
        parts: Vec::new(),
    }
}

/// acme-demo-15's Worker ended its turn on `QA: <url> @ 4f2c1ab`, its Setup on `rows`.
fn at_qa(url: &str, rows: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, inbox) = serving_qa();
    let text = format!("Ready for a hand test.\nQA: {url} @ {SHA}");
    let patch = apply_with(&state, &inbox, &polled(ended_row(), &text, None), rows).unwrap();
    (patch.state.clone().unwrap(), inbox, patch)
}

fn landed(outcome: QaOutcome) -> WorkResult {
    result(
        START,
        WorkOutcome::Qa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            url: URL.to_owned(),
            sha: SHA.to_owned(),
            round: 1,
            outcome,
        },
    )
}

fn test(k: u32) -> QaTest {
    QaTest {
        id: format!("QA{k}"),
        criterion: format!("criterion {k}"),
        role: "developer".to_owned(),
        title: format!("test {k}"),
        steps: vec!["Open /migrations".to_owned()],
        expected: "it shows".to_owned(),
        result: None,
        kept: None,
        why: None,
        automated: None,
        by: None,
    }
}

fn plan() -> QaPlan {
    QaPlan {
        question: "Test the migration check: 2 tests".to_owned(),
        evidence: "The diff adds the check.".to_owned(),
        login: String::new(),
        tests: vec![test(1), test(2)],
        serve: None,
    }
}

#[test]
fn a_qa_line_blocks_the_worker_waits_for_the_plan_and_asks_the_server_then_the_author_on_its_ok() {
    let rows = dev_rows();
    let (state, inbox, patch) = at_qa(URL, &rows);

    assert_eq!(
        patch.work,
        vec![serve()],
        "no author before the server is up"
    );
    let item = &state.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_QA_PLAN));
    assert_eq!(worker_of(&state, ITEM).state, WorkerState::Blocked);
    assert!(
        item.history
            .values()
            .any(|line| *line == format!("QA: {URL} @ {SHA}"))
    );
    let down = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Err("exited 1".to_owned()),
        },
    );
    let failed = apply_with(&state, &inbox, &down, &rows).unwrap_or_default();
    assert!(!failed.work.contains(&qa_work(URL)), "{:?}", failed.work);
    let up = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Ok(4100),
        },
    );
    let patch = apply_with(&state, &inbox, &up, &rows).unwrap();
    assert_eq!(patch.work, vec![qa_work(URL)]);
}

/// acme/demo's Setup rows whose only dev server is the Part `packages/ui`'s (issue #7).
fn part_rows() -> Value {
    json!({"parts": [{"path": "packages/ui", "checks": [],
        "devServer": {"command": "node server.mjs", "port": 6006, "workerPorts": 6106}}]})
}

/// Issue #7: a `QA:` line of a repository whose only dev server is a Part's asks that Part's
/// server (its change at the line's commit not read: every Part's), then the author on its
/// `Ok`; a change that touches no Part with a server asks the author at once.
#[test]
fn a_qa_line_asks_the_server_of_the_parts_its_change_touches() {
    let rows = part_rows();
    let (state, _, patch) = at_qa(URL, &rows);

    let parts = |parts: &[&str]| Work::Serve {
        repo: RepoName::new("acme/demo").unwrap(),
        host: Some(crate::domain::HostName::new("local").unwrap()),
        parts: parts.iter().map(|part| (*part).to_owned()).collect(),
    };
    assert_eq!(patch.work, vec![parts(&["packages/ui"])]);
    assert_eq!(
        state.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );

    let (mut state, inbox) = serving_qa();
    state.items.get_mut(&item_id(ITEM)).unwrap().changed_paths =
        Some(crate::domain::item::ChangedPaths {
            sha: SHA.to_owned(),
            paths: vec!["README.md".to_owned()],
        });
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let patch = apply_with(&state, &inbox, &polled(ended_row(), &text, None), &rows).unwrap();
    assert_eq!(patch.work, vec![parts(&[]), qa_work(URL)]);
}

#[test]
fn a_qa_line_with_no_server_to_wait_for_asks_the_author_at_once() {
    for (url, rows) in [(URL, no_dev()), ("n/a", dev_rows())] {
        let (_, _, patch) = at_qa(url, &rows);

        assert_eq!(patch.work, vec![serve(), qa_work(url)], "{url}");
    }
}

#[test]
fn a_plan_asks_the_qa_question_with_round_env_and_tests() {
    let (state, inbox, _) = at_qa(URL, &no_dev());

    let patch = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();

    assert_eq!(patch.asked.len(), 1);
    let next = patch.state.unwrap();
    let Question::Qa {
        item,
        env,
        round,
        tests,
        question,
        ..
    } = &next.questions[&patch.asked[0]]
    else {
        panic!("{:?}", next.questions);
    };
    assert_eq!(item.as_ref(), Some(&item_id(ITEM)));
    assert_eq!(
        *env,
        QaEnv {
            url: URL.to_owned(),
            sha: SHA.to_owned(),
            login: String::new()
        }
    );
    assert_eq!((*round, tests.len()), (1, 2));
    assert_eq!(question, "Test the migration check: 2 tests");
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(it.next.as_deref(), Some(WAITS_FOR_YOUR_QA));
    assert!(
        it.history
            .values()
            .any(|line| line == "QA plan: 2 tests, round 1")
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
    // The same outcome again, or one of another commit, commits nothing.
    assert_eq!(
        apply_at(&next, &inbox, &landed(QaOutcome::Plan(plan()))),
        None
    );
    let mut other = landed(QaOutcome::Plan(plan()));
    if let WorkOutcome::Qa { sha, .. } = &mut other.outcome {
        *sha = "5a6b7c8".to_owned();
    }
    assert_eq!(apply_at(&state, &inbox, &other), None);
}

#[test]
fn none_is_relayed_as_a_delivery() {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    let message: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": "Also check the empty list.",
        "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400500-message-m"), message);
    let sentence = "The change renames a helper.";

    let patch = apply_at(
        &state,
        &inbox,
        &landed(QaOutcome::None(sentence.to_owned())),
    )
    .unwrap();

    let resume = Work::Resume {
        item: item_id(ITEM),
        session_id: "session-acme-demo-15".to_owned(),
        text: format!("qa: none, {sentence}"),
        since: Some(u64::try_from(now().epoch_millis()).unwrap()),
        rule: None,
        docs: vec![id("1793534400500-message-m")],
        orphan: false,
    };
    assert_eq!(
        patch.work,
        vec![Work::Stop {
            item: item_id(ITEM),
            id: "fake-acme-demo-15".to_owned(),
            then: Some(Box::new(resume)),
        }]
    );
    assert_eq!(
        note_of_any(&patch.inbox[&id("1793534400500-message-m")]),
        Some(sent_to(&WorkerName::new("gh-15").unwrap()).as_str())
    );
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
    assert!(
        worker.pending.is_some(),
        "a relay the engine dies in runs once"
    );
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(it.next.as_deref(), Some(""));
    assert!(
        it.history
            .values()
            .any(|line| *line == format!("QA: none, {sentence}"))
    );
}

/// The take of `doc` with acme/demo's Setup on `rows`.
fn take_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
    rows: &Value,
) -> Patch {
    let now = now();
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = take(
        &with_rows(state, rows.clone()),
        &inbox,
        doc_id,
        doc,
        &WorkContext {
            wake: Wake { now: &now },
            clones: &[],
            write_guard: false,
            ports: &crate::domain::dispatch::PortFacts::default(),
            windows: None,
            workspace: None,
            machines: &[],
            failed_clones: &[],
            idle_sessions: &[],
        },
        BoardCommit::Landed,
    );
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

/// [`take_with`] under the write guard.
fn take_guarded_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
    rows: &Value,
) -> Patch {
    let now = now();
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = take(
        &with_rows(state, rows.clone()),
        &inbox,
        doc_id,
        doc,
        &WorkContext {
            wake: Wake { now: &now },
            clones: &[],
            write_guard: true,
            ports: &crate::domain::dispatch::PortFacts::default(),
            windows: None,
            workspace: None,
            machines: &[],
            failed_clones: &[],
            idle_sessions: &[],
        },
        BoardCommit::Landed,
    );
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

/// U18: under the write guard a `retry` of the QA author (after a dev server that did
/// not start, or an author that failed) starts no dev server and asks no author
/// (`Work::Serve` and `Work::Qa` are the Worker side's): the command is taken with
/// [`guard::QA_HELD`] and nothing changes, so a `retry` once the guard lifts asks it.
#[test]
fn under_the_write_guard_a_qa_retry_emits_no_serve() {
    let rows = dev_rows();
    let (state, inbox, _) = at_qa(URL, &rows);
    let server_down = apply_with(
        &state,
        &inbox,
        &dev_server(Err("exited 1".to_owned())),
        &rows,
    )
    .unwrap()
    .state
    .unwrap();
    let (plain, plain_inbox, _) = at_qa(URL, &no_dev());
    let author_failed = apply_at(
        &plain,
        &plain_inbox,
        &landed(QaOutcome::Failed("not JSON".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();

    for (state, inbox, rows) in [
        (&server_down, &inbox, &rows),
        (&author_failed, &plain_inbox, &no_dev()),
    ] {
        let (doc_id, retry) = command("retry", Some(ITEM));

        let patch = take_guarded_with(state, inbox, &doc_id, &retry, rows);

        assert_eq!(patch.work, Vec::<Work>::new(), "{:?}", patch.work);
        assert_eq!(
            note_of_any(&patch.inbox[&doc_id]),
            Some(crate::domain::guard::QA_HELD)
        );
        only_the_retry_line(state, &patch, ITEM);
    }
}

/// U18: a `QA:` line read under the write guard (a seeded store's Worker, Ruling 3B-P7)
/// writes its line and blocks the Worker, but starts no dev server and asks no author:
/// its `next` says the author is held, never "waits for the QA plan".
#[test]
fn under_the_write_guard_a_qa_line_asks_no_author() {
    let (state, inbox) = serving_qa();
    let state = with_rows(&state, dev_rows());
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let ended = polled(ended_row(), &text, None);

    let now = now();
    let patch = apply(
        &state,
        &inbox,
        &ended,
        &WorkContext {
            wake: Wake { now: &now },
            clones: &[],
            write_guard: true,
            ports: &crate::domain::dispatch::PortFacts::default(),
            windows: None,
            workspace: None,
            machines: &[],
            failed_clones: &[],
            idle_sessions: &[],
        },
    )
    .unwrap();

    assert_eq!(patch.work, Vec::<Work>::new(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(crate::domain::guard::QA_HELD));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
    assert!(
        item.history
            .values()
            .any(|line| *line == format!("QA: {URL} @ {SHA}"))
    );
}

/// Ledger minor: the guard lifted, a `retry` of a `QA:` line it held asks what the line
/// asks: the dev server's check, and the author at once only with no dev server.
#[test]
fn a_retry_past_the_guard_asks_the_qa_it_held() {
    let (state, inbox) = serving_qa();
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let held = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &polled(ended_row(), &text, None), ctx)
    })
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        held.items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::guard::QA_HELD)
    );
    let (doc_id, retry) = command("retry", Some(ITEM));

    let served = take_with(&held, &inbox, &doc_id, &retry, &dev_rows());
    assert_eq!(served.work, vec![serve()]);
    let served = served.state.unwrap();
    assert_eq!(
        served.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );

    let asked = take_with(&held, &inbox, &doc_id, &retry, &no_dev());
    assert!(asked.work.contains(&qa_work(URL)), "{:?}", asked.work);
    assert_eq!(
        asked.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );
}

/// Ledger minor: a `BLOCKED:` the guard holds escalates nothing, so its open `qa`
/// Question stays: the Worker that asked it runs on.
#[test]
fn a_guarded_escalation_keeps_the_open_qa_question() {
    let (state, inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan())))
        .unwrap()
        .state
        .unwrap();
    let open = asked.questions.clone();
    let mut next = asked.clone();

    let work = super::super::blocked_end(
        &asked,
        &inbox,
        &item_id(ITEM),
        &mut next,
        (crate::domain::routing::Trigger::Blocked, "tests are red"),
        &now(),
        (true, &asked),
    );

    assert_eq!(work.work, Vec::<Work>::new());
    assert_eq!(next.questions, open);
}

/// A `retry` after the author failed, with a dev server: its check first, the author
/// on its `Ok`, as at the `QA:` line.
#[test]
fn a_retry_with_a_dev_server_checks_it_before_the_author() {
    let rows = dev_rows();
    let (state, inbox, _) = at_qa(URL, &rows);
    let failed = apply_with(
        &state,
        &inbox,
        &landed(QaOutcome::Failed("x".to_owned())),
        &rows,
    )
    .unwrap()
    .state
    .unwrap();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = take_with(&failed, &inbox, &doc_id, &retry, &rows);

    assert_eq!(patch.work, vec![serve()]);
    let next = patch.state.unwrap();
    let up = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Ok(4100),
        },
    );
    let asked = apply_with(&next, &inbox, &up, &rows).unwrap();
    assert_eq!(asked.work, vec![qa_work(URL)]);
}

fn dev_server(outcome: Result<u16, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome,
        },
    )
}

/// Final review I1: a dev server that does not start while a Worker waits for its QA
/// plan says so on the Item (`next` and one history line); its `Ok` asks the author
/// and the Item waits for the plan again, and a `retry` checks the server again
/// (the author's retry, Ruling 2B-U2), never an escalation.
#[test]
fn a_dev_server_down_at_a_qa_wait_says_so_and_retry_checks_it_again() {
    let rows = dev_rows();
    let (state, inbox, _) = at_qa(URL, &rows);
    let down = dev_server(Err("exited 1".to_owned()));

    let failed = apply_with(&state, &inbox, &down, &rows)
        .unwrap()
        .state
        .unwrap();

    let line = "dev server did not start: exited 1; the QA plan waits for it";
    let it = &failed.items[&item_id(ITEM)];
    assert_eq!(it.next.as_deref(), Some(line));
    assert_eq!(it.history.values().filter(|l| *l == line).count(), 1);
    assert_eq!(worker_of(&failed, ITEM).state, WorkerState::Blocked);
    assert!(
        !crate::domain::answers::waits_to_start(line),
        "no message waits on it to start a Worker"
    );
    let again = apply_with(&failed, &inbox, &down, &rows)
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| failed.clone());
    assert_eq!(
        again.items[&item_id(ITEM)],
        failed.items[&item_id(ITEM)],
        "once while it waits"
    );
    let up = apply_with(&failed, &inbox, &dev_server(Ok(4100)), &rows).unwrap();
    assert_eq!(up.work, vec![qa_work(URL)]);
    assert_eq!(
        up.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );

    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = take_with(&failed, &inbox, &doc_id, &retry, &rows);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, vec![serve()]);
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );
    assert_eq!(worker_of(&next, ITEM), worker_of(&failed, ITEM));
}

/// Final review I2: a `retry` while the Item waits for its QA plan or for the user's
/// QA is refused: the author runs or ran, and the Worker and its work stay (Ruling
/// 2B-U2); an escalation would leave the `qa` Question stale.
#[test]
fn a_retry_at_a_qa_wait_is_refused() {
    let (at_line, inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&at_line, &inbox, &landed(QaOutcome::Plan(plan())))
        .unwrap()
        .state
        .unwrap();
    for state in [&at_line, &asked] {
        let (doc_id, retry) = command("retry", Some(ITEM));

        let patch = taken_patch(state, &inbox, &doc_id, &retry);

        assert_eq!(
            note_of_any(&patch.inbox[&doc_id]),
            Some("the Item waits for its QA")
        );
        assert_eq!(patch.work, Vec::<Work>::new());
        only_the_retry_line(state, &patch, ITEM);
    }
}

/// Final review I2: an escalation drops the Item's open `qa` Questions, so the new
/// Worker's `QA:` line is not taken for a later round with a stale prior.
#[test]
fn an_escalation_drops_the_items_open_qa_questions() {
    let (at_line, inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&at_line, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();

    let (patch, _) = through_the_no(
        &asked,
        &inbox,
        &polled(ended_row(), "BLOCKED: the fixture is gone", None),
    );

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { then: Some(then), .. }
            if matches!(**then, Work::Dispatch { .. }))),
        "an escalation: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&qid));
    assert_eq!(crate::domain::qa::round_of(&next, &item_id(ITEM)), 1);
    assert!(
        !lines_of(&next).contains(&QUEUED_QA_ANSWER_DROPPED.to_owned()),
        "no answer waited"
    );
}

/// The history lines of acme-demo-15.
fn lines_of(state: &HudState) -> Vec<String> {
    state.items[&item_id(ITEM)]
        .history
        .values()
        .cloned()
        .collect()
}

/// The re-review's Minor 3: a `BLOCKED:` escalation that drops a `qa` Question whose
/// answer waited, queued, for the Worker says so on the Item: that answer never
/// reaches the new Worker.
#[test]
fn a_blocked_escalation_notes_the_queued_qa_answer_it_drops() {
    let (at_line, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&at_line, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let (answer_id, answer) = answer_to(&asked, &qid, "QA1 PASS\nQA2 FAIL: x");
    inbox.insert(answer_id, answer);

    let (patch, _) = through_the_no(
        &asked,
        &inbox,
        &polled(ended_row(), "BLOCKED: the fixture is gone", None),
    );

    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&qid));
    let lines = lines_of(&next);
    assert_eq!(
        lines
            .iter()
            .filter(|line| *line == QUEUED_QA_ANSWER_DROPPED)
            .count(),
        1,
        "{lines:?}"
    );
}

/// The re-review's Minor 3: a `retry`'s escalation notes the queued `qa` answer it
/// drops as a `BLOCKED:` one does.
#[test]
fn a_retry_escalation_notes_the_queued_qa_answer_it_drops() {
    let (at_line, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&at_line, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let mut asked = asked.state.unwrap();
    let (answer_id, answer) = answer_to(&asked, &qid, "QA1 PASS\nQA2 FAIL: x");
    inbox.insert(answer_id, answer);
    // The Worker works again (the user answered in the terminal): a retry escalates.
    let item = asked.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker.as_mut().unwrap().state = WorkerState::Working;
    item.next = Some(String::new());
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&asked, &inbox, &doc_id, &retry);

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { then: Some(_), .. })),
        "an escalation: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&qid));
    assert!(lines_of(&next).contains(&QUEUED_QA_ANSWER_DROPPED.to_owned()));
}

/// A `retry` of an Item whose failed author's Worker no longer waits (it works again,
/// the user answered in the terminal) is no author's retry: it escalates as any.
#[test]
fn a_retry_of_a_worker_that_no_longer_waits_runs_no_author() {
    let (state, inbox, _) = at_qa(URL, &no_dev());
    let mut failed = apply_at(&state, &inbox, &landed(QaOutcome::Failed("x".to_owned())))
        .unwrap()
        .state
        .unwrap();
    failed
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&failed, &inbox, &doc_id, &retry);

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Qa { .. })),
        "{:?}",
        patch.work
    );
}

/// An outcome of an earlier round (a call the engine asked before the user's answer
/// made a new round) commits nothing.
#[test]
fn a_plan_of_another_round_commits_nothing() {
    let (state, inbox, _) = at_qa(URL, &no_dev());
    let mut earlier = landed(QaOutcome::Plan(plan()));
    if let WorkOutcome::Qa { round, .. } = &mut earlier.outcome {
        *round = 2;
    }

    assert_eq!(apply_at(&state, &inbox, &earlier), None);
}

/// `none` for a Worker with no session to resume fails with why, never silently.
#[test]
fn none_without_a_session_fails_with_the_reason() {
    let (mut state, inbox, _) = at_qa(URL, &no_dev());
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .session_id = None;

    let patch = apply_at(&state, &inbox, &landed(QaOutcome::None("why".to_owned()))).unwrap();

    let next = patch.state.unwrap();
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(
        it.next.as_deref(),
        Some(format!("{QA_AUTHOR_FAILED}{}", super::super::QA_NO_SESSION).as_str())
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

// Plan 2B Task 8: the `qa` answer's relay.

const QA_ANSWER: &str = "1793534400600-answer-q";

/// acme-demo-15's Worker waits at its `QA:` line on its plan's `qa` Question, answered
/// `answer` (untaken: queued), with `more` in the inbox; then the Worker's ended tail
/// read again (the answer's `Work::Tail`): that read's patch.
fn answered(answer: &str, more: &[(InboxId, InboxDoc)]) -> (HudState, Patch) {
    answered_on(ended_row(), answer, more)
}

/// [`answered`], the Worker's row `row`.
fn answered_on(row: AgentRow, answer: &str, more: &[(InboxId, InboxDoc)]) -> (HudState, Patch) {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(),
        "questionAskedAt": state.questions[&qid].asked_at().as_str(),
        "answer": answer, "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id(QA_ANSWER), doc);
    inbox.extend(more.iter().cloned());
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let patch = apply_at(&state, &inbox, &polled(row, &text, None)).unwrap();
    (state, patch)
}

/// The 2B try: the Worker's row stays `working`/`idle` at its `QA:` line. The answer's
/// re-read of the same ended tail relays it all the same.
#[test]
fn a_qa_answer_is_relayed_on_a_working_idle_row() {
    let (_, settled) = answered_on(
        row_of("working", Some("idle"), None),
        "QA1 PASS\nQA2 PASS",
        &[],
    );
    let (_, done) = answered("QA1 PASS\nQA2 PASS", &[]);

    assert_eq!(
        settled.work,
        relayed("qa: pass\nQA1 PASS\nQA2 PASS", Vec::new())
    );
    assert_eq!(settled, done);
}

/// A QA tunnel that failed (spec §4.8; the rule's cases are `domain::qa`'s): one line on the Item,
/// and the answer still reaches the Worker. The Worker's host is the one its row named.
#[test]
fn a_failed_tunnel_writes_its_line_and_the_question_still_takes_its_answer() {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let host = worker_of(&state, ITEM).host.clone().unwrap();
    let failed = |reason: &str| {
        result(
            START,
            WorkOutcome::TunnelFailed {
                key: TunnelKey {
                    host: host.clone(),
                    alias: "acme-box".to_owned(),
                    port: 4110,
                },
                reason: reason.to_owned(),
            },
        )
    };

    let patch = apply_at(&state, &inbox, &failed("Address already in use")).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(patch.work, Vec::new());
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(
        it.lines_since(None).next_back(),
        Some("QA tunnel for port 4110 failed: Address already in use")
    );
    assert_eq!(it.next.as_deref(), Some(WAITS_FOR_YOUR_QA));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
    assert_eq!(next.questions[&qid], state.questions[&qid]);
    assert_eq!(
        apply_at(&next, &inbox, &failed("the link is lost")),
        None,
        "once per round"
    );

    // The answer relays as with no tunnel at all.
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(),
        "questionAskedAt": next.questions[&qid].asked_at().as_str(),
        "answer": "QA1 PASS\nQA2 PASS", "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id(QA_ANSWER), doc);
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let relay = apply_at(&next, &inbox, &polled(ended_row(), &text, None)).unwrap();
    assert_eq!(
        relay.work,
        relayed("qa: pass\nQA1 PASS\nQA2 PASS", Vec::new())
    );
}

/// The stop of the held row, then the resume whose stdin leads with `text`.
fn relayed(text: &str, docs: Vec<InboxId>) -> Vec<Work> {
    vec![Work::Stop {
        item: item_id(ITEM),
        id: "fake-acme-demo-15".to_owned(),
        then: Some(Box::new(Work::Resume {
            item: item_id(ITEM),
            session_id: "session-acme-demo-15".to_owned(),
            text: text.to_owned(),
            since: Some(u64::try_from(now().epoch_millis()).unwrap()),
            rule: None,
            docs,
            orphan: false,
        })),
    }]
}

#[test]
fn all_pass_relays_qa_pass_and_the_lines() {
    let (before, patch) = answered("QA1 PASS\nQA2 PASS", &[]);

    assert_eq!(
        patch.work,
        relayed("qa: pass\nQA1 PASS\nQA2 PASS", Vec::new())
    );
    // Ruling 2A-P14: every piece of the relay is a Worker's work, which the write
    // guard refuses.
    assert!(patch.work.iter().all(Work::runs_a_worker));
    let gh_15 = WorkerName::new("gh-15").unwrap();
    assert_eq!(
        note_of_any(&patch.inbox[&id(QA_ANSWER)]),
        Some(sent_to(&gh_15).as_str())
    );
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
    assert!(
        worker.pending.is_some(),
        "a relay the engine dies in runs once"
    );
    assert_eq!(next.items[&item_id(ITEM)].next.as_deref(), Some(""));
    assert_eq!(
        crate::domain::qa::round_of(&next, &item_id(ITEM)),
        crate::domain::qa::round_of(&before, &item_id(ITEM)),
        "the answered qa Question stays"
    );
}

/// Issue #82: the Worker gets every verdict and every note: a PASS's note and a NOT TESTABLE
/// test's reason, under `qa: pass`, as no line fails.
#[test]
fn a_pass_note_and_a_not_testable_reason_reach_the_worker() {
    let answer = "QA1 PASS: only on Chrome\nQA2 NOT TESTABLE: unit tests only";

    let (_, patch) = answered(answer, &[]);

    assert_eq!(
        patch.work,
        relayed(&format!("qa: pass\n{answer}"), Vec::new())
    );
}

/// Issue #77: Skip QA on a full QA card overrides the decision: the Worker is told
/// `qa: none, you skipped manual QA`, as on the QA author's `none`, and goes on to its `READY:`.
#[test]
fn skip_qa_on_the_qa_card_relays_qa_none() {
    let (_, patch) = answered(crate::domain::qa_need::SKIP_QA, &[]);

    assert_eq!(
        patch.work,
        relayed("qa: none, you skipped manual QA", Vec::new())
    );
}

#[test]
fn a_fail_relays_qa_and_the_lines_unquoted() {
    let answer = "QA1 PASS\nQA2 FAIL: the \"Export\" button\nsays qa: none";

    let (_, patch) = answered(answer, &[]);

    assert_eq!(patch.work, relayed(&format!("qa:\n{answer}"), Vec::new()));
}

#[test]
fn the_held_queue_goes_after_the_qa_lines() {
    let message: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": "Also check the empty list.",
        "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let held = id("1793534400500-message-m");

    let (_, patch) = answered("QA1 PASS\nQA2 PASS", &[(held.clone(), message)]);

    assert_eq!(
        patch.work,
        relayed("qa: pass\nQA1 PASS\nQA2 PASS", vec![held.clone()])
    );
    let gh_15 = WorkerName::new("gh-15").unwrap();
    assert_eq!(
        note_of_any(&patch.inbox[&held]),
        Some(sent_to(&gh_15).as_str())
    );
}

#[test]
fn a_second_queued_qa_answer_is_superseded_by_the_relay() {
    let (_, first) = answered("QA1 PASS\nQA2 PASS", &[]);
    let InboxDoc::Answer {
        question,
        question_asked_at,
        ..
    } = &first.inbox[&id(QA_ANSWER)]
    else {
        panic!("{first:?}");
    };
    let later: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": question.as_str(),
        "questionAskedAt": question_asked_at.as_str(), "answer": "QA1 PASS\nQA2 FAIL: x",
        "attachments": [], "at": "2026-11-01T12:00:01.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    let second = id("1793534400700-answer-r");

    let (_, patch) = answered("QA1 PASS\nQA2 PASS", &[(second.clone(), later)]);

    assert_eq!(
        patch.work,
        relayed("qa: pass\nQA1 PASS\nQA2 PASS", Vec::new())
    );
    assert_eq!(note_of_any(&patch.inbox[&second]), Some("superseded"));
}

#[test]
fn an_answer_taken_while_the_run_was_stopped_does_not_hold_the_relay() {
    let (_, first) = answered("QA1 PASS\nQA2 PASS", &[]);
    let InboxDoc::Answer {
        question,
        question_asked_at,
        ..
    } = &first.inbox[&id(QA_ANSWER)]
    else {
        panic!("{first:?}");
    };
    let stopped: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": question.as_str(),
        "questionAskedAt": question_asked_at.as_str(), "answer": "QA1 PASS",
        "attachments": [], "at": "2026-11-01T11:00:00.000Z",
        "doneAt": "2026-11-01T11:00:00.000Z",
        "note": crate::domain::answers::NO_BATCH_IS_OPEN
    }))
    .unwrap();

    let (_, patch) = answered(
        "QA1 PASS\nQA2 PASS",
        &[(id("1793534300000-answer-s"), stopped)],
    );

    assert_eq!(
        patch.work,
        relayed("qa: pass\nQA1 PASS\nQA2 PASS", Vec::new())
    );
}

#[test]
fn a_skip_takes_a_queued_qa_answer_item_skipped() {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(),
        "questionAskedAt": state.questions[&qid].asked_at().as_str(),
        "answer": "QA1 PASS", "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id(QA_ANSWER), doc);

    let ended = crate::domain::commands::queue_ended(&state, &inbox, &item_id(ITEM), &now());

    assert_eq!(
        note_of_any(&ended[&id(QA_ANSWER)]),
        Some(crate::domain::commands::ITEM_SKIPPED)
    );
}

/// Ledger minor (Task 8): an Item that left (`end_gone`) takes its queued `qa`
/// answer `item skipped`, as a skip does.
#[test]
fn an_item_that_leaves_takes_a_queued_qa_answer_item_skipped() {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(),
        "questionAskedAt": state.questions[&qid].asked_at().as_str(),
        "answer": "QA1 PASS", "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id(QA_ANSWER), doc);
    let mut read = change(vec![row("acme/demo", 16)]);
    read.gone = BTreeMap::from([(item_id(ITEM), GoneAs::Closed)]);

    let patch = changed(&state, &inbox, read);

    assert_eq!(
        note_of_any(&patch.inbox[&id(QA_ANSWER)]),
        Some(crate::domain::commands::ITEM_SKIPPED)
    );
}

#[test]
fn a_qa_answer_waits_for_the_qa_line_of_its_own_plan() {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    let qid = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(),
        "questionAskedAt": state.questions[&qid].asked_at().as_str(),
        "answer": "QA1 PASS", "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id(QA_ANSWER), doc);
    let other = format!("Ready again.\nQA: {URL} @ 5a6b7c8");

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &other, None)).unwrap();

    assert!(
        !patch.inbox.contains_key(&id(QA_ANSWER)),
        "{:?}",
        patch.inbox
    );
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. })),
        "{:?}",
        patch.work
    );
}

/// An engine that died while the author ran: the reconcile of the new Run asks it
/// again, at once with no dev server, else after the server's check (its `Ok`).
#[test]
fn a_reconcile_asks_the_author_again_of_a_worker_that_waits_for_its_plan() {
    let reconcile = result(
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
    );
    let (state, inbox, _) = at_qa(URL, &no_dev());

    let patch = apply_at(&state, &inbox, &reconcile).unwrap();

    assert!(patch.work.contains(&qa_work(URL)), "{:?}", patch.work);
    let served = dev_rows();
    let (state, inbox, _) = at_qa(URL, &served);
    let patch = apply_with(&state, &inbox, &reconcile, &served).unwrap();
    assert!(!patch.work.contains(&qa_work(URL)), "{:?}", patch.work);
}

#[test]
fn a_second_failure_blocks_with_the_line_and_retry_runs_the_author_again() {
    let (state, inbox, _) = at_qa(URL, &no_dev());
    let reason = "more than 8 tests";

    let patch = apply_at(
        &state,
        &inbox,
        &landed(QaOutcome::Failed(reason.to_owned())),
    )
    .unwrap();

    let failed = patch.state.unwrap();
    let line = format!("{QA_AUTHOR_FAILED}{reason}");
    let it = &failed.items[&item_id(ITEM)];
    assert_eq!(it.next.as_deref(), Some(line.as_str()));
    assert_eq!(it.history.values().filter(|l| **l == line).count(), 1);
    assert_eq!(worker_of(&failed, ITEM).state, WorkerState::Blocked);
    assert_eq!(patch.work, Vec::<Work>::new());

    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&failed, &inbox, &doc_id, &retry);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, vec![serve(), qa_work(URL)]);
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );
    assert_eq!(
        worker_of(&next, ITEM),
        worker_of(&failed, ITEM),
        "the Worker stays"
    );
}

/// Issue #78: a QA author's call that failed while the reading shows the usage limit is no
/// failure the user must retry: it waits for the reset and runs again.
#[test]
fn a_qa_author_that_fails_on_the_usage_limit_waits_for_the_reset() {
    let (state, inbox, _) = at_qa(URL, &no_dev());
    let state = with_reading(state, Some(100), None, NOW);

    let patch = apply_at(
        &state,
        &inbox,
        &landed(QaOutcome::Failed("claude reported an error".to_owned())),
    )
    .unwrap();

    assert_eq!(patch.work, vec![Work::WakeAt { at: at(RESETS) }]);
    let waiting = patch.state.unwrap();
    assert_eq!(waiting.workspace.usage_held.held, vec![qa_work(URL)]);
    assert!(
        !lines_of(&waiting)
            .iter()
            .any(|line| line.starts_with(QA_AUTHOR_FAILED)),
        "{:?}",
        lines_of(&waiting)
    );

    let freed = crate::domain::rules::held_out(&waiting, &inbox, &at(RESETS), Patch::default());
    assert_eq!(freed.work, vec![qa_work(URL)]);
    assert_eq!(
        freed.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_QA_PLAN)
    );
}

// Issue #86: "Message the agent" to a Worker that waits at its open QA card.

const QA_MESSAGE: &str = "1793534400500-message-m";

/// The `QA:` end [`at_qa`] read: the Worker's last text while it waits at its QA card.
fn qa_text() -> String {
    format!("Ready for a hand test.\nQA: {URL} @ {SHA}")
}

/// acme-demo-15's Worker at its open QA card (round 1), and that card's id.
fn at_the_card() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox, _) = at_qa(URL, &no_dev());
    let asked = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();
    (asked.state.unwrap(), inbox, asked.asked[0].clone())
}

fn qa_message(text: &str) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": text, "attachments": [],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

/// The Resume a patch's work makes, after its Stop or alone.
fn resume_in(patch: &Patch) -> Option<&Work> {
    patch.work.iter().find_map(|work| match work {
        Work::Stop { then, .. } => then.as_deref(),
        Work::Resume { .. } => Some(work),
        _ => None,
    })
}

/// [`at_the_card`] with a message delivered to the Worker and its resume landed.
fn answering_at_the_card() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, mut inbox, qid) = at_the_card();
    inbox.insert(
        id(QA_MESSAGE),
        qa_message("The QA server answers 500: restart it."),
    );
    let delivered = apply_at(&state, &inbox, &polled(ended_row(), &qa_text(), None)).unwrap();
    inbox.extend(delivered.inbox);
    let resumed = apply_at(
        &delivered.state.unwrap(),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    (resumed, inbox, qid)
}

#[test]
fn a_message_at_the_open_qa_card_reads_the_workers_tail() {
    let (state, inbox, _) = at_the_card();
    let message = qa_message("The QA server answers 500: restart it.");

    let patch = taken_patch(&state, &inbox, &id(QA_MESSAGE), &message);

    assert_eq!(
        patch.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
}

#[test]
fn a_message_at_the_open_qa_card_is_sent_and_the_card_stays_open() {
    let (state, mut inbox, qid) = at_the_card();
    inbox.insert(
        id(QA_MESSAGE),
        qa_message("The QA server answers 500: restart it."),
    );

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &qa_text(), None)).unwrap();

    let Some(Work::Resume { text, docs, .. }) = resume_in(&patch) else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(text, &crate::domain::relay::qa_wait_text(URL, SHA));
    assert_eq!(docs, &vec![id(QA_MESSAGE)]);
    assert_eq!(
        note_of_any(&patch.inbox[&id(QA_MESSAGE)]),
        Some(sent_to(&WorkerName::new("gh-15").unwrap()).as_str())
    );
    let next = patch.state.unwrap();
    assert!(next.questions.contains_key(&qid), "the QA card stays open");
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.answers_at_qa);
}

#[test]
fn the_workers_reply_at_the_qa_card_is_a_line_and_it_waits_at_the_card_again() {
    for reply in [
        "Restarted the dev server. It answers 200 now.".to_owned(),
        format!("Restarted the dev server. It answers 200 now.\nQA: {URL} @ {SHA}"),
    ] {
        let (state, inbox, qid) = answering_at_the_card();

        let patch = apply_at(&state, &inbox, &polled(ended_row(), &reply, None)).unwrap();

        assert_eq!(
            patch.work,
            Vec::<Work>::new(),
            "no checks, no QA author: {reply}"
        );
        let next = patch.state.unwrap();
        assert!(next.questions.contains_key(&qid), "the QA card stays open");
        let it = &next.items[&item_id(ITEM)];
        assert_eq!(it.next.as_deref(), Some(WAITS_FOR_YOUR_QA));
        assert_eq!(
            it.history.values().last().map(String::as_str),
            Some("gh-15: Restarted the dev server.")
        );
        let worker = worker_of(&next, ITEM);
        assert_eq!(worker.state, WorkerState::Blocked);
        assert!(!worker.answers_at_qa && !worker.delivered);
    }
}

#[test]
fn the_qa_verdict_after_a_reply_at_the_card_is_relayed() {
    let (answering, mut inbox, qid) = answering_at_the_card();
    let reply = "Restarted the dev server. It answers 200 now.";
    let replied = apply_at(&answering, &inbox, &polled(ended_row(), reply, None))
        .unwrap()
        .state
        .unwrap();
    let (answer_id, answer) = answer_to(&replied, &qid, "QA1 PASS\nQA2 PASS");
    let taken = taken_patch(&replied, &inbox, &answer_id, &answer);
    assert_eq!(
        taken.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
    inbox.insert(answer_id.clone(), answer);

    let patch = apply_at(&replied, &inbox, &polled(ended_row(), reply, None)).unwrap();

    let Some(Work::Resume { text, .. }) = resume_in(&patch) else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(text, "qa: pass\nQA1 PASS\nQA2 PASS");
    assert_eq!(
        note_of_any(&patch.inbox[&answer_id]),
        Some(sent_to(&WorkerName::new("gh-15").unwrap()).as_str())
    );
}

#[test]
fn a_message_while_the_qa_plan_is_written_goes_once_the_card_asks() {
    let (state, mut inbox, _) = at_qa(URL, &no_dev());
    inbox.insert(id(QA_MESSAGE), qa_message("The QA server answers 500."));

    let patch = apply_at(&state, &inbox, &landed(QaOutcome::Plan(plan()))).unwrap();

    assert_eq!(
        patch.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
}
