//! Review desk Task 17a: the deep review on demand. Only its command starts it; its findings
//! become a draft on the Review card, never a fix round, a Worker or a push; its worktree is in
//! the record before it is made and goes with the item.

use super::*;

use crate::domain::ai_reviewer::AiReviewer;
use crate::domain::clean_up::Base;
use crate::domain::deep_review::{
    DeepChecks, DeepRun, DiffLines, ENDED_FIRST, NOT_RUN_ENDED, RESTARTED, WOULD_RUN, diff_lines,
};
use crate::domain::item::Item;
use crate::domain::pr_facts::PrRead;
use crate::domain::review::{CommandPreset, Finding, ReviewerSpec, Severity};
use crate::domain::review_items::{DeepState, DraftChecks, RequestedReview, ReviewStart};
use crate::domain::review_write::{HEAD_MOVED, ReviewEvent, ReviewThread};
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
        kept: false,
        by_rule: false,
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
        lines: Some(every_finding_in_the_diff()),
        machine: None,
        reviewers: 1,
    }
}

/// The lines of #482's diff at [`HEAD`] a thread may name: every line [`three_findings`] names.
fn every_finding_in_the_diff() -> DiffLines {
    diff_lines(&format!(
        "{}{}",
        added_hunk("src/lib.rs", 10, 36),
        added_hunk("Cargo.toml", 1, 5)
    ))
}

/// A diff of `path` with one hunk of `count` added lines from `from`: the lines a thread may
/// name are `from` to `from + count - 1`.
fn added_hunk(path: &str, from: u32, count: u32) -> String {
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -{from},0 +{from},{count} @@\n{}",
        "+new\n".repeat(usize::try_from(count).unwrap())
    )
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

/// A take over of the PR (Task 18a): its Worker works on the bot's branch, so no deep review
/// of the bot's head starts beside it.
#[test]
fn a_taken_over_pr_gets_no_deep_review() {
    let (mut state, inbox) = opened(&[claude()]);
    review_mut(&mut state).taken_over = Some(taken_over());

    let patch = ask(&state, &inbox);

    let (doc_id, _) = command("deepReview", Some(REVIEW));
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::deep_review::TAKEN_OVER)
    );
    assert_eq!(deep_reviews(&patch.work), []);
}

/// The take over of #482 at [`HEAD`].
fn taken_over() -> crate::domain::review_items::TakeOver {
    crate::domain::review_items::TakeOver {
        at: Timestamp::new("2026-11-01T11:30:00.000Z").unwrap(),
        head: HEAD.to_owned(),
        pushed: false,
        before_push: None,
        issue_step: crate::domain::review_items::IssueStep::NotRun,
        issue: None,
        worker_waits: false,
    }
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
        .map(|each| (each.thread.path.as_str(), each.thread.line))
        .collect();
    assert_eq!(
        at,
        [("src/lib.rs", 12), ("src/lib.rs", 40), ("Cargo.toml", 3)]
    );
    assert!(
        draft.threads[0]
            .thread
            .body
            .contains("The error is dropped.")
    );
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

/// A head whose fork state was not read ran no checks, whatever the outcome says of them: the
/// draft says so in its `checks` field, and its summary, the review's body that GitHub gets,
/// carries no Jarvis run note.
#[test]
fn an_unread_fork_states_draft_says_no_checks_ran() {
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
    assert_eq!(draft.checks, Some(DraftChecks::NotRun));
    assert!(!draft.summary.contains("fork"), "{}", draft.summary);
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

/// A fork head's draft says what did not run in its `checks` field, not in the summary that
/// goes to GitHub as the review's body: the HUD draws the fork note from that field.
#[test]
fn a_fork_heads_draft_says_no_checks_ran() {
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
            lines: None,
            machine: None,
            reviewers: 1,
        }),
    );

    let draft = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap();
    assert_eq!(draft.summary, "No findings.");
    assert_eq!(draft.proposed, ReviewEvent::Approve);
    assert_eq!(draft.checks, Some(DraftChecks::NotRun));
}

/// The draft carries what the engine judged when the run landed, as fields the HUD draws:
/// which thread blocks (step 9's blocks on, fixed then, so an edit of its words keeps it), how
/// many findings there are with the ones that have no line, how many reviewers ran and how the
/// checks came out.
#[test]
fn a_landed_draft_says_what_ran_and_which_thread_blocks() {
    let (state, inbox) = asked(&[claude()]);
    let mut findings = three_findings();
    findings.push(Finding::new(
        Severity::Minor,
        "README.md",
        0,
        "No usage example.",
    ));

    let patch = landed(
        &state,
        &inbox,
        HEAD,
        Ok(DeepRun {
            reviewers: 2,
            ..run_of(findings)
        }),
    );

    let draft = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap();
    let blocks: Vec<(String, bool)> = draft
        .threads
        .iter()
        .map(|each| (each.thread.path.clone(), each.blocks))
        .collect();
    assert_eq!(
        blocks,
        [
            ("src/lib.rs".to_owned(), true),
            ("src/lib.rs".to_owned(), false),
            ("Cargo.toml".to_owned(), false)
        ]
    );
    assert_eq!(draft.findings, Some(4));
    assert_eq!(draft.reviewers, Some(2));
    assert_eq!(draft.checks, Some(DraftChecks::Passed));
}

