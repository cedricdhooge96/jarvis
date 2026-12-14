//! The start step's board read end to end: the real `jarvis-engine serve` over stdio, with
//! `--dev --github-url` at the fake GitHub serving the recorded acme board, and a `local` host
//! whose `gh` is a stub logged in as `acme-demo`, whose clone roots hold temp clones of
//! `acme/demo` and `acme/api`, and whose `claude` is `testkit`'s `fake-claude` (the ratings
//! after the board are `run_rate.rs`'s). A `start` doc goes in; the committed `hud` Items
//! come out.
//!
//! The site and the engine are `common`'s. Item order is read through [`Engine::until_ordered`]:
//! the Items' order (dispatch order) is the point. Every wait is bounded. Unix only: the stub `gh` is
//! a shell script.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use common::{Engine, ME, START_ID, Site, Snapshot};
use serde_json::{Value, json};
use testkit::github::FakeGithub;

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;
use common::batch;
#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/in_process.rs"]
mod in_process;

/// The board error a Run shows when no host's `gh` is logged in once every host has reported.
const NO_GH: &str = "no host has a logged-in gh: log in with `gh auth login` on a host, or Rescan in Settings, Hosts";

/// `common`'s fake GitHub, which also answers the read of a view the project does not have.
fn fake() -> FakeGithub {
    let fake = common::fake();
    fake.serve_fixture("project-acme-7-no-view-9.graphql.json")
        .unwrap();
    fake
}

/// Serves `site`'s data folder against `fake`, with `extra` flags, and connects the local host;
/// returns once that host is `ok`, logged in, with both clones scanned.
fn serve(site: &Site, fake: &FakeGithub, extra: &[&str]) -> Engine {
    serve_until(site, fake, extra, common::CLONES.len(), |host| {
        host["auth"]["gh"]["login"] == ME
    })
}

/// As [`serve`], for a host whose `gh` is not logged in: returns once that host is `ok` with both
/// clones scanned (its logins are read before its clones).
fn serve_logged_out(site: &Site, fake: &FakeGithub) -> Engine {
    serve_until(site, fake, &[], common::CLONES.len(), |host| {
        host["auth"]["gh"]["loggedIn"] == false
    })
}

/// As [`serve`]: returns once the host is `ok`, `authed`, with `clones` clones.
fn serve_until(
    site: &Site,
    fake: &FakeGithub,
    extra: &[&str],
    clones: usize,
    authed: impl Fn(&Value) -> bool,
) -> Engine {
    Engine::spawn_with(site, fake, extra).local_host_on_defaults(site, clones, authed)
}

/// Serves `site`'s data folder against `fake` and says `hello`, as the shell does at launch: the
/// hosts the store holds are still connecting. The engine, and `hello`'s snapshot.
fn launch(site: &Site, fake: &FakeGithub) -> (Engine, Value) {
    let mut engine = Engine::spawn(site, fake);
    let hello = engine.hello();
    (engine, hello)
}

/// What this file's tests send: a start over any scope, and a hold word of their own.
impl Engine {
    /// Sets the site's repositories up with a board whose hold word is `hold`: their cards
    /// move.
    fn import_hold_word(&mut self, hold: &str) {
        self.set_up(
            &json!({"board": {"words": {"done": "Done", "progress": "In Progress",
            "review": "In Review", "hold": hold}, "fields": []}}),
        );
    }

    /// Starts a Run over `scope` and reads up to the snapshot of its Board commit, or of the
    /// board error of a read that failed.
    fn run(&mut self, scope: &Value) -> Snapshot {
        self.run_as(START_ID, scope)
    }

    /// As [`Engine::run`], with the start doc `id`: reads up to the snapshot that took it.
    fn run_as(&mut self, id: &str, scope: &Value) -> Snapshot {
        self.start_as(id, scope);
        self.until_ordered(|frame| {
            (batch(frame)["boardError"].is_string() || boarded(frame)) && common::started(frame, id)
        })
    }

