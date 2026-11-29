//! A Run resumed after an engine restart (D13): two `jarvis-engine serve` processes, one after
//! the other, on one data folder, against one fake GitHub, with the stub `gh` and the fake
//! `claude` of `common`. The first engine is killed (SIGKILL, as a crash would) once what the
//! test needs is in its store; the second resumes the Run the store holds live, before its
//! first request: the start step again, its Board result carried over in Live mode.
//!
//! The recorded board rates five Items, in dispatch order: acme-demo-19, acme-demo-22,
//! acme-demo-20, acme-demo-17 and acme-api-5; acme-demo-13 is held On Hold with its blockers
//! closed, and asked to continue. Every wait reads observable state (a snapshot, the store
//! file, the fake's log), bounded by `common::WAIT`. Unix only.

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

use std::collections::BTreeMap;
use std::fs;

use common::{Engine, START_ID, Site, fake, gate, item, item_of, slow};
use serde_json::{Value, json};
use testkit::github::{FakeGithub, IssueEdit};

/// The Items the recorded board rates, in dispatch order.
const RATED: [&str; 5] = [
    "acme-demo-19",
    "acme-demo-22",
    "acme-demo-20",
    "acme-demo-17",
    "acme-api-5",
];
/// The held Item whose blockers closed, and the `confirm` that asks to continue it.
const HELD: &str = "acme-demo-13";
const CONTINUE: &str = "acme-demo-13-1";

/// The store file as the engine last committed it.
fn stored(site: &Site) -> Value {
    serde_json::from_str(&fs::read_to_string(site.path("data/store.json")).unwrap()).unwrap()
}

/// Replaces the store file between two engines.
fn store(site: &Site, value: &Value) {
    fs::write(site.path("data/store.json"), value.to_string()).unwrap();
}

/// How many of [`RATED`] carry a rating in `frame`.
fn rated(frame: &Value) -> usize {
    RATED
        .iter()
        .filter(|id| item(frame, id)["tier"].is_string())
        .count()
}

/// The fake's rating of Item 17 with two Questions (`fixtures/claude/acme-demo-17.json`).
fn asking() -> Value {
    serde_json::from_str(include_str!("../../fixtures/claude/acme-demo-17.json")).unwrap()
}

