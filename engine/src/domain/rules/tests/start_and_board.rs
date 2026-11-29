use super::*;

#[test]
fn a_bad_scope_is_taken_with_its_note_and_begins_no_run() {
    let bad = start_doc(&json!({"type": "label", "repo": "acme"}));
    let taking = take_at(&HudState::default(), &id(START), &bad);
    let Some(Taking::Taken(Patch {
        state: None, inbox, ..
    })) = taking
    else {
        panic!("{taking:?}");
    };
    let doc = &inbox[&id(START)];
    assert_eq!(doc.done_at(), Some(&now()));
    assert_eq!(
        note_of(doc),
        Some("bad scope: repo: owner/repo; a label, a milestone or a search")
    );
}

/// User-flow P3 Task 1 (port of the `start` doc's tests): a `newBatch` doc begins batch
/// `b1`, booting, with its source, its name (the source's label when it names none), its
/// agents at once and rule for new Items; the doc names the batch it made.
#[test]
fn a_new_batch_doc_starts_one_batch() {
    let (state, inbox) = begin(&HudState::default(), START);
    let batch = state.workspace.last().cloned().unwrap();
    assert_eq!(batch.id, first_batch());
    assert_eq!(batch.state, BatchState::Booting);
    assert_eq!(batch.name, "Epic acme/demo#100");
    assert_eq!(batch.mark, "E100");
    assert_eq!(batch.agents_at_once, 2);
    assert_eq!(batch.began_at, u64::try_from(now().epoch_millis()).unwrap());
    assert!(batch.repos.is_empty());
    assert_eq!(state.workspace.batch_ids, 1);
    assert!(state.workspace.usage.is_none());
    assert_eq!(inbox[&id(START)].done_at(), Some(&now()));
    assert_eq!(note_of(&inbox[&id(START)]), None);
    assert!(
        matches!(&inbox[&id(START)], InboxDoc::NewBatch { batch: Some(made), .. } if *made == first_batch())
    );
}

/// Any number of batches (Task 3): a `newBatch` doc while another batch is booting or open
/// begins the next batch beside it, which stays live; a closed one does too.
#[test]
fn a_new_batch_doc_while_a_batch_is_live_begins_the_next_beside_it() {
    let (booting, _) = begin(&HudState::default(), START);
    let (open, _) = on_board(vec![row("acme/demo", 7)]);
    for state in [booting, open] {
        let Some(Taking::Begins { patch, begin }) = take_at(&state, &id("2-start-b"), &epic())
        else {
            panic!("a second batch begins");
        };
        assert_eq!(begin.batch.as_str(), "b2");
        let next = patch.state.unwrap();
        let live: Vec<&str> = next
            .workspace
            .batches
            .values()
            .filter(|batch| batch.is_live())
            .map(|batch| batch.id.as_str())
            .collect();
        assert_eq!(live, ["b1", "b2"]);
        assert_eq!(note_of(&patch.inbox[&id("2-start-b")]), None);
    }
    let (state, _) = begin(&HudState::default(), START);
    let (next, _) = begin(&close_batch(&state), "2-start-b");
    let ids: Vec<&str> = next.workspace.batches.keys().map(BatchId::as_str).collect();
    assert_eq!(ids, ["b1", "b2"]);
    assert_eq!(next.workspace.live().unwrap().id.as_str(), "b2");
}

#[test]
fn a_start_hands_its_task_the_live_items_rated_hashes() {
    let (mut state, _) = begin(&HudState::default(), START);
    let item = crate::domain::carry::examples::item("acme/demo", 7, "todo");
    state.items.insert(
        item_id("acme-demo-7"),
        rated(item.clone(), "sonnet/high", "standard", Some("h1")),
    );
    state.items.insert(item_id("acme-demo-8"), item);
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    let Some(Taking::Begins { begin, .. }) = take_at(&state, &id("2-start-b"), &epic()) else {
        panic!("a start after a stopped Run begins one");
    };
    assert_eq!(
        begin.rated,
        BTreeMap::from([(item_id("acme-demo-7"), hash("h1"))])
    );
    assert_eq!(begin.batch.as_str(), "b2");
}

#[test]
fn a_taken_doc_is_not_taken_again() {
    let mut doc = epic();
    doc.take(&now(), None);
    assert!(take_at(&HudState::default(), &id(START), &doc).is_none());
}

