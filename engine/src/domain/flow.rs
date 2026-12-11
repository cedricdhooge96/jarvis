//! A repository's Flows (user-flow spec §6, §7; P4 plan "Interfaces of the wire"): a Flow is a
//! named, ordered list of Steps of one kind (code, Research, Brainstorm, Review request), each with its
//! settings ([`StepSettings`]: the switch, who decides, the model, "Your instructions", the full
//! prompt, Run when, If it fails and the step's own options), and the user's own steps at five
//! points ([`OwnStep`]). The six built-in flows (Feature, Quick fix, Quick task, Research,
//! Brainstorm, Review request) are the shared `fixtures/flows.json` ([`built_in`]).
//!
//! The Review request flow (the Review desk) is the one flow of its kind, and every review item
//! takes it and only it ([`flow_refusal_for`]: a picker, a label rule and a user copy are
//! refused). Its steps are V1 and V2 then the code steps a taken-over PR runs, whose Run when
//! is fixed ([`fixed_run_when`]: [`RunWhen::TakenOver`], [`RunWhen::ApprovedOrTakenOver`]).
//! Its four writes others see ([`REVIEW_WRITES`]) default to Ask me and go to Automatic only in
//! a repository's own layer at the desktop: My defaults' is refused ([`refusal`]), the flow
//! file's left out (`flow_file::leave_out_review_writes`), a paired device's refused
//! ([`sets_a_review_write_to_automatic`], `remote_edit::judge`).
//!
//! The flow layers (D1, §7), each a [`FlowLayer`]: the built-in flows (DEFAULT), the newest
//! taken `myDefaults` doc's `flows` (MY DEFAULT, every repository), the repository's flow file
//! the user accepted (REPO FILE, Task 11, `state.flow_files`: so every reader takes the state),
//! and the newest taken `flows` doc of the repository (SET HERE). [`own_layer`] is the
//! repository's own flows (the file's and SET HERE's), what Export and Save write. A layer
//! sets a value, or leaves it to the layer below (a null value is Reset); a list (the own steps,
//! the label rules) is taken whole from the newest layer that sets it. Step 2 is
//! repository-wide (D2): a layer's `shared` patch, applied to step 2 of every flow that has it.
//! Prompts layer on their own keys (Rulings R4 and R29 of P4): `prompt` and step 5's
//! `reviewerPrompt` sit beside the options, so a change or Reset of the options never touches
//! them; [`scope_layers`] gives `prompt.get` its layers (`domain::prompt`).
//! [`flow_of`] is the one seam every rule reads, as `repo_setup::setup_of` is for the Setup;
//! [`flows_of`] is the snapshot's view, with no prompt text (the rulings' cut 8).
//!
//! It also owns the rules a `flows` or `myDefaults` doc must keep ([`refusal`]: a Required
//! step off, a step off that an on step needs, a fixed "who decides" changed, "the rating asks"
//! off step 5, an own step at a point its kind may not take or in a Research or Brainstorm flow,
//! a label rule to a deleted flow; every reason one per line), what a remote device may not
//! change ([`changes_what_runs`], D17; issue #10's switch lets it, `remote_edit`, but for a flow
//! added or deleted, [`adds_or_deletes_a_flow`], and what it changed, [`flows_whose_runs_change`]),
//! a doc taken late that raises step 2's rater
//! ([`raises_the_rater`], dropped as a late `repoSettings` raise is), and [`verdicts`].
//!
//! A flow's kind never changes (Ruling R36): [`kind_fixed_by`] names the layer that fixes it,
//! the lowest of a repository's layers that names a kind for its id, which is the layer
//! [`resolve`] builds the flow from. A new version of any layer is judged against the layers as
//! they stand ([`layers_of_repo`]), the one it replaces among them: a `flows` doc and a Restore
//! over its repository's, a `myDefaults` doc over the My defaults it replaces and over every
//! repository's ([`refusal`]), the flow file card and Import through
//! `flow_file::leave_out_other_kinds`.
//!
//! [`verdicts`] (P4 Task 3, Review Focus 2) is the one rule that says for each step whether it
//! runs for an Item: "Plan first", the switch, a needed step skipped, Run when (D12: a fact not
//! read yet is `DependsOn`), today's reasons (no issue, no `design: needed`, no reviewer, no dev
//! server) and who decides. The rules ask it at each step's entry ([`step_verdict`],
//! [`plan_rule_for`]) and skip a `Skipped` step with the line [`skipped_line`]; the strip and
//! `flow.preview` ([`preview_issue`], D22: it reads, it never rates) read the same verdicts. No
//! other rule reads a step's switch (a source scan pins it). The rules read a skip's case
//! ([`Judged`], [`SkipWhy`]), the wire its words. Step 3 takes no switch and no Run when (D21);
//! the doc rules refuse a change of it, a Run when on a Required step, a paths or part rule
//! before step 8, and step 2 in one flow (D2).
//!
//! The flow an Item keeps (D3, P4 Task 4): [`of_item`] reads the Item's copy (`Item.flowRun`)
//! once it holds one; [`freeze_first_starts`] takes it at the commit that gives the Item its
//! first step, and [`read_again_on_retry`] takes a new one at the user's RETRY on a blocked Item
//! ([`FLOW_READ_AGAIN`]), or keeps it when the flow was deleted ([`flow_gone_on_retry`], Ruling
//! R40). An Item not yet started whose flow a commit deletes goes back to the proposal
//! ([`back_to_proposals`], "<flow> was deleted: back to <proposed flow>"); a `myDefaults` doc may
//! not delete a flow a repository's label rule names. [`item_flows`] is what the work side reads
//! of each Item's flow. An automatic step set to Ask me is [`Judged::AsksFirst`] (its Ask me
//! card, `rules::ask_me`); [`may_be_skipped`] and [`if_fails_of`] are what its card and a failed
//! step's If it fails read (`fix_round::if_fails`). The two fixed tables (Rulings R7, R8):
//! [`fixed_decides`] (1, 2 and V1 Automatic; 3, 4b, 10, R2, B1 to B3 Ask me) and [`takes_if_fails`]
//! (7, 8, 9, 11, 12; every other step's If it fails is Stop); the doc rules refuse a change of
//! either, and the preview reads them, so it says what the engine does. A preview of an Item
//! that started on the flow reads the Item's copy (D3).
//!
//! Which flow an Item runs (P4 Task 6, spec §6.3): the user's pick ([`pick`]: Add work,
//! Describe, the start card's chip, Change flow before the start, [`change_flow_refusal`]) or
//! the proposal at its rating ([`propose`], [`propose_at_rating`]: a label rule, else D4's Quick
//! fix or Feature from the signals, `routing::quick_fix_fits`), its why kept in
//! `Item.flowProposed`; a rating replaces only a proposed flow, and none once the Item started.
//!
//! Each step's options live here (the Setup's merge, plan, cherry-pick, design, instructions
//! and review rows and the repository settings' follow, merge and rater values, moved by the
//! store's schema 9 migration), read through the accessors of [`ResolvedFlow`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

pub use super::ids::{FlowId, OwnStepId};

use super::HudState;
use super::flow_step::BuiltInStep;
use super::ids::{InboxId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::item::Item;
use super::pr_facts::MergeMethod;
use super::rating::{CherryPickRule, Rating};
use super::repo_settings::{
    CherryPickMerge, ConflictWay, MissingApprovals, OtherPrs, RAISED_AT_THE_DESKTOP, RaterAccess,
    RaterEffort,
};
use super::repo_setup::{
    AllowEntry, COMMANDS_AT_THE_DESKTOP, Command, PermissionMode, ResolvedSetup, Shown,
};
use super::review::ReviewSetup;
use super::routing::{self, Bounds, LadderStep, ModelClass, Size, Tier};

/// The longest "Your instructions", an own agent step's text or a gate's question: 4 KiB.
pub const MAX_INSTRUCTIONS: usize = 4 * 1024;
/// The longest full prompt: 64 KiB.
pub const MAX_PROMPT: usize = 64 * 1024;

/// A flow's kind: which steps it has (D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FlowKind {
    /// A flow that writes code: the steps 1 to 15 of spec §6.2.
    Code,
    /// Research: it investigates and reports, and writes no code.
    Research,
    /// Brainstorm: questions, approaches and a short design, and no code.
    Brainstorm,
    /// Review request: a PR that requests the user's review, read and answered (the Review
    /// desk). Only the built-in `review-request` flow is of this kind: no user copy.
    ReviewRequest,
}

/// The steps of a code flow: spec §6.2's sixteen.
const CODE_STEPS: [BuiltInStep; 16] = BuiltInStep::ALL;
/// The steps of a Research flow (D6): 1, 2, 3, 4 (off), R1, R2, 15.
const RESEARCH_STEPS: [BuiltInStep; 7] = [
    BuiltInStep::Issue,
    BuiltInStep::Rate,
    BuiltInStep::Start,
    BuiltInStep::Claim,
    BuiltInStep::Investigate,
    BuiltInStep::Report,
    BuiltInStep::CleanUp,
];
/// The steps of a Brainstorm flow (D6): 3, B1, B2, B3, 15.
const BRAINSTORM_STEPS: [BuiltInStep; 5] = [
    BuiltInStep::Start,
    BuiltInStep::Questions,
    BuiltInStep::Approaches,
    BuiltInStep::ShortDesign,
    BuiltInStep::CleanUp,
];

/// The steps of the Review request flow: V1, V2, then the code steps a taken-over PR runs
/// (1, 6, 7, 8, 11, 12, 13) and 15. Not in [`BuiltInStep::ALL`], so no code flow takes V1 or V2.
const REVIEW_REQUEST_STEPS: [BuiltInStep; 10] = [
    BuiltInStep::QuickRead,
    BuiltInStep::SendReview,
    BuiltInStep::Issue,
    BuiltInStep::Workspace,
    BuiltInStep::Implement,
    BuiltInStep::Checks,
    BuiltInStep::Publish,
    BuiltInStep::Follow,
    BuiltInStep::Merge,
    BuiltInStep::CleanUp,
];

/// The built-in steps a flow of `kind` has, in its order.
#[must_use]
pub fn steps(kind: FlowKind) -> &'static [BuiltInStep] {
    match kind {
        FlowKind::Code => &CODE_STEPS,
        FlowKind::Research => &RESEARCH_STEPS,
        FlowKind::Brainstorm => &BRAINSTORM_STEPS,
        FlowKind::ReviewRequest => &REVIEW_REQUEST_STEPS,
    }
}

/// Whether `step` is Required in a flow of `kind`: it has no switch (Code: 1, 2, 6, 7, 11, 15;
/// Research: 1, 2, R1, R2, 15; Brainstorm: B1, B3, 15; Review request: V1, V2, 15).
#[must_use]
pub fn required(kind: FlowKind, step: BuiltInStep) -> bool {
    use BuiltInStep as S;
    match kind {
        FlowKind::Code => matches!(
            step,
            S::Issue | S::Rate | S::Workspace | S::Implement | S::Publish | S::CleanUp
        ),
        FlowKind::Research => matches!(
            step,
            S::Issue | S::Rate | S::Investigate | S::Report | S::CleanUp
        ),
        FlowKind::Brainstorm => matches!(step, S::Questions | S::ShortDesign | S::CleanUp),
        FlowKind::ReviewRequest => matches!(step, S::QuickRead | S::SendReview | S::CleanUp),
    }
}

/// The steps `step` of a flow of `kind` needs on: 12 and 13 need 11; 14 needs 13; 8, 9 and 10
/// need 7. (Step 4 needs an issue, which is step 1's option, not a step.) In the Review request
/// flow 12 and 13 need nothing: a PR that is not taken over skips 11, since its author opened
/// it, and still follows and merges once the user approved its head.
#[must_use]
pub fn needs(kind: FlowKind, step: BuiltInStep) -> &'static [BuiltInStep] {
    use BuiltInStep as S;
    match step {
        S::Follow | S::Merge if kind == FlowKind::ReviewRequest => &[],
        S::Follow | S::Merge => &[S::Publish],
        S::AfterMerge => &[S::Merge],
        S::Checks | S::Review | S::Qa => &[S::Implement],
        _ => &[],
    }
}

/// Who decides a step (§6.2): the chip reads `Auto` or `You`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Decides {
    /// The step goes on by itself.
    Automatic,
    /// The user decides: on an automatic step a card before it (D10); on step 5 the plan card
    /// (its Automatic: the plan reviewer's `approve` approves, D8), on step 13 the MERGE? card.
    AskMe,
}

/// The "who decides" a step of `kind` has that the user may not change: steps 3 (D21), 4b (its
/// pick card is the step), 10, R2, B1, B2 and B3 are Ask me; steps 1, 2 and V1 are Automatic
/// (step 1's "draft and confirm" and the batch's rate card are where the user decides, Ruling
/// R7; a quick read sends nothing others see, and the Reviews start card is the user's Yes).
#[must_use]
pub fn fixed_decides(kind: FlowKind, step: BuiltInStep) -> Option<Decides> {
    use BuiltInStep as S;
    let fixed = match step {
        S::Issue | S::Rate | S::QuickRead => Decides::Automatic,
        S::Start
        | S::Design
        | S::Qa
        | S::Report
        | S::Questions
        | S::Approaches
        | S::ShortDesign => Decides::AskMe,
        _ => return None,
    };
    steps(kind).contains(&step).then_some(fixed)
}

/// Whether `step` of a flow of `kind` takes If it fails (Ruling R8): steps 7, 8, 9, 11 and 12
/// of a code flow, and the same steps of the Review request flow (it has no 9), have a failure
/// path after their fix rounds and escalation; every other step's If it fails is fixed Stop
/// (`flow_refusals` refuses another value, the builder shows it read only). Own steps take it
/// too (P4 Task 5).
#[must_use]
pub fn takes_if_fails(kind: FlowKind, step: BuiltInStep) -> bool {
    use BuiltInStep as S;
    matches!(kind, FlowKind::Code | FlowKind::ReviewRequest)
        && steps(kind).contains(&step)
        && matches!(
            step,
            S::Implement | S::Checks | S::Review | S::Publish | S::Follow
        )
}

/// What a step does when it fails, after its fix rounds and the one escalation (D11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum IfFails {
    /// Blocked, with its reason and RETRY (the default).
    Stop,
    /// The step runs once more by itself, then Stop.
    Retry,
    /// A card asks: Retry, Skip this step, or Leave it blocked.
    AskMe,
    /// A history line, then the next step.
    Skip,
}

/// When a step runs (D12): one condition; "never" is the switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RunWhen {
    /// Every time.
    Always,
    /// When the rating says `plan: needed` (step 5 only).
    RatingAsks,
    /// When the Item has this label.
    Label {
        /// The label.
        label: String,
    },
    /// When the change touches one of these globs (step 8 and later, own steps after
    /// implement).
    Paths {
        /// The globs.
        paths: Vec<String>,
    },
    /// When the rating's size is at least this.
    SizeAtLeast {
        /// The size.
        size: Size,
    },
    /// When the change touches this part of the Setup.
    Part {
        /// The part's folder.
        part: String,
    },
    /// When the user took the review item's PR over (the Review request flow's 1, 6, 7, 8 and
    /// 11, fixed there and refused elsewhere: Jarvis never works on a teammate's PR).
    TakenOver,
    /// When the user's approval holds at the review item's head, or the user took its PR over
    /// (the Review request flow's 12 and 13, fixed there and refused elsewhere).
    ApprovedOrTakenOver,
}

/// The model a step runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ModelChoice {
    /// The rating's Tier, as today.
    FromRating,
    /// This cell, within the repository's lowest and highest model.
    Cell {
        /// The ladder step.
        step: LadderStep,
    },
}

/// The rater's model (step 2, D20): today's `raterClass` and `raterEffort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RaterModel {
    /// The model class a rating runs on.
    pub class: ModelClass,
    /// The effort a rating runs at.
    pub effort: RaterEffort,
}

/// How step 1 makes the issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum IssueCreation {
    /// A draft card first, then the issue (board 4.2).
    DraftAndConfirm,
    /// The issue at once, with no card.
    CreateAtOnce,
    /// No issue: the Item's words are its facts.
    NoIssue,
}

/// What step 11 does with the issue's linked PR that the rating found (Ruling R21 of P4, §10
/// rule 12): continue it (Feature, Quick fix), or always open a new PR on the Item's own branch
/// (Quick task).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LinkedPr {
    /// Push onto the linked PR's branch, so the open step takes that PR.
    #[default]
    Resume,
    /// Always the Item's own branch and a new PR.
    New,
}

/// One field of a plan card (board 5.4), in the order a flow's step 5 lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlanField {
    Outcome,
    Approach,
    Changes,
    NotDoing,
    DoneWhen,
    YouDecide,
    Risks,
    Steps,
}

/// Feature's plan card fields (board 5.4), the fields of a step 5 that sets none.
pub const FEATURE_PLAN_FIELDS: [PlanField; 6] = [
    PlanField::Outcome,
    PlanField::Approach,
    PlanField::Changes,
    PlanField::NotDoing,
    PlanField::DoneWhen,
    PlanField::YouDecide,
];

/// Feature's word limit of the plan card (spec §5.5), the limit of a step 5 that sets none.
pub const FEATURE_PLAN_WORDS: u16 = 120;

