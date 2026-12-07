//! Task 6c (spec §8.6): a Worker's FAIL, its held escalation and hand-over note, the stop at
//! the ceiling (issue #108: no card past it; an older store's card is refused), `retry`'s step,
//! an Agent's and a cherry-pick's own counts.

use super::*;
use crate::domain::item::PendingWork;
use crate::domain::question::Question;
use crate::domain::routing::{CardAnswer, Route, RoutingEvent, Trigger};

const ITEM: &str = "acme-demo-15";
const TEXT: &str = "The column cannot go in.\nBLOCKED: the migration conflicts";

fn route_of(state: &HudState) -> &Route {
    state.items[&item_id(ITEM)].route.as_ref().unwrap()
}

fn landed(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> HudState {
    apply_at(state, inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap()
}

/// The Worker's next `BLOCKED:` turn (its reason answered No before: no proposal again).
fn failed_again(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    apply_at(state, inbox, &polled(ended_row(), TEXT, None)).unwrap()
}

/// A `c1/medium` Worker that failed three times under the default ceiling (`c3/high`): two
/// escalations landed (`c2/high`, then `c3/high`), and the third FAIL's patch.
fn third_fail() -> (Patch, BTreeMap<InboxId, InboxDoc>, Vec<HudState>) {
    let (state, inbox) = running_on_the_cell("c1/medium");
    let (first, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let one = landed(&first.state.unwrap(), &inbox);
    let two = landed(&failed_again(&one, &inbox).state.unwrap(), &inbox);
    let third = failed_again(&two, &inbox);
    (third, inbox, vec![one, two])
}

/// `state` (Item 15 blocked at its cell) with an older store's open ceiling card offering
/// `c4/high`, as a store from before issue #108 holds it, and the card's id.
fn stored_card(state: &HudState) -> (HudState, QuestionId) {
    let mut state = state.clone();
    let card: Question = serde_json::from_value(json!({
        "kind": "choice",
        "item": ITEM,
        "question": "#15 stopped on opus/high: the migration conflicts. Try once on fable/high?",
        "recommended": "Leave it blocked",
        "evidence": "",
        "options": ["Leave it blocked", "Try once on fable/high"],
        "draft": null,
        "askedAt": "2026-11-01T12:00:00.000Z"
    }))
    .unwrap();
    let qid = qid("ceiling-acme-demo-15-1");
    state.questions.insert(qid.clone(), card);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.route.as_mut().unwrap().stored_offer(
        cell("c4/high"),
        Trigger::Blocked,
        "the migration conflicts",
        TEXT,
    );
    (state, qid)
}

/// The answer `text` to Item 15's open ceiling card `qid` in `state`, taken.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    text: &str,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = answer_to(state, qid, text);
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id, doc);
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

/// Issue #108: the third FAIL stops the Item at the ceiling, with no card past it.
#[test]
fn the_third_try_is_the_last_then_the_item_stops() {
    let (third, _, tries) = third_fail();

    assert_eq!(
        tries
            .iter()
            .map(|state| (
                state.items[&item_id(ITEM)].tier,
                route_of(state).escalations()
            ))
            .collect::<Vec<_>>(),
        [(Some(cell("c2/high")), 1), (Some(cell("c3/high")), 2)]
    );
    assert_eq!(
        third.work,
        [turn_end_stop()],
        "no third escalation, the turn end's stop only"
    );
    assert!(third.asked.is_empty(), "no card: {:?}", third.asked);
    let next = third.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some("the migration conflicts (stopped at opus/high)")
    );
    assert!(
        !next
            .questions
            .keys()
            .any(|qid| qid.as_str().starts_with("ceiling-")),
        "{:?}",
        next.questions.keys()
    );
}

/// Issue #108: an older store's ceiling card's "Try once" is refused: nothing starts, the
/// offer goes, the Item stays blocked, and the answer says to raise the ceiling instead.
#[test]
fn an_older_cards_try_once_is_refused_and_starts_nothing() {
    let (third, inbox, _) = third_fail();
    let (asked, card) = stored_card(&third.state.unwrap());

    let (patch, _) = answered(&asked, &inbox, &card, "Try once on fable/high");

    assert_eq!(patch.work, Vec::<Work>::new());
    assert_eq!(
        note_of_any(patch.inbox.values().next().unwrap()),
        Some(crate::domain::answers::CEILING_REFUSED)
    );
    assert!(
        patch.events.iter().any(|line| matches!(
            line.event,
            RoutingEvent::Card {
                answer: Some(CardAnswer::No),
                ..
            }
        )),
        "{:?}",
        patch.events
    );
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Blocked);
    assert_eq!(next.items[&item_id(ITEM)].tier, Some(cell("c3/high")));
    assert_eq!(
        (route_of(&next).offered(), route_of(&next).pending()),
        (None, None)
    );
}

