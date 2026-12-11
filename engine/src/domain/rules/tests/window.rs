//! Task 6e (spec §8.7): the usage window rule before each `--bg` start: its probe, its card and
//! the card's answers, the hold until the reset and its wake, `retry`, the one card with the
//! ceiling card, and the write guard. User-flow P3 Task 7 (D16): the user's usage rules set
//! where it asks (`askAbove`, every start) and where starts wait with no card (`holdAbove`).

use super::*;
use crate::domain::dispatch::{WAITS_FOR_THE_WINDOW_CARD, WindowFacts};
use crate::domain::routing::{self, HeldBy, RoutingEvent};
use crate::domain::rules::in_context_windowed;
use crate::domain::workspace::UsageWindow;

/// [`past_gate`] with acme-demo-15 rated `tier` (acme-demo-16 stays `c2/high`) and the reading
/// of the week at `seven_day` percent, read now.
fn past_gate_at(tier: &str, seven_day: u64) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    *item = rated(item.clone(), tier, "standard", Some("h1"));
    (with_reading(state, Some(10), Some(seven_day), NOW), inbox)
}

/// The Settled of `state` with the window rule on, its probe's memory `facts`.
fn settled(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, facts: &WindowFacts) -> Patch {
    let settled = result(START, WorkOutcome::Settled);
    in_context_windowed(&now(), false, facts, |ctx| {
        apply(state, inbox, &settled, ctx)
    })
    .unwrap()
}

/// `result` applied with the window rule on.
fn applied(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: WorkOutcome,
    facts: &WindowFacts,
) -> Patch {
    let landed = result(START, outcome);
    in_context_windowed(&now(), false, facts, |ctx| {
        apply(state, inbox, &landed, ctx)
    })
    .unwrap()
}

/// The answer `text` to `qid` in `state`, taken with the window rule on.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    text: &str,
    facts: &WindowFacts,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = answer_to(state, qid, text);
    let patch = taken_windowed(state, inbox, &doc_id, &doc, facts);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id, doc);
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

/// The Items `patch` starts: each dispatch, after a stop or alone.
fn starts(patch: &Patch) -> Vec<&str> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, .. } => Some(item.as_str()),
            Work::Stop {
                then: Some(then), ..
            } => match then.as_ref() {
                Work::Dispatch { item, .. } => Some(item.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn next_of<'a>(state: &'a HudState, item: &str) -> Option<&'a str> {
    state.items[&item_id(item)].next.as_deref()
}

fn window_cards(patch: &Patch) -> Vec<&str> {
    patch
        .asked
        .iter()
        .map(QuestionId::as_str)
        .filter(|id| id.starts_with("usage-"))
        .collect()
}

