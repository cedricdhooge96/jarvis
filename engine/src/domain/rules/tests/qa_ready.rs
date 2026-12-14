//! Issue #84: the QA readiness check on the QA card, and its Restart the QA server.

use super::*;
use crate::domain::qa::{QaOutcome, QaPlan};
use crate::domain::qa_ready::{
    ENGINE_RESTARTS, NOT_READY_LINE, QaReady, QaReadyRead, RESTART_SENT, RESTARTING, WORKER_BUSY,
    WOULD_RESTART,
};
use crate::domain::question::QaTest;
use crate::domain::relay::{WAITS_FOR_YOUR_QA, qa_wait_text};

const ITEM: &str = "acme-demo-15";
const URL: &str = "http://127.0.0.1:4110/migrations";
const SHA: &str = "4f2c1ab";
const CHECK_DOC: &str = "1793534400600-command-c";
const RESTART_DOC: &str = "1793534400700-command-r";

/// acme/demo's Setup with a readiness check: `GET /api/me` answers 200 with the saved session.
fn checked_rows() -> Value {
    json!({"qaReady": {"path": "/api/me", "status": 200,
        "session": {"file": ".auth/admin.json", "renew": "npm run auth:save"}}})
}

fn plan() -> QaPlan {
    QaPlan {
        question: "Test the migration check: 1 test".to_owned(),
        evidence: "The diff adds the check.".to_owned(),
        login: String::new(),
        tests: vec![QaTest {
            id: "QA1".to_owned(),
            criterion: "A1".to_owned(),
            role: "developer".to_owned(),
            title: "the check shows".to_owned(),
            steps: vec!["Open /migrations".to_owned()],
            expected: "it shows".to_owned(),
            result: None,
            automated: None,
            by: None,
            kept: None,
            why: None,
        }],
        serve: None,
    }
}

/// acme-demo-15's Worker at its `QA:` line with the Setup `rows` and the QA author's plan landed:
/// that patch, the inbox and the card's id.
fn asked(rows: &Value) -> (Patch, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = serving_qa();
    let state = with_rows(&state, rows.clone());
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let at_line = apply_at(&state, &inbox, &polled(ended_row(), &text, None)).unwrap();
    let landed = result(
        START,
        WorkOutcome::Qa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            url: URL.to_owned(),
            sha: SHA.to_owned(),
            round: 1,
            outcome: QaOutcome::Plan(plan()),
        },
    );
    let patch = apply_at(&at_line.state.unwrap(), &inbox, &landed).unwrap();
    let qid = patch.asked[0].clone();
    (patch, inbox, qid)
}

fn ready_of(state: &HudState, qid: &QuestionId) -> Option<QaReady> {
    match &state.questions[qid] {
        Question::Qa { ready, .. } => ready.clone(),
        _ => unreachable!(),
    }
}

fn check_work(qid: &QuestionId) -> Work {
    Work::CheckQaReady {
        item: item_id(ITEM),
        question: qid.clone(),
        at: now(),
    }
}

/// The card's check, landed with `read`.
fn checked(read: QaReadyRead) -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (patch, inbox, qid) = asked(&checked_rows());
    let state = patch.state.unwrap();
    let landed = result(
        START,
        WorkOutcome::QaReadyChecked {
            item: item_id(ITEM),
            question: qid.clone(),
            at: now(),
            read,
        },
    );
    let next = apply_at(&state, &inbox, &landed).unwrap().state.unwrap();
    (next, inbox, qid)
}

fn command(kind: &str) -> InboxDoc {
    serde_json::from_value(json!({"kind": "command", "type": kind, "item": ITEM,
        "at": NOW, "doneAt": null, "note": null}))
    .unwrap()
}

#[test]
fn a_card_with_a_readiness_check_is_checked_before_it_says_ready() {
    let (patch, _, qid) = asked(&checked_rows());

    assert_eq!(patch.work, vec![check_work(&qid)]);
    assert_eq!(
        ready_of(&patch.state.unwrap(), &qid),
        Some(QaReady::Checking { at: now() })
    );
}

#[test]
fn a_card_without_a_readiness_check_is_as_before() {
    let (patch, _, qid) = asked(&json!({}));

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::CheckQaReady { .. })),
        "{:?}",
        patch.work
    );
    assert_eq!(ready_of(&patch.state.unwrap(), &qid), None);
}

/// Acceptance: a server that answers 500 behind the sign-in does not show as ready.
#[test]
fn a_500_behind_the_sign_in_shows_not_ready_on_the_card() {
    let (next, _, qid) = checked(QaReadyRead::Answered {
        status: 500,
        with_session: true,
    });

    assert_eq!(
        ready_of(&next, &qid),
        Some(QaReady::NotReady {
            at: now(),
            reason: "500 on /api/me".to_owned()
        })
    );
    assert!(
        next.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| *line == format!("{NOT_READY_LINE}500 on /api/me"))
    );
}

