//! Task 8 (spec §4, Review Focus 3): the plan reviewer's rounds, the Plan card's answers in a
//! Run's life, the reviews a restart asks again, and every way on of a plan that waits. The
//! card's own rules (user-flow P2 Task 3) are in `plan.rs`.

use super::*;
use crate::domain::plan_card::{PlanReview, is_plan_card};
use crate::domain::plan_review::{NEW_PLANNER, PlanVerdict, REVIEWED_AGAIN, Verdict, revised};
use crate::domain::planner::{PlanApprover, WorkPlan};
use crate::domain::rating::PlanNeed;
use crate::domain::routing::{PlanOutcome, RoutingEvent};
use crate::domain::worker::Role;

pub(super) const ITEM: &str = "acme-demo-15";

fn at_time(text: &str) -> Timestamp {
    at(text)
}

/// The plan of these examples.
pub(super) const PLAN: &str = "1. Add the filter to src/list.ts.\n2. Test it in src/list.test.ts.";

/// acme-demo-15 planned first, its planner running.
pub(super) fn planner_running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let rating = item.rating.as_mut().unwrap();
    rating.plan = PlanNeed::Needed;
    rating.plan_reason = "Two areas change.".to_owned();
    item.worker.as_mut().unwrap().role = Some(Role::Plan);
    (state, inbox)
}

/// The planner's turn that ends on `plan`.
pub(super) fn plan_done(plan: &str) -> String {
    format!("{plan}\nPLAN: done")
}

/// [`planner_running`]'s planner ended on [`PLAN`]: the plan waits for its round 0 review.
pub(super) fn planned() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = planner_running();
    let patch = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(PLAN), None)).unwrap();
    (patch.state.unwrap(), inbox)
}

pub(super) fn verdict(verdict: Verdict, findings: &[&str]) -> PlanVerdict {
    PlanVerdict {
        verdict,
        findings: findings.iter().map(|&f| f.to_owned()).collect(),
        question: if verdict == Verdict::Doubt {
            "Should the filter keep its text across pages?".to_owned()
        } else {
            String::new()
        },
    }
}

/// The reviewer's outcome on round `round` of the plan `text`.
pub(super) fn reviewed(round: u8, text: &str, outcome: Result<PlanVerdict, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::PlanReviewed {
            item: item_id(ITEM),
            round,
            hash: TextHash::of_text(text),
            outcome,
        },
    )
}

pub(super) fn plan_of(state: &HudState) -> &WorkPlan {
    state.items[&item_id(ITEM)].plan.as_ref().unwrap()
}

pub(super) fn plan_events(patch: &Patch) -> Vec<PlanOutcome> {
    patch
        .events
        .iter()
        .filter_map(|line| match &line.event {
            RoutingEvent::Plan { outcome, .. } => Some(*outcome),
            _ => None,
        })
        .collect()
}

/// The Plan card of `state` asked last (id and Question).
pub(super) fn doubt_of(state: &HudState) -> (QuestionId, Question) {
    let found = state
        .questions
        .iter()
        .filter(|(_, question)| is_plan_card(question))
        .max_by_key(|(id, question)| {
            question
                .item()
                .and_then(|item| id.number_of(&crate::domain::plan_card::card_prefix(item)))
        });
    let (id, question) = found.unwrap_or_else(|| panic!("{:?}", state.questions.keys()));
    (id.clone(), question.clone())
}

/// The revise of round `round` landed on the planner, its resume landed, and its new turn
/// ended on `text`: the state, its new plan waiting for round `round`'s review.
pub(super) fn revised_to(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    round: u8,
    was: &str,
    text: &str,
) -> HudState {
    let patch = apply_at(
        state,
        inbox,
        &reviewed(
            round - 1,
            was,
            Ok(verdict(Verdict::Revise, &["Step 2 names no test."])),
        ),
    )
    .unwrap();
    let next = patch.state.unwrap();
    let landed = apply_at(
        &next,
        inbox,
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
    let ended = apply_at(&landed, inbox, &polled(ended_row(), &plan_done(text), None)).unwrap();
    assert_eq!(
        ended.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round
        }]
    );
    ended.state.unwrap()
}

