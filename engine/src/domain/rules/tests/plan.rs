//! User-flow P2 Task 3 (spec §5.5 PLAN, §9.8 ruling 1, Review Focus 5): the Plan card. The
//! planner's one shorten round, the card the reviewer's verdict asks, the user's Approve (with
//! the decisions), Change and Stop, and no Worker before the user's Approve.

use super::plan_review::{
    ITEM, PLAN, answered, doubt_of, doubted, plan_done, plan_events, plan_of, planned,
    planner_running, reviewed, verdict,
};
use super::*;
use crate::domain::plan_card::{
    MAX_NOTE, NOT_GIVEN, NOTE_TOO_LONG, PICKS_DO_NOT_FIT, PlanCard, PlanDecision, PlanReview,
    PlanShape,
};
use crate::domain::plan_review::{
    APPROVED_BY_YOU, CHANGED_BY_YOU, PlanVerdict, REFUSED_BY_YOU, REVIEWER_APPROVES, Verdict,
    approved_with_note, shortened,
};
use crate::domain::planner::{PLAN_REFUSED, PlanApprover, USER_NOTE, approved_plan};
use crate::domain::rating::PlanNeed;
use crate::domain::routing::PlanOutcome;
use crate::domain::worker::Role;
use crate::domain::worker_tools;

/// A plan in the card's shape whose six fields hold `outcome` and one "You decide" point.
fn shaped(outcome: &str) -> String {
    format!(
        "## Outcome\n{outcome}\n\n## Approach\nAdd the filter to the list.\n\n## Changes\n- \
         src/list.ts gets a filter.\n\n## Not doing\n- No saved filters.\n\n## Done when\n- The \
         list filters by name.\n\n## You decide\n- Page size? — 20 (default) / 50\n\n## Size\n\
         small, 2 files, risk low\n\n## Detail\n\n### Steps\n1. Test first."
    )
}

/// [`shaped`] whose card has `words` words more than its short form.
fn long_plan(words: usize) -> String {
    shaped(&vec!["word"; words].join(" "))
}

/// The card's words of `text`.
fn words_of(text: &str) -> u32 {
    crate::domain::plan_card::card_of(
        text,
        "t",
        PlanReview::Approve { minor: 0 },
        PlanShape::FEATURE,
    )
    .words
}

/// The kinds of the starts of acme-demo-15 in `patch`, a dispatch or one after a stop.
fn starts_of_item(patch: &Patch) -> Vec<&StartKind> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
            Work::Stop {
                then: Some(then), ..
            } => match then.as_ref() {
                Work::Dispatch { item, kind, .. } if item.as_str() == ITEM => Some(kind),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// [`planner_running`]'s planner ended on `text`: the patch.
fn ends_on(text: &str) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = planner_running();
    let patch = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(text), None)).unwrap();
    (patch, inbox)
}

/// The planner's resume of `state` landed and its new turn ended on `text`: the patch.
fn resumed_and_ended_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    text: &str,
) -> Patch {
    let landed = apply_at(
        state,
        inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    apply_at(&landed, inbox, &polled(ended_row(), &plan_done(text), None)).unwrap()
}

/// The card `state` asks of acme-demo-15.
fn card_in(state: &HudState) -> PlanCard {
    let (_, Question::Plan { card, .. }) = doubt_of(state) else {
        panic!("a plan card")
    };
    card
}

/// Spec §5.5: a card over 120 words sends the planner its one shorten round, with the count,
/// before any review.
#[test]
fn over_120_words_asks_one_shorten_round() {
    let text = long_plan(120);
    let words = words_of(&text);
    assert!(PlanShape::FEATURE.over(words), "{words}");

    let (patch, _) = ends_on(&text);

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReviewPlan { .. })),
        "{:?}",
        patch.work
    );
    let (_, then) = stop_of(&patch);
    let Some(Work::Resume { text: sent, .. }) = then else {
        panic!("{:?}", patch.work)
    };
    assert!(
        sent.starts_with(&format!(
            "Your plan's card fields have {words} words. The limit is 120. Shorten the card \
             fields; keep the detail."
        )),
        "{sent}"
    );
    let next = patch.state.unwrap();
    let plan = plan_of(&next);
    assert_eq!((plan.shortened, plan.reviewing), (true, None));
    assert_eq!(lines_of(&next, ITEM, &shortened(words)), 1);
    assert!(next.questions.is_empty() || doubt_of_none(&next));
}