#[test]
fn the_board_commit_keeps_booting_and_asks_to_rate_each_unrated_item_in_order() {
    let (mut state, inbox) = begin(&HudState::default(), START);
    // A rating of the Run before, whose text is unchanged, is carried and not asked for.
    state.items.insert(
        item_id("acme-demo-5"),
        rated(
            crate::domain::carry::examples::item("acme/demo", 5, "todo"),
            "sonnet/high",
            "standard",
            Some("h5"),
        ),
    );
    let mut blocked = row("acme/demo", 6);
    blocked.class = Class::Blocked;
    let rows = vec![
        row("acme/demo", 9),
        row("acme/demo", 5),
        blocked,
        row("acme/demo", 7),
    ];
    let read = WorkOutcome::Board(BoardRead {
        hashes: BTreeMap::from([(item_id("acme-demo-5"), hash("h5"))]),
        ..match board(rows) {
            WorkOutcome::Board(read) => read,
            _ => unreachable!(),
        }
    });
    let patch = apply_at(&state, &inbox, &result(START, read)).unwrap();
    let first = patch.state.unwrap();
    let ids: Vec<&str> = first.items.keys().map(ItemId::as_str).collect();
    assert_eq!(
        ids,
        ["acme-demo-9", "acme-demo-5", "acme-demo-6", "acme-demo-7"]
    );
    assert_eq!(
        first.items[&item_id("acme-demo-5")].tier,
        Some(cell("c2/high"))
    );
    let run = first.workspace.last().cloned().unwrap();
    assert_eq!(run.id, first_batch());
    assert_eq!(run.state, BatchState::Booting);
    assert_eq!(run.source, state.workspace.last().cloned().unwrap().source);
    assert_eq!(
        patch.inbox,
        BTreeMap::new(),
        "the start doc was taken when the batch began"
    );
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(patch.work, [rate("acme-demo-9", 9), rate("acme-demo-7", 7)]);
}

/// Spec §8.10 (Task 5): the patch that lands a rating carries its routing line, at the
/// rule's instant: the signals, `bigRepo`, the table's cell and that cell clamped by the
/// repository's floor and ceiling.
#[test]
fn a_landed_rating_writes_its_rated_routing_line() {
    use crate::domain::Rating;
    use crate::domain::routing::{Clamped, RoutingEvent, Signals};

    let (state, mut inbox) = on_board(vec![row("acme/demo", 7)]);
    // The repository's ceiling is c2/high: a guarded change rates c3/high and is clamped.
    let settings: InboxDoc = serde_json::from_value(json!({"kind": "repoSettings",
        "repo": "acme/demo", "workerCeiling": "c2/high", "at": NOW, "doneAt": NOW,
        "note": null}))
    .unwrap();
    inbox.insert(id("1793534400300-repo-settings-r"), settings);
    let signals: Signals = serde_json::from_value(json!({"size": "one", "clarity": "named",
        "novelty": "edit", "risk": "guard", "tests": "present"}))
    .unwrap();
    let done = RatingOutcome::Done {
        rating: Rating {
            signals: Some(signals.clone()),
            ..rating(7, "c2/medium", "standard", "none")
        },
        hash: hash("h7"),
        decided: Decided {
            big_repo: true,
            ..decided()
        },
    };

    let patch = apply_at(&state, &inbox, &rated_result("acme-demo-7", done)).unwrap();

    assert_eq!(
        patch.events,
        [RoutingEvent::Rated {
            repo: RepoName::new("acme/demo").unwrap(),
            item: item_id("acme-demo-7"),
            signals,
            big_repo: true,
            rated: cell("c3/high"),
            clamped: cell("c2/high"),
            clamped_by: Some(Clamped::Ceiling),
        }
        .at(&now())]
    );
    let next = patch.state.unwrap();
    let kept = next.items[&item_id("acme-demo-7")].rating.as_ref().unwrap();
    assert!(kept.big_repo);
}

/// A rating stored before the rater returned signals has nothing to log: a rating with no
/// signals, or one that lands on an Item gone since, writes no routing line.
#[test]
fn a_rating_with_no_signals_or_no_item_writes_no_routing_line() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let done = || RatingOutcome::Done {
        rating: rating(7, "c2/medium", "standard", "none"),
        hash: hash("h7"),
        decided: decided(),
    };
    let patch = apply_at(&state, &inbox, &rated_result("acme-demo-7", done())).unwrap();
    assert_eq!(patch.events, []);
    let patch = apply_at(&state, &inbox, &rated_result("acme-demo-8", done())).unwrap();
    assert_eq!(patch.events, []);
}

