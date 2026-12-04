//! User-flow P2 Task 2: the rules enter the steps P1 never set (the plan, the merge, after the
//! merge) through the one step record, and the strip reads them (board 5.14).

use super::*;
use crate::domain::flow_step::{BuiltInStep, FlowStep};
use crate::domain::item::Pr;
use crate::domain::pr_facts::examples::read_of_case;
use crate::domain::pr_facts::{PrFacts, PrRead};
use crate::domain::rating::PlanNeed;
use crate::domain::step_strip::{Mark, StepStrip, Waits, strip, waits_on_you};
use crate::domain::worker::Role;

const ITEM: &str = "acme-demo-15";

fn item_of(state: &HudState) -> &crate::domain::Item {
    &state.items[&item_id(ITEM)]
}

/// acme-demo-15's strip in `state`, as the snapshot derives it.
fn strip_of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> StepStrip {
    let item = item_of(state);
    let (flow, verdicts) =
        crate::domain::flow::item_verdicts(state, inbox, Some(&item_id(ITEM)), item);
    strip(
        item,
        (&flow, &verdicts),
        waits_on_you(state, inbox, &item_id(ITEM)),
        None,
        None,
    )
}

fn mark_of(strip: &StepStrip, step: BuiltInStep) -> Mark {
    strip
        .marks
        .iter()
        .find_map(|mark| {
            (mark.key == crate::domain::flow::StepKey::BuiltIn(step)).then_some(mark.mark)
        })
        .unwrap()
}

/// Spec §6.2 step 5: the planner's start enters the plan, at the commit's time.
#[test]
fn the_planner_start_enters_plan() {
    let (mut state, inbox) = past_gate();
    let rating = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap();
    rating.plan = PlanNeed::Needed;
    rating.plan_reason = "Two areas change.".to_owned();

    let next = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();

    let item = item_of(&next);
    assert_eq!(item.worker.as_ref().unwrap().role, Some(Role::Plan));
    // The box names the planner's cell, not the rated one.
    assert_eq!(
        crate::domain::step_strip::worker_tier(item, &inbox),
        Some(crate::domain::examples::cell("c3/high"))
    );
    assert_eq!(
        (item.step, item.step_at.clone()),
        (Some(FlowStep::Plan), Some(now()))
    );
    assert_eq!(
        mark_of(&strip_of(&next, &inbox), BuiltInStep::Plan),
        Mark::Current
    );
}

/// The first start of the Item's own Worker enters its claim, at the commit's time.
#[test]
fn the_first_start_enters_the_claim_with_its_time() {
    let (state, inbox) = past_gate();

    let next = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();

    let item = item_of(&next);
    assert_eq!(
        (item.step, item.step_at.clone()),
        (Some(FlowStep::Claim), Some(now()))
    );
}

/// [`running`]'s acme-demo-15 in review on PR #31, its Worker's turn ended.
fn in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    it.pr = Some(Pr::opened(31));
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    (state, inbox)
}

fn open_case(name: &str) -> PrFacts {
    match read_of_case(name) {
        PrRead::Open(facts) => *facts,
        other => panic!("{other:?}"),
    }
}

fn read(read: PrRead) -> WorkResult {
    result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(read),
        },
    )
}

fn open(facts: PrFacts) -> WorkResult {
    read(PrRead::Open(Box::new(facts)))
}

/// Spec §6.2 step 13: the MERGE? card asked enters the merge, and the card makes it the user's.
#[test]
fn merge_asked_is_yours() {
    let (state, inbox) = in_review();

    let patch = apply_at(&state, &inbox, &open(open_case("ready to merge"))).unwrap();

    assert_eq!(patch.asked.len(), 1, "{patch:?}");
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).step, Some(FlowStep::Merge));
    let strip = strip_of(&next, &inbox);
    assert_eq!(mark_of(&strip, BuiltInStep::Merge), Mark::Yours);
    assert_eq!(mark_of(&strip, BuiltInStep::Follow), Mark::Done);
    // The same read again changes nothing: the step keeps its time.
    assert_eq!(
        apply_at(&next, &inbox, &open(open_case("ready to merge"))),
        None
    );
}

/// A head pushed after the MERGE? card drops the card: the PR is followed again.
#[test]
fn a_new_head_after_the_merge_card_is_follow() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let asked = apply_at(&state, &inbox, &open(ready.clone()))
        .unwrap()
        .state
        .unwrap();
    // A new head pushed, its checks running.
    let mut pending = open_case("red and pending checks");
    pending.head = "b2c3d4e5f6a1".to_owned();
    pending.head_oid = format!("{}{}", pending.head, "0".repeat(28));

    let next = apply_at(&asked, &inbox, &open(pending))
        .and_then(|patch| patch.state)
        .unwrap();

    assert_eq!(item_of(&next).step, Some(FlowStep::Follow));
}

