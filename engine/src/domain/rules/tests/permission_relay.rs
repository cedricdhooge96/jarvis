use super::*;

// Plan 2B Task 5: the permission relay.

#[test]
fn a_bash_wait_with_a_rule_asks_a_permission_question_with_the_command_and_reason() {
    let (state, inbox) = running();

    let patch = held_on(&state, &inbox, &install());

    let next = patch.state.unwrap();
    let (qid, question) = permission_of(&next);
    assert_eq!(patch.asked, vec![qid]);
    let Question::Permission {
        agent,
        agent_id,
        tool,
        command,
        reason,
        ..
    } = question
    else {
        unreachable!()
    };
    assert_eq!(
        (agent.as_str(), agent_id.as_deref(), tool.as_str()),
        ("gh-15", Some("fake-acme-demo-15"), "Bash")
    );
    assert_eq!(command, INSTALL);
    assert_eq!(
        reason.as_deref(),
        Some("Install the package the check needs")
    );
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_PERMISSION));
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Blocked);
    assert!(
        item.history
            .values()
            .any(|line| line == &format!("asked: permission Bash: {INSTALL}")),
        "{:?}",
        item.history
    );
    assert!(
        !next
            .questions
            .values()
            .any(|q| matches!(q, Question::Permission { rule: None, .. }))
    );
    // The same wait again: asked once.
    assert_eq!(
        apply_at(
            &next,
            &inbox,
            &polled(waiting_row(), "Needs a package.", Some(install()))
        ),
        None
    );
}

/// F1: a write with a glob has no rule; its card says so with `rule: null`, no Always.
#[test]
fn a_call_no_rule_clears_asks_a_card_with_no_rule_and_no_always() {
    let (state, inbox) = running();
    let glob = json!({"tool": "Bash", "input": {"command": "rm -f build/*.tmp"}, "cwd": null});

    let next = held_on(&state, &inbox, &glob).state.unwrap();

    let (_, question) = permission_of(&next);
    assert!(
        matches!(&question, Question::Permission { rule: None, always: None, command, .. }
            if command == "rm -f build/*.tmp"),
        "{question:?}"
    );
    assert_eq!(question.text(), "Bash: rm -f build/*.tmp");
}

#[test]
fn an_approval_is_taken_once_the_run_read_the_workers_row() {
    let (state, inbox, qid) = decided_on("allow");

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &inbox[&id(APPROVAL)]) else {
        panic!("taken");
    };

    assert_eq!(
        patch.work,
        vec![Work::Relay {
            item: item_id("acme-demo-15"),
            question: qid,
            inbox: id(APPROVAL),
            decision: Decision::Allow,
        }]
    );
    assert!(patch.inbox.is_empty(), "the doc waits for the read");
    assert_eq!(patch.state, None);
}

#[test]
fn an_approval_to_a_skipped_item_is_noted_item_skipped_before_superseded() {
    let (mut state, inbox, qid) = decided_on("allow");
    state.questions.remove(&qid);
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.class = Class::Skipped;
    item.next = Some(crate::domain::commands::OWNER_SKIP.to_owned());

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &inbox[&id(APPROVAL)]) else {
        panic!("taken");
    };

    assert_eq!(approval_note(&patch), Some("item skipped"));
    assert_eq!(patch.work, Vec::<Work>::new());
}

#[test]
fn a_superseded_approval_is_noted() {
    let (mut state, inbox, qid) = decided_on("allow");
    state
        .questions
        .get_mut(&qid)
        .unwrap()
        .ask_again(&Timestamp::new("2026-11-01T12:30:00.000Z").unwrap());

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &inbox[&id(APPROVAL)]) else {
        panic!("taken");
    };

    assert_eq!(approval_note(&patch), Some("superseded"));
    assert_eq!(patch.work, Vec::<Work>::new());
}

#[test]
fn an_approval_whose_worker_moved_on_is_noted_no_longer_waits() {
    let (state, inbox, qid) = decided_on("allow");

    let patch = apply_at(
        &state,
        &inbox,
        &relayed(
            &qid,
            Decision::Allow,
            row_of("working", Some("busy"), None),
            None,
        ),
    )
    .unwrap();

    assert_eq!(approval_note(&patch), Some("gh-15 no longer waits"));
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert_eq!(patch.state, None, "nothing else");

    // Final review M4: the approval relayed nothing, so its Question is an open wait
    // again, which the Worker's next Row event removes, here an ended turn (a decided
    // one would stay).
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox);
    let ended = apply_at(&state, &inbox, &polled(ended_row(), "Working on it.", None))
        .unwrap()
        .state
        .unwrap();
    assert!(!ended.questions.contains_key(&qid), "{:?}", ended.questions);
}

#[test]
fn an_approval_on_another_call_asks_a_new_question_with_its_note() {
    let (state, inbox, qid) = decided_on("allow");
    let make = json!({"tool": "Bash", "input": {"command": "make test"}, "cwd": null});

    let patch = apply_at(
        &state,
        &inbox,
        &relayed(&qid, Decision::Allow, waiting_row(), Some(make)),
    )
    .unwrap();

    assert_eq!(
        approval_note(&patch),
        Some(now_waits_on_another_call(&gh15()).as_str())
    );
    let next = patch.state.unwrap();
    assert!(
        !next.questions.contains_key(&qid),
        "the old Question is gone"
    );
    let (new, question) = permission_of(&next);
    assert_eq!(patch.asked, vec![new]);
    assert!(matches!(question, Question::Permission { command, .. } if command == "make test"));
    assert_eq!(patch.work, Vec::<Work>::new());
    // Its wait is stored: the next poll of the same wait asks nothing.
    let make = json!({"tool": "Bash", "input": {"command": "make test"}, "cwd": null});
    assert_eq!(
        apply_at(
            &next,
            &inbox,
            &polled(waiting_row(), "Needs a package.", Some(make))
        ),
        None
    );
}