/// Ruling B-F1: an Item rated again with no board read between (its text changed while
/// its first rating ran) asks its own Questions: the first rating's unanswered ones go
/// (D7), its answered ones stay.
#[test]
fn a_second_rating_drops_the_first_ratings_unanswered_questions() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 7), row("acme/demo", 8)]);
    let done = |n: u32, h: &str| RatingOutcome::Done {
        rating: rating(n, "opus/medium", "standard", "none"),
        hash: hash(h),
        decided: decided(),
    };
    let first = apply_at(&state, &inbox, &rated_result("acme-demo-7", done(7, "h1")))
        .unwrap()
        .state
        .unwrap();
    let mut both = apply_at(&first, &inbox, &rated_result("acme-demo-8", done(8, "h8")))
        .unwrap()
        .state
        .unwrap();
    let asked_at = both.questions[&qid("acme-demo-8-1")].asked_at().clone();
    inbox.insert(
        id("1793534400005-answer-a"),
        serde_json::from_value(json!({
            "kind": "answer", "question": "acme-demo-8-1", "questionAskedAt": asked_at,
            "answer": "Name", "attachments": [], "at": "2026-11-01T11:58:00Z",
            "doneAt": "2026-11-01T11:58:01Z", "note": null
        }))
        .unwrap(),
    );

    both = apply_at(&both, &inbox, &rated_result("acme-demo-7", done(7, "h2")))
        .unwrap()
        .state
        .unwrap();
    let again = apply_at(&both, &inbox, &rated_result("acme-demo-8", done(8, "h9")))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        ids(&again),
        ["acme-demo-7-2", "acme-demo-8-1", "acme-demo-8-2"]
    );
    assert_eq!(
        again.items[&item_id("acme-demo-7")].rated_hash,
        Some(hash("h2"))
    );
}

#[test]
fn a_carried_open_continue_is_not_asked_again_by_a_new_start() {
    let (before, held) = held_before();
    let (state, inbox) = begin(&before, "2-start-b");
    let read = read_of(vec![held], &[("acme-demo-13", "h13")]);
    let patch = apply_at(&state, &inbox, &result("2-start-b", read)).unwrap();
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let first = patch.state.unwrap();
    let ids: Vec<&str> = first.questions.keys().map(QuestionId::as_str).collect();
    assert_eq!(ids, ["acme-demo-13-1"], "the carried confirm alone");
}

#[test]
fn an_answered_continue_and_closed_blockers_ask_again() {
    let (before, held) = held_before();
    let (state, mut inbox) = begin(&before, "2-start-b");
    let answer: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": "acme-demo-13-1",
        "questionAskedAt": "2026-11-01T11:00:00.000Z", "answer": "No", "attachments": [],
        "at": "2026-11-01T11:30:00.000Z", "doneAt": "2026-11-01T11:30:00.000Z", "note": null
    }))
    .unwrap();
    inbox.insert(id("1-answer-a"), answer);
    let read = read_of(vec![held], &[("acme-demo-13", "h13")]);
    let patch = apply_at(&state, &inbox, &result("2-start-b", read)).unwrap();
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["acme-demo-13-2"]
    );
}

/// Ruling B-T7c: an answer that waits for the Board commit is not taken yet, so the
/// carried confirm it answers stays open, is not asked again, and takes it after.
#[test]
fn a_carried_continue_with_an_untaken_answer_is_not_asked_again() {
    let (before, held) = held_before();
    let (state, mut inbox) = begin(&before, "2-start-b");
    let answer: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": "acme-demo-13-1",
        "questionAskedAt": "2026-11-01T11:00:00.000Z", "answer": "Yes", "attachments": [],
        "at": "2026-11-01T11:30:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id("1-answer-a"), answer);
    let read = read_of(vec![held], &[("acme-demo-13", "h13")]);
    let patch = apply_at(&state, &inbox, &result("2-start-b", read)).unwrap();
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
}

#[test]
fn settled_asks_the_gate_and_the_run_waits() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let waiting = patch.state.unwrap();
    assert_eq!(waiting.workspace.last().unwrap().state, BatchState::Open);
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["b1-1"],
        "the batch's first gate rings"
    );
    assert!(is_gate(
        &patch.asked[0],
        &waiting.questions[&patch.asked[0]]
    ));
    assert!(
        apply_at(&waiting, &inbox, &result(START, WorkOutcome::Settled)).is_none(),
        "the same plan keeps the gate: nothing to commit"
    );
}

#[test]
fn each_hold_move_writes_its_line_in_the_items_history() {
    let (state, inbox) = begin(&HudState::default(), START);
    let mut chained = row("acme/demo", 16);
    chained.class = Class::Chained;
    let read = BoardRead {
        rows: vec![chained, row("acme/demo", 17)],
        iteration: None,
        repos: BTreeSet::new(),
        board: None,
        hashes: BTreeMap::new(),
        resumed: false,
        gone: BTreeMap::new(),
        adopted: BTreeMap::new(),
        holds: vec![HoldMove {
            item: ItemId::new("acme-demo-16").unwrap(),
            hold: "On Hold".to_owned(),
            why: "after acme/demo#17".to_owned(),
            outcome: HoldOutcome::Guarded,
        }],
    };
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Board(read))).unwrap();
    let first = patch.state.unwrap();
    let held = &first.items[&ItemId::new("acme-demo-16").unwrap()];
    let at = u64::try_from(now().epoch_millis()).unwrap();
    assert_eq!(
        held.history.get(&at).map(String::as_str),
        Some("would move to On Hold: after acme/demo#17")
    );
    assert!(
        first.items[&ItemId::new("acme-demo-17").unwrap()]
            .history
            .is_empty()
    );
}