/// Spec §4: a `revise` resumes the planner with the findings (its row stopped, then its session
/// resumed), twice; a third `revise` asks the user the Plan card, its findings the doubt.
#[test]
fn two_revises_then_a_third_asks_the_user() {
    let (state, inbox) = planned();

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(
            0,
            PLAN,
            Ok(verdict(Verdict::Revise, &["Step 2 names no test."])),
        ),
    )
    .unwrap();
    assert_eq!(plan_events(&patch), [PlanOutcome::Revised]);
    let (stopped, then) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15");
    let Some(Work::Resume {
        session_id, text, ..
    }) = then
    else {
        panic!("{then:?}")
    };
    assert_eq!(session_id, "session-acme-demo-15");
    assert!(text.contains("- Step 2 names no test."), "{text}");
    assert!(text.contains("PLAN: done"));
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(
        (worker.state, worker.delivered),
        (WorkerState::Working, true)
    );
    assert_eq!((plan_of(&next).rounds, plan_of(&next).reviewing), (1, None));
    assert_eq!(lines_of(&next, ITEM, &revised(1)), 1);

    let second = revised_to(&state, &inbox, 1, PLAN, "the plan, round 1");
    let third = revised_to(&second, &inbox, 2, "the plan, round 1", "the plan, round 2");
    assert_eq!(plan_of(&third).rounds, 2);

    let patch = apply_at(
        &third,
        &inbox,
        &reviewed(
            2,
            "the plan, round 2",
            Ok(verdict(Verdict::Revise, &["Still no test."])),
        ),
    )
    .unwrap();
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let (_, Question::Plan { card, .. }) = doubt_of(&next) else {
        panic!("a plan card")
    };
    assert_eq!(
        card.review,
        PlanReview::Doubt {
            points: vec!["Still no test.".to_owned()]
        }
    );
    assert_eq!(patch.asked.len(), 1);
}

/// [`planned`]'s plan revised (round 1), the resume to the planner landed at [`NOW`]: the
/// planner `working`, `delivered`, its row not read since.
fn revise_landed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = planned();
    let revising = apply_at(
        &state,
        &inbox,
        &reviewed(
            0,
            PLAN,
            Ok(verdict(Verdict::Revise, &["Step 2 names no test."])),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let landed = apply_at(
        &revising,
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
    (landed, inbox)
}

/// `read` applied to `state` at `at`.
fn applied_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    read: &WorkResult,
    at: &str,
) -> Option<Patch> {
    crate::domain::rules::in_context(&at_time(at), &[], |ctx| apply(state, inbox, read, ctx))
}

/// The P2 try 2 (claude 2.1.328): a revise whose resume shows no new turn (its row
/// `working`/`idle` over the plan acted on, never read `working`) is no silent wait. Inside
/// two minutes it waits (a copy boots so); from two minutes on the Item is blocked with a
/// line that says so, the planner rests with its session, and a `retry` sends the revision
/// again.
#[test]
fn a_revise_that_shows_no_new_turn_blocks_the_item_within_two_minutes() {
    let (landed, inbox) = revise_landed();
    let old_tail = polled(
        row_of("working", Some("idle"), None),
        &plan_done(PLAN),
        None,
    );

    assert_eq!(
        applied_at(&landed, &inbox, &old_tail, "2026-11-01T12:01:59.000Z"),
        None,
        "inside the bound it waits"
    );
    // A new plan under the same row is the resume's turn, past the bound too.
    let new_tail = polled(
        row_of("working", Some("idle"), None),
        &plan_done("the plan, round 1"),
        None,
    );
    let written = applied_at(&landed, &inbox, &new_tail, "2026-11-01T12:02:00.000Z").unwrap();
    assert_eq!(
        written.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 1
        }]
    );
    let patch = applied_at(&landed, &inbox, &old_tail, "2026-11-01T12:02:00.000Z").unwrap();

    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::planner::NO_NEW_TURN)
    );
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "gh-15-plan: no new turn 2 minutes after its resume"
        ),
        1
    );
    let worker = worker_of(&next, ITEM);
    assert_eq!((worker.state, worker.delivered), (WorkerState::Done, false));
    assert!(plan_of(&next).revising.is_some(), "the revision is kept");
    assert!(crate::domain::planner::blocked_by_its_planner_alone(
        &item_id(ITEM),
        item,
        &next.questions,
        &inbox
    ));

    let (retry_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&next, &inbox, &retry_id, &retry);
    let (stopped, then) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15");
    let Some(Work::Resume { text, .. }) = then else {
        panic!("{:?}", patch.work)
    };
    assert!(text.contains("- Step 2 names no test."), "{text}");
}

/// A revise whose new turn was read `working` and then ended on the same plan under a
/// `working`/`idle` row is acted on (`planner::acts_again`): the plan is written again and
/// reviewed, never a silent wait.
#[test]
fn a_revised_turn_seen_working_that_repeats_its_plan_is_reviewed() {
    let (landed, inbox) = revise_landed();
    let works = polled(row_of("working", Some("busy"), None), "", None);
    let working = apply_at(&landed, &inbox, &works).unwrap().state.unwrap();
    assert!(plan_of(&working).resume_working);

    let patch = applied_at(
        &working,
        &inbox,
        &polled(
            row_of("working", Some("idle"), None),
            &plan_done(PLAN),
            None,
        ),
        "2026-11-01T12:00:30.000Z",
    )
    .unwrap();

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 1
        }]
    );
}

