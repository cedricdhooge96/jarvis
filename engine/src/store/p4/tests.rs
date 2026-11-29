//! Schema 8 to 9 (user-flow P4 Task 1): each row of the plan's migration table, on
//! `fixtures/stores/schema-8-flows.json` (a store `main`'s build left: a Setup that sets every
//! moved row, a `repoSettings` doc that sets every setting, an old prompt override per step, a
//! Feature Item at Implement and a hand-off Item with its cause Agent).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::domain::flow::{self, Decides, FlowSource, ResolvedFlow, RunWhen, StepOptions};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::pr_facts::MergeMethod;
use crate::domain::prompt::PromptStep;
use crate::domain::repo_settings::{
    CherryPickMerge, ConflictWay, MissingApprovals, OtherPrs, RaterAccess, RaterEffort,
};
use crate::domain::routing::ModelClass;
use crate::domain::{Class, FlowId, HudState, InboxDoc, InboxId, ItemId, Work};

const FIXTURE: &[u8] = include_bytes!("../../../../fixtures/stores/schema-8-flows.json");

/// The fixture as this build reads it.
fn opened() -> super::super::StoreFile {
    read(FIXTURE).unwrap()
}

/// `bytes` read as this build reads a `store.json`, its migration at a fixed time.
fn read(bytes: &[u8]) -> Result<super::super::StoreFile, String> {
    let now = crate::domain::Timestamp::new("2026-11-27T10:00:00.000Z").unwrap();
    super::super::parse(bytes, &now)
}

/// The flow `id` of acme/demo in `file`.
fn flow_in(file: &super::super::StoreFile, id: &str) -> ResolvedFlow {
    flow::flow_of(
        &file.hud,
        &file.inbox,
        "acme/demo",
        &FlowId::new(id).unwrap(),
    )
}

fn options(flow: &ResolvedFlow, step: BuiltInStep) -> StepOptions {
    flow.settings(step).unwrap().options.clone()
}

const CODE_FLOWS: [&str; 3] = ["feature", "quick-fix", "quick-task"];

/// A schema 8 store with acme/demo's newest taken `repoSetup` doc `rows`, read as schema 9.
fn with_rows(rows: &Value) -> super::super::StoreFile {
    let mut store: Value = serde_json::from_slice(FIXTURE).unwrap();
    store["inbox"]["1793534400010-repoSetup-m"]["rows"] = rows.clone();
    read(&serde_json::to_vec(&store).unwrap()).unwrap()
}

#[test]
fn each_migrated_setup_row_lands_in_every_code_flow() {
    let file = opened();
    for id in CODE_FLOWS {
        let flow = flow_in(&file, id);
        assert_eq!(
            flow.merge_method(),
            MergeMethod::Rebase,
            "{id}: mergeMethod"
        );
        assert!(!flow.merge_asks(), "{id}: mergeAsk");
        let StepOptions::AfterMerge { cherry_pick, .. } = options(&flow, BuiltInStep::AfterMerge)
        else {
            panic!("{id}: step 14's options");
        };
        assert_eq!(
            cherry_pick.map(|rule| rule.branch),
            Some("release/$1".to_owned()),
            "{id}: cherryPick (Quick task's step 14 is off, so it runs none)"
        );
        assert!(on(&flow, BuiltInStep::Design), "{id}: design");
        assert_eq!(flow.design_system(), Some("acme-ui"), "{id}: design");
        assert_eq!(
            flow.settings(BuiltInStep::Implement)
                .and_then(|step| step.instructions.as_deref()),
            Some("Write the tests first."),
            "{id}: instructions (the doc's over the proposal's)"
        );
        let review = flow.review();
        assert_eq!(
            (review.fix_rounds, review.blocks_on.len()),
            (1, 1),
            "{id}: review"
        );
        let merge = flow
            .steps
            .iter()
            .find(|step| step.key == flow::StepKey::BuiltIn(BuiltInStep::Merge))
            .unwrap();
        assert_eq!(merge.sources.options, FlowSource::SetHere, "{id}");
    }
    // planWhen `always`: step 5 runs always where it is on; Quick task's stays off.
    assert_eq!(
        flow_in(&file, "feature")
            .settings(BuiltInStep::Plan)
            .unwrap()
            .run_when,
        RunWhen::Always
    );
    assert!(!on(&flow_in(&file, "quick-task"), BuiltInStep::Plan));
    // The moved rows left the doc and the proposal.
    let stored = serde_json::to_value(&file.inbox).unwrap();
    let rows = &stored["1793534400010-repoSetup-m"]["rows"];
    for row in [
        "mergeMethod",
        "mergeAsk",
        "planWhen",
        "cherryPick",
        "design",
        "handOff",
        "instructions",
        "review",
    ] {
        assert!(rows.get(row).is_none(), "{row}");
    }
    let proposal = serde_json::to_value(&file.hud.repos).unwrap();
    assert!(
        proposal["acme/demo"]["proposal"]["setup"]
            .get("instructions")
            .is_none()
    );
}

