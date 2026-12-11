//! Review desk Task 18a: take over. TAKE OVER on a trusted bot's Review card stores the take
//! over at the head its change facts were read at and reads the PR; that read starts a Worker on
//! the bot's own branch, pinned to that head, told to make the checks pass. The item stays in
//! the Reviews batch and claims nothing; a teammate's PR, a bot's with a person's commit and a
//! fork's head are never taken over.

use super::*;

use crate::domain::flow_step::BuiltInStep;
use crate::domain::item::Item;
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::pr_facts::{FailingCheck, PrRead, fetched_at};
use crate::domain::review_card::card_id;
use crate::domain::review_items::{RequestedReview, ReviewStart};
use crate::domain::routing::{Effort, ModelClass, Tier};
use crate::domain::rules::in_context_guarded;
use crate::domain::take_over::{
    HEAD_IN_A_FORK, HEAD_MOVED, HEAD_MOVED_LEFT, HEAD_MOVED_NOT_PUSHED, READS_THE_PR,
    TAKE_OVER_REFUSED, WORKER_TASK,
};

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
        kept: false,
        by_rule: false,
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

/// The Worker starts `work` hands out, at once or after the stop of the Worker that ran: each
/// one's kind.
fn branch_starts(work: &[Work]) -> Vec<StartKind> {
    work.iter()
        .map(|work| match work {
            Work::Stop {
                then: Some(then), ..
            } => then.as_ref(),
            work => work,
        })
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

/// `inbox` with acme/api's Review request flow running its Implement step on `step` and the
/// repository's highest model at `ceiling`.
fn implement_on(inbox: &mut BTreeMap<InboxId, InboxDoc>, step: &str, ceiling: &str) {
    let flows: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/api",
        "layer": {"flows": {"review-request": {"steps": {
            "implement": {"model": {"kind": "cell", "step": step}}
        }}}},
        "restores": null, "imported": false, "at": "2026-11-01T09:00:00.000Z",
        "doneAt": "2026-11-01T09:00:00.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793500000000-flows-acme--api"), flows);
    inbox.insert(
        id("1793500000001-settings-api"),
        serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/api",
            "workerCeiling": ceiling, "at": "2026-11-01T09:00:00.000Z",
            "doneAt": "2026-11-01T09:00:00.000Z", "note": null}))
        .unwrap(),
    );
}

/// Fix round 1, finding 3: the Implement step's cell is clamped to the bounds only, never to a
/// rated first start's top.
#[test]
fn a_c4_implement_step_runs_the_worker_on_c4() {
    let (state, mut inbox) = carded_from(bot_desk());
    implement_on(&mut inbox, "c4/high", "c4/high");
    let (pressed, inbox) = take_over(&state, &inbox);
    let patch = read_pr(&pressed.state.unwrap(), &inbox, read_at(HEAD));

    let after = patch.state.unwrap();
    let item = item_of(&after);
    let cell = Tier::new(ModelClass::C4, Effort::High);
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, &item.repo);
    assert_eq!(crate::domain::worker::tier_of(item, &bounds), Some(cell));
    let kind = branch_starts(&patch.work).pop().unwrap();
    assert_eq!(
        crate::domain::dispatch::start_cell(item, &kind, &bounds),
        Some(cell)
    );
}

/// Fix round 1, finding 2(a): a start held for a free place keeps its Worker waiting; the
/// `retry` once a place freed reads the PR, and that read starts it pinned, with its task.
#[test]
fn a_start_held_for_a_place_starts_pinned_after_the_retry() {
    let (state, inbox) = carded_from(bot_desk());
    let (pressed, inbox) = take_over(&state, &inbox);
    let mut full = pressed.state.unwrap();
    every_slot_taken(&mut full);
    let on_hold = read_pr(&full, &inbox, read_at(HEAD));
    assert!(
        branch_starts(&on_hold.work).is_empty(),
        "{:?}",
        on_hold.work
    );
    let mut blocked = on_hold.state.unwrap();
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some(slot_line().as_str())
    );

    free_the_slot(&mut blocked);
    let (retry_id, retry) = command("retry", Some(REVIEW));
    let retried = taken_patch(&blocked, &inbox, &retry_id, &retry);
    assert!(
        matches!(retried.work.as_slice(), [Work::ReadPr { item, .. }] if item.as_str() == REVIEW),
        "{:?}",
        retried.work
    );
    let waiting = retried.state.unwrap();
    assert_eq!(item_of(&waiting).next.as_deref(), Some(READS_THE_PR));
    let patch = read_pr(&waiting, &inbox, read_at(HEAD));
    let starts = branch_starts(&patch.work);
    let [
        StartKind::Branch {
            head: Some(head),
            text,
            ..
        },
    ] = starts.as_slice()
    else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(head, HEAD);
    assert!(text.starts_with(WORKER_TASK), "{text}");
}

/// Fix round 1, finding 2(b): the executor's head check failed the start: the take over goes
/// with its line, a `retry` starts nothing, and nothing keeps the Reviews batch from its close.
#[test]
fn a_start_the_executor_found_moved_drops_the_take_over() {
    let (patch, inbox) = started_at(HEAD);
    let running = patch.state.unwrap();
    let failed = worker_result(
        REVIEW,
        WorkerEvent::StartFailed {
            reason: HEAD_MOVED.to_owned(),
        },
    );

    let after = apply_at(&running, &inbox, &failed).unwrap().state.unwrap();
    let item = item_of(&after);
    assert!(item.requested_review.as_ref().unwrap().taken_over.is_none());
    assert!(item.history.values().any(|line| line == HEAD_MOVED));
    assert!(item.worker.is_none(), "{:?}", item.worker);
    assert_eq!(item.class, Class::InReview);

    let (retry_id, retry) = command("retry", Some(REVIEW));
    let retried = taken_patch(&after, &inbox, &retry_id, &retry);
    assert!(
        branch_starts(&retried.work).is_empty(),
        "{:?}",
        retried.work
    );
    assert!(
        !retried
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })),
        "{:?}",
        retried.work
    );

    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let closed = taken_patch(
        &after,
        &inbox,
        &id("1793534400500-batch-settings-a"),
        &close,
    );
    assert_eq!(
        closed.state.unwrap().workspace.batches[&first_batch()].state,
        BatchState::Closed
    );
}

