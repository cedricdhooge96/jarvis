//! Issue #85: the QA author's mode for a plan (dev or production preview, its instances and why),
//! the serve of a production preview at the card, and the card's message when the Setup has none.

use super::*;
use crate::domain::qa::{QaOutcome, QaPlan};
use crate::domain::qa_preview::{NO_PREVIEW_LINE, PreviewState, QaServe, QaServeMode};
use crate::domain::qa_ready::QaReady;
use crate::domain::question::QaTest;
use crate::domain::relay::WAITS_FOR_YOUR_QA;

const ITEM: &str = "acme-demo-15";
const URL: &str = "http://127.0.0.1:4110/sign-in";
const SHA: &str = "4f2c1ab";

/// acme/demo's Setup with a production preview.
fn preview_rows() -> Value {
    json!({"previewServer": {"build": "npm run build", "start": "npm run start"}})
}

fn serve(mode: QaServeMode, instances: u8) -> QaServe {
    QaServe {
        mode,
        instances,
        why: "The rate limit runs only in a production build.".to_owned(),
        state: None,
    }
}

fn plan(serve: Option<QaServe>) -> QaPlan {
    QaPlan {
        question: "Test the sign-in rate limit: 1 test".to_owned(),
        evidence: "The diff adds the limit.".to_owned(),
        login: String::new(),
        tests: vec![QaTest {
            id: "QA1".to_owned(),
            criterion: "A1".to_owned(),
            role: "visitor".to_owned(),
            title: "the sixth sign-in is refused".to_owned(),
            steps: vec!["Open /sign-in".to_owned()],
            expected: "an error and a retry".to_owned(),
            result: None,
            automated: None,
            by: None,
            kept: None,
            why: None,
        }],
        serve,
    }
}

/// acme-demo-15's Worker at its `QA:` line with the Setup `rows`, and the QA author's plan
/// landed (`guarded`: under the write guard): that patch, the inbox and the card's id.
fn landed(
    rows: &Value,
    serve: Option<QaServe>,
    guarded: bool,
) -> (Patch, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = serving_qa();
    let state = with_rows(&state, rows.clone());
    let text = format!("Ready for a hand test.\nQA: {URL} @ {SHA}");
    let at_line = apply_at(&state, &inbox, &polled(ended_row(), &text, None)).unwrap();
    let outcome = result(
        START,
        WorkOutcome::Qa {
            target: crate::domain::qa_port::QaFor::Item,
            item: item_id(ITEM),
            url: URL.to_owned(),
            sha: SHA.to_owned(),
            round: 1,
            outcome: QaOutcome::Plan(plan(serve)),
        },
    );
    let state = at_line.state.unwrap();
    let patch = crate::domain::rules::in_context_guarded(&now(), &[], guarded, |ctx| {
        apply(&state, &inbox, &outcome, ctx)
    })
    .unwrap();
    let qid = patch.asked[0].clone();
    (patch, inbox, qid)
}

fn serve_of(state: &HudState, qid: &QuestionId) -> Option<QaServe> {
    match &state.questions[qid] {
        Question::Qa { serve, .. } => serve.clone(),
        _ => unreachable!(),
    }
}

