//! Task 7 (spec §2, §4, §8.4, A10): the planner Agent: who is planned first, its start before
//! the Item's Worker (after a design pick), the gate's mark, its `PLAN: done` and `BLOCKED:`,
//! the `plan` command, and the rules every start keeps (the write guard, the caps, the cell,
//! the usage window).

use super::*;
use crate::domain::dispatch::WindowFacts;
use crate::domain::flow::PlanRule;
use crate::domain::planner::{ITEM_HAS_STARTED, PlanApprover, WorkPlan, no_plan, plan_written};
use crate::domain::rating::{Design, PlanNeed};
use crate::domain::rules::in_context_windowed;
use crate::domain::worker::Role;

const ITEM: &str = "acme-demo-15";

/// A plan of these examples, as the planner ends its turn with it.
const PLAN: &str = "1. Add the filter to src/list.ts.\n2. Test it in src/list.test.ts.";

/// The planner's ended turn with [`PLAN`].
fn plan_done() -> String {
    format!("{PLAN}\nPLAN: done")
}

/// acme-demo-15's rating says a plan is needed.
fn needs_a_plan(state: &mut HudState) {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    let rating = item.rating.as_mut().unwrap();
    rating.plan = PlanNeed::Needed;
    rating.plan_reason = "Two areas change.".to_owned();
}

/// [`past_gate`] with acme-demo-15 planned first.
fn planned_past_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    needs_a_plan(&mut state);
    (state, inbox)
}

/// [`running`] with acme-demo-15's Worker as its planner Agent, the Item planned first.
fn planner_running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    needs_a_plan(&mut state);
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.role = Some(Role::Plan);
    (state, inbox)
}

/// The kinds of `patch`'s starts of `item`, a dispatch or one after a stop.
fn starts_of<'a>(patch: &'a Patch, item: &str) -> Vec<&'a StartKind> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item: of, kind, .. } if of.as_str() == item => Some(kind),
            Work::Stop {
                then: Some(then), ..
            } => match then.as_ref() {
                Work::Dispatch { item: of, kind, .. } if of.as_str() == item => Some(kind),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

const PLANNER: StartKind = StartKind::Agent { role: Role::Plan };

/// A `plan` command for `item` with `on`, taken at `done_at` (none: not taken yet) with `note`.
fn plan_command(item: &str, on: bool, done_at: Option<&str>, note: Option<&str>) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "command", "type": "plan", "item": item, "on": on,
        "at": NOW, "doneAt": done_at, "note": note
    }))
    .unwrap()
}

/// The Settled over `state`.
fn settled(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<Patch> {
    apply_at(state, inbox, &result(START, WorkOutcome::Settled))
}

/// Spec §4: a `plan: needed` Item's planner starts past the Yes before its Worker; an Item
/// that needs none starts its Worker.
#[test]
fn a_plan_needed_item_starts_its_planner_first() {
    let (state, inbox) = planned_past_gate();

    let patch = settled(&state, &inbox).unwrap();

    assert_eq!(starts_of(&patch, ITEM), [&PLANNER]);
    assert_eq!(starts_of(&patch, "acme-demo-16"), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).role, Some(Role::Plan));
    assert_eq!(
        WorkerName::of_item(&next.items[&item_id(ITEM)])
            .unwrap()
            .as_str(),
        "gh-15-plan"
    );
    // An Agent has no Item route (`worker::routes_committed`): its start and its landing
    // commit none.
    assert_eq!(next.items[&item_id(ITEM)].route, None);
    let landed = apply_at(&next, &inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(landed.items[&item_id(ITEM)].route, None);
    assert_eq!(worker_of(&landed, ITEM).role, Some(Role::Plan));
}

/// A `plan` command `on: false` while the planner's start is in flight (no id yet) waits, as
/// a `retry` does: there is no row to stop, and the start's late `Started` would take the slot
/// of the Worker the commit would dispatch.
#[test]
fn plan_off_while_the_planners_start_is_in_flight_waits() {
    let (state, inbox) = planned_past_gate();
    let starting = settled(&state, &inbox).unwrap().state.unwrap();
    let doc_id = id("1793534400310-command-p");

    let patch = taken_patch(
        &starting,
        &inbox,
        &doc_id,
        &plan_command(ITEM, false, None, None),
    );

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some("its Worker is starting")
    );
    assert_eq!(patch.state, None);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
}

