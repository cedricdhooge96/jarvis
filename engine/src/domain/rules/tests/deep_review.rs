//! Review desk Task 17a: the deep review on demand. Only its command starts it; its findings
//! become a draft on the Review card, never a fix round, a Worker or a push; its worktree is in
//! the record before it is made and goes with the item.

use super::*;

use crate::domain::ai_reviewer::AiReviewer;
use crate::domain::clean_up::Base;
use crate::domain::deep_review::{
    DeepChecks, DeepRun, ENDED_FIRST, FORK_LINE, NOT_RUN_ENDED, RESTARTED, UNREAD_FORK_LINE,
    WOULD_RUN,
};
use crate::domain::item::Item;
use crate::domain::pr_facts::PrRead;
use crate::domain::review::{CommandPreset, Finding, ReviewerSpec, Severity};
use crate::domain::review_items::{DeepState, RequestedReview, ReviewStart};
use crate::domain::review_write::ReviewEvent;
use crate::domain::setup_card::examples::review_by;

const REVIEW: &str = "acme-api-482";
/// The fixture's head, where Start opened #482.
const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
/// A head pushed after the deep review.
const NEWER: &str = "9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d";
const SETTINGS: &str = "1793534400500-batch-settings-a";

fn claude() -> ReviewerSpec {
    ReviewerSpec::Claude {
        class: None,
        effort: None,
    }
}

fn codex() -> ReviewerSpec {
    ReviewerSpec::Command {
        preset: CommandPreset::Codex,
        argv: vec!["codex".to_owned(), "exec".to_owned()],
    }
}

fn copilot() -> ReviewerSpec {
    ReviewerSpec::PrBot {
        bot: AiReviewer::Copilot,
    }
}

/// An open Reviews batch `b1` holding #482, opened by Start at [`HEAD`], whose repository's
/// Feature flow's step 9 runs `reviewers`.
fn opened(reviewers: &[ReviewerSpec]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = running();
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
    item.requested_review.as_mut().unwrap().started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: Timestamp::new("2026-11-01T11:00:00.000Z").unwrap(),
        automatic: false,
        answered: false,
    });
    state.items.insert(item_id(REVIEW), item);
    review_by(&mut inbox, reviewers);
    (state, inbox)
}

fn review_of(state: &HudState) -> &RequestedReview {
    state.items[&item_id(REVIEW)]
        .requested_review
        .as_ref()
        .unwrap()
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

/// The deep reviews `work` sends: each one's head, worker, reviewers and whether it runs code.
fn deep_reviews(work: &[Work]) -> Vec<(String, String, Vec<ReviewerSpec>, bool)> {
    work.iter()
        .filter_map(|work| match work {
            Work::DeepReview {
                item,
                head,
                worker,
                reviewers,
                runs_code,
            } if item.as_str() == REVIEW => Some((
                head.clone(),
                worker.to_string(),
                reviewers.clone(),
                *runs_code,
            )),
            _ => None,
        })
        .collect()
}

/// What the user's Deep review press on #482 commits.
fn ask(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, doc) = command("deepReview", Some(REVIEW));
    taken_patch(state, inbox, &doc_id, &doc)
}

/// The state after the press, with its deep review running at [`HEAD`].
fn asked(reviewers: &[ReviewerSpec]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = opened(reviewers);
    let next = ask(&state, &inbox).state.unwrap();
    assert_eq!(
        review_of(&next).deep.as_ref().unwrap().state,
        DeepState::Running
    );
    (next, inbox)
}

/// What the deep review of `head` came to (`outcome`) commits.
fn landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    head: &str,
    outcome: Result<DeepRun, String>,
) -> Patch {
    let result = result(
        START,
        WorkOutcome::DeepReviewed {
            item: item_id(REVIEW),
            head: head.to_owned(),
            outcome,
        },
    );
    apply_at(state, inbox, &result).unwrap_or_default()
}