#[test]
fn allow_stops_then_resumes_a_copy_with_the_rule_and_the_approved_text() {
    let (patch, next, _, qid) = relay_of("allow");

    let since = u64::try_from(now().epoch_millis()).ok();
    assert_eq!(
        patch.work,
        vec![Work::Stop {
            item: item_id("acme-demo-15"),
            id: "fake-acme-demo-15".to_owned(),
            then: Some(Box::new(Work::Resume {
                item: item_id("acme-demo-15"),
                session_id: "session-acme-demo-15".to_owned(),
                text: approved_text(INSTALL),
                since,
                rule: Some(Grant::Rules(vec![format!("Bash({INSTALL})")])),
                docs: Vec::new(),
                orphan: false,
            })),
        }]
    );
    assert_eq!(approval_note(&patch), Some(allowed_note(&gh15()).as_str()));
    assert!(
        next.questions.contains_key(&qid),
        "the answered Question stays"
    );
    let item = &next.items[&item_id("acme-demo-15")];
    let worker = item.worker.as_ref().unwrap();
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
    assert_eq!(
        worker.pending,
        Some(crate::domain::item::PendingWork::Resume {
            stop: Some("fake-acme-demo-15".to_owned()),
            session_id: "session-acme-demo-15".to_owned(),
            text: approved_text(INSTALL),
            since,
            rule: Some(Grant::Rules(vec![format!("Bash({INSTALL})")])),
            docs: Vec::new(),
        })
    );
    assert_eq!(item.next.as_deref(), Some(""));
    assert!(
        item.history
            .values()
            .any(|line| line == &format!("allowed: {INSTALL}"))
    );
}

#[test]
fn deny_resumes_without_a_rule_and_the_denied_text() {
    let (patch, next, _, _) = relay_of("deny");

    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert!(matches!(then, Some(Work::Resume { rule: None, text, .. })
        if *text == denied_text(INSTALL)));
    assert_eq!(approval_note(&patch), Some(denied_note(&gh15()).as_str()));
    let item = &next.items[&item_id("acme-demo-15")];
    assert!(item.worker.as_ref().unwrap().delivered);
    assert!(
        item.history
            .values()
            .any(|line| line == &format!("denied: {INSTALL}"))
    );
}

/// Final review I4: the approval is noted "allowed, gh-15 resumed" with the relay's
/// stop and resume; when either fails the note stands (never rewritten), so the Item's
/// `next` and history say the decision did not reach the Worker, which is kept `failed`.
#[test]
fn a_relay_whose_stop_or_resume_fails_says_the_decision_did_not_reach_the_worker() {
    for decision in ["allow", "deny"] {
        let (patch, next, inbox, _) = relay_of(decision);
        let (_, then) = stop_of(&patch);
        let then = then.unwrap().clone();
        let word = if decision == "allow" { "Allow" } else { "Deny" };
        let stop_failed = worker_result(
            "acme-demo-15",
            WorkerEvent::StopFailed {
                id: "fake-acme-demo-15".to_owned(),
                reason: "its row still shows a live process after 10 s".to_owned(),
                then: Some(Box::new(then)),
            },
        );
        let start_failed = worker_result(
            "acme-demo-15",
            WorkerEvent::StartFailed {
                reason: "the resume failed: no row".to_owned(),
            },
        );
        for (event, reason) in [
            (stop_failed, "its row still shows a live process after 10 s"),
            (start_failed, "the resume failed: no row"),
        ] {
            let after = apply_at(&next, &inbox, &event).unwrap().state.unwrap();

            let line = format!("the {word} did not reach gh-15: {reason}");
            let item = &after.items[&item_id("acme-demo-15")];
            assert_eq!(item.next.as_deref(), Some(line.as_str()), "{decision}");
            assert_eq!(item.history.values().last(), Some(&line));
            assert_eq!(item.class, Class::Blocked);
            let worker = item.worker.as_ref().unwrap();
            assert_eq!(
                (worker.state, worker.id.as_deref(), &worker.pending),
                (WorkerState::Failed, Some("fake-acme-demo-15"), &None),
                "{decision}"
            );
            assert!(!worker.delivered);
        }
    }
}

#[test]
fn a_row_read_while_the_relay_is_in_flight_commits_nothing() {
    let (_, next, inbox, _) = relay_of("allow");

    // The stopped original's tail: its turn reads as ended, its text no result line.
    let stopped = polled(stopped_row(), "Needs a package.", Some(install()));

    assert_eq!(apply_at(&next, &inbox, &stopped), None);
}

#[test]
fn the_answered_permission_question_stays_and_counts_as_allowed() {
    let (_, next, inbox, qid) = relay_of("allow");
    let copy = resumed_as(&next, &inbox, "copy-15");
    let ended = polled(
        copy_row("copy-15", "done", Some("idle"), None),
        "Installed.\nQA: n/a @ abc1234",
        None,
    );

    let after = apply_at(&copy, &inbox, &ended).unwrap().state.unwrap();

    assert!(after.questions.contains_key(&qid), "an ended turn keeps it");
    assert_eq!(
        relayed_questions(&after, &inbox, &item_id("acme-demo-15")),
        vec![(qid, Decision::Allow)]
    );
}

/// Ruling 2B-P3, F10: the copy held on the same call after an Allow asks a new card (no
/// terminal), with no rule: its Allow is Safe auto until the next step. Asked once.
#[test]
fn held_again_asks_a_new_card_not_a_terminal() {
    let (_, next, inbox, qid) = relay_of("allow");
    let copy = resumed_as(&next, &inbox, "copy-15");
    // The copy is stopped again on the same command (a new tool_use, the same text).
    let again = polled(
        copy_row("copy-15", "blocked", Some("waiting"), Some("input needed")),
        "Needs a package.",
        Some(install()),
    );

    let patch = apply_at(&copy, &inbox, &again).unwrap();

    let asked = patch.state.unwrap();
    let (new, card) = permission_of(&asked);
    assert!(
        matches!(&card, Question::Permission { rule: None, always: None, reason: Some(reason),
            agent_id: Some(id), command, .. }
            if reason == HELD_AGAIN && id == "fake-copy-15" && command == INSTALL),
        "{card:?}"
    );
    assert!(!card.text().contains("attach"));
    assert!(
        !asked.questions.contains_key(&qid),
        "the new wait replaces it"
    );
    assert_eq!(patch.asked, vec![new]);
    let worker = asked.items[&item_id("acme-demo-15")]
        .worker
        .as_ref()
        .unwrap();
    assert_eq!(worker.state, WorkerState::Blocked);
    // Asked once.
    assert_eq!(apply_at(&asked, &inbox, &again), None);
}

