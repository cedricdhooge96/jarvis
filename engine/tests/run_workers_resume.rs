//! A relaunch while Workers work (Plan 2A Task 14, D7, Done when 4): two `jarvis-engine serve`
//! processes, one after the other, on one data folder, the fake Workers living across them
//! (they are detached: a SIGKILL of the engine leaves them running). The second engine
//! resumes the `working` Run, reconciles each host's Workers against its agents list, reads
//! their tails, and follows them on. A new Run adopts a live row by its Worker's name and
//! clone (I12), never under the write guard. Every test plays the slow Workers of
//! `fixtures/claude-slow/workers/` (20 s turns, I7), copied into the site's
//! `FAKE_CLAUDE_FIXTURES`. Unix only.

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

use std::time::{Duration, Instant};

use common::{DevServer, Engine, START_ID, Site, WAIT, fake, item};
use serde_json::{Value, json};

/// `fixtures/claude-slow/workers/gh-17.json`: one 20 s turn that ends on `PR:` #171.
const SLOW_PR: &str = include_str!("../../fixtures/claude-slow/workers/gh-17.json");
/// `fixtures/claude-slow/workers/gh-api-req-1.json`: a chatty 20 s turn, then a `PR:` (#12)
/// on its resume.
const SLOW_CHATTY: &str = include_str!("../../fixtures/claude-slow/workers/gh-api-req-1.json");

/// acme/api#5's slow Worker: one 20 s turn that ends on `PR:` #51.
fn slow_api_pr() -> Value {
    json!({"turns": [{"delayMs": 20000,
        "text": "Made the change and its tests.\nREADY: 5f06c59"}]})
}

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Serves an engine (with `extra` flags), starts the batch with `agents_at_once` agents at
/// once, and answers its gate Yes: the Todo Items acme-demo-17 and acme-api-5 (default
/// ratings, no Question) start, as the agents at once allow.
fn past_the_gate(
    site: &Site,
    fake: &testkit::github::FakeGithub,
    agents_at_once: u8,
    extra: &[&str],
) -> Engine {
    let mut engine = Engine::serve_with(site, fake, extra);
    engine.start_with(START_ID, agents_at_once);
    let settled = engine.settled(START_ID);
    engine.yes(&settled, "1793534400005-answer-g");
    engine
}

fn has_worker_id(frame: &Value, id: &str) -> bool {
    item(frame, id)["worker"]["id"].is_string()
}

/// The fake's calls whose first argument after `claude` is `verb` (`agents`, `stop`), or
/// that pass `--bg`.
fn calls_of(site: &Site, verb: &str) -> Vec<Value> {
    site.all_calls()
        .into_iter()
        .filter(|call| {
            let argv = call["argv"].as_array().unwrap();
            argv.get(1).is_some_and(|arg| arg == verb) || argv.iter().any(|arg| arg == verb)
        })
        .collect()
}

/// The `--bg` calls the fake logged for the Worker `name`, starts and resumes alike.
fn bg_of(site: &Site, name: &str) -> Vec<Value> {
    site.bg_calls()
        .into_iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .unwrap()
                .windows(2)
                .any(|pair| pair[0] == "--name" && pair[1] == name)
        })
        .collect()
}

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

/// Plants a live background row named `name` under `clone` in the fake's list.
fn plant_row(site: &Site, id: &str, name: &str, clone: &std::path::Path) {
    testkit::workers::update_rows(site.claude_config(), |rows| {
        rows.push(json!({
            "id": id, "sessionId": format!("{id}-session"), "name": name, "cwd": clone,
            "kind": "background", "pid": null, "startedAt": 1_793_534_000_000_u64,
            "status": "idle", "state": "working"}));
    })
    .unwrap();
}

/// Waits until the fake's row of job `id` says its turn ended (`state: done`).
fn turn_ended(site: &Site, id: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let ended = testkit::workers::read_rows(site.claude_config())
            .unwrap()
            .iter()
            .any(|row| row["id"] == id && row["_ended"] == true);
        if ended {
            return;
        }
        assert!(Instant::now() < deadline, "the turn of {id} did not end");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Waits until the fake logged more than `after` `agents` calls, then a little for their
/// results to land.
fn agents_after(site: &Site, after: usize) {
    let deadline = Instant::now() + WAIT;
    while calls_of(site, "agents").len() <= after {
        assert!(Instant::now() < deadline, "no agents call in time");
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(2));
}

#[test]
fn under_the_guard_the_board_adopts_nothing_and_no_claude_call_runs() {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    // A live row under a scanned clone, as a Worker this engine did not start would be.
    plant_row(&site, "fake-skills1", "gh-17", &site.clone_path("demo"));

    let mut engine = past_the_gate(&site, &fake, 2, &["--write-guard"]);
    // U18: the Yes goes on, and the start is held as its "would start" line.
    let held = engine.until(|frame| item(frame, "acme-demo-17")["next"] == "would start gh-17");

    assert_eq!(item(&held, "acme-demo-17")["worker"], Value::Null);
    for verb in ["agents", "stop", "--bg"] {
        assert_eq!(calls_of(&site, verb), Vec::<Value>::new(), "{verb}");
    }
}

#[test]
fn a_relaunch_finds_the_live_workers_and_reads_their_pr_lines() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    site.worker_as("gh-5", Some(&slow_api_pr()));
    let mut first = past_the_gate(&site, &fake, 2, &[]);
    first.until(|frame| has_worker_id(frame, "acme-demo-17") && has_worker_id(frame, "acme-api-5"));
    drop(first);

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(|frame| {
        item(frame, "acme-demo-17")["class"] == "in-review"
            && item(frame, "acme-api-5")["class"] == "in-review"
    });

    // The fake opened a new PR (P1 Task 10): its number is the fake's next one.
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some()
    );
    assert!(item(&done, "acme-api-5")["pr"]["number"].as_u64().is_some());
    assert_eq!(site.bg_calls().len(), 2, "two --bg calls in all");
}

#[test]
fn a_kill_between_the_bg_and_its_commit_adopts_the_row() {
    let site = Site::new();
    let fake = fake();
    // The row shows at once, its sessionId 5 s later: the start waits for it.
    let mut slow_row = fixture(SLOW_PR);
    slow_row["mode"] = json!("slow-row");
    site.worker_as("gh-17", Some(&slow_row));
    let first = past_the_gate(&site, &fake, 1, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "no --bg in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Killed after the `--bg` and before its `Started` commit.
    drop(first);

    let mut second = Engine::serve(&site, &fake);
    let adopted = second.until(|frame| has_worker_id(frame, "acme-demo-17"));

    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
    let row = testkit::workers::read_rows(site.claude_config()).unwrap();
    assert_eq!(item(&adopted, "acme-demo-17")["worker"]["id"], row[0]["id"]);
}

/// A Worker whose `--bg` ran before the engine died, and whose turn ended before the
/// relaunch, is the orphan start's own row: adopted, its `PR:` read, never started twice.
#[test]
fn an_orphan_whose_turn_ended_before_the_relaunch_is_adopted_and_its_pr_read() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    // The row shows at once, its sessionId 5 s later; the turn ends half a second after.
    site.worker_as(
        "gh-17",
        Some(&json!({"mode": "slow-row", "turns": [{"delayMs": 500,
            "text": "Made it.\nREADY: 5f06c59"}]})),
    );
    let first = past_the_gate(&site, &fake, 1, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "no --bg in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Killed after the `--bg` and before its `Started` commit.
    drop(first);
    let id = testkit::workers::read_rows(site.claude_config()).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    turn_ended(&site, &id);

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], id.as_str());
    // The fake opened a new PR (P1 Task 10): its number is the fake's next one.
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some()
    );
}

