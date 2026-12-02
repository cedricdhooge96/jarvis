//! User-flow P4 Task 3 (§9.5 Done when, Review Focus 2): a step switched off does not run, a
//! step's Run when decides whether it runs, and the rules, the strip and the Preview read one
//! verdict per step (`flow::verdicts`).

use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::flow::{self, FlowPreview, Verdict};
use crate::domain::flow_step::{BuiltInStep, FlowStep};
use crate::domain::review::{ReviewResult, ReviewerRun, ReviewerSpec};
use crate::domain::step_strip::{Mark, Waits, strip, waits_on_you};
use crate::domain::worker::Role;

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";
const FLOWS_DOC: &str = "1793500000000-flows-acme--demo";

fn claude() -> ReviewerSpec {
    ReviewerSpec::Claude {
        class: None,
        effort: None,
    }
}

/// `inbox` with `patch` over step `step` of acme/demo's flow `flow`, SET HERE: the newest
/// taken `flows` doc of acme/demo (the whole layer) with the step's change merged in.
pub(super) fn set_step(
    inbox: &mut BTreeMap<InboxId, InboxDoc>,
    flow: &str,
    step: &str,
    patch: &Value,
) {
    let doc_id = id(FLOWS_DOC);
    let mut doc = match inbox.get(&doc_id) {
        Some(doc) => serde_json::to_value(doc).unwrap(),
        None => json!({"kind": "flows", "repo": "acme/demo", "layer": {}, "restores": null,
            "imported": false, "at": "2026-11-01T09:00:00.000Z",
            "doneAt": "2026-11-01T09:00:00.000Z", "note": null}),
    };
    let steps = &mut doc["layer"]["flows"][flow]["steps"][step];
    if steps.is_null() {
        *steps = json!({});
    }
    for (field, value) in patch.as_object().unwrap() {
        steps[field] = value.clone();
    }
    inbox.insert(doc_id, serde_json::from_value(doc).unwrap());
}

fn ready(sha: &str) -> WorkResult {
    polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {sha}"),
        None,
    )
}

fn checks_passed(changed: Option<&[&str]>) -> WorkResult {
    result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            result: ChecksResult::Passed,
            ignored: None,
            changed: changed.map(|paths| paths.iter().map(|path| (*path).to_owned()).collect()),
        },
    )
}

fn reviewed_clean() -> WorkResult {
    result(
        START,
        WorkOutcome::Reviewed {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            result: ReviewResult {
                reviewers: vec![ReviewerRun::Ran {
                    name: "claude".to_owned(),
                    findings: Vec::new(),
                }],
            },
            waivers: None,
        },
    )
}

fn runs_review(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::RunReview { .. }))
}

fn runs_checks(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::RunChecks { .. }))
}

fn pushes(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::Push { .. }))
}

/// Whether `patch` asks the session to serve its commit for the QA (`qa-serve:`).
fn serves_qa(patch: &Patch) -> bool {
    patch.work.iter().any(|work| match work {
        Work::Stop { then, .. } => {
            matches!(then.as_deref(), Some(Work::Resume { text, .. }) if text.starts_with("qa-serve:"))
        }
        Work::Resume { text, .. } => text.starts_with("qa-serve:"),
        _ => false,
    })
}

fn claims(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .any(|work| matches!(work, Work::Claim { item, .. } if item.as_str() == ITEM))
}

fn starts_planner(patch: &Patch) -> bool {
    patch.work.iter().any(|work| {
        matches!(work, Work::Dispatch { item, kind, .. }
            if item.as_str() == ITEM && kind.role() == Some(Role::Plan))
    })
}

/// acme-demo-15's Worker running in acme/demo with a Check, a dev server and one Claude
/// reviewer: every step from 8 to 10 has a way to run.
fn running_full() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = running();
    crate::domain::setup_card::examples::review_by(&mut inbox, &[claude()]);
    let state = with_rows(
        &state,
        json!({"checks": ["npm test"],
            "devServer": {"command": "node server.mjs", "port": 4100, "workerPorts": 4}}),
    );
    (state, inbox)
}

fn with_port(mut state: HudState) -> HudState {
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.port = Some(4101);
    state
}

/// acme-demo-15's preview of `flow` in `state`, as `flow.preview` answers it.
fn preview_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    flow: &str,
    labels: &[String],
) -> FlowPreview {
    let key = issue_key("acme/demo", 15);
    flow::preview_issue(
        state,
        inbox,
        (
            &RepoName::new("acme/demo").unwrap(),
            &crate::domain::FlowId::new(flow).unwrap(),
        ),
        &key,
        ("Sort the list", labels),
    )
}

