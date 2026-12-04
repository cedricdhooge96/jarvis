//! Issue #14: a close names what stops, may drop the open Questions of the Items that did not
//! start, frees every Item with a live Worker; a closed batch's Remove deletes it, its Items,
//! their Questions, its cards, its docs and its report from the store, and never GitHub.

use super::*;

use crate::domain::batch_remove::{KEEPS_A_WORKTREE_END, NOT_CLOSED, ONLY_REMOVE};
use crate::domain::log_purge::SessionLogs;

/// The id the tests give each `batchSettings` doc.
const SETTINGS: &str = "1793534400500-batch-settings-a";

/// A second `batchSettings` doc, taken after the first.
const REMOVE: &str = "1793534400600-batch-settings-b";

/// A `batchSettings` doc for `b1` with `fields` set over a plain one.
fn settings(fields: &Value) -> InboxDoc {
    let mut doc = json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": false, "at": NOW, "doneAt": null, "note": null
    });
    for (key, value) in fields.as_object().unwrap() {
        doc[key] = value.clone();
    }
    serde_json::from_value(doc).unwrap()
}

fn note_of(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::BatchSettings { note, .. } => note.as_deref(),
        _ => Some("not a batchSettings doc"),
    }
}

/// A rating Question `<item>-1` about Item `item`.
fn rating_question(item: &str) -> Question {
    serde_json::from_value(json!({
        "kind": "choice", "item": item, "question": "Which way?", "evidence": "",
        "options": ["This", "That"], "draft": null, "askedAt": NOW
    }))
    .unwrap()
}

/// [`running`] (#15's Worker runs, #16's start is in flight) with #17 never started, rated
/// and asking a Question, and #18 done.
fn with_a_question_and_a_done_item() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    use crate::domain::carry::examples::item;
    let (mut state, inbox) = running();
    put(
        &mut state,
        item_id("acme-demo-17"),
        item("acme/demo", 17, "todo"),
    );
    state.questions.insert(
        QuestionId::new("acme-demo-17-1").unwrap(),
        rating_question("acme-demo-17"),
    );
    put(
        &mut state,
        item_id("acme-demo-18"),
        item("acme/demo", 18, "done"),
    );
    (state, inbox)
}

/// `state` and `inbox` with `doc` (id `doc_id`) taken: the patch's state (or `state`) and the
/// inbox with the patch's docs in and its dropped docs out.
fn taken_into(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &str,
    doc: &InboxDoc,
) -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let mut inbox = inbox.clone();
    inbox.insert(id(doc_id), doc.clone());
    let patch = taken_patch(state, &inbox, &id(doc_id), doc);
    inbox.extend(patch.inbox.clone());
    inbox.retain(|id, _| !patch.dropped.contains(id));
    let next = patch.state.clone().unwrap_or_else(|| state.clone());
    (next, inbox, patch)
}

/// Issue #14 Expected 6: an Item with a live Worker leaves a closed batch though it ended, so
/// none stays in a closed batch.
#[test]
fn a_close_frees_an_ended_item_with_a_live_worker() {
    let (mut state, inbox) = running();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().class = Class::Done;
    let (next, _, _) = taken_into(&state, &inbox, SETTINGS, &settings(&json!({"close": true})));
    let freed = &next.items[&item_id("acme-demo-15")];
    assert_eq!(freed.batch, None, "its live Worker goes on as loose work");
    assert!(!freed.held_for_yes);
    assert_eq!(
        freed.worker,
        state.items[&item_id("acme-demo-15")].worker,
        "the Worker runs on"
    );
}

/// Expected 6 for a done batch's close: an Item with a live Worker leaves it too.
#[test]
fn a_done_batchs_close_frees_an_item_with_a_live_worker() {
    let (mut state, inbox) = running();
    state.workspace.last_mut().unwrap().state = BatchState::Done;
    for item in ["acme-demo-15", "acme-demo-16"] {
        state.items.get_mut(&item_id(item)).unwrap().class = Class::Done;
    }
    state
        .items
        .get_mut(&item_id("acme-demo-16"))
        .unwrap()
        .worker = None;
    let (next, _, _) = taken_into(&state, &inbox, SETTINGS, &settings(&json!({"close": true})));
    assert_eq!(next.items[&item_id("acme-demo-15")].batch, None);
    assert_eq!(
        next.items[&item_id("acme-demo-16")].batch,
        Some(first_batch()),
        "an ended Item with no live Worker stays, for the report"
    );
}

