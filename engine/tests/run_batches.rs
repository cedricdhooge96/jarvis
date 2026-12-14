//! Many batches and loose work end to end (user-flow P3 Task 3): the real `jarvis-engine serve`
//! with the fake GitHub, the stub `gh` and the fake `claude` of `common`. Batch `b1` follows the
//! recorded acme board, batch `b2` a list of one issue (acme/demo#101, open and not on the
//! board), and a request makes loose work beside them. Every wait reads observable state (a
//! snapshot, the fake's log), bounded by `common::WAIT`. Unix only.

#![cfg(unix)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;

#[expect(
    dead_code,
    reason = "each test file uses its own part of the in-process helpers"
)]
#[path = "common/in_process.rs"]
mod in_process;

use common::{Engine, START_ID, Site, batch_gate, card_items, fake, item};
use serde_json::{Value, json};
use testkit::github::IssueEdit;

/// The `newBatch` doc of the second batch, `b2`.
const SECOND: &str = "1793534400020-start-b2";
/// The first request: loose work.
const REQUEST: &str = "1793534400030-request-r1";

/// Sends the `request` doc `id` of a text that names the acme/api clone (`api`), then, once its
/// issue draft is asked (D12), Continue without an issue: its request Item follows.
fn request(engine: &mut Engine, id: &str, text: &str) {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "request", "type": "text", "repo": null, "text": text, "attachments": [],
        "at": "2026-11-01T12:04:00.000Z", "doneAt": null, "note": null}}));
    common::answer_draft(engine, id, false);
}

/// Whether batch `id` of `frame` is open and asks its start card (`<id>-<k>`).
fn at_its_gate(frame: &Value, id: &str) -> bool {
    let open = frame["state"]["workspace"]["batches"][id]["state"] == "open";
    let asks = frame["state"]["questions"]
        .as_object()
        .is_some_and(|questions| {
            questions.iter().any(|(question, asked)| {
                batch_gate(question)
                    && question.starts_with(&format!("{id}-"))
                    && asked["kind"] == "start"
            })
        });
    open && asks
}

/// The open start card of batch `id` in `frame`.
fn card_of<'a>(frame: &'a Value, id: &str) -> &'a Value {
    frame["state"]["questions"]
        .as_object()
        .and_then(|questions| {
            questions
                .iter()
                .filter(|(question, _)| {
                    batch_gate(question) && question.starts_with(&format!("{id}-"))
                })
                .map(|(_, asked)| asked)
                .next_back()
        })
        .unwrap_or(&Value::Null)
}

/// §10 rule 8 in `frame`: acme-demo-17 stays in b1; b2's start card lists it "in batch" b1 and
/// does not count it.
fn claimed_once(frame: &Value) {
    assert_eq!(item(frame, "acme-demo-17")["batch"], "b1");
    let card = card_of(frame, "b2");
    let listed = card["rows"].as_array().and_then(|rows| {
        rows.iter()
            .find(|row| row["item"] == "acme-demo-17")
            .map(|row| row["inBatch"].clone())
    });
    assert_eq!(listed, Some(json!("My iteration in acme/7")), "{card}");
    let counted = card_items(card).contains(&"acme-demo-17".to_owned());
    assert!(!counted, "{card}");
}

/// Whether the loose Item `id` of `frame` is rated.
fn rated_loose(frame: &Value, id: &str) -> bool {
    item(frame, id)["tier"].is_string() && item(frame, id)["batch"].is_null()
}

