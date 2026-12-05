use super::*;

// Task 13: the results `BLOCKED:` and none; the commands.

/// Task 6c (spec §8.6): a `c2/high` Worker's `BLOCKED:` is a FAIL whose ESCALATE step is
/// `c3/high`: the old Worker stopped, then a fresh start (never a resume) on that cell, the
/// rated Tier untouched; the escalation counts and its line is written once the start lands.
#[test]
fn blocked_escalates_one_class_up_at_high_in_a_fresh_session() {
    let (state, inbox) = running();
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";

    let (patch, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert_eq!(
        then,
        Some(&Work::Dispatch {
            item: item_id("acme-demo-15"),
            port: None,
            stored: Some("fake-acme-demo-15".to_owned()),
            orphan: false,
            kind: StartKind::Escalation {
                reason: "the migration conflicts with #4".to_owned()
            },
        })
    );
    assert!(dispatches(&patch).is_empty(), "no start before the stop");
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.tier, Some(cell("c3/high")));
    assert_eq!(item.class, Class::Todo);
    let pending = item.route.as_ref().unwrap().pending().unwrap();
    assert_eq!(
        (pending.target(), pending.trigger(), pending.reason()),
        (
            cell("c3/high"),
            crate::domain::routing::Trigger::Blocked,
            "the migration conflicts with #4"
        )
    );
    assert_eq!(pending.last(), text, "the BLOCKED: turn's last message");
    // The slot is held, by the start in flight: nothing else starts on it.
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(
        (worker.state, worker.id.as_deref()),
        (WorkerState::Working, None)
    );

    let landed = apply_at(&next, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();
    let item = &landed.items[&item_id("acme-demo-15")];
    assert_eq!(
        lines_of(
            &landed,
            "acme-demo-15",
            "retried on opus/high: blocked: the migration conflicts with #4"
        ),
        1
    );
    assert_eq!(item.route.as_ref().unwrap().escalations(), 1);
    assert_eq!(item.route.as_ref().unwrap().pending(), None);
}

/// Task 6c: an escalation never writes the rated Tier: `rating.tier` stays the table's
/// cell; only the Item's Tier and its route move.
#[test]
fn an_escalation_never_overwrites_the_rated_tier() {
    let (state, inbox) = running();
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";

    let (patch, _) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.rating.as_ref().unwrap().tier, cell("c2/high"));
    assert_eq!(item.route.as_ref().unwrap().rated(), cell("c2/high"));
    assert_eq!(item.tier, Some(cell("c3/high")));
}

