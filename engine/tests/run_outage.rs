//! 3B-U6, the user's ruling over Ruling 3B-P13's "Workers wait": during a board outage on a
//! resumed Run that was boarded, the Run follows its Workers and PRs, and only new starts wait
//! for the board. In process, for its quarter-second poll; the store is left by one engine and
//! read by the next, as a relaunch does. Counted on the fake: the `--resume` and `--bg` calls
//! across the outage and its landing, which 0abfccc and 840d3a1 closed for a Board commit that
//! came with no poll before it. Unix only: the stub `gh` and fake `claude` are scripts.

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
use common::batch;
#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/in_process.rs"]
mod in_process;

use common::{Engine, START_ID, Site, fake, item};
use jarvis_engine::domain::hold::continue_question;
use jarvis_engine::domain::{ItemId, Timestamp};
use serde_json::{Value, json};
use testkit::github::FakeGithub;

const BOARD: &str = "ProjectItems";
const BOARD_ERROR: &str = r#"{"message": "Validation Failed"}"#;
const ASKED: &str = "2026-11-01T12:05:00.000Z";

/// The board read fails for good from now on, until [`FakeGithub::stop_failing_on`].
fn board_down(fake: &FakeGithub) {
    fake.fail_on(BOARD, 422, BOARD_ERROR);
}

fn board_error(frame: &Value) -> bool {
    batch(frame)["boardError"].is_string()
}

fn board_read(frame: &Value) -> bool {
    batch(frame)["boardError"].is_null() && batch(frame)["boardAwaited"].is_null()
}

fn argv_has(call: &Value, word: &str) -> bool {
    call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .any(|arg| arg == word)
}

fn named(call: &Value, name: &str) -> bool {
    call["argv"]
        .as_array()
        .unwrap()
        .windows(2)
        .any(|pair| pair[0] == "--name" && pair[1] == name)
}

/// The `--resume` calls of gh-17, the Worker each test follows. Another Worker's resume is no
/// resume of it: acme-api-5's default fake turn ends with no result line, and its resume once
/// (`continue`) is its own (the 4-CPU failure of
/// `one_resume_and_one_start_across_the_outage_and_its_landing` counted it as gh-17's second).
fn resumes(site: &Site) -> usize {
    resumes_of(site, "gh-17")
}

/// The `--resume` calls of Worker `name`.
fn resumes_of(site: &Site, name: &str) -> usize {
    site.bg_calls()
        .iter()
        .filter(|call| argv_has(call, "--resume") && named(call, name))
        .count()
}