fn question_text(state: &HudState, qid: &str) -> String {
    match &state.questions[&QuestionId::new(qid).unwrap()] {
        Question::Confirm { question, .. } | Question::Choice { question, .. } => question.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_c3_start_at_81_percent_asks_it() {
    let (state, inbox) = past_gate_at("c3/medium", 81);

    let patch = settled(&state, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(
        window_cards(&patch),
        ["usage-acme-demo-15-1", "usage-acme-demo-16-1"]
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next_of(&next, "acme-demo-15"),
        Some(WAITS_FOR_THE_WINDOW_CARD)
    );
    assert_eq!(
        question_text(&next, "usage-acme-demo-15-1"),
        "The week is at 81 %. Start #15 on opus/medium anyway?"
    );
    assert!(
        patch.events.iter().any(|line| matches!(
            line.event,
            RoutingEvent::Card {
                card: routing::CardKind::Window,
                answer: None,
                ..
            }
        )),
        "{:?}",
        patch.events
    );
}

/// `inbox` with a `settings` doc taken: the usage rules `ask_above` and `hold_above` (D16), the
/// new-work rule off (issue #96: these tests are about the other two).
fn with_rules(
    mut inbox: BTreeMap<InboxId, InboxDoc>,
    ask_above: Option<u8>,
    hold_above: Option<u8>,
) -> BTreeMap<InboxId, InboxDoc> {
    inbox.insert(
        InboxId::new("1793353560000-settings-ab12").unwrap(),
        InboxDoc::Settings {
            usage_rules: Some(crate::domain::inbox::UsageRules {
                ask_above,
                hold_above,
                hold_new_above: None,
            }),
            rate_ask_above: None,
            questions_at_once: None,
            keep_worktrees: None,
            agent_hooks: None,
            at: at(NOW),
            done_at: Some(at(NOW)),
            note: None,
        },
    );
    inbox
}

/// D16: above `askAbove` of the week every start asks the Usage card, whatever its cell (the
/// old bands asked only `c3` and `c4` there); below it every start goes.
#[test]
fn above_ask_every_start_asks_the_usage_card() {
    let (state, inbox) = past_gate_at("c1/medium", 81);

    let patch = settled(&state, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(
        window_cards(&patch),
        ["usage-acme-demo-15-1", "usage-acme-demo-16-1"]
    );
    assert_eq!(
        question_text(&patch.state.unwrap(), "usage-acme-demo-16-1"),
        "The week is at 81 %. Start #16 on sonnet/high anyway?"
    );

    let (state, inbox) = past_gate_at("c1/medium", 80);
    let below = settled(&state, &inbox, &WindowFacts::default());
    assert_eq!(dispatches(&below), ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(window_cards(&below), [] as [&str; 0]);

    // A threshold the user set binds in its place.
    let (state, inbox) = past_gate_at("c1/medium", 61);
    let lower = settled(
        &state,
        &with_rules(inbox, Some(60), Some(95)),
        &WindowFacts::default(),
    );
    assert_eq!(
        window_cards(&lower),
        ["usage-acme-demo-15-1", "usage-acme-demo-16-1"]
    );
}

/// D16: above `holdAbove` of either window starts wait with "usage above <t> %: starts wait" and
/// no card, and wake at the reset of the window that holds them (fix round 1, M5: inside a
/// window the usage only rises, so no probe every 15 minutes).
#[test]
fn above_hold_starts_wait_without_a_card() {
    let (state, inbox) = past_gate_at("c1/medium", 96);

    let patch = settled(&state, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(window_cards(&patch), [] as [&str; 0]);
    let wakes: Vec<&Work> = patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::WakeAt { .. }))
        .collect();
    assert_eq!(
        wakes,
        [&Work::WakeAt { at: at(RESETS) }],
        "the week's reset only"
    );
    let next = patch.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(
            next_of(&next, item),
            Some("usage above 95 %: starts wait"),
            "{item}"
        );
    }

    // The five hours hold too, at the threshold the user set.
    let (state, inbox) = past_gate_at("c1/medium", 10);
    let state = with_reading(state, Some(91), Some(10), NOW);
    let five = settled(
        &state,
        &with_rules(inbox, Some(80), Some(90)),
        &WindowFacts::default(),
    );
    assert!(dispatches(&five).is_empty(), "{:?}", five.work);
    assert_eq!(window_cards(&five), [] as [&str; 0]);
    assert_eq!(
        next_of(five.state.as_ref().unwrap(), "acme-demo-15"),
        Some("usage above 90 %: starts wait")
    );
}

/// D16: a rule set to null is off: with the ask rule off a week at 90 % asks no card; with both
/// off a full week starts, and no probe reads a usage nothing reads.
#[test]
fn a_rule_set_to_null_is_off() {
    let (state, inbox) = past_gate_at("c3/medium", 90);
    let no_ask = settled(
        &state,
        &with_rules(inbox, None, Some(95)),
        &WindowFacts::default(),
    );
    assert_eq!(dispatches(&no_ask), ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(window_cards(&no_ask), [] as [&str; 0]);

    let (state, inbox) = past_gate_at("c3/medium", 99);
    let off = settled(
        &state,
        &with_rules(inbox.clone(), None, None),
        &WindowFacts::default(),
    );
    assert_eq!(dispatches(&off), ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(window_cards(&off), [] as [&str; 0]);

    let (mut unread, _) = past_gate_at("c3/medium", 10);
    unread.workspace.usage = None;
    let off = settled(
        &unread,
        &with_rules(inbox, None, None),
        &WindowFacts::default(),
    );
    assert_eq!(dispatches(&off), ["acme-demo-15", "acme-demo-16"]);
    assert!(
        !off.work
            .iter()
            .any(|work| matches!(work, Work::ReadWindows { .. })),
        "{:?}",
        off.work
    );
}

/// The card is asked once: a later commit while it is open asks no second.
#[test]
fn the_window_card_is_asked_once() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let first = settled(&state, &inbox, &WindowFacts::default());
    assert_eq!(
        window_cards(&first),
        ["usage-acme-demo-15-1", "usage-acme-demo-16-1"]
    );
    let state = first.state.unwrap();

    let settle = result(START, WorkOutcome::Settled);
    let again = in_context_windowed(&now(), false, &WindowFacts::default(), |ctx| {
        apply(&state, &inbox, &settle, ctx)
    });

    assert!(
        again
            .as_ref()
            .is_none_or(|again| window_cards(again).is_empty()),
        "{again:?}"
    );
}

/// Review I2 of Task 7b: a Usage card asked at 85 % goes, unannounced, once the week passes the
/// hold rule's 95 %: the Item waits on the hold, and a Yes to the old card could start nothing.
#[test]
fn the_hold_rule_takes_an_open_usage_card_away() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let asked = settled(&state, &inbox, &WindowFacts::default())
        .state
        .unwrap();
    assert!(
        asked
            .questions
            .contains_key(&QuestionId::new("usage-acme-demo-15-1").unwrap())
    );
    let risen = with_reading(asked, Some(10), Some(96), NOW);

    let patch = settled(&risen, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let next = patch.state.unwrap();
    assert!(
        !next
            .questions
            .keys()
            .any(|id| id.as_str().starts_with("usage-")),
        "{:?}",
        next.questions.keys()
    );
    assert_eq!(
        next_of(&next, "acme-demo-15"),
        Some("usage above 95 %: starts wait")
    );
}

/// D16 ("hold all starts above"), review I2 of Task 7b: a Yes sent before the hold took the card
/// away passes the ask rule only: while the week is above 95 % the start stays held, its Yes kept
/// (`Route::window_passed`); once the week is back under the hold it starts with no new card.
#[test]
fn the_hold_binds_after_a_yes() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let facts = WindowFacts::default();
    let asked = settled(&state, &inbox, &facts).state.unwrap();
    let risen = with_reading(asked, Some(10), Some(96), NOW);
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();

    let (yes, inbox) = answered(&risen, &inbox, &qid, "Yes", &facts);

    assert!(dispatches(&yes).is_empty(), "{:?}", yes.work);
    let held = yes.state.unwrap();
    assert_eq!(
        next_of(&held, "acme-demo-15"),
        Some("usage above 95 %: starts wait")
    );
    let route = held.items[&item_id("acme-demo-15")].route.as_ref().unwrap();
    assert!(route.window_passed(), "the Yes is kept");

    let fallen = with_reading(held, Some(10), Some(85), NOW);
    let later = settled(&fallen, &inbox, &facts);
    assert!(
        dispatches(&later).contains(&"acme-demo-15"),
        "{:?}",
        later.work
    );
    assert!(
        !window_cards(&later).contains(&"usage-acme-demo-15-2"),
        "{:?}",
        later.asked
    );
}

#[test]
fn yes_lets_that_start_through_once() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let facts = WindowFacts::default();
    let asked = settled(&state, &inbox, &facts);
    let state = asked.state.unwrap();
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();

    let (yes, _) = answered(&state, &inbox, &qid, "Yes", &facts);

    assert_eq!(dispatches(&yes), ["acme-demo-15"]);
    let next = yes.state.unwrap();
    let route = next.items[&item_id("acme-demo-15")].route.as_ref().unwrap();
    assert!(!route.window_passed(), "spent by its start");
    assert!(yes.events.iter().any(|line| matches!(
        line.event,
        RoutingEvent::Card {
            card: routing::CardKind::Window,
            answer: Some(routing::CardAnswer::Yes),
            ..
        }
    )));
}

#[test]
fn no_holds_the_item_until_the_reset_and_the_timer_wakes_it() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let facts = WindowFacts::default();
    let state = settled(&state, &inbox, &facts).state.unwrap();
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();

    let (no, inbox) = answered(&state, &inbox, &qid, "No, wait for the reset", &facts);

    assert!(dispatches(&no).is_empty(), "{:?}", no.work);
    assert!(
        no.work.contains(&Work::WakeAt { at: at(RESETS) }),
        "{:?}",
        no.work
    );
    let held = no.state.unwrap();
    assert_eq!(
        next_of(&held, "acme-demo-15"),
        Some("waits for the usage window (resets 2026-11-05 09:00)")
    );
    // Still held at the next commit, with no second card.
    let settle = result(START, WorkOutcome::Settled);
    let again = in_context_windowed(&now(), false, &facts, |ctx| {
        apply(&held, &inbox, &settle, ctx)
    });
    assert!(
        again
            .as_ref()
            .is_none_or(|again| dispatches(again).is_empty() && window_cards(again).is_empty()),
        "{again:?}"
    );
    // The wake past the reset: the rule applies afresh (the week's reading reset with it, so
    // the start waits for a probe).
    let later = Timestamp::from_epoch_millis(at(RESETS).epoch_millis() + 60_000);
    let woke = in_context_windowed(&later, false, &facts, |ctx| {
        apply(&held, &inbox, &result(START, WorkOutcome::WindowWake), ctx)
    })
    .unwrap();
    assert_eq!(
        next_of(woke.state.as_ref().unwrap(), "acme-demo-15"),
        Some(routing::READS_THE_WINDOW)
    );
    assert!(
        woke.work
            .iter()
            .any(|work| matches!(work, Work::ReadWindows { .. })),
        "{:?}",
        woke.work
    );
}

#[test]
fn other_text_is_asked_again() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let facts = WindowFacts::default();
    let state = settled(&state, &inbox, &facts).state.unwrap();
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();

    let (other, _) = answered(&state, &inbox, &qid, "maybe later", &facts);

    assert_eq!(window_cards(&other), ["usage-acme-demo-15-2"]);
    assert_eq!(dispatches(&other), [] as [&str; 0]);
}

