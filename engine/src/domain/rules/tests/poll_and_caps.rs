use super::*;

// --- the poll's results (spec §3, Polling; D6, D7) ----------------------------------

// W3: the docs of a setting are ordered by the engine's taking, not by their writer's clock.

/// A repository's `repoSettings` doc is stamped after the newest taken doc of that repository,
/// and only of that one.
#[test]
fn a_repo_settings_doc_is_stamped_after_the_doc_of_its_repository_taken_before_it() {
    let (state, mut inbox) = past_gate();
    let repo = |repo: &str, at: &str, done_at: Option<&str>| -> InboxDoc {
        serde_json::from_value(json!({"kind": "repoSettings", "repo": repo,
            "workerCeiling": "c2/high", "at": at, "doneAt": done_at, "note": null}))
        .unwrap()
    };
    inbox.insert(
        id("1793534460000-settings-a"),
        repo(
            "acme/demo",
            "2026-11-01T12:01:00.000Z",
            Some("2026-11-01T12:00:00.500Z"),
        ),
    );
    inbox.insert(
        id("1793534470000-settings-c"),
        repo(
            "acme/api",
            "2026-11-01T12:01:10.000Z",
            Some("2026-11-01T12:00:09.000Z"),
        ),
    );
    let behind = repo("Acme/Demo", "2026-11-01T11:59:40.000Z", None);
    let doc = id("1793534380000-settings-b");
    inbox.insert(doc.clone(), behind.clone());

    let taking = in_context(&now(), &[], |ctx| {
        take(&state, &inbox, &doc, &behind, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(
        patch.inbox[&doc].done_at(),
        Some(&at("2026-11-01T12:00:00.501Z"))
    );
}

// Plan 3B Task 6 (U10, Ruling 3B-P9): the caps in a `settings` doc.

/// Plan 3B Task 5 (Ruling 3B-P6), P3 Task 4: past the first Start, a Settled with a rated
/// `todo` row that no answered card lists, under the batch's `newItems: ask`, asks a later start
/// card, which rings (it replaced none); the same rows again keep it; the batch's rule set to
/// `start` deletes it and the dispatch takes the Item (held here by the slots).
#[test]
fn a_settled_past_the_yes_asks_a_later_gate_that_rings_once() {
    let (mut state, inbox) = dispatched_state();
    put(
        &mut state,
        item_id("acme-demo-17"),
        rated(
            crate::domain::carry::examples::item("acme/demo", 17, "todo"),
            "sonnet/high",
            "standard",
            Some("h17"),
        ),
    );

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["b1-2"],
        "the later card rings"
    );
    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    let mut asked = patch.state.unwrap();
    assert_eq!(
        crate::domain::start_card::listed(&asked.questions[&qid("b1-2")]),
        Some(vec![item_id("acme-demo-17")])
    );
    assert!(matches!(
        &asked.questions[&qid("b1-2")],
        Question::Start { .. }
    ));
    assert_eq!(
        asked.items[&item_id("acme-demo-17")].next.as_deref(),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE)
    );
    assert_eq!(
        apply_at(&asked, &inbox, &result(START, WorkOutcome::Settled)),
        None,
        "the same rows keep the card"
    );

    asked.workspace.live_mut().unwrap().new_items = crate::domain::workspace::NewItems::Start;
    super::support::one_place(&asked, 2);
    let patch = apply_at(&asked, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let admitted = patch.state.unwrap();
    assert!(!admitted.questions.contains_key(&qid("b1-2")));
    // Items 15 and 16 hold both places: the admitted Item waits for one, not for a card.
    assert_eq!(
        admitted.items[&item_id("acme-demo-17")].next.as_deref(),
        Some(super::support::slot_line().as_str())
    );
}

/// U18 (replaces Ruling 2A-P14's "nothing is dispatched"): under the guard the dispatch
/// runs, and each start it would make is one "would start <name>" line, the Item's `next`
/// and its history once, however often the Run settles.
#[test]
fn under_the_write_guard_each_start_is_one_would_start_line() {
    let (state, inbox) = past_gate();
    let patch = settled_guarded(&state, &inbox).unwrap();
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let held = patch.state.unwrap();
    for (id, line) in [
        ("acme-demo-15", "would start gh-15"),
        ("acme-demo-16", "would start gh-16"),
    ] {
        assert_eq!(held.items[&item_id(id)].next.as_deref(), Some(line));
        assert_eq!(lines_of(&held, id, line), 1, "{id}");
    }

    assert_eq!(
        settled_guarded(&held, &inbox),
        None,
        "settled again: one line"
    );
}

#[test]
fn a_held_start_holds_no_slot_and_writes_no_worker() {
    let (mut state, inbox) = past_gate();
    super::support::one_place(&state, 1);
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let patch = settled_guarded(&state, &inbox).unwrap();
    assert!(
        patch.work.iter().all(|work| !work.held_by_the_guard()),
        "{:?}",
        patch.work
    );
    let held = patch.state.unwrap();
    assert!(held.items.values().all(|item| item.worker.is_none()));
    assert_eq!(
        held.workspace.last().unwrap().state,
        BatchState::Open,
        "no Worker lives"
    );
    // One agent at once shapes what would start: the first, the second waits for a place.
    assert_eq!(
        held.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("would start gh-15")
    );
    assert_eq!(
        held.items[&item_id("acme-demo-16")].next.as_deref(),
        Some(super::support::slot_line().as_str())
    );
}

/// Review Focus 2: the same store with the guard lifted starts what the guard held.
#[test]
fn a_lifted_guard_starts_what_it_held() {
    let (state, inbox) = past_gate();
    let held = settled_guarded(&state, &inbox).unwrap().state.unwrap();
    let open = apply_at(&held, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(dispatches(&open), ["acme-demo-15", "acme-demo-16"]);
    let started = open.state.unwrap();
    assert!(
        started.items[&item_id("acme-demo-15")]
            .worker
            .as_ref()
            .is_some_and(|worker| worker.state == WorkerState::Working)
    );
}

#[test]
fn held_by_the_guard_is_runs_a_worker_but_the_design_check() {
    let item = item_id("acme-demo-15");
    let key = crate::domain::probe::PrKey {
        repo: RepoName::new("acme/demo").unwrap(),
        number: 31,
        item: item.clone(),
    };
    let check = Work::DesignCheck {
        item: item.clone(),
        key,
        head: "a".repeat(40),
    };
    assert!(check.runs_a_worker() && !check.held_by_the_guard());
    // Final review M4: a trust write is no Worker's, and the guard holds it all the same.
    let trust = Work::Trust {
        repo: RepoName::new("acme/demo").unwrap(),
        host: None,
    };
    assert!(!trust.runs_a_worker() && trust.held_by_the_guard());
    for work in [
        Work::Dispatch {
            item: item.clone(),
            port: None,
            stored: None,
            orphan: false,
            kind: StartKind::First,
        },
        Work::Tail { item: item.clone() },
        Work::Stop {
            item: item.clone(),
            id: "w1".to_owned(),
            then: None,
        },
    ] {
        assert!(work.runs_a_worker() && work.held_by_the_guard(), "{work:?}");
    }
    let read = Work::Serve {
        repo: RepoName::new("acme/demo").unwrap(),
        host: None,
        parts: Vec::new(),
    };
    assert!(!read.runs_a_worker() && !read.held_by_the_guard());
}

/// An unpark commits nothing itself: the Run settles on it, and a Settled past the gate
/// dispatches the unparked Item. While parked it is not started, and a slot line the
/// dispatch wrote before is cleared.
#[test]
fn an_unpark_past_the_gate_starts_the_item() {
    let (mut state, mut inbox) = past_gate();
    let ask: Question = serde_json::from_value(json!({
        "kind": "confirm", "item": "acme-demo-16", "question": "Split it?",
        "recommended": null, "evidence": "two parts", "options": ["Yes", "No"],
        "draft": null, "askedAt": NOW
    }))
    .unwrap();
    let mut clarify = taken_answer("acme-demo-16-9", &ask, "");
    if let InboxDoc::Answer { clarify: parks, .. } = &mut clarify {
        *parks = true;
    }
    inbox.insert(id("1793534400300-answer-p"), clarify);
    state.questions.insert(qid("acme-demo-16-9"), ask);
    state.items.get_mut(&item_id("acme-demo-16")).unwrap().next = Some(super::support::slot_line());
    let settled = result(START, WorkOutcome::Settled);

    let parked_patch = apply_at(&state, &inbox, &settled).unwrap();
    assert_eq!(dispatches(&parked_patch), ["acme-demo-15"]);
    let parked_state = parked_patch.state.unwrap();
    assert_eq!(parked_state.items[&item_id("acme-demo-16")].next, None);

    let message: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": "acme-demo-16", "text": "Go on.", "attachments": [],
        "at": "2026-11-01T12:30:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400301-message-m"), message);
    let unparked = apply_at(&parked_state, &inbox, &settled).unwrap();
    assert_eq!(dispatches(&unparked), ["acme-demo-16"]);
    assert_eq!(
        apply_at(&unparked.state.unwrap(), &inbox, &settled),
        None,
        "dispatched once"
    );
}

/// A trust Yes and a `--bg` must not race: the Yes writes the entry, and the repository's
/// Items start once `Trusted` says it is written. Since spec §9.1 the card is asked only after
/// a failed automatic write, or found open in an old store (review Focus 5).
#[test]
fn a_trust_yes_dispatches_only_once_the_entry_is_written() {
    let (mut state, mut inbox) = past_gate();
    let trust = crate::domain::repo_asks::trust_question(
        &RepoName::new("acme/demo").unwrap(),
        &crate::domain::HostName::new("local").unwrap(),
        std::path::Path::new("/c/demo"),
        &now(),
    );
    state
        .questions
        .insert(qid("repo-acme-demo-1"), trust.clone());
    let mut yes = taken_answer("repo-acme-demo-1", &trust, "Yes");
    if let InboxDoc::Answer { done_at, .. } = &mut yes {
        *done_at = None;
    }
    let doc = id("1793534400400-answer-t");
    inbox.insert(doc.clone(), yes.clone());

    let taking = in_context(&now(), &[], |ctx| {
        take(&state, &inbox, &doc, &yes, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(
        patch.work,
        vec![Work::Trust {
            repo: RepoName::new("acme/demo").unwrap(),
            // The machine the card names: its Yes writes there (P3 Task 7).
            host: Some(crate::domain::HostName::new("local").unwrap()),
        }],
        "no Worker before the entry is written"
    );
    let after_yes = patch.state.unwrap_or(state);
    inbox.extend(patch.inbox);
    assert_eq!(
        after_yes.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("waits for your answer")
    );

    let written = result(
        START,
        WorkOutcome::Trusted {
            repo: RepoName::new("acme/demo").unwrap(),
            place: None,
            written: Ok(()),
        },
    );
    let patch = apply_at(&after_yes, &inbox, &written).unwrap();
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    // Review Focus 5: the Items an old store's open trust card held start with their claims.
    let claims = patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::Claim { .. }))
        .count();
    assert_eq!(claims, 2, "{:?}", patch.work);
}

#[test]
fn started_writes_the_fills_conflict_way() {
    let (state, inbox) = dispatched_state();

    let patch = apply_at(&state, &inbox, &started("acme-demo-15", false)).unwrap();

    let next = patch.state.unwrap();
    let worker = next.items[&item_id("acme-demo-15")]
        .worker
        .as_ref()
        .unwrap();
    assert_eq!(worker.conflict, Some(ConflictWay::Merge));
}

#[test]
fn an_untrusted_start_asks_trust_again_and_the_item_waits() {
    let (mut state, inbox) = dispatched_state();
    state.workspace.trusted.insert("acme/demo".to_owned());
    let untrusted = worker_result(
        "acme-demo-15",
        WorkerEvent::Untrusted {
            repo: RepoName::new("acme/demo").unwrap(),
            host: crate::domain::HostName::new("local").unwrap(),
            clone: PathBuf::from("/c/demo"),
        },
    );

    let patch = apply_at(&state, &inbox, &untrusted).unwrap();

    assert!(dispatches(&patch).is_empty(), "no --bg before the answer");
    assert_eq!(patch.asked.len(), 1);
    let next = patch.state.unwrap();
    let asked = &next.questions[&patch.asked[0]];
    assert!(crate::domain::repo_asks::is_trust(asked));
    assert_eq!(asked.repo(), Some("acme/demo"));
    assert!(!next.workspace.trusted.contains("acme/demo"));
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.worker, None);
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_ANSWER));
    // A second Item of the repository refused the same way asks no second Question.
    let again = worker_result(
        "acme-demo-16",
        WorkerEvent::Untrusted {
            repo: RepoName::new("acme/demo").unwrap(),
            host: crate::domain::HostName::new("local").unwrap(),
            clone: PathBuf::from("/c/demo"),
        },
    );
    let second = apply_at(&next, &inbox, &again).unwrap();
    assert_eq!(second.asked, Vec::<QuestionId>::new());
}