/// A built-in step's own options (D9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StepOptions {
    /// A step with no options of its own (step 6 shows the Setup's install and files to copy).
    None,
    /// Step 1.
    Issue {
        /// How the issue is made.
        creation: IssueCreation,
    },
    /// Step 2 (shared by every flow, D2).
    Rate {
        /// The rater's model.
        model: RaterModel,
        /// What a rating may reach.
        access: RaterAccess,
        /// The user trusts this repository's issues: `full` access needs it.
        trusted: bool,
    },
    /// Step 4b.
    Design {
        /// The design system's place; none when not named.
        system: Option<String>,
    },
    /// Step 5.
    Plan {
        /// The card's fields, in order.
        fields: Vec<PlanField>,
        /// About how many words the card holds.
        word_limit: u16,
    },
    /// Step 7.
    Implement {
        /// The agent writes the tests first.
        tests_first: bool,
    },
    /// Step 8.
    Checks {
        /// The fix rounds a failing check sends per session.
        fix_rounds: u8,
    },
    /// Step 9: the reviewers, what blocks and the fix rounds, and the reviewers' focus.
    Review {
        /// The reviewers, what blocks and the fix rounds.
        #[serde(flatten)]
        #[ts(flatten)]
        setup: ReviewSetup,
        /// What the reviewers look at first; none: everything.
        focus: Option<String>,
    },
    /// Step 11 (Ruling R21 of P4).
    OpenPr {
        /// What the publish does with the issue's linked PR.
        linked_pr: LinkedPr,
    },
    /// Step 12.
    Follow {
        /// How a conflict is settled.
        conflict: ConflictWay,
        /// What the follow does with a PR that is not the Item's own.
        #[serde(rename = "otherPRs")]
        #[ts(rename = "otherPRs")]
        other_prs: OtherPrs,
    },
    /// Step 13.
    Merge {
        /// How the PR merges.
        method: MergeMethod,
        /// What a PR that lacks its approvals gets.
        missing_approvals: MissingApprovals,
    },
    /// Step 14.
    AfterMerge {
        /// The cherry-pick rule; none: no cherry-pick.
        cherry_pick: Option<CherryPickRule>,
        /// What a cherry-pick PR's merge needs.
        cherry_pick_merge: CherryPickMerge,
    },
}

/// One step's settings (§6.2's "every step has").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StepSettings {
    /// The switch; a Required step is always on.
    pub on: bool,
    /// Who decides.
    pub decides: Decides,
    /// The model; none: the engine's choice, as today.
    pub model: Option<ModelChoice>,
    /// "Your instructions" (at most 4 KiB).
    pub instructions: Option<String>,
    /// The full prompt's editable text (at most 64 KiB; never in the snapshot).
    pub prompt: Option<String>,
    /// Step 5's plan reviewer's full prompt: its own key beside `prompt` (Ruling R29 of P4), so
    /// the step's options and their Reset never touch it (at most 64 KiB; never in the
    /// snapshot). Absent on every other step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reviewer_prompt: Option<String>,
    /// When it runs.
    pub run_when: RunWhen,
    /// What it does when it fails.
    pub if_fails: IfFails,
    /// Its own options.
    pub options: StepOptions,
}

/// One layer's change to a step: each field it sets; a null field is the layer below (Reset).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StepPatch {
    pub on: Option<bool>,
    pub decides: Option<Decides>,
    pub model: Option<ModelChoice>,
    pub instructions: Option<String>,
    pub prompt: Option<String>,
    /// Step 5's plan reviewer's full prompt (Ruling R29 of P4).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reviewer_prompt: Option<String>,
    pub run_when: Option<RunWhen>,
    pub if_fails: Option<IfFails>,
    pub options: Option<StepOptions>,
}

impl StepPatch {
    /// Whether the patch sets nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Where a flow value comes from (§7): the chip DEFAULT, MY DEFAULT, REPO FILE or SET HERE.
/// (Named apart from the batch's `Source`.)
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS,
)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FlowSource {
    #[default]
    Default,
    MyDefault,
    RepoFile,
    SetHere,
}

/// Where each of one step's values comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StepSources {
    pub on: FlowSource,
    pub decides: FlowSource,
    pub model: FlowSource,
    pub instructions: FlowSource,
    pub prompt: FlowSource,
    pub run_when: FlowSource,
    pub if_fails: FlowSource,
    pub options: FlowSource,
    /// Step 5's plan reviewer's full prompt (Ruling R29 of P4).
    #[serde(default)]
    pub reviewer_prompt: FlowSource,
}

impl StepSources {
    /// Every value from `source`.
    #[must_use]
    pub fn all(source: FlowSource) -> Self {
        Self {
            on: source,
            decides: source,
            model: source,
            instructions: source,
            prompt: source,
            run_when: source,
            if_fails: source,
            options: source,
            reviewer_prompt: source,
        }
    }
}

/// The key of a step in a flow: a built-in step, or an own step's stable id (D14). On the wire
/// it is one word: the built-in step's name (`plan`) or the own step's id (`o3`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, TS)]
#[ts(export, type = "string")]
pub enum StepKey {
    BuiltIn(BuiltInStep),
    Own(OwnStepId),
}

impl fmt::Display for StepKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuiltIn(step) => {
                let word = serde_json::to_value(step)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default();
                f.write_str(&word)
            }
            Self::Own(id) => f.write_str(id.as_str()),
        }
    }
}

impl Serialize for StepKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for StepKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = String::deserialize(deserializer)?;
        if let Ok(step) = BuiltInStep::deserialize(serde_json::Value::String(word.clone())) {
            return Ok(Self::BuiltIn(step));
        }
        OwnStepId::new(word)
            .map(Self::Own)
            .map_err(serde::de::Error::custom)
    }
}

/// Where an own step runs (D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OwnPoint {
    AfterPlan,
    AfterImplement,
    BeforePr,
    AfterCiGreen,
    AfterMerge,
}

impl OwnPoint {
    /// The built-in step an own step at this point follows (before the PR: after QA), and its
    /// number's stem (`5a`, `7a`, `10a`, `12a`, `13a`).
    pub(crate) fn anchor(self) -> BuiltInStep {
        match self {
            Self::AfterPlan => BuiltInStep::Plan,
            Self::AfterImplement => BuiltInStep::Implement,
            Self::BeforePr => BuiltInStep::Qa,
            Self::AfterCiGreen => BuiltInStep::Follow,
            Self::AfterMerge => BuiltInStep::Merge,
        }
    }
}

/// What an own step is (D13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OwnStepKind {
    /// A command, run in the worktree like a Check.
    Command {
        /// The command.
        command: Command,
    },
    /// A message `step: <text>` to the Item's session, which ends in `READY:`.
    SessionAgent {
        /// The text (at most 4 KiB).
        text: String,
    },
    /// One read-only call that ends in `PASS` or `FAIL: <reason>`.
    FreshAgent {
        /// The text (at most 4 KiB).
        text: String,
    },
    /// A review by these reviewers.
    Review {
        /// The reviewers, what blocks and the fix rounds.
        review: ReviewSetup,
    },
    /// A gold confirm with this question.
    Gate {
        /// The question (at most 4 KiB).
        question: String,
    },
}

impl OwnStepKind {
    /// The kind's word, as a refusal names it.
    fn word(&self) -> &'static str {
        match self {
            Self::Command { .. } => "a command",
            Self::SessionAgent { .. } => "an agent step to the Item's session",
            Self::FreshAgent { .. } => "an agent step to a fresh session",
            Self::Review { .. } => "a review",
            Self::Gate { .. } => "a gate",
        }
    }

    /// The text that says what runs: the command, the agent's text, the review, the question.
    pub(crate) fn what_runs(&self) -> String {
        match self {
            Self::Command { command } => command.to_string(),
            Self::SessionAgent { text } | Self::FreshAgent { text } => text.clone(),
            Self::Review { review } => serde_json::to_string(review).unwrap_or_default(),
            Self::Gate { question } => question.clone(),
        }
    }
}

/// The user's own step at a point of a code flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct OwnStep {
    /// Its stable id.
    pub id: OwnStepId,
    /// Where it runs.
    pub point: OwnPoint,
    /// What it is.
    pub kind: OwnStepKind,
    /// Its name.
    pub name: String,
    /// Its settings.
    pub settings: StepSettings,
}

impl OwnStep {
    /// Whether an own step of `kind` may run at `point` (D13's table; code flows only, D6).
    #[must_use]
    pub fn allowed(point: OwnPoint, kind: &OwnStepKind) -> bool {
        match kind {
            OwnStepKind::FreshAgent { .. } | OwnStepKind::Gate { .. } => true,
            OwnStepKind::Command { .. }
            | OwnStepKind::SessionAgent { .. }
            | OwnStepKind::Review { .. } => matches!(
                point,
                OwnPoint::AfterImplement | OwnPoint::BeforePr | OwnPoint::AfterCiGreen
            ),
        }
    }
}

/// A flow: its id, name, kind, the settings of each of its built-in steps and its own steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct Flow {
    pub id: FlowId,
    pub name: String,
    pub kind: FlowKind,
    pub steps: BTreeMap<BuiltInStep, StepSettings>,
    pub own: Vec<OwnStep>,
}

/// The shared `fixtures/flows.json`.
const BUILT_IN_FLOWS: &str = include_str!("../../../fixtures/flows.json");

/// The six built-in flows (§6.3), as `fixtures/flows.json` holds them: read once.
#[must_use]
pub fn built_in() -> Vec<Flow> {
    built_in_flows().to_vec()
}

/// The six built-in flows, parsed from `fixtures/flows.json` once for the engine's life.
#[must_use]
pub fn built_in_flows() -> &'static [Flow] {
    #[derive(Deserialize)]
    struct File {
        flows: Vec<Flow>,
    }
    static FLOWS: std::sync::LazyLock<Vec<Flow>> = std::sync::LazyLock::new(|| {
        serde_json::from_str::<File>(BUILT_IN_FLOWS)
            .map(|file| file.flows)
            .unwrap_or_default()
    });
    &FLOWS
}

/// A label rule: an Item with `label` is proposed `flow` ([`propose`], Task 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LabelRule {
    pub label: String,
    pub flow: FlowId,
}

/// One layer's change to one flow.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowPatch {
    /// Its name; none: the layer below's.
    pub name: Option<String>,
    /// Its kind: a new flow's only.
    pub kind: Option<FlowKind>,
    /// Each built-in step's change.
    pub steps: BTreeMap<BuiltInStep, StepPatch>,
    /// The own steps, whole; none: the layer below's.
    pub own: Option<Vec<OwnStep>>,
}

/// One layer of a repository's flows (a `flows` doc's, My defaults', the flow file's).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowLayer {
    /// Step 2's change, in every flow (D2).
    pub shared: Option<StepPatch>,
    /// Each flow's change, a new flow's whole.
    pub flows: BTreeMap<FlowId, FlowPatch>,
    /// The label rules, whole; none: the layer below's.
    pub label_rules: Option<Vec<LabelRule>>,
    /// The user flows this layer deletes.
    pub deleted: Vec<FlowId>,
}

/// One step as its layers resolve it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedStep {
    /// The step.
    pub key: StepKey,
    /// Its number in the strip: `1` … `15`, `R1`, `7a`.
    pub number: String,
    /// Its settings.
    pub settings: StepSettings,
    /// Where each value comes from.
    pub sources: StepSources,
}

/// A flow as its layers resolve it: each step's settings with their sources, own steps in
/// their places. Engine-only (an Item's `flowRun`); the snapshot's form is [`FlowView`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedFlow {
    pub id: FlowId,
    pub name: String,
    pub kind: FlowKind,
    /// Every step in its order, own steps included.
    pub steps: Vec<ResolvedStep>,
    /// The own steps.
    pub own: Vec<OwnStep>,
    /// Where the own steps' list comes from.
    pub own_source: FlowSource,
}

/// A step as the snapshot shows it: no prompt text, only whether one is set and where from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StepView {
    pub key: StepKey,
    pub number: String,
    /// Its name: §6.2's, or the own step's.
    pub name: String,
    /// Its settings, `prompt` and step 5's `reviewerPrompt` left out (null).
    pub settings: StepSettings,
    pub sources: StepSources,
    /// Whether a full prompt is set, and where from; none: the built-in text.
    pub prompt_set: Option<FlowSource>,
    /// Step 5: whether the plan reviewer's full prompt is set, and where from.
    pub reviewer_prompt_set: Option<FlowSource>,
    /// Whether the step is Required (no switch).
    pub required: bool,
    /// Whether "who decides" is fixed.
    pub fixed_decides: bool,
    /// A built-in step's values in the layers under the scope's own (Ruling R41): under a
    /// repository My defaults, the accepted flow file, then the built-in; under My defaults the
    /// built-in. What Reset puts back. None for an own step (its list is the flow's `ownBelow`).
    pub below: Option<StepBelow>,
}

/// A step's values under the scope's own layer (Ruling R41), with no prompt text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StepBelow {
    /// Its settings there, `prompt` and `reviewerPrompt` left out (null).
    pub settings: StepSettings,
    /// Where each of them comes from.
    pub sources: StepSources,
    /// Whether a full prompt is set there, and where from; none: the built-in text.
    pub prompt_set: Option<FlowSource>,
    /// Step 5: whether the plan reviewer's full prompt is set there, and where from.
    pub reviewer_prompt_set: Option<FlowSource>,
}

/// A flow as the snapshot shows it ([`ResolvedFlow`] with no prompt text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowView {
    pub id: FlowId,
    pub name: String,
    pub kind: FlowKind,
    pub built_in: bool,
    pub steps: Vec<StepView>,
    pub own: Vec<OwnStep>,
    pub own_source: FlowSource,
    /// The own steps under the scope's own layer, and where they come from (Ruling R41): what
    /// "Use default" puts back.
    pub own_below: Layered<Vec<OwnStep>>,
}

/// A value of the flows and where it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Layered<T> {
    pub value: T,
    pub source: FlowSource,
}

/// Where the repository's flow file stands (Task 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum FileState {
    Offered,
    Accepted,
    KeptMine,
    Invalid { line: u32, why: String },
}

/// The repository's flow file as the engine last read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RepoFileView {
    /// The file's git blob.
    pub blob: String,
    pub state: FileState,
    pub read_at: Timestamp,
}

/// A repository's flows as the snapshot shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RepoFlows {
    pub flows: Vec<FlowView>,
    pub label_rules: Layered<Vec<LabelRule>>,
    /// The label rules under the repository's own layer (Ruling R41): My defaults', else the
    /// accepted flow file's, else none.
    pub label_rules_below: Layered<Vec<LabelRule>>,
    pub file: Option<RepoFileView>,
}

/// My defaults as the snapshot shows them: the flows layer for every repository, the
/// permission mode and allow list, the lowest and highest model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct MyDefaultsView {
    pub flows: Vec<FlowView>,
    pub permission_mode: Shown<PermissionMode>,
    pub allow_list: Shown<Vec<AllowEntry>>,
    pub worker_floor: Shown<LadderStep>,
    pub worker_ceiling: Shown<LadderStep>,
}

/// What one step does for an Item: it runs, it asks the user (what), it is skipped (why), or
/// it depends on a fact the engine cannot read yet (which, D12, D22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "why", rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum Verdict {
    Runs,
    AsksYou(String),
    Skipped(String),
    DependsOn(String),
}

impl Verdict {
    /// Whether the step does not run (a [`Verdict::Skipped`]). A step that depends on a fact
    /// not read yet runs: a change is never let through unchecked for a read that is missing.
    #[must_use]
    pub fn is_skipped(&self) -> bool {
        matches!(self, Self::Skipped(_))
    }
}

/// What [`verdicts`] reads of an Item: the Item (none in a preview of an issue that is no
/// Item), its labels, its rating (none: not rated yet), its repository's Setup, the paths its
/// change touches (none: not read yet), the user's newest "Plan first" on it (none: never
/// set), and of a review item whether the user took its PR over and whether the user's
/// approval holds at its head (both false for any other Item).
#[derive(Debug, Clone, Copy)]
pub struct StepFacts<'a> {
    pub item: Option<&'a Item>,
    pub labels: &'a [String],
    pub rating: Option<&'a Rating>,
    pub setup: &'a ResolvedSetup,
    pub changed_paths: Option<&'a [String]>,
    pub plan_first: Option<bool>,
    pub taken_over: bool,
    pub approved: bool,
}

/// Why a step does not run (engine-only: the rules read the case, the wire its words in
/// [`Verdict::Skipped`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipWhy {
    /// The user's "Plan first" on the Item is off (step 5).
    PlanFirstOff,
    /// The step's switch is off.
    SwitchedOff,
    /// A step it needs is skipped.
    Needs(BuiltInStep),
    /// Its Run when does not hold: the rule in words.
    RunsWhen(String),
    /// No issue (step 1 under "no issue", or a request Item's steps 1 and 4).
    NoIssue,
    /// The rating says no design is needed (step 4b).
    NoDesign,
    /// No reviewer the step runs itself (step 9).
    NoReviewer,
    /// No dev server (step 10).
    NoDevServer,
    /// Only Parts run a dev server, and the change touches none of them (step 10, issue #7).
    NoDevServerInTheChange,
    /// The Item's flow has no such step.
    NotInTheFlow,
    /// The user answered Skip it on the step's Ask me card (D10, P4 Task 4).
    YouSkipped,
    /// The step failed and its If it fails is Skip, or the user answered Skip this step on its
    /// failure card (D11, P4 Task 4): why it failed.
    Failed(String),
}

