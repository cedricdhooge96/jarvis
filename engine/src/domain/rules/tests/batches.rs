//! User-flow P3 Task 3: many batches and the loose group side by side (`batch_view`,
//! `rules::views`). §10 rule 8: an Item is in at most one batch.

use super::*;

use crate::domain::batch_view::{Claimed, claim_batch};
use crate::domain::item::Pr;
use crate::domain::pr_facts::PrRead;

/// The id of the second batch's `newBatch` doc: it makes `b2`.
const SECOND: &str = "2-start-b";

/// The id of the `addWork` doc.
const ADD: &str = "1793534400500-add-work-a";

fn batch(id: &str) -> BatchId {
    BatchId::new(id).unwrap()
}

/// A result of the task `task` (`b1`, `b2`, `loose`).
fn of(task: &str, outcome: WorkOutcome) -> WorkResult {
    WorkResult {
        batch: if task == BatchId::LOOSE {
            BatchId::loose()
        } else {
            batch(task)
        },
        outcome,
    }
}

/// `state` with the batch `b2` of `source` begun beside its open ones, and `inbox` with its doc.
fn second(state: &HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>, source: &Value) -> HudState {
    let doc = start_doc(source);
    let Some(Taking::Begins { patch, begin }) = take_at(state, &id(SECOND), &doc) else {
        panic!("the second batch begins");
    };
    assert_eq!(begin.batch, batch("b2"));
    inbox.extend(patch.inbox);
    patch.state.unwrap()
}

/// `state` with batch `b2` (a list of `refs`) begun and its board of `rows` committed.
fn second_on_board(
    state: &HudState,
    inbox: &mut BTreeMap<InboxId, InboxDoc>,
    refs: &[&str],
    rows: Vec<Row>,
) -> (HudState, Patch) {
    let booting = second(state, inbox, &json!({"type": "list", "refs": refs}));
    let patch = apply_at(&booting, inbox, &of("b2", board(rows))).unwrap();
    (patch.state.clone().unwrap(), patch)
}

/// An `addWork` doc of `refs`.
fn add_work(refs: &[&str], hold: bool) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "addWork", "refs": refs, "hold": hold,
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

/// A `batchSettings` doc for batch `id`.
fn batch_settings(id: &str, agents: Option<u8>, new_items: Option<&str>, close: bool) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "batchSettings", "batch": id, "agentsAtOnce": agents, "newItems": new_items,
        "close": close, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

/// A `batchSettings` doc's note.
fn settings_note(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::BatchSettings { note, .. } => note.as_deref(),
        _ => Some("not a batchSettings doc"),
    }
}

/// The Item `id` of `state` rated with no Question.
fn rate_now(state: &mut HudState, item: &str, hash_of: &str) {
    let it = state.items.get_mut(&item_id(item)).unwrap();
    *it = rated(it.clone(), "sonnet/high", "standard", Some(hash_of));
}

/// The open start card a Settled of `task` on `state` asks: its id and the state after it.
fn gate_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    task: &str,
) -> (QuestionId, HudState, Patch) {
    let settled = apply_at(state, inbox, &of(task, WorkOutcome::Settled)).unwrap();
    let next = settled.state.clone().unwrap();
    let gate = next
        .questions
        .iter()
        .find(|(id, question)| {
            is_gate(id, question) && id.as_str().starts_with(&format!("{task}-"))
        })
        .map(|(id, _)| id.clone())
        .expect("the batch's start card is asked");
    (gate, next, settled)
}

/// `state` with the loose Item `acme-demo-40`, request-born and rated, and its `addWork` doc.
fn with_loose_40(state: &HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>) -> HudState {
    loose_40(state, inbox, false)
}

/// [`with_loose_40`] with its `addWork` doc's "Hold for my Yes" `hold`.
pub(super) fn loose_40(
    state: &HudState,
    inbox: &mut BTreeMap<InboxId, InboxDoc>,
    hold: bool,
) -> HudState {
    let mut doc = add_work(&["acme/demo#40"], hold);
    doc.take(&now(), None);
    if let InboxDoc::AddWork { items, .. } = &mut doc {
        items.push(item_id("acme-demo-40"));
    }
    inbox.insert(id(ADD), doc);
    let landed = apply_at(
        state,
        inbox,
        &of(
            BatchId::LOOSE,
            WorkOutcome::RequestRead {
                request: id(ADD),
                outcome: Ok(row("acme/demo", 40)),
                hold: Some(hold),
                key: issue_key("acme/demo", 40),
            },
        ),
    )
    .unwrap();
    let mut next = landed.state.unwrap();
    rate_now(&mut next, "acme-demo-40", "h40");
    next
}

#[test]
fn two_batches_rate_and_start_side_by_side() {
    let (state, mut inbox) = past_gate();
    let (mut state, boarded) = second_on_board(
        &state,
        &mut inbox,
        &["acme/api#5"],
        vec![row("acme/api", 5)],
    );
    assert_eq!(rates(&boarded), ["acme-api-5"], "b2 rates its own Item");
    assert_eq!(
        dispatches(&boarded),
        ["acme-demo-15", "acme-demo-16"],
        "b1, past its Yes, starts its Items while b2 boots"
    );
    for (item, owner) in [
        ("acme-demo-15", "b1"),
        ("acme-demo-16", "b1"),
        ("acme-api-5", "b2"),
    ] {
        assert_eq!(
            state.items[&item_id(item)].batch,
            Some(batch(owner)),
            "{item}"
        );
    }
    let live: Vec<&str> = state
        .workspace
        .batches
        .values()
        .filter(|batch| batch.is_live())
        .map(|batch| batch.id.as_str())
        .collect();
    assert_eq!(live, ["b1", "b2"]);

    rate_now(&mut state, "acme-api-5", "h5");
    let (gate, state, settled) = gate_of(&state, &inbox, "b2");
    assert_eq!(
        dispatches(&settled),
        Vec::<&str>::new(),
        "b2 waits for its Yes"
    );
    assert!(gate.as_str().starts_with("b2-"));

    let (doc_id, yes) = answer_to(&state, &gate, "Yes");
    let started = taken_patch(&state, &inbox, &doc_id, &yes);
    assert_eq!(dispatches(&started), ["acme-api-5"]);
    let next = started.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16", "acme-api-5"] {
        assert!(
            next.items[&item_id(item)].worker.is_some(),
            "{item} started"
        );
    }
}

#[test]
fn add_work_links_make_loose_items() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let doc = add_work(
        &[
            "acme/demo#40",
            "https://github.com/acme/api/issues/41",
            "#3",
            "acme/demo#15",
        ],
        false,
    );

    let patch = taken_patch(&state, &inbox, &id(ADD), &doc);

    assert_eq!(
        patch.work,
        [
            Work::ReadRequest {
                request: id(ADD),
                key: issue_key("acme/demo", 40),
                hold: Some(false),
            },
            Work::ReadRequest {
                request: id(ADD),
                key: issue_key("acme/api", 41),
                hold: Some(false),
            },
        ]
    );
    let taken = &patch.inbox[&id(ADD)];
    assert_eq!(taken.done_at(), Some(&now()));
    let InboxDoc::AddWork { items, note, .. } = taken else {
        unreachable!()
    };
    assert_eq!(items, &[item_id("acme-demo-40"), item_id("acme-api-41")]);
    assert_eq!(
        note.as_deref(),
        Some(
            "link 3: not an issue: write owner/repo#n or an issue link; link 4: already an Item: acme-demo-15"
        )
    );

    // Each read lands in the loose group: a loose, request-born Item, rated.
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let read = of(
        BatchId::LOOSE,
        WorkOutcome::RequestRead {
            request: id(ADD),
            outcome: Ok(row("acme/demo", 40)),
            hold: Some(false),
            key: issue_key("acme/demo", 40),
        },
    );
    let landed = apply_at(&state, &inbox, &read).unwrap();
    assert_eq!(rates(&landed), ["acme-demo-40"]);
    let next = landed.state.unwrap();
    let item = &next.items[&item_id("acme-demo-40")];
    assert_eq!(item.batch, None, "loose work");
    assert_eq!(item.source, "hud");
    assert_eq!(lines_of(&next, "acme-demo-40", "Added from the HUD"), 1);
    assert_eq!(next.workspace.loose_began_at, Some(millis()));
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        Some(first_batch())
    );
}

/// A loose Item starts once rated (spec §6.2 step 3, "automatic for loose work"); one Add
/// work's "Hold for my Yes" made waits for the user's Yes.
#[test]
fn a_loose_item_starts_once_rated_unless_held_for_a_yes() {
    for (hold, starts) in [(false, true), (true, false)] {
        let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
        let state = loose_40(&state, &mut inbox, hold);
        assert_eq!(state.items[&item_id("acme-demo-40")].held_for_yes, hold);
        let settled = apply_at(&state, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled));
        let dispatched = settled.as_ref().map(dispatches).unwrap_or_default();
        assert_eq!(dispatched.contains(&"acme-demo-40"), starts, "hold {hold}");
        if !starts {
            let next = settled.unwrap().state.unwrap();
            assert_eq!(
                next.items[&item_id("acme-demo-40")].next.as_deref(),
                Some(crate::domain::start_card::WAITS_FOR_YOUR_YES)
            );
        }
    }
}