/// Three findings: one Important (which step 9 blocks on by default) and two Minor.
fn three_findings() -> Vec<Finding> {
    vec![
        Finding::new(
            Severity::Important,
            "src/lib.rs",
            12,
            "The error is dropped.",
        ),
        Finding::new(Severity::Minor, "src/lib.rs", 40, "A long line."),
        Finding::new(Severity::Minor, "Cargo.toml", 3, "An unsorted entry."),
    ]
}

fn run_of(findings: Vec<Finding>) -> DeepRun {
    DeepRun {
        findings,
        checks: DeepChecks::Passed,
    }
}

/// What a read of #482 that finds it in state `read` commits.
fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

fn deep_clean_ups(work: &[Work]) -> Vec<Base> {
    work.iter()
        .filter_map(|work| match work {
            Work::CleanUp { name, base, .. } if name.as_str() == "gh-482-deep" => {
                Some(base.clone())
            }
            _ => None,
        })
        .collect()
}

/// No read, Start or card sends a deep review: only the user's press does, at the head Start
/// opened, in the worktree `gh-482-deep`.
#[test]
fn deep_review_starts_only_on_its_command() {
    let (state, inbox) = opened(&[claude()]);
    let read = read_pr(
        &state,
        &inbox,
        crate::domain::pr_facts::examples::read_of_edited_case("ready to merge", |pr| {
            pr["headRefOid"] = json!(HEAD);
        }),
    );
    assert_eq!(deep_reviews(&read.work), []);

    let patch = ask(&state, &inbox);

    assert_eq!(
        deep_reviews(&patch.work),
        [(
            HEAD.to_owned(),
            "gh-482-deep".to_owned(),
            vec![claude()],
            true
        )]
    );
    let deep = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap();
    assert_eq!(deep.head, HEAD);
    assert_eq!(deep.state, DeepState::Running);
    assert_eq!(deep.worktree, "gh-482-deep");
    assert_eq!(deep.draft, None);
}

/// A second press while one runs is noted, and sends nothing.
#[test]
fn a_second_press_while_one_runs_is_noted() {
    let (state, inbox) = asked(&[claude()]);

    let patch = ask(&state, &inbox);

    let (doc_id, _) = command("deepReview", Some(REVIEW));
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::deep_review::RUNS_ALREADY)
    );
    assert_eq!(deep_reviews(&patch.work), []);
}

/// The findings become the draft: a summary and one line comment per finding at its path and
/// line, on the head's side. Nothing goes to a Worker.
#[test]
fn findings_go_into_the_draft_not_a_fix_round() {
    let (state, inbox) = asked(&[claude()]);

    let patch = landed(&state, &inbox, HEAD, Ok(run_of(three_findings())));

    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::Resume { .. } | Work::Dispatch { .. } | Work::Relay { .. }
        )),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let deep = review_of(&next).deep.clone().unwrap();
    assert_eq!(deep.state, DeepState::Ready);
    let draft = deep.draft.unwrap();
    let at: Vec<(&str, u32)> = draft
        .threads
        .iter()
        .map(|thread| (thread.path.as_str(), thread.line))
        .collect();
    assert_eq!(
        at,
        [("src/lib.rs", 12), ("src/lib.rs", 40), ("Cargo.toml", 3)]
    );
    assert!(draft.threads[0].body.contains("The error is dropped."));
    assert_eq!(draft.proposed, ReviewEvent::RequestChanges);
    assert!(next.items[&item_id(REVIEW)].worker.is_none());
}

/// A deep review writes nothing others see: no push, no PR edit, no review send, whatever
/// it found.
#[test]
fn a_deep_review_never_pushes() {
    let (state, inbox) = asked(&[claude()]);

    let patch = landed(&state, &inbox, HEAD, Ok(run_of(three_findings())));

    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::Push { .. }
                | Work::PushShots { .. }
                | Work::EditPr { .. }
                | Work::SubmitReview { .. }
                | Work::Merge { .. }
        )),
        "{:?}",
        patch.work
    );
    assert!(
        review_of(patch.state.as_ref().unwrap())
            .pending_send
            .is_none()
    );
}

