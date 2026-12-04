use super::*;

// Issue #13: a large batch rates in waves, its open rating Questions bounded, one notify a wave.

use crate::domain::rating_pace::open_rating_questions;

/// The Board commit of a new batch over acme/demo#1 to #`n`, none rated, its rate card
/// answered `answer`: the answer's patch, the state after it and the inbox.
fn rated_on(n: u32, answer: &str) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = begin(&HudState::default(), START);
    let rows = (1..=n).map(|k| row("acme/demo", k)).collect();
    let boarded = apply_at(&state, &inbox, &result(START, board(rows))).unwrap();
    let state = boarded.state.unwrap();
    let card = qid("b1-rate-1");
    let (doc_id, doc) = answer_to(&state, &card, answer);
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.extend(patch.inbox.clone());
    let next = patch.state.clone().unwrap_or(state);
    (patch, next, after)
}

/// The rating of acme/demo#`n` with `questions` Questions.
fn landed(n: u32, questions: usize) -> WorkResult {
    let mut rating = rating(n, "opus/medium", "standard", "none");
    let asked = rating.questions[0].clone();
    rating.questions = vec![asked; questions];
    rated_result(
        &format!("acme-demo-{n}"),
        RatingOutcome::Done {
            rating,
            hash: hash(&format!("h{n}")),
            decided: decided(),
        },
    )
}

/// The issue number of a `Work::Rate`'s Item, `acme-demo-<n>`.
fn number_of(item: &str) -> u32 {
    item.trim_start_matches("acme-demo-").parse().unwrap()
}

