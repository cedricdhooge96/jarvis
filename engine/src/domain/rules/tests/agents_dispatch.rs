use super::*;

// Plan 2C Task 6 (D23, 2C-U8): the Agents' dispatch and the `next` before Yes.

/// D23: before the start card's Start a `hand-off` Item waits for it; Start starts the cause
/// Agent.
#[test]
fn before_yes_a_hand_off_item_waits_for_the_start_card() {
    let (state, mut inbox) = agents_rated();
    let settled = result(START, WorkOutcome::Settled);
    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &settled,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let mut next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")].next.as_deref(),
        Some(crate::domain::research::RESEARCH_WAITS_FOR_GATE)
    );

    gate_passed(&mut next, &mut inbox);
    let patch = in_agents_context(|ctx| {
        apply(
            &with_rows(&next, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &settled,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(
        patch.work[0],
        Work::Dispatch {
            item: item_id("acme-demo-15"),
            port: None,
            stored: None,
            orphan: false,
            kind: StartKind::Agent {
                role: crate::domain::worker::Role::Cause
            },
        }
    );
    let started = patch.state.unwrap();
    let item = &started.items[&item_id("acme-demo-15")];
    assert_eq!(item.next, None, "the gate's wait is over");
    assert_eq!(
        item.worker.as_ref().and_then(|worker| worker.role),
        Some(crate::domain::worker::Role::Cause)
    );
}

/// D23, 2C-U1: the route's Generate answer before the Start makes the Item wait for the start
/// card ("design: waits for the gate").
#[test]
fn before_yes_a_generate_item_waits_for_the_start_card() {
    let (mut state, inbox) = agents_rated();
    let route = crate::domain::design::route_choice(
        &state.items[&item_id("acme-demo-16")],
        &item_id("acme-demo-16"),
        &now(),
    );
    state.questions.insert(qid("acme-demo-16-1"), route.clone());
    let settled = result(START, WorkOutcome::Settled);
    let waiting = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &settled,
            ctx,
        )
    })
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        waiting.items[&item_id("acme-demo-16")].next.as_deref(),
        None,
        "an open route is no Generate yet"
    );

    let doc_id = id("1793534400300-answer-r");
    let generate: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": "acme-demo-16-1", "questionAskedAt": route.asked_at(),
        "answer": crate::domain::design::GENERATE, "attachments": [], "at": NOW,
        "doneAt": null, "note": null
    }))
    .unwrap();
    let mut answered = inbox.clone();
    answered.insert(doc_id.clone(), generate.clone());
    let taking = in_agents_context(|ctx| {
        take(
            &with_rows(&waiting, agents_rows()),
            &crate::domain::examples::agents_inbox(&answered),
            &doc_id,
            &generate,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    let next = patch.state.expect("the answer's commit sets the wait");
    assert_eq!(
        next.items[&item_id("acme-demo-16")].next.as_deref(),
        Some(crate::domain::design::DESIGN_WAITS_FOR_GATE)
    );
    // The plan said "design: pending" with the design Agent's line while the route was
    // open, and still does: the next Settled keeps the gate and commits nothing.
    answered.extend(patch.inbox);
    assert_eq!(
        in_agents_context(|ctx| apply(
            &with_rows(&next, agents_rows()),
            &crate::domain::examples::agents_inbox(&answered),
            &settled,
            ctx
        )),
        None
    );
}

/// 2C-U8: the reconcile asks no dev server's check for an Agent's repository (an Agent
/// runs none); its tail is read as a Worker's.
#[test]
fn the_reconcile_serves_no_dev_server_for_an_agent() {
    let (mut state, inbox) = running();
    if let Some(worker) = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .and_then(|item| item.worker.as_mut())
    {
        worker.role = Some(crate::domain::worker::Role::Cause);
    }
    let reconcile = result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows: Vec::new(),
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                PathBuf::from("/code/demo"),
            )]),
            again: false,
        },
    );
    let patch = apply_at(&state, &inbox, &reconcile).unwrap();
    assert_eq!(
        patch.work,
        vec![Work::Tail {
            item: item_id("acme-demo-15")
        }]
    );
}

/// 2C-U8: a dev server that did not start takes back no Agent's start: the Agent keeps
/// its role and its start, and only the Worker start in flight is taken back.
#[test]
fn a_down_dev_server_takes_back_no_agent_start() {
    let (mut state, inbox) = dispatched_state();
    let agent = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .and_then(|item| item.worker.as_mut())
        .unwrap();
    agent.role = Some(crate::domain::worker::Role::Cause);
    let before = state.items[&item_id("acme-demo-15")].clone();
    let reason = "exit 1";
    let down = crate::domain::dispatch::PortFacts {
        down: BTreeMap::from([(RepoName::new("acme/demo").unwrap(), reason.to_owned())]),
        ..crate::domain::dispatch::PortFacts::default()
    };
    let failed = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Err(reason.to_owned()),
        },
    );
    let patch = super::in_context_full(&now(), &[], false, &down, |ctx| {
        apply(&state, &inbox, &failed, ctx)
    })
    .unwrap();
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-15")], before);
    assert_eq!(next.items[&item_id("acme-demo-16")].worker, None);
}