/// The feed line counts the findings and says where the draft waits.
#[test]
fn the_feed_line_counts_the_findings() {
    let (state, inbox) = asked(&[claude()]);

    let patch = landed(&state, &inbox, HEAD, Ok(run_of(three_findings())));

    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(
            &next,
            REVIEW,
            "Deep review of PR #482: 3 findings. The draft waits on the Review card."
        ),
        1
    );
}

/// A push after the deep review marks its draft stale; the draft stays for its commit, and a
/// new press reviews the new head.
#[test]
fn a_new_head_marks_the_draft_stale() {
    let (state, inbox) = asked(&[claude()]);
    let mut ready = landed(&state, &inbox, HEAD, Ok(run_of(three_findings())))
        .state
        .unwrap();
    assert!(!crate::domain::deep_review::stale(
        &ready.items[&item_id(REVIEW)]
    ));

    review_mut(&mut ready).head = NEWER.to_owned();

    assert!(crate::domain::deep_review::stale(
        &ready.items[&item_id(REVIEW)]
    ));
    assert!(review_of(&ready).deep.as_ref().unwrap().draft.is_some());
    let again = ask(&ready, &inbox);
    assert_eq!(
        deep_reviews(&again.work),
        [(
            NEWER.to_owned(),
            "gh-482-deep".to_owned(),
            vec![claude()],
            true
        )]
    );
}

/// A stale draft sends nothing by itself: after the search found the new head, a read of it
/// asks no send and keeps the draft for the user's press.
#[test]
fn a_stale_draft_proposes_no_send() {
    let (state, inbox) = asked(&[claude()]);
    let mut ready = landed(&state, &inbox, HEAD, Ok(run_of(three_findings())))
        .state
        .unwrap();
    review_mut(&mut ready).head = NEWER.to_owned();

    let read = read_pr(
        &ready,
        &inbox,
        crate::domain::pr_facts::examples::read_of_edited_case("ready to merge", |pr| {
            pr["headRefOid"] = json!(NEWER);
        }),
    );

    assert!(
        !read
            .work
            .iter()
            .any(|work| matches!(work, Work::SubmitReview { .. })),
        "{:?}",
        read.work
    );
    let next = read.state.unwrap_or(ready);
    let item = &next.items[&item_id(REVIEW)];
    assert!(crate::domain::deep_review::stale(item));
    assert!(review_of(&next).pending_send.is_none());
    assert!(review_of(&next).deep.as_ref().unwrap().draft.is_some());
}

/// The deep worktree is in the record in the press's commit, before the work goes out, and
/// the item's end cleans it up, judged against the commit it reviewed.
#[test]
fn the_deep_worktree_is_in_the_record_and_cleaned_up_at_the_end() {
    let (state, inbox) = opened(&[claude()]);
    let patch = ask(&state, &inbox);
    let asked = patch.state.unwrap();
    assert!(
        asked
            .session_logs
            .iter()
            .any(|record| record.item.as_str() == REVIEW && record.name == "gh-482-deep"),
        "{:?}",
        asked.session_logs
    );
    let ready = landed(&asked, &inbox, HEAD, Ok(run_of(Vec::new())))
        .state
        .unwrap();

    let closed = read_pr(&ready, &inbox, PrRead::Closed);

    assert_eq!(
        deep_clean_ups(&closed.work),
        [Base::PrHead(HEAD.to_owned())]
    );
}

/// The item ends while its deep review runs: its worktree may not exist yet, so its clean up
/// waits for the outcome, which sends it and drafts nothing.
#[test]
fn an_item_that_ends_while_its_deep_review_runs_is_cleaned_up_at_the_outcome() {
    let (state, inbox) = asked(&[claude()]);
    let closed = read_pr(&state, &inbox, PrRead::Closed);
    assert_eq!(deep_clean_ups(&closed.work), []);
    let ended = closed.state.unwrap();

    let patch = landed(&ended, &inbox, HEAD, Ok(run_of(three_findings())));

    assert_eq!(deep_clean_ups(&patch.work), [Base::PrHead(HEAD.to_owned())]);
    let deep = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap();
    assert_eq!(deep.draft, None);
    assert_ne!(deep.state, DeepState::Running);
}

