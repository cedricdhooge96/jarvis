//! Answers end to end (spec §3, The gate and Ordering): the real `jarvis-engine serve` with
//! the fake GitHub, the stub `gh` and the fake `claude` of `common`. Each test starts a Run
//! over the recorded acme board, waits until it settles at the gate, and answers: the gate,
//! the `confirm` to continue acme-demo-13 (held On Hold, its blockers closed), or a rating
//! Question. Every wait reads observable state (a snapshot, the fake's log, a process),
//! bounded. Unix only.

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

use std::fs;
use std::thread;
use std::time::Duration;

use common::{Engine, START_ID, Site, card_items, card_row, fake, gate, item, item_of};
use serde_json::{Value, json};

/// The held Item whose blockers closed, and the `confirm` that asks to continue it.
const HELD: &str = "acme-demo-13";
const CONTINUE: &str = "acme-demo-13-1";
/// The first gate of a Run.
const GATE: &str = "b1-1";

/// The Question `id` of `frame`.
fn question<'a>(frame: &'a Value, id: &str) -> &'a Value {
    &frame["state"]["questions"][id]
}

/// The inbox doc `id` of `frame`'s inbox slice, if it is there.
fn doc<'a>(frame: &'a Value, id: &str) -> Option<&'a Value> {
    frame["inbox"]
        .as_array()?
        .iter()
        .find(|entry| entry["id"] == id)
}

/// Whether the inbox doc `id` is taken in `frame`.
fn taken(frame: &Value, id: &str) -> bool {
    doc(frame, id).is_some_and(|doc| doc["doneAt"].is_string())
}

/// Sends the answer doc `id`: `answer` to the Question `question` asked at `asked_at`.
fn answer(engine: &mut Engine, id: &str, question: &str, asked_at: &Value, answer: &str) {
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": question, "questionAskedAt": asked_at,
        "answer": answer, "attachments": [], "at": "2026-11-01T12:05:00.000Z",
        "doneAt": null, "note": null}}));
}

/// Answers the Question `id` as `settled` asked it.
fn answer_as_asked(engine: &mut Engine, settled: &Value, doc: &str, id: &str, text: &str) {
    let asked_at = question(settled, id)["askedAt"].clone();
    assert!(asked_at.is_string(), "{id} is asked: {settled}");
    answer(engine, doc, id, &asked_at, text);
}

/// The doc `id` as the store file holds it (a taken answer to a Question that is gone is
/// not in the snapshot's slice any more).
fn stored(site: &Site, id: &str) -> Value {
    let store: Value =
        serde_json::from_str(&fs::read_to_string(site.path("data/store.json")).unwrap()).unwrap();
    store["inbox"][id].clone()
}

/// What an answer's test compares: the state (the Items, their Questions, the workspace). A
/// probe commits nothing that moves it (user-flow P3: no stored wake).
fn without_wake(frame: &Value) -> Value {
    frame["state"].clone()
}

/// Serves an engine and settles the Run of [`START_ID`] at its gate.
fn settled(site: &Site, fake: &testkit::github::FakeGithub) -> (Engine, Value) {
    settled_with(site, fake, 2)
}

/// [`settled`] with the local machine's `agents_at_once` agents at once.
fn settled_with(
    site: &Site,
    fake: &testkit::github::FakeGithub,
    agents_at_once: u8,
) -> (Engine, Value) {
    let mut engine = Engine::serve(site, fake);
    engine.start_with(START_ID, agents_at_once);
    let settled = engine.settled(START_ID);
    assert_eq!(question(&settled, CONTINUE)["kind"], "confirm");
    (engine, settled)
}

/// D18: Yes makes the Run `working`, the answer taken with no note. The Run's task goes on:
/// the rating of acme-demo-13 (continued just before) lands after the Yes, and the Settled
/// after it asks no gate again, so the Run stays `working`.
#[test]
fn answering_yes_makes_the_run_working() {
    let site = Site::new();
    site.rate_as(HELD, Some(&json!({"delayMs": 1500})));
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400003-answer-c",
        CONTINUE,
        "Yes",
    );
    assert_eq!(item_of(&site.logged(6)[5]), HELD);

    answer_as_asked(&mut engine, &settled, "1793534400004-answer-g", GATE, "Yes");
    let working = engine.until(|frame| taken(frame, "1793534400004-answer-g"));
    engine.until(|frame| item(frame, HELD)["tier"].is_string());
    // The Settled that follows the rating, which used to ask the gate again.
    thread::sleep(Duration::from_millis(500));
    let now = engine.current();

    assert_eq!(
        doc(&working, "1793534400004-answer-g").unwrap()["note"],
        Value::Null
    );
    assert_eq!(batch(&working)["state"], "open");
    assert_eq!(batch(&now)["state"], "open", "Settled asks no gate");
    assert!(question(&now, GATE).is_object(), "the answered gate stays");
    assert!(question(&now, "b1-2").is_null(), "no gate is asked again");
}

