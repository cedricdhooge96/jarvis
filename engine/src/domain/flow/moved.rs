//! What the values a schema 8 store held mean as flow values (user-flow P4 Task 1, the plan's
//! migration table): the Setup's step-shaped rows, the repository settings that moved, the
//! hand-off rule and the old prompt texts (D15), as one [`FlowLayer`] over the built-in flows. The
//! store's schema 9 migration reads the stored JSON into a [`Moved`] and writes the layer as a
//! repository's `flows` doc; the tests of the rules that read a moved value state it the same
//! way ([`flow_of_rows`]).

use serde_json::Value;

use super::{
    Decides, FlowId, FlowLayer, FlowPatch, RaterModel, RunWhen, StepOptions, StepPatch,
    StepSettings, built_in,
};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::pr_facts::MergeMethod;
use crate::domain::prompt::PromptStep;
use crate::domain::rating::CherryPickRule;
use crate::domain::repo_settings::{
    CherryPickMerge, ConflictWay, MissingApprovals, OtherPrs, RaterAccess, RaterEffort,
};
use crate::domain::repo_setup::DesignCheck;
use crate::domain::review::ReviewSetup;
use crate::domain::routing::ModelClass;

/// The built-in code flows, which each take a migrated value.
const CODE_FLOWS: [&str; 3] = ["feature", "quick-fix", "quick-task"];

/// The flows whose plan step takes the migrated planner's and plan reviewer's texts (D15).
const PLANNED_FLOWS: [&str; 2] = ["feature", "quick-fix"];

/// What the stored values of one repository say, read with the types of this build (a word it
/// does not know is left out: the built-in value holds, as the store's read did before).
#[derive(Debug, Default)]
pub struct Moved {
    merge_method: Option<MergeMethod>,
    merge_ask: Option<bool>,
    plan_when: Option<String>,
    #[expect(
        clippy::option_option,
        reason = "none: not set; Some(None): a layer cleared the row; Some(Some): its value"
    )]
    cherry_pick: Option<Option<CherryPickRule>>,
    #[expect(
        clippy::option_option,
        reason = "none: not set; Some(None): a layer cleared the row; Some(Some): its value"
    )]
    design: Option<Option<DesignCheck>>,
    hand_off: Option<String>,
    instructions: Option<String>,
    review: Option<ReviewSetup>,
    conflict: Option<ConflictWay>,
    other_prs: Option<OtherPrs>,
    missing_approvals: Option<MissingApprovals>,
    cherry_pick_merge: Option<CherryPickMerge>,
    rater_class: Option<ModelClass>,
    rater_effort: Option<RaterEffort>,
    rater_access: Option<RaterAccess>,
    rater_trusted: Option<bool>,
    rate_prompt: Option<String>,
    plan_prompt: Option<String>,
    review_plan_prompt: Option<String>,
}

/// `value` as a `T`, none when it does not read.
fn read<T: serde::de::DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    value.and_then(|value| serde_json::from_value(value.clone()).ok())
}

impl Moved {
    /// The values `row` (a Setup row by its wire name; `null` for one a layer cleared),
    /// `setting` (a `repoSettings` key) and `prompt` (the old store's text for the rater's, the
    /// planner's or the plan reviewer's prompt, D15) give.
    #[must_use]
    pub fn read(
        row: &dyn Fn(&str) -> Option<Value>,
        setting: &dyn Fn(&str) -> Option<Value>,
        prompt: &dyn Fn(PromptStep) -> Option<String>,
    ) -> Self {
        Self {
            merge_method: read(row("mergeMethod").as_ref()),
            merge_ask: read(row("mergeAsk").as_ref()),
            plan_when: read(row("planWhen").as_ref()),
            cherry_pick: row("cherryPick").map(|value| read(Some(&value))),
            design: row("design").map(|value| read(Some(&value))),
            hand_off: read::<String>(row("handOff").as_ref())
                .filter(|text| !text.trim().is_empty()),
            instructions: read::<String>(row("instructions").as_ref())
                .filter(|text| !text.trim().is_empty()),
            review: read(row("review").as_ref()),
            conflict: read(setting("conflict").as_ref()),
            other_prs: read(setting("otherPRs").as_ref()),
            missing_approvals: read(setting("missingApprovals").as_ref()),
            cherry_pick_merge: read(setting("cherryPickMerge").as_ref()),
            rater_class: read(setting("raterClass").as_ref()),
            rater_effort: read(setting("raterEffort").as_ref()),
            rater_access: read(setting("raterAccess").as_ref()),
            rater_trusted: read(setting("raterAccessTrusted").as_ref()),
            rate_prompt: prompt(PromptStep::Rate),
            plan_prompt: prompt(PromptStep::Plan),
            review_plan_prompt: prompt(PromptStep::PlanReviewer),
        }
    }
}