#[test]
fn a_loose_item_named_by_a_new_batch_joins_it() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let state = with_loose_40(&state, &mut inbox);
    assert_eq!(
        claim_batch(&state, &item_id("acme-demo-40"), &batch("b2")),
        Claimed::Joins
    );

    let (next, boarded) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#40", "acme/demo#41"],
        vec![row("acme/demo", 40), row("acme/demo", 41)],
    );

    let joined = &next.items[&item_id("acme-demo-40")];
    assert_eq!(joined.batch, Some(batch("b2")));
    assert_eq!(
        joined.tier,
        state.items[&item_id("acme-demo-40")].tier,
        "its rating is carried"
    );
    assert_eq!(lines_of(&next, "acme-demo-40", "joined 2 issues"), 1);
    assert_eq!(
        rates(&boarded),
        ["acme-demo-41"],
        "the joined Item is rated already"
    );
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        Some(first_batch())
    );
}

#[test]
fn an_item_in_another_batch_stays_and_is_listed_uncounted() {
    let (state, mut inbox) = past_gate();
    assert_eq!(
        claim_batch(&state, &item_id("acme-demo-15"), &batch("b2")),
        Claimed::InBatch("Epic acme/demo#100".to_owned())
    );

    let (mut next, boarded) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#15", "acme/api#5"],
        vec![row("acme/demo", 15), row("acme/api", 5)],
    );

    assert_eq!(rates(&boarded), ["acme-api-5"]);
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        Some(first_batch()),
        "it stays"
    );
    rate_now(&mut next, "acme-api-5", "h5");
    let (gate, asked, _) = gate_of(&next, &inbox, "b2");
    let Question::Start { rows, .. } = &asked.questions[&gate] else {
        panic!("a start card");
    };
    assert_eq!(
        crate::domain::start_card::listed(&asked.questions[&gate]),
        Some(vec![item_id("acme-api-5")]),
        "not counted"
    );
    assert_eq!(rows[0].item, item_id("acme-api-5"));
    assert_eq!(
        (rows[1].item.as_str(), rows[1].in_batch.as_deref()),
        ("acme-demo-15", Some("Epic acme/demo#100"))
    );
    assert_eq!(
        rows[1].title, "Issue 15",
        "the title is read on the whole state"
    );
    assert!(!rows[1].starts_now);
    assert_eq!(
        asked.questions[&gate].text(),
        "Start this Item?",
        "the title counts this batch's rows"
    );
}

#[test]
fn a_result_of_a_closed_batch_is_dropped() {
    let (state, mut inbox) = past_gate();
    let (state, _) = second_on_board(
        &state,
        &mut inbox,
        &["acme/api#5"],
        vec![row("acme/api", 5)],
    );
    let closing = batch_settings("b2", None, None, true);
    let closed = taken_patch(&state, &inbox, &id(ADD), &closing)
        .state
        .unwrap();
    assert_eq!(
        closed.workspace.batches[&batch("b2")].state,
        BatchState::Closed
    );

    // A source's result of the closed batch is stale: its reader is gone.
    for outcome in [WorkOutcome::Settled, board(vec![row("acme/api", 6)])] {
        assert_eq!(
            apply_at(&closed, &inbox, &of("b2", outcome.clone())),
            None,
            "{outcome:?}"
        );
        assert_eq!(
            apply_at(&closed, &inbox, &of("b9", outcome)),
            None,
            "a batch never made"
        );
    }
    // b1 goes on.
    assert!(apply_at(&closed, &inbox, &of("b1", board_unread("down"))).is_some());
    // An Item's result is never stale by batch (Ruling R18): the rating the closed batch's
    // reader sent lands on the Item, now loose, whoever sent it.
    let rated = WorkOutcome::Rated {
        item: item_id("acme-api-5"),
        outcome: RatingOutcome::Failed {
            reason: "late".to_owned(),
        },
    };
    for task in ["b2", "b9", BatchId::WORKSPACE] {
        let landed = apply_at(&closed, &inbox, &of(task, rated.clone()))
            .and_then(|patch| patch.state)
            .unwrap_or_else(|| panic!("{task}: the rating lands"));
        let item = &landed.items[&item_id("acme-api-5")];
        assert_eq!(item.batch, None, "{task}: the Item stays loose");
        assert_eq!(
            item.next.as_deref(),
            Some("rating failed: late"),
            "{task}: the rating is the Item's"
        );
    }
}

/// `batchSettings` changes a batch's agents at once and its rule for new Items at once; a batch
/// that is not open notes it.
#[test]
fn batch_settings_change_a_batch_at_once() {
    let (state, inbox) = past_gate();
    let doc = batch_settings("b1", Some(1), Some("start"), false);
    let patch = taken_patch(&state, &inbox, &id(ADD), &doc);
    let next = patch.state.clone().unwrap();
    let changed = &next.workspace.batches[&first_batch()];
    assert_eq!(changed.agents_at_once, 1);
    assert_eq!(changed.new_items, crate::domain::NewItems::Start);
    assert_eq!(
        dispatches(&patch),
        ["acme-demo-15"],
        "one agent at once now"
    );
    assert_eq!(settings_note(&patch.inbox[&id(ADD)]), None);

    let gone = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b7", Some(1), None, false),
    );
    assert_eq!(
        settings_note(&gone.inbox[&id(ADD)]),
        Some(super::super::views::NO_OPEN_BATCH)
    );
    let unchanged = gone.state.unwrap_or_else(|| state.clone());
    assert_eq!(unchanged.workspace.batches, state.workspace.batches);
}

#[test]
fn closing_a_batch_makes_its_unstarted_items_loose() {
    // acme-demo-15's Worker runs (it has an id); -16's start is in flight; -17 never started.
    let (mut state, inbox) = running();
    put(
        &mut state,
        item_id("acme-demo-17"),
        crate::domain::carry::examples::item("acme/demo", 17, "todo"),
    );
    let patch = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    let next = patch.state.clone().unwrap();
    assert_eq!(
        next.workspace.batches[&first_batch()].state,
        BatchState::Closed
    );
    let left = "left Epic acme/demo#100: closed";
    for item in ["acme-demo-16", "acme-demo-17"] {
        assert_eq!(next.items[&item_id(item)].batch, None, "{item} is loose");
        assert_eq!(lines_of(&next, item, left), 1, "{item}");
    }
    // Ruling R16: the running Item leaves too, and goes on as loose work.
    let running = &next.items[&item_id("acme-demo-15")];
    assert_eq!(running.batch, None, "a running Item becomes loose");
    assert_eq!(lines_of(&next, "acme-demo-15", left), 1);
    assert_eq!(running.worker, state.items[&item_id("acme-demo-15")].worker);
    assert_eq!(
        patch.work,
        Vec::<Work>::new(),
        "the loose Items wait for a Yes"
    );
    // The close dispatches the loose group it just made in the same commit (the batch views
    // run the rules also for one batch): -16 was rated and held (R12), so it now reads that it
    // waits for the Yes; -17 was never rated and stays unwritten. No work goes out.
    assert_eq!(
        next.items[&item_id("acme-demo-16")].next.as_deref(),
        Some("waits for your Yes"),
        "acme-demo-16: the loose group's dispatch writes its wait"
    );
    assert_eq!(
        next.items[&item_id("acme-demo-17")].next.as_deref(),
        None,
        "acme-demo-17: never rated, nothing is written"
    );

    // The closed batch's running Worker goes on as loose work: its result commits whoever sent
    // it (Ruling R18: an Item's result is never stale by batch).
    for task in [BatchId::LOOSE, BatchId::WORKSPACE, "b1"] {
        let mut ended = polled(ended_row(), "READY: done", None);
        ended.batch = of(task, WorkOutcome::Settled).batch;
        assert!(
            apply_at(&next, &inbox, &ended).is_some(),
            "{task}: the loose group follows it"
        );
    }
}

/// Ruling R16 and R18: a batch closed while its Item's checks run makes the Item loose with
/// its step as it was; the checks' result, which the executor sends, lands on it and the Item
/// goes on as loose work: a pass hands the next step, a fail the fix round.
#[test]
fn a_closed_batchs_item_in_checks_goes_on_as_loose() {
    let (state, inbox) = running();
    let state = crate::domain::examples::with_rows(&state, json!({"checks": ["npm test"]}));
    let ready = polled(
        ended_row(),
        "Title: Sort the list\n\nIt sorts by name.\nREADY: 3f9a2c1",
        None,
    );
    let checking = apply_at(&state, &inbox, &ready).unwrap().state.unwrap();
    let before = checking.items[&item_id("acme-demo-15")].clone();
    assert_eq!(
        before.step,
        Some(crate::domain::flow_step::FlowStep::Checks)
    );

    let closed = taken_patch(
        &checking,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    )
    .state
    .unwrap();
    let loose = &closed.items[&item_id("acme-demo-15")];
    assert_eq!(loose.batch, None, "the running Item is loose");
    assert_eq!(loose.next, before.next, "its step goes on as it was");
    assert_eq!(loose.worker, before.worker);

    let ran = |result| WorkResult {
        batch: BatchId::workspace(),
        outcome: WorkOutcome::ChecksRan {
            item: item_id("acme-demo-15"),
            sha: "3f9a2c1".to_owned(),
            result,
            ignored: None,
            changed: None,
        },
    };
    let passed = apply_at(
        &closed,
        &inbox,
        &ran(crate::domain::checks::ChecksResult::Passed),
    )
    .expect("the checks' result lands");
    let after = &passed.state.as_ref().unwrap().items[&item_id("acme-demo-15")];
    assert_ne!(after.step, before.step, "a pass hands the next step");
    assert_eq!(after.batch, None);

    let failed = apply_at(
        &closed,
        &inbox,
        &ran(crate::domain::checks::ChecksResult::Failed {
            command: "npm test".to_owned(),
            code: Some(1),
            tail: "FAIL".to_owned(),
        }),
    )
    .expect("the checks' result lands");
    assert!(
        failed
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { then: Some(then), .. }
                if matches!(**then, Work::Resume { .. }))),
        "a fail hands the fix round: {:?}",
        failed.work
    );
}