/// No Plan card in `state`.
fn doubt_of_none(state: &HudState) -> bool {
    !state
        .questions
        .values()
        .any(crate::domain::plan_card::is_plan_card)
}

/// Review Focus 5: the shortened plan still over the limit goes to the reviewer (no second
/// round), and its card shows its count.
#[test]
fn still_over_shows_the_count() {
    let (patch, inbox) = ends_on(&long_plan(120));
    let shortening = patch.state.unwrap();
    let still = long_plan(110);
    let words = words_of(&still);
    assert!(PlanShape::FEATURE.over(words));

    let patch = resumed_and_ended_on(&shortening, &inbox, &still);

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    let reviewing = patch.state.unwrap();
    let card = apply_at(
        &reviewing,
        &inbox,
        &reviewed(0, &still, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(card_in(&card).words, words);
}

/// A card at most 120 words goes to the reviewer at once.
#[test]
fn a_short_card_goes_to_the_reviewer_at_once() {
    let (patch, _) = ends_on(&shaped("The list filters by name."));

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    assert!(!plan_of(&patch.state.unwrap()).shortened);
}

/// Issue #93: a plan that tells the Worker to use `AskUserQuestion`, a tool a Worker does not
/// have, goes back to the planner one time before any review, with the tool and its Jarvis
/// form (a `QUESTION:` line).
#[test]
fn a_plan_that_names_a_tool_the_worker_lacks_goes_back_once() {
    let (patch, _) = ends_on(&shaped(
        "The Worker asks the user with AskUserQuestion which column to sort by.",
    ));

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReviewPlan { .. })),
        "{:?}",
        patch.work
    );
    let (_, then) = stop_of(&patch);
    let Some(Work::Resume { text: sent, .. }) = then else {
        panic!("{:?}", patch.work)
    };
    assert!(sent.starts_with(worker_tools::TOOLS_LEAD), "{sent}");
    assert!(sent.contains("AskUserQuestion"), "{sent}");
    assert!(sent.contains("`QUESTION:"), "{sent}");
    let next = patch.state.unwrap();
    let plan = plan_of(&next);
    assert_eq!((plan.tools_sent_back, plan.reviewing), (true, None));
    let tools = worker_tools::named_in("AskUserQuestion");
    assert_eq!(
        lines_of(&next, ITEM, &worker_tools::tools_sent_back(&tools)),
        1
    );
}