/// The card as an engine before board 5.13 asked it: "85%", the options Yes and No, no
/// `window`. Its "No" still holds the Item.
fn as_an_old_card(state: &mut HudState, qid: &QuestionId) {
    let Some(Question::Confirm {
        question,
        options,
        window,
        ..
    }) = state.questions.get_mut(qid)
    else {
        panic!("a window card");
    };
    *question = question.replace(" %.", "%.");
    *options = vec!["Yes".to_owned(), "No".to_owned()];
    *window = None;
}

#[test]
fn retry_after_a_no_asks_the_rule_afresh() {
    let (state, inbox) = past_gate_at("c3/medium", 85);
    let facts = WindowFacts::default();
    let mut state = settled(&state, &inbox, &facts).state.unwrap();
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();
    as_an_old_card(&mut state, &qid);
    let (no, inbox) = answered(&state, &inbox, &qid, "No", &facts);
    // The week has gone down since.
    let held = with_reading(no.state.unwrap(), Some(10), Some(50), NOW);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), retry.clone());

    let taking = in_context_windowed(&now(), false, &facts, |ctx| {
        take(&held, &docs, &doc_id, &retry, ctx, BoardCommit::Landed)
    });

    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}")
    };
    // acme-demo-16 waited on its own card at 85 % and starts too.
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    let route = patch.state.unwrap().items[&item_id("acme-demo-15")]
        .route
        .clone()
        .unwrap();
    assert_eq!(route.window_held_until(), None);
}