/// The Reviews batch's close cleans up a deep worktree a finished deep review left.
#[test]
fn closing_the_reviews_batch_cleans_up_the_deep_worktree() {
    let (state, inbox) = asked(&[claude()]);
    let ready = landed(&state, &inbox, HEAD, Ok(run_of(Vec::new())))
        .state
        .unwrap();
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&ready, &inbox, &id(SETTINGS), &close);

    assert_eq!(deep_clean_ups(&patch.work), [Base::PrHead(HEAD.to_owned())]);
}

/// The pause and the usage hold hold a deep review, each with its words in the item's `next`,
/// and each hands it out once at its release.
#[test]
fn the_pause_and_the_usage_hold_hold_a_deep_review() {
    let (mut state, inbox) = opened(&[claude()]);
    state.workspace.paused = Some(serde_json::from_value(json!({"at": NOW})).unwrap());
    let patch = ask(&state, &inbox);
    assert_eq!(deep_reviews(&patch.work), []);
    let paused = patch.state.unwrap();
    assert_eq!(
        deep_reviews(&paused.workspace.paused.as_ref().unwrap().held).len(),
        1
    );
    assert_eq!(
        paused.items[&item_id(REVIEW)].next.as_deref(),
        Some("paused: runs the deep review after Resume")
    );
    let resumed = resume(&paused, &inbox);
    assert_eq!(deep_reviews(&resumed.work).len(), 1);
    let again = crate::domain::rules::held_out(
        resumed.state.as_ref().unwrap(),
        &inbox,
        &now(),
        Patch::default(),
    );
    assert_eq!(deep_reviews(&again.work), [], "once");

    let (state, inbox) = opened(&[claude()]);
    let state = with_reading(state, Some(97), None, NOW);
    let patch = ask(&state, &inbox);
    assert_eq!(deep_reviews(&patch.work), []);
    let held = patch.state.unwrap();
    assert_eq!(deep_reviews(&held.workspace.usage_held.held).len(), 1);
    assert_eq!(
        held.items[&item_id(REVIEW)].next.as_deref(),
        Some("usage above 95 %: runs the deep review when usage drops")
    );
    let freed = crate::domain::rules::held_out(&held, &inbox, &at(RESETS), Patch::default());
    assert_eq!(deep_reviews(&freed.work).len(), 1);
    let again = crate::domain::rules::held_out(
        freed.state.as_ref().unwrap_or(&held),
        &inbox,
        &at(RESETS),
        Patch::default(),
    );
    assert_eq!(deep_reviews(&again.work), [], "once");
}

/// What Resume commits on `state`.
fn resume(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, doc) = command("resume", None);
    taken_patch(state, inbox, &doc_id, &doc)
}

/// The state with #482's deep review held by the pause.
fn held_by_the_pause() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = opened(&[claude()]);
    state.workspace.paused = Some(serde_json::from_value(json!({"at": NOW})).unwrap());
    (ask(&state, &inbox).state.unwrap(), inbox)
}

/// A held deep review of an item that ended Done before Resume runs nothing, and fails with
/// its line so a later press is not refused for ever.
#[test]
fn a_held_deep_review_of_an_item_done_before_resume_runs_nothing() {
    let (mut state, inbox) = held_by_the_pause();
    state.items.get_mut(&item_id(REVIEW)).unwrap().class = Class::Done;

    let patch = resume(&state, &inbox);

    assert_eq!(deep_reviews(&patch.work), []);
    let next = patch.state.unwrap();
    assert_eq!(
        review_of(&next).deep.as_ref().unwrap().state,
        DeepState::Failed
    );
    assert_eq!(lines_of(&next, REVIEW, NOT_RUN_ENDED), 1);
}

