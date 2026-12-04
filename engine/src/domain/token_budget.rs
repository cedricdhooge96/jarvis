//! The token budget (issue #96): how many tokens one percent of the five-hour window is, and
//! the rule that holds a step's start when its typical cost would pass the limit.
//!
//! **The estimate.** Jarvis reads the five-hour window's used percent from each `claude -p`
//! call's stream (`workspace.usage`) and counts tokens per Item and step (`token_use`).
//! [`TokenBudget`] sets the two side by side, inside one window (told by its reset time): from a
//! reading, it counts the tokens that came in until a later reading of the same window shows a
//! rise of at least [`MIN_RISE`] tenths of a percent; that rise and those tokens are then settled
//! into the totals, and a new open span starts at the later reading. A window that reset, or a
//! percent that fell, drops the open span. Tokens counted before the first reading of a window
//! belong to no span. The estimate is the totals' tokens per percent, and exists once the totals
//! hold [`MIN_BASIS`] tenths (10 %): with fewer readings there is none, and nothing is held.
//! Use by other work on the account (a person's own `claude`) makes the percent rise with no
//! tokens of Jarvis's: the estimate is then low, so the rule holds earlier, never later.
//!
//! **The rule.** A step's typical cost is the median of that step's counts over the Items,
//! at least [`MIN_ITEMS`] of them ([`typical_cost`]); [`TokenBudget::count`] keeps each count
//! here, beside the Item's own (`Item.tokens`), because a batch's rules see only its own
//! Items and the budget is the workspace's; in percent, that cost over the
//! estimate, rounded up ([`cost_percent`]). A start of the step is held while the five-hour
//! window's used percent plus that cost is above 100: the same words as the hold rule, with
//! the threshold `100 - cost` ([`hold_threshold`], read like `holdAbove`: strictly above).
//! A step that costs 100 % or more is never held (waiting for a reset would not make it fit).
//! The rule applies to the starts of steps (a Worker's or an Agent's first session of a step,
//! and the one-shot calls that open a step: a rating, the QA author, the first review), not to
//! the calls that go on inside a step that began, and it is off with the usage rules.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::HudState;
use super::flow_step::BuiltInStep;
use super::ids::{ItemId, Timestamp};
use super::inbox::UsageRules;
use super::routing::{self, UsageReading};
use super::workspace::UsageWindow;

/// The least rise of the used percent, in tenths of a percent, that settles an open span.
const MIN_RISE: u64 = 30;

/// The tenths of a percent the settled spans must hold before there is an estimate.
const MIN_BASIS: u64 = 100;

/// The fewest Items that must have counted a step before its typical cost is known.
pub(crate) const MIN_ITEMS: usize = 3;

/// Two reset times this near (in milliseconds) are one window.
const SAME_WINDOW: u64 = 60 * 60 * 1000;

/// Engine-only: the tokens-per-percent estimate's working state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenBudget {
    /// The span a reading opened and no later reading settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open: Option<Span>,
    /// The tokens of the settled spans.
    #[serde(default)]
    tokens: u64,
    /// The rise of the used percent over the settled spans, in tenths of a percent.
    #[serde(default)]
    tenths: u64,
    /// The tokens each Item used on each step: what the median is taken over.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    costs: BTreeMap<BuiltInStep, BTreeMap<ItemId, u64>>,
}

/// A stretch of one window from a reading on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Span {
    /// When the window resets: tells one window from the next.
    resets_at: Timestamp,
    /// The used percent the span began at, in tenths of a percent.
    from: u64,
    /// The tokens counted since.
    tokens: u64,
}

/// The whole tenths of a percent of `window`'s used percentage; none when it names none.
fn tenths_of(window: &UsageWindow) -> Option<u64> {
    let percent = window.used_percentage.as_f64()?;
    if !(0.0..=100.0).contains(&percent) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a percent from 0 to 100 times ten rounds to 0 to 1000"
    )]
    Some((percent * 10.0).round() as u64)
}

impl TokenBudget {
    /// Nothing read or counted yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `tokens` were counted for `item` on `step`: they add to its cost of the step, and belong
    /// to the open span, when there is one.
    pub fn count(&mut self, item: &ItemId, step: BuiltInStep, tokens: u64) {
        let cost = self
            .costs
            .entry(step)
            .or_default()
            .entry(item.clone())
            .or_default();
        *cost = cost.saturating_add(tokens);
        if let Some(span) = self.open.as_mut() {
            span.tokens = span.tokens.saturating_add(tokens);
        }
    }

