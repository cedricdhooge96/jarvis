//! The snapshot's engine-only fields (pre-public review 18b-T5, finding P2): a state with every
//! `#[ts(skip)]` field set goes through [`to_wire`]; the frame lacks each one the scrub clears
//! and keeps the few that stay ([`super::scrub_engine_only`] says why each stays).

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{Live, to_wire};
use crate::domain::flow::{self, FlowId};
use crate::domain::{InboxEntry, ItemId, RepoName, Timestamp, Work};
use crate::store::{FixedClock, Fixture, Store};

type TestResult = Result<(), Box<dyn Error>>;

/// The engine-only keys the snapshot leaves out, by the object that holds them.
const CLEARED: &[(&str, &[&str])] = &[
    (
        "batch",
        &[
            "boarded",
            "elsewhere",
            "usageMarks",
            "pace",
            "statusOptions",
        ],
    ),
    (
        "workspace",
        &["questionIds", "trusting", "usageHeld", "tokenBudget"],
    ),
    ("paused", &["held", "before"]),
    ("state", &["sessionLogs", "flowFiles", "seeded"]),
    (
        "worker",
        &[
            "lastResult",
            "resumed",
            "delivered",
            "held",
            "blockedAfterDeny",
            "conflict",
            "lastMessage",
            "escalated",
            "granted",
            "windowHeld",
            "tryBegan",
            "prText",
            "fixTurn",
            "resumeTurn",
        ],
    ),
    (
        "pr",
        &[
            "head",
            "headRef",
            "headRepo",
            "designRows",
            "designAgainst",
            "openRound",
        ],
    ),
    (
        "item",
        &[
            "flowRun",
            "stepAsk",
            "grantedSteps",
            "retriedSteps",
            "ownDone",
            "ownRuns",
            "research",
            "brainstorm",
            "classBeforeHold",
            "cherryPickOf",
            "mergedHead",
            "checkedIgnored",
            "review",
            "startTakenBackAt",
            "heldForYes",
            "keptFromBatch",
            "requestText",
            "labels",
            "assignedToOthers",
            "changedPaths",
            "leftBlocked",
            "route",
            "plan",
        ],
    ),
    ("request", &["draftsFor"]),
    (
        "requestedReview",
        &[
            "request",
            "started",
            "listedAt",
            "connect",
            "pendingSend",
            "unsent",
            "unlisted",
            "checks",
            "laneOutcome",
            "mergedByMergeStep",
            "prEnded",
        ],
    ),
    ("deep", &["diffLines", "machine"]),
    ("deepQa", &["login"]),
    (
        "takenOver",
        &["workerWaits", "pushed", "beforePush", "issueStep"],
    ),
];

/// The engine-only keys the snapshot keeps (Rulings P5-R51, P5-R52), by the same objects.
const KEPT: &[(&str, &[&str])] = &[
    ("batch", &["boardAwaited"]),
    ("workspace", &["batchIds", "trusted"]),
    ("worker", &["id", "sessionId", "pending"]),
    ("pr", &["designHead", "designCopy"]),
];

/// Each object of `doc` (a state, or the frame's `state` and `inbox`) the lists name.
fn objects<'a>(
    state: &'a Value,
    request: &'a Value,
) -> Result<BTreeMap<&'static str, &'a Value>, Box<dyn Error>> {
    let item = &state["items"]["acme-demo-101"];
    let batch = state["workspace"]["batches"]
        .as_object()
        .and_then(|batches| batches.values().next())
        .ok_or("no batch")?;
    Ok(BTreeMap::from([
        ("batch", batch),
        ("workspace", &state["workspace"]),
        ("paused", &state["workspace"]["paused"]),
        ("state", state),
        ("worker", &item["worker"]),
        ("pr", &item["pr"]),
        ("item", item),
        ("request", request),
        ("requestedReview", &item["requestedReview"]),
        ("deep", &item["requestedReview"]["deep"]),
        ("deepQa", &item["requestedReview"]["deep"]["qa"]),
        ("takenOver", &item["requestedReview"]["takenOver"]),
    ]))
}

