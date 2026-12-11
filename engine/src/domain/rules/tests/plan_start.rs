//! Task 9 (spec §4, the anti-goal): the Worker gets the plan. One rule
//! (`planner::start_plan`) every start reads: no Worker of an Item planned first starts
//! without an approved plan, on any path (the dispatch, a `retry`, an escalation, a message's
//! branch start, a start the usage window took back); a start with an approved plan carries it;
//! an Agent, a cherry-pick and a fix on a PR's branch never take one and are never held.

use super::*;
use crate::domain::dispatch::WindowFacts;
use crate::domain::examples::cell;
use crate::domain::flow::PlanRule;
use crate::domain::item::{Item, Pr};
use crate::domain::planner::{
    PlanApprover, StartPlan, WAITS_FOR_ITS_PLAN, WorkPlan, approved_plan, start_plan,
};
use crate::domain::rating::PlanNeed;
use crate::domain::worker::{Role, handover_of};

const ITEM: &str = "acme-demo-15";

/// The work plan of these examples.
const PLAN: &str = "1. Add the filter to src/list.ts.\n2. Test it in src/list.test.ts.";

const TEXT: &str = "The column cannot go in.\nBLOCKED: the migration conflicts";

const PLANNER: StartKind = StartKind::Agent { role: Role::Plan };

/// [`PLAN`] as the Item keeps it: approved by the user, or written and waiting for its
/// review.
fn work_plan(approved: bool) -> WorkPlan {
    WorkPlan {
        text: PLAN.to_owned(),
        rounds: 0,
        reviewing: (!approved).then_some(0),
        approved: approved.then_some(PlanApprover::User),
        shortened: false,
        tools_sent_back: false,
        size_sent_back: false,
        decisions: Vec::new(),
        resume_working: false,
        resume_landed_at: None,
        revising: None,
        note: None,
        planner_ran_on: None,
        runs_after: Vec::new(),
    }
}

/// acme-demo-15 planned first (its rating says a plan is needed), holding `plan`.
fn planned(state: &mut HudState, plan: Option<WorkPlan>) {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let rating = item.rating.as_mut().unwrap();
    rating.plan = PlanNeed::Needed;
    rating.plan_reason = "Two areas change.".to_owned();
    item.plan = plan;
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

/// The kinds of `patch`'s starts of acme-demo-15, a dispatch or one after a stop.
fn starts_of(patch: &Patch) -> Vec<&StartKind> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            Work::Stop {
                then: Some(then), ..
            } => match then.as_ref() {
                Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// acme-demo-15's Worker (no role) running with its turn ended `failed`, the Item `blocked`.
fn worker_failed(state: &mut HudState) {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: nothing".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
}

/// A `retry` of acme-demo-15, taken.
fn retried(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, doc) = command("retry", Some(ITEM));
    taken_patch(state, inbox, &doc_id, &doc)
}

/// The dispatch: a plan written and not approved starts nothing; with no plan yet the planner
/// starts, never the Item's Worker.
#[test]
fn a_plan_first_item_with_no_approved_plan_starts_no_worker() {
    for (plan, expected) in [(Some(work_plan(false)), vec![]), (None, vec![&PLANNER])] {
        let (mut state, inbox) = past_gate();
        planned(&mut state, plan);

        let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

        assert_eq!(starts_of(&patch), expected);
    }
}

/// A restart's path (`retry` of the Item's own Worker): on an Item planned first with no plan
/// the Worker does not start again: it waits for its plan, and the dispatch of the same
/// commit starts the planner.
#[test]
fn a_retry_of_a_plan_first_items_worker_starts_its_planner_never_the_worker() {
    let (mut state, inbox) = running();
    worker_failed(&mut state);
    planned(&mut state, None);

    let patch = retried(&state, &inbox);

    assert_eq!(starts_of(&patch), [&PLANNER]);
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Todo);
    assert!(item_of(&next).has_line_since(WAITS_FOR_ITS_PLAN, None));
}

