use super::*;

// --- a resume after an engine restart (D13) ----------------------------------------

/// Task 9 fix round 1 (M3): a seeded store (`--seed`, `fixtures/*.json`) is a picture, so no
/// seeded batch resumes: none is `booting` (which always resumes), and each open one has no
/// Board commit (`NotResumed::NotBoarded`). Only the loose group's task may begin.
#[test]
fn no_seeded_batch_resumes_only_the_loose_group() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
    let mut seeded = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let read: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // A fixture state has its `now`; the shared cases and tables have none.
        if read.get("now").is_none() {
            continue;
        }
        seeded += 1;
        let state: HudState = serde_json::from_value(read["hud"].clone()).unwrap();
        for batch in state.workspace.batches.values() {
            assert_ne!(batch.state, BatchState::Booting, "{path:?} {}", batch.id);
        }
        for begin in crate::domain::rules::views::resume_all(&state)
            .into_iter()
            .flatten()
        {
            assert_eq!(begin.batch, BatchId::loose(), "{path:?}");
        }
    }
    assert!(seeded >= 10, "fixture states read: {seeded}");
}

/// A seeded store's open batch has no Board commit (R20: once its mark was no `toggles`).
#[test]
fn a_closed_batch_an_open_batch_never_boarded_and_no_batch_are_not_resumed() {
    let (mut stopped, _) = waiting();
    stopped.workspace.last_mut().unwrap().state = BatchState::Closed;
    let (mut seeded, _) = waiting();
    seeded.workspace.last_mut().unwrap().boarded = false;
    let (mut booting, _) = waiting();
    let batch = booting.workspace.last_mut().unwrap();
    batch.state = BatchState::Booting;
    batch.boarded = false;

    assert_eq!(resume(&stopped), Err(NotResumed::NotLive));
    assert_eq!(resume(&HudState::default()), Err(NotResumed::NotLive));
    assert_eq!(resume(&seeded), Err(NotResumed::NotBoarded));
    assert!(resume(&booting).is_ok(), "a booting batch resumes");
}

/// Ruling B-T11c: the Board commit marks the Run `boarded`; a start leaves it unset.
#[test]
fn the_board_commit_marks_the_run_boarded() {
    let (booting, _) = begin(&HudState::default(), START);
    let (boarded, _) = on_board(vec![row("acme/demo", 7)]);

    assert!(!booting.workspace.last().cloned().unwrap().boarded);
    assert!(boarded.workspace.last().cloned().unwrap().boarded);
}

/// Fix round 2: a start notes when the Run began (`beganAt`, the start's now), and its
/// Board commit keeps it, so a start adopts no earlier Run's row.
#[test]
fn a_start_notes_when_the_run_began_and_the_board_commit_keeps_it() {
    let began = u64::try_from(Timestamp::new(NOW).unwrap().epoch_millis()).unwrap();
    let (booting, _) = begin(&HudState::default(), START);
    let (boarded, _) = on_board(vec![row("acme/demo", 7)]);

    assert_eq!(booting.workspace.last().cloned().unwrap().began_at, began);
    assert_eq!(boarded.workspace.last().cloned().unwrap().began_at, began);
}

/// A resumed Run reads no issue of an Item that ended already: `done`, or skipped as one
/// that left the scope (closed, or out of it).
#[test]
fn a_resumed_run_watches_no_item_that_ended_already() {
    let (mut state, _) = waiting();
    for (n, class, next) in [
        (17, Class::Done, None),
        (18, Class::Skipped, Some(GONE_CLOSED)),
        (19, Class::Skipped, Some(GONE_LEFT_THE_SCOPE)),
        (20, Class::Skipped, Some("stays On Hold")),
    ] {
        let mut item = crate::domain::carry::examples::item("acme/demo", n, "todo");
        item.class = class;
        item.next = next.map(str::to_owned);
        state.items.insert(item_id(&format!("acme-demo-{n}")), item);
    }
    state.items.insert(
        item_id("acme-demo-req-1"),
        crate::domain::carry::examples::request("acme/demo", 1, "Add a dark mode"),
    );

    let begin = resume(&state).unwrap();

    assert_eq!(
        begin.watched,
        [
            issue_key("acme/demo", 15),
            issue_key("acme/demo", 16),
            issue_key("acme/demo", 20)
        ]
    );
}