#[test]
fn a_stale_reading_runs_one_probe_first() {
    let (state, inbox) = past_gate_at("c2/high", 10);
    let state = with_reading(state, Some(10), Some(10), "2026-11-01T11:44:00.000Z");
    let facts = WindowFacts::default();

    let patch = settled(&state, &inbox, &facts);

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    let probes: Vec<&Work> = patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::ReadWindows { .. }))
        .collect();
    assert_eq!(
        probes.len(),
        1,
        "one probe for the workspace: {:?}",
        patch.work
    );
    let held = patch.state.unwrap();
    assert_eq!(
        next_of(&held, "acme-demo-15"),
        Some(routing::READS_THE_WINDOW)
    );
    // The probe reads the week: both start.
    let mut facts = facts;
    facts.learn(now(), None);
    let read = applied(&held, &inbox, probe_read(10, None), &facts);
    assert_eq!(dispatches(&read), ["acme-demo-15", "acme-demo-16"]);
}

/// The probe's outcome: its stream's `workspace.usage` with the week at `seven_day`, and its reason.
fn probe_read(seven_day: u64, failed: Option<&str>) -> WorkOutcome {
    WorkOutcome::WindowsRead {
        agent: Some(Box::new(WorkOutcome::Agent {
            model: "haiku".to_owned(),
            model_id: "claude-haiku-5-5".to_owned(),
            effort: Some("low".to_owned()),
            five_hour: None,
            seven_day: Some(UsageWindow {
                used_percentage: seven_day.into(),
                resets_at: at(RESETS),
            }),
            spent: None,
        })),
        failed: failed.map(str::to_owned),
    }
}

#[test]
fn a_reading_without_seven_day_runs_the_probe() {
    let (state, inbox) = past_gate_at("c2/high", 10);
    let state = with_reading(state, Some(10), None, NOW);

    let patch = settled(&state, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadWindows { .. }))
    );
}

/// A probe at its rate limit reads 100 %: the hold rule holds the start, with no card (D16).
#[test]
fn a_probe_at_its_rate_limit_holds_the_start_at_100() {
    let (state, inbox) = past_gate_at("c2/high", 10);
    let state = with_reading(state, Some(10), Some(10), "2026-11-01T11:00:00.000Z");
    let mut facts = WindowFacts::default();
    let held = settled(&state, &inbox, &facts).state.unwrap();
    facts.learn(now(), None);

    let read = applied(&held, &inbox, probe_read(100, None), &facts);

    assert!(dispatches(&read).is_empty(), "{:?}", read.work);
    assert_eq!(window_cards(&read), [] as [&str; 0]);
    assert_eq!(
        next_of(read.state.as_ref().unwrap(), "acme-demo-15"),
        Some("usage above 95 %: starts wait")
    );
}

#[test]
fn a_failed_probe_lets_the_start_through_with_its_line() {
    let (state, inbox) = past_gate_at("c2/high", 10);
    let state = with_reading(state, Some(10), Some(10), "2026-11-01T11:00:00.000Z");
    let mut facts = WindowFacts::default();
    let held = settled(&state, &inbox, &facts).state.unwrap();
    facts.learn(now(), Some("the call failed: exit 1".to_owned()));

    let read = applied(
        &held,
        &inbox,
        WorkOutcome::WindowsRead {
            agent: None,
            failed: Some("the call failed: exit 1".to_owned()),
        },
        &facts,
    );

    assert_eq!(dispatches(&read), ["acme-demo-15", "acme-demo-16"]);
    let next = read.state.unwrap();
    assert_eq!(
        lines_of(
            &next,
            "acme-demo-15",
            "started without a usage reading: the call failed: exit 1"
        ),
        1
    );
}

