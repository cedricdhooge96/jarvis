//! The snapshot path's cost (P6 Task 2, findings P9, P10, P19): an `#[ignore]` measure that
//! prints, per publish, the time and bytes of each part on a large store (40 Items, each flow
//! run with two 64 KiB prompts). Run it in a release build, then the shell's `relay_cost`:
//! `cargo nextest run --release -p jarvis-engine --lib -E 'test(snapshot_cost)' --run-ignored only --no-capture`.
//! It writes the desktop line to `target/snapshot_cost_line.json`, the shell's measure's input.
//! It sits beside the writer because `to_wire` and `for_remote` are the crate's own.

use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::for_remote;
use crate::domain::flow::{self, FlowId};
use crate::domain::{InboxEntry, ItemId};
use crate::protocol::{Event, Live, SnapshotFrame, to_wire};
use crate::store::{Fixture, Store};

type TestResult = Result<(), Box<dyn Error>>;

const ROUNDS: usize = 201;
const ITEMS: u32 = 40;
const REPOS: [&str; 3] = ["acme/demo", "acme/web", "acme/api"];
const PROMPT_BYTES: usize = 64 * 1024 - 64;

fn of<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Box<dyn Error>> {
    Ok(serde_json::from_value(value)?)
}

/// 40 Items over 3 repositories, each with a Worker, a PR, a flow run holding two 64 KiB
/// prompts, a work plan and a review record; each repository's flows doc holds two 64 KiB
/// prompts too.
fn large() -> Result<Fixture, Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/working.json");
    let mut fixture: Fixture = serde_json::from_str(&fs::read_to_string(path)?)?;
    let prompt = "p".repeat(PROMPT_BYTES);
    let template = fixture
        .hud
        .items
        .get(&ItemId::new("acme-demo-101")?)
        .cloned()
        .ok_or("no acme-demo-101")?;
    let mut run = flow::resolve_or_feature(&FlowId::feature(), &[]);
    for step in &mut run.steps {
        let key = step.key.to_string();
        if key == "implement" || key == "plan" {
            step.settings.prompt = Some(prompt.clone());
        }
    }
    let plan_text = "A plan line of some length, as a planner writes it.\n".repeat(40);
    let finding = "A finding that says what is wrong and why, at some length. ".repeat(5);
    fixture.hud.items.clear();
    for k in 0..ITEMS {
        let repo = REPOS[(k as usize) % REPOS.len()];
        let n = 200 + k;
        let id = ItemId::new(format!("{}-{n}", repo.replace('/', "-")))?;
        let mut item = template.clone();
        item.n = crate::domain::ItemNumber::Int(n);
        item.repo = repo.to_owned();
        item.flow_run = Some(std::sync::Arc::new(run.clone()));
        item.plan = Some(of(json!({"text": plan_text}))?);
        item.review = Some(of(json!({"sha": "abcdef012345", "status": "passed",
            "findings": (0..5).map(|i| json!({"severity": "minor", "path": format!("src/f{i}.rs"),
                "line": i, "text": finding})).collect::<Vec<_>>(),
            "ran": ["claude"]}))?);
        if let Some(worker) = item.worker.as_mut() {
            worker.pending = Some(of(json!({"type": "restart", "start": {"type": "first"}}))?);
        }
        fixture.hud.items.insert(id, item);
    }
    for (k, repo) in REPOS.iter().enumerate() {
        let step = |text: &str| {
            json!({"on": null, "decides": null, "model": null, "instructions": null,
                "prompt": text, "runWhen": null, "ifFails": null, "options": null})
        };
        fixture.inbox.push(of::<InboxEntry>(json!({
            "id": format!("179335356000{k}-flows-ab1{k}"),
            "kind": "flows", "repo": repo,
            "layer": {"flows": {"feature": {"name": null, "kind": null,
                "steps": {"implement": step(&prompt), "plan": step(&prompt)}}}},
            "at": "2026-10-28T09:45:00Z", "doneAt": null, "note": null
        }))?);
    }
    Ok(fixture)
}