/// Ruling B-T11e: an Item that left the scope while the engine was down ends as the poll
/// ends one (`done`, or skipped "closed" or "left the scope"), and its Questions go.
#[test]
fn a_resumed_board_ends_the_items_that_left_the_scope() {
    let (mut state, inbox) = waiting();
    for n in [17, 18] {
        put(
            &mut state,
            item_id(&format!("acme-demo-{n}")),
            crate::domain::carry::examples::item("acme/demo", n, "todo"),
        );
    }
    state.questions.insert(
        qid("acme-demo-16-1"),
        crate::domain::carry::examples::question(Some("acme-demo-16")),
    );
    let WorkResult {
        outcome: WorkOutcome::Board(mut read),
        ..
    } = resumed(vec![row("acme/demo", 15)], &[("acme-demo-15", "h1")])
    else {
        unreachable!("resumed() is a Board");
    };
    read.gone = BTreeMap::from([
        (item_id("acme-demo-16"), GoneAs::Done),
        (item_id("acme-demo-17"), GoneAs::Closed),
        (item_id("acme-demo-18"), GoneAs::LeftScope),
    ]);

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Board(read))).unwrap();

    let next = patch.state.unwrap();
    let ended = |n: &str| {
        let item = &next.items[&item_id(n)];
        (item.class, item.next.clone())
    };
    assert_eq!(ended("acme-demo-16"), (Class::Done, None));
    assert_eq!(
        ended("acme-demo-17"),
        (Class::Skipped, Some("closed".to_owned()))
    );
    assert_eq!(
        ended("acme-demo-18"),
        (Class::Skipped, Some("left the scope".to_owned()))
    );
    assert_eq!(ids(&next), ["acme-demo-15-1", "acme-demo-15-2", "b1-1"]);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
}

/// D13: an answer to the Run's own continue confirm stays answered across a resume: the
/// Item keeps what the answer made of it while the board still holds it On Hold.
#[test]
fn a_resumed_board_keeps_what_an_answered_continue_made_of_its_item() {
    for (reply, class, next_line) in [
        ("Yes", Class::Todo, None),
        ("No", Class::Skipped, Some("stays On Hold")),
    ] {
        let (mut state, mut inbox) = waiting();
        let (before, held) = held_before();
        let asked = before.questions[&qid("acme-demo-13-1")].clone();
        state.questions.insert(qid("acme-demo-13-1"), asked.clone());
        let mut item = before.items[&item_id("acme-demo-13")].clone();
        item.class = class;
        item.next = next_line.map(str::to_owned);
        put(&mut state, item_id("acme-demo-13"), item.clone());
        inbox.insert(
            id("1793534400005-answer-c"),
            serde_json::from_value(json!({
                "kind": "answer", "question": "acme-demo-13-1",
                "questionAskedAt": asked.asked_at(), "answer": reply, "attachments": [],
                "at": "2026-11-01T11:58:00Z", "doneAt": "2026-11-01T11:58:01Z",
                "note": null
            }))
            .unwrap(),
        );

        let patch = apply_at(
            &state,
            &inbox,
            &resumed(
                vec![row("acme/demo", 15), held],
                &[("acme-demo-15", "h1"), ("acme-demo-13", "h13")],
            ),
        )
        .unwrap();

        let next = patch.state.unwrap();
        assert_eq!(patch.asked, Vec::<QuestionId>::new(), "{reply}");
        let mut item = item.clone();
        item.batch = Some(first_batch());
        assert_eq!(next.items[&item_id("acme-demo-13")], item, "{reply}");
    }
}

/// Plan 2B real try (Bug A): a poll that reads the issue of an Item whose Worker opened
/// its PR as `todo` (GitHub links a PR's `Closes #n` a moment after it opens, and an
/// unchanged issue's row is the last read's, from before the PR) keeps the Item in review
/// with its ended Worker and PR: the Run is not handed it to start again.
#[test]
fn a_change_that_reads_todo_keeps_the_run_s_in_review_item_and_its_pr() {
    let (mut state, inbox) = waiting();
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let reviewed = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    reviewed.class = Class::InReview;
    reviewed.worker = Some(
        serde_json::from_value(json!({"state": "done", "port": 4301, "id": "fa531606"})).unwrap(),
    );
    reviewed.pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );
    reviewed.next = Some(String::new());
    let mut read = change(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    read.hashes.insert(item_id("acme-demo-15"), hash("h1"));
    read.changed.insert(item_id("acme-demo-15"));

    let patch = changed(&state, &inbox, read);

    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")],
        state.items[&item_id("acme-demo-15")]
    );
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })),
        "{:?}",
        patch.work
    );
}

/// A resume pays for no rating that failed in the Run before the restart: the board's
/// read changes nothing the Run knows of.
#[test]
fn a_resumed_board_does_not_pay_again_for_a_failed_rating() {
    let (state, inbox) = with_a_failed_rating();

    let patch = apply_at(
        &state,
        &inbox,
        &resumed(
            vec![row("acme/demo", 15), row("acme/demo", 16)],
            &[("acme-demo-15", "h1")],
        ),
    )
    .unwrap();

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-16")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("rating failed: the rater timed out")
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
}

