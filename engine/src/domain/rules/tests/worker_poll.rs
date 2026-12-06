use super::*;

// Task 12: what a poll's read of a Worker commits.

/// P1 Task 10: a `READY:` tail stores its hash and goes to the publish (no Check set); the
/// push and the PR's open make the Item in review, its Worker `done`.
#[test]
fn a_ready_tail_publishes_and_stores_its_hash() {
    let (state, inbox) = running();

    let patch = apply_at(
        &state,
        &inbox,
        &polled(row_of("done", Some("idle"), None), READY_TAIL, None),
    )
    .unwrap();

    assert!(
        matches!(
            patch.work.as_slice(),
            [Work::Push { .. }, Work::Stop { then: None, .. }]
        ),
        "{:?}",
        patch.work
    );
    let pushing = patch.state.unwrap();
    let worker = worker_of(&pushing, "acme-demo-15");
    assert_eq!(worker.last_result, Some(TextHash::of_text(READY_TAIL)));
    assert_eq!(worker.state, WorkerState::Blocked);
    let next = published(&pushing, &inbox, 151);
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.pr.as_ref().unwrap().number, 151);
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Done);
    assert_eq!(item.next.as_deref(), Some(""));
}

#[test]
fn the_same_tail_twice_commits_nothing() {
    let (state, inbox) = running();
    let poll = polled(
        row_of("done", Some("idle"), None),
        "QUESTION: Which schema?",
        None,
    );
    let asked = apply_at(&state, &inbox, &poll).unwrap();
    let state = asked.state.unwrap();
    assert_eq!(asked.asked.len(), 1);

    assert_eq!(apply_at(&state, &inbox, &poll), None);
}

#[test]
fn a_row_of_another_session_commits_nothing() {
    let (state, inbox) = running();
    let mut row = row_of("done", Some("idle"), None);
    row.id = "fake-other".to_owned();
    row.session_id = Some("session-other".to_owned());

    let poll = polled(row, READY_TAIL, None);
    assert_eq!(apply_at(&state, &inbox, &poll), None);
}

#[test]
fn a_held_call_asks_one_wait_question_per_wait() {
    let (state, inbox) = running();
    let call =
        serde_json::json!({"tool": "Write", "input": {"file_path": "/etc/hosts"}, "cwd": null});
    let row = row_of("blocked", Some("waiting"), Some("input needed"));
    let poll = polled(row.clone(), "Needs a package.", Some(call.clone()));

    let patch = apply_at(&state, &inbox, &poll).unwrap();

    let next = patch.state.unwrap();
    let (_, question) = next
        .questions
        .iter()
        .find(|(_, q)| matches!(q, Question::Permission { .. }))
        .unwrap();
    assert_eq!(question.text(), "Write: /etc/hosts");
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Blocked);
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_PERMISSION));
    // The same wait again, its Question dismissed or not: asked no more.
    assert_eq!(apply_at(&next, &inbox, &poll), None);
    // A wait with no pending call is an input wait, asked anew.
    let input = polled(row, "Which one?", None);
    let again = apply_at(&next, &inbox, &input).unwrap().state.unwrap();
    let waits: Vec<_> = again
        .questions
        .values()
        .filter(|q| {
            matches!(q, Question::Permission { .. }) || crate::domain::worker::is_input_wait(q)
        })
        .collect();
    assert_eq!(waits.len(), 1, "one wait Question per Worker");
    assert!(crate::domain::worker::is_input_wait(waits[0]));
    assert_eq!(waits[0].text(), "gh-15 asks: Which one?");
}

/// The 2A real try (claude 2.1.318): a Worker whose turn ended with its result line shows
/// `state: blocked`, `status: idle`, no `waitingFor`, and its transcript has no pending
/// call. That is an ended turn, read for its result line, never a wait Question.
#[test]
fn a_blocked_idle_row_with_no_pending_call_is_an_ended_turn() {
    let (state, inbox) = serving_qa();
    let row = row_of("blocked", Some("idle"), None);
    let poll = polled(
        row.clone(),
        "Done.\n\nQA: http://127.0.0.1:4301/health @ 9d444fa",
        None,
    );

    let next = apply_at(&state, &inbox, &poll).unwrap().state.unwrap();

    assert!(
        !next
            .questions
            .values()
            .any(|q| matches!(q, Question::Permission { .. })),
        "no permission Question"
    );
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::relay::WAITS_FOR_QA_PLAN)
    );
    // The same row with a held call (the Mac's blocked/idle, no word) still waits.
    let call =
        serde_json::json!({"tool": "Write", "input": {"file_path": "/etc/hosts"}, "cwd": null});
    let held = polled(row, "Needs a package.", Some(call));
    let waits = apply_at(&state, &inbox, &held).unwrap().state.unwrap();
    assert!(
        waits
            .questions
            .values()
            .any(|q| matches!(q, Question::Permission { .. }))
    );
}