impl SkipWhy {
    /// Whether the user chose it (a switch, a Run when, "Plan first"), not one of today's
    /// reasons; only these write a `skipped` history line (fix round 1, m5).
    #[must_use]
    pub fn is_a_choice(&self) -> bool {
        matches!(
            self,
            Self::PlanFirstOff
                | Self::SwitchedOff
                | Self::Needs(_)
                | Self::RunsWhen(_)
                | Self::YouSkipped
                | Self::Failed(_)
        )
    }
}

impl fmt::Display for SkipWhy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlanFirstOff => f.write_str("Plan first is off for this Item"),
            Self::SwitchedOff => f.write_str("switched off"),
            Self::Needs(step) => write!(
                f,
                "needs step {} {}, which is skipped",
                step.number(),
                step.name()
            ),
            Self::RunsWhen(rule) => write!(f, "runs when {rule}"),
            Self::NoIssue => f.write_str("no issue"),
            Self::NoDesign => f.write_str("the rating says no design is needed"),
            Self::NoReviewer => f.write_str("no reviewer set"),
            Self::NoDevServer => f.write_str("no dev server"),
            Self::NoDevServerInTheChange => {
                f.write_str("the change touches no part with a dev server")
            }
            Self::NotInTheFlow => f.write_str("this flow has no such step"),
            Self::YouSkipped => f.write_str("you skipped it"),
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

/// One step's verdict as the rules read it: [`Verdict`] with the case of a skip
/// ([`SkipWhy`]). [`Judged::verdict`] is its wire form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judged {
    Runs,
    /// An automatic step set to Ask me: the Ask me card asks before it runs (D10).
    AsksFirst,
    AsksYou(String),
    Skipped(SkipWhy),
    DependsOn(String),
}

impl Judged {
    /// Its wire form.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        match self {
            Self::Runs => Verdict::Runs,
            Self::AsksFirst => Verdict::AsksYou(CONFIRM_FIRST.to_owned()),
            Self::AsksYou(what) => Verdict::AsksYou(what.clone()),
            Self::Skipped(why) => Verdict::Skipped(why.to_string()),
            Self::DependsOn(fact) => Verdict::DependsOn(fact.clone()),
        }
    }

    /// Why the step does not run; none when it runs (or depends on a fact not read: it runs).
    #[must_use]
    pub fn skipped(&self) -> Option<&SkipWhy> {
        match self {
            Self::Skipped(why) => Some(why),
            _ => None,
        }
    }
}

/// Whether `step` of `flow` may be skipped for one Item: it is not Required, and no step of
/// `flow` that is on needs it. The Ask me card offers Skip it (D10), and the failure card Skip
/// this step (D11), only then; a doc that sets If it fails to Skip on another is refused.
#[must_use]
pub fn may_be_skipped(flow: &ResolvedFlow, step: BuiltInStep) -> bool {
    !required(flow.kind, step)
        && !flow.steps.iter().any(|other| match other.key {
            StepKey::BuiltIn(other_step) => {
                other.settings.on && needs(flow.kind, other_step).contains(&step)
            }
            StepKey::Own(_) => false,
        })
}

/// What the step `step` of `flow` does when it fails, after its fix rounds and its one
/// escalation (D11); `Stop` for a step the flow does not have.
#[must_use]
pub fn if_fails_of(flow: &ResolvedFlow, step: BuiltInStep) -> IfFails {
    if !takes_if_fails(flow.kind, step) {
        return IfFails::Stop;
    }
    flow.steps
        .iter()
        .find(|shown| shown.key == StepKey::BuiltIn(step))
        .map_or(IfFails::Stop, |shown| shown.settings.if_fails)
}

/// The history line of a step the rules skip: `skipped <step>: <reason>`.
#[must_use]
pub fn skipped_line(step: BuiltInStep, why: &SkipWhy) -> String {
    format!("skipped {}: {why}", step.name())
}

/// Whether `step` of a flow of `kind` takes no switch and no Run when in its verdict: a
/// Required step, and step 3 (D21: the start card is the user's, not editable).
fn fixed_step(kind: FlowKind, step: BuiltInStep) -> bool {
    required(kind, step) || step == BuiltInStep::Start
}

/// For each step of `flow`, whether it runs for the Item `facts` describes: the one rule the
/// rules, the strip and the Preview call, so the preview and the engine cannot disagree
/// (Review Focus 2). In order: the user's "Plan first" on step 5; the switch (`switched
/// off`); a step whose needed step is skipped; Run when (`runs when <rule>`, or `DependsOn`
/// a fact not read yet), which a Required step and step 3 do not take; today's reasons (step 1
/// with no issue, a claim with no issue, no `design: needed`, no reviewer, no dev server for
/// QA); and who decides (`AsksYou`).
#[must_use]
pub fn verdicts(flow: &ResolvedFlow, facts: &StepFacts<'_>) -> Vec<(StepKey, Verdict)> {
    judged(flow, facts)
        .into_iter()
        .map(|(key, judged)| (key, judged.verdict()))
        .collect()
}

/// [`verdicts`] with the case of each skip, as the rules read it.
#[must_use]
pub fn judged(flow: &ResolvedFlow, facts: &StepFacts<'_>) -> Vec<(StepKey, Judged)> {
    let mut out: Vec<(StepKey, Judged)> = Vec::with_capacity(flow.steps.len());
    for step in &flow.steps {
        let judged = match &step.key {
            StepKey::BuiltIn(built_in) => {
                let needed_skipped = needs(flow.kind, *built_in).iter().find(|needed| {
                    out.iter().any(|(key, judged)| {
                        *key == StepKey::BuiltIn(**needed) && judged.skipped().is_some()
                    })
                });
                built_in_verdict(flow.kind, *built_in, &step.settings, facts, needed_skipped)
            }
            StepKey::Own(_) => own_verdict(&step.settings, facts),
        };
        out.push((step.key.clone(), judged));
    }
    out
}

/// The verdict of the built-in step `step` (see [`verdicts`]).
fn built_in_verdict(
    kind: FlowKind,
    step: BuiltInStep,
    settings: &StepSettings,
    facts: &StepFacts<'_>,
    needed_skipped: Option<&BuiltInStep>,
) -> Judged {
    use BuiltInStep as S;
    if step == S::Plan {
        match facts.plan_first {
            // "Plan first" asks the card even when step 5 is Automatic (D8).
            Some(true) => return decided(step, Decides::AskMe),
            Some(false) => return Judged::Skipped(SkipWhy::PlanFirstOff),
            None => {}
        }
    }
    let fixed = fixed_step(kind, step);
    if !settings.on && !fixed {
        return Judged::Skipped(SkipWhy::SwitchedOff);
    }
    if let Some(needed) = needed_skipped {
        return Judged::Skipped(SkipWhy::Needs(*needed));
    }
    if !fixed && let Some(judged) = run_when_verdict(&settings.run_when, facts) {
        return judged;
    }
    if let Some(why) = todays_reason(step, settings, facts) {
        return why;
    }
    decided(step, fixed_decides(kind, step).unwrap_or(settings.decides))
}

/// An own step's verdict: its switch, its Run when and who decides (Task 5 runs them).
fn own_verdict(settings: &StepSettings, facts: &StepFacts<'_>) -> Judged {
    if !settings.on {
        return Judged::Skipped(SkipWhy::SwitchedOff);
    }
    if let Some(judged) = run_when_verdict(&settings.run_when, facts) {
        return judged;
    }
    match settings.decides {
        Decides::Automatic => Judged::Runs,
        Decides::AskMe => Judged::AsksFirst,
    }
}

/// What an automatic step's Ask me card asks (D10, Task 4).
const CONFIRM_FIRST: &str = "confirm before it runs";

/// A step that runs, as who decides it says: `AsksYou` with what the user does there.
fn decided(step: BuiltInStep, decides: Decides) -> Judged {
    use BuiltInStep as S;
    if decides == Decides::Automatic {
        return Judged::Runs;
    }
    let what = match step {
        S::Start => "you start it",
        S::Plan => "approve the plan",
        S::Qa => "test it by hand",
        S::Merge => "your Yes",
        S::SendReview => "send the review",
        S::Report => "read the report",
        S::Questions => "answer the questions",
        S::Approaches => "pick an approach",
        S::ShortDesign => "approve the design",
        S::Design => "pick a design",
        S::CleanUp => "keep or remove the worktree",
        _ => return Judged::AsksFirst,
    };
    Judged::AsksYou(what.to_owned())
}

/// Run when's verdict: none when the rule holds, else `Skipped(RunsWhen(<rule>))`, or
/// `DependsOn("<fact>: runs when <rule>")` while the fact it reads is not known.
fn run_when_verdict(rule: &RunWhen, facts: &StepFacts<'_>) -> Option<Judged> {
    let holds = match rule {
        RunWhen::Always => return None,
        RunWhen::RatingAsks => facts
            .rating
            .map(|rating| rating.plan == super::rating::PlanNeed::Needed),
        RunWhen::Label { label } => Some(
            facts
                .labels
                .iter()
                .any(|own| own.trim().eq_ignore_ascii_case(label.trim())),
        ),
        RunWhen::SizeAtLeast { size } => facts.rating.map(|rating| {
            rating
                .signals
                .as_ref()
                .is_some_and(|signals| signals.size >= *size)
        }),
        RunWhen::Paths { paths } => facts.changed_paths.map(|changed| {
            changed
                .iter()
                .any(|path| paths.iter().any(|glob| glob_matches(glob, path)))
        }),
        RunWhen::Part { part } => facts.changed_paths.map(|changed| {
            changed
                .iter()
                .any(|path| super::checks::in_part(path, part))
        }),
        RunWhen::TakenOver => Some(facts.taken_over),
        RunWhen::ApprovedOrTakenOver => Some(facts.approved || facts.taken_over),
    };
    let words = rule_words(rule);
    match holds {
        Some(true) => None,
        Some(false) => Some(Judged::Skipped(SkipWhy::RunsWhen(words))),
        None => {
            let fact = if reads_the_change(rule) {
                "the change"
            } else {
                "the rating"
            };
            Some(Judged::DependsOn(format!("{fact}: runs when {words}")))
        }
    }
}

/// Whether `step` of a flow of `kind` comes once the change is read (D12: step 8 and later of
/// a code flow), so a paths or part rule may go on it.
fn reads_a_change(kind: FlowKind, step: BuiltInStep) -> bool {
    use BuiltInStep as S;
    kind == FlowKind::Code
        && matches!(
            step,
            S::Checks
                | S::Review
                | S::Qa
                | S::Publish
                | S::Follow
                | S::Merge
                | S::AfterMerge
                | S::CleanUp
        )
}

/// Whether `rule` reads the change's paths (a paths or a part rule).
fn reads_the_change(rule: &RunWhen) -> bool {
    matches!(rule, RunWhen::Paths { .. } | RunWhen::Part { .. })
}

/// A Run when rule in words: "the rating asks for a plan", "the Item has the label bug", "the
/// size is at least few", "the change touches src/**", "the change touches the part ui".
#[must_use]
pub fn rule_words(rule: &RunWhen) -> String {
    match rule {
        RunWhen::Always => "always".to_owned(),
        RunWhen::RatingAsks => "the rating asks for a plan".to_owned(),
        RunWhen::Label { label } => format!("the Item has the label {label}"),
        RunWhen::SizeAtLeast { size } => {
            let word = serde_json::to_value(size)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            format!("the size is at least {word}")
        }
        RunWhen::Paths { paths } => format!("the change touches {}", paths.join(", ")),
        RunWhen::Part { part } => format!("the change touches the part {part}"),
        RunWhen::TakenOver => "you took the PR over".to_owned(),
        RunWhen::ApprovedOrTakenOver => "you approved the head or took the PR over".to_owned(),
    }
}

/// The Run when a step of a flow of `kind` has that the user may not change: in the Review
/// request flow, 1, 6, 7, 8 and 11 run when the user took the PR over, 12 and 13 also after
/// the user's approval of the head (anti-goal 1: no Worker and no push on a teammate's PR).
#[must_use]
pub fn fixed_run_when(kind: FlowKind, step: BuiltInStep) -> Option<RunWhen> {
    use BuiltInStep as S;
    if kind != FlowKind::ReviewRequest {
        return None;
    }
    match step {
        S::Issue | S::Workspace | S::Implement | S::Checks | S::Publish => Some(RunWhen::TakenOver),
        S::Follow | S::Merge => Some(RunWhen::ApprovedOrTakenOver),
        _ => None,
    }
}

/// Today's reasons a step does not run (P2, P3): step 1 and the claim with no issue, the design
/// proposals with no `design: needed` (a rating not made yet: depends on it), the Review step
/// with no reviewer it runs itself (a PR bot acts in the follow), the QA with no dev server.
fn todays_reason(
    step: BuiltInStep,
    settings: &StepSettings,
    facts: &StepFacts<'_>,
) -> Option<Judged> {
    use BuiltInStep as S;
    let skipped = |why: SkipWhy| Some(Judged::Skipped(why));
    let no_issue = facts.item.is_some_and(|item| item.issue_key().is_none());
    // A taken-over PR has no issue key, yet its Issue step drafts an issue from the PR (Task
    // 18c): only its creation option skips it.
    let issue_from_a_pr = facts.item.is_some_and(taken_over);
    match step {
        S::Issue
            if (no_issue && !issue_from_a_pr)
                || matches!(
                    settings.options,
                    StepOptions::Issue {
                        creation: IssueCreation::NoIssue
                    }
                ) =>
        {
            skipped(SkipWhy::NoIssue)
        }
        S::Claim if no_issue => skipped(SkipWhy::NoIssue),
        // A loose Item under "Start after rating" starts once rated, with no start card: its
        // start asks nobody (Ruling R46 on step 3). A batch's Item, or a loose one held for the
        // user's Yes, is asked by its start card.
        S::Start
            if facts
                .item
                .is_some_and(|item| item.batch.is_none() && !item.held_for_yes) =>
        {
            Some(Judged::Runs)
        }
        S::Design => match facts.rating {
            None => Some(Judged::DependsOn(
                "the rating: runs when the rating says a design is needed".to_owned(),
            )),
            Some(rating) if rating.design != super::rating::Design::Needed => {
                skipped(SkipWhy::NoDesign)
            }
            Some(_) => None,
        },
        S::Review => {
            let reviewers = match &settings.options {
                StepOptions::Review { setup, .. } => setup.runs(),
                _ => Vec::new(),
            };
            if reviewers.is_empty() {
                skipped(SkipWhy::NoReviewer)
            } else {
                None
            }
        }
        S::Qa => qa_reason(facts),
        _ => None,
    }
}

/// Why step 10 (manual QA) does not run, if it does not: with no dev server at all (the whole
/// repository's or a Part's), skipped; with a Part's alone (issue #7), it runs when the change
/// touches a Part with a server (`ResolvedSetup::qa_parts`), is skipped when it touches none,
/// and depends on the change while it is not read.
fn qa_reason(facts: &StepFacts<'_>) -> Option<Judged> {
    let setup = facts.setup;
    if setup.dev_server.value.is_some() {
        return None;
    }
    if !setup.runs_a_dev_server() {
        return Some(Judged::Skipped(SkipWhy::NoDevServer));
    }
    match facts.changed_paths {
        None => Some(Judged::DependsOn(format!(
            "the change: runs when {QA_PART_RULE}"
        ))),
        Some(changed) if setup.qa_parts(Some(changed)).is_empty() => {
            Some(Judged::Skipped(SkipWhy::NoDevServerInTheChange))
        }
        Some(_) => None,
    }
}

/// Step 10's rule when only Parts run a dev server (issue #7), in words.
const QA_PART_RULE: &str = "the change touches a part with a dev server";

/// Whether `path` matches the glob `glob`: `*` any run of characters but `/`, `**` any run of
/// characters, `/` included (`a/**/b` also matches `a/b`), `?` one character but `/`.
#[must_use]
pub fn glob_matches(glob: &str, path: &str) -> bool {
    fn at(glob: &[char], path: &[char]) -> bool {
        match glob.split_first() {
            None => path.is_empty(),
            Some(('*', rest)) if rest.first() == Some(&'*') => {
                let rest = &rest[1..];
                // `**/` also matches no folder at all.
                if rest.first() == Some(&'/') && at(&rest[1..], path) {
                    return true;
                }
                (0..=path.len()).any(|skip| at(rest, &path[skip..]))
            }
            Some(('*', rest)) => (0..=path.len())
                .take_while(|skip| *skip == 0 || path[skip - 1] != '/')
                .any(|skip| at(rest, &path[skip..])),
            Some(('?', rest)) => path
                .split_first()
                .is_some_and(|(first, tail)| *first != '/' && at(rest, tail)),
            Some((first, rest)) => path
                .split_first()
                .is_some_and(|(own, tail)| own == first && at(rest, tail)),
        }
    }
    let glob: Vec<char> = glob.trim().trim_start_matches("./").chars().collect();
    let path: Vec<char> = path.chars().collect();
    at(&glob, &path)
}

/// The names of the steps of `flow` whose verdict in `rows` asks the user (board 3.7's last
/// line), in the flow's order.
#[must_use]
pub fn needs_you(flow: &ResolvedFlow, rows: &[(StepKey, Verdict)]) -> Vec<String> {
    rows.iter()
        .filter(|(_, verdict)| matches!(verdict, Verdict::AsksYou(_)))
        .map(|(key, _)| step_name(flow, key))
        .collect()
}

