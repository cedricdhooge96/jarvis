//! Spec §9.1 and §10 rule 3: the engine claims an Item's issue before its first start (the
//! user among its assignees, its card moved to the in-progress Status), once per Run, and no
//! outcome of the claim blocks or delays the start.

use super::*;
use crate::domain::card_catch_up::{self, Missed};
use crate::domain::claim::{self, Assigned};
use crate::domain::flow_step::FlowStep;
use crate::domain::pr_merge;

const ITEM: &str = "acme-demo-15";
const LOGIN: &str = "acme-demo";

/// The `Work::Claim`s of `patch` for Item `id`.
fn claims(patch: &Patch, id: &str) -> usize {
    patch
        .work
        .iter()
        .filter(|work| {
            matches!(work, Work::Claim { item, key, .. }
                if item.as_str() == id && Some(key) == item_key_of(id).as_ref())
        })
        .count()
}

/// Every `Work::Claim` of `patch`.
fn all_claims(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::Claim { .. }))
        .count()
}

/// The issue of an acme/demo Item `acme-demo-<n>`.
fn item_key_of(id: &str) -> Option<IssueKey> {
    let number = id.strip_prefix("acme-demo-")?.parse().ok()?;
    Some(issue_key("acme/demo", number))
}

/// [`past_gate`]'s Settled: acme-demo-15 and -16 start.
fn settled_past_gate() -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = past_gate();
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    (patch, inbox)
}

/// The claim of `ITEM` landed on `state` as `assigned`, its card moved as `moved`.
fn claimed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    assigned: Assigned,
    moved: Option<(String, HoldOutcome)>,
) -> Option<Patch> {
    apply_at(
        state,
        inbox,
        &result(
            START,
            WorkOutcome::Claimed {
                item: item_id(ITEM),
                login: LOGIN.to_owned(),
                assigned,
                moved,
            },
        ),
    )
}

/// The history of Item `id` in `state`, oldest first.
fn history_of<'a>(state: &'a HudState, id: &str) -> Vec<&'a str> {
    state.items[&item_id(id)].lines_since(None).collect()
}

#[test]
fn a_first_start_claims_in_the_same_patch() {
    let (patch, _) = settled_past_gate();

    assert!(dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
    assert_eq!(claims(&patch, ITEM), 1, "{:?}", patch.work);
    assert_eq!(claims(&patch, "acme-demo-16"), 1, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].step,
        Some(FlowStep::Claim),
        "the claim is in flight"
    );
    let inbox = BTreeMap::new();
    let landed = claimed(&next, &inbox, Assigned::Already, None)
        .unwrap()
        .state
        .unwrap();
    assert_eq!(landed.items[&item_id(ITEM)].step, Some(FlowStep::Implement));
}