/// The Questions of `frame`, by id.
fn questions(frame: &Value) -> BTreeMap<String, Value> {
    frame["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, question)| (id.clone(), question.clone()))
        .collect()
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

/// An answer doc: `answer` to the Question `question` as it was asked at `asked_at`, untaken.
fn answer_doc(question: &str, asked_at: &Value, answer: &str) -> Value {
    json!({"kind": "answer", "question": question, "questionAskedAt": asked_at,
           "answer": answer, "attachments": [], "at": "2026-11-01T12:05:00.000Z",
           "doneAt": null, "note": null})
}

/// Sends the answer doc `id`: `answer` to the Question `question` as `frame` asked it.
fn answer(engine: &mut Engine, frame: &Value, id: &str, question: &str, answer: &str) {
    let asked_at = &frame["state"]["questions"][question]["askedAt"];
    assert!(asked_at.is_string(), "{question} is asked: {frame}");
    let doc = answer_doc(question, asked_at, answer);
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": doc}));
}

/// The second engine's snapshot once the batch it resumed settled again: two probes of its own
/// past its Board commit (user-flow P3: no stored wake says it), counted from its spawn, since
/// they can go out before `Engine::serve` returns; open at a start card.
fn resumed(engine: &mut Engine) -> Value {
    engine.after_its_probes(2);
    engine.current_once(|frame| batch(frame)["state"] == "open" && gate(frame).is_some())
}

/// The fixtures `common::fake` serves.
const SERVED: [&str; 6] = [
    "project-acme-7-items.graphql.json",
    "project-acme-7-view-2.graphql.json",
    "issues-acme-demo.graphql.json",
    "issues-acme-api.graphql.json",
    "rating-facts-acme-demo.graphql.json",
    "rating-facts-acme-api.graphql.json",
];

/// The fake GitHub of `common::fake`, with the fixture `copied` served from a copy in the
/// site, so a test can change it between the two engines ([`change_served`]).
fn fake_copying(site: &Site, copied: &str) -> FakeGithub {
    fake_copying_each(site, &[copied])
}

/// As [`fake_copying`], with each fixture of `copied` served from a copy.
fn fake_copying_each(site: &Site, copied: &[&str]) -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    for name in SERVED.iter().filter(|name| !copied.contains(name)) {
        fake.serve_fixture(name).unwrap();
    }
    for name in copied {
        let recorded = testkit::github::fixture(name).unwrap();
        fs::write(site.path(name), recorded.to_string()).unwrap();
        fake.serve_file(&site.path(name)).unwrap();
    }
    fake
}

/// Changes the copied fixture `copied` with `change`, and serves it again.
fn change_served(site: &Site, fake: &FakeGithub, copied: &str, change: impl FnOnce(&mut Value)) {
    let path = site.path(copied);
    let mut served: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    change(&mut served);
    fs::write(&path, served.to_string()).unwrap();
    fake.serve_file(&path).unwrap();
}

/// D13 with Live mode: every Question stays as it was asked, an answer given stays taken, and
/// a continue answer the first engine never took (it reached the store while the Run booted)
/// waits, untaken, for the resumed Board commit (Ruling B-T7c), then acts.
#[test]
fn a_restart_keeps_every_open_question_and_its_answers() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&slow()));
    site.rate_as("acme-demo-17", Some(&asking()));
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    let asked = first.until(|frame| {
        rated(frame) == 4
            && frame["state"]["questions"]["acme-demo-17-2"].is_object()
            && frame["state"]["questions"][CONTINUE].is_object()
    });
    answer(
        &mut first,
        &asked,
        "1793534400003-answer-r",
        "acme-demo-17-1",
        "Keep them",
    );
    first.until(|frame| taken(frame, "1793534400003-answer-r"));
    let before = first.current();
    assert_eq!(batch(&before)["state"], "booting", "19 is still rated");
    drop(first);

    let mut file = stored(&site);
    let asked_at = &before["state"]["questions"][CONTINUE]["askedAt"];
    file["inbox"]["1793534400005-answer-c"] = answer_doc(CONTINUE, asked_at, "No");
    store(&site, &file);
    site.rate_as("acme-demo-19", None);
    fake.next_secondary_limit(Some(3));
    let mut second = Engine::serve(&site, &fake);
    let held = second.current_once(|frame| frame["github"]["state"] == "limited");
    resumed(&mut second);
    let after = second.current_once(|frame| {
        taken(frame, "1793534400005-answer-c") && batch(frame)["state"] == "open"
    });

    // 3B-U6: a continue on a Run that was boarded goes on before its Board commit, and that
    // commit keeps what it made of the Item (the state is the Run's own, not the Run before's).
    assert_eq!(batch(&held)["state"], "booting");
    let now = questions(&after);
    for (id, question) in questions(&before) {
        assert_eq!(now.get(&id), Some(&question), "{id} stays as it was asked");
    }
    assert_eq!(
        now.keys()
            .filter(|id| !before["state"]["questions"][id.as_str()].is_object())
            .collect::<Vec<_>>(),
        ["b1-1"],
        "only the gate is new"
    );
    assert_eq!(
        doc(&after, "1793534400003-answer-r"),
        doc(&before, "1793534400003-answer-r")
    );
    assert!(doc(&after, "1793534400005-answer-c").unwrap()["note"].is_null());
    assert_eq!(item(&after, HELD)["class"], "skipped");
    assert_eq!(item(&after, HELD)["next"], "stays On Hold");
    let calls = site.calls();
    assert_eq!(calls.len(), 6, "19 alone is rated again");
    assert_eq!(item_of(&calls[5]), "acme-demo-19");
}

/// The open gate stays when the plan is the same: no new gate, no `notify`, no call; an
/// answered continue confirm stays answered (Ruling B-T11b); and the gate is the resumed
/// Run's own, so an answer to it stops the Run.
#[test]
fn a_restart_at_the_gate_keeps_the_open_gate_when_the_plan_is_the_same() {
    let site = Site::new();
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    let settled = first.settled(START_ID);
    let open = gate(&settled).unwrap().clone();
    answer(
        &mut first,
        &settled,
        "1793534400003-answer-c",
        CONTINUE,
        "No",
    );
    first.until(|frame| item(frame, HELD)["class"] == "skipped");
    let settled = first.current();
    drop(first);

    let mut second = Engine::serve(&site, &fake);
    let after = resumed(&mut second);

    assert_eq!(gate(&after), Some(&open));
    assert_eq!(
        item(&after, HELD)["next"],
        "stays On Hold",
        "the answer stands"
    );
    assert_eq!(
        questions(&after),
        questions(&settled),
        "13 is not asked again"
    );
    assert!(after["state"]["questions"]["b1-1"].is_object());
    assert_eq!(site.calls().len(), 5);
    assert!(second.notified.is_empty(), "{:?}", second.notified);

    // The resumed batch keeps its start card: it is answerable, not superseded (Not now is
    // taken with no note and the batch stays open).
    answer(
        &mut second,
        &after,
        "1793534400004-answer-g",
        "b1-1",
        "Not now",
    );
    let answered = second.until(|frame| taken(frame, "1793534400004-answer-g"));
    let note = &doc(&answered, "1793534400004-answer-g").unwrap()["note"];
    assert_eq!(note, &Value::Null);
    assert_eq!(batch(&answered)["state"], "open");
}

