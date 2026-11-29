//! Requests from the HUD's add dialog end to end (spec §3, Requests; D10, D15): the real
//! `jarvis-engine serve` with the fake GitHub, the stub `gh` and the fake `claude` of `common`,
//! whose local host holds clones of acme/demo (folder `demo`) and acme/api (folder `api`).
//! Each test starts a Run over the recorded acme board (five ratings) and sends a `request`
//! doc: a text request becomes a rated `req-<k>` Item in the plan, or asks "Which repository
//! is this request for?"; an issue request reads its issue (acme/demo#101, open and not on
//! the board) and rates it; a closed, known or clone-less one is rejected with its note.
//! Every wait reads observable state (a snapshot, the store file, the fake's log), bounded
//! by `common::WAIT`. Unix only.

#![cfg(unix)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;
use common::batch;

use common::{Engine, START_ID, Site, answer_draft, draft_doc_of, fake, gate, item, item_of};
use serde_json::{Value, json};
use testkit::github::{IssueEdit, IssueState};

/// The ratings the recorded board's Run makes before it settles.
const RATINGS: usize = 5;
/// The "Which repository?" choice.
const WHICH: &str = "Which repository is this request for?";
/// A request Item's first history line.
const REQUESTED: &str = "Requested from the HUD";
const REQUEST: &str = "1793534400010-request-r1";

/// Sends the `request` doc `id` of `kind`, with `repo` when the text named one.
fn request(engine: &mut Engine, id: &str, kind: &str, repo: Option<&str>, text: &str) {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "request", "type": kind, "repo": repo, "text": text, "attachments": [],
        "at": "2026-11-01T12:04:00.000Z", "doneAt": null, "note": null}}));
}

/// Sends the answer doc `id`: `answer` to the Question `question` as `frame` asked it.
fn answer(engine: &mut Engine, frame: &Value, id: &str, question: &str, answer: &str) {
    let asked_at = &frame["state"]["questions"][question]["askedAt"];
    assert!(asked_at.is_string(), "{question} is asked: {frame}");
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": question, "questionAskedAt": asked_at,
        "answer": answer, "attachments": [], "at": "2026-11-01T12:05:00.000Z",
        "doneAt": null, "note": null}}));
}

/// The inbox doc `id` of `frame`'s inbox slice.
fn doc<'a>(frame: &'a Value, id: &str) -> &'a Value {
    frame["inbox"]
        .as_array()
        .and_then(|inbox| inbox.iter().find(|entry| entry["id"] == id))
        .unwrap_or(&Value::Null)
}

/// The Items the open start card lists, joined.
fn plan(frame: &Value) -> String {
    gate(frame)
        .map(common::card_items)
        .unwrap_or_default()
        .join(" ")
}

/// The open "Which repository?" choice of `frame`: its id and the Question.
fn which(frame: &Value) -> Option<(&String, &Value)> {
    frame["state"]["questions"]
        .as_object()?
        .iter()
        .find(|(_, question)| question["question"] == WHICH)
}

/// Whether the loose request Item `id` is rated: in no batch, so no start card lists it (user-flow
/// P3 Task 3: request-born work is loose).
fn rated_loose(frame: &Value, id: &str) -> bool {
    item(frame, id)["tier"].is_string() && item(frame, id)["batch"].is_null()
}

/// Serves an engine against a new fake GitHub and settles the batch of [`START_ID`] at its
/// gate. The fake is the caller's to keep: dropped, it stops answering.
fn settled(site: &Site) -> (Engine, testkit::github::FakeGithub) {
    let fake = fake();
    let (engine, _) = settled_with(site, &fake);
    (engine, fake)
}