/// Sends `signal` (`STOP`, `KILL`) to `pid`.
fn signal(pid: u32, signal: &str) {
    let sent = std::process::Command::new("kill")
        .args([&format!("-{signal}"), &pid.to_string()])
        .status()
        .unwrap();
    assert!(sent.success(), "kill -{signal} {pid}");
}

/// The local host's helper: the served engine's one child.
fn helper_of(engine: &Engine) -> u32 {
    let parent = engine.child.as_ref().unwrap().id();
    let out = std::process::Command::new("pgrep")
        .args(["-P", &parent.to_string()])
        .output()
        .unwrap();
    let children: Vec<u32> = String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .map(|pid| pid.parse().unwrap())
        .collect();
    assert_eq!(children.len(), 1, "one helper: {children:?}");
    children[0]
}

/// A host lost after the start's `--bg` ran, while the Worker's turn ended: the start's
/// retry adopts the Worker's own row (its turn ended) and reads its `PR:`; one `--bg`.
#[test]
fn a_host_lost_after_the_bg_adopts_the_ended_row_on_the_retry() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    // The row shows at once, its sessionId 5 s later; the turn ends half a second after.
    site.worker_as(
        "gh-17",
        Some(&json!({"mode": "slow-row", "turns": [{"delayMs": 500,
            "text": "Made it.\nREADY: 5f06c59"}]})),
    );
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "no --bg in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    // The helper holds the start's row wait while the turn ends, then goes.
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    let id = testkit::workers::read_rows(site.claude_config()).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    turn_ended(&site, &id);
    signal(helper, "KILL");
    let done = engine.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], id.as_str());
    // The fake opened a new PR (P1 Task 10): its number is the fake's next one.
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some()
    );
}

#[test]
fn the_same_tail_after_a_restart_changes_nothing() {
    let site = Site::new();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(&json!({"turns": [{"delayMs": 500,
            "text": "QUESTION: Which schema? | recommended: the new one"}]})),
    );
    let mut first = past_the_gate(&site, &fake, 1, &[]);
    let asked = first.until(|frame| item(frame, "acme-demo-17")["worker"]["state"] == "blocked");
    drop(first);
    let questions = asked["state"]["questions"].clone();
    let lines = history(&asked, "acme-demo-17");

    let calls = calls_of(&site, "agents").len();
    let mut second = Engine::serve(&site, &fake);
    // The reconcile's list and the tail read it asks for.
    agents_after(&site, calls + 1);
    let now = second.current();

    assert_eq!(
        now["state"]["questions"], questions,
        "no Question asked again"
    );
    assert_eq!(history(&now, "acme-demo-17"), lines);
    assert_eq!(item(&now, "acme-demo-17")["worker"]["state"], "blocked");
}

/// Closes batch `b1` with the `batchSettings` doc `id` and reads up to the snapshot where it is
/// closed.
fn close_b1(engine: &mut Engine, id: &str) -> Value {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id,
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));
    engine.until(|frame| frame["state"]["workspace"]["batches"]["b1"]["state"] == "closed")
}

/// The open loose start card of `item` in `frame` (`<item>-start-<k>`, D5): its id and itself.
fn loose_card<'a>(frame: &'a Value, item: &str) -> Option<(&'a String, &'a Value)> {
    let prefix = format!("{item}-start-");
    frame["state"]["questions"]
        .as_object()?
        .iter()
        .find(|(id, question)| id.starts_with(&prefix) && question["kind"] == "start")
}

/// Waits for the loose start card of `item`, checks its one row, and answers it Start with the
/// answer doc `id`; returns the snapshot that asked it. It reads the current snapshot: the card
/// can already be in a frame the caller read, and an engine with nothing else to change
/// publishes no next one before its minute's poll (hosted CI, run 46241010973).
fn start_loose(engine: &mut Engine, item: &str, id: &str) -> Value {
    let asked = engine.current_once(|frame| loose_card(frame, item).is_some());
    let (card, question) = loose_card(&asked, item).unwrap();
    assert_eq!(question["batch"], Value::Null);
    assert_eq!(question["item"], item);
    assert_eq!(question["rows"].as_array().map(Vec::len), Some(1));
    assert_eq!(question["rows"][0]["item"], item);
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": card, "questionAskedAt": question["askedAt"],
        "answer": "Start", "attachments": [], "at": "2026-11-01T12:08:00.000Z",
        "doneAt": null, "note": null}}));
    asked
}

/// R16 (was `stop_then_a_new_run_adopts_the_live_workers`): a close keeps the batch's live
/// Workers: each goes on as loose work, with no start card, no rating again and no second
/// `--bg`, and its result line is read. Its push and PR are checked by
/// `a_closed_batchs_running_item_pushes_and_opens_its_pr_as_loose_work`.
#[test]
fn a_closed_batchs_live_workers_go_on_as_loose_work() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    site.worker_as("gh-5", Some(&slow_api_pr()));
    let mut engine = past_the_gate(&site, &fake, 2, &[]);
    let started = engine
        .until(|frame| has_worker_id(frame, "acme-demo-17") && has_worker_id(frame, "acme-api-5"));
    let ids = (
        item(&started, "acme-demo-17")["worker"]["id"].clone(),
        item(&started, "acme-api-5")["worker"]["id"].clone(),
    );
    let ratings = calls_of(&site, "-p").len();

    let closed = close_b1(&mut engine, "1793534400006-batchSettings-c");

    for (id, worker) in [("acme-demo-17", &ids.0), ("acme-api-5", &ids.1)] {
        assert_eq!(item(&closed, id)["batch"], Value::Null, "{id} is loose");
        assert_eq!(&item(&closed, id)["worker"]["id"], worker, "{id}");
        assert!(loose_card(&closed, id).is_none(), "{id} asks no card");
    }
    let ready = |frame: &Value, id: &str| {
        history(frame, id)
            .iter()
            .any(|line| line.starts_with("ready at "))
    };
    let done = engine.until(|frame| ready(frame, "acme-demo-17") && ready(frame, "acme-api-5"));
    for (id, worker) in [("acme-demo-17", &ids.0), ("acme-api-5", &ids.1)] {
        assert_eq!(&item(&done, id)["worker"]["id"], worker, "{id}");
        assert!(loose_card(&done, id).is_none(), "{id} asks no card");
    }
    let rated_again: Vec<String> = calls_of(&site, "-p")
        .iter()
        .skip(ratings)
        .filter(|call| common::is_rating(call))
        .map(common::item_of)
        .filter(|id| id == "acme-demo-17" || id == "acme-api-5")
        .collect();
    assert_eq!(
        rated_again,
        Vec::<String>::new(),
        "no live Item rated again"
    );
    assert_eq!(site.bg_calls().len(), 2, "no --bg for the loose Workers");
}