/// Issue #93: the plan written again goes to the reviewer even when it still names the tool:
/// one round only.
#[test]
fn the_plan_written_again_goes_to_the_reviewer_whatever_it_names() {
    let (patch, inbox) = ends_on(&shaped("The Worker calls AskUserQuestion."));
    let sent_back = patch.state.unwrap();

    let patch = resumed_and_ended_on(&sent_back, &inbox, &shaped("Still AskUserQuestion."));

    assert_eq!(
        patch.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
}

/// Spec §9.8 ruling 1: the reviewer's `approve` asks the user's Plan card (its review
/// `approve` with the minor findings counted) and starts nothing: the plan is not approved.
#[test]
fn the_reviewers_approve_asks_the_card_and_starts_nothing() {
    let (state, inbox) = planned();
    let mut approve = verdict(Verdict::Approve, &[]);
    approve.findings = vec!["Step 2 could name its test file.".to_owned()];

    let patch = apply_at(&state, &inbox, &reviewed(0, PLAN, Ok(approve))).unwrap();

    assert_eq!(plan_events(&patch), [PlanOutcome::Approved]);
    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let (qid, _) = doubt_of(&next);
    assert_eq!(qid.as_str(), "acme-demo-15-plan-1");
    assert_eq!(patch.asked, [qid]);
    let card = card_in(&next);
    assert_eq!(card.review, PlanReview::Approve { minor: 1 });
    assert_eq!(
        card.detail.findings,
        [(
            "minor".to_owned(),
            "Step 2 could name its test file.".to_owned()
        )]
    );
    assert_eq!(card.title, "Issue 15");
    // [`PLAN`] is in no shape: the card still comes, each field "not given".
    assert_eq!(card.outcome, NOT_GIVEN);
    let plan = plan_of(&next);
    assert_eq!((plan.approved, plan.reviewing), (None, None));
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
    assert_eq!(lines_of(&next, ITEM, REVIEWER_APPROVES), 1);
    // The same verdict again: once.
    assert_eq!(
        apply_at(
            &next,
            &inbox,
            &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[])))
        ),
        None
    );
}

/// Spec §5.5: a doubt shows as the card's strip, its points the reviewer's question then its
/// findings.
#[test]
fn a_doubt_puts_its_points_on_the_card() {
    let (state, inbox) = planned();

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(
            0,
            PLAN,
            Ok(verdict(
                Verdict::Doubt,
                &["The issue leaves the paging open."],
            )),
        ),
    )
    .unwrap();

    assert_eq!(plan_events(&patch), [PlanOutcome::Doubt]);
    let card = card_in(&patch.state.unwrap());
    assert_eq!(
        card.review,
        PlanReview::Doubt {
            points: vec![
                "Should the filter keep its text across pages?".to_owned(),
                "The issue leaves the paging open.".to_owned(),
            ]
        }
    );
    assert_eq!(
        card.detail.findings,
        [(
            "doubt".to_owned(),
            "The issue leaves the paging open.".to_owned()
        )]
    );
}

/// Review Focus 5: a reviewer that failed twice (the run side's second try) still asks the
/// card, "no review" with why.
#[test]
fn a_reviewer_failing_twice_is_no_review() {
    let (state, inbox) = planned();

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(
            0,
            PLAN,
            Err("the reviewer stopped at its cost cap".to_owned()),
        ),
    )
    .unwrap();

    assert_eq!(plan_events(&patch), [PlanOutcome::Failed]);
    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        card_in(&next).review,
        PlanReview::NoReview {
            reason: "the reviewer stopped at its cost cap".to_owned()
        }
    );
    assert_eq!(plan_of(&next).approved, None);
}