/// The Worker state of Item `id` in `frame`.
fn worker_state<'a>(frame: &'a Value, id: &str) -> &'a Value {
    &item(frame, id)["worker"]["state"]
}

/// Task 8: Yes dispatches the Todo Items in the plan's order under the machine's agents at
/// once (1 here, the one limit since issue #35): the first gets its Worker, `working`, and one
/// `--bg` starts it (Task 11); the next waits for a place on the machine.
#[test]
fn answering_yes_dispatches_in_order_under_max_workers() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled_with(&site, &fake, 1);
    let rows = card_items(gate(&settled).unwrap());
    // Ruling R37: the In Progress cards (`resume`, #22 and #20) have their rows too, first in
    // the board's order; the dispatch starts only the `todo` ones.
    assert_eq!(
        rows[..4],
        ["acme-demo-22", "acme-demo-20", "acme-demo-17", "acme-api-5"],
        "{rows:?}"
    );

    answer_as_asked(&mut engine, &settled, "1793534400004-answer-g", GATE, "Yes");
    let working = engine.until(|frame| taken(frame, "1793534400004-answer-g"));

    assert_eq!(batch(&working)["state"], "open");
    assert_eq!(worker_state(&working, "acme-demo-17"), "working");
    assert_eq!(item(&working, "acme-demo-17")["next"], Value::Null);
    assert!(item(&working, "acme-api-5")["worker"].is_null());
    let local = working["hosts"][0]["name"].as_str().unwrap();
    assert_eq!(
        item(&working, "acme-api-5")["next"],
        format!("waits for a free agent place on {local}").as_str()
    );
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());
    let starts: Vec<Value> = site
        .calls()
        .into_iter()
        .filter(|call| {
            call["argv"]
                .as_array()
                .is_some_and(|argv| argv.iter().any(|arg| arg == "--bg"))
        })
        .collect();
    assert_eq!(starts.len(), 1, "one start: {starts:#?}");
    assert!(
        starts[0]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg == "gh-17"),
        "acme-demo-17's"
    );
}

/// Task 8: a rating that lands while the Run works dispatches its Item, and no gate is
/// asked again: acme-demo-13, continued just before the Yes, is rated after it.
#[test]
fn a_rating_that_lands_while_the_run_works_dispatches_without_a_new_gate() {
    let site = Site::new();
    site.rate_as(HELD, Some(&json!({"delayMs": 1500})));
    let fake = fake();
    let (mut engine, settled) = settled_with(&site, &fake, 4);
    // Three agents start: the machine runs them all (P3 Task 7, its default is 2).
    engine.set_local_agents(4, "hosts-4");
    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400003-answer-c",
        CONTINUE,
        "Yes",
    );
    answer_as_asked(&mut engine, &settled, "1793534400004-answer-g", GATE, "Yes");
    let working = engine.until(|frame| taken(frame, "1793534400004-answer-g"));
    assert!(
        item(&working, HELD)["tier"].is_null(),
        "rated after the Yes"
    );

    let dispatched = engine.until(|frame| worker_state(frame, HELD) == "working");

    assert_eq!(batch(&dispatched)["state"], "open");
    assert!(
        question(&dispatched, "b1-2").is_null(),
        "no gate is asked again"
    );
    for started in ["acme-demo-17", "acme-api-5"] {
        assert_eq!(worker_state(&dispatched, started), "working", "{started}");
    }
}

/// Whether the fake `claude` logged no `--bg` call.
fn no_worker_started(site: &Site) -> bool {
    site.calls().iter().all(|call| {
        call["argv"]
            .as_array()
            .is_none_or(|argv| !argv.iter().any(|arg| arg == "--bg"))
    })
}

/// Whether an Item of `frame` waits on the write guard's "would start" line.
fn holds_a_start(frame: &Value) -> bool {
    frame["state"]["items"].as_object().is_some_and(|items| {
        items.values().any(|item| {
            item["next"]
                .as_str()
                .is_some_and(|next| next.starts_with("would start "))
        })
    })
}

/// U18, 3B-U2 (replaces D23's stop): under the write guard Yes is taken with no note, the
/// Run goes on, and each start the dispatch would make is a "would start" line: no Worker
/// on any Item, and no `claude --bg` runs.
#[test]
fn under_the_guard_yes_goes_on_and_holds_each_start() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve_with(&site, &fake, &["--write-guard"]);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    answer_as_asked(&mut engine, &settled, "1793534400004-answer-g", GATE, "Yes");
    let held = engine.until(|frame| taken(frame, "1793534400004-answer-g") && holds_a_start(frame));

    assert!(doc(&held, "1793534400004-answer-g").unwrap()["note"].is_null());
    assert_ne!(batch(&held)["state"], "closed");
    let items = held["state"]["items"].as_object().unwrap();
    for (id, item) in items {
        let next = item["next"].as_str().unwrap_or_default();
        if let Some(name) = next.strip_prefix("would start ") {
            assert!(item["worker"].is_null(), "{id}: no Worker");
            let lines: Vec<&Value> = item["history"]
                .as_object()
                .map(|history| history.values().filter(|line| *line == next).collect())
                .unwrap_or_default();
            assert_eq!(lines.len(), 1, "{id}: one line for {name}");
        }
    }
    assert!(no_worker_started(&site), "no Worker starts under the guard");
}