/// An escalation's path (`BLOCKED:` under the ceiling): a Worker whose plan is written and not
/// approved is stopped and the Item waits for its plan, its escalation pending on its route;
/// once the plan is approved, the dispatch starts the Item's Worker with it.
#[test]
fn an_escalation_waits_for_an_unapproved_plan_then_starts_with_it() {
    let (mut state, inbox) = running_on_the_cell("c1/medium");
    planned(&mut state, Some(work_plan(false)));

    let (patch, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));

    assert_eq!(starts_of(&patch), Vec::<&StartKind>::new());
    let mut waiting = patch.state.unwrap();
    let item = item_of(&waiting);
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Todo, Some(WAITS_FOR_ITS_PLAN))
    );
    assert!(
        item.route.as_ref().unwrap().pending().is_some(),
        "the escalation's note waits on the route"
    );

    waiting.items.get_mut(&item_id(ITEM)).unwrap().plan = Some(work_plan(true));
    let approved = apply_at(&waiting, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(starts_of(&approved), [&StartKind::First]);
    let starting = approved.state.unwrap();
    let item = item_of(&starting);
    assert_eq!(
        start_plan(
            PlanRule::RatingAsks,
            &inbox,
            &item_id(ITEM),
            item,
            &StartKind::First
        ),
        StartPlan::With(&work_plan(true))
    );
    // The held escalation's cell, one step above `c1/medium`, and its note go with this start.
    assert_eq!(item.tier, Some(cell("c2/high")));
    assert!(handover_of(item).is_some(), "the note goes with this start");
    let landed = apply_at(&starting, &inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();
    let item = item_of(&landed);
    assert_eq!(item.route.as_ref().unwrap().escalations(), 1);
    assert!(handover_of(item).is_none(), "the note is delivered once");
    assert_eq!(
        item.lines_since(None)
            .filter(|line| line.starts_with("retried on "))
            .count(),
        1
    );
}

/// A message's branch start on a `resume` Item is started work (spec §2): planned first or
/// not, its Worker starts on the branch, with no plan and never held for one.
#[test]
fn a_message_on_a_resume_item_starts_its_branch_with_no_plan() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker = None;
    item.class = Class::Resume;
    item.rating.as_mut().unwrap().resume_branch = "feat/15".to_owned();
    planned(&mut state, None);
    let doc_id = id("1793534400500-message-m");
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": "Rebase it on main.", "attachments": [],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    let kinds: Vec<StartKind> = starts_of(&patch).into_iter().cloned().collect();
    assert!(
        matches!(kinds.as_slice(), [StartKind::Branch { branch, .. }] if branch == "feat/15"),
        "{kinds:?}"
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Resume);
    assert_eq!(
        start_plan(
            PlanRule::RatingAsks,
            &inbox,
            &item_id(ITEM),
            item_of(&next),
            &kinds[0]
        ),
        StartPlan::None
    );
}

/// Ruling: an escalation, or a `retry`, of a Worker that started on an approved plan starts
/// the new session with the same plan.
#[test]
fn a_retry_and_an_escalation_start_with_the_same_plan() {
    let (mut state, inbox) = running_on_the_cell("c1/medium");
    planned(&mut state, Some(work_plan(true)));

    let (escalated, _) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let mut failed = state.clone();
    worker_failed(&mut failed);
    let retried = retried(&failed, &inbox);

    for patch in [escalated, retried] {
        let kinds: Vec<StartKind> = starts_of(&patch).into_iter().cloned().collect();
        let next = patch.state.unwrap();
        assert!(
            matches!(kinds.as_slice(), [StartKind::Escalation { .. }]),
            "{kinds:?}"
        );
        assert_eq!(
            start_plan(
                PlanRule::RatingAsks,
                &inbox,
                &item_id(ITEM),
                item_of(&next),
                &kinds[0]
            ),
            StartPlan::With(&work_plan(true))
        );
    }
}

