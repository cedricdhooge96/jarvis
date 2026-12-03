//! Issue #94: two Items of one batch plan to change the same file. The second Plan card names
//! the first Item and the files; Run after holds the second Worker until the first PR merged.

use super::plan_review::{ITEM, doubt_of, plan_done, plan_of, planner_running, reviewed, verdict};
use super::*;
use crate::domain::plan_files::{NOTHING_TO_RUN_AFTER, PlanOverlap, RUNS_AFTER_THIS_ONE};
use crate::domain::plan_review::Verdict;
use crate::domain::planner::{PlanApprover, WorkPlan};

/// The other Item of the batch.
const OTHER: &str = "acme-demo-16";

/// A plan that lists `files` under `### Files`.
fn plan_with(files: &str) -> String {
    format!(
        "1. Add the filter to the list.\n\n## Detail\n\n### Files\n{}",
        files.trim_end()
    )
}

/// acme-demo-15's plan: it makes the new test file and edits the list.
fn ours() -> String {
    plan_with("- makes: src/list.test.ts\n- edits: src/list.ts\n")
}

/// The other Item's plan, approved by the user: it changes `files`.
fn approved(files: &str) -> WorkPlan {
    let mut plan = WorkPlan::written(plan_with(files), None);
    plan.reviewing = None;
    plan.approved = Some(PlanApprover::User);
    plan
}

/// [`planner_running`] with acme-demo-16's plan approved on `files`, then acme-demo-15's
/// planner ended on [`ours`] and its reviewer approved: the state and the Plan card's id.
fn card_beside(files: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (asked, inbox) = reviewed_beside(files, None);
    let (qid, _) = doubt_of(&asked);
    (asked, inbox, qid)
}

/// [`card_beside`]'s state, with acme-demo-15 on `flow` (none: its own), after its review:
/// the patch's state.
fn reviewed_beside(files: &str, flow: Option<&str>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = planner_running();
    if let Some(flow) = flow {
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.flow = Some(crate::domain::FlowId::new(flow).unwrap());
        item.flow_run = None;
        let copy = crate::domain::flow::of_item(&state, &inbox, &state.items[&item_id(ITEM)]);
        state.items.get_mut(&item_id(ITEM)).unwrap().flow_run = Some(std::sync::Arc::new(copy));
    }
    let other = state.items.get_mut(&item_id(OTHER)).unwrap();
    other.plan = Some(approved(files));
    let text = ours();
    let planned = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), &plan_done(&text), None),
    )
    .unwrap()
    .state
    .unwrap();
    let asked = apply_at(
        &planned,
        &inbox,
        &reviewed(0, &text, Ok(verdict(Verdict::Approve, &[]))),
    )
    .unwrap()
    .state
    .unwrap();
    (asked, inbox)
}

/// The overlaps the Plan card `qid` of `state` shows.
fn overlaps_of(state: &HudState, qid: &QuestionId) -> Vec<PlanOverlap> {
    let Question::Plan { card, .. } = &state.questions[qid] else {
        panic!("a plan card")
    };
    card.overlaps.clone()
}

/// `planAnswer` Approve with Run after to the card `qid`.
fn run_after_answer(state: &HudState, qid: &QuestionId) -> (InboxId, InboxDoc) {
    let (doc_id, doc) = plan_answer_to(state, qid, "approve", None, &[]);
    let mut value = serde_json::to_value(&doc).unwrap();
    value["runAfter"] = json!(true);
    (doc_id, serde_json::from_value(value).unwrap())
}

/// Whether `patch` starts acme-demo-15's own Worker.
fn starts_ours(patch: &Patch) -> bool {
    dispatches(patch).contains(&ITEM)
}