/// Review Focus 2: the gate asked again (its plan changed) deletes the first; an answer to
/// the first is superseded and the Run waits on.
#[test]
fn an_answer_to_a_deleted_question_is_superseded() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400003-answer-c",
        CONTINUE,
        "Yes",
    );
    let again = engine.until(|frame| {
        frame["state"]["questions"].get("b1-2").is_some() && batch(frame)["state"] == "open"
    });
    assert!(
        question(&again, GATE).is_null(),
        "the first gate is deleted"
    );

    answer_as_asked(&mut engine, &settled, "1793534400004-answer-g", GATE, "Yes");
    let now = engine.current();

    assert_eq!(
        stored(&site, "1793534400004-answer-g")["note"],
        "superseded"
    );
    assert!(stored(&site, "1793534400004-answer-g")["doneAt"].is_string());
    assert_eq!(
        without_wake(&now),
        without_wake(&again),
        "nothing else changed"
    );
}

/// The rated Item whose rating asks two Questions (`fixtures/claude/acme-demo-17.json`).
const ASKING: &str = "acme-demo-17";
const ASKING_FIRST: &str = "acme-demo-17-1";
const ASKING_SECOND: &str = "acme-demo-17-2";

/// A site whose fake `claude` rates acme-demo-17 with its two Questions.
fn asking_site() -> Site {
    let site = Site::new();
    let two_questions: Value = serde_json::from_str(
        &fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../fixtures/claude/acme-demo-17.json"),
        )
        .unwrap(),
    )
    .unwrap();
    site.rate_as(ASKING, Some(&two_questions));
    site
}

/// Sends the answer doc `id` to the Question `question` as `frame` asked it, written at `at`:
/// "I need to clarify" (`clarify: true`, no text) or the answer `text`.
fn reply(engine: &mut Engine, frame: &Value, id: &str, question: &str, reply: Reply<'_>) {
    let asked_at = self::question(frame, question)["askedAt"].clone();
    assert!(asked_at.is_string(), "{question} is asked: {frame}");
    let (text, clarify, at) = match reply {
        Reply::Clarify { at } => ("", true, at),
        Reply::Answer { text, at } => (text, false, at),
    };
    let mut doc = json!({
        "kind": "answer", "question": question, "questionAskedAt": asked_at,
        "answer": text, "attachments": [], "at": at, "doneAt": null, "note": null});
    if clarify {
        doc["clarify"] = json!(true);
    }
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": doc}));
}

/// What [`reply`] sends: a clarify, or an answer's text, each written at `at`.
#[derive(Clone, Copy)]
enum Reply<'a> {
    Clarify { at: &'a str },
    Answer { text: &'a str, at: &'a str },
}

/// Clarifies acme-demo-17's first Question and reads up to the snapshot that took it.
fn park_asking(engine: &mut Engine, settled: &Value) -> Value {
    let row = card_row(settled, ASKING).unwrap();
    assert_eq!(
        (&row["tier"], &row["questionFirst"]),
        (&json!("c2/high"), &json!(true)),
        "{row}"
    );
    reply(
        engine,
        settled,
        "1793534400010-answer-p",
        ASKING_FIRST,
        Reply::Clarify {
            at: "2026-11-01T12:10:00.000Z",
        },
    );
    engine.until(|frame| {
        batch(frame)["state"] == "open"
            && doc(frame, "1793534400010-answer-p").is_some_and(|doc| doc["doneAt"].is_string())
    })
}

/// Issue #14: a clarify answer to a rating Question parks its Item. The Item keeps its Class,
/// rating and Questions, its start card row still says a Question comes first, and no `claude`
/// call is made; a later answer to another of its Questions unparks it, with no call either.
#[test]
fn a_clarify_parks_its_item_with_no_call() {
    let site = asking_site();
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);

    let parked = park_asking(&mut engine, &settled);

    let clarify = doc(&parked, "1793534400010-answer-p").unwrap();
    assert!(clarify["doneAt"].is_string(), "the clarify is taken");
    assert!(clarify["note"].is_null());
    assert_eq!(clarify["clarify"], true);
    assert_eq!(
        item(&parked, ASKING),
        item(&settled, ASKING),
        "the Item as it was"
    );
    for id in [ASKING_FIRST, ASKING_SECOND] {
        assert_eq!(question(&parked, id), question(&settled, id), "{id} stays");
    }
    assert_eq!(
        gate(&parked).unwrap()["askedAt"],
        gate(&settled).unwrap()["askedAt"],
        "the card lists the same Items: it stays"
    );
    assert_eq!(card_row(&parked, ASKING).unwrap()["questionFirst"], true);
    assert_eq!(site.calls().len(), 5, "no claude call");

    reply(
        &mut engine,
        &parked,
        "1793534400011-answer-q",
        ASKING_SECOND,
        Reply::Answer {
            text: "UTC",
            at: "2026-11-01T12:11:00.000Z",
        },
    );
    engine.until(|frame| {
        batch(frame)["state"] == "open"
            && doc(frame, "1793534400011-answer-q").is_some_and(|doc| doc["doneAt"].is_string())
    });
    assert_eq!(site.calls().len(), 5, "no claude call");
}

