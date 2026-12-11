//! Review desk Task 18a: take over. TAKE OVER on a trusted bot's Review card stores the take
//! over at the head its change facts were read at and reads the PR; that read starts a Worker on
//! the bot's own branch, pinned to that head, told to make the checks pass. The item stays in
//! the Reviews batch and claims nothing; a teammate's PR, a bot's with a person's commit and a
//! fork's head are never taken over.

use super::*;

use crate::domain::item::Item;
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::pr_facts::{FailingCheck, PrRead, fetched_at};
use crate::domain::review_card::card_id;
use crate::domain::review_items::{RequestedReview, ReviewStart};
use crate::domain::routing::{Effort, ModelClass, Tier};
use crate::domain::rules::in_context_guarded;
use crate::domain::take_over::{HEAD_IN_A_FORK, HEAD_MOVED, TAKE_OVER_REFUSED, WORKER_TASK};

const REVIEW: &str = "acme-api-482";
/// The head of the shared case "ready to merge", which every read below is made of.
const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";
/// A push after the press.
const NEWER: &str = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706";
/// The bot's branch.
const BRANCH: &str = "dependabot/cargo/serde-1.0.215";
const DESCRIPTION: &str = "Bumps serde from 1.0.210 to 1.0.215.";

/// An open Reviews batch `b1` holding Dependabot's PR #482 at [`HEAD`], every commit the bot's,
/// opened by Start there with a quick read of it.
fn bot_desk() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state.items.clear();
    state.questions.clear();
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    let mut item: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.batch = Some(first_batch());
    let review = item.requested_review.as_mut().unwrap();
    review.head = HEAD.to_owned();
    review.changes.as_mut().unwrap().head = HEAD.to_owned();
    review.read.as_mut().unwrap().head = HEAD.to_owned();
    review.started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: Timestamp::new("2026-11-01T11:00:00.000Z").unwrap(),
        automatic: false,
        answered: false,
    });
    state.items.insert(item_id(REVIEW), item);
    (state, inbox)
}

fn review_mut(state: &mut HudState) -> &mut RequestedReview {
    state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(REVIEW)]
}

/// A read of #482 at `head` on the bot's branch, with two failing checks and the description.
fn read_at(head: &str) -> PrRead {
    let read = read_of_edited_case("ready to merge", |pr| {
        pr["headRefOid"] = json!(head);
        pr["headRefName"] = json!(BRANCH);
        pr["body"] = json!(DESCRIPTION);
    });
    let mut read = fetched_at(read, now());
    if let PrRead::Open(facts) = &mut read {
        // Red checks keep the bump out of the fast lane, so it asks its Review card.
        facts.checks.pass = 0;
        facts.checks.fail = 2;
        facts.failing_checks = vec![
            FailingCheck {
                name: "test (ubuntu)".to_owned(),
                conclusion: "FAILURE".to_owned(),
                job: Some(77),
                link: Some("https://github.com/acme/api/actions/runs/1/job/77".to_owned()),
                log: None,
            },
            FailingCheck {
                name: "lint".to_owned(),
                conclusion: "FAILURE".to_owned(),
                job: Some(78),
                link: None,
                log: Some(Ok("error: unused import `serde::de`".to_owned())),
            },
        ];
    }
    read
}

fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

/// [`bot_desk`] with its Review card asked by a read at [`HEAD`].
fn carded_from(
    (state, inbox): (HudState, BTreeMap<InboxId, InboxDoc>),
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let patch = read_pr(&state, &inbox, read_at(HEAD));
    assert_eq!(patch.asked, [card_id(&item_id(REVIEW), HEAD)], "{patch:?}");
    (patch.state.unwrap(), inbox)
}

/// The TAKE OVER answer to the open card, taken: its patch, and the inbox with it.
fn take_over(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let qid = card_id(&item_id(REVIEW), HEAD);
    let asked = &state.questions[&qid];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "reviewAnswer", "question": qid.as_str(), "questionAskedAt": asked.asked_at(),
        "answer": "takeOver", "body": null, "threads": [], "at": NOW, "doneAt": null,
        "note": null
    }))
    .unwrap();
    let doc_id = id("1793534400300-reviewAnswer-t");
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