/// The Plan card of [`planned`]'s plan, its review a doubt, asked: the state and its card's
/// id.
pub(super) fn doubted() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = planned();
    let next = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Doubt, &["Paging is open."]))),
    )
    .unwrap()
    .state
    .unwrap();
    let (qid, _) = doubt_of(&next);
    (next, inbox, qid)
}

/// The `planAnswer` to the Plan card `qid` of [`PLAN`] (no "You decide" point) the words
/// `answer` stand for: "Yes" an Approve, "No" a Stop, any other a Change with that text.
pub(super) fn card_answer(state: &HudState, qid: &QuestionId, answer: &str) -> (InboxId, InboxDoc) {
    match answer {
        "Yes" => plan_answer_to(state, qid, "approve", None, &[]),
        "No" => plan_answer_to(state, qid, "stop", None, &[]),
        text => plan_answer_to(state, qid, "change", Some(text), &[]),
    }
}

/// [`card_answer`] `answer` to the Plan card `qid` taken: its patch and the doc's id.
pub(super) fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    answer: &str,
) -> (Patch, InboxId) {
    let (doc_id, doc) = card_answer(state, qid, answer);
    (taken_patch(state, inbox, &doc_id, &doc), doc_id)
}

/// Review Focus 3: a verdict of an older round, or of another text (a message to the done
/// planner rewrote the plan under the same round), changes nothing.
#[test]
fn a_verdict_for_an_older_round_changes_nothing() {
    let (state, inbox) = planned();
    let later = revised_to(&state, &inbox, 1, PLAN, "the plan, round 1");

    assert_eq!(
        apply_at(
            &later,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
    // Round 1's number, but the text the reviewer read was round 0's.
    assert_eq!(
        apply_at(
            &later,
            &inbox,
            &reviewed(1, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
    assert!(
        apply_at(
            &later,
            &inbox,
            &reviewed(1, "the plan, round 1", Ok(verdict(Verdict::Approve, &[])))
        )
        .is_some()
    );

    // A revised plan identical to the last (round 1, the same text): round 0's late verdict
    // changes nothing, though its text is the same.
    let mut same = state.clone();
    let plan = same
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .plan
        .as_mut()
        .unwrap();
    plan.rounds = 1;
    plan.reviewing = Some(1);
    assert_eq!(
        apply_at(
            &same,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
}

/// A message to the done planner rewrites the plan under the same round: the verdict on the
/// text before changes nothing, and the Plan card asked of the old text goes.
#[test]
fn a_rewritten_plan_drops_its_card_and_a_verdict_on_the_old_text() {
    let (state, inbox, qid) = doubted();
    let mut rewriting = state.clone();
    let worker = rewriting
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.delivered = true;
    let patch = apply_at(
        &rewriting,
        &inbox,
        &polled(ended_row(), &plan_done("the plan, rewritten"), None),
    )
    .unwrap();
    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&qid), "the old card goes");
    assert_eq!(
        apply_at(
            &next,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
}

/// `plan on: false` drops the plan, and its open Plan card with it.
#[test]
fn plan_off_drops_an_open_plan_card() {
    let (state, inbox, qid) = doubted();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "command", "type": "plan", "item": ITEM, "on": false,
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let doc_id = id("1793534400310-command-p");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&qid));
    assert_eq!(next.items[&item_id(ITEM)].plan, None);
    // A late verdict on the plan that went changes nothing.
    assert_eq!(
        apply_at(
            &next,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
}

/// Review Focus 3: a restart between `PLAN: done` and the verdict: the resumed Run's Board
/// commit asks the review again, once; its verdict lands once, and a second copy of it
/// changes nothing.
#[test]
fn a_resumed_run_reviews_a_plan_whose_verdict_never_landed_once() {
    let (state, inbox) = planned();

    let patch = apply_at(&reloaded(&state), &inbox, &board_again()).unwrap();

    let reviews: Vec<_> = patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::ReviewPlan { .. }))
        .collect();
    assert_eq!(
        reviews,
        [&Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    let next = patch.state.unwrap();
    assert_eq!(plan_of(&next).text, PLAN);
    let landed = apply_at(
        &next,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        apply_at(
            &landed,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
    // Under the write guard no reviewer runs.
    assert_eq!(
        crate::domain::plan_review::reviews_again(&state, true).len(),
        0
    );
}

/// Final review I3: a done or skipped Item's plan whose verdict never landed is not reviewed
/// again at a Board commit (its verdict would be dropped: a paid call for nothing).
#[test]
fn a_done_or_skipped_items_plan_is_not_reviewed_again() {
    let (state, _) = planned();
    assert_eq!(
        crate::domain::plan_review::reviews_again(&state, false).len(),
        1,
        "a todo Item's plan is reviewed again"
    );
    for class in [Class::Done, Class::Skipped] {
        let mut ended = state.clone();
        ended.items.get_mut(&item_id(ITEM)).unwrap().class = class;

        assert_eq!(
            crate::domain::plan_review::reviews_again(&ended, false),
            Vec::new(),
            "{class:?}"
        );
    }
}

/// The state of [`planned`] stopped and a new Run begun (`again`): the inbox of the new Run.
fn in_a_new_run(state: &HudState, again: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    begin(&close_batch(state), again)
}

/// A new Run carries an unapproved plan but not its planner's session: its Board commit asks
/// the review again; a `revise` then starts a fresh planner (a paid start, through the
/// dispatch) with the plan and the findings, and says so.
#[test]
fn a_new_run_reviews_the_plan_and_a_revise_starts_a_fresh_planner() {
    let (state, _) = planned();
    let again = "1793534400600-start-b";
    let (begun, inbox) = in_a_new_run(&state, again);
    let read = read_of(
        vec![row("acme/demo", 15), row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );

    let patch = apply_at(&begun, &inbox, &result(again, read)).unwrap();

    assert!(
        patch.work.contains(&Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }),
        "{:?}",
        patch.work
    );
    let mut boarded = patch.state.unwrap();
    assert_eq!(plan_of(&boarded).text, PLAN);
    assert!(
        boarded.items[&item_id(ITEM)]
            .worker
            .as_ref()
            .is_none_or(|worker| worker.session_id.is_none()),
        "no planner session"
    );
    let mut inbox = inbox;
    boarded.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut boarded, &mut inbox);
    let revise = result(
        again,
        WorkOutcome::PlanReviewed {
            item: item_id(ITEM),
            round: 0,
            hash: TextHash::of_text(PLAN),
            outcome: Ok(verdict(Verdict::Revise, &["Step 2 names no test."])),
        },
    );
    let patch = apply_at(&boarded, &inbox, &revise).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, NEW_PLANNER), 1);
    assert_eq!(plan_of(&next).rounds, 1);
    assert!(
        plan_of(&next)
            .revising
            .as_deref()
            .is_some_and(|text| text.contains("Step 2 names no test."))
    );
    let starts: Vec<_> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [&StartKind::Agent { role: Role::Plan }]);
    let revision = crate::domain::planner::revision_of(&next.items[&item_id(ITEM)]).unwrap();
    assert_eq!(revision.plan, PLAN);
}

/// [`doubted`]'s card answered `answer`, the Run stopped and a new one boarded on both rows:
/// the board's state and the whole inbox (the old Run's docs and the new start).
fn doubted_into_a_new_run(answer: Option<&str>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox, qid) = doubted();
    if let Some(answer) = answer {
        let (patch, _) = answered(&state, &inbox, &qid, answer);
        inbox.extend(patch.inbox);
        state = patch.state.unwrap();
    }
    let again = "1793534400600-start-b";
    let (begun, started) = in_a_new_run(&state, again);
    inbox.extend(started);
    let read = read_of(
        vec![row("acme/demo", 15), row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );
    let boarded = apply_at(&begun, &inbox, &result(again, read))
        .unwrap()
        .state
        .unwrap();
    (boarded, inbox)
}

/// Whole-branch review I3: a plan the user stopped on its Plan card does not reach a new
/// Run as a plan that waits: nothing would move it (no review, no revision, no card), the Item
/// would sit `todo` and silent, and a `retry` would send the refused text to the reviewer.
/// The Stop drops it, so the new Run plans the Item afresh:
/// past its gate's Yes the planner starts, never the Worker.
#[test]
fn a_new_run_plans_a_refused_plan_afresh() {
    let (mut boarded, mut inbox) = doubted_into_a_new_run(Some("No"));

    assert_eq!(boarded.items[&item_id(ITEM)].plan, None);
    boarded.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut boarded, &mut inbox);
    let patch = apply_at(
        &boarded,
        &inbox,
        &result("1793534400600-start-b", WorkOutcome::Settled),
    )
    .unwrap();
    let starts: Vec<_> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [&StartKind::Agent { role: Role::Plan }]);
}

/// The same new Run keeps a plan whose Plan card is still open: the user's answer to it still
/// decides.
#[test]
fn a_new_run_keeps_a_plan_whose_card_waits() {
    let (boarded, _) = doubted_into_a_new_run(None);

    assert_eq!(plan_of(&boarded).text, PLAN);
    let (qid, _) = doubt_of(&boarded);
    assert!(qid.as_str().contains("-plan-"), "{qid:?}");
}

/// A plan nothing moves any more (its verdict lost, a reply to a revise with no plan) has a
/// way on: `retry` asks the reviewer again; while its Plan card waits, nothing to retry.
#[test]
fn a_retry_of_a_waiting_plan_reviews_it_again_unless_its_card_waits() {
    let (state, inbox) = planned();
    let (retry_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&state, &inbox, &retry_id, &retry);

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, REVIEWED_AGAIN), 1);

    let (doubted, inbox, _) = doubted();
    let patch = taken_patch(&doubted, &inbox, &retry_id, &retry);
    assert_eq!(
        note_of_any(&patch.inbox[&retry_id]),
        Some("nothing to retry")
    );
    assert_eq!(patch.work.len(), 0);
}

/// A revise whose planner replies with neither `PLAN: done` nor `BLOCKED:` leaves the plan
/// unapproved with no verdict to wait for: `retry` sends the revision again (a reply is no
/// new plan), so the plan never waits forever.
#[test]
fn a_reply_with_no_plan_after_a_revise_has_a_way_on() {
    let (state, inbox) = planned();
    let revising = apply_at(
        &state,
        &inbox,
        &reviewed(
            0,
            PLAN,
            Ok(verdict(Verdict::Revise, &["Step 2 names no test."])),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let landed = apply_at(
        &revising,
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
    let mut state = landed;
    // The reply, then the "resumed once" and its reply: no result twice, the planner failed.
    for (k, reply) in ["I looked at the tests folder.", "Still looking."]
        .iter()
        .enumerate()
    {
        let at = format!("2026-11-01T12:00:0{}.000Z", 3 + 3 * k);
        let read = polled(ended_row(), reply, None);
        let patch = crate::domain::rules::in_context(&at_time(&at), &[], |ctx| {
            apply(&state, &inbox, &read, ctx)
        })
        .unwrap();
        state = patch.state.unwrap();
        if worker_of(&state, ITEM).pending.is_some() {
            state = apply_at(
                &state,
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
        }
    }
    let item = &state.items[&item_id(ITEM)];
    assert!(!item.worker.as_ref().unwrap().state.is_live(), "{item:?}");
    assert!(
        item.next
            .as_deref()
            .is_some_and(|next| next.starts_with("worker failed twice")),
        "{:?}",
        item.next
    );
    assert_eq!(plan_of(&state).approved, None);

    let (retry_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&state, &inbox, &retry_id, &retry);

    // The planner failed twice ("worker failed twice"): `retry` plans again, its old plan gone.
    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::Agent { role: Role::Plan },
                ..
            })
        ),
        "{:?}",
        patch.work
    );
    assert_eq!(patch.state.unwrap().items[&item_id(ITEM)].plan, None);
}

/// A revision the planner never acted on (its resume landed, then the planner rested with no new
/// plan) has a way on: `retry` sends it again; the card the Change answered is no open card.
#[test]
fn a_retry_sends_a_revision_the_planner_never_acted_on_again() {
    let (state, inbox, qid) = doubted();
    let (patch, _) = answered(&state, &inbox, &qid, "Keep the filter across pages.");
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox);
    let mut rested = patch.state.unwrap();
    let worker = rested
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Done;
    worker.pending = None;
    worker.delivered = false;
    let (retry_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&rested, &inbox, &retry_id, &retry);

    let (_, then) = stop_of(&patch);
    let Some(Work::Resume { text, .. }) = then else {
        panic!("{:?}", patch.work)
    };
    assert!(text.contains("Keep the filter across pages."), "{text}");
    assert_eq!(
        lines_of(
            &patch.state.unwrap(),
            ITEM,
            crate::domain::plan_review::REVISION_AGAIN
        ),
        1
    );
}

