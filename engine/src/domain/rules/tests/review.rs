//! P2 Task 7: the Review step (user-flow spec §6.2 step 9, §10 rule 6, Review Focus 4).

use super::*;
use crate::domain::Item;
use crate::domain::checks::ChecksResult;
use crate::domain::flow_step::FlowStep;
use crate::domain::publish::PushOutcome;
use crate::domain::review::{
    self, CommandPreset, Finding, NotRun, ReviewResult, ReviewerRun, ReviewerSpec, Severity,
};
use crate::domain::rules::in_context_guarded;

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const FIXED_SHA: &str = "4b5c6d7";

fn claude() -> ReviewerSpec {
    ReviewerSpec::Claude {
        class: None,
        effort: None,
    }
}

fn codex() -> ReviewerSpec {
    ReviewerSpec::Command {
        preset: CommandPreset::Codex,
        argv: Vec::new(),
    }
}

/// acme-demo-15's Worker running in a repository reviewed by `reviewers`, with no Check (its
/// `READY:` goes to the Review step at once).
fn running_reviewed(reviewers: &[ReviewerSpec]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = running();
    crate::domain::setup_card::examples::review_by(&mut inbox, reviewers);
    (flows_set_before_the_start(&state, &inbox), inbox)
}

fn ready(sha: &str) -> WorkResult {
    polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {sha}"),
        None,
    )
}

fn ended(text: &str) -> WorkResult {
    polled(ended_row(), text, None)
}

fn reviewed(sha: &str, result: ReviewResult) -> WorkResult {
    super::result(
        START,
        WorkOutcome::Reviewed {
            item: item_id(ITEM),
            sha: sha.to_owned(),
            result,
            waivers: None,
        },
    )
}

fn found(name: &str, findings: Vec<Finding>) -> ReviewerRun {
    ReviewerRun::Ran {
        name: name.to_owned(),
        findings,
    }
}

fn critical() -> Finding {
    Finding::new(Severity::Critical, "src/a.rs", 12, "the lock leaks")
}

fn minor() -> Finding {
    Finding::new(Severity::Minor, "src/b.rs", 3, "a long name")
}

fn by_claude(findings: Vec<Finding>) -> ReviewResult {
    ReviewResult {
        reviewers: vec![found("claude", findings)],
    }
}

fn run_review(sha: &str, round: u8) -> Work {
    Work::RunReview {
        item: item_id(ITEM),
        sha: sha.to_owned(),
        round,
        known: None,
    }
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

/// The text the Worker's session resumes with in `patch` (after its stop).
fn resumed_with(patch: &Patch) -> &str {
    match stop_of(patch).1 {
        Some(Work::Resume { text, .. }) => text,
        other => panic!("a resume: {other:?}"),
    }
}

/// `state`'s Worker after its fix round's resume landed: working, nothing pending.
fn resumed_fix(mut state: HudState) -> HudState {
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;
    worker.state = WorkerState::Working;
    state
}

/// Whether `patch` starts a new Worker (an escalation): a dispatch, after a stop or alone.
fn starts_a_worker(patch: &Patch) -> bool {
    patch.work.iter().any(|work| match work {
        Work::Dispatch { .. } => true,
        Work::Stop { then, .. } => matches!(then.as_deref(), Some(Work::Dispatch { .. })),
        _ => false,
    })
}

/// The state whose review runs at [`SHA`] (reviewed by `reviewers`, no Check).
fn reviewing(reviewers: &[ReviewerSpec]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running_reviewed(reviewers);
    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    assert_eq!(patch.work, vec![run_review(SHA, 0), turn_end_stop()]);
    (patch.state.unwrap(), inbox)
}

/// The Item with no escalation left (no rating, no route).
fn no_escalation(mut state: HudState) -> HudState {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = None;
    item.route = None;
    state
}

#[test]
fn checks_pass_runs_the_review() {
    let (state, inbox) = running_reviewed(&[claude()]);
    let state = with_rows(&state, json!({"checks": ["npm test"]}));
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let passed = super::result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            result: ChecksResult::Passed,
            ignored: None,
            changed: None,
        },
    );

    let patch = apply_at(&checking, &inbox, &passed).unwrap();

    assert_eq!(patch.work, vec![run_review(SHA, 0)]);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.step, Some(FlowStep::Review));
    assert_eq!(item.next.as_deref(), Some("runs the review at 3f9a2c1"));
    assert_eq!(review::running_at(item), Some(SHA));
    assert!(patch.work[0].runs_a_worker());
    assert!(patch.work[0].held_by_the_guard());
}

#[test]
fn no_reviewers_skips_the_step() {
    // A PR bot alone acts in the follow: the step runs no reviewer.
    let bot = ReviewerSpec::PrBot {
        bot: crate::domain::ai_reviewer::AiReviewer::Copilot,
    };
    let (state, inbox) = running_reviewed(&[bot]);

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert!(
        matches!(patch.work.as_slice(), [Work::Push { sha, .. }, Work::Stop { then: None, .. }] if sha == SHA),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, review::NO_REVIEWERS_SET), 1);
    // R8: the step strip reads the step as skipped.
    assert!(review::none_ran(item_of(&next)));
}

#[test]
fn a_critical_finding_is_a_fix_round_then_checks_then_review() {
    let (state, inbox) = running_reviewed(&[claude()]);
    let state = with_rows(&state, json!({"checks": ["npm test"]}));
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let pass = |sha: &str| {
        super::result(
            START,
            WorkOutcome::ChecksRan {
                item: item_id(ITEM),
                sha: sha.to_owned(),
                result: ChecksResult::Passed,
                ignored: None,
                changed: None,
            },
        )
    };
    let in_review = apply_at(&checking, &inbox, &pass(SHA))
        .unwrap()
        .state
        .unwrap();

    let patch = apply_at(
        &in_review,
        &inbox,
        &reviewed(SHA, by_claude(vec![minor(), critical()])),
    )
    .unwrap();

    let text = resumed_with(&patch);
    assert!(
        text.starts_with("fix: review at 3f9a2c1. Findings:\n"),
        "{text}"
    );
    assert!(text.contains("[R1] Critical src/a.rs:12 (claude) the lock leaks"));
    assert!(
        !text.contains("a long name"),
        "a Minor finding does not block"
    );
    let fixing = patch.state.unwrap();
    assert_eq!(
        lines_of(&fixing, ITEM, "review found 2 (1 blocking) at 3f9a2c1"),
        1
    );
    assert_eq!(lines_of(&fixing, ITEM, "review round 1 sent"), 1);
    let item = item_of(&fixing);
    assert_eq!(item.step, Some(FlowStep::FixRound));
    // R7: a review round before the PR is the Review step's, not the Checks'.
    assert!(review::in_its_round(item));
    assert_eq!(worker_of(&fixing, ITEM).state, WorkerState::Working);

    // The agent's `FIXED:` runs the checks, then the review again.
    let fixed = ended(&format!("Fixed the lock.\nFIXED: {FIXED_SHA}"));
    let checks_again = apply_at(&resumed_fix(fixing), &inbox, &fixed).unwrap();
    assert!(
        matches!(checks_again.work.as_slice(), [Work::RunChecks { sha, .. }, Work::Stop { then: None, .. }] if sha == FIXED_SHA),
        "{:?}",
        checks_again.work
    );
    let review_again = apply_at(&checks_again.state.unwrap(), &inbox, &pass(FIXED_SHA)).unwrap();
    assert_eq!(review_again.work, vec![run_review(FIXED_SHA, 1)]);
}