/// A `retry` of an Item whose planner failed (a turn with no result twice) with an older plan
/// that was never approved plans again: the plan goes, the planner starts.
#[test]
fn a_retry_of_a_failed_planner_plans_again() {
    let (mut state, inbox) = planner_running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.plan = Some(WorkPlan {
        rounds: 1,
        reviewing: None,
        ..WorkPlan::written(PLAN.to_owned(), None)
    });
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: Reading the code.".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    let (doc_id, doc) = command("retry", Some(ITEM));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(starts_of(&patch, ITEM), [&PLANNER]);
    assert_eq!(patch.state.unwrap().items[&item_id(ITEM)].plan, None);
}

/// Spec §2: an Item that needs a design and a plan gets the design first; the planner starts
/// once the pick is answered, and gets the pick.
#[test]
fn a_design_comes_before_the_plan() {
    let (mut state, mut inbox) = planned_past_gate();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .design = Design::Needed;
    let route =
        crate::domain::design::route_choice(&state.items[&item_id(ITEM)], &item_id(ITEM), &now());
    inbox.insert(
        id("1793534400301-answer-r"),
        taken_answer("acme-demo-15-1", &route, crate::domain::design::GENERATE),
    );
    state.questions.insert(qid("acme-demo-15-1"), route);
    let settled = result(START, WorkOutcome::Settled);

    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &settled,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(
        starts_of(&patch, ITEM),
        [&StartKind::Agent { role: Role::Design }]
    );

    // The pick is answered: the design Agent's work is done, the planner starts with the pick.
    let pick = crate::domain::design::pick_choice(
        &state.items[&item_id(ITEM)],
        &item_id(ITEM),
        &crate::domain::design::Proposals::Artboards {
            artifact: "https://example.test/d1".to_owned(),
            names: vec!["Cards".to_owned()],
        },
        1,
        &now(),
    );
    inbox.insert(
        id("1793534400302-answer-p"),
        taken_answer("acme-demo-15-2", &pick, "Cards"),
    );
    state.questions.insert(qid("acme-demo-15-2"), pick);
    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &settled,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(starts_of(&patch, ITEM), [&PLANNER]);
    let facts = crate::domain::worker::start_facts(
        &patch.state.unwrap(),
        &inbox,
        &item_id(ITEM),
        None,
        &PLANNER,
    )
    .unwrap();
    assert_eq!(
        facts.design.as_deref(),
        Some("https://example.test/d1, its artboard \"Cards\"")
    );
}

/// Spec §2: a `hand-off` Item gets its cause Agent, never a planner, whatever its rating or a
/// `plan` command says.
#[test]
fn a_hand_off_item_never_plans() {
    let (mut state, mut inbox) = agents_rated();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().plan = PlanNeed::Needed;
    inbox.insert(
        id("1793534400310-command-p"),
        plan_command(ITEM, true, Some(NOW), None),
    );
    state.workspace.last_mut().unwrap().state = crate::domain::workspace::BatchState::Open;
    gate_passed(&mut state, &mut inbox);
    let settled = result(START, WorkOutcome::Settled);

    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &settled,
            ctx,
        )
    })
    .unwrap();

    assert_eq!(
        starts_of(&patch, ITEM),
        [&StartKind::Agent { role: Role::Cause }]
    );
    assert!(!crate::domain::planner::plan_first(
        crate::domain::flow::plan_rule_for(&state, &inbox, &item_id(ITEM)),
        &inbox,
        &item_id(ITEM),
        &state.items[&item_id(ITEM)]
    ));
}

/// Spec §4: `PLAN: done` stores the plan (`reviewing` its round), sets the planner `done` with
/// its session kept, writes "plan written (<k> KiB)" and hands out its review; nothing starts
/// while the plan waits, not at the next Settled either.
#[test]
fn plan_done_stores_the_plan_and_asks_its_review() {
    let (state, inbox) = planner_running();

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None)).unwrap();

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        item.plan,
        Some(WorkPlan {
            text: PLAN.to_owned(),
            rounds: 0,
            reviewing: Some(0),
            approved: None,
            shortened: false,
            tools_sent_back: false,
            size_sent_back: false,
            decisions: Vec::new(),
            resume_working: false,
            resume_landed_at: None,
            revising: None,
            note: None,
            planner_ran_on: Some(crate::domain::examples::cell("c3/high")),
            runs_after: Vec::new(),
        })
    );
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Done);
    assert_eq!(worker.session_id.as_deref(), Some("session-acme-demo-15"));
    assert_eq!(item.class, Class::Todo);
    assert_eq!(lines_of(&next, ITEM, &plan_written(PLAN)), 1);
    assert_eq!(plan_written(PLAN), "plan written (1 KiB)");

    // The plan waits for its review: no second planner, no Worker.
    let again = settled(&next, &inbox);
    assert!(
        again
            .as_ref()
            .is_none_or(|patch| starts_of(patch, ITEM).is_empty()),
        "{again:?}"
    );
    // The same tail read again changes nothing.
    assert_eq!(
        apply_at(&next, &inbox, &polled(ended_row(), &plan_done(), None)),
        None
    );
}

