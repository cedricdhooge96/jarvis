use super::*;

// User-flow P3 Task 4a: a batch's start card (board 4.4), its answers and its rows.

/// A batch over acme/demo#15, #16 and #17, all rated with no Question, its Settled not yet in.
fn three_rated() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = on_board(vec![
        row("acme/demo", 15),
        row("acme/demo", 16),
        row("acme/demo", 17),
    ]);
    for (item, hash) in [
        ("acme-demo-15", "h15"),
        ("acme-demo-16", "h16"),
        ("acme-demo-17", "h17"),
    ] {
        let it = state.items.get_mut(&item_id(item)).unwrap();
        *it = rated(it.clone(), "sonnet/high", "standard", Some(hash));
    }
    (state, inbox)
}

/// The card a Settled of [`three_rated`] asks: its id and the state with it.
fn asked() -> (QuestionId, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = three_rated();
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["b1-1"],
        "the card rings once"
    );
    (qid("b1-1"), patch.state.unwrap(), inbox)
}

/// `answer` (with `left_out` and the changed `rows`) to the card `card` of `state`, taken.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    card: &QuestionId,
    answer: &str,
    left_out: &[&str],
    rows: &Value,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, mut doc) = answer_to(state, card, answer);
    if let InboxDoc::Answer {
        left_out: out,
        rows: chosen,
        ..
    } = &mut doc
    {
        *out = left_out.iter().map(|item| item_id(item)).collect();
        *chosen = serde_json::from_value(rows.clone()).unwrap();
    }
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

/// The Tier of each `Work::Dispatch` of `patch`, by its Item, as the start's commit made it.
fn started_on(patch: &Patch) -> Vec<(String, String)> {
    let state = patch.state.as_ref().unwrap();
    dispatches(patch)
        .into_iter()
        .map(|item| {
            let tier = state.items[&item_id(item)]
                .tier
                .map(|tier| tier.to_string())
                .unwrap_or_default();
            (item.to_owned(), tier)
        })
        .collect()
}

/// Board 4.4: a booting batch's Settled asks one `start` card `b1-<k>` with a row per `todo`
/// Item; with two agents at once (its machine's), two rows start now and one waits (Ruling R22).
#[test]
fn a_batch_asks_one_start_card_with_a_row_per_item() {
    super::support::one_place(&HudState::default(), 2);
    let (card, state, _) = asked();
    let Question::Start {
        batch, item, rows, ..
    } = &state.questions[&card]
    else {
        panic!("{:?}", state.questions[&card]);
    };
    assert_eq!(batch.as_ref(), Some(&first_batch()));
    assert_eq!(item, &None);
    assert_eq!(
        rows.iter()
            .map(|row| (row.item.as_str(), row.flow.as_str(), row.starts_now))
            .collect::<Vec<_>>(),
        [
            ("acme-demo-15", "feature", true),
            ("acme-demo-16", "feature", true),
            ("acme-demo-17", "feature", false),
        ]
    );
    assert_eq!(state.questions[&card].text(), "Start these 3 Items?");
    assert_eq!(state.workspace.last().unwrap().state, BatchState::Open);
}

/// Start selected: the HUD sends Start with the rows the user left out; only the kept rows
/// start, and a left-out one stays `todo` with the left-out line.
#[test]
fn start_selected_starts_only_the_kept_rows() {
    let (card, state, inbox) = asked();

    let (patch, _) = answered(
        &state,
        &inbox,
        &card,
        "Start",
        &["acme-demo-15"],
        &json!([]),
    );

    assert_eq!(dispatches(&patch), ["acme-demo-16", "acme-demo-17"]);
    let next = patch.state.unwrap();
    let left = &next.items[&item_id("acme-demo-15")];
    assert_eq!(left.class, Class::Todo);
    assert_eq!(
        left.next.as_deref(),
        Some(crate::domain::start_card::LEFT_OUT)
    );
}