/// The body of the PR `state`'s Item opens after its push of `sha` landed.
fn opened_body(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, sha: &str) -> String {
    let pushed = super::result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM),
            outcome: PushOutcome::Pushed {
                branch: "worktree-gh-15".to_owned(),
                head: format!("{sha}000000000000000000000000000000000"),
                committed_on: None,
                template: None,
            },
        },
    );
    let opened = apply_at(state, inbox, &pushed).unwrap();
    opened
        .work
        .iter()
        .find_map(|work| match work {
            Work::OpenPr { body, .. } => Some(body.clone()),
            _ => None,
        })
        .expect("the PR opens")
}

/// Issue #88: a Minor finding (below the step's blocks-on) goes back to the Worker once, before
/// the PR: fix it, or give one sentence why it stays. Its reason goes to the PR body's note.
#[test]
fn a_minor_finding_goes_back_once_for_a_fix_or_a_reason() {
    let (state, inbox) = reviewing(&[claude()]);

    let patch = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![minor()]))).unwrap();

    let text = resumed_with(&patch);
    assert!(text.starts_with("fix: review notes at 3f9a2c1. "), "{text}");
    assert!(
        text.contains("[N1] Minor src/b.rs:3 (claude) a long name"),
        "{text}"
    );
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 3f9a2c1 (claude)"),
        1
    );
    assert_eq!(lines_of(&next, ITEM, "review notes sent at 3f9a2c1"), 1);
    // No review round: the step's fix rounds and its escalation stay as they were.
    assert_eq!(review::rounds_in_a_row(item_of(&next)), 0);
    assert_eq!(item_of(&next).step, Some(FlowStep::FixRound));
    // The step strip reads the round at step 9, as a review round.
    assert!(review::in_its_round(item_of(&next)));

    // The Worker keeps it with a reason, at the same commit: the Item goes on to the publish.
    let kept = ended(&format!(
        "Reply N1: The name is the public API's.\nFIXED: {SHA}"
    ));
    let went_on = apply_at(&resumed_fix(next), &inbox, &kept).unwrap();
    assert!(
        matches!(went_on.work.as_slice(), [.., Work::Push { sha, .. }, Work::Stop { then: None, .. }] if sha == SHA),
        "{:?}",
        went_on.work
    );
    let next = went_on.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "unknown key N1"),
        0,
        "the reply is the note's reason, no unknown key"
    );

    let body = opened_body(&next, &inbox, SHA);
    assert!(
        body.ends_with(
            "## Review notes\n\n- Minor `src/b.rs:3` (claude): a long name. Why it stays: The \
             name is the public API's."
        ),
        "{body}"
    );
}

/// Issue #88: the round is one per Item. A note the Worker neither fixed nor explained, after
/// a new commit, goes to the PR body with the engine's reason, and no second round is sent.
#[test]
fn the_notes_round_is_sent_once_and_each_note_still_has_a_reason() {
    let (state, inbox) = reviewing(&[claude()]);
    let patch = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![minor()]))).unwrap();
    let fixed = ended(&format!("Renamed it.\nFIXED: {FIXED_SHA}"));
    let checks = apply_at(&resumed_fix(patch.state.unwrap()), &inbox, &fixed).unwrap();
    assert_eq!(checks.work, vec![run_review(FIXED_SHA, 0), turn_end_stop()]);

    let found_again = Finding::new(Severity::Minor, "src/b.rs", 4, "still a long name");
    let later = Finding::new(Severity::Minor, "src/c.rs", 9, "a magic number");
    let reviewed_again = apply_at(
        &checks.state.unwrap(),
        &inbox,
        &reviewed(FIXED_SHA, by_claude(vec![found_again, later])),
    )
    .unwrap();

    assert!(
        matches!(reviewed_again.work.as_slice(), [Work::Push { sha, .. }] if sha == FIXED_SHA),
        "no second round: {:?}",
        reviewed_again.work
    );
    let next = reviewed_again.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review notes sent at 4b5c6d7"), 0);
    let body = opened_body(&next, &inbox, FIXED_SHA);
    assert!(
        body.contains(&format!(
            "still a long name. Why it stays: {}",
            review::NO_REASON
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            "a magic number. Why it stays: {}",
            review::FOUND_AFTER
        )),
        "{body}"
    );
}

#[test]
fn rounds_end_in_one_escalation_then_a_block() {
    let (mut state, inbox) = reviewing(&[claude()]);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.add_line(&now(), review::round_line(1));
    item.add_line(&now(), review::round_line(2));

    // Past the Setup's two rounds: the Item's one escalation.
    let escalated = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![critical()]))).unwrap();
    assert!(starts_a_worker(&escalated), "{:?}", escalated.work);
    let next = escalated.state.unwrap();
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "escalated for the review: Critical src/a.rs:12 the lock leaks"
        ),
        1
    );
    assert_eq!(review::running_at(item_of(&next)), None);

    // With no escalation left: the block, with RETRY.
    let spent = no_escalation(state);
    let blocked = apply_at(&spent, &inbox, &reviewed(SHA, by_claude(vec![critical()]))).unwrap();
    assert!(!starts_a_worker(&blocked), "{:?}", blocked.work);
    let next = blocked.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("review still finds: Critical src/a.rs:12 the lock leaks")
    );
    // No escalation started: no line claims one (fix round 1, Minor 1).
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "escalated for the review: Critical src/a.rs:12 the lock leaks"
        ),
        0
    );
    // The escalated session's rounds spent: the block, not a second escalation.
    let (spent_again, inbox_again) = spent_after_escalation();
    let blocked_again = apply_at(
        &spent_again,
        &inbox_again,
        &reviewed(SHA, by_claude(vec![critical()])),
    )
    .unwrap();
    assert!(!starts_a_worker(&blocked_again), "{:?}", blocked_again.work);
    assert_eq!(
        item_of(blocked_again.state.as_ref().unwrap()).class,
        Class::Blocked
    );

    // `retry` reviews again; the rounds count from it.
    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&next, &inbox, &doc_id, &retry);
    assert_eq!(patch.work, vec![run_review(SHA, 0)]);
    let retried = patch.state.unwrap();
    assert_eq!(lines_of(&retried, ITEM, review::REVIEW_AGAIN), 1);
    assert_eq!(item_of(&retried).step, Some(FlowStep::Review));
    assert_eq!(review::rounds_in_a_row(item_of(&retried)), 0);
}

/// The escalated session after its own two rounds: the next blocking finding blocks.
fn spent_after_escalation() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = reviewing(&[claude()]);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    for line in [
        review::round_line(1),
        review::round_line(2),
        review::escalated_line(&critical()),
        review::round_line(1),
        review::round_line(2),
    ] {
        item.add_line(&now(), line);
    }
    (state, inbox)
}