/// Task 6c (spec §8.6): `escalations` rises when the escalated start lands, never at the
/// FAIL nor at its commit, so a start held or taken back counts nothing.
#[test]
fn escalations_rise_when_the_start_lands() {
    let (state, inbox) = running();
    let text = "Cannot add it.\nBLOCKED: the migration conflicts with #4";

    let (patch, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let committed = patch.state.unwrap();
    let count = |state: &HudState| {
        state.items[&item_id("acme-demo-15")]
            .route
            .as_ref()
            .unwrap()
            .escalations()
    };
    assert_eq!(count(&committed), 0, "at its commit");

    let landed = apply_at(&committed, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(count(&landed), 1, "at its landing");
}

/// Review Focus 1: an Agent's turn is read by its role's rule, never as a Worker's: a
/// `QA:`, `PR:` or `QUESTION:` last line is a turn with no result (the resume once), never
/// a QA plan, a PR or a Question.
#[test]
fn an_agents_qa_line_is_a_no_result_turn() {
    for text in [
        "Found it.\nQA: http://localhost:5174 @ abc1234",
        "Found it.\nPR: https://github.com/acme/demo/pull/151",
        "QUESTION: Which schema? | recommended: the new one",
    ] {
        let (state, inbox) = running_agent();

        let patch = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

        let (id, then) = stop_of(&patch);
        assert_eq!(id, "fake-acme-demo-15", "{text}");
        assert!(
            matches!(then, Some(Work::Resume { text, .. }) if text == crate::domain::worker::CONTINUE),
            "{text}: {then:?}"
        );
        assert!(patch.asked.is_empty(), "{text}");
        let next = patch.state.unwrap();
        let item = &next.items[&item_id("acme-demo-15")];
        assert_eq!((item.class, &item.pr), (Class::Todo, &None), "{text}");
        assert!(
            item.history
                .values()
                .any(|line| line == "resumed gh-15-cause"),
            "{text}"
        );
        assert!(!item.history.values().any(|line| line.starts_with("QA: ")));
        let worker = worker_of(&next, "acme-demo-15");
        assert_eq!((worker.state, worker.resumed), (WorkerState::Working, true));
    }
}

/// Ruling 2C-P9, restored by the user's ruling of 2026-11-15 (replacing Task 6c's step): an
/// Agent's `BLOCKED:` blocks the Item at once with its reason, its Agent `failed`: no
/// escalation step, no paid second start, no card, its own Worker's flag untouched. The cause
/// Agent's reason is the hand-off's (Task 7): "hand-off: <reason>".
#[test]
fn an_agents_blocked_blocks_at_once_with_its_reason() {
    let (state, inbox) = running_agent();
    let text = "BLOCKED: the probe does not reproduce the fault";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

    assert_eq!(patch.work, Vec::<Work>::new(), "no stop, no start");
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("research: the probe does not reproduce the fault")
    );
    assert_eq!(item.tier, state.items[&item_id("acme-demo-15")].tier);
    assert_eq!(item.route, state.items[&item_id("acme-demo-15")].route);
    assert!(
        !item
            .history
            .values()
            .any(|line| line.starts_with("retried on ")),
        "{:?}",
        item.history
    );
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(
        (worker.state, worker.escalated),
        (WorkerState::Failed, false)
    );
    assert!(
        next.questions
            .keys()
            .all(|qid| !qid.as_str().starts_with("ceiling-")),
        "no card"
    );
}

/// A resumed Run starts an Agent's start in flight again as the Agent's, never as the
/// Item's first Worker.
#[test]
fn a_resumed_agent_start_in_flight_starts_as_the_agent() {
    let (mut state, _) = dispatched_state();
    let role = crate::domain::worker::Role::Design;
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = Some(Worker::agent(role));

    assert!(
        super::orphans(&state).contains(&Work::Dispatch {
            item: item_id("acme-demo-15"),
            port: None,
            stored: None,
            orphan: true,
            kind: StartKind::Agent { role },
        }),
        "{:?}",
        super::orphans(&state)
    );
}

/// I5: the start that depends on a stop is handed out only once the stop's row read
/// confirmed it, and only while the Item still holds its slot.
#[test]
fn a_dependent_start_waits_for_the_stops_row_read() {
    let (state, inbox) = running();
    let text = "BLOCKED: the migration conflicts with #4";
    let (blocked, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let (_, then) = stop_of(&blocked);
    let then = then.unwrap().clone();
    let next = blocked.state.unwrap();

    let stopped = worker_result(
        "acme-demo-15",
        WorkerEvent::Stopped {
            then: Some(Box::new(then.clone())),
        },
    );
    let patch = apply_at(&next, &inbox, &stopped).unwrap();
    assert_eq!(patch.work, vec![then.clone()]);
    assert_eq!(patch.state, None, "the stop itself changes nothing");

    // A stop that is not confirmed hands nothing out: the Item waits for a retry.
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StopFailed {
            id: "fake-acme-demo-15".to_owned(),
            reason: "its row still shows a live process after 10 s".to_owned(),
            then: Some(Box::new(then)),
        },
    );
    let patch = apply_at(&next, &inbox, &failed).unwrap();
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let after = patch.state.unwrap();
    let item = &after.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    let worker = worker_of(&after, "acme-demo-15");
    assert_eq!(
        (worker.state, worker.id.as_deref()),
        (WorkerState::Failed, Some("fake-acme-demo-15"))
    );
}

/// Issue #108: at the ceiling a FAIL stops, and no card offers a step past it.
#[test]
fn at_the_ceiling_a_fail_stops_with_no_card() {
    let (state, inbox) = running_on_the_cell("c3/high");
    let text = "BLOCKED: the API key is missing";

    let (patch, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    // Spec §8.6: ESCALATE(c3/high) is c4/high, above the default ceiling: no start, the Item
    // `blocked` "<reason> (stopped at <cell>)", and no card.
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "no card: {:?}", patch.asked);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("the API key is missing (stopped at opus/high)")
    );

    let live = next
        .items
        .values()
        .filter(|item| crate::domain::item::has_live_worker(item))
        .count();
    assert_eq!(
        next.workspace.last().unwrap().state,
        BatchState::Open,
        "{live} live"
    );
    assert!(
        item.history
            .values()
            .any(|line| line == "blocked: the API key is missing")
    );
    // Its turn ended: no live Worker is left to follow, stop or count.
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(worker.state, WorkerState::Failed);
    assert_eq!(worker.last_result, Some(TextHash::of_text(text)));
    // The same tail at the next poll changes nothing.
    assert_eq!(
        apply_at(&next, &inbox, &polled(ended_row(), text, None)),
        None
    );
}

/// Call 29: a Worker adopted with no rating has no route: its `BLOCKED:` blocks, no step and
/// no card.
#[test]
fn an_adopted_worker_with_no_rating_blocks() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.rating = None;
    item.tier = None;
    item.route = None;

    let (patch, _) = through_the_no(
        &state,
        &inbox,
        &polled(ended_row(), "BLOCKED: unclear issue", None),
    );

    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-15")].class, Class::Blocked);
}