/// A cherry-pick start follows a merged PR: it never gets the plan and is never held for one;
/// nor is an Agent, nor a fix on the branch of the Item's PR.
#[test]
fn a_cherry_pick_start_gets_no_plan() {
    let cherry_pick = StartKind::CherryPick {
        merged: "https://github.com/acme/demo/pull/31".to_owned(),
        branch: "release/1".to_owned(),
        open: None,
    };
    let fix = StartKind::Branch {
        head: None,
        take_over: false,
        branch: "fix/15".to_owned(),
        text: "fix: the review".to_owned(),
        doc: None,
        fork: None,
    };
    for approved in [true, false] {
        let (mut state, inbox) = running();
        planned(&mut state, Some(work_plan(approved)));
        state.items.get_mut(&item_id(ITEM)).unwrap().pr = Some(Pr::opened(31));
        let item = item_of(&state);

        for kind in [&cherry_pick, &fix, &PLANNER] {
            assert_eq!(
                start_plan(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item, kind),
                StartPlan::None,
                "{kind:?}, approved {approved}"
            );
        }
        assert_eq!(
            approved_plan(item).is_some(),
            approved,
            "the plan is the Item's"
        );
    }
}

/// Under the write guard a held start changes nothing but the Item's `next` and its one line:
/// no Worker is stopped, no Class changes, and no "would start" names a Worker that would not.
#[test]
fn under_the_write_guard_a_start_its_plan_holds_only_says_so() {
    let (mut state, inbox) = running();
    worker_failed(&mut state);
    planned(&mut state, None);
    let (doc_id, doc) = command("retry", Some(ITEM));

    let patch = taken_guarded(&state, &inbox, &doc_id, &doc);

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some(WAITS_FOR_ITS_PLAN))
    );
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Failed);
}

/// A start the usage window took back reads the rule again when the window lets it go: an
/// Item whose plan is no longer approved meanwhile starts no Worker of its own.
#[test]
fn a_start_the_window_took_back_waits_for_a_plan_no_longer_approved() {
    // A `retry` of a failed `c3/medium` Worker on an approved plan, the week at 85 %: its
    // escalation is made, then taken back by the window rule, which asks its card.
    let (state, inbox) = running_on_the_cell("c3/medium");
    let mut state = with_reading(state, Some(10), Some(85), NOW);
    worker_failed(&mut state);
    planned(&mut state, Some(work_plan(true)));
    let facts = WindowFacts::default();
    let (retry_id, retry) = command("retry", Some(ITEM));
    let asked = taken_windowed(&state, &inbox, &retry_id, &retry, &facts);
    let mut inbox = inbox.clone();
    inbox.insert(retry_id, retry);
    inbox.extend(asked.inbox.clone());
    let mut held = asked.state.unwrap();
    assert!(item_of(&held).worker.as_ref().unwrap().window_held);
    // A new plan is written meanwhile, not reviewed yet.
    held.items.get_mut(&item_id(ITEM)).unwrap().plan = Some(work_plan(false));
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();
    let (doc_id, doc) = answer_to(&held, &qid, "Yes");

    let yes = taken_windowed(&held, &inbox, &doc_id, &doc, &facts);

    assert_eq!(starts_of(&yes), Vec::<&StartKind>::new());
    let next = yes.state.unwrap();
    let item = item_of(&next);
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Todo, Some(WAITS_FOR_ITS_PLAN))
    );
    assert!(!item.worker.as_ref().unwrap().window_held);
}