/// Not now starts nothing: the card is answered and goes from the queue, the batch stays open
/// with its Items `todo`, and a later Settled asks no new card (Ruling 4a-1).
#[test]
fn not_now_starts_nothing_and_keeps_the_batch() {
    let (card, state, inbox) = asked();

    let (patch, after) = answered(&state, &inbox, &card, "Not now", &[], &json!([]));

    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    assert_eq!(note_of_any(patch.inbox.values().next().unwrap()), None);
    let next = patch.state.unwrap_or(state);
    assert_eq!(next.workspace.last().unwrap().state, BatchState::Open);
    for item in ["acme-demo-15", "acme-demo-16", "acme-demo-17"] {
        assert_eq!(next.items[&item_id(item)].class, Class::Todo, "{item}");
        assert_eq!(next.items[&item_id(item)].worker, None, "{item}");
    }
    let again = apply_at(&next, &after, &result(START, WorkOutcome::Settled));
    let asked = again
        .as_ref()
        .map(|patch| patch.asked.clone())
        .unwrap_or_default();
    assert_eq!(asked, Vec::<QuestionId>::new(), "no card again");
    let after_settle = again.and_then(|patch| patch.state).unwrap_or(next);
    assert_eq!(
        after_settle
            .questions
            .keys()
            .filter(|id| id.as_str().starts_with("b1-"))
            .count(),
        1,
        "the answered card alone"
    );
}

/// A store of schema 7's open gate (a `confirm` with `items`, answered Yes or No) still
/// answers on its batch: its Yes with `leftOut` starts the kept rows, and a Settled keeps it as
/// it was asked (no `start` card replaces it while it is open).
#[test]
fn an_old_run_gate_still_answers() {
    let (state, inbox) = three_rated();
    let mut state = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    state.questions.insert(
        qid("b1-1"),
        old_gate(&["acme-demo-15", "acme-demo-16", "acme-demo-17"]),
    );
    assert_eq!(
        apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)),
        None,
        "the open old gate is kept"
    );

    let (patch, _) = answered(
        &state,
        &inbox,
        &qid("b1-1"),
        "Yes",
        &["acme-demo-16"],
        &json!([]),
    );

    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-17"]);
}

/// Spec §5.4: past the first Start, a new rated Item of a batch whose rule for new Items is
/// `ask` (the default) waits for a later start card; under `start` it starts with no card.
#[test]
fn new_items_ask_a_later_start_card_or_start() {
    let (card, state, inbox) = asked();
    let (patch, inbox) = answered(
        &state,
        &inbox,
        &card,
        "Start",
        &["acme-demo-16", "acme-demo-17"],
        &json!([]),
    );
    let mut state = patch.state.unwrap();
    state.items.insert(
        item_id("acme-demo-18"),
        rated(
            crate::domain::carry::examples::item("acme/demo", 18, "todo"),
            "sonnet/high",
            "standard",
            Some("h18"),
        ),
    );
    state.items.get_mut(&item_id("acme-demo-18")).unwrap().batch = Some(first_batch());

    let ask = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(
        ask.asked.iter().map(QuestionId::as_str).collect::<Vec<_>>(),
        ["b1-2"]
    );
    assert_eq!(dispatches(&ask), Vec::<&str>::new());
    let later = ask.state.unwrap();
    assert_eq!(
        crate::domain::start_card::listed(&later.questions[&qid("b1-2")]),
        Some(vec![item_id("acme-demo-18")])
    );

    state.workspace.live_mut().unwrap().new_items = crate::domain::workspace::NewItems::Start;
    let start = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(start.asked, Vec::<QuestionId>::new());
    assert_eq!(dispatches(&start), ["acme-demo-18"]);
}