    /// A reading of the five-hour window `window`: it opens a span, or settles the open one
    /// once the percent rose enough ([`MIN_RISE`]); a window that reset or a percent that fell
    /// drops the open span and opens a new one.
    pub fn read(&mut self, window: &UsageWindow) {
        let Some(now) = tenths_of(window) else {
            return;
        };
        let reset = window.resets_at.epoch_millis();
        let same = |span: &Span| {
            span.resets_at.epoch_millis().abs_diff(reset) < SAME_WINDOW && span.from <= now
        };
        match self.open.take() {
            Some(span) if same(&span) => {
                let rise = now - span.from;
                if rise >= MIN_RISE {
                    self.tokens = self.tokens.saturating_add(span.tokens);
                    self.tenths += rise;
                    self.open = Some(Span {
                        resets_at: window.resets_at.clone(),
                        from: now,
                        tokens: 0,
                    });
                } else {
                    self.open = Some(span);
                }
            }
            _ => {
                self.open = Some(Span {
                    resets_at: window.resets_at.clone(),
                    from: now,
                    tokens: 0,
                });
            }
        }
    }

    /// The tokens one percent of the five hours costs, from the settled spans; none while they
    /// hold less than [`MIN_BASIS`] tenths of a percent or no tokens.
    #[must_use]
    pub fn tokens_per_percent(&self) -> Option<u64> {
        (self.tenths >= MIN_BASIS && self.tokens > 0)
            .then(|| self.tokens.saturating_mul(10) / self.tenths)
            .filter(|per_percent| *per_percent > 0)
    }
}

/// `step`'s typical cost in tokens: the median of its counts over the Items that counted any,
/// none with fewer than [`MIN_ITEMS`] of them.
#[must_use]
pub fn typical_cost(state: &HudState, step: BuiltInStep) -> Option<u64> {
    let mut counts: Vec<u64> = state
        .workspace
        .token_budget
        .costs
        .get(&step)?
        .values()
        .copied()
        .filter(|tokens| *tokens > 0)
        .collect();
    if counts.len() < MIN_ITEMS {
        return None;
    }
    counts.sort_unstable();
    let middle = counts.len() / 2;
    Some(if counts.len() % 2 == 1 {
        counts[middle]
    } else {
        u64::midpoint(counts[middle - 1], counts[middle])
    })
}

/// `step`'s typical cost in whole percents of the five hours, rounded up; none while the cost
/// or the estimate is not known.
#[must_use]
pub fn cost_percent(state: &HudState, step: BuiltInStep) -> Option<u64> {
    let per_percent = state.workspace.token_budget.tokens_per_percent()?;
    Some(typical_cost(state, step)?.div_ceil(per_percent))
}

/// The hold threshold of a start of `step`: it waits while the five hours are strictly above
/// it, because `step`'s typical cost would then pass the limit. None when the cost is not
/// known, or is 100 % or more (a reset would not make it fit).
#[must_use]
pub fn hold_threshold(state: &HudState, step: BuiltInStep) -> Option<u8> {
    let cost = cost_percent(state, step).filter(|cost| *cost < 100)?;
    u8::try_from(100 - cost).ok()
}