/// Two batches and the loose work run side by side; b2's list names an Item of b1, which stays
/// there, listed and not counted (Review Focus 3), before and after a restart. After it each
/// open batch reads its source again (a title changed while the engine was down shows), and the
/// loose group's task runs again (a new request is taken and rated).
#[test]
fn a_restart_resumes_every_open_batch_and_the_loose_work() {
    let site = Site::new();
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    first.settled(START_ID);
    first.start_list(SECOND, &["acme/demo#17", "acme/demo#101"]);
    request(&mut first, REQUEST, "the api times out");
    let side_by_side = first.until(|frame| {
        at_its_gate(frame, "b1")
            && at_its_gate(frame, "b2")
            && item(frame, "acme-demo-101")["batch"] == "b2"
            && rated_loose(frame, "acme-api-req-1")
    });
    claimed_once(&side_by_side);
    drop(first);

    // While the engine is down, an issue of each batch changes its title.
    for (issue, title) in [
        ("acme/demo#17", "Sort the list"),
        ("acme/demo#101", "Invoices v2"),
    ] {
        let edit = IssueEdit {
            title: Some(title.to_owned()),
            body: None,
            state: None,
            comment: None,
        };
        fake.edit_issue(issue, edit).unwrap();
    }

    let mut second = Engine::serve(&site, &fake);
    let resumed = second.current_once(|frame| {
        at_its_gate(frame, "b1")
            && at_its_gate(frame, "b2")
            && item(frame, "acme-demo-17")["title"] == "Sort the list"
            && item(frame, "acme-demo-101")["title"] == "Invoices v2"
    });
    claimed_once(&resumed);
    assert_eq!(item(&resumed, "acme-demo-101")["batch"], "b2");
    assert!(
        rated_loose(&resumed, "acme-api-req-1"),
        "the loose Item stays"
    );

    request(&mut second, "1793534400031-request-r2", "the api is slow");
    let loose = second.current_once(|frame| rated_loose(frame, "acme-api-req-2"));
    assert!(at_its_gate(&loose, "b1") && at_its_gate(&loose, "b2"));
}

/// Why a read fails when no host's `gh` is logged in.
const NO_GH: &str = "no host has a logged-in gh: log in with `gh auth login` on a host, or Rescan in Settings, Hosts";

/// The batch `id` of `frame`.
fn batch_of<'a>(frame: &'a Value, id: &str) -> &'a Value {
    &frame["state"]["workspace"]["batches"][id]
}

/// R3 (`run_start`'s `a_gh_auth_login_after_connect_is_seen_by_the_next_start`): a `gh auth
/// login` after the host connected is seen by a second batch begun then, without a Rescan; the
/// first batch, which showed `NO_GH`, reads too.
#[test]
fn a_gh_auth_login_after_connect_is_seen_by_the_next_batch() {
    let site = Site::new();
    site.log_out();
    let fake = fake();
    let mut engine = in_process::serve_logged_out(&site, &fake);
    engine.start(START_ID);
    let unread = engine.until(|frame| batch_of(frame, "b1")["boardError"] == NO_GH);
    assert_eq!(batch_of(&unread, "b1")["state"], "booting");

    site.log_in();
    engine.start_list(SECOND, &["acme/demo#101"]);
    let read = engine.until(|frame| {
        item(frame, "acme-demo-101")["batch"] == "b2"
            && batch_of(frame, "b1")["boardError"].is_null()
    });
    assert!(
        batch_of(&read, "b2")["boardError"].is_null(),
        "{}",
        batch_of(&read, "b2")
    );
    assert_eq!(item(&read, "acme-demo-17")["batch"], "b1");
}

/// R3 (`run_resume`'s `a_run_killed_before_its_board_commit_asks_a_fresh_gate`, D13): a second
/// batch whose engine stopped before its Board commit (the store shows it booting, not boarded,
/// with no Item and no start card yet) reads its source again after the restart and asks its
/// start card, while the first keeps its own.
#[test]
fn a_batch_killed_before_its_board_commit_asks_a_fresh_start_card() {
    let site = Site::new();
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    first.settled(START_ID);
    first.start_list(SECOND, &["acme/demo#101"]);
    first.until(|frame| at_its_gate(frame, "b2"));
    drop(first);

    // The store as an engine killed before b2's Board commit left it.
    let path = site.path("data/store.json");
    let mut stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let hud = &mut stored["hud"];
    hud["workspace"]["batches"]["b2"]["state"] = json!("booting");
    hud["workspace"]["batches"]["b2"]
        .as_object_mut()
        .unwrap()
        .remove("boarded");
    let _made = hud["items"]
        .as_object_mut()
        .unwrap()
        .remove("acme-demo-101")
        .expect("the store holds b2's Item");
    let questions = hud["questions"].as_object_mut().unwrap();
    questions.retain(|id, _| !id.starts_with("b2-"));
    std::fs::write(&path, stored.to_string()).unwrap();

    let mut second = Engine::serve(&site, &fake);
    let both = second.current_once(|frame| {
        at_its_gate(frame, "b1")
            && at_its_gate(frame, "b2")
            && item(frame, "acme-demo-101")["batch"] == "b2"
    });
    assert_eq!(item(&both, "acme-demo-17")["batch"], "b1");
}