/// The same call held again after a Deny (the agent tried it again) asks a new card with its
/// rule, as at first: never a silent wait.
#[test]
fn held_again_after_a_deny_asks_a_new_card_with_its_rule() {
    let (_, next, inbox, qid) = relay_of("deny");
    let copy = resumed_as(&next, &inbox, "copy-15");
    let again = polled(
        copy_row("copy-15", "blocked", Some("waiting"), Some("input needed")),
        "Needs a package.",
        Some(install()),
    );

    let patch = apply_at(&copy, &inbox, &again).unwrap();

    let asked = patch.state.unwrap();
    let (new, card) = permission_of(&asked);
    assert_ne!(new, qid);
    assert!(
        matches!(&card, Question::Permission { rule: Some(rule), always: Some(_), .. }
            if *rule == format!("Bash({INSTALL})")),
        "{card:?}"
    );
    assert_eq!(apply_at(&asked, &inbox, &again), None, "asked once");
}

/// Review: hold, Allow, hold again, Allow in Safe auto, hold again: the third hold asks a
/// card too, never a silent wait; a dismissed card is not asked again.
#[test]
fn a_third_hold_after_an_allow_in_safe_auto_asks_again() {
    let (_, next, mut inbox, _) = relay_of("allow");
    let copy = resumed_as(&next, &inbox, "copy-15");
    let held = |copy: &str| {
        polled(
            copy_row(copy, "blocked", Some("waiting"), Some("permission prompt")),
            "Needs a package.",
            Some(install()),
        )
    };
    let second = apply_at(&copy, &inbox, &held("copy-15"))
        .unwrap()
        .state
        .unwrap();
    let (qid, asked) = permission_of(&second);
    inbox.insert(id(SECOND), approval(&qid, &asked, "allow"));
    let auto = apply_at(
        &second,
        &inbox,
        &worker_result(
            "acme-demo-15",
            WorkerEvent::Relay {
                inbox: id(SECOND),
                question: qid.clone(),
                decision: Decision::Allow,
                row: Some(copy_row(
                    "copy-15",
                    "blocked",
                    Some("waiting"),
                    Some("permission prompt"),
                )),
                tail: Some(TranscriptTail {
                    found: true,
                    last_text: Some("Needs a package.".to_owned()),
                    pending: Some(serde_json::from_value(install()).unwrap()),
                    ended: false,
                    ..TranscriptTail::default()
                }),
                needs: None,
            },
        ),
    )
    .unwrap();
    let (_, then) = stop_of(&auto);
    assert!(
        matches!(
            then,
            Some(Work::Resume {
                rule: Some(Grant::SafeAuto),
                ..
            })
        ),
        "{then:?}"
    );
    let item = &auto.state.as_ref().unwrap().items[&item_id("acme-demo-15")];
    assert!(
        item.history
            .values()
            .any(|line| line == &format!("allowed in safe auto until the next step: {INSTALL}")),
        "{:?}",
        item.history
    );
    inbox.extend(auto.inbox.clone());
    let third = resumed_as(auto.state.as_ref().unwrap(), &inbox, "copy-16");

    let patch = apply_at(&third, &inbox, &held("copy-16")).unwrap();

    let asked = patch.state.unwrap();
    let (new, _) = permission_of(&asked);
    assert_eq!(patch.asked, vec![new.clone()]);
    // Dismissed: not asked again.
    let mut dismissed = asked.clone();
    dismissed.questions.remove(&new);
    assert_eq!(apply_at(&dismissed, &inbox, &held("copy-16")), None);
}

#[test]
fn a_blocked_right_after_a_deny_blocks_the_item_without_escalation() {
    let (_, next, inbox, _) = relay_of("deny");
    // Deny resumes the same session in place.
    let event = worker_result(
        "acme-demo-15",
        WorkerEvent::Resumed {
            id: "fake-acme-demo-15".to_owned(),
            session_id: "session-acme-demo-15".to_owned(),
        },
    );
    let resumed = apply_at(&next, &inbox, &event).unwrap().state.unwrap();
    assert_eq!(
        resumed.items[&item_id("acme-demo-15")].tier,
        Some(cell("c2/high")),
        "a Sonnet Tier, which a BLOCKED: would escalate"
    );
    let blocked = polled(ended_row(), "BLOCKED: the check needs left-pad", None);

    let (patch, _) = through_the_no(&resumed, &inbox, &blocked);

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. } | Work::Stop { .. })),
        "{:?}",
        patch.work
    );
    let after = patch.state.unwrap();
    let item = &after.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some("the check needs left-pad"));
    assert_eq!(item.tier, Some(cell("c2/high")), "no escalation");
    let worker = item.worker.as_ref().unwrap();
    assert_eq!(worker.state, WorkerState::Failed);
    assert!(
        item.history
            .values()
            .any(|line| line == "blocked: the check needs left-pad")
    );
}

#[test]
fn the_turn_after_a_relay_writes_the_workers_line() {
    let (_, next, inbox, _) = relay_of("allow");
    let copy = resumed_as(&next, &inbox, "copy-15");
    let ended = polled(
        copy_row("copy-15", "done", Some("idle"), None),
        "Installed it.\nQA: n/a @ abc1234",
        None,
    );

    let after = apply_at(&copy, &inbox, &ended).unwrap().state.unwrap();

    let item = &after.items[&item_id("acme-demo-15")];
    assert!(
        item.history
            .values()
            .any(|line| line == "gh-15: QA: n/a @ abc1234"),
        "{:?}",
        item.history
    );
    assert!(!item.worker.as_ref().unwrap().delivered, "cleared");
}

// Task 5 review: the relay against the state as it is when the read lands.

/// Two approvals of one Question inside the read window: both were handed a Relay; the
/// second lands after the first was relayed, and is superseded, no second stop or copy.
#[test]
fn a_second_approval_of_a_relayed_question_is_superseded() {
    let (_, next, mut inbox, qid) = relay_of("allow");
    let asked = next.questions[&qid].clone();
    inbox.insert(id(SECOND), approval(&qid, &asked, "allow"));

    let patch = apply_at(
        &next,
        &inbox,
        &relayed_doc(
            SECOND,
            &qid,
            Decision::Allow,
            waiting_row(),
            Some(install()),
        ),
    )
    .unwrap();

    assert_eq!(noted(&patch, SECOND).as_deref(), Some("superseded"));
    assert_eq!(patch.work, Vec::<Work>::new());
    assert_eq!(patch.state, None);
}