    fn start_scope(&mut self, scope: &Value) {
        self.start_as(START_ID, scope);
    }

    fn start_as(&mut self, id: &str, scope: &Value) {
        self.send(&json!({"type": "inbox.add", "req": "s", "id": id, "doc": {
            "kind": "newBatch", "source": source_of(scope), "name": null,
            "newItems": "ask",
            "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}}));
    }
}

/// Whether `frame` holds the Board commit or a later state of the Run: the Run holds the
/// scope's repositories, which a start's booting Run does not, and rates (booting) or waits at
/// the gate once its ratings settled. The ratings follow the Board commit within
/// milliseconds, and the writer sends only the newest snapshot, so a test cannot count on
/// seeing the Board commit's own; the fake `claude` rates without changing a Class.
fn boarded(frame: &Value) -> bool {
    let run = batch(frame);
    (run["state"] == "booting" || run["state"] == "waiting")
        && run["repos"]
            .as_array()
            .is_some_and(|repos| !repos.is_empty())
}

/// Whether the Run in `frame` waits at the gate: its ratings settled.
fn at_the_gate(frame: &Value) -> bool {
    batch(frame)["state"] == "open"
        && frame["state"]["questions"]
            .as_object()
            .is_some_and(|questions| questions.keys().any(|id| id.starts_with("b1-")))
}

fn project() -> Value {
    json!({"type": "project", "project": "acme/7"})
}

/// The start doc as the snapshot lists it (an entry is the doc's fields with its `id`).
fn start_doc(snapshot: &Snapshot) -> &Value {
    doc(snapshot, START_ID)
}

/// The inbox doc `id` as the snapshot lists it.
fn doc<'a>(snapshot: &'a Snapshot, id: &str) -> &'a Value {
    snapshot.value["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == id)
        .expect("the doc")
}

/// The ids and classes of the committed Items, in their order.
fn classes(snapshot: &Snapshot) -> Vec<(String, String)> {
    snapshot
        .items
        .iter()
        .map(|(id, item)| (id.clone(), item["class"].as_str().unwrap().to_owned()))
        .collect()
}

/// Each Item's history lines, oldest first.
fn history(snapshot: &Snapshot, id: &str) -> Vec<String> {
    let item = &snapshot.value["state"]["items"][id];
    let mut lines: Vec<(u64, String)> = item["history"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, line)| (key.parse().unwrap(), line.as_str().unwrap().to_owned()))
        .collect();
    lines.sort();
    lines.into_iter().map(|(_, line)| line).collect()
}

/// The `MoveStatus` requests the fake received.
fn move_requests(fake: &FakeGithub) -> Vec<Value> {
    fake.requests()
        .into_iter()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "MoveStatus")
        .collect()
}

/// The board the old skill's read made of this recording, frozen when that script went
/// (Ruling 3C-P6; `last-skill` tag): the Rust port stands alone, and this golden keeps its order and Classes.
#[test]
fn the_recorded_project_reads_its_golden_board() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);
    let board = engine.run(&project());

    let golden: Value =
        serde_json::from_str(include_str!("../../fixtures/port-cases/board-rows.json")).unwrap();
    let rows: Vec<(String, String)> = golden["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["id"].as_str().unwrap().to_owned(),
                row["class"].as_str().unwrap().to_owned(),
            )
        })
        .collect();

    assert_eq!(rows.len(), 16, "the recorded board's 16 cards");
    assert_eq!(classes(&board), rows);
}

/// The requests of the GraphQL operation `operation` the fake received so far.
fn sent(fake: &FakeGithub, operation: &str) -> usize {
    fake.requests()
        .iter()
        .filter(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == operation)
        })
        .count()
}

