//! An Item's tokens (issue #96): what its agent sessions used, per step, read from their
//! transcripts (`domain::transcript`, the tail's `tokens`).
//!
//! The agents poll reads a session's tail at each turn's end, its tokens counted after the
//! Item's [`TokenUse::counted_to`] (a resumed session's file copies the earlier messages with
//! their times, so only newer ones count). [`counted`] adds them to the step the Item is on
//! ([`step_of`]): the turn ran there, as the rules read the row before they move the Item on.
//! A tail counted from another time than the Item's (a read that raced a commit) counts
//! nothing: the next read counts it from the right time. The one-shot `-p` calls (ratings, the
//! plan reviewer, the QA author, a Claude review, the design check, the automated QA run) are
//! counted from their own result's `usage` ([`AgentResult::tokens`], [`Spent`]): the call
//! says its Item and step, so a call's tokens go to that step whatever the Item is on, and add
//! no time mark (they come from no transcript). A subagent's tokens come with its session's
//! (`domain::transcript`). The batch report shows the counts
//! (`batch_report::ReportRow::tokens`), and `token_budget` reads them against the usage window.
//!
//! [`AgentResult::tokens`]: super::cli_agent::AgentResult::tokens

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::flow::{FlowKind, kind_of_item};
use super::flow_step::BuiltInStep;
use super::ids::{InboxId, ItemId};
use super::inbox::InboxDoc;
use super::item::Item;
use super::rules::Patch;
use super::step_strip::step_now;
use super::transcript::TranscriptTail;

/// Engine-only: an Item's tokens per step, and the time they are counted to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUse {
    /// The tokens used on each step.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub steps: BTreeMap<BuiltInStep, u64>,
    /// The time of the newest message counted (the transcript's own ISO time).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counted_to: Option<String>,
}

impl TokenUse {
    /// Nothing counted yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.counted_to.is_none()
    }

    /// The tokens of every step.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.steps.values().copied().fold(0, u64::saturating_add)
    }

    /// Adds `tokens` to `step`, a one-shot call's (no time mark moves).
    pub fn add(&mut self, step: BuiltInStep, tokens: u64) {
        let on_step = self.steps.entry(step).or_default();
        *on_step = on_step.saturating_add(tokens);
    }

    /// Takes `tail`'s count on `step`: only a found tail counted from this use's own time,
    /// with a newer message. Whether it changed.
    pub fn take(&mut self, tail: &TranscriptTail, step: BuiltInStep) -> bool {
        if !tail.found || tail.since != self.counted_to {
            return false;
        }
        let Some(to) = &tail.counted_to else {
            return false;
        };
        self.add(step, tail.tokens);
        self.counted_to = Some(to.clone());
        true
    }
}

/// The tokens of one one-shot `-p` call, for the step of the Item that asked it (issue #96).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    /// The Item the call was for.
    pub item: ItemId,
    /// The step the call belongs to.
    pub step: BuiltInStep,
    /// Its tokens ([`AgentResult::tokens`](super::cli_agent::AgentResult::tokens)).
    pub tokens: u64,
}

impl Spent {
    /// This call's tokens and `earlier`'s, two calls of one step of one Item (a rating's second
    /// try); a call of another Item or step keeps this one alone.
    #[must_use]
    pub fn and(self, earlier: Option<&Spent>) -> Self {
        match earlier {
            Some(earlier) if earlier.item == self.item && earlier.step == self.step => Self {
                tokens: self.tokens.saturating_add(earlier.tokens),
                ..self
            },
            _ => self,
        }
    }
}

/// Counts `spent` on its Item in `state` and in the token budget's open span; whether the Item
/// is there (a call for an Item that is gone counts nothing).
pub(crate) fn record(state: &mut HudState, spent: &Spent) -> bool {
    if spent.tokens == 0 {
        return false;
    }
    let Some(item) = state.items.get_mut(&spent.item) else {
        return false;
    };
    item.tokens.add(spent.step, spent.tokens);
    state
        .workspace
        .token_budget
        .count(&spent.item, spent.step, spent.tokens);
    true
}

/// One step's tokens, as the report shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StepTokens {
    /// The step.
    pub step: BuiltInStep,
    /// Its tokens.
    #[ts(type = "number")]
    pub tokens: u64,
}

/// `use_`'s steps in the flow's order, each with tokens.
#[must_use]
pub fn per_step(use_: &TokenUse) -> Vec<StepTokens> {
    use_.steps
        .iter()
        .filter(|(_, tokens)| **tokens > 0)
        .map(|(step, tokens)| StepTokens {
            step: *step,
            tokens: *tokens,
        })
        .collect()
}