/// A Change while the planner works (a message resumed it) goes nowhere: the card is asked
/// again under a new id with that note, so the Item never waits on an answered card.
#[test]
fn a_change_while_the_planner_works_asks_the_card_again() {
    let (mut state, inbox, qid) = doubted();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;

    let (patch, doc) = answered(&state, &inbox, &qid, "Make it a dropdown.");

    assert_eq!(
        note_of_any(&patch.inbox[&doc]),
        Some(crate::domain::plan_review::PLANNER_WORKS)
    );
    assert_eq!(patch.asked.len(), 1);
    assert_eq!(patch.work.len(), 0);
}

/// `state` with acme-demo-15's done planner sent a message (`working`, `delivered`, its resume
/// landed), whose reply `reply` ends its turn: the patch.
fn message_reply(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    reply: &str,
) -> Option<Patch> {
    let mut sent = state.clone();
    let worker = sent
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.delivered = true;
    worker.pending = None;
    let read = polled(ended_row(), reply, None);
    crate::domain::rules::in_context(&at_time("2026-11-01T12:00:05.000Z"), &[], |ctx| {
        apply(&sent, inbox, &read, ctx)
    })
}

/// Review fix I1a: a message's reply with no plan, on an Item whose plan waits for its review
/// (no revision sent), is a reply: the planner stays `done` with one line, never resumed once,
/// and the review is asked again (the one in flight may have landed meanwhile).
#[test]
fn a_planners_reply_to_a_message_is_a_reply_and_its_review_is_asked_again() {
    let (state, inbox) = planned();

    let patch = message_reply(&state, &inbox, "I read the tests folder.").unwrap();

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
    assert_eq!(
        lines_of(&next, ITEM, "gh-15-plan: I read the tests folder."),
        1
    );
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Todo);

    // With its Plan card open the reply asks nothing: the card waits.
    let (doubted, inbox, qid) = doubted();
    let patch = message_reply(&doubted, &inbox, "I read the tests folder.").unwrap();
    assert_eq!(patch.work.len(), 0, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
    assert!(next.questions.contains_key(&qid));
}