fn row_verdict(preview: &FlowPreview, step: BuiltInStep) -> Verdict {
    preview
        .rows
        .iter()
        .find(|row| row.key == flow::StepKey::BuiltIn(step))
        .map(|row| row.verdict.clone())
        .unwrap()
}

fn skipped(why: &str) -> Verdict {
    Verdict::Skipped(why.to_owned())
}

/// §9.5 Done when: a step switched off does not run, and the preview said so.
#[test]
fn a_step_switched_off_does_not_run_and_the_preview_said_so() {
    let (state, mut inbox) = running_full();
    set_step(&mut inbox, "feature", "checks", &json!({"on": false}));

    let preview = preview_of(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        "feature",
        &[],
    );
    let patch = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap();

    assert_eq!(
        row_verdict(&preview, BuiltInStep::Checks),
        skipped("switched off")
    );
    assert!(!runs_checks(&patch), "{:?}", patch.work);
    assert!(runs_review(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "skipped Checks: switched off"), 1);
}

#[test]
fn review_off_runs_no_reviewer() {
    let (state, mut inbox) = running();
    let bot = ReviewerSpec::PrBot {
        bot: crate::domain::ai_reviewer::AiReviewer::Copilot,
    };
    crate::domain::setup_card::examples::review_by(&mut inbox, &[claude(), bot]);
    set_step(&mut inbox, "feature", "review", &json!({"on": false}));

    let patch = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap();

    assert!(!runs_review(&patch), "{:?}", patch.work);
    assert!(pushes(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "skipped Review: switched off"), 1);
    // The PR bot of a switched-off Review step is not asked either.
    let flow = flow::of_item(&next, &inbox, &next.items[&item_id(ITEM)]);
    assert_eq!(flow.copilot_rule(), CopilotRule::Never);
}

#[test]
fn qa_off_asks_no_qa_card() {
    let (state, mut inbox) = running_full();
    let state = with_port(state);
    set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    set_step(&mut inbox, "feature", "review", &json!({"on": false}));
    let on = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap();
    assert!(serves_qa(&on), "QA on serves: {:?}", on.work);
    set_step(&mut inbox, "feature", "qa", &json!({"on": false}));

    let patch = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap();

    assert!(!serves_qa(&patch), "{:?}", patch.work);
    assert!(pushes(&patch), "{:?}", patch.work);
    assert_eq!(
        lines_of(
            &patch.state.unwrap(),
            ITEM,
            "skipped Manual QA: switched off"
        ),
        1
    );
}

