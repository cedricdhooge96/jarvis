//! Ruling I-8 on the close of a batch (user-flow P3 Task 1: the gate's No, `answers::take_gate`;
//! before, the `stop` command): the close aborts the batch's task, so a start in flight never
//! lands its `Started`. [`stopped`](super::super::stopped) takes each such start back, marks
//! `start_taken_back_at`, and keeps a Worker with an id. Ported from `stop_mid_start.rs`.

use super::*;

/// The line the close writes on an Item whose start of `name` it took back.
fn taken_back(name: &str) -> String {
    format!("{}{name}", super::super::STOP_TOOK_BACK)
}

/// `state` with its live batch closed now (the gate's No).
fn close(state: &HudState) -> HudState {
    super::super::stopped(state, &now()).expect("a live batch")
}

#[test]
fn a_stop_takes_back_each_start_in_flight() {
    let (state, _) = dispatched_state();
    let stopped = close(&state);
    assert_eq!(stopped.workspace.last().unwrap().state, BatchState::Closed);
    for (item, name) in [("acme-demo-15", "gh-15"), ("acme-demo-16", "gh-16")] {
        let it = &stopped.items[&item_id(item)];
        assert_eq!(it.worker, None, "{item}: no Worker, its slot and port free");
        assert_eq!(it.class, Class::Todo, "{item}");
        assert_eq!(
            it.tier,
            state.items[&item_id(item)].tier,
            "{item}: its rating stays"
        );
        assert_eq!(lines_of(&stopped, item, &taken_back(name)), 1, "{item}");
    }
}

#[test]
fn a_stop_keeps_a_started_worker_and_takes_back_the_start_beside_it() {
    let (state, _) = running();
    let stopped = close(&state);
    assert_eq!(
        stopped.items[&item_id("acme-demo-15")],
        state.items[&item_id("acme-demo-15")],
        "a Worker with an id runs on, untouched"
    );
    assert_eq!(stopped.items[&item_id("acme-demo-16")].worker, None);
}

#[test]
fn a_stop_takes_back_an_agents_start_in_flight() {
    let (mut state, _) = dispatched_state();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = Some(Worker::agent(crate::domain::worker::Role::Cause));
    let stopped = close(&state);
    assert_eq!(stopped.items[&item_id("acme-demo-15")].worker, None);
    assert_eq!(
        lines_of(&stopped, "acme-demo-15", &taken_back("gh-15-cause")),
        1
    );
}

/// An escalation's start in flight (`PendingWork::Restart` with the old Worker's stop): taken
/// back as a first start is. The old Sonnet Worker's turn ended (`BLOCKED:`), so no new Run
/// adopts it; a stop that never ran leaves that idle row as an earlier Run's ended Worker.
#[test]
fn a_stop_takes_back_an_escalation_in_flight() {
    let (state, inbox) = running();
    let text = "BLOCKED: the migration conflicts with #4";
    let (escalated, _) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let escalated = escalated.state.unwrap();
    assert!(matches!(
        worker_of(&escalated, "acme-demo-15").pending,
        Some(PendingWork::Restart { stop: Some(_), .. })
    ));

    let stopped = close(&escalated);
    assert_eq!(stopped.items[&item_id("acme-demo-15")].worker, None);
    assert_eq!(lines_of(&stopped, "acme-demo-15", &taken_back("gh-15")), 1);
}

/// A message's branch start in flight keeps its start as a down dev server takes it back
/// (`dev_served`): the Worker `failed` with the start pending, no slot held.
#[test]
fn a_stop_takes_back_a_branch_start_keeping_it_pending() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    it.class = Class::Resume;
    let start = StartKind::Branch {
        head: None,
        take_over: false,
        branch: "fix/16".to_owned(),
        text: "Rebase it on main.".to_owned(),
        doc: None,
        fork: None,
    };
    it.worker = Some(Worker {
        pending: Some(PendingWork::Restart {
            stop: None,
            start: start.clone(),
        }),
        ..Worker::new(WorkerState::Working, Some(5174))
    });

    let stopped = close(&state);
    let worker = worker_of(&stopped, "acme-demo-16");
    assert_eq!(worker.state, WorkerState::Failed);
    assert_eq!(
        worker.pending,
        Some(PendingWork::Restart { stop: None, start })
    );
    assert_eq!(lines_of(&stopped, "acme-demo-16", &taken_back("gh-16")), 1);
}

/// An Item with a PR keeps a Worker (Bug A: the carry keeps its PR by it), `failed`.
#[test]
fn a_stop_keeps_a_failed_worker_on_an_item_with_a_pr() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    it.class = Class::InReview;
    it.pr = Some(crate::domain::item::Pr::opened(31));

    let stopped = close(&state);
    assert_eq!(
        worker_of(&stopped, "acme-demo-16").state,
        WorkerState::Failed
    );
    assert!(stopped.items[&item_id("acme-demo-16")].pr.is_some());
    assert_eq!(lines_of(&stopped, "acme-demo-16", &taken_back("gh-16")), 1);
}

/// Issue #128: the HUD shows that Item BLOCKED (a `failed` Worker), so its `next` says why: the
/// close took its start back. Never an empty reason.
#[test]
fn a_stop_names_the_taken_back_start_on_an_item_with_a_pr() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    it.class = Class::InReview;
    it.pr = Some(crate::domain::item::Pr::opened(31));
    it.next = Some(String::new());

    let stopped = close(&state);

    assert_eq!(
        stopped.items[&item_id("acme-demo-16")].next.as_deref(),
        Some(taken_back("gh-16").as_str())
    );
}

/// Issue #128: a start a new batch's carry takes back on an Item with a PR keeps a `failed`
/// Worker (the HUD's BLOCKED) and says why in `next`.
#[test]
fn a_taken_back_start_on_an_item_with_a_pr_says_why() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    it.class = Class::InReview;
    it.pr = Some(crate::domain::item::Pr::opened(31));
    it.next = None;

    super::super::take_back_start(it);

    assert_eq!(it.worker.as_ref().unwrap().state, WorkerState::Failed);
    assert_eq!(it.next.as_deref(), Some(super::super::START_TAKEN_BACK));
}

/// A taken-back start (already `failed`, not live) is no start in flight: left as it is.
/// Green with or without Ruling I-8's take-back: it pins that the take-back leaves it alone.
#[test]
fn a_stop_leaves_a_start_already_taken_back() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    it.worker = Some(Worker::new(WorkerState::Failed, None));
    let stopped = close(&state);
    assert_eq!(
        stopped.items[&item_id("acme-demo-16")],
        state.items[&item_id("acme-demo-16")]
    );
}

/// Under the write guard no start holds a Worker ("would start"): a Stop has nothing to take.
/// Green with or without Ruling I-8's take-back: it pins that the take-back changes nothing
/// there.
#[test]
fn a_stop_under_the_guard_changes_no_item() {
    let (state, inbox) = past_gate();
    let held = settled_guarded(&state, &inbox).unwrap().state.unwrap();
    assert!(held.items.values().all(|item| item.worker.is_none()));
    let stopped = close(&held);
    assert_eq!(stopped.items, held.items);
}

#[test]
fn a_stop_marks_each_start_it_took_back_and_no_started_worker() {
    let (state, _) = running();
    let stopped = close(&state);
    assert_eq!(
        stopped.items[&item_id("acme-demo-16")].start_taken_back_at,
        Some(millis())
    );
    assert_eq!(
        stopped.items[&item_id("acme-demo-15")].start_taken_back_at,
        None
    );
}