/// The final wave's T9, kept: a `retry` of that blocked Worker is one ESCALATE step of its
/// route (spec §8.6), and call 29 gives it none; a start needs a route's or a rating's cell
/// (`worker::tier_of`), so the retry starts nothing and is noted "nothing to retry". Before
/// Task 6c it started a fresh session on a fixed escalation cell (gone with 6c): restoring it
/// would invent a cell and a route, after which its `BLOCKED:` would escalate, against call 29.
#[test]
fn a_retry_of_an_adopted_worker_with_no_rating_starts_nothing() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.rating = None;
    item.tier = None;
    item.route = None;
    let (patch, _) = through_the_no(
        &state,
        &inbox,
        &polled(ended_row(), "BLOCKED: unclear issue", None),
    );
    let blocked = patch.state.unwrap();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::commands::NOTHING_TO_RETRY)
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

/// Spec §9.1: no worker rules are loaded any more, so the old line `BLOCKED: no … <name>` is a block like any
/// other: no Question, the blocker read of its reason, and the same escalation past the No.
#[test]
fn an_old_blocked_line_takes_the_blocked_path() {
    let (state, inbox) = running();
    let text = "BLOCKED: no skill fix-issue";

    let blocked = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

    assert_eq!(blocked.asked, Vec::<QuestionId>::new());
    let next = blocked.state.as_ref().unwrap();
    assert_eq!(
        lines_of(next, "acme-demo-15", "blocked: no skill fix-issue"),
        1
    );
    let (patch, _) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch { kind: StartKind::Escalation { reason }, .. })
                if reason == "no skill fix-issue"
        ),
        "{then:?}"
    );
}

/// A store written before spec §9.1 may still hold a generic-prompt `confirm` (Ruling T3): any
/// answer is taken `superseded`, the `confirm` goes, and the Item starts again once as a first
/// start, as the old Yes did (no class step, no escalation). A second answer starts nothing.
#[test]
fn an_answer_to_an_old_generic_prompt_confirm_is_superseded() {
    let (mut state, inbox) = running();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Blocked;
    let qid = QuestionId::new("acme-demo-15-1").unwrap();
    state.questions.insert(
        qid.clone(),
        Question::yes_no(
            &item_id("acme-demo-15"),
            "Run acme/demo#15 on the generic prompt?".to_owned(),
            "the clone cannot load the worker skill fix-issue".to_owned(),
            None,
            crate::domain::question::YesNo::Yes.because("The generic prompt does the same work."),
            &now(),
        ),
    );
    let tier = state.items[&item_id("acme-demo-15")].tier;

    let (doc_id, no) = answer_to(&state, &qid, "No");
    let patch = taken_patch(&state, &inbox, &doc_id, &no);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::answers::SUPERSEDED)
    );
    let (stopped, then) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15");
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
    assert!(!next.questions.contains_key(&qid), "the confirm is gone");
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.tier, tier, "no class step");
    assert_eq!(
        item.route
            .as_ref()
            .map(crate::domain::routing::Route::escalations),
        state.items[&item_id("acme-demo-15")]
            .route
            .as_ref()
            .map(crate::domain::routing::Route::escalations)
    );

    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox);
    let (_, again) = answer_to(&state, &qid, "Yes");
    let again_id = id("1793534400301-answer-n");
    let second = taken_patch(&next, &inbox, &again_id, &again);
    assert_eq!(
        note_of_any(&second.inbox[&again_id]),
        Some(crate::domain::answers::SUPERSEDED)
    );
    assert_eq!(second.work, Vec::<Work>::new());
}

/// An answer to a Worker's Question and an approval wait too: their reads of the Worker
/// would run against a Run whose Workers nothing follows yet.
#[test]
fn an_answer_to_a_worker_waits_for_a_resumed_runs_board_commit() {
    let (state, inbox) = running();
    let asked = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which branch?", None),
    )
    .unwrap();
    let waiting = asked.state.unwrap();
    let (doc_id, answer) = answer_to(&waiting, &asked.asked[0], "main");

    assert_eq!(take_awaited(&waiting, &inbox, &doc_id, &answer), None);
}

#[test]
fn an_approval_waits_for_a_resumed_runs_board_commit() {
    let (state, inbox, _) = decided_on("allow");

    assert_eq!(
        take_awaited(&state, &inbox, &id(APPROVAL), &inbox[&id(APPROVAL)]),
        None
    );
}