#[test]
fn plan_when_never_migrates_as_step_5_off() {
    let file = with_rows(&json!({"planWhen": "never"}));
    for id in ["feature", "quick-fix"] {
        assert!(!on(&flow_in(&file, id), BuiltInStep::Plan), "{id}");
    }
    let rating = with_rows(&json!({"planWhen": "rating"}));
    let feature = flow_in(&rating, "feature");
    assert!(on(&feature, BuiltInStep::Plan));
    assert_eq!(
        feature.settings(BuiltInStep::Plan).unwrap().run_when,
        RunWhen::RatingAsks
    );
}

/// Whether step `step` of `flow` is switched on.
fn on(flow: &flow::ResolvedFlow, step: BuiltInStep) -> bool {
    flow.settings(step).is_some_and(|settings| settings.on)
}

#[test]
fn merge_ask_migrates_as_step_13_decides() {
    let asks = with_rows(&json!({"mergeAsk": true}));
    let goes = with_rows(&json!({"mergeAsk": false}));
    for id in CODE_FLOWS {
        assert_eq!(
            flow_in(&asks, id)
                .settings(BuiltInStep::Merge)
                .unwrap()
                .decides,
            Decides::AskMe
        );
        assert_eq!(
            flow_in(&goes, id)
                .settings(BuiltInStep::Merge)
                .unwrap()
                .decides,
            Decides::Automatic
        );
    }
}

#[test]
fn each_migrated_repo_setting_lands_in_its_step() {
    let file = opened();
    for id in CODE_FLOWS {
        let flow = flow_in(&file, id);
        assert_eq!(
            options(&flow, BuiltInStep::Follow),
            StepOptions::Follow {
                conflict: ConflictWay::Rebase,
                other_prs: OtherPrs::MergeOnly
            },
            "{id}: step 12"
        );
        assert_eq!(
            flow.missing_approvals(),
            MissingApprovals::Wait,
            "{id}: step 13"
        );
        assert_eq!(
            flow.cherry_pick_merge(),
            CherryPickMerge::Merge,
            "{id}: step 14"
        );
    }
    // The floor and the ceiling stay in `repoSettings`.
    let settings = crate::domain::repo_settings::settings_of(
        &file.inbox,
        &crate::domain::RepoName::new("acme/demo").unwrap(),
    );
    assert_eq!(
        serde_json::to_value(settings).unwrap(),
        json!({"workerFloor": "c2/medium", "workerCeiling": "c3/high"})
    );
}

#[test]
fn rater_settings_land_in_shared_step_2() {
    let file = opened();
    for id in ["feature", "quick-fix", "quick-task", "research"] {
        let rater = flow_in(&file, id).rater();
        assert_eq!(
            (rater.class, rater.effort, rater.access, rater.trusted),
            (
                ModelClass::C3,
                RaterEffort::Xhigh,
                RaterAccess::Github,
                true
            ),
            "{id}"
        );
    }
    let InboxDoc::Flows { layer, .. } =
        &file.inbox[&InboxId::new(super::migrated_doc_id("acme/demo")).unwrap()]
    else {
        panic!("the migrated flows doc");
    };
    assert!(layer.shared.is_some(), "under the key `shared` (D2)");
}

