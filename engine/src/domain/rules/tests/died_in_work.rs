use super::*;

// Task 14 (Task 13 review, I4): the Worker's work an engine died in.

#[test]
fn an_escalation_the_engine_died_in_stops_the_old_worker_again_and_starts_its_kind() {
    let (state, inbox) = running();
    let text = "BLOCKED: the migration conflicts with #4";
    let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let escalated = escalated.state.unwrap();

    // The engine died before the stop ran: its resumed Board commit hands it out again.
    let patch = apply_at(&reloaded(&escalated), &inbox, &board_again()).unwrap();

    let (id, then) = stop_of(&patch);
    assert_eq!(
        id, "fake-acme-demo-15",
        "the old Sonnet Worker, never adopted"
    );
    assert_eq!(
        then,
        Some(&Work::Dispatch {
            item: item_id("acme-demo-15"),
            port: None,
            stored: Some("fake-acme-demo-15".to_owned()),
            orphan: true,
            kind: StartKind::Escalation {
                reason: "the migration conflicts with #4".to_owned()
            },
        })
    );
}

#[test]
fn a_resume_the_engine_died_in_is_handed_out_again() {
    let (state, inbox) = running();
    let chatty = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "Starting on the change now.", None),
    )
    .unwrap()
    .state
    .unwrap();

    // 3B-U6: at the resume itself; the landing hands nothing again.
    let patch = resuming(&reloaded(&chatty), false).unwrap();
    let landing = apply_at(&patch.clone().state.unwrap(), &inbox, &board_again()).unwrap();
    assert!(
        !landing
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. } | Work::Resume { .. })),
        "{:?}",
        landing.work
    );

    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert_eq!(
        then,
        Some(&Work::Resume {
            item: item_id("acme-demo-15"),
            session_id: "session-acme-demo-15".to_owned(),
            text: crate::domain::worker::CONTINUE.to_owned(),
            // The `since` the engine that died stamped, kept in `worker.pending`.
            since: u64::try_from(now().epoch_millis()).ok(),
            rule: None,
            docs: Vec::new(),
            // A relaunch hands it out again (Ruling P5-R53).
            orphan: true,
        })
    );

    // The resume's row lands: nothing is pending, and a later restart hands out nothing.
    let landed = apply_at(
        &chatty,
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
    assert_eq!(worker_of(&landed, "acme-demo-15").pending, None);
    let again = apply_at(&reloaded(&landed), &inbox, &board_again()).unwrap();
    assert!(
        !again.work.iter().any(|work| matches!(
            work,
            Work::Stop { item, .. } | Work::Resume { item, .. } if item.as_str() == "acme-demo-15"
        )),
        "{:?}",
        again.work
    );
}

/// An adopted row keeps the dev-server port its Item's Worker held, so `free_port` does
/// not hand that port to another start.
#[test]
fn an_adopted_row_keeps_the_port_its_items_worker_held() {
    let (mut state, _) = running();
    let worker = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .and_then(|item| item.worker.as_mut())
        .unwrap();
    worker.state = WorkerState::Done;
    worker.port = Some(5174);
    let mut first = state.clone();
    let adopted = BTreeMap::from([(
        item_id("acme-demo-15"),
        super::AdoptedRow {
            id: "fake-live".to_owned(),
            session_id: "fake-live-session".to_owned(),
            host: local(),
            state: WorkerState::Working,
        },
    )]);

    super::adopt_rows(&state, &mut first, &adopted, &now());

    let worker = worker_of(&first, "acme-demo-15");
    assert_eq!(worker.id.as_deref(), Some("fake-live"));
    assert_eq!(worker.port, Some(5174));
}