/// Expected 2: a close with `dropQuestions` keeps each Item that did not start in the closed
/// batch (nothing rates, asks or starts it) and drops its open Questions; a started Item goes
/// on as loose work with its own.
#[test]
fn a_close_that_drops_the_questions_keeps_the_unstarted_items_in_the_closed_batch() {
    let (state, inbox) = with_a_question_and_a_done_item();
    let doc = settings(&json!({"close": true, "dropQuestions": true}));
    let (next, _, patch) = taken_into(&state, &inbox, SETTINGS, &doc);
    assert_eq!(note_of(&patch.inbox[&id(SETTINGS)]), None);
    assert_eq!(
        next.workspace.batches[&first_batch()].state,
        BatchState::Closed
    );
    for item in ["acme-demo-16", "acme-demo-17", "acme-demo-18"] {
        assert_eq!(
            next.items[&item_id(item)].batch,
            Some(first_batch()),
            "{item} stays in the closed batch"
        );
        assert!(!next.items[&item_id(item)].held_for_yes, "{item}");
    }
    assert_eq!(next.items[&item_id("acme-demo-15")].batch, None);
    assert!(
        !next
            .questions
            .contains_key(&QuestionId::new("acme-demo-17-1").unwrap()),
        "the Question of an Item that did not start goes"
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

/// Without `dropQuestions` the close is Ruling R16's: the Items that did not start go loose,
/// held for a Yes, with their Questions.
#[test]
fn a_close_keeps_the_questions_by_default() {
    let (state, inbox) = with_a_question_and_a_done_item();
    let (next, _, _) = taken_into(&state, &inbox, SETTINGS, &settings(&json!({"close": true})));
    let freed = &next.items[&item_id("acme-demo-17")];
    assert_eq!(freed.batch, None);
    assert!(freed.held_for_yes);
    assert!(
        next.questions
            .contains_key(&QuestionId::new("acme-demo-17-1").unwrap())
    );
}

/// `state` with batch `b1` closed by a `dropQuestions` close: #16, #17 and #18 stay in it, and
/// #15's Worker went on as loose work. The worktrees of #15 and #16 are cleaned up.
fn closed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = with_a_question_and_a_done_item();
    let doc = settings(&json!({"close": true, "dropQuestions": true}));
    let (mut next, inbox, _) = taken_into(&state, &inbox, SETTINGS, &doc);
    // The record made with each start (bounded resources, Task 2) names a worktree that stands
    // until its clean up: these Items' were cleaned up, so they keep none.
    for record in &mut next.session_logs {
        record.cleaned_at = Some(1);
    }
    (next, inbox)
}

fn remove_doc() -> InboxDoc {
    settings(&json!({"remove": true}))
}

/// Expected 3 and 5: a closed batch's Remove deletes the batch, each Item that stays in it,
/// every Question of those Items and the batch's own cards, and its docs; `batchIds` stays.
#[test]
fn a_remove_deletes_the_closed_batch_its_items_cards_and_docs() {
    let (mut state, inbox) = closed();
    // A card of the batch whose answer was taken, and a Question of an Item that stays.
    state.questions.insert(
        QuestionId::new("b1-rate-1").unwrap(),
        serde_json::from_value(json!({
            "kind": "confirm", "item": null, "repo": "", "question": "Rate these 3 Items?",
            "evidence": "", "options": ["Rate 3", "Rate all", "Not now"], "draft": null,
            "askedAt": NOW
        }))
        .unwrap(),
    );
    state.questions.insert(
        QuestionId::new("acme-demo-18-1").unwrap(),
        rating_question("acme-demo-18"),
    );
    let ids_before = state.workspace.batch_ids;
    let (next, after, patch) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert!(!next.workspace.batches.contains_key(&first_batch()));
    assert_eq!(next.workspace.batch_ids, ids_before, "no id is used again");
    for item in ["acme-demo-16", "acme-demo-17", "acme-demo-18"] {
        assert!(!next.items.contains_key(&item_id(item)), "{item} goes");
    }
    assert!(
        next.items.contains_key(&item_id("acme-demo-15")),
        "a loose Item stays"
    );
    for question in ["b1-rate-1", "acme-demo-18-1"] {
        assert!(
            !next
                .questions
                .contains_key(&QuestionId::new(question).unwrap()),
            "{question} goes"
        );
    }
    for gone in [START, SETTINGS, REMOVE] {
        assert!(patch.dropped.contains(&id(gone)), "{gone} is dropped");
        assert!(!after.contains_key(&id(gone)), "{gone}");
    }
    assert!(
        after.keys().all(|doc| !doc.as_str().is_empty()),
        "the other docs stay"
    );
}

/// Expected 4: a Remove sends nothing (no GitHub write, no clean up).
#[test]
fn a_remove_sends_no_work() {
    let (state, inbox) = closed();
    let (_, _, patch) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert_eq!(patch.work, Vec::<Work>::new());
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
}

/// Every string the JSON `value` holds, keys included.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(values) => values.iter().for_each(|value| strings(value, out)),
        Value::Object(map) => {
            for (key, value) in map {
                out.push(key.clone());
                strings(value, out);
            }
        }
        _ => {}
    }
}