/// Ruling R5: closing a batch with a start in flight takes it back (`startTakenBackAt`, the
/// close's line), and its Item becomes loose; nothing is sent.
#[test]
fn closing_a_batch_with_a_start_in_flight_takes_it_back() {
    let (state, inbox) = dispatched_state();
    let patch = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    for (item, name) in [("acme-demo-15", "gh-15"), ("acme-demo-16", "gh-16")] {
        let it = &next.items[&item_id(item)];
        assert_eq!(it.worker, None, "{item}: its start is taken back");
        assert_eq!(it.start_taken_back_at, Some(millis()), "{item}");
        assert_eq!(it.batch, None, "{item} is loose");
        assert_eq!(
            lines_of(
                &next,
                item,
                &format!("the stop took back the start of {name}")
            ),
            1
        );
    }
}

/// R12, R18: the result of a start the close took back lands later (the one executor runs it
/// to its end). On the held Item it changes nothing: a `Started` writes no Worker (the Yes's
/// orphan start adopts that row), a `StartFailed` blocks nothing (the card stays asked).
#[test]
fn a_taken_back_starts_late_result_leaves_the_held_item_as_it_is() {
    let (state, inbox) = dispatched_state();
    let closed = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    let next = closed.state.unwrap();
    let late = [
        WorkerEvent::StartFailed {
            reason: "the session's row did not show within 10 s".to_owned(),
        },
        WorkerEvent::Started {
            id: "fake-late".to_owned(),
            session_id: "session-late".to_owned(),
            host: crate::domain::HostName::new("local").unwrap(),
            port: None,
            name: WorkerName::new("gh-15").unwrap(),
            adopted: false,
            conflict: Some(ConflictWay::Merge),
        },
    ];
    for event in late {
        let landed = apply_at(
            &next,
            &inbox,
            &of(
                BatchId::LOOSE,
                WorkOutcome::Worker {
                    item: item_id("acme-demo-15"),
                    event,
                },
            ),
        );
        let after = landed
            .and_then(|patch| patch.state)
            .unwrap_or_else(|| next.clone());
        let it = &after.items[&item_id("acme-demo-15")];
        assert_eq!(it.worker, None);
        assert!(it.held_for_yes);
        assert!(it.start_taken_back_at.is_some());
        assert_eq!(it.class, Class::Todo);
    }
}

#[test]
fn a_link_to_an_unconnected_repo_connects_it() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let taken = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &add_work(&["initech/web#2"], false),
    );
    inbox.extend(taken.inbox);
    let read = of(
        BatchId::LOOSE,
        WorkOutcome::RequestRead {
            request: id(ADD),
            outcome: Ok(row("initech/web", 2)),
            hold: Some(false),
            key: issue_key("initech/web", 2),
        },
    );

    let landed = apply_at(&state, &inbox, &read).unwrap();

    let next = landed.state.clone().unwrap();
    let repo = RepoName::new("initech/web").unwrap();
    assert!(next.repos.contains_key(&repo), "connected");
    assert!(
        landed
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadSetup { repo: read, .. } if *read == repo)),
        "{:?}",
        landed.work
    );
    assert!(
        !dispatches(&landed).contains(&"initech-web-2"),
        "held for its setup"
    );
}

/// R3 (`died_in_work`'s `a_new_runs_board_stops_the_worker_of_an_item_it_no_longer_names`): a
/// second batch's board stops no Worker of another batch, and drops none of its Items.
#[test]
fn a_second_batchs_board_stops_no_worker_of_another_batch() {
    let (state, mut inbox) = running();
    let (next, boarded) = second_on_board(
        &state,
        &mut inbox,
        &["acme/api#5"],
        vec![row("acme/api", 5)],
    );
    assert!(
        !boarded
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. })),
        "{:?}",
        boarded.work
    );
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(
            next.items[&item_id(item)],
            state.items[&item_id(item)],
            "{item}"
        );
    }
}

/// R3 (`start_and_board`'s `a_start_while_booting_begins_a_new_run` and `run_actor`'s
/// `a_second_start_while_booting_drops_the_first_runs_results`): a second batch begun while the
/// first boots leaves the first booting, and the first's board still commits.
#[test]
fn a_second_batch_while_one_boots_leaves_it_booting() {
    let (state, mut inbox) = begin(&HudState::default(), START);
    let both = second(
        &state,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/api#5"]}),
    );
    assert_eq!(
        both.workspace.batches[&first_batch()].state,
        BatchState::Booting
    );
    let boarded = apply_at(&both, &inbox, &of("b1", board(vec![row("acme/demo", 15)]))).unwrap();
    let next = boarded.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        Some(first_batch())
    );
    assert_eq!(
        next.workspace.batches[&batch("b2")].state,
        BatchState::Booting
    );
}

/// R3 (`run_rate`'s `a_second_run_carries_the_ratings_whose_text_did_not_change`): an Item a closed
/// batch left loose keeps its rating when a second batch's source names it.
#[test]
fn a_second_batch_carries_the_rating_of_an_item_a_closed_batch_left() {
    let (state, mut inbox) = past_gate();
    let closed = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    )
    .state
    .unwrap();
    assert_eq!(closed.items[&item_id("acme-demo-15")].batch, None);
    let mut read = board(vec![row("acme/demo", 15)]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-15"), hash("h1"))]);
    }
    let booting = second(
        &closed,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/demo#15"]}),
    );
    let boarded = apply_at(&booting, &inbox, &of("b2", read)).unwrap();
    assert_eq!(
        rates(&boarded),
        Vec::<&str>::new(),
        "its text did not change"
    );
    let next = boarded.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.batch, Some(batch("b2")));
    assert_eq!(item.tier, state.items[&item_id("acme-demo-15")].tier);
}

/// R3 (`run_actor`'s `a_skip_that_waited_for_a_stopped_run_is_not_replayed_in_a_new_run` and
/// `run_resume`'s `a_command_left_by_a_stopped_run_is_taken_at_the_next_start`): a `skip` for an
/// Item its closed batch keeps is taken at once on that batch's view (it waits for no Board
/// commit: the closed batch has no task); a second batch whose source names the Item then claims
/// it, and the doc is never taken again against it.
#[test]
fn a_skip_for_an_item_of_a_closed_batch_is_not_replayed_in_a_second_batch() {
    let (state, mut inbox) = past_gate();
    let closed = close_batch(&state);
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    let taking = in_context(&now(), &[], |ctx| {
        let mut docs = inbox.clone();
        docs.insert(doc_id.clone(), skip.clone());
        take(&closed, &docs, &doc_id, &skip, ctx, BoardCommit::Awaited)
    });
    let Some(Taking::Taken(noted)) = taking else {
        panic!("taken at once: {taking:?}");
    };
    assert_eq!(noted.inbox[&doc_id].done_at(), Some(&now()));
    inbox.extend(noted.inbox.clone());
    let skipped = noted.state.unwrap_or(closed);

    let (next, _) = second_on_board(
        &skipped,
        &mut inbox,
        &["acme/demo#15"],
        vec![row("acme/demo", 15)],
    );
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        Some(batch("b2"))
    );
    assert_eq!(take_at(&next, &doc_id, &inbox[&doc_id]), None, "taken once");
}

/// R3 (`run_answers`' `an_old_gates_answer_while_booting_is_superseded_and_the_new_run_goes_on`):
/// a Yes to a closed batch's start card while a second batch boots changes nothing: it is taken
/// with "no batch is open", and the second batch's board still commits.
#[test]
fn a_closed_batchs_start_card_answered_while_a_second_boots_changes_nothing() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let mut state = state;
    rate_now(&mut state, "acme-demo-15", "h1");
    let (gate, asked, _) = gate_of(&state, &inbox, "b1");
    let closed = close_batch(&asked);
    let booting = second(
        &closed,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/api#5"]}),
    );

    let (doc_id, yes) = answer_to(&booting, &gate, "Yes");
    let patch = taken_patch(&booting, &inbox, &doc_id, &yes);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::answers::NO_BATCH_IS_OPEN)
    );
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let after = patch.state.unwrap_or(booting);
    let boarded = apply_at(&after, &inbox, &of("b2", board(vec![row("acme/api", 5)]))).unwrap();
    assert_eq!(rates(&boarded), ["acme-api-5"]);
}