/// Checks that failed say so on the draft, apart from the summary's words.
#[test]
fn a_draft_of_failed_checks_says_they_failed() {
    let (state, inbox) = asked(&[claude()]);

    let patch = landed(
        &state,
        &inbox,
        HEAD,
        Ok(DeepRun {
            checks: DeepChecks::Failed("cargo test failed".to_owned()),
            ..run_of(Vec::new())
        }),
    );

    let draft = review_of(patch.state.as_ref().unwrap())
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap();
    assert_eq!(draft.checks, Some(DraftChecks::Failed));
    assert_eq!(draft.findings, Some(0));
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

// Task 17c: the draft's send, with its line comments.

/// The `reviewAnswer` doc `answer` to the Review card `card` of `state`, with `body` and
/// `threads`: what the user's press on the card sends.
fn draft_answer(
    state: &HudState,
    card: &QuestionId,
    answer: &str,
    (body, threads): (&str, &[ReviewThread]),
) -> (InboxId, InboxDoc) {
    let asked = &state.questions[card];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "reviewAnswer", "question": card.as_str(), "questionAskedAt": asked.asked_at(),
        "answer": answer, "body": body, "threads": threads, "at": NOW, "doneAt": null,
        "note": null
    }))
    .unwrap();
    (id("1793534400300-reviewAnswer-n"), doc)
}

/// The press `answer` on `card` with the draft's own text taken: its patch, and the inbox
/// with the doc.
fn pressed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    card: &QuestionId,
    answer: &str,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let draft = review_of(state).deep.clone().unwrap().draft.unwrap();
    let threads: Vec<ReviewThread> = draft.threads.into_iter().map(|each| each.thread).collect();
    let (doc_id, doc) = draft_answer(state, card, answer, (&draft.summary, &threads));
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

/// One review `Work::SubmitReview` sends: its commit, event, text, and each line comment's
/// path and line.
type Submitted = (String, ReviewEvent, String, Vec<(String, u32)>);

/// The reviews `work` submits.
fn submitted(work: &[Work]) -> Vec<Submitted> {
    work.iter()
        .filter_map(|work| match work {
            Work::SubmitReview {
                commit,
                event,
                body,
                threads,
                ..
            } => Some((
                commit.clone(),
                *event,
                body.clone(),
                threads
                    .iter()
                    .map(|thread| (thread.path.clone(), thread.line))
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

/// #482 carded at [`HEAD`], its deep review landed there with `run`.
fn drafted(run: DeepRun) -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox, card) = carded();
    let running = ask(&state, &inbox).state.unwrap();
    let ready = landed(&running, &inbox, HEAD, Ok(run)).state.unwrap();
    (ready, inbox, card)
}

/// [`drafted`] with [`three_findings`], then a push to [`NEWER`] read: the draft keeps its
/// card of [`HEAD`] open.
fn pushed_after_the_draft() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut ready, inbox, card) = drafted(run_of(three_findings()));
    review_mut(&mut ready).head = NEWER.to_owned();
    let kept = read_pr(&ready, &inbox, read_at(NEWER))
        .state
        .unwrap_or(ready);
    assert!(kept.questions.contains_key(&card), "the draft holds it");
    (kept, inbox, card)
}

/// The press on the draft's card sends the draft as it is, at the commit the deep review read,
/// after a read of the PR: its summary and one line comment per finding.
#[test]
fn a_draft_sends_at_the_reviewed_commit() {
    let (state, inbox, card) = drafted(run_of(three_findings()));
    let summary = review_of(&state)
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap()
        .summary;

    let (press, inbox) = pressed(&state, &inbox, &card, "requestChanges");

    assert!(
        press
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. }))
    );
    let confirmed = press.state.unwrap();
    assert!(review_of(&confirmed).pending_send.as_ref().unwrap().draft);
    let read = read_pr(&confirmed, &inbox, read_at(HEAD));
    assert_eq!(
        submitted(&read.work),
        [(
            HEAD.to_owned(),
            ReviewEvent::RequestChanges,
            summary,
            vec![
                ("src/lib.rs".to_owned(), 12),
                ("src/lib.rs".to_owned(), 40),
                ("Cargo.toml".to_owned(), 3)
            ]
        )]
    );
}

/// After a push, the stale draft's Comment still goes at the commit the deep review read
/// (design §5.7), with its line comments there.
#[test]
fn a_stale_comment_sends_at_the_reviewed_commit() {
    let (state, inbox, card) = pushed_after_the_draft();

    let (press, inbox) = pressed(&state, &inbox, &card, "comment");
    let read = read_pr(&press.state.unwrap(), &inbox, read_at(NEWER));

    let sent = submitted(&read.work);
    assert_eq!(sent.len(), 1, "{:?}", read.work);
    assert_eq!(sent[0].0, HEAD);
    assert_eq!(sent[0].1, ReviewEvent::Comment);
    assert_eq!(sent[0].3.len(), 3);
}

/// An approval names only the head the user read: the stale draft's card refuses an Approve,
/// and an Approve pressed at the head before a push is not sent at the read that finds the push
/// ("head moved after the read: not approved"). This narrows design §5.7 until the maintainer
/// rules on a stale APPROVE (Task 2 did not measure it).
#[test]
fn a_stale_card_approve_is_refused() {
    let (state, inbox, card) = pushed_after_the_draft();
    let (doc_id, doc) = draft_answer(&state, &card, "approve", ("", &[]));
    assert_eq!(
        crate::domain::review_card::answer_refusal(&state, &inbox, &doc_id, &doc).as_deref(),
        Some(crate::domain::review_card::APPROVE_AT_OLD_HEAD)
    );

    let (ready, inbox, card) = drafted(run_of(Vec::new()));
    let (press, inbox) = pressed(&ready, &inbox, &card, "approve");
    let mut confirmed = press.state.unwrap();
    review_mut(&mut confirmed).head = NEWER.to_owned();
    let read = read_pr(&confirmed, &inbox, read_at(NEWER));

    assert_eq!(submitted(&read.work), []);
    let next = read.state.unwrap();
    assert_eq!(lines_of(&next, REVIEW, HEAD_MOVED), 1);
    assert_eq!(HEAD_MOVED, "head moved after the read: not approved");
    assert!(review_of(&next).pending_send.is_none());
    assert!(review_of(&next).unsent.is_some());
}