#[test]
fn claim_off_assigns_nobody() {
    let (state, mut inbox) = past_gate();
    let on = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    assert!(claims(&on), "a claim when on: {:?}", on.work);
    set_step(&mut inbox, "feature", "claim", &json!({"on": false}));

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert!(dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
    assert!(!claims(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        lines_of(&next, ITEM, "skipped Claim on the board: switched off"),
        1
    );
    assert_eq!(next.items[&item_id(ITEM)].step, Some(FlowStep::Implement));
}

/// Step 5 runs when the rating asks (Feature's default) and only then.
#[test]
fn plan_runs_when_the_rating_asks() {
    let (mut state, inbox) = past_gate();
    let settled = result(START, WorkOutcome::Settled);
    let not_asked = apply_at(&state, &inbox, &settled).unwrap();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .plan = crate::domain::rating::PlanNeed::Needed;

    let asked = apply_at(&state, &inbox, &settled).unwrap();

    assert!(!starts_planner(&not_asked), "{:?}", not_asked.work);
    assert!(starts_planner(&asked), "{:?}", asked.work);
}

/// Task 1's carry: `planWhen: never` migrated as step 5 off; the Item's "Plan first" still
/// plans it.
#[test]
fn plan_first_still_plans_with_step_5_off() {
    let (state, mut inbox) = past_gate();
    set_step(&mut inbox, "feature", "plan", &json!({"on": false}));
    let settled = result(START, WorkOutcome::Settled);
    assert!(!starts_planner(
        &apply_at(&state, &inbox, &settled).unwrap()
    ));
    let plan_first: InboxDoc = serde_json::from_value(json!({
        "kind": "command", "type": "plan", "item": ITEM, "on": true,
        "at": NOW, "doneAt": NOW, "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400100-command-p"), plan_first);

    let patch = apply_at(&state, &inbox, &settled).unwrap();

    assert!(starts_planner(&patch), "{:?}", patch.work);
}

#[test]
fn run_when_label_holds_only_for_that_label() {
    let (state, mut inbox) = running_full();
    set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"runWhen": {"kind": "label", "label": "needs-review"}}),
    );
    let mut labelled = state.clone();
    labelled.items.get_mut(&item_id(ITEM)).unwrap().labels = vec!["needs-review".to_owned()];

    let other = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap();
    let with_label = apply_at(
        &flows_set_before_the_start(&labelled, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap();

    assert!(!runs_review(&other), "{:?}", other.work);
    assert_eq!(
        lines_of(
            &other.state.unwrap(),
            ITEM,
            "skipped Review: runs when the Item has the label needs-review"
        ),
        1
    );
    assert!(runs_review(&with_label), "{:?}", with_label.work);
}

/// D12: a paths rule (step 8 and later) reads the change the Checks' diff read.
#[test]
fn run_when_paths_reads_the_change() {
    let (state, mut inbox) = running_full();
    set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"runWhen": {"kind": "paths", "paths": ["src/**"]}}),
    );
    let checking = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap()
    .state
    .unwrap();

    let docs_only = apply_at(
        &flows_set_before_the_start(&checking, &inbox),
        &inbox,
        &checks_passed(Some(&["docs/a.md"])),
    )
    .unwrap();
    let in_src = apply_at(
        &flows_set_before_the_start(&checking, &inbox),
        &inbox,
        &checks_passed(Some(&["src/a.rs"])),
    )
    .unwrap();
    let unread = apply_at(
        &flows_set_before_the_start(&checking, &inbox),
        &inbox,
        &checks_passed(None),
    )
    .unwrap();

    assert!(!runs_review(&docs_only), "{:?}", docs_only.work);
    assert_eq!(
        lines_of(
            &docs_only.state.unwrap(),
            ITEM,
            "skipped Review: runs when the change touches src/**"
        ),
        1
    );
    assert!(runs_review(&in_src), "{:?}", in_src.work);
    // A diff that did not read is no reason to skip: the step runs.
    assert!(runs_review(&unread), "{:?}", unread.work);
}

#[test]
fn run_when_size_reads_the_rating() {
    let (state, mut inbox) = running_full();
    set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"runWhen": {"kind": "sizeAtLeast", "size": "many"}}),
    );
    let sized = |state: &HudState, size: &str| {
        let mut state = flows_set_before_the_start(state, &inbox);
        state
            .items
            .get_mut(&item_id(ITEM))
            .unwrap()
            .rating
            .as_mut()
            .unwrap()
            .signals = Some(
            serde_json::from_value(json!({"size": size, "clarity": "named",
                "novelty": "extend", "risk": "none", "tests": "present"}))
            .unwrap(),
        );
        state
    };

    let small = apply_at(&sized(&state, "few"), &inbox, &ready(SHA)).unwrap();
    let big = apply_at(&sized(&state, "many"), &inbox, &ready(SHA)).unwrap();

    assert!(!runs_review(&small), "{:?}", small.work);
    assert!(runs_review(&big), "{:?}", big.work);
}

/// D12, D22: a rule the engine cannot read yet (no rating) depends on it in the preview.
#[test]
fn a_rule_not_readable_yet_depends_on_it_in_the_preview() {
    let (mut state, mut inbox) = running_full();
    set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"runWhen": {"kind": "sizeAtLeast", "size": "few"}}),
    );
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.rating = None;

    let preview = preview_of(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        "feature",
        &[],
    );

    assert_eq!(
        row_verdict(&preview, BuiltInStep::Review),
        Verdict::DependsOn("the rating: runs when the size is at least few".to_owned())
    );
    assert_eq!(
        row_verdict(&preview, BuiltInStep::Plan),
        Verdict::DependsOn("the rating: runs when the rating asks for a plan".to_owned())
    );
}