/// The note the TAKE OVER answer was refused with on `(state, inbox)`.
fn refused(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<String> {
    let (patch, _) = take_over(state, inbox);
    assert!(
        patch.state.is_none()
            || item_of(patch.state.as_ref().unwrap())
                .requested_review
                .as_ref()
                .unwrap()
                .taken_over
                .is_none(),
        "a refused answer stores no take over"
    );
    patch.inbox.values().find_map(|doc| {
        serde_json::to_value(doc).unwrap()["note"]
            .as_str()
            .map(str::to_owned)
    })
}

/// The bot's PR taken over and its read at `head` applied: the read's patch.
fn started_at(head: &str) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = carded_from(bot_desk());
    let (patch, inbox) = take_over(&state, &inbox);
    let after = patch.state.unwrap();
    (read_pr(&after, &inbox, read_at(head)), inbox)
}

/// The Worker starts `work` hands out: each one's kind.
fn branch_starts(work: &[Work]) -> Vec<StartKind> {
    work.iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == REVIEW => Some(kind.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn take_over_keeps_the_item_in_the_batch_and_starts_on_the_bots_branch() {
    let (state, inbox) = carded_from(bot_desk());
    let (pressed, inbox) = take_over(&state, &inbox);

    assert!(
        pressed
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { item, .. } if item.as_str() == REVIEW)),
        "the press reads the PR first: {:?}",
        pressed.work
    );
    let after = pressed.state.unwrap();
    let item = item_of(&after);
    assert_eq!(
        item.batch,
        Some(first_batch()),
        "it stays in the Reviews batch"
    );
    assert!(
        item.history.values().any(|line| line
            == "Took over PR #482, Bump serde from 1.0.210 to 1.0.215: it now runs Workspace on the bot's branch."),
        "{:?}",
        item.history
    );
    let patch = read_pr(&after, &inbox, read_at(HEAD));
    let starts = branch_starts(&patch.work);
    assert!(
        matches!(starts.as_slice(), [StartKind::Branch { branch, doc: None, fork: None, .. }] if branch == BRANCH),
        "{:?}",
        patch.work
    );
    assert_eq!(
        item_of(patch.state.as_ref().unwrap()).batch,
        Some(first_batch())
    );
}

#[test]
fn take_over_on_a_teammates_pr_is_refused() {
    let (mut state, inbox) = carded_from(bot_desk());
    let review = review_mut(&mut state);
    review.author = "teammate-a".to_owned();
    review.author_is_bot = false;

    assert_eq!(refused(&state, &inbox).as_deref(), Some(TAKE_OVER_REFUSED));
}

#[test]
fn take_over_on_a_dependabot_pr_with_a_persons_commit_is_refused() {
    let (mut state, inbox) = carded_from(bot_desk());
    review_mut(&mut state)
        .changes
        .as_mut()
        .unwrap()
        .bot_commits_only = false;

    assert_eq!(refused(&state, &inbox).as_deref(), Some(TAKE_OVER_REFUSED));
}

#[test]
fn a_head_in_a_fork_is_not_taken_over() {
    let (mut state, inbox) = carded_from(bot_desk());
    review_mut(&mut state).head_in_fork = Some(true);

    assert_eq!(refused(&state, &inbox).as_deref(), Some(HEAD_IN_A_FORK));
}