/// A draft waits for the user's press even where the Start said Automatic and the repository's
/// Send review step is Automatic: neither its landing nor a later read sends it.
#[test]
fn the_draft_always_waits_for_a_press_on_automatic() {
    let (mut state, mut inbox) = opened(&[claude()]);
    review_mut(&mut state).started.as_mut().unwrap().automatic = true;
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/api",
        "layer": {"flows": {"review-request": {"steps": {"sendReview": {"decides": "automatic"}}}}},
        "at": "2026-11-01T11:30:00.000Z", "doneAt": "2026-11-01T11:30:00.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793532600000-flows-acmeapi"), doc);
    assert!(crate::domain::fast_lane::approves_by_itself(
        &state,
        &inbox,
        &state.items[&item_id(REVIEW)]
    ));
    let running = ask(&state, &inbox).state.unwrap();

    let draft = landed(&running, &inbox, HEAD, Ok(run_of(Vec::new())));
    let ready = draft.state.unwrap();
    let read = read_pr(&ready, &inbox, read_at(HEAD));

    assert_eq!(submitted(&draft.work), []);
    assert_eq!(submitted(&read.work), []);
    let next = read.state.unwrap_or(ready);
    assert!(review_of(&next).pending_send.is_none());
    assert_eq!(
        review_of(&next)
            .deep
            .as_ref()
            .unwrap()
            .draft
            .as_ref()
            .unwrap()
            .proposed,
        ReviewEvent::Approve
    );
}

/// GitHub refuses a whole review when one of its threads names a line outside the diff (Task
/// 2, measured): at the send, such a thread goes into the summary as "<path>:<line>: <text>",
/// and the threads inside the diff go as they are.
#[test]
fn a_thread_outside_the_diff_moves_into_the_summary() {
    let mut run = run_of(three_findings());
    run.lines = Some(diff_lines(&added_hunk("src/lib.rs", 10, 11)));
    let (state, inbox, card) = drafted(run);
    let summary = review_of(&state)
        .deep
        .clone()
        .unwrap()
        .draft
        .unwrap()
        .summary;

    let (press, inbox) = pressed(&state, &inbox, &card, "requestChanges");
    let read = read_pr(&press.state.unwrap(), &inbox, read_at(HEAD));

    assert_eq!(
        submitted(&read.work),
        [(
            HEAD.to_owned(),
            ReviewEvent::RequestChanges,
            format!(
                "{summary}\n\nsrc/lib.rs:40: Minor: A long line.\n\
                 Cargo.toml:3: Minor: An unsorted entry."
            ),
            vec![("src/lib.rs".to_owned(), 12)]
        )]
    );
}

/// A draft whose diff lines were not read (a store of before Task 17c, a read that failed)
/// sends no thread: each goes into the summary, as one could fail the whole review.
#[test]
fn a_draft_with_no_lines_read_sends_every_thread_in_the_summary() {
    let mut run = run_of(three_findings());
    run.lines = None;
    let (state, inbox, card) = drafted(run);

    let (press, inbox) = pressed(&state, &inbox, &card, "requestChanges");
    let read = read_pr(&press.state.unwrap(), &inbox, read_at(HEAD));

    let sent = submitted(&read.work);
    assert_eq!(sent.len(), 1, "{:?}", read.work);
    assert_eq!(sent[0].3, []);
    assert!(
        sent[0]
            .2
            .ends_with("Cargo.toml:3: Minor: An unsorted entry."),
        "{}",
        sent[0].2
    );
}

/// A store of before Task 17c holds a deep review with no diff lines: it reads, with none.
#[test]
fn a_deep_review_of_an_old_store_reads_with_no_lines() {
    let deep: crate::domain::review_items::DeepReview = serde_json::from_value(json!({
        "head": HEAD, "state": "ready", "worktree": "gh-482-deep"
    }))
    .unwrap();

    assert_eq!(deep.diff_lines, None);
}

/// A thread on a context line inside a hunk goes into the summary: GitHub's hunk edge may fall
/// elsewhere there. The thread on the added line stays.
#[test]
fn a_thread_on_a_context_line_moves_into_the_summary() {
    let mut run = run_of(three_findings());
    // Lines 10 and 11 context, 12 added, 13 to 41 context: finding 40 sits inside the hunk.
    run.lines = Some(diff_lines(&format!(
        "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n\
         @@ -10,31 +10,32 @@\n same\n same\n+new\n{}",
        " same\n".repeat(29)
    )));
    let (state, inbox, card) = drafted(run);

    let (press, inbox) = pressed(&state, &inbox, &card, "requestChanges");
    let read = read_pr(&press.state.unwrap(), &inbox, read_at(HEAD));

    let sent = submitted(&read.work);
    assert_eq!(sent.len(), 1, "{:?}", read.work);
    assert_eq!(sent[0].3, [("src/lib.rs".to_owned(), 12)]);
    assert!(
        sent[0].2.contains("src/lib.rs:40: Minor: A long line."),
        "{}",
        sent[0].2
    );
}

