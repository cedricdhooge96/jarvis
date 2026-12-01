//! User-flow P4 Task 4 (D10): an automatic step set to Ask me asks its card before it runs:
//! Run it, Skip it (only where the step may be off) and Stop; the card holds the step's work on
//! the Item, so a restart keeps it, and a pause and the card release it once, after both.

use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::flow_step::{BuiltInStep, FlowStep};
use crate::domain::rules::ask_me::{ASKS_BEFORE, is_ask_card};

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";

fn run_checks() -> Work {
    Work::RunChecks {
        item: item_id(ITEM),
        sha: SHA.to_owned(),
        round: 0,
    }
}

/// acme-demo-15's Worker running with a Check, its Feature's step 8 set to Ask me before the
/// start (D3: the Item keeps the flow of its first start).
fn asking_checks() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = super::checks::running_checked();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "checks",
        &json!({"decides": "askMe"}),
    );
    (flows_set_before_the_start(&state, &inbox), inbox)
}

/// [`asking_checks`] after the Worker's `READY:`: the card is asked; its patch and id.
fn asked() -> (Patch, QuestionId, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = asking_checks();
    let patch = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();
    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked);
    };
    let qid = qid.clone();
    (patch, qid, inbox)
}

fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    answer: &str,
) -> Patch {
    let (doc_id, doc) = answer_to(state, qid, answer);
    taken_patch(state, inbox, &doc_id, &doc)
}

fn options(state: &HudState, qid: &QuestionId) -> Vec<String> {
    match &state.questions[qid] {
        Question::Confirm { options, .. } => options.clone(),
        other => panic!("a confirm: {other:?}"),
    }
}

fn runs_checks(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::RunChecks { .. }))
        .count()
}

#[test]
fn ask_me_on_checks_asks_before_the_checks_run() {
    let (patch, qid, _) = asked();

    assert_eq!(runs_checks(&patch), 0, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(is_ask_card(&qid, &next.questions[&qid]), "{qid:?}");
    assert!(qid.as_str().starts_with("acme-demo-15-ask-8-"), "{qid:?}");
    match &next.questions[&qid] {
        Question::Confirm {
            question,
            recommended,
            ..
        } => {
            assert_eq!(question, "Run Checks for #15?");
            assert_eq!(recommended.as_deref(), Some("Run it"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(options(&next, &qid), ["Run it", "Skip it", "Stop"]);
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some("asks you before Checks"));
    assert_eq!(item.step_ask.as_ref().unwrap().held, [run_checks()]);
}

#[test]
fn run_it_runs_the_step_once() {
    let (patch, qid, inbox) = asked();
    let waiting = patch.state.unwrap();

    let run = answered(&waiting, &inbox, &qid, "Run it");

    assert_eq!(run.work, [run_checks()]);
    assert!(run.asked.is_empty(), "{:?}", run.asked);
    let running = run.state.unwrap();
    let item = &running.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some("runs the checks at 3f9a2c1"));
    assert_eq!(
        item.step_ask, None,
        "the grant is spent once the work went out"
    );
    // The Checks' result is taken: the Item is at its checks again.
    let passed = apply_at(
        &running,
        &inbox,
        &super::checks::ran(SHA, ChecksResult::Passed),
    )
    .unwrap();
    assert_eq!(
        lines_of(&passed.state.unwrap(), ITEM, "checks passed at 3f9a2c1"),
        1
    );
    // A second answer to the card runs nothing.
    let (doc_id, doc) = answer_to(&waiting, &qid, "Run it");
    let mut answered_inbox = inbox.clone();
    answered_inbox.extend(run.inbox.clone());
    let again = taken_patch(
        &running,
        &answered_inbox,
        &id("1793534400500-answer-m"),
        &doc,
    );
    let _ = doc_id;
    assert_eq!(runs_checks(&again), 0, "{:?}", again.work);
}

#[test]
fn skip_it_skips_and_goes_on() {
    let (patch, qid, inbox) = asked();
    let waiting = patch.state.unwrap();

    let skipped = answered(&waiting, &inbox, &qid, "Skip it");

    assert_eq!(runs_checks(&skipped), 0, "{:?}", skipped.work);
    // What follows the Checks comes: here (no reviewer, no dev server) the publish.
    assert!(
        skipped
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { sha, .. } if sha == SHA)),
        "{:?}",
        skipped.work
    );
    let next = skipped.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "skipped Checks: you skipped it"), 1);
    assert_eq!(next.items[&item_id(ITEM)].step, Some(FlowStep::Publish));
    assert_eq!(next.items[&item_id(ITEM)].step_ask, None);
}