/// A skip drops the held deep review, and the deep review fails with its line.
#[test]
fn a_skip_drops_a_held_deep_review_and_fails_it() {
    let (state, inbox) = held_by_the_pause();
    let (doc_id, doc) = command("skip", Some(REVIEW));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(deep_reviews(&patch.work), []);
    let next = patch.state.unwrap();
    assert_eq!(
        review_of(&next).deep.as_ref().unwrap().state,
        DeepState::Failed
    );
    assert_eq!(lines_of(&next, REVIEW, NOT_RUN_ENDED), 1);
    let resumed = resume(&next, &inbox);
    assert_eq!(deep_reviews(&resumed.work), []);
}

/// What the engine's start commits for the deep reviews a restart cut off.
fn restarted(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    in_context(&now(), &[], |ctx| {
        crate::domain::deep_review::lost(state, inbox, ctx)
    })
}

/// An engine restart while a deep review runs: its outcome will never come. It fails with
/// its line, a new press runs, and an ended item's worktree is cleaned up at once.
#[test]
fn a_restart_fails_a_running_deep_review() {
    let (state, inbox) = asked(&[claude()]);

    let patch = restarted(&state, &inbox);

    let next = patch.state.unwrap();
    assert_eq!(
        review_of(&next).deep.as_ref().unwrap().state,
        DeepState::Failed
    );
    assert_eq!(lines_of(&next, REVIEW, RESTARTED), 1);
    assert_eq!(deep_clean_ups(&patch.work), []);
    assert_eq!(deep_reviews(&ask(&next, &inbox).work).len(), 1);

    let (mut state, inbox) = asked(&[claude()]);
    state.items.get_mut(&item_id(REVIEW)).unwrap().class = Class::Skipped;
    let patch = restarted(&state, &inbox);
    assert_eq!(deep_clean_ups(&patch.work), [Base::PrHead(HEAD.to_owned())]);
}

/// A closed batch is never resumed: the engine's start still fails its deep review and
/// cleans up the worktree, so its Remove is no longer refused.
#[test]
fn a_restart_fails_a_deep_review_of_a_closed_batch() {
    let (state, inbox) = asked(&[claude()]);
    let closed = taken_patch(&state, &inbox, &id(SETTINGS), &close_doc())
        .state
        .unwrap();

    let patch = restarted(&closed, &inbox);

    assert_eq!(deep_clean_ups(&patch.work), [Base::PrHead(HEAD.to_owned())]);
    let next = patch.state.unwrap();
    assert_eq!(
        review_of(&next).deep.as_ref().unwrap().state,
        DeepState::Failed
    );
    let removed = taken_patch(&next, &inbox, &id(REMOVE_ID), &remove_doc());
    let InboxDoc::BatchSettings { note, .. } = &removed.inbox[&id(REMOVE_ID)] else {
        panic!("{:?}", removed.inbox)
    };
    assert_eq!(note.as_deref(), None);
}

/// A skip at the clean up step, then a restart: the resumed Board commit sends the deep
/// worktree's clean up again, so the engine's start does not send it a second time.
#[test]
fn a_restart_cleans_up_the_deep_worktree_once() {
    let (state, inbox) = asked(&[claude()]);
    let (doc_id, doc) = command("skip", Some(REVIEW));
    let mut skipped = taken_patch(&state, &inbox, &doc_id, &doc).state.unwrap();
    skipped.items.get_mut(&item_id(REVIEW)).unwrap().step =
        Some(crate::domain::flow_step::FlowStep::CleanUp);

    let lost = restarted(&skipped, &inbox);
    let after = lost.state.clone().unwrap_or(skipped);
    let board =
        apply_at(&after, &inbox, &result(START, resumed_board(Vec::new()))).unwrap_or_default();

    let sent: Vec<Base> = deep_clean_ups(&lost.work)
        .into_iter()
        .chain(deep_clean_ups(&board.work))
        .collect();
    assert_eq!(sent, [Base::PrHead(HEAD.to_owned())]);
}