/// Fix round 1, finding 2(b): any other failed start keeps the take over and pins the next
/// start: a `retry` reads the PR again, never an escalation's unpinned start.
#[test]
fn a_retry_after_a_failed_start_reads_the_pr_again() {
    let (patch, inbox) = started_at(HEAD);
    let running = patch.state.unwrap();
    let failed = worker_result(
        REVIEW,
        WorkerEvent::StartFailed {
            reason: "the branch did not fetch: no route".to_owned(),
        },
    );
    let after = apply_at(&running, &inbox, &failed).unwrap().state.unwrap();

    let (retry_id, retry) = command("retry", Some(REVIEW));
    let retried = taken_patch(&after, &inbox, &retry_id, &retry);
    assert!(
        matches!(retried.work.as_slice(), [Work::ReadPr { item, .. }] if item.as_str() == REVIEW),
        "{:?}",
        retried.work
    );
    let patch = read_pr(&retried.state.unwrap(), &inbox, read_at(HEAD));
    assert!(
        matches!(branch_starts(&patch.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == HEAD),
        "{:?}",
        patch.work
    );
}

/// Fix round 1, finding 8: between the press and its read the item says it waits for the read;
/// a read that failed leaves that wait, and the next read starts the pinned Worker.
#[test]
fn a_failed_read_after_the_press_waits_for_the_next() {
    let (state, inbox) = carded_from(bot_desk());
    let (pressed, inbox) = take_over(&state, &inbox);
    let waiting = pressed.state.unwrap();
    assert_eq!(item_of(&waiting).next.as_deref(), Some(READS_THE_PR));

    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Err("GitHub did not answer".to_owned()),
    };
    let failed = apply_at(&waiting, &inbox, &result(START, outcome)).unwrap_or_default();
    let after = failed.state.unwrap_or(waiting);
    assert_eq!(branch_starts(&failed.work), Vec::<StartKind>::new());
    assert_eq!(item_of(&after).next.as_deref(), Some(READS_THE_PR));

    let patch = read_pr(&after, &inbox, read_at(HEAD));
    assert!(
        matches!(branch_starts(&patch.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == HEAD),
        "{:?}",
        patch.work
    );
    assert_ne!(
        item_of(patch.state.as_ref().unwrap()).next.as_deref(),
        Some(READS_THE_PR),
        "the start clears the wait"
    );
}

/// The taken-over Worker's start in `state` landed as `gh-482`'s session `session`.
fn landed(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, session: &str) -> HudState {
    let event = WorkerEvent::Started {
        id: format!("fake-{session}"),
        session_id: session.to_owned(),
        host: crate::domain::HostName::new("local").unwrap(),
        port: None,
        name: crate::domain::worker::WorkerName::new("gh-482".to_owned()).unwrap(),
        adopted: false,
        conflict: None,
    };
    apply_at(state, inbox, &worker_result(REVIEW, event))
        .unwrap()
        .state
        .unwrap()
}

/// `gh-482`'s session `session` ended on `BLOCKED:`: what the commit does.
fn blocked_by_its_worker(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    session: &str,
) -> Patch {
    let row = crate::domain::agents::parse_rows(
        &json!([{"id": format!("fake-{session}"), "sessionId": session, "name": "gh-482",
            "kind": "background", "status": "idle", "state": "done", "waitingFor": null}])
        .to_string(),
    )
    .unwrap()
    .rows
    .into_iter()
    .next()
    .unwrap();
    let event = WorkerEvent::Row {
        row: Some(row),
        tail: Some(TranscriptTail {
            found: true,
            last_text: Some("BLOCKED: the lock file does not resolve".to_owned()),
            ended: true,
            ..TranscriptTail::default()
        }),
        needs: None,
    };
    apply_at(state, inbox, &worker_result(REVIEW, event)).unwrap()
}

fn reads_the_pr(work: &[Work]) -> bool {
    work.iter()
        .any(|work| matches!(work, Work::ReadPr { item, .. } if item.as_str() == REVIEW))
}

/// Fix round 2, finding 1: each FAIL of a taken-over Worker escalates on the item's route as
/// for any Item (a read pins the new session), the cell steps up, and the escalations run
/// out: the last FAIL blocks the item and reads nothing.
#[test]
fn a_taken_over_workers_escalations_run_out() {
    let (patch, inbox) = started_at(HEAD);
    let mut state = landed(&patch.state.unwrap(), &inbox, "s0");
    let first = item_of(&state).tier;
    let mut cells = vec![first];
    let mut round = 0;
    loop {
        round += 1;
        assert!(round < 6, "the escalations never run out: {cells:?}");
        let failed = blocked_by_its_worker(&state, &inbox, &format!("s{}", round - 1));
        let after = failed.state.clone().unwrap();
        if !reads_the_pr(&failed.work) {
            assert_eq!(item_of(&after).class, Class::Blocked, "{:?}", failed.work);
            break;
        }
        let read = read_pr(&after, &inbox, read_at(HEAD));
        assert!(
            matches!(branch_starts(&read.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == HEAD),
            "{:?}",
            read.work
        );
        state = landed(&read.state.unwrap(), &inbox, &format!("s{round}"));
        cells.push(item_of(&state).tier);
    }
    assert!(cells.len() >= 2, "at least one escalation: {cells:?}");
    assert!(
        cells.windows(2).all(|pair| pair[1] > pair[0]),
        "each escalation steps the cell up: {cells:?}"
    );
}

/// Fix round 2, finding 2: a start that failed (not a moved head) blocks the item: later reads
/// start nothing; the user's `retry` reads the PR, and that read starts it pinned.
#[test]
fn a_failed_start_waits_for_the_retry() {
    let (patch, inbox) = started_at(HEAD);
    let failed = worker_result(
        REVIEW,
        WorkerEvent::StartFailed {
            reason: "the branch did not fetch: no route".to_owned(),
        },
    );
    let after = apply_at(&patch.state.unwrap(), &inbox, &failed)
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&after).class, Class::Blocked);
    assert!(
        item_of(&after)
            .worker
            .as_ref()
            .is_some_and(|worker| worker.start_unconfirmed),
        "its `--bg` may have run: {:?}",
        item_of(&after).worker
    );

    let once = read_pr(&after, &inbox, read_at(HEAD));
    let after_once = once.state.clone().unwrap_or_else(|| after.clone());
    let twice = read_pr(&after_once, &inbox, read_at(HEAD));
    assert_eq!(branch_starts(&once.work), Vec::<StartKind>::new());
    assert_eq!(branch_starts(&twice.work), Vec::<StartKind>::new());

    let (retry_id, retry) = command("retry", Some(REVIEW));
    let retried = taken_patch(&after, &inbox, &retry_id, &retry);
    assert!(reads_the_pr(&retried.work), "{:?}", retried.work);
    let patch = read_pr(&retried.state.unwrap(), &inbox, read_at(HEAD));
    assert!(
        matches!(branch_starts(&patch.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == HEAD),
        "{:?}",
        patch.work
    );
}

/// Fix round 2, finding 3: a take over dropped at a moved head leaves the review item with no
/// Worker, even one whose session ran.
#[test]
fn a_dropped_take_over_leaves_no_worker() {
    let (patch, inbox) = started_at(HEAD);
    let running = landed(&patch.state.unwrap(), &inbox, "s0");
    let failed = blocked_by_its_worker(&running, &inbox, "s0");
    assert!(reads_the_pr(&failed.work), "{:?}", failed.work);

    let moved = read_pr(&failed.state.unwrap(), &inbox, read_at(NEWER));
    let after = moved.state.unwrap();
    let item = item_of(&after);
    assert!(item.requested_review.as_ref().unwrap().taken_over.is_none());
    assert!(item.worker.is_none(), "{:?}", item.worker);
}

/// `gh-482`'s session `session` ended with `last` as its last message: what the commit does.
fn ended_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    session: &str,
    last: &str,
) -> Patch {
    let row = crate::domain::agents::parse_rows(
        &json!([{"id": format!("fake-{session}"), "sessionId": session, "name": "gh-482",
            "kind": "background", "status": "idle", "state": "done", "waitingFor": null}])
        .to_string(),
    )
    .unwrap()
    .rows
    .into_iter()
    .next()
    .unwrap();
    let event = WorkerEvent::Row {
        row: Some(row),
        tail: Some(TranscriptTail {
            found: true,
            last_text: Some(last.to_owned()),
            ended: true,
            ..TranscriptTail::default()
        }),
        needs: None,
    };
    apply_at(state, inbox, &worker_result(REVIEW, event)).unwrap()
}

