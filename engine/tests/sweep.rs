//! Bounded resources, Task 13: the sweep reads each machine and compares it with the record.
//! After an end path's clean up landed, the sweep finds no leftover on the machine: the engine
//! is served again on the same data folder, so its start and its helper's connect sweep the
//! machine as it is after the clean up. A planted record of an Item that left with no clean up
//! is the control: the same read lists it, so an empty list is the sweep's finding, not a read
//! that saw nothing.
//!
//! The end paths driven here through the fakes are the merge (the gate's Yes and Merge now on
//! the PRs board) and the skip of a running Worker. Every other end path of Task 3 is the
//! domain's (`rules/tests/end_paths.rs`: `clean_up::leftovers` is empty after each), and the
//! sweep's leftovers are those of `clean_up::leftovers` only.
//!
//! Unix only, as the other served engine tests.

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
#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/in_process.rs"]
mod in_process;

use std::fs;

use common::{Engine, START_ID, Site, fake, item};
use serde_json::{Value, json};
use testkit::proc::git;

/// The local machine's resources in `frame`, once the sweep read it.
fn local_resources(frame: &Value) -> Option<&Value> {
    frame["resources"]
        .as_array()?
        .first()
        .filter(|machine| machine["kind"] == "known")
}

/// Serves `site` again (a restart): its start and its helper's connect sweep the machine.
/// The local machine's resources, once read.
fn swept_again(site: &Site, fake: &testkit::github::FakeGithub, engine: Engine) -> Value {
    drop(engine);
    let mut again = in_process::serve(site, fake);
    let frame = again.until(|frame| local_resources(frame).is_some());
    local_resources(&frame).cloned().unwrap_or_default()
}

/// The history lines of Item `id` in `frame`.
fn history(frame: &Value, id: &str) -> Vec<String> {
    item(frame, id)["history"]
        .as_object()
        .map(|lines| {
            lines
                .values()
                .filter_map(|line| line.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn has_line(frame: &Value, id: &str, line: &str) -> bool {
    history(frame, id).iter().any(|held| held == line)
}

/// The real `git` on the site's `PATH`, which the helper's calls see.
fn git_on_path(site: &Site) {
    let real = std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|folder| folder.join("git"))
                .find(|git| git.is_file())
        })
        .unwrap();
    if !site.path("path/git").exists() {
        std::os::unix::fs::symlink(real, site.path("path/git")).unwrap();
    }
}

/// The clone `demo` as a git repository with one commit, and gh-21's worktree on
/// `worktree-gh-21` one commit past it, as `claude --bg --worktree gh-21` makes it; `git` on
/// the site's `PATH`, and the other clone a git repository too (the sweep lists the worktrees
/// of each clone of a repository with a setup). The worktree's head.
fn gh_21_worktree(site: &Site) -> String {
    let clone = site.clone_path("demo");
    git(&clone, &["init", "-q"]);
    fs::write(clone.join("README.md"), "demo\n").unwrap();
    git(&clone, &["add", "README.md"]);
    git(&clone, &["commit", "-qm", "base"]);
    let worktree = clone.join(".claude/worktrees/gh-21");
    git(
        &clone,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "worktree-gh-21",
            worktree.to_str().unwrap(),
        ],
    );
    fs::write(worktree.join("settings.ts"), "export {};\n").unwrap();
    git(&worktree, &["add", "settings.ts"]);
    git(&worktree, &["commit", "-qm", "settings"]);
    let head = git(&worktree, &["rev-parse", "HEAD"]).trim().to_owned();
    git_on_path(site);
    site.publishable();
    head
}

/// The fake GitHub of the PRs board, its limits reset far ahead.
fn prs_fake() -> testkit::github::FakeGithub {
    let fake = common::fake_of(&testkit::github::prs_fixtures_dir());
    let reset = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 120;
    for resource in [
        testkit::github::Resource::Core,
        testkit::github::Resource::Graphql,
        testkit::github::Resource::Search,
    ] {
        fake.set_reset(resource, reset).unwrap();
    }
    fake
}