/// Question ids are never reused: the resumed Run asks on from `run.questionIds`. Item 17's
/// text changed while the engine was down, so it is rated again, with a new Tier: its new
/// Questions take the next ids; the start card lists the same Items, so it stays, its row on
/// the new Tier.
#[test]
fn no_question_id_is_asked_twice_across_a_restart() {
    let site = Site::new();
    site.rate_as("acme-demo-17", Some(&asking()));
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    let settled = first.settled(START_ID);
    let asked = questions(&settled);
    assert!(asked.contains_key("acme-demo-17-2") && asked.contains_key("b1-1"));
    drop(first);

    fake.edit_issue(
        "acme/demo#17",
        IssueEdit {
            body: Some("Audit entries go to their own table, kept for seven years.".to_owned()),
            ..IssueEdit::default()
        },
    )
    .unwrap();
    let mut opus = asking();
    // More than one area: the table's `c3/medium`.
    opus["rating"]["signals"] = json!({"size": "many", "clarity": "named", "novelty": "extend",
        "risk": "none", "tests": "present"});
    site.rate_as("acme-demo-17", Some(&opus));
    let mut second = Engine::serve(&site, &fake);
    let after = second.current_once(|frame| {
        batch(frame)["state"] == "open"
            && item(frame, "acme-demo-17")["tier"] == "c3/medium"
            && common::card_row(frame, "acme-demo-17").is_some_and(|row| row["tier"] == "c3/medium")
    });

    let now = questions(&after);
    for (id, question) in &now {
        if let Some(was) = asked.get(id) {
            assert_eq!(
                question["askedAt"], was["askedAt"],
                "{id} is not asked again"
            );
        }
    }
    let new: Vec<&String> = now.keys().filter(|id| !asked.contains_key(*id)).collect();
    assert_eq!(new, ["acme-demo-17-3", "acme-demo-17-4"]);
    assert_eq!(site.calls().len(), 6);
}