#[test]
fn a_chatty_turn_is_resumed_once_and_the_second_fails_the_worker() {
    let (state, inbox) = running();
    let chatty = "I looked at the handlers. Starting now.";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), chatty, None)).unwrap();

    // Its row still lives: stopped first, then resumed under its sessionId.
    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert_eq!(
        then,
        Some(&Work::Resume {
            item: item_id("acme-demo-15"),
            session_id: "session-acme-demo-15".to_owned(),
            text: "continue".to_owned(),
            // Stamped when the resume is committed: its one rule adopts no older row.
            since: u64::try_from(now().epoch_millis()).ok(),
            rule: None,
            docs: Vec::new(),
            orphan: false,
        })
    );
    let next = patch.state.unwrap();
    let worker = worker_of(&next, "acme-demo-15");
    assert!(worker.resumed);
    assert_eq!(worker.state, WorkerState::Working);
    assert_eq!(worker.last_result, Some(TextHash::of_text(chatty)));
    assert!(
        next.items[&item_id("acme-demo-15")]
            .history
            .values()
            .any(|line| line == "resumed gh-15")
    );
    // The same tail while the stop and the resume run: nothing.
    assert_eq!(
        apply_at(&next, &inbox, &polled(stopped_row(), chatty, None)),
        None
    );

    // A stopped row is resumed with no stop.
    let direct = apply_at(&state, &inbox, &polled(stopped_row(), chatty, None)).unwrap();
    assert!(matches!(direct.work.as_slice(), [Work::Resume { .. }]));

    // The resumed turn ends with no result again: a FAIL `stalled` (spec §8.6, Task 6c),
    // which steps up as a `BLOCKED:` does.
    let again = "Still reading.";
    let patch = apply_at(&next, &inbox, &polled(ended_row(), again, None)).unwrap();
    let (_, then) = stop_of(&patch);
    assert!(
        matches!(then, Some(Work::Dispatch { kind: StartKind::Escalation { reason }, .. })
            if reason == "worker failed twice: Still reading."),
        "{then:?}"
    );
    let failed = patch.state.unwrap();
    let item = &failed.items[&item_id("acme-demo-15")];
    let pending = item.route.as_ref().unwrap().pending().unwrap();
    assert_eq!(
        (pending.trigger(), pending.last()),
        (crate::domain::routing::Trigger::Stalled, again)
    );
    assert!(
        item.history
            .values()
            .any(|line| line == "worker failed twice: Still reading.")
    );

    // At the ceiling the stall blocks the Item, its Worker `failed`, with no card (issue #108).
    let (mut top, inbox) = running_on_the_cell("c3/high");
    top.items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .resumed = true;
    let patch = apply_at(&top, &inbox, &polled(ended_row(), again, None)).unwrap();
    assert_eq!(patch.work, Vec::<Work>::new());
    assert!(patch.asked.is_empty(), "no card: {:?}", patch.asked);
    let failed = patch.state.unwrap();
    let item = &failed.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("worker failed twice: Still reading. (stopped at opus/high)")
    );
    assert_eq!(
        worker_of(&failed, "acme-demo-15").state,
        WorkerState::Failed
    );
}

