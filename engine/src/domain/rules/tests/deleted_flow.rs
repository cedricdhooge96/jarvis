//! Ruling R40 (D3, final review I1): a deleted flow. An Item not yet started on it goes back to
//! the engine's proposal with a history line; a started Item keeps the copy of its first start,
//! and the user's RETRY keeps that copy while the flow is gone. Never a fall back to Feature.

use super::*;
use crate::domain::FlowId;
use crate::domain::flow::{self, FlowKind, SMALL_AND_CLEAR};
use crate::domain::routing::Signals;
use crate::domain::worker::Role;

const ITEM: &str = "acme-demo-15";

fn dig() -> FlowId {
    FlowId::new("fdig").unwrap()
}

/// A taken `flows` doc of acme/demo with `layer`, taken at `at` (epoch ms in its id).
fn flows_taken(at: &str, layer: &Value) -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
        "layer": layer.clone(), "at": NOW, "doneAt": NOW, "note": null}))
    .unwrap();
    (id(&format!("{at}-flows-a")), doc)
}

/// `inbox` with acme/demo's "Dig", a user's copy of Research, and "Docs", a code flow.
fn with_dig(inbox: &mut BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = flows_taken(
        "1793534300000",
        &json!({"flows": {"fdig": {"name": "Dig", "kind": "research"},
            "fdocs": {"name": "Docs", "kind": "code"}}}),
    );
    inbox.insert(doc_id, doc);
}

/// The `flows` doc that deletes Dig and Docs, not taken yet.
fn deletes_dig() -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
        "layer": {"deleted": ["fdig", "fdocs"]}, "at": NOW, "doneAt": null, "note": null}))
    .unwrap();
    (id("1793534400500-flows-b"), doc)
}

/// A rating with small and clear signals and no risk: D4 proposes Quick fix.
fn small_and_clear() -> crate::domain::Rating {
    let mut rated = rating(15, "c2/medium", "standard", "none");
    rated.questions.clear();
    let signals: Signals = serde_json::from_value(json!({"size": "one", "clarity": "exact",
        "novelty": "edit", "risk": "none", "tests": "present"}))
    .unwrap();
    rated.signals = Some(signals);
    rated
}

/// `state` and `inbox` with `deletes` taken: the patch, and the inbox after it.
fn deleted(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = deletes_dig();
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

/// Ruling R40: an Item the user put on the code flow Docs, rated small and clear and not
/// started, goes back to the engine's proposal (its rating's: Quick fix, never a fixed Feature)
/// when Docs is deleted, with the line "<flow> was deleted: back to <proposed flow>"; a later
/// rating may move it again (a proposal, not a pick).
#[test]
fn an_unstarted_item_on_a_deleted_flow_goes_back_to_the_proposal() {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    with_dig(&mut inbox);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = Some(small_and_clear());
    flow::pick(item, &FlowId::new("fdocs").unwrap());

    let (patch, _) = deleted(&state, &inbox);

    let next = patch.state.expect("the commit changes the Item");
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.flow, Some(FlowId::quick_fix()));
    assert_eq!(item.flow_proposed.as_deref(), Some(SMALL_AND_CLEAR));
    assert_eq!(
        lines_of(&next, ITEM, "Docs was deleted: back to Quick fix"),
        1
    );
}

/// acme-demo-15 on Dig, its Research session running: its first start took Dig's copy.
fn dig_running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = running_agent();
    with_dig(&mut inbox);
    let copy = flow::flow_of(&state, &inbox, "acme/demo", &dig());
    assert_eq!(copy.kind, FlowKind::Research);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(dig());
    item.flow_proposed = None;
    item.flow_run = Some(std::sync::Arc::new(copy));
    (state, inbox)
}

/// Whether `patch` holds a Worker's start or any code work (a push, a PR, Checks, a review,
/// QA).
fn starts_a_worker_or_code(patch: &Patch) -> bool {
    patch.work.iter().any(|work| {
        let work = match work {
            Work::Stop {
                then: Some(then), ..
            } => then.as_ref(),
            other => other,
        };
        matches!(
            work,
            Work::Push { .. }
                | Work::OpenPr { .. }
                | Work::RunChecks { .. }
                | Work::RunReview { .. }
                | Work::Qa { .. }
        ) || matches!(work, Work::Dispatch { kind, .. } if !matches!(kind, StartKind::Agent { .. }))
    })
}

/// Ruling R40, D7: a deleted copy of Research never starts a Worker or opens a PR. The started
/// Item keeps its copy through the delete, and a `READY:` its session prints makes no code
/// work.
#[test]
fn a_deleted_copy_of_research_never_starts_a_worker_or_opens_a_pr() {
    let (state, inbox) = dig_running();
    let was = state.items[&item_id(ITEM)].flow_run.clone();

    let (patch, inbox) = deleted(&state, &inbox);
    let state = patch.state.unwrap_or(state);
    assert_eq!(state.items[&item_id(ITEM)].flow_run, was);
    assert_eq!(state.items[&item_id(ITEM)].flow, Some(dig()));

    let ready = apply_at(&state, &inbox, &polled(ended_row(), "READY: 3f9a2c1", None)).unwrap();
    assert!(!starts_a_worker_or_code(&ready), "{:?}", ready.work);
}

/// Ruling R40: the user's RETRY on a blocked Item whose flow was deleted keeps the copy of its
/// first start (no Feature), says so in a line, and starts its Research session again.
#[test]
fn retry_on_a_blocked_item_whose_flow_was_deleted_keeps_its_copy() {
    let (mut state, inbox) = dig_running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("blocked: the session stopped".to_owned());
    let was = item.flow_run.clone();
    let (patch, inbox) = deleted(&state, &inbox);
    let blocked = patch.state.unwrap_or(state);
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    let next = patch.state.clone().unwrap();
    assert_eq!(next.items[&item_id(ITEM)].flow_run, was);
    assert_eq!(lines_of(&next, ITEM, &flow::flow_gone_on_retry("Dig")), 1);
    assert_eq!(lines_of(&next, ITEM, flow::FLOW_READ_AGAIN), 0);
    assert!(!starts_a_worker_or_code(&patch), "{:?}", patch.work);
    let starts_research = patch.work.iter().any(|work| {
        let work = match work {
            Work::Stop {
                then: Some(then), ..
            } => then.as_ref(),
            other => other,
        };
        matches!(
            work,
            Work::Dispatch {
                kind: StartKind::Agent { role: Role::Cause },
                ..
            }
        )
    });
    assert!(starts_research, "{:?}", patch.work);
}

/// Ruling R40b (R22, R36, D7): an unstarted Item on a deleted copy of Research goes back to the
/// built-in Research, never to the rating's code proposal, with "Dig was deleted: back to
/// Research". With "Start after rating" on (a loose Item not held for the user's Yes), its rating
/// then starts its Research session: no Worker, no PR.
#[test]
fn an_unstarted_item_on_a_deleted_copy_of_research_goes_back_to_research() {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    with_dig(&mut inbox);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = Some(small_and_clear());
    item.held_for_yes = false;
    flow::pick(item, &dig());

    let (patch, inbox) = deleted(&state, &inbox);

    let next = patch.state.clone().expect("the commit changes the Item");
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.flow, Some(FlowId::research()));
    assert_eq!(
        item.flow_proposed, None,
        "the user's kind is kept as a pick"
    );
    assert_eq!(
        lines_of(&next, ITEM, "Dig was deleted: back to Research"),
        1
    );
    assert_eq!(flow::kind_of_item(&next, &inbox, item), FlowKind::Research);
    assert!(!starts_a_worker_or_code(&patch), "{:?}", patch.work);
}