/// Step 7 is Required: its card offers Run it and Stop; a Skip it is no option.
#[test]
fn skip_it_is_not_offered_on_a_required_step() {
    let (state, mut inbox) = past_gate();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "implement",
        &json!({"decides": "askMe"}),
    );

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(!dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let qid = patch
        .asked
        .iter()
        .find(|qid| qid.as_str().starts_with("acme-demo-15-ask-7-"))
        .unwrap_or_else(|| panic!("the card of step 7: {:?}", patch.asked))
        .clone();
    assert_eq!(options(&next, &qid), ["Run it", "Stop"]);
    assert!(!crate::domain::rules::start_in_flight(
        &next,
        &item_id(ITEM)
    ));
    let refused = answered(&next, &inbox, &qid, "Skip it");
    assert!(!dispatches(&refused).contains(&ITEM), "{:?}", refused.work);
    // Ruling R10 of P4: refused with its reason; the card is not asked again.
    assert_eq!(
        note_of_any(refused.inbox.values().next().unwrap()),
        Some(crate::domain::answers::ONE_OF_ITS_OPTIONS)
    );
    assert!(refused.asked.is_empty(), "{:?}", refused.asked);
    let still = refused.state.unwrap_or(next);
    assert_eq!(
        still.items[&item_id(ITEM)]
            .step_ask
            .as_ref()
            .unwrap()
            .question,
        Some(qid.clone())
    );
    // Run it on the same card starts the Item.
    let mut later = inbox.clone();
    later.extend(refused.inbox.clone());
    let (_, doc) = answer_to(&still, &qid, "Run it");
    let run = taken_patch(&still, &later, &id("1793534400600-answer-r"), &doc);
    assert!(dispatches(&run).contains(&ITEM), "{:?}", run.work);
}

#[test]
fn stop_blocks_with_retry() {
    let (patch, qid, inbox) = asked();
    let waiting = patch.state.unwrap();

    let stopped = answered(&waiting, &inbox, &qid, "Stop");

    assert!(stopped.work.is_empty(), "{:?}", stopped.work);
    let blocked = stopped.state.unwrap();
    let item = &blocked.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some("stopped before Checks"));
    let (doc_id, retry) = command("retry", Some(ITEM));
    let mut inbox = inbox;
    inbox.extend(stopped.inbox);
    let again = taken_patch(&blocked, &inbox, &doc_id, &retry);
    assert_eq!(again.work, [run_checks()]);
    assert!(
        again.asked.is_empty(),
        "the RETRY is the Yes: {:?}",
        again.asked
    );
    let item = &again.state.as_ref().unwrap().items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Todo);
    assert_eq!(item.next.as_deref(), Some("runs the checks at 3f9a2c1"));
}

#[test]
fn an_ask_card_survives_a_restart() {
    let (patch, qid, inbox) = asked();
    let restarted = reloaded(&patch.state.unwrap());

    let item = &restarted.items[&item_id(ITEM)];
    assert!(
        item.next
            .as_deref()
            .is_some_and(|next| next.starts_with(ASKS_BEFORE))
    );
    assert_eq!(item.step_ask.as_ref().unwrap().held, [run_checks()]);
    // A restart's re-send of the same work is held once, with no second card.
    let resent = crate::domain::rules::held_out(
        &restarted,
        &inbox,
        &now(),
        Patch {
            work: vec![run_checks()],
            ..Patch::default()
        },
    );
    assert!(
        resent.work.is_empty() && resent.asked.is_empty(),
        "{resent:?}"
    );
    let run = answered(&restarted, &inbox, &qid, "Run it");
    assert_eq!(run.work, [run_checks()]);
}