/// `value` read as a `T`.
fn of<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Box<dyn Error>> {
    let shown = value.to_string();
    serde_json::from_value(value).map_err(|error| format!("{shown}: {error}").into())
}

/// The `working` fixture's state with every engine-only field of its tree set: its first
/// batch's, the workspace's, the state's, Item `acme-demo-101`'s with its Worker and PR, and a
/// request doc's.
#[expect(
    clippy::too_many_lines,
    reason = "one line for each engine-only field the fill sets"
)]
fn filled() -> Result<Fixture, Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/working.json");
    let mut fixture: Fixture = serde_json::from_str(&fs::read_to_string(path)?)?;
    let at = Timestamp::new("2026-11-20T12:00:00.000Z")?;
    let id = ItemId::new("acme-demo-101")?;
    let held = || vec![Work::WakeAt { at: at.clone() }];
    let state = &mut fixture.hud;
    let workspace = &mut state.workspace;
    let batch = workspace.batches.values_mut().next().ok_or("no batch")?;
    batch.boarded = true;
    batch.board_awaited = true;
    batch.elsewhere = BTreeMap::from([(id.clone(), "b9".to_owned())]);
    batch.usage_marks = Some(of(json!({"fiveHourPeak": 40}))?);
    batch.pace = of(
        json!({"wave": ["acme-demo-101"], "held": ["acme-demo-102"], "rang": true, "ahead": 10}),
    )?;
    batch.status_options = vec!["In Progress".to_owned()];
    workspace.paused = Some(crate::domain::Paused {
        at: at.clone(),
        held: held(),
        before: BTreeMap::from([(id.clone(), Some("THE WORDS BEFORE".to_owned()))]),
    });
    workspace.usage_held.held = held();
    workspace.token_budget = of(json!({"open": {"resetsAt": "2026-12-04T15:00:00.000Z",
        "from": 100, "tokens": 777_000_111}, "tokens": 888_000_222, "tenths": 400}))?;
    workspace.question_ids = BTreeMap::from([("acme-demo-101".to_owned(), 3)]);
    workspace.batch_ids = 2;
    workspace.trusted = BTreeSet::from(["/w/a".to_owned()]);
    workspace.trusting = BTreeSet::from(["/w/b".to_owned()]);
    state.session_logs = vec![of(json!({"item": "acme-demo-101",
        "repo": "acme/demo", "name": "gh-101", "sessions": ["s-1"]}))?];
    state.flow_files = BTreeMap::from([(RepoName::new("acme/demo")?, of(json!({}))?)]);
    state.seeded = Some(of(json!({"items": ["acme-demo-101"]}))?);
    let item = state.items.get_mut(&id).ok_or("no acme-demo-101")?;
    let worker = item.worker.as_mut().ok_or("no Worker")?;
    worker.id = Some("fake-1".to_owned());
    worker.session_id = Some("s-1".to_owned());
    worker.last_result = Some(crate::domain::TextHash::of_text("done"));
    worker.resumed = true;
    worker.pending = Some(of(json!({"type": "restart", "start": {"type": "first"}}))?);
    worker.delivered = true;
    worker.held = true;
    worker.blocked_after_deny = true;
    worker.conflict = Some(of(json!("rebase"))?);
    worker.last_message = Some("THE LAST MESSAGE".to_owned());
    worker.escalated = true;
    worker.granted = true;
    worker.window_held = true;
    worker.try_began = Some(at.clone());
    worker.pr_text = Some("THE PR TEXT".to_owned());
    worker.fix_turn = Some(of(json!({}))?);
    worker.resume_turn = Some(of(json!({"landedAt": at,
        "sent": {"type": "restart", "start": {"type": "first"}}}))?);
    let pr = item.pr.as_mut().ok_or("no PR")?;
    pr.head = Some("abc".to_owned());
    pr.head_ref = Some("gh-101".to_owned());
    pr.head_repo = Some(RepoName::new("acme/demo")?);
    pr.design_head = Some("abc".to_owned());
    pr.design_rows = Some("THE DESIGN ROWS".to_owned());
    pr.design_against = Some("THE COPY".to_owned());
    pr.design_copy = Some("design.png".to_owned());
    pr.open_round = Some(of(json!({"prId": "PR_1", "text": "THE ROUND"}))?);
    item.flow_run = Some(std::sync::Arc::new(flow::resolve_or_feature(
        &FlowId::feature(),
        &[],
    )));
    item.step_ask = Some(of(json!({"step": "plan"}))?);
    item.granted_steps = vec![crate::domain::flow_step::BuiltInStep::Plan];
    item.retried_steps = vec![crate::domain::flow_step::BuiltInStep::Checks];
    item.own_done = vec![of(json!({"step": "o1"}))?];
    item.own_runs = vec![of(
        json!({"step": "o1", "point": "afterPlan", "phase": {"kind": "runs"}}),
    )?];
    item.research = Some(of(json!({}))?);
    item.brainstorm = Some(of(json!({}))?);
    item.class_before_hold = Some(crate::domain::Class::Todo);
    item.cherry_pick_of = Some(7);
    item.merged_head = Some("abc".to_owned());
    item.checked_ignored = Some(of(json!({"worktree": "/w", "agents": [], "engines": []}))?);
    item.review = Some(of(json!({"sha": "abc", "status": "passed"}))?);
    item.start_taken_back_at = Some(1);
    item.held_for_yes = true;
    item.kept_from_batch = true;
    item.request_text = Some("THE REQUEST TEXT".to_owned());
    item.labels = vec!["bug".to_owned()];
    item.assigned_to_others = vec!["ann".to_owned()];
    item.changed_paths = Some(of(json!({"sha": "abc", "paths": ["a.rs"]}))?);
    item.qa_decision = Some(of(
        json!({"sha": "abc", "need": "none", "reason": "test files only"}),
    )?);
    item.left_blocked = true;
    item.tokens =
        of(json!({"steps": {"implement": 1200}, "countedTo": "2026-12-03T10:00:00.000Z"}))?;
    let tier = json!("c2/high");
    item.route = Some(of(json!({"rated": tier, "current": tier}))?);
    item.plan = Some(of(json!({"text": "THE PLAN TEXT"}))?);
    // The review item's engine-only fields (the Review desk): the pending send holds the
    // user's review text before it is sent.
    item.requested_review = Some(of(json!({"author": "teammate-a", "authorIsBot": false,
        "createdAt": at, "head": "abc", "base": "main", "draft": false, "request": 2,
        "started": {"head": "abc", "request": 2, "card": "b1-3", "at": at, "automatic": false,
            "answered": true},
        "listedAt": {"head": "abc", "request": 2},
        "connect": {"kind": "clone", "machine": "Laptop"},
        "pendingSend": {"head": "abc", "event": "approve", "body": "THE REVIEW BODY",
            "phase": "confirmed"},
        "unsent": {"head": "abc", "event": "comment", "body": "THE LOST REVIEW BODY",
            "phase": "sending"},
        "unlisted": true,
        "checks": {"head": "abc", "counts": {"pass": 2, "fail": 0, "pending": 0, "skipping": 0,
            "cancel": 0}},
        "laneOutcome": {"head": "abc", "end": "failed"},
        "mergedByMergeStep": true, "prEnded": true,
        "deep": {"head": "abc", "state": "ready", "worktree": "gh-101-deep",
            "diffLines": {"src/a.rs": [[1, 9]]}, "machine": "Laptop",
            "qa": {"verdicts": [], "state": "running", "login": "admin@acme.test"}},
        "takenOver": {"at": at, "head": "abc", "workerWaits": true, "pushed": true, "beforePush": "abd",
            "issueStep": "creating"}}))?);
    fixture.inbox.push(of::<InboxEntry>(
        json!({"id": "1793353560000-request-ab12",
        "kind": "request", "type": "issue", "repo": null, "text": "THE REQUEST WORDS",
        "attachments": [], "draftsFor": "acme/demo", "at": "2026-10-28T09:45:00Z",
        "doneAt": null, "note": null}),
    )?);
    Ok(fixture)
}