#[test]
fn a_held_item_whose_blockers_closed_is_asked_to_continue_and_waits() {
    let (state, inbox) = begin(&HudState::default(), START);
    let mut held = row("acme/demo", 13);
    held.class = Class::Blocked;
    held.why = Some(crate::domain::board::HELD_BLOCKERS_CLOSED.to_owned());
    let patch = apply_at(&state, &inbox, &result(START, board(vec![held]))).unwrap();
    let first = patch.state.unwrap();
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["acme-demo-13-1"]
    );
    let question = &first.questions[&patch.asked[0]];
    assert!(matches!(question, Question::Confirm { .. }), "{question:?}");
    assert_eq!(
        question.text(),
        "The blockers of #13 are closed. Continue #13?"
    );
    let item = &first.items[&ItemId::new("acme-demo-13").unwrap()];
    assert_eq!(item.next.as_deref(), Some("waits for your answer"));
    let lines: Vec<&str> = item.history.values().map(String::as_str).collect();
    assert_eq!(
        lines,
        ["asked: The blockers of #13 are closed. Continue #13?"]
    );
}

/// 3B-U4, Ruling 3B-P13: a board that fails for good does not stop the Run.
#[test]
fn a_board_unread_keeps_the_run_and_writes_the_error() {
    let (state, inbox) = begin(&HudState::default(), START);
    let patch = apply_at(&state, &inbox, &result(START, board_unread("no such view"))).unwrap();
    assert_eq!(patch.inbox, BTreeMap::new(), "no note on the start doc");
    assert_eq!(patch.work, Vec::new());
    let mut expected = state.clone();
    expected.workspace.last_mut().unwrap().board_error = Some("no such view".to_owned());
    assert_eq!(patch.state, Some(expected), "the error and nothing else");
}

#[test]
fn a_board_unread_of_the_reason_it_shows_commits_nothing() {
    let (state, inbox) = begin(&HudState::default(), START);
    let shown = apply_at(&state, &inbox, &result(START, board_unread("no such view")))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        apply_at(&shown, &inbox, &result(START, board_unread("no such view"))),
        None
    );
    let other = apply_at(&shown, &inbox, &result(START, board_unread("not found")))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        other
            .workspace
            .last()
            .cloned()
            .unwrap()
            .board_error
            .as_deref(),
        Some("not found"),
        "another reason shows"
    );
}

#[test]
fn the_board_commit_clears_the_error() {
    let (mut state, inbox) = begin(&HudState::default(), START);
    state.workspace.last_mut().unwrap().board_error = Some("no such view".to_owned());
    let read = board(vec![row("acme/demo", 7)]);
    let run = apply_at(&state, &inbox, &result(START, read))
        .unwrap()
        .state
        .unwrap()
        .workspace
        .last()
        .cloned()
        .unwrap();
    assert_eq!(run.board_error, None);
}

/// A resumed Run's Board commit clears it too: its carry-over keeps what the Run wrote.
#[test]
fn a_resumed_board_commit_clears_the_error() {
    let (mut state, inbox) = past_gate();
    state.workspace.last_mut().unwrap().board_error = Some("no such view".to_owned());
    let WorkOutcome::Board(mut read) = board(vec![row("acme/demo", 15), row("acme/demo", 16)])
    else {
        panic!("a board");
    };
    read.resumed = true;
    let run = apply_at(&state, &inbox, &result(START, WorkOutcome::Board(read)))
        .unwrap()
        .state
        .unwrap()
        .workspace
        .last()
        .cloned()
        .unwrap();
    assert_eq!(run.board_error, None);
}

/// Ruling 3B-P13: a resumed Run keeps `working` or `waiting`, and nothing starts: its
/// Workers wait for the Board commit, which is still to land.
#[test]
fn a_resumed_run_keeps_working_on_a_board_unread() {
    let (mut state, inbox) = past_gate();
    for run_state in [BatchState::Open, BatchState::Open] {
        state.workspace.last_mut().unwrap().state = run_state;
        let patch = apply_at(&state, &inbox, &result(START, board_unread("no such view"))).unwrap();
        assert_eq!(dispatches(&patch), Vec::<&str>::new(), "no start");
        assert_eq!(patch.work, Vec::new());
        let next = patch.state.unwrap();
        assert_eq!(next.items, state.items, "no Item changed");
        let run = next.workspace.last().cloned().unwrap();
        assert_eq!(run.state, run_state);
        assert_eq!(run.board_error.as_deref(), Some("no such view"));
    }
}

#[test]
fn a_probe_that_reads_clears_the_error() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 7)]);
    state.workspace.last_mut().unwrap().board_error = Some("not found".to_owned());
    let patch = apply_at(
        &state,
        &inbox,
        &result(START, WorkOutcome::Probed { at: probed() }),
    )
    .unwrap();
    assert_eq!(
        patch
            .state
            .unwrap()
            .workspace
            .last()
            .cloned()
            .unwrap()
            .board_error,
        None
    );
}