/// The name of the step `key` of `flow`: §6.2's, or the own step's.
#[must_use]
pub fn step_name(flow: &ResolvedFlow, key: &StepKey) -> String {
    match key {
        StepKey::BuiltIn(step) => step.name().to_owned(),
        StepKey::Own(id) => flow
            .own
            .iter()
            .find(|own| own.id == *id)
            .map(|own| own.name.clone())
            .unwrap_or_default(),
    }
}

/// The preview of `flow` for the Item `facts` describes (board 3.7, D22): each step with its
/// number, name and verdict, and the moments that need the user. It reads; it runs and rates
/// nothing.
#[must_use]
pub fn preview(flow: &ResolvedFlow, title: String, facts: &StepFacts<'_>) -> FlowPreview {
    let verdicts = verdicts(flow, facts);
    let needs_you = needs_you(flow, &verdicts);
    let rows = flow
        .steps
        .iter()
        .zip(verdicts)
        .map(|(step, (key, verdict))| PreviewRow {
            name: step_name(flow, &key),
            number: step.number.clone(),
            key,
            verdict,
        })
        .collect();
    FlowPreview {
        title,
        rows,
        needs_you,
    }
}

/// One row of a flow's preview (board 3.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PreviewRow {
    pub key: StepKey,
    pub number: String,
    pub name: String,
    pub verdict: Verdict,
}

/// The answer of `flow.preview` (board 3.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowPreview {
    pub title: String,
    pub rows: Vec<PreviewRow>,
    pub needs_you: Vec<String>,
}

/// One difference between two versions of the flows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowChange {
    pub key: String,
    pub step: Option<StepKey>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// One saved version of a repository's flows (History).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowVersion {
    pub doc: InboxId,
    pub at: Timestamp,
    /// `desktop`, or the paired device's name.
    pub by: String,
    pub changes: Vec<FlowChange>,
}

/// Which of a step's prompts `prompt.get` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PromptWhich {
    Main,
    PlanReviewer,
}

/// The answer of `prompt.get`: the editable text, the engine's frame, and where the text comes
/// from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PromptView {
    pub editable: String,
    pub frame: String,
    pub source: FlowSource,
}

/// The answer of `flows.export`: the flow file's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FlowsExport {
    pub text: String,
}

/// What a new layer of a repository's flows would change from now (P4 Task 11, Ruling R9):
/// `flows.import`'s and `flows.restore`'s answer, computed over every layer of the repository
/// as the flow file card is. `changes` names each flow the new layer would drop (`<flow>`,
/// `to` none); `newCommands` each command and text it brings; `layer` the layer the HUD sends
/// as the `flows` doc with `imported` (Import only: a restore's layer the engine builds itself
/// from the version, so no prompt text travels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowsChange {
    pub changes: Vec<FlowChange>,
    pub new_commands: Vec<String>,
    /// Each flow of the file left out, as the flow file card's `leftOut` (Ruling R32).
    pub left_out: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub layer: Option<FlowLayer>,
}

/// `flows.import`'s answer: what the file would change, or the line of the file that does not
/// read and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum FlowsImport {
    Read(Box<FlowsChange>),
    Invalid { line: u32, why: String },
}

/// `flows.save`'s answer (D19, Ruling R35): the branch pushed (`jarvis/flows-<first 12 hex of
/// its commit>`) and the PR opened or taken; under the write guard nothing is pushed or opened
/// (`number` and `url` none) and `held` is the guard's "would …" lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FlowsSaved {
    pub branch: String,
    #[ts(type = "number | null")]
    pub number: Option<u64>,
    pub url: Option<String>,
    pub held: Vec<String>,
}

/// The facts of Item `item` (`id`; none where the caller has none, and then its "Plan first"
/// is not read) for [`judged`], with its repository's Setup `setup`: its labels, rating,
/// "Plan first", and the paths its change touches, read for the commit `at` only (none: the
/// newest read; another commit's paths are not read, so a paths rule depends on the change,
/// fix round 1 I2).
fn facts_of<'a>(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: Option<&super::ids::ItemId>,
    item: &'a Item,
    setup: &'a ResolvedSetup,
    at: Option<&str>,
) -> StepFacts<'a> {
    StepFacts {
        item: Some(item),
        labels: &item.labels,
        rating: item.rating.as_ref(),
        setup,
        changed_paths: item.changed_paths_at(at),
        plan_first: id.and_then(|id| super::planner::plan_command(inbox, id, item)),
        taken_over: taken_over(item),
        approved: approved(item),
    }
}

/// Whether the user's approval of review item `item` holds at its PR's head as last read.
fn approved(item: &Item) -> bool {
    item.pr
        .as_ref()
        .and_then(|pr| pr.head.as_deref())
        .is_some_and(|head| super::review_items::approved_at_head(item, head))
}

/// Whether the user took `item`'s PR over (a review item's take over).
pub(crate) fn taken_over(item: &Item) -> bool {
    item.requested_review
        .as_ref()
        .is_some_and(|review| review.taken_over.is_some())
}

/// The verdicts of Item `item` ([`facts_of`], at its newest read change) under the flow it
/// reads ([`of_item`]): what the strip shows (Review Focus 2).
#[must_use]
pub(crate) fn item_verdicts(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: Option<&super::ids::ItemId>,
    item: &Item,
) -> (ResolvedFlow, Vec<(StepKey, Verdict)>) {
    let flow = of_item(state, inbox, item);
    let setup = super::repo_setup::setup_of(state, inbox, &item.repo);
    let verdicts = verdicts(&flow, &facts_of(inbox, id, item, &setup, None));
    (flow, verdicts)
}

/// What the rules ask at the entry of the built-in `step` for Item `item` (`id` when the
/// caller has it), its change read for the commit `at` (none: a step before the change): its
/// verdict with the case of a skip; a step its flow does not have is skipped.
#[must_use]
pub(crate) fn step_verdict(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (Option<&super::ids::ItemId>, &Item),
    step: BuiltInStep,
    at: Option<&str>,
) -> Judged {
    let flow = of_item(state, inbox, item);
    let setup = super::repo_setup::setup_of(state, inbox, &item.repo);
    judged(&flow, &facts_of(inbox, id, item, &setup, at))
        .into_iter()
        .find_map(|(key, judged)| (key == StepKey::BuiltIn(step)).then_some(judged))
        .unwrap_or(Judged::Skipped(SkipWhy::NotInTheFlow))
}

/// The verdict of the own step `step` of Item `item`'s flow ([`of_item`]) at the commit `at`
/// (P4 Task 5): the one rule an own step's entry reads, as [`step_verdict`] is a built-in
/// step's; a step the flow no longer holds is skipped ([`SkipWhy::NotInTheFlow`]).
#[must_use]
pub(crate) fn own_step_verdict(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (Option<&super::ids::ItemId>, &Item),
    step: &OwnStepId,
    at: Option<&str>,
) -> Judged {
    let flow = of_item(state, inbox, item);
    let setup = super::repo_setup::setup_of(state, inbox, &item.repo);
    judged(&flow, &facts_of(inbox, id, item, &setup, at))
        .into_iter()
        .find_map(|(key, judged)| (key == StepKey::Own(step.clone())).then_some(judged))
        .unwrap_or(Judged::Skipped(SkipWhy::NotInTheFlow))
}

/// The preview of the flow `flow` of `repo` on its issue `key` (`flow.preview`, board 3.7, D22):
/// the issue's `title` and `labels` as GitHub gave them, and, when the issue is an Item of
/// `state`, its rating, its change and its "Plan first", and its copy of the flow when it started
/// on `flow` (D3). With no rating, a row that reads one
/// depends on it. It rates nothing and changes nothing.
#[must_use]
pub fn preview_issue(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (repo, flow): (&RepoName, &FlowId),
    key: &super::board::IssueKey,
    (title, labels): (&str, &[String]),
) -> FlowPreview {
    let setup = super::repo_setup::setup_of(state, inbox, repo.as_str());
    let item = state
        .items
        .iter()
        .find(|(_, item)| item.issue_key().as_ref() == Some(key));
    // An Item that started on this flow runs its copy (D3, P4 Task 4): the preview shows what
    // the engine does, so it reads the copy; another flow's preview is what would be.
    let resolved = item
        .map(|(_, item)| item)
        .filter(|item| {
            item.flow_run.is_some() && item.flow.clone().unwrap_or_else(FlowId::feature) == *flow
        })
        .map_or_else(
            || flow_of(state, inbox, repo.as_str(), flow),
            |item| of_item(state, inbox, item),
        );
    let facts = StepFacts {
        item: item.map(|(_, item)| item),
        labels,
        rating: item.and_then(|(_, item)| item.rating.as_ref()),
        setup: &setup,
        changed_paths: item
            .and_then(|(_, item)| item.changed_paths.as_ref())
            .map(|changed| changed.paths.as_slice()),
        plan_first: item.and_then(|(id, item)| super::planner::plan_command(inbox, id, item)),
        taken_over: item.is_some_and(|(_, item)| taken_over(item)),
        approved: item.is_some_and(|(_, item)| approved(item)),
    };
    preview(&resolved, format!("#{} {title}", key.number), &facts)
}

// ---------------------------------------------------------------------------------------------
// Resolving the layers.

/// The default settings of `step` in a flow of `kind` (a user flow's base): Feature's for a
/// code step, else the built-in flow of that kind's.
fn base_of(kind: FlowKind) -> Option<Flow> {
    let id = match kind {
        FlowKind::Code => "feature",
        FlowKind::Research => "research",
        FlowKind::Brainstorm => "brainstorm",
        FlowKind::ReviewRequest => REVIEW_REQUEST_FLOW,
    };
    built_in_flows()
        .iter()
        .find(|flow| flow.id.as_str() == id)
        .cloned()
}

impl StepSettings {
    /// These settings with each value `patch` sets in its place, from `source`.
    fn apply(&mut self, sources: &mut StepSources, patch: &StepPatch, source: FlowSource) {
        macro_rules! over {
            ($field:ident) => {
                if let Some(value) = &patch.$field {
                    self.$field = value.clone();
                    sources.$field = source;
                }
            };
            (optional $field:ident) => {
                if let Some(value) = &patch.$field {
                    self.$field = Some(value.clone());
                    sources.$field = source;
                }
            };
        }
        over!(on);
        over!(decides);
        over!(optional model);
        over!(optional instructions);
        over!(optional prompt);
        over!(optional reviewer_prompt);
        over!(run_when);
        over!(if_fails);
        over!(options);
    }
}

/// The flow `id` as `layers` (lowest first, each with its source) resolve it; none for a flow
/// no layer holds, or one a layer deleted.
#[must_use]
pub fn resolve(id: &FlowId, layers: &[(FlowSource, &FlowLayer)]) -> Option<ResolvedFlow> {
    let mut flow = built_in_flows().iter().find(|flow| &flow.id == id).cloned();
    let mut name_and_kind = flow.as_ref().map(|flow| (flow.name.clone(), flow.kind));
    let mut sources: BTreeMap<BuiltInStep, StepSources> = flow
        .as_ref()
        .map(|flow| {
            flow.steps
                .keys()
                .map(|step| (*step, StepSources::all(FlowSource::Default)))
                .collect()
        })
        .unwrap_or_default();
    let mut own_source = FlowSource::Default;
    for (source, layer) in layers {
        if !id.is_built_in() && layer.deleted.contains(id) {
            flow = None;
            name_and_kind = None;
            continue;
        }
        if let Some(patch) = layer.flows.get(id) {
            if flow.is_none() {
                let kind = patch.kind?;
                let mut base = base_of(kind)?;
                base.id = id.clone();
                sources = base
                    .steps
                    .keys()
                    .map(|step| (*step, StepSources::all(*source)))
                    .collect();
                name_and_kind = Some((base.name.clone(), kind));
                flow = Some(base);
            }
            let Some(current) = flow.as_mut() else {
                continue;
            };
            if let Some(name) = &patch.name
                && let Some((own_name, _)) = name_and_kind.as_mut()
            {
                own_name.clone_from(name);
            }
            for (step, step_patch) in &patch.steps {
                if let (Some(settings), Some(step_sources)) =
                    (current.steps.get_mut(step), sources.get_mut(step))
                {
                    settings.apply(step_sources, step_patch, *source);
                }
            }
            if let Some(own) = &patch.own {
                current.own.clone_from(own);
                own_source = *source;
            }
        }
        if let (Some(shared), Some(current)) = (&layer.shared, flow.as_mut())
            && let (Some(settings), Some(step_sources)) = (
                current.steps.get_mut(&BuiltInStep::Rate),
                sources.get_mut(&BuiltInStep::Rate),
            )
        {
            settings.apply(step_sources, shared, *source);
        }
    }
    let flow = flow?;
    let (name, kind) = name_and_kind?;
    Some(ordered(flow, name, kind, &sources, own_source))
}

/// `flow`'s steps in their order, each own step after its point's anchor.
fn ordered(
    flow: Flow,
    name: String,
    kind: FlowKind,
    sources: &BTreeMap<BuiltInStep, StepSources>,
    own_source: FlowSource,
) -> ResolvedFlow {
    let mut resolved = Vec::new();
    for step in steps(kind) {
        let Some(settings) = flow.steps.get(step) else {
            continue;
        };
        resolved.push(ResolvedStep {
            key: StepKey::BuiltIn(*step),
            number: step.number().to_owned(),
            settings: settings.clone(),
            sources: sources
                .get(step)
                .copied()
                .unwrap_or(StepSources::all(FlowSource::Default)),
        });
        if kind == FlowKind::Code {
            let at_point = flow.own.iter().filter(|own| own.point.anchor() == *step);
            for (index, own) in at_point.enumerate() {
                resolved.push(ResolvedStep {
                    key: StepKey::Own(own.id.clone()),
                    number: format!("{}{}", step.number(), letter(index)),
                    settings: own.settings.clone(),
                    sources: StepSources::all(own_source),
                });
            }
        }
    }
    ResolvedFlow {
        id: flow.id,
        name,
        kind,
        steps: resolved,
        own: flow.own,
        own_source,
    }
}

/// `a` for the first own step at a point, `b` for the second, …
fn letter(index: usize) -> char {
    u8::try_from(index)
        .ok()
        .and_then(|index| b'a'.checked_add(index))
        .map_or('z', char::from)
}

/// The newest taken `flows` doc's layer of `repo`.
pub(crate) fn newest_repo_layer<'a>(
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> Option<&'a FlowLayer> {
    inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| match doc {
            InboxDoc::Flows {
                repo: named, layer, ..
            } if named == repo.as_str() => Some((doc.taking_order(id), &**layer)),
            _ => None,
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .map(|(_, layer)| layer)
}

/// The newest taken `myDefaults` doc of `inbox` and its id (it is a whole layer); none
/// without one.
#[must_use]
pub fn newest_my_defaults(inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<(&InboxId, &InboxDoc)> {
    inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some() && matches!(doc, InboxDoc::MyDefaults { .. }))
        .max_by(|(left_id, left), (right_id, right)| {
            left.taking_order(left_id)
                .cmp(&right.taking_order(right_id))
        })
}

/// My defaults' flows layer; none without a taken `myDefaults` doc that sets one.
fn my_defaults_layer(inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<&FlowLayer> {
    match newest_my_defaults(inbox)?.1 {
        InboxDoc::MyDefaults { flows, .. } => flows.as_deref(),
        _ => None,
    }
}

/// The layers of `repo` over the built-in flows, lowest first: My defaults, the flow file the
/// user accepted (`state.flow_files`, P4 Task 11, REPO FILE), then this repository's own.
fn layers_of<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: Option<&RepoName>,
) -> Vec<(FlowSource, &'a FlowLayer)> {
    let mut layers = layers_below(state, inbox, repo);
    if let Some(layer) = repo.and_then(|repo| newest_repo_layer(inbox, repo)) {
        layers.push((FlowSource::SetHere, layer));
    }
    layers
}

/// Every repository with a flow layer of its own: an accepted flow file, or a taken `flows`
/// doc. What a `myDefaults` doc, the layer under them all, is judged over (Ruling R36).
fn repos_with_layers(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> BTreeSet<RepoName> {
    let with_a_file = state
        .flow_files
        .iter()
        .filter(|(_, record)| record.accepted.is_some())
        .map(|(repo, _)| repo.clone());
    let with_a_doc = inbox.values().filter_map(|doc| match doc {
        InboxDoc::Flows {
            repo,
            done_at: Some(_),
            ..
        } => RepoName::new(repo.as_str()).ok(),
        _ => None,
    });
    with_a_file.chain(with_a_doc).collect()
}

/// Every layer of `repo` over the built-in flows, lowest first (`layers_of`'s): the layers a
/// flow's kind is fixed by (Ruling R36, [`kind_fixed_by`]), whichever of them a new version
/// replaces.
pub(crate) fn layers_of_repo<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> Vec<(FlowSource, &'a FlowLayer)> {
    layers_of(state, inbox, Some(repo))
}

/// The layers under `repo`'s own (SET HERE), lowest first: My defaults, then the flow file the
/// user accepted. What a `flows` doc of `repo` is judged over.
pub(crate) fn layers_below<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: Option<&RepoName>,
) -> Vec<(FlowSource, &'a FlowLayer)> {
    let mut layers = Vec::new();
    if let Some(layer) = my_defaults_layer(inbox) {
        layers.push((FlowSource::MyDefault, layer));
    }
    if let Some(layer) = repo.and_then(|repo| super::flow_file::accepted_layer(state, repo)) {
        layers.push((FlowSource::RepoFile, layer));
    }
    layers
}