/// The final wave's T8: the plan keeps the cell its planner ran on, so its review reads it
/// after the planner's session is gone (a new Run, a revise with no session).
#[test]
fn plan_done_keeps_the_planners_cell_on_the_plan() {
    let (state, inbox) = planner_running();

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None)).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)]
            .plan
            .as_ref()
            .unwrap()
            .planner_ran_on,
        Some(crate::domain::examples::cell("c3/high"))
    );
}

/// Task 8's revise: a plan written again over the Item's plan keeps its rounds and shorten
/// mark, and goes to the reviewer as that round.
#[test]
fn a_rewritten_plan_keeps_its_rounds() {
    let (mut state, inbox) = planner_running();
    state.items.get_mut(&item_id(ITEM)).unwrap().plan = Some(WorkPlan {
        text: "the first plan".to_owned(),
        rounds: 1,
        reviewing: None,
        approved: None,
        shortened: true,
        tools_sent_back: false,
        size_sent_back: false,
        decisions: Vec::new(),
        resume_working: false,
        resume_landed_at: None,
        revising: None,
        note: None,
        planner_ran_on: None,
        runs_after: Vec::new(),
    });

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None)).unwrap();

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 1
        }]
    );
    let plan = patch.state.unwrap().items[&item_id(ITEM)].plan.clone();
    assert_eq!(
        plan,
        Some(WorkPlan {
            text: PLAN.to_owned(),
            rounds: 1,
            reviewing: Some(1),
            approved: None,
            shortened: true,
            tools_sent_back: false,
            size_sent_back: false,
            decisions: Vec::new(),
            resume_working: false,
            resume_landed_at: None,
            revising: None,
            note: None,
            planner_ran_on: Some(crate::domain::examples::cell("c3/high")),
            runs_after: Vec::new(),
        })
    );
}

/// Issue #147: a plan over 32 KiB goes back to the planner once to shorten, before the
/// reviewer: the Item is not blocked, the planner is resumed with the size round, which names
/// the plan's size and the limit.
#[test]
fn a_plan_over_32_kib_goes_back_to_the_planner_once_to_shorten() {
    let (state, inbox) = planner_running();
    let text = format!("{}\nPLAN: done", "x".repeat(32 * 1024 + 1));

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &text, None)).unwrap();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReviewPlan { .. })),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_ne!(item.class, Class::Blocked);
    let plan = item.plan.as_ref().unwrap();
    assert!(plan.size_sent_back);
    assert_eq!(plan.reviewing, None);
    let revising = plan.revising.as_deref().unwrap();
    assert!(revising.contains("Your plan is 32.1 KiB"), "{revising}");
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Working);
}

/// Issue #147: a plan still over 32 KiB after its size round blocks the Item with its real
/// size and the limit, the planner `failed`, no review.
#[test]
fn a_plan_still_over_32_kib_after_its_size_round_blocks_with_its_size() {
    let (mut state, inbox) = planner_running();
    state.items.get_mut(&item_id(ITEM)).unwrap().plan = Some(WorkPlan {
        size_sent_back: true,
        ..WorkPlan::written("the plan over the limit".to_owned(), None)
    });
    let text = format!("{}\nPLAN: done", "x".repeat(32 * 1024 + 1));

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &text, None)).unwrap();

    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("no plan: the plan is 32.1 KiB, the limit is 32 KiB")
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);
}

/// Spec §4: the planner's `BLOCKED:` is an Agent's: once its one step is spent it blocks the
/// Item "no plan: <reason>".
#[test]
fn the_planners_blocked_line_blocks_the_item() {
    let (state, inbox) = planner_running();

    let patch = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "BLOCKED: the issue names no list", None),
    )
    .unwrap();

    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some(no_plan("the issue names no list").as_str())
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);
}

