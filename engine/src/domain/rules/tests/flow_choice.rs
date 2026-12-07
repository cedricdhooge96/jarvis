//! User-flow P4 Task 6: which flow an Item runs (spec §6.3, D4), the user's picks (Add work,
//! the start card's chip, Change flow), and Quick task (§10 rule 12, board 5.8).

use super::*;

use crate::domain::FlowId;
use crate::domain::commands::FLOW_IS_FIXED;
use crate::domain::flow::change_flow_refusal;
use crate::domain::flow::{
    self, NOT_SMALL_AND_CLEAR, SMALL_AND_CLEAR, StepFacts, StepKey, Verdict,
};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::routing::Signals;

const ITEM: &str = "acme-demo-15";

fn flow(id: &str) -> FlowId {
    FlowId::new(id).unwrap()
}

/// The rating of acme/demo#15 with `signals` (size, clarity, risk).
fn rating_with((size, clarity, risk): (&str, &str, &str)) -> crate::domain::Rating {
    let mut rated = rating(15, "c2/medium", "standard", "none");
    rated.questions.clear();
    let signals: Signals = serde_json::from_value(json!({"size": size, "clarity": clarity,
        "novelty": "edit", "risk": risk, "tests": "present"}))
    .unwrap();
    rated.signals = Some(signals);
    rated
}

/// The rating of [`ITEM`] with `signals` landed on `state`.
fn rated_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    signals: (&str, &str, &str),
) -> HudState {
    let done = RatingOutcome::Done {
        rating: rating_with(signals),
        hash: hash("h15"),
        decided: decided(),
    };
    apply_at(state, inbox, &rated_result(ITEM, done))
        .unwrap()
        .state
        .unwrap()
}

/// The flow and why of [`ITEM`] in `state`.
fn flow_of(state: &HudState) -> (Option<&str>, Option<&str>) {
    let item = &state.items[&item_id(ITEM)];
    (
        item.flow.as_ref().map(FlowId::as_str),
        item.flow_proposed.as_deref(),
    )
}

/// D4 at the rating: a small and clear Item is proposed Quick fix, and the Item says why, so the
/// HUD shows "(proposed)"; a later rating proposes again.
#[test]
fn the_rating_proposes_a_flow_and_says_why() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15)]);

    let small = rated_on(&state, &inbox, ("one", "exact", "none"));
    assert_eq!(flow_of(&small), (Some("quick-fix"), Some(SMALL_AND_CLEAR)));

    let risky = rated_on(&small, &inbox, ("one", "exact", "data"));
    assert_eq!(
        flow_of(&risky),
        (Some("feature"), Some(NOT_SMALL_AND_CLEAR))
    );
}

/// A label rule of the repository wins over the rating (D5: Research by a label rule), and a
/// Research proposal reads the issue's comments first, as a Change flow to Research does.
#[test]
fn a_label_rule_proposes_its_flow() {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    state.items.get_mut(&item_id(ITEM)).unwrap().labels = vec!["Investigate".to_owned()];
    inbox.insert(
        id("1793534300000-flows-a"),
        serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
            "layer": {"labelRules": [{"label": "investigate", "flow": "research"}]},
            "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap(),
    );

    let done = RatingOutcome::Done {
        rating: rating_with(("one", "exact", "none")),
        hash: hash("h15"),
        decided: decided(),
    };
    let patch = apply_at(&state, &inbox, &rated_result(ITEM, done)).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(
        flow_of(&next),
        (Some("research"), Some("label investigate"))
    );
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadReport { item, .. } if item.as_str() == ITEM)),
        "{:?}",
        patch.work
    );
}

/// Carry 2 (Task 16, M-3): an explicit pick, Feature included, is the user's: a rating keeps it.
#[test]
fn an_explicit_pick_survives_the_rating() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15)]);
    state.items.get_mut(&item_id(ITEM)).unwrap().flow = Some(flow("feature"));

    let rated = rated_on(&state, &inbox, ("one", "exact", "none"));

    assert_eq!(flow_of(&rated), (Some("feature"), None));
}