/// A batch that ends before its start card's Start admits nothing: its in-review Item (a PR it
/// only follows) and its `resume` Item leave it, loose (Ruling R16), and wait for the user's Yes
/// (R12: never started), after an old gate's No (m4: a No frees them as a close does) and after
/// a close alike. Either way nothing reads, merges or starts them.
#[test]
fn a_batch_ended_before_its_yes_leaves_its_pr_items_unfollowed() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    for (item, class) in [
        ("acme-demo-15", Class::InReview),
        ("acme-demo-16", Class::Resume),
    ] {
        let it = state.items.get_mut(&item_id(item)).unwrap();
        it.class = class;
        it.pr = Some(crate::domain::item::Pr::opened(31));
    }
    rate_now(&mut state, "acme-demo-15", "h1");
    let (gate, mut asked, _) = gate_of(&state, &inbox, "b1");
    let mut old = asked.clone();
    old.questions
        .insert(gate.clone(), old_gate(&["acme-demo-15", "acme-demo-16"]));
    let (no_id, no) = answer_to(&old, &gate, "No");
    let after_no = match in_context(&now(), &[], |ctx| {
        let mut docs = inbox.clone();
        docs.insert(no_id.clone(), no.clone());
        take(&old, &docs, &no_id, &no, ctx, BoardCommit::Landed)
    }) {
        Some(Taking::Stops(patch)) => patch.state.unwrap(),
        other => panic!("the old gate's No closes the batch: {other:?}"),
    };
    asked.questions.remove(&gate);
    let closed = taken_patch(
        &asked,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    )
    .state
    .unwrap();
    for (ended, loose) in [(after_no, true), (closed, true)] {
        assert_eq!(
            crate::domain::batch_view::foci(&ended)
                .contains(&crate::domain::batch_view::Focus::Loose),
            loose,
            "the loose group holds them"
        );
        for item in ["acme-demo-15", "acme-demo-16"] {
            assert_eq!(
                ended.items[&item_id(item)].batch,
                (!loose).then(first_batch),
                "{item}"
            );
        }
        let settled = apply_at(&ended, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled));
        let work = settled.map(|patch| patch.work).unwrap_or_default();
        assert!(
            !work.iter().any(|work| matches!(
                work,
                Work::Dispatch { .. } | Work::ReadPr { .. } | Work::Merge { .. }
            )),
            "{work:?}"
        );
    }
}

/// R3 (`run_answers`' `a_parked_item_is_not_rated_again`): an Item the user parked (a clarify
/// answer to its rating's Question) that a closed batch left loose is not rated again when a
/// second batch's source names it: it joins that batch parked, with its rating.
#[test]
fn a_parked_item_a_closed_batch_left_is_not_rated_again_by_a_second_batch() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 8)]);
    let done = RatingOutcome::Done {
        rating: rating(8, "opus/medium", "standard", "none"),
        hash: hash("h8"),
        decided: decided(),
    };
    let first = apply_at(&state, &inbox, &rated_result("acme-demo-8", done))
        .unwrap()
        .state
        .unwrap();
    let asked_at = first.questions[&qid("acme-demo-8-1")].asked_at().clone();
    inbox.insert(
        id("1793534400005-answer-a"),
        serde_json::from_value(json!({
            "kind": "answer", "question": "acme-demo-8-1", "questionAskedAt": asked_at,
            "answer": "I need to clarify", "clarify": true, "attachments": [],
            "at": "2026-11-01T11:58:00Z", "doneAt": "2026-11-01T11:58:01Z", "note": null
        }))
        .unwrap(),
    );
    let closed = taken_patch(
        &first,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    )
    .state
    .unwrap();
    assert_eq!(
        closed.items[&item_id("acme-demo-8")].batch,
        None,
        "left loose"
    );

    let booting = second(
        &closed,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/demo#8"]}),
    );
    let mut read = board(vec![row("acme/demo", 8)]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-8"), hash("h8"))]);
    }
    let boarded = apply_at(&booting, &inbox, &of("b2", read)).unwrap();
    assert_eq!(
        rates(&boarded),
        Vec::<&str>::new(),
        "parked: not rated again"
    );
    let next = boarded.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-8")].batch, Some(batch("b2")));
    assert!(parked(&next, &inbox).contains(&item_id("acme-demo-8")));
    assert_eq!(
        next.items[&item_id("acme-demo-8")].tier,
        first.items[&item_id("acme-demo-8")].tier
    );
}

/// The Worker port of Item `item` in `state`.
fn port_of(state: &HudState, item: &str) -> Option<u16> {
    state.items[&item_id(item)].worker.as_ref()?.port
}

/// R11: a Worker port another batch holds is busy: two batches never pick one port.
#[test]
fn two_batches_never_share_a_dev_server_port() {
    let (state, mut inbox) = past_gate();
    let state = crate::domain::examples::with_rows(&state, crate::domain::examples::dev_rows(4110));
    let (mut state, boarded) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#17"],
        vec![row("acme/demo", 17)],
    );
    assert_eq!(dispatches(&boarded), ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(port_of(&state, "acme-demo-15"), Some(4110));
    assert_eq!(port_of(&state, "acme-demo-16"), Some(4111));

    rate_now(&mut state, "acme-demo-17", "h17");
    let (gate, state, _) = gate_of(&state, &inbox, "b2");
    let (doc_id, yes) = answer_to(&state, &gate, "Yes");
    let started = taken_patch(&state, &inbox, &doc_id, &yes);

    assert_eq!(dispatches(&started), ["acme-demo-17"]);
    assert_eq!(
        port_of(&started.state.unwrap(), "acme-demo-17"),
        Some(4112),
        "b1's Workers hold 4110 and 4111"
    );
}

/// `state` with b2 begun beside b1 on the umbrella acme/demo#23 (both children closed), past
/// b2's Yes.
fn umbrella_in_b2(state: &HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>) -> HudState {
    let mut umbrella = row("acme/demo", 23);
    umbrella.class = Class::Umbrella;
    umbrella.why = Some("2/2 children closed".to_owned());
    let (state, _) = second_on_board(state, inbox, &["acme/demo#23"], vec![umbrella]);
    // Ruling R37: an umbrella starts no Worker: no card asks it, and it is admitted.
    assert!(cards_of(&state, "b2").is_empty(), "no card for an umbrella");
    state
}

/// The umbrella reads of acme-demo-23 in `patch`.
fn reads_of_umbrella_23(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::ReadUmbrella { item, .. } if *item == item_id("acme-demo-23")))
        .count()
}

/// R11: an umbrella's child that another batch merged counts. Its merge reads the umbrella in
/// its own batch, and the read closes it at once (Jarvis merged a child), with no question.
#[test]
fn an_umbrella_child_in_another_batch_counts() {
    let (mut state, mut inbox) = running();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    it.pr = Some(Pr::opened(31));
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    let state = umbrella_in_b2(&state, &mut inbox);
    assert_eq!(
        state.items[&item_id("acme-demo-23")].batch,
        Some(batch("b2"))
    );

    let merged = apply_at(
        &state,
        &inbox,
        &of(
            "b1",
            WorkOutcome::PrRead {
                item: item_id("acme-demo-15"),
                number: 31,
                read: Ok(PrRead::Merged {
                    merged_at: None,
                    closes: vec![issue_key("acme/demo", 15)],
                }),
            },
        ),
    )
    .unwrap();
    assert_eq!(reads_of_umbrella_23(&merged), 1, "{:?}", merged.work);

    let state = merged.state.unwrap();
    let child = |n: u32, pr: Option<u32>| crate::domain::UmbrellaChild {
        key: issue_key("acme/demo", n),
        open: false,
        pr: pr.map(|p| {
            (
                format!("https://github.com/acme/demo/pull/{p}"),
                Timestamp::new("2026-11-01T15:00:00Z").unwrap(),
            )
        }),
        ready_pr: false,
        blocked: false,
        statuses: Vec::new(),
    };
    let read = apply_at(
        &state,
        &inbox,
        &of(
            "b2",
            WorkOutcome::UmbrellaRead {
                item: item_id("acme-demo-23"),
                children: Ok(vec![child(15, Some(31)), child(25, None)]),
            },
        ),
    )
    .unwrap();
    assert!(
        read.work.iter().any(|work| matches!(
            work,
            Work::CloseIssue { item, comment: Some(_), .. } if *item == item_id("acme-demo-23")
        )),
        "closed at once: {:?}",
        read.work
    );
    assert_eq!(read.asked, Vec::<QuestionId>::new(), "no close question");
}

/// R12: a start a close took back makes a loose Item that waits for the user's Yes (Task 4's
/// START? card asks it): the loose group starts none of them, not one from the HUD either.
#[test]
fn a_closed_batchs_taken_back_item_is_loose_and_held() {
    let (mut state, inbox) = dispatched_state();
    // acme-demo-16 came from the HUD (a request a batch's source then named).
    state
        .items
        .get_mut(&item_id("acme-demo-16"))
        .unwrap()
        .source = "hud".to_owned();
    let closed = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    let next = closed.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16"] {
        let it = &next.items[&item_id(item)];
        assert_eq!(it.batch, None, "{item} is loose");
        assert!(it.start_taken_back_at.is_some(), "{item}");
        assert!(it.held_for_yes, "{item} is held");
    }

    let settled = apply_at(&next, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled));
    let started = settled.as_ref().map(dispatches).unwrap_or_default();
    assert_eq!(started, Vec::<&str>::new(), "no start before the Yes");
}