#[test]
fn an_escalation_a_restart_a_branch_start_and_an_agent_claim_nothing() {
    // An escalation: `retry` of a live Worker steps its route.
    let (state, inbox) = running();
    let (doc_id, doc) = command("retry", Some(ITEM));
    let escalation = taken_patch(&state, &inbox, &doc_id, &doc);
    assert!(
        escalation.work.iter().any(|work| matches!(work,
            Work::Stop { then: Some(then), .. }
                if matches!(**then, Work::Dispatch { kind: StartKind::Escalation { .. }, .. }))
            || matches!(
                work,
                Work::Dispatch {
                    kind: StartKind::Escalation { .. },
                    ..
                }
            )),
        "{:?}",
        escalation.work
    );
    assert_eq!(
        all_claims(&escalation),
        0,
        "escalation: {:?}",
        escalation.work
    );

    // A restart: a resumed Run starts again the Worker whose `Started` never landed, its
    // claim landed before the engine stopped.
    let (mut state, inbox) = dispatched_state();
    for id in [ITEM, "acme-demo-16"] {
        let item = state.items.get_mut(&item_id(id)).unwrap();
        item.add_line(&now(), claim::already_assigned(LOGIN));
    }
    state.workspace.last_mut().unwrap().boarded = true;
    let resuming = resuming(&state, false).unwrap().state.unwrap();
    let restart = apply_at(&resuming, &inbox, &board_again()).unwrap();
    assert!(!dispatches(&restart).is_empty(), "{:?}", restart.work);
    assert_eq!(all_claims(&restart), 0, "restart: {:?}", restart.work);

    // A branch start: a message on a `resume` Item starts a Worker on its branch.
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker = None;
    item.class = Class::Resume;
    item.rating.as_mut().unwrap().resume_branch = "feat/15".to_owned();
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": "Rebase it on main.", "attachments": [],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let branch = taken_patch(&state, &inbox, &id("1793534400500-message-m"), &doc);
    assert!(
        branch.work.iter().any(|work| matches!(
            work,
            Work::Dispatch {
                kind: StartKind::Branch { .. },
                ..
            }
        )),
        "{:?}",
        branch.work
    );
    assert_eq!(all_claims(&branch), 0, "branch: {:?}", branch.work);

    // An Agent: the cause Agent of a `hand-off` Item.
    let (mut state, mut inbox) = agents_rated();
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut state, &mut inbox);
    let agent = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &result(START, WorkOutcome::Settled),
            ctx,
        )
    })
    .unwrap();
    assert!(
        agent.work.iter().any(|work| matches!(work,
            Work::Dispatch { item, kind: StartKind::Agent { .. }, .. } if item.as_str() == ITEM)),
        "{:?}",
        agent.work
    );
    assert_eq!(claims(&agent, ITEM), 0, "agent: {:?}", agent.work);
}

#[test]
fn a_request_item_claims_nothing() {
    let (mut state, inbox) = past_gate();
    state.items.shift_remove(&item_id("acme-demo-16"));
    let req = item_id("acme-demo-req-1");
    state.items.insert(
        req.clone(),
        rated(
            crate::domain::carry::examples::request("acme/demo", 1, "Add a CSV export"),
            "sonnet/high",
            "standard",
            Some("r1"),
        ),
    );

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(
        dispatches(&patch).contains(&req.as_str()),
        "{:?}",
        patch.work
    );
    assert_eq!(claims(&patch, ITEM), 1, "{:?}", patch.work);
    assert_eq!(
        all_claims(&patch),
        1,
        "the request claims nothing: {:?}",
        patch.work
    );
}

#[test]
fn under_the_guard_a_held_start_claims_nothing() {
    let (state, inbox) = past_gate();

    let patch = settled_guarded(&state, &inbox).unwrap();

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(all_claims(&patch), 0, "{:?}", patch.work);
}

#[test]
fn a_landed_claim_writes_its_lines() {
    let (patch, inbox) = settled_past_gate();
    let state = patch.state.unwrap();

    let moved = claimed(
        &state,
        &inbox,
        Assigned::Done,
        Some(("In Progress".to_owned(), HoldOutcome::Moved)),
    )
    .unwrap()
    .state
    .unwrap();

    let lines = history_of(&moved, ITEM);
    assert!(lines.contains(&"assigned acme-demo"), "{lines:?}");
    assert!(
        lines.contains(&pr_merge::moved_to("In Progress").as_str()),
        "{lines:?}"
    );

    let already = claimed(&state, &inbox, Assigned::Already, None)
        .unwrap()
        .state
        .unwrap();
    assert!(
        history_of(&already, ITEM).contains(&"already assigned to acme-demo"),
        "{:?}",
        history_of(&already, ITEM)
    );
}

#[test]
fn a_failed_assign_is_one_line_and_the_start_goes_on() {
    let (patch, inbox) = settled_past_gate();
    let state = patch.state.unwrap();
    let before = state.items[&item_id(ITEM)].clone();
    let refused = Assigned::Failed("Resource not accessible".to_owned());

    let failed = claimed(&state, &inbox, refused.clone(), None)
        .unwrap()
        .state
        .unwrap();

    let item = &failed.items[&item_id(ITEM)];
    assert!(
        history_of(&failed, ITEM).contains(&"could not assign acme-demo: Resource not accessible"),
        "{:?}",
        history_of(&failed, ITEM)
    );
    assert_eq!(item.class, before.class);
    assert_eq!(item.worker, before.worker);
    let again = claimed(&failed, &inbox, refused, None);
    let lines = again.and_then(|patch| patch.state).map_or_else(
        || history_of(&failed, ITEM).len(),
        |next| history_of(&next, ITEM).len(),
    );
    assert_eq!(lines, history_of(&failed, ITEM).len(), "no second line");
}