/// R16, R18: a running Item of a closed batch goes on as loose work to its PR: its Worker's
/// `READY:` is checked, its branch pushed and its PR opened, with no card and no second `--bg`.
/// The close makes the board's other Items loose too: acme/demo#13 and #21, which the batch
/// held `blocked`, stay `blocked` over the loose group's list read and are never rated (Ruling
/// R36; before it, their rating's `501` from the fake backed every GraphQL read off past
/// [`WAIT`], Task 4c).
#[test]
fn a_closed_batchs_running_item_pushes_and_opens_its_pr_as_loose_work() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let started = engine.until(|frame| has_worker_id(frame, "acme-demo-17"));
    let id = item(&started, "acme-demo-17")["worker"]["id"].clone();

    let closed = close_b1(&mut engine, "1793534400006-batchSettings-c");
    assert_eq!(item(&closed, "acme-demo-17")["batch"], Value::Null);

    let done = engine.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some(),
        "the PR opened"
    );
    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], id);
    assert!(loose_card(&done, "acme-demo-17").is_none(), "no card");
    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg");
    for blocked in ["acme-demo-13", "acme-demo-21"] {
        assert_eq!(item(&done, blocked)["class"], "blocked", "{blocked}");
        assert!(
            loose_card(&done, blocked).is_none(),
            "{blocked} asks no card"
        );
    }
    let rated: Vec<String> = calls_of(&site, "-p")
        .iter()
        .filter(|call| common::is_rating(call))
        .map(common::item_of)
        .filter(|id| id == "acme-demo-13" || id == "acme-demo-21")
        .collect();
    assert_eq!(rated, Vec::<String>::new(), "no blocked Item rated");
}

/// R12, Ruling I-8 (was `a_stop_mid_start_then_a_new_run_adopts_the_row_the_start_made`): a
/// close while gh-17's start is in flight (its `--bg` ran, its row not yet listed: `late-row`)
/// takes the start back: the Item is loose and held for the user's Yes, with no Worker. Its
/// loose start card's Start adopts the row that start made: one `--bg` for the Item.
#[test]
fn a_close_mid_start_then_the_loose_yes_adopts_the_row_the_start_made() {
    a_close_mid_start_then_the_loose_yes(false);
}

/// The same with an engine restart between the close and the Yes (was
/// `a_stop_mid_start_then_a_restart_and_a_new_run_adopts_the_row_the_start_made`): the store
/// keeps the hold and the card, and the restart adopts nothing before the Yes.
#[test]
fn a_close_mid_start_then_a_restart_and_the_loose_yes_adopts_the_row_the_start_made() {
    a_close_mid_start_then_the_loose_yes(true);
}

/// Issue #39 point 1 on a close (was `a_stop_mid_start_then_an_ended_turn_is_the_new_runs_start`):
/// a close between gh-17's `--bg` and its `Started` (`slow-row`: its row lists at once, its
/// sessionId 5 s later), and the Worker nothing follows ends its turn with a `QUESTION:`. The
/// loose card's Start is an orphan's start: it adopts that row whatever its turn, its tail is
/// read through the result rules, and the Question is asked. One `--bg` across both.
#[test]
fn a_close_mid_start_then_an_ended_turn_is_the_loose_yess_start() {
    let site = Site::new();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(&json!({"mode": "slow-row", "turns": [{"delayMs": 500,
            "text": "QUESTION: Which schema? | recommended: the new one"}]})),
    );
    site.worker_as("gh-5", Some(&slow_api_pr()));
    let mut engine = past_the_gate(&site, &fake, 2, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "gh-17's --bg never ran");
        std::thread::sleep(Duration::from_millis(100));
    }

    let closed = close_b1(&mut engine, "1793534400006-batchSettings-c");

    assert_eq!(item(&closed, "acme-demo-17")["worker"], Value::Null);
    let row = testkit::workers::read_rows(site.claude_config())
        .unwrap()
        .into_iter()
        .find(|row| row["name"] == "gh-17")
        .expect("the aborted start's row");
    let id = row["id"].as_str().unwrap().to_owned();
    turn_ended(&site, &id);

    let held = start_loose(&mut engine, "acme-demo-17", "1793534400008-answer-l");
    assert_eq!(
        item(&held, "acme-demo-17")["worker"],
        Value::Null,
        "nothing before the Yes"
    );
    assert_eq!(item(&held, "acme-demo-17")["next"], "waits for your Yes");
    let asked = engine.until(|frame| {
        frame["state"]["questions"]
            .as_object()
            .is_some_and(|questions| {
                questions
                    .values()
                    .any(|q| q["item"] == "acme-demo-17" && q["kind"] == "text")
            })
    });
    assert_eq!(item(&asked, "acme-demo-17")["worker"]["id"], json!(id));
    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg across both");
}

fn a_close_mid_start_then_the_loose_yes(restart: bool) {
    let site = Site::new();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(&json!({"mode": "late-row", "turns": [{"delayMs": 120_000,
            "text": "READY: 5f06c59"}]})),
    );
    site.worker_as("gh-5", Some(&slow_api_pr()));
    let mut engine = past_the_gate(&site, &fake, 2, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "gh-17's --bg never ran");
        std::thread::sleep(Duration::from_millis(100));
    }

    let closed = close_b1(&mut engine, "1793534400006-batchSettings-c");

    assert_eq!(item(&closed, "acme-demo-17")["worker"], Value::Null);
    assert_eq!(item(&closed, "acme-demo-17")["batch"], Value::Null);
    assert!(
        history(&closed, "acme-demo-17")
            .contains(&"the stop took back the start of gh-17".to_owned()),
        "{:?}",
        history(&closed, "acme-demo-17")
    );
    // The aborted start's row lists.
    let deadline = Instant::now() + WAIT;
    let row = loop {
        let rows = testkit::workers::read_rows(site.claude_config()).unwrap();
        if let Some(row) = rows.into_iter().find(|row| row["name"] == "gh-17") {
            break row;
        }
        assert!(Instant::now() < deadline, "gh-17's row never listed");
        std::thread::sleep(Duration::from_millis(200));
    };
    if restart {
        drop(engine);
        engine = Engine::serve(&site, &fake);
        let restarted = engine.current_once(|frame| loose_card(frame, "acme-demo-17").is_some());
        assert_eq!(
            item(&restarted, "acme-demo-17")["worker"],
            Value::Null,
            "the restart adopts nothing before the Yes"
        );
    }

    let held = start_loose(&mut engine, "acme-demo-17", "1793534400008-answer-l");
    assert_eq!(item(&held, "acme-demo-17")["next"], "waits for your Yes");
    let adopted = engine.until(|frame| has_worker_id(frame, "acme-demo-17"));
    let worker = &item(&adopted, "acme-demo-17")["worker"];
    assert_eq!(worker["id"], row["id"], "the Yes's start adopts the row");
    assert_eq!(worker["state"], "working");
    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg across the close");
}