/// A poll's working row landed before the read: the Worker moved on, whatever the read's
/// older row showed.
#[test]
fn a_relay_read_after_the_worker_works_again_relays_nothing() {
    let (state, inbox, qid) = decided_on("allow");
    let working = worker_result(
        "acme-demo-15",
        WorkerEvent::Row {
            row: Some(row_of("working", Some("busy"), None)),
            tail: None,
            needs: None,
        },
    );
    let moved = apply_at(&state, &inbox, &working).unwrap().state.unwrap();

    let patch = apply_at(
        &moved,
        &inbox,
        &relayed(&qid, Decision::Allow, waiting_row(), Some(install())),
    )
    .unwrap();

    assert_eq!(approval_note(&patch), Some("gh-15 no longer waits"));
    assert_eq!(patch.work, Vec::<Work>::new());
    assert_eq!(patch.state, None);
}

/// The read gave up (the host lost, a list that did not read): the Item says so, and the
/// next poll of the same wait hands the read out again; the approval is never lost.
#[test]
fn an_unread_relay_is_read_again_at_the_next_poll() {
    let (state, inbox, qid) = decided_on("allow");
    let unread = worker_result(
        "acme-demo-15",
        WorkerEvent::RelayUnread {
            inbox: id(APPROVAL),
            question: qid.clone(),
        },
    );

    let waiting = apply_at(&state, &inbox, &unread).unwrap().state.unwrap();
    assert_eq!(
        waiting.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("the approval could not read gh-15's row: tries again")
    );

    let poll = polled(waiting_row(), "Needs a package.", Some(install()));
    let patch = apply_at(&waiting, &inbox, &poll).unwrap();
    assert_eq!(
        patch.work,
        vec![Work::Relay {
            item: item_id("acme-demo-15"),
            question: qid,
            inbox: id(APPROVAL),
            decision: Decision::Allow,
        }]
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")].next.as_deref(),
        Some(WAITS_FOR_PERMISSION),
        "in flight again"
    );
    // In flight: the next poll hands nothing out.
    assert_eq!(apply_at(&next, &inbox, &poll), None);
}

/// Ledger minor (Task 5): a read that gave up after the Question went (a dismiss, a new
/// wait) takes the approval `superseded`: no poll would hand it out again.
#[test]
fn an_unread_relay_of_a_gone_question_is_superseded() {
    let (mut state, inbox, qid) = decided_on("allow");
    state.questions.remove(&qid);
    let unread = worker_result(
        "acme-demo-15",
        WorkerEvent::RelayUnread {
            inbox: id(APPROVAL),
            question: qid,
        },
    );

    let patch = apply_at(&state, &inbox, &unread).unwrap();

    assert_eq!(approval_note(&patch), Some("superseded"));
}

/// Ledger minor (Task 5): a dismiss of a `permission` Question whose approval read gave
/// up takes that approval `superseded` and clears the "tries again" `next`.
#[test]
fn a_dismiss_after_an_unread_relay_ends_the_approval_and_its_line() {
    let (state, mut inbox, qid) = decided_on("allow");
    let unread = worker_result(
        "acme-demo-15",
        WorkerEvent::RelayUnread {
            inbox: id(APPROVAL),
            question: qid.clone(),
        },
    );
    let waiting = apply_at(&state, &inbox, &unread).unwrap().state.unwrap();
    let dismiss: InboxDoc = serde_json::from_value(json!({"kind": "dismiss",
        "question": qid, "questionAskedAt": waiting.questions[&qid].asked_at(),
        "at": "2026-11-01T12:01:00.000Z", "doneAt": null, "note": null}))
    .unwrap();
    let dismiss_id = id("1793534400300-dismiss-d");
    inbox.insert(dismiss_id.clone(), dismiss.clone());

    let patch = in_context(&now(), &[], |ctx| {
        take(
            &waiting,
            &inbox,
            &dismiss_id,
            &dismiss,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(patch)) = patch else {
        panic!("{patch:?}")
    };

    assert_eq!(approval_note(&patch), Some("superseded"));
    let next = patch.state.unwrap();
    assert!(!next.questions.contains_key(&qid));
    assert_eq!(
        next.items[&item_id("acme-demo-15")].next.as_deref(),
        Some(WAITS_FOR_PERMISSION),
        "the Worker still waits on its call"
    );
}

/// Ledger minor (Task 5): two approvals whose reads gave up are both handed out again;
/// the relay of the first supersedes the second.
#[test]
fn two_unread_approvals_are_both_read_again() {
    let (state, mut inbox, qid) = decided_on("allow");
    let asked = state.questions[&qid].clone();
    inbox.insert(id(SECOND), approval(&qid, &asked, "deny"));
    let unread = worker_result(
        "acme-demo-15",
        WorkerEvent::RelayUnread {
            inbox: id(APPROVAL),
            question: qid.clone(),
        },
    );
    let waiting = apply_at(&state, &inbox, &unread).unwrap().state.unwrap();

    let poll = polled(waiting_row(), "Needs a package.", Some(install()));
    let patch = apply_at(&waiting, &inbox, &poll).unwrap();

    let docs: Vec<&str> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Relay { inbox, .. } => Some(inbox.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(docs, vec![APPROVAL, SECOND]);
}

/// A Deny that was not relayed (superseded) after a relayed Allow is no Deny of the
/// Worker's call: the copy's `BLOCKED:` escalates as any Sonnet one.
#[test]
fn a_superseded_deny_does_not_block_the_copys_blocked() {
    let (_, next, mut inbox, qid) = relay_of("allow");
    let asked = next.questions[&qid].clone();
    let mut deny = approval(&qid, &asked, "deny");
    deny.take(
        &Timestamp::new("2026-11-01T12:05:00.000Z").unwrap(),
        Some("superseded".to_owned()),
    );
    inbox.insert(id(SECOND), deny);
    let copy = resumed_as(&next, &inbox, "copy-15");
    let blocked = polled(
        copy_row("copy-15", "done", Some("idle"), None),
        "BLOCKED: cannot go on",
        None,
    );

    let (patch, _) = through_the_no(&copy, &inbox, &blocked);

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { then: Some(then), .. }
                if matches!(**then, Work::Dispatch { .. }))),
        "an escalation: {:?}",
        patch.work
    );
}