/// A restart while the pause holds the deep review: it has not left, and goes at Resume.
#[test]
fn a_restart_keeps_a_held_deep_review() {
    let (state, inbox) = held_by_the_pause();

    let patch = restarted(&state, &inbox);

    let next = patch.state.unwrap_or(state);
    assert_eq!(
        review_of(&next).deep.as_ref().unwrap().state,
        DeepState::Running
    );
    assert_eq!(deep_reviews(&resume(&next, &inbox).work).len(), 1);
}

/// Stop the agent stops the agent, not the deep review: a held deep review stays held and
/// running, and goes at Resume.
#[test]
fn stopping_the_agent_keeps_a_held_deep_review() {
    let (mut state, _) = held_by_the_pause();

    let stops = crate::domain::rules::pause::drop_held(&mut state, &item_id(REVIEW), &now(), false);

    assert_eq!(stops, []);
    assert_eq!(
        deep_reviews(&state.workspace.paused.as_ref().unwrap().held).len(),
        1
    );
    assert_eq!(
        review_of(&state).deep.as_ref().unwrap().state,
        DeepState::Running
    );
}

const REMOVE_ID: &str = "1793534400600-batch-settings-r";

fn remove_doc() -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": false, "remove": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

/// The Reviews batch closed while the deep review ran: the outcome still lands, and cleans
/// up the worktree against the reviewed head.
#[test]
fn an_outcome_after_the_reviews_batch_closed_cleans_up_the_deep_worktree() {
    let (state, inbox) = asked(&[claude()]);
    let closed = taken_patch(&state, &inbox, &id(SETTINGS), &close_doc())
        .state
        .unwrap();
    assert_eq!(
        closed.workspace.batches[&first_batch()].state,
        BatchState::Closed
    );

    let patch = landed(&closed, &inbox, HEAD, Ok(run_of(three_findings())));

    assert_eq!(deep_clean_ups(&patch.work), [Base::PrHead(HEAD.to_owned())]);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, REVIEW, ENDED_FIRST), 1);
}

/// A closed Reviews batch is not removed while a deep review of it runs: the late outcome
/// must still find its item to clean up the worktree.
#[test]
fn a_closed_reviews_batch_is_not_removed_while_a_deep_review_runs() {
    let (state, inbox) = asked(&[claude()]);
    let closed = taken_patch(&state, &inbox, &id(SETTINGS), &close_doc())
        .state
        .unwrap();
    let remove: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": false, "remove": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(
        &closed,
        &inbox,
        &id("1793534400600-batch-settings-r"),
        &remove,
    );

    let InboxDoc::BatchSettings { note, .. } = &patch.inbox[&id("1793534400600-batch-settings-r")]
    else {
        panic!("{:?}", patch.inbox)
    };
    assert_eq!(
        note.as_deref(),
        Some("#482 keeps a worktree: clean it up first")
    );
    assert!(
        patch
            .state
            .is_none_or(|next| next.items.contains_key(&item_id(REVIEW)))
    );
}

fn close_doc() -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

/// A head whose fork state was not read says so in the draft, whatever the outcome says of
/// the checks: such a head runs no code.
#[test]
fn an_unread_fork_states_summary_says_no_checks_ran() {
    let (mut state, inbox) = opened(&[claude()]);
    review_mut(&mut state).head_in_fork = None;
    let running = ask(&state, &inbox).state.unwrap();

    let patch = landed(&running, &inbox, HEAD, Ok(run_of(Vec::new())));

    let draft = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap();
    assert!(
        draft.summary.contains(UNREAD_FORK_LINE),
        "{}",
        draft.summary
    );
    assert!(!draft.summary.contains("passed"), "{}", draft.summary);
}