/// Add work's picked flow (`addWork.flows`, by the ref as written) is the Item's, the user's
/// own; a ref with no pick takes the proposal at its rating.
#[test]
fn add_work_sets_the_picked_flow() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let add = id("1793534400500-add-work-a");
    let mut doc: InboxDoc = serde_json::from_value(json!({
        "kind": "addWork", "refs": ["Acme/Demo#40", "acme/demo#41"], "hold": false,
        "flows": {"Acme/Demo#40": "quick-task"},
        "items": ["acme-demo-40", "acme-demo-41"],
        "at": NOW, "doneAt": NOW, "note": null
    }))
    .unwrap();
    doc.take(&now(), None);
    inbox.insert(add.clone(), doc);
    let read = |state: &HudState, n: u32| {
        apply_at(
            state,
            &inbox,
            &WorkResult {
                batch: BatchId::loose(),
                outcome: WorkOutcome::RequestRead {
                    request: add.clone(),
                    outcome: Ok(row("acme/demo", n)),
                    hold: Some(false),
                    key: issue_key("acme/demo", n),
                },
            },
        )
        .unwrap()
        .state
        .unwrap()
    };

    let next = read(&read(&state, 40), 41);

    let picked = &next.items[&item_id("acme-demo-40")];
    assert_eq!(
        (
            picked.flow.as_ref().map(FlowId::as_str),
            picked.flow_proposed.as_deref()
        ),
        (Some("quick-task"), None)
    );
    assert_eq!(next.items[&item_id("acme-demo-41")].flow, None);
}

/// Review m7: an Add work pick of a flow the repository does not have is not dropped in
/// silence: the doc's note names it (`<repo> has no flow <id>`), and the Item takes the proposal.
#[test]
fn an_add_work_pick_of_an_unknown_flow_is_noted() {
    let (state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let add = id("1793534400500-add-work-a");
    let mut doc: InboxDoc = serde_json::from_value(json!({
        "kind": "addWork", "refs": ["acme/demo#40"], "hold": false,
        "flows": {"acme/demo#40": "f9"}, "items": ["acme-demo-40"],
        "at": NOW, "doneAt": NOW, "note": null
    }))
    .unwrap();
    doc.take(&now(), None);
    inbox.insert(add.clone(), doc);

    let patch = apply_at(
        &state,
        &inbox,
        &WorkResult {
            batch: BatchId::loose(),
            outcome: WorkOutcome::RequestRead {
                request: add.clone(),
                outcome: Ok(row("acme/demo", 40)),
                hold: Some(false),
                key: issue_key("acme/demo", 40),
            },
        },
    )
    .unwrap();

    assert_eq!(
        patch.state.as_ref().unwrap().items[&item_id("acme-demo-40")].flow,
        None
    );
    let InboxDoc::AddWork { note, .. } = &patch.inbox[&add] else {
        panic!("{patch:?}");
    };
    assert_eq!(note.as_deref(), Some("link 1: acme/demo has no flow f9"));
}

/// Board 4.4: the start card's row chip lists the repository's flows; its answer's `flow` picks
/// one for the row (the Item's flow, no longer proposed), as a changed model chip does.
#[test]
fn the_start_card_row_lists_the_flows_and_its_answer_sets_one() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    for (item, hash_of) in [("acme-demo-15", "h15"), ("acme-demo-16", "h16")] {
        let it = state.items.get_mut(&item_id(item)).unwrap();
        *it = rated(it.clone(), "sonnet/high", "standard", Some(hash_of));
        it.flow = Some(flow("quick-fix"));
        it.flow_proposed = Some(SMALL_AND_CLEAR.to_owned());
    }
    let asked = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let state = asked.state.unwrap();
    let card = qid("b1-1");
    let Question::Start { rows, .. } = &state.questions[&card] else {
        panic!("{:?}", state.questions.get(&card));
    };
    assert_eq!(rows[0].flow.as_str(), "quick-fix");
    assert_eq!(
        rows[0]
            .flows
            .iter()
            .map(|(id, name)| (id.as_str(), name.as_str()))
            .collect::<Vec<_>>(),
        [
            ("feature", "Feature"),
            ("quick-fix", "Quick fix"),
            ("quick-task", "Quick task"),
            ("research", "Research"),
            ("brainstorm", "Brainstorm"),
        ]
    );

    let (doc_id, mut doc) = answer_to(&state, &card, "Start");
    if let InboxDoc::Answer { rows, .. } = &mut doc {
        *rows = serde_json::from_value(
            json!([{"item": "acme-demo-15", "tier": null, "host": null, "flow": "feature"}]),
        )
        .unwrap();
    }
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    let next = patch.state.unwrap();
    let picked = &next.items[&item_id("acme-demo-15")];
    assert_eq!(
        (
            picked.flow.as_ref().map(FlowId::as_str),
            picked.flow_proposed.as_deref()
        ),
        (Some("feature"), None)
    );
    assert_eq!(
        next.items[&item_id("acme-demo-16")]
            .flow
            .as_ref()
            .map(FlowId::as_str),
        Some("quick-fix")
    );
}