#[test]
fn under_the_write_guard_no_probe_and_no_window_card() {
    let (state, inbox) = past_gate_at("c3/medium", 99);
    let facts = WindowFacts::default();
    let settled = result(START, WorkOutcome::Settled);

    let patch = in_context_windowed(&now(), true, &facts, |ctx| {
        apply(&state, &inbox, &settled, ctx)
    })
    .unwrap();

    assert!(window_cards(&patch).is_empty(), "{:?}", patch.asked);
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadWindows { .. })),
        "{:?}",
        patch.work
    );
    assert!(
        next_of(patch.state.as_ref().unwrap(), "acme-demo-15")
            .is_some_and(|line| line.starts_with("would start")),
        "{:?}",
        patch.state
    );
}

/// A resume (the resume once of a turn with no result) goes whatever the window. A rating asks
/// no window card, but above the hold rule it waits (final review I2, spec §10 rule 9: one-shot
/// calls obey the usage rules; `usage_hold`), and under it it goes.
#[test]
fn a_resume_never_waits_and_a_rating_waits_only_above_the_hold_rule() {
    let (state, inbox) = running();
    let state = with_reading(state, Some(99), Some(99), NOW);
    let facts = WindowFacts::default();

    let resumed = applied(
        &state,
        &inbox,
        polled_outcome(ended_row(), "Still thinking about it."),
        &facts,
    );

    assert!(
        resumed
            .work
            .iter()
            .any(|work| matches!(work, Work::Resume { .. })
                || matches!(work, Work::Stop { then: Some(then), .. } if matches!(**then, Work::Resume { .. }))),
        "{:?}",
        resumed.work
    );
    assert_eq!(window_cards(&resumed), [] as [&str; 0]);
    // A rating is no start: no window card. At 99 percent it waits for the usage to drop.
    let (state, inbox) = begin(&HudState::default(), START);
    let read = result(START, board(vec![row("acme/demo", 15)]));
    let board_at = |five_hour: u64| {
        let state = with_reading(state.clone(), Some(five_hour), Some(50), NOW);
        in_context_windowed(&now(), false, &facts, |ctx| {
            apply(&state, &inbox, &read, ctx)
        })
        .unwrap()
    };
    let held = board_at(99);
    assert_eq!(rates(&held), [] as [&str; 0]);
    assert_eq!(window_cards(&held), [] as [&str; 0]);
    let after = held.state.unwrap();
    assert_eq!(after.workspace.usage_held.held.len(), 1);
    assert_eq!(
        after.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("usage above 95 %: rates when usage drops")
    );
    // Below the hold rule it rates at once.
    let rated = board_at(90);
    assert_eq!(rates(&rated), ["acme-demo-15"]);
    assert_eq!(window_cards(&rated), [] as [&str; 0]);
}

/// The outcome a [`polled`] result carries.
fn polled_outcome(row: crate::domain::agents::AgentRow, text: &str) -> WorkOutcome {
    polled(row, text, None).outcome
}

/// A taken `repoSettings` doc of `acme/demo` whose ceiling is `c4/high`.
fn ceiling_c4() -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
        "workerFloor": "c1/medium", "workerCeiling": "c4/high",
        "at": "2026-11-01T11:00:00.000Z", "doneAt": "2026-11-01T11:00:00.000Z", "note": null}))
    .unwrap();
    (id("1793530000000-repoSettings-c"), doc)
}

const TEXT: &str = "The column cannot go in.\nBLOCKED: the migration conflicts";