/// The 2B real try (claude 2.1.318): a Worker whose turn ended on its `QA:` line can
/// show `state: working`, `status: idle`, as a booting one does. Its tail ended on
/// `end_turn`: the same ended turn as a `done`/`idle` row's.
#[test]
fn a_working_idle_row_whose_tail_ended_is_an_ended_turn() {
    let (state, inbox) = serving_qa();
    let text = "Ready for QA.\nQA: http://127.0.0.1:4302/?name=Ada @ 5d45b10";

    let settled = apply_at(
        &state,
        &inbox,
        &polled(row_of("working", Some("idle"), None), text, None),
    )
    .unwrap();
    let done = apply_at(
        &state,
        &inbox,
        &polled(row_of("done", Some("idle"), None), text, None),
    )
    .unwrap();

    assert_eq!(settled, done);
    let item = &settled.state.unwrap().items[&item_id("acme-demo-15")];
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::relay::WAITS_FOR_QA_PLAN)
    );
}

/// Final review I3: the poll sends a `working`/`idle` row's transcript not found only
/// once the start timeout passed (`work::workers`): a session that never wrote one takes
/// the no-result path (the resume once), never followed as working for ever.
#[test]
fn a_working_idle_row_whose_transcript_never_came_takes_the_no_result_path() {
    let (state, inbox) = running();
    let unfound = worker_result(
        "acme-demo-15",
        WorkerEvent::Row {
            row: Some(row_of("working", Some("idle"), None)),
            tail: Some(TranscriptTail {
                found: false,
                last_text: None,
                pending: None,
                ended: false,
                ..TranscriptTail::default()
            }),
            needs: None,
        },
    );

    let patch = apply_at(&state, &inbox, &unfound).unwrap();

    let next = patch.state.clone().unwrap();
    assert!(worker_of(&next, "acme-demo-15").resumed);
    assert!(
        next.items[&item_id("acme-demo-15")]
            .history
            .values()
            .any(|line| line == "resumed gh-15")
    );
    let (stopped, then) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15");
    assert!(
        matches!(then, Some(Work::Resume { .. })),
        "{:?}",
        patch.work
    );
}

/// A `working`/`idle` row whose tail did not end is a booting session (none, or only the
/// prompt), or a resume's: as a working row, nothing changes; a `blocked` Worker is not
/// freed by it either (only a busy row frees one).
#[test]
fn a_working_idle_row_whose_tail_did_not_end_changes_nothing() {
    let (state, inbox) = serving_qa();
    let booting = |last_text: Option<&str>| {
        worker_result(
            "acme-demo-15",
            WorkerEvent::Row {
                row: Some(row_of("working", Some("idle"), None)),
                tail: Some(TranscriptTail {
                    found: true,
                    last_text: last_text.map(str::to_owned),
                    pending: None,
                    ended: false,
                    ..TranscriptTail::default()
                }),
                needs: None,
            },
        )
    };
    assert_eq!(apply_at(&state, &inbox, &booting(None)), None);
    assert_eq!(
        apply_at(&state, &inbox, &booting(Some("QA: http://x/ @ 5d45b10"))),
        None,
        "a text not ended on end_turn is no result yet"
    );

    let call =
        serde_json::json!({"tool": "Write", "input": {"file_path": "/etc/hosts"}, "cwd": null});
    let wait = polled(
        row_of("blocked", Some("waiting"), Some("input needed")),
        "Needs a package.",
        Some(call),
    );
    let waiting = apply_at(&state, &inbox, &wait).unwrap().state.unwrap();
    assert_eq!(apply_at(&waiting, &inbox, &booting(None)), None);
}

/// A resumed Worker (`delivered`, its resume landed) whose row boots `working`/`idle`
/// while its transcript still ends on the turn already acted on (the resume's prompt not
/// written yet): no new end, so nothing, and a doc queued meanwhile waits for the real
/// end rather than stop the booting session.
#[test]
fn a_working_idle_row_whose_ended_tail_was_acted_on_changes_nothing() {
    for resumed_once in [false, true] {
        ended_tail_acted_on_changes_nothing(resumed_once);
    }
}