/// A clarify on the continue confirm parks acme-demo-13; a later Yes to that confirm both
/// unparks and continues it, so it is rated: the Run's task learns of the new parked set
/// before the Yes's work, which it would otherwise drop as parked.
#[test]
fn a_continue_yes_after_a_clarify_rates_the_item() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    reply(
        &mut engine,
        &settled,
        "1793534400010-answer-p",
        CONTINUE,
        Reply::Clarify {
            at: "2026-11-01T12:10:00.000Z",
        },
    );
    let clarified = engine.until(|frame| taken(frame, "1793534400010-answer-p"));
    assert!(doc(&clarified, "1793534400010-answer-p").unwrap()["note"].is_null());
    assert_eq!(item(&clarified, HELD)["class"], "blocked");

    reply(
        &mut engine,
        &clarified,
        "1793534400011-answer-c",
        CONTINUE,
        Reply::Answer {
            text: "Yes",
            at: "2026-11-01T12:11:00.000Z",
        },
    );
    let rated = engine.until(|frame| item(frame, HELD)["tier"].is_string());

    let calls = site.logged(6);
    assert_eq!(item_of(&calls[5]), HELD);
    assert_eq!(item(&rated, HELD)["class"], "todo");
}

/// Review Focus 5, an old store's reviewer `choice` (spec §9.1 asks none any more; put in the
/// state through the dev seam, asked in this Run): a free-text answer that is no option and
/// names no reviewer is taken with "not a GitHub login", and the same Question is asked again
/// under a new id, with `notify` (the HUD closed the first one's card); a login to the new one
/// is taken trimmed, with no note.
#[test]
fn a_free_text_reviewer_that_is_no_login_is_noted_and_the_question_stays() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.start(START_ID);
    let booted = engine.settled(START_ID);
    let reviewers = |frame: &Value| -> Vec<String> {
        frame["state"]["questions"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, asked)| asked["question"] == "Who reviews acme/demo?")
            .map(|(id, _)| id.clone())
            .collect()
    };
    assert_eq!(reviewers(&booted), Vec::<String>::new(), "no reviewer card");
    let asked_at = gate(&booted).unwrap()["askedAt"].clone();
    engine.send(
        &json!({"type": "dev.apply", "req": "old-card", "patch": {"questions": {
        "repo-acme-demo-1": {"kind": "choice", "item": null, "repo": "acme/demo",
            "question": "Who reviews acme/demo?", "recommended": "reviewer-a",
            "evidence": "The Worker asks this login to review its PR.",
            "options": ["reviewer-a", "reviewer-b"], "draft": null, "askedAt": asked_at}}}}),
    );
    let settled = engine.until(|frame| !reviewers(frame).is_empty());
    let first = reviewers(&settled);
    assert_eq!(first.len(), 1, "{first:?}");
    let id = first[0].clone();

    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400003-answer-r",
        &id,
        "Ada L. (the lead)",
    );
    let noted = engine.until(|frame| taken(frame, "1793534400003-answer-r"));
    assert_eq!(
        doc(&noted, "1793534400003-answer-r").unwrap()["note"],
        "not a GitHub login"
    );
    assert_eq!(
        question(&noted, &id),
        question(&settled, &id),
        "the one answered stays"
    );
    let again: Vec<String> = reviewers(&noted)
        .into_iter()
        .filter(|other| *other != id)
        .collect();
    assert_eq!(again.len(), 1, "asked again: {again:?}");
    let again = again[0].clone();
    assert_eq!(
        question(&noted, &again)["options"],
        question(&settled, &id)["options"]
    );
    // The `notify` follows the commit's snapshot: read the frames up to now.
    engine.current();
    assert!(
        engine
            .notified
            .iter()
            .any(|notify| notify["question"] == again.as_str()),
        "{again} raised notify"
    );

    answer_as_asked(
        &mut engine,
        &noted,
        "1793534400004-answer-r",
        &again,
        " reviewer-b ",
    );
    let login = engine.until(|frame| taken(frame, "1793534400004-answer-r"));
    let kept = doc(&login, "1793534400004-answer-r").unwrap();
    assert!(kept["note"].is_null(), "{kept}");
    assert_eq!(kept["answer"], "reviewer-b");
}

#[test]
fn continue_yes_makes_the_item_todo_and_rates_it() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    assert_eq!(item(&settled, HELD)["class"], "blocked");

    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400003-answer-c",
        CONTINUE,
        "Yes",
    );
    let rated = engine.until(|frame| {
        item(frame, HELD)["tier"].is_string()
            && card_items(gate(frame).unwrap_or(&Value::Null)).contains(&HELD.to_owned())
    });

    let calls = site.calls();
    assert_eq!(calls.len(), 6, "one call more");
    assert_eq!(item_of(&calls[5]), HELD);
    let held = item(&rated, HELD);
    assert_eq!(held["class"], "todo");
    assert!(held["next"].is_null(), "{}", held["next"]);
    assert_eq!(batch(&rated)["state"], "open");
    assert!(doc(&rated, "1793534400003-answer-c").unwrap()["note"].is_null());
}