/// 3B-U4, Ruling 3B-P13, Review Focus 5, in process for its quarter-second poll: the board
/// fails twice for one reason, one commit shows it, and the third read is the Board commit.
#[test]
fn a_board_that_fails_for_good_keeps_the_run_and_reads_again() {
    let site = Site::new();
    let fake = fake();
    fake.next_status_on("ProjectItems", 422, r#"{"message": "Validation Failed"}"#);
    fake.next_status_on("ProjectItems", 422, r#"{"message": "Validation Failed"}"#);
    let mut engine = in_process::serve(&site, &fake);

    engine.start(START_ID);
    let unread = engine.until(|frame| batch(frame)["boardError"].is_string());
    let seen = std::cell::RefCell::new(vec![unread.clone()]);
    let board = engine.until(|frame| {
        seen.borrow_mut().push(frame.clone());
        batch(frame)["boardError"].is_null()
    });

    let run = batch(&unread);
    assert_eq!(run["state"], "booting");
    assert!(
        run["boardError"]
            .as_str()
            .unwrap()
            .contains("Validation Failed"),
        "{}",
        run["boardError"]
    );
    assert_eq!(unread["state"]["items"], json!({}), "no board yet");
    let revs: std::collections::BTreeSet<u64> = seen
        .borrow()
        .iter()
        .filter(|frame| batch(frame)["boardError"].is_string())
        .map(|frame| frame["rev"].as_u64().unwrap())
        .collect();
    assert_eq!(revs.len(), 1, "one commit for one reason: {revs:?}");
    assert!(
        seen.borrow()
            .iter()
            .all(|frame| batch(frame)["state"] != "closed"),
        "the Run never stopped"
    );
    assert!(
        batch(&board)["repos"]
            .as_array()
            .is_some_and(|repos| !repos.is_empty()),
        "the Board commit clears the error"
    );
    assert_eq!(board["state"]["items"].as_object().unwrap().len(), 16);
    assert!(sent(&fake, "ProjectItems") >= 3, "read again");
    assert_eq!(
        board["inbox"]
            .as_array()
            .unwrap()
            .iter()
            .find(|doc| doc["id"] == START_ID)
            .unwrap()["note"],
        Value::Null
    );
}

#[test]
fn a_rate_limit_during_the_read_keeps_booting_then_finishes() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);
    fake.next_secondary_limit(Some(1));

    engine.start_scope(&project());
    let waiting = engine.until(|frame| frame["github"]["state"] == "limited");
    let board = engine.until_ordered(boarded);

    assert_eq!(batch(&waiting)["state"], "booting");
    assert_eq!(start_doc(&board)["note"], Value::Null);
    assert_eq!(board.items.len(), 16);
    assert_eq!(
        board.value["github"]["state"], "ok",
        "the retry lifted the limit"
    );
}

#[test]
fn on_hold_moves_are_guarded_under_the_write_guard() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &["--write-guard"]);
    engine.import_hold_word("On Hold");

    let board = engine.run(&project());

    assert_eq!(
        history(&board, "acme-demo-15"),
        ["would move to On Hold: blocked by acme/demo#31 (reviewer-a)"]
    );
    assert_eq!(
        history(&board, "acme-demo-16"),
        ["would move to On Hold: after acme/demo#17"]
    );
    assert_eq!(
        history(&board, "acme-demo-13"),
        ["asked: The blockers of #13 are closed. Continue #13?"],
        "already On Hold: no move, only its question"
    );
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(
        move_requests(&fake),
        Vec::<Value>::new(),
        "nothing was sent"
    );
}

#[test]
fn on_hold_moves_the_card_without_the_guard() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);
    engine.import_hold_word("On Hold");

    let board = engine.run(&project());

    assert_eq!(
        history(&board, "acme-demo-15"),
        ["moved to On Hold: blocked by acme/demo#31 (reviewer-a)"]
    );
    assert_eq!(
        history(&board, "acme-demo-16"),
        ["moved to On Hold: after acme/demo#17"]
    );
    let mut moved: Vec<(Value, Value)> = move_requests(&fake)
        .into_iter()
        .map(|body| {
            let variables = &body["variables"];
            assert_eq!(variables["projectId"], "PVT_kwDOAcme7");
            assert_eq!(variables["fieldId"], "PVTSSF_acme7_status");
            (variables["itemId"].clone(), variables["optionId"].clone())
        })
        .collect();
    moved.sort_by_key(|(item, _)| item.to_string());
    assert_eq!(
        moved,
        [
            (json!("PVTI_acme7_15"), json!("5bd1e0c2")),
            (json!("PVTI_acme7_16"), json!("5bd1e0c2")),
        ]
    );
    assert_eq!(fake.mutations().len(), 2);
}