/// A teammate's PR #482 at [`HEAD`]: out of the lane, so its read asks its Review card.
fn carded() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, inbox) = opened(&[claude()]);
    let review = review_mut(&mut state);
    review.author = "teammate-a".to_owned();
    review.author_is_bot = false;
    review.changes.as_mut().unwrap().bot_commits_only = false;
    let read = read_pr(&state, &inbox, read_at(HEAD));
    let card = crate::domain::review_card::card_id(&item_id(REVIEW), HEAD);
    assert_eq!(read.asked, std::slice::from_ref(&card));
    (read.state.unwrap(), inbox, card)
}

fn read_at(head: &str) -> PrRead {
    crate::domain::pr_facts::examples::read_of_edited_case("ready to merge", |pr| {
        pr["headRefOid"] = json!(head);
    })
}

/// "Deep review again" on a stale draft replaces the draft that held the old card open: the
/// next read closes that card, as its draft is gone.
#[test]
fn a_stale_press_closes_the_old_card() {
    let (state, inbox, old_card) = carded();
    let ready = landed(
        &ask(&state, &inbox).state.unwrap(),
        &inbox,
        HEAD,
        Ok(run_of(three_findings())),
    )
    .state
    .unwrap();
    let mut pushed = ready;
    review_mut(&mut pushed).head = NEWER.to_owned();
    let kept = read_pr(&pushed, &inbox, read_at(NEWER))
        .state
        .unwrap_or(pushed);
    assert!(kept.questions.contains_key(&old_card), "the draft holds it");

    let again = ask(&kept, &inbox).state.unwrap();
    let read = read_pr(&again, &inbox, read_at(NEWER));

    let next = read.state.unwrap_or(again);
    assert!(
        !next.questions.contains_key(&old_card),
        "{:?}",
        next.questions
    );
}
/// Under the write guard no deep review runs: a "would" line, and nothing stored.
#[test]
fn the_write_guard_runs_no_deep_review() {
    let (state, inbox) = opened(&[claude()]);
    let (doc_id, doc) = command("deepReview", Some(REVIEW));

    let patch = taken_guarded(&state, &inbox, &doc_id, &doc);

    assert_eq!(deep_reviews(&patch.work), []);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, REVIEW, WOULD_RUN), 1);
    assert_eq!(review_of(&next).deep, None);
}

/// The reviewers are the repository's Feature flow's step 9: a codex reviewer set there runs.
#[test]
fn a_deep_review_runs_the_repositorys_step_9_reviewers() {
    let (state, inbox) = opened(&[claude(), codex()]);

    let patch = ask(&state, &inbox);

    let [(_, _, reviewers, _)] = deep_reviews(&patch.work).try_into().unwrap();
    assert_eq!(reviewers, [claude(), codex()]);
}

/// A PR bot acts on GitHub by itself: the deep review never asks one, and with no other
/// reviewer the press is noted.
#[test]
fn the_deep_review_asks_no_pr_bot() {
    let (state, inbox) = opened(&[claude(), copilot()]);
    let patch = ask(&state, &inbox);
    let [(_, _, reviewers, _)] = deep_reviews(&patch.work).try_into().unwrap();
    assert_eq!(reviewers, [claude()]);

    let (state, inbox) = opened(&[copilot()]);
    let patch = ask(&state, &inbox);
    let (doc_id, _) = command("deepReview", Some(REVIEW));
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::deep_review::NO_REVIEWER)
    );
    assert_eq!(deep_reviews(&patch.work), []);
}

/// A head whose fork state was not read (or is a fork) runs no code: only the Claude reviewer
/// reads it, and no command reviewer runs a program in its worktree.
#[test]
fn a_head_whose_fork_state_is_not_read_runs_no_code() {
    for fork in [None, Some(true)] {
        let (mut state, inbox) = opened(&[claude(), codex()]);
        review_mut(&mut state).head_in_fork = fork;

        let patch = ask(&state, &inbox);

        assert_eq!(
            deep_reviews(&patch.work),
            [(
                HEAD.to_owned(),
                "gh-482-deep".to_owned(),
                vec![claude()],
                false
            )],
            "{fork:?}"
        );
    }
}