/// Issue #108: a `retry` at the ceiling starts nothing and says how to go higher.
#[test]
fn retry_at_the_ceiling_notes_nothing_above() {
    let (third, inbox, _) = third_fail();
    let state = third.state.unwrap();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some("nothing above opus/high within the highest model: raise it in Settings to go higher")
    );
    assert_eq!(patch.work, Vec::<Work>::new());
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
}

#[test]
fn an_older_cards_leave_it_blocked_is_taken_with_no_note() {
    let (third, inbox, _) = third_fail();
    let (asked, card) = stored_card(&third.state.unwrap());

    let (patch, _) = answered(&asked, &inbox, &card, "Leave it blocked");

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert_eq!(note_of_any(patch.inbox.values().next().unwrap()), None);
    let left = patch.state.unwrap();
    assert_eq!(left.items[&item_id(ITEM)].class, Class::Blocked);
    assert_eq!(route_of(&left).offered(), None);
}

#[test]
fn the_new_session_gets_the_handover_note_once_across_a_restart() {
    let (state, inbox) = running();
    let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let committed = escalated.state.unwrap();
    let worker = worker_of(&committed, ITEM);
    let Some(PendingWork::Restart { start, .. }) = &worker.pending else {
        panic!("{:?}", worker.pending);
    };
    assert!(matches!(start, StartKind::Escalation { .. }), "{start:?}");
    let again = crate::domain::commands::pending_work(&item_id(ITEM), worker, true);
    assert!(
        matches!(&again, Some(Work::Stop { then: Some(then), .. })
            if matches!(**then, Work::Dispatch { kind: StartKind::Escalation { .. }, orphan: true, .. })),
        "{again:?}"
    );
    assert!(crate::domain::worker::handover_of(&committed.items[&item_id(ITEM)]).is_some());

    let ran = landed(&committed, &inbox);
    let twice = apply_at(&ran, &inbox, &started(ITEM, true))
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| ran.clone());

    assert!(crate::domain::worker::handover_of(&ran.items[&item_id(ITEM)]).is_none());
    assert_eq!(route_of(&twice).escalations(), 1);
    assert_eq!(
        lines_of(
            &twice,
            ITEM,
            "retried on opus/high: blocked: the migration conflicts"
        ),
        1
    );
}

#[test]
fn a_stored_pending_escalation_without_its_new_fields_still_decodes() {
    let stored: PendingWork = serde_json::from_value(json!({
        "type": "restart", "stop": "job-1",
        "start": {"type": "escalation", "reason": "tests are red"}
    }))
    .unwrap();
    assert!(
        matches!(&stored, PendingWork::Restart { start: StartKind::Escalation { reason }, .. }
            if reason == "tests are red")
    );
    let route: Route = serde_json::from_value(json!({
        "rated": "c2/high", "current": "c2/high",
        "pending": {"target": "c3/high", "trigger": "blocked", "reason": "x", "last": "y"}
    }))
    .unwrap();
    let pending = route.pending().unwrap();
    assert_eq!(
        (pending.target(), pending.is_granted(), pending.last()),
        (cell("c3/high"), false, "y")
    );
}

#[test]
fn under_the_write_guard_an_escalation_is_a_would_start_line() {
    let (state, inbox) = running();
    let mut next = state.clone();

    let ended = super::super::blocked_end(
        &state,
        &inbox,
        &item_id(ITEM),
        &mut next,
        (Trigger::Blocked, "the migration conflicts"),
        &now(),
        (true, &state),
    );

    assert!(ended.work.is_empty(), "{:?}", ended.work);
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some("would start gh-15"));
    assert_eq!(lines_of(&next, ITEM, "would start gh-15"), 1);
    assert_eq!(
        worker_of(&next, ITEM).state,
        worker_of(&state, ITEM).state,
        "nothing stopped"
    );
    assert_eq!(
        route_of(&next)
            .pending()
            .map(crate::domain::routing::PendingEscalation::target),
        Some(cell("c3/high")),
        "the escalation waits with its note"
    );
    assert!(
        matches!(
            ended.events.as_slice(),
            [line] if matches!(line.event, RoutingEvent::Held {
                held: crate::domain::routing::HeldBy::Guard, ..
            })
        ),
        "the log records the held start as held: {:?}",
        ended.events
    );
}

