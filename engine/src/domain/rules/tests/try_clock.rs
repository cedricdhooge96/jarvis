//! Task 6e (spec §8.6, §8.9): a Worker try's wall-clock budget: its clock runs only while the
//! Worker works, starts again at a new session, and at twice the budget the try is stopped and
//! fails `over time`.

use super::*;
use crate::domain::routing::{self, Trigger};

const ITEM: &str = "acme-demo-15";

/// `minutes` after [`NOW`].
fn later(minutes: i64) -> Timestamp {
    Timestamp::from_epoch_millis(now().epoch_millis() + minutes * 60_000)
}

/// The poll's read of gh-15's row, working (`busy`), no tail.
fn working_row() -> WorkResult {
    worker_result(
        ITEM,
        WorkerEvent::Row {
            row: Some(row_of("working", Some("busy"), None)),
            tail: None,
            needs: None,
        },
    )
}

/// `result` applied at `at`.
fn applied_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    at: &Timestamp,
) -> Option<Patch> {
    in_context(at, &[], |ctx| apply(state, inbox, result, ctx))
}

/// Spec §8.9: gh-15 (`c2/high`, a 40-minute budget) still works at 79 minutes; at 81 it is
/// stopped and fails `over time`: one step up (`c3/high`), its old row stopped first.
#[test]
fn a_try_is_stopped_at_twice_its_budget() {
    let (state, inbox) = running();

    let within = applied_at(&state, &inbox, &working_row(), &later(79));
    assert!(
        within
            .as_ref()
            .is_none_or(|patch| patch.work.is_empty() && patch.state.is_none()),
        "{within:?}"
    );

    let over = applied_at(&state, &inbox, &working_row(), &later(81)).unwrap();

    let [
        Work::Stop {
            id,
            then: Some(then),
            ..
        },
    ] = over.work.as_slice()
    else {
        panic!("{:?}", over.work)
    };
    assert_eq!(id, "fake-acme-demo-15");
    assert!(matches!(**then, Work::Dispatch { .. }), "{then:?}");
    let next = over.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    let pending = item.route.as_ref().unwrap().pending().unwrap();
    assert_eq!(
        (pending.trigger(), pending.target()),
        (Trigger::OverTime, cell("c3/high"))
    );
    assert_eq!(
        lines_of(&next, ITEM, "gh-15: ran past twice its 40-minute budget"),
        1
    );
}

/// At the ceiling an over-time try stops: its live row is stopped alone, and no card offers a
/// step past the ceiling (issue #108).
#[test]
fn an_over_time_try_at_the_ceiling_is_stopped_with_no_card() {
    let (state, inbox) = running_on_the_cell("c3/high");

    let over = applied_at(&state, &inbox, &working_row(), &later(181)).unwrap();

    assert_eq!(
        over.work,
        [Work::Stop {
            item: item_id(ITEM),
            id: "fake-acme-demo-15".to_owned(),
            then: None,
        }]
    );
    assert_eq!(
        over.asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        Vec::<&str>::new()
    );
    let next = over.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Blocked);
}

/// Spec §8.9: the clock counts only while the Worker works. A wait on the user from 30 to 200
/// minutes does not count: at 249 minutes (79 working) the try goes on, at 251 it stops.
#[test]
fn waiting_on_the_user_stops_the_try_clock() {
    let (state, inbox) = running();
    let mut waiting = state.clone();
    waiting
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Blocked;
    let mut paused = waiting.clone();
    let docs = BTreeMap::new();
    crate::domain::worker::routes_committed(&state, &mut paused, &docs, &later(30));
    let mut works = paused.clone();
    works
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let mut resumed = works.clone();
    crate::domain::worker::routes_committed(&paused, &mut resumed, &docs, &later(200));
    let clock = || {
        resumed.items[&item_id(ITEM)]
            .route
            .as_ref()
            .unwrap()
            .try_clock()
            .clone()
    };
    let class = crate::domain::routing::ModelClass::C2;

    assert_eq!(
        routing::over_budget(&clock(), class, &later(249)),
        routing::BudgetStep::Within
    );
    assert_eq!(
        routing::over_budget(&clock(), class, &later(251)),
        routing::BudgetStep::Stop
    );
    assert!(
        applied_at(&resumed, &inbox, &working_row(), &later(251))
            .is_some_and(|patch| !patch.work.is_empty()),
        "stopped at 81 working minutes"
    );
}