/// A gone row whose transcript is not found has ended with no result: it is resumed
/// once, and a second time it failed; never followed as `working` for ever.
#[test]
fn a_gone_row_with_no_transcript_takes_the_no_result_path() {
    let (state, inbox) = running();
    let gone = worker_result(
        "acme-demo-15",
        WorkerEvent::Row {
            row: None,
            tail: Some(TranscriptTail::default()),
            needs: None,
        },
    );

    let patch = apply_at(&state, &inbox, &gone).unwrap();

    assert!(
        matches!(patch.work.as_slice(), [Work::Resume { .. }]),
        "{:?}",
        patch.work
    );
    let resuming = patch.state.unwrap();
    assert!(worker_of(&resuming, "acme-demo-15").resumed);
    assert_eq!(
        apply_at(&resuming, &inbox, &gone),
        None,
        "nothing again while the resume runs"
    );
    let resumed = apply_at(
        &resuming,
        &inbox,
        &worker_result(
            "acme-demo-15",
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let failed = apply_at(&resumed, &inbox, &gone).unwrap();

    // A FAIL `stalled` (Task 6c): a new session one step up, the old one stopped first.
    let (_, then) = stop_of(&failed);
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
    let failed = failed.state.unwrap();
    assert_eq!(
        failed.items[&item_id("acme-demo-15")]
            .route
            .as_ref()
            .unwrap()
            .pending()
            .map(crate::domain::routing::PendingEscalation::trigger),
        Some(crate::domain::routing::Trigger::Stalled)
    );
}

#[test]
fn a_result_line_clears_the_resume_mark() {
    let (state, inbox) = running();
    let resumed = apply_at(&state, &inbox, &polled(ended_row(), "Reading.", None))
        .unwrap()
        .state
        .unwrap();
    assert!(worker_of(&resumed, "acme-demo-15").resumed);

    let asked = apply_at(
        &resumed,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap()
    .state
    .unwrap();

    assert!(!worker_of(&asked, "acme-demo-15").resumed);
}

/// Task 12 review: a resume's copy has a new sessionId, and its transcript starts with
/// the original's entries: the result line acted on before is not acted on again.
#[test]
fn a_resumed_copy_keeps_the_last_result() {
    let (state, inbox) = running();
    let text = "QUESTION: Which schema?";
    let asked = apply_at(&state, &inbox, &polled(ended_row(), text, None))
        .unwrap()
        .state
        .unwrap();
    let copy = worker_result(
        "acme-demo-15",
        WorkerEvent::Resumed {
            id: "fake-copy".to_owned(),
            session_id: "session-copy".to_owned(),
        },
    );
    let resumed = apply_at(&asked, &inbox, &copy).unwrap().state.unwrap();
    let worker = worker_of(&resumed, "acme-demo-15");
    assert_eq!(worker.id.as_deref(), Some("fake-copy"));
    assert_eq!(worker.last_result, Some(TextHash::of_text(text)));

    let mut row = ended_row();
    row.id = "fake-copy".to_owned();
    row.session_id = Some("session-copy".to_owned());
    assert_eq!(apply_at(&resumed, &inbox, &polled(row, text, None)), None);
}

#[test]
fn an_item_that_left_the_scope_stops_its_worker_first() {
    let (state, inbox) = running();
    let mut read = change(vec![row("acme/demo", 16)]);
    read.gone = BTreeMap::from([(item_id("acme-demo-15"), GoneAs::LeftScope)]);

    let patch = changed(&state, &inbox, read);

    // Bounded resources, Task 3: the end cleans up its worktree after the stop.
    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert!(
        matches!(then, Some(Work::CleanUp { name, .. }) if name.as_str() == "gh-15"),
        "{then:?}"
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Skipped, Some(GONE_LEFT_THE_SCOPE))
    );
    assert_eq!(worker_of(&next, "acme-demo-15").state, WorkerState::Failed);
}

/// Ledger minor: a `retry` before the first Yes starts nothing, guarded or not: no Worker
/// starts before it (D18); a retry of a step GitHub's keeps working before it.
#[test]
fn a_retry_before_the_first_yes_starts_nothing() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    *it = rated(it.clone(), "sonnet/high", "standard", Some("h1"));
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    for patch in [
        taken_patch(&state, &inbox, &doc_id, &retry),
        taken_guarded(&state, &inbox, &doc_id, &retry),
    ] {
        assert_eq!(
            note_of_any(&patch.inbox[&doc_id]),
            Some(crate::domain::start_card::WAITS_FOR_A_GATE)
        );
        assert_eq!(patch.work, Vec::<Work>::new());
        only_the_retry_line(&state, &patch, "acme-demo-15");
    }
}

/// Ledger minor: past the guard a retry's escalation does not take a held "would …" line
/// as its reason.
#[test]
fn a_retry_ignores_a_would_line_as_its_reason() {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some("would start gh-15".to_owned());
    it.worker.as_mut().unwrap().state = WorkerState::Blocked;
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    // Task 6c: the reason rides on the route's pending start, written at its landing.
    let next = patch.state.unwrap();
    let pending = next.items[&item_id("acme-demo-15")]
        .route
        .as_ref()
        .unwrap()
        .pending()
        .cloned()
        .unwrap();
    assert_eq!(
        (pending.trigger(), pending.reason()),
        (
            crate::domain::routing::Trigger::Retry,
            "retried from the HUD"
        )
    );
}

/// U18: under the guard a `retry` of a rated Item with no Worker (a start that failed)
/// writes "would start gh-15": no Worker, no work, though that arm skips the room check.
#[test]
fn under_the_write_guard_a_retry_writes_would_start() {
    let (state, inbox) = past_gate();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_guarded(&state, &inbox, &doc_id, &retry);

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert!(patch.inbox.contains_key(&doc_id), "taken");
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.next.as_deref(), Some("would start gh-15"));
    assert_eq!(item.worker, None);
    assert_eq!(item.class, Class::Todo);

    // A live Worker (a seeded store's) is not escalated either: no stop, no start.
    let (running, inbox) = running();
    let patch = taken_guarded(&running, &inbox, &doc_id, &retry);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("would start gh-15")
    );
    assert_eq!(
        worker_of(&next, "acme-demo-15"),
        worker_of(&running, "acme-demo-15")
    );
}

#[test]
fn retry_escalates_a_live_or_ended_worker() {
    let (state, inbox) = running();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert!(matches!(
        then,
        Some(Work::Dispatch {
            kind: StartKind::Escalation { .. },
            ..
        })
    ));
    let next = patch.state.unwrap();
    // One ESCALATE step of the cell it ran on (`c2/high`), not counted (spec §8.6).
    assert_eq!(
        next.items[&item_id("acme-demo-15")].tier,
        Some(cell("c3/high"))
    );

    // An Opus Worker that ended blocked: from Opus too, with its reason.
    let mut blocked = state.clone();
    let item = blocked.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.rating.as_mut().unwrap().tier = cell("c3/medium");
    let blocked = apply_at(
        &blocked,
        &inbox,
        &polled(ended_row(), "BLOCKED: tests are red", None),
    )
    .unwrap()
    .state
    .unwrap();
    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);
    let (_, then) = stop_of(&patch);
    assert!(matches!(
        then,
        Some(Work::Dispatch { kind: StartKind::Escalation { reason }, .. }) if reason == "tests are red"
    ));
    assert_eq!(
        patch.state.unwrap().items[&item_id("acme-demo-15")].class,
        Class::Todo
    );
}