// Task 18b: a taken-over PR's fix is pushed to the bot's branch only.

/// The commit Jarvis pushes onto the bot's branch: the Worker's `READY: 4f2c1ab`.
const PUSHED: &str = "4f2c1ab0000000000000000000000000000000ab";
/// A fix round's commit on top of [`PUSHED`].
const FIXED_AT: &str = "5b6c7d8000000000000000000000000000000cd";

/// `inbox` with acme/api's Review request flow's steps set as `steps` says (step key to its
/// settings), in the repository's own layer, where a write others see may be Automatic.
fn review_flow(inbox: &mut BTreeMap<InboxId, InboxDoc>, steps: &Value) {
    let flows: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/api",
        "layer": {"flows": {"review-request": {"steps": steps}}},
        "restores": null, "imported": false, "at": "2026-11-01T09:00:00.000Z",
        "doneAt": "2026-11-01T09:00:00.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1793500000000-flows-acme--api"), flows);
}

/// The taken-over Worker's session `s0` landed, with acme/api's flow set as `steps` says before
/// the take over, so the item's copy of its flow holds it.
fn landed_with(steps: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = bot_desk();
    review_flow(&mut inbox, steps);
    let (state, inbox) = carded_from((state, inbox));
    let (pressed, inbox) = take_over(&state, &inbox);
    let patch = read_pr(&pressed.state.unwrap(), &inbox, read_at(HEAD));
    let running = landed(&patch.state.unwrap(), &inbox, "s0");
    (running, inbox)
}

/// The push of `head` onto the bot's branch landed.
fn push_landed(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, head: &str) -> Patch {
    let outcome = WorkOutcome::Pushed {
        item: item_id(REVIEW),
        outcome: crate::domain::publish::PushOutcome::Pushed {
            branch: BRANCH.to_owned(),
            head: head.to_owned(),
            committed_on: None,
            template: None,
        },
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap()
}

fn pushes(work: &[Work]) -> Vec<(&str, Option<&str>, &str)> {
    work.iter()
        .filter_map(|work| match work {
            Work::Push {
                sha, expect, onto, ..
            } => Some((sha.as_str(), expect.as_deref(), onto.as_str())),
            _ => None,
        })
        .collect()
}

/// Any write on the PR beside the push: its text, a reviewer asked, a reply, a screenshot, a
/// card move, a claim, a new PR or a close and reopen.
fn writes_beside_the_push(work: &Work) -> bool {
    matches!(
        work,
        Work::EditPr { .. }
            | Work::RequestReviews { .. }
            | Work::Reply { .. }
            | Work::PushShots { .. }
            | Work::OpenPr { .. }
            | Work::MoveReview { .. }
            | Work::Claim { .. }
            | Work::StartCi { .. }
    )
}

/// Publish on Automatic: the Worker's `READY:` pushed, and that push landed at [`PUSHED`].
fn first_push_landed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    first_push_landed_with(&json!({"publish": {"decides": "automatic"}}))
}

/// [`first_push_landed`] with acme/api's flow set as `steps` says, Publish among them.
fn first_push_landed_with(steps: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (running, inbox) = landed_with(steps);
    let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");
    assert_eq!(pushes(&ready.work).len(), 1, "{:?}", ready.work);
    let landed = push_landed(&ready.state.unwrap(), &inbox, PUSHED);
    (landed.state.unwrap(), inbox)
}

/// `state` with a fix round open on #482 that the Worker's session `s0` runs: `round`'s text,
/// lease, replies and answered as given.
fn in_a_round(state: &mut HudState, round: crate::domain::fix_round::OpenRound) {
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    item.pr.as_mut().unwrap().open_round = Some(round);
    let worker = item.worker.as_mut().unwrap();
    worker.state = crate::domain::item::WorkerState::Working;
    worker.delivered = true;
    item.class = Class::InReview;
}

fn round_of(lease: Option<&str>) -> crate::domain::fix_round::OpenRound {
    serde_json::from_value(json!({
        "prId": "PR_482", "text": "fix: the checks of PR #482 fail",
        "keys": {"T1": {"id": "THREAD_1", "place": "src/lib.rs:3", "opener": "teammate-a",
            "openerId": "U_A"}},
        "lease": lease, "replies": [], "answered": [["teammate-a", "U_A"]]
    }))
    .unwrap()
}

fn taken_head(state: &HudState) -> String {
    item_of(state)
        .requested_review
        .as_ref()
        .unwrap()
        .taken_over
        .as_ref()
        .unwrap()
        .head
        .clone()
}

#[test]
fn the_push_asks_publish_on_ask_me() {
    let (running, inbox) = landed_with(&json!({"publish": {"decides": "askMe"}}));

    let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");

    assert!(pushes(&ready.work).is_empty(), "{:?}", ready.work);
    assert!(
        ready
            .asked
            .iter()
            .any(|qid| qid.as_str().starts_with("acme-api-482-ask-11-")),
        "{:?}",
        ready.asked
    );
}

#[test]
fn a_fix_rounds_push_on_a_taken_over_pr_asks_on_ask_me() {
    let (running, inbox) = landed_with(&json!({"publish": {"decides": "askMe"}}));
    let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");
    let asked = ready.state.unwrap();
    let card = asked
        .questions
        .keys()
        .find(|qid| qid.as_str().starts_with("acme-api-482-ask-11-"))
        .unwrap()
        .clone();
    let (answer_id, answer) = answer_to(&asked, &card, "Run it");
    let run = taken_patch(&asked, &inbox, &answer_id, &answer);
    assert_eq!(pushes(&run.work).len(), 1, "{:?}", run.work);
    let mut state = push_landed(&run.state.unwrap(), &inbox, PUSHED)
        .state
        .unwrap();
    in_a_round(&mut state, round_of(None));

    // Step 12's card before the round asked for it: its push asks no second card.
    let fixed = ended_with(&state, &inbox, "s0", "FIXED: 5b6c7d8");

    assert_eq!(pushes(&fixed.work).len(), 1, "{:?}", fixed.work);
    assert!(
        !fixed
            .asked
            .iter()
            .any(|qid| qid.as_str().starts_with("acme-api-482-ask-")),
        "{:?}",
        fixed.asked
    );
}

#[test]
fn the_checks_after_the_pr_ask_on_ask_me() {
    let (running, inbox) = landed_with(&json!({"checks": {"decides": "askMe"}}));
    let mut running = running;
    crate::domain::examples::set_up(&mut running, "acme/api", json!({"checks": ["npm test"]}));

    let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");

    assert!(
        !ready
            .work
            .iter()
            .any(|work| matches!(work, Work::RunChecks { .. })),
        "{:?}",
        ready.work
    );
    assert!(
        ready
            .asked
            .iter()
            .any(|qid| qid.as_str().starts_with("acme-api-482-ask-8-")),
        "{:?}",
        ready.asked
    );
}