/// Ruling B13 (user-flow P3: no stored wakes): a probe that saw no change commits nothing;
/// one over a board error clears the error, nothing else.
#[test]
fn a_probe_that_saw_no_change_commits_nothing_but_a_cleared_error() {
    let (mut state, inbox) = waiting();
    let probe = result(START, WorkOutcome::Probed { at: probed() });
    assert_eq!(apply_at(&state, &inbox, &probe), None);

    state.workspace.last_mut().unwrap().board_error = Some("no such view".to_owned());
    let patch = apply_at(&state, &inbox, &probe).unwrap();

    let mut expected = state.clone();
    expected.workspace.last_mut().unwrap().board_error = None;
    assert_eq!(patch.state, Some(expected));
    assert!(patch.work.is_empty() && patch.asked.is_empty() && patch.inbox.is_empty());
}

/// Claim 10: a `-p` call's windows write `workspace.usage`, stamped with the commit's clock;
/// nothing else changes.
#[test]
fn a_print_calls_windows_write_run_agent_at_the_commits_clock() {
    let (state, inbox) = waiting();
    let window = |percent: u64| crate::domain::UsageWindow {
        used_percentage: percent.into(),
        resets_at: probed(),
    };
    let seen = WorkOutcome::Agent {
        model: "opus".to_owned(),
        model_id: "claude-opus-5-5".to_owned(),
        effort: None,
        five_hour: Some(window(42)),
        seven_day: None,
        spent: None,
    };

    let patch = apply_at(&state, &inbox, &result(START, seen)).unwrap();

    let mut expected = state.clone();
    expected.workspace.usage = Some(crate::domain::Usage {
        model: "opus".to_owned(),
        model_id: "claude-opus-5-5".to_owned(),
        effort: None,
        five_hour: Some(window(42)),
        seven_day: None,
        at: now(),
    });
    // Each open batch marks the reading for its report (P3 Task 6).
    expected.workspace.live_mut().unwrap().usage_marks =
        Some(crate::domain::batch_report::UsageMarks {
            five_hour_peak: Some(42),
            ..Default::default()
        });
    // The five hours' reading opens the token budget's span (issue #96).
    expected.workspace.token_budget.read(&window(42));
    assert_eq!(patch.state, Some(expected));
    assert!(patch.work.is_empty() && patch.asked.is_empty() && patch.inbox.is_empty());
}