/// Ruling T10a: a hold word the board has no Status option for moves nothing, and says so.
#[test]
fn a_board_without_the_hold_word_moves_nothing_and_says_so_once() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);
    engine.import_hold_word("Paused");

    let board = engine.run(&project());

    for id in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(
            history(&board, id),
            ["cannot move to Paused: the board has no such Status"],
            "{id}"
        );
    }
    assert_eq!(move_requests(&fake), Vec::<Value>::new());
}

#[test]
fn a_held_item_with_closed_blockers_asks_continue() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);

    let board = engine.run(&project());

    let question = &board.value["state"]["questions"]["acme-demo-13-1"];
    assert_eq!(question["kind"], "confirm");
    assert_eq!(question["item"], "acme-demo-13");
    assert_eq!(
        question["question"],
        "The blockers of #13 are closed. Continue #13?"
    );
    assert_eq!(question["options"], json!(["Yes", "No"]));
    assert!(question["askedAt"].is_string());
    let item = &board.value["state"]["items"]["acme-demo-13"];
    assert_eq!(item["class"], "blocked");
    assert_eq!(item["next"], "waits for your answer");
    let notify = engine.next_notify();
    assert_eq!(notify["question"], "acme-demo-13-1");
    assert_eq!(
        notify["title"],
        "Retry failed uploads: The blockers of #13 are closed. Continue #13?"
    );
}

/// Ruling T12c: a `start` sent at launch, while the host is still connecting, waits for its
/// logged-in `gh` before the first call, so no call goes out without a token (which would
/// back off for a minute as `unreachable`).
#[test]
fn a_start_at_launch_waits_for_the_logged_in_host_not_a_back_off() {
    let site = Site::new();
    let fake = fake();
    // A first run stores the host's settings; the next launch starts from them.
    drop(serve(&site, &fake, &[]));
    // The login read waits for the test, so hello's snapshot cannot hold the login.
    site.hold_logins();
    let (mut engine, hello) = launch(&site, &fake);
    assert_ne!(
        hello["hosts"][0]["auth"]["gh"]["login"], ME,
        "the host has not read its logins yet"
    );
    let started = Instant::now();
    engine.start_scope(&project());
    site.release_logins();

    let unreachable = |frame: &Value| frame["github"]["state"] == "unreachable";
    let saw_unreachable = std::cell::Cell::new(unreachable(&hello));
    let board = engine.until_ordered(|frame| {
        saw_unreachable.set(saw_unreachable.get() || unreachable(frame));
        boarded(frame)
    });

    assert!(
        started.elapsed() < Duration::from_secs(15),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(start_doc(&board)["note"], Value::Null);
    assert_eq!(board.items.len(), 16);
    assert!(
        !saw_unreachable.get(),
        "no snapshot showed GitHub unreachable"
    );
}

/// Ruling F-a: the login wait has no limit of its own. A host whose connect outlasts the old
/// 10 s (here its clone scan, held on a `.git/config` that is a FIFO the test writes after
/// 11 s) still lets a start sent at launch read; the host's own `hello` and scan bounds end
/// the wait.
#[test]
fn a_start_at_launch_waits_out_a_slow_scan_and_reads() {
    let site = Site::new();
    let fake = fake();
    drop(serve(&site, &fake, &[]));
    let slow = site.path("code/slow/.git");
    fs::create_dir_all(&slow).unwrap();
    let config = slow.join("config");
    let made = Command::new("mkfifo").arg(&config).status().unwrap();
    assert!(made.success());
    // Written whatever the test does next, so a scan blocked on the FIFO always ends.
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(11));
        fs::write(
            &config,
            "[remote \"origin\"]\n\turl = git@github.com:acme/slow.git\n",
        )
        .unwrap();
    });
    let (mut engine, _) = launch(&site, &fake);
    let started = Instant::now();

    let board = engine.run(&project());

    assert!(
        started.elapsed() > Duration::from_secs(10),
        "the scan held the host past the old limit: {:?}",
        started.elapsed()
    );
    assert_eq!(start_doc(&board)["note"], Value::Null);
    assert_eq!(board.items.len(), 16);
}