/// The `--bg` calls of Worker `name` that start it, no resume.
fn starts_of(site: &Site, name: &str) -> usize {
    site.bg_calls()
        .iter()
        .filter(|call| !argv_has(call, "--resume") && named(call, name))
        .count()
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

fn taken(frame: &Value, id: &str) -> bool {
    frame["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .any(|doc| doc["id"] == id && doc["doneAt"].is_string())
}

fn stored(site: &Site) -> Value {
    serde_json::from_str(&std::fs::read_to_string(site.path("data/store.json")).unwrap()).unwrap()
}

fn store(site: &Site, value: &Value) {
    std::fs::write(site.path("data/store.json"), value.to_string()).unwrap();
}

/// A batch past its gate's Yes with one agent at once: gh-17 started, with its id; acme-api-5
/// waits for the slot. The engine that ran it is gone.
fn left_by_an_engine(site: &Site, fake: &FakeGithub) {
    left_by_an_engine_with(site, fake, 1);
}

/// [`left_by_an_engine`] with `agents_at_once` agents at once: with 2, acme-api-5 starts too.
fn left_by_an_engine_with(site: &Site, fake: &FakeGithub, agents_at_once: u8) {
    let mut engine = in_process::serve(site, fake);
    engine.start_with(START_ID, agents_at_once);
    let settled = engine.settled(START_ID);
    engine.yes(&settled, "1793534400005-answer-g");
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["sessionId"].is_string());
}

/// A relaunch over a board that fails for good, read up to the frame that says so.
fn resumed_in_an_outage(site: &Site, fake: &FakeGithub) -> Engine {
    board_down(fake);
    let mut engine = in_process::serve(site, fake);
    engine.current_once(board_error);
    engine
}

/// Waits for the fake's log to hold a `--resume` of gh-17: a doc's commit comes before its call.
fn until_a_resume(site: &Site) {
    let bound = std::time::Instant::now() + common::WAIT;
    while resumes(site) == 0 {
        assert!(std::time::Instant::now() < bound, "no --resume");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn first_permission(frame: &Value) -> Option<(String, Value)> {
    frame["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, q)| q["kind"] == "permission")
        .map(|(id, q)| (id.clone(), q.clone()))
}

/// The ruling: with the board failing for good, a live Worker's permission wait asks its
/// Question and an Allow relays, one `--resume`; the landing hands nothing again.
#[test]
fn a_permission_wait_asks_and_an_allow_relays_through_the_outage() {
    let site = Site::new();
    let fake = fake();
    let holding: Value =
        serde_json::from_str(include_str!("../../fixtures/claude/workers/gh-20.json")).unwrap();
    site.worker_as("gh-17", Some(&holding));
    left_by_an_engine(&site, &fake);
    // The relaunch's reconcile then reads the held call at once, so the Question can land in
    // the snapshot the outage check reads (hosted CI, run 46241010973).
    until_it_waits(&site);

    let mut engine = resumed_in_an_outage(&site, &fake);
    let asked = engine.current_once(|frame| first_permission(frame).is_some());
    assert!(board_error(&asked), "still in the outage");
    let (question, q) = first_permission(&asked).unwrap();
    let id = "1793534400007-approval-p";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "approval", "question": question, "questionAskedAt": q["askedAt"],
        "decision": "allow", "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));

    let relayed = engine.until(|frame| taken(frame, id));
    assert!(
        board_error(&relayed),
        "the relay did not wait for the board"
    );
    until_a_resume(&site);
    assert_eq!(resumes(&site), 1, "one --resume");
    assert_eq!(starts_of(&site, "gh-17"), 1, "no second start");

    fake.stop_failing_on(BOARD);
    let landed = engine.until(board_read);
    assert!(item(&landed, "acme-demo-17")["worker"]["id"].is_string());
    assert_eq!(resumes(&site), 1, "the landing hands nothing again");
    assert_eq!(starts_of(&site, "gh-17"), 1, "no second start");
}

/// The trap of 0abfccc and 840d3a1: a held Worker gets a continue Yes during the outage, then
/// the board lands: exactly one `--resume`. An id-less start the engine died in waits for the
/// landing, where it runs exactly one `--bg`.
#[test]
fn one_resume_and_one_start_across_the_outage_and_its_landing() {
    let site = Site::new();
    let fake = fake();
    let mut file = held_on_99(&site, &fake);
    file["hud"]["items"]["acme-api-5"]["worker"] = json!({"state": "working", "port": null});
    store(&site, &file);

    let mut engine = resumed_in_an_outage(&site, &fake);
    let id = continue_yes(&mut engine);
    let answered = engine.until(|frame| taken(frame, id));
    assert!(
        board_error(&answered),
        "the continue did not wait for the board"
    );
    until_a_resume(&site);
    assert_eq!(
        starts_of(&site, "gh-5"),
        0,
        "the id-less start waits for the board"
    );

    fake.stop_failing_on(BOARD);
    let landed = engine
        .until(|frame| board_read(frame) && item(frame, "acme-api-5")["worker"]["id"].is_string());

    // Its `Resumed` lands past the landing, or before it: in `landed` itself, so the current
    // snapshot is read, not a next one (that waits for acme-api-5's next step). Two polls more
    // settle it: a second hand-out would be logged by then.
    engine.current_once(|frame| item(frame, "acme-demo-17")["worker"]["pending"].is_null());
    engine.after_probes(2);
    assert_eq!(resumes(&site), 1, "exactly one --resume");
    assert_eq!(
        starts_of(&site, "gh-5"),
        1,
        "exactly one --bg of the orphan"
    );
    // acme-api-5's default turn ends with no result line: its resume once, if it ran yet.
    assert!(resumes_of(&site, "gh-5") <= 1, "{:#?}", site.bg_calls());
    assert_eq!(starts_of(&site, "gh-17"), 1, "no second start");
    assert_eq!(batch(&landed)["state"], "open");
}

/// gh-17 past its first turn ("Blocked on #99.", no result line), its engine gone, and the
/// store it left edited to the hold's: the Item `blocked` "On Hold until #99", the Worker
/// `done` and `held`, the continue `confirm` asked. Returns the store to write (the caller may
/// add to it).
fn held_on_99(site: &Site, fake: &FakeGithub) -> Value {
    site.worker_as(
        "gh-17",
        Some(&json!({
            "turns": [{"delayMs": FIRST_TURN_MS, "text": "Blocked on #99."}],
            "onResume": [{"delayMs": 100, "text": "Went on.\nREADY: 5f06c59"}]
        })),
    );
    left_by_an_engine(site, fake);
    gone_before_its_turn_ended(site);
    until_its_turn_ended(site);
    let asked = continue_question(
        &ItemId::new("acme-demo-17").unwrap(),
        "17",
        &Timestamp::new(ASKED).unwrap(),
    );
    let mut file = stored(site);
    let held = &mut file["hud"]["items"]["acme-demo-17"];
    held["class"] = json!("blocked");
    held["next"] = json!("On Hold until #99");
    held["classBeforeHold"] = json!("todo");
    held["worker"]["state"] = json!("done");
    held["worker"]["held"] = json!(true);
    file["hud"]["questions"][CONTINUE] = serde_json::to_value(&asked).unwrap();
    file
}

/// The continue `confirm` of [`held_on_99`].
const CONTINUE: &str = "acme-demo-17-9";

/// Sends the Yes to [`CONTINUE`]; returns its doc's id.
fn continue_yes(engine: &mut Engine) -> &'static str {
    let id = "1793534400012-answer-c";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": CONTINUE, "questionAskedAt": ASKED, "answer": "Yes",
        "attachments": [], "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}));
    id
}

/// Ruling P5-R53 (the lost message of the review of 254cb50c): a live copy of gh-17 that
/// started less than `agents::CLOCK_SKEW` before the continue's Yes (the row a `--resume`
/// killed with its engine leaves, its call never logged) is no resume of that Yes: on its first
/// hand-out the Yes's resume has made no call. So it stops the copy and runs its own `--resume`
/// on the copy's session, with its text and the message queued while the Worker was held. The
/// Yes comes after the host's first reads, as a user's does (the executor's path,
/// `work::workers::resume_worker`); a Yes before the relaunch's reconcile is the domain's
/// `rules::reconciled`, which leaves a Worker with a pending resume to that resume.
#[test]
fn a_continue_yes_stops_a_recent_copy_and_resumes_it_with_its_text() {
    let site = Site::new();
    let fake = fake();
    let file = held_on_99(&site, &fake);
    store(&site, &file);
    let copy = "fake-lostcopy";
    plant_copy(&site, copy);

    let mut engine = in_process::serve(&site, &fake);
    after_agents_reads(&site, 2);
    engine.after_probes(2);
    let message = "1793534400013-message-m";
    engine.send(
        &json!({"type": "inbox.add", "req": message, "id": message, "doc": {
        "kind": "message", "item": "acme-demo-17", "text": "Mind the flaky login test.",
        "attachments": [], "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}),
    );
    engine.current_once(|frame| {
        frame["inbox"]
            .as_array()
            .unwrap()
            .iter()
            .any(|doc| doc["id"] == message)
    });
    let id = continue_yes(&mut engine);
    let resumed = engine.current_once(|frame| {
        taken(frame, id) && item(frame, "acme-demo-17")["worker"]["pending"].is_null()
    });
    engine.after_probes(2);

    let stops: Vec<Value> = site
        .log()
        .into_iter()
        .filter(|call| call["argv"][1] == "stop" && call["argv"][2] == copy)
        .collect();
    assert_eq!(stops.len(), 1, "one stop of the copy: {:#?}", site.log());
    let calls: Vec<Value> = site
        .bg_calls()
        .into_iter()
        .filter(|call| argv_has(call, "--resume") && named(call, "gh-17"))
        .collect();
    assert_eq!(calls.len(), 1, "one --resume: {calls:#?}");
    assert!(
        argv_has(&calls[0], "fake-lostcopy-session"),
        "on the copy's session: {:#?}",
        calls[0]
    );
    let stdin = calls[0]["stdin"].as_str().unwrap();
    assert!(
        stdin.contains("blockers are closed"),
        "the Yes's text: {stdin}"
    );
    assert!(
        stdin.contains("Mind the flaky login test."),
        "the message: {stdin}"
    );
    let worker = &item(&resumed, "acme-demo-17")["worker"];
    assert_ne!(worker["id"], copy, "the new row, not the copy");
    assert!(worker["id"].is_string());
    assert!(worker["pending"].is_null());
}

/// Ruling P5-R53: on its first hand-out the continue Yes's resume stops a recent copy of gh-17
/// before its own `--resume`. A copy whose stop does not take fails the resume loudly and runs
/// no call: two sessions never run in one worktree.
#[test]
fn a_continue_yes_whose_recent_copy_does_not_stop_fails_and_runs_no_resume() {
    let site = Site::new();
    let fake = fake();
    let file = held_on_99(&site, &fake);
    store(&site, &file);
    plant_copy(&site, "fake-hungcopy");
    testkit::workers::update_rows(site.claude_config(), |rows| {
        for row in rows.iter_mut().filter(|row| row["id"] == "fake-hungcopy") {
            row["_unstoppable"] = json!(true);
        }
    })
    .unwrap();

    let mut engine = in_process::serve(&site, &fake);
    after_agents_reads(&site, 2);
    engine.after_probes(2);
    continue_yes(&mut engine);
    let failed = engine.current_once(|frame| {
        history(frame, "acme-demo-17")
            .iter()
            .any(|line| line.contains("did not stop"))
    });

    assert_eq!(resumes(&site), 0, "no --resume: {:#?}", site.bg_calls());
    assert_ne!(
        item(&failed, "acme-demo-17")["worker"]["id"],
        "fake-hungcopy"
    );
}

/// Waits for `count` more `claude agents` calls in the fake's log than now.
fn after_agents_reads(site: &Site, count: usize) {
    let reads = |site: &Site| {
        site.log()
            .iter()
            .filter(|call| call["argv"][1] == "agents")
            .count()
    };
    let target = reads(site) + count;
    let bound = std::time::Instant::now() + common::WAIT;
    while reads(site) < target {
        assert!(std::time::Instant::now() < bound, "no agents read");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A live row of gh-17 under the demo clone, `id`, started now: the copy a `--resume` the engine
/// died in leaves behind, its call never logged.
fn plant_copy(site: &Site, id: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    testkit::workers::update_rows(site.claude_config(), |rows| {
        rows.push(json!({
            "id": id, "sessionId": format!("{id}-session"), "name": "gh-17",
            "cwd": site.clone_path("demo"), "kind": "background", "pid": null,
            "startedAt": u64::try_from(now).unwrap(), "status": "busy", "state": "working"}));
    })
    .unwrap();
}

/// Waits for gh-17's fake row to show its turn held on a call (`waitingFor`), as the store
/// left it: the held call is there before the relaunch.
fn until_it_waits(site: &Site) {
    until_gh17_row(site, "the turn did not wait", |row| {
        row["waitingFor"].is_string()
    });
}

/// How long gh-17's first turn runs when a test edits the store after it ended: past the end
/// of the engine that started it. That engine resumes a turn that ends with no result line
/// (the resume once), and a drop kills the `--resume` after the fake made its row but before
/// it logged the call: the relaunch then adopts that row as the resume it waits on and sends
/// none (4-CPU runs, 2026-11-29). A second is many times what the start's commit takes.
const FIRST_TURN_MS: u64 = 1000;

/// Asserts that gh-17's first turn still runs now that the engine that started it is gone, so
/// that engine did not act on its end ([`FIRST_TURN_MS`]).
fn gone_before_its_turn_ended(site: &Site) {
    let ended = testkit::workers::read_rows(site.claude_config())
        .unwrap()
        .iter()
        .any(|row| row["name"] == "gh-17" && row["_ended"] == true);
    assert!(
        !ended,
        "gh-17's first turn ended before its engine was gone: raise FIRST_TURN_MS"
    );
}

/// Waits for gh-17's fake row to show an ended turn, as the store left it: its first turn
/// over before the relaunch's resume.
fn until_its_turn_ended(site: &Site) {
    until_gh17_row(site, "the turn did not end", |row| row["_ended"] == true);
}

/// Waits for gh-17's fake row to hold `matches`; panics with `why` past [`common::WAIT`].
fn until_gh17_row(site: &Site, why: &str, matches: impl Fn(&Value) -> bool) {
    let holds = || {
        testkit::workers::read_rows(site.claude_config())
            .unwrap()
            .iter()
            .any(|row| row["name"] == "gh-17" && matches(row))
    };
    let bound = std::time::Instant::now() + common::WAIT;
    while !holds() {
        assert!(std::time::Instant::now() < bound, "{why}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A Worker of gh-17 whose first turn ended, and a resume of it the engine committed and did not
/// see land, in the store: `stop` is the row to stop first. `fixture` plays the resume's `PR:`.
fn a_pending_resume_left(site: &Site, fake: &FakeGithub, extra: &Value, stop: bool) {
    a_pending_resume_left_with(site, fake, extra, stop, 1);
}

/// [`a_pending_resume_left`] with `agents_at_once` agents at once.
fn a_pending_resume_left_with(
    site: &Site,
    fake: &FakeGithub,
    extra: &Value,
    stop: bool,
    agents_at_once: u8,
) {
    let mut worker = json!({
        "turns": [{"delayMs": FIRST_TURN_MS, "text": "Looked at it."}],
        "onResume": [{"delayMs": 100, "text": "Did it.\nREADY: 5f06c59"}]
    });
    worker
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    site.worker_as("gh-17", Some(&worker));
    left_by_an_engine_with(site, fake, agents_at_once);
    gone_before_its_turn_ended(site);
    until_its_turn_ended(site);
    let mut file = stored(site);
    let stored = &mut file["hud"]["items"]["acme-demo-17"]["worker"];
    stored["state"] = json!("working");
    stored["delivered"] = json!(true);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    stored["pending"] = json!({"type": "resume",
        "stop": if stop { stored["id"].clone() } else { Value::Null },
        "sessionId": stored["sessionId"], "text": "Go on.", "since": now, "rule": null});
    store(site, &file);
}

/// The exactly-once rule itself: a pending resume stored at the relaunch, an ended row, the board
/// up and a slow `--resume`: the landing comes while the call is in flight, with `worker.pending`
/// still set, and hands nothing again.
#[test]
fn the_landing_does_not_run_a_resume_in_flight_again() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    a_pending_resume_left(&site, &fake, &json!({"resumeDelayMs": 2000}), false);

    let mut engine = in_process::serve(&site, &fake);
    let done = engine.current_once(|frame| {
        history(frame, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("PR #"))
    });

    assert!(board_read(&done));
    assert_eq!(resumes(&site), 1, "{:#?}", site.bg_calls());
    assert_eq!(starts_of(&site, "gh-17"), 1, "no second start");
}

/// Final review I3: a host down with no scan yet holds no clones, and a resume handed out then
/// waits for its scan: it is no "no host holds a clone" that fails the Worker and loses it.
#[test]
fn a_resume_waits_for_a_host_that_has_not_scanned() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    a_pending_resume_left(&site, &fake, &json!({}), true);

    let mut engine =
        in_process::serve_after_a_failed_launch(&site, &fake, jarvis_engine::host::SCAN_OWED_WAIT);
    let done = engine.current_once(|frame| {
        let it = item(frame, "acme-demo-17");
        assert_ne!(it["class"], "blocked", "{it}");
        history(frame, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("PR #"))
    });

    assert_eq!(resumes(&site), 1, "{:#?}", site.bg_calls());
    assert_eq!(item(&done, "acme-demo-17")["class"], "in-review");
}

/// The wait for a host's first scan is bounded (the coordinator's ruling): past it the Stop fails
/// as it did before, the Item says which host, and a `retry` works.
#[test]
fn a_host_that_owes_its_scan_past_the_wait_says_so() {
    let site = Site::new();
    let fake = fake();
    // Two agents at once: acme-api-5's Worker holds one slot, and the retry takes the other.
    a_pending_resume_left_with(&site, &fake, &json!({}), true, 2);

    let mut engine = in_process::serve_after_a_failed_launch(
        &site,
        &fake,
        std::time::Duration::from_millis(300),
    );
    let blocked = engine.current_once(|frame| item(frame, "acme-demo-17")["class"] == "blocked");

    assert_eq!(
        item(&blocked, "acme-demo-17")["next"],
        "worker could not stop: host This machine has not scanned its clones"
    );
    let id = "1793534400014-command-r";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "command", "type": "retry", "item": "acme-demo-17",
        "at": "2026-11-01T12:08:00.000Z", "doneAt": null, "note": null}}));
    let retried = engine.current_once(|frame| {
        history(frame, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("retried on "))
    });
    assert_ne!(item(&retried, "acme-demo-17")["class"], "blocked");
}

/// `fixtures/github-prs`: past the Yes #32 (not the app's) is followed, with reviewer-b's
/// approval missing. The engine that ran it is gone.
fn prs_left_by_an_engine(site: &Site, fake: &FakeGithub, guard: bool) {
    let mut engine = in_process::serve_with(site, fake, guard);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    engine.yes(&settled, "1793534400005-answer-g");
    engine.until(|frame| taken(frame, "1793534400005-answer-g"));
}

fn prs_fake() -> FakeGithub {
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

/// The ruling: a followed PR merges during the outage: the gate's Yes comes in it, and #21 is
/// ready. Its card's move needs the board's cards, so it goes at the landing, once; nothing
/// starts before that.
#[test]
fn a_followed_pr_merges_during_the_outage_and_its_card_moves_at_the_landing() {
    let site = Site::new();
    let fake = prs_fake();
    {
        let mut first = in_process::serve(&site, &fake);
        first.set_up_board();
        first.start(START_ID);
        first.settled(START_ID);
    }

    let mut engine = resumed_in_an_outage(&site, &fake);
    // A serve sets up the plain test Setup: the one that moves cards again.
    engine.set_up_board();
    let plan = engine.current();
    engine.yes(&plan, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", "313131313131", "1793534400006-answer-m");

    let merged =
        engine.until(|frame| history(frame, "acme-demo-21").contains(&"merged".to_owned()));
    assert!(board_error(&merged), "the merge did not wait for the board");
    assert!(
        fake.mutations()
            .iter()
            .any(|mutation| mutation["operationName"] == "MergePullRequest"),
        "{:?}",
        fake.mutations()
    );
    assert!(
        !fake
            .mutations()
            .iter()
            .any(|mutation| mutation["operationName"] == "MoveStatus"),
        "the card waits for the board"
    );

    fake.stop_failing_on(BOARD);
    let moved = engine.until(|frame| {
        board_read(frame) && history(frame, "acme-demo-21").contains(&"moved to Done".to_owned())
    });
    assert_eq!(item(&moved, "acme-demo-21")["class"], "done");
    let card_moves = fake
        .mutations()
        .iter()
        .filter(|mutation| mutation["operationName"] == "MoveStatus")
        .count();
    assert_eq!(card_moves, 1, "{:?}", fake.mutations());
}

/// The guard and the outage meet: under `--write-guard` nothing starts either way, and a thread
/// on a followed PR during the outage is one "would send fix" line, with no mutation.
#[test]
fn under_the_guard_an_outage_follows_a_pr_and_holds_its_fix() {
    let site = Site::new();
    let fake = prs_fake();
    prs_left_by_an_engine(&site, &fake, true);

    board_down(&fake);
    let mut engine = in_process::serve_with(&site, &fake, true);
    engine.current_once(board_error);
    fake.add_thread("acme/demo", 31, "reviewer-b").unwrap();

    let held = engine.until(|frame| {
        history(frame, "acme-demo-21")
            .iter()
            .any(|line| line.starts_with("would send fix: review"))
    });

    assert!(board_error(&held));
    assert_eq!(site.bg_calls(), Vec::<Value>::new(), "no --bg nor --resume");
    assert_eq!(fake.mutations(), Vec::<Value>::new(), "no mutation");
}

/// The ruling: no new start until the board reads. A slot freed during the outage starts
/// nothing; the landing starts the Item that waited for it, once, and nothing starts twice.
/// (Before user-flow P3 a Max starts raised during the outage started nothing either: the
/// caps are gone, and Task 3's `batchSettings` doc is the next lever of that kind.)
#[test]
fn no_new_start_until_the_board_reads() {
    let site = Site::new();
    site.publishable();
    let fake = fake();
    let pr: Value =
        serde_json::from_str(include_str!("../../fixtures/claude/workers/gh-17.json")).unwrap();
    site.worker_as("gh-17", Some(&pr));
    left_by_an_engine(&site, &fake);

    let mut engine = resumed_in_an_outage(&site, &fake);
    // A result's commit dispatches nothing: the agents poll reads gh-17's `PR:` line, which
    // frees the one slot. The line can land in the frame the outage check read, and the outage
    // publishes nothing more until the minute's poll: the current snapshot is read.
    let read = engine.current_once(|frame| {
        history(frame, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("PR #"))
    });
    assert!(board_error(&read), "still in the outage");
    assert!(
        item(&read, "acme-api-5")["worker"].is_null(),
        "the result's commit dispatches nothing"
    );
    assert_eq!(starts_of(&site, "gh-5"), 0, "no new start in the outage");

    fake.stop_failing_on(BOARD);
    let started = engine.until(|frame| item(frame, "acme-api-5")["worker"]["id"].is_string());
    assert!(board_read(&started));
    assert_eq!(
        starts_of(&site, "gh-5"),
        1,
        "started once, past the landing"
    );
    assert_eq!(starts_of(&site, "gh-17"), 1, "no second start");
}