// Task 17d: QA on a deep review's worktree, on demand. The verdicts land in the draft's QA; no
// QA card is asked, and the server holds the fixed QA port in one line with the Items' QA.

mod qa {
    use super::*;

    use crate::domain::deep_review::QA_RUNS;
    use crate::domain::deep_review::qa::{
        ENDED_FIRST, FORK, HEAD_MOVED, NO_DEV_SERVER, NO_DRAFT, NO_FREE_PORT, NO_MACHINE,
        NO_PORT_WORD, NO_TEST_RAN, RUNS_ALREADY,
    };
    use crate::domain::qa::{QaOutcome, QaPlan};
    use crate::domain::qa_port::{QaFor, QaKind, qa_servers_wanted};
    use crate::domain::qa_run::RanTest;
    use crate::domain::question::{QaRunVerdict, QaTest, QaVerdict};
    use crate::domain::review_items::{DeepQaState, DeepReview, ReviewDraft};

    /// A second review item of acme/api, opened at [`HEAD`] too.
    const OTHER: &str = "acme-api-483";

    /// acme/api's Setup: a dev server that names its port, and the fixed QA port 3000 when
    /// `fixed`.
    fn rows(fixed: bool) -> Value {
        let mut rows = crate::domain::examples::dev_rows(4111);
        if fixed {
            rows["qaPort"] = json!(3000);
        }
        rows
    }

    /// `state`'s review item `id` with a deep review's draft ready at [`HEAD`].
    fn draft_ready(state: &mut HudState, id: &str) {
        let review = state
            .items
            .get_mut(&item_id(id))
            .unwrap()
            .requested_review
            .as_mut()
            .unwrap();
        review.deep = Some(DeepReview {
            head: HEAD.to_owned(),
            state: DeepState::Ready,
            draft: Some(ReviewDraft {
                summary: "No findings.".to_owned(),
                threads: Vec::new(),
                proposed: ReviewEvent::Approve,
                findings: None,
                reviewers: None,
                checks: None,
            }),
            qa: None,
            worktree: format!("gh-{}-deep", &id[8..]),
            diff_lines: None,
            machine: Some(box_machine()),
        });
    }

    /// The machine the deep review ran on: not the item's first machine with a clone.
    fn box_machine() -> crate::domain::HostName {
        crate::domain::HostName::new("box").unwrap()
    }

    /// #482 with its draft ready at [`HEAD`], its repository set up with `rows`.
    fn ready(rows: Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let (mut state, inbox) = opened(&[claude()]);
        crate::domain::examples::set_up(&mut state, "acme/api", rows);
        draft_ready(&mut state, REVIEW);
        (state, inbox)
    }

    /// The user's Run QA press on review item `id`.
    fn press(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, id: &str) -> Patch {
        let (doc_id, doc) = command("deepReviewQa", Some(id));
        taken_patch(state, inbox, &doc_id, &doc)
    }

    fn qa_of(state: &HudState, id: &str) -> crate::domain::review_items::DeepQa {
        state.items[&item_id(id)]
            .requested_review
            .as_ref()
            .unwrap()
            .deep
            .as_ref()
            .unwrap()
            .qa
            .clone()
            .unwrap()
    }

    fn deep() -> QaFor {
        QaFor::Deep {
            head: HEAD.to_owned(),
        }
    }

    /// Each QA server `work` starts: its item, worktree, port and whose QA.
    fn serves(work: &[Work]) -> Vec<(String, PathBuf, u16, QaFor)> {
        work.iter()
            .filter_map(|work| match work {
                Work::ServeQa {
                    item,
                    worktree,
                    port,
                    target,
                    ..
                } => Some((item.to_string(), worktree.clone(), *port, target.clone())),
                _ => None,
            })
            .collect()
    }

    fn outcome(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, o: WorkOutcome) -> Patch {
        apply_at(state, inbox, &result(START, o)).unwrap()
    }

    fn served(id: &str) -> WorkOutcome {
        WorkOutcome::QaServed {
            item: item_id(id),
            sha: HEAD[..12].to_owned(),
            target: deep(),
            outcome: Ok("http://localhost:3000".to_owned()),
        }
    }

    fn test(id: &str, title: &str) -> QaTest {
        QaTest {
            id: id.to_owned(),
            criterion: "A1".to_owned(),
            role: "developer".to_owned(),
            title: title.to_owned(),
            steps: vec!["Open /".to_owned()],
            expected: "it shows".to_owned(),
            result: None,
            kept: None,
            why: None,
            automated: None,
            by: None,
        }
    }

    fn authored(id: &str) -> WorkOutcome {
        WorkOutcome::Qa {
            item: item_id(id),
            url: "http://localhost:3000".to_owned(),
            sha: HEAD.to_owned(),
            round: 1,
            target: deep(),
            outcome: QaOutcome::Plan(QaPlan {
                question: "Test the list: 3 tests".to_owned(),
                evidence: "The diff sorts the list.".to_owned(),
                login: String::new(),
                tests: vec![
                    test("QA1", "the list shows"),
                    test("QA2", "the list sorts"),
                    test("QA3", "the export works"),
                ],
                serve: None,
            }),
        }
    }