/// A doc every batch shares (the setup card's answer) is decided in the first batch; each
/// other batch then sees the new Setup in its own dispatch: one Looks right starts the Items of
/// both batches of the repository, each on its own Worker port.
#[test]
fn one_setup_answer_starts_the_items_of_every_batch() {
    use crate::domain::repo_setup::SetupState;
    let demo = RepoName::new("acme/demo").unwrap();
    let (state, mut inbox) = past_gate();
    let mut state =
        crate::domain::examples::with_rows(&state, crate::domain::examples::dev_rows(4110));
    let entry = state.repos.get_mut(&demo).unwrap();
    let proposal = entry.proposal.take().unwrap();
    entry.state = SetupState::Reading;

    let (mut state, boarded) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#17"],
        vec![row("acme/demo", 17)],
    );
    assert_eq!(
        dispatches(&boarded),
        Vec::<&str>::new(),
        "held for the setup"
    );
    rate_now(&mut state, "acme-demo-17", "h17");
    let (gate, state, _) = gate_of(&state, &inbox, "b2");
    let (doc_id, yes) = answer_to(&state, &gate, "Yes");
    let passed = taken_patch(&state, &inbox, &doc_id, &yes);
    assert_eq!(
        dispatches(&passed),
        Vec::<&str>::new(),
        "held for the setup"
    );
    inbox.extend(passed.inbox);
    let state = passed.state.unwrap();

    let read = apply_at(
        &state,
        &inbox,
        &of(
            "b1",
            WorkOutcome::SetupRead {
                repo: demo.clone(),
                outcome: Ok(proposal),
            },
        ),
    )
    .unwrap();
    let state = read.state.unwrap();
    let card = qid("setup-acme--demo");
    assert!(
        state.questions.contains_key(&card),
        "the card is asked once"
    );

    // Its own doc id: `answer_to`'s would replace b2's Yes in the inbox.
    let (_, looks_right) = answer_to(&state, &card, "Looks right");
    let confirmed = taken_patch(&state, &inbox, &id("1793534400310-answer-s"), &looks_right);

    let mut started = dispatches(&confirmed);
    started.sort_unstable();
    assert_eq!(started, ["acme-demo-15", "acme-demo-16", "acme-demo-17"]);
    let next = confirmed.state.unwrap();
    let mut ports: Vec<Option<u16>> = ["acme-demo-15", "acme-demo-16", "acme-demo-17"]
        .iter()
        .map(|item| port_of(&next, item))
        .collect();
    ports.sort_unstable();
    assert_eq!(ports, [Some(4110), Some(4111), Some(4112)]);
}

/// Takes `doc` (id `doc_id`) on `state` while its batch's Board commit is awaited.
fn take_awaiting(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
) -> Option<Taking> {
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), doc.clone());
    in_context(&now(), &[], |ctx| {
        take(state, &docs, doc_id, doc, ctx, BoardCommit::Awaited)
    })
}

/// R3 (`run_answers`' `a_continue_answer_waiting_for_the_board_commit_is_taken_when_the_run_stops`):
/// a continue answer waits while its batch's Board commit is awaited; once the batch closed,
/// the same doc (the actor's `take_waiting(true)`) is taken in the loose group, which now holds
/// the Item: it continues (`todo`, rated again only if its text changed), and waits for the
/// user's Yes to start (R12).
#[test]
fn a_continue_answer_waiting_for_the_board_commit_is_taken_once_the_batch_closed() {
    let (mut state, _) = held_before();
    let batch = state.workspace.last_mut().unwrap();
    batch.state = BatchState::Open;
    // An open batch the engine made had its Board commit (a seeded one, never boarded, has no
    // task to wait for).
    batch.boarded = true;
    // Item 13 is b1's, so the close leaves it loose and held (R12, R33).
    state.items.get_mut(&item_id("acme-demo-13")).unwrap().batch = Some(first_batch());
    let inbox = BTreeMap::new();
    let (doc_id, yes) = answer_to(&state, &qid("acme-demo-13-1"), "Yes");
    assert_eq!(
        take_awaiting(&state, &inbox, &doc_id, &yes),
        None,
        "it waits for the Board commit"
    );

    let closed = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    let mut inbox = inbox;
    inbox.extend(closed.inbox);
    let closed = closed.state.unwrap();
    assert_eq!(closed.items[&item_id("acme-demo-13")].batch, None);
    // The loose group's task runs and its Board commit landed; b1 has no task now.
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), yes.clone());
    let taking = in_context(&now(), &[], |ctx| {
        crate::domain::rules::take_with(&closed, &docs, &doc_id, &yes, ctx, &|task| {
            if task.is_loose() {
                BoardCommit::Landed
            } else {
                BoardCommit::Awaited
            }
        })
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("taken once the batch closed: {taking:?}");
    };
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(rates(&patch), Vec::<&str>::new(), "its text did not change");
    assert_eq!(
        dispatches(&patch),
        Vec::<&str>::new(),
        "R12: it waits for a Yes"
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-13")];
    assert_eq!((item.class, item.batch.as_ref()), (Class::Todo, None));
}

/// `held_before()`'s closed batch, whose Item 13 (rated `h13`, asked to continue) a second
/// batch's list then names: b2 boarded on the held row, its text unchanged.
fn thirteen_in_b2() -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, held) = held_before();
    let mut inbox = BTreeMap::new();
    let booting = second(
        &state,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/demo#13"]}),
    );
    let mut read = board(vec![held]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-13"), hash("h13"))]);
    }
    let boarded = apply_at(&booting, &inbox, &of("b2", read)).unwrap();
    (boarded.state.clone().unwrap(), inbox, boarded)
}

/// The open continue `confirm`s of acme-demo-13 in `state`.
fn continues_of_13(state: &HudState) -> Vec<QuestionId> {
    state
        .questions
        .iter()
        .filter(|(id, question)| {
            id.as_str().starts_with("acme-demo-13-") && matches!(question, Question::Confirm { .. })
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// R3 (`run_answers`' `a_continue_yes_on_a_rated_item_re_asks_the_gate_without_a_call`, Ruling
/// B-T7a): a rating is kept while its text is unchanged. Item 13, rated in a closed batch and
/// held, is claimed by b2 with its rating; b2 asks no card while it has no row; a continue Yes
/// makes it `todo` with no rating, and b2's start card is asked with it in the plan.
#[test]
fn a_continue_yes_on_a_rated_item_re_asks_the_next_batchs_start_card_without_a_call() {
    let (state, mut inbox, boarded) = thirteen_in_b2();
    assert_eq!(rates(&boarded), Vec::<&str>::new(), "its rating is carried");
    let item = &state.items[&item_id("acme-demo-13")];
    assert_eq!(item.batch, Some(batch("b2")));
    assert_eq!(item.class, Class::Blocked);
    assert!(item.tier.is_some());
    // b2 has no row to start yet: it asks no start card (never an empty one).
    let settled = apply_at(&state, &inbox, &of("b2", WorkOutcome::Settled)).unwrap();
    let state = settled.state.unwrap_or(state);
    assert!(cards_of(&state, "b2").is_empty(), "no empty card");
    let plan = |state: &HudState, gate: &QuestionId| {
        crate::domain::start_card::listed(&state.questions[gate]).unwrap_or_default()
    };
    let asked = continues_of_13(&state);
    let continue_13 = asked.last().expect("a continue confirm of 13");

    let (doc_id, yes) = answer_to(&state, continue_13, "Yes");
    let patch = taken_patch(&state, &inbox, &doc_id, &yes);

    assert_eq!(rates(&patch), Vec::<&str>::new(), "no rating call");
    inbox.extend(patch.inbox.clone());
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-13")].class, Class::Todo);
    let (regate, replanned, _) = gate_of(&next, &inbox, "b2");
    assert!(
        plan(&replanned, &regate).contains(&item_id("acme-demo-13")),
        "{:?}",
        plan(&replanned, &regate)
    );
}

/// R3 (`run_answers`' `a_continue_yes_sent_while_booting_acts_after_the_board_commit`): a Yes to
/// the continue `confirm` of an Item a closed batch keeps, sent while a second batch whose list
/// names it boots, is taken at once on the closed batch's view (it waits for no Board commit:
/// that batch has no task): the Item is `todo`, not rated again. b2's Board commit then claims
/// it on the board's word, held, with its rating, and asks a new confirm; no rating call.
#[test]
fn a_continue_yes_sent_while_a_second_batch_boots_is_taken_and_its_board_holds_the_item() {
    let (state, held) = held_before();
    let mut inbox = BTreeMap::new();
    let booting = second(
        &state,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/demo#13"]}),
    );
    let (doc_id, yes) = answer_to(&booting, &qid("acme-demo-13-1"), "Yes");
    let patch = taken_patch(&booting, &inbox, &doc_id, &yes);
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(rates(&patch), Vec::<&str>::new(), "its text did not change");
    inbox.extend(patch.inbox.clone());
    let after = patch.state.unwrap_or(booting);
    assert_eq!(after.items[&item_id("acme-demo-13")].class, Class::Todo);

    let mut read = board(vec![held]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-13"), hash("h13"))]);
    }
    let boarded = apply_at(&after, &inbox, &of("b2", read)).unwrap();
    assert_eq!(rates(&boarded), Vec::<&str>::new(), "no rating call");
    let next = boarded.state.unwrap();
    let item = &next.items[&item_id("acme-demo-13")];
    assert_eq!(item.batch, Some(batch("b2")));
    assert!(item.tier.is_some(), "its rating is carried");
    assert_eq!(item.class, Class::Blocked, "the board's word: still held");
    assert!(
        continues_of_13(&next)
            .iter()
            .any(|asked| asked.as_str() != "acme-demo-13-1"),
        "b2 asks a new confirm"
    );
}

/// R3 (`run_answers`' `a_parked_item_that_becomes_blocked_gets_no_on_hold_move_at_the_next_start`,
/// issue #14): an Item the user parked, left loose by a closed batch, stays parked when a second
/// batch claims it, so that batch's start step moves no card of it On Hold (it skips each Item
/// `park::parked` names, the set the actor tells every task).
#[test]
fn a_parked_item_a_closed_batch_left_stays_parked_in_the_next_batch() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 8)]);
    let done = RatingOutcome::Done {
        rating: rating(8, "opus/medium", "standard", "none"),
        hash: hash("h8"),
        decided: decided(),
    };
    let first = apply_at(&state, &inbox, &rated_result("acme-demo-8", done))
        .unwrap()
        .state
        .unwrap();
    let asked_at = first.questions[&qid("acme-demo-8-1")].asked_at().clone();
    inbox.insert(
        id("1793534400005-answer-a"),
        serde_json::from_value(json!({
            "kind": "answer", "question": "acme-demo-8-1", "questionAskedAt": asked_at,
            "answer": "I need to clarify", "clarify": true, "attachments": [],
            "at": "2026-11-01T11:58:00Z", "doneAt": "2026-11-01T11:58:01Z", "note": null
        }))
        .unwrap(),
    );
    let closed = taken_patch(
        &first,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    )
    .state
    .unwrap();
    assert!(crate::domain::park::parked(&closed, &inbox).contains(&item_id("acme-demo-8")));

    let mut blocked = row("acme/demo", 8);
    blocked.class = Class::Blocked;
    blocked.why = Some("blocked by acme/demo#31 (someone)".to_owned());
    let (next, boarded) = second_on_board(&closed, &mut inbox, &["acme/demo#8"], vec![blocked]);
    let item = &next.items[&item_id("acme-demo-8")];
    assert_eq!(item.batch, Some(batch("b2")));
    assert_eq!(item.class, Class::Blocked);
    assert!(
        crate::domain::park::parked(&next, &inbox).contains(&item_id("acme-demo-8")),
        "still parked: no On Hold move"
    );
    assert!(
        item.lines_since(None).all(|line| !line.contains("On Hold")),
        "{:?}",
        item.history
    );
    assert_eq!(rates(&boarded), Vec::<&str>::new());
}