/// [`doubted`] with its planner ended "worker failed twice" (a message's replies with no plan
/// before review fix I1a): the Item `blocked` by its ended planner alone.
fn doubted_failed() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, inbox, qid) = doubted();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: I read the tests folder.".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    (state, inbox, qid)
}

/// Review fix I1b: an Approve on an Item blocked only by its ended planner starts the Item's
/// Worker with the plan (spec §4), never the reviewer's `approve` (it asks the card); `retry`
/// of an Item whose plan is approved starts its Worker, never a new planner.
#[test]
fn an_approved_plan_starts_its_worker_and_is_never_planned_again() {
    let (state, inbox, qid) = doubted_failed();

    let (yes, _) = answered(&state, &inbox, &qid, "Yes");

    let next = yes.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(plan_of(&next).approved, Some(PlanApprover::User));
    assert_ne!(item.class, Class::Blocked, "{item:?}");
    let starts: Vec<_> = yes
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [&StartKind::First]);

    // The reviewer's approve on such an Item frees nothing: it asks the card.
    let (planned_state, inbox_p) = planned();
    let mut failed = planned_state.clone();
    let item = failed.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: hm".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    let approve = apply_at(
        &failed,
        &inbox_p,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap();
    assert!(approve.work.is_empty(), "{:?}", approve.work);
    assert_eq!(approve.asked.len(), 1);
    assert_eq!(plan_of(&approve.state.unwrap()).approved, None);

    // An approved plan on an Item still blocked by its failed planner: `retry` starts the
    // Item's Worker and keeps the plan.
    let mut approved = failed;
    approved
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .plan
        .as_mut()
        .unwrap()
        .approved = Some(PlanApprover::User);
    let (retry_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&approved, &inbox_p, &retry_id, &retry);
    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::First,
                ..
            })
        ),
        "{:?}",
        patch.work
    );
    assert_eq!(
        plan_of(&patch.state.unwrap()).approved,
        Some(PlanApprover::User)
    );
}