#[test]
fn the_push_goes_to_the_bots_branch_and_opens_no_pr() {
    let (running, inbox) = landed_with(&json!({"publish": {"decides": "automatic"}}));

    let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");
    assert_eq!(
        pushes(&ready.work),
        [("4f2c1ab", Some(HEAD), BRANCH)],
        "a lease on the head taken over: {:?}",
        ready.work
    );

    let landed = push_landed(&ready.state.unwrap(), &inbox, PUSHED);
    assert!(
        !landed.work.iter().any(writes_beside_the_push),
        "{:?}",
        landed.work
    );
    assert!(reads_the_pr(&landed.work), "{:?}", landed.work);
}

#[test]
fn publish_edits_no_pr_text_and_asks_no_reviewer() {
    let (running, inbox) = landed_with(&json!({"publish": {"decides": "automatic"}}));

    let ready = ended_with(
        &running,
        &inbox,
        "s0",
        "Title: Fix the build\n\nIt fixes the build.\nREADY: 4f2c1ab",
    );
    let landed = push_landed(ready.state.as_ref().unwrap(), &inbox, PUSHED);

    let all: Vec<&Work> = ready.work.iter().chain(&landed.work).collect();
    assert!(
        !all.iter().any(|work| writes_beside_the_push(work)),
        "{all:?}"
    );
}

#[test]
fn a_fix_round_on_a_taken_over_pr_edits_no_pr_text_and_posts_no_reply() {
    let (mut state, inbox) = first_push_landed();
    in_a_round(&mut state, round_of(None));

    let fixed = ended_with(
        &state,
        &inbox,
        "s0",
        "Title: Fix the build\n\nIt fixes the build.\n\nReply T1:\nDone.\n\nFIXED: 5b6c7d8",
    );
    assert_eq!(pushes(&fixed.work).len(), 1, "{:?}", fixed.work);
    let landed = push_landed(fixed.state.as_ref().unwrap(), &inbox, FIXED_AT);

    let all: Vec<&Work> = fixed.work.iter().chain(&landed.work).collect();
    assert!(
        !all.iter().any(|work| writes_beside_the_push(work)),
        "{all:?}"
    );
    assert!(reads_the_pr(&landed.work), "{:?}", landed.work);
}

#[test]
fn a_taken_over_pr_is_never_closed_and_reopened() {
    let (state, inbox) = first_push_landed();
    let read = |state: &HudState| {
        let mut read = read_at(PUSHED);
        if let PrRead::Open(facts) = &mut read {
            facts.checks = super::pr_reads::open_case("no checks yet").checks;
            facts.failing_checks.clear();
            facts.ci_workflows = vec!["pr.yml".to_owned()];
            facts.ci_on_reopen = vec!["pr.yml".to_owned()];
        }
        read_pr(state, &inbox, read)
    };

    let once = read(&state);
    let after = once.state.clone().unwrap_or(state);
    let twice = read(&after);

    let all: Vec<&Work> = once.work.iter().chain(&twice.work).collect();
    assert!(
        !all.iter().any(|work| matches!(work, Work::StartCi { .. })),
        "{all:?}"
    );
    // The reads took the path where any other PR's CI would be started.
    let read_twice = twice.state.unwrap_or(after);
    assert!(
        item_of(&read_twice)
            .history
            .values()
            .any(|line| line.starts_with("CI did not start on 4f2c1ab00000")),
        "{:?}",
        item_of(&read_twice).history
    );
}

/// A conflict round on taken-over #482 sent at `sent_at` (the head the follow read) under
/// `way`, as `rules::fixed` builds it.
fn conflict_round(
    sent_at: &str,
    way: crate::domain::repo_settings::ConflictWay,
) -> crate::domain::fix_round::OpenRound {
    let PrRead::Open(facts) = read_of_edited_case("a conflict (DIRTY)", |pr| {
        pr["headRefOid"] = json!(sent_at);
    }) else {
        panic!("an open read");
    };
    let text = crate::domain::follow::fix_text(
        &crate::domain::follow::Fix::Conflict,
        482,
        &facts,
        way,
        crate::domain::fix_round::BaseFetch::NotFetched,
    );
    crate::domain::fix_round::OpenRound::of(
        &crate::domain::follow::Fix::Conflict,
        &facts,
        &text,
        way,
    )
}

#[test]
fn a_conflict_round_on_a_taken_over_pr_pushes_with_a_lease() {
    use crate::domain::repo_settings::ConflictWay;
    for way in [ConflictWay::Rebase, ConflictWay::Merge] {
        let (mut state, inbox) = first_push_landed();
        // The round's own lease is the head the follow read, the head before Jarvis's push.
        let round = conflict_round(HEAD, way);
        assert_eq!(
            round.lease.as_deref(),
            (way == ConflictWay::Rebase).then_some(HEAD)
        );
        in_a_round(&mut state, round);

        let fixed = ended_with(&state, &inbox, "s0", "FIXED: 5b6c7d8");

        assert_eq!(
            pushes(&fixed.work),
            [("5b6c7d8", Some(PUSHED), BRANCH)],
            "{way:?}: {:?}",
            fixed.work
        );
    }
}

#[test]
fn a_head_in_a_fork_is_not_pushed() {
    let (mut running, inbox) = landed_with(&json!({"publish": {"decides": "automatic"}}));
    let pr = running
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.fork = true;
    pr.head_repo = Some(crate::domain::RepoName::new("someone/api").unwrap());

    let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");

    assert!(pushes(&ready.work).is_empty(), "{:?}", ready.work);
    assert_eq!(item_of(ready.state.as_ref().unwrap()).class, Class::Blocked);
}