/// Issue #96: a one-shot call's tokens go to its Item's step and to the token budget's open span,
/// whether its stream named a window or not; a call with no window changes no reading, and a call
/// of an Item that is gone counts nothing.
#[test]
fn a_one_shot_calls_tokens_count_on_its_items_step() {
    use crate::domain::flow_step::BuiltInStep;
    use crate::domain::token_use::Spent;
    let (state, inbox) = waiting();
    let id = item_id("acme-demo-15");
    let window = |percent: u64| crate::domain::UsageWindow {
        used_percentage: percent.into(),
        resets_at: probed(),
    };
    let call = |five_hour, tokens, item: &crate::domain::ItemId| WorkOutcome::Agent {
        model: "opus".to_owned(),
        model_id: "claude-opus-5-5".to_owned(),
        effort: None,
        five_hour,
        seven_day: None,
        spent: Some(Spent {
            item: item.clone(),
            step: BuiltInStep::Plan,
            tokens,
        }),
    };
    // A reading opens the span; a window-less call adds its tokens and moves no reading.
    let opened = apply_at(
        &state,
        &inbox,
        &result(START, call(Some(window(40)), 100, &id)),
    )
    .unwrap();
    let state = opened.state.unwrap();
    let usage = state.workspace.usage.clone();
    let tokens_only = apply_at(&state, &inbox, &result(START, call(None, 900, &id))).unwrap();
    let next = tokens_only.state.unwrap();
    assert_eq!(next.workspace.usage, usage, "no reading moved");
    assert_eq!(
        next.items[&id].tokens.steps.get(&BuiltInStep::Plan),
        Some(&1000)
    );
    assert_eq!(
        next.items[&id].tokens.counted_to, None,
        "no transcript mark moves"
    );
    assert_eq!(tokens_only.events.len(), 0);

    // A rise of 20 points settles the 900 tokens counted since the reading (the first call's 100
    // came before any reading, so they belong to no span): 45 tokens per percent.
    let later = apply_at(
        &next,
        &inbox,
        &result(START, call(Some(window(60)), 0, &id)),
    )
    .unwrap();
    let settled = later.state.unwrap();
    assert_eq!(
        settled.workspace.token_budget.tokens_per_percent(),
        Some(45)
    );

    // An Item that is gone counts nothing and changes nothing.
    let gone = item_id("acme-demo-999");
    assert!(apply_at(&settled, &inbox, &result(START, call(None, 5, &gone))).is_none());
}