/// The repository's own flows (Export, Save to the repository): the accepted flow file's layer
/// with the newest taken `flows` doc's over it, each value from the higher that sets it, and no
/// flow either deletes; step 2 (`shared`) is left out, as a flow file never holds it.
#[must_use]
pub fn own_layer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> FlowLayer {
    let file = super::flow_file::accepted_layer(state, repo);
    let here = newest_repo_layer(inbox, repo);
    let mut merged = file.cloned().unwrap_or_default();
    if let Some(here) = here {
        for (id, patch) in &here.flows {
            let below = merged.flows.entry(id.clone()).or_default();
            *below = merge_patch(below, patch);
        }
        if here.label_rules.is_some() {
            merged.label_rules.clone_from(&here.label_rules);
        }
        for id in &here.deleted {
            merged.flows.remove(id);
        }
    }
    merged.shared = None;
    merged.deleted.clear();
    merged
}

/// `above` over `below`: each value `above` sets, else `below`'s.
fn merge_patch(below: &FlowPatch, above: &FlowPatch) -> FlowPatch {
    let mut steps = below.steps.clone();
    for (step, patch) in &above.steps {
        let under = steps.entry(*step).or_default();
        *under = StepPatch {
            on: patch.on.or(under.on),
            decides: patch.decides.or(under.decides),
            model: patch.model.clone().or_else(|| under.model.clone()),
            instructions: patch
                .instructions
                .clone()
                .or_else(|| under.instructions.clone()),
            prompt: patch.prompt.clone().or_else(|| under.prompt.clone()),
            reviewer_prompt: patch
                .reviewer_prompt
                .clone()
                .or_else(|| under.reviewer_prompt.clone()),
            run_when: patch.run_when.clone().or_else(|| under.run_when.clone()),
            if_fails: patch.if_fails.or(under.if_fails),
            options: patch.options.clone().or_else(|| under.options.clone()),
        };
    }
    FlowPatch {
        name: above.name.clone().or_else(|| below.name.clone()),
        kind: above.kind.or(below.kind),
        steps,
        own: above.own.clone().or_else(|| below.own.clone()),
    }
}

/// The layers a prompt read at a scope sees (`prompt.get`, P4 Task 10): a repository's
/// (`repo`) are My defaults' and its own, My defaults' (none) its own; with `below`, the layers
/// under the scope's own: My defaults' under a repository, none under My defaults.
#[must_use]
pub(crate) fn scope_layers<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: Option<&RepoName>,
    below: bool,
) -> Vec<(FlowSource, &'a FlowLayer)> {
    match (repo, below) {
        (Some(repo), false) => layers_of(state, inbox, Some(repo)),
        (Some(repo), true) => layers_below(state, inbox, Some(repo)),
        (None, false) => layers_of(state, inbox, None),
        (None, true) => Vec::new(),
    }
}

/// Settings with `options` and every other value its plainest: on, Automatic, no model, no
/// text, always, Stop.
#[must_use]
pub(crate) fn bare_settings(options: StepOptions) -> StepSettings {
    StepSettings {
        on: true,
        decides: Decides::Automatic,
        model: None,
        instructions: None,
        prompt: None,
        reviewer_prompt: None,
        run_when: RunWhen::Always,
        if_fails: IfFails::Stop,
        options,
    }
}

/// The flow `flow` of `repo`: the built-in flows, My defaults, the flow file and the newest taken
/// `flows` doc of `repo`. A flow no layer holds (a deleted one) reads as Feature. The one seam
/// every rule reads; `state` gives the flow file's accepted layer (Task 11).
#[must_use]
pub fn flow_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &str,
    flow: &FlowId,
) -> ResolvedFlow {
    let repo = RepoName::new(repo).ok();
    let layers = layers_of(state, inbox, repo.as_ref());
    resolve_or_feature(flow, &layers)
}

/// Why [`propose`] chose a label rule's flow: `label <name>`, the rule's label (Ruling R48:
/// Add work's row says it in one word).
#[must_use]
pub fn by_label(label: &str) -> String {
    format!("label {}", label.trim())
}

/// Why [`propose`] chose Quick fix: the rating's signals are small and clear (D4).
pub const SMALL_AND_CLEAR: &str = "small and clear";

/// Why [`propose`] chose Feature: the rating's size, clarity or risk is not Quick fix's (D4),
/// or the rating has no signals.
pub const NOT_SMALL_AND_CLEAR: &str = "not small and clear";

/// Which flow the engine proposes for `item` (spec §6.3, D4, P4 Task 6): the first of `rules`
/// whose label the Item has (any case), whatever flow of the repository it names (Ruling R22: a
/// label rule is the user's pick made in advance; D5's Research is one case); else Quick fix
/// when the rating's signals fit it (`routing::quick_fix_fits`), else Feature. The rating never
/// proposes Research, Brainstorm or Quick task: only the user's pick or a label rule gives
/// them. With the why, as `Item.flowProposed` keeps it ([`by_label`], [`SMALL_AND_CLEAR`],
/// [`NOT_SMALL_AND_CLEAR`]).
#[must_use]
pub fn propose(item: &Item, rating: Option<&Rating>, rules: &[LabelRule]) -> (FlowId, String) {
    let labelled = rules.iter().find(|rule| {
        item.labels
            .iter()
            .any(|label| label.trim().eq_ignore_ascii_case(rule.label.trim()))
    });
    if let Some(rule) = labelled {
        return (rule.flow.clone(), by_label(&rule.label));
    }
    match rating.and_then(|rating| rating.signals.as_ref()) {
        Some(signals) if super::routing::quick_fix_fits(signals) => {
            (FlowId::quick_fix(), SMALL_AND_CLEAR.to_owned())
        }
        _ => (FlowId::feature(), NOT_SMALL_AND_CLEAR.to_owned()),
    }
}

/// `repo`'s label rules, whole from the newest layer that sets them.
#[must_use]
pub fn label_rules(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &str,
) -> Vec<LabelRule> {
    let repo = RepoName::new(repo).ok();
    label_rules_of(&layers_of(state, inbox, repo.as_ref())).value
}

/// Whether `repo` has the flow `flow` (a built-in one, or a user flow no layer deleted).
#[must_use]
pub fn has_flow(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &str,
    flow: &FlowId,
) -> bool {
    let repo = RepoName::new(repo).ok();
    resolve(flow, &layers_of(state, inbox, repo.as_ref())).is_some()
}

/// Whether `item` may still take a new flow: it has not started (no copy of its flow, D3, no
/// step, no Worker).
#[must_use]
pub fn flow_may_change(item: &Item) -> bool {
    item.flow_run.is_none() && item.step.is_none() && item.worker.is_none() && item.pr.is_none()
}

/// Why a `changeFlow` command is `invalid` before it is stored (P4 Task 6, any device's): its
/// Item is a review item ([`REVIEW_ITEM_FLOW`]), the flow is the Review request flow
/// ([`ONLY_REVIEW_ITEMS`]), its Item started (`commands::FLOW_IS_FIXED`: it holds a copy of its
/// flow, D3, or a step, a Worker or a PR), or its repository has no such flow (`<repo> has no
/// flow <id>`). None for an Item the state does not hold (the take notes it) and for any other
/// doc.
#[must_use]
pub fn change_flow_refusal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc: &InboxDoc,
) -> Option<String> {
    let InboxDoc::Command {
        command: super::inbox::CommandType::ChangeFlow,
        item: Some(item_id),
        flow: Some(flow),
        ..
    } = doc
    else {
        return None;
    };
    let item = state.items.get(item_id)?;
    if super::review_items::is_review_item(item) {
        return Some(REVIEW_ITEM_FLOW.to_owned());
    }
    if let Some(refusal) = flow_refusal_for(item, flow) {
        return Some(refusal.to_owned());
    }
    if !flow_may_change(item) || super::planner::has_started(item) {
        return Some(super::commands::FLOW_IS_FIXED.to_owned());
    }
    (!has_flow(state, inbox, &item.repo, flow)).then(|| no_flow(&item.repo, flow))
}

/// The one wording of a flow `repo` does not have: `<repo> has no flow <id>` (a `changeFlow`,
/// a start card row's chip, an Add work or Describe pick).
#[must_use]
pub fn no_flow(repo: &str, flow: &FlowId) -> String {
    format!("{repo} has no flow {flow}")
}

/// The user's pick of `flow` for `item` (Add work, Describe, the start card's chip, Change
/// flow): its flow, no longer proposed.
pub(crate) fn pick(item: &mut Item, flow: &FlowId) {
    item.flow = Some(flow.clone());
    item.flow_proposed = None;
}

/// The proposal ([`propose`]) at `item`'s rating `rating`, under `repo`'s label rules in
/// `inbox`: taken only while the user picked no flow (none, or a proposed one) and the Item has
/// not started ([`flow_may_change`]); whether the flow changed.
pub(crate) fn propose_at_rating(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &mut Item,
    rating: &Rating,
) -> bool {
    let picked = item.flow.is_some() && item.flow_proposed.is_none();
    if picked || !flow_may_change(item) {
        return false;
    }
    let (flow, why) = propose(item, Some(rating), &label_rules(state, inbox, &item.repo));
    let changed = item.flow.as_ref() != Some(&flow);
    item.flow = Some(flow);
    item.flow_proposed = Some(why);
    changed
}

/// The flow `id` as `layers` resolve it, else Feature's (a flow no layer holds, a deleted one).
#[must_use]
pub fn resolve_or_feature(id: &FlowId, layers: &[(FlowSource, &FlowLayer)]) -> ResolvedFlow {
    resolve(id, layers)
        .or_else(|| resolve(&FlowId::feature(), layers))
        .unwrap_or_else(|| ordered_default(&FlowId::feature()))
}

/// Every flow of `repo` (none: the flows of a repository with no layer of its own), each as its
/// layers resolve it: what the work side reads (`work::SetupBook`).
#[must_use]
pub fn every_flow(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: Option<&RepoName>,
) -> BTreeMap<FlowId, ResolvedFlow> {
    let layers = layers_of(state, inbox, repo);
    flow_ids(&layers)
        .into_iter()
        .filter_map(|id| resolve(&id, &layers).map(|flow| (id, flow)))
        .collect()
}

/// The flow `item` reads: the copy of its first start when it holds one (D3), else its flow
/// (Feature when it names none) as its repository's layers resolve it now.
#[must_use]
pub fn of_item(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, item: &Item) -> ResolvedFlow {
    if let Some(run) = &item.flow_run {
        return (**run).clone();
    }
    flow_of(state, inbox, &item.repo, &named_flow(item))
}

/// The flow `item` names: its own, else the one its kind of Item takes (Review request for a
/// review item, which may take no other; Feature for any other Item).
#[must_use]
pub(crate) fn named_flow(item: &Item) -> FlowId {
    item.flow.clone().unwrap_or_else(|| {
        if super::review_items::is_review_item(item) {
            FlowId::review_request()
        } else {
            FlowId::feature()
        }
    })
}