/// The `addWork` doc `id` of `refs`.
fn add_work(engine: &mut Engine, id: &str, refs: &[&str]) {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "addWork", "refs": refs, "hold": false,
        "at": "2026-11-01T12:05:00.000Z", "doneAt": null, "note": null}}));
}

/// Whether `fake` was asked to read issue #`number` (`ReadIssues`) since its request `from`.
fn read_issue_since(fake: &testkit::github::FakeGithub, from: usize, number: u32) -> bool {
    fake.requests().iter().skip(from).any(|request| {
        request.body.as_ref().is_some_and(|body| {
            body["operationName"] == "ReadIssues"
                && body["variables"].as_object().is_some_and(|variables| {
                    variables.values().any(|value| *value == json!(number))
                })
        })
    })
}

/// R13: an Add work link is followed at once by the loose group's task that runs already: no
/// restart. Its read lands, and a later change of its issue (a new title) is read by the loose
/// group's probe (in process: a probe every quarter second).
#[test]
fn an_added_link_is_read_without_a_restart() {
    let site = Site::new();
    let fake = fake();
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    request(&mut engine, REQUEST, "the api times out");
    engine.until(|frame| rated_loose(frame, "acme-api-req-1"));

    let before = fake.requests().len();
    add_work(&mut engine, "1793534400040-add-work-a", &["acme/demo#101"]);
    engine.until(|frame| rated_loose(frame, "acme-demo-101"));
    assert!(read_issue_since(&fake, before, 101), "the link is read");

    let edit = IssueEdit {
        title: Some("Invoices v2".to_owned()),
        body: None,
        state: None,
        comment: None,
    };
    fake.edit_issue("acme/demo#101", edit).unwrap();
    let changed = engine.until(|frame| item(frame, "acme-demo-101")["title"] == "Invoices v2");
    assert!(item(&changed, "acme-demo-101")["batch"].is_null());
    assert_eq!(
        item(&changed, "acme-demo-101")["source"],
        "hud",
        "still the HUD's"
    );
}

/// R13: an Add work link whose read a restart lost (the doc taken, its Item not in the store)
/// is read again when the engine resumes, and becomes the loose Item.
#[test]
fn a_lost_add_work_read_is_sent_again_after_a_restart() {
    let site = Site::new();
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    first.settled(START_ID);
    add_work(&mut first, "1793534400040-add-work-a", &["acme/demo#101"]);
    first.until(|frame| rated_loose(frame, "acme-demo-101"));
    drop(first);

    // The store as an engine killed before the read landed left it.
    let path = site.path("data/store.json");
    let mut stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let _made = stored["hud"]["items"]
        .as_object_mut()
        .unwrap()
        .remove("acme-demo-101")
        .expect("the store holds the added Item");
    std::fs::write(&path, stored.to_string()).unwrap();

    let before = fake.requests().len();
    let mut second = Engine::serve(&site, &fake);
    let read = second.current_once(|frame| rated_loose(frame, "acme-demo-101"));
    assert!(
        read_issue_since(&fake, before, 101),
        "the link is read again"
    );
    assert_eq!(item(&read, "acme-demo-17")["batch"], "b1");
}