#[test]
fn files_to_copy_stays_a_setup_row() {
    let file = opened();
    let setup = crate::domain::repo_setup::setup_of(&file.hud, &file.inbox, "acme/demo");
    assert_eq!(setup.files_to_copy.value, [".env"]);
}

#[test]
fn pr_gate_is_dropped() {
    let file = opened();
    let stored = serde_json::to_value(&file.inbox).unwrap();
    let doc = &stored["1793534400011-repo-settings-m"];
    for key in [
        "prGate",
        "conflict",
        "otherPRs",
        "missingApprovals",
        "cherryPickMerge",
        "raterClass",
        "raterEffort",
        "raterAccess",
        "raterAccessTrusted",
    ] {
        assert!(doc.get(key).is_none(), "{key}");
    }
    assert!(!serde_json::to_string(&stored).unwrap().contains("prGate"));
}

#[test]
fn a_skill_override_becomes_the_steps_editable_text() {
    let file = opened();
    let rate = with_reference(
        PromptStep::Rate.built_in_text(),
        "tldr.md",
        "# The TLDR\n\nTwo sentences for acme.",
    );
    for id in ["feature", "quick-fix", "research"] {
        assert_eq!(
            flow_in(&file, id)
                .settings(BuiltInStep::Rate)
                .and_then(|step| step.prompt.as_deref()),
            Some(rate.as_str()),
            "{id}: the old text whole, with its override"
        );
    }
    for id in ["feature", "quick-fix"] {
        let flow = flow_in(&file, id);
        assert!(
            flow.settings(BuiltInStep::Plan)
                .and_then(|step| step.prompt.as_deref())
                .is_some_and(|text| text.contains("# Our planning rules")),
            "{id}"
        );
        assert!(
            flow.settings(BuiltInStep::Plan)
                .and_then(|step| step.reviewer_prompt.as_deref())
                .is_some_and(|text| text.contains("# Our review rules")),
            "{id}"
        );
    }
    assert_eq!(
        flow_in(&file, "quick-task")
            .settings(BuiltInStep::Plan)
            .and_then(|step| step.prompt.as_deref()),
        None
    );
    let stored: Value = serde_json::to_value(&file.inbox).unwrap();
    assert!(stored.to_string().contains("Our planning rules"));
    // Ruling R29: the plan reviewer's text is step 5's own key, never inside its options.
    let plan = &stored["migrated-flows-acme--demo"]["layer"]["flows"]["feature"]["steps"]["plan"];
    assert!(
        plan["reviewerPrompt"]
            .as_str()
            .is_some_and(|text| text.contains("# Our review rules")),
        "{plan}"
    );
    assert!(plan["options"].get("reviewerPrompt").is_none(), "{plan}");
}

#[test]
fn a_repository_only_the_skills_map_names_keeps_its_override() {
    let mut store: Value = serde_json::from_slice(FIXTURE).unwrap();
    store["skills"]["acme/other"] = json!({
        "rate-issue": { "references/tldr.md": "# The TLDR\n\nOther's two sentences.\n" }
    });
    let file = read(&serde_json::to_vec(&store).unwrap()).unwrap();
    let rate = with_reference(
        PromptStep::Rate.built_in_text(),
        "tldr.md",
        "# The TLDR\n\nOther's two sentences.",
    );
    let feature = flow::flow_of(
        &file.hud,
        &file.inbox,
        "acme/other",
        &FlowId::new("feature").unwrap(),
    );
    assert_eq!(
        feature
            .settings(BuiltInStep::Rate)
            .and_then(|step| step.prompt.as_deref()),
        Some(rate.as_str())
    );
}

/// `text` (a built-in text with its references, `rate.md`) with the reference `file`'s body
/// replaced by `body`: what the engine sent before P4 for an override of that file alone.
fn with_reference(text: &str, file: &str, body: &str) -> String {
    let heading = format!("## references/{file}\n\n");
    let start = text.find(&heading).unwrap() + heading.len();
    let end = text[start..]
        .find("\n\n## references/")
        .map_or(text.len() - 1, |at| start + at);
    format!("{}{body}{}", &text[..start], &text[end..])
}