/// The user's ruling of 2026-11-15 (replacing Task 6c's Agent step for `Role::Plan`): the
/// planner's `BLOCKED:` blocks the Item at once "no plan: <reason>", even under a `c4/high`
/// ceiling that has a step above its `c3/high`: no second start, its own flag untouched.
#[test]
fn the_planners_blocked_blocks_at_once() {
    let (state, mut inbox) = planner_running();
    inbox.insert(
        id("1793534400000-settings-r"),
        serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
            "workerCeiling": "c4/high", "at": "2026-11-01T11:00:00.000Z",
            "doneAt": "2026-11-01T11:00:00.000Z", "note": null}))
        .unwrap(),
    );
    let text = "BLOCKED: the issue names no list";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (
            Class::Blocked,
            Some(no_plan("the issue names no list").as_str())
        )
    );
    let worker = worker_of(&next, ITEM);
    assert_eq!(
        (worker.state, worker.escalated),
        (WorkerState::Failed, false)
    );
}

/// A10: a `plan` command once the Item's own Worker is live, or it has a PR, is noted "the
/// Item has started" and changes nothing.
#[test]
fn a_plan_command_after_the_worker_started_is_noted() {
    let (state, inbox) = running();
    let doc_id = id("1793534400310-command-p");
    let doc = plan_command(ITEM, true, None, None);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(patch.state, None);
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(ITEM_HAS_STARTED));

    // With a PR and no live Worker: the same.
    let (mut reviewed, inbox) = past_gate();
    reviewed.items.get_mut(&item_id(ITEM)).unwrap().pr = Some(crate::domain::item::Pr::opened(7));
    let patch = taken_patch(&reviewed, &inbox, &doc_id, &doc);
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(ITEM_HAS_STARTED));
}

/// A10: `on: false` while the planner runs stops it and drops the Item's plan; the next
/// dispatch starts the Item's own Worker.
#[test]
fn plan_off_while_planning_stops_the_planner() {
    let (state, inbox) = planner_running();
    let doc_id = id("1793534400310-command-p");
    let doc = plan_command(ITEM, false, None, None);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(
        patch.work.first(),
        Some(&Work::Stop {
            item: item_id(ITEM),
            id: "fake-acme-demo-15".to_owned(),
            then: None,
        })
    );
    // The commit's dispatch starts the Item's own Worker: it is planned first no more.
    assert_eq!(starts_of(&patch, ITEM), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].plan, None);
    assert_eq!(
        worker_of(&next, ITEM).role,
        None,
        "the Item's own Worker replaced it"
    );
}

/// Spec §8.10: the planner a `plan on: false` stopped logs its try `stopped`, not `fail`.
#[test]
fn a_planner_stopped_by_plan_off_logs_its_try_stopped() {
    use crate::domain::routing::{RoutingEvent, TryResult};

    let (mut state, inbox) = planner_running();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .try_began = Some(now());
    let doc_id = id("1793534400310-command-p");

    let patch = taken_patch(
        &state,
        &inbox,
        &doc_id,
        &plan_command(ITEM, false, None, None),
    );

    let results: Vec<TryResult> = patch
        .events
        .iter()
        .filter_map(|line| match &line.event {
            RoutingEvent::Try { result, .. } => Some(*result),
            _ => None,
        })
        .collect();
    assert_eq!(results, [TryResult::Stopped], "{:?}", patch.events);
}

/// The final wave's T6 (spec §8.10): an Agent's try ends once: its `PLAN: done` writes the
/// planner's `try` line and clears `worker.tryBegan`, so a later resume of its session (a
/// revise round) never logs the first try's start again.
#[test]
fn an_agents_try_began_is_cleared_at_its_end() {
    use crate::domain::routing::{RoutingEvent, TryResult};

    let (mut state, inbox) = planner_running();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .try_began = Some(now());

    let patch = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None)).unwrap();

    let results: Vec<TryResult> = patch
        .events
        .iter()
        .filter_map(|line| match &line.event {
            RoutingEvent::Try { result, .. } => Some(*result),
            _ => None,
        })
        .collect();
    assert_eq!(results, [TryResult::Done], "{:?}", patch.events);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).try_began, None);
}

/// A10, the plan's open point: `on: false` on a written plan drops it too, so a later `on:
/// true` plans again (the spec's "planning runs again only after a `plan` command").
#[test]
fn plan_off_then_on_plans_again() {
    let (mut state, mut inbox) = planned_past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.plan = Some(WorkPlan::written(PLAN.to_owned(), None));
    item.worker = Some(Worker {
        role: Some(Role::Plan),
        ..Worker::new(WorkerState::Done, None)
    });
    let off_id = id("1793534400310-command-p");
    let off = plan_command(ITEM, false, None, None);
    let patch = taken_patch(&state, &inbox, &off_id, &off);
    assert_eq!(starts_of(&patch, ITEM), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].plan, None);

    // That start in flight is the Item's own live Worker: an `on: true` now is noted. Once
    // it is taken back (no Worker), `on: true` plans again.
    inbox.extend(patch.inbox);
    let mut back = next.clone();
    back.items.get_mut(&item_id(ITEM)).unwrap().worker = None;
    let on_id = id("1793534400311-command-q");
    let on = plan_command(ITEM, true, None, None);
    let patch = taken_patch(&back, &inbox, &on_id, &on);
    assert_eq!(starts_of(&patch, ITEM), [&PLANNER]);
}