#[test]
fn a_reviewer_that_fails_twice_asks_go_on_without_it() {
    let (state, inbox) = reviewing(&[claude(), codex()]);
    let result = ReviewResult {
        reviewers: vec![
            found("claude", Vec::new()),
            ReviewerRun::NotRun(NotRun {
                name: "codex".to_owned(),
                reason: "codex not found on this machine's PATH".to_owned(),
            }),
        ],
    };

    let patch = apply_at(&state, &inbox, &reviewed(SHA, result)).unwrap();

    assert_eq!(patch.asked, vec![qid("review-acme-demo-15-1")]);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let asking = patch.state.unwrap();
    assert_eq!(
        asking.questions[&qid("review-acme-demo-15-1")].text(),
        "The reviewer codex did not run: codex not found on this machine's PATH. Go on \
         without it?"
    );
    assert_eq!(item_of(&asking).step, Some(FlowStep::Review));
    // Issue #78: the card recommends No (blocked, then Retry), never to go on without it.
    assert!(
        matches!(
            &asking.questions[&qid("review-acme-demo-15-1")],
            Question::Confirm { recommended: Some(no), .. } if no == "No"
        ),
        "{:?}",
        asking.questions[&qid("review-acme-demo-15-1")]
    );

    // Yes: the other reviewer's findings count, the Item goes on.
    let (doc_id, yes) = answer_to(&asking, &qid("review-acme-demo-15-1"), "Yes");
    let went_on = taken_patch(&asking, &inbox, &doc_id, &yes);
    assert!(
        matches!(went_on.work.as_slice(), [Work::Push { .. }]),
        "{:?}",
        went_on.work
    );
    let next = went_on.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review goes on without codex"), 1);
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 3f9a2c1 (claude)"),
        1
    );

    // No: blocked with the reason, and `retry` reviews again.
    let (doc_id, no) = answer_to(&asking, &qid("review-acme-demo-15-1"), "No");
    let stopped = taken_patch(&asking, &inbox, &doc_id, &no).state.unwrap();
    let item = item_of(&stopped);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("review did not run: codex: codex not found on this machine's PATH")
    );
    let (doc_id, retry) = command("retry", Some(ITEM));
    assert_eq!(
        taken_patch(&stopped, &inbox, &doc_id, &retry).work,
        vec![run_review(SHA, 0)]
    );
}

/// Issue #78: a reviewer that did not run while the reading shows the usage limit (its call
/// failed on it: the call's `rate_limit_event` read the window at 100 %) asks no card. The
/// review waits in the usage hold until the reset, and then runs again.
#[test]
fn a_reviewer_that_fails_on_the_usage_limit_waits_for_the_reset_and_runs_again() {
    let (state, inbox) = reviewing(&[claude()]);
    let state = with_reading(state, Some(100), Some(40), NOW);
    let result = ReviewResult {
        reviewers: vec![ReviewerRun::NotRun(NotRun {
            name: "claude".to_owned(),
            reason: "claude reported an error: the usage limit is reached".to_owned(),
        })],
    };

    let patch = apply_at(&state, &inbox, &reviewed(SHA, result)).unwrap();

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert_eq!(patch.work, vec![Work::WakeAt { at: at(RESETS) }]);
    let waiting = patch.state.unwrap();
    assert!(
        !waiting
            .questions
            .iter()
            .any(|(id, asked)| review::is_review_card(id, asked)),
        "no reviewer card"
    );
    assert_eq!(waiting.workspace.usage_held.held, vec![run_review(SHA, 0)]);
    assert_eq!(
        item_of(&waiting).next.as_deref(),
        Some("usage above 95 %: runs the review when usage drops")
    );
    assert_eq!(
        lines_of(
            &waiting,
            ITEM,
            "review hit the usage limit: it runs again after the reset"
        ),
        1
    );

    // At the reset the review runs again, at the same commit.
    let freed = crate::domain::rules::held_out(&waiting, &inbox, &at(RESETS), Patch::default());
    assert_eq!(freed.work, vec![run_review(SHA, 0)]);
    assert_eq!(
        item_of(&freed.state.unwrap()).next.as_deref(),
        Some(review::running(SHA).as_str())
    );
}

/// Review Focus 4 (the P1 minor): an end at the reviewed commit counts the round, and an end
/// whose text repeats the last one acted on is acted on once its new turn is known to have run,
/// never left waiting; the old tail read before that changes nothing.
#[test]
fn a_fixed_at_the_same_sha_counts_the_round() {
    let (state, inbox) = reviewing(&[claude()]);
    let state = no_escalation(state);
    let fixing = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![critical()])))
        .unwrap()
        .state
        .unwrap();
    let no_change = format!("The lock is fine as it is.\nFIXED: {SHA}");

    // Round 1's end at the same commit: no reviewer runs again, the same findings come back.
    let again = apply_at(&resumed_fix(fixing), &inbox, &ended(&no_change)).unwrap();
    let known = match again.work.as_slice() {
        [
            Work::RunReview {
                sha,
                known: Some(known),
                round: 1,
                ..
            },
            Work::Stop { then: None, .. },
        ] if sha == SHA => known.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(known, by_claude(vec![critical()]));
    let round_two = apply_at(&again.state.unwrap(), &inbox, &reviewed(SHA, known)).unwrap();
    assert!(resumed_with(&round_two).starts_with("fix: review at 3f9a2c1."));
    let waiting = resumed_fix(round_two.state.unwrap());
    assert_eq!(lines_of(&waiting, ITEM, "review round 2 sent"), 1);

    // Round 2's end repeats round 1's text. Its old tail, read before the new turn ran, is
    // not acted on.
    assert_eq!(apply_at(&waiting, &inbox, &ended(&no_change)), None);
    // Once the row was read working, the same text is the new turn's end: acted on.
    let working = apply_at(
        &waiting,
        &inbox,
        &polled(row_of("working", Some("busy"), None), "", None),
    )
    .unwrap()
    .state
    .unwrap();
    let acted = apply_at(&working, &inbox, &ended(&no_change)).unwrap();
    let known = match acted.work.as_slice() {
        [
            Work::RunReview {
                known: Some(known), ..
            },
            Work::Stop { then: None, .. },
        ] => known.clone(),
        other => panic!("the end is acted on: {other:?}"),
    };
    // Past the rounds with no escalation left: the block, never a silent wait.
    let blocked = apply_at(&acted.state.unwrap(), &inbox, &reviewed(SHA, known))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert!(
        item_of(&blocked)
            .next
            .as_deref()
            .is_some_and(|next| next.starts_with(review::REVIEW_STILL_FINDS))
    );
}

/// A fix round's resume whose `Resumed` landed: past the grace, the same text is a new turn.
#[test]
fn a_repeated_end_past_the_resumes_grace_is_acted_on() {
    let (state, inbox) = reviewing(&[claude()]);
    let fixing = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![critical()])))
        .unwrap()
        .state
        .unwrap();
    let text = format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {SHA}");
    let mut landed = resumed_fix(fixing);
    landed
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .fix_turn
        .as_mut()
        .unwrap()
        .landed_at = Some(at("2026-11-01T11:00:00.000Z"));

    // The same `READY:` text as the end the review ran on: acted on, its round counted.
    let patch = apply_at(&landed, &inbox, &ended(&text)).unwrap();

    assert!(
        matches!(
            patch.work.as_slice(),
            [
                Work::RunReview { known: Some(_), .. },
                Work::Stop { then: None, .. }
            ]
        ),
        "{:?}",
        patch.work
    );
}

