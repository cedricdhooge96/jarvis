//! Task 6b (spec §8.4, §8.5): a Worker's start commits its Item's route on the rated cell
//! clamped to the repository's floor and ceiling, and a rated Item that never started shows
//! the clamp with the settings now.

use super::*;
use crate::domain::routing::{Tier, Trigger};

/// A taken `repoSettings` doc of `acme/demo` with `floor` and `ceiling`.
fn bounds_doc(floor: &str, ceiling: &str) -> InboxDoc {
    untaken_bounds_doc(floor, ceiling, Some("2026-11-01T11:00:00.000Z"))
}

/// A `repoSettings` doc of `acme/demo` with `floor` and `ceiling`, taken at `done_at`.
fn untaken_bounds_doc(floor: &str, ceiling: &str, done_at: Option<&str>) -> InboxDoc {
    serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
        "workerFloor": floor, "workerCeiling": ceiling,
        "at": "2026-11-01T11:00:00.000Z", "doneAt": done_at, "note": null}))
    .unwrap()
}

/// [`past_gate`] with acme-demo-15 rated `tier_15` and acme-demo-16 rated `tier_16`, under the
/// taken settings `docs`.
fn rated_past_gate(
    tier_15: &str,
    tier_16: &str,
    docs: &[InboxDoc],
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = past_gate();
    for (item, tier) in [("acme-demo-15", tier_15), ("acme-demo-16", tier_16)] {
        let it = state.items.get_mut(&item_id(item)).unwrap();
        it.rating.as_mut().unwrap().tier = cell(tier);
        it.tier = Some(cell(tier));
    }
    for (k, doc) in docs.iter().enumerate() {
        inbox.insert(id(&format!("179353400000{k}-settings-r")), doc.clone());
    }
    (state, inbox)
}