/// The card of [`shaped`]'s plan (one point: "Page size?", 20 by default, or 50), approved by
/// the reviewer: the state, the inbox and the card's id.
fn shaped_card() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let text = shaped("The list filters by name.");
    let (patch, inbox) = ends_on(&text);
    let next = apply_at(
        &patch.state.unwrap(),
        &inbox,
        &reviewed(0, &text, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap()
    .state
    .unwrap();
    let (qid, _) = doubt_of(&next);
    (next, inbox, qid)
}

/// Spec §5.5: Approve with a pick approves the plan (the user's), keeps the decisions and
/// starts the Item's own Worker, whose staged file lists them under `## Your decisions`.
#[test]
fn approve_starts_the_worker_with_the_decisions() {
    let (state, inbox, qid) = shaped_card();
    let (doc_id, doc) = plan_answer_to(&state, &qid, "approve", None, &[1]);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(starts_of_item(&patch), [&StartKind::First]);
    assert_eq!(plan_events(&patch), [PlanOutcome::Approved]);
    let next = patch.state.unwrap();
    let plan = plan_of(&next);
    assert_eq!(plan.approved, Some(PlanApprover::User));
    assert_eq!(
        plan.decisions,
        [PlanDecision {
            question: "Page size?".to_owned(),
            answer: "50".to_owned()
        }]
    );
    let staged = approved_plan(&next.items[&item_id(ITEM)])
        .unwrap()
        .staged_text();
    assert!(
        staged.ends_with("## Your decisions\n\nPage size?: 50\n"),
        "{staged}"
    );
    assert_eq!(lines_of(&next, ITEM, APPROVED_BY_YOU), 1);
    assert_eq!(next.items[&item_id(ITEM)].next, None);
    // The card is answered: the Item no longer waits on the user.
    assert_eq!(
        crate::domain::plan_card::open_cards(&next, &patch.inbox, &item_id(ITEM)),
        Vec::<QuestionId>::new()
    );
}

/// Issue #87: Approve with a note approves the plan and starts the Item's own Worker at once,
/// with no new planner call; the plan keeps the note, its staged file holds it under `## Your
/// decisions`, and the approval's history line shows it.
#[test]
fn approve_with_a_note_starts_the_worker_with_the_note_and_no_planner_call() {
    let (state, inbox, qid) = shaped_card();
    let note = "Cap the reports at ten a minute.";
    let (doc_id, doc) = plan_answer_to(&state, &qid, "approve", Some(note), &[1]);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(starts_of_item(&patch), [&StartKind::First]);
    // No new planner call: nothing goes back to the planner or to the plan reviewer.
    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::Resume { .. } | Work::Stop { .. } | Work::ReviewPlan { .. }
        )),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let plan = plan_of(&next);
    assert_eq!(plan.note.as_deref(), Some(note));
    let staged = approved_plan(&next.items[&item_id(ITEM)])
        .unwrap()
        .staged_text();
    assert!(
        staged.ends_with(&format!(
            "## Your decisions\n\nPage size?: 50\n{USER_NOTE}{note}\n"
        )),
        "{staged}"
    );
    assert_eq!(lines_of(&next, ITEM, &approved_with_note(note)), 1);
}

/// Issue #87: a note of spaces only is no note: the approval is a plain Approve.
#[test]
fn approve_with_a_blank_note_keeps_no_note() {
    let (state, inbox, qid) = shaped_card();
    let (doc_id, doc) = plan_answer_to(&state, &qid, "approve", Some("  \n "), &[0]);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    let next = patch.state.unwrap();
    assert_eq!(plan_of(&next).note, None);
    assert_eq!(lines_of(&next, ITEM, APPROVED_BY_YOU), 1);
}

/// Issue #87: a note over [`MAX_NOTE`] is refused with a note and the card asked again;
/// nothing starts.
#[test]
fn approve_with_a_note_over_the_limit_asks_the_card_again() {
    let (state, inbox, qid) = shaped_card();
    let long = "a".repeat(MAX_NOTE + 1);
    let (doc_id, doc) = plan_answer_to(&state, &qid, "approve", Some(&long), &[0]);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(NOTE_TOO_LONG));
    assert_eq!(patch.asked.len(), 1);
    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(plan_of(&patch.state.unwrap()).approved, None);
}

/// Task 1's carried minor: picks that do not fit the card (not one per point, or past a
/// point's answers) are refused with a note, and the card is asked again; nothing starts.
#[test]
fn picks_that_do_not_fit_the_card_ask_it_again() {
    let (state, inbox, qid) = shaped_card();
    for picks in [&[2][..], &[][..], &[0, 0][..]] {
        let (doc_id, doc) = plan_answer_to(&state, &qid, "approve", None, picks);

        let patch = taken_patch(&state, &inbox, &doc_id, &doc);

        assert_eq!(
            note_of_any(&patch.inbox[&doc_id]),
            Some(PICKS_DO_NOT_FIT),
            "{picks:?}"
        );
        assert_eq!(patch.asked.len(), 1);
        assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
        assert_eq!(plan_of(&patch.state.unwrap()).approved, None);
    }
}