/// I12: a new Run adopts a live row it did not start, by its Worker's
/// name and its cwd under the Item's clone: no rating and no `--bg` for that Item.
#[test]
fn a_new_run_adopts_a_live_row_it_did_not_start() {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-5", Some(&slow_api_pr()));
    plant_row(&site, "fake-skills1", "gh-17", &site.clone_path("demo"));
    // Another clone's gh-17 is not acme/demo#17's.
    plant_row(&site, "fake-other1", "gh-5", &site.clone_path("demo"));

    let mut engine = Engine::serve(&site, &fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    let worker = &item(&settled, "acme-demo-17")["worker"];
    assert_eq!(worker["id"], "fake-skills1");
    assert_eq!(worker["state"], "working");
    assert_eq!(item(&settled, "acme-api-5")["worker"], Value::Null);
    let rated: Vec<String> = calls_of(&site, "-p").iter().map(common::item_of).collect();
    assert!(!rated.contains(&"acme-demo-17".to_owned()), "{rated:?}");
    assert!(rated.contains(&"acme-api-5".to_owned()), "{rated:?}");
    engine.yes(&settled, "1793534400005-answer-g");
    engine.until(|frame| has_worker_id(frame, "acme-api-5"));
    assert_eq!(bg_of(&site, "gh-17"), Vec::<Value>::new());
    assert_eq!(bg_of(&site, "gh-5").len(), 1);
}

/// An earlier Run's finished Worker (a live process whose turn ended, its row never
/// removed, D12) is no Worker of this Run: it is not adopted, so its old last line is never
/// acted on, and the Item is rated and starts as any other (Task 14 review).
#[test]
fn an_ended_row_of_an_earlier_run_is_not_adopted_and_the_item_starts() {
    // claude 2.1.317's words for an ended turn.
    an_ended_row_is_not_adopted("done");
}

/// claude 2.1.318 shows an ended turn `blocked`/`idle` with no word: its tail, with no
/// pending call, tells it from a held call, at the board step and at the start's one rule.
#[test]
fn a_2_1_318_ended_row_of_an_earlier_run_is_not_adopted_and_the_item_starts() {
    an_ended_row_is_not_adopted("blocked");
}

fn an_ended_row_is_not_adopted(state: &str) {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    let worktree = site.clone_path("demo").join(".claude/worktrees/gh-17");
    testkit::workers::update_rows(site.claude_config(), |rows| {
        rows.push(json!({
            "id": "fake-ended1", "sessionId": "fake-ended1-session", "name": "gh-17",
            "cwd": worktree, "kind": "background", "pid": 4_194_304,
            "startedAt": 1_793_534_000_000_u64, "status": "idle", "state": state}));
    })
    .unwrap();
    // Its transcript: an ended turn with an old `PR:` line and no pending call.
    let transcript =
        testkit::workers::transcript_path(site.claude_config(), &worktree, "fake-ended1-session");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(
        &transcript,
        format!(
            "{}\n",
            json!({"type": "assistant", "sessionId": "fake-ended1-session",
                "message": {"role": "assistant", "content": [{"type": "text",
                    "text": "READY: 5f06c59"}]}})
        ),
    )
    .unwrap();

    let mut engine = Engine::serve(&site, &fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    assert_eq!(item(&settled, "acme-demo-17")["worker"], Value::Null);
    assert_eq!(item(&settled, "acme-demo-17")["class"], "todo");
    let rated: Vec<String> = calls_of(&site, "-p").iter().map(common::item_of).collect();
    assert!(rated.contains(&"acme-demo-17".to_owned()), "{rated:?}");

    engine.yes(&settled, "1793534400005-answer-g");
    let started = engine.until(|frame| has_worker_id(frame, "acme-demo-17"));
    assert_ne!(
        item(&started, "acme-demo-17")["worker"]["id"],
        "fake-ended1"
    );
    assert_eq!(
        bg_of(&site, "gh-17").len(),
        1,
        "the one rule left the ended row"
    );
}

#[test]
fn a_relaunch_resumes_a_worker_that_ended_with_no_line_once() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_CHATTY)));
    let mut first = past_the_gate(&site, &fake, 1, &[]);
    let started = first.until(|frame| has_worker_id(frame, "acme-demo-17"));
    let worker = item(&started, "acme-demo-17")["worker"].clone();
    drop(first);
    // The chatty turn ends while no engine runs.
    turn_ended(&site, worker["id"].as_str().unwrap());

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    let resumes: Vec<Value> = site
        .bg_calls()
        .into_iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .unwrap()
                .iter()
                .any(|arg| arg == "--resume")
        })
        .collect();
    assert_eq!(resumes.len(), 1, "resumed once: {resumes:?}");
    assert_eq!(resumes[0]["stdin"], "continue");
    // The fake opened a new PR (P1 Task 10): its number is the fake's next one.
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some()
    );
    assert!(history(&done, "acme-demo-17").contains(&"resumed gh-17".to_owned()));
}