#[test]
fn a_cherry_picks_blocked_before_its_pr_counts_on_its_own_route() {
    let (mut state, inbox) = running();
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.cherry_pick_of = Some(31);
    item.class = Class::CherryPick;
    item.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
    let mut route = Route::cherry_pick(&bounds);
    route.start_made(&bounds, &now());
    route.start_landed();
    item.route = Some(route);
    let mut next = state.clone();

    let ended = super::super::blocked_end(
        &state,
        &inbox,
        &item_id(ITEM),
        &mut next,
        (Trigger::Blocked, "the pick conflicts"),
        &now(),
        (false, &state),
    );

    let (_, then) = stop_of(&ended);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::CherryPick { .. },
                ..
            })
        ),
        "{then:?}"
    );
    assert!(crate::domain::worker::routes_committed(
        &state,
        &mut next,
        &inbox,
        &[],
        &now()
    ));
    let ran = landed(&next, &inbox);
    let route = route_of(&ran);
    assert_eq!(
        (route.rated(), route.current(), route.escalations()),
        (cell("c2/medium"), cell("c3/high"), 1),
        "its own route, counted"
    );
}

/// An older store's card belongs to the try that failed: once a message resumed that Worker
/// and its session ended `PR:`, the route waits on nothing and a later answer is `superseded`.
#[test]
fn a_pr_after_the_card_supersedes_its_try_once() {
    let (state, inbox) = running_on_the_cell("c3/high");
    let (blocked, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let (mut resumed, card) = stored_card(&blocked.state.unwrap());
    let worker = resumed
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.last_result = None;

    let pr = ready_and_published(&resumed, &inbox, 9);

    let route = route_of(&pr);
    assert_eq!((route.offered(), route.pending()), (None, None));
    let (late, _) = answered(&pr, &inbox, &card, "Try once on fable/high");
    assert_eq!(
        note_of_any(late.inbox.values().next().unwrap()),
        Some("superseded")
    );
    assert_eq!(late.work, Vec::<Work>::new());
}

/// A start the dev server's failure took back keeps its note: the dispatch starts the Item
/// again as a first start, whose fill still hands over, and its landing counts once.
#[test]
fn a_taken_back_escalation_keeps_its_note_for_the_dispatchs_start() {
    let (state, inbox) = running();
    let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let committed = escalated.state.unwrap();
    let down = apply_at(
        &committed,
        &inbox,
        &result(
            START,
            WorkOutcome::DevServer {
                repo: RepoName::new("acme/demo").unwrap(),
                outcome: Err("exit 1: port taken".to_owned()),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    // Taken back, and (no repository is down in this context) made again by the commit's
    // dispatch as a first start, its restart's pending work gone.
    let worker = worker_of(&down, ITEM);
    assert_eq!(
        (worker.state, worker.id.as_deref(), worker.pending.as_ref()),
        (WorkerState::Working, None, None),
        "{worker:?}"
    );
    let note = |state: &HudState| {
        crate::domain::worker::handover_of(&state.items[&item_id(ITEM)])
            .map(|pending| pending.reason().to_owned())
    };
    assert_eq!(note(&down), Some("the migration conflicts".to_owned()));
    assert_eq!(down.items[&item_id(ITEM)].tier, Some(cell("c3/high")));
    let again = down;
    let ran = landed(&again, &inbox);
    assert_eq!(note(&ran), None);
    assert_eq!(route_of(&ran).escalations(), 1);
    assert_eq!(
        lines_of(
            &ran,
            ITEM,
            "retried on opus/high: blocked: the migration conflicts"
        ),
        1
    );
}

/// A taken `repoSettings` doc of `acme/demo` with `floor` and `ceiling`, taken at `done_at`.
fn bounds_doc(floor: &str, ceiling: &str, done_at: &str) -> InboxDoc {
    serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
        "workerFloor": floor, "workerCeiling": ceiling,
        "at": done_at, "doneAt": done_at, "note": null}))
    .unwrap()
}

/// `state` after a Settled under `inbox`: the routes follow the settings now.
fn settled(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> HudState {
    apply_at(state, inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| state.clone())
}

/// Review I1: a ceiling lowered after the FAIL moves the route's next cell, never the cell the
/// session ran on: `retry` names `opus/high`, and nothing is above it within the ceiling
/// (issue #108).
#[test]
fn retry_after_a_lowered_ceiling_steps_from_the_cell_that_ran() {
    let (state, inbox) = running_on_the_cell("c3/high");
    let (blocked, mut inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    inbox.insert(
        id("1793534400950-settings-low"),
        bounds_doc("c1/medium", "c2/high", "2026-11-01T12:30:00.000Z"),
    );
    let lowered = settled(&blocked.state.unwrap(), &inbox);
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&lowered, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some("nothing above opus/high within the highest model: raise it in Settings to go higher")
    );
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
}

/// Review I1: a ceiling raised after the FAIL lets `retry` step from the cell the session ran
/// on (`c2/high`) to `c3/high`, which never ran, never skipping it for `c4/high`.
#[test]
fn retry_after_a_raised_ceiling_steps_from_the_cell_that_ran() {
    let (mut state, mut inbox) = running();
    inbox.insert(
        id("1793534400940-settings-low"),
        bounds_doc("c1/medium", "c2/high", "2026-11-01T11:30:00.000Z"),
    );
    let low = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().tier = cell("c3/high");
    let mut route = Route::new(cell("c3/high"), &low);
    route.start_made(&low, &now());
    route.start_landed();
    item.tier = Some(route.current());
    item.route = Some(route);
    let (blocked, mut inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    inbox.insert(
        id("1793534400950-settings-up"),
        bounds_doc("c1/medium", "c3/high", "2026-11-01T12:30:00.000Z"),
    );
    let raised = settled(&blocked.state.unwrap(), &inbox);
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&raised, &inbox, &doc_id, &retry);

    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::Escalation { .. },
                ..
            })
        ),
        "{then:?}"
    );
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].tier,
        Some(cell("c3/high"))
    );
}