/// The carry of Task 18a: Jarvis's own push moves the pinned head with it, so a later start
/// of the take over is pinned at that push; a push by someone else after it still drops it.
#[test]
fn the_take_over_follows_its_own_push() {
    let (state, inbox) = first_push_landed();
    assert_eq!(taken_head(&state), PUSHED);

    // Its Worker failed after the push; the user's `retry` starts the take over again.
    let mut failed = state;
    let item = failed.items.get_mut(&item_id(REVIEW)).unwrap();
    item.worker.as_mut().unwrap().state = crate::domain::item::WorkerState::Failed;
    item.class = Class::Blocked;
    let (retry_id, retry) = command("retry", Some(REVIEW));
    let retried = taken_patch(&failed, &inbox, &retry_id, &retry);
    assert!(reads_the_pr(&retried.work), "{:?}", retried.work);
    let waiting = retried.state.unwrap();
    let again = read_pr(&waiting, &inbox, read_at(PUSHED));
    assert!(
        matches!(branch_starts(&again.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == PUSHED),
        "{:?}",
        again.work
    );

    let moved = read_pr(&waiting, &inbox, read_at(NEWER));
    let after = moved.state.unwrap();
    assert!(
        item_of(&after)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_none()
    );
    assert!(
        item_of(&after)
            .history
            .values()
            .any(|line| line == HEAD_MOVED)
    );
}

/// After its own push the head holds a commit that is not the bot's: the item is still a
/// taken-over one, and a read of that head asks no Review card of it.
#[test]
fn the_take_over_stays_taken_over_after_its_own_push() {
    let (state, inbox) = first_push_landed();

    let read = read_pr(&state, &inbox, read_at(PUSHED));
    let after = read.state.unwrap_or(state);

    assert!(
        item_of(&after)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_some()
    );
    assert!(
        !read
            .asked
            .iter()
            .any(|qid| qid.as_str().starts_with("review-")),
        "no Review card: {:?}",
        read.asked
    );
}

/// A push the lease refused: someone pushed between the take over and Jarvis's push. Nothing
/// is overwritten and the take over is dropped, as at any moved head.
#[test]
fn a_push_the_lease_refused_drops_the_take_over() {
    let (mut state, inbox) = first_push_landed();
    in_a_round(&mut state, round_of(None));
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    item.granted_steps
        .extend([BuiltInStep::Checks, BuiltInStep::Publish]);
    let ready = ended_with(&state, &inbox, "s0", "FIXED: 5b6c7d8");
    assert_eq!(pushes(&ready.work).len(), 1, "{:?}", ready.work);
    let outcome = WorkOutcome::Pushed {
        item: item_id(REVIEW),
        outcome: crate::domain::publish::PushOutcome::Refused {
            branch: BRANCH.to_owned(),
            reason: "[rejected] (stale info)".to_owned(),
        },
    };

    let refused = apply_at(
        ready.state.as_ref().unwrap(),
        &inbox,
        &result(START, outcome),
    )
    .unwrap();

    let after = refused.state.unwrap();
    let item = item_of(&after);
    assert!(item.requested_review.as_ref().unwrap().taken_over.is_none());
    assert!(
        item.history
            .values()
            .any(|line| line == HEAD_MOVED_NOT_PUSHED)
    );
    assert!(item.worker.is_none(), "{:?}", item.worker);
    // A plain review item again: no grant to push, no Ask me card, no round to answer.
    assert!(item.granted_steps.is_empty(), "{:?}", item.granted_steps);
    assert!(item.step_ask.is_none(), "{:?}", item.step_ask);
    assert!(item.pr.as_ref().unwrap().open_round.is_none());
    assert!(
        !refused
            .work
            .iter()
            .any(|work| matches!(work, Work::FetchBase { .. } | Work::Push { .. })),
        "{:?}",
        refused.work
    );
}

/// A fix round that needs a new session on a taken-over PR starts it pinned at the head Jarvis
/// last pushed, so the executor's head check guards it as it guards the take over's start.
#[test]
fn a_fix_rounds_new_session_starts_pinned() {
    let (mut state, inbox) = first_push_landed_with(&json!({
        "publish": {"decides": "automatic"},
        "follow": {"decides": "automatic"}
    }));
    state.items.get_mut(&item_id(REVIEW)).unwrap().worker = None;
    let mut read = read_at(PUSHED);
    if let PrRead::Open(facts) = &mut read {
        for check in &mut facts.failing_checks {
            check.log = Some(Ok("error: it does not build".to_owned()));
        }
        facts.failing = facts
            .failing_checks
            .iter()
            .map(|check| check.name.clone())
            .collect();
    }

    let patch = read_pr(&state, &inbox, read);

    let starts = branch_starts(&patch.work);
    let [
        StartKind::Branch {
            head: Some(head),
            take_over: false,
            ..
        },
    ] = starts.as_slice()
    else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(head, PUSHED);
}

/// Fix round 1, decision A: the Review request flow follows a taken-over PR up to its merge by
/// default (its checks and conflict fixes); a review item that is not taken over stays at its
/// merge only, whatever the flow says.
#[test]
fn a_take_over_follows_its_pr_by_default_and_a_review_item_merges_only() {
    use crate::domain::repo_settings::OtherPrs;
    let (state, inbox) = first_push_landed();
    let item = item_of(&state);
    let flow = crate::domain::flow::of_item(&state, &inbox, item);
    assert_eq!(
        crate::domain::review_items::other_prs(&state, item, &flow),
        OtherPrs::Follow
    );

    let mut plain = item.clone();
    plain.requested_review.as_mut().unwrap().taken_over = None;
    assert_eq!(
        crate::domain::review_items::other_prs(&state, &plain, &flow),
        OtherPrs::MergeOnly
    );
}

/// Fix round 1, decision C: If it fails' Skip on step 8 of a taken-over PR pushes the commit
/// the checks failed on (the user chose it), with the lease, and asks Publish on Ask me.
#[test]
fn a_skipped_checks_step_on_a_taken_over_pr_pushes_with_the_lease() {
    let skipped = |publish: &str| {
        let (mut running, inbox) = landed_with(&json!({
            "checks": {"ifFails": "skip"}, "publish": {"decides": publish}
        }));
        crate::domain::examples::set_up(&mut running, "acme/api", json!({"checks": ["npm test"]}));
        let ready = ended_with(&running, &inbox, "s0", "Done.\nREADY: 4f2c1ab");
        assert!(
            ready
                .work
                .iter()
                .any(|work| matches!(work, Work::RunChecks { .. })),
            "{:?}",
            ready.work
        );
        let mut checking = ready.state.unwrap();
        let item = checking.items.get_mut(&item_id(REVIEW)).unwrap();
        // No escalation left: the fail goes to If it fails.
        item.route = None;
        for round in 1..4 {
            item.add_line(&now(), format!("check failed: npm test (round {round})"));
        }
        let outcome = WorkOutcome::ChecksRan {
            item: item_id(REVIEW),
            sha: "4f2c1ab".to_owned(),
            result: crate::domain::checks::ChecksResult::Failed {
                command: "npm test".to_owned(),
                code: Some(1),
                tail: "boom".to_owned(),
            },
            ignored: None,
            changed: None,
        };
        apply_at(&checking, &inbox, &result(START, outcome)).unwrap()
    };

    let pushed = skipped("automatic");
    assert_eq!(
        pushes(&pushed.work),
        [("4f2c1ab", Some(HEAD), BRANCH)],
        "{:?}",
        pushed.work
    );

    let held = skipped("askMe");
    assert!(pushes(&held.work).is_empty(), "{:?}", held.work);
    assert!(
        held.asked
            .iter()
            .any(|qid| qid.as_str().starts_with("acme-api-482-ask-11-")),
        "{:?}",
        held.asked
    );
}

/// Fix round 1, finding 2: a read of a running take over at a head that is neither the one
/// taken over nor Jarvis's own push is someone else's push: the take over ends there, its
/// Worker stopped, before the follow could send a round onto their commit.
#[test]
fn a_read_at_a_foreign_head_drops_the_take_over() {
    let (mut state, inbox) = first_push_landed();
    in_a_round(&mut state, round_of(None));
    state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .granted_steps
        .extend([BuiltInStep::Checks, BuiltInStep::Publish]);

    let moved = read_pr(&state, &inbox, read_at(NEWER));

    assert!(
        moved
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. })),
        "{:?}",
        moved.work
    );
    assert!(
        !moved.work.iter().any(|work| matches!(
            work,
            Work::Resume { .. } | Work::Dispatch { .. } | Work::Push { .. }
        )),
        "{:?}",
        moved.work
    );
    let after = moved.state.unwrap();
    let item = item_of(&after);
    assert!(item.requested_review.as_ref().unwrap().taken_over.is_none());
    assert!(item.history.values().any(|line| line == HEAD_MOVED_LEFT));
    // A plain review item again: no round to answer, no card, no grant to push.
    assert!(item.pr.as_ref().unwrap().open_round.is_none());
    assert!(item.step_ask.is_none(), "{:?}", item.step_ask);
    assert!(item.granted_steps.is_empty(), "{:?}", item.granted_steps);
}