/// Task 15 (Ruling 2A-P9): the dev server the engine started dies with its helper, so the
/// relaunch's reconcile of a repository with a live Worker starts it again.
#[test]
fn a_relaunch_starts_the_dev_server_again_for_a_live_workers_repository() {
    let site = Site::new();
    let fake = fake();
    let dev = DevServer::new(&site);
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    let mut first = Engine::serve(&site, &fake);
    first.set_up(&dev.setup("server.mjs"));
    first.start_with(START_ID, 1);
    let settled = first.settled(START_ID);
    first.yes(&settled, "1793534400005-answer-g");
    let started = first.until(|frame| has_worker_id(frame, "acme-demo-17"));
    assert_eq!(
        item(&started, "acme-demo-17")["worker"]["port"],
        dev.worker_ports
    );
    let served = dev.started(1);
    drop(first);
    // The killed engine's helper saw its stdin end and stopped the server.
    let deadline = Instant::now() + WAIT;
    while !testkit::proc::gone(served[0]) {
        assert!(
            Instant::now() < deadline,
            "the first server outlived its helper"
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    let mut second = Engine::serve(&site, &fake);
    let again = dev.started(2);

    assert_eq!(again.len(), 2, "{again:?}");
    let deadline = Instant::now() + WAIT;
    while !dev.listens() {
        assert!(
            Instant::now() < deadline,
            "the second server does not listen"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let now = second.current();
    assert_eq!(
        item(&now, "acme-demo-17")["worker"]["port"],
        dev.worker_ports
    );
    assert_eq!(
        bg_of(&site, "gh-17").len(),
        1,
        "the Worker was not started again"
    );
}

// Fix round 3: a resume's one rule is bound by its `since`, a lost host's retry finds its
// `--bg`'s row by id.

/// Now, in epoch milliseconds.
fn now_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// The Worker's own earlier row `id` named `name` under `clone`, started an hour ago: live,
/// its turn ended (`idle`/`blocked`, no word) on a `PR:` line (#99) in its transcript.
fn plant_old_ended_row(site: &Site, id: &str, name: &str, clone: &std::path::Path) {
    let session = format!("{id}-session");
    testkit::workers::update_rows(site.claude_config(), |rows| {
        rows.push(json!({
            "id": id, "sessionId": session, "name": name, "cwd": clone,
            "kind": "background", "pid": null, "startedAt": now_ms() - 3_600_000,
            "status": "idle", "state": "blocked"}));
    })
    .unwrap();
    let path = testkit::workers::transcript_path(site.claude_config(), clone, &session);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let entry = json!({"type": "assistant", "isSidechain": false, "uuid": "u1",
        "message": {"role": "assistant", "content": [
            {"type": "text", "text": "Done earlier.\nREADY: 5f06c59"}]}});
    std::fs::write(&path, format!("{entry}\n")).unwrap();
}

/// The resume once an engine death left in `worker.pending` (stamped `since` now) adopts no
/// row of the Worker's name that started before it: the Worker's own earlier ended row
/// (live, its old `PR:` line in its tail) is left, and the stored session goes on (a copy).
#[test]
fn a_resume_after_an_engine_death_adopts_no_row_from_before_it() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(
            &json!({"turns": [{"delayMs": 20000, "text": "Reading the issue."}],
            "onResume": [{"delayMs": 500,
                "text": "Made it.\nREADY: 5f06c59"}]}),
        ),
    );
    let mut first = past_the_gate(&site, &fake, 1, &[]);
    let started = first.until(|frame| has_worker_id(frame, "acme-demo-17"));
    let worker = item(&started, "acme-demo-17")["worker"].clone();
    let (id, session) = (
        worker["id"].as_str().unwrap().to_owned(),
        worker["sessionId"].as_str().unwrap().to_owned(),
    );
    drop(first);
    // As if the engine died after it committed the resume once, with the row stopped.
    site.config.kill_all();
    testkit::workers::update_rows(site.claude_config(), |rows| {
        let row = rows
            .iter_mut()
            .find(|row| row["id"] == id.as_str())
            .unwrap();
        row["pid"] = Value::Null;
        row["status"] = Value::Null;
        row["state"] = json!("stopped");
        row["cwd"] = row["_home"].clone();
        row["_stopped"] = json!(true);
    })
    .unwrap();
    plant_old_ended_row(&site, "fake-earlier1", "gh-17", &site.clone_path("demo"));
    let path = site.path("data/store.json");
    let mut file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let stored = &mut file["hud"]["items"]["acme-demo-17"]["worker"];
    stored["resumed"] = json!(true);
    stored["pending"] = json!({"type": "resume", "sessionId": session,
        "text": "continue", "since": now_ms()});
    std::fs::write(&path, file.to_string()).unwrap();

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    let it = item(&done, "acme-demo-17");
    // The stored session goes on as a named copy (P1 Task 8: every resume is one), never the
    // earlier row.
    assert_ne!(it["worker"]["id"], "fake-earlier1", "the earlier row");
    assert_ne!(
        it["worker"]["id"],
        id.as_str(),
        "the stored session went on as a copy"
    );
    // The engine opened the PR of the stored session's `READY:` (P1 Task 10).
    assert!(it["pr"]["number"].as_u64().is_some());
}

/// A host lost after the `--bg` printed its id: the retry finds that id's row exactly, before
/// any time rule (here a host clock far behind the engine's, which would hide the row from
/// the name rules and run a second `--bg`).
#[test]
fn a_host_lost_after_the_bg_printed_its_id_finds_that_row_on_the_retry() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    // The row shows at once, its sessionId 5 s later; the turn ends half a second after.
    site.worker_as(
        "gh-17",
        Some(&json!({"mode": "slow-row", "turns": [{"delayMs": 500,
            "text": "Made it.\nREADY: 5f06c59"}]})),
    );
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "no --bg in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    // The `--bg` printed its id: the start is in its row wait (an agents list after it).
    let before = calls_of(&site, "agents").len();
    while calls_of(&site, "agents").len() <= before {
        assert!(Instant::now() < deadline, "no row wait in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    let id = testkit::workers::read_rows(site.claude_config()).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // The host's clock reads two hours behind: the row's startedAt is before the Run began.
    testkit::workers::update_rows(site.claude_config(), |rows| {
        let row = rows
            .iter_mut()
            .find(|row| row["id"] == id.as_str())
            .unwrap();
        row["startedAt"] = json!(now_ms() - 7_200_000);
    })
    .unwrap();
    signal(helper, "KILL");
    let done = engine.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], id.as_str());
    // The fake opened a new PR (P1 Task 10): its number is the fake's next one.
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some()
    );
}