/// Another call with a wait asked already (its key stored): the decided Question goes all
/// the same.
#[test]
fn another_call_removes_the_decided_question_even_when_its_wait_was_asked() {
    let (state, mut inbox, qid) = decided_on("allow");
    let make = json!({"tool": "Bash", "input": {"command": "make test"}, "cwd": null});
    // The other call's wait was asked and its Question dismissed: its key is stored.
    let mut asked = held_on(&state, &inbox, &make).state.unwrap();
    asked
        .questions
        .retain(|other, q| other == &qid || !matches!(q, Question::Permission { .. }));
    let decided = state.questions[&qid].clone();
    asked.questions.insert(qid.clone(), decided.clone());
    inbox.insert(id(APPROVAL), approval(&qid, &decided, "allow"));

    let patch = apply_at(
        &asked,
        &inbox,
        &relayed(&qid, Decision::Allow, waiting_row(), Some(make)),
    )
    .unwrap();

    assert_eq!(
        approval_note(&patch),
        Some(now_waits_on_another_call(&gh15()).as_str())
    );
    assert!(!patch.state.unwrap().questions.contains_key(&qid));
}

// Remote Part B, Task 5: the remote mark (Ruling RB-1). A decision a paired device sent
// carries its name as `via`; the history line names it, the note does not.

const PHONE: &str = "Pixel 9";

#[test]
fn a_remote_allow_names_its_device_on_the_history_line() {
    let (_, next, _, _) = relay_via("allow", Some(PHONE));

    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        item.history.values().last(),
        Some(&format!("allowed: {INSTALL} (remote: {PHONE})"))
    );
}

#[test]
fn a_remote_deny_names_its_device_on_the_history_line() {
    let (_, next, _, _) = relay_via("deny", Some(PHONE));

    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        item.history.values().last(),
        Some(&format!("denied: {INSTALL} (remote: {PHONE})"))
    );
}

#[test]
fn a_decision_from_the_desktop_keeps_its_history_line_unmarked() {
    for (decision, line) in [
        ("allow", format!("allowed: {INSTALL}")),
        ("deny", format!("denied: {INSTALL}")),
    ] {
        let (_, next, _, _) = relay_of(decision);

        let item = &next.items[&item_id("acme-demo-15")];
        assert_eq!(item.history.values().last(), Some(&line), "{decision}");
    }
}

/// Ruling RB-1: the notes stay `allowed_note` and `denied_note`, so the three rules that
/// compare a note to them by equality answer a remote decision as a desktop one.
#[test]
fn a_remote_decision_reads_as_relayed_allowed_and_denied_as_a_desktop_one() {
    use crate::domain::relay::{denied_last, relays_the_decision};

    let item = item_id("acme-demo-15");
    for decision in ["allow", "deny"] {
        let (desktop, remote) = (relay_of(decision), relay_via(decision, Some(PHONE)));
        let answers = |(patch, next, inbox, _): &(
            Patch,
            HudState,
            BTreeMap<InboxId, InboxDoc>,
            QuestionId,
        )| {
            (
                approval_note(patch).map(str::to_owned),
                relays_the_decision(&inbox[&id(APPROVAL)], "gh-15"),
                relayed_questions(next, inbox, &item),
                denied_last(next, inbox, &item),
            )
        };

        assert_eq!(answers(&remote), answers(&desktop), "{decision}");
        assert!(answers(&remote).1, "{decision}: relayed");
    }
}

// Plan 2B Task 7: the QA author's call, the `qa` Question, `none`, a failure, `retry`.

// Task 7: the hand-off: `HANDOFF: done`, the `confirm`, Yes's comment, No's standard
// track, `retry`, and the read of the issue's comments before the cause Agent (2C-U14).

// Task 8: the design route (2C-U1, 2C-U10), the design Agent's proposals (2C-U9), the
// pick, and the `{design}` they fill.

// Plan 3A Task 5: a followed PR's read.

/// D12: an Allow of a card with no rule (a glob) resumes the copy in Safe auto until the
/// next step, its history line says so.
#[test]
fn a_glob_write_has_no_rule_and_allow_resumes_in_auto() {
    let (state, mut inbox) = running();
    let glob = json!({"tool": "Bash", "input": {"command": "rm -f build/*.tmp"}, "cwd": null});
    let held = held_on(&state, &inbox, &glob).state.unwrap();
    let (qid, asked) = permission_of(&held);
    inbox.insert(id(APPROVAL), approval(&qid, &asked, "allow"));

    let patch = apply_at(
        &held,
        &inbox,
        &relayed(&qid, Decision::Allow, waiting_row(), Some(glob)),
    )
    .unwrap();

    let (_, then) = stop_of(&patch);
    assert!(
        matches!(then, Some(Work::Resume { rule: Some(Grant::SafeAuto), text, .. })
            if *text == approved_text("rm -f build/*.tmp")),
        "{then:?}"
    );
    assert_eq!(approval_note(&patch), Some(allowed_note(&gh15()).as_str()));
    let item = &patch.state.unwrap().items[&item_id("acme-demo-15")];
    assert!(
        item.history
            .values()
            .any(|line| line == "allowed in safe auto until the next step: rm -f build/*.tmp")
    );
}

/// Review Focus 1, F1, F8: a held Edit the transcript does not hold (its row waits on a
/// permission prompt, no pending call) is a PERMISSION card from the job state's `needs`,
/// never a text question; its Allow relays the Edit rule, relative to the worktree.
#[test]
fn a_held_edit_with_no_transcript_call_is_a_permission_card() {
    let worktree = "/repos/acme-demo/.claude/worktrees/gh-15";
    let row = || {
        let mut row = row_of("blocked", Some("waiting"), Some("permission prompt"));
        row.cwd = Some(PathBuf::from(worktree));
        row
    };
    let needs = format!("approve Update: {worktree}/README.md");
    for (needs, tool, command, rule) in [
        (
            needs.as_str(),
            "Edit",
            format!("{worktree}/README.md"),
            Some("Edit(README.md)"),
        ),
        (
            "approve Fetch: https://example.com/a",
            "WebFetch",
            "https://example.com/a".to_owned(),
            Some("WebFetch(domain:example.com)"),
        ),
        (
            "approve Web Search",
            "WebSearch",
            String::new(),
            Some("WebSearch"),
        ),
        (
            "approve Read: /home/dev/notes.txt",
            "Read",
            "/home/dev/notes.txt".to_owned(),
            Some("Read(//home/dev/notes.txt)"),
        ),
        (
            "approve Write: /etc/hosts",
            "Write",
            "/etc/hosts".to_owned(),
            Some("Edit(//etc/hosts)"),
        ),
    ] {
        let (state, mut inbox) = running();

        let patch = apply_at(
            &state,
            &inbox,
            &polled_with(row(), "Editing the README.", None, Some(needs)),
        )
        .unwrap();

        let held = patch.state.unwrap();
        assert!(
            !held.questions.values().any(is_input_wait),
            "{needs}: never an input wait"
        );
        let (qid, asked) = permission_of(&held);
        let Question::Permission {
            tool: asked_tool,
            command: asked_command,
            rule: asked_rule,
            always,
            cwd,
            ..
        } = &asked
        else {
            unreachable!()
        };
        assert_eq!(
            (
                asked_tool.as_str(),
                asked_command,
                asked_rule.as_deref(),
                always,
                cwd.as_str()
            ),
            (tool, &command, rule, &None, worktree),
            "{needs}"
        );
        let item = &held.items[&item_id("acme-demo-15")];
        assert_eq!(item.next.as_deref(), Some(WAITS_FOR_PERMISSION), "{needs}");

        inbox.insert(id(APPROVAL), approval(&qid, &asked, "allow"));
        let relay = apply_at(
            &held,
            &inbox,
            &relayed_with(&qid, Decision::Allow, row(), None, Some(needs)),
        )
        .unwrap();
        let (_, then) = stop_of(&relay);
        assert!(
            matches!(then, Some(Work::Resume { rule: Some(Grant::Rules(rules)), .. })
                if rules.iter().map(String::as_str).collect::<Vec<_>>() == rule.into_iter().collect::<Vec<_>>()),
            "{needs}: {then:?}"
        );
    }
}