/// The end path "the merge": acme-demo-21's Worker gh-21 (`done`, its job `job-gh-21`) pushed
/// `head` to PR #31, approved and mergeable; the gate's Yes and Merge now merge it and the
/// clean up removes its worktree. The engine once it landed.
fn merged(site: &Site, fake: &testkit::github::FakeGithub) -> Engine {
    let head = gh_21_worktree(site);
    fake.push_head("acme/demo", 31, &head).unwrap();
    fake.add_review("acme/demo", 31, "reviewer-a", "APPROVED")
        .unwrap();
    fake.set_mergeable("acme/demo", 31, "MERGEABLE").unwrap();
    let mut engine = in_process::serve(site, fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    engine.send(
        &json!({"type": "dev.apply", "req": "worker", "patch": {"items": {
        "acme-demo-21": {"worker": {"state": "done", "port": null, "id": "job-gh-21"}}}}}),
    );
    engine.current_once(|frame| item(frame, "acme-demo-21")["worker"]["state"] == "done");
    engine.yes(&settled, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", &head[..12], "1793534400006-answer-m");
    engine.until(|frame| has_line(frame, "acme-demo-21", "cleaned up gh-21"));
    engine
}

/// The end path "skip": acme-demo-17's Worker gh-17 runs (held on a permission) in its own
/// git worktree; the user's Skip stops it and the clean up removes the worktree. The engine
/// once it landed.
fn skipped(site: &Site, fake: &testkit::github::FakeGithub) -> Engine {
    site.publishable();
    let holding: Value =
        serde_json::from_str(include_str!("../../fixtures/claude/workers/gh-20.json")).unwrap();
    site.worker_as("gh-17", Some(&holding));
    site.rate_as(
        "acme-demo-17",
        Some(&json!({"mode": "ok", "rating": {"signals": {"size": "few",
            "clarity": "named", "novelty": "extend", "risk": "none", "tests": "present"},
            "questions": []}})),
    );
    let mut engine = in_process::serve(site, fake);
    engine.start_list(START_ID, &["acme/demo#17"]);
    let settled = engine.settled(START_ID);
    engine.yes(&settled, "1793534400005-answer-g");
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());
    assert!(
        site.clone_path("demo")
            .join(".claude/worktrees/gh-17")
            .exists(),
        "the Worker's worktree is made"
    );
    let id = "1793534400010-command-k";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "command", "type": "skip", "item": "acme-demo-17",
        "at": "2026-11-01T12:10:00.000Z", "doneAt": null, "note": null}}));
    engine.until(|frame| has_line(frame, "acme-demo-17", "cleaned up gh-17"));
    engine
}

/// The leftovers of the local machine's `resources`.
fn leftovers(resources: &Value) -> Vec<Value> {
    resources["leftovers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Review Focus 1 to 3's acceptance: after each end path the sweep finds nothing to remove on
/// the machine, while it lists the control's leftover read the same way.
#[test]
fn after_every_end_path_the_sweep_finds_nothing_to_remove() {
    type EndPath = fn(&Site, &testkit::github::FakeGithub) -> Engine;
    let paths: [(&str, EndPath, testkit::github::FakeGithub); 2] =
        [("merge", merged, prs_fake()), ("skip", skipped, fake())];
    for (path, end, fake) in paths {
        let site = Site::new();
        let engine = end(&site, &fake);

        let resources = swept_again(&site, &fake, engine);

        assert_eq!(
            leftovers(&resources),
            Vec::<Value>::new(),
            "{path}: {resources:#}"
        );
        assert!(
            resources["worktrees"].as_array().is_some_and(Vec::is_empty),
            "{path}: no worktree of Jarvis's is left: {resources:#}"
        );
        assert!(
            resources["unnamed"].as_array().is_some_and(Vec::is_empty),
            "{path}: {resources:#}"
        );
    }

    // The control: a record of an Item that left the state with no clean up, an hour old, and
    // its worktree still there, is a leftover with its worktree.
    let site = Site::new();
    let fake = prs_fake();
    gh_21_worktree(&site);
    let mut engine = in_process::serve(&site, &fake);
    let hour_ago = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        - 3_600_000;
    engine.send(
        &json!({"type": "dev.apply", "req": "logs", "patch": {"sessionLogs": [
        {"item": "acme-demo-99", "repo": "acme/demo", "name": "gh-21", "sessions": [],
         "madeAt": u64::try_from(hour_ago).unwrap()}]}}),
    );
    engine.reply_to("logs");
    let resources = swept_again(&site, &fake, engine);
    let listed = leftovers(&resources);
    assert_eq!(listed.len(), 1, "{resources:#}");
    assert_eq!(listed[0]["item"], "acme-demo-99");
    assert_eq!(listed[0]["name"], "gh-21");
    assert!(
        listed[0]["path"]
            .as_str()
            .is_some_and(|path| path.ends_with(".claude/worktrees/gh-21")),
        "{resources:#}"
    );
}