/// m4 (Rulings R16, I5): an old gate's No closes its batch and its Items leave it as a close's
/// do: one the epic's batch lists "in batch" joins that batch, so the epic's card counts it and
/// it is not stuck in a closed batch.
#[test]
fn a_no_frees_the_items_an_epic_in_another_batch_lists() {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 17)]);
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let doc = start_doc(&json!({"type": "list", "refs": ["acme/demo#17", "acme/api#5"]}));
    let Some(Taking::Begins { patch, .. }) = take_at(&state, &id(SECOND), &doc) else {
        panic!("the second batch begins");
    };
    inbox.extend(patch.inbox);
    let booting = patch.state.unwrap();
    let second = BatchId::new("b2").unwrap();
    let boarded = apply_at(
        &booting,
        &inbox,
        &WorkResult {
            batch: second.clone(),
            outcome: board(vec![row("acme/demo", 17), row("acme/api", 5)]),
        },
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(boarded.workspace.batches[&second].elsewhere.len(), 1);
    let mut asked = boarded.clone();
    asked
        .questions
        .insert(qid("b1-1"), old_gate(&["acme-demo-15", "acme-demo-17"]));

    let (no_id, no) = answer_to(&asked, &qid("b1-1"), "No");
    let taking = in_context(&now(), &[], |ctx| {
        let mut docs = inbox.clone();
        docs.insert(no_id.clone(), no.clone());
        take(&asked, &docs, &no_id, &no, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Stops(patch)) = taking else {
        panic!("the old gate's No closes b1: {taking:?}");
    };

    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::ClassifyAgain { item, .. } if item == &item_id("acme-demo-17"))),
        "b2's reader reads it again: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-17")].batch,
        Some(second.clone())
    );
    assert_eq!(
        next.items[&item_id("acme-demo-15")].batch,
        None,
        "-15 is loose"
    );
    assert!(next.workspace.batches[&second].elsewhere.is_empty());
}

/// D14: a row whose model chip the user changed starts on that Tier (its `startOn`, which the
/// dispatch reads first); the other rows start on their rating's.
#[test]
fn a_changed_model_chip_starts_on_that_tier() {
    let (card, state, inbox) = asked();

    let (patch, _) = answered(
        &state,
        &inbox,
        &card,
        "Start",
        &["acme-demo-17"],
        &json!([{"item": "acme-demo-15", "tier": "c3/high", "host": null}]),
    );

    assert_eq!(
        started_on(&patch),
        [
            ("acme-demo-15".to_owned(), "c3/high".to_owned()),
            ("acme-demo-16".to_owned(), "c2/high".to_owned()),
        ]
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-15")]
            .start_on
            .as_ref()
            .and_then(|choice| choice.tier)
            .map(|tier| tier.to_string()),
        Some("c3/high".to_owned())
    );
}

/// D14: a left-out row's changed chip sets nothing; a row the card does not list neither.
#[test]
fn a_left_out_rows_chip_sets_nothing() {
    let (card, state, inbox) = asked();

    let (patch, _) = answered(
        &state,
        &inbox,
        &card,
        "Start",
        &["acme-demo-15"],
        &json!([
            {"item": "acme-demo-15", "tier": "c3/high", "host": null},
            {"item": "acme-demo-99", "tier": "c3/high", "host": null}
        ]),
    );

    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-15")].start_on, None);
    assert!(!next.items.contains_key(&item_id("acme-demo-99")));
}

/// The Board commit of a new batch over acme/demo#1 to #`n`, none rated.
fn boarded_over(n: u32) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = begin(&HudState::default(), START);
    let rows = (1..=n).map(|k| row("acme/demo", k)).collect();
    (
        apply_at(&state, &inbox, &result(START, board(rows))).unwrap(),
        inbox,
    )
}

/// Spec §5.4: a source with more than ten Items to rate asks "Rate these N Items?" first
/// (`b1-rate-<k>`, Rate 10, Rate all or Not now, issue #13) and rates nothing; no start card is
/// asked while it waits; Rate (an old card's answer) rates them all, in waves of 4 (issue #13).
/// Ten Items ask no card: their first wave rates at once.
#[test]
fn a_source_over_ten_items_asks_rate_first() {
    let (ten, _) = boarded_over(10);
    assert_eq!(rates(&ten).len(), 4);
    assert_eq!(ten.asked, Vec::<QuestionId>::new());

    let (patch, inbox) = boarded_over(11);
    assert_eq!(rates(&patch), Vec::<&str>::new(), "no rating before Rate");
    assert_eq!(
        patch
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["b1-rate-1"]
    );
    let state = patch.state.unwrap();
    let card = &state.questions[&qid("b1-rate-1")];
    assert_eq!(card.text(), "Rate these 11 Items?");
    assert_eq!(card.options(), ["Rate 10", "Rate all", "Not now"]);
    assert_eq!(
        crate::domain::batch_view::focus_of_question(&state, &qid("b1-rate-1")),
        Some(crate::domain::batch_view::Focus::Batch(first_batch())),
        "the batch's own card"
    );
    assert_eq!(
        apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)),
        None,
        "no start card while the ratings wait"
    );

    let (rate, _) = answered(&state, &inbox, &qid("b1-rate-1"), "Rate", &[], &json!([]));
    assert_eq!(rates(&rate).len(), 4);
}