/// The card asked first, then the pause: Run it lets the work through to the pause, and Resume
/// sends it once, with no second card. The pause first: the card asks after Resume.
#[test]
fn pause_and_an_ask_card_release_once() {
    let (patch, qid, inbox) = asked();
    let waiting = patch.state.unwrap();
    let (pause_id, pause) = command("pause", None);
    let paused = taken_patch(&waiting, &inbox, &pause_id, &pause)
        .state
        .unwrap();

    let run = answered(&paused, &inbox, &qid, "Run it");
    assert_eq!(runs_checks(&run), 0, "held by the pause: {:?}", run.work);
    let held = run.state.unwrap();
    let mut later = inbox.clone();
    later.extend(run.inbox.clone());
    let (resume_id, resume) = command("resume", None);
    let resumed = taken_patch(&held, &later, &resume_id, &resume);
    assert_eq!(resumed.work, [run_checks()]);
    assert!(resumed.asked.is_empty(), "{:?}", resumed.asked);
    assert_eq!(resumed.state.unwrap().items[&item_id(ITEM)].step_ask, None);

    // The pause first: the READY's checks wait for Resume, then the card asks.
    let (state, inbox) = asking_checks();
    let paused = taken_patch(&state, &inbox, &pause_id, &pause)
        .state
        .unwrap();
    let ready = apply_at(&paused, &inbox, &super::checks::ready(SHA)).unwrap();
    assert!(
        ready.asked.is_empty() && runs_checks(&ready) == 0,
        "{ready:?}"
    );
    let resumed = taken_patch(&ready.state.unwrap(), &inbox, &resume_id, &resume);
    assert_eq!(runs_checks(&resumed), 0, "{:?}", resumed.work);
    let [card] = resumed.asked.as_slice() else {
        panic!("the card after Resume: {:?}", resumed.asked);
    };
    let run = answered(&resumed.state.unwrap(), &inbox, card, "Run it");
    assert_eq!(run.work, [run_checks()]);
}

/// Step 13's Ask me is the MERGE? card itself: no second card; and with step 13 off (Ruling
/// R3) neither card asks.
#[test]
fn ask_me_on_step_13_is_the_merge_card_not_a_second_card() {
    let mut ready = super::pr_reads::open_case("ready to merge");
    ready.merge_methods.squash = true;
    let (state, inbox) = super::pr_reads::in_review();

    let patch = apply_at(&state, &inbox, &super::pr_reads::open(ready.clone())).unwrap();

    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked);
    };
    let next = patch.state.unwrap();
    assert!(crate::domain::pr_merge::is_merge_ask(
        qid,
        &next.questions[qid]
    ));
    assert!(!is_ask_card(qid, &next.questions[qid]), "{qid:?}");

    let mut off = inbox.clone();
    super::flow_steps::set_step(&mut off, "feature", "merge", &json!({"on": false}));
    let off_state = flows_set_before_the_start(&state, &off);
    let patch = apply_at(&off_state, &off, &super::pr_reads::open(ready)).unwrap();
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
}

/// The card is the HUD's sample (`question-confirm-ask-me.json`).
#[test]
fn the_ask_me_card_is_the_huds_sample() {
    let sample: Question = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-confirm-ask-me.json"
    ))
    .unwrap();
    let (patch, qid, _) = asked();

    assert_eq!(patch.state.unwrap().questions[&qid], sample);
}

/// The ask card `prefix` (`acme-demo-15-ask-<step>-`) `patch` asked, and the state it asked in.
fn card_of(patch: &Patch, prefix: &str) -> (QuestionId, HudState) {
    let qid = patch
        .asked
        .iter()
        .find(|qid| qid.as_str().starts_with(prefix))
        .unwrap_or_else(|| panic!("the card {prefix}: {:?}", patch.asked))
        .clone();
    (qid, patch.state.clone().unwrap())
}

fn claims(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::Claim { item, .. } if item.as_str() == ITEM))
}

/// Step 4 comes before 6 and 7, so the claim's card holds the whole first start (I7); its card
/// writes no `next`. Run it sends the claim and the start; Skip it the start alone, the Item at
/// Implement, so no resumed Board commit claims it again.
#[test]
fn the_claims_card_holds_the_whole_first_start() {
    let (state, mut inbox) = past_gate();
    super::flow_steps::set_step(&mut inbox, "feature", "claim", &json!({"decides": "askMe"}));

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(!dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
    assert!(!claims(&patch), "{:?}", patch.work);
    let (qid, asked) = card_of(&patch, "acme-demo-15-ask-4-");
    assert_eq!(options(&asked, &qid), ["Run it", "Skip it", "Stop"]);
    let item = &asked.items[&item_id(ITEM)];
    assert!(
        !item
            .next
            .as_deref()
            .unwrap_or_default()
            .starts_with(ASKS_BEFORE)
    );
    assert_eq!(item.step, Some(FlowStep::Claim));

    let run = answered(&asked, &inbox, &qid, "Run it");
    assert!(
        claims(&run) && dispatches(&run).contains(&ITEM),
        "{:?}",
        run.work
    );
    let skipped = answered(&asked, &inbox, &qid, "Skip it");
    assert!(!claims(&skipped), "{:?}", skipped.work);
    assert!(dispatches(&skipped).contains(&ITEM), "{:?}", skipped.work);
    let next = skipped.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].step, Some(FlowStep::Implement));
    assert_eq!(
        lines_of(&next, ITEM, "skipped Claim on the board: you skipped it"),
        1
    );
}