    fn ran(id: &str) -> WorkOutcome {
        let answer = |test: &str, verdict| RanTest {
            id: test.to_owned(),
            verdict,
            evidence: format!("{test}: seen"),
            shot: None,
        };
        WorkOutcome::DeepQaRan {
            item: item_id(id),
            head: HEAD.to_owned(),
            at: now(),
            outcome: Ok(vec![
                answer("QA1", QaRunVerdict::Passed),
                answer("QA2", QaRunVerdict::Failed),
                answer("QA3", QaRunVerdict::Blocked),
            ]),
        }
    }

    /// Each stop of a deep review's QA server `work` sends.
    fn deep_stops(work: &[Work]) -> usize {
        work.iter()
            .filter(|work| {
                matches!(work, Work::StopQa { target: QaFor::Deep { head }, .. } if head == HEAD)
            })
            .count()
    }

    /// The press, then the serve, the author and the run, each on the state the one before left.
    fn through_the_run(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
    ) -> (Vec<Patch>, HudState) {
        let mut patches = vec![press(state, inbox, REVIEW)];
        for o in [served(REVIEW), authored(REVIEW), ran(REVIEW)] {
            let before = patches.last().unwrap().state.clone().unwrap();
            patches.push(outcome(&before, inbox, o));
        }
        let last = patches.last().unwrap().state.clone().unwrap();
        (patches, last)
    }

    /// The press serves the deep review's head in `gh-482-deep` on the fixed QA port, its server
    /// keyed as the deep review's.
    #[test]
    fn run_qa_serves_the_deep_worktree_on_the_qa_port() {
        let (state, inbox) = ready(rows(true));

        let patch = press(&state, &inbox, REVIEW);

        assert_eq!(
            serves(&patch.work),
            [(
                REVIEW.to_owned(),
                PathBuf::from(".claude/worktrees/gh-482-deep"),
                3000,
                deep()
            )]
        );
        let next = patch.state.unwrap();
        assert_eq!(qa_of(&next, REVIEW).state, DeepQaState::Serving);
        assert!(qa_servers_wanted(&next).contains(&(item_id(REVIEW), QaKind::Deep)));
        assert!(!qa_servers_wanted(&next).contains(&(item_id(REVIEW), QaKind::Item)));
    }

    /// The user's Run QA press on review item `id` while the Worker ports `listening` are taken
    /// by something else on the machine.
    fn press_with(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        id: &str,
        listening: std::collections::BTreeSet<u16>,
    ) -> Patch {
        let (doc_id, doc) = command("deepReviewQa", Some(id));
        let mut inbox = inbox.clone();
        inbox.insert(doc_id.clone(), doc.clone());
        let ports = crate::domain::dispatch::PortFacts {
            listening,
            ..Default::default()
        };
        let taking = in_context_full(&now(), &[], false, &ports, |ctx| {
            take(state, &inbox, &doc_id, &doc, ctx, BoardCommit::Landed)
        });
        match taking {
            Some(Taking::Taken(patch)) => patch,
            other => panic!("{other:?}"),
        }
    }

    /// Task 17e: with no fixed QA port the QA takes the first free Worker port and serves on it
    /// at once: it holds its own port, so it waits in no line.
    #[test]
    fn a_deep_qa_with_no_fixed_port_serves_on_a_free_worker_port() {
        let (state, inbox) = ready(rows(false));

        let patch = press(&state, &inbox, REVIEW);

        assert_eq!(
            serves(&patch.work),
            [(
                REVIEW.to_owned(),
                PathBuf::from(".claude/worktrees/gh-482-deep"),
                4111,
                deep()
            )]
        );
        let next = patch.state.unwrap();
        let qa = qa_of(&next, REVIEW);
        assert_eq!((qa.state, qa.port), (DeepQaState::Serving, Some(4111)));
        assert!(
            !next.items[&item_id(REVIEW)]
                .history
                .iter()
                .any(|(_, line)| line.contains("waits at")),
            "a free-port QA writes no wait line"
        );
        assert!(qa_servers_wanted(&next).contains(&(item_id(REVIEW), QaKind::Deep)));
    }

    /// A Worker that starts while a free-port deep QA is in flight takes the next port, and
    /// the QA's end gives its port back.
    #[test]
    fn a_worker_does_not_take_the_port_a_deep_qa_holds() {
        let (state, inbox) = ready(rows(false));
        let serving = press(&state, &inbox, REVIEW).state.unwrap();
        let item = serving.items[&item_id(REVIEW)].clone();
        let none = crate::domain::dispatch::PortFacts::default();

        assert_eq!(
            crate::domain::dispatch::start_port(&serving, &inbox, &item, &none),
            Ok(Some(4112))
        );
        let (_, done) = through_the_run(&state, &inbox);
        assert_eq!(
            crate::domain::dispatch::start_port(&done, &inbox, &item, &none),
            Ok(Some(4111))
        );
    }

    /// Two deep reviews' QAs in flight at once each take a Worker port of their own.
    #[test]
    fn two_deep_qas_take_two_ports() {
        let (mut state, inbox) = ready(rows(false));
        let mut other = state.items[&item_id(REVIEW)].clone();
        other.n = crate::domain::ItemNumber::Int(483);
        state.items.insert(item_id(OTHER), other);
        draft_ready(&mut state, OTHER);
        let first = press(&state, &inbox, OTHER);

        let second = press(first.state.as_ref().unwrap(), &inbox, REVIEW);

        assert_eq!(serves(&first.work)[0].2, 4111);
        assert_eq!(serves(&second.work)[0].2, 4112);
        let next = second.state.unwrap();
        assert_eq!(qa_of(&next, OTHER).port, Some(4111));
        assert_eq!(qa_of(&next, REVIEW).port, Some(4112));
    }