/// The Settled's dispatch over `state`: the state it leaves.
fn dispatched(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> HudState {
    let patch = apply_at(state, inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(dispatches(&patch).len(), 2, "{:?}", patch.work);
    patch.state.unwrap()
}

/// The Tier, the route's rated and current cells, and its count, of Item `item` in `state`.
fn routed(state: &HudState, item: &str) -> (Option<Tier>, Tier, Tier, u8) {
    let it = &state.items[&item_id(item)];
    let route = it.route.as_ref().unwrap();
    (it.tier, route.rated(), route.current(), route.escalations())
}

#[test]
fn a_worker_starts_on_the_clamped_table_cell() {
    let (state, inbox) = rated_past_gate("c1/medium", "c3/high", &[]);

    let next = dispatched(&state, &inbox);

    assert_eq!(
        state.items[&item_id("acme-demo-15")].route,
        None,
        "none before"
    );
    assert_eq!(
        routed(&next, "acme-demo-15"),
        (
            Some(cell("c1/medium")),
            cell("c1/medium"),
            cell("c1/medium"),
            0
        ),
        "no interim cell: c1/medium starts on c1/medium"
    );
    assert_eq!(
        routed(&next, "acme-demo-16"),
        (Some(cell("c3/high")), cell("c3/high"), cell("c3/high"), 0)
    );
}

#[test]
fn a_floor_raises_a_c1_start() {
    let (state, inbox) =
        rated_past_gate("c1/medium", "c3/high", &[bounds_doc("c2/high", "c3/high")]);

    let next = dispatched(&state, &inbox);

    assert_eq!(
        routed(&next, "acme-demo-15"),
        (Some(cell("c2/high")), cell("c1/medium"), cell("c2/high"), 0),
        "rated c1/medium, started on the floor"
    );
    assert_eq!(
        next.items[&item_id("acme-demo-15")]
            .rating
            .as_ref()
            .unwrap()
            .tier,
        cell("c1/medium"),
        "the rating is never clamped"
    );
}

#[test]
fn a_rating_above_the_ceiling_starts_at_the_ceiling() {
    let (state, inbox) = rated_past_gate(
        "c1/medium",
        "c3/high",
        &[bounds_doc("c1/medium", "c2/high")],
    );

    let next = dispatched(&state, &inbox);

    assert_eq!(
        routed(&next, "acme-demo-16"),
        (Some(cell("c2/high")), cell("c3/high"), cell("c2/high"), 0)
    );
}

/// Task 6c: a start in flight commits its route once, and spends a pending start only when it
/// lands: another commit over the same start leaves the route as it was committed, and its
/// landing counts the pending escalation once and writes its line once.
#[test]
fn a_start_in_flight_commits_its_route_once() {
    let (mut state, inbox) = dispatched_state();
    let bounds = crate::domain::repo_settings::RepoSettings::defaults().bounds();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .and_then(|item| item.route.as_mut())
        .unwrap()
        .failed(Trigger::Blocked, "stuck", "", &bounds);
    let route = |state: &HudState| state.items[&item_id("acme-demo-15")].route.clone();
    let committed = route(&state);
    assert!(committed.as_ref().unwrap().pending().is_some());

    let again = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| state.clone());
    let landed = apply_at(&again, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(route(&again), committed, "another commit over the start");
    let after = route(&landed).unwrap();
    assert_eq!(
        (after.pending(), after.escalations()),
        (None, 1),
        "its landing"
    );
    let retried = landed.items[&item_id("acme-demo-15")]
        .history
        .values()
        .filter(|line| line.starts_with("retried on ") && line.ends_with(": blocked: stuck"))
        .count();
    assert_eq!(retried, 1);
}

/// Fix round 1 (Important 1): a route that never ran a session follows the settings. A new
/// Run carried acme-demo-15's route under a ceiling of `c2/high`; the ceiling is raised to
/// `c3/high` before its start: the start runs on the rated `c3/high`, and the Tier shows it
/// at once.
#[test]
fn the_ceiling_raised_between_a_new_runs_carry_and_the_start_moves_the_start() {
    use crate::domain::routing::{Bounds, LadderStep, Route};
    let (mut state, inbox) = rated_past_gate("c3/high", "c2/high", &[]);
    let low = Bounds::capped(LadderStep::C1Medium, LadderStep::C2High);
    let carried = Route::new(cell("c3/high"), &low).new_run(&low);
    assert_eq!(carried.current(), cell("c2/high"));
    let fifteen = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    fifteen.route = Some(carried);
    fifteen.tier = Some(cell("c2/high"));

    let next = dispatched(&state, &inbox);

    assert_eq!(
        routed(&next, "acme-demo-15"),
        (Some(cell("c3/high")), cell("c3/high"), cell("c3/high"), 0)
    );
}

/// Fix round 1 (Important 1): a start that failed (its `--bg` never ran a session) leaves a
/// route that follows a settings change at the next commit, its Tier with it.
#[test]
fn a_failed_starts_route_follows_new_bounds() {
    let (state, mut inbox) =
        rated_past_gate("c3/high", "c2/high", &[bounds_doc("c1/medium", "c2/high")]);
    let started = dispatched(&state, &inbox);
    assert_eq!(routed(&started, "acme-demo-15").2, cell("c2/high"));
    inbox.insert(
        id("1793534400900-settings-up"),
        untaken_bounds_doc("c1/medium", "c3/high", Some("2026-11-01T12:30:00.000Z")),
    );
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "no claude".to_owned(),
        },
    );

    let next = apply_at(&started, &inbox, &failed).unwrap().state.unwrap();

    let it = &next.items[&item_id("acme-demo-15")];
    assert!(it.worker.is_none(), "{:?}", it.worker);
    assert_eq!(
        (it.tier, it.route.as_ref().unwrap().current()),
        (Some(cell("c3/high")), cell("c3/high"))
    );
}

/// Fix round 1 (Important 1): a start taken back (its Worker `failed` with the start
/// pending) starts again on the cell the settings give then, never the one clamped before.
#[test]
fn a_taken_back_starts_route_follows_new_bounds() {
    use crate::domain::item::PendingWork;
    let (state, mut inbox) =
        rated_past_gate("c3/high", "c2/high", &[bounds_doc("c1/medium", "c2/high")]);
    let mut taken_back = dispatched(&state, &inbox);
    let fifteen = taken_back.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let worker = fifteen.worker.as_mut().unwrap();
    worker.state = WorkerState::Failed;
    worker.pending = Some(PendingWork::Restart {
        stop: None,
        start: StartKind::First,
    });
    inbox.insert(
        id("1793534400900-settings-up"),
        untaken_bounds_doc("c1/medium", "c3/high", Some("2026-11-01T12:30:00.000Z")),
    );

    let next = apply_at(&taken_back, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        next.items[&item_id("acme-demo-15")].tier,
        Some(cell("c3/high"))
    );
}