#[test]
fn a_change_a_probe_read_clears_the_error() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 7)]);
    state.workspace.last_mut().unwrap().board_error = Some("not found".to_owned());
    let patch = changed(&state, &inbox, change(vec![row("acme/demo", 7)]));
    assert_eq!(
        patch
            .state
            .unwrap()
            .workspace
            .last()
            .cloned()
            .unwrap()
            .board_error,
        None
    );
}

/// Task 6 fix round 1: a board change adds its rows' repositories to the Run's, and keeps the
/// ones the Run had (a request's repository among them).
#[test]
fn a_board_change_adds_its_rows_repositories_to_the_runs() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 7)]);
    state.workspace.last_mut().unwrap().repos =
        ["acme/demo".to_owned(), "acme/web".to_owned()].into();
    let patch = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 7), row("acme/api", 8)]),
    );
    let repos: Vec<String> = patch
        .state
        .unwrap()
        .workspace
        .last()
        .cloned()
        .unwrap()
        .repos
        .into_iter()
        .collect();
    assert_eq!(repos, ["acme/api", "acme/demo", "acme/web"]);
}

/// 3B-U6: a resume of a Run that was boarded commits the wait and hands out each pending
/// resume, once: the landing does not hand it again, while a pending restart and an id-less
/// start wait for the landing, and go out there once. A Run not yet boarded has no such
/// resume, and under the guard nothing is handed.
#[test]
fn a_pending_resume_goes_at_the_resume_and_a_start_at_the_landing() {
    let (mut state, inbox) = past_gate();
    state.workspace.last_mut().unwrap().boarded = false;
    assert_eq!(resuming(&state, false), None, "not boarded yet");
    state.workspace.last_mut().unwrap().boarded = true;
    let resume = PendingWork::Resume {
        stop: Some("old-15".to_owned()),
        session_id: "session-15".to_owned(),
        text: "go on".to_owned(),
        since: None,
        rule: None,
        docs: Vec::new(),
    };
    let restart = PendingWork::Restart {
        stop: Some("old-16".to_owned()),
        start: StartKind::First,
    };
    for (item, pending) in [("acme-demo-15", resume), ("acme-demo-16", restart)] {
        let mut worker = Worker::new(WorkerState::Working, None);
        worker.pending = Some(pending);
        state.items.get_mut(&item_id(item)).unwrap().worker = Some(worker);
    }

    let patch = resuming(&state, false).unwrap();
    assert!(
        matches!(patch.work.as_slice(), [Work::Stop { item, then: Some(then), .. }]
            if item == &item_id("acme-demo-15") && matches!(**then, Work::Resume { .. })),
        "{:?}",
        patch.work
    );
    assert_eq!(resuming(&state, true).unwrap().work, Vec::<Work>::new());

    let awaited = patch.state.unwrap();
    assert!(awaited.workspace.last().unwrap().board_awaited);
    let board = apply_at(
        &awaited,
        &inbox,
        &result(
            START,
            resumed_board(vec![row("acme/demo", 15), row("acme/demo", 16)]),
        ),
    )
    .unwrap();
    assert!(
        matches!(board.work.iter().filter(|work| matches!(work, Work::Stop { .. } | Work::Resume { .. } | Work::Dispatch { .. })).collect::<Vec<_>>().as_slice(),
            [Work::Stop { item, then: Some(then), .. }]
            if item == &item_id("acme-demo-16") && matches!(**then, Work::Dispatch { .. })),
        "{:?}",
        board.work
    );
    let landed = board.state.unwrap();
    assert!(!landed.workspace.last().unwrap().board_awaited, "cleared");
}

/// 3B-U6: during the wait a result commits and dispatches nothing, and a restart has no
/// room; the landing dispatches on the state it lands on.
#[test]
fn nothing_starts_until_the_board_commit_lands() {
    let (state, inbox) = resumed_past_gate();
    assert_eq!(
        restart_room(
            &state,
            &inbox,
            &item_id("acme-demo-15"),
            false,
            &crate::domain::dispatch::Places::NONE
        ),
        Some(Held::Board)
    );

    let patch = apply_at(
        &state,
        &inbox,
        &result(
            START,
            WorkOutcome::DevServer {
                repo: RepoName::new("acme/demo").unwrap(),
                outcome: Ok(4100),
            },
        ),
    );
    assert!(
        patch.is_none_or(|patch| dispatches(&patch).is_empty()),
        "no start"
    );

    let board = apply_at(
        &state,
        &inbox,
        &result(
            START,
            resumed_board(vec![row("acme/demo", 15), row("acme/demo", 16)]),
        ),
    )
    .unwrap();
    assert!(!dispatches(&board).is_empty(), "{:?}", board.work);
}