/// P3 Task 4a: the start card's Not now starts nothing and keeps the batch open (Ruling 4a-1):
/// the answer is taken with no note, the rating that runs goes on, no Worker starts, the
/// answered card stays and no card is asked again once the rating lands.
#[test]
fn answering_not_now_starts_nothing_and_keeps_the_batch() {
    let site = Site::new();
    site.rate_as(HELD, Some(&json!({"delayMs": 1500})));
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400003-answer-c",
        CONTINUE,
        "Yes",
    );
    assert_eq!(item_of(&site.logged(6)[5]), HELD);

    answer_as_asked(
        &mut engine,
        &settled,
        "1793534400004-answer-g",
        GATE,
        "Not now",
    );
    let taken_now = engine.until(|frame| taken(frame, "1793534400004-answer-g"));
    engine.until(|frame| item(frame, HELD)["tier"].is_string());
    thread::sleep(Duration::from_millis(500));
    let now = engine.current();

    assert_eq!(
        doc(&taken_now, "1793534400004-answer-g").unwrap()["note"],
        Value::Null
    );
    assert_eq!(batch(&now)["state"], "open");
    for id in ["acme-demo-17", "acme-api-5", HELD] {
        assert!(item(&now, id)["worker"].is_null(), "{id} starts nothing");
    }
    assert!(question(&now, GATE).is_object(), "the answered card stays");
    assert!(question(&now, "b1-2").is_null(), "no card is asked again");
}

/// D14: an answer to a start card whose row picks a model outside the repository's bounds and a
/// machine with no clone is refused `invalid` before it is stored, with one line per fault (the
/// HUD fake's words); the card stays open and nothing starts.
#[test]
fn a_start_row_outside_the_bounds_or_on_a_machine_without_the_clone_is_invalid() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    let id = "1793534400004-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": GATE, "questionAskedAt": question(&settled, GATE)["askedAt"],
        "answer": "Start", "attachments": [],
        "rows": [{"item": "acme-demo-17", "tier": "c4/high", "host": "Nowhere"}],
        "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));

    let reply = engine.reply_to(id);

    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "invalid");
    assert_eq!(
        reply["error"]["message"],
        "acme-demo-17: c4/high is outside acme/demo's models (c1/medium to c3/high)\n\
         acme-demo-17: Nowhere holds no clone of acme/demo"
    );
    assert!(stored(&site, id).is_null(), "not stored");
    let now = engine.current();
    assert!(item(&now, "acme-demo-17")["worker"].is_null());
}

/// P4 Task 6 (review m1): a `changeFlow` is `invalid` at `inbox.add`, before it is stored, when it
/// names no flow, a flow its repository does not have, or an Item that started.
#[test]
fn a_change_flow_with_no_flow_or_an_unknown_one_or_after_the_start_is_invalid() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled(&site, &fake);
    let change = |engine: &mut Engine, id: &str, flow: Value| {
        engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
            "kind": "command", "type": "changeFlow", "item": "acme-demo-17", "flow": flow,
            "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
        let reply = engine.reply_to(id);
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(reply["error"]["code"], "invalid", "{reply}");
        assert!(stored(&site, id).is_null(), "not stored");
        reply["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };

    let none = change(&mut engine, "1793534400004-command-f1", Value::Null);
    assert!(none.contains("changeFlow"), "{none}");
    assert_eq!(
        change(&mut engine, "1793534400004-command-f2", json!("f7")),
        "acme/demo has no flow f7"
    );
    engine.yes(&settled, "1793534400005-answer-g");
    engine.until(|frame| item(frame, "acme-demo-17")["worker"].is_object());
    assert_eq!(
        change(&mut engine, "1793534400006-command-f3", json!("quick-task")),
        "the flow is fixed once the Item started"
    );
}

/// Waits until `done` holds, at most [`common::WAIT`]; `what` says what did not happen.
fn wait_until(what: impl Fn() -> String, done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + common::WAIT;
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{}", what());
        thread::sleep(Duration::from_millis(100));
    }
}

/// The open trust card of `frame` whose question names `clone`, by id.
fn trust_card_of(frame: &Value, clone: &str) -> Option<(String, Value)> {
    frame["state"]["questions"]
        .as_object()?
        .iter()
        .find(|(_, question)| {
            question["question"]
                .as_str()
                .is_some_and(|text| text.contains(clone))
        })
        .map(|(id, question)| (id.clone(), question.clone()))
}