/// Fix round 1 (Important 1): a live Worker's cell never moves with the settings.
#[test]
fn a_live_workers_cell_never_moves_with_the_settings() {
    let (state, mut inbox) =
        rated_past_gate("c3/high", "c2/high", &[bounds_doc("c1/medium", "c2/high")]);
    let started = dispatched(&state, &inbox);
    let live = apply_at(&started, &inbox, &started_result())
        .unwrap()
        .state
        .unwrap();
    inbox.insert(
        id("1793534400900-settings-up"),
        untaken_bounds_doc("c1/medium", "c3/high", Some("2026-11-01T12:30:00.000Z")),
    );

    let next = apply_at(&live, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or(live);

    assert_eq!(routed(&next, "acme-demo-15").2, cell("c2/high"));
}

fn started_result() -> WorkResult {
    started("acme-demo-15", false)
}

/// Fix round 1 (minor a): a start that replaces a start in flight in one commit commits its
/// own route: a cherry-pick's route on `c2/medium`, never the replaced start's cell.
#[test]
fn a_start_that_replaces_a_start_in_flight_commits_its_route() {
    use crate::domain::item::PendingWork;
    use crate::domain::routing::Route;
    let (state, inbox) = rated_past_gate("c3/high", "c3/high", &[]);
    let before = dispatched(&state, &inbox);
    let mut after = before.clone();
    let fifteen = after.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let bounds = crate::domain::repo_settings::RepoSettings::defaults().bounds();
    fifteen.route = Some(Route::cherry_pick(&bounds));
    fifteen.worker.as_mut().unwrap().pending = Some(PendingWork::Restart {
        stop: None,
        start: StartKind::First,
    });

    assert!(crate::domain::worker::routes_committed(
        &before,
        &mut after,
        &inbox,
        &now()
    ));

    let it = &after.items[&item_id("acme-demo-15")];
    assert_eq!(it.tier, Some(cell("c2/medium")));
    let route = it.route.as_ref().unwrap();
    assert_eq!(route.current(), cell("c2/medium"));
    assert_ne!(
        route.try_clock(),
        &crate::domain::routing::TryClock::default(),
        "committed: its clock runs"
    );
}

/// [`running`] with acme-demo-15's Worker on a route rated `rated` and the ceiling `ceiling`
/// taken since its start.
fn running_on(rated: &str, ceiling: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    use crate::domain::routing::Route;
    let (mut state, mut inbox) = running();
    inbox.insert(
        id("1793534400900-settings-c"),
        bounds_doc("c1/medium", ceiling),
    );
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let fifteen = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    fifteen.rating.as_mut().unwrap().tier = cell(rated);
    let mut route = Route::new(cell(rated), &bounds);
    route.start_made(&bounds, &now());
    route.start_landed();
    fifteen.tier = Some(route.current());
    fifteen.route = Some(route);
    (state, inbox)
}

/// Fix round 1 (Important 2), Task 6c: under a ceiling of `c2/high` a `c2/medium` Worker's
/// FAIL steps to the clamped `c2/high`, and its line, written at the landing, names that cell.
#[test]
fn an_escalation_line_names_the_clamped_cell() {
    let (state, inbox) = running_on("c2/medium", "c2/high");
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";

    let (patch, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    let (_, then) = stop_of(&patch);
    assert!(matches!(then, Some(Work::Dispatch { .. })), "{then:?}");
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")].tier,
        Some(cell("c2/high"))
    );
    let landed = apply_at(&next, &inbox, &started_result())
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        lines_of(
            &landed,
            "acme-demo-15",
            "retried on sonnet/high: blocked: the migration conflicts with #4"
        ),
        1
    );
}

/// Task 6b's re-review, `escalates_above`'s successor (spec §8.6): a floor raised since the
/// Worker started lifts its escalation's cell at the start's commit.
#[test]
fn a_floor_raised_since_the_start_lifts_the_escalations_cell() {
    let (state, mut inbox) = running_on("c1/medium", "c3/high");
    inbox.insert(
        id("1793534400901-settings-f"),
        untaken_bounds_doc("c3/medium", "c3/high", Some("2026-11-01T12:30:00.000Z")),
    );
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";

    let (patch, _) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    let next = patch.state.unwrap();
    let it = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        it.route.as_ref().unwrap().pending().unwrap().target(),
        cell("c2/high"),
        "ESCALATE(c1/medium)"
    );
    assert_eq!(it.tier, Some(cell("c3/medium")), "clamped up to the floor");
}