/// Review m2: a row whose chip the user sent back as the proposal shows it is the user's pick
/// too, so a later rating before the start does not change a flow the user saw at Start.
#[test]
fn a_start_card_chip_equal_to_the_proposal_is_the_users_pick() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    *it = rated(it.clone(), "sonnet/high", "standard", Some("h15"));
    it.flow = Some(flow("quick-fix"));
    it.flow_proposed = Some(SMALL_AND_CLEAR.to_owned());
    let asked = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let state = asked.state.unwrap();
    let (doc_id, mut doc) = answer_to(&state, &qid("b1-1"), "Start");
    if let InboxDoc::Answer { rows, .. } = &mut doc {
        *rows = serde_json::from_value(
            json!([{"item": ITEM, "tier": null, "host": null, "flow": "quick-fix"}]),
        )
        .unwrap();
    }

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(flow_of(&patch.state.unwrap()), (Some("quick-fix"), None));
}

/// A `changeFlow` command of an Item that started is `invalid` before it is stored ("the flow
/// is fixed once the Item started"), and so is one to a flow the repository does not have; a
/// command that comes in past the start anyway (it raced the start) is noted and changes nothing.
#[test]
fn change_flow_after_the_start_is_invalid() {
    let change = |to: &str| -> InboxDoc {
        serde_json::from_value(
            json!({"kind": "command", "type": "changeFlow", "item": ITEM,
            "flow": to, "at": NOW, "doneAt": null, "note": null}),
        )
        .unwrap()
    };
    let (state, inbox) = past_gate();
    assert_eq!(
        change_flow_refusal(&state, &inbox, &change("quick-task")),
        None
    );
    assert_eq!(
        change_flow_refusal(&state, &inbox, &change("f7")).as_deref(),
        Some("acme/demo has no flow f7")
    );

    let (started, inbox) = dispatched_state();
    assert!(started.items[&item_id(ITEM)].worker.is_some());
    assert_eq!(
        change_flow_refusal(&started, &inbox, &change("quick-task")).as_deref(),
        Some(FLOW_IS_FIXED)
    );
    let (doc_id, _) = command("changeFlow", Some(ITEM));
    let patch = taken_patch(&started, &inbox, &doc_id, &change("quick-task"));
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(FLOW_IS_FIXED));
    assert!(
        patch
            .state
            .is_none_or(|next| next.items[&item_id(ITEM)].flow.is_none())
    );
}

/// Board 5.8: a Quick task has no issue, no claim, no plan and no manual QA. Its verdicts say so
/// (step 1 "no issue"), and its first start sends no claim, though its rating asks a plan.
#[test]
fn a_quick_task_skips_issue_claim_plan_and_qa() {
    let (mut state, inbox) = past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(flow("quick-task"));
    item.rating.as_mut().unwrap().plan = crate::domain::rating::PlanNeed::Needed;
    let quick = flow::of_item(&state, &inbox, &state.items[&item_id(ITEM)]);
    let setup = crate::domain::examples::setup_with(json!({
        "devServer": {"command": "node server.mjs", "port": 4100, "workerPorts": 4}
    }));
    let item = &state.items[&item_id(ITEM)];
    let facts = StepFacts {
        item: Some(item),
        labels: &item.labels,
        rating: item.rating.as_ref(),
        setup: &setup,
        changed_paths: None,
        plan_first: None,
        taken_over: false,
        approved: false,
    };
    let verdicts = flow::verdicts(&quick, &facts);
    let of = |step| {
        verdicts
            .iter()
            .find_map(|(key, verdict)| (*key == StepKey::BuiltIn(step)).then_some(verdict))
            .cloned()
            .unwrap()
    };
    assert_eq!(
        of(BuiltInStep::Issue),
        Verdict::Skipped("no issue".to_owned())
    );
    for step in [BuiltInStep::Claim, BuiltInStep::Plan, BuiltInStep::Qa] {
        assert_eq!(
            of(step),
            Verdict::Skipped("switched off".to_owned()),
            "{step:?}"
        );
    }

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
    let claimed: Vec<&str> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Claim { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        claimed,
        ["acme-demo-16"],
        "only the Feature Item is claimed"
    );
}