/// Task 6c's re-review (debt a): after a FAIL, a Worker resumed in place that blocks right after
/// the user's Deny blocks with no step, and a `retry` keeps that block's reason, never the
/// FAIL's.
#[test]
fn a_deny_block_after_a_fail_names_its_own_reason_on_retry() {
    let (third, inbox, _) = third_fail();
    let state = third.state.unwrap();
    let mut resumed = state.clone();
    let worker = resumed
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Blocked;
    worker.blocked_after_deny = true;
    let mut next = resumed.clone();
    crate::domain::rules::blocked_end(
        &resumed,
        &inbox,
        &item_id(ITEM),
        &mut next,
        (Trigger::Blocked, "the check needs left-pad"),
        &now(),
        (false, &resumed),
    );
    assert_eq!(
        route_of(&next).failed_for(),
        Some("the check needs left-pad")
    );
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&next, &inbox, &doc_id, &retry);

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert_eq!(
        route_of(&next).failed_for(),
        Some("the check needs left-pad"),
        "the block's own reason stays"
    );
}

/// Task 6c's re-review (debt b): a resumed Worker's next turn that reads a result drops the
/// last message an earlier `BLOCKED:` turn left, so a later `retry` never hands that turn over.
#[test]
fn a_resumed_workers_next_result_drops_the_old_last_message() {
    let (mut state, inbox) = running_on_the_cell("c2/high");
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.last_message = Some("BLOCKED: the migration conflicts".to_owned());
    worker.delivered = true;

    let patch = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which time zone?", None),
    )
    .unwrap();

    assert_eq!(worker_of(&patch.state.unwrap(), ITEM).last_message, None);
}

