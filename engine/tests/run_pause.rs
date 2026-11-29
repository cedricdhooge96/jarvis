//! The workspace's pause end to end (user-flow P3 Task 5, spec §5.6): the real
//! `jarvis-engine serve` with the fake GitHub, the stub `gh` and the fake `claude` of
//! `common`. Pause holds every start in the store, across a restart, and Resume sends each
//! once, in order. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;

use std::collections::BTreeMap;
use std::thread;
use std::time::{Duration, Instant};

use common::{Engine, START_ID, Site, fake, item};
use serde_json::{Value, json};

/// The `next` of an Item whose start the pause holds.
const STARTS_AFTER_RESUME: &str = "paused: starts after Resume";

/// Sends the `command` doc `id` of `kind` (`pause`, `resume`, `stopAgent`) on `item`, and
/// reads up to its reply (a command is taken before it: its commit's snapshot comes first).
/// The snapshot as of then.
fn command(engine: &mut Engine, id: &str, kind: &str, item: Option<&str>) -> Value {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "command", "type": kind, "item": item,
        "at": "2026-11-01T12:05:00.000Z", "doneAt": null, "note": null}}));
    let reply = engine.reply_to(id);
    assert_eq!(reply["ok"], true, "{reply}");
    engine.current()
}

/// The store as written now.
fn stored(site: &Site) -> Value {
    let path = site.path("data/store.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Whether the doc `id` is taken in `frame`'s inbox slice.
fn taken(frame: &Value, id: &str) -> bool {
    common::started(frame, id)
}

/// The Items of `frame` whose start the pause holds.
fn held_starts(frame: &Value) -> Vec<String> {
    frame["state"]["items"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, item)| item["next"] == STARTS_AFTER_RESUME)
        .map(|(id, _)| id.clone())
        .collect()
}

/// The `--bg` starts the fake `claude` saw, by Worker name.
fn starts_by_name(site: &Site) -> BTreeMap<String, usize> {
    let mut starts = BTreeMap::new();
    for call in site.bg_calls() {
        let argv = call["argv"].as_array().cloned().unwrap_or_default();
        if argv.iter().any(|arg| arg == "--resume") {
            continue;
        }
        let name = argv
            .iter()
            .position(|arg| arg == "--name")
            .and_then(|at| argv.get(at + 1))
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        *starts.entry(name).or_default() += 1;
    }
    starts
}

/// The pause the store holds: its held work.
fn stored_held(site: &Site) -> Vec<Value> {
    stored(site)["hud"]["workspace"]["paused"]["held"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_restart_while_paused_keeps_the_held_work() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    // Pause, then the start card's Start: every start waits in the store.
    let paused = command(&mut engine, "1793534400100-command-p", "pause", None);
    assert!(paused["state"]["workspace"]["paused"].is_object());
    engine.yes(&settled, "1793534400101-answer-y");
    let paused = engine
        .until(|frame| taken(frame, "1793534400101-answer-y") && !held_starts(frame).is_empty());
    assert!(paused["state"]["workspace"]["paused"].is_object());
    let held = held_starts(&paused);
    let in_store = stored_held(&site);
    assert!(
        in_store.iter().any(|work| work["work"] == "dispatch"),
        "{in_store:#?}"
    );

    // A restart while paused: the held work stays held, and no start goes.
    drop(engine);
    let mut second = Engine::serve(&site, &fake);
    let after = second.after_its_probes(1);
    assert!(after["state"]["workspace"]["paused"].is_object());
    assert_eq!(held_starts(&after), held, "{:#?}", after["state"]["items"]);
    assert!(site.bg_calls().is_empty(), "{:#?}", site.bg_calls());
    // The Board commit's re-send of a start in flight takes its held copy's place (`orphan`
    // set: its `--bg` may have run): the same pieces, in the same order, once each.
    let without_orphan = |held: Vec<Value>| -> Vec<Value> {
        held.into_iter()
            .map(|mut work| {
                if let Some(work) = work.as_object_mut() {
                    work.remove("orphan");
                }
                work
            })
            .collect()
    };
    assert_eq!(
        without_orphan(stored_held(&site)),
        without_orphan(in_store.clone()),
        "the held work, once each"
    );

    // Resume: each held start goes once, in order.
    command(&mut second, "1793534400102-command-r", "resume", None);
    let resumed = second.until(|frame| {
        held.iter()
            .all(|id| item(frame, id)["worker"]["id"].is_string())
    });
    assert!(resumed["state"]["workspace"]["paused"].is_null());
    // A second send would follow at once; the fake's Workers end with no result much later
    // (their resume and escalation are no held work's).
    thread::sleep(Duration::from_secs(2));
    let starts = starts_by_name(&site);
    assert_eq!(starts.len(), held.len(), "{starts:?}");
    assert!(starts.values().all(|count| *count == 1), "{starts:?}");
}

#[test]
fn a_second_pause_is_noted_and_stop_the_agent_blocks_with_retry() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.start_with(START_ID, 1);
    let settled = engine.settled(START_ID);
    engine.yes(&settled, "1793534400101-answer-y");
    let running = engine.until(|frame| {
        frame["state"]["items"]
            .as_object()
            .unwrap()
            .values()
            .any(|item| item["worker"]["id"].is_string())
    });
    let (id, _) = running["state"]["items"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, item)| item["worker"]["id"].is_string())
        .unwrap();
    let id = id.clone();

    let first = command(&mut engine, "1793534400100-command-p", "pause", None);
    let at = first["state"]["workspace"]["paused"]["at"].clone();
    assert!(at.is_string(), "{first:#}");
    let twice = command(&mut engine, "1793534400102-command-p", "pause", None);
    assert_eq!(
        twice["state"]["workspace"]["paused"]["at"], at,
        "the first pause stands"
    );
    assert_eq!(
        stored(&site)["inbox"]["1793534400102-command-p"]["note"],
        "already paused: nothing changed"
    );

    // Stop the agent passes the pause: its Worker stops, the Item is blocked.
    let stopped = command(
        &mut engine,
        "1793534400103-command-s",
        "stopAgent",
        Some(&id),
    );
    let it = item(&stopped, &id);
    assert_eq!(it["class"], "blocked");
    assert_eq!(it["next"], "stopped by you");
    assert_eq!(it["worker"]["state"], "failed");
    let deadline = Instant::now() + common::WAIT;
    while !site.all_calls().iter().any(|call| {
        call["argv"]
            .as_array()
            .is_some_and(|argv| argv.get(1).is_some_and(|arg| arg == "stop"))
    }) {
        assert!(Instant::now() < deadline, "no `claude stop` in time");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The `MoveStatus` requests the fake GitHub received.
fn move_requests(fake: &testkit::github::FakeGithub) -> usize {
    fake.requests()
        .into_iter()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "MoveStatus")
        .count()
}

/// Whether Item `id`'s history in `frame` holds a line that starts with `lead`.
fn has_line(frame: &Value, id: &str, lead: &str) -> bool {
    item(frame, id)["history"].as_object().is_some_and(|lines| {
        lines
            .values()
            .any(|line| line.as_str().is_some_and(|line| line.starts_with(lead)))
    })
}

/// Fix round 1, I1 (§10 rule 11): a batch that begins while paused moves no card On Hold;
/// after Resume each card moves once.
#[test]
fn a_batch_begun_while_paused_moves_no_card_until_resume() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.set_up(
        &json!({"board": {"words": {"done": "Done", "progress": "In Progress",
        "review": "In Review", "hold": "On Hold"}, "fields": []}}),
    );
    command(&mut engine, "1793534400100-command-p", "pause", None);

    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    assert_eq!(move_requests(&fake), 0, "nothing written while paused");
    assert!(!has_line(&settled, "acme-demo-15", "moved to On Hold"));

    let resumed = command(&mut engine, "1793534400102-command-r", "resume", None);
    // The moves can land before the snapshot `command` reads up to: then that one shows them.
    let moved = |frame: &Value| {
        has_line(frame, "acme-demo-15", "moved to On Hold")
            && has_line(frame, "acme-demo-16", "moved to On Hold")
    };
    if !moved(&resumed) {
        engine.until(moved);
    }
    // A second send would follow at once.
    thread::sleep(Duration::from_secs(2));
    assert_eq!(move_requests(&fake), 2, "each card once");
}