/// D22: the preview walks the flow on the issue's facts; it changes no state and makes no
/// rating (the reply's own path is pinned in `engine/tests/run_flows.rs`).
#[test]
fn the_preview_runs_nothing_and_never_rates() {
    let (mut state, inbox) = past_gate();
    state.items.get_mut(&item_id(ITEM)).unwrap().rating = None;
    let before = state.clone();

    let preview = preview_of(&state, &inbox, "feature", &["bug".to_owned()]);

    assert_eq!(state, before);
    assert_eq!(preview.title, "#15 Sort the list");
    assert_eq!(preview.rows.len(), 16);
    assert_eq!(preview.needs_you, ["Start", "Merge"]);
}

/// One sample Item of the agreement test: its name and how it changes acme-demo-15.
type Sample = (&'static str, fn(&mut crate::domain::Item));

/// The agreement test's samples (Review Focus 2): a plain rating, a small one, one with a
/// label, one with `plan: needed`, one with `design: needed`.
const SAMPLES: [Sample; 5] = [
    ("plain", |_| {}),
    ("small", |item| {
        item.rating.as_mut().unwrap().signals = Some(
            serde_json::from_value(json!({"size": "one", "clarity": "exact",
                "novelty": "edit", "risk": "none", "tests": "present"}))
            .unwrap(),
        );
    }),
    ("labelled", |item| item.labels = vec!["bug".to_owned()]),
    ("plan needed", |item| {
        item.rating.as_mut().unwrap().plan = crate::domain::rating::PlanNeed::Needed;
    }),
    ("design needed", |item| {
        item.rating.as_mut().unwrap().design = crate::domain::rating::Design::Needed;
    }),
];

/// The agreement test's flow changes over the built-in flows: none; a label rule (step 9 runs
/// when the Item has the label `bug`); step 4b on.
type Variant = (&'static str, &'static str, fn() -> Value);

const VARIANTS: [Variant; 3] = [
    ("as built", "", || json!({})),
    (
        "label rule",
        "review",
        || json!({"runWhen": {"kind": "label", "label": "bug"}}),
    ),
    ("design on", "design", || json!({"on": true})),
];

/// `state` with acme-demo-15 on the flow `flow_id`, changed by `sample`.
fn on_flow(mut state: HudState, flow_id: &str, sample: fn(&mut crate::domain::Item)) -> HudState {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(crate::domain::FlowId::new(flow_id).unwrap());
    sample(item);
    state
}

/// The preview's word on `step` for acme-demo-15 in `state`: whether it runs.
fn previewed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    flow_id: &str,
    step: BuiltInStep,
) -> bool {
    let labels = state.items[&item_id(ITEM)].labels.clone();
    !row_verdict(&preview_of(state, inbox, flow_id, &labels), step).is_skipped()
}