/// The open rating Questions of `state`, oldest first.
fn open_ones(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Vec<QuestionId> {
    let mut open: Vec<(Timestamp, QuestionId)> = state
        .questions
        .iter()
        .filter(|(id, question)| {
            matches!(question, Question::Choice { .. })
                && !inbox.values().any(|doc| {
                    matches!(doc, InboxDoc::Answer { question: answered, done_at: Some(_), .. }
                        if answered == *id)
                })
        })
        .map(|(id, question)| (question.asked_at().clone(), id.clone()))
        .collect();
    open.sort();
    open.into_iter().map(|(_, id)| id).collect()
}

/// Issue #13: Rate all on a 50-Item batch rates a wave of 4 (the default `questionsAtOnce`),
/// not 50.
#[test]
fn rate_all_rates_the_first_wave_only() {
    let (patch, state, _) = rated_on(50, "Rate all");
    assert_eq!(
        rates(&patch),
        ["acme-demo-1", "acme-demo-2", "acme-demo-3", "acme-demo-4"],
        "the first wave, in dispatch order"
    );
    assert_eq!(
        state.workspace.live().unwrap().pace.wave,
        ["acme-demo-1", "acme-demo-2", "acme-demo-3", "acme-demo-4"]
            .map(item_id)
            .to_vec()
    );
}

/// Issue #13: a wave's ratings land with their Questions; while the batch holds the limit of
/// open rating Questions no rating goes out, and the wave's first Question alone rings. Each
/// answer frees a place and releases the next Item (a rating in flight holds a place as an open
/// Question does); the next wave rings once when the user answered every Question before it
/// lands.
#[test]
fn an_answer_under_the_limit_releases_the_next_wave() {
    let (_, mut state, inbox) = rated_on(50, "Rate all");
    let mut rang = Vec::new();
    for n in 1..=4 {
        let patch = apply_at(&state, &inbox, &landed(n, 1)).unwrap();
        assert_eq!(
            rates(&patch),
            Vec::<&str>::new(),
            "#{n}: no rating past the wave"
        );
        rang.extend(patch.asked.clone());
        state = patch.state.unwrap();
    }
    assert_eq!(rang, [qid("acme-demo-1-1")], "one notify for the wave");
    assert_eq!(open_rating_questions(&state, &inbox), 4);

    let mut inbox = inbox;
    for k in 1..=4 {
        let (_, doc) = answer_to(&state, &qid(&format!("acme-demo-{k}-1")), "Name");
        let patch = taken_patch(
            &state,
            &inbox,
            &id(&format!("179353440000{k}-answer-a")),
            &doc,
        );
        let next = format!("acme-demo-{}", k + 4);
        assert_eq!(rates(&patch), [next.as_str()], "room for one");
        inbox.extend(patch.inbox.clone());
        if let Some(next) = patch.state {
            state = next;
        }
    }
    let rings = apply_at(&state, &inbox, &landed(5, 2)).unwrap();
    assert_eq!(
        rings.asked,
        [qid("acme-demo-5-1")],
        "the new wave rings once"
    );
    assert_eq!(
        rates(&rings),
        Vec::<&str>::new(),
        "two open and three in flight: no room"
    );
}

/// Issue #13: a 50-Item batch whose ratings each ask a Question, answered one at a time as the
/// user would: its ratings in flight and its open rating Questions are never more than 4
/// together, so it never holds more than 4 open; all 50 are rated, and the user, answering all
/// along, is rung once.
#[test]
fn a_fifty_item_batch_never_holds_more_than_the_limit() {
    let (patch, mut state, mut inbox) = rated_on(50, "Rate all");
    let mut in_flight: Vec<u32> = rates(&patch).into_iter().map(number_of).collect();
    let mut waves = 1;
    let mut notifies = 0;
    let mut answers = 0;
    while !in_flight.is_empty() || !open_ones(&state, &inbox).is_empty() {
        assert!(in_flight.len() <= 4, "a wave is at most 4: {in_flight:?}");
        let patch = if let Some(n) = in_flight.first().copied() {
            in_flight.remove(0);
            apply_at(&state, &inbox, &landed(n, 1)).unwrap()
        } else {
            let oldest = open_ones(&state, &inbox)[0].clone();
            answers += 1;
            let (_, doc) = answer_to(&state, &oldest, "Name");
            let doc_id = id(&format!("17935344{answers:05}-answer-w"));
            let patch = taken_patch(&state, &inbox, &doc_id, &doc);
            inbox.extend(patch.inbox.clone());
            patch
        };
        let released: Vec<u32> = rates(&patch).into_iter().map(number_of).collect();
        if !released.is_empty() && in_flight.is_empty() {
            waves += 1;
        }
        in_flight.extend(released);
        notifies += patch.asked.len();
        if let Some(next) = patch.state {
            state = next;
        }
        let open = open_rating_questions(&state, &inbox);
        assert!(open + in_flight.len() <= 4, "never more than the limit");
    }
    assert!(state.items.values().all(|item| item.tier.is_some()));
    assert_eq!(answers, 50);
    assert!(waves > 1);
    assert_eq!(
        notifies, 1,
        "rung once: the user answers in the queue after that"
    );
}

/// Issue #13: the user's `questionsAtOnce` is the limit and the wave's size.
#[test]
fn the_limit_is_the_users_setting() {
    let (state, mut inbox) = begin(&HudState::default(), START);
    inbox.insert(
        id("1793353500000-settings-r"),
        InboxDoc::Settings {
            usage_rules: None,
            rate_ask_above: Some(999),
            questions_at_once: Some(2),
            keep_worktrees: None,
            agent_hooks: None,
            at: at(NOW),
            done_at: Some(at(NOW)),
            note: None,
        },
    );
    let rows = (1..=20).map(|k| row("acme/demo", k)).collect();
    let patch = apply_at(&state, &inbox, &result(START, board(rows))).unwrap();
    assert_eq!(rates(&patch), ["acme-demo-1", "acme-demo-2"]);
}

/// Issue #13: the rate card of a large batch says how many Questions it can ask and offers to
/// rate the first `rateAskAbove` Items; "Rate 10" rates a wave and no more than ten ahead.
#[test]
fn the_rate_card_offers_rate_10_rate_all_and_not_now() {
    let (state, inbox) = begin(&HudState::default(), START);
    let rows = (1..=50).map(|k| row("acme/demo", k)).collect();
    let patch = apply_at(&state, &inbox, &result(START, board(rows))).unwrap();
    let state = patch.state.unwrap();
    let card = &state.questions[&qid("b1-rate-1")];
    assert_eq!(card.text(), "Rate these 50 Items?");
    assert_eq!(card.options(), ["Rate 10", "Rate all", "Not now"]);
    let Question::Confirm { evidence, .. } = card else {
        panic!("no rate card");
    };
    assert_eq!(
        evidence,
        "This can ask up to 200 Questions. Rate 10 rates the first 10 and the next ones as \
         these start. Each rating is one paid call. Not now closes the batch."
    );

    let (patch, state, _) = rated_on(50, "Rate 10");
    assert_eq!(rates(&patch).len(), 4);
    assert_eq!(state.workspace.live().unwrap().pace.ahead, Some(10));
}

/// Issue #13: "Rate 10" rates just in time: ratings go out while fewer than ten Items wait rated
/// and not started (or in flight); once ten do, the next rating waits for a start, which frees
/// one place.
#[test]
fn rate_10_keeps_ten_rated_ahead_of_their_start() {
    let (patch, mut state, inbox) = rated_on(50, "Rate 10");
    let mut in_flight: Vec<u32> = rates(&patch).into_iter().map(number_of).collect();
    let mut rated = 0;
    while let Some(n) = in_flight.first().copied() {
        in_flight.remove(0);
        let patch = apply_at(&state, &inbox, &landed(n, 0)).unwrap();
        rated += 1;
        in_flight.extend(rates(&patch).into_iter().map(number_of));
        state = patch.state.unwrap();
        assert!(rated + in_flight.len() <= 10, "never more than ten ahead");
    }
    assert_eq!(rated, 10, "ten rated ahead, no more");

    let started: crate::domain::Worker =
        serde_json::from_value(json!({"state": "working", "port": null, "id": "fake-acme-demo-1"}))
            .unwrap();
    state.items.get_mut(&item_id("acme-demo-1")).unwrap().worker = Some(started);
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(rates(&patch), ["acme-demo-11"], "a start frees one place");
}

/// Issue #13: only a rating's own Questions (`<item>-<k>`, of an Item not started) hold the
/// ratings; a MERGE? card of a followed PR, an Item with no Worker too, holds none.
#[test]
fn a_merge_card_is_no_rating_question() {
    let (_, mut state, inbox) = rated_on(50, "Rate all");
    let merge: Question = serde_json::from_value(json!({
        "kind": "choice", "item": "acme-demo-50", "repo": null, "question": "Merge PR #7?",
        "recommended": null, "evidence": "", "options": ["Merge", "Wait"], "draft": null,
        "askedAt": NOW
    }))
    .unwrap();
    state
        .questions
        .insert(qid("merge-acme-demo-50-abc123"), merge.clone());
    state.questions.insert(qid("acme-demo-50-1"), merge);
    assert_eq!(open_rating_questions(&state, &inbox), 1);
}