fn settled_with(site: &Site, fake: &testkit::github::FakeGithub) -> (Engine, Value) {
    let mut engine = Engine::serve(site, fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    assert_eq!(site.calls().len(), RATINGS);
    (engine, settled)
}

/// No clone is named: the request asks "Which repository?" (`loose-1`: the loose group asks it)
/// with the clones as options, raises `notify`, and the answer makes and rates its loose Item.
#[test]
fn a_text_request_with_no_match_asks_which_repository_and_the_answer_carries_on() {
    let site = Site::new();
    let (mut engine, _fake) = settled(&site);
    request(&mut engine, REQUEST, "text", None, "Fix the login redirect");
    let asked = engine.until(|frame| which(frame).is_some());
    let (id, question) = which(&asked).unwrap();
    assert_eq!(id, "loose-1");
    assert_eq!(question["kind"], "choice");
    assert_eq!(
        (&question["item"], &question["repo"]),
        (&Value::Null, &json!(""))
    );
    assert_eq!(question["evidence"], REQUEST);
    // The loose group's source names no repository: the clones, in the hosts' scan order.
    assert_eq!(question["options"], json!(["acme/api", "acme/demo"]));
    let asking = doc(&asked, REQUEST);
    assert!(asking["doneAt"].is_string(), "{asking}");
    assert_eq!(
        (&asking["question"], &asking["item"]),
        (&json!("loose-1"), &Value::Null)
    );
    engine.current();
    assert!(
        engine
            .notified
            .iter()
            .any(|frame| frame["question"] == "loose-1"),
        "{:?}",
        engine.notified
    );

    answer(
        &mut engine,
        &asked,
        "1793534400011-answer-w",
        "loose-1",
        "acme/demo",
    );
    // The words go to the issue draft (D12); Continue without an issue makes the request Item.
    answer_draft(&mut engine, REQUEST, false);
    let planned = engine.until(|frame| rated_loose(frame, "acme-demo-req-1"));
    assert!(
        !plan(&planned).contains("req-1"),
        "no start card lists a loose Item"
    );
    let accepted = doc(&planned, REQUEST);
    assert_eq!(accepted["item"], "acme-demo-req-1");
    assert!(accepted["note"].is_null(), "{accepted}");
    let taken = doc(&planned, "1793534400011-answer-w");
    assert!(
        taken["doneAt"].is_string() && taken["note"].is_null(),
        "{taken}"
    );
    assert_eq!(item_of(&site.calls()[RATINGS]), "acme-demo-req-1");
}

/// An issue request (acme/demo#101, open, not on the board) is read, becomes a `source: hud`
/// Item with its issue's title, classified as a scope Item (`resume`: a draft PR closes it,
/// so the plan's Todo list does not name it), and is rated on its issue.
#[test]
fn an_issue_request_reads_the_issue_and_rates_it() {
    let site = Site::new();
    let (mut engine, _fake) = settled(&site);
    request(
        &mut engine,
        REQUEST,
        "issue",
        Some("acme/demo"),
        "https://github.com/acme/demo/issues/101",
    );
    let planned = engine.until(|frame| item(frame, "acme-demo-101")["tier"].is_string());
    let made = item(&planned, "acme-demo-101");
    assert_eq!((&made["n"], &made["source"]), (&json!(101), &json!("hud")));
    assert_eq!(
        (&made["title"], &made["class"]),
        (&json!("Invoices"), &json!("resume"))
    );
    assert_eq!(doc(&planned, REQUEST)["item"], "acme-demo-101");
    let lines: Vec<&Value> = made["history"].as_object().unwrap().values().collect();
    assert_eq!(lines.first(), Some(&&json!(REQUESTED)), "{made}");
    assert_eq!(item_of(&site.calls()[RATINGS]), "acme-demo-101");
}

/// A text request for a repository no machine holds a clone of is rejected: its draft call reads
/// the clone (P5-R38: the note says how to get one, never "Settings, Hosts").
#[test]
fn a_text_request_for_a_repository_without_a_clone_is_rejected_with_how_to_clone_it() {
    let site = Site::new();
    let (mut engine, _fake) = settled(&site);
    request(
        &mut engine,
        REQUEST,
        "text",
        Some("acme/web"),
        "Add dark mode",
    );
    let rejected = engine.until(|frame| doc(frame, REQUEST)["note"].is_string());
    let taken = doc(&rejected, REQUEST);
    assert_eq!(
        taken["note"],
        "no machine holds a clone of acme/web yet: add one of its issues by its link, and Jarvis clones it"
    );
    assert!(
        taken["item"].is_null() && taken["question"].is_null(),
        "{taken}"
    );
    assert!(item(&rejected, "acme-web-req-1").is_null());
}

/// R3 (`a_request_without_a_live_run_waits_for_the_next_run`): a request while no batch is open
/// is the loose group's: its task starts, its Board commit takes the request, and its Item is
/// rated with no batch.
#[test]
fn a_request_without_a_batch_is_taken_by_the_loose_group() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    request(&mut engine, REQUEST, "text", None, "the api times out");
    let before = engine.current();
    assert!(doc(&before, REQUEST).is_object(), "{before}");

    answer_draft(&mut engine, REQUEST, false);
    let planned = engine.until(|frame| rated_loose(frame, "acme-api-req-1"));
    assert_eq!(doc(&planned, REQUEST)["item"], "acme-api-req-1");
    assert!(batch(&planned).is_null(), "no batch began");
    assert_eq!(item_of(&site.calls()[0]), "acme-api-req-1");
}