/// 3B-U6: the go-ons and the holds, while a boarded Run's Board commit is awaited. A skip
/// goes on; a `retry` waits, its arms start or send what the commit checks.
#[test]
fn a_skip_goes_on_and_a_retry_waits_for_the_board_commit() {
    let (state, inbox) = resumed_past_gate();
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    assert!(matches!(
        take_awaited(&state, &inbox, &doc_id, &skip),
        Some(Taking::Taken(patch)) if patch.state.is_some()
    ));
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    assert_eq!(take_awaited(&state, &inbox, &doc_id, &retry), None);
}

/// 3B-U6: a `BLOCKED:` during the wait escalates nothing: the Worker stops, the Item is
/// `blocked` with the held line, and a `retry` after the landing starts it.
#[test]
fn an_escalation_during_the_wait_blocks_with_the_held_line() {
    let (mut state, inbox) = resumed_past_gate();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let mut worker = Worker::new(WorkerState::Working, None);
    worker.id = Some("w-15".to_owned());
    it.worker = Some(worker);
    let mut next = state.clone();

    let work = blocked_end(
        &state,
        &inbox,
        &item_id("acme-demo-15"),
        &mut next,
        (crate::domain::routing::Trigger::Blocked, "tests are red"),
        &now(),
        false,
    );

    assert!(
        matches!(work.work.as_slice(), [Work::Stop { then: None, .. }]),
        "{work:?}"
    );
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::dispatch::WAITS_FOR_THE_BOARD)
    );

    // At the landing no line waits for the board any more: it says what `retry` does.
    let landed = apply_at(
        &next,
        &inbox,
        &result(
            START,
            resumed_board(vec![row("acme/demo", 15), row("acme/demo", 16)]),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let item = &landed.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::dispatch::BOARD_READ_RETRY)
    );
    assert!(Held::for_room(crate::domain::dispatch::BOARD_READ_RETRY));

    // A `retry` sends the escalation that waited, and takes no held line as its reason.
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&landed, &inbox, &doc_id, &retry);
    assert!(
        retried.work.iter().any(|work| matches!(work,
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
        retried.work
    );
    assert!(
        !retried.state.unwrap().items[&item_id("acme-demo-15")]
            .history
            .values()
            .any(|line| line.contains(crate::domain::dispatch::BOARD_READ_RETRY)),
        "not its reason"
    );
}

/// 3B-U6: a merged read during the wait: its card's move waits for the board's cards, its
/// Board commit sends it (`follow_ups`), and a cherry-pick stays one that waits.
#[test]
fn a_merge_during_the_wait_moves_its_card_at_the_landing() {
    let (mut state, inbox) = running();
    state.workspace.last_mut().unwrap().boarded = true;
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    it.pr = Some(crate::domain::item::Pr::opened(31));
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    it.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
    let state = resuming(&state, false).unwrap().state.unwrap();
    let moves = |patch: &Patch| {
        patch
            .work
            .iter()
            .filter(|work| matches!(work, Work::MoveDone { .. }))
            .count()
    };
    let merged = result(
        START,
        WorkOutcome::PrRead {
            item: item_id("acme-demo-15"),
            number: 31,
            read: Ok(crate::domain::pr_facts::PrRead::Merged {
                merged_at: None,
                closes: vec![IssueKey {
                    repo: RepoName::new("acme/demo").unwrap(),
                    number: 15,
                }],
            }),
        },
    );

    // Under the guard too: the guard's `Held::Guarded` comes first in `restart_room`, and a
    // false "no such Status" would stop `follow_ups` for good.
    let guarded = in_agents_context_guarded(true, |ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &merged,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(moves(&guarded), 0, "{:?}", guarded.work);

    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &merged,
            ctx,
        )
    })
    .unwrap();

    assert_eq!(moves(&patch), 0, "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::CherryPick);
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::dispatch::WAITS_FOR_THE_BOARD)
    );

    let mut done = row("acme/demo", 15);
    done.class = Class::Done;
    let board = result(START, resumed_board(vec![done]));
    let landed = in_agents_context(|ctx| {
        apply(
            &with_rows(&next, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &board,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(moves(&landed), 1, "{:?}", landed.work);
    assert!(
        landed.work.iter().any(|work| matches!(work,
            Work::Stop { then: Some(then), .. } if matches!(**then, Work::Dispatch { kind: StartKind::CherryPick { .. }, .. }))
            || matches!(work, Work::Dispatch { kind: StartKind::CherryPick { .. }, .. })),
        "{:?}",
        landed.work
    );
}

/// Final review M4: a Run resumed without the guard forgets the trust the guard held, so
/// no `--bg` races the entry; under the guard again it stands.
#[test]
fn a_resumed_board_without_the_guard_forgets_a_held_trust() {
    let (mut state, inbox) = resumed_past_gate();
    state.workspace.trusted.insert("acme/demo".to_owned());
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &now(),
            crate::domain::guard::would_trust("/home/reviewer-a/src/demo"),
        );
    let board = result(
        START,
        resumed_board(vec![row("acme/demo", 15), row("acme/demo", 16)]),
    );

    let lifted = apply_at(&state, &inbox, &board).unwrap().state.unwrap();
    assert!(!lifted.workspace.trusted.contains("acme/demo"));

    let held = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &board, ctx)
    })
    .unwrap()
    .state
    .unwrap();
    assert!(held.workspace.trusted.contains("acme/demo"));
}