/// Fix round 1, finding 2: a read that left before Jarvis's own push landed shows the head
/// before the push: it is no foreign push, and nothing reads it.
#[test]
fn a_read_from_before_its_own_push_keeps_the_take_over() {
    let (state, inbox) = first_push_landed();

    let from_before = read_pr(&state, &inbox, read_at(HEAD));

    assert_eq!(from_before, Patch::default(), "nothing reads it");
    assert_eq!(taken_head(&state), PUSHED);
}

/// Fix round 1, finding 4: the user's message on a taken-over PR starts its new Worker pinned
/// at the head Jarvis last knew, so the executor's head check guards it too.
#[test]
fn a_message_on_a_taken_over_pr_starts_pinned() {
    let (mut state, mut inbox) = first_push_landed();
    // The Reviews batch's Start was answered, as before any take over.
    let mut start: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-start.json"
    ))
    .unwrap();
    start["askedAt"] = json!(NOW);
    start["batch"] = json!("b1");
    let start: Question = serde_json::from_value(start).unwrap();
    inbox.insert(
        id("1793534400101-answer-g"),
        taken_answer("b1-1", &start, "Start"),
    );
    state.questions.insert(qid("b1-1"), start);
    // A session that ran on the ceiling card's grant is never resumed: a message starts a new
    // Worker on the PR's branch.
    state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .granted = true;
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": REVIEW, "text": "Pin the lock file too.",
        "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&state, &inbox, &id("1793534400400-message-a"), &doc);

    let starts = branch_starts(&patch.work);
    assert!(
        matches!(starts.as_slice(), [StartKind::Branch { head: Some(head), take_over: false, .. }] if head == PUSHED),
        "{:?}",
        patch.work
    );
}

/// Fix round 2, finding 1: once a read showed Jarvis's own push, the head before it is no
/// longer a read in flight: the branch force-pushed back to it is someone else's push.
#[test]
fn a_force_push_back_to_the_old_head_drops_the_take_over() {
    let (state, inbox) = first_push_landed();
    let seen = read_pr(&state, &inbox, read_at(PUSHED));
    let seen = seen.state.unwrap_or(state);
    assert!(
        item_of(&seen)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_some()
    );

    let back = read_pr(&seen, &inbox, read_at(HEAD));

    let after = back.state.unwrap();
    let item = item_of(&after);
    assert!(item.requested_review.as_ref().unwrap().taken_over.is_none());
    assert!(item.history.values().any(|line| line == HEAD_MOVED_LEFT));
}

/// Fix round 2, finding 2: while a push is in flight, a read at the commit being pushed left
/// after the push landed on GitHub and before its outcome came: stale. A read at the head the
/// push goes onto still holds, and any other head is someone else's push.
#[test]
fn a_read_while_a_push_is_in_flight_judges_its_head() {
    let (mut state, inbox) = first_push_landed();
    in_a_round(&mut state, round_of(None));
    let pushing = ended_with(&state, &inbox, "s0", "FIXED: 5b6c7d8");
    assert_eq!(pushes(&pushing.work).len(), 1, "{:?}", pushing.work);
    let pushing = pushing.state.unwrap();

    let landed_early = read_pr(&pushing, &inbox, read_at(FIXED_AT));
    assert_eq!(landed_early, Patch::default(), "nothing reads it");

    let onto = read_pr(&pushing, &inbox, read_at(PUSHED));
    let onto = onto.state.unwrap_or_else(|| pushing.clone());
    assert!(
        item_of(&onto)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_some()
    );

    let foreign = read_pr(&pushing, &inbox, read_at(NEWER));
    let after = foreign.state.unwrap();
    assert!(
        item_of(&after)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_none()
    );
    assert!(
        item_of(&after)
            .history
            .values()
            .any(|line| line == HEAD_MOVED_LEFT)
    );
}

/// Fix round 2, finding 3: a push the pause kept goes nowhere once the take over was dropped:
/// Resume hands out no push for a plain review item.
#[test]
fn a_held_push_of_a_dropped_take_over_is_not_sent_at_resume() {
    let (running, inbox) = landed_with(&json!({"publish": {"decides": "automatic"}}));
    let (pause_id, pause) = command("pause", None);
    let paused = taken_patch(&running, &inbox, &pause_id, &pause)
        .state
        .unwrap();
    let ready = ended_with(&paused, &inbox, "s0", "Done.\nREADY: 4f2c1ab");
    assert!(
        pushes(&ready.work).is_empty(),
        "the pause holds it: {:?}",
        ready.work
    );
    let held = ready.state.unwrap();
    assert!(
        held.workspace.paused.as_ref().is_some_and(|paused| paused
            .held
            .iter()
            .any(|work| matches!(work, Work::Push { .. }))),
        "{:?}",
        held.workspace.paused
    );
    let moved = read_pr(&held, &inbox, read_at(NEWER));
    let dropped = moved.state.unwrap();
    assert!(
        item_of(&dropped)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_none()
    );

    let (resume_id, resume) = command("resume", None);
    let resumed = taken_patch(&dropped, &inbox, &resume_id, &resume);

    assert!(pushes(&resumed.work).is_empty(), "{:?}", resumed.work);
}

// Task 18c: the Issue step of a taken-over PR, by its creation option. Its draft is the
// engine's own text, its card is keyed by the item, and no branch makes an Item.

/// The id of the take over's issue draft card.
fn draft_card() -> QuestionId {
    QuestionId::of_take_over_draft(&item_id(REVIEW))
}

/// [`bot_desk`] with the Review request flow's Issue step set to `creation`, taken over: the
/// press's state and the inbox.
fn taken_with(creation: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = bot_desk();
    review_flow(
        &mut inbox,
        &json!({"issue": {"options": {"kind": "issue", "creation": creation}}}),
    );
    let (state, inbox) = carded_from((state, inbox));
    let (pressed, inbox) = take_over(&state, &inbox);
    (pressed.state.unwrap(), inbox)
}

/// [`taken_with`] and the press's read at [`HEAD`] applied: the read's patch and the inbox.
fn read_with(creation: &str) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = taken_with(creation);
    (read_pr(&state, &inbox, read_at(HEAD)), inbox)
}

fn creates(work: &[Work]) -> Vec<(&str, &str, &str)> {
    work.iter()
        .filter_map(|work| match work {
            Work::CreateTakeOverIssue {
                item, title, body, ..
            } => Some((item.as_str(), title.as_str(), body.as_str())),
            _ => None,
        })
        .collect()
}

/// The user's answer on the take over's draft card: Create (`create`) or not, its title as
/// drafted. The answer's patch and the inbox with it.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    create: bool,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let Question::Draft {
        request,
        title,
        body,
        done_when,
        ..
    } = &state.questions[&draft_card()]
    else {
        panic!("not a draft card");
    };
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "issueDraft", "request": request.as_str(), "title": title, "body": body,
        "doneWhen": done_when, "create": create, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let doc_id = id("1793534400400-issueDraft-t");
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

/// The take over of #482 in `state`: when it was taken, which a create's outcome names.
fn taken_at(state: &HudState) -> Timestamp {
    item_of(state)
        .requested_review
        .as_ref()
        .unwrap()
        .taken_over
        .as_ref()
        .unwrap()
        .at
        .clone()
}