#[test]
fn the_snapshot_leaves_out_the_engine_only_texts_and_marks() -> TestResult {
    let dir = TempDir::new()?;
    let store = Store::seed(dir.path(), filled()?)?;
    let line = serde_json::to_string(&to_wire(store.snapshot(), &Live::default()))?;
    let wire: Value = serde_json::from_str(&line)?;
    let request = wire["inbox"]
        .as_array()
        .and_then(|inbox| inbox.iter().find(|entry| entry["kind"] == "request"))
        .ok_or("no request doc")?;
    let objects = objects(&wire["state"], request)?;

    for (name, keys) in CLEARED {
        for key in *keys {
            assert!(
                objects[name].get(key).is_none(),
                "{name}.{key} on the wire: {}",
                objects[name]
            );
        }
    }
    for (name, keys) in KEPT {
        for key in *keys {
            assert!(
                objects[name].get(key).is_some(),
                "{name}.{key} kept: {}",
                objects[name]
            );
        }
    }
    // The request doc's own text is the HUD's; every other `THE …` text is engine-only.
    assert!(
        !line.replace("THE REQUEST WORDS", "").contains("THE "),
        "an engine-only text on the wire: {line}"
    );
    Ok(())
}

/// The fill sets each field the lists name, and the store keeps them all after a snapshot is
/// built: the scrub changes the frame only.
#[test]
fn the_fill_sets_every_engine_only_field_and_the_store_keeps_them() -> TestResult {
    let dir = TempDir::new()?;
    let fixture = filled()?;
    let at = fixture.now.clone();
    Store::seed(dir.path(), fixture)?;
    let store = Store::open(dir.path(), Arc::new(FixedClock(at)))?;
    // The frame is built (and scrubbed) first; the store is read after it.
    let frame = to_wire(store.snapshot(), &Live::default());
    assert!(frame.state.items.values().all(|item| item.plan.is_none()));
    let snapshot = store.snapshot();
    let state = serde_json::to_value(&snapshot.state)?;
    let request = snapshot
        .inbox
        .values()
        .find(|doc| matches!(doc, crate::domain::InboxDoc::Request { .. }))
        .ok_or("no request doc")?;
    let request = serde_json::to_value(request)?;
    let objects = objects(&state, &request)?;

    for (name, keys) in CLEARED.iter().chain(KEPT) {
        for key in *keys {
            assert!(
                objects[name].get(key).is_some(),
                "the store lost {name}.{key}: {}",
                objects[name]
            );
        }
    }
    assert_eq!(objects["item"]["plan"]["text"], "THE PLAN TEXT");
    Ok(())
}

/// A snapshot shares each Item's flow run with the store (P6 Task 2, finding P10): the copy holds
/// the flow's prompt texts, and the scrub drops it at once, so building a snapshot copies none.
#[test]
fn a_snapshot_shares_each_items_flow_run_with_the_store() -> TestResult {
    let dir = TempDir::new()?;
    let store = Store::seed(dir.path(), filled()?)?;
    let id = ItemId::new("acme-demo-101")?;
    let snapshot = store.snapshot();
    let run = |state: &crate::domain::HudState| {
        state.items.get(&id).and_then(|item| item.flow_run.clone())
    };
    let (Some(kept), Some(taken)) = (run(store.state()), run(&snapshot.state)) else {
        return Err("no flow run".into());
    };
    assert!(
        Arc::ptr_eq(&kept, &taken),
        "the snapshot copied the flow run"
    );
    Ok(())
}