/// Spec §5.5: Change sends the user's text to the planner, which writes a new plan, and a new
/// card follows; Change has no limit (each is the user's act).
#[test]
fn change_sends_the_text_to_the_planner_and_asks_a_new_card() {
    let (state, inbox, qid) = doubted();

    let (patch, doc) = answered(&state, &inbox, &qid, "Keep the filter across pages.");

    assert_eq!(note_of_any(&patch.inbox[&doc]), Some("sent to gh-15-plan"));
    let (_, then) = stop_of(&patch);
    let Some(Work::Resume { text, .. }) = then else {
        panic!("{then:?}")
    };
    assert!(text.contains("Keep the filter across pages."), "{text}");
    let next = patch.state.unwrap();
    assert_eq!(plan_of(&next).rounds, 0);
    assert_eq!(lines_of(&next, ITEM, CHANGED_BY_YOU), 1);
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox);

    // The planner's new plan is reviewed and a new card asked.
    let rewritten = resumed_and_ended_on(&next, &inbox, "plan two");
    assert_eq!(
        rewritten.work,
        [Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }]
    );
    let doubted_again = apply_at(
        &rewritten.state.unwrap(),
        &inbox,
        &reviewed(0, "plan two", Ok(verdict(Verdict::Doubt, &["Still open."]))),
    )
    .unwrap();
    let again = doubted_again.state.unwrap();
    let (second, _) = doubt_of(&again);
    assert_eq!(second.as_str(), "acme-demo-15-plan-2");

    // A second Change is sent too.
    let (doc_id, doc) = plan_answer_to(&again, &second, "change", Some("Use a dropdown."), &[]);
    let doc_id = InboxId::new(format!("{}2", doc_id.as_str())).unwrap();
    let patch = taken_patch(&again, &inbox, &doc_id, &doc);
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some("sent to gh-15-plan")
    );
}

/// Spec §5.5: Stop blocks the Item "plan refused" and drops the plan; a `retry` plans again.
#[test]
fn stop_blocks_with_plan_refused() {
    let (state, inbox, qid) = doubted();

    let (no, doc) = answered(&state, &inbox, &qid, "No");

    assert_eq!(note_of_any(&no.inbox[&doc]), None);
    assert!(starts_of_item(&no).is_empty(), "{:?}", no.work);
    let next = no.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some(PLAN_REFUSED))
    );
    assert_eq!(item.plan, None);
    assert_eq!(lines_of(&next, ITEM, REFUSED_BY_YOU), 1);

    let (retry_id, retry) = command("retry", Some(ITEM));
    let mut inbox = inbox.clone();
    inbox.extend(no.inbox);
    let again = taken_patch(&next, &inbox, &retry_id, &retry);
    assert_eq!(
        starts_of_item(&again),
        [&StartKind::Agent { role: Role::Plan }]
    );
}

/// Spec §9.8 ruling 1: with the repository's "when to plan" `never`, an Item whose rating asks
/// for a plan gets none and no card: its own Worker starts. "Plan first" still forces one.
#[test]
fn plan_when_never_asks_no_card() {
    let (mut state, mut inbox) = past_gate();
    let rating = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap();
    rating.plan = PlanNeed::Needed;
    crate::domain::examples::set_flows(&mut inbox, "acme/demo", json!({"planWhen": "never"}));

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(starts_of_item(&patch), [&StartKind::First]);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let next = patch.state.unwrap();
    assert!(doubt_of_none(&next));
    assert_eq!(next.items[&item_id(ITEM)].plan, None);

    // "Plan first" on the Item still plans it.
    let plan_first: InboxDoc = serde_json::from_value(json!({"kind": "command", "type": "plan",
        "item": ITEM, "on": true, "at": NOW, "doneAt": NOW, "note": null}))
    .unwrap();
    inbox.insert(id("1793534400002-command-p"), plan_first);
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert_eq!(
        starts_of_item(&patch),
        [&StartKind::Agent { role: Role::Plan }]
    );
}