/// The outcome of the create of the take over in `state`.
fn created_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: Result<crate::domain::github::Opened, String>,
) -> Patch {
    created_for(state, inbox, taken_at(state), outcome)
}

/// The outcome of a create of the take over taken at `taken_at`.
fn created_for(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    taken_at: Timestamp,
    outcome: Result<crate::domain::github::Opened, String>,
) -> Patch {
    let outcome = WorkOutcome::TakeOverIssueCreated {
        item: item_id(REVIEW),
        taken_at,
        repo: RepoName::new("acme/api").unwrap(),
        title: "Bump serde".to_owned(),
        outcome,
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap()
}

fn issue_of(state: &HudState) -> Option<u32> {
    item_of(state)
        .requested_review
        .as_ref()
        .unwrap()
        .taken_over
        .as_ref()
        .unwrap()
        .issue
}

#[test]
fn no_issue_creation_starts_with_no_card() {
    let (read, _) = read_with("noIssue");

    assert_eq!(branch_starts(&read.work).len(), 1, "{:?}", read.work);
    assert!(creates(&read.work).is_empty(), "{:?}", read.work);
    assert!(read.asked.is_empty(), "{:?}", read.asked);
    assert!(!read.state.unwrap().questions.contains_key(&draft_card()));
}

#[test]
fn draft_and_confirm_asks_the_draft_card_first() {
    let (read, inbox) = read_with("draftAndConfirm");

    assert!(branch_starts(&read.work).is_empty(), "{:?}", read.work);
    assert_eq!(read.asked, [draft_card()]);
    let state = read.state.unwrap();
    let Question::Draft {
        item,
        title,
        body,
        done_when,
        repo,
        ..
    } = &state.questions[&draft_card()]
    else {
        panic!("not a draft card");
    };
    assert_eq!(item.as_ref(), Some(&item_id(REVIEW)));
    assert_eq!(repo, "acme/api");
    assert_eq!(title, &item_of(&state).title);
    assert!(
        body.starts_with("Make the checks of PR #482 pass.") && body.contains("test (ubuntu)"),
        "{body}"
    );
    assert_eq!(done_when, &["The checks of PR #482 pass."]);
    assert!(
        !format!("{title}{body}")
            .to_lowercase()
            .contains("dependabot"),
        "no bot named"
    );

    let again = read_pr(&state, &inbox, read_at(HEAD));
    assert!(
        branch_starts(&again.work).is_empty(),
        "the Worker waits for the answer"
    );

    let (answer, inbox) = answered(&state, &inbox, true);
    assert_eq!(creates(&answer.work).len(), 1, "{:?}", answer.work);
    assert!(reads_the_pr(&answer.work), "{:?}", answer.work);
    let after = answer.state.unwrap();
    assert!(!after.questions.contains_key(&draft_card()));

    let start = read_pr(&after, &inbox, read_at(HEAD));
    assert!(
        matches!(branch_starts(&start.work).as_slice(), [StartKind::Branch { head: Some(head), .. }] if head == HEAD),
        "{:?}",
        start.work
    );
    assert!(creates(&start.work).is_empty(), "{:?}", start.work);
}

#[test]
fn not_creating_the_issue_starts_the_worker_with_none() {
    let (read, inbox) = read_with("draftAndConfirm");
    let (answer, inbox) = answered(&read.state.unwrap(), &inbox, false);

    assert!(creates(&answer.work).is_empty(), "{:?}", answer.work);
    let after = answer.state.unwrap();
    assert!(!after.questions.contains_key(&draft_card()));
    let start = read_pr(&after, &inbox, read_at(HEAD));
    assert_eq!(branch_starts(&start.work).len(), 1, "{:?}", start.work);
    assert_eq!(issue_of(&start.state.unwrap()), None);
}

#[test]
fn create_at_once_makes_the_issue_with_no_card() {
    let (read, _) = read_with("createAtOnce");

    assert_eq!(branch_starts(&read.work).len(), 1, "{:?}", read.work);
    assert!(read.asked.is_empty(), "{:?}", read.asked);
    let state = read.state.unwrap();
    assert!(!state.questions.contains_key(&draft_card()));
    let title = item_of(&state).title.clone();
    assert!(
        matches!(creates(&read.work).as_slice(), [(REVIEW, made, body)]
            if *made == title && body.contains("## Done when\n- The checks of PR #482 pass.")),
        "{:?}",
        read.work
    );
}

#[test]
fn the_issue_step_runs_once_per_take_over() {
    let (read, inbox) = read_with("createAtOnce");
    let mut state = read.state.unwrap();
    // A retry or an escalation makes the Worker wait for a read again (`take_over::again`).
    review_mut(&mut state)
        .taken_over
        .as_mut()
        .unwrap()
        .worker_waits = true;

    let again = read_pr(&state, &inbox, read_at(HEAD));

    assert!(creates(&again.work).is_empty(), "{:?}", again.work);
    assert_eq!(branch_starts(&again.work).len(), 1, "{:?}", again.work);
}

#[test]
fn the_drafted_issue_makes_no_new_item() {
    let (read, inbox) = read_with("draftAndConfirm");
    let (answer, inbox) = answered(&read.state.unwrap(), &inbox, true);
    let after = answer.state.unwrap();
    let items = after.items.keys().cloned().collect::<Vec<_>>();

    let created = created_with(
        &after,
        &inbox,
        Ok(crate::domain::github::Opened::Sent {
            id: "I_1".to_owned(),
            number: 91,
        }),
    );

    let state = created.state.unwrap();
    assert_eq!(state.items.keys().cloned().collect::<Vec<_>>(), items);
    assert_eq!(items, [item_id(REVIEW)]);
}

#[test]
fn the_issue_number_lands_in_taken_over_issue() {
    let (read, inbox) = read_with("createAtOnce");

    let created = created_with(
        &read.state.unwrap(),
        &inbox,
        Ok(crate::domain::github::Opened::Sent {
            id: "I_1".to_owned(),
            number: 91,
        }),
    );

    let state = created.state.unwrap();
    assert_eq!(issue_of(&state), Some(91));
    assert!(
        item_of(&state)
            .history
            .values()
            .any(|line| line == "created the issue acme/api#91"),
        "{:?}",
        item_of(&state).history
    );
    assert_eq!(state.items.len(), 1);
}

#[test]
fn a_create_the_write_guard_held_stores_no_number() {
    let (read, inbox) = read_with("createAtOnce");

    let created = created_with(
        &read.state.unwrap(),
        &inbox,
        Ok(crate::domain::github::Opened::Guarded),
    );

    let state = created.state.unwrap();
    assert_eq!(issue_of(&state), None);
    assert!(
        item_of(&state)
            .history
            .values()
            .any(|line| line == "would create the issue \"Bump serde\""),
        "{:?}",
        item_of(&state).history
    );
}

#[test]
fn a_refused_create_writes_why_and_the_worker_goes_on() {
    let (read, inbox) = read_with("createAtOnce");

    let created = created_with(
        &read.state.unwrap(),
        &inbox,
        Err("issues are off in acme/api".to_owned()),
    );

    let state = created.state.unwrap();
    assert_eq!(issue_of(&state), None);
    assert!(
        item_of(&state)
            .history
            .values()
            .any(|line| line == "no issue created: issues are off in acme/api"),
        "{:?}",
        item_of(&state).history
    );
    assert!(created.asked.is_empty(), "{:?}", created.asked);
}

#[test]
fn a_lost_take_over_create_is_never_sent_again() {
    let (read, inbox) = read_with("createAtOnce");
    let state = read.state.unwrap();

    let lost = in_context(&now(), &[], |ctx| {
        crate::domain::issue_draft::lost(&state, &inbox, ctx)
    });

    assert!(creates(&lost.work).is_empty(), "{:?}", lost.work);
    let after = lost.state.unwrap();
    assert!(
        item_of(&after)
            .history
            .values()
            .any(|line| line == crate::domain::issue_draft::TAKE_OVER_LOST_CREATE),
        "{:?}",
        item_of(&after).history
    );
    let twice = in_context(&now(), &[], |ctx| {
        crate::domain::issue_draft::lost(&after, &inbox, ctx)
    });
    assert_eq!(twice, Patch::default(), "the line is written once");
}

#[test]
fn a_dropped_take_over_ends_its_draft_card() {
    let (read, inbox) = read_with("draftAndConfirm");

    let moved = read_pr(&read.state.unwrap(), &inbox, read_at(NEWER));

    let state = moved.state.unwrap();
    assert!(
        item_of(&state)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_none()
    );
    assert!(!state.questions.contains_key(&draft_card()));
}

#[test]
fn the_draft_cards_answer_is_decided_where_the_review_item_is() {
    let (read, inbox) = read_with("draftAndConfirm");
    let state = read.state.unwrap();
    let (answer, _) = answered(&state, &inbox, true);

    assert!(!answer.inbox.is_empty(), "the answer is taken");
    assert!(
        answer
            .inbox
            .values()
            .all(|doc| serde_json::to_value(doc).unwrap()["note"].is_null()),
        "the answer is taken, not noted: {:?}",
        answer.inbox
    );
}

#[test]
fn a_held_create_of_a_dropped_take_over_is_not_sent_at_resume() {
    let (state, inbox) = taken_with("createAtOnce");
    let (pause_id, pause) = command("pause", None);
    let paused = taken_patch(&state, &inbox, &pause_id, &pause)
        .state
        .unwrap();
    let read = read_pr(&paused, &inbox, read_at(HEAD));
    assert!(
        creates(&read.work).is_empty(),
        "the pause holds it: {:?}",
        read.work
    );
    let held = read.state.unwrap();
    let lost = in_context(&now(), &[], |ctx| {
        crate::domain::issue_draft::lost(&held, &inbox, ctx)
    });
    assert_eq!(lost, Patch::default(), "a held create has not left");
    let moved = read_pr(&held, &inbox, read_at(NEWER));
    let dropped = moved.state.unwrap();
    assert!(
        item_of(&dropped)
            .requested_review
            .as_ref()
            .unwrap()
            .taken_over
            .is_none()
    );

    let (resume_id, resume) = command("resume", None);
    let resumed = taken_patch(&dropped, &inbox, &resume_id, &resume);

    assert!(creates(&resumed.work).is_empty(), "{:?}", resumed.work);
}

/// Fix round 1, finding 1: a take over that ends while its draft card is open ends the card;
/// an answer to a card left on an ended or no longer waiting take over creates nothing and
/// starts nothing.
#[test]
fn a_merge_while_the_draft_card_is_open_ends_the_card() {
    let (read, inbox) = read_with("draftAndConfirm");
    let state = read.state.unwrap();
    let merged = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(PrRead::Merged {
            merged_at: None,
            closes: Vec::new(),
        }),
    };

    let after = apply_at(&state, &inbox, &result(START, merged))
        .unwrap()
        .state
        .unwrap();

    assert!(!after.questions.contains_key(&draft_card()));
    assert_eq!(item_of(&after).class, Class::Done, "{:?}", item_of(&after));
}

