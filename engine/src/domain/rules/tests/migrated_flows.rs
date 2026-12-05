//! User-flow P4 Task 1, Review Focus 1: a store of schema 8 opens with the same behaviour.
//! One Item runs through the old seam (its `repoSetup` doc, as a schema 8 store held it, read
//! before P4) and the new one (the same doc through the schema 9 migration, read from its
//! repository's flows): the same `Work` lists. The expected lists are the ones the old seam
//! gave on `main` before P4 (captured on 5e859b88). Each case differs from what the built-in
//! Feature gives (also captured there), so a value the migration lost fails it.

use super::*;
use crate::domain::design::{GENERATE, route_choice};
use crate::domain::flow::FollowSettings;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::pr_facts::MergeMethod;
use crate::domain::pr_merge::MergeOrder;
use crate::domain::rating::Design;
use crate::domain::worker::Role;
use crate::domain::{FlowId, PrKey, PrNodeId};

/// The `repoSetup` doc of acme/demo as a schema 8 store held it: no reviewer (blocking on
/// Critical findings for one round), rebase, no merge ask, a plan always, "Your instructions"
/// and the design check on.
fn old_setup_doc() -> Value {
    json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"review": {"reviewers": [], "blocksOn": ["critical"], "fixRounds": 1},
            "mergeMethod": "rebase", "mergeAsk": false, "planWhen": "always",
            "instructions": "Keep it small.",
            "design": {"check": true, "system": "packages/ui"}},
        "at": "2026-11-01T11:00:00Z", "doneAt": "2026-11-01T11:00:00Z", "note": null})
}

/// `state` and `inbox` with [`old_setup_doc`] in place of the tests' own flows, through the
/// schema 9 migration.
fn migrated(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let mut stored: BTreeMap<InboxId, Value> = inbox
        .iter()
        .filter(|(_, doc)| !matches!(doc, InboxDoc::Flows { .. }))
        .map(|(id, doc)| (id.clone(), serde_json::to_value(doc).unwrap()))
        .collect();
    stored.insert(id("1793530000000-repoSetup-a"), old_setup_doc());
    // A schema 8 store holds no copy of a flow (D3): the migration takes it.
    let mut state = state.clone();
    for item in state.items.values_mut() {
        item.flow_run = None;
    }
    crate::store::migrated_for_tests(&state, &stored)
}

#[test]
fn a_migrated_store_gives_the_same_work_as_before() {
    // The Worker's READY: the doc names no reviewer, so the push comes, not the Review step's
    // work (the built-in Feature's one Claude reviewer would run).
    let (state, inbox) = migrated(&running().0, &running().1);
    let ready = polled(
        ended_row(),
        "Title: Sort\n\nIt sorts.\nREADY: 3f9a2c1",
        None,
    );
    let patch = apply_at(&state, &inbox, &ready).unwrap();
    assert_eq!(
        patch.work,
        [
            Work::Push {
                item: item_id("acme-demo-15"),
                sha: "3f9a2c1".to_owned(),
                expect: None,
                onto: "worktree-gh-15".to_owned(),
            },
            turn_end_stop()
        ]
    );
    // The dispatch past the gate: `planWhen: always` started each Item's planner first.
    let (state, inbox) = migrated(&past_gate().0, &past_gate().1);
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let planner = |item: &str| Work::Dispatch {
        item: item_id(item),
        port: None,
        stored: None,
        orphan: false,
        kind: StartKind::Agent { role: Role::Plan },
    };
    assert_eq!(
        patch.work,
        [planner("acme-demo-15"), planner("acme-demo-16")]
    );
    // The values the work reads later: the merge, its ask, the review's rounds, the
    // instructions.
    let flow = crate::domain::flow::flow_of(&state, &inbox, "acme/demo", &FlowId::feature());
    assert_eq!(
        (
            flow.merge_method(),
            flow.merge_asks(),
            flow.review().fix_rounds
        ),
        (crate::domain::pr_facts::MergeMethod::Rebase, false, 1)
    );
    assert_eq!(
        flow.settings(BuiltInStep::Implement)
            .and_then(|step| step.instructions.as_deref()),
        Some("Keep it small.")
    );
}

/// The merge (step 13): a green, approved PR merges by rebase with no MERGE? card (the
/// built-in Feature asks MERGE? first).
#[test]
fn a_migrated_store_merges_as_before() {
    let mut ready = super::pr_reads::open_case("ready to merge");
    ready.merge_methods.rebase = true;
    let (state, inbox) = super::pr_reads::in_review();
    let (state, inbox) = migrated(&state, &inbox);

    let patch = apply_at(&state, &inbox, &super::pr_reads::open(ready)).unwrap();

    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(
        patch.work,
        [Work::Merge {
            item: item_id("acme-demo-15"),
            key: PrKey {
                repo: RepoName::new("acme/demo").unwrap(),
                number: 31,
                item: item_id("acme-demo-15"),
            },
            order: MergeOrder {
                pr: PrNodeId::new("PR_kwDOacme12"),
                head: "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0".to_owned(),
                method: MergeMethod::Rebase,
                settings: FollowSettings::defaults(),
                bound: None,
                merge_ask: false,
                without_reviewer: false,
            },
        }]
    );
}

/// The design check (step 4b): an Item whose rating needs a design, its route answered
/// Generate, starts the design Agent (the built-in Feature, with the check off, starts its
/// Worker); the other Item's planner starts as `planWhen: always` says.
#[test]
fn a_migrated_store_starts_the_design_agent_as_before() {
    let (mut state, mut inbox) = past_gate();
    let item = item_id("acme-demo-15");
    state
        .items
        .get_mut(&item)
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .design = Design::Needed;
    let route = route_choice(&state.items[&item], &item, &now());
    inbox.insert(
        id("1793534400301-answer-r"),
        taken_answer("acme-demo-15-1", &route, GENERATE),
    );
    state.questions.insert(qid("acme-demo-15-1"), route);
    let (state, inbox) = migrated(&state, &inbox);

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    let agent = |item: &str, role: Role| Work::Dispatch {
        item: item_id(item),
        port: None,
        stored: None,
        orphan: false,
        kind: StartKind::Agent { role },
    };
    assert_eq!(
        patch.work,
        [
            agent("acme-demo-15", Role::Design),
            agent("acme-demo-16", Role::Plan)
        ]
    );
}