/// Review of 3B Task 8: nothing reads the Run's commands until its board landed, where
/// `orphans` starts each live Worker with no id: a start before it would run twice.
#[test]
fn a_doc_taken_while_the_board_is_awaited_starts_nothing_until_it_lands() {
    let (state, mut inbox) = resumed_past_gate();
    let settings: InboxDoc = serde_json::from_value(json!({
        "kind": "settings", "maxWorkers": 3, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let settings_id = id("1793534400400-settings-a");

    let Some(Taking::Taken(patch)) = take_awaited(&state, &inbox, &settings_id, &settings) else {
        panic!("a settings doc is taken at once");
    };
    assert_eq!(dispatches(&patch), Vec::<&str>::new(), "no start yet");
    inbox.extend(patch.inbox.clone());
    let taken = patch.state.unwrap_or_else(|| state.clone());
    assert!(
        taken.items.values().all(|item| item.worker.is_none()),
        "no Worker written"
    );

    let rows = vec![row("acme/demo", 15), row("acme/demo", 16)];
    let landed = apply_at(&taken, &inbox, &result(START, resumed_board(rows))).unwrap();
    assert_eq!(
        dispatches(&landed),
        ["acme-demo-15", "acme-demo-16"],
        "one start per Item, at the Board commit"
    );
}

/// Review of 3B Task 8: a `skip` on a resumed Run waits for the Board commit, as on a
/// booting one: its stop would sit unread, and the board's carry would not see the skip.
#[test]
fn an_item_command_waits_for_a_resumed_runs_board_commit() {
    let (mut state, inbox) = dispatched_state();
    state.workspace.last_mut().unwrap().boarded = true;
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    assert_eq!(state.workspace.last().unwrap().state, BatchState::Open);

    assert_eq!(take_awaited(&state, &inbox, &doc_id, &skip), None);
}

/// Only a batch a task serves waits for a Board commit: a closed one never gets it (its Item
/// that was not started stays in it, in no task; a running one is the loose group's, Task 3),
/// nor one the engine cannot resume (a seeded store's, open with no Board commit).
#[test]
fn an_item_command_of_a_run_with_no_task_does_not_wait() {
    let (doc_id, skip) = command("skip", Some("acme-demo-15"));
    let (mut seeded, inbox) = dispatched_state();
    seeded.workspace.last_mut().unwrap().boarded = false;
    let (mut ended, _) = dispatched_state();
    ended.workspace.last_mut().unwrap().state = BatchState::Closed;
    ended.items[&item_id("acme-demo-15")].worker = None;

    for state in [seeded, ended] {
        assert!(take_awaited(&state, &inbox, &doc_id, &skip).is_some());
    }
}

#[test]
fn a_result_of_another_run_is_stale() {
    let (first, _) = begin(&HudState::default(), START);
    let (second, inbox) = begin(&close_batch(&first), "2-start-b");
    assert!(
        apply_at(
            &second,
            &inbox,
            &result(START, board_unread("no such view"))
        )
        .is_none()
    );
}

/// A store of schema 7's open gate (a `confirm` with `items`) still answers: its No closes the
/// batch, and its Items leave it as a close's do (Ruling R16, m4): loose, waiting for the Yes.
#[test]
fn the_old_gates_no_closes_the_batch_and_frees_its_items() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let mut waiting = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    waiting
        .questions
        .insert(qid("b1-1"), old_gate(&["acme-demo-7"]));
    let asked_at = waiting.questions[&QuestionId::new("b1-1").unwrap()].asked_at();
    let answer: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": "b1-1", "questionAskedAt": asked_at,
        "answer": "No", "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let taking = take_at(&waiting, &id("4-answer-g"), &answer);
    let Some(Taking::Stops(patch)) = taking else {
        panic!("{taking:?}");
    };
    let stopped = patch.state.unwrap();
    assert_eq!(stopped.workspace.last().unwrap().state, BatchState::Closed);
    let item = &stopped.items[&item_id("acme-demo-7")];
    assert_eq!(item.batch, None, "it leaves the closed batch");
    assert!(item.held_for_yes, "it waits for the Yes");
}

#[test]
fn a_result_before_any_run_is_stale() {
    let read = board(Vec::new());
    assert!(apply_at(&HudState::default(), &BTreeMap::new(), &result(START, read)).is_none());
}

#[test]
fn a_new_run_inherits_the_question_ids() {
    let (mut state, _) = begin(&HudState::default(), START);
    let ids = BTreeMap::from([("run".to_owned(), 2), ("acme-demo-7".to_owned(), 4)]);
    state.workspace.question_ids.clone_from(&ids);
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    let Some(Taking::Begins { patch, begin }) = take_at(&state, &id("2-start-b"), &epic()) else {
        panic!("a start after a stopped Run begins one");
    };
    let next = patch.state.unwrap().workspace;
    assert_eq!(next.question_ids, ids);
    assert!(!begin.resumed);
}

#[test]
fn a_done_rating_writes_the_entry_and_counts() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let done = RatingOutcome::Done {
        rating: rating(7, "opus/medium", "standard", "none"),
        hash: hash("h7"),
        decided: Decided {
            cherry_pick_not_checked: Some("cherry-pick branch not checked: no route".to_owned()),
            resume_branch_not_checked: Some("resume branch not checked: no route".to_owned()),
            ..decided()
        },
    };
    let patch = apply_at(&state, &inbox, &rated_result("acme-demo-7", done)).unwrap();
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-7")];
    assert_eq!(
        (item.tier, item.class),
        (Some(cell("c3/medium")), Class::Todo)
    );
    assert_eq!(item.rated_hash, Some(hash("h7")));
    assert_eq!(item.rated_at, Some(now()));
    let at = millis();
    assert_eq!(
        item.history
            .iter()
            .map(|(k, v)| (*k, v.as_str()))
            .collect::<Vec<_>>(),
        [
            (at, "rated opus/medium"),
            (at + 1, "cherry-pick branch not checked: no route"),
            (at + 2, "resume branch not checked: no route"),
        ]
    );
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["acme-demo-7-1"]
    );
    assert!(matches!(
        next.questions[&patch.asked[0]],
        Question::Choice { .. }
    ));
    assert_eq!(next.workspace.question_ids["acme-demo-7"], 1);
    assert_eq!(next.workspace.last().unwrap().state, BatchState::Booting);
}