/// R13: after a restart the loose group's start step reads its list, an Add work link's issue
/// too, as a resumed board: the Item stays the HUD's and loose, keeps its rating, is not rated
/// again, and still starts on its own.
#[test]
fn an_added_link_read_again_by_the_resumed_loose_board_stays_the_huds() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let state = with_loose_40(&state, &mut inbox);
    assert_eq!(
        crate::domain::batch_view::loose_refs(&state),
        ["acme/demo#40"]
    );
    let mut read = resumed_board(vec![row("acme/demo", 40)]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-40"), hash("h40"))]);
    }
    let boarded = apply_at(&state, &inbox, &of(BatchId::LOOSE, read));
    let next = boarded
        .as_ref()
        .and_then(|patch| patch.state.clone())
        .unwrap_or_else(|| state.clone());
    let item = &next.items[&item_id("acme-demo-40")];
    assert_eq!(item.source, "hud");
    assert_eq!(item.batch, None);
    assert!(item.tier.is_some(), "its rating is kept");
    assert_eq!(lines_of(&next, "acme-demo-40", "Added from the HUD"), 1);
    assert_eq!(
        boarded.as_ref().map(rates).unwrap_or_default(),
        Vec::<&str>::new()
    );
    let starts = boarded.as_ref().map(dispatches).unwrap_or_default();
    let settled = apply_at(&next, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled));
    let starts_later = settled.as_ref().map(dispatches).unwrap_or_default();
    assert!(
        starts.contains(&"acme-demo-40") || starts_later.contains(&"acme-demo-40"),
        "it starts on its own: {starts:?} {starts_later:?}"
    );
}

/// R33: a held loose Item stays held when the loose group reads its issue again (a restart's
/// resumed board): the carry keeps the mark, and nothing starts it.
#[test]
fn a_held_added_link_read_again_stays_held() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let state = loose_40(&state, &mut inbox, true);
    let mut read = resumed_board(vec![row("acme/demo", 40)]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-40"), hash("h40"))]);
    }
    let boarded = apply_at(&state, &inbox, &of(BatchId::LOOSE, read));
    assert_eq!(
        boarded.as_ref().map(dispatches).unwrap_or_default(),
        Vec::<&str>::new()
    );
    let next = boarded
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| state.clone());
    assert!(next.items[&item_id("acme-demo-40")].held_for_yes);
    let settled = apply_at(&next, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled));
    assert_eq!(
        settled.as_ref().map(dispatches).unwrap_or_default(),
        Vec::<&str>::new()
    );
}

/// R33: the loose group's board read keeps a held Item's open loose card, its id and its
/// `askedAt`: a close's commit (or an engine before a restart) asked it before the loose
/// group's task began and read its list, and the user's Start may already be on its way. A
/// card the read dropped and the next Settled asked again under a new id lost that Start (CI
/// run 2 of P3, `run_workers_resume`).
#[test]
fn the_loose_boards_read_keeps_an_open_loose_card() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let state = loose_40(&state, &mut inbox, true);
    let asked = apply_at(&state, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled)).unwrap();
    let state = asked.state.unwrap();
    let card = qid("acme-demo-40-start-1");
    let open = state.questions[&card].clone();
    let mut read = resumed_board(vec![row("acme/demo", 40)]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-40"), hash("h40"))]);
    }

    let boarded = apply_at(&state, &inbox, &of(BatchId::LOOSE, read));

    let next = boarded
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| state.clone());
    assert_eq!(
        next.questions.get(&card),
        Some(&open),
        "{:?}",
        next.questions.keys().collect::<Vec<_>>()
    );
    assert_eq!(next.items[&item_id("acme-demo-40")].batch, None);

    // So does a poll's change of its list.
    let mut list = change(vec![row("acme/demo", 40)]);
    list.hashes = BTreeMap::from([(item_id("acme-demo-40"), hash("h40"))]);
    let polled = apply_at(
        &next,
        &inbox,
        &of(BatchId::LOOSE, WorkOutcome::Changed(list)),
    );
    let after = polled
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| next.clone());
    assert_eq!(after.questions.get(&card), Some(&open));
}

/// D14: the machine and the Tier a start card's row chose (`Item.startOn`) outlive a read of
/// the issue between the card's Start and the dispatch: the carry keeps them, so the start
/// runs where the user said.
#[test]
fn a_read_between_the_start_and_the_dispatch_keeps_the_chosen_machine() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let mut state = loose_40(&state, &mut inbox, false);
    let chosen = crate::domain::StartChoice {
        tier: Some(crate::domain::Tier::new(
            crate::domain::routing::ModelClass::C2,
            crate::domain::routing::Effort::High,
        )),
        host: Some(HostName::new("wsl-ubuntu").unwrap()),
    };
    state
        .items
        .get_mut(&item_id("acme-demo-40"))
        .unwrap()
        .start_on = Some(chosen.clone());
    let mut read = resumed_board(vec![row("acme/demo", 40)]);
    if let WorkOutcome::Board(read) = &mut read {
        read.hashes = BTreeMap::from([(item_id("acme-demo-40"), hash("h40"))]);
    }

    let boarded = apply_at(&state, &inbox, &of(BatchId::LOOSE, read)).unwrap();

    let next = boarded.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-40")].start_on, Some(chosen));
}

/// R33, §10 rule 8: a held loose Item a new batch's source names joins it; the batch's start
/// card decides it now, so its hold and its open loose card go.
#[test]
fn a_held_loose_item_that_joins_a_batch_drops_its_loose_card() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let state = loose_40(&state, &mut inbox, true);
    let asked = apply_at(&state, &inbox, &of(BatchId::LOOSE, WorkOutcome::Settled)).unwrap();
    let state = asked.state.unwrap();
    assert!(state.questions.contains_key(&qid("acme-demo-40-start-1")));

    let (next, _) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#40"],
        vec![row("acme/demo", 40)],
    );

    let joined = &next.items[&item_id("acme-demo-40")];
    assert_eq!(joined.batch, Some(batch("b2")));
    assert!(!joined.held_for_yes);
    assert!(
        !next
            .questions
            .keys()
            .any(|id| id.as_str().starts_with("acme-demo-40-start-")),
        "{:?}",
        next.questions.keys().collect::<Vec<_>>()
    );
}

/// The start cards of batch `task` in `state`, oldest first: each card's counted rows.
fn cards_of(state: &HudState, task: &str) -> Vec<(QuestionId, Vec<ItemId>)> {
    state
        .questions
        .iter()
        .filter(|(id, question)| {
            is_gate(id, question) && id.as_str().starts_with(&format!("{task}-"))
        })
        .map(|(id, question)| {
            let rows = crate::domain::start_card::listed(question).unwrap_or_default();
            (id.clone(), rows)
        })
        .collect()
}