/// I7 and I4: Stop on the claim's card sends no start and takes the start back (no Worker, no
/// agent place); the Item is blocked and settled, and its RETRY sends the claim and the start.
#[test]
fn a_stop_on_the_claims_card_takes_the_start_back() {
    let (state, mut inbox) = past_gate();
    super::flow_steps::set_step(&mut inbox, "feature", "claim", &json!({"decides": "askMe"}));
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let (qid, asked) = card_of(&patch, "acme-demo-15-ask-4-");

    let stopped = answered(&asked, &inbox, &qid, "Stop");

    assert!(!dispatches(&stopped).contains(&ITEM), "{:?}", stopped.work);
    let mut later = inbox.clone();
    later.extend(stopped.inbox.clone());
    let blocked = stopped.state.unwrap();
    let item = &blocked.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.worker, None);
    assert_eq!(
        item.next.as_deref(),
        Some("stopped before Claim on the board")
    );
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&blocked, &later, &doc_id, &retry);
    let started = apply_at(
        again.state.as_ref().unwrap(),
        &later,
        &result(START, WorkOutcome::Settled),
    )
    .unwrap_or(again);
    assert!(
        claims(&started) && dispatches(&started).contains(&ITEM),
        "{:?}",
        started.work
    );
    assert!(
        started.asked.is_empty(),
        "the RETRY is the Yes: {:?}",
        started.asked
    );
}

/// Step 9: Run it runs the reviewer, whose clean result goes on to the publish; Skip it goes on
/// to the publish at once.
#[test]
fn the_reviews_card_runs_or_skips_the_review() {
    let (state, mut inbox) = running();
    let claude = crate::domain::review::ReviewerSpec::Claude {
        class: None,
        effort: None,
    };
    crate::domain::setup_card::examples::review_by(&mut inbox, &[claude]);
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"decides": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let pushes = |patch: &Patch| {
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { sha, .. } if sha == SHA))
    };

    let patch = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::RunReview { .. }))
    );
    let (qid, asked) = card_of(&patch, "acme-demo-15-ask-9-");
    let run = answered(&asked, &inbox, &qid, "Run it");
    assert!(
        matches!(run.work.as_slice(), [Work::RunReview { .. }]),
        "{:?}",
        run.work
    );
    let reviewed = result(
        START,
        WorkOutcome::Reviewed {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            result: crate::domain::review::ReviewResult {
                reviewers: vec![crate::domain::review::ReviewerRun::Ran {
                    name: "claude".to_owned(),
                    findings: Vec::new(),
                }],
            },
            waivers: None,
        },
    );
    let landed = apply_at(&run.state.unwrap(), &inbox, &reviewed).unwrap();
    assert!(pushes(&landed), "{:?}", landed.work);

    let skipped = answered(&asked, &inbox, &qid, "Skip it");
    assert!(pushes(&skipped), "{:?}", skipped.work);
    assert_eq!(
        lines_of(
            &skipped.state.unwrap(),
            ITEM,
            "skipped Review: you skipped it"
        ),
        1
    );
}

/// Step 11 is Required: its card offers Run it and Stop, and Run it pushes.
#[test]
fn the_publishs_card_pushes_on_run_it() {
    let (state, mut inbox) = running();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "publish",
        &json!({"decides": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);

    let patch = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { .. }))
    );
    let (qid, asked) = card_of(&patch, "acme-demo-15-ask-11-");
    assert_eq!(options(&asked, &qid), ["Run it", "Stop"]);
    let run = answered(&asked, &inbox, &qid, "Run it");
    assert!(
        matches!(run.work.as_slice(), [Work::Push { sha, .. }] if sha == SHA),
        "{:?}",
        run.work
    );
}