#[test]
fn a_stale_answer_to_an_ended_take_overs_card_creates_nothing() {
    let (read, inbox) = read_with("draftAndConfirm");
    let mut state = read.state.unwrap();
    let card = state.questions[&draft_card()].clone();
    state.items.get_mut(&item_id(REVIEW)).unwrap().class = Class::Done;

    let (answer, _) = answered(&state, &inbox, true);

    assert!(creates(&answer.work).is_empty(), "{:?}", answer.work);
    assert!(!reads_the_pr(&answer.work), "{:?}", answer.work);
    let after = answer.state.unwrap_or_else(|| state.clone());
    assert_eq!(item_of(&after).class, Class::Done);
    assert!(
        answer
            .inbox
            .values()
            .any(|doc| !serde_json::to_value(doc).unwrap()["note"].is_null()),
        "taken with a note: {:?}",
        answer.inbox
    );
    assert_ne!(
        after.questions.get(&draft_card()),
        Some(&card),
        "the card ends"
    );
}

#[test]
fn an_answer_to_a_card_its_take_over_no_longer_waits_on_creates_nothing() {
    let (read, inbox) = read_with("draftAndConfirm");
    let mut state = read.state.unwrap();
    review_mut(&mut state)
        .taken_over
        .as_mut()
        .unwrap()
        .issue_step = crate::domain::review_items::IssueStep::Ran;

    let (answer, _) = answered(&state, &inbox, true);

    assert!(creates(&answer.work).is_empty(), "{:?}", answer.work);
    assert!(!reads_the_pr(&answer.work), "{:?}", answer.work);
}

/// Fix round 1, finding 2: a create's outcome is bound to the take over that sent it. One of
/// an earlier take over (dropped, then taken over again) writes its line and leaves the new
/// take over's step and number alone.
#[test]
fn an_earlier_take_overs_create_leaves_the_new_take_over_alone() {
    let (read, inbox) = read_with("createAtOnce");
    let mut state = read.state.unwrap();
    let first = taken_at(&state);
    let taken = review_mut(&mut state).taken_over.as_mut().unwrap();
    taken.at = Timestamp::new("2026-11-01T12:30:00.000Z").unwrap();
    taken.issue_step = crate::domain::review_items::IssueStep::Asked;

    let created = created_for(
        &state,
        &inbox,
        first,
        Ok(crate::domain::github::Opened::Sent {
            id: "I_1".to_owned(),
            number: 91,
        }),
    );

    let after = created.state.unwrap();
    let taken = item_of(&after)
        .requested_review
        .as_ref()
        .unwrap()
        .taken_over
        .as_ref()
        .unwrap();
    assert_eq!(taken.issue, None);
    assert_eq!(
        taken.issue_step,
        crate::domain::review_items::IssueStep::Asked
    );
    assert!(
        item_of(&after)
            .history
            .values()
            .any(|line| line == "created the issue acme/api#91 for an earlier take over"),
        "{:?}",
        item_of(&after).history
    );
}

#[test]
fn a_take_overs_create_names_its_take_over() {
    let (read, _) = read_with("createAtOnce");
    let at = taken_at(&read.state.unwrap());

    assert!(
        read.work.iter().any(|work| matches!(work,
            Work::CreateTakeOverIssue { taken_at, .. } if *taken_at == at)),
        "{:?}",
        read.work
    );
}