/// Ruling R18: an Item's work follows it through a claim. A loose Item (an Add work link,
/// started once rated) has its push in flight (the origin's `pre-receive` hook holds it) when a
/// new batch's list names it: it joins the batch, and the push the executor runs is its one
/// push (the hook runs with the site's sandbox `PATH`: only shell builtins and `/bin/sleep`). No second push and no second check run start in its worktree; once the hook lets the
/// push through, its PR opens once.
#[test]
fn a_running_loose_item_that_joins_a_batch_pushes_once() {
    let site = Site::new();
    site.publishable();
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/claude/workers/gh-17.json")).unwrap();
    site.worker_as("gh-17", Some(&fixture));
    let hook = site.origin_of("demo").join("hooks/pre-receive");
    let pushes = site.path("pushes.log");
    let release = site.path("release-the-push");
    testkit::proc::script(
        &hook,
        &format!(
            "#!/bin/sh\necho push >> '{log}'\nwhile [ ! -f '{release}' ]; do /bin/sleep 0.1; done\nwhile read -r _; do :; done\n",
            log = pushes.display(),
            release = release.display(),
        ),
    );
    let pushes_so_far = || {
        std::fs::read_to_string(&pushes)
            .unwrap_or_default()
            .lines()
            .count()
    };
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    add_work(&mut engine, "1793534400040-add-work-a", &["acme/demo#17"]);
    let deadline = std::time::Instant::now() + common::WAIT;
    while pushes_so_far() == 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the loose Item pushes"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    engine.start_list(SECOND, &["acme/demo#17"]);
    let joined = engine.until(|frame| item(frame, "acme-demo-17")["batch"] == "b1");
    assert!(
        history(&joined, "acme-demo-17")
            .iter()
            .any(|line| line.starts_with("joined ")),
        "{}",
        item(&joined, "acme-demo-17")
    );
    // The new batch is open while the push is held (no row of it to start: no start card),
    // and a second push would have begun by now.
    engine.until(|frame| frame["state"]["workspace"]["batches"]["b1"]["state"] == "open");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert_eq!(pushes_so_far(), 1, "no second push while the first is held");
    std::fs::write(&release, "").unwrap();

    let opened = engine.until(|frame| item(frame, "acme-demo-17")["class"] == "in-review");
    assert_eq!(pushes_so_far(), 1, "one push");
    let lines = history(&opened, "acme-demo-17");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("pushed worktree-gh-17 at "))
            .count(),
        1,
        "{lines:?}"
    );
    assert_eq!(
        lines.iter().filter(|line| line.starts_with("PR #")).count(),
        1,
        "{lines:?}"
    );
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