#[test]
fn under_the_guard_it_is_a_would_line() {
    let (state, inbox) = running_reviewed(&[claude(), codex()]);

    let patch = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &ready(SHA), ctx)
    })
    .unwrap();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::RunReview { .. })),
        "{:?}",
        patch.work
    );
    assert!(
        matches!(
            patch.work.as_slice(),
            [Work::Push { .. }, Work::Stop { then: None, .. }]
        ),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "would review 3f9a2c1 with claude, codex"),
        1
    );
    assert!(review::none_ran(item_of(&next)));
    // The guard's hold is no pass: without the guard the same commit is reviewed.
    assert!(!review::done_at(item_of(&next), SHA, false));
    assert!(review::done_at(item_of(&next), SHA, true));
}

#[test]
fn a_late_review_changes_nothing() {
    let (state, inbox) = reviewing(&[claude()]);
    let passed = apply_at(&state, &inbox, &reviewed(SHA, by_claude(Vec::new())))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        apply_at(&passed, &inbox, &reviewed(SHA, by_claude(vec![critical()]))),
        None
    );
}

#[test]
fn a_reconcile_runs_the_review_again() {
    let (state, inbox) = reviewing(&[claude()]);
    let rows = crate::domain::agents::parse_rows(
        &json!([{"id": "fake-acme-demo-15", "sessionId": "session-acme-demo-15",
            "name": "gh-15", "cwd": "/code/demo", "kind": "background", "startedAt": 2_000,
            "status": "idle", "state": "done"}])
        .to_string(),
    )
    .unwrap()
    .rows;
    let reconcile = super::result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows,
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: true,
        },
    );

    let patch = apply_at(&state, &inbox, &reconcile).unwrap();

    assert!(patch.work.contains(&run_review(SHA, 0)), "{:?}", patch.work);
}

/// Fact F5: a PR bot that could not run answers `COMMENTED` with no thread and its reason as
/// the text. One line says so, once; it is never an approval.
#[test]
fn a_bots_not_started_review_is_a_line_not_an_approval() {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    it.pr = Some(crate::domain::item::Pr::opened(31));
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    let read = crate::domain::pr_facts::examples::read_of_edited_case("ready to merge", |pr| {
        let head = pr["headRefOid"].clone();
        pr["latestReviews"]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "state": "COMMENTED", "submittedAt": "2026-11-01T11:00:00Z",
                "commit": {"oid": head},
                "author": {"login": "copilot-pull-request-reviewer", "__typename": "Bot",
                    "id": "BOT_1"},
                "body": "The job was not started because recent GitHub Actions payments have \
                         failed. Check your billing."
            }));
    });
    let crate::domain::pr_facts::PrRead::Open(facts) = &read else {
        panic!("{read:?}");
    };
    assert!(
        !facts
            .approved_on_head
            .contains(&"copilot-pull-request-reviewer".to_owned())
    );
    let outcome = super::result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(read.clone()),
        },
    );

    let next = apply_at(&state, &inbox, &outcome).unwrap().state.unwrap();

    let line = "copilot-pull-request-reviewer did not review: The job was not started because \
                recent GitHub Actions payments have failed.";
    assert_eq!(lines_of(&next, ITEM, line), 1);
    let again = apply_at(&next, &inbox, &outcome).and_then(|patch| patch.state);
    assert_eq!(
        lines_of(again.as_ref().unwrap_or(&next), ITEM, line),
        1,
        "once"
    );
}

/// Fix round 1 (Important 1): a review the write guard held runs once the guard is off: the
/// `retry` of the held publish reviews the commit first, and never pushes it unreviewed.
#[test]
fn a_held_review_runs_before_the_push_once_the_guard_is_off() {
    let (state, inbox) = running_reviewed(&[claude()]);
    let guarded = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &ready(SHA), ctx)
    })
    .unwrap();
    let mut held = guarded.state.unwrap();
    // The guard held the publish too (`publish::PUBLISH_HELD`, its own tests).
    held.items.get_mut(&item_id(ITEM)).unwrap().next =
        Some(crate::domain::publish::PUBLISH_HELD.to_owned());
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&held, &inbox, &doc_id, &retry);

    assert_eq!(patch.work, vec![run_review(SHA, 0)]);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.step, Some(FlowStep::Review));
    assert_eq!(lines_of(&next, ITEM, review::REVIEW_AGAIN), 1);
    // Its pass then publishes.
    let passed = apply_at(&next, &inbox, &reviewed(SHA, by_claude(Vec::new()))).unwrap();
    assert!(
        matches!(passed.work.as_slice(), [Work::Push { sha, .. }] if sha == SHA),
        "{:?}",
        passed.work
    );
}

/// Fix round 1 (Minor 6): a Setup with no `review` row runs the built-in default, one Claude
/// reviewer on the highest model.
#[test]
fn the_default_setup_runs_the_claude_reviewer() {
    let (state, mut inbox) = running();
    inbox.retain(|_, doc| !matches!(doc, InboxDoc::Flows { .. }));
    let state = flows_set_before_the_start(&state, &inbox);

    let patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();

    assert_eq!(patch.work, vec![run_review(SHA, 0), turn_end_stop()]);
}

/// Fix round 1 (Minor 6, the spec's done-when): the second reviewer's Critical finding, the
/// first finding nothing, comes back as the fix round, named by its reviewer.
#[test]
fn a_second_reviewers_critical_finding_is_the_round() {
    let (state, inbox) = reviewing(&[claude(), codex()]);
    let result = ReviewResult {
        reviewers: vec![
            found("claude", Vec::new()),
            found("codex", vec![critical()]),
        ],
    };

    let patch = apply_at(&state, &inbox, &reviewed(SHA, result)).unwrap();

    assert!(
        resumed_with(&patch).contains("[R1] Critical src/a.rs:12 (codex) the lock leaks"),
        "{}",
        resumed_with(&patch)
    );
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review round 1 sent"), 1);
}