/// D15: an old override of the head (`SKILL.md`, its frontmatter and byte order mark cut) and
/// of a reference, each trimmed, the built-in references kept; an override of a file the text
/// no longer has is left out, as before P4.
#[test]
fn an_old_head_and_reference_override_read_as_the_engine_sent_them() {
    let mut store: Value = serde_json::from_slice(FIXTURE).unwrap();
    store["skills"]["acme/other"] = json!({ "rate-issue": {
        "SKILL.md": "\u{feff}---\nname: rate-issue\ndescription: \"Ours.\"\nmetadata:\n  version: \"2\"\n---\n# Mine\n",
        "references/examples.md": "  Ex.  \n",
        "references/gone.md": "x"
    }});
    let file = read(&serde_json::to_vec(&store).unwrap()).unwrap();
    let built = PromptStep::Rate.built_in_text();
    let references = &built[built.find("\n## references/").unwrap()..];
    let expected = with_reference(&format!("# Mine\n{references}"), "examples.md", "Ex.");
    let feature = flow::flow_of(
        &file.hud,
        &file.inbox,
        "acme/other",
        &FlowId::new("feature").unwrap(),
    );
    assert_eq!(
        feature
            .settings(BuiltInStep::Rate)
            .and_then(|step| step.prompt.as_deref()),
        Some(expected.as_str())
    );
}

#[test]
fn hand_off_text_becomes_research_instructions() {
    let file = opened();
    assert_eq!(
        flow_in(&file, "research")
            .settings(BuiltInStep::Investigate)
            .and_then(|step| step.instructions.as_deref()),
        Some("Hand it to the payments team with the cause and the probe.")
    );
}

#[test]
fn a_hand_off_item_becomes_research() {
    let file = opened();
    let item = &file.hud.items[&ItemId::new("acme-demo-20").unwrap()];
    assert_eq!(item.flow, Some(FlowId::research()));
    let stored = serde_json::to_value(&file.hud.items).unwrap();
    assert!(stored["acme-demo-20"].get("track").is_none());
    assert!(stored["acme-demo-20"]["rating"].get("track").is_none());
}

#[test]
fn a_live_cause_agent_is_stopped_and_blocked_hand_off_is_now_research() {
    let file = opened();
    let id = ItemId::new("acme-demo-20").unwrap();
    let item = &file.hud.items[&id];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(
        item.next.as_deref(),
        Some(crate::domain::research::HAND_OFF_IS_RESEARCH)
    );
    // The first commit stops its Agent.
    let stops = crate::domain::research::migrated_stops(&file.hud).unwrap();
    assert_eq!(
        stops.work,
        [Work::Stop {
            item: id.clone(),
            id: "fake-cause-20".to_owned(),
            then: None,
        }]
    );
    let after = stops.state.unwrap();
    assert!(
        crate::domain::research::migrated_stops(&after).is_none(),
        "once"
    );
}

#[test]
fn a_track_standard_item_becomes_feature_with_its_flow_run() {
    let file = opened();
    let at_implement = &file.hud.items[&ItemId::new("acme-demo-17").unwrap()];
    assert_eq!(at_implement.flow, Some(FlowId::feature()));
    assert_eq!(
        at_implement.flow_run.as_deref(),
        Some(&flow_in(&file, "feature")),
        "past its first start: the migrated repository's Feature"
    );
    let not_started = &file.hud.items[&ItemId::new("acme-api-5").unwrap()];
    assert_eq!(not_started.flow, Some(FlowId::feature()));
    assert_eq!(not_started.flow_run, None);
    let text = serde_json::to_string(&file.hud).unwrap();
    assert!(!text.contains("\"track\""), "no track is left");
    assert!(serde_json::to_value(&file).unwrap().get("skills").is_none());
    let _: (&HudState, &BTreeMap<InboxId, InboxDoc>) = (&file.hud, &file.inbox);
}