/// The probes of the GraphQL `operation` the fake served so far.
fn served(fake: &testkit::github::FakeGithub, operation: &str) -> usize {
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

/// Ruling R21: a closed batch's reader finishes the writes it holds and starts no new read.
/// Batch b1 follows the board (its probes are `ProbeProject`, a quarter second apart in
/// process); after its close no `ProbeProject` goes out, while GitHub answers all along.
#[test]
fn a_closed_reader_starts_no_new_read() {
    let site = Site::new();
    let fake = fake();
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    let probing = served(&fake, "ProbeProject");
    let since = std::time::Instant::now();
    let deadline = since + common::WAIT;
    while served(&fake, "ProbeProject") < probing + 2 {
        assert!(std::time::Instant::now() < deadline, "b1 probes its board");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let two_probes = since.elapsed().max(std::time::Duration::from_secs(1));

    // The loose group rates b1's Items again (their hash read without the project differs),
    // and the recorded facts lack some: each such read is refused for good, never a back-off.
    fake.fail_on(
        "ReadRatingFacts",
        200,
        r#"{"data":null,"errors":[{"type":"NOT_FOUND","message":"Could not resolve to an Issue."}]}"#,
    );
    engine.send(
        &json!({"type": "inbox.add", "req": "c", "id": "1793534400090-batch-settings-c",
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}),
    );
    engine.until(|frame| frame["state"]["workspace"]["batches"]["b1"]["state"] == "closed");
    // A probe that was going out as the close came may land; none starts after it.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let board = served(&fake, "ProbeProject");
    // Three times the time b1 took for its two probes before the close.
    std::thread::sleep(two_probes * 3);

    assert_eq!(
        served(&fake, "ProbeProject"),
        board,
        "no probe of the closed batch"
    );
    let now = engine.current();
    assert_eq!(
        now["github"]["state"], "ok",
        "GitHub answered all along, so a probe would have gone: {}",
        now["github"]
    );
}

/// The `joined <name>` lines of Item `id` in `frame`.
fn joined_lines(frame: &Value, id: &str) -> usize {
    history(frame, id)
        .iter()
        .filter(|line| line.starts_with("joined "))
        .count()
}

/// Review Focus 3, the join half across a restart (M6): a loose Add work link survives a
/// restart; a new batch whose list names it then takes it in (`joined <name>`, once), and it
/// is still that batch's, joined once, after a second restart.
#[test]
fn a_loose_item_joins_a_new_batch_across_a_restart() {
    let site = Site::new();
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    first.settled(START_ID);
    add_work(&mut first, "1793534400040-add-work-a", &["acme/demo#101"]);
    first.until(|frame| rated_loose(frame, "acme-demo-101"));
    drop(first);

    let mut second = Engine::serve(&site, &fake);
    second.current_once(|frame| rated_loose(frame, "acme-demo-101"));
    second.start_list(SECOND, &["acme/demo#101"]);
    let joined = second.until(|frame| item(frame, "acme-demo-101")["batch"] == "b2");
    assert_eq!(
        joined_lines(&joined, "acme-demo-101"),
        1,
        "{}",
        item(&joined, "acme-demo-101")
    );
    second.until(|frame| at_its_gate(frame, "b2"));
    drop(second);

    let mut third = Engine::serve(&site, &fake);
    let resumed = third.current_once(|frame| at_its_gate(frame, "b2"));
    assert_eq!(item(&resumed, "acme-demo-101")["batch"], "b2");
    assert_eq!(joined_lines(&resumed, "acme-demo-101"), 1);
}

/// I3 (R11): acme/demo#18 is the umbrella of #17 and #25. Batch b1 lists #17 alone; b2, begun
/// after it, lists #18 alone: its board read knows #17 is b1's, so #18 is an umbrella, never
/// a `todo` a Worker could start on.
#[test]
fn an_umbrella_whose_children_are_in_another_batch_is_an_umbrella() {
    let site = Site::new();
    let fake = fake();
    let mut engine = in_process::serve(&site, &fake);
    engine.start_list("1793534400010-start-b1", &["acme/demo#17"]);
    engine.until(|frame| item(frame, "acme-demo-17")["batch"] == "b1");
    engine.start_list(SECOND, &["acme/demo#18"]);
    let read = engine.until(|frame| item(frame, "acme-demo-18")["batch"] == "b2");

    assert_eq!(
        item(&read, "acme-demo-18")["class"],
        "umbrella",
        "{}",
        item(&read, "acme-demo-18")
    );
}

/// I3, the other order: b1 lists the umbrella #18 alone (no child known: `todo`); once b2
/// takes its child #17, b1's reader reads #18 again and classifies it an umbrella.
#[test]
fn an_umbrella_read_before_its_childrens_batch_becomes_an_umbrella() {
    let site = Site::new();
    let fake = fake();
    // The recorded facts lack #18's rating facts: its rating is refused for good, never a
    // back-off that would hold the probe.
    fake.fail_on(
        "ReadRatingFacts",
        200,
        r#"{"data":null,"errors":[{"type":"NOT_FOUND","message":"Could not resolve to an Issue."}]}"#,
    );
    let mut engine = in_process::serve(&site, &fake);
    engine.start_list("1793534400010-start-b1", &["acme/demo#18"]);
    let first = engine.until(|frame| item(frame, "acme-demo-18")["batch"] == "b1");
    assert_eq!(item(&first, "acme-demo-18")["class"], "todo");
    engine.start_list(SECOND, &["acme/demo#17"]);

    engine.until(|frame| {
        item(frame, "acme-demo-17")["batch"] == "b2"
            && item(frame, "acme-demo-18")["class"] == "umbrella"
    });
}

/// I6 (R17) across a restart: the loose group (a request about acme/api) holds a trust card of
/// acme/api's clone, asked after b1 and the loose group began. After the restart b1's board
/// read keeps failing, so b1 awaits its Board commit; the loose group's landed. The user's Yes
/// is taken at once (no note): it waits for no batch's board read.
#[test]
fn a_trust_answer_after_a_restart_waits_for_no_batchs_board_read() {
    let site = Site::new();
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    first.settled(START_ID);
    request(&mut first, REQUEST, "the api times out");
    first.until(|frame| rated_loose(frame, "acme-api-req-1"));
    drop(first);

    // The store with the trust card the loose group asked, as an older engine left it open.
    let path = site.path("data/store.json");
    let mut stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let asked_at = jarvis_engine::domain::Timestamp::from_epoch_millis(i64::try_from(now).unwrap());
    let asked_at = asked_at.as_str().to_owned();
    stored["hud"]["questions"]["repo-acme-api-1"] = json!({
        "kind": "confirm", "item": null, "repo": "acme/api",
        "question": "Trust /c/api for Workers?", "recommended": "Yes",
        "evidence": "Claude Code refuses a `--bg` session in a folder you have not trusted. Yes writes the trust entry on host local, as the trust prompt would.",
        "options": ["Yes", "No"], "draft": null, "askedAt": asked_at});
    std::fs::write(&path, stored.to_string()).unwrap();
    fake.fail_on(
        "ProjectItems",
        200,
        r#"{"data":null,"errors":[{"type":"FORBIDDEN","message":"Resource not accessible."}]}"#,
    );

    let mut second = Engine::serve(&site, &fake);
    second.until(|frame| !batch_of(frame, "b1")["boardError"].is_null());
    second.send(
        &json!({"type": "inbox.add", "req": "t", "id": "1793534400050-answer-t",
        "doc": {"kind": "answer", "question": "repo-acme-api-1", "questionAskedAt": asked_at,
        "answer": "Yes", "attachments": [], "at": "2026-11-01T12:05:00.000Z", "doneAt": null,
        "note": null}}),
    );
    let taken = second.until(|frame| {
        frame["inbox"].as_array().is_some_and(|inbox| {
            inbox
                .iter()
                .any(|entry| entry["id"] == "1793534400050-answer-t" && entry["doneAt"].is_string())
        })
    });

    let doc = taken["inbox"]
        .as_array()
        .and_then(|inbox| {
            inbox
                .iter()
                .find(|entry| entry["id"] == "1793534400050-answer-t")
        })
        .cloned()
        .unwrap_or_default();
    assert!(doc["note"].is_null(), "{doc}");
    assert!(
        !batch_of(&taken, "b1")["boardError"].is_null(),
        "b1 still awaits its board read"
    );
}

/// The PRs fake (`fixtures/github/prs/`), its limits resetting later.
#[expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]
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

/// Final review I1: a list whose last Item follows an open PR with no Worker of its own. Its
/// merge makes it `done` and ends the batch in the same commit; the card move that commit
/// sends still goes out (the loose group's reader takes it), and the move lands on the Item.
#[test]
fn the_last_items_card_move_goes_out_when_its_merge_ends_the_batch() {
    let site = Site::new();
    let fake = prs_fake();
    let head = "3131313131313131313131313131313131313131";
    fake.push_head("acme/demo", 31, head).unwrap();
    fake.add_review("acme/demo", 31, "reviewer-a", "APPROVED")
        .unwrap();
    fake.set_mergeable("acme/demo", 31, "MERGEABLE").unwrap();
    let mut engine = in_process::serve(&site, &fake);
    engine.set_up_board();
    engine.start_list(SECOND, &["acme/demo#21"]);
    let settled = engine.until(|frame| at_its_gate(frame, "b1"));
    assert!(
        item(&settled, "acme-demo-21")["worker"].is_null(),
        "no Worker"
    );
    engine.yes(&settled, "1793534400005-answer-g");
    engine.merge_now("acme-demo-21", &head[..12], "1793534400006-answer-m");

    let ended = engine.until(|frame| batch_of(frame, "b1")["state"] == "done");
    assert_eq!(item(&ended, "acme-demo-21")["class"], "done");
    let moved = engine.until(|frame| {
        history(frame, "acme-demo-21")
            .iter()
            .any(|line| line == "moved to Done" || line.contains("could not move"))
    });
    let lines = history(&moved, "acme-demo-21");
    assert!(lines.contains(&"moved to Done".to_owned()), "{lines:?}");
    assert_eq!(
        item(&moved, "acme-demo-21")["batch"],
        "b1",
        "the done batch keeps it"
    );
    let card_moves: Vec<Value> = fake
        .mutations()
        .into_iter()
        .filter(|mutation| mutation["operationName"] == "MoveStatus")
        .filter(|mutation| mutation["variables"]["optionId"] == "98236657")
        .collect();
    assert_eq!(card_moves.len(), 1, "{card_moves:?}");
    assert_eq!(card_moves[0]["variables"]["itemId"], "PVTI_acme7_demo_21");
}

/// Final review I1, the later half: the card move of that merge fails, and the batch is done.
/// A `retry` of the Item then sends the move again, through the loose group's reader.
#[test]
fn a_retry_of_a_failed_card_move_on_a_done_batchs_item_moves_it() {
    let site = Site::new();
    let fake = prs_fake();
    let head = "3131313131313131313131313131313131313131";
    fake.push_head("acme/demo", 31, head).unwrap();
    fake.add_review("acme/demo", 31, "reviewer-a", "APPROVED")
        .unwrap();
    fake.set_mergeable("acme/demo", 31, "MERGEABLE").unwrap();
    let mut engine = in_process::serve(&site, &fake);
    engine.set_up_board();
    engine.start_list(SECOND, &["acme/demo#21"]);
    let settled = engine.until(|frame| at_its_gate(frame, "b1"));
    engine.yes(&settled, "1793534400005-answer-g");
    fake.fail_on("MoveStatus", 422, r#"{"message": "the board refused it"}"#);
    engine.merge_now("acme-demo-21", &head[..12], "1793534400006-answer-m");
    engine.until(|frame| {
        batch_of(frame, "b1")["state"] == "done"
            && history(frame, "acme-demo-21")
                .iter()
                .any(|line| line.starts_with("could not move to Done: "))
    });
    fake.stop_failing_on("MoveStatus");

    engine.send(
        &json!({"type": "inbox.add", "req": "r", "id": "1793534400011-command-r",
        "doc": {"kind": "command", "type": "retry", "item": "acme-demo-21",
        "at": "2026-11-01T12:10:00.000Z", "doneAt": null, "note": null}}),
    );
    let moved =
        engine.until(|frame| history(frame, "acme-demo-21").contains(&"moved to Done".to_owned()));

    assert_eq!(item(&moved, "acme-demo-21")["batch"], "b1");
}

/// I5 end to end: b1 (the board) and b2 (a list of #17 and #101) wait at their start cards;
/// b2 lists acme-demo-17 "in batch" b1. Closing b1 hands #17 to b2: it joins, b2's reader reads
/// it again, and b2's start card counts it, with no other event.
#[test]
fn a_close_hands_a_listed_item_to_the_other_batch() {
    let site = Site::new();
    let fake = fake();
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    engine.start_list(SECOND, &["acme/demo#17", "acme/demo#101"]);
    let both = engine.until(|frame| at_its_gate(frame, "b1") && at_its_gate(frame, "b2"));
    claimed_once(&both);

    engine.send(
        &json!({"type": "inbox.add", "req": "c", "id": "1793534400090-batch-settings-c",
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}),
    );
    let handed =
        engine.until(|frame| card_items(card_of(frame, "b2")).contains(&"acme-demo-17".to_owned()));

    assert_eq!(item(&handed, "acme-demo-17")["batch"], "b2");
    assert_eq!(joined_lines(&handed, "acme-demo-17"), 1);
    assert!(
        !history(&handed, "acme-demo-17")
            .iter()
            .any(|line| line.ends_with(": closed")),
        "no left line"
    );
}

/// Every string `value` holds, keys included.
fn strings_of(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(values) => values.iter().for_each(|value| strings_of(value, out)),
        Value::Object(map) => {
            for (key, value) in map {
                out.push(key.clone());
                strings_of(value, out);
            }
        }
        _ => {}
    }
}

/// The writes the fake GitHub served: each REST call but a read, and each GraphQL mutation.
fn writes(fake: &testkit::github::FakeGithub) -> usize {
    fake.requests()
        .iter()
        .filter(|request| {
            if request.path.ends_with("/graphql") {
                request.body.as_ref().is_some_and(|body| {
                    body["query"]
                        .as_str()
                        .is_some_and(|query| query.trim_start().starts_with("mutation"))
                })
            } else {
                request.method != "GET"
            }
        })
        .count()
}

/// Issue #14 end to end: b1 waits at its start card; a close that drops the Questions keeps its
/// Items that did not start in it, and its Remove deletes the batch, its Items, their Questions,
/// its cards and its docs from `store.json`, with no GitHub write. `batchIds` stays.
#[test]
fn a_closed_batchs_remove_leaves_no_field_that_names_it() {
    let site = Site::new();
    let fake = fake();
    let mut engine = in_process::serve(&site, &fake);
    engine.start(START_ID);
    engine.settled(START_ID);
    engine.current_once(|frame| at_its_gate(frame, "b1"));

    engine.send(
        &json!({"type": "inbox.add", "req": "c", "id": "1793534400090-batch-settings-c",
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "dropQuestions": true, "at": "2026-11-01T12:07:00.000Z",
        "doneAt": null, "note": null}}),
    );
    let closed =
        engine.until(|frame| frame["state"]["workspace"]["batches"]["b1"]["state"] == "closed");
    assert!(
        closed["state"]["questions"]
            .as_object()
            .is_none_or(|questions| questions.keys().all(|id| !id.starts_with("b1-"))),
        "its open start card goes"
    );
    let written = writes(&fake);

    engine.send(
        &json!({"type": "inbox.add", "req": "r", "id": "1793534400100-batch-settings-r",
        "doc": {"kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": false, "remove": true, "at": "2026-11-01T12:08:00.000Z",
        "doneAt": null, "note": null}}),
    );
    let removed = engine.until(|frame| frame["state"]["workspace"]["batches"].get("b1").is_none());
    assert!(
        removed["state"]["items"]
            .as_object()
            .is_none_or(|items| items.values().all(|item| item["batch"] != "b1")),
        "no Item of b1 is left"
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(writes(&fake), written, "a Remove writes nothing to GitHub");

    let stored: Value =
        serde_json::from_str(&std::fs::read_to_string(site.path("data/store.json")).unwrap())
            .unwrap();
    assert_eq!(
        stored["hud"]["workspace"]["batchIds"], 1,
        "no id is used again"
    );
    let mut found = Vec::new();
    strings_of(&stored["hud"], &mut found);
    strings_of(&stored["inbox"], &mut found);
    let named: Vec<&String> = found
        .iter()
        .filter(|text| *text == "b1" || text.starts_with("b1-"))
        .collect();
    assert_eq!(named, Vec::<&String>::new(), "the store names b1 nowhere");
}

/// Review desk Task 6a: a Reviews batch begins from its `newBatch` doc, reads the review search
/// and asks its start card, which rings once: one row per PR that requests the user's review,
/// each a read (`review`), on the Review request flow, unrated and on no machine.
#[test]
fn a_reviews_batch_asks_its_start_card_through_serve() {
    let site = Site::new();
    let fake = fake();
    common::serve_reviews(&site, &fake);
    let mut engine = Engine::serve(&site, &fake);
    let doc = json!({
        "kind": "newBatch", "source": {"type": "reviews"}, "name": null, "newItems": "ask",
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null});
    engine.send(&json!({"type": "inbox.add", "req": "s", "id": START_ID, "doc": doc}));

    let frame = engine.until(|frame| at_its_gate(frame, "b1"));
    let card = card_of(&frame, "b1");
    let rows = card["rows"].as_array().unwrap();
    assert!(!rows.is_empty(), "{card}");
    for row in rows {
        assert_eq!(row["review"], true, "{row}");
        assert_eq!(row["flow"], "review-request", "{row}");
        assert!(row["tier"].is_null(), "{row}");
        assert!(row["host"].is_null(), "{row}");
        assert!(item(&frame, row["item"].as_str().unwrap())["tier"].is_null());
    }
    let id = frame["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(id, asked)| common::batch_gate(id) && asked["kind"] == "start")
        .map(|(id, _)| id.clone())
        .unwrap();
    engine.notice(&id);
}