fn ready_of(state: &HudState, qid: &QuestionId) -> Option<QaReady> {
    match &state.questions[qid] {
        Question::Qa { ready, .. } => ready.clone(),
        _ => unreachable!(),
    }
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

/// Acceptance: Jarvis serves a plan that needs production behaviour from the production
/// preview command, and the card names the mode and the reason.
#[test]
fn a_preview_plan_is_served_from_the_production_preview_at_its_card() {
    let (patch, inbox, qid) = landed(&preview_rows(), Some(serve(QaServeMode::Preview, 2)), false);

    let text = resume_text(&patch.work).unwrap_or_else(|| panic!("{:?}", patch.work));
    assert!(
        text.starts_with("qa-serve: the QA plan needs a production preview, 2 instances"),
        "{text}"
    );
    assert!(
        text.contains("with `npm run build`, then start it with `npm run start` on port 4110"),
        "{text}"
    );
    assert!(text.ends_with(&format!("'QA: {URL} @ {SHA}'.")), "{text}");
    let next = patch.state.unwrap();
    let on_card = serve_of(&next, &qid).unwrap();
    assert_eq!(on_card.mode, QaServeMode::Preview);
    assert_eq!(on_card.instances, 2);
    assert_eq!(
        on_card.why,
        "The rate limit runs only in a production build."
    );
    assert_eq!(on_card.state, Some(PreviewState::Serving { at: now() }));
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        item.next.as_deref(),
        Some("serves the production preview, 2 instances")
    );
    assert!(
        item.history
            .values()
            .any(|line| line == "QA serve sent at 4f2c1ab: production preview, 2 instances"),
        "{:?}",
        item.history
    );
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.answers_at_qa);

    // The serve lands, then the Worker's reply with the card's own QA line ends its turn: the
    // card's serve is done and the Worker waits at the card again.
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
        &polled(
            ended_row(),
            &format!("Serving the production build.\nQA: {URL} @ {SHA}"),
            None,
        ),
    )
    .unwrap();
    let after = reply.state.unwrap();
    assert_eq!(
        serve_of(&after, &qid).unwrap().state,
        Some(PreviewState::Served { at: now() })
    );
    assert_eq!(
        after.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_YOUR_QA)
    );
    assert_eq!(worker_of(&after, ITEM).state, WorkerState::Blocked);
}

/// The readiness check (issue #84) runs on the served preview, not on the dev server before it.
#[test]
fn the_readiness_check_waits_for_the_preview() {
    let mut rows = preview_rows();
    rows["qaReady"] = json!({"path": "/api/me", "status": 200});
    let (patch, inbox, qid) = landed(&rows, Some(serve(QaServeMode::Preview, 1)), false);

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::CheckQaReady { .. })),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(
        ready_of(&next, &qid),
        Some(QaReady::Restarting { at: now() })
    );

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
        &polled(ended_row(), "Serving the production build.", None),
    )
    .unwrap();
    assert_eq!(
        reply.work,
        vec![Work::CheckQaReady {
            item: item_id(ITEM),
            question: qid.clone(),
            at: now(),
        }]
    );
}

/// Acceptance: a missing production preview command gives a clear message, before the first
/// test.
#[test]
fn a_preview_plan_without_a_production_preview_says_so_on_its_card() {
    let (patch, _, qid) = landed(&json!({}), Some(serve(QaServeMode::Preview, 1)), false);

    assert_eq!(resume_text(&patch.work), None, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        serve_of(&next, &qid).unwrap().state,
        Some(PreviewState::Missing)
    );
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_YOUR_QA));
    assert!(item.history.values().any(|line| line == NO_PREVIEW_LINE));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
}

/// A plan on the dev server, one instance, is as before: the card names it, nothing is served
/// again.
#[test]
fn a_dev_plan_is_asked_as_before_with_its_reason() {
    let (patch, _, qid) = landed(&preview_rows(), Some(serve(QaServeMode::Dev, 1)), false);

    assert_eq!(resume_text(&patch.work), None, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        serve_of(&next, &qid),
        Some(serve(QaServeMode::Dev, 1)),
        "the card names the mode and why, with no serve state"
    );
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_YOUR_QA)
    );
}

#[test]
fn the_write_guard_holds_the_serve() {
    let (patch, _, qid) = landed(&preview_rows(), Some(serve(QaServeMode::Preview, 1)), true);

    assert_eq!(resume_text(&patch.work), None, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(serve_of(&next, &qid).unwrap().state, None);
    let item = &next.items[&item_id(ITEM)];
    assert!(
        item.history
            .values()
            .any(|line| line == "would serve the QA plan's mode: production preview"),
        "{:?}",
        item.history
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
}