/// Whether `text` names batch `b1`: the id, or one of its cards' ids.
fn names_b1(text: &str) -> bool {
    text == "b1" || text.starts_with("b1-")
}

/// Expected 7: after a Remove no field of the store names the removed batch: not the state
/// (its batches, Items, Questions, the question ids, the seed's mark) and not the inbox.
#[test]
fn after_a_remove_the_store_names_the_batch_nowhere() {
    let (mut state, inbox) = closed();
    state.seeded = Some(crate::domain::seeded::SeededMark::of(&state, inbox.keys()));
    let (next, after, _) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    let mut found = Vec::new();
    strings(&serde_json::to_value(&next).unwrap(), &mut found);
    strings(&serde_json::to_value(&after).unwrap(), &mut found);
    let named: Vec<&String> = found.iter().filter(|text| names_b1(text)).collect();
    assert_eq!(named, Vec::<&String>::new());
}

/// Each removal on its own: the batch, its Items, their Questions and its cards, its docs.
#[test]
fn a_remove_leaves_no_item_question_or_doc_of_the_batch() {
    let (state, inbox) = closed();
    let (next, after, _) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert!(
        next.items
            .values()
            .all(|item| item.batch.as_ref() != Some(&first_batch()))
    );
    assert!(next.questions.iter().all(|(id, question)| {
        !names_b1(id.as_str())
            && question
                .item()
                .is_none_or(|item| next.items.contains_key(item))
    }));
    assert!(after.values().all(|doc| {
        match doc {
            InboxDoc::NewBatch { batch, .. } => batch.as_ref() != Some(&first_batch()),
            InboxDoc::BatchSettings { batch, .. } => *batch != first_batch(),
            other => other
                .question()
                .is_none_or(|question| !names_b1(question.as_str())),
        }
    }));
    assert!(
        !crate::domain::batch_report::reports(&next, &after).contains_key(&first_batch()),
        "its report goes"
    );
}