/// Issue #12: before any paid call, the rate card says how many of its Items are other people's
/// issues (the board's assignees, the user not among them); with none, it says nothing of them.
/// Issue #13: first, how many Questions they can ask, and what Rate 10 does.
#[test]
fn the_rate_card_counts_other_peoples_items() {
    let (state, inbox) = begin(&HudState::default(), START);
    let rows: Vec<Row> = (1..=11)
        .map(|k| {
            let mut row = row("acme/demo", k);
            if k <= 3 {
                row.others = vec!["ann".to_owned()];
            }
            row
        })
        .collect();
    let patch = apply_at(&state, &inbox, &result(START, board(rows))).unwrap();
    let state = patch.state.unwrap();
    let Question::Confirm { evidence, .. } = &state.questions[&qid("b1-rate-1")] else {
        panic!("no rate card");
    };
    assert_eq!(
        evidence,
        "This can ask up to 44 Questions. Rate 10 rates the first 10 and the next ones as \
         these start. 3 of them are assigned to other people. Each rating is one paid call. Not \
         now closes the batch."
    );

    let (mine, _) = boarded_over(11);
    let mine = mine.state.unwrap();
    let Question::Confirm { evidence, .. } = &mine.questions[&qid("b1-rate-1")] else {
        panic!("no rate card");
    };
    assert_eq!(
        evidence,
        "This can ask up to 44 Questions. Rate 10 rates the first 10 and the next ones as \
         these start. Each rating is one paid call. Not now closes the batch."
    );
}

/// The Board commit of a new batch over acme/demo#1 to #`n`, none rated, the user's taken
/// `settings` doc naming `rate_ask_above`.
fn boarded_over_with(n: u32, rate_ask_above: u16) -> Patch {
    let (state, mut inbox) = begin(&HudState::default(), START);
    inbox.insert(
        InboxId::new("1793353500000-settings-r").unwrap(),
        InboxDoc::Settings {
            usage_rules: None,
            rate_ask_above: Some(rate_ask_above),
            questions_at_once: None,
            keep_worktrees: None,
            agent_hooks: None,
            at: at(NOW),
            done_at: Some(at(NOW)),
            note: None,
        },
    );
    let rows = (1..=n).map(|k| row("acme/demo", k)).collect();
    apply_at(&state, &inbox, &result(START, board(rows))).unwrap()
}

/// Spec §5.4, "the number is a setting" (final review I2): the user's `rateAskAbove` moves the
/// rate card's threshold. At 20, eleven Items ask no card (their first wave of 4 rates at once,
/// issue #13); at 3, four ask first.
#[test]
fn the_rate_cards_threshold_is_the_users_setting() {
    let eleven = boarded_over_with(11, 20);
    assert_eq!(rates(&eleven).len(), 4);
    assert_eq!(eleven.asked, Vec::<QuestionId>::new());

    let four = boarded_over_with(4, 3);
    assert_eq!(rates(&four), Vec::<&str>::new(), "no rating before Rate");
    let state = four.state.unwrap();
    assert_eq!(
        state.questions[&qid("b1-rate-1")].text(),
        "Rate these 4 Items?"
    );
}