/// I5 (Review Focus 3): b2 lists acme-demo-17 "in batch" b1 while b1 is open; once b1 closes,
/// the Item joins b2 (the line `joined <name>`, no `left` line, so no Yes of its own holds
/// it), b2 lists nothing elsewhere, and b2's start card counts it.
#[test]
fn after_a_close_an_item_another_batch_lists_joins_it() {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 17)]);
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let (mut state, _) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#17", "acme/api#5"],
        vec![row("acme/demo", 17), row("acme/api", 5)],
    );
    assert_eq!(
        state.workspace.batches[&batch("b2")].elsewhere.len(),
        1,
        "b2 lists acme-demo-17"
    );
    rate_now(&mut state, "acme-demo-17", "h17");
    rate_now(&mut state, "acme-api-5", "h5");
    let (_, state, _) = gate_of(&state, &inbox, "b2");
    assert_eq!(cards_of(&state, "b2")[0].1, [item_id("acme-api-5")]);

    let closed = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    inbox.extend(closed.inbox.clone());
    assert_eq!(
        read_again(&closed),
        ["acme-demo-17"],
        "b2's reader reads it"
    );
    let next = closed.state.unwrap();

    let joined = &next.items[&item_id("acme-demo-17")];
    assert_eq!(joined.batch, Some(batch("b2")), "it joins b2");
    assert_eq!(lines_of(&next, "acme-demo-17", "joined 2 issues"), 1);
    assert_eq!(
        lines_of(&next, "acme-demo-17", "left Epic acme/demo#100: closed"),
        0,
        "no left line: it waits for no Yes of its own"
    );
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        None,
        "-15 is loose"
    );
    assert!(
        next.workspace.batches[&batch("b2")].elsewhere.is_empty(),
        "b2 lists nothing elsewhere"
    );
    // The read again lands as b2's change, and b2 settles again: its card counts the Item.
    let read = apply_at(
        &next,
        &inbox,
        &of(
            "b2",
            change_of(vec![row("acme/demo", 17), row("acme/api", 5)], &[]),
        ),
    )
    .and_then(|patch| patch.state)
    .unwrap_or(next);
    let settled = apply_at(&read, &inbox, &of("b2", WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or(read);
    let cards = cards_of(&settled, "b2");
    let (_, rows) = cards.last().unwrap();
    assert!(
        rows.contains(&item_id("acme-demo-17")),
        "b2's start card counts it: {cards:?}"
    );
}

/// Row `n` of acme/demo, `chained` after `blockers`.
fn chained_row(n: u32, blockers: &str) -> Row {
    let mut chained = row("acme/demo", n);
    chained.class = Class::Chained;
    chained.why = Some(format!("after {blockers}"));
    chained
}

/// A probe's change of `rows`, naming `named` changed.
fn change_of(rows: Vec<Row>, named: &[&str]) -> WorkOutcome {
    let mut change = change(rows);
    change.changed = named.iter().map(|item| item_id(item)).collect();
    WorkOutcome::Changed(change)
}

/// The reads again (`Work::ClassifyAgain`) of `patch`, by Item.
fn read_again(patch: &Patch) -> Vec<&str> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::ClassifyAgain { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect()
}

/// I2 (R11): acme-demo-18 in b2 is `chained` after acme/demo#15, b1's Item. When b1 merges #15,
/// b2's reader reads #18 again (`ClassifyAgain`), and its fresh row makes it `todo`, free to
/// start. #19 waits on #1, whose key #15 only starts with: it is not read.
#[test]
fn a_blocker_in_another_batch_is_seen() {
    let (mut state, mut inbox) = running();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    it.pr = Some(Pr::opened(31));
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    let (state, _) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#18", "acme/demo#19"],
        vec![
            chained_row(18, "acme/demo#15"),
            chained_row(19, "acme/demo#1"),
        ],
    );
    assert_eq!(state.items[&item_id("acme-demo-18")].class, Class::Chained);

    let merged = apply_at(
        &state,
        &inbox,
        &of(
            "b1",
            WorkOutcome::PrRead {
                item: item_id("acme-demo-15"),
                number: 31,
                read: Ok(PrRead::Merged {
                    merged_at: None,
                    closes: vec![issue_key("acme/demo", 15)],
                }),
            },
        ),
    )
    .unwrap();
    assert_eq!(read_again(&merged), ["acme-demo-18"], "{:?}", merged.work);

    let state = merged.state.unwrap();
    let fresh = apply_at(
        &state,
        &inbox,
        &of(
            "b2",
            change_of(
                vec![row("acme/demo", 18), chained_row(19, "acme/demo#1")],
                &["acme-demo-18"],
            ),
        ),
    )
    .unwrap();
    let next = fresh.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-18")].class, Class::Todo);
    assert_eq!(
        next.items[&item_id("acme-demo-18")].batch,
        Some(batch("b2"))
    );
}

/// I2 in one list batch: its probe reads again only the issues that changed, so when #17 is
/// done (its issue closed) the `chained` #18 of the same list is read again too.
#[test]
fn a_blocker_in_the_same_list_batch_is_seen() {
    let (state, mut inbox) = past_gate();
    let (state, _) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#17", "acme/demo#18"],
        vec![row("acme/demo", 17), chained_row(18, "acme/demo#17")],
    );
    let mut done = row("acme/demo", 17);
    done.class = Class::Done;

    let closed = apply_at(
        &state,
        &inbox,
        &of(
            "b2",
            change_of(
                vec![done, chained_row(18, "acme/demo#17")],
                &["acme-demo-17"],
            ),
        ),
    )
    .unwrap();

    assert_eq!(read_again(&closed), ["acme-demo-18"], "{:?}", closed.work);
}

/// `state` with b1 closed (its Items loose) and the loose group begun a minute before now.
fn only_loose_work(inbox: &mut BTreeMap<InboxId, InboxDoc>) -> HudState {
    let (state, start_inbox) = on_board(vec![row("acme/demo", 15)]);
    inbox.extend(start_inbox);
    let closed = taken_patch(
        &state,
        inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    inbox.extend(closed.inbox);
    let mut state = closed.state.unwrap();
    state.workspace.loose_began_at = Some(millis() - 60_000);
    state
}

/// The trust `confirm` of acme/demo, asked half a minute before now.
fn trust_asked_earlier() -> Question {
    crate::domain::repo_asks::trust_question(
        &RepoName::new("acme/demo").unwrap(),
        &crate::domain::HostName::new("local").unwrap(),
        std::path::Path::new("/c/demo"),
        &Timestamp::from_epoch_millis(i64::try_from(millis()).unwrap() - 30_000),
    )
}

/// I6 (R17): the loose group (acme-demo-15, a closed batch's Item) asks to trust acme/demo's
/// clone; the user then begins b2, and answers Yes. The card is the workspace's, asked after the
/// loose group began: it is taken (not SUPERSEDED), and the trust is written.
#[test]
fn a_trust_card_asked_by_loose_work_is_answered_after_a_batch_begins() {
    let mut inbox = BTreeMap::new();
    let mut state = only_loose_work(&mut inbox);
    state
        .questions
        .insert(qid("repo-acme-demo-1"), trust_asked_earlier());
    let state = second(
        &state,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/api#5"]}),
    );

    let (doc_id, yes) = answer_to(&state, &qid("repo-acme-demo-1"), "Yes");
    let patch = taken_patch(&state, &inbox, &doc_id, &yes);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Trust { repo, .. } if repo.as_str() == "acme/demo")),
        "{:?}",
        patch.work
    );
}

/// R17: a trust answer waits only while no open work has its Board commit: b2 awaits its own
/// (a restart's), the loose group's landed, so the answer is taken at once.
#[test]
fn a_trust_answer_waits_for_no_batchs_board_read_when_the_loose_group_landed() {
    let mut inbox = BTreeMap::new();
    let mut state = only_loose_work(&mut inbox);
    state
        .questions
        .insert(qid("repo-acme-demo-1"), trust_asked_earlier());
    let state = second(
        &state,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/api#5"]}),
    );
    let (doc_id, yes) = answer_to(&state, &qid("repo-acme-demo-1"), "Yes");
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), yes.clone());
    let take = |loose: BoardCommit| {
        in_context(&now(), &[], |ctx| {
            crate::domain::rules::take_with(&state, &docs, &doc_id, &yes, ctx, &|task| {
                if task.is_loose() {
                    loose
                } else {
                    BoardCommit::Awaited
                }
            })
        })
    };

    assert_eq!(
        take(BoardCommit::Awaited),
        None,
        "no open work knows the clones yet"
    );
    let Some(Taking::Taken(patch)) = take(BoardCommit::Landed) else {
        panic!("taken once the loose group's board landed");
    };
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
}

/// R17: one Looks right on the setup card confirms acme/demo for every batch: each batch's
/// Items held for the setup start, each on its own Worker port, and b2's Item a restart held
/// blocked for the setup gets the line that its `retry` starts it.
#[test]
fn a_setup_answer_starts_every_batch_of_that_repository() {
    use crate::domain::dispatch::{REPO_ANSWERED_RETRY, WAITS_FOR_THE_SETUP};
    use crate::domain::repo_setup::SetupState;
    let demo = RepoName::new("acme/demo").unwrap();
    let (state, mut inbox) = past_gate();
    let mut state =
        crate::domain::examples::with_rows(&state, crate::domain::examples::dev_rows(4110));
    let entry = state.repos.get_mut(&demo).unwrap();
    let proposal = entry.proposal.take().unwrap();
    entry.state = SetupState::Reading;

    let (mut state, _) = second_on_board(
        &state,
        &mut inbox,
        &["acme/demo#17", "acme/demo#18"],
        vec![row("acme/demo", 17), row("acme/demo", 18)],
    );
    rate_now(&mut state, "acme-demo-17", "h17");
    let held = state.items.get_mut(&item_id("acme-demo-18")).unwrap();
    held.class = Class::Blocked;
    held.next = Some(WAITS_FOR_THE_SETUP.to_owned());
    let (gate, state, _) = gate_of(&state, &inbox, "b2");
    let (doc_id, yes) = answer_to(&state, &gate, "Yes");
    let passed = taken_patch(&state, &inbox, &doc_id, &yes);
    inbox.extend(passed.inbox);
    let state = passed.state.unwrap();
    let read = apply_at(
        &state,
        &inbox,
        &of(
            "b1",
            WorkOutcome::SetupRead {
                repo: demo.clone(),
                outcome: Ok(proposal),
            },
        ),
    )
    .unwrap();
    let state = read.state.unwrap();

    let card = qid("setup-acme--demo");
    let (_, looks_right) = answer_to(&state, &card, "Looks right");
    let confirmed = taken_patch(&state, &inbox, &id("1793534400310-answer-s"), &looks_right);

    let mut started = dispatches(&confirmed);
    started.sort_unstable();
    assert_eq!(started, ["acme-demo-15", "acme-demo-16", "acme-demo-17"]);
    let next = confirmed.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-18")].next.as_deref(),
        Some(REPO_ANSWERED_RETRY),
        "b2's held Item hears the answer"
    );
}