/// Task 6b's re-review: the ceiling card's Yes is for that one start, honoured though the
/// ceiling was lowered before its commit (`routes_committed`).
#[test]
fn a_granted_start_keeps_its_cell_when_the_ceiling_is_lowered_before_its_commit() {
    use crate::domain::routing::Route;
    let (mut state, mut inbox) = running_on("c3/high", "c3/high");
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let route: &mut Route = it.route.as_mut().unwrap();
    route.offer(cell("c4/high"), Trigger::Blocked, "stuck", "");
    route.grant();
    it.class = Class::Blocked;
    it.worker.as_mut().unwrap().state = WorkerState::Failed;
    inbox.insert(
        id("1793534400902-settings-l"),
        untaken_bounds_doc("c1/medium", "c2/high", Some("2026-11-01T12:30:00.000Z")),
    );
    // The grant's start, as `take_ceiling`'s `escalate` makes it, committed under the lowered
    // ceiling.
    let mut next = state.clone();
    let it = next.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let stop = crate::domain::commands::restart(
        &item_id("acme-demo-15"),
        it,
        StartKind::Escalation {
            reason: "stuck".to_owned(),
        },
        None,
        &inbox,
        &now(),
        crate::domain::flow::PlanRule::RatingAsks,
    );

    assert!(stop.is_some());
    assert!(crate::domain::worker::routes_committed(
        &state,
        &mut next,
        &inbox,
        &now()
    ));
    assert_eq!(
        next.items[&item_id("acme-demo-15")].tier,
        Some(cell("c4/high")),
        "the grant's start, past the lowered ceiling"
    );
}

/// Task 6b's re-review: an escalated route whose Worker ended keeps its escalated step when the
/// ceiling is raised (it is the step's cell, already at or under the old ceiling), and a
/// `retry` steps up from it under the new ceiling.
#[test]
fn an_escalated_routes_refresh_after_a_ceiling_raise_keeps_its_step() {
    let (state, inbox) = running_on("c2/medium", "c2/high");
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";
    let (patch, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let escalated = apply_at(&patch.state.unwrap(), &inbox, &started_result())
        .unwrap()
        .state
        .unwrap();
    assert_eq!(routed(&escalated, "acme-demo-15").2, cell("c2/high"));
    // The escalated session blocks at the ceiling (`c2/high`): the card, the Worker `failed`.
    let blocked = apply_at(&escalated, &inbox, &polled(ended_row(), text, None))
        .unwrap()
        .state
        .unwrap();
    let mut inbox = inbox;
    inbox.insert(
        id("1793534400903-settings-r"),
        untaken_bounds_doc("c1/medium", "c3/high", Some("2026-11-01T12:30:00.000Z")),
    );

    let refreshed = apply_at(&blocked, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| blocked.clone());

    assert_eq!(
        refreshed.items[&item_id("acme-demo-15")].tier,
        Some(cell("c2/high")),
        "its escalated step, not the rated cell"
    );
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&refreshed, &inbox, &doc_id, &retry);
    assert_eq!(
        retried.state.unwrap().items[&item_id("acme-demo-15")].tier,
        Some(cell("c3/high")),
        "one step up under the raised ceiling"
    );
}