/// The flow each Item reads ([`of_item`]) for the work side (`work::SetupBook`): its copy once
/// started (D3), else the flow it names, the user's pick or the proposal, as its repository's
/// layers resolve it (final review M4: a rating's fields come from it). An Item that names no
/// flow and has no copy is left out: the work side reads its repository's Feature.
#[must_use]
pub fn item_flows(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> BTreeMap<super::ids::ItemId, ResolvedFlow> {
    state
        .items
        .iter()
        .filter(|(_, item)| item.flow_run.is_some() || item.flow.is_some())
        .map(|(id, item)| (id.clone(), of_item(state, inbox, item)))
        .collect()
}

/// The kind of `item`'s flow ([`of_item`]'s): the kind of its first
/// start's copy, else of its flow as its repository's layers resolve it. Never an id check
/// (Ruling R21): a user's copy of Research is Research.
#[must_use]
pub(crate) fn kind_of_item(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> FlowKind {
    if let Some(run) = &item.flow_run {
        return run.kind;
    }
    let id = named_flow(item);
    let repo = RepoName::new(item.repo.as_str()).ok();
    resolve_or_feature(&id, &layers_of(state, inbox, repo.as_ref())).kind
}

/// The id of the built-in Review request flow, which every review item takes, and only a review
/// item (the Review desk).
pub const REVIEW_REQUEST_FLOW: &str = "review-request";

/// Why an Item that is no review item may not take the Review request flow (a start card's
/// chip, Change flow, Add work, Describe).
pub const ONLY_REVIEW_ITEMS: &str = "only a review item takes the Review request flow";

/// Why a review item may not take another flow, nor change its flow at all.
pub const REVIEW_ITEM_FLOW: &str = "a review item keeps the Review request flow";

/// Why `item` may not take `flow`: a review item takes the Review request flow alone, and no
/// other Item takes it (its steps read a PR's review, never an issue). The one rule each
/// picker asks beside [`has_flow`].
#[must_use]
pub fn flow_refusal_for(item: &Item, flow: &FlowId) -> Option<&'static str> {
    let review = *flow == FlowId::review_request();
    match (super::review_items::is_review_item(item), review) {
        (true, false) => Some(REVIEW_ITEM_FLOW),
        (false, true) => Some(ONLY_REVIEW_ITEMS),
        _ => None,
    }
}

/// The history line of the user's RETRY on a blocked Item that held a copy of its flow (D3):
/// the copy is taken again from the flow as its layers resolve it now.
pub const FLOW_READ_AGAIN: &str = "the flow was read again";

/// The history line of the user's RETRY on a blocked Item whose flow `name` was deleted
/// (Ruling R40): it keeps the copy of its first start.
#[must_use]
pub fn flow_gone_on_retry(name: &str) -> String {
    format!("{name} was deleted: the flow of its first start is kept")
}

/// The history line of an Item not yet started whose flow `deleted` went (D3, Ruling R40): it
/// is back on the engine's proposal, `proposed`.
#[must_use]
pub fn back_to_proposal_line(deleted: &str, proposed: &str) -> String {
    format!("{deleted} was deleted: back to {proposed}")
}

/// Whether the commit from `before` (and `inbox`) to `after` (and `inbox_after`) may remove a
/// flow: it takes a `flows` or `myDefaults` doc, or changes a repository's accepted flow file.
fn may_remove_a_flow(
    before: &HudState,
    after: Option<&HudState>,
    written: &BTreeMap<InboxId, InboxDoc>,
) -> bool {
    written.values().any(|doc| {
        doc.done_at().is_some()
            && matches!(doc, InboxDoc::Flows { .. } | InboxDoc::MyDefaults { .. })
    }) || after.is_some_and(|after| after.flow_files != before.flow_files)
}

/// D3 (Ruling R40, final review I1): in a commit that takes a `flows` or `myDefaults` doc or a
/// flow file, each Item not yet started ([`flow_may_change`]) whose flow no layer holds any more
/// goes back to the engine's proposal ([`propose`] at its rating, under the label rules whose
/// flow still stands), never a fixed Feature, with the line [`back_to_proposal_line`]; an Item
/// whose deleted flow was a Research or a Brainstorm flow goes to the built-in flow of that kind,
/// still the user's pick (Ruling R40b: a kind never changes without the user, and these flows
/// write no code). A
/// started Item keeps its copy (`flow_run`). `patch_state` is the commit's new state, `written`
/// its docs; the state is set when an Item changed.
pub(crate) fn back_to_proposals(
    before: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    patch_state: &mut Option<HudState>,
    written: &BTreeMap<InboxId, InboxDoc>,
    now: &super::ids::Timestamp,
) {
    if !may_remove_a_flow(before, patch_state.as_ref(), written) {
        return;
    }
    let mut inbox_after = inbox.clone();
    inbox_after.extend(written.iter().map(|(id, doc)| (id.clone(), doc.clone())));
    let after = patch_state.as_ref().unwrap_or(before);
    let moves: Vec<(super::ids::ItemId, FlowId, Option<String>, String)> = after
        .items
        .iter()
        .filter(|(_, item)| flow_may_change(item))
        .filter_map(|(id, item)| {
            let gone = item.flow.as_ref().filter(|flow| !flow.is_built_in())?;
            let repo = RepoName::new(item.repo.as_str()).ok();
            let layers = layers_of(after, &inbox_after, repo.as_ref());
            if resolve(gone, &layers).is_some() {
                return None;
            }
            let was = resolve(gone, &layers_of(before, inbox, repo.as_ref()));
            let deleted = was
                .as_ref()
                .map_or_else(|| gone.as_str().to_owned(), |flow| flow.name.clone());
            // Ruling R40b (R22, R36, D7): a no-code flow's Item keeps its kind, on the built-in
            // flow of that kind, as the user's pick; a code flow's goes back to the proposal.
            let (flow, why) = match was.map(|flow| flow.kind) {
                Some(FlowKind::Research) => (FlowId::research(), None),
                Some(FlowKind::Brainstorm) => (FlowId::brainstorm(), None),
                _ => {
                    let rules: Vec<LabelRule> = label_rules_of(&layers)
                        .value
                        .into_iter()
                        .filter(|rule| resolve(&rule.flow, &layers).is_some())
                        .collect();
                    let (flow, why) = propose(item, item.rating.as_ref(), &rules);
                    (flow, Some(why))
                }
            };
            let proposed = resolve_or_feature(&flow, &layers).name;
            Some((
                id.clone(),
                flow,
                why,
                back_to_proposal_line(&deleted, &proposed),
            ))
        })
        .collect();
    if moves.is_empty() {
        return;
    }
    let next = patch_state.get_or_insert_with(|| before.clone());
    for (id, flow, why, line) in moves {
        if let Some(item) = next.items.get_mut(&id) {
            item.flow = Some(flow);
            item.flow_proposed = why;
            item.add_line(now, line);
        }
    }
}

/// D3 at a live first start (P4 Task 4): each Item of `after` that took its first step in this
/// commit (it had none in `before`, or was not there), or whose first start the commit sends
/// (`starts`: a first start in a new batch, its old copy gone), keeps the flow it reads now
/// ([`of_item`]) as its copy, `Item.flow_run`. The one place a live start freezes its flow; the
/// store's schema 9 migration froze the Items in flight at the upgrade.
pub(crate) fn freeze_first_starts(
    before: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    after: &mut HudState,
    starts: &[&super::ids::ItemId],
) {
    let frozen: Vec<(super::ids::ItemId, ResolvedFlow)> = after
        .items
        .iter()
        .filter(|(id, item)| {
            item.step.is_some()
                && item.flow_run.is_none()
                && (starts.contains(id)
                    || before.items.get(*id).is_none_or(|was| was.step.is_none()))
        })
        .map(|(id, item)| (id.clone(), of_item(after, inbox, item)))
        .collect();
    for (id, flow) in frozen {
        if let Some(item) = after.items.get_mut(&id) {
            item.flow_run = Some(std::sync::Arc::new(flow));
        }
    }
}

/// The user's RETRY on Item `item` (D3): a blocked Item that holds a copy of its flow takes a
/// new copy, as its layers resolve the flow now, with the line [`FLOW_READ_AGAIN`]; a flow no
/// layer holds any more keeps the copy, with the line [`flow_gone_on_retry`] (Ruling R40);
/// whether it wrote a line. The automatic Retry of "If it fails" never comes here: it keeps the copy.
pub(crate) fn read_again_on_retry(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &mut Item,
    now: &super::ids::Timestamp,
) -> bool {
    if item.class != super::item::Class::Blocked || item.flow_run.is_none() {
        return false;
    }
    let id = item.flow.clone().unwrap_or_else(FlowId::feature);
    let repo = RepoName::new(item.repo.as_str()).ok();
    if let Some(flow) = resolve(&id, &layers_of(state, inbox, repo.as_ref())) {
        item.flow_run = Some(std::sync::Arc::new(flow));
        item.add_line(now, FLOW_READ_AGAIN.to_owned());
    } else {
        // Ruling R40: its flow was deleted; the copy of its first start stays, never Feature.
        let name = item
            .flow_run
            .as_ref()
            .map_or_else(|| id.as_str().to_owned(), |run| run.name.clone());
        item.add_line(now, flow_gone_on_retry(&name));
    }
    true
}

/// When Item `id` gets a Work plan: step 5's verdict ([`step_verdict`]) under the flow it reads
/// ([`of_item`]), its "Plan first" included: runs or asks, always; skipped, never; depends on
/// the rating, when the rating asks. "The rating asks" for an Item `state` does not hold.
#[must_use]
pub(crate) fn plan_rule_for(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &super::ids::ItemId,
) -> PlanRule {
    state.items.get(id).map_or(PlanRule::RatingAsks, |item| {
        if kind_of_item(state, inbox, item) != FlowKind::Code {
            return PlanRule::NoWorker;
        }
        // Step 5 takes no paths or part rule (D12, refused), so the one fact it can depend on
        // is the rating's.
        match step_verdict(state, inbox, (Some(id), item), BuiltInStep::Plan, None) {
            Judged::Runs | Judged::AsksFirst | Judged::AsksYou(_) => PlanRule::Always,
            Judged::Skipped(_) => PlanRule::Never,
            Judged::DependsOn(_) => PlanRule::RatingAsks,
        }
    })
}

/// The built-in flow `id` with no layer; Feature's shape when the fixture lacks it.
fn ordered_default(id: &FlowId) -> ResolvedFlow {
    resolve(id, &[]).unwrap_or_else(|| ResolvedFlow {
        id: id.clone(),
        name: "Feature".to_owned(),
        kind: FlowKind::Code,
        steps: Vec::new(),
        own: Vec::new(),
        own_source: FlowSource::Default,
    })
}

/// Every flow id `layers` hold: the built-in ones, then the user flows in id order.
fn flow_ids(layers: &[(FlowSource, &FlowLayer)]) -> Vec<FlowId> {
    let mut ids: Vec<FlowId> = FlowId::BUILT_IN
        .iter()
        .filter_map(|id| FlowId::new(*id).ok())
        .collect();
    for (_, layer) in layers {
        for id in layer.flows.keys() {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
    }
    ids
}

/// The label rules `layers` give, whole from the newest layer that sets them.
pub(crate) fn label_rules_of(layers: &[(FlowSource, &FlowLayer)]) -> Layered<Vec<LabelRule>> {
    layers
        .iter()
        .rev()
        .find_map(|(source, layer)| {
            layer.label_rules.as_ref().map(|rules| Layered {
                value: rules.clone(),
                source: *source,
            })
        })
        .unwrap_or(Layered {
            value: Vec::new(),
            source: FlowSource::Default,
        })
}

/// `step`'s settings with no prompt text, and where each prompt set comes from.
fn without_prompts(step: &ResolvedStep) -> (StepSettings, Option<FlowSource>, Option<FlowSource>) {
    let mut settings = step.settings.clone();
    let prompt_set = settings.prompt.take().map(|_| step.sources.prompt);
    let reviewer_prompt_set = settings
        .reviewer_prompt
        .take()
        .map(|_| step.sources.reviewer_prompt);
    (settings, prompt_set, reviewer_prompt_set)
}

/// The flow `id` (of `kind`) as the layers `below` resolve it; a user flow they do not hold is
/// its kind's base, every value the built-in's (Ruling R41: the values under the scope's own).
fn below_of(id: &FlowId, kind: FlowKind, below: &[(FlowSource, &FlowLayer)]) -> ResolvedFlow {
    resolve(id, below).unwrap_or_else(|| {
        let base = FlowLayer {
            flows: BTreeMap::from([(
                id.clone(),
                FlowPatch {
                    kind: Some(kind),
                    ..FlowPatch::default()
                },
            )]),
            ..FlowLayer::default()
        };
        resolve(id, &[(FlowSource::Default, &base)])
            .unwrap_or_else(|| ordered_default(&FlowId::feature()))
    })
}

impl ResolvedFlow {
    /// The snapshot's form: no prompt text, each value with the value under it in `below`
    /// (the same flow as the layers under the scope's own resolve it, Ruling R41).
    #[must_use]
    pub fn view(&self, below: &Self) -> FlowView {
        let steps = self
            .steps
            .iter()
            .map(|step| {
                let (settings, prompt_set, reviewer_prompt_set) = without_prompts(step);
                let under = match step.key {
                    StepKey::BuiltIn(_) => below
                        .steps
                        .iter()
                        .find(|each| each.key == step.key)
                        .map(|each| {
                            let (settings, prompt_set, reviewer_prompt_set) = without_prompts(each);
                            StepBelow {
                                settings,
                                sources: each.sources,
                                prompt_set,
                                reviewer_prompt_set,
                            }
                        }),
                    StepKey::Own(_) => None,
                };
                let (name, required, fixed) = match &step.key {
                    StepKey::BuiltIn(built_in) => (
                        built_in.name().to_owned(),
                        required(self.kind, *built_in),
                        fixed_decides(self.kind, *built_in).is_some(),
                    ),
                    StepKey::Own(id) => (
                        self.own
                            .iter()
                            .find(|own| own.id == *id)
                            .map(|own| own.name.clone())
                            .unwrap_or_default(),
                        false,
                        false,
                    ),
                };
                StepView {
                    key: step.key.clone(),
                    number: step.number.clone(),
                    name,
                    settings,
                    sources: step.sources,
                    prompt_set,
                    reviewer_prompt_set,
                    required,
                    fixed_decides: fixed,
                    below: under,
                }
            })
            .collect();
        FlowView {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind,
            built_in: self.id.is_built_in(),
            steps,
            own: self.own.clone(),
            own_source: self.own_source,
            own_below: Layered {
                value: below.own.clone(),
                source: below.own_source,
            },
        }
    }
}

/// `repo`'s flows as the snapshot shows them.
#[must_use]
pub fn flows_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
) -> RepoFlows {
    let layers = layers_of(state, inbox, Some(repo));
    let below = layers_below(state, inbox, Some(repo));
    RepoFlows {
        flows: flow_ids(&layers)
            .iter()
            .filter_map(|id| resolve(id, &layers))
            .map(|flow| flow.view(&below_of(&flow.id, flow.kind, &below)))
            .collect(),
        label_rules: label_rules_of(&layers),
        label_rules_below: label_rules_of(&below),
        file: state
            .flow_files
            .get(repo)
            .and_then(|record| record.view.clone()),
    }
}

/// My defaults as the snapshot shows them.
#[must_use]
pub fn my_defaults_view(inbox: &BTreeMap<InboxId, InboxDoc>) -> MyDefaultsView {
    use super::repo_setup::SetupSource;
    let layers: Vec<(FlowSource, &FlowLayer)> = my_defaults_layer(inbox)
        .map(|layer| vec![(FlowSource::MyDefault, layer)])
        .unwrap_or_default();
    let doc = newest_my_defaults(inbox).map(|(_, doc)| doc);
    let (mode, list, floor, ceiling) = match doc {
        Some(InboxDoc::MyDefaults {
            permission_mode,
            allow_list,
            worker_floor,
            worker_ceiling,
            ..
        }) => (
            *permission_mode,
            allow_list.clone(),
            *worker_floor,
            *worker_ceiling,
        ),
        _ => (None, None, None, None),
    };
    let defaults = super::repo_settings::RepoSettings::defaults();
    let shown = |set: bool| {
        if set {
            SetupSource::MyDefault
        } else {
            SetupSource::Default
        }
    };
    MyDefaultsView {
        flows: flow_ids(&layers)
            .iter()
            .filter_map(|id| resolve(id, &layers))
            .map(|flow| flow.view(&below_of(&flow.id, flow.kind, &[])))
            .collect(),
        permission_mode: Shown {
            value: mode.unwrap_or(PermissionMode::SafeAuto),
            source: shown(mode.is_some()),
        },
        allow_list: Shown {
            source: shown(list.is_some()),
            value: list.unwrap_or_default(),
        },
        worker_floor: Shown {
            value: floor.unwrap_or(defaults.worker_floor),
            source: shown(floor.is_some()),
        },
        worker_ceiling: Shown {
            value: ceiling.unwrap_or(defaults.worker_ceiling),
            source: shown(ceiling.is_some()),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// What the rules read of a flow (P4 Task 1: today's values, from their new home).

/// When an Item gets a Work plan, as step 5 says: its switch and its Run when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanRule {
    /// Step 5 is off: never.
    Never,
    /// The Item's flow is a Research or a Brainstorm flow: no Worker, so never, "Plan first"
    /// neither (Ruling R21: by the flow's kind, read with every layer, never its id).
    NoWorker,
    /// When the rating says `plan: needed`.
    RatingAsks,
    /// Always.
    Always,
}

impl ResolvedFlow {
    /// The settings of the built-in step `step`; none for a step the flow does not have.
    #[must_use]
    pub fn settings(&self, step: BuiltInStep) -> Option<&StepSettings> {
        self.steps
            .iter()
            .find(|resolved| resolved.key == StepKey::BuiltIn(step))
            .map(|resolved| &resolved.settings)
    }

    /// The options of `step`; [`StepOptions::None`] for a step the flow does not have.
    fn options(&self, step: BuiltInStep) -> &StepOptions {
        self.settings(step)
            .map_or(&StepOptions::None, |settings| &settings.options)
    }

    /// Whether `step`'s switch is off (a step the flow does not have is off): the switch stage
    /// of [`verdicts`] alone, for the reads that set a rating up before the Item has facts (the
    /// rating's cherry-pick field and Copilot rule). Every step's entry asks [`verdicts`].
    fn switched_off(&self, step: BuiltInStep) -> bool {
        self.settings(step)
            .is_none_or(|settings| !settings.on && !required(self.kind, step))
    }

    /// Step 13: how the PR merges.
    #[must_use]
    pub fn merge_method(&self) -> MergeMethod {
        match self.options(BuiltInStep::Merge) {
            StepOptions::Merge { method, .. } => *method,
            _ => MergeMethod::Squash,
        }
    }

    /// Step 13: whether the merge asks the user first (the MERGE? card): who decides is Ask me.
    #[must_use]
    pub fn merge_asks(&self) -> bool {
        self.settings(BuiltInStep::Merge)
            .is_none_or(|settings| settings.decides == Decides::AskMe)
    }

    /// Step 13: what a PR that lacks its approvals gets.
    #[must_use]
    pub fn missing_approvals(&self) -> MissingApprovals {
        match self.options(BuiltInStep::Merge) {
            StepOptions::Merge {
                missing_approvals, ..
            } => *missing_approvals,
            _ => MissingApprovals::Ask,
        }
    }

    /// Step 5: the plan card's fields, in the order the card shows them (board 5.4); Feature's
    /// six ([`FEATURE_PLAN_FIELDS`]) when the step sets none.
    #[must_use]
    pub fn plan_fields(&self) -> &[PlanField] {
        match self.options(BuiltInStep::Plan) {
            StepOptions::Plan { fields, .. } if !fields.is_empty() => fields,
            _ => &FEATURE_PLAN_FIELDS,
        }
    }

    /// Step 5: about how many words the plan card's fields hold together;
    /// [`FEATURE_PLAN_WORDS`] when the step sets none.
    #[must_use]
    pub fn plan_word_limit(&self) -> u16 {
        match self.options(BuiltInStep::Plan) {
            StepOptions::Plan { word_limit, .. } if *word_limit > 0 => *word_limit,
            _ => FEATURE_PLAN_WORDS,
        }
    }

    /// Step 5's "Who approves" (D8): whether the user approves the plan on its card (Ask me,
    /// also a flow with no step 5); else (Automatic) the plan reviewer's `approve` starts the
    /// Worker with no card, and only a doubt, no review or "Plan first" asks it.
    #[must_use]
    pub fn plan_asks(&self) -> bool {
        self.settings(BuiltInStep::Plan)
            .is_none_or(|settings| settings.decides == Decides::AskMe)
    }

    /// Step 11: what the publish does with the issue's linked PR (Ruling R21); continue it when
    /// the step sets none.
    #[must_use]
    pub fn linked_pr(&self) -> LinkedPr {
        match self.options(BuiltInStep::Publish) {
            StepOptions::OpenPr { linked_pr } => *linked_pr,
            _ => LinkedPr::Resume,
        }
    }

    /// Step 12: how a conflict is settled.
    #[must_use]
    pub fn conflict(&self) -> ConflictWay {
        match self.options(BuiltInStep::Follow) {
            StepOptions::Follow { conflict, .. } => *conflict,
            _ => ConflictWay::Merge,
        }
    }

    /// Step 12: what the follow does with a PR that is not the Item's own.
    #[must_use]
    pub fn other_prs(&self) -> OtherPrs {
        match self.options(BuiltInStep::Follow) {
            StepOptions::Follow { other_prs, .. } => *other_prs,
            _ => OtherPrs::Follow,
        }
    }

    /// Step 14: the cherry-pick rule; none when its switch is off or it sets none.
    #[must_use]
    pub fn cherry_pick(&self) -> Option<&CherryPickRule> {
        if self.switched_off(BuiltInStep::AfterMerge) {
            return None;
        }
        match self.options(BuiltInStep::AfterMerge) {
            StepOptions::AfterMerge { cherry_pick, .. } => cherry_pick.as_ref(),
            _ => None,
        }
    }

    /// Step 14: what a cherry-pick PR's merge needs.
    #[must_use]
    pub fn cherry_pick_merge(&self) -> CherryPickMerge {
        match self.options(BuiltInStep::AfterMerge) {
            StepOptions::AfterMerge {
                cherry_pick_merge, ..
            } => *cherry_pick_merge,
            _ => CherryPickMerge::Ask,
        }
    }

    /// Step 4b: the design system's place; none when not named. Whether the step runs for an
    /// Item is its verdict's ([`verdicts`]).
    #[must_use]
    pub fn design_system(&self) -> Option<&str> {
        match self.options(BuiltInStep::Design) {
            StepOptions::Design { system } => system.as_deref(),
            _ => None,
        }
    }

    /// Step 9's options: the reviewers, what blocks and the fix rounds. Whether the step runs
    /// for an Item is its verdict's ([`verdicts`]).
    #[must_use]
    pub fn review(&self) -> ReviewSetup {
        match self.options(BuiltInStep::Review) {
            StepOptions::Review { setup, .. } => setup.clone(),
            _ => ReviewSetup::default(),
        }
    }

    /// Step 2: the rater's model, access and trust.
    #[must_use]
    pub fn rater(&self) -> RaterSettings {
        match self.options(BuiltInStep::Rate) {
            StepOptions::Rate {
                model,
                access,
                trusted,
            } => RaterSettings {
                class: model.class,
                effort: model.effort,
                access: *access,
                trusted: *trusted,
            },
            _ => RaterSettings::default(),
        }
    }
}

/// The follow's and the merge's values (steps 12 to 14): today's repository settings
/// `conflict`, `otherPRs`, `missingApprovals` and `cherryPickMerge` (a merge order carries
/// them, so they serialize under those names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowSettings {
    /// Step 12: how a conflict is settled.
    pub conflict: ConflictWay,
    /// Step 12: what the follow does with a PR that is not the Item's own.
    #[serde(rename = "otherPRs")]
    pub other_prs: OtherPrs,
    /// Step 13: what a PR that lacks its approvals gets.
    pub missing_approvals: MissingApprovals,
    /// Step 14: what a cherry-pick PR's merge needs.
    pub cherry_pick_merge: CherryPickMerge,
}

impl FollowSettings {
    /// The built-in values: merge, follow, ask, ask.
    #[cfg(test)]
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            conflict: ConflictWay::Merge,
            other_prs: OtherPrs::Follow,
            missing_approvals: MissingApprovals::Ask,
            cherry_pick_merge: CherryPickMerge::Ask,
        }
    }
}