/// A10: a `plan` command taken before the Item's newest rating counts for nothing, and so does
/// one noted "the Item has started"; the newest taken after the rating wins over it.
#[test]
fn a_plan_command_before_the_newest_rating_counts_for_nothing() {
    let (state, mut inbox) = planned_past_gate();
    let item = &state.items[&item_id(ITEM)];
    let first = crate::domain::planner::plan_first;
    assert!(
        first(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item),
        "the rating's word"
    );

    // Taken before `ratedAt` (11:00): nothing.
    inbox.insert(
        id("1793530000000-command-a"),
        plan_command(ITEM, false, Some("2026-11-01T10:00:00.000Z"), None),
    );
    assert!(first(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item));
    // Noted "the Item has started": nothing.
    inbox.insert(
        id("1793534400000-command-b"),
        plan_command(ITEM, false, Some(NOW), Some(ITEM_HAS_STARTED)),
    );
    assert!(first(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item));
    // Not taken yet: nothing.
    inbox.insert(
        id("1793534400100-command-c"),
        plan_command(ITEM, false, None, None),
    );
    assert!(first(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item));
    // Taken after the rating with no note: it wins.
    inbox.insert(
        id("1793534400200-command-d"),
        plan_command(ITEM, false, Some(NOW), None),
    );
    assert!(!first(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item));
    // The newest taken wins.
    inbox.insert(
        id("1793534400300-command-e"),
        plan_command(ITEM, true, Some(MINUTE_ON), None),
    );
    assert!(first(PlanRule::RatingAsks, &inbox, &item_id(ITEM), item));
}

/// U18: under the write guard the planner's start is a "would start gh-15-plan" line, nothing
/// starts.
#[test]
fn under_the_write_guard_no_planner_starts() {
    let (state, inbox) = planned_past_gate();

    let patch = settled_guarded(&state, &inbox).unwrap();

    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some("would start gh-15-plan")
    );
    assert_eq!(lines_of(&next, ITEM, "would start gh-15-plan"), 1);
    assert_eq!(next.items[&item_id(ITEM)].worker, None);
}

/// Spec §8.4: the planner starts on `c3/high`, and at the ceiling when it is below.
#[test]
fn the_planner_starts_on_c3_high_and_at_the_ceiling_below_it() {
    let (state, mut inbox) = planned_past_gate();
    let next = settled(&state, &inbox).unwrap().state.unwrap();
    let bounds = |inbox: &BTreeMap<InboxId, InboxDoc>| {
        crate::domain::repo_settings::settings_of(inbox, &RepoName::new("acme/demo").unwrap())
            .bounds()
    };
    assert_eq!(
        crate::domain::worker::tier_of(&next.items[&item_id(ITEM)], &bounds(&inbox)),
        Some(cell("c3/high"))
    );

    inbox.insert(
        id("1793534400000-settings-r"),
        serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
            "workerFloor": "c1/medium", "workerCeiling": "c2/high",
            "at": "2026-11-01T11:00:00.000Z", "doneAt": "2026-11-01T11:00:00.000Z",
            "note": null}))
        .unwrap(),
    );
    let next = settled(&state, &inbox).unwrap().state.unwrap();
    assert_eq!(
        crate::domain::worker::tier_of(&next.items[&item_id(ITEM)], &bounds(&inbox)),
        Some(cell("c2/high"))
    );
}

/// Spec §8.7: the planner's `--bg` start asks the usage window rule as any start: at 81 % of
/// the week (above the ask rule's 80, D16) its `c3/high` waits for the card, as every start does.
#[test]
fn the_planners_start_asks_the_window_rule_as_any_start() {
    let (state, inbox) = planned_past_gate();
    let state = with_reading(state, Some(10), Some(81), NOW);
    let settled = result(START, WorkOutcome::Settled);

    let patch = in_context_windowed(&now(), false, &WindowFacts::default(), |ctx| {
        apply(&state, &inbox, &settled, ctx)
    })
    .unwrap();

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert!(
        patch
            .asked
            .iter()
            .any(|qid| qid.as_str() == "usage-acme-demo-15-1"),
        "{:?}",
        patch.asked
    );
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::dispatch::WAITS_FOR_THE_WINDOW_CARD)
    );
}