/// Review fix I2: a `revise` that lands while the planner works (a message resumed it) changes
/// nothing, rounds and round under review as they were; the planner's next plan is reviewed.
#[test]
fn a_revise_while_the_planner_works_changes_nothing_and_its_next_plan_is_reviewed() {
    let (state, inbox) = planned();
    let mut busy = state.clone();
    let worker = busy
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.delivered = true;

    assert_eq!(
        apply_at(
            &busy,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Revise, &["Name the test."])))
        ),
        None
    );
    let plan = plan_of(&busy);
    assert_eq!((plan.rounds, plan.reviewing), (0, Some(0)));

    let patch = apply_at(
        &busy,
        &inbox,
        &polled(ended_row(), &plan_done("the plan, rewritten"), None),
    )
    .unwrap();
    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
}

/// A second answer to the Plan card, and an answer to a card whose plan no longer waits for
/// the user (under review again since), are `superseded`, and change nothing.
#[test]
fn a_second_answer_or_a_stale_card_is_superseded() {
    let (state, inbox, qid) = doubted();
    let (yes_id, yes) = card_answer(&state, &qid, "Yes");
    let mut answered_inbox = inbox.clone();
    let mut taken_yes = yes.clone();
    taken_yes.take(&now(), None);
    answered_inbox.insert(yes_id, taken_yes);
    let (no_id, no) = card_answer(&state, &qid, "No");
    let no_id = InboxId::new(format!("{}2", no_id.as_str())).unwrap();

    let patch = taken_patch(&state, &answered_inbox, &no_id, &no);
    assert_eq!(note_of_any(&patch.inbox[&no_id]), Some("superseded"));
    assert_eq!(patch.state, None);

    let mut rewritten = state.clone();
    rewritten
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .plan
        .as_mut()
        .unwrap()
        .reviewing = Some(0);
    let (patch, doc) = answered(&rewritten, &inbox, &qid, "Yes");
    assert_eq!(note_of_any(&patch.inbox[&doc]), Some("superseded"));
    assert_eq!(patch.state, None);
}

