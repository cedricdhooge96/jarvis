use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    CARD, CARD_QUESTION, FIXTURE_INBOX_IDS, KEEP_IT, REMOVE_IT, REMOVE_IT_OR_KEEP_IT, SeededMark,
    at_release_start, is_card, take_answer,
};
use crate::domain::examples::{at, item_id};
use crate::domain::rules::{Patch, Taking};
use crate::domain::{
    BatchId, HudState, InboxDoc, InboxEntry, InboxId, ItemId, Question, QuestionId,
};

const NOW: &str = "2026-12-01T09:00:00.000Z";

/// `fixtures/working.json`, as `--seed` reads it: its state and its inbox.
fn working() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../fixtures/working.json")).unwrap();
    let state: HudState = serde_json::from_value(fixture["hud"].clone()).unwrap();
    let entries: Vec<InboxEntry> = serde_json::from_value(fixture["inbox"].clone()).unwrap();
    let inbox = entries
        .into_iter()
        .map(|entry| (entry.id, entry.doc))
        .collect();
    (state, inbox)
}

/// `working.json` as a seed writes it: its state marked.
fn seeded() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = working();
    state.seeded = Some(SeededMark::of(&state, inbox.keys()));
    (state, inbox)
}

/// A request the user wrote in the release build.
fn users_request() -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({
        "kind": "request", "type": "text", "repo": null, "text": "Fix the login page",
        "attachments": [], "at": "2026-12-01T08:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    (InboxId::new("1796112000000-request-mine").unwrap(), doc)
}

fn ids(inbox: &BTreeMap<InboxId, InboxDoc>) -> Vec<&str> {
    inbox.keys().map(InboxId::as_str).collect()
}

fn card_id() -> QuestionId {
    QuestionId::new(CARD).unwrap()
}

/// The card a release start asks on `state`.
fn asked(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> (HudState, Question) {
    let next = at_release_start(state, inbox, &at(NOW)).state.unwrap();
    let card = next.questions[&card_id()].clone();
    (next, card)
}

fn answer(card: &Question, said: &str) -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({
        "kind": "answer", "question": CARD, "questionAskedAt": card.asked_at(),
        "answer": said, "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (InboxId::new("1796115600000-answer-card").unwrap(), doc)
}

fn taken_patch(taking: Taking) -> Patch {
    match taking {
        Taking::Taken(patch) => patch,
        other => panic!("{other:?}"),
    }
}

fn note_of(patch: &Patch) -> Option<String> {
    let doc = serde_json::to_value(patch.inbox.values().next().unwrap()).unwrap();
    doc["note"].as_str().map(str::to_owned)
}

#[test]
fn a_seed_marks_the_fixtures_inbox_docs_items_questions_and_batches() {
    let (state, inbox) = working();
    let mark = SeededMark::of(&state, inbox.keys());
    assert_eq!(
        mark.inbox.iter().map(InboxId::as_str).collect::<Vec<_>>(),
        FIXTURE_INBOX_IDS
    );
    assert_eq!(
        mark.items,
        state.items.keys().cloned().collect::<BTreeSet<_>>()
    );
    assert_eq!(
        mark.questions,
        state.questions.keys().cloned().collect::<BTreeSet<_>>()
    );
    assert_eq!(
        mark.batches.iter().map(BatchId::as_str).collect::<Vec<_>>(),
        ["run"]
    );
}

#[test]
fn a_release_start_sets_aside_every_fixture_doc_and_keeps_the_users() {
    let (state, mut inbox) = seeded();
    let (mine, doc) = users_request();
    inbox.insert(mine.clone(), doc);
    let start = at_release_start(&state, &inbox, &at(NOW));
    assert_eq!(ids(&start.set_aside), FIXTURE_INBOX_IDS);
    assert!(!start.set_aside.contains_key(&mine));
}

/// A store seeded before the mark: the fixtures' own ids alone, and no card, as nothing else
/// of it can be told from the user's own.
#[test]
fn an_unmarked_store_sets_aside_the_fixtures_ids_and_asks_nothing() {
    let (mut state, mut inbox) = working();
    state.items.clear();
    state.questions.clear();
    let (mine, doc) = users_request();
    inbox.insert(mine, doc);
    let start = at_release_start(&state, &inbox, &at(NOW));
    assert_eq!(ids(&start.set_aside), FIXTURE_INBOX_IDS);
    assert_eq!(start.state, None);
}

#[test]
fn a_store_with_no_fixture_data_is_left_as_it_is() {
    let (mine, doc) = users_request();
    let inbox = BTreeMap::from([(mine, doc)]);
    let start = at_release_start(&HudState::default(), &inbox, &at(NOW));
    assert!(start.is_empty(), "{start:?}");
}

#[test]
fn a_release_start_asks_the_test_data_card_while_the_seeds_data_is_there() {
    let (state, inbox) = seeded();
    let (next, card) = asked(&state, &inbox);
    let Question::Choice {
        item,
        repo,
        question,
        recommended,
        evidence,
        options,
        asked_at,
        ..
    } = &card
    else {
        panic!("{card:?}");
    };
    assert_eq!((item, repo.as_deref()), (&None, Some("")));
    assert_eq!(question, CARD_QUESTION);
    assert_eq!(options, &[REMOVE_IT, KEEP_IT]);
    assert_eq!(recommended.as_deref(), Some(REMOVE_IT));
    assert_eq!(asked_at, &at(NOW));
    assert_eq!(
        evidence,
        "A debug build's --seed wrote this data folder from a fixture. Jarvis set its 3 inbox \
         docs aside; 12 Items, 5 Questions and 1 batch of it are still here. Remove it takes \
         them out; Keep it keeps them as your own."
    );
    assert!(is_card(&card_id(), &card));
    // The rest of the state is as it was; the mark stays until the answer.
    let mut without = next.clone();
    without.questions.remove(&card_id());
    assert_eq!(without, state);
}

#[test]
fn an_open_card_is_not_asked_again() {
    let (state, inbox) = seeded();
    let (next, _) = asked(&state, &inbox);
    let start = at_release_start(&next, &BTreeMap::new(), &at("2026-12-02T09:00:00.000Z"));
    assert!(start.is_empty(), "{start:?}");
}

#[test]
fn a_mark_whose_data_is_gone_goes_with_no_card() {
    let (mut state, inbox) = seeded();
    state.items.clear();
    state.questions.clear();
    state.workspace.batches.clear();
    let next = at_release_start(&state, &inbox, &at(NOW)).state.unwrap();
    assert_eq!(next.seeded, None);
    assert!(next.questions.is_empty());
}

#[test]
fn another_question_is_no_test_data_card() {
    let (state, _) = working();
    let (id, question) = state.questions.iter().next().unwrap();
    assert!(!is_card(id, question));
    assert!(!is_card(&card_id(), question));
}

#[test]
fn remove_it_takes_out_the_seeds_items_questions_and_batches() {
    let (mut state, inbox) = seeded();
    // An Item of the user's, and a Question asked later on a seeded Item.
    let mut mine = state.items[&item_id("acme-demo-101")].clone();
    mine.repo = "me/app".to_owned();
    state.items.insert(item_id("me-app-1"), mine);
    let later = state.questions[&QuestionId::new("acme-demo-101-1").unwrap()].clone();
    state
        .questions
        .insert(QuestionId::new("acme-demo-101-9").unwrap(), later);
    let (next, card) = asked(&state, &inbox);
    let (id, doc) = answer(&card, "remove it");
    let patch = taken_patch(take_answer(&next, (&id, &doc), &card_id(), &card, &at(NOW)));
    let after = patch.state.clone().unwrap();
    assert_eq!(
        after.items.keys().map(ItemId::as_str).collect::<Vec<_>>(),
        ["me-app-1"]
    );
    assert!(after.questions.is_empty(), "{:?}", after.questions.keys());
    assert!(after.workspace.batches.is_empty());
    assert_eq!(after.seeded, None);
    assert_eq!(
        note_of(&patch).as_deref(),
        Some("removed 12 Items, 6 Questions and 1 batch")
    );
}

#[test]
fn keep_it_keeps_the_seeds_data_as_the_users_own() {
    let (state, inbox) = seeded();
    let (next, card) = asked(&state, &inbox);
    let (id, doc) = answer(&card, KEEP_IT);
    let patch = taken_patch(take_answer(&next, (&id, &doc), &card_id(), &card, &at(NOW)));
    let after = patch.state.clone().unwrap();
    let mut kept = state.clone();
    kept.seeded = None;
    assert_eq!(after, kept);
    assert_eq!(note_of(&patch), None);
}

#[test]
fn another_answer_asks_the_card_again() {
    let (state, inbox) = seeded();
    let (next, card) = asked(&state, &inbox);
    let (id, doc) = answer(&card, "what is this?");
    let later = at("2026-12-01T09:05:00.000Z");
    let patch = taken_patch(take_answer(&next, (&id, &doc), &card_id(), &card, &later));
    let after = patch.state.clone().unwrap();
    assert_eq!(after.questions[&card_id()].asked_at(), &later);
    assert!(after.seeded.is_some());
    assert_eq!(note_of(&patch).as_deref(), Some(REMOVE_IT_OR_KEEP_IT));
}