/// Issue #31: the Worker disputes a blocking finding (`Dispute R1:` above its `FIXED:` at the
/// same commit). The end is no fix round: the dispute card asks at once, nothing runs. The
/// user's "Worker is right: drop this finding" then sends the review at the same commit, which
/// passes over the dropped finding with no new round, and the Item goes on to its publish.
#[test]
fn a_dropped_finding_passes_the_next_review_at_the_same_commit() {
    let (state, inbox) = reviewing(&[claude()]);
    let fixing = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![critical()])))
        .unwrap()
        .state
        .unwrap();
    let disputed = format!(
        "Title: Sort the list\n\nIt sorts by name.\n\nDispute R1: The lock does not leak: \
         `drop(guard)` at src/a.rs:14 frees it.\nFIXED: {SHA}"
    );

    let asked = apply_at(&resumed_fix(fixing), &inbox, &ended(&disputed)).unwrap();

    let card = qid("dispute-acme-demo-15-1");
    assert_eq!(asked.asked, vec![card.clone()]);
    assert_eq!(asked.work, [turn_end_stop()]);
    let asking = asked.state.unwrap();
    assert_eq!(lines_of(&asking, ITEM, "review round 1 sent"), 1);
    assert_eq!(review::rounds_in_a_row(item_of(&asking)), 1);
    let Question::Choice {
        options, dispute, ..
    } = &asking.questions[&card]
    else {
        panic!("a choice: {:?}", asking.questions[&card]);
    };
    assert_eq!(
        options,
        &[
            "Worker is right: drop this finding".to_owned(),
            "Reviewer is right: apply it".to_owned()
        ]
    );
    let facts = dispute.as_ref().expect("the dispute's facts");
    assert_eq!(facts.place, "src/a.rs:12");
    assert_eq!(facts.finding, "the lock leaks");
    assert_eq!(
        facts.reason,
        "The lock does not leak: `drop(guard)` at src/a.rs:14 frees it."
    );

    let (doc_id, drop) = answer_to(&asking, &card, "Worker is right: drop this finding");
    let dropped = taken_patch(&asking, &inbox, &doc_id, &drop);

    let known = match dropped.work.as_slice() {
        [
            Work::RunReview {
                sha,
                known: Some(known),
                ..
            },
        ] if sha == SHA => known.clone(),
        other => panic!("the review at the same commit: {other:?}"),
    };
    let passed = apply_at(&dropped.state.unwrap(), &inbox, &reviewed(SHA, known)).unwrap();
    assert!(
        matches!(passed.work.as_slice(), [Work::Push { sha, .. }] if sha == SHA),
        "{:?}",
        passed.work
    );
    let next = passed.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review round 2 sent"), 0);
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 3f9a2c1 (claude)"),
        1
    );
}

/// Issue #31: the state whose Worker disputed R1 at [`SHA`] (the card `dispute-acme-demo-15-1`
/// open), and the card's id.
fn disputing() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = reviewing(&[claude()]);
    let fixing = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![critical()])))
        .unwrap()
        .state
        .unwrap();
    let disputed = format!("Dispute R1: `drop(guard)` at src/a.rs:14 frees it.\nFIXED: {SHA}");
    let asked = apply_at(&resumed_fix(fixing), &inbox, &ended(&disputed)).unwrap();
    (asked.state.unwrap(), inbox, qid("dispute-acme-demo-15-1"))
}

/// Issue #31: the user's own answer goes to the Worker, counts no round, and the next review at
/// the same commit runs the reviewers afresh (never the known findings), which read it once.
#[test]
fn an_own_answer_goes_to_the_worker_and_to_a_fresh_review() {
    let (asking, inbox, card) = disputing();
    let (doc_id, own) = answer_to(&asking, &card, "Keep the lock, but name why in a comment.");

    let answered = taken_patch(&asking, &inbox, &doc_id, &own);

    let text = resumed_with(&answered);
    assert!(text.starts_with("fix: review at 3f9a2c1."), "{text}");
    assert!(
        text.contains(
            "[R1] Critical src/a.rs:12 the lock leaks The administrator answers: Keep the lock, \
             but name why in a comment."
        ),
        "{text}"
    );
    let fixing = answered.state.unwrap();
    assert_eq!(
        lines_of(
            &fixing,
            ITEM,
            "you ruled on R1: answer: Keep the lock, but name why in a comment."
        ),
        1
    );
    assert_eq!(review::rounds_in_a_row(item_of(&fixing)), 1);
    assert_eq!(item_of(&fixing).disputes.answers.len(), 1);

    let again = apply_at(
        &resumed_fix(fixing),
        &inbox,
        &ended(&format!("Named it.\nFIXED: {SHA}")),
    )
    .unwrap();
    assert_eq!(again.work, vec![run_review(SHA, 1), turn_end_stop()]);
    let passed = apply_at(
        &again.state.unwrap(),
        &inbox,
        &reviewed(SHA, by_claude(Vec::new())),
    )
    .unwrap();
    // Issue #80: the answer stays, read, as one of the user's decisions.
    let answers = &item_of(passed.state.as_ref().unwrap()).disputes.answers;
    assert_eq!(answers.len(), 1);
    assert!(answers[0].read);
}

/// Issue #31: "Reviewer is right: apply it" sends the finding back with the ruling, and counts
/// no review round.
#[test]
fn apply_sends_the_finding_back_with_no_round() {
    let (asking, inbox, card) = disputing();
    let (doc_id, apply) = answer_to(&asking, &card, "Reviewer is right: apply it");

    let answered = taken_patch(&asking, &inbox, &doc_id, &apply);

    assert!(
        resumed_with(&answered)
            .contains("[R1] Critical src/a.rs:12 the lock leaks The reviewer is right: apply it."),
        "{}",
        resumed_with(&answered)
    );
    let fixing = answered.state.unwrap();
    assert_eq!(lines_of(&fixing, ITEM, "review round 2 sent"), 0);
    assert_eq!(review::rounds_in_a_row(item_of(&fixing)), 1);
    assert_eq!(item_of(&fixing).step, Some(FlowStep::FixRound));
}

/// Issue #31: a dispute card takes no clarify, and a dispute whose key names no finding of the
/// round is a line, the end going on as any `FIXED:`.
#[test]
fn a_clarify_is_refused_and_an_unknown_key_is_a_line() {
    let (asking, inbox, card) = disputing();
    let (doc_id, mut clarify) = answer_to(&asking, &card, "What lock?");
    if let InboxDoc::Answer { clarify: flag, .. } = &mut clarify {
        *flag = true;
    }
    let noted = taken_patch(&asking, &inbox, &doc_id, &clarify);
    assert!(noted.work.is_empty(), "{:?}", noted.work);
    assert_eq!(
        note_of_any(noted.inbox.values().next().unwrap()),
        Some(crate::domain::dispute::NO_CLARIFY)
    );

    let (state, inbox) = reviewing(&[claude()]);
    let fixing = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![critical()])))
        .unwrap()
        .state
        .unwrap();
    let unknown = format!("Dispute R7: no such one.\nFIXED: {FIXED_SHA}");
    let went_on = apply_at(&resumed_fix(fixing), &inbox, &ended(&unknown)).unwrap();
    assert_eq!(went_on.asked, Vec::<QuestionId>::new());
    assert_eq!(
        went_on.work,
        vec![run_review(FIXED_SHA, 1), turn_end_stop()]
    );
    assert_eq!(
        lines_of(
            went_on.state.as_ref().unwrap(),
            ITEM,
            "the worker disputes R7: no such finding"
        ),
        1
    );
}