#[test]
fn retry_with_nothing_to_retry_is_noted() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some("nothing to retry"));

    // A start that failed (rated, no Worker) starts again on its own Tier.
    let (state, inbox) = dispatched_state();
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "the session's row did not show within 10 s".to_owned(),
        },
    );
    let blocked = apply_at(&state, &inbox, &failed).unwrap().state.unwrap();
    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);
    assert_eq!(
        patch.work,
        vec![Work::Dispatch {
            item: item_id("acme-demo-15"),
            port: None,
            stored: None,
            orphan: true,
            kind: StartKind::First,
        }]
    );
}

/// Task 4b, then Task 7 (A10): a `plan` command ("Plan first", spec §2) of an Item that has not
/// started is taken with no note, so the newest taken one is there for `planner::plan_first`;
/// once the Item's own Worker is live it is noted "the Item has started" and changes nothing.
#[test]
fn a_plan_command_is_taken_with_no_note_until_the_item_starts() {
    let (waiting, inbox) = past_gate();
    let (state, _) = running();
    for on in [true, false] {
        let (doc_id, mut plan) = command("plan", Some("acme-demo-15"));
        if let InboxDoc::Command { on: set, .. } = &mut plan {
            *set = Some(on);
        }

        let patch = taken_patch(&waiting, &inbox, &doc_id, &plan);
        assert!(patch.inbox[&doc_id].done_at().is_some(), "taken");
        assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);

        let patch = taken_patch(&state, &inbox, &doc_id, &plan);
        assert_eq!(
            note_of_any(&patch.inbox[&doc_id]),
            Some(crate::domain::planner::ITEM_HAS_STARTED)
        );
        assert_eq!(patch.state, None);
        assert!(patch.work.is_empty() && patch.asked.is_empty());
    }
}

/// The re-review's Minor 2: a start that fails after a skip released its Worker (a
/// late `StartFailed`) leaves the skipped Item as it is: no `failed` Worker added, its
/// `next` still the skip's, no history line. With a PR (`kept_failed`'s path) and
/// without.
#[test]
fn a_start_that_fails_after_a_skip_leaves_the_skipped_item() {
    for pr in [false, true] {
        let (mut state, inbox) = dispatched_state();
        if pr {
            state.items.get_mut(&item_id("acme-demo-15")).unwrap().pr = Some(
                serde_json::from_value(
                    json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
                )
                .unwrap(),
            );
        }
        let (doc_id, skip) = command("skip", Some("acme-demo-15"));
        let skipped = taken_patch(&state, &inbox, &doc_id, &skip).state.unwrap();
        let failed = worker_result(
            "acme-demo-15",
            WorkerEvent::StartFailed {
                reason: "exit 1".to_owned(),
            },
        );

        let next = apply_at(&skipped, &inbox, &failed).map_or(skipped.clone(), |patch| {
            patch.state.unwrap_or_else(|| skipped.clone())
        });

        assert_eq!(
            next.items[&item_id("acme-demo-15")],
            skipped.items[&item_id("acme-demo-15")],
            "pr: {pr}"
        );
    }
}

/// The re-review's Minor 2: a stop that fails after a skip (an escalation's stop, its
/// start waiting on it) leaves the skipped Item as it is (`kept_failed`).
#[test]
fn a_stop_that_fails_after_a_skip_leaves_the_skipped_item() {
    let (state, inbox) = running();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let escalated = taken_patch(&state, &inbox, &doc_id, &retry);
    let (job, then) = stop_of(&escalated);
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StopFailed {
            id: job.to_owned(),
            reason: "exit 1".to_owned(),
            then: then.cloned().map(Box::new),
        },
    );
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    let skipped = taken_patch(escalated.state.as_ref().unwrap(), &inbox, &doc_id, &skip)
        .state
        .unwrap();

    let next = apply_at(&skipped, &inbox, &failed)
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| skipped.clone());

    assert_eq!(
        next.items[&item_id("acme-demo-15")],
        skipped.items[&item_id("acme-demo-15")]
    );
}

/// The re-review's Minor 2: a late `StartFailed` on an in-review Item whose Worker was
/// released adds no stray `failed` Worker.
#[test]
fn a_late_start_failure_adds_no_worker_to_an_item_without_one() {
    let (mut state, inbox) = dispatched_state();
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.worker = None;
    item.class = Class::InReview;
    item.pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "exit 1".to_owned(),
        },
    );

    let next = apply_at(&state, &inbox, &failed)
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| state.clone());

    assert_eq!(next.items[&item_id("acme-demo-15")].worker, None);
}

