//! Where an Item is in the user's flow, from the claim to the clean up (spec §9.1, §6.2): the
//! one fact the later rules read to know which step of the flow an Item's work is on.
//!
//! [`FlowStep`] is the flow's own word, not [`super::follow::Step`] (the one action a PR read
//! gives). `Item::step` holds it, beside `Item::route` and `Item::plan`; since protocol 7 the
//! snapshot publishes it (P1, D7: the HUD shows each step this phase runs). This module owns
//! the enum and nothing more; the rules that enter or clear the step live with the work they
//! describe (the planner's start, the claim, the checks, the publish, the merge, the clean up),
//! each through `step_strip::enter_step`, the one setter of the step and its time, and the
//! carry keeps both with the Item's rating and its live Worker (`step_strip::keep_step`).
//!
//! [`BuiltInStep`] is the other side of the same flow: the sixteen built-in steps of a code
//! flow as spec §6.2 numbers and names them (`1` … `4b` … `15`), and since P4 (D6) the steps
//! of a Research flow (`R1`, `R2`) and a Brainstorm flow (`B1` to `B3`), and since the Review
//! desk the Review request flow's own two (`V1` Quick read, `V2` Send review), the marks of the
//! step strip (`step_strip`). A [`FlowStep`] is where the engine's work is; a [`BuiltInStep`] is what the
//! user sees.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The step of the flow an Item's work is on; none before the flow starts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FlowStep {
    /// The issue is assigned and its card moved, as a first start begins: the dispatch sets it
    /// while the claim is in flight, and the claim's outcome makes it `Implement`.
    Claim,
    /// The planner Agent writes the Work plan.
    Plan,
    /// The Worker implements the Item.
    Implement,
    /// Jarvis runs the repository's install and Checks on the Worker's change (step 8).
    Checks,
    /// Jarvis runs the repository's reviewers on the Worker's change (step 9).
    Review,
    /// The QA of the Item's change.
    Qa,
    /// The engine pushes the branch, opens the PR, requests the reviewers and moves the card
    /// (step 11).
    Publish,
    /// The follow of the Item's PR: gates, reviews and fixes.
    Follow,
    /// A fix round: the Worker fixes what a review, a Check, a conflict or the design check
    /// found, and the engine pushes and answers (step 12).
    FixRound,
    /// The PR's merge, or its ask.
    Merge,
    /// What runs after the PR merged.
    AfterMerge,
    /// The Worker's worktree and branch are cleaned up.
    CleanUp,
}

/// One built-in step of a code flow (spec §6.2), in the flow's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BuiltInStep {
    /// 1: read or create the issue.
    Issue,
    /// 2: rate and ask.
    Rate,
    /// 3: the start card.
    Start,
    /// 4: claim on the board.
    Claim,
    /// 4b: design proposals.
    Design,
    /// 5: the plan.
    Plan,
    /// 6: set up the workspace.
    Workspace,
    /// 7: implement, tests first.
    Implement,
    /// 8: the Checks.
    Checks,
    /// 9: the Review step.
    Review,
    /// 10: manual QA.
    Qa,
    /// 11: open the PR.
    Publish,
    /// 12: follow CI and reviews.
    Follow,
    /// 13: merge.
    Merge,
    /// 14: after the merge.
    AfterMerge,
    /// R1: a Research flow's investigation (P4 D6).
    Investigate,
    /// R2: a Research flow's report card.
    Report,
    /// B1: a Brainstorm flow's questions, one at a time.
    Questions,
    /// B2: a Brainstorm flow's approaches.
    Approaches,
    /// B3: a Brainstorm flow's short design.
    ShortDesign,
    /// V1: the Review request flow's quick read of the PR.
    QuickRead,
    /// V2: the Review request flow's review the user sends (the design's "Verdict step").
    SendReview,
    /// 15: clean up.
    CleanUp,
}

impl BuiltInStep {
    /// Every built-in step of a code flow, in the flow's order (a Research, a Brainstorm or the
    /// Review request flow has its own list, `flow::steps`).
    pub const ALL: [Self; 16] = [
        Self::Issue,
        Self::Rate,
        Self::Start,
        Self::Claim,
        Self::Design,
        Self::Plan,
        Self::Workspace,
        Self::Implement,
        Self::Checks,
        Self::Review,
        Self::Qa,
        Self::Publish,
        Self::Follow,
        Self::Merge,
        Self::AfterMerge,
        Self::CleanUp,
    ];

    /// Its number in spec §6.2: `"1"` to `"15"`, and `"4b"` for the design proposals.
    #[must_use]
    pub fn number(self) -> &'static str {
        match self {
            Self::Issue => "1",
            Self::Rate => "2",
            Self::Start => "3",
            Self::Claim => "4",
            Self::Design => "4b",
            Self::Plan => "5",
            Self::Workspace => "6",
            Self::Implement => "7",
            Self::Checks => "8",
            Self::Review => "9",
            Self::Qa => "10",
            Self::Publish => "11",
            Self::Follow => "12",
            Self::Merge => "13",
            Self::AfterMerge => "14",
            Self::Investigate => "R1",
            Self::Report => "R2",
            Self::Questions => "B1",
            Self::Approaches => "B2",
            Self::ShortDesign => "B3",
            Self::QuickRead => "V1",
            Self::SendReview => "V2",
            Self::CleanUp => "15",
        }
    }

    /// Its name in spec §6.2.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Issue => "Read or create the issue",
            Self::Rate => "Rate and ask",
            Self::Start => "Start",
            Self::Claim => "Claim on the board",
            Self::Design => "Design proposals",
            Self::Plan => "Plan",
            Self::Workspace => "Set up the workspace",
            Self::Implement => "Implement, tests first",
            Self::Checks => "Checks",
            Self::Review => "Review",
            Self::Qa => "Manual QA",
            Self::Publish => "Open the PR",
            Self::Follow => "Follow CI and reviews",
            Self::Merge => "Merge",
            Self::AfterMerge => "After the merge",
            Self::Investigate => "Investigate",
            Self::Report => "Report",
            Self::Questions => "Questions",
            Self::Approaches => "Approaches",
            Self::ShortDesign => "A short design",
            Self::QuickRead => "Quick read",
            Self::SendReview => "Send review",
            Self::CleanUp => "Clean up",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BuiltInStep;

    #[test]
    fn built_in_steps_are_numbered_as_the_spec() {
        let numbered: Vec<(&str, &str)> = BuiltInStep::ALL
            .into_iter()
            .map(|step| (step.number(), step.name()))
            .collect();
        assert_eq!(
            numbered,
            [
                ("1", "Read or create the issue"),
                ("2", "Rate and ask"),
                ("3", "Start"),
                ("4", "Claim on the board"),
                ("4b", "Design proposals"),
                ("5", "Plan"),
                ("6", "Set up the workspace"),
                ("7", "Implement, tests first"),
                ("8", "Checks"),
                ("9", "Review"),
                ("10", "Manual QA"),
                ("11", "Open the PR"),
                ("12", "Follow CI and reviews"),
                ("13", "Merge"),
                ("14", "After the merge"),
                ("15", "Clean up"),
            ]
        );
        assert_eq!(
            serde_json::to_value(BuiltInStep::AfterMerge).unwrap(),
            "afterMerge"
        );
    }
}