/// Issue #80 (it replaced issue #31's lapse): a dropped finding whose place changed stays on
/// the Item, marked, with a line; an untagged finding there blocks (its place no longer waives
/// it by itself), and a finding that names the ruling does not.
#[test]
fn a_changed_waiver_holds_but_its_place_no_longer_waives() {
    let (dropped, inbox, read) = dropped_then_new_commit();
    let changed: Vec<_> = read
        .iter()
        .map(crate::domain::dispute::Waiver::changed)
        .collect();
    let outcome = |findings| {
        super::result(
            START,
            WorkOutcome::Reviewed {
                item: item_id(ITEM),
                sha: FIXED_SHA.to_owned(),
                result: by_claude(findings),
                waivers: Some(changed.clone()),
            },
        )
    };

    let blocked = apply_at(&dropped, &inbox, &outcome(vec![critical()])).unwrap();

    let next = blocked.state.unwrap();
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "the code at src/a.rs:12 changed: the reviewer checks your dropped finding again"
        ),
        1
    );
    assert_eq!(lines_of(&next, ITEM, "review round 2 sent"), 1);
    assert_eq!(item_of(&next).disputes.waivers, changed);

    let decided = Finding::new(
        Severity::Critical,
        "src/a.rs",
        12,
        "the lock leaks. Decided W1.",
    );
    let passed = apply_at(&dropped, &inbox, &outcome(vec![decided])).unwrap();
    assert_eq!(
        lines_of(passed.state.as_ref().unwrap(), ITEM, "review round 2 sent"),
        0
    );
}

/// Issue #80: a finding that reopens a dropped one for a fact the change altered ends the
/// ruling and blocks, even at the waiver's own place.
#[test]
fn a_reopen_ends_the_ruling_and_blocks() {
    let (dropped, inbox, read) = dropped_then_new_commit();
    let reopened = Finding::new(
        Severity::Critical,
        "src/a.rs",
        12,
        "Reopens W1: the commit removed `drop(guard)`. The lock leaks.",
    );
    let outcome = super::result(
        START,
        WorkOutcome::Reviewed {
            item: item_id(ITEM),
            sha: FIXED_SHA.to_owned(),
            result: by_claude(vec![reopened]),
            waivers: Some(read),
        },
    );

    let patch = apply_at(&dropped, &inbox, &outcome).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "the reviewer reopens your dropped finding at src/a.rs:12: the commit removed \
             `drop(guard)`. The lock leaks."
        ),
        1
    );
    assert_eq!(lines_of(&next, ITEM, "review round 2 sent"), 1);
    assert_eq!(item_of(&next).disputes.waivers, Vec::new());
    // The tag left the stored finding: no later run reads a key in it.
    let stored = &item_of(&next).review.as_ref().unwrap().findings[0];
    assert_eq!(
        stored.text,
        "the commit removed `drop(guard)`. The lock leaks."
    );

    // The Worker disputes it again and the user drops it again: the known result at the same
    // commit passes, the new ruling kept.
    let disputed = format!("Dispute R1: `drop(guard)` moved to line 16.\nFIXED: {FIXED_SHA}");
    let asked = apply_at(&resumed_fix(next), &inbox, &ended(&disputed)).unwrap();
    let card = asked.asked[0].clone();
    let asking = asked.state.unwrap();
    let (doc_id, drop) = answer_to(&asking, &card, "Worker is right: drop this finding");
    let dropped_again = taken_patch(&asking, &inbox, &doc_id, &drop);
    let known = match dropped_again.work.as_slice() {
        [
            Work::RunReview {
                known: Some(known), ..
            },
        ] => known.clone(),
        other => panic!("the review at the same commit: {other:?}"),
    };
    let passed = apply_at(
        &dropped_again.state.unwrap(),
        &inbox,
        &reviewed(FIXED_SHA, known),
    )
    .unwrap();
    let after = passed.state.unwrap();
    assert_eq!(lines_of(&after, ITEM, "review round 3 sent"), 0);
    assert_eq!(item_of(&after).disputes.waivers.len(), 1);
}

/// Issue #80: the state whose user dropped R1 (found at [`SHA`]), its review now running at
/// the Worker's next commit [`FIXED_SHA`], and that run's read of the waiver (the code at its
/// place as it was, so it moved to [`FIXED_SHA`]).
fn dropped_then_new_commit() -> (
    HudState,
    BTreeMap<InboxId, InboxDoc>,
    Vec<crate::domain::dispute::Waiver>,
) {
    let (asking, inbox, card) = disputing();
    let (doc_id, drop) = answer_to(&asking, &card, "Worker is right: drop this finding");
    let mut dropped = taken_patch(&asking, &inbox, &doc_id, &drop).state.unwrap();
    let item = dropped.items.get_mut(&item_id(ITEM)).unwrap();
    item.next = Some(review::running(FIXED_SHA));
    let read = item
        .disputes
        .waivers
        .iter()
        .map(|waiver| waiver.moved_to(FIXED_SHA, waiver.finding.line))
        .collect();
    (dropped, inbox, read)
}

/// Issue #80: a dropped finding does not come back after a new commit that does not change its
/// subject. The reviewer raises it again at another line of the file and names the ruling: it
/// does not block, and the review passes.
#[test]
fn a_dropped_finding_does_not_come_back_after_a_new_commit() {
    let (dropped, inbox, read) = dropped_then_new_commit();
    let again = Finding::new(
        Severity::Critical,
        "src/a.rs",
        30,
        "the lock leaks. Decided W1.",
    );
    let outcome = super::result(
        START,
        WorkOutcome::Reviewed {
            item: item_id(ITEM),
            sha: FIXED_SHA.to_owned(),
            result: by_claude(vec![again]),
            waivers: Some(read),
        },
    );

    let patch = apply_at(&dropped, &inbox, &outcome).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review round 2 sent"), 0);
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 4b5c6d7 (claude)"),
        1
    );
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "review holds to your decision W1: Critical src/a.rs:30 the lock leaks."
        ),
        1
    );
    assert_eq!(item_of(&next).disputes.waivers.len(), 1);
}

/// Issue #80: a risk that the approved plan decided is not a blocking finding: the reviewer
/// reads the user's decisions, and its finding that names one does not block.
#[test]
fn a_risk_the_plan_decided_is_not_a_blocking_finding() {
    let (mut state, inbox) = reviewing(&[claude()]);
    state.items.get_mut(&item_id(ITEM)).unwrap().plan = Some(
        serde_json::from_value(json!({
            "text": "## Outcome\nIt deploys.",
            "approved": "user",
            "decisions": [{"question": "Who confirms the production value?",
                           "answer": "A person, before the merge"}]
        }))
        .unwrap(),
    );
    let risk = Finding::new(
        Severity::Important,
        "deploy.ts",
        8,
        "Nothing checks the production value before the merge. Decided D2.",
    );

    let patch = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![risk]))).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review round 1 sent"), 0);
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 3f9a2c1 (claude)"),
        1
    );
}