/// Two plans that make the same new file: the second card names the first Item and the file.
#[test]
fn two_plans_that_make_the_same_file_show_the_overlap() {
    let (state, _, qid) = card_beside("- makes: `src/list.test.ts`\n- edits: src/other.ts\n");

    assert_eq!(
        overlaps_of(&state, &qid),
        [PlanOverlap {
            item: item_id(OTHER),
            name: "#16".to_owned(),
            title: state.items[&item_id(OTHER)].title.clone(),
            files: vec!["src/list.test.ts".to_owned()],
        }]
    );
}

/// Two plans that change no file in common: the card shows no overlap.
#[test]
fn two_plans_on_other_files_show_no_overlap() {
    let (state, _, qid) = card_beside("- edits: src/other.ts\n");

    assert_eq!(overlaps_of(&state, &qid), []);
}

/// Run after approves the plan, and the Worker waits: its `next` names the first Item.
#[test]
fn run_after_holds_the_worker_and_names_the_first_item() {
    let (state, inbox, qid) = card_beside("- makes: src/list.test.ts\n");
    let (doc_id, doc) = run_after_answer(&state, &qid);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(!starts_ours(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let plan = plan_of(&next);
    assert_eq!(plan.approved, Some(PlanApprover::User));
    assert_eq!(plan.runs_after, [item_id(OTHER)]);
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some("waits for the PR of #16 to merge")
    );
}

/// Once the first Item's PR merged, the second Item's Worker starts.
#[test]
fn the_worker_starts_once_the_first_item_merged() {
    let (state, inbox, qid) = card_beside("- makes: src/list.test.ts\n");
    let (doc_id, doc) = run_after_answer(&state, &qid);
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox.clone());
    let mut waiting = patch.state.unwrap();
    let other = waiting.items.get_mut(&item_id(OTHER)).unwrap();
    other.class = Class::Done;
    other.worker = None;

    let settled = apply_at(&waiting, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(starts_ours(&settled), "{:?}", settled.work);
}

/// Run at the same time is a plain Approve: the Worker starts at once.
#[test]
fn run_at_the_same_time_starts_the_worker() {
    let (state, inbox, qid) = card_beside("- makes: src/list.test.ts\n");
    let (doc_id, doc) = plan_answer_to(&state, &qid, "approve", None, &[]);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(starts_ours(&patch), "{:?}", patch.work);
}

/// Run after on a card with no overlap, or one whose Item runs after this one now, is taken
/// with its note and the card is asked again: nothing starts, nothing waits.
#[test]
fn run_after_with_no_item_or_a_circle_asks_the_card_again() {
    let (state, inbox, qid) = card_beside("- edits: src/other.ts\n");
    let (doc_id, doc) = run_after_answer(&state, &qid);
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(NOTHING_TO_RUN_AFTER)
    );
    assert_eq!(patch.asked.len(), 1);

    let (mut state, inbox, qid) = card_beside("- makes: src/list.test.ts\n");
    let other = state.items.get_mut(&item_id(OTHER)).unwrap();
    other.plan.as_mut().unwrap().runs_after = vec![item_id(ITEM)];
    let (doc_id, doc) = run_after_answer(&state, &qid);
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(RUNS_AFTER_THIS_ONE)
    );
    assert_eq!(patch.asked.len(), 1);
    assert_eq!(
        plan_of(&patch.state.unwrap()).runs_after,
        Vec::<ItemId>::new()
    );
}

/// On a step 5 set to Automatic (Quick fix), an overlap still asks the card: the user knows of
/// it before the second Worker starts. With no overlap the reviewer's approve starts it.
#[test]
fn an_overlap_asks_the_card_on_automatic_too() {
    let (state, _) = reviewed_beside(
        "- makes: src/list.test.ts
",
        Some("quick-fix"),
    );
    let (qid, _) = doubt_of(&state);
    assert_eq!(overlaps_of(&state, &qid).len(), 1);
    assert_eq!(plan_of(&state).approved, None);

    let (state, _) = reviewed_beside(
        "- edits: src/other.ts
",
        Some("quick-fix"),
    );
    assert_eq!(plan_of(&state).approved, Some(PlanApprover::Automatic));
}