/// Spec §5.4: the rate card's Not now closes the batch; its Items leave it (Ruling R16).
#[test]
fn the_rate_cards_not_now_closes_the_batch() {
    let (patch, inbox) = boarded_over(11);
    let state = patch.state.unwrap();
    let (doc_id, doc) = answer_to(&state, &qid("b1-rate-1"), "Not now");
    let taking = in_context(&now(), &[], |ctx| {
        let mut docs = inbox.clone();
        docs.insert(doc_id.clone(), doc.clone());
        take(&state, &docs, &doc_id, &doc, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Stops(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::answers::RATE_NOT_NOW)
    );
    assert_eq!(rates(&patch), Vec::<&str>::new());
    let closed = patch.state.unwrap();
    assert_eq!(closed.workspace.last().unwrap().state, BatchState::Closed);
    assert_eq!(
        closed.items[&item_id("acme-demo-1")].batch,
        Some(first_batch()),
        "an Item it never rated stays in the closed batch: no group rates it"
    );
    assert!(
        !crate::domain::batch_view::foci(&closed)
            .contains(&crate::domain::batch_view::Focus::Loose),
        "nothing is loose"
    );
}

/// The loose group asks no rate card, however many Items it rates.
#[test]
fn the_loose_group_asks_no_rate_card() {
    let mut state = HudState::default();
    let rows: Vec<Row> = (1..=11).map(|k| row("acme/demo", k)).collect();
    for row in &rows {
        let mut item = crate::domain::carry::examples::item("acme/demo", row.n, "todo");
        item.source = crate::domain::carry::FROM_THE_HUD.to_owned();
        state.items.insert(row.id.clone(), item);
    }
    state.workspace.loose_began_at = Some(0);
    let view = crate::domain::batch_view::view(&state, &crate::domain::batch_view::Focus::Loose);
    let mut asking = view.clone();
    let items: Vec<ItemId> = rows.iter().map(|row| row.id.clone()).collect();
    assert_eq!(
        crate::domain::start_card::ask_rate(&mut asking, &BTreeMap::new(), &items, &now()),
        None
    );
    assert_eq!(asking, view);
}

// User-flow P3 Task 4b: loose work's start card (D5), the held Items (R12, R33), `startAgain`
// (R31) and no empty card.

/// The loose group's task.
fn loose(outcome: WorkOutcome) -> WorkResult {
    WorkResult {
        batch: BatchId::loose(),
        outcome,
    }
}

/// A batch over acme/demo#15 and the loose Item acme-demo-40 an Add work with "Hold for my Yes"
/// made, rated; the loose group's Settled asked its card. That card's id and the state.
fn held_40() -> (QuestionId, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let state = super::batches::loose_40(&state, &mut inbox, true);
    let settled = apply_at(&state, &inbox, &loose(WorkOutcome::Settled)).unwrap();
    assert_eq!(
        dispatches(&settled),
        Vec::<&str>::new(),
        "no start before the Yes"
    );
    assert_eq!(
        settled
            .asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["acme-demo-40-start-1"],
        "the card rings once"
    );
    (qid("acme-demo-40-start-1"), settled.state.unwrap(), inbox)
}

/// D5: a loose Item with "Hold for my Yes" asks `<item>-start-<k>` once rated, one row (board
/// 4.4's), no batch; its Start starts it with the row's chosen Tier and clears the hold (R33).
#[test]
fn a_held_loose_item_asks_a_one_row_card() {
    let (card, state, inbox) = held_40();
    let Question::Start {
        batch, item, rows, ..
    } = &state.questions[&card]
    else {
        panic!("{:?}", state.questions[&card]);
    };
    assert_eq!(batch, &None);
    assert_eq!(item.as_ref(), Some(&item_id("acme-demo-40")));
    assert_eq!(
        rows.iter()
            .map(|row| (row.item.as_str(), row.flow.as_str(), row.starts_now))
            .collect::<Vec<_>>(),
        [("acme-demo-40", "feature", true)]
    );
    let held = &state.items[&item_id("acme-demo-40")];
    assert_eq!(
        held.next.as_deref(),
        Some(crate::domain::start_card::WAITS_FOR_YOUR_YES)
    );
    // A later Settled keeps the one card.
    let again = apply_at(&state, &inbox, &loose(WorkOutcome::Settled));
    assert_eq!(
        again.map(|patch| patch.asked).unwrap_or_default(),
        Vec::<QuestionId>::new()
    );

    let (patch, _) = answered(
        &state,
        &inbox,
        &card,
        "Start",
        &[],
        &json!([{"item": "acme-demo-40", "tier": "c3/high", "host": null}]),
    );

    assert_eq!(note_of_any(patch.inbox.values().next().unwrap()), None);
    assert_eq!(
        started_on(&patch),
        [("acme-demo-40".to_owned(), "c3/high".to_owned())]
    );
    let started = &patch.state.unwrap().items[&item_id("acme-demo-40")];
    assert!(!started.held_for_yes, "the Yes clears the hold");
}

/// D5: Not now starts nothing; the Item stays loose and held, and no card is asked again.
#[test]
fn a_loose_cards_not_now_keeps_the_item_held() {
    let (card, state, inbox) = held_40();

    let (patch, after) = answered(&state, &inbox, &card, "Not now", &[], &json!([]));

    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let next = patch.state.unwrap_or(state);
    let item = &next.items[&item_id("acme-demo-40")];
    assert!(item.held_for_yes);
    assert_eq!(item.batch, None);
    let again = apply_at(&next, &after, &loose(WorkOutcome::Settled));
    assert_eq!(
        again
            .as_ref()
            .map(|patch| patch.asked.clone())
            .unwrap_or_default(),
        Vec::<QuestionId>::new(),
        "no card again"
    );
    assert_eq!(
        again.as_ref().map(dispatches).unwrap_or_default(),
        Vec::<&str>::new()
    );
}

/// Ruling R35: a held loose Item whose card was answered Not now is asked again by a `retry` of
/// that Item (the Item panel's Retry): a new card under a new id, that rings; nothing starts.
#[test]
fn a_retry_asks_a_loose_card_answered_not_now_again() {
    let (card, state, inbox) = held_40();
    let (patch, after) = answered(&state, &inbox, &card, "Not now", &[], &json!([]));
    let declined = patch.state.unwrap_or(state);
    let (doc_id, retry) = command("retry", Some("acme-demo-40"));

    let again = taken_patch(&declined, &after, &doc_id, &retry);

    assert_eq!(again.asked, [qid("acme-demo-40-start-2")]);
    assert_eq!(dispatches(&again), Vec::<&str>::new());
    let next = again.state.unwrap();
    let Question::Start { rows, batch, .. } = &next.questions[&qid("acme-demo-40-start-2")] else {
        panic!("a start card");
    };
    assert_eq!(*batch, None);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].item, item_id("acme-demo-40"));
    assert!(next.items[&item_id("acme-demo-40")].held_for_yes);
}