impl ResolvedFlow {
    /// Steps 12 to 14's follow and merge values.
    #[must_use]
    pub fn follow_settings(&self) -> FollowSettings {
        FollowSettings {
            conflict: self.conflict(),
            other_prs: self.other_prs(),
            missing_approvals: self.missing_approvals(),
            cherry_pick_merge: self.cherry_pick_merge(),
        }
    }

    /// The Copilot rule the rating applies: step 9's PR bot Copilot; never while step 9's
    /// switch is off.
    #[must_use]
    pub(crate) fn copilot_rule(&self) -> super::rating::CopilotRule {
        if self.switched_off(BuiltInStep::Review) {
            return super::rating::CopilotRule::Never;
        }
        super::repo_setup::copilot_rule(&self.review())
    }
}

/// The rater's settings (step 2): today's `raterClass`, `raterEffort`, `raterAccess` and
/// `raterAccessTrusted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaterSettings {
    pub class: ModelClass,
    pub effort: RaterEffort,
    pub access: RaterAccess,
    pub trusted: bool,
}

impl Default for RaterSettings {
    /// `c2`, `high`, `facts`, not trusted.
    fn default() -> Self {
        Self {
            class: ModelClass::C2,
            effort: RaterEffort::High,
            access: RaterAccess::Facts,
            trusted: false,
        }
    }
}

impl RaterSettings {
    /// These settings with their class and effort within `bounds` (issue #108,
    /// `routing::limit`): the rating, the setup call and the issue draft run on them.
    #[must_use]
    pub fn within(self, bounds: &Bounds) -> Self {
        let cell = routing::limit(Tier::new(self.class, self.effort.effort()), bounds);
        Self {
            class: cell.class,
            effort: RaterEffort::of_effort(cell.effort),
            ..self
        }
    }

    /// The rung a rating runs at (spec §3, A5): the access, but `full` without the trust tick
    /// runs at `github`, and under the write guard every rating runs at `facts`.
    #[must_use]
    pub fn rung(&self, guarded: bool) -> RaterAccess {
        match self.access {
            _ if guarded => RaterAccess::Facts,
            RaterAccess::Full if !self.trusted => RaterAccess::Github,
            access => access,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The rules a doc must keep.

/// Every reason `layer`, as the newest layer over `below`, breaks a rule of the flows (Review
/// Focus 5): one line each, none when it keeps them all.
#[must_use]
pub fn refusals(layer: &FlowLayer, below: &[(FlowSource, &FlowLayer)]) -> Vec<String> {
    let mut reasons = Vec::new();
    let mut layers: Vec<(FlowSource, &FlowLayer)> = below.to_vec();
    layers.push((FlowSource::SetHere, layer));
    let ids = flow_ids(&layers);
    for (id, patch) in &layer.flows {
        if !id.is_built_in() && patch.kind == Some(FlowKind::ReviewRequest) {
            reasons.push(format!(
                "{id}: only Jarvis's own Review request flow is of the review request kind"
            ));
        }
        if patch.steps.contains_key(&BuiltInStep::Rate) {
            reasons.push(format!(
                "{id}: step 2 Rate and ask is the same in every flow: set it in shared"
            ));
        }
        if id.is_built_in() && patch.kind.is_some() {
            reasons.push(format!("{id}: a built-in flow's kind cannot change"));
        }
        if !id.is_built_in() && patch.kind.is_none() && resolve(id, below).is_none() {
            reasons.push(format!("{id}: a new flow names its kind"));
        }
    }
    for id in &layer.deleted {
        if id.is_built_in() {
            reasons.push(format!(
                "{id}: a built-in flow cannot be deleted, only reset"
            ));
        }
    }
    let rules = label_rules_of(&layers).value;
    for rule in rules
        .iter()
        .filter(|rule| rule.flow == FlowId::review_request())
    {
        reasons.push(format!(
            "the label rule {:?} names the Review request flow: only a review item takes it",
            rule.label
        ));
    }
    for rule in &rules {
        if layer.deleted.contains(&rule.flow) || !ids.contains(&rule.flow) {
            reasons.push(format!(
                "the label rule {:?} names {}, which is deleted",
                rule.label, rule.flow
            ));
        }
    }
    for id in layer.deleted.iter().filter(|id| !id.is_built_in()) {
        if let Some(rule) = rules.iter().find(|rule| rule.flow == *id) {
            reasons.push(format!(
                "{id} cannot be deleted: the label rule {:?} names it",
                rule.label
            ));
        }
    }
    reasons.extend(text_limits(layer));
    reasons.extend(own_commands(layer));
    reasons.extend(cherry_pick_patterns(layer));
    for id in ids.iter().filter(|id| !layer.deleted.contains(id)) {
        let Some(flow) = resolve(id, &layers) else {
            continue;
        };
        reasons.extend(flow_refusals(
            &flow,
            layer.flows.get(id),
            layer.shared.as_ref(),
        ));
    }
    reasons.sort();
    reasons.dedup();
    reasons
}

/// The texts of `layer` over their limits.
fn text_limits(layer: &FlowLayer) -> Vec<String> {
    let mut reasons = Vec::new();
    let check_patch = |reasons: &mut Vec<String>, what: String, patch: &StepPatch| {
        if patch
            .instructions
            .as_ref()
            .is_some_and(|text| text.len() > MAX_INSTRUCTIONS)
        {
            reasons.push(format!("{what}: Your instructions are over 4 KiB"));
        }
        let mut prompts = patch.prompt.iter().chain(&patch.reviewer_prompt);
        if prompts
            .clone()
            .any(|text| super::prompt::EditableText::new(text.as_str()).is_err())
        {
            reasons.push(format!("{what}: a full prompt is over 64 KiB"));
        }
        // Ruling R6 of P4: one place edits each text; the engine adds this heading itself.
        if prompts.any(|text| super::prompt::holds_the_heading(text)) {
            reasons.push(format!(
                "{what}: a full prompt cannot hold the line {}: the step panel edits Your \
                 instructions",
                super::prompt::INSTRUCTIONS_HEADING
            ));
        }
    };
    if let Some(shared) = &layer.shared {
        check_patch(&mut reasons, "step 2".to_owned(), shared);
    }
    for (id, patch) in &layer.flows {
        for (step, step_patch) in &patch.steps {
            check_patch(
                &mut reasons,
                format!("{id} step {}", step.number()),
                step_patch,
            );
        }
        for own in patch.own.iter().flatten() {
            let text = match &own.kind {
                OwnStepKind::SessionAgent { text } | OwnStepKind::FreshAgent { text } => Some(text),
                OwnStepKind::Gate { question } => Some(question),
                _ => None,
            };
            if text.is_some_and(|text| text.len() > MAX_INSTRUCTIONS) {
                reasons.push(format!("{id} {}: its text is over 4 KiB", own.name));
            }
        }
    }
    reasons
}

/// The command steps of `layer` whose command holds a long dash or a curly quote (issue #11,
/// `Command::refusal`): read as stored, they are refused in a new layer, in the HUD's words.
fn own_commands(layer: &FlowLayer) -> Vec<String> {
    layer
        .flows
        .iter()
        .flat_map(|(id, patch)| patch.own.iter().flatten().map(move |own| (id, own)))
        .filter_map(|(id, own)| match &own.kind {
            OwnStepKind::Command { command } => command
                .refusal()
                .map(|why| format!("{id}: {}: the command: {why}", own.name)),
            _ => None,
        })
        .collect()
}

/// The cherry-pick rules of `layer` (step 14) whose pattern does not compile in the engine's
/// dialect (`regex`): the reason is the dialect's own last line.
fn cherry_pick_patterns(layer: &FlowLayer) -> Vec<String> {
    let mut reasons = Vec::new();
    for (id, patch) in &layer.flows {
        let Some(StepOptions::AfterMerge {
            cherry_pick: Some(rule),
            ..
        }) = patch
            .steps
            .get(&BuiltInStep::AfterMerge)
            .and_then(|step| step.options.as_ref())
        else {
            continue;
        };
        if let Err(error) = regex::Regex::new(&rule.pattern) {
            let text = error.to_string();
            let reason = text
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("it does not compile")
                .trim()
                .trim_start_matches("error: ")
                .to_owned();
            reasons.push(format!(
                "{id}: cherryPick pattern is not a valid pattern: {reason}"
            ));
        }
    }
    reasons
}

/// Why step `step` of `flow` (`settings`) breaks a rule of its switch and Run when (D21, D12):
/// step 3 changed, a fixed Run when changed ([`fixed_run_when`]) or put on another step, a Run
/// when on a Required step, a paths or part rule before step 8.
fn run_when_refusal(
    flow: &ResolvedFlow,
    step: BuiltInStep,
    settings: &StepSettings,
) -> Option<String> {
    let id = &flow.id;
    let fixed = fixed_run_when(flow.kind, step);
    if step == BuiltInStep::Start
        && steps(flow.kind).contains(&step)
        && (!settings.on || settings.run_when != RunWhen::Always)
    {
        Some(format!("{id}: step 3 Start cannot change"))
    } else if let Some(fixed) = fixed.as_ref().filter(|fixed| settings.run_when != **fixed) {
        Some(format!(
            "{id}: step {} {} runs when {}, which cannot change",
            step.number(),
            step.name(),
            rule_words(fixed)
        ))
    } else if fixed.is_none()
        && matches!(
            settings.run_when,
            RunWhen::TakenOver | RunWhen::ApprovedOrTakenOver
        )
    {
        Some(format!(
            "{id}: step {} {} cannot run when {}: only its fixed steps can",
            step.number(),
            step.name(),
            rule_words(&settings.run_when)
        ))
    } else if required(flow.kind, step) && settings.run_when != RunWhen::Always {
        Some(format!(
            "{id}: step {} {} is Required and runs always",
            step.number(),
            step.name()
        ))
    } else if reads_the_change(&settings.run_when) && !reads_a_change(flow.kind, step) {
        Some(format!(
            "{id}: step {} {} cannot run when {}: a paths or part rule needs step 8 or later",
            step.number(),
            step.name(),
            rule_words(&settings.run_when)
        ))
    } else {
        None
    }
}

/// Every rule the resolved `flow` breaks that this layer's `patch` (or `shared`) touches.
fn flow_refusals(
    flow: &ResolvedFlow,
    patch: Option<&FlowPatch>,
    shared: Option<&StepPatch>,
) -> Vec<String> {
    let mut reasons = Vec::new();
    let id = &flow.id;
    let touched = |step: BuiltInStep| {
        patch.is_some_and(|patch| patch.steps.contains_key(&step))
            || (step == BuiltInStep::Rate && shared.is_some())
    };
    for resolved in &flow.steps {
        let StepKey::BuiltIn(step) = resolved.key else {
            continue;
        };
        let settings = &resolved.settings;
        if required(flow.kind, step) && !settings.on {
            reasons.push(format!(
                "{id}: step {} {} is Required and cannot be off",
                step.number(),
                step.name()
            ));
        }
        if settings.on {
            for needed in needs(flow.kind, step) {
                if steps(flow.kind).contains(needed)
                    && !flow.settings(*needed).is_some_and(|needed| needed.on)
                {
                    reasons.push(format!(
                        "{id}: step {} {} needs step {} {}, which is off",
                        step.number(),
                        step.name(),
                        needed.number(),
                        needed.name()
                    ));
                }
            }
        }
        if touched(step)
            && let Some(fixed) = fixed_decides(flow.kind, step)
            && settings.decides != fixed
        {
            reasons.push(format!(
                "{id}: who decides step {} {} cannot change",
                step.number(),
                step.name()
            ));
        }
        reasons.extend(run_when_refusal(flow, step, settings));
        if settings.run_when == RunWhen::RatingAsks && step != BuiltInStep::Plan {
            reasons.push(format!(
                "{id}: step {} {} cannot run when the rating asks: only step 5 can",
                step.number(),
                step.name()
            ));
        }
        if settings.if_fails != IfFails::Stop && !takes_if_fails(flow.kind, step) {
            reasons.push(format!(
                "{id}: step {} {} has no failure path: its If it fails is Stop",
                step.number(),
                step.name()
            ));
        }
        if settings.if_fails == IfFails::Skip && !may_be_skipped(flow, step) {
            reasons.push(format!(
                "{id}: step {} {} cannot be skipped when it fails: it is Required or an on step needs it",
                step.number(),
                step.name()
            ));
        }
    }
    if flow.kind != FlowKind::Code && !flow.own.is_empty() {
        reasons.push(format!(
            "{id}: a {} flow takes no own step",
            match flow.kind {
                FlowKind::Research => "Research",
                FlowKind::ReviewRequest => "Review request",
                _ => "Brainstorm",
            }
        ));
    }
    for own in &flow.own {
        if reads_the_change(&own.settings.run_when) && own.point == OwnPoint::AfterPlan {
            reasons.push(format!(
                "{id}: {} cannot run when {}: a paths or part rule needs a step after implement",
                own.name,
                rule_words(&own.settings.run_when)
            ));
        }
        if !OwnStep::allowed(own.point, &own.kind) {
            reasons.push(format!(
                "{id}: {} is {}, which cannot run {}",
                own.name,
                own.kind.word(),
                match own.point {
                    OwnPoint::AfterPlan => "after the plan",
                    OwnPoint::AfterImplement => "after implement",
                    OwnPoint::BeforePr => "before the PR",
                    OwnPoint::AfterCiGreen => "after CI is green",
                    OwnPoint::AfterMerge => "after the merge",
                }
            ));
        }
    }
    reasons
}

/// Why the `flows` or `myDefaults` doc `doc` is refused against `inbox`: every reason, one per
/// line; none for a doc that keeps every rule, or a doc of another kind.
#[must_use]
pub fn refusal(
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<String> {
    let reasons = match doc {
        InboxDoc::Flows { repo, layer, .. } => {
            let Ok(repo) = RepoName::new(repo.as_str()) else {
                return Some(format!("not a repository: {repo}"));
            };
            let mut reasons = refusals(layer, &layers_below(state, inbox, Some(&repo)));
            let now = layers_of(state, inbox, Some(&repo));
            reasons.extend(kind_changes(layer, &now).map(|fixed| fixed.words(None)));
            reasons
        }
        InboxDoc::MyDefaults {
            flows: Some(layer), ..
        } => {
            let mut reasons = refusals(layer, &[]);
            reasons.extend(automatic_review_writes(layer).map(|step| {
                format!(
                    "{REVIEW_REQUEST_FLOW}: step {} {} goes to Automatic only in a repository's own \
                     flows, at the desktop",
                    step.number(),
                    step.name()
                )
            }));
            reasons.extend(my_defaults_kind_changes(state, inbox, layer));
            reasons.extend(my_defaults_deletes_a_named_flow(state, inbox, layer));
            reasons
        }
        _ => Vec::new(),
    };
    (!reasons.is_empty()).then(|| reasons.join("\n"))
}

/// The Review request flow's steps that write what others see: a review, a push, a fix round's
/// push on a taken-over PR, a merge. Each goes to Automatic only at the desktop and only in a
/// repository's own layer (anti-goal 4): never from My defaults, which every repository takes,
/// never from a flow file, which others write, and never from a paired device.
pub const REVIEW_WRITES: [BuiltInStep; 4] = [
    BuiltInStep::SendReview,
    BuiltInStep::Publish,
    BuiltInStep::Follow,
    BuiltInStep::Merge,
];

/// Why a paired device's doc that sets a [`REVIEW_WRITES`] step to Automatic is refused,
/// whatever the desktop's switch says.
pub const AUTOMATIC_AT_THE_DESKTOP: &str = "only the desktop sets Send review, Publish, Follow \
     or Merge of the Review request flow to Automatic";

/// The [`REVIEW_WRITES`] steps `layer` sets to Automatic in the Review request flow, in its
/// order.
pub fn automatic_review_writes(layer: &FlowLayer) -> impl Iterator<Item = BuiltInStep> + '_ {
    let patch = layer.flows.get(&FlowId::review_request());
    REVIEW_WRITES.into_iter().filter(move |step| {
        patch
            .and_then(|patch| patch.steps.get(step))
            .is_some_and(|step| step.decides == Some(Decides::Automatic))
    })
}

/// Whether the `flows` or `myDefaults` doc `doc` puts a [`REVIEW_WRITES`] step of the Review
/// request flow on Automatic against `inbox` now: a `flows` doc that leaves on Automatic what
/// the desktop set there changes nothing, so it passes. What a paired device may never send
/// (`remote_edit::judge`).
#[must_use]
pub fn sets_a_review_write_to_automatic(
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> bool {
    match doc {
        InboxDoc::Flows { repo, layer, .. } => {
            let Ok(repo) = RepoName::new(repo.as_str()) else {
                return false;
            };
            let now = layers_of(state, inbox, Some(&repo));
            let mut then = layers_below(state, inbox, Some(&repo));
            then.push((FlowSource::SetHere, layer));
            let id = FlowId::review_request();
            let automatic = |layers: &[(FlowSource, &FlowLayer)], step: BuiltInStep| {
                resolve(&id, layers)
                    .and_then(|flow| flow.settings(step).map(|settings| settings.decides))
                    == Some(Decides::Automatic)
            };
            REVIEW_WRITES
                .into_iter()
                .any(|step| automatic(&then, step) && !automatic(&now, step))
        }
        InboxDoc::MyDefaults {
            flows: Some(layer), ..
        } => automatic_review_writes(layer).next().is_some(),
        _ => false,
    }
}

/// The layer that fixes a flow's kind (Ruling R36): the lowest that names one for its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixedKind {
    /// That layer.
    pub source: FlowSource,
    /// The kind it names.
    pub kind: FlowKind,
    /// The flow's name over the layers.
    pub name: String,
}

impl FixedKind {
    /// The refusal's line (Ruling R36), "<flow name> is a <kind> flow in <layer>". `repo` is
    /// the repository the layer is of, named when the doc is not that repository's own (a
    /// `myDefaults` doc, which sits under every repository).
    fn words(&self, repo: Option<&RepoName>) -> String {
        let layer = match (self.source, repo) {
            (FlowSource::Default, _) => "the built-in flows".to_owned(),
            (FlowSource::MyDefault, _) => "My defaults".to_owned(),
            (FlowSource::RepoFile, None) => "the flow file".to_owned(),
            (FlowSource::RepoFile, Some(repo)) => format!("the flow file of {repo}"),
            (FlowSource::SetHere, None) => "this repository".to_owned(),
            (FlowSource::SetHere, Some(repo)) => repo.to_string(),
        };
        let kind = match self.kind {
            FlowKind::Code => "code",
            FlowKind::Research => "research",
            FlowKind::Brainstorm => "brainstorm",
            FlowKind::ReviewRequest => "review request",
        };
        format!("{} is a {kind} flow in {layer}", self.name)
    }
}

/// The layer of `layers` (lowest first) that fixes the kind of flow `id` (Ruling R36: a flow's
/// kind never changes): the built-in flows for a built-in flow (a layer may not name its kind,
/// `refusals`), else the lowest layer that names one; none when no layer names a kind for it.
///
/// It is the layer [`resolve`] builds the flow from, so its kind is the kind the flow has now.
/// `layers` are the layers as they stand, the one a new version replaces among them: a new
/// version of any layer (My defaults, the file, the repository's own) is judged against the
/// kind the flow has now, wherever that version sits, so one below the layer that fixes the
/// kind today cannot take its place with another kind.
#[must_use]
pub(crate) fn kind_fixed_by(id: &FlowId, layers: &[(FlowSource, &FlowLayer)]) -> Option<FixedKind> {
    if let Some(flow) = built_in_flows().iter().find(|flow| flow.id == *id) {
        return Some(FixedKind {
            source: FlowSource::Default,
            kind: flow.kind,
            name: resolve(id, layers).map_or_else(|| flow.name.clone(), |flow| flow.name),
        });
    }
    let (source, kind) = layers
        .iter()
        .find_map(|(source, layer)| Some((*source, layer.flows.get(id)?.kind?)))?;
    let name = resolve(id, layers).map_or_else(|| id.to_string(), |flow| flow.name);
    Some(FixedKind { source, kind, name })
}

/// Each flow `layer` names another kind for than the layer of `layers` that fixes it (Ruling
/// R36), as that layer fixes it. The one rule a `flows` doc, a Restore and a `myDefaults` doc
/// are judged by ([`refusal`]); the flow file card and Import leave such a flow out
/// (`flow_file::leave_out_other_kinds`, over the same layers, [`layers_of_repo`]).
fn kind_changes<'a>(
    layer: &'a FlowLayer,
    layers: &'a [(FlowSource, &'a FlowLayer)],
) -> impl Iterator<Item = FixedKind> + 'a {
    layer
        .flows
        .iter()
        .filter(|(id, _)| !id.is_built_in())
        .filter_map(move |(id, patch)| {
            let kind = patch.kind?;
            kind_fixed_by(id, layers).filter(|fixed| fixed.kind != kind)
        })
}