/// Ruling B-F1b: a second rating that lands on an Item parked while it ran (the user's
/// clarify answer to a first-rating Question) is paid for but commits nothing: the clarify
/// stays, so the Item stays parked and keeps its first rating (issue #14).
#[test]
fn a_second_rating_of_an_item_parked_while_it_ran_keeps_the_clarify() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 8)]);
    let done = |h: &str| RatingOutcome::Done {
        rating: rating(8, "opus/medium", "standard", "none"),
        hash: hash(h),
        decided: decided(),
    };
    let first = apply_at(&state, &inbox, &rated_result("acme-demo-8", done("h8")))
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
    assert!(parked(&first, &inbox).contains(&item_id("acme-demo-8")));

    let again = apply_at(&first, &inbox, &rated_result("acme-demo-8", done("h9")))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(ids(&again), ids(&first), "no Question goes or comes");
    assert!(parked(&again, &inbox).contains(&item_id("acme-demo-8")));
    assert_eq!(
        again.items[&item_id("acme-demo-8")],
        first.items[&item_id("acme-demo-8")],
        "the parked Item keeps its first rating"
    );
}

#[test]
fn the_board_commit_keeps_the_runs_question_ids_and_ratings_used() {
    let (mut state, inbox) = begin(&HudState::default(), START);
    state.workspace.question_ids = BTreeMap::from([("run".to_owned(), 3)]);
    let patch = apply_at(
        &state,
        &inbox,
        &result(START, board(vec![row("acme/demo", 7)])),
    )
    .unwrap();
    let first = patch.state.unwrap().workspace;
    assert_eq!(first.question_ids, BTreeMap::from([("run".to_owned(), 3)]));
}

#[test]
fn a_rating_of_an_item_gone_since_still_counts() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let done = RatingOutcome::Done {
        rating: rating(9, "sonnet/high", "standard", "none"),
        hash: hash("h9"),
        decided: decided(),
    };
    let failed = RatingOutcome::Failed {
        reason: "no local clone".to_owned(),
    };
    let after_done = apply_at(&state, &inbox, &rated_result("acme-demo-9", done))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(after_done.items, state.items, "no Item is added");
    assert!(
        after_done.questions.is_empty(),
        "no Question for a gone Item"
    );
    let _after_failed = apply_at(&after_done, &inbox, &rated_result("acme-demo-9", failed))
        .unwrap()
        .state
        .unwrap();
}

#[test]
fn a_failed_rating_blocks_the_item_with_its_reason_and_counts() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let failed = RatingOutcome::Failed {
        reason: "no local clone".to_owned(),
    };
    let patch = apply_at(&state, &inbox, &rated_result("acme-demo-7", failed)).unwrap();
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-7")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some("rating failed: no local clone"));
    assert_eq!(item.tier, None);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
}