/// Task 6d (spec §8.6): a fix for the session an older store's ceiling card granted never
/// resumes it: the old row is stopped and a new session starts on the PR's branch on the fix
/// round's cell (`c1/medium`, the rated cell), the grant ended, so a "try once" never runs a
/// second time through a fix.
#[test]
fn a_fix_for_a_granted_session_starts_a_new_session_on_the_fix_cell() {
    let (granted, inbox) = granted_session();
    assert_eq!(
        route_of(&granted).granted(),
        Some(cell("c3/high")),
        "within the ceiling (issue #108)"
    );
    let opened = ready_and_published(&granted, &inbox, 31);
    let thread = result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(crate::domain::pr_facts::examples::read_of_case(
                "a person's open thread",
            )),
        },
    );

    let patch = apply_at(&opened, &inbox, &thread).unwrap();

    let (stopped, then) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15");
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::Branch { .. },
                ..
            })
        ),
        "a new session, never a resume: {then:?}"
    );
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].tier, Some(cell("c1/medium")));
    assert_eq!(route_of(&next).granted(), None);

    // A new Run's carry drops the route's grant ("try once" was for that Run's try) and keeps
    // the `in-review` Item's ended Worker: its granted session is still never resumed.
    let mut carried = opened.clone();
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let it = carried.items.get_mut(&item_id(ITEM)).unwrap();
    let route = it.route.as_mut().unwrap();
    *route = route.new_run(&bounds);
    it.tier = Some(route.current());

    let patch = apply_at(&carried, &inbox, &thread).unwrap();

    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::Branch { .. },
                ..
            })
        ),
        "a new session after a new Run too: {then:?}"
    );
}

/// The granted session of an older store (its ceiling card's "Try once" on `c4/high`, taken
/// before issue #108), its start committed now and landed: within the ceiling, `c3/high`.
fn granted_session() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (third, inbox, _) = third_fail();
    let (mut state, _) = stored_card(&third.state.unwrap());
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .route
        .as_mut()
        .unwrap()
        .stored_grant();
    let mut next = state.clone();
    let it = next.items.get_mut(&item_id(ITEM)).unwrap();
    crate::domain::commands::escalate(
        &item_id(ITEM),
        it,
        "the migration conflicts",
        None,
        &inbox,
        &now(),
        crate::domain::flow::PlanRule::RatingAsks,
    );
    crate::domain::worker::routes_committed(&state, &mut next, &inbox, &[], &now());
    (landed(&next, &inbox), inbox)
}

/// Review I1 of Task 6d (the user's rule: no Worker runs above the ceiling without a Yes on its
/// card; a grant is for one session): the granted session's `PR:` ends the grant, so a `retry`
/// after its PR closed unmerged starts on the clamped cell, never the granted one.
#[test]
fn a_retry_after_the_granted_sessions_pr_closed_starts_on_the_clamped_cell() {
    let (granted, inbox) = granted_session();
    let opened = ready_and_published(&granted, &inbox, 31);
    let closed = apply_at(
        &opened,
        &inbox,
        &result(
            START,
            WorkOutcome::PrRead {
                item: item_id(ITEM),
                number: 31,
                read: Ok(crate::domain::pr_facts::PrRead::Closed),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        closed.items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::follow::PR_CLOSED)
    );
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&closed, &inbox, &doc_id, &retry);

    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::First,
                ..
            })
        ),
        "{then:?}"
    );
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].tier, Some(cell("c3/high")));
}

/// A message `text` to Item 15, untaken.
fn message_doc(text: &str) -> (InboxId, InboxDoc) {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": text, "attachments": [],
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400600-message-m"), doc)
}

/// The Branch start among `work`, after a Stop or alone.
fn branch_of(work: &[Work]) -> Option<&StartKind> {
    work.iter().find_map(|work| match work {
        Work::Dispatch {
            kind: kind @ StartKind::Branch { .. },
            ..
        } => Some(kind),
        Work::Stop {
            then: Some(then), ..
        } => match then.as_ref() {
            Work::Dispatch {
                kind: kind @ StartKind::Branch { .. },
                ..
            } => Some(kind),
            _ => None,
        },
        _ => None,
    })
}

/// Whether `work` resumes a session (`--resume`), after a Stop or alone.
fn resumes(work: &[Work]) -> bool {
    work.iter().any(|work| match work {
        Work::Resume { .. } => true,
        Work::Stop {
            then: Some(then), ..
        } => matches!(then.as_ref(), Work::Resume { .. }),
        _ => false,
    })
}