/// Fix round 3 re-review: the retry knows the id its `--bg` printed, but no row of it is
/// listed (a lagging list): it reads again until `ROW_WAIT`, then fails with why; never a
/// second `--bg` beside a Worker that may be running.
#[test]
fn a_host_lost_after_the_bg_printed_its_id_with_no_row_listed_fails_with_no_second_bg() {
    let site = Site::new();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(&json!({"mode": "slow-row", "turns": [{"delayMs": 500,
            "text": "Made it.\nREADY: 5f06c59"}]})),
    );
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").is_empty() {
        assert!(Instant::now() < deadline, "no --bg in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    let before = calls_of(&site, "agents").len();
    while calls_of(&site, "agents").len() <= before {
        assert!(Instant::now() < deadline, "no row wait in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    // The list lags: the printed id's row is not listed.
    testkit::workers::update_rows(site.claude_config(), Vec::clear).unwrap();
    signal(helper, "KILL");
    let done = engine.until(|frame| item(frame, "acme-demo-17")["class"] == "blocked");

    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
    let next = item(&done, "acme-demo-17")["next"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(next.contains("did not show"), "{next}");
}

// Plan 2B Task 5 (Review Focus 2): the engine dies inside a relay; a host lost after the
// relay's copy printed its id.

/// `fixtures/claude/workers/gh-20.json` (played by gh-17): a turn held on a Bash call, and an
/// Allow's reply that ends on `READY:`.
fn holding(mode: Option<&str>) -> Value {
    let mut fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/claude/workers/gh-20.json")).unwrap();
    if let Some(mode) = mode {
        fixture["mode"] = json!(mode);
    }
    fixture
}

/// The `--resume` calls of gh-17 the fake logged: one agent at once is no Max starts 1, so
/// acme-api-5's Worker starts once gh-17's slot frees, and its resume once is not gh-17's.
fn resumes(site: &Site) -> Vec<Value> {
    site.bg_calls()
        .into_iter()
        .filter(|call| {
            let argv = call["argv"].as_array().unwrap();
            argv.iter().any(|arg| arg == "--resume")
                && argv
                    .windows(2)
                    .any(|pair| pair[0] == "--name" && pair[1] == "gh-17")
        })
        .collect()
}

/// Waits until `seen` holds for the fake's log.
fn logged_until(site: &Site, seen: impl Fn(&Site) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !seen(site) {
        assert!(Instant::now() < deadline, "not logged in time");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// acme-demo-17's Worker held on its call, and the user's Allow of it sent.
fn allowed(site: &Site, fake: &testkit::github::FakeGithub, mode: Option<&str>) -> Engine {
    site.worker_as("gh-17", Some(&holding(mode)));
    let mut engine = past_the_gate(site, fake, 1, &[]);
    let asked = engine.until(|frame| {
        frame["state"]["questions"]
            .as_object()
            .unwrap()
            .values()
            .any(|q| q["kind"] == "permission")
    });
    let (question, q) = asked["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, q)| q["kind"] == "permission")
        .unwrap();
    let id = "1793534400007-approval-p";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "approval", "question": question, "questionAskedAt": q["askedAt"],
        "decision": "allow", "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));
    engine
}

/// Whether acme-demo-17 reached the publish step in `frame`: its Worker's `READY:` after the
/// relay, with no Check and no dev server set (user-flow P1 Ruling R28: no `qa-serve:`, so the
/// relay's resume is the only one).
fn at_publish(frame: &Value) -> bool {
    item(frame, "acme-demo-17")["step"] == "publish"
}

/// The engine died right after it committed the relay (the doc taken, `worker.pending` the
/// stop and the Allow's resume), before the stop ran or between it and the resume: the
/// second engine hands the pending work out once (a stop again is harmless), and the log
/// holds one `--resume`.
#[test]
fn a_kill_between_the_relays_stop_and_resume_runs_it_once() {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-17", Some(&holding(None)));
    let mut first = past_the_gate(&site, &fake, 1, &[]);
    let asked = first.until(|frame| {
        frame["state"]["questions"]
            .as_object()
            .unwrap()
            .values()
            .any(|q| q["kind"] == "permission")
    });
    let worker = item(&asked, "acme-demo-17")["worker"].clone();
    drop(first);
    // The store as the relay's commit left it.
    let path = site.path("data/store.json");
    let mut file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let stored = &mut file["hud"]["items"]["acme-demo-17"]["worker"];
    stored["state"] = json!("working");
    stored["delivered"] = json!(true);
    stored["pending"] = json!({"type": "resume", "stop": worker["id"],
        "sessionId": worker["sessionId"],
        "text": "The user approved on the HUD exactly this call: npm install --save-exact left-pad. Run it now, then continue your task.",
        "since": now_ms(), "rule": "Bash(npm install --save-exact left-pad)"});
    std::fs::write(&path, file.to_string()).unwrap();

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(at_publish);

    assert_eq!(
        resumes(&site).len(),
        1,
        "one --resume: {:#?}",
        resumes(&site)
    );
    let resume = &resumes(&site)[0];
    assert!(
        resume["argv"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg == "--allowedTools"),
        "the Allow's rule: {resume}"
    );
    assert!(
        !calls_of(&site, "stop").is_empty(),
        "the held row was stopped first"
    );
    let it = item(&done, "acme-demo-17");
    assert_ne!(it["worker"]["id"], worker["id"], "the copy is followed");
    assert!(it["worker"]["pending"].is_null());
}

#[test]
fn a_kill_after_the_copy_printed_its_id_adopts_it() {
    let site = Site::new();
    let fake = fake();
    let mut engine = allowed(&site, &fake, None);
    let stored = engine.until(|frame| item(frame, "acme-demo-17")["worker"]["pending"].is_object());
    let stored = item(&stored, "acme-demo-17")["worker"]["id"].clone();
    logged_until(&site, |site| !resumes(site).is_empty());
    // The engine dies before the copy's `Resumed` lands.
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    drop(engine);
    signal(helper, "KILL");
    let copy = resumes(&site)[0]["pid"].clone();
    assert!(!copy.is_null());

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(at_publish);

    assert_eq!(
        resumes(&site).len(),
        1,
        "no second --resume: {:#?}",
        resumes(&site)
    );
    // The copy's turn end stops its session (bounded resources, Task 12), so "not stopped" is
    // no row state any more: the Worker's id is the copy's, not the stored row's, and is the
    // one gh-17 row besides the stored one.
    let worker = item(&done, "acme-demo-17")["worker"]["id"].clone();
    assert_ne!(worker, stored, "the copy is adopted, not the stored row");
    let rows = testkit::workers::read_rows(site.claude_config()).unwrap();
    let copies: Vec<&Value> = rows
        .iter()
        .filter(|row| row["name"] == "gh-17" && row["id"] != stored)
        .collect();
    assert_eq!(copies.len(), 1, "{rows:#?}");
    assert_eq!(copies[0]["id"], worker, "{rows:#?}");
}

/// Ruling P5-R53: a host lost right after a first hand-out's `--resume` ran, before the
/// engine read the printed id, makes the retry a hand-out again: the call may have run, so
/// the copy it made is adopted as its own, never stopped as a stray and resumed a second
/// time.
#[test]
fn a_host_lost_after_a_first_resume_ran_adopts_its_copy_on_the_retry() {
    let site = Site::new();
    let fake = fake();
    // `slow-id`: the copy's row is listed 3 s before its id is printed.
    let mut engine = allowed(&site, &fake, Some("slow-id"));
    let stored = engine.until(|frame| item(frame, "acme-demo-17")["worker"]["pending"].is_object());
    let stored = item(&stored, "acme-demo-17")["worker"]["id"].clone();
    let deadline = Instant::now() + WAIT;
    let copy = loop {
        let rows = testkit::workers::read_rows(site.claude_config()).unwrap();
        if let Some(row) = rows
            .iter()
            .find(|row| row["name"] == "gh-17" && row["id"] != stored)
        {
            break row["id"].clone();
        }
        assert!(Instant::now() < deadline, "no copy row in time");
        std::thread::sleep(Duration::from_millis(20));
    };
    // The host goes before the call printed its id.
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    signal(helper, "KILL");

    let done = engine.until(at_publish);

    assert_eq!(
        resumes(&site).len(),
        1,
        "one --resume: {:#?}",
        resumes(&site)
    );
    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], copy);
    let rows = testkit::workers::read_rows(site.claude_config()).unwrap();
    // The copy's turn end stops its session (bounded resources, Task 12): its row is no proof
    // of an adoption; the Worker's id above, the one `--resume` and no other copy row are.
    let others = rows
        .iter()
        .filter(|row| row["name"] == "gh-17" && row["id"] != stored)
        .count();
    assert_eq!(others, 1, "the copy is adopted, not replaced: {rows:#?}");
}

/// Review of 09b944b9, M1: a host lost before a first hand-out's `--resume` ran (here during
/// the stop of a stray copy) leaves the retry a first hand-out: no call of it ran, so the
/// retry stops the stray again and resumes its session with the Allow's text, never adopts it.
#[test]
fn a_host_lost_during_a_strays_stop_keeps_the_retry_a_first_hand_out() {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-17", Some(&holding(None)));
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let asked = engine.until(|frame| {
        frame["state"]["questions"]
            .as_object()
            .unwrap()
            .values()
            .any(|q| q["kind"] == "permission")
    });
    let (question, q) = asked["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, q)| q["kind"] == "permission")
        .unwrap();
    // A stray of gh-17 whose first stop hangs: the host goes during it.
    plant_copy(&site, "fake-straycopy", "gh-17", &site.clone_path("demo"));
    testkit::workers::update_rows(site.claude_config(), |rows| {
        for row in rows.iter_mut().filter(|row| row["id"] == "fake-straycopy") {
            row["_slowstop"] = json!(true);
        }
    })
    .unwrap();
    let id = "1793534400007-approval-p";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "approval", "question": question, "questionAskedAt": q["askedAt"],
        "decision": "allow", "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));
    let deadline = Instant::now() + WAIT;
    while testkit::workers::read_rows(site.claude_config())
        .unwrap()
        .iter()
        .any(|row| row["id"] == "fake-straycopy" && row["_slowstop"] == true)
    {
        assert!(Instant::now() < deadline, "the stray's stop did not begin");
        std::thread::sleep(Duration::from_millis(20));
    }
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    signal(helper, "KILL");

    let done = engine.until(at_publish);

    let calls = resumes(&site);
    assert_eq!(calls.len(), 1, "one --resume: {calls:#?}");
    assert!(
        calls[0]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg == "fake-straycopy-session"),
        "on the stray's session: {:#?}",
        calls[0]
    );
    assert!(
        calls[0]["stdin"]
            .as_str()
            .is_some_and(|text| text.contains("approved")),
        "{:#?}",
        calls[0]
    );
    assert_ne!(
        item(&done, "acme-demo-17")["worker"]["id"],
        "fake-straycopy"
    );
}

/// The carry from 2A: a relay copy's `--bg --resume` printed its id, then the host went; the
/// retry adopts that row exactly, before any time rule (here a host clock far behind the
/// engine's, which would hide the copy from the one rule and run a second `--resume`).
#[test]
fn a_host_lost_after_the_resume_printed_its_id_finds_that_row_on_the_retry() {
    let site = Site::new();
    let fake = fake();
    // `slow-row`: the copy's row shows at once, its sessionId 5 s later.
    let mut engine = allowed(&site, &fake, Some("slow-row"));
    logged_until(&site, |site| !resumes(site).is_empty());
    // The copy printed its id: the resume is in its row wait (an agents list after it).
    let before = calls_of(&site, "agents").len();
    logged_until(&site, |site| calls_of(site, "agents").len() > before);
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    let stored = item(&engine.current(), "acme-demo-17")["worker"]["id"].clone();
    let copy = testkit::workers::read_rows(site.claude_config())
        .unwrap()
        .into_iter()
        .find(|row| row["name"] == "gh-17" && row["id"] != stored)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    testkit::workers::update_rows(site.claude_config(), |rows| {
        let row = rows
            .iter_mut()
            .find(|row| row["id"] == copy.as_str())
            .unwrap();
        row["startedAt"] = json!(now_ms() - 7_200_000);
    })
    .unwrap();
    signal(helper, "KILL");

    let done = engine.until(at_publish);

    assert_eq!(
        resumes(&site).len(),
        1,
        "one --resume: {:#?}",
        resumes(&site)
    );
    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], copy.as_str());
}

/// Task 5 review: an approval's row read on a host that hangs past `ROW_WAIT`, then goes and
/// comes back, reads the row on the host that came back: the Allow is relayed, never left
/// untaken with no card.
#[test]
fn an_approval_read_on_a_host_lost_past_row_wait_relays_once_it_is_back() {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-17", Some(&holding(None)));
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let asked = engine.until(|frame| {
        frame["state"]["questions"]
            .as_object()
            .unwrap()
            .values()
            .any(|q| q["kind"] == "permission")
    });
    let (question, q) = asked["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, q)| q["kind"] == "permission")
        .unwrap();
    // The host hangs: the read's agents list waits on it.
    let helper = helper_of(&engine);
    signal(helper, "STOP");
    let id = "1793534400007-approval-p";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "approval", "question": question, "questionAskedAt": q["askedAt"],
        "decision": "allow", "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));
    std::thread::sleep(Duration::from_secs(12));
    signal(helper, "KILL");

    let relayed = engine.until(|frame| {
        frame["inbox"]
            .as_array()
            .unwrap()
            .iter()
            .any(|doc| doc["id"] == id && doc["doneAt"].is_string())
    });

    let doc = relayed["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .find(|doc| doc["id"] == id)
        .unwrap()
        .clone();
    assert_eq!(doc["note"], "allowed, gh-17 resumed", "{doc}");
    // The step can land in `relayed` itself: the current snapshot is read, not a next one.
    engine.current_once(at_publish);
    assert_eq!(resumes(&site).len(), 1);
}

/// A live copy of Worker `name` under `clone`, newer than its start: what a relay or resume the
/// host was lost in leaves behind.
fn plant_copy(site: &Site, id: &str, name: &str, clone: &std::path::Path) {
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    testkit::workers::update_rows(site.claude_config(), |rows| {
        rows.push(json!({
            "id": id, "sessionId": format!("{id}-session"), "name": name, "cwd": clone,
            "kind": "background", "pid": null, "startedAt": now,
            "status": "busy", "state": "working"}));
    })
    .unwrap();
}

/// Spec §4.6 (Remote Part A Task 8): a host lost mid-Run and back is reconciled again on its new
/// connection, as on a relaunch: a newer copy of the Worker under its name and clone is adopted.
#[test]
fn a_host_lost_and_back_mid_run_adopts_a_newer_copy_of_the_worker() {
    let site = Site::new();
    let fake = fake();
    // A 60 s turn: the Worker is still live when its host's next poll (15 s) comes after the
    // retry (5 s).
    site.worker_as(
        "gh-17",
        Some(&json!({"turns": [{"delayMs": 60000,
            "text": "Made it.\nREADY: 5f06c59"}]})),
    );
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    engine.until(|frame| has_worker_id(frame, "acme-demo-17"));
    // The start's own agents reads came before its `Started`: the next call is the poll's
    // first reconcile of the host (or a later poll), and the copy is planted after it.
    agents_after(&site, calls_of(&site, "agents").len());
    let first = engine.current();
    assert!(
        !history(&first, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("adopted ")),
        "nothing adopted at the first reconcile"
    );

    plant_copy(&site, "fake-copy1", "gh-17", &site.clone_path("demo"));
    signal(helper_of(&engine), "KILL");
    let adopted = engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"] == "fake-copy1");

    assert!(
        history(&adopted, "acme-demo-17").contains(&"adopted fake-copy1".to_owned()),
        "{:?}",
        history(&adopted, "acme-demo-17")
    );
    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
}

/// The control: the Worker's own row unchanged across the lost host is kept, with no "adopted"
/// line and no second `--bg`, and its turn's `PR:` is read on the new connection.
#[test]
fn a_host_lost_and_back_mid_run_keeps_an_unchanged_worker() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    let mut engine = past_the_gate(&site, &fake, 1, &[]);
    let started = engine.until(|frame| has_worker_id(frame, "acme-demo-17"));
    let id = item(&started, "acme-demo-17")["worker"]["id"].clone();
    agents_after(&site, calls_of(&site, "agents").len());

    signal(helper_of(&engine), "KILL");
    let done = engine.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    assert_eq!(item(&done, "acme-demo-17")["worker"]["id"], id);
    // The fake opened a new PR (P1 Task 10): its number is the fake's next one.
    assert!(
        item(&done, "acme-demo-17")["pr"]["number"]
            .as_u64()
            .is_some()
    );
    assert!(
        !history(&done, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("adopted ")),
        "{:?}",
        history(&done, "acme-demo-17")
    );
    assert_eq!(bg_of(&site, "gh-17").len(), 1, "one --bg in the log");
}

/// Task 6c's review (I7): an engine killed between an escalation's commit and its `Started`
/// starts it once on the relaunch: the resumed Run hands the same start out again as an
/// orphan, which adopts the row the first `--bg` made. One escalated `--bg`, the hand-over
/// note once in its prompt, `escalations` 1.
#[test]
fn a_kill_between_an_escalations_commit_and_its_start_runs_it_once() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    // The first start ends `BLOCKED:` at once; the escalated one's row shows at once and its
    // sessionId 5 s later, so the start waits for it, then it ends `PR:`.
    site.worker_as(
        "gh-17",
        Some(&json!({"starts": [
            {"turns": [{"delayMs": 500,
                "text": "The column cannot go in.\nBLOCKED: the migration conflicts with #4"}]},
            {"mode": "slow-row", "turns": [{"delayMs": 500,
                "text": "Reworked it.\nREADY: 5f06c59"}]}
        ]})),
    );
    let mut first = past_the_gate(&site, &fake, 2, &[]);
    answer_no_to_the_proposal(&mut first, "acme-demo-17");
    let deadline = Instant::now() + WAIT;
    while bg_of(&site, "gh-17").len() < 2 {
        assert!(Instant::now() < deadline, "no escalated --bg in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Killed after the escalated `--bg` and before its `Started` commit.
    drop(first);

    let mut second = Engine::serve(&site, &fake);
    let done = second.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");

    let starts = bg_of(&site, "gh-17");
    assert_eq!(starts.len(), 2, "one escalated --bg: {starts:#?}");
    let rule = "Review these changes first. Keep what is right, discard what is not. You own \
                the task now.";
    assert_eq!(
        starts[1]["stdin"].as_str().unwrap().matches(rule).count(),
        1
    );
    let lines = history(&done, "acme-demo-17");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("retried on "))
            .count(),
        1,
        "{lines:?}"
    );
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(site.path("data/store.json")).unwrap())
            .unwrap();
    assert_eq!(
        file["hud"]["items"]["acme-demo-17"]["route"]["escalations"],
        1
    );
}

/// Answers No to the On Hold proposal of Item `item_id` a Worker's `BLOCKED:` asked: the
/// FAIL's path (spec §8.6).
fn answer_no_to_the_proposal(engine: &mut Engine, item_id: &str) {
    let proposal_of = |frame: &Value| {
        frame["state"]["questions"]
            .as_object()?
            .iter()
            .find(|(_, q)| {
                q["item"] == item_id
                    && q["evidence"]
                        .as_str()
                        .is_some_and(|evidence| evidence.starts_with("On Hold proposal"))
            })
            .map(|(id, q)| (id.clone(), q.clone()))
    };
    let asked = engine.until(|frame| proposal_of(frame).is_some());
    let (question, q) = proposal_of(&asked).unwrap();
    let no = "1793534400008-answer-n";
    engine.send(&json!({"type": "inbox.add", "req": no, "id": no, "doc": {
        "kind": "answer", "question": question, "questionAskedAt": q["askedAt"],
        "answer": "No", "attachments": [], "at": "2026-11-01T12:08:00.000Z",
        "doneAt": null, "note": null}}));
}

/// Plan 2C, Ruling 2C-P7: an engine that died while the cause Agent's start was in flight
/// (its `--bg` ran, no `Started` landed) starts it again as the Agent on the restart: the one
/// rule adopts the live `gh-17-cause` row, never the Item's `gh-17`, runs no `--bg`, and pays
/// one start.
#[test]
fn a_restart_while_the_cause_agent_works_adopts_it_and_counts_one_start() {
    let site = Site::new();
    let fake = fake();
    site.worker_as("gh-17", Some(&fixture(SLOW_PR)));
    let mut first = past_the_gate(&site, &fake, 1, &[]);
    first.until(|frame| has_worker_id(frame, "acme-demo-17"));
    drop(first);
    site.config.kill_all();
    // As if the Run had started the cause Agent and died before its `Started`: its Worker
    // the start in flight (no id), no start paid yet; its `--bg` left the live row.
    let path = site.path("data/store.json");
    let mut file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    file["hud"]["items"]["acme-demo-17"]["worker"] =
        json!({"state": "working", "port": null, "role": "cause"});
    file["hud"]["run"]["startsUsed"] = json!(0);
    std::fs::write(&path, file.to_string()).unwrap();
    testkit::workers::update_rows(site.claude_config(), Vec::clear).unwrap();
    let clone = site.clone_path("demo");
    for (id, name) in [("fake-cause1", "gh-17-cause"), ("fake-worker1", "gh-17")] {
        testkit::workers::update_rows(site.claude_config(), |rows| {
            rows.push(json!({
                "id": id, "sessionId": format!("{id}-session"), "name": name, "cwd": clone,
                "kind": "background", "pid": null, "startedAt": now_ms(),
                "status": "busy", "state": "working"}));
        })
        .unwrap();
    }
    let bgs = site.bg_calls().len();

    let mut second = Engine::serve(&site, &fake);
    let adopted = second.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());

    assert_eq!(
        item(&adopted, "acme-demo-17")["worker"]["id"],
        "fake-cause1"
    );
    assert_eq!(site.bg_calls().len(), bgs, "no --bg on the restart");
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        stored["hud"]["items"]["acme-demo-17"]["worker"]["role"],
        "cause"
    );
}