/// Ruling R35: a `retry` of a held loose Item whose card is still open asks no second card.
#[test]
fn a_retry_of_a_held_loose_item_with_an_open_card_asks_no_second() {
    let (_, state, inbox) = held_40();
    let (doc_id, retry) = command("retry", Some("acme-demo-40"));

    let again = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(again.asked, Vec::<QuestionId>::new());
    assert_eq!(dispatches(&again), Vec::<&str>::new());
    assert_eq!(
        note_of_any(again.inbox.values().next().unwrap()),
        Some(crate::domain::start_card::WAITS_FOR_YOUR_YES)
    );
}

/// Other text asks the card again under a new id; the open one goes.
#[test]
fn a_loose_cards_other_answer_asks_it_again() {
    let (card, state, inbox) = held_40();

    let (patch, after) = answered(&state, &inbox, &card, "maybe", &[], &json!([]));

    assert_eq!(
        note_of_any(patch.inbox.values().next().unwrap()),
        Some(crate::domain::answers::ANSWER_START_OR_NOT_NOW)
    );
    assert_eq!(patch.asked, [qid("acme-demo-40-start-2")]);
    let next = patch.state.unwrap();
    let settled = apply_at(&next, &after, &loose(WorkOutcome::Settled));
    let next = settled.and_then(|patch| patch.state).unwrap_or(next);
    let open: Vec<&str> = next
        .questions
        .keys()
        .map(QuestionId::as_str)
        .filter(|id| id.starts_with("acme-demo-40-start-"))
        .collect();
    assert_eq!(open, ["acme-demo-40-start-2"]);
}

/// A loose card's row is refused as a batch card's is (D14): a model outside the bounds.
#[test]
fn a_loose_cards_row_outside_the_bounds_is_refused() {
    let (card, state, inbox) = held_40();
    let (_, mut doc) = answer_to(&state, &card, "Start");
    if let InboxDoc::Answer { rows, .. } = &mut doc {
        *rows = serde_json::from_value(
            json!([{"item": "acme-demo-40", "tier": "c4/high", "host": null}]),
        )
        .unwrap();
    }
    let refusal = crate::domain::start_card::rows_refusal(&state, &inbox, &[], &doc);
    assert!(
        refusal
            .as_deref()
            .is_some_and(|why| why.starts_with("acme-demo-40: c4/high is outside")),
        "{refusal:?}"
    );
}