/// [`granted_session`] after its `PR:` turn: `done`, `in-review` on PR #31, whose read found
/// its branch `gh-15`.
fn granted_pr() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (granted, inbox) = granted_session();
    let mut opened = ready_and_published(&granted, &inbox, 31);
    let pr = opened
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.head_ref = Some("gh-15".to_owned());
    (opened, inbox)
}

/// Review I2 of Task 6d (a message is no Yes on the card): a message to the ended granted
/// session starts a new session on the PR's branch, on the fix cell, the message its text and
/// its doc staged; never a resume of the granted session.
#[test]
fn a_message_to_an_ended_granted_session_starts_a_new_session_on_the_fix_cell() {
    let (opened, inbox) = granted_pr();
    let (doc_id, message) = message_doc("Also handle the empty list.");

    let patch = taken_patch(&opened, &inbox, &doc_id, &message);

    assert!(!resumes(&patch.work), "{:?}", patch.work);
    let Some(StartKind::Branch { text, doc, .. }) = branch_of(&patch.work) else {
        panic!("{:?}", patch.work)
    };
    assert_eq!(
        (text.as_str(), doc.as_ref()),
        ("Also handle the empty list.", Some(&doc_id))
    );
    assert!(patch.inbox[&doc_id].done_at().is_some(), "taken");
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].tier, Some(cell("c1/medium")));
}

/// Task 6d's re-review: a message to an ended granted session with no PR has no branch to start
/// a new session on: it is taken with `GRANT_SPENT`, nothing started nor resumed.
#[test]
fn a_message_to_an_ended_granted_session_with_no_pr_is_noted_grant_spent() {
    let (mut granted, inbox) = granted_session();
    let it = granted.items.get_mut(&item_id(ITEM)).unwrap();
    assert!(it.pr.is_none());
    it.worker.as_mut().unwrap().state = WorkerState::Failed;
    it.class = Class::Blocked;
    let (doc_id, message) = message_doc("Also handle the empty list.");

    let patch = taken_patch(&granted, &inbox, &doc_id, &message);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::answers::GRANT_SPENT)
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
}

/// Task 6d's re-review: a message to an ended granted session whose PR's branch no read found
/// yet waits, untaken: nothing starts on a branch the engine does not know.
#[test]
fn a_message_to_a_granted_session_waits_for_its_prs_branch_read() {
    let (mut opened, inbox) = granted_pr();
    let it = opened.items.get_mut(&item_id(ITEM)).unwrap();
    it.pr.as_mut().unwrap().head_ref = None;
    let (doc_id, message) = message_doc("Also handle the empty list.");
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), message.clone());

    let taking = in_context(&now(), &[], |ctx| {
        take(&opened, &docs, &doc_id, &message, ctx, BoardCommit::Landed)
    });

    // The final wave's T4: the wait writes its `next` line, as the gate's and a dev server's
    // do; the doc stays untaken, and the same take again commits nothing.
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}")
    };
    assert!(patch.inbox.is_empty(), "untaken: {:?}", patch.inbox);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let waiting = patch.state.unwrap();
    assert_eq!(
        waiting.items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::relay::waits_for_its_branch(31).as_str())
    );
    let again = in_context(&now(), &[], |ctx| {
        take(&waiting, &docs, &doc_id, &message, ctx, BoardCommit::Landed)
    });
    assert!(again.is_none(), "{again:?}");
}

/// Whole-branch review M7: a message to an ended granted session whose PR's first read after
/// its `PR:` line ended it (merged: `done`; closed: `blocked` "PR closed") never waits for a
/// branch read that will not come: it is taken with `GRANT_SPENT`.
#[test]
fn a_message_to_a_granted_session_whose_pr_ended_is_noted_grant_spent() {
    for (class, next) in [
        (Class::Done, None),
        (Class::Blocked, Some(crate::domain::follow::PR_CLOSED)),
    ] {
        let (mut opened, inbox) = granted_pr();
        let it = opened.items.get_mut(&item_id(ITEM)).unwrap();
        it.pr.as_mut().unwrap().head_ref = None;
        it.class = class;
        it.next = next.map(str::to_owned);
        let (doc_id, message) = message_doc("Also handle the empty list.");

        let patch = taken_patch(&opened, &inbox, &doc_id, &message);

        assert_eq!(
            note_of_any(&patch.inbox[&doc_id]),
            Some(crate::domain::answers::GRANT_SPENT),
            "{class:?}"
        );
        assert!(patch.work.is_empty(), "{class:?}: {:?}", patch.work);
    }
}