/// Review I3: Run it grants the step: a fix round of the Checks, a restart's re-send and the
/// user's RETRY of a checks block run with no second card; the Checks on a PR are step 12's.
#[test]
fn run_it_grants_the_step_until_the_item_moves_on() {
    let (patch, qid, inbox) = asked();
    let run = answered(&patch.state.unwrap(), &inbox, &qid, "Run it");
    let running = run.state.unwrap();
    assert_eq!(
        running.items[&item_id(ITEM)].granted_steps,
        [BuiltInStep::Checks]
    );
    // A restart's re-send of the same run passes.
    let resent = crate::domain::rules::held_out(
        &running,
        &inbox,
        &now(),
        Patch {
            work: vec![run_checks()],
            ..Patch::default()
        },
    );
    assert_eq!(resent.work, [run_checks()]);
    assert!(resent.asked.is_empty(), "{:?}", resent.asked);
    // A fix round's run at a new commit passes.
    let fixed = Work::RunChecks {
        item: item_id(ITEM),
        sha: "4b5c6d7".to_owned(),
        round: 1,
    };
    let round = crate::domain::rules::held_out(
        &running,
        &inbox,
        &now(),
        Patch {
            work: vec![fixed.clone()],
            ..Patch::default()
        },
    );
    assert_eq!(round.work, [fixed]);
    // The Item moves on (the publish): the grant is spent.
    let push = Work::Push {
        item: item_id(ITEM),
        sha: SHA.to_owned(),
        expect: None,
        onto: "worktree-gh-15".to_owned(),
    };
    let on = crate::domain::rules::held_out(
        &running,
        &inbox,
        &now(),
        Patch {
            work: vec![push],
            ..Patch::default()
        },
    );
    assert_eq!(on.state.unwrap().items[&item_id(ITEM)].granted_steps, []);
    // On a PR the Checks ask no card of step 8.
    let mut on_a_pr = running.clone();
    let item = on_a_pr.items.get_mut(&item_id(ITEM)).unwrap();
    item.granted_steps.clear();
    item.pr = Some(crate::domain::item::Pr::opened(31));
    let pr_round = crate::domain::rules::held_out(
        &on_a_pr,
        &inbox,
        &now(),
        Patch {
            work: vec![run_checks()],
            ..Patch::default()
        },
    );
    assert_eq!(pr_round.work, [run_checks()]);
    assert!(pr_round.asked.is_empty(), "{:?}", pr_round.asked);
}

/// Task 4 re-review (carried to P4 Task 5): Run it on step 8 also grants the Checks run that a
/// Review fix round sends before the PR; the publish spends it.
#[test]
fn run_it_on_the_checks_grants_a_review_rounds_checks() {
    let (patch, qid, inbox) = asked();
    let run = answered(&patch.state.unwrap(), &inbox, &qid, "Run it");
    let running = run.state.unwrap();
    let through = |state: &HudState, work: Work| {
        crate::domain::rules::held_out(
            state,
            &inbox,
            &now(),
            Patch {
                work: vec![work],
                ..Patch::default()
            },
        )
    };
    // The checks passed: the Review runs (step 9 asks nothing here).
    let review = Work::RunReview {
        item: item_id(ITEM),
        sha: SHA.to_owned(),
        round: 0,
        known: None,
    };
    let reviewing = through(&running, review.clone());
    assert_eq!(reviewing.work, [review]);
    let reviewing = reviewing.state.unwrap_or(running);
    // Its blocking findings went back to the agent; its `FIXED:` runs the Checks again.
    let fixed = Work::RunChecks {
        item: item_id(ITEM),
        sha: "4b5c6d7".to_owned(),
        round: 0,
    };
    let round = through(&reviewing, fixed.clone());
    assert_eq!(round.work, [fixed]);
    assert!(round.asked.is_empty(), "{:?}", round.asked);
}