/// Spec §8.7, D16: a `c4` start asks the card above the ask rule, as every start does (60 % of
/// the week is now only the `-p` calls' detail). A `c3/high` Worker under a `c4/high` ceiling
/// failed; its escalation's start failed; the `retry` that starts it again on `c4/high` at 81
/// percent (above the ask rule's 80) is held for the card, its note kept.
#[test]
fn a_c4_retry_above_the_ask_rule_asks_the_window_card() {
    let (state, mut inbox) = running_on_the_cell("c3/high");
    let (ceiling_id, ceiling) = ceiling_c4();
    inbox.insert(ceiling_id, ceiling);
    let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let failed = apply_at(
        &escalated.state.unwrap(),
        &inbox,
        &worker_result(
            "acme-demo-15",
            WorkerEvent::StartFailed {
                reason: "no claude".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let failed = with_reading(failed, Some(10), Some(81), NOW);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_windowed(&failed, &inbox, &doc_id, &retry, &WindowFacts::default());

    assert!(starts(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(window_cards(&patch), ["usage-acme-demo-15-1"]);
    let held = patch.state.unwrap();
    assert_eq!(
        question_text(&held, "usage-acme-demo-15-1"),
        "The week is at 81 %. Start #15 on fable/high anyway?"
    );
    let item = &held.items[&item_id("acme-demo-15")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_THE_WINDOW_CARD));
    assert!(
        crate::domain::worker::handover_of(item).is_some(),
        "its note"
    );
    assert!(patch.events.iter().any(|line| matches!(
        line.event,
        RoutingEvent::Held {
            held: HeldBy::Window,
            ..
        }
    )));
}

/// Spec §8.7, call 26: the rating call that ran on `c3` in place of `c4` writes its routing
/// line, and nothing else.
#[test]
fn a_lowered_rating_writes_its_routing_line() {
    let (state, inbox) = past_gate_at("c2/high", 70);

    let patch = applied(
        &state,
        &inbox,
        WorkOutcome::WindowLowered {
            item: item_id("acme-demo-15"),
            from: cell("c4/high"),
            to: cell("c3/high"),
        },
        &WindowFacts::default(),
    );

    assert!(patch.events.iter().any(|line| matches!(
        &line.event,
        RoutingEvent::WindowLowered { from, to, .. } if *from == cell("c4/high") && *to == cell("c3/high")
    )), "{:?}", patch.events);
}

/// Review of Task 6e: the window path restarts only a start the window took back (its Worker's
/// mark): an Item a resumed Board commit left at `BOARD_READ_RETRY` with its start pending waits
/// for its `retry`, whatever the window says.
#[test]
fn a_start_held_by_the_board_alone_is_not_started_by_the_window_path() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.class = Class::Blocked;
    item.next = Some(crate::domain::dispatch::BOARD_READ_RETRY.to_owned());
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Failed;
    worker.pending = Some(PendingWork::Restart {
        stop: worker.id.take(),
        start: StartKind::Escalation {
            reason: "the migration conflicts".to_owned(),
        },
    });
    let state = with_reading(state, Some(10), Some(10), NOW);
    let settle = result(START, WorkOutcome::Settled);

    let patch = in_context_windowed(&now(), false, &WindowFacts::default(), |ctx| {
        apply(&state, &inbox, &settle, ctx)
    });

    assert!(
        patch.as_ref().is_none_or(|patch| starts(patch).is_empty()),
        "{patch:?}"
    );
}

/// The kinds of the starts `patch` makes of `item`: each dispatch, after a stop or alone.
fn start_kinds<'a>(patch: &'a Patch, item: &str) -> Vec<&'a StartKind> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item: of, kind, .. } if of.as_str() == item => Some(kind),
            Work::Stop {
                then: Some(then), ..
            } => match then.as_ref() {
                Work::Dispatch { item: of, kind, .. } if of.as_str() == item => Some(kind),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Whole-branch review I5 (spec §8.7): a message's new session on an Item with a PR that the
/// window held (its Worker `failed`, `windowHeld`, the message's branch start pending) keeps
/// the message through a `retry`: the retry clears the window's hold and the held start goes
/// again as it was, never a fix escalation written over it.
#[test]
fn a_retry_of_a_window_held_message_start_keeps_the_message() {
    let (mut state, inbox) = past_gate();
    let message = StartKind::Branch {
        head: None,
        take_over: false,
        branch: "gh-31".to_owned(),
        text: "Rebase it on main.".to_owned(),
        doc: None,
        fork: None,
    };
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.class = Class::Blocked;
    item.pr = Some(crate::domain::item::Pr::opened(31));
    item.next = Some("waits for the usage window (resets 2026-11-05 09:00)".to_owned());
    item.worker = Some(Worker {
        window_held: true,
        pending: Some(PendingWork::Restart {
            stop: None,
            start: message.clone(),
        }),
        ..Worker::new(WorkerState::Failed, None)
    });
    let state = with_reading(state, Some(10), Some(10), NOW);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_windowed(&state, &inbox, &doc_id, &retry, &WindowFacts::default());

    assert_eq!(
        start_kinds(&patch, "acme-demo-15"),
        [&message],
        "{:?}",
        patch.work
    );
}

/// Whole-branch review M2: a `retry` of a PR Item whose message start waits on its window card
/// is taken (no "the Item has a PR"), commits, and keeps the held start; the open card still
/// decides it.
#[test]
fn a_retry_while_a_pr_items_window_card_waits_keeps_the_start() {
    let (mut state, inbox) = past_gate();
    let message = StartKind::Branch {
        head: None,
        take_over: false,
        branch: "gh-31".to_owned(),
        text: "Rebase it on main.".to_owned(),
        doc: None,
        fork: None,
    };
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.class = Class::Blocked;
    item.pr = Some(crate::domain::item::Pr::opened(31));
    item.next = Some(WAITS_FOR_THE_WINDOW_CARD.to_owned());
    item.worker = Some(Worker {
        window_held: true,
        pending: Some(PendingWork::Restart {
            stop: None,
            start: message.clone(),
        }),
        ..Worker::new(WorkerState::Failed, None)
    });
    let card = routing::window_question(
        &item_id("acme-demo-15"),
        "#15",
        85,
        "sonnet/high",
        "2026-11-05 09:00",
        &now(),
    );
    state
        .questions
        .insert(QuestionId::new("usage-acme-demo-15-1").unwrap(), card);
    // The week at 85 percent: every start asks, so the open card still holds it.
    let state = with_reading(state, Some(10), Some(85), NOW);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_windowed(&state, &inbox, &doc_id, &retry, &WindowFacts::default());

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(start_kinds(&patch, "acme-demo-15"), [] as [&StartKind; 0]);
    let next = patch.state.unwrap();
    assert!(matches!(
        &worker_of(&next, "acme-demo-15").pending,
        Some(PendingWork::Restart { start, .. }) if *start == message
    ));
}

/// Review C1: a taken-back start that waits for the probe while the Run has no room (Max starts
/// reached) asks no second probe when the first lands, nor at any later commit: its line is the
/// room's, not the window's.
#[test]
fn a_held_start_with_no_room_asks_no_probe_loop() {
    let (state, mut inbox) = running_on_the_cell("c3/high");
    let (ceiling_id, ceiling) = ceiling_c4();
    inbox.insert(ceiling_id, ceiling);
    let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let failed = apply_at(
        &escalated.state.unwrap(),
        &inbox,
        &worker_result(
            "acme-demo-15",
            WorkerEvent::StartFailed {
                reason: "no claude".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    // The reading is older than 15 minutes: the start waits for the probe.
    let failed = with_reading(failed, Some(10), Some(10), "2026-11-01T11:40:00.000Z");
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let mut facts = WindowFacts::default();
    let probing = taken_windowed(&failed, &inbox, &doc_id, &retry, &facts);
    let reads = |patch: &Patch| {
        patch
            .work
            .iter()
            .filter(|work| matches!(work, Work::ReadWindows { .. }))
            .count()
    };
    assert_eq!(reads(&probing), 1, "{:?}", probing.work);
    let mut held = probing.state.unwrap();
    let mut inbox = inbox;
    inbox.insert(doc_id, retry);
    inbox.extend(probing.inbox.clone());
    // Meanwhile every slot is taken (Max starts reached before user-flow P3).
    every_slot_taken(&mut held);
    facts.learn(now(), Some("the call failed".to_owned()));

    let landed = applied(
        &held,
        &inbox,
        WorkOutcome::WindowsRead {
            agent: None,
            failed: Some("the call failed".to_owned()),
        },
        &facts,
    );

    assert_eq!(reads(&landed), 0, "{:?}", landed.work);
    let after = landed.state.unwrap();
    assert_eq!(next_of(&after, "acme-demo-15"), Some(slot_line().as_str()));
    // Twenty minutes on, still no room: still no probe.
    let later = Timestamp::from_epoch_millis(now().epoch_millis() + 20 * 60_000);
    let settle = result(START, WorkOutcome::Settled);
    let again = in_context_windowed(&later, false, &facts, |ctx| {
        apply(&after, &inbox, &settle, ctx)
    });
    assert!(again.is_none_or(|patch| reads(&patch) == 0));
}

/// `inbox` with a `settings` doc taken whose `holdNewAbove` is `hold_new_above` (issue #96), the
/// other rules at their defaults.
fn with_new_work_rule(
    mut inbox: BTreeMap<InboxId, InboxDoc>,
    hold_new_above: Option<u8>,
) -> BTreeMap<InboxId, InboxDoc> {
    inbox.insert(
        InboxId::new("1793353560000-settings-ab13").unwrap(),
        InboxDoc::Settings {
            usage_rules: Some(crate::domain::inbox::UsageRules {
                hold_new_above,
                ..crate::domain::inbox::UsageRules::default()
            }),
            rate_ask_above: None,
            questions_at_once: None,
            keep_worktrees: None,
            agent_hooks: None,
            at: at(NOW),
            done_at: Some(at(NOW)),
            note: None,
        },
    );
    inbox
}

/// Issue #96: near the five-hour limit (above `holdNewAbove`, 80 by default) an Item that never
/// started waits with no card, its line says why, and it is read again at the five hours'
/// reset; at the threshold itself it starts, and a rule set to null holds nothing.
#[test]
fn near_the_limit_a_new_item_does_not_start() {
    let (state, inbox) = past_gate_at("c1/medium", 10);
    let near = with_reading(state.clone(), Some(85), Some(10), NOW);

    let patch = settled(&near, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(window_cards(&patch), [] as [&str; 0]);
    assert!(
        patch.work.contains(&Work::WakeAt { at: at(RESETS) }),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(
            next_of(&next, item),
            Some("usage above 80 % of five hours: new Items wait"),
            "{item}"
        );
    }

    let at_80 = with_reading(state.clone(), Some(80), Some(10), NOW);
    let starts_at_80 = settled(&at_80, &inbox, &WindowFacts::default());
    assert_eq!(dispatches(&starts_at_80), ["acme-demo-15", "acme-demo-16"]);

    let off = settled(
        &near,
        &with_new_work_rule(inbox.clone(), None),
        &WindowFacts::default(),
    );
    assert_eq!(dispatches(&off), ["acme-demo-15", "acme-demo-16"]);

    let lower = with_reading(state, Some(75), Some(10), NOW);
    let held = settled(
        &lower,
        &with_new_work_rule(inbox, Some(70)),
        &WindowFacts::default(),
    );
    assert!(dispatches(&held).is_empty(), "{:?}", held.work);
    assert_eq!(
        next_of(held.state.as_ref().unwrap(), "acme-demo-15"),
        Some("usage above 70 % of five hours: new Items wait")
    );
}

/// Issue #96: the Usage card's Yes makes a route on an Item that never started; it is still new
/// work, so near the five-hour limit it waits.
#[test]
fn near_the_limit_a_usage_cards_yes_does_not_start_new_work() {
    let (state, inbox) = past_gate_at("c1/medium", 81);
    let asked = settled(&state, &inbox, &WindowFacts::default());
    assert_eq!(
        window_cards(&asked),
        ["usage-acme-demo-15-1", "usage-acme-demo-16-1"]
    );
    let carded = with_reading(asked.state.unwrap(), Some(85), Some(81), NOW);
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();

    let (yes, _) = answered(&carded, &inbox, &qid, "Yes", &WindowFacts::default());

    assert_eq!(starts(&yes), [] as [&str; 0], "{:?}", yes.work);
    assert_eq!(
        next_of(yes.state.as_ref().unwrap(), "acme-demo-15"),
        Some("usage above 80 % of five hours: new Items wait")
    );
}

/// Issue #96: near the five-hour limit the budget that stays goes to the work already started:
/// the `retry` of an Item whose Worker ran (its escalation's start failed) still starts.
#[test]
fn near_the_limit_a_started_item_still_starts() {
    let (state, mut inbox) = running_on_the_cell("c3/high");
    let (ceiling_id, ceiling) = ceiling_c4();
    inbox.insert(ceiling_id, ceiling);
    let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), TEXT, None));
    let failed = apply_at(
        &escalated.state.unwrap(),
        &inbox,
        &worker_result(
            "acme-demo-15",
            WorkerEvent::StartFailed {
                reason: "no claude".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let failed = with_reading(failed, Some(85), Some(10), NOW);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_windowed(&failed, &inbox, &doc_id, &retry, &WindowFacts::default());

    assert_eq!(starts(&patch), ["acme-demo-15"], "{:?}", patch.work);
}

/// A token budget of 100k tokens per percent whose `costs` hold the 2M tokens each of `items`
/// Items used on step 7: step 7 costs 20 % of the five hours (issue #96).
fn an_implement_that_costs_a_fifth(items: u32) -> crate::domain::token_budget::TokenBudget {
    let mut budget: crate::domain::token_budget::TokenBudget =
        serde_json::from_value(json!({"tokens": 2_000_000, "tenths": 200})).unwrap();
    for n in 30..30 + items {
        let id = ItemId::new(format!("acme-demo-{n}")).unwrap();
        budget.count(
            &id,
            crate::domain::flow_step::BuiltInStep::Implement,
            2_000_000,
        );
    }
    budget
}

/// Issue #96, the budget rule: a start of step 7 whose typical cost (the median of the Items
/// that counted it, a fifth of the five hours at the budget's rate) would pass the limit waits,
/// with no card, in the hold rule's words at the threshold that makes the cost fit (100 - 20).
/// At the threshold it starts; with the usage rules' new-work rule off it is the budget alone
/// that holds.
#[test]
fn a_step_that_would_pass_the_limit_is_not_started() {
    let (state, inbox) = past_gate_at("c1/medium", 10);
    let mut state = state;
    state.workspace.token_budget = an_implement_that_costs_a_fifth(3);
    let inbox = with_new_work_rule(inbox, None);
    let near = with_reading(state.clone(), Some(85), Some(10), NOW);
    assert_eq!(
        crate::domain::token_budget::hold_threshold(
            &near,
            crate::domain::flow_step::BuiltInStep::Implement
        ),
        Some(80)
    );

    let patch = settled(&near, &inbox, &WindowFacts::default());

    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(window_cards(&patch), [] as [&str; 0]);
    let next = patch.state.unwrap();
    for item in ["acme-demo-15", "acme-demo-16"] {
        assert_eq!(
            next_of(&next, item),
            Some("usage above 80 %: starts wait"),
            "{item}"
        );
    }

    let at_80 = with_reading(state, Some(80), Some(10), NOW);
    let starts = settled(&at_80, &inbox, &WindowFacts::default());
    assert_eq!(dispatches(&starts), ["acme-demo-15", "acme-demo-16"]);
}

/// Issue #96: with too few readings (no estimate of tokens per percent) or too few Items that
/// counted the step, nothing is held.
#[test]
fn with_too_few_readings_the_budget_holds_nothing() {
    let (state, inbox) = past_gate_at("c1/medium", 10);
    let inbox = with_new_work_rule(inbox, None);
    let costly = |budget| {
        let mut state = state.clone();
        state.workspace.token_budget = budget;
        with_reading(state, Some(90), Some(10), NOW)
    };

    let no_estimate = costly(crate::domain::token_budget::TokenBudget::default());
    let patch = settled(&no_estimate, &inbox, &WindowFacts::default());
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);

    let two_items = costly(an_implement_that_costs_a_fifth(2));
    let patch = settled(&two_items, &inbox, &WindowFacts::default());
    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
}