/// §10 rule 12: a Quick task always makes its own branch and a new PR. The issue's linked PR
/// the rating found (`resumeBranch`) is not resumed: the publish goes onto the Item's own
/// `worktree-<name>` branch (the first start's prompt: `worker`'s
/// `a_quick_task_first_start_names_no_branch_to_resume`).
#[test]
fn a_quick_task_makes_its_own_branch_and_a_new_pr() {
    use crate::domain::publish::{own_branch, publish_branch, resumed_branch};

    let (mut state, inbox) = past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().resume_branch = "fix-login".to_owned();
    let item = item.clone();
    let feature = flow::of_item(&state, &inbox, &item);
    assert_eq!(
        publish_branch(&item, &feature).as_deref(),
        Some("fix-login"),
        "Feature resumes it"
    );
    assert_eq!(resumed_branch(&item, &feature), Some("fix-login"));

    let mut quick = item.clone();
    quick.flow = Some(flow("quick-task"));
    let quick_flow = flow::of_item(&state, &inbox, &quick);

    assert_eq!(resumed_branch(&quick, &quick_flow), None);
    assert_eq!(publish_branch(&quick, &quick_flow), own_branch(&quick));
    assert_eq!(own_branch(&quick).as_deref(), Some("worktree-gh-15"));
}

/// Ruling R21 (review I1): "a new PR on its own branch" is step 11's value (`linkedPr: new`),
/// not the id `quick-task`: a user flow copied from Quick task (D24, `f1`) carries it and makes
/// its own branch and a new PR; a copy set to `resume` resumes the issue's linked PR.
#[test]
fn a_copy_of_quick_task_makes_its_own_branch_and_a_new_pr() {
    use crate::domain::publish::{own_branch, publish_branch, resumed_branch};

    let (mut state, mut inbox) = past_gate();
    let step_11 = |linked: &str| {
        json!({"kind": "code", "name": format!("Small things ({linked})"), "steps": {
            "issue": {"options": {"kind": "issue", "creation": "noIssue"}},
            "claim": {"on": false}, "plan": {"on": false}, "qa": {"on": false},
            "afterMerge": {"on": false},
            "publish": {"options": {"kind": "openPr", "linkedPr": linked}}}})
    };
    inbox.insert(
        id("1793534300000-flows-c"),
        serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
            "layer": {"flows": {"f1": step_11("new"), "f2": step_11("resume")}},
            "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap(),
    );
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating.as_mut().unwrap().resume_branch = "fix-login".to_owned();
    item.flow = Some(flow("f1"));
    let copy = item.clone();
    let copied = flow::of_item(&state, &inbox, &copy);

    assert_eq!(resumed_branch(&copy, &copied), None);
    assert_eq!(publish_branch(&copy, &copied), own_branch(&copy));

    let mut resumes = copy.clone();
    resumes.flow = Some(flow("f2"));
    let resuming = flow::of_item(&state, &inbox, &resumes);
    assert_eq!(resumed_branch(&resumes, &resuming), Some("fix-login"));
}

/// The rating of [`ITEM`], labelled `label`, landed under a label rule of acme/demo to `to`.
fn labelled_to(label: &str, to: &str) -> Patch {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    state.items.get_mut(&item_id(ITEM)).unwrap().labels = vec![label.to_owned()];
    inbox.insert(
        id("1793534300000-flows-r"),
        serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
            "layer": {"labelRules": [{"label": label, "flow": to}]},
            "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap(),
    );
    let done = RatingOutcome::Done {
        rating: rating_with(("few", "named", "none")),
        hash: hash("h15"),
        decided: decided(),
    };
    apply_at(&state, &inbox, &rated_result(ITEM, done)).unwrap()
}

/// Whether `patch` drafts or creates an issue.
fn makes_an_issue(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::DraftIssue { .. } | Work::CreateIssue { .. }))
}

/// Ruling R22: a label rule may name Quick task. On an Item that has an issue, its step 1 "no
/// issue" means "do not create one": the Item keeps its issue, and nothing drafts or creates one.
#[test]
fn a_label_rule_to_quick_task_leaves_an_issue_items_issue() {
    let patch = labelled_to("chore", "quick-task");

    assert!(!makes_an_issue(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(flow_of(&next), (Some("quick-task"), Some("label chore")));
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.issue_key(), Some(issue_key("acme/demo", 15)));
    assert_eq!(item.request_text, None);
}

/// Ruling R22: a label rule may name Brainstorm. On an Item that has an issue, the issue is its
/// subject: the Item is rated on the issue, keeps it, and no issue is drafted or created (the
/// Brainstorm session itself is Task 8's).
#[test]
fn a_label_rule_to_brainstorm_takes_the_issue_as_its_subject() {
    let patch = labelled_to("brainstorm", "brainstorm");

    assert!(!makes_an_issue(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        flow_of(&next),
        (Some("brainstorm"), Some("label brainstorm"))
    );
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.issue_key(), Some(issue_key("acme/demo", 15)));
    assert_eq!(item.request_text, None);
    assert!(item.rating.is_some(), "rated on its issue");
}
