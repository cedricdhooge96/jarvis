//! User-flow P4 Task 3 end to end: `flow.preview` (board 3.7, D22) on the real
//! `jarvis-engine serve` with the fake GitHub, the stub `gh` and the fake `claude` of `common`.
//! The preview reads the issue and walks the flow's verdicts (`flow::verdicts`, the rules' one
//! rule): it answers a reply only, with no commit, no rating and no other work. Unix only.

#![cfg(unix)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;

use common::{Engine, START_ID, Site, fake, item};
use serde_json::{Value, json};

/// The ratings the recorded board's Run makes before it settles.
const RATINGS: usize = 5;

/// Serves an engine against `fake` and settles the batch of [`START_ID`] at its gate.
fn settled(site: &Site, fake: &testkit::github::FakeGithub) -> Engine {
    let mut engine = Engine::serve(site, fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    assert_eq!(site.calls().len(), RATINGS);
    engine
}

fn preview(engine: &mut Engine, req: &str, repo: &str, flow: &str, reference: &str) -> Value {
    engine.send(
        &json!({"type": "flow.preview", "req": req, "repo": repo, "flow": flow,
        "ref": reference}),
    );
    engine.reply_to(req)
}

/// The verdict of the row `key` of a preview's result.
fn row<'a>(result: &'a Value, key: &str) -> &'a Value {
    result["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["key"] == key))
        .map_or(&Value::Null, |row| &row["verdict"])
}

/// D22: the preview walks a flow on a rated Item's issue with its rating; it commits nothing,
/// rates nothing and starts nothing; Quick task's switched-off steps say so.
#[test]
fn the_preview_runs_nothing_and_never_rates() {
    let site = Site::new();
    let fake = fake();
    let mut engine = settled(&site, &fake);
    let before = engine.current();
    assert!(
        item(&before, "acme-demo-17")["tier"].is_string(),
        "{before}"
    );

    let reply = preview(&mut engine, "p-1", "acme/demo", "quick-task", "#17");

    let result = &reply["result"];
    assert!(
        result["title"].as_str().unwrap().starts_with("#17 "),
        "{reply}"
    );
    assert_eq!(result["rows"].as_array().unwrap().len(), 16, "{reply}");
    assert_eq!(
        row(result, "claim"),
        &json!({"kind": "skipped", "why": "switched off"})
    );
    assert_eq!(
        row(result, "plan"),
        &json!({"kind": "skipped", "why": "switched off"})
    );
    assert_eq!(
        row(result, "merge"),
        &json!({"kind": "asksYou", "why": "your Yes"})
    );
    assert!(
        result["needsYou"]
            .as_array()
            .unwrap()
            .contains(&json!("Merge")),
        "{reply}"
    );
    assert_eq!(engine.current()["rev"], before["rev"], "no commit");
    assert_eq!(site.calls().len(), RATINGS, "no rating");
}

/// The preview's refusals: a repository not connected and a reference that is no issue are
/// `invalid`; a flow the repository does not have is `not_found`.
#[test]
fn a_preview_refuses_what_it_cannot_walk() {
    let site = Site::new();
    let fake = fake();
    let mut engine = settled(&site, &fake);

    let unconnected = preview(&mut engine, "p-1", "acme/web", "feature", "#1");
    let no_issue = preview(&mut engine, "p-2", "acme/demo", "feature", "the login page");
    let other_repo = preview(&mut engine, "p-3", "acme/demo", "feature", "acme/api#3");
    let no_flow = preview(&mut engine, "p-4", "acme/demo", "f9", "#17");

    assert_eq!(unconnected["error"]["code"], "invalid", "{unconnected}");
    assert_eq!(no_issue["error"]["code"], "invalid", "{no_issue}");
    assert_eq!(other_repo["error"]["code"], "invalid", "{other_repo}");
    assert_eq!(no_flow["error"]["code"], "not_found", "{no_flow}");
}