#[test]
fn a_retry_of_a_failed_start_does_not_claim_twice() {
    let (patch, inbox) = settled_past_gate();
    let state = patch.state.unwrap();
    let state = claimed(&state, &inbox, Assigned::Done, None)
        .unwrap()
        .state
        .unwrap();
    let failed = worker_result(
        ITEM,
        WorkerEvent::StartFailed {
            reason: "exit 1".to_owned(),
        },
    );
    let blocked = apply_at(&state, &inbox, &failed).unwrap().state.unwrap();
    assert_eq!(blocked.items[&item_id(ITEM)].class, Class::Blocked);

    let (doc_id, doc) = command("retry", Some(ITEM));
    let retried = taken_patch(&blocked, &inbox, &doc_id, &doc);

    assert!(dispatches(&retried).contains(&ITEM), "{:?}", retried.work);
    assert_eq!(all_claims(&retried), 0, "{:?}", retried.work);
}

#[test]
fn a_resumed_run_claims_again_only_what_has_no_line() {
    let (mut state, inbox) = dispatched_state();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.add_line(&now(), claim::assigned(LOGIN));
    state.workspace.last_mut().unwrap().boarded = true;
    let resuming = resuming(&state, false).unwrap().state.unwrap();

    let patch = apply_at(&resuming, &inbox, &board_again()).unwrap();

    assert_eq!(claims(&patch, ITEM), 0, "{:?}", patch.work);
    assert_eq!(claims(&patch, "acme-demo-16"), 1, "{:?}", patch.work);
}

/// Review fix round 1: Run 1's first start claimed #15 and its Worker lives on; a new Run 2
/// carries that Worker (its claim line from Run 1, before Run 2 began) and is resumed after a
/// restart. That Worker is no first start of Run 2: nothing is claimed again, with or without
/// a PR on the Item.
#[test]
fn a_resumed_run_claims_nothing_for_a_worker_carried_from_an_earlier_run() {
    for with_pr in [false, true] {
        let (patch, inbox) = settled_past_gate();
        let landed = apply_at(&patch.state.unwrap(), &inbox, &started(ITEM, false))
            .unwrap()
            .state
            .unwrap();
        // Run 1's claim landed an hour before Run 2 begins.
        let mut before = claimed(&landed, &inbox, Assigned::Done, None)
            .unwrap()
            .state
            .unwrap();
        let item = before.items.get_mut(&item_id(ITEM)).unwrap();
        let line = item.history.pop_last().unwrap().1;
        item.add_line(&at("2026-11-01T11:00:00.000Z"), line);
        if with_pr {
            item.pr = Some(crate::domain::item::Pr::opened(31));
        }
        before.workspace.last_mut().unwrap().state = BatchState::Closed;
        let (state, inbox) = begin(&before, "2-start-b");
        let rows = vec![row("acme/demo", 15), row("acme/demo", 16)];
        let hashes = [(ITEM, "h1"), ("acme-demo-16", "h2")];
        let mut boarded = apply_at(
            &state,
            &inbox,
            &result("2-start-b", read_of(rows.clone(), &hashes)),
        )
        .unwrap()
        .state
        .unwrap();
        assert!(
            boarded.items[&item_id(ITEM)]
                .worker
                .as_ref()
                .is_some_and(|worker| worker.state.is_live()),
            "Run 2 carries the live Worker"
        );
        boarded.workspace.last_mut().unwrap().boarded = true;
        let resuming = resuming(&boarded, false).unwrap().state.unwrap();
        let WorkOutcome::Board(read) = read_of(rows, &hashes) else {
            unreachable!("read_of() is a Board");
        };
        let again = result(
            "2-start-b",
            WorkOutcome::Board(BoardRead {
                resumed: true,
                ..read
            }),
        );

        let patch = apply_at(&resuming, &inbox, &again).unwrap();

        assert_eq!(
            claims(&patch, ITEM),
            0,
            "with_pr {with_pr}: {:?}",
            patch.work
        );
    }
}