/// Ruling F-a, 3B-U4: once every host has reported and none is logged in, the Run stays booting
/// with `NO_GH` as its board error at once, naming both ways out.
#[test]
fn a_start_with_no_logged_in_host_shows_why_once_every_host_reported() {
    let site = Site::new();
    site.log_out();
    let fake = fake();
    let mut engine = serve_logged_out(&site, &fake);
    let started = Instant::now();

    let unread = engine.run(&project());

    assert_eq!(batch(&unread.value)["boardError"], NO_GH);
    assert_eq!(batch(&unread.value)["state"], "booting");
    assert_eq!(start_doc(&unread)["note"], Value::Null);
    assert!(unread.items.is_empty(), "no board was committed");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "no wait once every host reported: {:?}",
        started.elapsed()
    );
}

/// Issue #24: with no `gh` on the machine (no path set, none on its `PATH`), the board error
/// names that, not a login.
#[test]
fn a_start_with_no_gh_on_the_machine_says_gh_was_not_found_on_its_path() {
    let site = Site::new();
    fs::remove_file(site.path("bin/gh")).unwrap();
    let fake = fake();
    let mut engine = serve_until(&site, &fake, &[], common::CLONES.len(), |host| {
        host["probe"].is_object() && host["probe"]["gh"].is_null()
    });

    let unread = engine.run(&project());

    assert_eq!(
        batch(&unread.value)["boardError"],
        "gh was not found on this machine's PATH: install it in Settings, Machines, or set its \
         gh path there, then Rescan"
    );
    assert_eq!(batch(&unread.value)["state"], "booting");
}

/// 3B-U4, Ruling F-a: a Run that shows `NO_GH` asks for the logins again at its next read, so
/// a `gh auth login` meanwhile lets the same Run go on, with no new start and no Rescan.
#[test]
fn a_gh_auth_login_is_seen_by_the_same_runs_next_read() {
    let site = Site::new();
    site.log_out();
    let fake = fake();
    let mut engine = in_process::serve_logged_out(&site, &fake);

    engine.start(START_ID);
    let unread = engine.until(|frame| batch(frame)["boardError"] == NO_GH);
    assert_eq!(batch(&unread)["state"], "booting");
    site.log_in();
    let board = engine.until(|frame| batch(frame)["boardError"].is_null());

    assert_eq!(board["state"]["items"].as_object().unwrap().len(), 16);
    assert_eq!(batch(&board)["id"], batch(&unread)["id"]);
}