/// Task 12 review: a dismissed `attach` card is gone, and the Worker moving on still
/// frees it, so it counts under `maxWorkers` again; the same wait after that blocks it
/// again with no new Question.
#[test]
fn a_working_row_frees_a_worker_whose_attach_question_was_dismissed() {
    let (state, inbox) = running();
    let call =
        serde_json::json!({"tool": "Write", "input": {"file_path": "/etc/hosts"}, "cwd": null});
    let wait = polled(
        row_of("blocked", Some("waiting"), Some("input needed")),
        "Needs a package.",
        Some(call.clone()),
    );
    let mut waiting = apply_at(&state, &inbox, &wait).unwrap().state.unwrap();
    waiting
        .questions
        .retain(|_, q| !matches!(q, Question::Permission { rule: None, .. }));

    let working = worker_result(
        "acme-demo-15",
        WorkerEvent::Row {
            row: Some(row_of("working", Some("busy"), None)),
            tail: None,
            needs: None,
        },
    );
    let freed = apply_at(&waiting, &inbox, &working).unwrap().state.unwrap();

    let item = &freed.items[&item_id("acme-demo-15")];
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Working);
    assert_eq!(item.next, None);
    // The same held call once more: blocked again, no Question asked.
    let again = apply_at(&freed, &inbox, &wait).unwrap();
    assert_eq!(again.asked, Vec::<QuestionId>::new());
    let again = again.state.unwrap();
    let item = &again.items[&item_id("acme-demo-15")];
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Blocked);
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_PERMISSION));
    assert!(
        !again
            .questions
            .values()
            .any(|q| matches!(q, Question::Permission { rule: None, .. }))
    );
}

#[test]
fn a_working_row_frees_a_worker_blocked_on_its_attach_question() {
    let (state, inbox) = running();
    let call =
        serde_json::json!({"tool": "Write", "input": {"file_path": "/etc/hosts"}, "cwd": null});
    let wait = polled(
        row_of("blocked", Some("waiting"), Some("input needed")),
        "Needs a package.",
        Some(call),
    );
    let waiting = apply_at(&state, &inbox, &wait).unwrap().state.unwrap();

    let working = worker_result(
        "acme-demo-15",
        WorkerEvent::Row {
            row: Some(row_of("working", Some("busy"), None)),
            tail: None,
            needs: None,
        },
    );
    let next = apply_at(&waiting, &inbox, &working).unwrap().state.unwrap();

    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Working);
    assert_eq!(item.next, None);
    assert!(
        !next
            .questions
            .values()
            .any(|q| matches!(q, Question::Permission { rule: None, .. }))
    );
}

/// Issue #96: a poll's read counts its tokens on the step the Item is on, a read counted from
/// another time than the Item's counts nothing, and the next read counts from the newest time.
#[test]
fn a_reads_tokens_count_once_on_the_items_step() {
    let (state, inbox) = running();
    let booting = |tokens: u64, since: Option<&str>, to: &str| {
        worker_result(
            "acme-demo-15",
            WorkerEvent::Row {
                row: Some(row_of("working", Some("idle"), None)),
                tail: Some(TranscriptTail {
                    found: true,
                    tokens,
                    since: since.map(str::to_owned),
                    counted_to: Some(to.to_owned()),
                    ..TranscriptTail::default()
                }),
                needs: None,
            },
        )
    };
    let (t1, t2) = ("2026-12-03T10:00:00.000Z", "2026-12-03T10:05:00.000Z");

    let first = apply_at(&state, &inbox, &booting(500, None, t1))
        .unwrap()
        .state
        .unwrap();
    let item = &first.items[&item_id("acme-demo-15")];
    let step = crate::domain::token_use::step_of(&first, &inbox, item);
    assert_eq!(item.tokens.steps.get(&step), Some(&500));
    assert_eq!(item.tokens.counted_to.as_deref(), Some(t1));

    assert_eq!(
        apply_at(&first, &inbox, &booting(500, None, t1)),
        None,
        "the same read again counts nothing"
    );
    let second = apply_at(&first, &inbox, &booting(300, Some(t1), t2))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(second.items[&item_id("acme-demo-15")].tokens.total(), 800);
}