/// Ruling R28: a new batch reads each clone's trust again when no batch is live, also beside
/// loose work (an ended loose Item would else keep it for ever); beside a live batch, whose
/// trust writes may be in flight, it keeps the trust.
#[test]
fn a_new_batch_reads_the_trust_again_unless_a_batch_is_live() {
    let trusted = |state: &mut HudState| {
        state.workspace.trusted.insert("acme/demo".to_owned());
    };
    let mut inbox = BTreeMap::new();
    let mut loose = only_loose_work(&mut inbox);
    trusted(&mut loose);
    let begun = second(
        &loose,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/api#5"]}),
    );
    assert!(
        begun.workspace.trusted.is_empty(),
        "loose work keeps no trust"
    );

    let (mut live, mut inbox) = past_gate();
    trusted(&mut live);
    let begun = second(
        &live,
        &mut inbox,
        &json!({"type": "list", "refs": ["acme/api#5"]}),
    );
    assert!(
        begun.workspace.trusted.contains("acme/demo"),
        "a live batch keeps it"
    );
}

/// [`running`] with acme/demo#13 (On Hold) and #21 (In Review with no PR), both `blocked` by
/// b1's board and never rated, and #22 rated `todo` (text `h22`), then b1 closed: each is loose
/// and held, and keeps its batch's Class (Ruling R36).
fn closed_with_blocked() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    use crate::domain::carry::examples::item;
    let (mut state, inbox) = running();
    let mut on_hold = item("acme/demo", 13, "blocked");
    on_hold.next = Some("On Hold until #9".to_owned());
    put(&mut state, item_id("acme-demo-13"), on_hold);
    let mut in_review = item("acme/demo", 21, "blocked");
    in_review.next = Some("In Review without an open PR that closes it".to_owned());
    put(&mut state, item_id("acme-demo-21"), in_review);
    put(
        &mut state,
        item_id("acme-demo-22"),
        item("acme/demo", 22, "todo"),
    );
    rate_now(&mut state, "acme-demo-22", "h22");
    let closed = taken_patch(
        &state,
        &inbox,
        &id(ADD),
        &batch_settings("b1", None, None, true),
    );
    let next = closed.state.unwrap();
    for freed in ["acme-demo-13", "acme-demo-21", "acme-demo-22"] {
        let it = &next.items[&item_id(freed)];
        assert_eq!(it.batch, None, "{freed}");
        assert!(it.held_for_yes && it.kept_from_batch, "{freed}");
    }
    (next, inbox)
}

/// The loose group's read of #13, #21 and #22 as a list reads them: every row `todo` (a list
/// has no board Status), #22's text unchanged.
fn loose_list_read(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let mut read = change(vec![
        row("acme/demo", 13),
        row("acme/demo", 21),
        row("acme/demo", 22),
    ]);
    read.hashes = BTreeMap::from([(item_id("acme-demo-22"), hash("h22"))]);
    apply_at(
        state,
        inbox,
        &of(BatchId::LOOSE, WorkOutcome::Changed(read)),
    )
    .unwrap_or_default()
}

/// Ruling R36: a close frees its batch's blocked Items as loose work that stays blocked: the
/// loose group's list read (every row `todo`) changes no Class, rates none and asks no card.
#[test]
fn a_closed_batchs_blocked_items_stay_blocked_over_the_loose_read() {
    let (state, inbox) = closed_with_blocked();

    let patch = loose_list_read(&state, &inbox);

    let next = patch.state.clone().unwrap_or(state);
    for blocked in ["acme-demo-13", "acme-demo-21"] {
        assert_eq!(
            next.items[&item_id(blocked)].class,
            Class::Blocked,
            "{blocked}"
        );
        assert!(next.items[&item_id(blocked)].kept_from_batch, "{blocked}");
    }
    assert_eq!(
        next.items[&item_id("acme-demo-21")].next.as_deref(),
        Some("In Review without an open PR that closes it")
    );
    assert_eq!(rates(&patch), Vec::<&str>::new(), "no rating");
    assert!(
        !next
            .questions
            .keys()
            .any(|id| id.as_str().starts_with("acme-demo-13-start")
                || id.as_str().starts_with("acme-demo-21-start")),
        "no card: {:?}",
        next.questions.keys().collect::<Vec<_>>()
    );
}

/// Ruling R36: a freed rated `todo` Item whose text did not change is not rated again by the
/// loose group's read; it asks its card as held loose work.
#[test]
fn a_freed_rated_item_with_the_same_text_is_not_rated_again() {
    let (state, inbox) = closed_with_blocked();

    let patch = loose_list_read(&state, &inbox);

    assert_eq!(rates(&patch), Vec::<&str>::new());
    let next = patch.state.unwrap_or(state);
    let it = &next.items[&item_id("acme-demo-22")];
    assert_eq!(it.class, Class::Todo);
    assert!(it.tier.is_some(), "its rating stays");
}

/// Ruling R36: a freed blocked Item stays blocked until its own `retry`, which makes it `todo`,
/// rates it (it has no rating) and, once rated, asks its loose start card.
#[test]
fn a_retry_frees_a_closed_batchs_blocked_item() {
    let (state, inbox) = closed_with_blocked();
    let read = loose_list_read(&state, &inbox);
    let state = read.state.unwrap_or(state);
    let (doc_id, retry) = command("retry", Some("acme-demo-13"));

    let retried = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(rates(&retried), ["acme-demo-13"]);
    let mut next = retried.state.unwrap();
    let it = &next.items[&item_id("acme-demo-13")];
    assert_eq!(it.class, Class::Todo);
    assert!(!it.kept_from_batch);
    assert!(it.held_for_yes, "still held for the Yes");
    assert_eq!(
        lines_of(
            &next,
            "acme-demo-13",
            crate::domain::commands::READ_AS_LOOSE_WORK
        ),
        1
    );
    assert_eq!(
        next.items[&item_id("acme-demo-21")].class,
        Class::Blocked,
        "the other stays blocked"
    );
    let mut docs = inbox.clone();
    docs.extend(retried.inbox);
    rate_now(&mut next, "acme-demo-13", "h13");
    let settled = apply_at(&next, &docs, &of(BatchId::LOOSE, WorkOutcome::Settled)).unwrap();
    assert!(
        settled
            .asked
            .iter()
            .any(|id| id.as_str().starts_with("acme-demo-13-start-")),
        "{:?}",
        settled.asked
    );
    assert_eq!(
        dispatches(&settled),
        Vec::<&str>::new(),
        "nothing before the Yes"
    );
}

/// A `batchSettings` doc that asks both `close` and `startAgain` is refused whole, with a
/// note: the batch stays open and nothing is asked.
#[test]
fn a_close_with_start_again_is_refused() {
    let (state, inbox) = running();
    let mut doc = batch_settings("b1", None, None, true);
    if let InboxDoc::BatchSettings { start_again, .. } = &mut doc {
        *start_again = true;
    }

    let patch = taken_patch(&state, &inbox, &id(ADD), &doc);

    assert_eq!(patch.state, None, "nothing changed");
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(
        settings_note(patch.inbox.values().next().unwrap()),
        Some(crate::domain::rules::views::CLOSE_AND_START_AGAIN)
    );
}

/// Ruling R36: a rated freed blocked Item's `retry` pays no rating: it is `todo` at once, and its
/// loose start card rings once.
#[test]
fn a_retry_of_a_rated_freed_blocked_item_rates_nothing_and_asks_its_card_once() {
    let (mut state, inbox) = closed_with_blocked();
    rate_now(&mut state, "acme-demo-13", "h13");
    state.items.get_mut(&item_id("acme-demo-13")).unwrap().class = Class::Blocked;
    let (doc_id, retry) = command("retry", Some("acme-demo-13"));

    let retried = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(rates(&retried), Vec::<&str>::new(), "no rating paid");
    let next = retried.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-13")].class, Class::Todo);
    // The retry's own commit asks the card (the loose group's rules run on it).
    let cards: Vec<&QuestionId> = retried
        .asked
        .iter()
        .filter(|id| id.as_str().starts_with("acme-demo-13-start-"))
        .collect();
    assert_eq!(cards.len(), 1, "{:?}", retried.asked);
    let mut docs = inbox.clone();
    docs.extend(retried.inbox);
    let again = apply_at(&next, &docs, &of(BatchId::LOOSE, WorkOutcome::Settled));
    assert!(
        again.is_none_or(|patch| !patch
            .asked
            .iter()
            .any(|id| id.as_str().starts_with("acme-demo-13-start-"))),
        "it rings once"
    );
}

/// Ruling R36: a loose card's Start clears the mark: the loose group's reads decide its Class
/// from then on.
#[test]
fn a_loose_start_clears_the_kept_class_mark() {
    let (state, inbox) = closed_with_blocked();
    // The close's commit asked #22's loose card (rated `todo`, held).
    let card = state
        .questions
        .keys()
        .find(|id| id.as_str().starts_with("acme-demo-22-start-"))
        .cloned()
        .expect("#22's loose card");
    let (doc_id, start) = answer_to(&state, &card, "Start");

    let started = taken_patch(&state, &inbox, &doc_id, &start);

    let it = &started.state.unwrap().items[&item_id("acme-demo-22")];
    assert!(!it.held_for_yes);
    assert!(!it.kept_from_batch, "the mark goes with the Start");
}