/// Ruling I14a (issue #14): an On Hold move is a write only for an Item that waits on an open
/// blocker issue. An Item `blocked` for another reason (In Review without a PR, an unreadable
/// issue, a draft), or waiting for its clone (P5-R38), on a board whose Setup moves cards and has the hold
/// option gets no move and no "moved" or "would move" line.
#[test]
fn no_on_hold_move_for_an_item_blocked_without_an_open_blocker() {
    let site = Site::with_clones(&["acme/demo"]);
    let fake = fake();
    let mut engine = serve_until(&site, &fake, &[], 1, |host| {
        host["auth"]["gh"]["login"] == ME
    });
    engine.import_hold_word("On Hold");

    let board = engine.run(&project());

    let others = [
        (
            "acme-demo-21",
            "In Review without an open PR that closes it",
        ),
        ("acme-demo-24", "issue not readable with this token"),
        (
            "draft-Export-the-report-as",
            "not an issue (a draft item or a pull request on the board)",
        ),
    ];
    for (id, why) in others {
        let item = &board.value["state"]["items"][id];
        assert_eq!(item["class"], "blocked", "{id}");
        assert!(
            item["next"].as_str().unwrap().starts_with(why),
            "{id}: {}",
            item["next"]
        );
        assert!(
            history(&board, id)
                .iter()
                .all(|line| !line.contains("move to On Hold") && !line.contains("moved to")),
            "{id}: {:?}",
            history(&board, id)
        );
    }
    // P5-R38: the no-clone row waits for its clone (the Tie All clones it): `todo`, HELD ·
    // CLONING (or CLONE FAILED once the fenced clone failed, P5-R39), no move, and no hint of a
    // clone folder.
    let api = &board.value["state"]["items"]["acme-api-5"];
    assert_eq!(api["class"], "todo", "{api}");
    let line = api["next"].as_str().unwrap();
    assert!(
        line.starts_with("waits for its clone") || line.starts_with("clone failed on "),
        "{line}"
    );
    assert!(
        history(&board, "acme-api-5")
            .iter()
            .all(|line| !line.contains("move to On Hold") && !line.contains("moved to")),
        "{:?}",
        history(&board, "acme-api-5")
    );
    let moved: Vec<Value> = move_requests(&fake)
        .iter()
        .map(|body| body["variables"]["itemId"].clone())
        .collect();
    assert_eq!(
        moved,
        [json!("PVTI_acme7_15"), json!("PVTI_acme7_16")],
        "only the Items with an open blocker issue moved"
    );
}

#[test]
fn a_project_start_commits_the_board_in_dispatch_order() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);

    let board = engine.run(&project());

    let run = &batch(&board.value);
    let items: Vec<Value> = board
        .items
        .iter()
        .map(|(id, item)| json!({"id": id, "class": item["class"], "next": item["next"]}))
        .collect();
    insta::assert_yaml_snapshot!(json!({
        "items": items,
        "repos": run["repos"],
        "iteration": run["iteration"],
    }));
    assert_eq!(start_doc(&board)["note"], Value::Null);
    assert!(start_doc(&board)["doneAt"].is_string());
    let settled = engine.until_ordered(at_the_gate);
    assert_eq!(
        classes(&settled),
        classes(&board),
        "the ratings change no Class"
    );
}

/// 3B-U4: the Run stays on, booting, with the read's reason as its board error.
#[test]
fn a_missing_view_keeps_the_run_booting_with_the_scripts_reason() {
    let site = Site::new();
    let fake = fake();
    let mut engine = serve(&site, &fake, &[]);

    let unread = engine.run(&json!({"type": "project", "project": "acme/7", "view": 9}));

    let run = &batch(&unread.value);
    assert_eq!(run["boardError"], "no view 9 in project acme/7");
    assert_eq!(run["state"], "booting");
    assert_eq!(start_doc(&unread)["note"], Value::Null);
    assert!(unread.items.is_empty(), "no board was committed");
}

/// An old `start` doc's scope as a `newBatch` doc's source: a `project` is a view when it names
/// one, else an iteration; a `repo` is a label.
fn source_of(scope: &Value) -> Value {
    let mut source = scope.clone();
    match scope["type"].as_str() {
        Some("project") if scope.get("view").is_some() => source["type"] = json!("view"),
        Some("project") => source["type"] = json!("iteration"),
        Some("repo") => source["type"] = json!("label"),
        _ => {}
    }
    source
}