/// The layer `moved` makes over the built-in flows: each value in its step of each built-in
/// code flow where it differs from that flow's built-in value.
#[must_use]
pub fn layer_of(moved: &Moved) -> FlowLayer {
    let flows = built_in();
    let mut layer = FlowLayer::default();
    for id in CODE_FLOWS {
        let Some(built) = flows.iter().find(|flow| flow.id.as_str() == id) else {
            continue;
        };
        let mut patch = FlowPatch::default();
        for step in [
            BuiltInStep::Design,
            BuiltInStep::Plan,
            BuiltInStep::Implement,
            BuiltInStep::Review,
            BuiltInStep::Follow,
            BuiltInStep::Merge,
            BuiltInStep::AfterMerge,
        ] {
            let Some(default) = built.steps.get(&step) else {
                continue;
            };
            let planned = PLANNED_FLOWS.contains(&id);
            let wanted = moved_step(moved, step, default, planned);
            let step_patch = diff(default, &wanted);
            if !step_patch.is_empty() {
                patch.steps.insert(step, step_patch);
            }
        }
        if patch != FlowPatch::default()
            && let Ok(id) = FlowId::new(id)
        {
            layer.flows.insert(id, patch);
        }
    }
    if let Some(text) = &moved.hand_off
        && let Ok(id) = FlowId::new("research")
    {
        let mut patch = FlowPatch::default();
        patch.steps.insert(
            BuiltInStep::Investigate,
            StepPatch {
                instructions: Some(text.clone()),
                ..StepPatch::default()
            },
        );
        layer.flows.insert(id, patch);
    }
    let feature = flows.iter().find(|flow| flow.id == FlowId::feature());
    if let Some(rate) = feature.and_then(|flow| flow.steps.get(&BuiltInStep::Rate)) {
        let wanted = rate_step(moved, rate);
        let shared = diff(rate, &wanted);
        if !shared.is_empty() {
            layer.shared = Some(shared);
        }
    }
    layer
}

/// The patch that takes `default` to `wanted`: each field that differs.
fn diff(default: &StepSettings, wanted: &StepSettings) -> StepPatch {
    StepPatch {
        on: (wanted.on != default.on).then_some(wanted.on),
        decides: (wanted.decides != default.decides).then_some(wanted.decides),
        model: None,
        instructions: (wanted.instructions != default.instructions)
            .then(|| wanted.instructions.clone())
            .flatten(),
        prompt: (wanted.prompt != default.prompt)
            .then(|| wanted.prompt.clone())
            .flatten(),
        reviewer_prompt: (wanted.reviewer_prompt != default.reviewer_prompt)
            .then(|| wanted.reviewer_prompt.clone())
            .flatten(),
        run_when: (wanted.run_when != default.run_when).then(|| wanted.run_when.clone()),
        if_fails: None,
        options: (wanted.options != default.options).then(|| wanted.options.clone()),
    }
}

/// Step 2 with the stored rater values and the migrated rater's text.
fn rate_step(moved: &Moved, default: &StepSettings) -> StepSettings {
    let mut wanted = default.clone();
    if let StepOptions::Rate {
        model,
        access,
        trusted,
    } = &default.options
    {
        wanted.options = StepOptions::Rate {
            model: RaterModel {
                class: moved.rater_class.unwrap_or(model.class),
                effort: moved.rater_effort.unwrap_or(model.effort),
            },
            access: moved.rater_access.unwrap_or(*access),
            trusted: moved.rater_trusted.unwrap_or(*trusted),
        };
    }
    wanted.prompt.clone_from(&moved.rate_prompt);
    wanted
}