/// Acceptance: an expired session shows as "session expired", not as a failed test.
#[test]
fn a_401_with_the_session_shows_session_expired_and_no_test_fails() {
    let (next, _, qid) = checked(QaReadyRead::Answered {
        status: 401,
        with_session: true,
    });

    assert_eq!(
        ready_of(&next, &qid),
        Some(QaReady::SessionExpired {
            at: now(),
            file: ".auth/admin.json".to_owned(),
            renew: "npm run auth:save".to_owned()
        })
    );
    let Question::Qa { tests, .. } = &next.questions[&qid] else {
        unreachable!()
    };
    assert!(tests.iter().all(|test| test.result.is_none()));
}

#[test]
fn a_late_read_of_an_earlier_check_changes_nothing() {
    let (patch, inbox, qid) = asked(&checked_rows());
    let state = patch.state.unwrap();
    let late = result(
        START,
        WorkOutcome::QaReadyChecked {
            item: item_id(ITEM),
            question: qid,
            at: at("2026-11-01T11:00:00Z"),
            read: QaReadyRead::Answered {
                status: 500,
                with_session: true,
            },
        },
    );

    assert_eq!(apply_at(&state, &inbox, &late), None);
}

#[test]
fn opening_the_card_checks_again_and_not_twice_at_once() {
    let (state, inbox, qid) = checked(QaReadyRead::Answered {
        status: 200,
        with_session: true,
    });

    let patch = taken_patch(&state, &inbox, &id(CHECK_DOC), &command("checkQaServer"));

    assert_eq!(patch.work, vec![check_work(&qid)]);
    let next = patch.state.unwrap();
    assert_eq!(ready_of(&next, &qid), Some(QaReady::Checking { at: now() }));
    let again = taken_patch(&next, &inbox, &id(CHECK_DOC), &command("checkQaServer"));
    assert_eq!(again.work, Vec::<Work>::new());
    assert_eq!(
        note_of_any(&again.inbox[&id(CHECK_DOC)]),
        Some(crate::domain::qa_ready::CHECKS_ALREADY)
    );
}

/// `state` with its QA served by the engine (bounded resources, Task 11): the `qa-serve:` line
/// is the engine's start at the same commit.
fn engine_served(state: &HudState) -> HudState {
    let mut state = state.clone();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let key = item
        .history
        .iter()
        .find(|(_, line)| line.starts_with("qa-serve sent at "))
        .map(|(key, _)| *key)
        .unwrap();
    item.history
        .insert(key, crate::domain::checks::qa_server_line(SHA));
    state
}

fn served_again(outcome: Result<String, String>) -> WorkResult {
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

/// Ruling R16: a QA server the engine runs is restarted by the engine itself, with no session
/// turn; once it listens again the card is checked again, with no second `QA:` line.
#[test]
fn an_engine_served_qa_restarts_its_own_qa_server() {
    let (state, inbox, qid) = checked(QaReadyRead::Answered {
        status: 500,
        with_session: true,
    });
    let state = engine_served(&state);

    let patch = taken_patch(
        &state,
        &inbox,
        &id(RESTART_DOC),
        &command("restartQaServer"),
    );

    assert!(
        matches!(patch.work.as_slice(), [Work::ServeQa { item, port: 4110, sha, .. }]
            if *item == item_id(ITEM) && sha == SHA),
        "{:?}",
        patch.work
    );
    let restarting = patch.state.unwrap();
    assert_eq!(worker_of(&restarting, ITEM).state, WorkerState::Blocked);
    assert_eq!(
        restarting.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_YOUR_QA)
    );
    assert!(matches!(
        ready_of(&restarting, &qid),
        Some(QaReady::Restarting { .. })
    ));
    assert_eq!(lines_of(&restarting, ITEM, ENGINE_RESTARTS), 1);

    let up = apply_at(&restarting, &inbox, &served_again(Ok(URL.to_owned()))).unwrap();
    assert_eq!(up.work, vec![check_work(&qid)]);
    let up = up.state.unwrap();
    assert_eq!(lines_of(&up, ITEM, &format!("QA: {URL} @ {SHA}")), 1);

    let down = apply_at(
        &restarting,
        &inbox,
        &served_again(Err("exited 1".to_owned())),
    )
    .unwrap();
    assert_eq!(down.work, vec![check_work(&qid)]);
    assert_eq!(
        lines_of(
            &down.state.unwrap(),
            ITEM,
            "the QA server did not start again: exited 1"
        ),
        1
    );
}