/// The step `item`'s session works on now: a Research Item's investigation, a Brainstorm
/// Item's questions, else the built-in step its flow is on (`step_strip`), when it is on none
/// the implement step, and a review item's quick read.
#[must_use]
pub(crate) fn step_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> BuiltInStep {
    match kind_of_item(state, inbox, item) {
        FlowKind::Research => BuiltInStep::Investigate,
        FlowKind::Brainstorm => BuiltInStep::Questions,
        FlowKind::Code => step_now(item).unwrap_or(BuiltInStep::Implement),
        FlowKind::ReviewRequest => step_now(item).unwrap_or(BuiltInStep::QuickRead),
    }
}

/// `patch`, the rules' answer to a poll's read of Item `id` in `state`, with the read's
/// `tail` counted on the Item ([`TokenUse::take`]): a count is a state change of its own.
#[must_use]
pub(crate) fn counted(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    tail: Option<&TranscriptTail>,
    patch: Option<Patch>,
) -> Option<Patch> {
    let (Some(tail), Some(item)) = (tail, state.items.get(id)) else {
        return patch;
    };
    let mut tokens = item.tokens.clone();
    let step = step_of(state, inbox, item);
    if !tokens.take(tail, step) {
        return patch;
    }
    let mut patch = patch.unwrap_or_default();
    let mut next = patch.state.take().unwrap_or_else(|| state.clone());
    if let Some(item) = next.items.get_mut(id) {
        item.tokens = tokens;
        next.workspace.token_budget.count(id, step, tail.tokens);
    }
    patch.state = Some(next);
    Some(patch)
}

#[cfg(test)]
mod tests {
    use super::{TokenUse, per_step};
    use crate::domain::flow_step::BuiltInStep;
    use crate::domain::transcript::TranscriptTail;

    fn tail(since: Option<&str>, tokens: u64, to: Option<&str>) -> TranscriptTail {
        TranscriptTail {
            found: true,
            tokens,
            since: since.map(str::to_owned),
            counted_to: to.map(str::to_owned),
            ..TranscriptTail::default()
        }
    }

    const T1: &str = "2026-12-03T10:00:00.000Z";
    const T2: &str = "2026-12-03T10:05:00.000Z";

    #[test]
    fn a_count_adds_to_its_step_and_moves_the_time_on() {
        let mut use_ = TokenUse::default();
        assert!(use_.take(&tail(None, 1200, Some(T1)), BuiltInStep::Plan));
        assert!(use_.take(&tail(Some(T1), 800, Some(T2)), BuiltInStep::Implement));
        assert!(use_.take(&tail(Some(T2), 0, Some(T2)), BuiltInStep::Implement));
        assert_eq!(use_.total(), 2000);
        assert_eq!(use_.counted_to.as_deref(), Some(T2));
        let steps: Vec<(BuiltInStep, u64)> = per_step(&use_)
            .into_iter()
            .map(|step| (step.step, step.tokens))
            .collect();
        assert_eq!(
            steps,
            [(BuiltInStep::Plan, 1200), (BuiltInStep::Implement, 800)]
        );
    }

    #[test]
    fn a_count_from_another_time_or_with_nothing_new_counts_nothing() {
        let mut use_ = TokenUse::default();
        assert!(use_.take(&tail(None, 1200, Some(T1)), BuiltInStep::Plan));
        let before = use_.clone();
        assert!(
            !use_.take(&tail(None, 1200, Some(T1)), BuiltInStep::Plan),
            "the same read again"
        );
        assert!(!use_.take(&tail(Some(T1), 0, None), BuiltInStep::Plan));
        let mut unfound = tail(Some(T1), 5, Some(T2));
        unfound.found = false;
        assert!(!use_.take(&unfound, BuiltInStep::Plan));
        assert_eq!(use_, before);
    }

    #[test]
    fn a_one_shot_calls_tokens_add_to_its_step_and_move_no_time_mark() {
        let mut use_ = TokenUse::default();
        assert!(use_.take(&tail(None, 1200, Some(T1)), BuiltInStep::Plan));
        use_.add(BuiltInStep::Rate, 300);
        use_.add(BuiltInStep::Plan, 50);
        assert_eq!(use_.total(), 1550);
        assert_eq!(use_.counted_to.as_deref(), Some(T1));
        assert_eq!(use_.steps.get(&BuiltInStep::Plan), Some(&1250));
    }

    #[test]
    fn two_calls_of_one_item_and_step_sum_and_another_keeps_the_later_alone() {
        use super::Spent;
        use crate::domain::ids::ItemId;
        let call = |item: &str, step, tokens| Spent {
            item: ItemId::new(item).unwrap(),
            step,
            tokens,
        };
        let first = call("acme-demo-7", BuiltInStep::Rate, 400);
        let again = call("acme-demo-7", BuiltInStep::Rate, 600).and(Some(&first));
        assert_eq!(again.tokens, 1000);
        let other = call("acme-demo-7", BuiltInStep::Qa, 600).and(Some(&first));
        assert_eq!(other.tokens, 600);
    }
}