/// Task 7 for Task 8's revise (`rules`' dedupe by the text acted on): after a resume
/// delivered to the planner, a revised plan identical to the last is acted on, once, but only
/// once its row has shown the new turn working; the old tail under a row that has not is not.
///
/// The rows are the real tool's, checked on claude 2.1.325 on 2026-11-15: an ended session's
/// row is `done`/`idle`, after `claude stop` `done`/null; after `--bg --resume` (in place or a
/// copy) it shows `working`/null within 0.2 s, then `working`/`busy`, then `done`/`idle` at the
/// end; no wordless `blocked`/`idle` row in between.
#[test]
fn a_revised_plan_identical_to_the_last_is_still_acted_on_once() {
    let (state, inbox) = planner_running();
    let done = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None))
        .unwrap()
        .state
        .unwrap();
    // Task 8's revise, as a relay sets it: round 1, the findings resumed, `delivered`, its
    // `Resumed` landed (no work pending).
    let mut revised = done.clone();
    let item = revised.items.get_mut(&item_id(ITEM)).unwrap();
    let plan = item.plan.as_mut().unwrap();
    plan.rounds = 1;
    plan.reviewing = None;
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Working;
    worker.delivered = true;

    // The old tail under a row that has not booted the new turn: `done`/`idle`, `done`/null,
    // a settled `working`/`idle`. Nothing.
    for row in [
        ended_row(),
        stopped_row(),
        row_of("working", Some("idle"), None),
    ] {
        let read = polled(row.clone(), &plan_done(), None);
        assert_eq!(apply_at(&revised, &inbox, &read), None, "{row:?}");
    }

    // The new turn works: its row is read once.
    let working = polled(
        row_of("working", Some("busy"), None),
        "Reading the findings.",
        None,
    );
    let booted = apply_at(&revised, &inbox, &working).unwrap().state.unwrap();
    assert_eq!(apply_at(&booted, &inbox, &working), None, "marked once");
    let revised = booted;

    // The revised turn ends on the same text: acted on once.
    let patch = apply_at(&revised, &inbox, &polled(ended_row(), &plan_done(), None)).unwrap();
    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 1
        }]
    );
    let acted = patch.state.unwrap();
    assert_eq!(
        acted.items[&item_id(ITEM)].plan.as_ref().unwrap().reviewing,
        Some(1)
    );
    // Read again: nothing.
    assert_eq!(
        apply_at(&acted, &inbox, &polled(ended_row(), &plan_done(), None)),
        None
    );
}

/// [`planner_running`]'s plan written, then Task 8's revise delivered to its planner (round 1,
/// `delivered`, the resume pending) and that resume's `Resumed` landed at [`NOW`]: the state.
fn revise_landed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = planner_running();
    let mut revised = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None))
        .unwrap()
        .state
        .unwrap();
    let item = revised.items.get_mut(&item_id(ITEM)).unwrap();
    let plan = item.plan.as_mut().unwrap();
    plan.rounds = 1;
    plan.reviewing = None;
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Working;
    worker.delivered = true;
    worker.pending = Some(PendingWork::Resume {
        stop: None,
        session_id: "session-acme-demo-15".to_owned(),
        text: "The reviewer's findings.".to_owned(),
        since: None,
        rule: None,
        docs: Vec::new(),
    });
    let resumed = worker_result(
        ITEM,
        WorkerEvent::Resumed {
            id: "fake-acme-demo-15".to_owned(),
            session_id: "session-acme-demo-15".to_owned(),
        },
    );
    let landed = apply_at(&revised, &inbox, &resumed).unwrap().state.unwrap();
    (landed, inbox)
}

/// `result` applied at `at`.
fn applied_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    at: &str,
) -> Option<Patch> {
    crate::domain::rules::in_context(&crate::domain::examples::at(at), &[], |ctx| {
        apply(state, inbox, result, ctx)
    })
}