/// A Change on the Plan card under the write guard sends nothing and asks the card again.
#[test]
fn a_change_under_the_write_guard_sends_nothing() {
    let (state, inbox, qid) = doubted();
    let (doc_id, doc) = card_answer(&state, &qid, "Make it a dropdown.");

    let patch = taken_guarded(&state, &inbox, &doc_id, &doc);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::guard::NOTHING_SENT)
    );
    assert_eq!(patch.asked.len(), 1);
    assert_eq!(patch.work.len(), 0);
}

/// [`doubted`] with the Item blocked by something else than its planner (`hold`): the user's
/// Approve on the card, on that state.
fn approve_on(hold: impl FnOnce(&mut HudState)) -> (HudState, HudState) {
    let (mut state, inbox, qid) = doubted();
    hold(&mut state);
    let (patch, _) = answered(&state, &inbox, &qid, "Yes");
    (state, patch.state.unwrap())
}

/// Re-review fix: the user's Approve makes startable only an Item blocked by its planner alone; an
/// Item the user put On Hold keeps its Class and `next`, and so does one whose ceiling card is
/// open.
#[test]
fn an_approve_never_frees_an_item_held_by_anything_but_its_planner() {
    let (was, next) = approve_on(|state| {
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.class = Class::Blocked;
        item.class_before_hold = Some(Class::Todo);
        item.next = Some("on hold until #3 closes".to_owned());
    });
    let (before, after) = (&was.items[&item_id(ITEM)], &next.items[&item_id(ITEM)]);
    assert_eq!((after.class, &after.next), (before.class, &before.next));
    assert_eq!(plan_of(&next).approved, Some(PlanApprover::User));
    // On Hold with its failed planner's line too: the hold stands.
    let (was, next) = approve_on(|state| {
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.class = Class::Blocked;
        item.class_before_hold = Some(Class::Todo);
        item.next = Some("worker failed twice: I read the tests folder.".to_owned());
        item.worker.as_mut().unwrap().state = WorkerState::Failed;
    });
    let (before, after) = (&was.items[&item_id(ITEM)], &next.items[&item_id(ITEM)]);
    assert_eq!((after.class, &after.next), (before.class, &before.next));

    let (was, next) = approve_on(|state| {
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.class = Class::Blocked;
        // Even with its planner's block line: the open card holds it.
        item.next = Some("worker failed twice: I read the tests folder.".to_owned());
        item.worker.as_mut().unwrap().state = WorkerState::Failed;
        // An older store's ceiling card (issue #108 asks none any more).
        let card: Question = serde_json::from_value(serde_json::json!({
            "kind": "choice",
            "item": ITEM,
            "question": "#15 stopped on sonnet/high: blocked: the tests need a database. Try once on opus/medium?",
            "recommended": "Leave it blocked",
            "evidence": "",
            "options": ["Leave it blocked", "Try once on opus/medium"],
            "draft": null,
            "askedAt": "2026-11-01T12:00:00.000Z"
        }))
        .unwrap();
        state.questions.insert(qid("ceiling-acme-demo-15-1"), card);
    });
    let (before, after) = (&was.items[&item_id(ITEM)], &next.items[&item_id(ITEM)]);
    assert_eq!((after.class, &after.next), (before.class, &before.next));

    // Its planner failed, but the Item is blocked for another reason: it stays.
    let (was, next) = approve_on(|state| {
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.class = Class::Blocked;
        item.next = Some("checking blocker #3".to_owned());
        item.worker.as_mut().unwrap().state = WorkerState::Failed;
    });
    let (before, after) = (&was.items[&item_id(ITEM)], &next.items[&item_id(ITEM)]);
    assert_eq!((after.class, &after.next), (before.class, &before.next));

    // Blocked by its failed planner alone: startable.
    let (_, next) = approve_on(|state| {
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.class = Class::Blocked;
        item.next = Some("worker failed twice: I read the tests folder.".to_owned());
        item.worker.as_mut().unwrap().state = WorkerState::Failed;
    });
    let after = &next.items[&item_id(ITEM)];
    assert_eq!((after.class, after.next.as_deref()), (Class::Todo, None));
}