/// Task 6c's re-review (debt c): a first start with nothing pending lands with the cell it ran
/// on stored, so a ceiling lowered after its Worker ended moves the next start's cell, never
/// the cell the session ran on, which a FAIL or a `retry` steps from.
#[test]
fn a_first_start_with_nothing_pending_keeps_the_cell_it_ran_on() {
    let (state, mut inbox) = rated_past_gate("c3/high", "c3/high", &[]);
    let in_flight = dispatched(&state, &inbox);
    let mut landed = apply_at(&in_flight, &inbox, &started_result())
        .unwrap()
        .state
        .unwrap();
    let fifteen = landed.items.get_mut(&item_id("acme-demo-15")).unwrap();
    fifteen.worker.as_mut().unwrap().state = WorkerState::Failed;
    fifteen.class = Class::Blocked;
    inbox.insert(
        id("1793534400904-settings-l"),
        untaken_bounds_doc("c1/medium", "c2/high", Some("2026-11-01T12:30:00.000Z")),
    );

    let next = apply_at(&landed, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap();

    let route = next.items[&item_id("acme-demo-15")].route.as_ref().unwrap();
    assert_eq!(
        (route.current(), route.ran_on()),
        (cell("c2/high"), cell("c3/high"))
    );
}

/// "Before a start, the gate's plan line and `item.tier` show the clamp with the settings now":
/// a `repoSettings` doc taken moves the Tier of a rated Item that never started, never a
/// started one's.
#[test]
fn a_settings_change_shows_the_clamp_on_an_unstarted_item_at_once() {
    let (mut state, inbox) = rated_past_gate("c3/high", "c3/high", &[]);
    let started = dispatched(&state, &inbox);
    let fifteen = item_id("acme-demo-15");
    state
        .items
        .insert(fifteen.clone(), started.items[&fifteen].clone());
    // Every agent place taken: the doc's commit starts no Worker on acme-demo-16.
    state.workspace.last_mut().unwrap().agents_at_once = 1;
    let mut inbox = inbox;
    let lowered = untaken_bounds_doc("c1/medium", "c2/medium", None);

    let patch = take_caps(&state, &mut inbox, "1793534500000-settings-low", &lowered);

    let next = patch.state.unwrap();
    assert_eq!(next.items[&fifteen].tier, Some(cell("c3/high")), "started");
    assert_eq!(
        next.items[&item_id("acme-demo-16")].tier,
        Some(cell("c2/medium")),
        "not started: the clamp now"
    );
}

/// Task 6c (spec §8.6): a FAIL on the ceiling's cell starts nothing: the Item blocks "<reason>
/// (stopped at <cell>)", its Worker `failed`, no start counted, and the ceiling card offers the
/// step past it, its evidence the card's own line below the top class.
#[test]
fn fail_at_the_ceiling_asks_the_card() {
    let (state, inbox) = running_on("c2/high", "c2/high");
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";

    let (patch, _) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    assert!(
        patch
            .work
            .iter()
            .all(|work| !matches!(work, Work::Stop { .. } | Work::Dispatch { .. })),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("the migration conflicts with #4 (stopped at sonnet/high)")
    );
    assert_eq!(worker_of(&next, "acme-demo-15").state, WorkerState::Failed);
    let qid = qid("ceiling-acme-demo-15-1");
    assert!(patch.asked.contains(&qid), "{:?}", patch.asked);
    let Question::Choice {
        question,
        evidence,
        options,
        ..
    } = &next.questions[&qid]
    else {
        panic!("a choice");
    };
    assert_eq!(
        question,
        "#15 stopped on sonnet/high: the migration conflicts with #4. Try once on opus/high?"
    );
    assert_eq!(options, &["Leave it blocked", "Try once on opus/high"]);
    assert_eq!(evidence, crate::domain::routing::CEILING_EVIDENCE);
}

/// Task 6b's re-review: a floor raised, then lowered, by a `repoSettings` doc moves an
/// unstarted Item's Tier through `routes_committed`, never the started one's.
#[test]
fn a_floor_raised_then_lowered_moves_an_unstarted_items_tier() {
    let (mut state, inbox) = rated_past_gate("c3/high", "c1/medium", &[]);
    let started = dispatched(&state, &inbox);
    let fifteen = item_id("acme-demo-15");
    state
        .items
        .insert(fifteen.clone(), started.items[&fifteen].clone());
    state.workspace.last_mut().unwrap().agents_at_once = 1;
    let mut inbox = inbox;
    let raised = untaken_bounds_doc("c2/high", "c3/high", None);

    let up = take_caps(&state, &mut inbox, "1793534500000-settings-up", &raised)
        .state
        .unwrap();
    let lowered = untaken_bounds_doc("c1/medium", "c3/high", None);
    let down = take_caps(&up, &mut inbox, "1793534500001-settings-down", &lowered)
        .state
        .unwrap();

    let sixteen = item_id("acme-demo-16");
    assert_eq!(
        (up.items[&sixteen].tier, down.items[&sixteen].tier),
        (Some(cell("c2/high")), Some(cell("c1/medium")))
    );
    assert_eq!(up.items[&fifteen].tier, Some(cell("c3/high")), "started");
}