/// Steps 4, 4b and 5 at the first start; the claim, when the planner starts first, at the
/// Worker's first start after the plan is approved.
fn agree_at_the_start(case: &str, flow_id: &str, sample: Sample, variant: &(&str, Value)) {
    let (gate, mut inbox) = past_gate();
    crate::domain::setup_card::examples::review_by(&mut inbox, &[claude()]);
    if !variant.0.is_empty() {
        set_step(&mut inbox, flow_id, variant.0, &variant.1);
    }
    let gate = on_flow(gate, flow_id, sample.1);
    let first = apply_at(&gate, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let planned = starts_planner(&first);
    assert_eq!(
        previewed(&gate, &inbox, flow_id, BuiltInStep::Plan),
        planned,
        "{case}: plan"
    );
    let item = &gate.items[&item_id(ITEM)];
    assert_eq!(
        previewed(&gate, &inbox, flow_id, BuiltInStep::Design),
        crate::domain::dispatch::takes_the_design_route(&gate, &inbox, item),
        "{case}: design"
    );
    let at_the_worker = if planned {
        let mut approved = gate.clone();
        let item = approved.items.get_mut(&item_id(ITEM)).unwrap();
        let mut plan = crate::domain::planner::WorkPlan::written("1. Sort.".to_owned(), None);
        plan.approved = Some(crate::domain::planner::PlanApprover::User);
        item.plan = Some(plan);
        apply_at(&approved, &inbox, &result(START, WorkOutcome::Settled)).unwrap()
    } else {
        first
    };
    if crate::domain::dispatch::takes_the_design_route(&gate, &inbox, item) {
        return;
    }
    assert_eq!(
        previewed(&gate, &inbox, flow_id, BuiltInStep::Claim),
        claims(&at_the_worker),
        "{case}: claim {:?}",
        at_the_worker.work
    );
}

/// Steps 8, 9 and 10: the Worker's `READY:` and what follows.
fn agree_on_the_change(case: &str, flow_id: &str, sample: Sample, variant: &(&str, Value)) {
    let (state, mut inbox) = running_full();
    if !variant.0.is_empty() {
        set_step(&mut inbox, flow_id, variant.0, &variant.1);
    }
    let state = with_port(on_flow(state, flow_id, sample.1));
    let runs = |step| previewed(&state, &inbox, flow_id, step);
    let mut patch = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    let checked = runs_checks(&patch);
    assert_eq!(runs(BuiltInStep::Checks), checked, "{case}: checks");
    if checked {
        let next = patch.state.unwrap();
        patch = apply_at(&next, &inbox, &checks_passed(Some(&["src/a.rs"]))).unwrap();
    }
    let reviewed = runs_review(&patch);
    assert_eq!(runs(BuiltInStep::Review), reviewed, "{case}: review");
    if reviewed {
        let next = patch.state.unwrap();
        patch = apply_at(&next, &inbox, &reviewed_clean()).unwrap();
    }
    assert_eq!(runs(BuiltInStep::Qa), serves_qa(&patch), "{case}: QA");
}

/// Steps 12, 13 and 14 on the Item's PR (Ruling R3): a red read sends a fix round, a ready
/// read asks MERGE? (or merges), a merge starts the rating's cherry-pick.
fn agree_on_the_pr(case: &str, flow_id: &str, sample: Sample, variant: &(&str, Value)) {
    let (state, mut inbox) = super::pr_reads::in_review();
    if !variant.0.is_empty() {
        set_step(&mut inbox, flow_id, variant.0, &variant.1);
    }
    let mut state = on_flow(state, flow_id, sample.1);
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .cherry_pick = "release/12".to_owned();
    let runs = |step| previewed(&state, &inbox, flow_id, step);
    let red = super::pr_reads::open(super::pr_reads::open_case("red and pending checks"));
    let fixed = apply_at(&state, &inbox, &red).is_some_and(|patch| {
        patch.work.iter().any(|work| {
            matches!(
                work,
                Work::Resume { .. } | Work::Stop { .. } | Work::Dispatch { .. }
            )
        })
    });
    assert_eq!(runs(BuiltInStep::Follow), fixed, "{case}: follow");
    // A `design: needed` rating's PR is checked against its design first (G4), before the
    // merge: that read asks no merge either way.
    if sample.0 != "design needed" {
        let ready = super::pr_reads::open(super::pr_reads::open_case("ready to merge"));
        let merges = apply_at(&state, &inbox, &ready).is_some_and(|patch| {
            !patch.asked.is_empty() || super::pr_reads::merge_of(&patch.work).is_some()
        });
        assert_eq!(runs(BuiltInStep::Merge), merges, "{case}: merge");
    }
    let merged = result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(crate::domain::pr_facts::PrRead::Merged {
                merged_at: None,
                closes: vec![issue_key("acme/demo", 15)],
            }),
        },
    );
    let picked = apply_at(&state, &inbox, &merged).is_some_and(|patch| {
        patch.work.iter().any(|work| match work {
            Work::Stop { then, .. } => matches!(
                then.as_deref(),
                Some(Work::Dispatch {
                    kind: StartKind::CherryPick { .. },
                    ..
                })
            ),
            Work::Dispatch { kind, .. } => matches!(kind, StartKind::CherryPick { .. }),
            _ => false,
        })
    });
    assert_eq!(
        runs(BuiltInStep::AfterMerge),
        picked,
        "{case}: after the merge"
    );
}

/// Review Focus 2: over every built-in code flow, as built and with a label rule and 4b on,
/// and the sample Items (a plain rating, a small one, one with a label, `plan: needed`,
/// `design: needed`), what the preview says of the steps a switch, a Run when or a reason can
/// leave out (4, 4b, 5, 8, 9, 10, 12, 13, 14) is what the rules do. The request-born Item (no
/// issue) is [`the_preview_and_the_rules_agree_on_an_item_with_no_issue`].
#[test]
fn the_preview_and_the_rules_agree_on_every_built_in_flow() {
    for flow_id in ["feature", "quick-fix", "quick-task"] {
        for (variant, step, patch) in VARIANTS {
            for sample in SAMPLES {
                let case = format!("{flow_id}, {variant}, {}", sample.0);
                let variant = (step, patch());
                agree_at_the_start(&case, flow_id, sample, &variant);
                agree_on_the_change(&case, flow_id, sample, &variant);
                agree_on_the_pr(&case, flow_id, sample, &variant);
            }
        }
    }
}

