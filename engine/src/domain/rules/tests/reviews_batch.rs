//! Review desk Task 3b: the Reviews batch's close. Each review item that was not taken over
//! ends skipped "batch closed": no write, no loose item, its Questions gone. While a taken-over
//! item has not ended, the close is refused (the maintainer's decided point 2(a)).

use super::*;

use crate::domain::review_items::TakeOver;
use crate::domain::rules::views::{BATCH_CLOSED, TAKEN_OVER_RUNS};

const SETTINGS: &str = "1793534400500-batch-settings-a";
const REVIEW: &str = "acme-api-482";

/// An open Reviews batch `b1` that holds the sample review item #482, not started, with a
/// Question about it. No other Item: the close's work is the review item's alone.
fn reviews_batch() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state.items.clear();
    state.questions.clear();
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    let mut item: crate::domain::Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.batch = Some(first_batch());
    state.items.insert(item_id(REVIEW), item);
    state.questions.insert(
        QuestionId::new("acme-api-482-1").unwrap(),
        serde_json::from_value(json!({
            "kind": "choice", "item": REVIEW, "question": "Which way?", "evidence": "",
            "options": ["This", "That"], "draft": null, "askedAt": NOW
        }))
        .unwrap(),
    );
    (state, inbox)
}

fn close() -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

fn note_of(patch: &Patch) -> Option<&str> {
    match &patch.inbox[&id(SETTINGS)] {
        InboxDoc::BatchSettings { note, .. } => note.as_deref(),
        _ => Some("not a batchSettings doc"),
    }
}

/// A review item never becomes loose work: the close ends it skipped "batch closed" in the
/// closed batch, with no work (no GitHub write) and its Questions gone.
#[test]
fn closing_the_reviews_batch_skips_its_review_items() {
    let (state, inbox) = reviews_batch();
    let patch = taken_patch(&state, &inbox, &id(SETTINGS), &close());
    assert_eq!(note_of(&patch), None);
    let next = patch.state.clone().unwrap();
    assert_eq!(
        next.workspace.batches[&first_batch()].state,
        BatchState::Closed
    );
    let item = &next.items[&item_id(REVIEW)];
    assert_eq!(item.class, Class::Skipped);
    assert_eq!(item.next.as_deref(), Some(BATCH_CLOSED));
    assert_eq!(item.batch, Some(first_batch()), "no loose item");
    assert!(!item.held_for_yes);
    assert!(
        next.questions
            .values()
            .all(|question| question.item() != Some(&item_id(REVIEW))),
        "its Questions go"
    );
    assert_eq!(patch.work, Vec::<Work>::new(), "no write");
}

/// Point 2(a): while a taken-over PR has not ended, Close is refused with its reason and
/// changes nothing; once it ended, Close goes on.
#[test]
fn closing_the_reviews_batch_is_refused_while_a_taken_over_item_runs() {
    let (mut state, inbox) = reviews_batch();
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    item.requested_review.as_mut().unwrap().taken_over = Some(TakeOver {
        at: Timestamp::new(NOW).unwrap(),
        head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
        pushed: false,
        before_push: None,
        issue_step: crate::domain::review_items::IssueStep::NotRun,
        issue: None,
        worker_waits: false,
    });
    let patch = taken_patch(&state, &inbox, &id(SETTINGS), &close());
    assert_eq!(note_of(&patch), Some(TAKEN_OVER_RUNS));
    assert_eq!(patch.state, None, "nothing changes");
    assert_eq!(patch.work, Vec::<Work>::new());

    state.items.get_mut(&item_id(REVIEW)).unwrap().class = Class::Done;
    let patch = taken_patch(&state, &inbox, &id(SETTINGS), &close());
    assert_eq!(note_of(&patch), None);
    assert_eq!(
        patch.state.unwrap().workspace.batches[&first_batch()].state,
        BatchState::Closed
    );
}

/// Review desk Task 9: a started review item's PR head ref pins the PR's objects in the clone,
/// so the close that ends it deletes the ref; an item Start never opened fetched none.
#[test]
fn closing_the_reviews_batch_drops_a_started_items_pr_ref() {
    let (mut state, inbox) = reviews_batch();
    let review = state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap();
    review.started = Some(crate::domain::review_items::ReviewStart {
        head: review.head.clone(),
        request: 0,
        card: QuestionId::new("reviews-b1-1").unwrap(),
        at: Timestamp::new(NOW).unwrap(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    let patch = taken_patch(&state, &inbox, &id(SETTINGS), &close());
    assert_eq!(
        patch.work,
        [Work::DropPrRef {
            item: item_id(REVIEW),
            repo: RepoName::new("acme/api").unwrap(),
            n: 482,
        }]
    );
}