    /// With every Worker port taken the QA fails with why, and nothing is served.
    #[test]
    fn no_free_port_fails_the_deep_qa_with_why() {
        let (state, inbox) = ready(rows(false));

        let patch = press_with(&state, &inbox, REVIEW, (4111..4127).collect());

        assert_eq!(serves(&patch.work), []);
        let next = patch.state.unwrap();
        let qa = qa_of(&next, REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed);
        assert_eq!(qa.error.as_deref(), Some(NO_FREE_PORT));
        assert!(
            next.items[&item_id(REVIEW)]
                .history
                .iter()
                .any(|(_, line)| *line == format!("deep review QA failed: {NO_FREE_PORT}"))
        );
    }

    /// The server's address asks the QA author in the deep worktree, its tests the automated
    /// run, and the run's verdicts land in the draft's QA: a test it could not do has none.
    #[test]
    fn run_qa_fills_the_drafts_qa() {
        let (state, inbox) = ready(rows(true));

        let (patches, last) = through_the_run(&state, &inbox);

        assert!(patches[1].work.iter().any(|work| matches!(work,
            Work::Qa { target, url, sha, .. }
                if *target == deep() && url == "http://localhost:3000" && sha == HEAD)));
        assert!(patches[2].work.iter().any(|work| matches!(work,
            Work::RunDeepQa { head, .. } if head == HEAD)));
        let qa = qa_of(&last, REVIEW);
        assert_eq!(qa.state, DeepQaState::Done);
        assert_eq!(qa.url.as_deref(), Some("http://localhost:3000"));
        assert_eq!(
            qa.verdicts,
            [
                ("the list shows".to_owned(), QaVerdict::Pass),
                ("the list sorts".to_owned(), QaVerdict::Fail),
            ]
        );
        assert_eq!(
            qa.tests[2].automated.as_ref().map(|r| r.verdict),
            Some(QaRunVerdict::Blocked)
        );
        assert!(
            last.items[&item_id(REVIEW)]
                .history
                .iter()
                .any(|(_, line)| line == "deep review QA: 1 passed, 1 failed, 1 could not run")
        );
    }

    /// No step of the run asks a Question, and the item's `next` stays the user's.
    #[test]
    fn run_qa_asks_no_qa_card() {
        let (state, inbox) = ready(rows(true));
        let before = state.items[&item_id(REVIEW)].next.clone();

        let (patches, last) = through_the_run(&state, &inbox);

        assert!(patches.iter().all(|patch| patch.asked.is_empty()));
        assert!(
            !last
                .questions
                .values()
                .any(|question| matches!(question, Question::Qa { .. }))
        );
        assert_eq!(last.items[&item_id(REVIEW)].next, before);
    }

    /// The run's end stops the server, and the state wants it no longer.
    #[test]
    fn the_qa_server_stops_when_the_run_ends() {
        let (state, inbox) = ready(rows(true));

        let (patches, last) = through_the_run(&state, &inbox);

        assert_eq!(deep_stops(&patches[3].work), 1);
        assert!(!qa_servers_wanted(&last).contains(&(item_id(REVIEW), QaKind::Deep)));
    }

    /// A push moves the head while the QA runs: the server is wanted no longer, and the run's
    /// late outcome fails the QA instead of filling it.
    #[test]
    fn a_moved_head_stops_the_server() {
        let (state, inbox) = ready(rows(true));
        let mut running = press(&state, &inbox, REVIEW).state.unwrap();
        review_mut(&mut running).head = NEWER.to_owned();

        assert!(!qa_servers_wanted(&running).contains(&(item_id(REVIEW), QaKind::Deep)));
        let late = outcome(&running, &inbox, served(REVIEW));
        let qa = qa_of(late.state.as_ref().unwrap(), REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed);
        assert_eq!(deep_stops(&late.work), 1);
    }

    /// A deep review's QA waits for the fixed QA port while another holds it, in one line with
    /// the Items' QA, and the holder's end gives it the port.
    #[test]
    fn a_second_item_waits_for_the_qa_port() {
        let (mut state, inbox) = ready(rows(true));
        let mut other = state.items[&item_id(REVIEW)].clone();
        other.n = crate::domain::ItemNumber::Int(483);
        state.items.insert(item_id(OTHER), other);
        draft_ready(&mut state, OTHER);
        let holding = press(&state, &inbox, OTHER).state.unwrap();
        assert_eq!(qa_of(&holding, OTHER).state, DeepQaState::Serving);

        let waiting = press(&holding, &inbox, REVIEW);

        assert_eq!(serves(&waiting.work), []);
        let waiting = waiting.state.unwrap();
        assert_eq!(qa_of(&waiting, REVIEW).state, DeepQaState::Waiting);
        let failed = outcome(
            &waiting,
            &inbox,
            WorkOutcome::QaServed {
                item: item_id(OTHER),
                sha: HEAD[..12].to_owned(),
                target: deep(),
                outcome: Err("it ended".to_owned()),
            },
        );
        assert_eq!(serves(&failed.work).len(), 1, "{:?}", failed.work);
        assert_eq!(serves(&failed.work)[0].0, REVIEW);
    }

    /// A head that may run no code is refused before it is stored: no serve, author or run.
    #[test]
    fn run_qa_on_a_fork_head_is_refused() {
        let (mut state, inbox) = ready(rows(true));
        review_mut(&mut state).head_in_fork = Some(true);
        let (doc_id, doc) = command("deepReviewQa", Some(REVIEW));

        assert_eq!(
            crate::domain::deep_review::qa_refusal(&state, &inbox, &doc_id, &doc).as_deref(),
            Some(FORK)
        );
    }