/// Review Focus 2's "no issue" sample: a request-born Item's steps 1 and 4 are skipped with
/// "no issue", and its first start claims nothing.
#[test]
fn the_preview_and_the_rules_agree_on_an_item_with_no_issue() {
    let (mut state, inbox) = past_gate();
    state.items.shift_remove(&item_id("acme-demo-16"));
    let req = item_id("acme-demo-req-1");
    state.items.insert(
        req.clone(),
        rated(
            crate::domain::carry::examples::request("acme/demo", 1, "Add a CSV export"),
            "sonnet/high",
            "standard",
            Some("r1"),
        ),
    );
    let item = &state.items[&req];
    let (_, verdicts) = flow::item_verdicts(&state, &inbox, Some(&req), item);
    let verdict = |step| {
        verdicts
            .iter()
            .find(|(key, _)| *key == flow::StepKey::BuiltIn(step))
            .map(|(_, verdict)| verdict.clone())
            .unwrap()
    };

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    assert_eq!(verdict(BuiltInStep::Issue), skipped("no issue"));
    assert_eq!(verdict(BuiltInStep::Claim), skipped("no issue"));
    assert!(
        dispatches(&patch).contains(&req.as_str()),
        "{:?}",
        patch.work
    );
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Claim { item, .. } if *item == req)),
        "{:?}",
        patch.work
    );
}

/// Fix round 1, I2: a paths rule on step 8 reads the change of the commit at hand: commit 1
/// touches only `docs/`, and a later commit in `ui/` still runs the Checks.
#[test]
fn a_paths_rule_on_checks_reads_each_commit() {
    let (state, mut inbox) = running_full();
    set_step(
        &mut inbox,
        "feature",
        "checks",
        &json!({"runWhen": {"kind": "paths", "paths": ["ui/**"]}}),
    );
    let first = apply_at(&state, &inbox, &ready(SHA)).unwrap();
    assert!(runs_checks(&first), "not read yet: the Checks run");
    let checked = apply_at(
        &first.state.unwrap(),
        &inbox,
        &checks_passed(Some(&["docs/a.md"])),
    )
    .unwrap()
    .state
    .unwrap();
    let mut again = checked.clone();
    let worker = again
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.pending = None;
    worker.last_result = None;

    let second = apply_at(&again, &inbox, &ready("4b5c6d7")).unwrap();

    assert!(runs_checks(&second), "{:?}", second.work);
}

/// Fix round 1, m4: a skipped step's line is written once, over two commits.
#[test]
fn a_skipped_line_is_written_once_over_two_commits() {
    let (state, mut inbox) = running_full();
    set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    set_step(&mut inbox, "feature", "review", &json!({"on": false}));
    let first = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap()
    .state
    .unwrap();
    let mut again = first.clone();
    let worker = again
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.pending = None;
    worker.last_result = None;

    let second = apply_at(
        &flows_set_before_the_start(&again, &inbox),
        &inbox,
        &ready("4b5c6d7"),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(lines_of(&second, ITEM, "skipped Checks: switched off"), 1);
    assert_eq!(lines_of(&second, ITEM, "skipped Review: switched off"), 1);
}

/// Fix round 1, m1: a Run when on step 9 that does not hold asks no Copilot either.
#[test]
fn a_review_run_when_that_does_not_hold_asks_no_copilot() {
    let (state, mut inbox) = running();
    let bot = ReviewerSpec::PrBot {
        bot: crate::domain::ai_reviewer::AiReviewer::Copilot,
    };
    crate::domain::setup_card::examples::review_by(&mut inbox, &[claude(), bot]);
    set_step(
        &mut inbox,
        "feature",
        "review",
        &json!({"runWhen": {"kind": "label", "label": "needs-review"}}),
    );
    let mut state = state;
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .copilot = true;
    let pushing = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &ready(SHA),
    )
    .unwrap()
    .state
    .unwrap();
    let pushed = result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM),
            outcome: crate::domain::publish::PushOutcome::Pushed {
                branch: "worktree-gh-15".to_owned(),
                head: "3f9a2c1d0e5f".to_owned(),
                committed_on: None,
                template: None,
            },
        },
    );

    let patch = apply_at(
        &flows_set_before_the_start(&pushing, &inbox),
        &inbox,
        &pushed,
    )
    .unwrap();

    let opened = patch
        .work
        .iter()
        .find_map(|work| match work {
            Work::OpenPr { ai, .. } => Some(*ai),
            _ => None,
        })
        .unwrap_or_else(|| panic!("an OpenPr: {:?}", patch.work));
    assert_eq!(opened, None);
}