/// Spec §6.2 step 14: the merge landed enters after the merge; with a cherry-pick rule the
/// Item stays there while the cherry-pick Worker works (3A-U1).
#[test]
fn the_merge_landed_enters_after_the_merge() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .cherry_pick = "release/12".to_owned();
    let merged = read(PrRead::Merged {
        merged_at: None,
        closes: vec![issue_key("acme/demo", 15)],
    });

    let next = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, crate::domain::examples::agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &merged,
            ctx,
        )
    })
    .unwrap()
    .state
    .unwrap();

    let item = item_of(&next);
    assert_eq!(item.cherry_pick_of, Some(31));
    assert_eq!(
        (item.step, item.step_at.clone()),
        (Some(FlowStep::AfterMerge), Some(now()))
    );
}

/// A second merged read (a resumed Run's follow-up, a late read) never takes the step back
/// from the clean up the first one began.
#[test]
fn a_second_merged_read_keeps_the_clean_up() {
    let (state, inbox) = in_review();
    let merged = read(PrRead::Merged {
        merged_at: None,
        closes: vec![issue_key("acme/demo", 15)],
    });
    let cleaning = apply_at(&state, &inbox, &merged).unwrap().state.unwrap();
    assert_eq!(item_of(&cleaning).step, Some(FlowStep::CleanUp));

    let again = apply_at(&cleaning, &inbox, &merged).and_then(|patch| patch.state);

    let step = again
        .as_ref()
        .map_or(item_of(&cleaning).step, |next| item_of(next).step);
    assert_eq!(step, Some(FlowStep::CleanUp));
}

/// Issue #107: on the Review step the strip's box names the session that runs it, the Claude
/// reviewer, on its model and effort: with no setting the ceiling's, within the bounds.
#[test]
fn the_review_steps_box_names_the_claude_reviewer_and_its_cell() {
    let (state, mut inbox) = running();
    crate::domain::setup_card::examples::review_by(
        &mut inbox,
        &[crate::domain::review::ReviewerSpec::Claude {
            class: None,
            effort: None,
        }],
    );
    let mut state = flows_set_before_the_start(&state, &inbox);
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.step = Some(FlowStep::Review);
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    let session = |state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>| {
        let item = item_of(state);
        let (flow, verdicts) =
            crate::domain::flow::item_verdicts(state, inbox, Some(&item_id(ITEM)), item);
        let session = crate::domain::step_strip::session_of(item, &flow, inbox);
        let strip = strip(
            item,
            (&flow, &verdicts),
            Waits::Nothing,
            session.as_ref(),
            None,
        );
        let current = strip.current.unwrap();
        (current.agent, current.model)
    };

    assert_eq!(
        session(&state, &inbox),
        (
            Some(crate::domain::step_strip::CLAUDE_REVIEWER.to_owned()),
            Some("opus/high".to_owned())
        ),
        "the default ceiling"
    );

    inbox.insert(
        id("1793534400901-settings-c"),
        serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
            "workerFloor": "c1/medium", "workerCeiling": "c2/medium",
            "at": "2026-11-01T12:30:00.000Z", "doneAt": "2026-11-01T12:30:00.000Z", "note": null}))
        .unwrap(),
    );
    assert_eq!(
        session(&state, &inbox).1,
        Some("sonnet/medium".to_owned()),
        "within a lowered ceiling"
    );
}

/// Issue #107: the box marks a session above the limit: the Item's own Worker that started on
/// `c3/high` runs on when the ceiling is lowered to `c2/medium` under it. Within the ceiling
/// it is not marked.
#[test]
fn the_box_marks_a_worker_that_runs_above_a_lowered_ceiling() {
    let (state, mut inbox) = running();
    let mut state = flows_set_before_the_start(&state, &inbox);
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.step = Some(FlowStep::Implement);
    it.tier = Some(crate::domain::examples::cell("c3/high"));
    let box_of = |state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>| {
        let item = item_of(state);
        let (flow, verdicts) =
            crate::domain::flow::item_verdicts(state, inbox, Some(&item_id(ITEM)), item);
        let session = crate::domain::step_strip::session_of(item, &flow, inbox);
        let strip = strip(
            item,
            (&flow, &verdicts),
            Waits::Nothing,
            session.as_ref(),
            None,
        );
        let current = strip.current.unwrap();
        (current.model, current.above_limit)
    };

    assert_eq!(
        box_of(&state, &inbox),
        (Some("opus/high".to_owned()), false),
        "within the default ceiling"
    );

    inbox.insert(
        id("1793534400901-settings-c"),
        serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
            "workerFloor": "c1/medium", "workerCeiling": "c2/medium",
            "at": "2026-11-01T12:30:00.000Z", "doneAt": "2026-11-01T12:30:00.000Z", "note": null}))
        .unwrap(),
    );
    assert_eq!(
        box_of(&state, &inbox),
        (Some("opus/high".to_owned()), true),
        "the session runs on as it started, above the lowered ceiling"
    );
}