/// Ruling R32, Review Focus 1: a row waiting on "permission prompt" whose call no read names
/// (the poll sends it after three such reads) asks a card for a call Jarvis cannot read, never
/// a text question; its Allow runs the agent in Safe auto until its next step.
#[test]
fn a_permission_prompt_with_no_call_read_asks_a_card_jarvis_cannot_read() {
    let (state, mut inbox) = running();
    let row = || row_of("blocked", Some("waiting"), Some("permission prompt"));

    let patch = apply_at(
        &state,
        &inbox,
        &polled_with(row(), "Editing the README.", None, None),
    )
    .unwrap();

    let held = patch.state.unwrap();
    assert!(
        !held.questions.values().any(is_input_wait),
        "never a text question"
    );
    let (qid, asked) = permission_of(&held);
    assert_eq!(patch.asked, vec![qid.clone()]);
    let Question::Permission {
        tool,
        command,
        rule,
        always,
        reason,
        ..
    } = &asked
    else {
        unreachable!()
    };
    assert_eq!(
        (tool.as_str(), command.as_str(), rule, always),
        ("", "", &None, &None)
    );
    assert_eq!(
        reason.as_deref(),
        Some(crate::domain::relay::unread_reason(&gh15()).as_str())
    );
    let item = &held.items[&item_id("acme-demo-15")];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_PERMISSION));
    assert!(
        item.history
            .values()
            .any(|line| line == "asked: permission for a call Jarvis cannot read")
    );
    // Asked once.
    assert_eq!(
        apply_at(
            &held,
            &inbox,
            &polled_with(row(), "Editing the README.", None, None)
        ),
        None
    );

    inbox.insert(id(APPROVAL), approval(&qid, &asked, "allow"));
    let relay = apply_at(
        &held,
        &inbox,
        &relayed_with(&qid, Decision::Allow, row(), None, None),
    )
    .unwrap();
    let (_, then) = stop_of(&relay);
    assert!(
        matches!(
            then,
            Some(Work::Resume {
                rule: Some(Grant::SafeAuto),
                ..
            })
        ),
        "{then:?}"
    );
}

/// Neither a pending call nor a `needs`: an input wait, a text Question in the agent's own
/// words, its answer queued for the Worker (no terminal).
#[test]
fn an_input_wait_is_a_text_question() {
    let (state, inbox) = running();
    let row = row_of("blocked", Some("waiting"), Some("input needed"));

    let patch = apply_at(
        &state,
        &inbox,
        &polled_with(row, "Which schema should the export use?", None, None),
    )
    .unwrap();

    let next = patch.state.unwrap();
    let asked: Vec<&Question> = next
        .questions
        .values()
        .filter(|q| is_input_wait(q))
        .collect();
    assert_eq!(asked.len(), 1, "{:?}", next.questions);
    assert_eq!(
        asked[0].text(),
        "gh-15 asks: Which schema should the export use?"
    );
    assert!(crate::domain::relay::is_workers_question(asked[0]));
    assert!(
        !next
            .questions
            .values()
            .any(|q| matches!(q, Question::Permission { .. }))
    );
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_ANSWER));
}