/// Why the `myDefaults` flows layer `layer` would change a flow's kind (Ruling R36), one line
/// each. My defaults sit under every repository, so the doc is judged against the My defaults
/// it replaces and against each repository's layers ([`repos_with_layers`]): a flow a
/// repository's file or own layer fixes is named with that repository.
fn my_defaults_kind_changes(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    layer: &FlowLayer,
) -> Vec<String> {
    let mine = layers_of(state, inbox, None);
    let mut reasons: Vec<String> = kind_changes(layer, &mine)
        .map(|fixed| fixed.words(None))
        .collect();
    for repo in repos_with_layers(state, inbox) {
        let now = layers_of(state, inbox, Some(&repo));
        reasons.extend(
            kind_changes(layer, &now)
                // A flow My defaults fix is named once, above.
                .filter(|fixed| fixed.source != FlowSource::MyDefault)
                .map(|fixed| fixed.words(Some(&repo))),
        );
    }
    reasons
}

/// Why the `myDefaults` flows layer `layer` would take away a flow a repository's label rule
/// names (D3, Rulings R5 and R40), one line each in R5's words with the repository: each
/// repository with a layer of its own ([`repos_with_layers`]) is resolved with `layer` in place
/// of the My defaults it replaces.
fn my_defaults_deletes_a_named_flow(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    layer: &FlowLayer,
) -> Vec<String> {
    let mut reasons = Vec::new();
    for repo in repos_with_layers(state, inbox) {
        let now = layers_of(state, inbox, Some(&repo));
        let mut then: Vec<(FlowSource, &FlowLayer)> = now
            .iter()
            .copied()
            .filter(|(source, _)| *source != FlowSource::MyDefault)
            .collect();
        then.insert(0, (FlowSource::MyDefault, layer));
        for rule in label_rules_of(&then).value {
            if resolve(&rule.flow, &now).is_some() && resolve(&rule.flow, &then).is_none() {
                reasons.push(format!(
                    "{} cannot be deleted: the label rule {:?} names it in {repo}",
                    rule.flow, rule.label
                ));
            }
        }
    }
    reasons
}

/// What runs in a flow (D17): per flow, each own step's id, name, point, type and command,
/// agent text, review or question; each step's full prompt and "Your instructions"; step 9's
/// settings, its reviewers, blocks on, fix rounds and focus (Ruling R2 of P4: the Review row
/// was desktop-only, and the focus is text that steers the reviewers).
fn what_runs(flow: &ResolvedFlow) -> Vec<String> {
    let mut runs = Vec::new();
    for step in &flow.steps {
        runs.push(format!(
            "{}:{}:{:?}:{:?}",
            flow.id, step.key, step.settings.prompt, step.settings.instructions
        ));
        if let Some(reviewer_prompt) = &step.settings.reviewer_prompt {
            runs.push(format!(
                "{}:{}:reviewer:{reviewer_prompt:?}",
                flow.id, step.key
            ));
        }
        if let StepOptions::Review { setup, focus } = &step.settings.options {
            runs.push(format!(
                "{}:{}:review:{}:{focus:?}",
                flow.id,
                step.key,
                serde_json::to_string(setup).unwrap_or_default()
            ));
        }
    }
    for own in &flow.own {
        // Its name and point too (P4 Task 5): a remote device renames or moves no own step.
        runs.push(format!(
            "{}:{}:{:?}:{:?}:{}:{}",
            flow.id,
            own.id,
            own.name,
            own.point,
            own.kind.word(),
            own.kind.what_runs()
        ));
    }
    runs
}

/// The rater step 2 of `layers` gives (every flow shares it, D2).
fn raters_of(layers: &[(FlowSource, &FlowLayer)]) -> RaterSettings {
    resolve_or_feature(&FlowId::feature(), layers).rater()
}

/// Whether `then` raises the rater over `now`: its model class, what a rating may reach, or the
/// trust tick (Review Focus 6 of protocol 5, kept: only the desktop raises them).
fn raises(now: RaterSettings, then: RaterSettings) -> bool {
    then.class > now.class || then.access > now.access || (then.trusted && !now.trusted)
}

/// Why the `flows` doc `doc`, taken late (its take at `inbox.add` did not commit), is dropped:
/// it raises step 2's rater against the layers now ([`RAISED_AT_THE_DESKTOP`]), as a late
/// `repoSettings` doc that raises a bound is (`repo_settings::raises_a_bound`, the final wave's
/// T3 and I2: the stored doc does not say who sent it). None for any other doc.
#[must_use]
pub fn raises_the_rater(
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<&'static str> {
    let InboxDoc::Flows { repo, layer, .. } = doc else {
        return None;
    };
    let repo = RepoName::new(repo.as_str()).ok()?;
    let now = layers_of(state, inbox, Some(&repo));
    let mut then = layers_below(state, inbox, Some(&repo));
    then.push((FlowSource::SetHere, layer));
    raises(raters_of(&now), raters_of(&then)).then_some(RAISED_AT_THE_DESKTOP)
}

/// D17: why a remote device's `flows` or `myDefaults` doc is refused against `inbox`
/// ([`COMMANDS_AT_THE_DESKTOP`]): it changes what runs (an own step's command, an agent
/// step's text, a gate's question, step 9's settings, a full prompt, "Your instructions", an
/// own step added or deleted), or, in My defaults, the permission mode, the allow list, or a
/// highest model above the layer below. None for a doc that changes only switches and
/// choices, or a doc of another kind.
#[must_use]
pub fn changes_what_runs(
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<&'static str> {
    let runs_of = |layers: &[(FlowSource, &FlowLayer)]| -> Vec<String> {
        flow_ids(layers)
            .iter()
            .filter_map(|id| resolve(id, layers))
            .flat_map(|flow| what_runs(&flow))
            .collect()
    };
    match doc {
        InboxDoc::Flows { repo, layer, .. } => {
            let repo = RepoName::new(repo.as_str()).ok()?;
            let now = layers_of(state, inbox, Some(&repo));
            let mut then = layers_below(state, inbox, Some(&repo));
            then.push((FlowSource::SetHere, layer));
            (runs_of(&now) != runs_of(&then) || raises(raters_of(&now), raters_of(&then)))
                .then_some(COMMANDS_AT_THE_DESKTOP)
        }
        InboxDoc::MyDefaults { .. } => my_defaults_runs(doc, inbox)
            .is_some_and(|runs| runs.changes_what_runs())
            .then_some(COMMANDS_AT_THE_DESKTOP),
        _ => None,
    }
}

/// Issue #10: what a `myDefaults` doc changes of what runs against the newest taken one: the
/// flows whose what runs it changes (each with its name), whether it changes the permission
/// mode or the allow list, raises the highest model above the layer below, raises step 2's
/// rater, or adds or deletes a flow.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each a separate fact of the doc the judge reads; no state machine"
)]
pub struct MyDefaultsRuns {
    /// The flows whose what runs ([`what_runs`]) it changes, in id order, each with its name.
    pub flows: Vec<(FlowId, String)>,
    /// Whether it changes the permission mode.
    pub mode: bool,
    /// Whether it changes the allow list.
    pub allow_list: bool,
    /// Whether it raises the highest model above the newest doc's (or the default).
    pub ceiling_up: bool,
    /// Whether it raises step 2's rater.
    pub rater_up: bool,
    /// Whether it adds or deletes a flow of My defaults' layer.
    pub flows_added_or_deleted: bool,
}

impl MyDefaultsRuns {
    /// Whether any of it changes what runs: what a paired device changes only while the
    /// desktop's switch is on (D17, issue #10).
    #[must_use]
    pub fn changes_what_runs(&self) -> bool {
        !self.flows.is_empty()
            || self.mode
            || self.allow_list
            || self.ceiling_up
            || self.rater_up
            || self.flows_added_or_deleted
    }
}

/// What the `myDefaults` doc `doc` changes of what runs against the newest taken one in
/// `inbox` ([`MyDefaultsRuns`]); none for a doc of another kind.
#[must_use]
pub fn my_defaults_runs(
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<MyDefaultsRuns> {
    let InboxDoc::MyDefaults {
        flows,
        permission_mode,
        allow_list,
        worker_ceiling,
        ..
    } = doc
    else {
        return None;
    };
    let newest = newest_my_defaults(inbox).map(|(_, doc)| doc);
    let (old_flows, old_mode, old_list, old_ceiling) = match newest {
        Some(InboxDoc::MyDefaults {
            flows,
            permission_mode,
            allow_list,
            worker_ceiling,
            ..
        }) => (
            flows.as_deref(),
            *permission_mode,
            allow_list.as_ref(),
            *worker_ceiling,
        ),
        _ => (None, None, None, None),
    };
    let now: Vec<(FlowSource, &FlowLayer)> = old_flows
        .map(|layer| vec![(FlowSource::MyDefault, layer)])
        .unwrap_or_default();
    let then: Vec<(FlowSource, &FlowLayer)> = flows
        .as_deref()
        .map(|layer| vec![(FlowSource::MyDefault, layer)])
        .unwrap_or_default();
    let ceiling_up = match (worker_ceiling, old_ceiling) {
        (Some(asked), Some(was)) => *asked > was,
        (Some(asked), None) => {
            *asked > super::repo_settings::RepoSettings::defaults().worker_ceiling
        }
        _ => false,
    };
    let ids = |layers: &[(FlowSource, &FlowLayer)]| -> BTreeSet<FlowId> {
        flow_ids(layers)
            .into_iter()
            .filter(|id| resolve(id, layers).is_some())
            .collect()
    };
    let named: BTreeSet<FlowId> = flow_ids(&now).into_iter().chain(flow_ids(&then)).collect();
    let flows = named
        .into_iter()
        .filter_map(|id| {
            let was = resolve(&id, &now);
            let is = resolve(&id, &then);
            let runs = |flow: &Option<ResolvedFlow>| flow.as_ref().map(what_runs);
            if runs(&was) == runs(&is) {
                return None;
            }
            let name = is.or(was).map(|flow| flow.name)?;
            Some((id, name))
        })
        .collect();
    Some(MyDefaultsRuns {
        flows,
        mode: *permission_mode != old_mode,
        allow_list: allow_list.as_ref() != old_list,
        ceiling_up,
        rater_up: raises(raters_of(&now), raters_of(&then)),
        flows_added_or_deleted: ids(&now) != ids(&then),
    })
}

/// Issue #10: whether the `flows` doc `doc` adds a flow to its repository or deletes one,
/// against the layers in `inbox` now: the desktop's alone (+ New flow, Delete flow), whatever
/// the switch "Paired devices can change commands and instructions" says. False for a doc of
/// another kind.
#[must_use]
pub fn adds_or_deletes_a_flow(
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> bool {
    let InboxDoc::Flows { repo, layer, .. } = doc else {
        return false;
    };
    let Ok(repo) = RepoName::new(repo.as_str()) else {
        return false;
    };
    let now = layers_of(state, inbox, Some(&repo));
    let mut then = layers_below(state, inbox, Some(&repo));
    then.push((FlowSource::SetHere, layer));
    let ids = |layers: &[(FlowSource, &FlowLayer)]| -> BTreeSet<FlowId> {
        flow_ids(layers)
            .into_iter()
            .filter(|id| resolve(id, layers).is_some())
            .collect()
    };
    ids(&now) != ids(&then)
}

/// Issue #10: the flows of the `flows` doc `doc`'s repository whose what runs ([`what_runs`]:
/// an own step, a full prompt, the plan reviewer's prompt, "Your instructions", step 9's
/// settings) the doc changes against the layers in `inbox` now, in id order, each with its
/// name (the doc's, else the one it had); none for a doc of another kind. A flow the doc adds
/// or deletes counts. What a paired device changed, when the desktop let it
/// (`remote_edit::judge`).
#[must_use]
pub fn flows_whose_runs_change(
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<(FlowId, String)> {
    let InboxDoc::Flows { repo, layer, .. } = doc else {
        return Vec::new();
    };
    let Ok(repo) = RepoName::new(repo.as_str()) else {
        return Vec::new();
    };
    let now = layers_of(state, inbox, Some(&repo));
    let mut then = layers_below(state, inbox, Some(&repo));
    then.push((FlowSource::SetHere, layer));
    let ids: BTreeSet<FlowId> = flow_ids(&now).into_iter().chain(flow_ids(&then)).collect();
    ids.into_iter()
        .filter_map(|id| {
            let was = resolve(&id, &now);
            let is = resolve(&id, &then);
            let runs = |flow: &Option<ResolvedFlow>| flow.as_ref().map(what_runs);
            if runs(&was) == runs(&is) {
                return None;
            }
            let name = is.or(was).map(|flow| flow.name)?;
            Some((id, name))
        })
        .collect()
}

/// `layer` with no prompt text: each step's full prompt and step 5's plan reviewer's left out
/// (the snapshot's form of a `flows` or `myDefaults` doc, the rulings' cut 8).
pub fn scrub_prompts(layer: &mut FlowLayer) {
    let scrub = |patch: &mut StepPatch| {
        patch.prompt = None;
        patch.reviewer_prompt = None;
    };
    if let Some(shared) = &mut layer.shared {
        scrub(shared);
    }
    for patch in layer.flows.values_mut() {
        patch.steps.values_mut().for_each(scrub);
    }
}

pub mod moved;

#[cfg(test)]
mod tests;