    /// Under the write guard the press is a line, and nothing is served.
    #[test]
    fn under_the_guard_run_qa_serves_nothing() {
        let (state, inbox) = ready(rows(true));
        let (doc_id, doc) = command("deepReviewQa", Some(REVIEW));

        let patch = taken_guarded(&state, &inbox, &doc_id, &doc);

        assert_eq!(serves(&patch.work), []);
        let next = patch.state.unwrap();
        assert!(review_of(&next).deep.as_ref().unwrap().qa.is_none());
    }

    /// A QA in flight when the engine stops fails at its start: its outcome died with it, and a
    /// QA left in flight would hold the port for good.
    #[test]
    fn a_qa_in_flight_fails_at_the_engines_start() {
        let (state, inbox) = ready(rows(true));
        let running = press(&state, &inbox, REVIEW).state.unwrap();

        let started = in_context(&now(), &[], |ctx| {
            crate::domain::deep_review::lost(&running, &inbox, ctx)
        });

        let qa = qa_of(started.state.as_ref().unwrap(), REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed);
        assert!(
            !qa_servers_wanted(started.state.as_ref().unwrap())
                .contains(&(item_id(REVIEW), QaKind::Deep))
        );
    }

    fn runs(work: &[Work]) -> usize {
        work.iter()
            .filter(|work| matches!(work, Work::RunDeepQa { .. }))
            .count()
    }

    /// The pause and the usage hold hold the paid run as they hold a card's, and Resume hands it
    /// out once; a run whose QA failed meanwhile goes no more.
    #[test]
    fn the_pause_and_the_usage_hold_hold_the_run() {
        let (state, inbox) = ready(rows(true));
        let served = outcome(
            &press(&state, &inbox, REVIEW).state.unwrap(),
            &inbox,
            served(REVIEW),
        )
        .state
        .unwrap();
        let mut paused = served.clone();
        paused.workspace.paused = Some(serde_json::from_value(json!({"at": NOW})).unwrap());

        let held = outcome(&paused, &inbox, authored(REVIEW));

        assert_eq!(runs(&held.work), 0);
        let held = held.state.unwrap();
        assert_eq!(runs(&held.workspace.paused.as_ref().unwrap().held), 1);
        assert_eq!(runs(&resume(&held, &inbox).work), 1);
        let mut moved = held.clone();
        review_mut(&mut moved).head = NEWER.to_owned();
        let dropped = resume(&moved, &inbox);
        assert_eq!(runs(&dropped.work), 0, "no longer wanted");
        let qa = qa_of(dropped.state.as_ref().unwrap(), REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed, "it holds the port no more");
        assert_eq!(qa.error.as_deref(), Some(HEAD_MOVED));

        let reading = with_reading(served, Some(97), None, NOW);
        let held = outcome(&reading, &inbox, authored(REVIEW));
        assert_eq!(runs(&held.work), 0);
        assert_eq!(runs(&held.state.unwrap().workspace.usage_held.held), 1);
    }

    /// A skip of the PR drops its held QA work and fails the QA, so it holds the port no more.
    #[test]
    fn a_skip_drops_a_held_run_and_fails_the_qa() {
        let (state, inbox) = ready(rows(true));
        let mut paused = press(&state, &inbox, REVIEW).state.unwrap();
        paused.workspace.paused = Some(serde_json::from_value(json!({"at": NOW})).unwrap());
        let held = outcome(&paused, &inbox, served(REVIEW)).state.unwrap();
        let mut ended = held.clone();
        let dropped =
            crate::domain::rules::pause::drop_held(&mut ended, &item_id(REVIEW), &now(), true);

        assert!(dropped.iter().all(|work| !matches!(work, Work::Qa { .. })));
        assert_eq!(ended.workspace.paused.as_ref().unwrap().held, []);
        assert_eq!(qa_of(&ended, REVIEW).state, DeepQaState::Failed);
    }