/// D13 with Task 4's Live mode: the resumed Board commit keeps every Question (the gate,
/// the rating Questions, an open continue confirm), asks none again, keeps what the Run
/// wrote on its Items, and keeps the Run's counts.
#[test]
fn a_resumed_board_keeps_every_question_and_asks_none_again() {
    let (mut state, inbox) = waiting();
    let mut held = row("acme/demo", 16);
    held.class = Class::Blocked;
    held.why = Some(crate::domain::board::HELD_BLOCKERS_CLOSED.to_owned());
    let with_confirm = apply_at(
        &state,
        &inbox,
        &result(
            START,
            WorkOutcome::Changed(change(vec![row("acme/demo", 15), held.clone()])),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    state = with_confirm;
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &Timestamp::new("2026-11-01T11:30:00.000Z").unwrap(),
            "a line the batch wrote".to_owned(),
        );
    state.workspace.question_ids.insert("b1".to_owned(), 1);
    let before_ids: Vec<String> = ids(&state).into_iter().map(str::to_owned).collect();

    let patch = apply_at(
        &state,
        &inbox,
        &resumed(vec![row("acme/demo", 15), held], &[("acme-demo-15", "h1")]),
    )
    .unwrap();

    let next = patch.state.unwrap();
    assert_eq!(ids(&next), before_ids, "every Question stays");
    assert_eq!(next.questions, state.questions, "as it was asked");
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(
            next.items[&item_id(item)],
            state.items[&item_id(item)],
            "{item}"
        );
    }
    assert_eq!(next.workspace.question_ids, state.workspace.question_ids);
    let run = next.workspace.last().cloned().unwrap();
    assert_eq!(
        run.state,
        BatchState::Booting,
        "the gate follows at Settled"
    );
}

/// A working batch resumes as it was: its id, its state, and no gate asked again at its Settled.
/// (Before user-flow P3 its Max starts and starts used were kept too: the caps are gone, R3.)
#[test]
fn a_working_run_resumes() {
    let (mut state, mut inbox) = waiting();
    gate_passed(&mut state, &mut inbox);
    let worker: Worker =
        serde_json::from_value(json!({"state": "working", "port": null, "id": "w15"})).unwrap();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = Some(worker);
    let batch = state.workspace.last().unwrap().id.clone();

    let begin = resume(&state).unwrap();
    assert_eq!(begin.batch, batch);
    assert!(begin.resumed);

    let boarded = apply_at(
        &state,
        &inbox,
        &resumed(
            vec![row("acme/demo", 15), row("acme/demo", 16)],
            &[("acme-demo-15", "h1")],
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(boarded.workspace.last().unwrap().state, BatchState::Open);
    assert_eq!(
        apply_at(&boarded, &inbox, &result(START, WorkOutcome::Settled)),
        None,
        "a working batch settles without a gate"
    );
}

/// D13: a booting or open batch resumes where it stood: its id, source and the hash of each
/// rated Item. (Its rating cap and ratings used went with the caps, user-flow P3, R3.)
#[test]
fn a_live_batch_resumes_with_its_source_and_its_rated_hashes() {
    for state_of_batch in [BatchState::Booting, BatchState::Open] {
        let (mut state, _) = waiting();
        let batch = state.workspace.last_mut().unwrap();
        batch.state = state_of_batch;
        batch.boarded = true;
        let batch = state.workspace.last().unwrap().clone();

        let begin = resume(&state).unwrap();

        assert_eq!(begin.batch, batch.id, "{state_of_batch:?}");
        assert_eq!(begin.scope, batch.source);
        assert_eq!(
            begin.rated,
            BTreeMap::from([(item_id("acme-demo-15"), hash("h1"))])
        );
        assert!(begin.resumed);
        assert_eq!(
            begin.watched,
            [issue_key("acme/demo", 15), issue_key("acme/demo", 16)],
            "the Items in play, whose issues a resume reads if the board lost them"
        );
    }
}

/// Ruling B-T11c: a batch killed before its first Board commit still holds the state before
/// its board, so it resumes as a new batch's board does (`resumed: false`, nothing watched),
/// keeping the rated hashes. (Its own counts went with the caps, user-flow P3, R3.)
#[test]
fn a_run_not_boarded_yet_resumes_as_a_new_run_with_its_counts() {
    let (mut booting, _) = waiting();
    let batch = booting.workspace.last_mut().unwrap();
    batch.state = BatchState::Booting;
    batch.boarded = false;

    let begin = resume(&booting).unwrap();

    assert!(!begin.resumed);
    assert_eq!(begin.batch, booting.workspace.last().unwrap().id);
    assert_eq!(
        begin.rated,
        BTreeMap::from([(item_id("acme-demo-15"), hash("h1"))])
    );
    assert!(
        begin.watched.is_empty(),
        "a new batch's board drops what it does not name"
    );
}