/// D7: a changed text rates the Item again; its unanswered rating Question goes, the
/// answered one stays.
#[test]
fn a_changed_text_rates_again_dropping_only_its_unanswered_rating_questions() {
    let (state, mut inbox) = waiting();
    let asked_at = state.questions[&qid("acme-demo-15-1")].asked_at().clone();
    inbox.insert(
        id("1793534400005-answer-a"),
        serde_json::from_value(json!({
            "kind": "answer", "question": "acme-demo-15-1", "questionAskedAt": asked_at,
            "answer": "Name", "attachments": [], "at": "2026-11-01T11:58:00Z",
            "doneAt": "2026-11-01T11:58:01Z", "note": null
        }))
        .unwrap(),
    );
    let mut read = change(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    read.hashes.insert(item_id("acme-demo-15"), hash("h2"));

    let patch = changed(&state, &inbox, read);

    let next = patch.state.unwrap();
    assert!(next.items[&item_id("acme-demo-15")].tier.is_none());
    assert_eq!(ids(&next), ["acme-demo-15-1", "b1-1"]);
    assert_eq!(
        patch.work,
        [rate("acme-demo-15", 15), rate("acme-demo-16", 16)]
    );
}

/// D7: a new Item in the scope is classified and rated.
#[test]
fn a_new_item_in_the_scope_is_added_and_rated() {
    let (mut state, inbox) = waiting();
    state.items.shift_remove(&item_id("acme-demo-16"));

    let patch = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 15), row("acme/demo", 20)]),
    );

    let next = patch.state.unwrap();
    let order: Vec<&str> = next.items.keys().map(ItemId::as_str).collect();
    assert_eq!(order, ["acme-demo-15", "acme-demo-20"]);
    assert_eq!(patch.work, [rate("acme-demo-20", 20)]);
}