/// Expected 6: a kept worktree refuses the Remove and names the Item; nothing changes.
#[test]
fn a_remove_refuses_while_an_item_keeps_a_worktree() {
    let (mut state, inbox) = closed();
    state.session_logs.push(SessionLogs {
        item: item_id("acme-demo-18"),
        repo: RepoName::new("acme/demo").unwrap(),
        name: "gh-18".to_owned(),
        sessions: vec!["s1".to_owned()],
        ids: Vec::new(),
        cleaned_at: None,
        host: None,
        made_at: None,
        kept_at: None,
        branch: None,
        stages: Vec::new(),
    });
    let (next, after, patch) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert_eq!(
        note_of(&patch.inbox[&id(REMOVE)]),
        Some(format!("#18{KEEPS_A_WORKTREE_END}").as_str())
    );
    assert_eq!(next, state, "nothing changes");
    assert!(patch.dropped.is_empty());
    assert!(after.contains_key(&id(START)));
}

/// A worktree whose clean up landed (its record's clock runs) refuses nothing: the record keeps
/// its own clock and outlives the Item (`log_purge`).
#[test]
fn a_cleaned_up_worktree_lets_the_remove_go_and_keeps_its_record() {
    let (mut state, inbox) = closed();
    let record = SessionLogs {
        item: item_id("acme-demo-18"),
        repo: RepoName::new("acme/demo").unwrap(),
        name: "gh-18".to_owned(),
        sessions: vec!["s1".to_owned()],
        ids: Vec::new(),
        cleaned_at: Some(1),
        host: None,
        made_at: None,
        kept_at: None,
        branch: None,
        stages: Vec::new(),
    };
    state.session_logs.push(record.clone());
    let (next, _, patch) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert_eq!(note_of(&patch.inbox[&id(REMOVE)]), None);
    assert!(
        next.session_logs.contains(&record),
        "its record keeps its clock"
    );
}

/// Ruling R7 (bounded resources): a record with no landed session of an Item that ended (a
/// failed or taken-back start's, which the rules leave to the sweep) does not refuse the Remove;
/// the record stays, and the sweep's `leftovers` still lists it. One of an Item that did not end
/// still refuses it.
#[test]
fn a_record_without_a_landed_session_does_not_block_the_remove() {
    let (mut state, inbox) = closed();
    assert_eq!(state.items[&item_id("acme-demo-18")].class, Class::Done);
    let record = |n: u32| SessionLogs {
        item: item_id(&format!("acme-demo-{n}")),
        repo: RepoName::new("acme/demo").unwrap(),
        name: format!("gh-{n}"),
        sessions: Vec::new(),
        ids: Vec::new(),
        cleaned_at: None,
        host: None,
        made_at: Some(1),
        kept_at: None,
        branch: None,
        stages: Vec::new(),
    };
    state.session_logs.push(record(18));

    let (next, _, patch) = taken_into(&state, &inbox, REMOVE, &remove_doc());

    assert_eq!(note_of(&patch.inbox[&id(REMOVE)]), None);
    assert!(next.session_logs.contains(&record(18)), "the record stays");
    assert!(
        crate::domain::clean_up::leftovers(&next)
            .contains(&(item_id("acme-demo-18"), WorkerName::new("gh-18").unwrap())),
        "the sweep still sees it"
    );

    let not_ended = state.items[&item_id("acme-demo-17")].clone();
    assert!(
        !crate::domain::clean_up::ended(&not_ended),
        "{:?}",
        not_ended.class
    );
    state.session_logs.push(record(17));
    let (_, _, refused) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert_eq!(
        note_of(&refused.inbox[&id(REMOVE)]),
        Some(format!("#17{KEEPS_A_WORKTREE_END}").as_str())
    );
}

/// Only a closed batch is removed; a closed batch takes only a Remove.
#[test]
fn a_remove_of_a_batch_that_is_not_closed_is_refused() {
    let (state, inbox) = running();
    let (next, _, patch) = taken_into(&state, &inbox, REMOVE, &remove_doc());
    assert_eq!(note_of(&patch.inbox[&id(REMOVE)]), Some(NOT_CLOSED));
    assert_eq!(next, state);

    let (closed, inbox) = closed();
    let (_, _, patch) = taken_into(
        &closed,
        &inbox,
        REMOVE,
        &settings(&json!({"newItems": "start"})),
    );
    assert_eq!(note_of(&patch.inbox[&id(REMOVE)]), Some(ONLY_REMOVE));
}