/// P3 Task 7 (the carry from Task 4a): an Item whose start card row picks the second machine that
/// holds its clone starts there, its Worker names that machine as soon as the start is sent, and
/// its later steps run there too, never on the first machine with the clone: the trust card its
/// `--bg` asks names box and its Yes writes the entry there, and the skip's stop of its agent runs
/// in `box`'s clone.
#[test]
fn an_item_started_on_the_second_machine_runs_its_later_steps_there() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, box_clone) = common::with_box(&site, &fake);
    engine.start_with(START_ID, 2);
    let settled = engine.settled(START_ID);

    let id = "1793534400004-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": GATE, "questionAskedAt": question(&settled, GATE)["askedAt"],
        "answer": "Start", "attachments": [],
        "rows": [{"item": "acme-demo-17", "tier": null, "host": "box"}],
        "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
    let sent = engine.until(|frame| item(frame, "acme-demo-17")["worker"].is_object());
    assert_eq!(
        item(&sent, "acme-demo-17")["worker"]["host"],
        "box",
        "named when sent"
    );

    // The `--bg` on box says its clone is not trusted: the trust card names box, and its Yes
    // writes the entry there, never on the first machine (whose clone is trusted already).
    let asked = engine.until(|frame| trust_card_of(frame, "box-code/demo").is_some());
    let (card, trust) = trust_card_of(&asked, "box-code/demo").unwrap();
    assert!(
        trust["evidence"].as_str().unwrap().contains("on host box"),
        "{trust}"
    );
    let yes = "1793534400006-answer-t";
    engine.send(&json!({"type": "inbox.add", "req": yes, "id": yes, "doc": {
        "kind": "answer", "question": card, "questionAskedAt": trust["askedAt"],
        "answer": "Yes", "attachments": [],
        "at": "2026-11-01T12:06:30.000Z", "doneAt": null, "note": null}}));
    wait_until(
        || "box's clone not trusted".to_owned(),
        || site.config.trusted(&box_clone),
    );
    let on_box = |call: &Value| {
        call["cwd"]
            .as_str()
            .is_some_and(|cwd| cwd.starts_with(box_clone.to_str().unwrap()))
    };
    wait_until(
        || format!("no start on box: {:?}", site.bg_calls()),
        || site.bg_calls().iter().any(on_box),
    );
    let working = engine.until(|frame| {
        let worker = &item(frame, "acme-demo-17")["worker"];
        worker["state"] == "working" && worker["id"].is_string()
    });
    let gh_17 = item(&working, "acme-demo-17")["worker"]["id"].clone();

    let skip = "1793534400005-command-s";
    engine.send(
        &json!({"type": "inbox.add", "req": skip, "id": skip, "doc": {
        "kind": "command", "type": "skip", "item": "acme-demo-17",
        "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}),
    );
    // Only gh-17's stops: acme-api-5's Worker (on the first machine, the one with acme/api's
    // clone) is stopped there for its own resume.
    let stops = || {
        site.calls()
            .into_iter()
            .filter(|call| {
                call["argv"].get(1).is_some_and(|arg| arg == "stop")
                    && call["argv"].get(2) == Some(&gh_17)
            })
            .collect::<Vec<_>>()
    };
    wait_until(
        || format!("no stop: {:?}", site.calls()),
        || !stops().is_empty(),
    );
    assert!(
        stops().iter().all(on_box),
        "every stop on box: {:?}",
        stops()
    );
}

/// Review Focus 5 through the actor (P3 Task 7): the local machine runs one agent at once (the one
/// limit, issue #35), so the second start waits for a free agent place on the machine; raising the
/// machine's agents at once (`hosts.set`) settles the batch again and the held Item starts.
#[test]
fn a_machine_limit_holds_a_start_until_hosts_set_raises_it() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, settled) = settled_with(&site, &fake, 4);
    engine.set_local_agents(1, "hosts-1");
    let local = engine.current()["hosts"][0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let line = format!("waits for a free agent place on {local}");

    let id = "1793534400004-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": GATE, "questionAskedAt": question(&settled, GATE)["askedAt"],
        "answer": "Start", "attachments": [],
        "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
    let held = engine.until(|frame| {
        frame["state"]["items"]
            .as_object()
            .is_some_and(|items| items.values().any(|item| item["next"] == line.as_str()))
    });
    let items = held["state"]["items"].as_object().unwrap();
    let working = items
        .values()
        .filter(|item| item["worker"]["state"] == "working")
        .count();
    assert_eq!(working, 1, "one agent on the machine");
    let waiting: Vec<String> = items
        .iter()
        .filter(|(_, item)| item["next"] == line.as_str())
        .map(|(id, _)| id.clone())
        .collect();

    // Review M1: the trigger is `hosts.set` itself. The first agent's row has shown and the
    // frames went quiet, so no other commit dispatches now; the held start must go within a few
    // seconds (the agents poll's next read is 15 s away).
    engine.until(|frame| {
        frame["state"]["items"]
            .as_object()
            .is_some_and(|items| items.values().any(|item| item["worker"]["id"].is_string()))
    });
    let mut rev = engine.current()["rev"].clone();
    loop {
        thread::sleep(Duration::from_millis(1500));
        let now = engine.current()["rev"].clone();
        if now == rev {
            break;
        }
        rev = now;
    }
    engine.set_local_agents(2, "hosts-2");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let freed = loop {
        let now = engine.current();
        if item(&now, &waiting[0])["worker"]["state"] == "working" {
            break now;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "hosts.set started nothing: {}",
            item(&now, &waiting[0])
        );
        thread::sleep(Duration::from_millis(50));
    };
    assert_ne!(item(&freed, &waiting[0])["next"], line.as_str());
}

/// Issue #132: the local machine runs one agent at once. Its first Worker's session goes idle
/// (a turn cut at the usage limit: the row says `idle`, the Worker stays `working` in the store),
/// so it takes no place and the held Item starts, with no `hosts.set` and no new answer: the
/// agents poll's second read of the idle session settles the batch again. The HUD counts the same way.
#[test]
fn an_idle_session_frees_its_place_and_the_held_item_starts() {
    let site = Site::new();
    let fake = fake();
    // The first Worker's turn outlasts the test, so only its row's `idle` frees the place.
    site.worker_as(
        "gh-17",
        Some(&json!({"turns": [{"delayMs": 600_000, "text": "READY: abc1234"}]})),
    );
    let (mut engine, settled) = settled_with(&site, &fake, 4);
    engine.set_local_agents(1, "hosts-1");
    let local = engine.current()["hosts"][0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let line = format!("waits for a free agent place on {local}");

    let id = "1793534400004-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": GATE, "questionAskedAt": question(&settled, GATE)["askedAt"],
        "answer": "Start", "attachments": [],
        "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
    let held = engine.until(|frame| {
        frame["state"]["items"]
            .as_object()
            .is_some_and(|items| items.values().any(|item| item["next"] == line.as_str()))
    });
    let waiting: Vec<String> = held["state"]["items"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, item)| item["next"] == line.as_str())
        .map(|(id, _)| id.clone())
        .collect();
    let running = engine.until(|frame| {
        frame["state"]["items"].as_object().is_some_and(|items| {
            items.values().any(|item| {
                item["worker"]["id"].is_string() && item["worker"]["state"] == "working"
            })
        })
    });
    let first = running["state"]["items"]
        .as_object()
        .unwrap()
        .values()
        .find_map(|item| item["worker"]["id"].as_str())
        .unwrap()
        .to_owned();

    testkit::workers::update_rows(site.claude_config(), |rows| {
        for row in rows.iter_mut().filter(|row| row["id"] == first.as_str()) {
            row["status"] = json!("idle");
        }
    })
    .unwrap();

    // The agents poll reads every 15 s, and a session frees its place once it read idle at two
    // polls in a row.
    let deadline = std::time::Instant::now() + Duration::from_secs(75);
    let freed = loop {
        let now = engine.current();
        if item(&now, &waiting[0])["worker"]["state"] == "working" {
            break now;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "an idle session still holds the place: {}",
            item(&now, &waiting[0])
        );
        thread::sleep(Duration::from_millis(200));
    };
    assert_ne!(item(&freed, &waiting[0])["next"], line.as_str());
}

/// Issue #132 (the comment after #145): an engine restarted with a stored `working` Worker whose
/// session no longer exists, and one held Item; the local machine runs one agent at once.
///
/// gh-17's first turn ends with no result line, so it is resumed once; the resume's turn runs
/// (read busy) and outlasts the test. Then the engine stops and the session goes with it: no
/// process and no row, its transcript's last text the one already acted on. After the restart
/// the agents poll reads the session gone twice in a row, so it takes no place and the held Item
/// starts; and the Item whose session is gone does not stay `working` on it with no agent.
#[test]
fn after_a_restart_a_working_worker_with_no_session_frees_its_place() {
    let site = Site::new();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(&json!({
            "turns": [{"delayMs": 200, "text": "Looking at the audit schema."}],
            "onResume": [{"delayMs": 600_000, "text": "READY: abc1234"}],
        })),
    );
    let (mut engine, settled) = settled_with(&site, &fake, 4);
    engine.set_local_agents(1, "hosts-1");
    let local = engine.current()["hosts"][0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let line = format!("waits for a free agent place on {local}");

    let id = "1793534400004-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": GATE, "questionAskedAt": question(&settled, GATE)["askedAt"],
        "answer": "Start", "attachments": [],
        "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
    let held = engine.until(|frame| {
        frame["state"]["items"]
            .as_object()
            .is_some_and(|items| items.values().any(|item| item["next"] == line.as_str()))
    });
    let waiting: Vec<String> = held["state"]["items"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, item)| item["next"] == line.as_str())
        .map(|(id, _)| id.clone())
        .collect();
    let gone = "acme-demo-17";
    assert!(!waiting.iter().any(|id| id == gone), "gh-17 started first");

    // The resume once landed and its turn was read busy (the store's engine-only mark).
    let path = site.path("data/store.json");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let session = loop {
        let stored: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let worker = &stored["hud"]["items"][gone]["worker"];
        if worker["state"] == "working" && worker["resumeTurn"]["working"] == true {
            break worker["sessionId"].as_str().unwrap().to_owned();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the resume's turn was not read busy: {worker}"
        );
        thread::sleep(Duration::from_millis(200));
    };

    // The engine stops; the session goes with it: no process, no row. Its transcript stays.
    engine.kill();
    let config = site.claude_config().to_path_buf();
    testkit::workers::update_rows(&config, |rows| {
        for row in rows.iter() {
            if row["sessionId"] == session.as_str()
                && let Some(pid) = row["pid"].as_u64()
            {
                testkit::workers::kill(u32::try_from(pid).unwrap());
            }
        }
        rows.retain(|row| row["sessionId"] != session.as_str());
    })
    .unwrap();

    let mut engine = Engine::spawn(&site, &fake);
    let restarted = engine.hello();
    assert_eq!(item(&restarted, gone)["worker"]["state"], "working");

    // The agents poll reads every 15 s; a gone session frees its place at its second read.
    let started = std::cell::Cell::new(false);
    let moved_on = std::cell::Cell::new(false);
    let seen = |frame: &Value| {
        started.set(started.get() || item(frame, &waiting[0])["worker"]["state"] == "working");
        let worker = &item(frame, gone)["worker"];
        moved_on.set(
            moved_on.get()
                || worker["state"] != "working"
                || worker["sessionId"] != session.as_str(),
        );
        started.get() && moved_on.get()
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    while !(started.get() && moved_on.get()) {
        assert!(
            std::time::Instant::now() < deadline,
            "held started: {}, the gone session's Item moved on: {}: {}",
            started.get(),
            moved_on.get(),
            item(&engine.current(), gone)
        );
        let now = engine.current();
        if seen(&now) {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Review I2 of Task 7a: after a restart, an Item whose Worker runs on `box` has its later steps
/// wait for `box`'s scan; none moves to the first machine with the clone meanwhile. The skip's
/// stop waits while `box` is down and runs on `box` once it is back.
///
/// The Worker's turn outlasts the test: a turn that ended before the kill would have the first
/// engine (with `box` up) stop and resume it, a stop the second engine never sent (issue #71).
#[test]
fn after_a_restart_an_items_step_waits_for_its_machine_and_never_moves() {
    let site = Site::new();
    let fake = fake();
    site.worker_as(
        "gh-17",
        Some(&json!({"turns": [{"delayMs": 600_000, "text": "READY: abc1234"}]})),
    );
    let (mut engine, box_clone) = common::with_box(&site, &fake);
    common::trust(&site, &box_clone);
    engine.start_with(START_ID, 2);
    let settled = engine.settled(START_ID);
    let id = "1793534400004-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": GATE, "questionAskedAt": question(&settled, GATE)["askedAt"],
        "answer": "Start", "attachments": [],
        "rows": [{"item": "acme-demo-17", "tier": null, "host": "box"}],
        "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
    engine.until(|frame| item(frame, "acme-demo-17")["worker"]["id"].is_string());

    engine.kill();
    fs::write(site.path("box-down"), "").unwrap();
    let mut engine = Engine::spawn(&site, &fake);
    engine.hello();
    engine.until(|frame| {
        frame["hosts"][0]["state"]["type"] == "ok"
            && frame["hosts"][0]["clones"]
                .as_array()
                .is_some_and(|c| !c.is_empty())
            && frame["hosts"][1]["state"]["type"] == "unreachable"
    });
    let skip = "1793534400005-command-s";
    engine.send(
        &json!({"type": "inbox.add", "req": skip, "id": skip, "doc": {
        "kind": "command", "type": "skip", "item": "acme-demo-17",
        "at": "2026-11-01T12:07:00.000Z", "doneAt": null, "note": null}}),
    );
    // The stops of acme/demo's agents (acme/api's Worker is the local machine's own).
    let stops = || {
        site.calls()
            .into_iter()
            .filter(|call| call["argv"].get(1).is_some_and(|arg| arg == "stop"))
            .filter(|call| {
                call["cwd"]
                    .as_str()
                    .is_some_and(|cwd| cwd.contains("/demo"))
            })
            .collect::<Vec<_>>()
    };
    thread::sleep(Duration::from_secs(3));
    assert_eq!(stops(), Vec::<Value>::new(), "no stop while box is down");

    fs::remove_file(site.path("box-down")).unwrap();
    wait_until(
        || format!("no stop: {:?}", site.calls()),
        || !stops().is_empty(),
    );
    let on_box = |call: &Value| {
        call["cwd"]
            .as_str()
            .is_some_and(|cwd| cwd.starts_with(box_clone.to_str().unwrap()))
    };
    // acme/demo's stops all run on box (acme/api's Worker is the local machine's own).
    let demo = |call: &&Value| {
        call["cwd"]
            .as_str()
            .is_some_and(|cwd| cwd.contains("/demo"))
    };
    assert!(
        stops().iter().filter(demo).all(on_box),
        "every stop of acme/demo on box: {:?}",
        stops()
    );
}