/// D7: an Item that left the scope leaves the plan with its Questions: `done` when a
/// linked PR merged, else `skipped`, closed or out of the scope.
#[test]
fn a_gone_item_leaves_the_plan_with_its_questions() {
    let (mut state, inbox) = on_board(
        [15, 16, 17, 18]
            .into_iter()
            .map(|n| row("acme/demo", n))
            .collect(),
    );
    state.questions.insert(
        qid("acme-demo-16-1"),
        crate::domain::carry::examples::question(Some("acme-demo-16")),
    );
    let mut read = change(vec![row("acme/demo", 15)]);
    read.gone = BTreeMap::from([
        (item_id("acme-demo-16"), GoneAs::Done),
        (item_id("acme-demo-17"), GoneAs::Closed),
        (item_id("acme-demo-18"), GoneAs::LeftScope),
    ]);

    let patch = changed(&state, &inbox, read);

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
    assert!(ids(&next).is_empty(), "{:?}", ids(&next));
    assert_eq!(
        patch.work,
        [rate("acme-demo-15", 15)],
        "a gone Item is rated no more"
    );
}

/// A poll's change pays for no rating that failed in this Run: the Item stays blocked
/// with its reason (a rating is paid again only for a changed text or a new Item).
#[test]
fn a_change_does_not_pay_again_for_a_failed_rating() {
    // Its probe line is the same, and the board still reads it as todo.
    let (mut state, inbox) = waiting();
    let failed = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    failed.class = Class::Blocked;
    failed.next = Some("rating failed: the rater timed out".to_owned());

    let patch = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 15), row("acme/demo", 16)]),
    );

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-16")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some("rating failed: the rater timed out")
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
}