/// The threshold that holds a start of `step` in `state` at `now`, the usage rules `rules` and
/// the reading `reading`: [`hold_threshold`] when the five hours are strictly above it; none
/// with the usage rules off (the user wants no usage hold), no estimate, or room enough.
#[must_use]
pub fn holds_start(
    state: &HudState,
    rules: UsageRules,
    reading: Option<&UsageReading>,
    now: &Timestamp,
    step: BuiltInStep,
) -> Option<u8> {
    if rules.off() {
        return None;
    }
    let threshold = hold_threshold(state, step)?;
    routing::five_hours_above(reading, now, threshold).then_some(threshold)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{TokenBudget, UsageWindow, cost_percent, hold_threshold, typical_cost};
    use crate::domain::carry::examples::state;
    use crate::domain::flow_step::BuiltInStep;
    use crate::domain::{HudState, ItemId};

    const RESET: &str = "2026-12-04T15:00:00.000Z";

    fn window(percent: f64, resets_at: &str) -> UsageWindow {
        serde_json::from_value(json!({"usedPercentage": percent, "resetsAt": resets_at})).unwrap()
    }

    /// A budget that settled `tokens` over `percent` percent.
    fn settled(tokens: u64, percent: f64) -> TokenBudget {
        let mut budget = TokenBudget::default();
        budget.read(&window(10.0, RESET));
        budget.count(
            &ItemId::new("acme-demo-1").unwrap(),
            BuiltInStep::Plan,
            tokens,
        );
        budget.read(&window(10.0 + percent, RESET));
        budget
    }

    /// A state whose budget holds `budget` and the costs `counts` on `step`, one Item each.
    fn counted(step: BuiltInStep, counts: &[u64], mut budget: TokenBudget) -> HudState {
        for (at, tokens) in counts.iter().enumerate() {
            let id = ItemId::new(format!("acme-demo-{}", 10 + at)).unwrap();
            budget.count(&id, step, *tokens);
        }
        let mut state = state(vec![], vec![]);
        state.workspace.token_budget = budget;
        state
    }

    #[test]
    fn a_rise_of_the_percent_settles_the_tokens_counted_over_it() {
        let budget = settled(2_000_000, 20.0);
        assert_eq!(budget.tokens_per_percent(), Some(100_000));
    }

    #[test]
    fn with_too_few_readings_there_is_no_estimate() {
        // One reading opens a span only; a rise below the least settles nothing; a settled rise
        // below the basis (10 %) gives none.
        let mut budget = TokenBudget::default();
        assert_eq!(budget.tokens_per_percent(), None);
        budget.read(&window(10.0, RESET));
        budget.count(
            &ItemId::new("acme-demo-1").unwrap(),
            BuiltInStep::Plan,
            500_000,
        );
        budget.read(&window(11.0, RESET));
        assert_eq!(budget.tokens_per_percent(), None);
        assert_eq!(settled(500_000, 5.0).tokens_per_percent(), None);
    }

    #[test]
    fn tokens_counted_before_any_reading_belong_to_no_span() {
        let mut budget = TokenBudget::default();
        budget.count(
            &ItemId::new("acme-demo-1").unwrap(),
            BuiltInStep::Plan,
            9_000_000,
        );
        budget.read(&window(10.0, RESET));
        budget.count(
            &ItemId::new("acme-demo-1").unwrap(),
            BuiltInStep::Plan,
            1_000_000,
        );
        budget.read(&window(20.0, RESET));
        assert_eq!(budget.tokens_per_percent(), Some(100_000));
    }

    #[test]
    fn a_window_that_reset_drops_the_open_span() {
        let mut budget = settled(1_000_000, 10.0);
        budget.count(
            &ItemId::new("acme-demo-1").unwrap(),
            BuiltInStep::Plan,
            7_000_000,
        );
        // The next window: its reading opens a span, the 7M of the old one settle nowhere.
        budget.read(&window(5.0, "2026-12-04T20:00:00.000Z"));
        budget.count(
            &ItemId::new("acme-demo-1").unwrap(),
            BuiltInStep::Plan,
            1_000_000,
        );
        budget.read(&window(15.0, "2026-12-04T20:00:00.000Z"));
        assert_eq!(budget.tokens_per_percent(), Some(100_000));
    }

    #[test]
    fn the_typical_cost_is_the_median_of_three_or_more_counts() {
        let step = BuiltInStep::Implement;
        let few = counted(step, &[100, 900], TokenBudget::default());
        assert_eq!(typical_cost(&few, step), None);
        let odd = counted(step, &[900, 100, 300], TokenBudget::default());
        assert_eq!(typical_cost(&odd, step), Some(300));
        let even = counted(step, &[100, 200, 400, 900], TokenBudget::default());
        assert_eq!(typical_cost(&even, step), Some(300));
        assert_eq!(typical_cost(&odd, BuiltInStep::Plan), None);
    }

    #[test]
    fn a_step_that_costs_a_fifth_of_the_window_holds_above_80_percent() {
        let step = BuiltInStep::Implement;
        let state = counted(
            step,
            &[2_000_000, 2_000_000, 2_000_000],
            settled(2_000_000, 20.0),
        );
        assert_eq!(cost_percent(&state, step), Some(20));
        assert_eq!(hold_threshold(&state, step), Some(80));
    }

    #[test]
    fn a_step_that_cannot_fit_in_a_window_is_never_held() {
        let step = BuiltInStep::Implement;
        let state = counted(
            step,
            &[20_000_000, 20_000_000, 20_000_000],
            settled(2_000_000, 20.0),
        );
        assert_eq!(cost_percent(&state, step), Some(200));
        assert_eq!(hold_threshold(&state, step), None);
    }

    #[test]
    fn without_an_estimate_nothing_is_held() {
        let step = BuiltInStep::Implement;
        let state = counted(step, &[2_000_000; 3], TokenBudget::default());
        assert_eq!(hold_threshold(&state, step), None);
    }
}