#[test]
fn a_claimed_card_does_not_make_the_item_resume() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.add_line(&now(), claim::assigned(LOGIN));
    let before = item.clone();
    let mut in_progress = row("acme/demo", 15);
    in_progress.class = Class::Resume;

    let next = changed(
        &state,
        &inbox,
        change(vec![in_progress, row("acme/demo", 16)]),
    )
    .state
    .unwrap();

    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, before.class);
    assert_eq!(item.worker, before.worker);
}

/// A stopped Run whose acme-demo-15 (rated, text `h1`) has no Worker; `claim_line` is in its
/// history from before the Run, when given. And the new Run's Board read of it as an In
/// Progress card with no PR.
fn stopped_with(claim_line: Option<String>) -> (HudState, WorkOutcome) {
    let (mut state, _) = begin(&HudState::default(), START);
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    let mut item = rated(
        crate::domain::carry::examples::item("acme/demo", 15, "todo"),
        "sonnet/high",
        "standard",
        Some("h1"),
    );
    if let Some(line) = claim_line {
        item.add_line(&at("2026-11-01T11:00:00.000Z"), line);
    }
    state.items.insert(item_id(ITEM), item);
    let mut in_progress = row("acme/demo", 15);
    in_progress.class = Class::Resume;
    (state, read_of(vec![in_progress], &[(ITEM, "h1")]))
}

#[test]
fn a_new_run_starts_a_claimed_item_with_no_branch_as_a_first_start() {
    let (before, read) = stopped_with(Some(claim::assigned(LOGIN)));
    let (state, mut inbox) = begin(&before, "2-start-b");

    let boarded = apply_at(&state, &inbox, &result("2-start-b", read))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(boarded.items[&item_id(ITEM)].class, Class::Todo);
    let mut waiting = boarded;
    waiting.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut waiting, &mut inbox);
    let started = apply_at(&waiting, &inbox, &result("2-start-b", WorkOutcome::Settled)).unwrap();
    assert!(
        started.work.iter().any(|work| matches!(work,
            Work::Dispatch { item, kind: StartKind::First, .. } if item.as_str() == ITEM)),
        "{:?}",
        started.work
    );
    assert_eq!(claims(&started, ITEM), 1, "a new Run claims again");
}

#[test]
fn a_hand_moved_in_progress_card_stays_resume() {
    let (before, read) = stopped_with(None);
    let (state, inbox) = begin(&before, "2-start-b");

    let boarded = apply_at(&state, &inbox, &result("2-start-b", read))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(boarded.items[&item_id(ITEM)].class, Class::Resume);
}