/// Fix round 1, m2: the step the Item is on keeps its own mark over "skipped" (its Run when
/// changed while the Item is on it).
#[test]
fn the_items_own_mark_wins_over_skipped() {
    let (state, inbox) = running_full();
    let checking = apply_at(&state, &inbox, &ready(SHA))
        .unwrap()
        .state
        .unwrap();
    let mut inbox = inbox;
    set_step(&mut inbox, "feature", "checks", &json!({"on": false}));
    let item = &checking.items[&item_id(ITEM)];

    let (flow, verdicts) = flow::item_verdicts(&checking, &inbox, Some(&item_id(ITEM)), item);
    let strip = strip(item, (&flow, &verdicts), Waits::Nothing, None, None);

    let mark = strip
        .marks
        .iter()
        .find(|mark| mark.key == flow::StepKey::BuiltIn(BuiltInStep::Checks))
        .unwrap();
    assert_eq!(mark.mark, Mark::Current);
}

/// Review Focus 2: no rule reads a step's switch but `flow::verdicts`. Outside `flow.rs`, no
/// domain file reads `.on` of a step's settings, `is_on`, or the accessors that folded the
/// switch before P4 Task 3 (`plan_rule()`, `.design()`); in `flow.rs`, only the verdict's code
/// and the doc rules (`refusals`, the view) read it.
#[test]
fn no_rule_reads_on_but_verdicts() {
    let forbidden =
        regex::Regex::new(r"\.is_on\(|settings\.on\b|\.plan_rule\(\)|\.design\(\)|checks_design\(")
            .unwrap();
    let mut readers = Vec::new();
    for (path, text) in crate::domain::examples::domain_rule_texts() {
        if path.ends_with("flow.rs") || path.contains("flow/") {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or_default();
            if forbidden.is_match(code) {
                readers.push(format!("{path}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(readers.is_empty(), "{readers:#?}");
    // In `flow.rs`, each read of `.on` is in the verdict's code, the doc rules (and
    // `may_be_skipped`, their rule that an on step needs a step, which the Ask me and failure
    // cards read too, P4 Task 4).
    let allowed = [
        "built_in_verdict",
        "own_verdict",
        "switched_off",
        "flow_refusals",
        "run_when_refusal",
        "may_be_skipped",
        // A layer over another (Export's own layer, P4 Task 11): the value, not the switch.
        "merge_patch",
    ];
    let flow_text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/domain/flow.rs"),
    )
    .unwrap();
    let code = flow_text.split("\n#[cfg(test)]").next().unwrap();
    let fn_name = regex::Regex::new(r"\bfn (\w+)").unwrap();
    let switch = regex::Regex::new(r"\.on\b").unwrap();
    let mut within = String::new();
    let mut strays = Vec::new();
    for (n, line) in code.lines().enumerate() {
        let code = line.split("//").next().unwrap_or_default();
        if let Some(found) = fn_name.captures(code) {
            within = found[1].to_owned();
        }
        if switch.is_match(code) && !allowed.contains(&within.as_str()) {
            strays.push(format!("flow.rs:{}: {within}: {}", n + 1, line.trim()));
        }
    }
    assert!(strays.is_empty(), "{strays:#?}");
}

#[test]
fn the_strip_marks_a_switched_off_step_skipped() {
    let (state, mut inbox) = running_full();
    set_step(&mut inbox, "feature", "review", &json!({"on": false}));
    let item = &state.items[&item_id(ITEM)];

    let (flow, verdicts) = flow::item_verdicts(&state, &inbox, Some(&item_id(ITEM)), item);
    let strip = strip(
        item,
        (&flow, &verdicts),
        waits_on_you(&state, &inbox, &item_id(ITEM)),
        None,
        None,
    );

    let mark = strip
        .marks
        .iter()
        .find(|mark| mark.key == flow::StepKey::BuiltIn(BuiltInStep::Review))
        .unwrap();
    assert_eq!(mark.mark, Mark::Skipped);
    assert_eq!(mark.number, "9");
    assert_eq!(strip.marks.len(), flow.steps.len());
}