/// `step` of a code flow with the stored values (`planned`: the flow takes the plan prompts).
fn moved_step(
    moved: &Moved,
    step: BuiltInStep,
    default: &StepSettings,
    planned: bool,
) -> StepSettings {
    let mut wanted = default.clone();
    match (step, &default.options) {
        (BuiltInStep::Design, StepOptions::Design { system }) => {
            if let Some(design) = &moved.design {
                wanted.on = design.as_ref().is_some_and(|design| design.check);
                wanted.options = StepOptions::Design {
                    system: design
                        .as_ref()
                        .and_then(|design| design.system.clone())
                        .or_else(|| system.clone()),
                };
            }
        }
        (BuiltInStep::Plan, StepOptions::Plan { .. }) => {
            match moved.plan_when.as_deref() {
                Some("never") => wanted.on = false,
                Some("always") => wanted.run_when = RunWhen::Always,
                Some("rating") => wanted.run_when = RunWhen::RatingAsks,
                _ => {}
            }
            if planned {
                // Ruling R29 of P4: the plan reviewer's text is its own step key, never inside
                // the options.
                wanted.prompt.clone_from(&moved.plan_prompt);
                wanted.reviewer_prompt.clone_from(&moved.review_plan_prompt);
            }
        }
        (BuiltInStep::Implement, _) => {
            if moved.instructions.is_some() {
                wanted.instructions.clone_from(&moved.instructions);
            }
        }
        (BuiltInStep::Review, StepOptions::Review { setup, focus }) => {
            // The Setup's "Your instructions" reached the reviewer too ("The repository's own
            // instructions, which you follow too"): step 9 keeps them (P4 Task 10, D15).
            if moved.instructions.is_some() {
                wanted.instructions.clone_from(&moved.instructions);
            }
            wanted.options = StepOptions::Review {
                setup: moved.review.clone().unwrap_or_else(|| setup.clone()),
                focus: focus.clone(),
            };
        }
        (
            BuiltInStep::Follow,
            StepOptions::Follow {
                conflict,
                other_prs,
            },
        ) => {
            wanted.options = StepOptions::Follow {
                conflict: moved.conflict.unwrap_or(*conflict),
                other_prs: moved.other_prs.unwrap_or(*other_prs),
            };
        }
        (
            BuiltInStep::Merge,
            StepOptions::Merge {
                method,
                missing_approvals,
            },
        ) => {
            if let Some(ask) = moved.merge_ask {
                wanted.decides = if ask {
                    Decides::AskMe
                } else {
                    Decides::Automatic
                };
            }
            wanted.options = StepOptions::Merge {
                method: moved.merge_method.unwrap_or(*method),
                missing_approvals: moved.missing_approvals.unwrap_or(*missing_approvals),
            };
        }
        (
            BuiltInStep::AfterMerge,
            StepOptions::AfterMerge {
                cherry_pick,
                cherry_pick_merge,
            },
        ) => {
            wanted.options = StepOptions::AfterMerge {
                cherry_pick: moved
                    .cherry_pick
                    .clone()
                    .unwrap_or_else(|| cherry_pick.clone()),
                cherry_pick_merge: moved.cherry_pick_merge.unwrap_or(*cherry_pick_merge),
            };
        }
        _ => {}
    }
    wanted
}

/// `repo`'s Feature over the layer the schema 8 values `values` make: the Setup rows and the
/// repository settings by their wire names, in one object (a test's way to state a moved
/// value, as a `repoSetup` or `repoSettings` doc did).
#[cfg(test)]
#[must_use]
pub(crate) fn flow_of_rows(values: &Value) -> super::ResolvedFlow {
    flow_of_rows_as(values, &FlowId::feature())
}

/// [`flow_of_rows`] for the flow `id`.
#[cfg(test)]
#[must_use]
pub(crate) fn flow_of_rows_as(values: &Value, id: &FlowId) -> super::ResolvedFlow {
    let moved = Moved::read(
        &|name| values.get(name).cloned(),
        &|name| values.get(name).cloned(),
        &|_| None,
    );
    let layer = layer_of(&moved);
    super::resolve_or_feature(id, &[(super::FlowSource::SetHere, &layer)])
}