/// Fix round 2: a revise turn shorter than one poll (no `working` row ever read) that repeats
/// the last plan is acted on, once, by a `done` row read 2 s or more after its resume's
/// `Resumed` landed (claude 2.1.325, checked 2026-11-15: a resumed row shows `working` within
/// 0.2 s, so a `done` row past the grace is the new turn's end).
#[test]
fn an_identical_plan_from_a_turn_shorter_than_a_poll_is_acted_on_once() {
    let (landed, inbox) = revise_landed();
    let end = polled(ended_row(), &plan_done(), None);

    let patch = applied_at(&landed, &inbox, &end, "2026-11-01T12:00:03.000Z").unwrap();

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 1
        }]
    );
    let acted = patch.state.unwrap();
    assert_eq!(
        applied_at(&acted, &inbox, &end, "2026-11-01T12:00:18.000Z"),
        None,
        "once"
    );
}

/// Fix round 2: a `done` row read inside the 2 s grace after the resume's `Resumed` is the old
/// session's, not booted yet: its old tail is not acted on.
#[test]
fn a_done_row_inside_the_grace_after_the_resume_is_not_acted_on() {
    let (landed, inbox) = revise_landed();
    for row in [ended_row(), stopped_row()] {
        let read = polled(row.clone(), &plan_done(), None);
        assert_eq!(
            applied_at(&landed, &inbox, &read, "2026-11-01T12:00:01.000Z"),
            None,
            "{row:?}"
        );
    }
}

/// Fix round 2: an engine restart between the resume and the turn's end (the stamp read back
/// from the store) acts on the identical plan once, not twice.
#[test]
fn a_restart_between_the_resume_and_the_end_acts_once() {
    let (landed, inbox) = revise_landed();
    let after_restart = reloaded(&landed);
    let end = polled(ended_row(), &plan_done(), None);

    let acted = applied_at(&after_restart, &inbox, &end, "2026-11-01T12:00:05.000Z")
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        acted.items[&item_id(ITEM)].plan.as_ref().unwrap().reviewing,
        Some(1)
    );
    let again = reloaded(&acted);
    assert_eq!(
        applied_at(&again, &inbox, &end, "2026-11-01T12:00:20.000Z"),
        None
    );
}

/// A `retry` while the plan waits for its review starts no planner nor Worker: it asks the
/// review again (Task 8: the way on of a verdict that never lands; a review still in flight
/// lands once); one of an Item whose planner ended with no plan plans again.
#[test]
fn a_retry_while_the_plan_waits_asks_its_review_again_and_after_no_plan_plans_again() {
    let (state, inbox) = planner_running();
    let done = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None))
        .unwrap()
        .state
        .unwrap();
    let (doc_id, doc) = command("retry", Some(ITEM));
    let patch = taken_patch(&done, &inbox, &doc_id, &doc);
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );

    let blocked = apply_at(&state, &inbox, &polled(ended_row(), "PLAN: done", None))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        blocked.items[&item_id(ITEM)].next.as_deref(),
        Some("no plan: the plan is empty")
    );
    let patch = taken_patch(&blocked, &inbox, &doc_id, &doc);
    assert_eq!(starts_of(&patch, ITEM), [&PLANNER]);
}

/// [`planner_running`]'s plan written and approved by the reviewer, its planner `done`.
fn approved() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = planner_running();
    let mut done = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(), None))
        .unwrap()
        .state
        .unwrap();
    let plan = done
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .plan
        .as_mut()
        .unwrap();
    plan.reviewing = None;
    plan.approved = Some(PlanApprover::User);
    (done, inbox)
}

/// Spec §4 (fix round I1a): a `retry` of an Item whose plan is approved, its done planner still
/// its Worker, starts the Item's own Worker, never a second planner: planning runs again only
/// after a `plan` command or a No. With no room the start waits; the approval stays.
#[test]
fn a_retry_after_an_approved_plan_starts_the_items_worker_never_a_second_planner() {
    let (done, inbox) = approved();
    let (doc_id, doc) = command("retry", Some(ITEM));

    let patch = taken_patch(&done, &inbox, &doc_id, &doc);

    assert_eq!(starts_of(&patch, ITEM), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).role, None);
    assert_eq!(
        next.items[&item_id(ITEM)].plan.as_ref().unwrap().approved,
        Some(PlanApprover::User)
    );

    // One agent place, taken by acme-demo-16: the start waits, no planner, the approval kept.
    let one = done.clone();
    super::support::one_place(&one, 1);
    let patch = taken_patch(&one, &inbox, &doc_id, &doc);
    assert!(starts_of(&patch, ITEM).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(
        !matches!(
            worker_of(&next, ITEM).pending,
            Some(PendingWork::Restart {
                start: StartKind::Agent { .. },
                ..
            })
        ),
        "{:?}",
        worker_of(&next, ITEM)
    );
    assert_eq!(
        next.items[&item_id(ITEM)].plan.as_ref().unwrap().approved,
        Some(PlanApprover::User)
    );
}