/// Review I3: the user's RETRY of a checks block is the step's Yes: no card.
#[test]
fn the_users_retry_of_a_block_asks_no_card() {
    let (patch, qid, inbox) = asked();
    let run = answered(&patch.state.unwrap(), &inbox, &qid, "Run it");
    let mut blocked = apply_at(
        &run.state.unwrap(),
        &inbox,
        &super::checks::ran(SHA, ChecksResult::NotRun("host down".to_owned())),
    )
    .unwrap()
    .state
    .unwrap();
    // Whatever the grant before, the RETRY is the Yes.
    blocked
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .granted_steps
        .clear();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    assert_eq!(runs_checks(&patch), 1, "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
}

/// Review I4: a Stop leaves the Worker `failed`, not live: the Item settles (its end card can
/// come) and its agent place is free.
#[test]
fn a_stop_leaves_the_item_settled() {
    let (patch, qid, inbox) = asked();
    let stopped = answered(&patch.state.unwrap(), &inbox, &qid, "Stop");
    let blocked = stopped.state.unwrap();

    let item = &blocked.items[&item_id(ITEM)];
    assert_eq!(
        item.worker.as_ref().unwrap().state,
        crate::domain::item::WorkerState::Failed
    );
    assert!(!crate::domain::item::has_live_worker(item));
}

/// Review I2 (D3): Stop, the step switched off, RETRY: the new copy skips it, the flow goes on.
#[test]
fn a_retry_after_the_step_is_switched_off_skips_it() {
    let (patch, qid, mut inbox) = asked();
    let stopped = answered(&patch.state.unwrap(), &inbox, &qid, "Stop");
    inbox.extend(stopped.inbox.clone());
    super::flow_steps::set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    let (doc_id, retry) = command("retry", Some(ITEM));

    let again = taken_patch(&stopped.state.unwrap(), &inbox, &doc_id, &retry);

    assert_eq!(runs_checks(&again), 0, "{:?}", again.work);
    assert!(
        again
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { .. })),
        "{:?}",
        again.work
    );
    let next = again.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "skipped Checks: switched off"), 1);
    assert_eq!(
        lines_of(&next, ITEM, crate::domain::flow::FLOW_READ_AGAIN),
        1
    );
}

/// Review I1: the preview of a started Item reads its copy, as the rules do.
#[test]
fn the_preview_of_a_started_item_reads_its_copy() {
    let (state, mut inbox) = super::checks::running_checked();
    super::flow_steps::set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    let key = issue_key("acme/demo", 15);

    let preview = crate::domain::flow::preview_issue(
        &state,
        &inbox,
        (
            &RepoName::new("acme/demo").unwrap(),
            &crate::domain::FlowId::feature(),
        ),
        &key,
        ("Sort the list", &[]),
    );
    let patch = apply_at(&state, &inbox, &super::checks::ready(SHA)).unwrap();

    let row = preview
        .rows
        .iter()
        .find(|row| row.key == crate::domain::flow::StepKey::BuiltIn(BuiltInStep::Checks))
        .unwrap();
    assert_eq!(row.verdict, crate::domain::flow::Verdict::Runs);
    assert_eq!(runs_checks(&patch), 1, "{:?}", patch.work);
}

/// Ruling R7: steps 1 and 2 are fixed Automatic, 4b fixed Ask me (its pick card); step 15's
/// Ask me is the clean-up card, asked every time.
#[test]
fn who_decides_per_step_follows_ruling_r7() {
    for (step, decides) in [("issue", "askMe"), ("design", "automatic")] {
        let (_, mut inbox) = running();
        super::flow_steps::set_step(&mut inbox, "feature", step, &json!({"decides": decides}));
        let doc = &inbox[&id("1793500000000-flows-acme--demo")];
        let refused =
            crate::domain::flow::refusal(&crate::domain::HudState::default(), doc, &inbox)
                .unwrap_or_default();
        assert!(refused.contains("cannot change"), "{step}: {refused}");
    }
    let (state, mut inbox) = running();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "cleanUp",
        &json!({"decides": "askMe"}),
    );
    assert_eq!(
        crate::domain::flow::refusal(
            &crate::domain::HudState::default(),
            &inbox[&id("1793500000000-flows-acme--demo")],
            &inbox
        ),
        None
    );
    let state = flows_set_before_the_start(&state, &inbox);
    assert!(crate::domain::clean_up::asks_every_time(
        &state,
        &inbox,
        &item_id(ITEM)
    ));
    let card = crate::domain::clean_up::question(
        &item_id(ITEM),
        &crate::domain::worker::WorkerName::new("gh-15").unwrap(),
        "3f9a2c1d0e5f",
        &[],
        crate::domain::clean_up::facts_of(
            &crate::domain::worker::WorkerName::new("gh-15").unwrap(),
            "/data/acme/demo/.claude/worktrees/gh-15",
            &[],
            None,
            0,
        ),
        &now(),
    );
    match card {
        Question::Choice { question, .. } => {
            assert_eq!(question, "Clean up gh-15's worktree? Keep or remove?");
        }
        other => panic!("{other:?}"),
    }
}