/// Whole-branch review M7, the other side: a Run-blocked Item on an open PR whose branch no
/// read found yet still waits: its Open read writes the branch (Ruling 3B-P11).
#[test]
fn a_message_to_a_granted_session_blocked_on_an_open_pr_still_waits() {
    let (mut opened, inbox) = granted_pr();
    let it = opened.items.get_mut(&item_id(ITEM)).unwrap();
    it.pr.as_mut().unwrap().head_ref = None;
    it.class = Class::Blocked;
    it.next = Some("blocked: the tests need a database".to_owned());
    let (doc_id, message) = message_doc("Also handle the empty list.");

    let patch = taken_patch(&opened, &inbox, &doc_id, &message);

    assert!(patch.inbox.is_empty(), "untaken: {:?}", patch.inbox);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::relay::waits_for_its_branch(31).as_str())
    );
}

/// Task 6d's re-review: a fork PR's new session for a message to an ended granted session
/// starts on the fork's head repository.
#[test]
fn a_message_to_a_granted_session_on_a_fork_pr_starts_on_the_fork() {
    let (mut opened, inbox) = granted_pr();
    let fork = RepoName::new("globex/demo").unwrap();
    let it = opened.items.get_mut(&item_id(ITEM)).unwrap();
    it.pr.as_mut().unwrap().head_repo = Some(fork.clone());
    let (doc_id, message) = message_doc("Also handle the empty list.");

    let patch = taken_patch(&opened, &inbox, &doc_id, &message);

    let Some(StartKind::Branch { fork: started, .. }) = branch_of(&patch.work) else {
        panic!("{:?}", patch.work)
    };
    assert_eq!(started.as_ref(), Some(&fork));
}

/// Review I2: a message queued while the granted session worked is not delivered to it when it
/// ends; once its PR's read found the branch, a new session on it takes the message, never a
/// resume.
#[test]
fn a_message_queued_for_the_granted_session_starts_a_new_session_when_it_ends() {
    let (granted, inbox) = granted_session();
    let (doc_id, message) = message_doc("Also handle the empty list.");
    let queued = taken_patch(&granted, &inbox, &doc_id, &message);
    assert!(queued.inbox.is_empty(), "queued, untaken");
    let mut inbox = inbox;
    inbox.insert(doc_id.clone(), message);
    let state = queued.state.unwrap_or(granted);
    let ready = apply_at(&state, &inbox, &polled(ended_row(), READY_TAIL, None)).unwrap();
    assert!(!resumes(&ready.work), "{:?}", ready.work);
    let ended = published(&ready.state.unwrap(), &inbox, 31);
    let draft = result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(crate::domain::pr_facts::examples::read_of_case("a draft")),
        },
    );

    let patch = apply_at(&ended, &inbox, &draft).unwrap();

    assert!(!resumes(&patch.work), "{:?}", patch.work);
    assert!(
        matches!(branch_of(&patch.work), Some(StartKind::Branch { doc: Some(doc), .. }) if *doc == doc_id),
        "{:?}",
        patch.work
    );
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].tier,
        Some(cell("c1/medium"))
    );
}