/// Review Focus 5: from the plan written to the user's Approve, no commit starts the Item's own
/// Worker: not the reviewer's `approve`, not a Settled while the card waits, not a `retry`.
#[test]
fn no_worker_starts_before_the_users_approve() {
    let (state, inbox) = planned();
    let carded = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap();
    assert!(starts_of_item(&carded).is_empty(), "{:?}", carded.work);
    let carded = carded.state.unwrap();

    let settled = apply_at(&carded, &inbox, &result(START, WorkOutcome::Settled));
    assert!(
        settled
            .as_ref()
            .is_none_or(|patch| starts_of_item(patch).is_empty()),
        "{settled:?}"
    );
    let (retry_id, retry) = command("retry", Some(ITEM));
    let retried = taken_patch(&carded, &inbox, &retry_id, &retry);
    assert!(starts_of_item(&retried).is_empty(), "{:?}", retried.work);

    let (qid, _) = doubt_of(&carded);
    let (approve, _) = answered(&carded, &inbox, &qid, "Yes");
    assert_eq!(starts_of_item(&approve), [&StartKind::First]);
}

/// The step strip marks Plan yours while the card waits (`step_strip::waits_on_you` reads a
/// taken `planAnswer` as the card's answer).
#[test]
fn the_card_waits_on_you_until_its_answer_is_taken() {
    use crate::domain::step_strip::{Waits, waits_on_you};
    let (state, inbox, qid) = doubted();
    assert_eq!(
        waits_on_you(&state, &inbox, &item_id(ITEM)),
        Waits::OnTheStep
    );

    let (patch, _) = answered(&state, &inbox, &qid, "Yes");

    let mut taken = inbox.clone();
    taken.extend(patch.inbox);
    assert_eq!(
        waits_on_you(&patch.state.unwrap(), &taken, &item_id(ITEM)),
        Waits::Nothing
    );
}

/// The store's schema 7 migration leaves a plan whose doubt card it dropped under review again
/// (`plan_review::to_plan_cards`): the next Board commit asks the review, whose verdict asks the
/// Plan card.
#[test]
fn a_plan_whose_doubt_card_was_dropped_gets_a_plan_card_again() {
    let (mut state, inbox) = planned();
    let plan = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .plan
        .as_mut()
        .unwrap();
    plan.reviewing = None;
    let doubt = Question::yes_no(
        &item_id(ITEM),
        "Start #15 with this plan?".to_owned(),
        "The reviewer doubts it.".to_owned(),
        Some(PLAN.to_owned()),
        crate::domain::question::YesNo::Yes.because("The plan reads right."),
        &now(),
    );
    state.questions.insert(qid("acme-demo-15-plan-1"), doubt);
    // Asked as the engine asks: its id is the Run's highest of its prefix.
    state
        .workspace
        .question_ids
        .insert("acme-demo-15-plan".to_owned(), 1);

    assert_eq!(
        crate::domain::plan_review::to_plan_cards(&mut state, &inbox),
        1
    );

    assert!(!state.questions.contains_key(&qid("acme-demo-15-plan-1")));
    let patch = apply_at(&reloaded(&state), &inbox, &board_again()).unwrap();
    assert!(
        patch.work.contains(&Work::ReviewPlan {
            item: item_id(ITEM),
            round: 0
        }),
        "{:?}",
        patch.work
    );
    let carded = apply_at(
        &patch.state.unwrap(),
        &inbox,
        &reviewed(
            0,
            PLAN,
            Ok(PlanVerdict {
                verdict: Verdict::Approve,
                findings: Vec::new(),
                question: String::new(),
            }),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let (card, _) = doubt_of(&carded);
    assert_eq!(card.as_str(), "acme-demo-15-plan-2");
}

/// [`planned`] with the Item blocked before the verdict: by its planner alone ("worker failed
/// twice", the planner failed), or also On Hold (`on_hold`); the reviewer's approve asks the
/// card, then the user's Approve: its patch.
fn approved_after_a_block(on_hold: bool) -> Patch {
    let (mut state, inbox) = planned();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: I read the tests folder.".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    if on_hold {
        item.class_before_hold = Some(Class::Todo);
    }
    let carded = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        carded.items[&item_id(ITEM)].next.as_deref(),
        Some("worker failed twice: I read the tests folder."),
        "the block's line stays"
    );
    let (qid, _) = doubt_of(&carded);
    answered(&carded, &inbox, &qid, "Yes").0
}