/// A fork head's draft says what did not run.
#[test]
fn a_fork_heads_summary_says_no_checks_ran() {
    let (mut state, inbox) = opened(&[claude()]);
    review_mut(&mut state).head_in_fork = Some(true);
    let running = ask(&state, &inbox).state.unwrap();

    let patch = landed(
        &running,
        &inbox,
        HEAD,
        Ok(DeepRun {
            findings: Vec::new(),
            checks: DeepChecks::HeadInFork,
        }),
    );

    let draft = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap();
    assert!(draft.summary.contains(FORK_LINE), "{}", draft.summary);
    assert_eq!(
        FORK_LINE,
        "Head in a fork: no install, no checks, no QA ran."
    );
    assert_eq!(draft.proposed, ReviewEvent::Approve);
}

/// A failed deep review stores its reason and drafts nothing.
#[test]
fn a_failed_deep_review_says_why() {
    let (state, inbox) = asked(&[claude()]);

    let patch = landed(&state, &inbox, HEAD, Err("the head moved".to_owned()));

    let next = patch.state.unwrap();
    let deep = review_of(&next).deep.clone().unwrap();
    assert_eq!(deep.state, DeepState::Failed);
    assert_eq!(deep.draft, None);
    assert_eq!(
        lines_of(&next, REVIEW, "deep review failed: the head moved"),
        1
    );
}

/// Task 17b fix round 1: the run checks it is still wanted before each paid call: a deep review
/// running at its head on an item that has not ended, and nothing once it landed or the item
/// ended.
#[test]
fn a_deep_review_is_wanted_while_it_runs_on_an_open_item() {
    let (state, inbox) = asked(&[claude()]);
    let pair = (item_id(REVIEW), HEAD.to_owned());
    assert_eq!(
        crate::domain::deep_review::wanted(&state),
        BTreeSet::from([pair])
    );

    let mut ended = state.clone();
    ended.items.get_mut(&item_id(REVIEW)).unwrap().class = crate::domain::Class::Skipped;
    assert_eq!(crate::domain::deep_review::wanted(&ended), BTreeSet::new());

    let after = landed(&state, &inbox, HEAD, Ok(run_of(Vec::new())))
        .state
        .unwrap();
    assert_eq!(crate::domain::deep_review::wanted(&after), BTreeSet::new());
}

/// Whether each clean up of the deep worktree in `work` is forced.
fn deep_clean_up_forces(work: &[Work]) -> Vec<bool> {
    work.iter()
        .filter_map(|work| match work {
            Work::CleanUp { name, force, .. } if name.as_str() == "gh-482-deep" => Some(*force),
            _ => None,
        })
        .collect()
}

/// Task 17b fix round 2: a deep worktree is removed with no judge on every end: a deep review
/// never writes, so it holds nothing of the user's, and the judge's `git status` in a fork's
/// tree would run the user's clean filter and read each symlink checked out as a file as a
/// change, asking a KEEP card for nothing.
#[test]
fn a_deep_worktree_is_cleaned_up_with_no_judge_on_every_end() {
    let (state, inbox) = asked(&[claude()]);
    let ready = landed(&state, &inbox, HEAD, Ok(run_of(Vec::new())))
        .state
        .unwrap();
    assert_eq!(
        deep_clean_up_forces(&read_pr(&ready, &inbox, PrRead::Closed).work),
        [true]
    );

    let ended = read_pr(&state, &inbox, PrRead::Closed).state.unwrap();
    assert_eq!(
        deep_clean_up_forces(&landed(&ended, &inbox, HEAD, Ok(run_of(Vec::new()))).work),
        [true]
    );

    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    assert_eq!(
        deep_clean_up_forces(&taken_patch(&ready, &inbox, &id(SETTINGS), &close).work),
        [true]
    );
}