/// Spec §8.9: the clock starts again at each new session: the over-time FAIL's escalation, once
/// it lands, has a fresh 90 minutes twice over.
#[test]
fn the_clock_restarts_at_a_new_session_and_a_fix_resume() {
    let (state, inbox) = running();
    let over = applied_at(&state, &inbox, &working_row(), &later(81)).unwrap();
    let stopping = over.state.unwrap();
    let Work::Stop {
        then: Some(then), ..
    } = &over.work[0]
    else {
        panic!("{:?}", over.work)
    };
    let stopped = worker_result(
        ITEM,
        WorkerEvent::Stopped {
            then: Some(then.clone()),
        },
    );
    let handed = applied_at(&stopping, &inbox, &stopped, &later(81))
        .and_then(|patch| patch.state)
        .unwrap_or(stopping);
    let landed = applied_at(&handed, &inbox, &started(ITEM, false), &later(82))
        .unwrap()
        .state
        .unwrap();
    let route = landed.items[&item_id(ITEM)].route.clone().unwrap();
    assert_eq!(route.ran_on(), cell("c3/high"));

    // 81 + 179 minutes: within the new session's 180.
    assert!(
        applied_at(&landed, &inbox, &working_row(), &later(81 + 179))
            .is_none_or(|patch| patch.work.is_empty()),
        "within the new try's budget"
    );
    // The fix resume's half is `pr_reads::a_fix_resume_restarts_the_try_clock` (Task 6d).
}

/// The clock stops whenever the Worker leaves `working`: a `PR:` at 10 minutes ends the turn,
/// and a message that resumes it at 300 runs the clock again from 10, so a working row at 301
/// stops nothing.
#[test]
fn an_ended_turn_stops_the_clock_until_it_works_again() {
    let (state, inbox) = running();
    let mut ended = state.clone();
    let worker = |state: &mut HudState| {
        state
            .items
            .get_mut(&item_id(ITEM))
            .unwrap()
            .worker
            .as_mut()
            .unwrap()
            .state = WorkerState::Done;
    };
    worker(&mut ended);
    let mut stopped = ended.clone();
    let docs = BTreeMap::new();
    crate::domain::worker::routes_committed(&state, &mut stopped, &docs, &later(10));
    let mut again = stopped.clone();
    again
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let mut resumed = again.clone();
    crate::domain::worker::routes_committed(&stopped, &mut resumed, &docs, &later(300));

    assert!(
        applied_at(&resumed, &inbox, &working_row(), &later(301))
            .is_none_or(|patch| patch.work.is_empty()),
        "11 working minutes"
    );
}

/// The clock runs from the session's landing, not its start's commit: a start that waited 100
/// minutes on its host lands with its whole budget.
#[test]
fn the_clock_runs_from_the_sessions_landing() {
    let (state, inbox) = dispatched_state();
    let landed = applied_at(&state, &inbox, &started(ITEM, false), &later(100))
        .unwrap()
        .state
        .unwrap();

    assert!(
        applied_at(&landed, &inbox, &working_row(), &later(150))
            .is_none_or(|patch| patch.work.is_empty()),
        "50 working minutes"
    );
}

/// The `try` lines of `patch`.
fn tries(patch: &Patch) -> Vec<&crate::domain::routing::RoutingEvent> {
    patch
        .events
        .iter()
        .map(|line| &line.event)
        .filter(|event| matches!(event, crate::domain::routing::RoutingEvent::Try { .. }))
        .collect()
}

/// Review I2 (spec §8.10): each end of a try writes one `try` line: its cell, kind, start (the
/// landing), end and result: a `PR:` (`pr`), an over-time FAIL (`fail`, `over time`), and the
/// escalated session's own try is an `escalation`.
#[test]
fn each_end_of_a_try_writes_its_try_line() {
    use crate::domain::routing::{RoutingEvent, TryKind, TryResult};
    let (state, inbox) = running();

    let over = applied_at(&state, &inbox, &working_row(), &later(81)).unwrap();

    let [
        RoutingEvent::Try {
            tier,
            try_kind,
            trigger,
            started: began,
            ended,
            result,
            ..
        },
    ] = tries(&over).as_slice()
    else {
        panic!("{:?}", over.events)
    };
    assert_eq!(
        (*tier, *try_kind, *trigger, *result),
        (
            cell("c2/high"),
            TryKind::First,
            Some(Trigger::OverTime),
            TryResult::Fail
        )
    );
    assert_eq!((began, ended), (&now(), &later(81)));
    // The escalation lands, then ends on `PR:`.
    let stopping = over.state.unwrap();
    let Work::Stop {
        then: Some(then), ..
    } = &over.work[0]
    else {
        panic!("{:?}", over.work)
    };
    let stopped = worker_result(
        ITEM,
        WorkerEvent::Stopped {
            then: Some(then.clone()),
        },
    );
    let handed = applied_at(&stopping, &inbox, &stopped, &later(81))
        .and_then(|patch| patch.state)
        .unwrap_or(stopping);
    let landed = applied_at(&handed, &inbox, &started(ITEM, false), &later(82))
        .unwrap()
        .state
        .unwrap();
    // The try ends when its PR opens (P1 Task 10): its `READY:`, the push, then the open.
    let pushing = applied_at(
        &landed,
        &inbox,
        &polled(ended_row(), READY_TAIL, None),
        &later(90),
    )
    .unwrap()
    .state
    .unwrap();
    let opening = applied_at(&pushing, &inbox, &pushed_result(), &later(90))
        .unwrap()
        .state
        .unwrap();
    let pr = applied_at(&opening, &inbox, &opened_result(40), &later(90)).unwrap();
    let [
        RoutingEvent::Try {
            tier,
            try_kind,
            result,
            started: began,
            ..
        },
    ] = tries(&pr).as_slice()
    else {
        panic!("{:?}", pr.events)
    };
    assert_eq!(
        (*tier, *try_kind, *result, began),
        (
            cell("c3/high"),
            TryKind::Escalation,
            TryResult::Pr,
            &later(82)
        )
    );
    // Once: a later read of the same end writes none.
    let done = pr.state.unwrap();
    let again = applied_at(&done, &inbox, &working_row(), &later(91));
    assert!(again.is_none_or(|patch| tries(&patch).is_empty()));
}