/// An Item its planner alone blocked before the verdict: the user's Approve frees it and its
/// Worker starts.
#[test]
fn an_approve_frees_an_item_its_planner_blocked_before_the_card() {
    let patch = approved_after_a_block(false);

    assert_eq!(starts_of_item(&patch), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Todo);
}

/// The On Hold twin: the Approve approves the plan, and the hold stands.
#[test]
fn an_approve_keeps_a_hold_put_before_the_card() {
    let patch = approved_after_a_block(true);

    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (
            Class::Blocked,
            Some("worker failed twice: I read the tests folder.")
        )
    );
    assert_eq!(plan_of(&next).approved, Some(PlanApprover::User));
}

/// The write guard (Global Constraints): a plan written under it gets no shorten round and no
/// review, only the "would review" line; the plan waits under review for a Board commit
/// without the guard.
#[test]
fn under_the_write_guard_no_shorten_round_and_no_review_runs() {
    let (state, inbox) = planner_running();
    let read = polled(ended_row(), &plan_done(&long_plan(120)), None);

    let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &read, ctx)
    })
    .unwrap();

    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::ReviewPlan { .. } | Work::Resume { .. } | Work::Stop { .. }
        )),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, crate::domain::plan_review::WOULD_REVIEW),
        1
    );
    let plan = plan_of(&next);
    assert_eq!((plan.shortened, plan.reviewing), (false, Some(0)));
}

/// [`planned`]'s Item on the flow `flow` (its copy taken from that flow as resolved with
/// `inbox`): its plan waits for its round 0 review.
fn planned_on(
    flow: &str,
    edit: impl FnOnce(&mut BTreeMap<InboxId, InboxDoc>),
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = planned();
    edit(&mut inbox);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(crate::domain::FlowId::new(flow).unwrap());
    item.flow_run = None;
    let copy = crate::domain::flow::of_item(&state, &inbox, &state.items[&item_id(ITEM)]);
    state.items.get_mut(&item_id(ITEM)).unwrap().flow_run = Some(std::sync::Arc::new(copy));
    (state, inbox)
}

/// D8: on a step 5 whose "Who approves" is Automatic (Quick fix), the reviewer's `approve`
/// approves the plan with each point's default and starts the Worker: no card is asked.
#[test]
fn automatic_starts_on_the_reviewers_approve_with_no_card() {
    let (state, inbox) = planned_on("quick-fix", |_| {});

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap();

    assert_eq!(plan_events(&patch), [PlanOutcome::Approved]);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert_eq!(starts_of_item(&patch), [&StartKind::First]);
    let next = patch.state.unwrap();
    assert!(doubt_of_none(&next));
    let plan = plan_of(&next);
    assert_eq!(
        (plan.approved, plan.reviewing),
        (Some(PlanApprover::Automatic), None)
    );
    assert_eq!(lines_of(&next, ITEM, REVIEWER_APPROVES), 1);
    assert_eq!(
        lines_of(&next, ITEM, crate::domain::plan_review::APPROVED_AUTOMATIC),
        1
    );
    assert_ne!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
}