#[test]
fn skip_stops_the_worker_and_deletes_its_questions() {
    let (state, inbox) = running();
    let asked = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap()
    .state
    .unwrap();
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));

    let patch = taken_patch(&asked, &inbox, &doc_id, &skip);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    // Its worktree is cleaned up after the stop, as a merged Item's (P3 Task 6).
    let (row, then) = stop_of(&patch);
    assert_eq!(row, "fake-acme-demo-15");
    assert!(matches!(then, Some(Work::CleanUp { .. })), "{then:?}");
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Skipped);
    assert_eq!(item.next.as_deref(), Some("owner skip from HUD"));
    assert!(
        !next
            .questions
            .values()
            .any(|q| q.item() == Some(&item_id("acme-demo-15")))
    );
    assert_eq!(worker_of(&next, "acme-demo-15").state, WorkerState::Failed);
}

#[test]
fn an_answer_to_a_skipped_items_question_is_noted_item_skipped() {
    let (state, inbox) = running();
    let poll = polled(ended_row(), "QUESTION: Which schema?", None);
    let asked = apply_at(&state, &inbox, &poll).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let (answer_id, answer) = answer_to(&asked, &qid, "the new one");
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    let skipped = taken_patch(&asked, &inbox, &doc_id, &skip).state.unwrap();

    let patch = taken_patch(&skipped, &inbox, &answer_id, &answer);

    assert_eq!(note_of_any(&patch.inbox[&answer_id]), Some("item skipped"));
}

// The review of Task 13.

/// A `retry` of an Item that has a PR is refused: the escalation would drop its Class.
#[test]
fn a_retry_of_an_item_with_a_pr_is_noted() {
    let (state, inbox) = running();
    let review = ready_and_published(&state, &inbox, 151);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&review, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::commands::HAS_A_PR)
    );
    only_the_retry_line(&review, &patch, "acme-demo-15");
    assert_eq!(patch.work, Vec::new());
}

/// A fix round's `FIXED:` on an Item with a PR (no Check set): the line, then the engine
/// pushes its commit (P1 Task 11); once the push landed (no reply waits) the fix round ends:
/// the Worker `done`, the Item `in-review`, its PR read again. A reply with no round to key it
/// is a line.
#[test]
fn a_fixed_end_in_a_pr_pushes_then_ends_the_fix_round_and_reads_the_pr() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let mut pr = crate::domain::item::Pr::opened(151);
    // A followed PR's head branch, as its facts read it (Ruling R41: the push goes there).
    pr.head_ref = Some("gh-15".to_owned());
    item.pr = Some(pr);
    let text = "Reply T1:\nFixed.\nFIXED: 3f9a2c1";

    let fixed = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

    assert!(
        matches!(fixed.work.as_slice(), [Work::Push { sha, .. }, Work::Stop { then: None, .. }] if sha == "3f9a2c1"),
        "{:?}",
        fixed.work
    );
    let pushing = fixed.state.unwrap();
    assert_eq!(lines_of(&pushing, "acme-demo-15", "fixed at 3f9a2c1"), 1);
    assert_eq!(
        lines_of(
            &pushing,
            "acme-demo-15",
            "reply to an unknown thread T1 dropped"
        ),
        1
    );
    let landed = result(
        START,
        WorkOutcome::Pushed {
            item: item_id("acme-demo-15"),
            outcome: crate::domain::publish::PushOutcome::Pushed {
                branch: "gh-15".to_owned(),
                head: "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567".to_owned(),
                committed_on: None,
                template: None,
            },
        },
    );
    let patch = apply_at(&pushing, &inbox, &landed).unwrap();

    assert!(
        matches!(patch.work.as_slice(), [Work::ReadPr { key, .. }] if key.number == 151),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, "acme-demo-15", crate::domain::checks::NO_CHECKS_SET),
        1
    );
    assert_eq!(
        lines_of(&next, "acme-demo-15", "fix round ended: PR #151"),
        1
    );
    assert_eq!(worker_of(&next, "acme-demo-15").state, WorkerState::Done);
    assert_eq!(next.items[&item_id("acme-demo-15")].class, Class::InReview);
}