/// A text request that names one clone's folder becomes the loose Item `acme-api-req-1`, rated
/// on its text in that clone, the text on stdin only; the batch's start card does not list it.
#[test]
fn a_text_request_with_one_match_becomes_a_rated_loose_req_item() {
    let site = Site::new();
    let (mut engine, _fake) = settled(&site);
    request(&mut engine, REQUEST, "text", None, "the api times out");
    answer_draft(&mut engine, REQUEST, false);
    let planned = engine
        .until(|frame| rated_loose(frame, "acme-api-req-1") && batch(frame)["state"] == "open");
    assert!(!plan(&planned).contains("req-1"), "{}", plan(&planned));

    let made = item(&planned, "acme-api-req-1");
    assert_eq!(made["n"], "req-1");
    assert_eq!(
        (&made["source"], &made["class"]),
        (&json!("hud"), &json!("todo"))
    );
    // The draft's title (the fake drafts from the words); its What and Done when are engine-only.
    assert_eq!(made["title"], "the api times out", "{made}");
    let lines: Vec<&Value> = made["history"].as_object().unwrap().values().collect();
    assert_eq!(lines.first(), Some(&&json!(REQUESTED)), "{made}");
    let taken = doc(&planned, REQUEST);
    assert!(
        taken["doneAt"].is_string() && taken["note"].is_null(),
        "{taken}"
    );
    assert_eq!(taken["item"], "acme-api-req-1");

    let calls = site.calls();
    let call = &calls[RATINGS];
    assert_eq!(item_of(call), "acme-api-req-1");
    let stdin = call["stdin"].as_str().unwrap();
    assert!(
        stdin.contains(
            "There is no GitHub issue: the user wrote this request in the HUD. Rate it as the issue's body."
        ),
        "{stdin}"
    );
    // The request's text is data: one JSON string inside its fence.
    assert!(
        stdin
            .lines()
            .any(|line| line.starts_with("\"the api times out")),
        "{stdin}"
    );
    let argv = call["argv"].to_string();
    assert!(
        !argv.contains("times out"),
        "no free text on the command line: {argv}"
    );
    assert!(
        call["cwd"].as_str().unwrap().ends_with("/code/api"),
        "{call}"
    );
}

