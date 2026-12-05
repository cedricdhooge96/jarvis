//! Bounded resources (Task 10): a machine's build places bound how many builds run on it at
//! once. Six loose request Items with the fake `claude` reach READY close together on a machine
//! of two build places; the repository's check is a script that writes a line as each run
//! begins and ends, so the test reads how many ran at once.
//!
//! Unix only, as the other served engine tests.

#![cfg(unix)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;

use std::cell::Cell;
use std::fs;

use common::{Engine, Site, fake, item, test_setup};
use serde_json::{Value, json};

/// The Items' requests, one each.
const REQUESTS: usize = 6;

/// The most runs of the check `log` shows at once, and how many ended.
fn most_at_once(log: &str) -> (usize, usize) {
    let (mut now, mut most, mut ended) = (0usize, 0usize, 0usize);
    for line in log.lines() {
        match line.split_whitespace().next() {
            Some("begin") => {
                now += 1;
                most = most.max(now);
            }
            Some("end") => {
                now = now.saturating_sub(1);
                ended += 1;
            }
            _ => {}
        }
    }
    (most, ended)
}

/// Whether `frame` shows any Item held for a build place: its view's wait, or a line of
/// "What holds work now".
fn waits_for_a_build_place(frame: &Value) -> bool {
    let viewed = frame["itemViews"]
        .as_object()
        .is_some_and(|views| views.values().any(|view| view["waits"] == "buildPlace"));
    let held = frame["holds"].as_array().is_some_and(|holds| {
        holds.iter().any(|hold| {
            hold["wait"] == "buildPlace"
                && hold["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.starts_with("waits for a build place on "))
        })
    });
    viewed || held
}

/// Six Items whose Workers reach READY close together on a machine of two build places: never
/// more than two checks run at once, every Item's checks run and pass, and the HUD says why
/// the others wait (BUILD PLACE).
#[test]
fn n_items_that_reach_ready_together_never_pass_the_build_limit() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    let log = site.path("check-runs.log");
    let check = site.path("check.sh");
    // Only builtins and `/bin/sleep`: the host's `PATH` is the site's sandbox.
    testkit::proc::script(
        &check,
        &format!(
            "#!/bin/sh\necho \"begin $$\" >> '{log}'\n/bin/sleep 2\necho \"end $$\" >> '{log}'\n",
            log = log.display()
        ),
    );
    // Each Worker commits and ends its turn READY, as acme-demo-17's does.
    let worker: Value =
        serde_json::from_str(include_str!("../../fixtures/claude/workers/gh-17.json")).unwrap();
    for k in 1..=REQUESTS {
        site.worker_as(&format!("gh-demo-req-{k}"), Some(&worker));
    }
    let mut engine = Engine::serve(&site, &fake);
    let mut rows = test_setup();
    rows["checks"] = json!([format!("/bin/sh {}", check.display())]);
    engine.set_up(&rows);
    // The machine runs four agents at once and two builds.
    let mut local = engine.current()["hosts"][0].clone();
    local["settings"]["agentsAtOnce"] = json!(4);
    local["settings"]["buildsAtOnce"] = json!(2);
    engine.send(&json!({"type": "hosts.set", "req": "limits", "hosts": [
        {"name": local["name"], "kind": local["kind"], "settings": local["settings"]}]}));
    assert_eq!(engine.reply_to("limits")["ok"], true);
    assert_eq!(engine.current()["hosts"][0]["settings"]["buildsAtOnce"], 2);

    for k in 1..=REQUESTS {
        let request = format!("179353440001{k}-request-r{k}");
        engine.send(
            &json!({"type": "inbox.add", "req": request, "id": request, "doc": {
            "kind": "request", "type": "text", "repo": "acme/demo",
            "text": format!("Add export number {k}"), "attachments": [], "flow": "feature",
            "at": "2026-11-01T12:04:00.000Z", "doneAt": null, "note": null}}),
        );
        // Continue without an issue: a loose request Item that starts once rated.
        common::answer_draft(&mut engine, &request, false);
    }

    let held = Cell::new(false);
    let items: Vec<String> = (1..=REQUESTS)
        .map(|k| format!("acme-demo-req-{k}"))
        .collect();
    // How far the Items are: how many are in review, and how many check runs ended.
    let progress = |frame: &Value| {
        let in_review = items
            .iter()
            .filter(|id| item(frame, id)["class"] == "in-review")
            .count();
        let (_, ended) = most_at_once(&fs::read_to_string(&log).unwrap_or_default());
        (in_review, ended)
    };
    // Each step of progress is bounded by the harness's wait; the Workers' places free at the
    // agents poll's reads, so the whole takes a few polls.
    let mut seen = (0, 0);
    let done = loop {
        let frame = engine.until(|frame| {
            if waits_for_a_build_place(frame) {
                held.set(true);
            }
            progress(frame) != seen
        });
        seen = progress(&frame);
        if seen.0 == REQUESTS {
            break frame;
        }
    };

    let (most, ended) = most_at_once(&fs::read_to_string(&log).unwrap());
    assert_eq!(ended, REQUESTS, "every Item's checks ran");
    assert_eq!(most, 2, "never more than the two build places at once");
    assert!(held.get(), "an Item waited, and the HUD said BUILD PLACE");
    for id in &items {
        assert_eq!(item(&done, id)["class"], "in-review", "{id} finished");
    }
}