#[test]
fn an_escalation_counts_a_start_and_a_resume_does_not() {
    let (state, inbox) = running();
    let (blocked, inbox) = through_the_no(
        &state,
        &inbox,
        &polled(ended_row(), "BLOCKED: no way", None),
    );
    let blocked = blocked.state.unwrap();
    let escalated = apply_at(&blocked, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();

    let resumed = worker_result(
        "acme-demo-15",
        WorkerEvent::Resumed {
            id: "fake-copy".to_owned(),
            session_id: "session-copy".to_owned(),
        },
    );
    let _after = apply_at(&escalated, &inbox, &resumed)
        .unwrap()
        .state
        .unwrap();
}

/// A start that lands on a slot the user released (a skip during the start): its row is
/// written as `failed`, the session it made is stopped, and its paid start counts.
#[test]
fn a_start_that_lands_after_a_skip_is_stopped() {
    let (state, inbox) = dispatched_state();
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    let skipped = taken_patch(&state, &inbox, &doc_id, &skip).state.unwrap();
    assert_eq!(
        worker_of(&skipped, "acme-demo-15").state,
        WorkerState::Failed
    );

    let patch = apply_at(&skipped, &inbox, &started("acme-demo-15", false)).unwrap();

    assert_eq!(stop_of(&patch), ("fake-acme-demo-15", None));
    let next = patch.state.unwrap();
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(
        (worker.state, worker.id.as_deref()),
        (WorkerState::Failed, Some("fake-acme-demo-15"))
    );
    assert_eq!(next.items[&item_id("acme-demo-15")].class, Class::Skipped);
}

/// A resume that lands on a Worker the user released meanwhile: the session it woke is
/// stopped, the Worker stays `failed` under the new id.
#[test]
fn a_resume_that_lands_after_a_skip_is_stopped() {
    let (state, inbox) = running();
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    let skipped = taken_patch(&state, &inbox, &doc_id, &skip).state.unwrap();
    let resumed = worker_result(
        "acme-demo-15",
        WorkerEvent::Resumed {
            id: "fake-copy".to_owned(),
            session_id: "session-copy".to_owned(),
        },
    );

    let patch = apply_at(&skipped, &inbox, &resumed).unwrap();

    assert_eq!(stop_of(&patch), ("fake-copy", None));
    let next = patch.state.unwrap();
    let worker = worker_of(&next, "acme-demo-15");
    assert_eq!(
        (worker.state, worker.id.as_deref()),
        (WorkerState::Failed, Some("fake-copy"))
    );
}

/// A `retry` with every agent slot taken stops the Worker and starts nothing: the Item is
/// blocked, waiting for a free slot, and no escalation was made.
#[test]
fn a_retry_with_every_slot_taken_blocks_the_item() {
    let (state, inbox) = running();
    // acme-demo-15 waits on the user (its slot freed); acme-demo-16 works; one slot.
    let asked = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap()
    .state
    .unwrap();
    super::support::one_place(&asked, 1);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&asked, &inbox, &doc_id, &retry);

    assert_eq!(stop_of(&patch), ("fake-acme-demo-15", None));
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(slot_line().as_str()));
    // No escalation was made: its Tier and history say none.
    assert_ne!(item.tier, Some(cell("c3/medium")));
    assert!(
        !item
            .history
            .values()
            .any(|line| line.starts_with("retried on")),
        "{:?}",
        item.history
    );
}

/// A `retry` of a PR Item before the first Yes starts nothing, guarded or not, whether its PR
/// closed or it waits for a free slot; nor a cherry-pick's. (Its Max starts line is the slot's
/// since user-flow P3, R3.)
#[test]
fn no_retry_of_a_pr_item_starts_before_the_first_yes() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    *it = rated(it.clone(), "sonnet/high", "standard", Some("h1"));
    it.class = Class::Blocked;
    let mut pr = crate::domain::item::Pr::opened(31);
    pr.head_ref = Some("fix/15".to_owned());
    it.pr = Some(pr);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let lines = [crate::domain::follow::PR_CLOSED.to_owned(), slot_line()];
    for line in lines {
        state.items.get_mut(&item_id("acme-demo-15")).unwrap().next = Some(line.clone());
        for patch in [
            taken_patch(&state, &inbox, &doc_id, &retry),
            taken_guarded(&state, &inbox, &doc_id, &retry),
        ] {
            assert_eq!(
                note_of_any(&patch.inbox[&doc_id]),
                Some(crate::domain::start_card::WAITS_FOR_A_GATE),
                "{line}"
            );
            assert_eq!(patch.work, Vec::<Work>::new(), "{line}");
            only_the_retry_line(&state, &patch, "acme-demo-15");
        }
    }

    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.pr = None;
    it.next = Some(crate::domain::follow::PR_CLOSED.to_owned());
    it.cherry_pick_of = Some(31);
    it.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
    let patch = taken_patch(&state, &inbox, &doc_id, &retry);
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE),
        "a cherry-pick"
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

/// Issue #132: a RETRY that starts nothing says why in the Item's history, not only in the
/// command's note (the HUD hides that note once the Item moves on, and the user saw "nothing
/// happened").
#[test]
fn a_retry_that_starts_nothing_writes_its_reason_in_the_history() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    let next = patch.state.expect("the history line is a state change");
    assert_eq!(
        lines_of(&next, "acme-demo-15", "retry: nothing to retry"),
        1
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

/// Issue #132: a RETRY that starts an agent writes "retry: starting <item>".
#[test]
fn a_retry_that_starts_an_agent_writes_a_starting_line() {
    let (state, inbox) = dispatched_state();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "the session's row did not show within 10 s".to_owned(),
        },
    );
    let blocked = apply_at(&state, &inbox, &failed).unwrap().state.unwrap();

    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    assert!(!patch.work.is_empty(), "the start goes out");
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, "acme-demo-15", "retry: starting acme-demo-15"),
        1,
        "{:?}",
        next.items[&item_id("acme-demo-15")].history
    );
}