/// Ruling R16: an expired saved session goes to the session, which renews it; the engine's QA
/// server stays up.
#[test]
fn an_expired_session_restart_leaves_the_engines_qa_server_up() {
    let (state, inbox, _) = checked(QaReadyRead::Answered {
        status: 401,
        with_session: true,
    });
    let state = engine_served(&state);

    let patch = taken_patch(
        &state,
        &inbox,
        &id(RESTART_DOC),
        &command("restartQaServer"),
    );

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::StopQa { .. } | Work::ServeQa { .. })),
        "{:?}",
        patch.work
    );
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Resume { .. })
                || matches!(work, Work::Stop { then: Some(_), .. })),
        "{:?}",
        patch.work
    );
}

/// Acceptance: the restart button works while the Worker waits.
#[test]
fn restart_resumes_the_waiting_worker_and_its_reply_checks_again() {
    let (state, inbox, qid) = checked(QaReadyRead::Answered {
        status: 500,
        with_session: true,
    });
    assert_eq!(worker_of(&state, ITEM).state, WorkerState::Blocked);

    let patch = taken_patch(
        &state,
        &inbox,
        &id(RESTART_DOC),
        &command("restartQaServer"),
    );

    let resume = patch.work.iter().find_map(|work| match work {
        Work::Stop { then, .. } => then.as_deref(),
        Work::Resume { .. } => Some(work),
        _ => None,
    });
    let Some(Work::Resume { text, .. }) = resume else {
        panic!("{:?}", patch.work);
    };
    assert!(text.starts_with(&qa_wait_text(URL, SHA)), "{text}");
    assert!(text.contains("failed: 500 on /api/me"), "{text}");
    let next = patch.state.unwrap();
    assert!(next.questions.contains_key(&qid), "the QA card stays open");
    assert_eq!(
        ready_of(&next, &qid),
        Some(QaReady::Restarting { at: now() })
    );
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(RESTARTING));
    assert!(item.history.values().any(|line| line == RESTART_SENT));
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.answers_at_qa);

    // The resume lands, then the Worker's short reply ends its turn: the check runs again.
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let resumed = apply_at(
        &next,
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
    let reply = apply_at(
        &resumed,
        &inbox,
        &polled(ended_row(), "Restarted the dev server.", None),
    )
    .unwrap();

    assert_eq!(reply.work, vec![check_work(&qid)]);
    let after = reply.state.unwrap();
    assert_eq!(
        ready_of(&after, &qid),
        Some(QaReady::Checking { at: now() })
    );
    assert_eq!(
        after.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_YOUR_QA)
    );
    assert_eq!(worker_of(&after, ITEM).state, WorkerState::Blocked);
}

#[test]
fn restart_is_refused_while_the_worker_does_not_wait_and_held_by_the_guard() {
    let (state, inbox, _) = checked(QaReadyRead::Answered {
        status: 500,
        with_session: true,
    });
    let restart = command("restartQaServer");
    let restarted = taken_patch(&state, &inbox, &id(RESTART_DOC), &restart);
    let busy = restarted.state.unwrap();

    let again = taken_patch(&busy, &inbox, &id(RESTART_DOC), &restart);

    assert_eq!(again.work, Vec::<Work>::new());
    assert_eq!(
        note_of_any(&again.inbox[&id(RESTART_DOC)]),
        Some(WORKER_BUSY)
    );

    let mut with_doc = inbox.clone();
    with_doc.insert(id(RESTART_DOC), restart.clone());
    let guarded = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        take(
            &state,
            &with_doc,
            &id(RESTART_DOC),
            &restart,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(guarded)) = guarded else {
        panic!("{guarded:?}");
    };
    assert_eq!(guarded.work, Vec::<Work>::new());
    let held = guarded.state.unwrap();
    assert!(
        held.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| line == WOULD_RESTART)
    );
    assert_eq!(worker_of(&held, ITEM).state, WorkerState::Blocked);
}

/// Issue #83: a restart names the Setup's server environment values, filled with the card's
/// port.
#[test]
fn restart_names_the_server_environment_values_with_the_cards_port() {
    let mut rows = checked_rows();
    rows["serverEnv"] = json!([{"name": "BASE_URL", "value": "http://localhost:{port}"}]);
    let (patch, inbox, qid) = asked(&rows);
    let landed = result(
        START,
        WorkOutcome::QaReadyChecked {
            item: item_id(ITEM),
            question: qid,
            at: now(),
            read: QaReadyRead::Answered {
                status: 500,
                with_session: true,
            },
        },
    );
    let state = apply_at(&patch.state.unwrap(), &inbox, &landed)
        .unwrap()
        .state
        .unwrap();

    let restarted = taken_patch(
        &state,
        &inbox,
        &id(RESTART_DOC),
        &command("restartQaServer"),
    );

    let text = restarted
        .work
        .iter()
        .find_map(|work| match work {
            Work::Stop { then, .. } => match then.as_deref() {
                Some(Work::Resume { text, .. }) => Some(text.clone()),
                _ => None,
            },
            Work::Resume { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{:?}", restarted.work));
    assert!(
        text.ends_with("`BASE_URL=http://localhost:4110`."),
        "{text}"
    );
}