/// Issue #80: the reviewer's decisions read the Item's taken answer to its rating Question as
/// the rating asked it, and leave out another card of the Item and an answer not taken yet.
#[test]
fn the_decisions_read_the_taken_rating_answers() {
    let (mut state, mut inbox) = reviewing(&[claude()]);
    let asked = |question: &str| -> Question {
        serde_json::from_value(json!({"kind": "choice", "item": ITEM, "question": question,
            "recommended": "Name", "evidence": "e", "options": ["Name", "Date"],
            "askedAt": NOW}))
        .unwrap()
    };
    let rating_question = |question: &str| {
        serde_json::from_value(json!({"question": question, "options": ["Name", "Date"],
            "recommended": 0, "why": "w", "evidence": "e"}))
        .unwrap()
    };
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().questions = vec![
        rating_question("Which column first?"),
        rating_question("Which order?"),
    ];
    for (k, question) in ["Which column first?", "Which order?", "Is the lock right?"]
        .into_iter()
        .enumerate()
    {
        state
            .questions
            .insert(qid(&format!("{ITEM}-r{k}")), asked(question));
    }
    let answer = |k: usize, text: &str, done: Option<&str>| -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "answer", "question": format!("{ITEM}-r{k}"), "questionAskedAt": NOW,
            "answer": text, "attachments": [], "at": NOW, "doneAt": done, "note": null
        }))
        .unwrap()
    };
    inbox.insert(id("1793534400400-answer-a"), answer(0, "Date", Some(NOW)));
    inbox.insert(id("1793534400401-answer-b"), answer(1, "Down", None));
    inbox.insert(id("1793534400402-answer-c"), answer(2, "Yes", Some(NOW)));

    let decided = crate::domain::review_decisions::of_item(&state, &inbox, &item_id(ITEM));

    assert_eq!(
        decided,
        vec![crate::domain::review_decisions::Decision {
            source: crate::domain::review_decisions::Source::Rating,
            question: "Which column first?".to_owned(),
            answer: "Date".to_owned(),
        }]
    );
}

/// Issue #140: the Review step failed on a blocking finding after its rounds, and the user
/// answered Skip this step on the failure card. That answer is a ruling on the finding: it
/// stays on the Item as a dropped one, and the reviewers read it with a key.
#[test]
fn skipping_a_failed_review_keeps_its_finding_as_a_ruling() {
    use crate::domain::review_decisions::{of_item, reviewer_data};
    use crate::domain::rules::if_fails::is_fail_card;
    let (state, mut inbox) = running_reviewed(&[claude()]);
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"ifFails": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let reviewing = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let mut spent = no_escalation(reviewing);
    let item = spent.items.get_mut(&item_id(ITEM)).unwrap();
    item.add_line(&now(), review::round_line(1));
    item.add_line(&now(), review::round_line(2));
    let blocked = apply_at(&spent, &inbox, &reviewed(SHA, by_claude(vec![critical()]))).unwrap();
    let asked = blocked.state.clone().unwrap();
    let [card] = blocked.asked.as_slice() else {
        panic!("the failure card: {:?}", blocked.asked);
    };
    assert!(is_fail_card(card, &asked.questions[card]));

    let (doc_id, skip) = answer_to(&asked, card, "Skip this step");
    let skipped = taken_patch(&asked, &inbox, &doc_id, &skip).state.unwrap();

    let waivers = &item_of(&skipped).disputes.waivers;
    assert_eq!(waivers.len(), 1, "{waivers:?}");
    assert_eq!(waivers[0].finding.summary(), critical().summary());
    assert_eq!(waivers[0].sha, SHA);
    assert!(waivers[0].skipped);
    let data = reviewer_data(&of_item(&skipped, &inbox, &item_id(ITEM)), waivers);
    assert!(
        data.contains(
            "- [W1] The user skipped the Review step with this finding open and went on: \
             Critical src/a.rs:12 the lock leaks."
        ),
        "{data}"
    );
}

/// Issue #140: the wider scope that the user accepted, as a reviewer's finding names it.
const WIDER_SCOPE: &str = "The change also renames src/b.rs, which the plan did not list.";

/// Issue #140: the user's message to the agent ("Message the agent") is the user's own decision:
/// the reviewers read it with a key, and a finding that names it does not block.
#[test]
fn a_scope_the_users_message_accepted_is_not_a_blocking_finding() {
    use crate::domain::review_decisions::{of_item, reviewer_data};
    let (state, mut inbox) = reviewing(&[claude()]);
    let message = |item: &str, text: &str| -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "message", "item": item, "text": text, "attachments": [],
            "at": NOW, "doneAt": NOW, "note": null
        }))
        .unwrap()
    };
    inbox.insert(
        id("1793534400400-message-a"),
        message(ITEM, "I accepted the wider scope during QA round 2."),
    );
    inbox.insert(
        id("1793534400401-message-b"),
        message("acme-demo-16", "Another Item's words."),
    );
    let data = reviewer_data(&of_item(&state, &inbox, &item_id(ITEM)), &[]);
    assert!(
        data.contains(
            "- [D1] The user wrote to the agent: I accepted the wider scope during QA round 2.\n"
        ),
        "{data}"
    );
    assert!(!data.contains("Another Item's words"), "{data}");
    let wider = Finding::new(
        Severity::Important,
        "src/b.rs",
        1,
        &format!("{WIDER_SCOPE} Decided D1."),
    );

    let patch = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![wider]))).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review round 1 sent"), 0);
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 3f9a2c1 (claude)"),
        1
    );
}

/// Issue #140: the section of the agent's PR text that records where the change differs from
/// the approved plan is the record of the scope changes the user approved: the reviewers read
/// it with a key, and a finding that names it does not block.
#[test]
fn a_scope_change_the_pr_text_records_is_not_a_blocking_finding() {
    use crate::domain::review_decisions::{of_item, reviewer_data};
    let (state, inbox) = running_reviewed(&[claude()]);
    let ready = ended(&format!(
        "Title: Sort the list\n\nIt sorts by name.\n\n## Where this differs from the approved \
         plan\n- src/b.rs: renamed too, as the user accepted in QA round 2.\n\n## Testing\n\
         Ran it.\nREADY: {SHA}"
    ));
    let state = apply_at(&state, &inbox, &ready).unwrap().state.unwrap();
    let data = reviewer_data(&of_item(&state, &inbox, &item_id(ITEM)), &[]);
    assert!(
        data.contains(
            "- [D1] The agent's PR text records where the change differs from the approved \
             plan, as the user approved it (\"Where this differs from the approved plan\"):\n  \
             - src/b.rs: renamed too, as the user accepted in QA round 2.\n"
        ),
        "{data}"
    );
    assert!(!data.contains("Ran it."), "{data}");
    let wider = Finding::new(
        Severity::Important,
        "src/b.rs",
        1,
        &format!("{WIDER_SCOPE} Decided D1."),
    );

    let patch = apply_at(&state, &inbox, &reviewed(SHA, by_claude(vec![wider]))).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "review round 1 sent"), 0);
    assert_eq!(
        lines_of(&next, ITEM, "review passed at 3f9a2c1 (claude)"),
        1
    );
}

/// Issue #143: a Worker in the Review step asks a free-text `QUESTION:`. The user's answer
/// reaches it as a Relay (one stop and one resume carrying it) and the history says so.
#[test]
fn an_answer_to_a_question_asked_in_the_review_step_is_relayed_with_its_line() {
    let (asked, inbox, doc_id) = answered_in_review();

    // The answer's tail read: the same ended turn, the session idle.
    let relayed = apply_at(&asked, &inbox, &ended(FOOTER)).unwrap();

    assert!(
        matches!(resume_of(&relayed), Some(Work::Resume { docs, .. }) if *docs == [doc_id.clone()]),
        "a relay carries the answer: {:?}",
        relayed.work
    );
    let next = relayed.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Working);
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "answered: Rewrite it without utils.html. (sent to gh-15)"
        ),
        1
    );
}