/// A closed issue and an issue that is an Item already are rejected with their notes, and
/// nothing is rated.
#[test]
fn a_closed_or_known_issue_is_rejected_with_its_note() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, _) = settled_with(&site, &fake);
    let closing = IssueEdit {
        title: None,
        body: None,
        state: Some(IssueState::Closed),
        comment: None,
    };
    fake.edit_issue("acme/demo#101", closing).unwrap();
    request(&mut engine, REQUEST, "issue", Some("acme/demo"), "#101");
    request(
        &mut engine,
        "1793534400012-request-r2",
        "issue",
        None,
        "acme/demo#17",
    );
    let rejected = engine.until(|frame| {
        doc(frame, REQUEST)["note"].is_string()
            && doc(frame, "1793534400012-request-r2")["note"].is_string()
    });
    for (id, note) in [
        (REQUEST, "acme/demo#101 is closed"),
        ("1793534400012-request-r2", "already an Item: acme-demo-17"),
    ] {
        let taken = doc(&rejected, id);
        assert_eq!(taken["note"], note);
        assert!(taken["doneAt"].is_string(), "{taken}");
        assert!(
            taken["item"].is_null() && taken["question"].is_null(),
            "{taken}"
        );
    }
    assert!(item(&rejected, "acme-demo-101").is_null());
    assert_eq!(site.calls().len(), RATINGS);
}

/// Spec §3, Resume 1: a request's open "Which repository?" stays across a restart, with its
/// `askedAt`, and its answer to the second engine carries on.
#[test]
fn a_restart_keeps_a_requests_open_question() {
    let site = Site::new();
    let fake = fake();
    let (mut first, _) = settled_with(&site, &fake);
    request(&mut first, REQUEST, "text", None, "Fix the login redirect");
    let asked = first.until(|frame| which(frame).is_some());
    let (id, question) = which(&asked)
        .map(|(id, q)| (id.clone(), q.clone()))
        .unwrap();
    drop(first);

    let mut second = Engine::serve(&site, &fake);
    second.after_its_probes(2);
    let resumed =
        second.current_once(|frame| batch(frame)["state"] == "open" && gate(frame).is_some());
    assert_eq!(
        resumed["state"]["questions"][&id], question,
        "the choice stays as asked"
    );
    assert_eq!(doc(&resumed, REQUEST)["question"], json!(id));

    answer(
        &mut second,
        &resumed,
        "1793534400011-answer-w",
        &id,
        "acme/api",
    );
    answer_draft(&mut second, REQUEST, false);
    let planned = second.current_once(|frame| rated_loose(frame, "acme-api-req-1"));
    assert_eq!(doc(&planned, REQUEST)["item"], "acme-api-req-1");
}

/// Ruling B-T12c: a resumed boarded Run stays `waiting` until its Board commit, and its
/// hosts' clones are not scanned yet (the login read, held here, comes before the scan): an
/// answer to the request's choice sent then waits, untaken, and carries on after the commit.
#[test]
fn an_answer_before_a_resumed_runs_board_commit_waits_for_it() {
    let site = Site::new();
    let fake = fake();
    let (mut first, _) = settled_with(&site, &fake);
    request(&mut first, REQUEST, "text", None, "Fix the login redirect");
    let asked = first.until(|frame| which(frame).is_some());
    let id = which(&asked).map(|(id, _)| id.clone()).unwrap();
    drop(first);

    // The second engine's host reads its logins, then scans: held, neither ends.
    std::fs::remove_file(site.path("logins-go")).unwrap();
    let mut second = Engine::spawn(&site, &fake);
    let before = second.current();
    assert_eq!(batch(&before)["state"], "open");
    answer(
        &mut second,
        &asked,
        "1793534400011-answer-w",
        &id,
        "acme/api",
    );
    let held = second.current();
    let waiting = doc(&held, "1793534400011-answer-w");
    assert!(
        waiting.is_object() && waiting["doneAt"].is_null(),
        "{waiting}"
    );
    let asking = doc(&held, REQUEST);
    assert_eq!(
        (&asking["question"], &asking["note"]),
        (&json!(id), &Value::Null)
    );

    site.release_logins();
    answer_draft(&mut second, REQUEST, false);
    let planned = second.current_once(|frame| rated_loose(frame, "acme-api-req-1"));
    assert_eq!(doc(&planned, REQUEST)["item"], "acme-api-req-1");
    let taken = doc(&planned, "1793534400011-answer-w");
    assert!(
        taken["doneAt"].is_string() && taken["note"].is_null(),
        "{taken}"
    );
}