/// Spec §4 (fix round I1b): `plan on: false` on an Item whose planner ended with no plan makes it
/// startable (its own Worker starts), and a `retry` of such an Item with planning off starts its
/// own Worker, never the planner.
#[test]
fn plan_off_after_no_plan_starts_the_items_worker_and_retry_follows_it() {
    let (state, mut inbox) = planner_running();
    let blocked = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "BLOCKED: the issue names no list", None),
    )
    .unwrap()
    .state
    .unwrap();

    let off_id = id("1793534400310-command-p");
    let off = plan_command(ITEM, false, None, None);
    let patch = taken_patch(&blocked, &inbox, &off_id, &off);
    assert_eq!(note_of_any(&patch.inbox[&off_id]), None);
    assert_eq!(starts_of(&patch, ITEM), [&StartKind::First]);

    // The off command taken while the Item stays blocked (as a store from before kept it): a
    // `retry` follows it.
    inbox.insert(off_id, plan_command(ITEM, false, Some(NOW), None));
    let (doc_id, doc) = command("retry", Some(ITEM));
    let patch = taken_patch(&blocked, &inbox, &doc_id, &doc);
    assert_eq!(starts_of(&patch, ITEM), [&StartKind::First]);
}

/// A10 and the anti-goal (fix round I3): a `plan` command once the Item's own Worker ran, live
/// or not (here `failed`, no PR), is noted "the Item has started": a later `retry` or card's Yes
/// must not start a Worker the plan never reached.
#[test]
fn a_plan_command_after_the_items_worker_ended_is_noted() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    item.class = Class::Blocked;
    let doc_id = id("1793534400310-command-p");

    let patch = taken_patch(
        &state,
        &inbox,
        &doc_id,
        &plan_command(ITEM, true, None, None),
    );

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(ITEM_HAS_STARTED));
    assert_eq!(patch.state, None);
}

/// `plan on: false` drops a planner's start the usage window held (its pending start): the
/// window card's Yes can no longer start the planner; the Item's own Worker starts instead.
#[test]
fn plan_off_drops_a_planner_start_the_window_held() {
    let (mut state, inbox) = planned_past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some(crate::domain::dispatch::WAITS_FOR_THE_WINDOW_CARD.to_owned());
    item.worker = Some(Worker {
        role: Some(Role::Plan),
        window_held: true,
        pending: Some(PendingWork::Restart {
            stop: None,
            start: PLANNER,
        }),
        ..Worker::new(WorkerState::Failed, None)
    });
    let doc_id = id("1793534400310-command-p");

    let patch = taken_patch(
        &state,
        &inbox,
        &doc_id,
        &plan_command(ITEM, false, None, None),
    );

    assert_eq!(starts_of(&patch, ITEM), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).role, None);
}

/// Whole-branch review I4: `plan on: false` frees only an Item its planner alone blocks (the
/// approve's guard, 6bed602). A planner that wrote its plan, on an Item the board then reads
/// `blocked` (an open blocker), leaves the Item `blocked` with the board's line, and no Worker
/// starts on it; the plan still goes.
#[test]
fn plan_off_never_frees_an_item_the_board_blocks() {
    let (state, inbox) = planner_running();
    let mut held = state;
    let item = held.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("blocked by #9".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Done;
    item.plan = Some(WorkPlan::written("1. Add the filter.".to_owned(), None));
    let doc_id = id("1793534400310-command-p");

    let patch = taken_patch(
        &held,
        &inbox,
        &doc_id,
        &plan_command(ITEM, false, None, None),
    );

    assert_eq!(
        starts_of(&patch, ITEM),
        [] as [&StartKind; 0],
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some("blocked by #9"))
    );
    assert_eq!(item.plan, None);
}

/// One agent at once: the planner takes the slot, and acme-demo-16 waits for a free one. (Its
/// Max starts half went with the caps, user-flow P3, R3.)
#[test]
fn the_planner_counts_against_the_agents_at_once() {
    let (state, inbox) = planned_past_gate();
    super::support::one_place(&state, 1);
    let patch = settled(&state, &inbox).unwrap();
    assert_eq!(dispatches(&patch), [ITEM]);
    assert_eq!(starts_of(&patch, ITEM), [&PLANNER]);
    let next = patch.state.unwrap();
    assert!(
        next.items[&item_id("acme-demo-16")]
            .next
            .as_deref()
            .is_some_and(|line| line == super::support::slot_line()),
        "{:?}",
        next.items[&item_id("acme-demo-16")].next
    );
}