/// D3 (P4 Task 4, the adviser's ruling): a start the engine sends as a first start in a new
/// batch takes a new copy of the flow; the old copy and its marks go at the board read.
#[test]
fn a_new_batchs_first_start_takes_a_new_copy_of_the_flow() {
    let (mut before, read) = stopped_with(Some(claim::assigned(LOGIN)));
    let old = crate::domain::flow::flow_of(
        &before,
        &BTreeMap::new(),
        "acme/demo",
        &crate::domain::FlowId::feature(),
    );
    let item = before.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow_run = Some(std::sync::Arc::new(old.clone()));
    item.retried_steps = vec![crate::domain::flow_step::BuiltInStep::Checks];
    let (state, mut inbox) = begin(&before, "2-start-b");
    super::flow_steps::set_step(&mut inbox, "feature", "review", &json!({"on": false}));

    let boarded = apply_at(&state, &inbox, &result("2-start-b", read))
        .unwrap()
        .state
        .unwrap();

    let item = &boarded.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.flow_run, None);
    assert_eq!(item.retried_steps, []);
    let mut waiting = boarded;
    waiting.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut waiting, &mut inbox);
    let started = apply_at(&waiting, &inbox, &result("2-start-b", WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    let copy = started.items[&item_id(ITEM)].flow_run.clone().unwrap();
    assert_ne!(*copy, old);
    assert_eq!(
        crate::domain::flow::step_verdict(
            &started,
            &inbox,
            (Some(&item_id(ITEM)), &started.items[&item_id(ITEM)]),
            crate::domain::flow_step::BuiltInStep::Review,
            None
        ),
        crate::domain::flow::Judged::Skipped(crate::domain::flow::SkipWhy::SwitchedOff)
    );
}

/// Final review I1 (Ruling R10): an Item that ended, whose history a trim cut past its claim
/// line, and that a new batch reads `todo` starts with a new copy of the flow and no grant of
/// its ended run (D3).
#[test]
fn an_ended_item_trimmed_past_its_claim_takes_a_new_copy_in_a_new_batch() {
    let (mut before, _) = stopped_with(None);
    let old = crate::domain::flow::flow_of(
        &before,
        &BTreeMap::new(),
        "acme/demo",
        &crate::domain::FlowId::feature(),
    );
    let item = before.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Done;
    for k in 0..600 {
        item.add_line(&at("2026-11-02T00:00:00.000Z"), format!("line {k}"));
    }
    item.history.trim_ended(|_| false);
    assert!(!claim::claimed_since(item, None), "the trim cut the claim");
    item.flow_run = Some(std::sync::Arc::new(old.clone()));
    item.granted_steps = vec![crate::domain::flow_step::BuiltInStep::Checks];
    let (state, mut inbox) = begin(&before, "2-start-b");
    let read = read_of(vec![row("acme/demo", 15)], &[(ITEM, "h1")]);

    let boarded = apply_at(&state, &inbox, &result("2-start-b", read))
        .unwrap()
        .state
        .unwrap();

    let item = &boarded.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.flow_run, None, "the ended run's copy goes");
    assert_eq!(item.granted_steps, [], "and its grants");
    let mut waiting = boarded;
    waiting.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut waiting, &mut inbox);
    let started = apply_at(&waiting, &inbox, &result("2-start-b", WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    let item = &started.items[&item_id(ITEM)];
    assert!(item.flow_run.is_some(), "the start takes a copy afresh");
    assert_eq!(item.granted_steps, []);
}

/// Final review I1: the trim of an ended history keeps its claim line, so an Item a new batch
/// reads again still reads as claimed.
#[test]
fn the_trim_of_an_ended_history_keeps_its_claim_line() {
    let (mut state, _) = stopped_with(Some(claim::assigned(LOGIN)));
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Done;
    for k in 0..600 {
        item.add_line(&at("2026-11-02T00:00:00.000Z"), format!("line {k}"));
    }

    crate::domain::clean_up::trim_ended_histories(&mut state);

    let item = &state.items[&item_id(ITEM)];
    assert_eq!(
        item.history.len(),
        crate::domain::item::ENDED_HISTORY_LINES + 1
    );
    assert!(claim::claimed_since(item, None));
    assert!(claim::ran_to_the_move(item));
}

// Issue #12: the claim asks before it adds the user to another person's issue.

/// The claim card of `ITEM` the claim of `state` asked, with the patch that asked it.
fn asked_first(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> (Patch, QuestionId) {
    let patch = claimed(
        state,
        inbox,
        Assigned::AsksFirst(vec!["ann".to_owned()]),
        None,
    )
    .unwrap();
    let asked = patch.asked.clone();
    assert_eq!(
        asked.iter().map(QuestionId::as_str).collect::<Vec<_>>(),
        ["claim-acme-demo-15-1"],
        "the claim card rings"
    );
    (patch, asked[0].clone())
}

#[test]
fn a_claim_of_another_persons_issue_asks_first_and_the_start_goes_on() {
    let (patch, inbox) = settled_past_gate();
    let state = patch.state.unwrap();
    let before = state.items[&item_id(ITEM)].clone();

    let (asked, card) = asked_first(&state, &inbox);

    assert_eq!(asked.work, Vec::<Work>::new(), "nothing is sent");
    let next = asked.state.unwrap();
    assert_eq!(
        next.questions[&card].text(),
        "#15 is assigned to ann. Add acme-demo too?"
    );
    let lines = history_of(&next, ITEM);
    assert!(
        lines.contains(&"asks before assigning acme-demo: assigned to ann"),
        "{lines:?}"
    );
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        item.step,
        Some(FlowStep::Implement),
        "the Worker implements"
    );
    assert_eq!(item.worker, before.worker);
    assert!(
        !claim::due(item, next.workspace.began_at()),
        "no later start claims it again"
    );
}

#[test]
fn the_claim_cards_yes_adds_the_user_beside_them() {
    let (patch, inbox) = settled_past_gate();
    let (asked, card) = asked_first(&patch.state.unwrap(), &inbox);
    let state = asked.state.unwrap();
    let (doc_id, doc) = answer_to(&state, &card, "Yes");

    let yes = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(
        yes.work,
        vec![Work::Claim {
            item: item_id(ITEM),
            key: item_key_of(ITEM).unwrap(),
            beside: claim::BesideOthers::Allowed,
        }]
    );
    assert_eq!(note_of_any(&yes.inbox[&doc_id]), None, "taken");
}

#[test]
fn the_claim_cards_no_leaves_the_issue_as_it_is() {
    let (patch, inbox) = settled_past_gate();
    let (asked, card) = asked_first(&patch.state.unwrap(), &inbox);
    let state = asked.state.unwrap();
    let (doc_id, doc) = answer_to(&state, &card, "No");

    let no = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(no.work, Vec::<Work>::new(), "nothing is sent");
    let next = no.state.unwrap();
    assert!(
        history_of(&next, ITEM).contains(&"left the assignees of #15 as they are: ann"),
        "{:?}",
        history_of(&next, ITEM)
    );
}

// Issue #44: a card the claim did not move catches up, and the claim says why it did not.

/// The `Work::CatchUpCard`s of `patch`: each Item and the move it missed.
fn catch_ups(patch: &Patch) -> Vec<(&str, Missed)> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::CatchUpCard { item, missed, .. } => Some((item.as_str(), *missed)),
            _ => None,
        })
        .collect()
}