/// D8, Ruling R21: "Automatic" is step 5's value, not the id `quick-fix`: a user copy `f1` of
/// Quick fix leads its card with Done when and starts on the reviewer's `approve` as Quick fix
/// does; Feature (Ask me) asks its card.
#[test]
fn a_copy_of_quick_fix_leads_with_done_when_and_starts_on_the_reviewers_approve() {
    let (state, inbox) = planned_on("f1", |inbox| {
        inbox.insert(
            id("1793534300000-flows-c"),
            serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
                "layer": {"flows": {"f1": {"kind": "code", "name": "Small fixes", "steps": {
                    "plan": {"decides": "automatic", "options": {"kind": "plan",
                        "fields": ["doneWhen", "changes", "notDoing"], "wordLimit": 57}}}}}},
                "at": NOW, "doneAt": NOW, "note": null}))
            .unwrap(),
        );
    });
    let copy = state.items[&item_id(ITEM)].flow_run.as_deref().unwrap();
    assert_eq!(
        copy.plan_fields()[0],
        crate::domain::flow::PlanField::DoneWhen
    );

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap();

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert_eq!(starts_of_item(&patch), [&StartKind::First]);

    let (state, inbox) = planned_on("feature", |_| {});
    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap();
    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(card_in(&patch.state.unwrap()).word_limit, 120);
}

/// D8: on Automatic a doubt still asks the card (Quick fix's shape: Done when first, 57 words),
/// and nothing starts.
#[test]
fn a_doubt_still_asks_when_automatic() {
    let (state, inbox) = planned_on("quick-fix", |_| {});

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(
            0,
            PLAN,
            Ok(verdict(Verdict::Doubt, &["Step 2 names no test."])),
        ),
    )
    .unwrap();

    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(patch.asked.len(), 1);
    let next = patch.state.unwrap();
    let card = card_in(&next);
    assert_eq!(card.fields[0], crate::domain::flow::PlanField::DoneWhen);
    assert_eq!(card.word_limit, 57);
    assert_eq!(plan_of(&next).approved, None);
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
}

/// D8: on Automatic the user's "Plan first" on the Item still asks the card on the reviewer's
/// `approve`, and nothing starts before the user's Approve.
#[test]
fn plan_first_still_asks_when_automatic() {
    let (state, inbox) = planned_on("quick-fix", |inbox| {
        let plan_first: InboxDoc = serde_json::from_value(json!({"kind": "command",
            "type": "plan", "item": ITEM, "on": true, "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap();
        inbox.insert(id("1793534400002-command-p"), plan_first);
    });

    let patch = apply_at(
        &state,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap();

    assert!(starts_of_item(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(patch.asked.len(), 1);
    let next = patch.state.unwrap();
    assert_eq!(card_in(&next).review, PlanReview::Approve { minor: 0 });
    assert_eq!(plan_of(&next).approved, None);
}

/// Issue #148: an Item its planner blocked ("no plan: …"), whose planner a message resumed
/// (`delivered`, `next` cleared by the resume): the plan it writes takes the Item out of
/// Blocked, and the user's Approve on its card starts the Worker with no Retry.
#[test]
fn a_plan_from_a_planner_a_message_resumed_unblocks_and_its_approve_starts_the_worker() {
    let (mut state, inbox) = planner_running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = None;
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Working;
    worker.delivered = true;

    let written = apply_at(&state, &inbox, &polled(ended_row(), &plan_done(PLAN), None))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(written.items[&item_id(ITEM)].class, Class::Todo);

    let carded = apply_at(
        &written,
        &inbox,
        &reviewed(0, PLAN, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap()
    .state
    .unwrap();
    let (qid, _) = doubt_of(&carded);
    let patch = answered(&carded, &inbox, &qid, "Yes").0;

    assert_eq!(starts_of_item(&patch), [&StartKind::First]);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].class,
        Class::Todo
    );
}