/// The `try` events of `lines`, as (kind, result).
fn ends(
    lines: &[crate::domain::routing::RoutingLine],
) -> Vec<(
    crate::domain::routing::TryKind,
    crate::domain::routing::TryResult,
)> {
    lines
        .iter()
        .filter_map(|line| match &line.event {
            crate::domain::routing::RoutingEvent::Try {
                try_kind, result, ..
            } => Some((*try_kind, *result)),
            _ => None,
        })
        .collect()
}

/// Second review (a): a Worker still running when its Item ends `done` (a merge, `end_gone`'s
/// stop) or is skipped is `stopped`, never `fail`.
#[test]
fn a_running_try_its_item_ended_is_stopped() {
    use crate::domain::routing::{TryKind, TryResult};
    let (state, inbox) = running();
    for class in [Class::Done, Class::Skipped] {
        let mut next = state.clone();
        let item = next.items.get_mut(&item_id(ITEM)).unwrap();
        item.class = class;
        item.worker.as_mut().unwrap().state = WorkerState::Failed;

        let (lines, _) = crate::domain::worker::tries_ended(&state, &mut next, &inbox, &later(5));

        assert_eq!(
            ends(&lines),
            [(TryKind::First, TryResult::Stopped)],
            "{class:?}"
        );
    }
}

/// Second review (b): a new Run that drops the Item writes its running try as `stopped`.
#[test]
fn a_running_try_whose_item_a_new_run_dropped_is_stopped() {
    use crate::domain::routing::{TryKind, TryResult};
    let (state, inbox) = running();
    let mut next = state.clone();
    next.items.shift_remove(&item_id(ITEM));

    let (lines, _) = crate::domain::worker::tries_ended(&state, &mut next, &inbox, &later(5));

    assert_eq!(ends(&lines), [(TryKind::First, TryResult::Stopped)]);
}

/// Second review (c): an Agent's try writes its line too, `agent:<role>`, from its landing to
/// its end, on its role's cell.
#[test]
fn an_agents_try_writes_its_line() {
    use crate::domain::routing::{TryKind, TryResult};
    use crate::domain::worker::Role;
    let (mut state, inbox) = running();
    let agent = |state: &mut HudState, id: Option<&str>, live: WorkerState| {
        let worker = state
            .items
            .get_mut(&item_id(ITEM))
            .unwrap()
            .worker
            .as_mut()
            .unwrap();
        worker.role = Some(Role::Cause);
        worker.id = id.map(str::to_owned);
        worker.state = live;
    };
    agent(&mut state, None, WorkerState::Working);
    let mut landed = state.clone();
    agent(&mut landed, Some("fake-cause"), WorkerState::Working);
    let (none, changed) =
        crate::domain::worker::tries_ended(&state, &mut landed, &inbox, &later(1));
    assert!(none.is_empty() && changed, "its try began");
    let mut ended = landed.clone();
    agent(&mut ended, Some("fake-cause"), WorkerState::Done);

    let (lines, _) = crate::domain::worker::tries_ended(&landed, &mut ended, &inbox, &later(30));

    assert_eq!(
        ends(&lines),
        [(TryKind::Agent(Role::Cause), TryResult::Done)]
    );
    let crate::domain::routing::RoutingEvent::Try { started, tier, .. } = &lines[0].event else {
        panic!()
    };
    assert_eq!((started, *tier), (&later(1), cell("c3/medium")));
}