    /// The note `patch` takes the press `kind` with.
    fn note<'a>(patch: &'a Patch, kind: &str) -> Option<&'a str> {
        let (doc_id, _) = command(kind, Some(REVIEW));
        note_of_any(&patch.inbox[&doc_id])
    }

    /// Deep review again while its QA waits or runs is refused: a new run would reset the
    /// worktree under the QA server and drop the QA.
    #[test]
    fn deep_review_again_waits_for_its_qa() {
        let (state, inbox) = ready(rows(true));
        let serving = press(&state, &inbox, REVIEW).state.unwrap();
        let mut pushed = serving.clone();
        review_mut(&mut pushed).head = NEWER.to_owned();

        for state in [&serving, &pushed] {
            let patch = ask(state, &inbox);

            assert_eq!(note(&patch, "deepReview"), Some(QA_RUNS));
            assert_eq!(deep_reviews(&patch.work), []);
        }
        let mut done = serving.clone();
        review_mut(&mut done)
            .deep
            .as_mut()
            .unwrap()
            .qa
            .as_mut()
            .unwrap()
            .state = DeepQaState::Done;
        review_mut(&mut done).head = NEWER.to_owned();
        assert_eq!(
            deep_reviews(&ask(&done, &inbox).work).len(),
            1,
            "a QA that ended"
        );
    }

    /// The QA's server, author and run go to the machine the deep review ran on, where its
    /// worktree is, whatever machine the item's other work would take.
    #[test]
    fn the_qa_runs_on_the_deep_reviews_machine() {
        let (state, inbox) = ready(rows(true));

        let (patches, _) = through_the_run(&state, &inbox);

        let serve = patches[0].work.iter().find_map(|work| match work {
            Work::ServeQa { host, .. } => Some(host.clone()),
            _ => None,
        });
        assert_eq!(serve, Some(Some(box_machine())));
    }

    /// A deep review's outcome records the machine it ran on.
    #[test]
    fn a_deep_review_records_its_machine() {
        let (state, inbox) = asked(&[claude()]);
        let mut run = run_of(Vec::new());
        run.machine = Some(box_machine());

        let patch = landed(&state, &inbox, HEAD, Ok(run));

        let deep = review_of(patch.state.as_ref().unwrap())
            .deep
            .clone()
            .unwrap();
        assert_eq!(deep.machine, Some(box_machine()));
    }

    /// With no machine recorded (a store of before Task 17d) no QA runs: on another machine
    /// there is no worktree.
    #[test]
    fn run_qa_with_no_machine_recorded_fails_with_why() {
        let (mut state, inbox) = ready(rows(true));
        review_mut(&mut state).deep.as_mut().unwrap().machine = None;

        let patch = press(&state, &inbox, REVIEW);

        assert_eq!(serves(&patch.work), []);
        let qa = qa_of(&patch.state.unwrap(), REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed);
        assert_eq!(qa.error.as_deref(), Some(NO_MACHINE));
    }

    /// A run that could do none of its tests (a dead server, say) fails: no verdict is no
    /// pass.
    #[test]
    fn a_run_where_no_test_could_run_fails() {
        let (state, inbox) = ready(rows(true));
        let (patches, _) = through_the_run(&state, &inbox);
        let running = patches[2].state.clone().unwrap();
        let blocked = |test: &str| RanTest {
            id: test.to_owned(),
            verdict: QaRunVerdict::Blocked,
            evidence: "The address did not answer.".to_owned(),
            shot: None,
        };

        let patch = outcome(
            &running,
            &inbox,
            WorkOutcome::DeepQaRan {
                item: item_id(REVIEW),
                head: HEAD.to_owned(),
                at: now(),
                outcome: Ok(vec![blocked("QA1"), blocked("QA2"), blocked("QA3")]),
            },
        );

        let qa = qa_of(patch.state.as_ref().unwrap(), REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed);
        assert_eq!(qa.error.as_deref(), Some(NO_TEST_RAN));
        assert!(
            patch.state.as_ref().unwrap().items[&item_id(REVIEW)]
                .history
                .iter()
                .any(|(_, line)| line == "deep review QA failed: no test could run")
        );
        assert_eq!(deep_stops(&patch.work), 1);
    }

    /// Each press that does nothing says why.
    #[test]
    fn a_press_that_does_nothing_says_why() {
        let (state, inbox) = ready(rows(true));
        let mut no_draft = state.clone();
        review_mut(&mut no_draft).deep.as_mut().unwrap().state = DeepState::Running;
        let serving = press(&state, &inbox, REVIEW).state.unwrap();
        let mut ended = state.clone();
        ended.items.get_mut(&item_id(REVIEW)).unwrap().class = Class::Done;

        assert_eq!(
            note(&press(&no_draft, &inbox, REVIEW), "deepReviewQa"),
            Some(NO_DRAFT)
        );
        assert_eq!(
            note(&press(&serving, &inbox, REVIEW), "deepReviewQa"),
            Some(RUNS_ALREADY)
        );
        assert_eq!(
            note(&press(&ended, &inbox, REVIEW), "deepReviewQa"),
            Some(crate::domain::deep_review::NOT_ON_THE_DESK)
        );
        let mut taken = state.clone();
        review_mut(&mut taken).taken_over = Some(taken_over());
        assert_eq!(
            note(&press(&taken, &inbox, REVIEW), "deepReviewQa"),
            Some(crate::domain::deep_review::TAKEN_OVER)
        );
    }

    /// A Setup whose QA server the engine cannot run fails the QA with why.
    #[test]
    fn a_setup_with_no_server_to_run_fails_with_why() {
        let mut no_port_word = rows(true);
        no_port_word["devServer"]["command"] = json!("npm run dev");
        let none = json!({"qaPort": 3000});

        for (rows, why) in [(none, NO_DEV_SERVER), (no_port_word, NO_PORT_WORD)] {
            let (state, inbox) = ready(rows);

            let patch = press(&state, &inbox, REVIEW);

            assert_eq!(serves(&patch.work), []);
            assert_eq!(
                qa_of(&patch.state.unwrap(), REVIEW).error.as_deref(),
                Some(why)
            );
        }
    }

    /// The PR ends while its QA server starts: the late address fails the QA and stops the
    /// server.
    #[test]
    fn an_end_while_serving_fails_the_qa() {
        let (state, inbox) = ready(rows(true));
        let mut ended = press(&state, &inbox, REVIEW).state.unwrap();
        ended.items.get_mut(&item_id(REVIEW)).unwrap().class = Class::Done;

        let late = outcome(&ended, &inbox, served(REVIEW));

        let qa = qa_of(late.state.as_ref().unwrap(), REVIEW);
        assert_eq!(qa.state, DeepQaState::Failed);
        assert_eq!(qa.error.as_deref(), Some(ENDED_FIRST));
        assert_eq!(deep_stops(&late.work), 1);
    }
}