/// D4: a No to the trust `confirm` holds for the Run: a change that reads the Item as
/// `todo` again keeps it `blocked` "clone not trusted".
#[test]
fn a_change_keeps_an_item_whose_clone_the_user_did_not_trust() {
    let (mut state, mut inbox) = waiting();
    trust_refused(&mut state, &mut inbox);
    let refused = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    refused.class = Class::Blocked;
    refused.next = Some("clone not trusted".to_owned());

    let patch = changed(
        &state,
        &inbox,
        change(vec![
            row("acme/demo", 15),
            row("acme/demo", 16),
            row("acme/demo", 17),
        ]),
    );

    let next = patch.state.unwrap();
    // The new Item of the repository too (Task 6's review): the No is the Question's
    // answer, not an Item's `next`, and it is not rated.
    for blocked in ["acme-demo-16", "acme-demo-17"] {
        let item = &next.items[&item_id(blocked)];
        assert_eq!(item.class, Class::Blocked, "{blocked}");
        assert_eq!(item.next.as_deref(), Some("clone not trusted"), "{blocked}");
    }
    assert!(
        patch.work.iter().all(
            |work| !matches!(work, Work::Rate { item, .. } if item.as_str() == "acme-demo-17")
        ),
        "{:?}",
        patch.work
    );
}

/// The change writes each On Hold move's line, and asks a held Item whose blockers closed
/// to continue, as the Board commit does.
#[test]
fn a_change_writes_its_hold_lines_and_asks_to_continue_a_held_item() {
    let (state, inbox) = waiting();
    let mut held = row("acme/demo", 16);
    held.class = Class::Blocked;
    held.why = Some(crate::domain::board::HELD_BLOCKERS_CLOSED.to_owned());
    let mut read = change(vec![row("acme/demo", 15), held]);
    read.holds.push(HoldMove {
        item: item_id("acme-demo-15"),
        hold: "On Hold".to_owned(),
        why: "blocked by acme/demo#31".to_owned(),
        outcome: HoldOutcome::Moved,
    });

    let patch = changed(&state, &inbox, read);

    let next = patch.state.unwrap();
    let lines: Vec<&str> = next.items[&item_id("acme-demo-15")]
        .history
        .values()
        .map(String::as_str)
        .collect();
    assert!(
        lines.contains(&"moved to On Hold: blocked by acme/demo#31"),
        "{lines:?}"
    );
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["acme-demo-16-1"]
    );
    assert!(matches!(
        next.questions[&qid("acme-demo-16-1")],
        Question::Confirm { .. }
    ));
}

/// A change keeps what the Run wrote on an Item it does not rate again: its history, and
/// its wait on an open continue confirm, which is not asked twice.
#[test]
fn a_change_keeps_the_history_and_the_wait_of_an_item_it_does_not_rate() {
    let (state, inbox) = begin(&HudState::default(), START);
    let mut held = row("acme/demo", 13);
    held.class = Class::Blocked;
    held.why = Some(crate::domain::board::HELD_BLOCKERS_CLOSED.to_owned());
    let boarded = apply_at(&state, &inbox, &result(START, board(vec![held.clone()])))
        .unwrap()
        .state
        .unwrap();

    let patch = changed(&boarded, &inbox, change(vec![held]));

    let next = patch.state.unwrap();
    let was = &boarded.items[&item_id("acme-demo-13")];
    let now = &next.items[&item_id("acme-demo-13")];
    assert_eq!(now.history, was.history);
    assert_eq!(now.next.as_deref(), Some("waits for your answer"));
    assert_eq!(
        patch.asked,
        Vec::<QuestionId>::new(),
        "the open confirm stays"
    );
    assert_eq!(ids(&next), ["acme-demo-13-1"]);
}