/// Task 8's doubt card: an Item whose plan waits for the user's answer keeps "waits for your
/// answer" when a start of its Worker is held for its plan (here a first start).
#[test]
fn a_held_start_keeps_waits_for_your_answer() {
    let (mut state, inbox) = running();
    worker_failed(&mut state);
    planned(&mut state, Some(work_plan(false)));
    let mut it = item_of(&state).clone();
    it.next = Some(crate::domain::dispatch::WAITS_FOR_ANSWER.to_owned());

    let work = crate::domain::commands::restart(
        &item_id(ITEM),
        &mut it,
        StartKind::First,
        None,
        &inbox,
        &now(),
        PlanRule::RatingAsks,
    );

    assert_eq!(work, None);
    assert_eq!(
        it.next.as_deref(),
        Some(crate::domain::dispatch::WAITS_FOR_ANSWER)
    );
    assert!(!it.has_line_since(WAITS_FOR_ITS_PLAN, None));
}

// Ported to the agents at once (user-flow P3 Task 1, Ruling R3): a reached Max starts made
// "no room"; every slot taken does now.

/// An Item with a PR, or a cherry-pick, is never held by its plan nor made `todo` (review I1):
/// a fix Worker's escalation, or a cherry-pick's, with no room keeps its PR and Class and is
/// `blocked` with the room's line.
#[test]
fn a_fix_workers_escalation_with_no_room_keeps_its_pr_and_class() {
    for cherry_pick in [false, true] {
        let (mut state, inbox) = running();
        planned(&mut state, None);
        let it = state.items.get_mut(&item_id(ITEM)).unwrap();
        if cherry_pick {
            it.class = Class::CherryPick;
            it.cherry_pick_of = Some(31);
        } else {
            it.class = Class::InReview;
            it.pr = Some(Pr::opened(31));
        }
        let mut it = it.clone();

        let work = crate::domain::commands::escalate(
            &item_id(ITEM),
            &mut it,
            "stuck",
            Some(crate::domain::dispatch::Held::Machine(local())),
            &inbox,
            &now(),
            PlanRule::RatingAsks,
        );

        assert_eq!(
            (it.class, it.next.as_deref()),
            (Class::Blocked, Some(slot_line().as_str())),
            "cherry-pick {cherry_pick}"
        );
        assert_eq!(it.pr.is_some(), !cherry_pick);
        assert!(
            !work
                .iter()
                .any(|work| matches!(work, Work::Dispatch { .. })),
            "{work:?}"
        );
    }
}

/// A `retry` past an approved plan's planner says "started again" only when the Worker starts:
/// with Max starts reached it is held with the room's line and no such line (review minor).
#[test]
fn a_retry_held_for_room_does_not_say_started_again() {
    let (mut state, inbox) = running();
    planned(&mut state, Some(work_plan(true)));
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let planner = item.worker.as_mut().unwrap();
    planner.role = Some(Role::Plan);
    planner.state = WorkerState::Done;
    every_slot_taken(&mut state);

    let patch = retried(&state, &inbox);

    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.next.as_deref(), Some(slot_line().as_str()));
    assert!(
        !item.has_line_since("retried from the HUD: started again", None),
        "{:?}",
        item.lines_since(None).collect::<Vec<_>>()
    );
}

/// Issue #96: near the five-hour limit an Item whose plan was approved is work on its way: its
/// Worker starts, while an Item that never started waits.
#[test]
fn near_the_limit_the_worker_after_an_approved_plan_starts() {
    let (state, inbox) = past_gate();
    let mut state = with_reading(state, Some(85), Some(10), NOW);
    planned(&mut state, Some(work_plan(true)));
    let settled = result(START, WorkOutcome::Settled);

    let patch =
        crate::domain::rules::in_context_windowed(&now(), false, &WindowFacts::default(), |ctx| {
            apply(&state, &inbox, &settled, ctx)
        })
        .unwrap();

    assert_eq!(dispatches(&patch), [ITEM], "{:?}", patch.work);
    assert_eq!(
        patch.state.unwrap().items[&item_id("acme-demo-16")]
            .next
            .as_deref(),
        Some("usage above 80 % of five hours: new Items wait")
    );
}