/// D12, board 4.2: words for a repository ask a draft card; the one draft call runs in that
/// clone, the words fenced as data and never on the command line; a Board commit sends no
/// second call.
#[test]
fn a_description_asks_a_draft_card() {
    let site = Site::new();
    let (mut engine, _fake) = settled(&site);
    request(
        &mut engine,
        REQUEST,
        "text",
        Some("acme/api"),
        "Add a CSV export",
    );
    let draft = format!("{REQUEST}-draft");
    let asked = engine.current_once(|frame| frame["state"]["questions"][&draft].is_object());
    let card = &asked["state"]["questions"][&draft];
    assert_eq!(
        (
            &card["kind"],
            &card["request"],
            &card["repo"],
            &card["title"]
        ),
        (
            &json!("draft"),
            &json!(REQUEST),
            &json!("acme/api"),
            &json!("Add a CSV export")
        )
    );
    assert_eq!(doc(&asked, REQUEST)["question"], json!(draft));
    assert!(item(&asked, "acme-api-req-1").is_null(), "no Item yet");
    let calls = site.draft_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let call = &calls[0];
    assert!(
        call["stdin"]
            .as_str()
            .unwrap()
            .contains("\nAdd a CSV export\n</data id="),
        "{call}"
    );
    assert!(!call["argv"].to_string().contains("CSV"), "{call}");
    assert!(
        call["cwd"].as_str().unwrap().ends_with("/code/api"),
        "{call}"
    );
    // A new batch's Board commit takes the waiting docs again: no second draft call.
    engine.start("1793534400030-newBatch-b2");
    engine.until(|frame| frame["state"]["workspace"]["batches"]["b2"].is_object());
    engine.current();
    assert_eq!(site.draft_calls().len(), 1);
}

/// Create on the card makes the issue on GitHub and the request's loose Item of it, rated on
/// its issue.
#[test]
fn create_makes_the_issue_and_a_loose_item() {
    let site = Site::new();
    let (mut engine, fake) = settled(&site);
    request(
        &mut engine,
        REQUEST,
        "text",
        Some("acme/api"),
        "Add a CSV export",
    );
    answer_draft(&mut engine, REQUEST, true);
    let created = engine.until(|frame| doc(frame, REQUEST)["item"].is_string());
    let made_id = doc(&created, REQUEST)["item"].as_str().unwrap().to_owned();
    let made = item(&created, &made_id);
    assert!(made_id.starts_with("acme-api-"), "{made_id}");
    assert!(made["n"].is_number(), "an issue's Item: {made}");
    assert_eq!(made["title"], "Add a CSV export");
    assert!(made["batch"].is_null(), "loose: {made}");
    let mutations = fake.mutations();
    let create = mutations
        .iter()
        .find(|call| call["operationName"] == "CreateIssue")
        .unwrap_or_else(|| panic!("{mutations:?}"));
    assert_eq!(create["variables"]["title"], "Add a CSV export");
    assert_eq!(
        create["variables"]["body"],
        "Add a CSV export\n\n## Done when\n- Add a CSV export works."
    );
    // The card is closed, and the taken doc left the slice with it.
    let draft = format!("{REQUEST}-draft");
    assert!(created["state"]["questions"][&draft].is_null(), "{created}");
    assert!(doc(&created, &draft_doc_of(REQUEST)).is_null());
    engine.until(|frame| item(frame, &made_id)["tier"].is_string());
}