/// An approved plan on an Item with a PR: `retry` never plans it again.
#[test]
fn a_retry_never_replans_an_approved_plan_on_an_item_with_a_pr() {
    let (mut state, inbox) = planned();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.plan.as_mut().unwrap().approved = Some(PlanApprover::User);
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: hm".to_owned());
    item.pr = Some(
        serde_json::from_value(json!({
            "number": 51, "review": null, "gates": ["na", "na", "na", "na"]
        }))
        .unwrap(),
    );
    let (retry_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&state, &inbox, &retry_id, &retry);

    let replans = patch.work.iter().any(|work| {
        let start = match work {
            Work::Stop {
                then: Some(then), ..
            } => then.as_ref(),
            other => other,
        };
        matches!(
            start,
            Work::Dispatch {
                kind: StartKind::Agent { role: Role::Plan },
                ..
            }
        )
    });
    assert!(!replans, "{:?}", patch.work);
    assert_eq!(
        patch
            .state
            .map_or(Some(PlanApprover::User), |next| plan_of(&next).approved),
        Some(PlanApprover::User)
    );
}

/// Whole-branch review I4: `plan on: false` on an Item blocked "plan refused" (its planner's own
/// block) frees it: its own Worker starts, with no plan.
#[test]
fn plan_off_after_a_refused_plan_starts_the_items_worker() {
    let (state, inbox, qid) = doubted();
    let (no, _) = answered(&state, &inbox, &qid, "No");
    let mut inbox = inbox;
    inbox.extend(no.inbox);
    let refused = no.state.unwrap();
    let off_id = id("1793534400310-command-p");
    let off: InboxDoc = serde_json::from_value(serde_json::json!({
        "kind": "command", "type": "plan", "item": ITEM, "on": false,
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&refused, &inbox, &off_id, &off);

    let starts: Vec<_> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [&StartKind::First], "{:?}", patch.work);
}

/// Whole-branch review I3, the same Run: after the No, a board change that reads the row
/// `blocked` (the board's word over "plan refused"), then a `retry`: the refused plan never goes
/// to the reviewer.
#[test]
fn a_retry_after_a_board_block_never_reviews_a_refused_plan() {
    let (state, inbox, qid) = doubted();
    let (no, _) = answered(&state, &inbox, &qid, "No");
    let mut inbox = inbox;
    inbox.extend(no.inbox);
    let refused = no.state.unwrap();
    let mut blocked = row("acme/demo", 15);
    blocked.class = Class::Blocked;
    blocked.why = Some("blocked by #9".to_owned());
    let mut board_change = change(vec![blocked, row("acme/demo", 16)]);
    board_change.changed.insert(item_id(ITEM));
    let read = changed(&refused, &inbox, board_change);
    let read = read.state.unwrap_or(refused);
    let (retry_id, retry) = command("retry", Some(ITEM));

    let work = taken_patch(&read, &inbox, &retry_id, &retry).work;

    assert!(
        !work
            .iter()
            .any(|work| matches!(work, Work::ReviewPlan { .. })),
        "{:?} / item: {:?}",
        work,
        read.items[&item_id(ITEM)]
    );
}

/// Whole-branch review I4: the shared guard counts a planner start the usage window held (its
/// window card open) as the planner's own block, for the user's Approve as for "Plan first"
/// off: the Item is freed and its own Worker starts, replacing the held planner start.
#[test]
fn an_approve_frees_an_item_whose_planner_start_the_window_holds() {
    let (mut state, inbox, card) = doubted();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some(crate::domain::dispatch::WAITS_FOR_THE_WINDOW_CARD.to_owned());
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Failed;
    worker.window_held = true;
    worker.pending = Some(PendingWork::Restart {
        stop: None,
        start: StartKind::Agent { role: Role::Plan },
    });
    let window = crate::domain::routing::window_question(
        &item_id(ITEM),
        "#15",
        85,
        "opus/high",
        "2026-11-05 09:00",
        &now(),
    );
    state.questions.insert(qid("usage-acme-demo-15-1"), window);

    let (patch, _) = answered(&state, &inbox, &card, "Yes");

    let starts: Vec<_> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [&StartKind::First], "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).role, None);
    assert!(!worker_of(&next, ITEM).window_held);
}

/// Issue #78: a plan reviewer's call that failed while the reading shows the usage limit asks
/// no Plan card with "no review": the review waits for the reset and runs again.
#[test]
fn a_plan_review_that_fails_on_the_usage_limit_waits_for_the_reset() {
    let (state, inbox) = planned();
    let state = with_reading(state, Some(100), None, NOW);

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Err("claude reported an error".to_owned())),
    )
    .unwrap();

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert_eq!(patch.work, vec![Work::WakeAt { at: at(RESETS) }]);
    let waiting = patch.state.unwrap();
    assert!(!waiting.questions.values().any(is_plan_card));
    let review = Work::ReviewPlan {
        item: item_id(ITEM),
        round: 0,
    };
    assert_eq!(waiting.workspace.usage_held.held, vec![review.clone()]);
    assert_eq!(plan_of(&waiting).reviewing, Some(0));

    let freed = crate::domain::rules::held_out(&waiting, &inbox, &at(RESETS), Patch::default());
    assert_eq!(freed.work, vec![review]);
}