/// The input wait's answer is never dropped: taken as a Worker's answer (queued, a tail
/// read), then the waiting session is stopped and resumed with it (Task 1's known issue).
#[test]
fn an_input_waits_answer_resumes_the_session() {
    let (state, mut inbox) = running();
    let row = || row_of("blocked", Some("waiting"), Some("input needed"));
    let waiting = apply_at(
        &state,
        &inbox,
        &polled_with(row(), "Which schema?", None, None),
    )
    .unwrap()
    .state
    .unwrap();
    let (qid, asked) = waiting
        .questions
        .iter()
        .find(|(_, q)| is_input_wait(q))
        .map(|(qid, q)| (qid.clone(), q.clone()))
        .unwrap();
    let answer_id = id("1793534400300-answer-w1");
    let answer: InboxDoc = serde_json::from_value(json!({"kind": "answer", "question": qid,
        "questionAskedAt": asked.asked_at(), "answer": "The new one.", "attachments": [],
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}))
    .unwrap();
    inbox.insert(answer_id.clone(), answer.clone());

    let taking = in_context(&now(), &[], |ctx| {
        take(
            &waiting,
            &inbox,
            &answer_id,
            &answer,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(taken)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(
        taken.work,
        vec![Work::Tail {
            item: item_id("acme-demo-15")
        }],
        "queued for the Worker, its tail read"
    );
    assert!(taken.inbox.is_empty(), "the answer waits for its delivery");

    let delivered = apply_at(
        &waiting,
        &inbox,
        &polled_with(row(), "Which schema?", None, None),
    )
    .unwrap();

    let (stopped, then) = stop_of(&delivered);
    assert_eq!(stopped, "fake-acme-demo-15");
    assert!(
        matches!(then, Some(Work::Resume { docs, rule: None, .. }) if *docs == vec![answer_id.clone()]),
        "{then:?}"
    );
    assert!(
        matches!(&delivered.inbox[&answer_id], InboxDoc::Answer { note: Some(note), .. }
            if *note == crate::domain::relay::sent_to(&gh15()))
    );
    let worker = worker_of(delivered.state.as_ref().unwrap(), "acme-demo-15");
    assert_eq!(worker.state, WorkerState::Working);
}

/// An Always approval (D6): taken, the entry is added to the repository's list at once as
/// the newest setup layer (set here, granted, every row set here kept), with its history line;
/// then the Allow is relayed. Taken again after a restart, it adds nothing twice.
#[test]
fn always_adds_set_here_then_allows() {
    use crate::domain::repo_setup::{AllowMatch, AllowSource, setup_of};
    let (state, mut inbox, qid) = decided_on("allow");
    // A layer the user set before: its rows stay.
    let earlier = id("1793534400050-repoSetup-a1");
    inbox.insert(
        earlier.clone(),
        serde_json::from_value(json!({"kind": "repoSetup", "repo": "acme/demo",
            "rows": {"prTemplate": "PR.md", "allowList": [
                {"text": "npm run lint", "match": "exact", "granted": true, "source": "setHere"}]},
            // Taken after the commit's clock (it stepped back): the new layer goes after it.
            "at": "2026-11-01T12:30:00.000Z", "doneAt": "2026-11-01T12:30:00.000Z",
            "note": null}))
        .unwrap(),
    );
    let mut doc = inbox[&id(APPROVAL)].clone();
    if let InboxDoc::Approval { always, .. } = &mut doc {
        *always = Some("npm install".to_owned());
    }
    inbox.insert(id(APPROVAL), doc.clone());

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &doc) else {
        panic!("taken");
    };

    assert_eq!(
        patch.work,
        vec![Work::Relay {
            item: item_id("acme-demo-15"),
            question: qid,
            inbox: id(APPROVAL),
            decision: Decision::Allow,
        }],
        "then the Allow is relayed"
    );
    assert!(
        !patch.inbox.contains_key(&id(APPROVAL)),
        "the approval waits for its read"
    );
    let mut after = inbox.clone();
    after.extend(patch.inbox.clone());
    let next = patch.state.clone().unwrap();
    let setup = setup_of(&next, &after, "acme/demo");
    let list: Vec<(&str, AllowMatch, bool, AllowSource)> = setup
        .allow_list
        .value
        .iter()
        .map(|entry| {
            (
                entry.text.as_str(),
                entry.match_,
                entry.granted,
                entry.source,
            )
        })
        .collect();
    assert_eq!(
        list,
        vec![
            (
                "npm run lint",
                AllowMatch::Exact,
                true,
                AllowSource::SetHere
            ),
            (
                "npm install",
                AllowMatch::Prefix,
                true,
                AllowSource::SetHere
            ),
        ]
    );
    assert_eq!(setup.pr_template.value.as_deref(), Some("PR.md"));
    let item = &next.items[&item_id("acme-demo-15")];
    assert!(
        item.history
            .values()
            .any(|line| line == "always allowed in acme/demo: npm install"),
        "{:?}",
        item.history
    );
    // Taken again (a restart): nothing added twice.
    let Some(Taking::Taken(again)) = take_in(&next, &after, &doc) else {
        panic!("taken");
    };
    assert!(
        !again
            .inbox
            .keys()
            .any(|key| key.as_str().contains("repoSetup")),
        "{:?}",
        again.inbox.keys()
    );
}

/// D6, Review Focus 2: an Always that is not the command or its first words is refused,
/// nothing added and nothing relayed, the card left open; a plain Allow of it then relays.
#[test]
fn an_always_that_is_no_word_prefix_is_refused_and_the_card_stays() {
    let (state, mut inbox, qid) = decided_on("allow");
    let mut doc = inbox[&id(APPROVAL)].clone();
    if let InboxDoc::Approval { always, .. } = &mut doc {
        *always = Some("npm install --save".to_owned());
    }
    inbox.insert(id(APPROVAL), doc.clone());

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &doc) else {
        panic!("taken");
    };

    assert!(patch.work.is_empty(), "nothing relayed");
    assert_eq!(
        patch.inbox.len(),
        1,
        "nothing added: {:?}",
        patch.inbox.keys()
    );
    assert_eq!(
        approval_note(&patch),
        Some("not added to the allow list: an entry is the held command or its first words")
    );
    inbox.extend(patch.inbox);
    let (_, asked) = permission_of(&state);
    let plain = approval(&qid, &asked, "allow");
    inbox.insert(id(SECOND), plain.clone());
    let taking = in_context(&now(), &[], |ctx| {
        take(
            &state,
            &inbox,
            &id(SECOND),
            &plain,
            ctx,
            BoardCommit::Landed,
        )
    });
    assert!(
        matches!(&taking, Some(Taking::Taken(patch)) if matches!(patch.work.as_slice(), [Work::Relay { .. }])),
        "{taking:?}"
    );
}

/// §10 rule 7: an Always from a paired device is refused behind the gate too, on a Deny, and
/// on a card with no Always.
#[test]
fn an_always_from_a_device_a_deny_or_a_card_with_none_is_refused() {
    for (decision, via, always_of_card, note) in [
        (
            "allow",
            Some("Pixel 9"),
            true,
            crate::domain::held_call::ALWAYS_AT_THE_DESKTOP,
        ),
        ("deny", None, true, "a Deny adds nothing"),
        ("allow", None, false, "this call has no Always"),
    ] {
        let (mut state, mut inbox, qid) = decided_via(decision, via);
        if !always_of_card
            && let Some(Question::Permission { always, .. }) = state.questions.get_mut(&qid)
        {
            *always = None;
        }
        let mut doc = inbox[&id(APPROVAL)].clone();
        if let InboxDoc::Approval { always, .. } = &mut doc {
            *always = Some(INSTALL.to_owned());
        }
        inbox.insert(id(APPROVAL), doc.clone());

        let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &doc) else {
            panic!("taken");
        };

        assert!(patch.work.is_empty(), "{note}");
        assert_eq!(
            approval_note(&patch),
            Some(format!("not added to the allow list: {note}").as_str())
        );
    }
}