/// R12, R33: a close leaves an unstarted Item loose and held; the close's own commit asks its
/// loose card (no Settled of the loose group follows a close).
#[test]
fn a_closed_batchs_unstarted_item_asks_its_loose_card() {
    let (card, state, inbox) = asked();
    let (patch, inbox) = answered(&state, &inbox, &card, "Not now", &[], &json!([]));
    let state = patch.state.unwrap_or(state);
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let closed = taken_patch(&state, &inbox, &id("1793534400600-batchSettings-c"), &close);

    let mut asked: Vec<&str> = closed.asked.iter().map(QuestionId::as_str).collect();
    asked.sort_unstable();
    assert_eq!(
        asked,
        [
            "acme-demo-15-start-1",
            "acme-demo-16-start-1",
            "acme-demo-17-start-1"
        ]
    );
    assert_eq!(dispatches(&closed), Vec::<&str>::new());
    let next = closed.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16", "acme-demo-17"] {
        assert!(next.items[&item_id(item)].held_for_yes, "{item}");
    }
}

/// A `batchSettings` doc's note.
fn settings_note(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::BatchSettings { note, .. } => note.as_deref(),
        _ => Some("not a batchSettings doc"),
    }
}

/// A `batchSettings` doc with `startAgain` for batch b1, as the HUD sends it.
fn start_again_doc() -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": false, "startAgain": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap()
}

/// R31: after a Not now, `startAgain` asks the batch's card again over its current rows; before
/// any Not now it asks nothing and says so.
#[test]
fn start_again_asks_the_card_again_after_not_now() {
    let (card, state, inbox) = asked();
    let early = taken_patch(
        &state,
        &inbox,
        &id("1793534400500-batchSettings-a"),
        &start_again_doc(),
    );
    assert_eq!(early.asked, Vec::<QuestionId>::new());
    assert_eq!(
        early.inbox.values().next().and_then(settings_note),
        Some(crate::domain::rules::views::NOT_DECLINED)
    );

    let (patch, inbox) = answered(&state, &inbox, &card, "Not now", &[], &json!([]));
    let mut state = patch.state.unwrap_or(state);
    // acme-demo-17 is done since: the new card lists the current rows.
    state.items.get_mut(&item_id("acme-demo-17")).unwrap().class = Class::Done;

    let again = taken_patch(
        &state,
        &inbox,
        &id("1793534400600-batchSettings-b"),
        &start_again_doc(),
    );

    assert_eq!(again.asked, [qid("b1-2")]);
    assert_eq!(again.inbox.values().next().and_then(settings_note), None);
    let next = again.state.unwrap();
    let Question::Start { rows, .. } = &next.questions[&qid("b1-2")] else {
        panic!("{:?}", next.questions.get(&qid("b1-2")));
    };
    assert_eq!(
        rows.iter()
            .map(|row| (row.item.as_str(), row.starts_now))
            .collect::<Vec<_>>(),
        [("acme-demo-15", true), ("acme-demo-16", true)],
        "its rows' live facts follow at the commit"
    );
    let (patch, _) = answered(&next, &inbox, &qid("b1-2"), "Start", &[], &json!([]));
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
}