/// acme-demo-15's row with its card at `status`.
fn row_at(status: &str) -> Row {
    let mut at = row("acme/demo", 15);
    at.fields.status = Some(status.to_owned());
    at
}

/// [`running`] with acme-demo-15's claim landed on a Setup with no Board words.
fn claimed_with_no_words() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let next = claimed(&state, &inbox, Assigned::Done, None)
        .unwrap()
        .state
        .unwrap();
    (next, inbox)
}

/// A `repoSetup` doc of acme/demo that sets the Agents' tests' Board words.
fn board_words_doc() -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({
        "kind": "repoSetup", "repo": "acme/demo", "rows": agents_rows(),
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400500-repo-setup-board"), doc)
}

/// What the catch-up of `ITEM` to `status` that came to `outcome` commits on `state`.
fn caught_up(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    status: &str,
    outcome: HoldOutcome,
) -> HudState {
    apply_at(
        state,
        inbox,
        &result(
            START,
            WorkOutcome::CardCaughtUp {
                item: item_id(ITEM),
                status: status.to_owned(),
                missed: Missed::Claim,
                outcome,
            },
        ),
    )
    .unwrap()
    .state
    .unwrap()
}

#[test]
fn a_claim_with_no_board_words_says_why_the_card_did_not_move() {
    let (next, _) = claimed_with_no_words();

    let lines = history_of(&next, ITEM);
    assert!(lines.contains(&"assigned acme-demo"), "{lines:?}");
    assert!(lines.contains(&card_catch_up::NO_BOARD_WORDS), "{lines:?}");

    // A claim that moved its card, or asked first, says nothing of the kind.
    let (state, inbox) = running();
    let moved = claimed(
        &state,
        &inbox,
        Assigned::Done,
        Some(("In Progress".to_owned(), HoldOutcome::Moved)),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(!history_of(&moved, ITEM).contains(&card_catch_up::NO_BOARD_WORDS));
    let asked = claimed(
        &state,
        &inbox,
        Assigned::AsksFirst(vec!["ann".to_owned()]),
        None,
    )
    .unwrap()
    .state
    .unwrap();
    assert!(!history_of(&asked, ITEM).contains(&card_catch_up::NO_BOARD_WORDS));
}

#[test]
fn adding_board_words_moves_the_card_of_a_started_item() {
    let (state, inbox) = claimed_with_no_words();
    let (doc_id, doc) = board_words_doc();

    let taken = taken_patch(&state, &inbox, &doc_id, &doc);

    let reads: Vec<&str> = taken
        .work
        .iter()
        .filter_map(|work| match work {
            Work::ClassifyAgain { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(reads, [ITEM], "only the started Item is read again");
    let next = taken.state.clone().unwrap_or(state);
    let mut docs = inbox.clone();
    docs.insert(doc_id, doc);
    docs.extend(taken.inbox);

    let read = changed(
        &next,
        &docs,
        change(vec![row_at("Todo"), row("acme/demo", 16)]),
    );

    assert_eq!(catch_ups(&read), [(ITEM, Missed::Claim)]);
    let moved = caught_up(
        &read.state.unwrap(),
        &docs,
        "In Progress",
        HoldOutcome::Moved,
    );
    let lines = history_of(&moved, ITEM);
    assert!(
        lines.contains(&"card moved to In Progress: missed at the claim"),
        "{lines:?}"
    );

    // Once per Item per Status: a card moved back by hand stays where it is put.
    let again = changed(
        &moved,
        &docs,
        change(vec![row_at("Todo"), row("acme/demo", 16)]),
    );
    assert_eq!(catch_ups(&again), []);
}

#[test]
fn an_item_with_a_pr_goes_to_in_review_not_in_progress() {
    let (state, inbox) = claimed_with_no_words();
    let mut state = with_rows(&state, agents_rows());
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::InReview;
    item.next = Some(String::new());
    item.pr = Some(crate::domain::item::Pr::opened(31));
    item.worker.as_mut().unwrap().state = WorkerState::Done;
    let mut in_progress = row_at("In Progress");
    in_progress.class = Class::InReview;
    let linked = crate::domain::LinkedPr {
        url: "https://github.com/acme/demo/pull/31".to_owned(),
        state: crate::domain::PullRequestState::Open,
        is_draft: false,
        head_ref_name: "gh-15".to_owned(),
    };
    in_progress.pr = Some(linked.clone());
    in_progress.prs = vec![linked];

    let read = changed(
        &state,
        &inbox,
        change(vec![in_progress, row("acme/demo", 16)]),
    );

    assert_eq!(catch_ups(&read), [(ITEM, Missed::Pr)]);
}

#[test]
fn no_catch_up_without_board_words_off_the_hold_word_or_from_done() {
    let (state, inbox) = claimed_with_no_words();
    let none = changed(
        &state,
        &inbox,
        change(vec![row_at("Todo"), row("acme/demo", 16)]),
    );
    assert_eq!(catch_ups(&none), [], "no Board words: no card moves");

    let state = with_rows(&state, agents_rows());
    for status in ["On Hold", "Done", "In Progress"] {
        let read = changed(
            &state,
            &inbox,
            change(vec![row_at(status), row("acme/demo", 16)]),
        );
        assert_eq!(catch_ups(&read), [], "{status}");
    }
}

#[test]
fn a_catch_up_the_guard_held_is_a_would_line_and_a_refusal_says_why() {
    let (state, inbox) = claimed_with_no_words();
    let state = with_rows(&state, agents_rows());

    let held = caught_up(&state, &inbox, "In Progress", HoldOutcome::Guarded);
    assert!(
        history_of(&held, ITEM).contains(&"would move card to In Progress: missed at the claim"),
        "{:?}",
        history_of(&held, ITEM)
    );

    let refused = caught_up(
        &state,
        &inbox,
        "In Progress",
        HoldOutcome::Refused("no card for #15".to_owned()),
    );
    assert!(
        history_of(&refused, ITEM)
            .contains(&"card not moved to In Progress: no card for #15 (missed at the claim)"),
        "{:?}",
        history_of(&refused, ITEM)
    );
}