/// The median of `ROUNDS` runs of `f`.
fn median(mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..ROUNDS)
        .map(|_| {
            let at = Instant::now();
            f();
            at.elapsed()
        })
        .collect();
    times.sort();
    times[ROUNDS / 2]
}

/// The median of `ROUNDS` runs of `f` on a fresh `setup()`, the setup not timed.
fn timed<T>(mut setup: impl FnMut() -> T, mut f: impl FnMut(T)) -> Duration {
    let mut times: Vec<Duration> = (0..ROUNDS)
        .map(|_| {
            let input = setup();
            let at = Instant::now();
            f(input);
            at.elapsed()
        })
        .collect();
    times.sort();
    times[ROUNDS / 2]
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[test]
#[ignore = "a measure: run it by hand in a release build"]
fn snapshot_cost() -> TestResult {
    let dir = TempDir::new()?;
    let store = Store::seed(dir.path(), large()?)?;
    let live = Live::default();

    // A warm-up, so the first part timed is not the one that pays for cold caches.
    for _ in 0..20 {
        black_box(to_wire(store.snapshot(), &live));
    }
    let hud_clone = median(|| {
        black_box(store.state().clone());
    });
    let hud_clone_drop = timed(|| store.state().clone(), drop);
    let slice = median(|| {
        black_box(crate::domain::inbox_slice(store.state(), store.inbox()));
    });
    let facts = median(|| {
        black_box(crate::store::BatchFacts::of(store.state(), store.inbox()));
    });
    let snapshot = median(|| {
        black_box(store.snapshot());
    });
    let wire = timed(
        || store.snapshot(),
        |taken| {
            black_box(to_wire(taken, &live));
        },
    );
    let frame = to_wire(store.snapshot(), &live);
    let wire_state_clone = median(|| {
        black_box(frame.state.clone());
    });
    let frame_clone = median(|| {
        black_box(SnapshotFrame::clone(&frame));
    });
    let event = Event::Snapshot(Box::new(frame.clone()));
    let desktop_serialise = median(|| {
        black_box(serde_json::to_string(&event).ok());
    });
    let desktop = serde_json::to_string(&event)?;
    let remote_one = median(|| {
        let mut copy = SnapshotFrame::clone(&frame);
        for_remote(&mut copy);
        black_box(serde_json::to_string(&Event::Snapshot(Box::new(copy))).ok());
    });
    let mut remote_frame = frame.clone();
    for_remote(&mut remote_frame);
    let remote = serde_json::to_string(&Event::Snapshot(Box::new(remote_frame)))?;
    let state_bytes = serde_json::to_string(store.state())?.len();

    println!(
        "store: {ITEMS} Items, {} repos, hud JSON {state_bytes} bytes",
        REPOS.len()
    );
    println!("hud clone (P10 part):      {:8.3} ms", ms(hud_clone));
    println!("drop of that clone:        {:8.3} ms", ms(hud_clone_drop));
    println!("inbox slice:               {:8.3} ms", ms(slice));
    println!("batch facts:               {:8.3} ms", ms(facts));
    println!("store.snapshot():          {:8.3} ms", ms(snapshot));
    println!("to_wire (views + scrub):   {:8.3} ms", ms(wire));
    println!("wire state clone (floor):  {:8.3} ms", ms(wire_state_clone));
    println!("writer frame clone:        {:8.3} ms", ms(frame_clone));
    println!(
        "desktop serialise:         {:8.3} ms, {} bytes",
        ms(desktop_serialise),
        desktop.len()
    );
    println!(
        "remote clone+strip+ser:    {:8.3} ms per socket, {} bytes",
        ms(remote_one),
        remote.len()
    );
    let no_device = snapshot + wire + frame_clone + desktop_serialise;
    println!("publish, no paired device: {:8.3} ms", ms(no_device));
    println!(
        "publish, 2 paired sockets: {:8.3} ms",
        ms(no_device + remote_one * 2)
    );
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/snapshot_cost_line.json");
    fs::write(out, &desktop)?;
    Ok(())
}