#[test]
fn a_take_over_starts_at_the_head_its_facts_were_read_at() {
    let (patch, _) = started_at(HEAD);
    assert!(
        matches!(branch_starts(&patch.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == HEAD),
        "{:?}",
        patch.work
    );

    let (moved, _) = started_at(NEWER);
    assert!(branch_starts(&moved.work).is_empty(), "{:?}", moved.work);
    let after = moved.state.unwrap();
    let item = item_of(&after);
    assert!(item.history.values().any(|line| line == HEAD_MOVED));
    assert!(
        item.requested_review.as_ref().unwrap().taken_over.is_none(),
        "the take over of commits the user did not see is dropped"
    );
}

#[test]
fn the_worker_is_told_to_make_the_checks_pass() {
    let (patch, _) = started_at(HEAD);
    let starts = branch_starts(&patch.work);
    let [StartKind::Branch { text, .. }] = starts.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert!(text.starts_with(WORKER_TASK), "{text}");
    let data = text.find("<data id=").unwrap();
    for fenced in [
        "test (ubuntu): FAILURE, https://github.com/acme/api/actions/runs/1/job/77",
        "lint: FAILURE. The last 120 lines of its log:\nerror: unused import `serde::de`",
        DESCRIPTION,
    ] {
        let at = text
            .find(fenced)
            .unwrap_or_else(|| panic!("{fenced} in {text}"));
        assert!(at > data, "{fenced} is fenced as data: {text}");
    }
}

#[test]
fn the_worker_text_names_no_bot() {
    let (patch, _) = started_at(HEAD);
    let starts = branch_starts(&patch.work);
    let [StartKind::Branch { text, .. }] = starts.as_slice() else {
        panic!("{:?}", patch.work);
    };
    let task = &text[..text.find("<data id=").unwrap()];
    assert!(!task.to_lowercase().contains("dependabot"), "{task}");
    assert!(!task.to_lowercase().contains("bot"), "{task}");
}

#[test]
fn the_worker_runs_on_the_implement_steps_model() {
    let (state, mut inbox) = carded_from(bot_desk());
    let flows: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/api",
        "layer": {"flows": {"review-request": {"steps": {
            "implement": {"model": {"kind": "cell", "step": "c3/medium"}}
        }}}},
        "restores": null, "imported": false, "at": "2026-11-01T09:00:00.000Z",
        "doneAt": "2026-11-01T09:00:00.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793500000000-flows-acme--api"), flows);
    let (pressed, inbox) = take_over(&state, &inbox);
    let patch = read_pr(&pressed.state.unwrap(), &inbox, read_at(HEAD));

    let after = patch.state.unwrap();
    let item = item_of(&after);
    let cell = Tier::new(ModelClass::C3, Effort::Medium);
    assert_eq!(item.tier, Some(cell));
    let kind = branch_starts(&patch.work).pop().unwrap();
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, &item.repo);
    assert_eq!(
        crate::domain::dispatch::start_cell(item, &kind, &bounds),
        Some(cell)
    );
    assert_eq!(
        crate::domain::worker::tier_of(item, &bounds),
        Some(cell),
        "the start's fill runs on it"
    );
}

#[test]
fn a_taken_over_item_claims_nothing() {
    let (state, inbox) = carded_from(bot_desk());
    let (pressed, inbox) = take_over(&state, &inbox);
    let patch = read_pr(pressed.state.as_ref().unwrap(), &inbox, read_at(HEAD));

    for work in pressed.work.iter().chain(&patch.work) {
        assert!(
            !matches!(work, Work::Claim { .. } | Work::MoveReview { .. }),
            "{work:?}"
        );
    }
    let after = patch.state.unwrap();
    assert_eq!(
        item_of(&after).pr.as_ref().map(|pr| pr.number),
        Some(482),
        "it stays on the bot's PR"
    );
}

#[test]
fn under_the_write_guard_the_take_over_holds_and_its_worker_would_start() {
    let (state, inbox) = carded_from(bot_desk());
    let (pressed, inbox) = take_over(&state, &inbox);
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read_at(HEAD)),
    };
    let patch = in_context_guarded(&now(), &[], true, |ctx| {
        apply(
            pressed.state.as_ref().unwrap(),
            &inbox,
            &result(START, outcome),
            ctx,
        )
    })
    .unwrap();

    assert!(
        branch_starts(&patch.work).is_empty(),
        "no `--bg`: {:?}",
        patch.work
    );
    let after = patch.state.unwrap();
    let item = item_of(&after);
    assert!(item.requested_review.as_ref().unwrap().taken_over.is_some());
    assert!(
        item.history
            .values()
            .any(|line| line.starts_with("would start")),
        "{:?}",
        item.history
    );
}