/// Ruling B-T11e: an Item that left the scope while the engine was down ends at the resume as
/// the poll ends one: acme/api#5's card is gone and its issue open, so it is skipped, "left
/// the scope", its Questions go, and the plan drops it.
#[test]
fn an_item_that_left_the_scope_while_the_engine_was_down_ends() {
    let site = Site::new();
    site.rate_as("acme-api-5", Some(&asking()));
    let items = "project-acme-7-items.graphql.json";
    let fake = fake_copying(&site, items);
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    let settled = first.settled(START_ID);
    assert!(settled["state"]["questions"]["acme-api-5-1"].is_object());
    drop(first);

    change_served(&site, &fake, items, |served| {
        for response in served["responses"].as_array_mut().unwrap() {
            response["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                .as_array_mut()
                .unwrap()
                .retain(|node| node["id"] != "PVTI_acme7_api5");
        }
    });
    let mut second = Engine::serve(&site, &fake);
    let after = resumed(&mut second);

    let api = item(&after, "acme-api-5");
    assert_eq!(api["class"], "skipped", "{api}");
    assert_eq!(api["next"], "left the scope");
    assert!(
        questions(&after)
            .keys()
            .all(|id| !id.starts_with("acme-api-5")),
        "its Questions go"
    );
    let plan = common::card_items(gate(&after).unwrap());
    assert!(!plan.contains(&"acme-api-5".to_owned()), "{plan:?}");
    assert_eq!(site.calls().len(), 5, "no claude call");
}

/// Ruling B-F6: the read of how a gone Item left fails for good at the resume (GitHub
/// refuses the query). The Run goes on, as a poll does: acme/api#5 stays as it was, with its
/// Questions, and no On Hold move written before the read is undone by a stopped Run.
#[test]
fn a_gone_items_read_that_fails_for_good_keeps_it_as_it_was() {
    let site = Site::new();
    site.rate_as("acme-api-5", Some(&asking()));
    let (items, issues) = (
        "project-acme-7-items.graphql.json",
        "issues-acme-api.graphql.json",
    );
    let fake = fake_copying_each(&site, &[items, issues]);
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    let settled = first.settled(START_ID);
    assert!(settled["state"]["questions"]["acme-api-5-1"].is_object());
    drop(first);

    change_served(&site, &fake, items, |served| {
        for response in served["responses"].as_array_mut().unwrap() {
            response["body"]["data"]["repositoryOwner"]["projectV2"]["items"]["nodes"]
                .as_array_mut()
                .unwrap()
                .retain(|node| node["id"] != "PVTI_acme7_api5");
        }
    });
    change_served(&site, &fake, issues, |served| {
        served["responses"][0]["body"] =
            json!({"data": null, "errors": [{"message": "Something went wrong"}]});
    });
    let mut second = Engine::serve(&site, &fake);
    let after = resumed(&mut second);

    assert_eq!(batch(&after)["state"], "open");
    let api = item(&after, "acme-api-5");
    assert_eq!(api["class"], item(&settled, "acme-api-5")["class"], "{api}");
    assert_eq!(api["tier"], item(&settled, "acme-api-5")["tier"]);
    assert_eq!(
        questions(&after)["acme-api-5-1"],
        questions(&settled)["acme-api-5-1"],
        "its Questions stay"
    );
}

/// Issue #14 across a restart: a parked Item stays parked. acme-demo-17, parked by a clarify,
/// waits on an open blocker when the second engine reads the board: with a Setup that
/// moves cards it would go On Hold, but it gets no write and no rating, and keeps its own.
#[test]
fn a_parked_item_stays_parked_across_a_restart() {
    let site = Site::new();
    site.rate_as("acme-demo-17", Some(&asking()));
    let issues = "issues-acme-demo.graphql.json";
    let fake = fake_copying(&site, issues);
    let mut first = Engine::serve(&site, &fake);
    first.set_up_board();
    first.start(START_ID);
    let settled = first.settled(START_ID);
    clarify(
        &mut first,
        &settled,
        "1793534400010-answer-p",
        "acme-demo-17-1",
    );
    let parked = first.until(|frame| {
        taken(frame, "1793534400010-answer-p")
            && batch(frame)["state"] == "open"
            && common::card_row(frame, "acme-demo-17")
                .is_some_and(|row| row["questionFirst"] == true)
    });
    drop(first);

    change_served(&site, &fake, issues, |served| {
        let repository = &mut served["responses"][0]["body"]["data"]["repository"];
        repository["i17"]["blockedBy"] = repository["i15"]["blockedBy"].clone();
    });
    let writes = fake.mutations().len();
    let mut second = Engine::serve(&site, &fake);
    let after = resumed(&mut second);

    let asking = item(&after, "acme-demo-17");
    assert_eq!(asking["class"], "blocked", "{asking}");
    assert_eq!(asking["tier"], item(&parked, "acme-demo-17")["tier"]);
    assert!(
        asking["history"]
            .as_object()
            .unwrap()
            .values()
            .all(|line| !line.as_str().unwrap().contains("On Hold")),
        "{asking}"
    );
    assert_eq!(fake.mutations().len(), writes, "no write");
    assert_eq!(site.calls().len(), 5, "no rating");
    for id in ["acme-demo-17-1", "acme-demo-17-2"] {
        assert_eq!(
            after["state"]["questions"][id], parked["state"]["questions"][id],
            "{id} stays"
        );
    }
}

/// Sends the clarify answer doc `id` ("I need to clarify", no option) to `question` as
/// `frame` asked it: it parks the Question's Item (issue #14).
fn clarify(engine: &mut Engine, frame: &Value, id: &str, question: &str) {
    let asked_at = &frame["state"]["questions"][question]["askedAt"];
    let mut doc = answer_doc(question, asked_at, "");
    doc["clarify"] = json!(true);
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": doc}));
}

/// Review Focus 4: the engine is killed while one rating runs (`slow`) and the other four are
/// committed; the second engine rates that one alone, and `ratingsUsed` goes on from four.
#[test]
fn a_restart_mid_rating_rates_only_the_unfinished_items() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&slow()));
    let fake = fake();
    let mut first = Engine::serve(&site, &fake);
    first.start(START_ID);
    let mid = first.until(|frame| rated(frame) == 4);
    assert!(item(&mid, "acme-demo-19")["tier"].is_null());
    assert_eq!(site.logged(5).len(), 5, "19's call runs");
    drop(first);

    site.rate_as("acme-demo-19", None);
    let mut second = Engine::serve(&site, &fake);
    let settled = resumed(&mut second);

    let calls = site.calls();
    assert_eq!(calls.len(), 6, "the second engine makes one call");
    assert_eq!(item_of(&calls[5]), "acme-demo-19");
    assert_eq!(batch(&settled)["state"], "open");
    assert!(item(&settled, "acme-demo-19")["tier"].is_string());
    for id in RATED.iter().filter(|id| **id != "acme-demo-19") {
        assert_eq!(
            item(&settled, id)["ratedAt"],
            item(&mid, id)["ratedAt"],
            "{id} keeps its rating"
        );
    }
}