/// Issue #10: an Always from a paired device that the desktop's switch let through when it came
/// (the actor's `alwaysBy` mark) adds the entry as the desktop's does, and relays the Allow.
#[test]
fn an_always_from_a_device_the_switch_let_through_is_added() {
    let (state, mut inbox, _) = decided_via("allow", Some("Pixel 9"));
    let mut doc = inbox[&id(APPROVAL)].clone();
    if let InboxDoc::Approval {
        always, always_by, ..
    } = &mut doc
    {
        *always = Some(INSTALL.to_owned());
        *always_by = Some(crate::domain::DeviceId::new("0123456789abcdef").unwrap());
    }
    inbox.insert(id(APPROVAL), doc.clone());

    let Some(Taking::Taken(patch)) = take_in(&state, &inbox, &doc) else {
        panic!("taken");
    };

    assert_eq!(
        patch.work.len(),
        1,
        "the Allow is relayed: {:?}",
        patch.work
    );
    assert!(
        patch.inbox.keys().any(|key| key
            .as_str()
            .ends_with(&format!("-repoSetup-always-{APPROVAL}"))),
        "{:?}",
        patch.inbox.keys()
    );
}

/// User-flow P2 Task 6: no Question the engine asks names the terminal attach command: the relay needs no
/// terminal. A scan of `domain/`'s sources.
#[test]
fn no_question_says_claude_attach() {
    let needle = ["claude", "attach"].join(" ");
    let mut hits = Vec::new();
    let mut folders = vec![std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/domain"
    ))];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                if text.contains(&needle) {
                    hits.push(path.display().to_string());
                }
            }
        }
    }
    assert!(hits.is_empty(), "{hits:?}");
}

/// Final review I1, the spec's done-when "allowed once, then always": the Allow's rule lives
/// only in the copy its relay started (F1). The turn ends, a check fails and the fix round
/// resumes the session as a new copy without that rule; the same command held there is a
/// first hold again: its card has its rule and its Always (not [`HELD_AGAIN`]), and an Always
/// on it adds the command to the repository's list.
#[test]
fn the_same_call_held_in_a_later_copy_asks_with_its_rule_and_always() {
    let (_, next, mut inbox, qid) = relay_of("allow");
    let copy = crate::domain::examples::with_rows(
        &resumed_as(&next, &inbox, "copy-15"),
        json!({"checks": ["npm test"]}),
    );
    // The relay copy's turn ends: the checks run, and one fails.
    let ended = apply_at(
        &copy,
        &inbox,
        &polled(
            copy_row("copy-15", "done", Some("idle"), None),
            "Title: Sort the list\n\nIt sorts by name.\nREADY: 3f9a2c1",
            None,
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let failed = result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id("acme-demo-15"),
            sha: "3f9a2c1".to_owned(),
            result: crate::domain::checks::ChecksResult::Failed {
                command: "npm test".to_owned(),
                code: Some(1),
                tail: "FAIL sort.test.ts".to_owned(),
            },
            ignored: None,
            changed: None,
        },
    );
    let fix = apply_at(&ended, &inbox, &failed).unwrap();
    assert!(
        matches!(stop_of(&fix).1, Some(Work::Resume { rule: None, .. })),
        "a fix round's resume carries no rule: {:?}",
        fix.work
    );
    // The fix round's resume lands as a new copy.
    let fixing = resumed_as(fix.state.as_ref().unwrap(), &inbox, "copy-16");

    let patch = apply_at(
        &fixing,
        &inbox,
        &polled(
            copy_row(
                "copy-16",
                "blocked",
                Some("waiting"),
                Some("permission prompt"),
            ),
            "Needs a package.",
            Some(install()),
        ),
    )
    .unwrap();

    let asked = patch.state.unwrap();
    let (new, card) = permission_of(&asked);
    assert_ne!(new, qid);
    assert!(
        matches!(&card, Question::Permission { rule: Some(rule), always: Some(_), reason, .. }
            if *rule == format!("Bash({INSTALL})") && reason.as_deref() != Some(HELD_AGAIN)),
        "{card:?}"
    );
    // Always on it is taken: the command joins the repository's list, then the Allow goes.
    let mut doc = approval(&new, &card, "allow");
    if let InboxDoc::Approval { always, .. } = &mut doc {
        *always = Some(INSTALL.to_owned());
    }
    inbox.insert(id(SECOND), doc.clone());
    let Some(Taking::Taken(taken)) = in_context(&now(), &[], |ctx| {
        take(&asked, &inbox, &id(SECOND), &doc, ctx, BoardCommit::Landed)
    }) else {
        panic!("taken");
    };
    assert!(
        matches!(taken.work.as_slice(), [Work::Relay { question, .. }] if *question == new),
        "{:?}",
        taken.work
    );
    let after = taken.state.unwrap();
    assert!(
        after.items[&item_id("acme-demo-15")]
            .history
            .values()
            .any(|line| line == &format!("always allowed in acme/demo: {INSTALL}")),
        "{:?}",
        after.items[&item_id("acme-demo-15")].history
    );
}

/// The P2 try 2, review I1: a relay's copy whose row stays `working`/`idle` over the held call
/// (its first tail, never read busy) blocks the Item two minutes after it landed; `retry`
/// sends the same relay again, its grant with it.
#[test]
fn a_relay_copy_that_shows_no_new_turn_blocks_and_retry_relays_again() {
    let (_, next, inbox, _) = relay_of("allow");
    let copy = resumed_as(&next, &inbox, "copy-15");
    let first_tail = polled(
        copy_row("copy-15", "working", Some("idle"), None),
        "I will install the package.",
        Some(install()),
    );
    let read_at = |when: &str| {
        crate::domain::rules::in_context(&at(when), &[], |ctx| {
            apply(&copy, &inbox, &first_tail, ctx)
        })
    };

    assert_eq!(read_at("2026-11-01T12:01:59.000Z"), None, "it boots");
    let patch = read_at("2026-11-01T12:02:00.000Z").unwrap();

    let blocked = patch.state.unwrap();
    let item = &blocked.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(crate::domain::item::NO_NEW_TURN));
    let (retry_id, retry) = command("retry", Some("acme-demo-15"));
    let again = taken_patch(&blocked, &inbox, &retry_id, &retry);
    let (stopped, then) = stop_of(&again);
    assert_eq!(stopped, "fake-copy-15");
    let Some(Work::Resume {
        session_id,
        text,
        rule,
        ..
    }) = then
    else {
        panic!("{:?}", again.work)
    };
    assert_eq!(session_id, "session-copy-15");
    assert_eq!(text, &approved_text(INSTALL));
    assert_eq!(rule, &Some(Grant::Rules(vec![format!("Bash({INSTALL})")])));
}