/// Review desk Task 4 (Review Focus 2): the start step's read of the Reviews batch (made in the
/// store, `common::make_b1_the_reviews_batch`) makes the review item of
/// acme/api#482 and reads no issue of it: its number is a PR's.
#[test]
fn the_start_step_reads_no_review_item_as_an_issue() {
    let site = Site::new();
    let fake = fake();
    common::serve_reviews(&site, &fake);
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    drop(engine);
    common::make_b1_the_reviews_batch(&site);
    let from = fake.requests().len();

    let mut engine = in_process::serve(&site, &fake);
    let read = engine.until(|frame| common::item(frame, "acme-api-482")["class"] == "in-review");

    assert_eq!(common::item(&read, "acme-api-482")["batch"], "b1");
    let asked = |operation: &str| {
        fake.requests()
            .iter()
            .skip(from)
            .any(|request| common::asks_for(request, operation, 482))
    };
    assert!(!asked("ReadIssues"), "no issue read");
    assert!(!asked("ReadRatingFacts"), "no rating facts read");
    assert!(
        fake.requests()[..from]
            .iter()
            .any(|request| common::asks_for(request, "ReadIssues", 17)),
        "the board's batch before read its issues so"
    );
}

/// The bot's branch a take over's Worker starts on (Review desk Task 18a).
const TAKEN_BRANCH: &str = "dependabot/cargo/serde-1.0.215";

/// A batch settled at its gate, then its acme-demo-17 left by the engine with a Worker start on
/// [`TAKEN_BRANCH`] pinned to `pinned` (a take over's start, `StartKind::Branch`'s `head`): the
/// branch is pushed to the clone's origin first, at the commit this returns.
fn a_start_pinned_to(site: &Site, fake: &FakeGithub, pinned: Option<&str>) -> String {
    site.publishable();
    let clone = site.path("code/demo");
    let git = |args: &[&str]| testkit::proc::git(&clone, args);
    git(&["checkout", "-q", "-b", TAKEN_BRANCH]);
    git(&[
        "-c",
        "user.name=dependabot",
        "-c",
        "user.email=bot@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "Bump serde",
    ]);
    let pushed = git(&["rev-parse", "HEAD"]).trim().to_owned();
    git(&[
        "push",
        "-q",
        &site.origin_of("demo").to_string_lossy(),
        TAKEN_BRANCH,
    ]);
    git(&["checkout", "-q", "main"]);
    let mut engine = in_process::serve(site, fake);
    engine.start_with(START_ID, 1);
    engine.settled(START_ID);
    drop(engine);
    let path = site.path("data/store.json");
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    stored["hud"]["items"]["acme-demo-17"]["worker"] = json!({
        "state": "working", "id": null, "port": null,
        "pending": {"type": "restart", "stop": null, "start": {"type": "branch",
            "branch": TAKEN_BRANCH, "text": "Make the checks of this PR pass.", "doc": null,
            "head": pinned.unwrap_or(&pushed)}}
    });
    fs::write(&path, stored.to_string()).unwrap();
    pushed
}

fn starts_of(site: &Site, name: &str) -> usize {
    site.bg_calls()
        .iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .unwrap()
                .windows(2)
                .any(|pair| pair[0] == "--name" && pair[1] == name)
        })
        .count()
}

/// Review desk Task 18a: a push to the bot's branch between the take over and the start stops
/// the start before `--bg`, and the item says why.
#[test]
fn a_take_overs_start_stops_when_the_branch_moved() {
    let site = Site::new();
    let fake = fake();
    a_start_pinned_to(
        &site,
        &fake,
        Some("0123456789abcdef0123456789abcdef01234567"),
    );

    let mut engine = in_process::serve(&site, &fake);
    let stopped = engine.until(|frame| {
        common::item(frame, "acme-demo-17")["history"]
            .as_object()
            .is_some_and(|lines| {
                lines.values().any(|line| {
                    line.as_str()
                        .is_some_and(|line| line.contains("head moved after the take over"))
                })
            })
    });

    assert_ne!(
        common::item(&stopped, "acme-demo-17")["worker"]["state"],
        "working"
    );
    assert_eq!(starts_of(&site, "gh-17"), 0, "{:#?}", site.bg_calls());
}