/// Ruling B-T10g: a failed rating is paid again once its probe line changed (its text,
/// its Status): the board's todo stands and it is rated.
#[test]
fn a_failed_rating_is_rated_again_once_its_probe_line_changed() {
    let (state, inbox) = with_a_failed_rating();
    let mut read = change(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    read.changed.insert(item_id("acme-demo-16"));

    let patch = changed(&state, &inbox, read);

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-16")];
    assert_eq!(item.class, Class::Todo);
    assert_ne!(
        item.next.as_deref(),
        Some("rating failed: the rater timed out")
    );
    assert_eq!(patch.work, [rate("acme-demo-16", 16)]);
}

/// Ruling B-T10g: a new Class from the board wins over a failed rating's `blocked`.
#[test]
fn the_boards_new_class_wins_over_a_failed_rating() {
    let (state, inbox) = with_a_failed_rating();
    let mut resumed = row("acme/demo", 16);
    resumed.class = Class::Resume;

    let patch = changed(&state, &inbox, change(vec![row("acme/demo", 15), resumed]));

    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-16")].class, Class::Resume);
}

#[test]
fn a_started_worker_is_filled_in_and_counts_one_start() {
    let (state, inbox) = dispatched_state();

    let patch = apply_at(&state, &inbox, &started("acme-demo-15", false)).unwrap();

    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    let worker = item.worker.as_ref().unwrap();
    assert_eq!(worker.state, WorkerState::Working);
    assert_eq!(worker.id.as_deref(), Some("fake-acme-demo-15"));
    assert_eq!(worker.session_id.as_deref(), Some("session-acme-demo-15"));
    assert_eq!(
        worker.host,
        Some(crate::domain::HostName::new("local").unwrap())
    );
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.next, None);
    assert!(
        item.history
            .values()
            .any(|line| line == "worker gh-15 started")
    );
    assert!(patch.work.is_empty(), "no second start");
}

#[test]
fn an_adopted_row_has_no_way_and_counts_no_start() {
    let (state, inbox) = dispatched_state();

    let patch = apply_at(&state, &inbox, &started("acme-demo-15", true)).unwrap();

    let next = patch.state.unwrap();
    let worker = next.items[&item_id("acme-demo-15")].worker.clone().unwrap();
    assert_eq!(worker.conflict, None);
    assert_eq!(worker.id.as_deref(), Some("fake-acme-demo-15"));
}

/// The controller's ruling (plan line 59): a failed start blocks the Item, so the
/// dispatch after the commit does not start it again at once, and its slot is free.
#[test]
fn a_failed_start_blocks_the_item_and_holds_no_slot() {
    let (state, inbox) = dispatched_state();
    let failed = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "no reviewer".to_owned(),
        },
    );

    let patch = apply_at(&state, &inbox, &failed).unwrap();

    assert!(dispatches(&patch).is_empty(), "not started again");
    let next = patch.state.unwrap();
    let item = &next.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.worker, None);
    assert_eq!(
        item.next.as_deref(),
        Some("worker could not start: no reviewer")
    );
    let lines = item
        .history
        .values()
        .filter(|line| *line == "worker could not start: no reviewer")
        .count();
    assert_eq!(lines, 1);
}

/// D7: a changed Item is classified again; a rating whose text is the same is kept with
/// its Questions, the gate stays, nothing is rated, and the wake moves.
#[test]
fn a_change_classifies_again_and_keeps_a_rating_whose_text_is_the_same() {
    let (state, inbox) = waiting();
    let mut blocked = row("acme/demo", 16);
    blocked.class = Class::Blocked;
    blocked.why = Some("blocked by acme/demo#31".to_owned());
    let mut read = change(vec![row("acme/demo", 15), blocked]);
    read.hashes.insert(item_id("acme-demo-15"), hash("h1"));

    let patch = changed(&state, &inbox, read);

    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")],
        state.items[&item_id("acme-demo-15")]
    );
    assert_eq!(next.items[&item_id("acme-demo-16")].class, Class::Blocked);
    assert_eq!(ids(&next), ["acme-demo-15-1", "acme-demo-15-2", "b1-1"]);
    let run = next.workspace.last().unwrap();
    assert_eq!(
        run.state,
        BatchState::Open,
        "the gate follows at the next Settled"
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
}