/// Continue without an issue makes a request Item of the draft's text; no issue is created.
#[test]
fn continue_without_an_issue_makes_a_request_item() {
    let site = Site::new();
    let (mut engine, fake) = settled(&site);
    request(
        &mut engine,
        REQUEST,
        "text",
        Some("acme/api"),
        "Add a CSV export",
    );
    answer_draft(&mut engine, REQUEST, false);
    let planned = engine.until(|frame| rated_loose(frame, "acme-api-req-1"));
    let made = item(&planned, "acme-api-req-1");
    assert_eq!(made["title"], "Add a CSV export");
    // The rater reads the draft's whole text, fenced as data.
    let rated = site
        .calls()
        .into_iter()
        .find(|call| item_of(call) == "acme-api-req-1")
        .unwrap();
    assert!(
        rated["stdin"].as_str().unwrap().contains(
            "Add a CSV export\\n\\nAdd a CSV export\\n\\n## Done when\\n- Add a CSV export works."
        ),
        "{rated}"
    );
    assert!(
        !fake
            .mutations()
            .iter()
            .any(|call| call["operationName"] == "CreateIssue")
    );
}

/// D13: `issues.list` answers a connected repository's open issues, at most fifty, and refuses
/// one that is not connected; nothing changes either way.
#[test]
fn issues_list_answers_a_connected_repository_only() {
    let site = Site::new();
    let (mut engine, _fake) = settled(&site);
    let before = engine.current();
    engine.send(
        &json!({"type": "issues.list", "req": "pick-1", "repo": "acme/web",
        "search": null, "assignedToMe": false, "label": null, "milestone": null}),
    );
    let refused = engine.reply_to("pick-1");
    assert_eq!(
        (&refused["error"]["code"], &refused["error"]["message"]),
        (
            &json!("invalid"),
            &json!("not a connected repository: acme/web")
        ),
        "{refused}"
    );
    engine.send(
        &json!({"type": "issues.list", "req": "pick-2", "repo": "acme/demo",
        "search": null, "assignedToMe": false, "label": null, "milestone": null}),
    );
    let listed = engine.reply_to("pick-2");
    let issues = listed["result"]["issues"].as_array().unwrap();
    assert!(!issues.is_empty(), "{listed}");
    assert!(
        issues
            .iter()
            .all(|issue| issue["ref"].as_str().unwrap().starts_with("acme/demo#")),
        "{listed}"
    );
    assert_eq!(listed["result"]["more"], false);
    assert_eq!(engine.current()["rev"], before["rev"], "no commit");
}

/// D12 across restarts: a draft call the engine died in runs again on the next engine and asks
/// its card; a card asked stays open, as asked, when the loose group boards again; Continue then
/// makes the request Item.
#[test]
fn a_restart_drafts_again_and_keeps_an_open_draft_card() {
    let site = Site::new();
    let fake = fake();
    let slow = site.path("claude/draft/acme-api.json");
    std::fs::create_dir_all(slow.parent().unwrap()).unwrap();
    std::fs::write(&slow, r#"{"delayMs": 20000}"#).unwrap();
    let (mut first, _) = settled_with(&site, &fake);
    request(
        &mut first,
        REQUEST,
        "text",
        Some("acme/api"),
        "Add a CSV export",
    );
    let deadline = std::time::Instant::now() + common::WAIT;
    while site.draft_calls().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the draft call starts"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    drop(first);
    std::fs::remove_file(&slow).unwrap();

    let draft = format!("{REQUEST}-draft");
    let mut second = Engine::serve(&site, &fake);
    let asked = second.current_once(|frame| frame["state"]["questions"][&draft].is_object());
    assert_eq!(site.draft_calls().len(), 2, "the lost call runs again");
    let card = asked["state"]["questions"][&draft].clone();
    drop(second);

    let mut third = Engine::serve(&site, &fake);
    let resumed = third.current_once(|frame| batch(frame)["state"] == "open");
    assert_eq!(
        resumed["state"]["questions"][&draft], card,
        "the card stays as asked"
    );
    assert_eq!(site.draft_calls().len(), 2, "no call for an open card");
    answer_draft(&mut third, REQUEST, false);
    third.until(|frame| rated_loose(frame, "acme-api-req-1"));
}

/// Fix round 1, I5: a create that got no answer (a 5xx) is not sent again: the card comes back
/// with the words to look on GitHub first, and the user's Continue still makes the Item.
#[test]
fn an_unanswered_create_asks_the_draft_again() {
    let site = Site::new();
    let (mut engine, fake) = settled(&site);
    let second = "1793534400020-request-r2";
    request(
        &mut engine,
        second,
        "text",
        Some("acme/api"),
        "Add a JSON export",
    );
    fake.next_status_on("CreateIssue", 502, "<html>Bad gateway</html>");
    let first = answer_draft(&mut engine, second, true);
    let draft = format!("{second}-draft");
    let first_at = first["state"]["questions"][&draft]["askedAt"].clone();
    let again = engine.current_once(|frame| {
        let card = &frame["state"]["questions"][&draft];
        card.is_object() && card["askedAt"] != first_at
    });
    let noted = doc(&again, &draft_doc_of(second));
    assert_eq!(
        noted["note"],
        "GitHub did not answer the create: look on GitHub before you create the issue again",
        "{again}"
    );
    let creates = fake
        .requests()
        .into_iter()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "CreateIssue")
        .count();
    assert_eq!(creates, 1, "never sent twice");
}