/// Issue #143: the answer's resume landed, but the session ran no turn: its row reads ended
/// (a `done` row, or the stopped one its sessionId still names) over the text acted on. Past
/// the resume's bound the Item is blocked with the "no new turn" line, never a silent WORKING,
/// and a `retry` sends the answer again.
#[test]
fn an_answers_resume_that_ran_no_turn_on_an_ended_row_blocks_and_retry_sends_it_again() {
    let (asked, inbox, doc_id) = answered_in_review();
    let relayed = apply_at(&asked, &inbox, &ended(FOOTER)).unwrap();
    let mut inbox = inbox;
    inbox.extend(relayed.inbox.clone());
    let landed = apply_at(
        &relayed.state.unwrap(),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let read_at = |when: &str| {
        in_context(&at(when), &[], |ctx| {
            apply(&landed, &inbox, &ended(FOOTER), ctx)
        })
    };

    assert_eq!(
        read_at("2026-11-01T12:01:59.000Z"),
        None,
        "inside the bound it waits"
    );
    let patch = read_at("2026-11-01T12:02:00.000Z").expect("past the bound: a block");

    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.next.as_deref(), Some(crate::domain::item::NO_NEW_TURN));
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);
    assert_eq!(
        lines_of(&next, ITEM, "gh-15: no new turn 2 minutes after its resume"),
        1
    );
    let (retry_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&next, &inbox, &retry_id, &retry);
    assert!(
        matches!(resume_of(&again), Some(Work::Resume { docs, .. }) if *docs == [doc_id]),
        "{:?}",
        again.work
    );
}

/// Issue #143: the answer's resume ran a turn (its row read busy), and that turn ended on the
/// same text as the turn before it: the Worker asked its question again. The new turn is acted
/// on (the question asked again, the Worker waits on the user), never left WORKING with the
/// session idle and every later answer or message queued for a turn that already ended.
#[test]
fn an_answers_resume_whose_turn_repeats_the_question_asks_it_again() {
    let (asked, inbox, _) = answered_in_review();
    let relayed = apply_at(&asked, &inbox, &ended(FOOTER)).unwrap();
    let mut inbox = inbox;
    inbox.extend(relayed.inbox.clone());
    let landed = apply_at(
        &relayed.state.unwrap(),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let busy = worker_result(
        ITEM,
        WorkerEvent::Row {
            row: Some(row_of("working", Some("busy"), None)),
            tail: None,
            needs: None,
        },
    );
    let runs = apply_at(&landed, &inbox, &busy).unwrap().state.unwrap();
    assert!(
        worker_of(&runs, ITEM)
            .resume_turn
            .as_ref()
            .is_some_and(|turn| turn.working)
    );

    for row in [row_of("idle", Some("idle"), None), ended_row()] {
        let patch =
            apply_at(&runs, &inbox, &polled(row, FOOTER, None)).expect("the new turn is acted on");

        assert_eq!(patch.asked.len(), 1, "{:?}", patch.work);
        let next = patch.state.unwrap();
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
        assert_eq!(worker_of(&next, ITEM).resume_turn, None);
    }
}

/// Issue #143: an answer to the Worker's question that has to wait for the Worker's turn to end
/// (the Worker works again) writes its history line when it is taken, once: the history shows
/// the answer waits to be sent, never a last line "asked: …".
#[test]
fn an_answer_that_waits_for_the_workers_turn_writes_its_line_once() {
    let (state, inbox) = reviewing(&[claude()]);
    let asked = apply_at(&state, &inbox, &ended(FOOTER)).unwrap();
    let qid = asked.asked[0].clone();
    let mut asked = asked.state.unwrap();
    asked
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let (doc_id, answer) = answer_to(&asked, &qid, "Rewrite it without utils.html.");
    let line = "answered: Rewrite it without utils.html. (waits for gh-15's turn to end)";

    let taken = taken_patch(&asked, &inbox, &doc_id, &answer);

    assert!(taken.inbox.is_empty(), "the answer stays queued");
    let next = taken.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, line), 1);
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some("waits for gh-15's turn to end")
    );
    let mut queued = inbox.clone();
    queued.insert(doc_id.clone(), answer.clone());
    let again = in_context(&now(), &[], |ctx| {
        take(&next, &queued, &doc_id, &answer, ctx, BoardCommit::Landed)
    });
    assert!(again.is_none(), "taken again: nothing new, {again:?}");
}

/// Issue #143: the answer's first step is a tail read of the ended Worker, and that read finds
/// the Worker busy (its turn runs again). The answer waits for that turn to end, and its
/// history line says so, once: not only a later take of the answer writes it.
#[test]
fn an_answer_whose_tail_read_finds_the_worker_busy_writes_its_waits_line_once() {
    let (asked, inbox, _) = answered_in_review();
    let line = "answered: Rewrite it without utils.html. (waits for gh-15's turn to end)";
    let busy = worker_result(
        ITEM,
        WorkerEvent::Row {
            row: Some(row_of("working", Some("busy"), None)),
            tail: None,
            needs: None,
        },
    );

    let patch = apply_at(&asked, &inbox, &busy).expect("the busy read is acted on");

    assert!(patch.inbox.is_empty(), "the answer stays queued");
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, line), 1);
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Working);
    // Read again, still busy: nothing new is written.
    let again = apply_at(&next, &inbox, &busy)
        .and_then(|patch| patch.state)
        .unwrap_or(next);
    assert_eq!(lines_of(&again, ITEM, line), 1);
}

/// The Worker's free-text question of issue #143.
const FOOTER: &str =
    "QUESTION: Do I keep the footer code as it is, or rewrite it without utils.html?";

/// acme-demo-15's Worker in the Review step (its review runs at [`SHA`]) asked [`FOOTER`],
/// and the user's answer to it taken (its tail read asked): the state, the inbox with the
/// answer, and the answer's id.
fn answered_in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>, InboxId) {
    let (state, inbox) = reviewing(&[claude()]);
    let asked = apply_at(&state, &inbox, &ended(FOOTER)).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    assert_eq!(item_of(&asked).step, Some(FlowStep::Review));
    assert_eq!(worker_of(&asked, ITEM).state, WorkerState::Blocked);
    let (doc_id, answer) = answer_to(&asked, &qid, "Rewrite it without utils.html.");
    let taken = taken_patch(&asked, &inbox, &doc_id, &answer);
    assert_eq!(
        taken.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
    let mut inbox = inbox;
    inbox.insert(doc_id.clone(), answer);
    (taken.state.unwrap_or(asked), inbox, doc_id)
}

/// The Resume a patch's work makes, after its Stop or alone.
fn resume_of(patch: &Patch) -> Option<&Work> {
    patch.work.iter().find_map(|work| match work {
        Work::Stop { then, .. } => then.as_deref(),
        Work::Resume { .. } => Some(work),
        _ => None,
    })
}