/// No empty start card: a batch with no row to start asks none, and a later new Item asks one
/// as usual.
#[test]
fn a_batch_with_nothing_to_start_asks_no_card() {
    let (mut state, inbox) = three_rated();
    // A growing source (an epic whose Items all merged is done, P3 Task 6), so a new Item comes.
    state.workspace.live_mut().unwrap().source =
        serde_json::from_value(json!({"type": "iteration", "project": "acme/7"})).unwrap();
    for item in ["acme-demo-15", "acme-demo-16", "acme-demo-17"] {
        state.items.get_mut(&item_id(item)).unwrap().class = Class::Done;
    }
    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(settled.asked, Vec::<QuestionId>::new());
    let mut next = settled.state.unwrap();
    assert!(
        !next
            .questions
            .keys()
            .any(|id| id.as_str().starts_with("b1-")),
        "no card"
    );
    assert_eq!(next.workspace.last().unwrap().state, BatchState::Open);

    let mut new = next.items[&item_id("acme-demo-15")].clone();
    new.class = Class::Todo;
    new.n = crate::domain::item::ItemNumber::Int(18);
    new.title = "A new one".to_owned();
    next.items.insert(item_id("acme-demo-18"), new);
    let later = apply_at(&next, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(later.asked, [qid("b1-1")]);
}

/// Ruling R37: a batch whose only Item is a hand-moved In Progress card (`resume`) asks a card
/// with that one row, and its Start admits it. No card is empty. (The dispatch starts only
/// `todo` Items: a `resume` one starts on a message's branch start or a `retry`, as before.)
#[test]
fn a_batch_of_one_resume_item_asks_a_card_with_its_row() {
    let (mut state, inbox) = three_rated();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().class = Class::Resume;
    for item in ["acme-demo-16", "acme-demo-17"] {
        state.items.get_mut(&item_id(item)).unwrap().class = Class::Done;
    }

    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(settled.asked, [qid("b1-1")]);
    let state = settled.state.unwrap();
    let Question::Start { rows, .. } = &state.questions[&qid("b1-1")] else {
        panic!("a start card");
    };
    assert_eq!(
        rows.iter()
            .map(|row| (row.item.as_str(), row.resumes, row.starts_now))
            .collect::<Vec<_>>(),
        [("acme-demo-15", true, false)],
        "its Start lets it go on and starts no Worker"
    );
    assert_eq!(state.questions[&qid("b1-1")].text(), "Start this Item?");
    let (patch, after) = answered(&state, &inbox, &qid("b1-1"), "Start", &[], &json!([]));
    let next = patch.state.unwrap_or(state);
    assert!(crate::domain::start_card::admits(
        &next,
        &after,
        &item_id("acme-demo-15")
    ));
}

/// Ruling R37: a Start starts only the rows its card named: a `resume` Item left out stays out,
/// as a `todo` one does.
#[test]
fn a_start_starts_only_the_named_rows_a_resume_one_too() {
    let (mut state, inbox) = three_rated();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().class = Class::Resume;
    state.items.get_mut(&item_id("acme-demo-17")).unwrap().class = Class::Done;
    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let state = settled.state.unwrap();

    let (patch, after) = answered(
        &state,
        &inbox,
        &qid("b1-1"),
        "Start",
        &["acme-demo-15"],
        &json!([]),
    );

    assert_eq!(dispatches(&patch), ["acme-demo-16"]);
    let next = patch.state.unwrap();
    let again = apply_at(&next, &after, &result(START, WorkOutcome::Settled));
    assert_eq!(
        again.as_ref().map(dispatches).unwrap_or_default(),
        Vec::<&str>::new(),
        "the left-out resume Item never starts"
    );
    assert_eq!(
        crate::domain::start_card::admission(&next, &after, &item_id("acme-demo-15")),
        crate::domain::start_card::Admission::LeftOut
    );
}

/// Ruling R37: an umbrella starts no Worker: a batch of an umbrella alone asks no card, and
/// the umbrella is admitted.
#[test]
fn an_umbrella_alone_asks_no_card() {
    let (mut state, inbox) = three_rated();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().class = Class::Umbrella;
    for item in ["acme-demo-16", "acme-demo-17"] {
        state.items.get_mut(&item_id(item)).unwrap().class = Class::Done;
    }

    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(settled.asked, Vec::<QuestionId>::new());
    let next = settled.state.unwrap();
    assert!(
        !next
            .questions
            .keys()
            .any(|id| id.as_str().starts_with("b1-")),
        "no card"
    );
    assert!(crate::domain::start_card::admits(
        &next,
        &inbox,
        &item_id("acme-demo-15")
    ));
}

/// Ruling R37: a `todo` row starts a Worker (`resumes` false); a `resume` Item whose Worker
/// already runs has no row (as on a later card).
#[test]
fn a_resume_item_with_a_live_worker_has_no_row() {
    let (mut state, inbox) = three_rated();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Resume;
    it.worker = Some(Worker::new(WorkerState::Working, Some(5174)));
    state.items.get_mut(&item_id("acme-demo-17")).unwrap().class = Class::Done;

    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    let state = settled.state.unwrap();
    let Question::Start { rows, .. } = &state.questions[&qid("b1-1")] else {
        panic!("a start card");
    };
    assert_eq!(
        rows.iter()
            .map(|row| (row.item.as_str(), row.resumes))
            .collect::<Vec<_>>(),
        [("acme-demo-16", false)]
    );
}