/// Review desk Task 18a: at the head the user took over, the start goes on to its `--bg`.
#[test]
fn a_take_overs_start_goes_at_the_head_it_was_pinned_to() {
    let site = Site::new();
    let fake = fake();
    a_start_pinned_to(&site, &fake, None);

    let mut engine = in_process::serve(&site, &fake);
    engine.until(|frame| common::item(frame, "acme-demo-17")["worker"]["id"].is_string());

    assert_eq!(starts_of(&site, "gh-17"), 1, "{:#?}", site.bg_calls());
}

/// Fix round 1 of Task 18a: a real review item, Dependabot's acme/api#482 in the Reviews batch
/// with its Review card open, is taken over: the press reads the PR, the read starts the Worker
/// pinned to the head, and the start fills with no rating and goes out as a `--bg` start.
#[test]
fn a_taken_over_review_item_starts_its_worker() {
    let site = Site::new();
    let fake = fake();
    common::serve_reviews(&site, &fake);
    site.publishable();
    let clone = site.path("code/api");
    let git = |args: &[&str]| testkit::proc::git(&clone, args);
    let branch = "dependabot/cargo/serde-1.0.215";
    git(&["checkout", "-q", "-b", branch]);
    git(&[
        "-c",
        "user.name=dependabot",
        "-c",
        "user.email=bot@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "Bump serde",
    ]);
    let head = git(&["rev-parse", "HEAD"]).trim().to_owned();
    git(&[
        "push",
        "-q",
        &site.origin_of("api").to_string_lossy(),
        branch,
    ]);
    git(&["checkout", "-q", "main"]);
    common::change_review(&site, &fake, 482, |pr| {
        pr["headRefOid"] = json!(head);
        pr["headRefName"] = json!(branch);
        pr["author"] = json!({"__typename": "Bot", "login": "dependabot"});
        // A red check keeps the bump out of the fast lane, so its Review card stays open.
        let rollup = &mut pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"];
        rollup["state"] = json!("FAILURE");
        rollup["contexts"]["nodes"][0]["conclusion"] = json!("FAILURE");
    });
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    drop(engine);
    common::make_b1_the_reviews_batch(&site);

    let card_id = format!("review-acme-api-482-{}", &head[..12]);
    let path = site.path("data/store.json");
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let mut item: Value = serde_json::from_str(include_str!(
        "../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item["batch"] = json!("b1");
    item["pr"]["number"] = json!(482);
    let review = &mut item["requestedReview"];
    review["head"] = json!(head);
    review["changes"]["head"] = json!(head);
    review["read"]["head"] = json!(head);
    review["started"] = json!({"head": head, "request": 0, "card": "b1-1",
        "at": "2026-12-07T09:00:00.000Z", "automatic": false, "answered": false});
    let mut card: Value =
        serde_json::from_str(include_str!("../../fixtures/samples/question-review.json")).unwrap();
    card["head"] = json!(head);
    card["read"]["head"] = json!(head);
    stored["hud"]["items"] = json!({"acme-api-482": item});
    stored["hud"]["questions"] = json!({card_id.clone(): card});
    fs::write(&path, stored.to_string()).unwrap();

    let mut engine = in_process::serve(&site, &fake);
    engine.send(
        &json!({"type": "inbox.add", "req": "t", "id": "1793534400900-reviewAnswer-t",
        "doc": {"kind": "reviewAnswer", "question": card_id,
            "questionAskedAt": "2026-12-07T09:31:00.000Z", "answer": "takeOver", "body": null,
            "threads": [], "at": "2026-12-07T09:40:00.000Z", "doneAt": null, "note": null}}),
    );
    let reply = engine.reply_to("t");
    assert!(reply["error"].is_null(), "{reply}");
    let started = engine.until(|frame| {
        common::item(frame, "acme-api-482")["worker"]["id"].is_string()
            || common::item(frame, "acme-api-482")["class"] == "blocked"
    });

    let item = common::item(&started, "acme-api-482");
    assert!(item["worker"]["id"].is_string(), "{item}");
    assert_eq!(starts_of(&site, "gh-482"), 1, "{:#?}", site.bg_calls());
}