/// Review I2: an answer to the granted session's own Question is the same try: it is resumed in
/// place, as any Worker's answer is.
#[test]
fn an_answer_to_the_granted_sessions_question_resumes_it_in_place() {
    let (granted, inbox) = granted_session();
    let text = "QUESTION: Which schema?";
    let asked = apply_at(&granted, &inbox, &polled(ended_row(), text, None)).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let (_, answer) = answer_to(&asked, &qid, "the new one");
    let doc_id = id("1793534400700-answer-q");
    let read = taken_patch(&asked, &inbox, &doc_id, &answer);
    assert_eq!(
        read.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
    let mut inbox = inbox;
    inbox.insert(doc_id.clone(), answer);

    let patch = apply_at(&asked, &inbox, &polled(ended_row(), text, None)).unwrap();

    assert!(resumes(&patch.work), "{:?}", patch.work);
    assert!(branch_of(&patch.work).is_none(), "{:?}", patch.work);
}

// Ported to the agents at once (user-flow P3 Task 1, Ruling R3): a reached Max starts made
// "no room"; every slot taken does now.

/// Spec §8.6: the FAIL's note waits on the route, whatever holds its start, and the Item's
/// next start carries it: a start that failed, then the window card's hold (Task 6e). (Its no
/// room went with the batch's agents at once, issue #35: a FAIL's escalation takes back its
/// Worker's own place.)
#[test]
fn a_held_escalation_keeps_its_note_through_a_failed_start_and_a_window_card() {
    let (state, inbox) = running();

    let (sent, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));

    let retried = sent.state.unwrap();
    let note = |state: &HudState| {
        crate::domain::worker::handover_of(&state.items[&item_id(ITEM)])
            .map(|pending| (pending.reason().to_owned(), pending.last().to_owned()))
    };
    let kept = Some(("the migration conflicts".to_owned(), TEXT.to_owned()));
    assert_eq!(note(&retried), kept);
    assert_eq!(route_of(&retried).escalations(), 0);
    assert_eq!(retried.items[&item_id(ITEM)].tier, Some(cell("c3/high")));
    let (_, retry) = command("retry", Some(ITEM));

    // Its start failed: the note stays for the next start.
    let failed = apply_at(
        &retried,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::StartFailed {
                reason: "no claude".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(note(&failed), kept);

    // Task 6e: the week at 85 percent holds its `c3/high` start for the window card: the old
    // Worker's note stays on the route, and the card's Yes starts it with that note.
    let facts = crate::domain::dispatch::WindowFacts::default();
    let failed = with_reading(failed, Some(10), Some(85), NOW);
    let retry_id = id("1793534400500-command-r");
    let carded = taken_windowed(&failed, &inbox, &retry_id, &retry, &facts);
    assert!(dispatches(&carded).is_empty(), "{:?}", carded.work);
    assert_eq!(
        carded
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["usage-acme-demo-15-1"]
    );
    let carded_state = carded.state.unwrap();
    assert_eq!(carded_state.items[&item_id(ITEM)].class, Class::Blocked);
    assert_eq!(note(&carded_state), kept);
    assert_eq!(route_of(&carded_state).escalations(), 0);
    let mut inbox = inbox;
    inbox.insert(retry_id, retry.clone());
    inbox.extend(carded.inbox.clone());
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();
    let (yes_id, yes) = answer_to(&carded_state, &qid, "Yes");
    let started = taken_windowed(&carded_state, &inbox, &yes_id, &yes, &facts);
    assert_eq!(dispatches(&started), [ITEM], "{:?}", started.work);
    let started_again = started.state.unwrap();
    assert_eq!(note(&started_again), kept);
    let ran = landed(&started_again, &inbox);
    assert_eq!(note(&ran), None, "spent at its landing");
    assert_eq!(route_of(&ran).escalations(), 1, "counted once");
    assert_eq!(
        lines_of(
            &ran,
            ITEM,
            "retried on opus/high: blocked: the migration conflicts"
        ),
        1
    );
}

/// The final wave's T4: a message to the ended granted session that finds no room (Max starts
/// reached) is not taken with the held line: it stays queued, untaken, with that line as the
/// Item's `next`, and the dispatch starts its new session once room frees.
#[test]
fn a_message_to_a_granted_session_waits_for_room_then_starts() {
    let (mut opened, mut inbox) = granted_pr();
    every_slot_taken(&mut opened);
    let (doc_id, message) = message_doc("Also handle the empty list.");

    let patch = taken_patch(&opened, &inbox, &doc_id, &message);

    assert!(patch.inbox.is_empty(), "untaken: {:?}", patch.inbox);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let held = patch.state.unwrap();
    assert_eq!(held.items[&item_id(ITEM)].next, Some(slot_line()));

    let mut roomy = held;
    free_the_slot(&mut roomy);
    inbox.insert(doc_id.clone(), message);
    let started = apply_at(&roomy, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(
        matches!(branch_of(&started.work), Some(StartKind::Branch { doc: Some(doc), .. }) if *doc == doc_id),
        "{:?}",
        started.work
    );
    assert!(
        started
            .inbox
            .get(&doc_id)
            .is_some_and(|doc| doc.done_at().is_some()),
        "taken at its start"
    );
    let next = started.state.unwrap();
    assert_ne!(
        next.items[&item_id(ITEM)].next,
        Some(slot_line()),
        "the held line goes with the start"
    );
}