// --- Step 1 per flow (user-flow P4 Task 6, D2) ------------------------------------------------

/// Board 5.8: words picked as a Quick task have no issue: they become the request Item at once,
/// on Quick task (the user's pick, not a proposal), with no draft call and no issue created.
#[test]
fn a_quick_task_request_is_its_item_with_no_draft() {
    let site = Site::new();
    let (mut engine, fake) = settled(&site);
    engine.send(
        &json!({"type": "inbox.add", "req": REQUEST, "id": REQUEST, "doc": {
        "kind": "request", "type": "text", "repo": "acme/api", "text": "Rename the helper",
        "attachments": [], "flow": "quick-task",
        "at": "2026-11-01T12:04:00.000Z", "doneAt": null, "note": null}}),
    );

    let rated = engine.until(|frame| rated_loose(frame, "acme-api-req-1"));

    let made = item(&rated, "acme-api-req-1");
    assert_eq!(
        (&made["flow"], &made["flowProposed"], &made["title"]),
        (
            &json!("quick-task"),
            &Value::Null,
            &json!("Rename the helper")
        )
    );
    assert!(site.draft_calls().is_empty(), "{:?}", site.draft_calls());
    assert!(
        !fake
            .mutations()
            .iter()
            .any(|call| call["operationName"] == "CreateIssue")
    );
}

/// Feature's step 1 set to "create at once": the words are drafted and the issue created with no
/// card; the request's loose Item is the issue's, its flow the rating's proposal.
#[test]
fn create_at_once_creates_the_issue_with_no_card() {
    let site = Site::new();
    let (mut engine, fake) = settled(&site);
    let flows = "1793534400008-flows-f1";
    engine.send(
        &json!({"type": "inbox.add", "req": flows, "id": flows, "doc": {
        "kind": "flows", "repo": "acme/api", "layer": {"flows": {"feature": {"steps": {
            "issue": {"options": {"kind": "issue", "creation": "createAtOnce"}}}}}},
        "at": "2026-11-01T12:03:00.000Z", "doneAt": null, "note": null}}),
    );
    request(
        &mut engine,
        REQUEST,
        "text",
        Some("acme/api"),
        "Add a CSV export",
    );

    let created = engine.until(|frame| doc(frame, REQUEST)["item"].is_string());

    let draft = format!("{REQUEST}-draft");
    assert!(created["state"]["questions"][&draft].is_null(), "no card");
    let made_id = doc(&created, REQUEST)["item"].as_str().unwrap().to_owned();
    assert!(item(&created, &made_id)["n"].is_number(), "an issue's Item");
    let mutations = fake.mutations();
    let issues: Vec<&Value> = mutations
        .iter()
        .filter(|call| call["operationName"] == "CreateIssue")
        .collect();
    assert_eq!(issues.len(), 1, "{mutations:?}");
    assert_eq!(issues[0]["variables"]["title"], "Add a CSV export");
    let rated = engine.until(|frame| item(frame, &made_id)["tier"].is_string());
    assert_eq!(item(&rated, &made_id)["flowProposed"], "small and clear");
}
