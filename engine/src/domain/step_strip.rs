//! The step strip (user-flow spec §5.5, board 5.14): an Item's flow as one mark per built-in
//! step ([`BuiltInStep`]), and the step it is on with its agent, model, machine and the time
//! it entered it.
//!
//! This module owns two things:
//!
//! - **The step record:** [`enter_step`] is the one setter of `Item::step` and `Item::step_at`
//!   (a test scans the domain for any other), and [`keep_step`] is the carry's copy of both,
//!   with the Item's engine-only record of its run (its copy of its flow, an Ask me card's
//!   held work, the steps If it fails retried; P4 Task 4).
//!   Entering the step the Item is on already keeps its time.
//! - **The strip:** [`strip`] derives the marks from the step record, the Item's plan, PR
//!   rounds and Class, and each step's verdict (`flow::verdicts`, user-flow P4 Task 3: a
//!   `Skipped` verdict is a skipped mark, the one rule the rules and the Preview read too);
//!   [`waits_on_you`] says whether an open Question of the Item waits on the user. One mark per
//!   step of the Item's flow, own steps included ([`StripMark`]), an own step by its real
//!   state (its record in flight, `Item.ownRuns`, or its pass, `Item.ownDone`; P4 Task 5). The snapshot carries one
//!   strip per Item, derived in `protocol::to_wire` (never stored).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::answers::replied;
use super::cli_agent::CliAgent;
use super::dispatch::held_now;
use super::flow::{ResolvedFlow, StepKey, Verdict};
use super::flow_step::{BuiltInStep, FlowStep};
use super::ids::OwnStepId;
use super::ids::Timestamp;
use super::item::{Class, Item, OwnPhase, RoundCause};
use super::repo_settings::bounds_of;
use super::review;
use super::routing::{Tier, above_ceiling, is_window_card};
use super::worker::{WorkerName, tier_of};
use super::{HudState, InboxDoc, InboxId, ItemId};

/// What a step of the strip is for the Item (board 5.14's legend).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Mark {
    /// The step ran.
    Done,
    /// The Item's work is on the step.
    Current,
    /// The step waits on the user (a plan card, a permission, a QA, MERGE?).
    Yours,
    /// The step does not run for the Item.
    Skipped,
    /// The step comes later.
    Next,
    /// The step comes later and will ask the user (its verdict "asks you", Ruling R46): gold
    /// and still in the HUD, where `yours` is the step that waits on the user now.
    Asks,
    /// The step failed: the Item is blocked on it.
    Failed,
}

/// The step an Item is on, as the strip's box shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct CurrentStep {
    /// The step.
    pub step: BuiltInStep,
    /// The agent on it, `gh-<n>`; none when no agent runs.
    pub agent: Option<String>,
    /// Its model and effort, in the provider's words (`sonnet/high`); none when no agent runs.
    pub model: Option<String>,
    /// Whether that session runs above the repository's ceiling (issue #107,
    /// `routing::above_ceiling`): it started before the ceiling was lowered. The HUD marks it.
    /// Absent: false (optional in TS from serde's `default` with `skip_serializing_if`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub above_limit: bool,
    /// The machine it runs on; none when not known.
    pub machine: Option<String>,
    /// When the Item entered the step.
    pub since: Timestamp,
}

/// The session that runs an Item's step now, as the strip's box names it (issue #107): its
/// cell in the provider's words and whether it runs above the repository's ceiling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// Its model and effort, `sonnet/high`.
    pub model: String,
    /// Whether its cell is above the repository's ceiling (`routing::above_ceiling`).
    pub above_limit: bool,
}

/// The session that runs `item`'s step now ([`session_tier`]) in the provider's words, and
/// whether it runs above the ceiling of the Item's repository; none without one.
#[must_use]
pub fn session_of(
    item: &Item,
    flow: &ResolvedFlow,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<Session> {
    let tier = session_tier(item, flow, inbox)?;
    Some(Session {
        model: CliAgent::Claude.tier_text(tier),
        above_limit: above_ceiling(tier, &bounds_of(inbox, &item.repo)),
    })
}

/// One step of the strip: its key, its number (`1` … `15`, `4b`, `R1`, `7a`) and its mark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StripMark {
    /// The step: a built-in step's name, or an own step's id.
    pub key: StepKey,
    /// Its number in the flow.
    pub number: String,
    /// What it is for the Item.
    pub mark: Mark,
}

/// An Item's step strip: one mark per step of its flow, in the flow's order, and the step it is
/// on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StepStrip {
    /// Each step and its mark.
    pub marks: Vec<StripMark>,
    /// The step the Item is on; none before the flow starts it and after it ended.
    pub current: Option<CurrentStep>,
}

/// Item `item` enters `step` at `now`: the one write of `Item::step` and `Item::step_at`.
/// Entering the step it is on keeps the time it entered it, so a rule that enters the same
/// step on each read changes nothing; `None` (the flow is over, or not begun) clears both.
pub(crate) fn enter_step(item: &mut Item, step: Option<FlowStep>, now: &Timestamp) {
    if item.step == step {
        return;
    }
    item.step = step;
    item.step_at = step.map(|_| now.clone());
}

/// `item`, a fresh read of the Item `was` was, keeps `was`'s step record: its step and the
/// time it entered it (the carry, `carry::carry`), and with them the engine-only record of its
/// run: the copy of its flow (D3), the work an Ask me card holds (D10), the steps whose If
/// it fails Retry ran (D11; P4 Task 4), and the own steps it passed and has in flight (P4 Task
/// 5), and the tokens its sessions used (issue #96).
pub(crate) fn keep_step(item: &mut Item, was: &Item) {
    item.step = was.step;
    item.step_at.clone_from(&was.step_at);
    item.flow_run.clone_from(&was.flow_run);
    item.branch.clone_from(&was.branch);
    item.step_ask.clone_from(&was.step_ask);
    item.granted_steps.clone_from(&was.granted_steps);
    item.retried_steps.clone_from(&was.retried_steps);
    item.own_done.clone_from(&was.own_done);
    item.own_runs.clone_from(&was.own_runs);
    item.tokens.clone_from(&was.tokens);
}

/// What of an Item waits on the user: an open Question of it, and which step it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waits {
    /// No open Question of the Item.
    Nothing,
    /// Only the usage window card (`usage-<item id>-<k>`, spec §8.7): it holds the Item's
    /// start, step 3.
    ForTheStart,
    /// Another open Question (a plan card, a permission, a QA, MERGE?, a question): it holds
    /// the step the Item is on.
    OnTheStep,
}

/// What of Item `id` waits on the user: its Questions in `state` the user has not replied to
/// (`answers::replied`, the HUD's rule: an answer, an approval or a dismiss, taken or not)
/// ([`Waits`]); any other than a usage window card wins.
#[must_use]
pub(crate) fn waits_on_you(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Waits {
    state
        .questions
        .iter()
        .filter(|(qid, question)| question.item() == Some(id) && !replied(qid, question, inbox))
        .map(|(qid, question)| {
            if is_window_card(qid, question) {
                Waits::ForTheStart
            } else {
                Waits::OnTheStep
            }
        })
        .max_by_key(|waits| *waits == Waits::OnTheStep)
        .unwrap_or(Waits::Nothing)
}

/// The agent the strip's box names on the Review step while a Claude reviewer runs it (issue
/// #107): the session that runs the step, not the Worker.
pub const CLAUDE_REVIEWER: &str = "Claude reviewer";

/// Whether the Review step of `flow` runs a Claude reviewer: its first one is the session the
/// strip's box names on that step.
fn claude_reviewer(flow: &ResolvedFlow) -> Option<review::ReviewerSpec> {
    flow.review()
        .runs()
        .into_iter()
        .find(|spec| matches!(spec, review::ReviewerSpec::Claude { .. }))
}

/// The Tier of the session that runs `item`'s step now, for the strip's box (issue #107): on
/// the Review step its first Claude reviewer's under `flow`, within the repository's bounds
/// (`review::claude_tier`, the cell the review call runs on); else [`worker_tier`].
#[must_use]
pub fn session_tier(
    item: &Item,
    flow: &ResolvedFlow,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<Tier> {
    if place_of(item) == Place::At(BuiltInStep::Review)
        && let Some(review::ReviewerSpec::Claude { class, effort }) = claude_reviewer(flow)
    {
        return Some(review::claude_tier(
            class,
            effort,
            &bounds_of(inbox, &item.repo),
        ));
    }
    worker_tier(item, inbox)
}

/// The Tier the Worker on `item` runs on, for the strip's box: an Agent's its role's cell
/// under the repository's bounds (`worker::tier_of`: the planner's, never the rated cell), the
/// Item's own Worker's the Item's Tier; none without a Worker.
#[must_use]
pub(crate) fn worker_tier(item: &Item, inbox: &BTreeMap<InboxId, InboxDoc>) -> Option<Tier> {
    let worker = item.worker.as_ref()?;
    if worker.role.is_some() {
        tier_of(item, &bounds_of(inbox, &item.repo))
    } else {
        item.tier
    }
}

/// The built-in steps in the order the engine runs them: the spec's (§6.2), but the design
/// and the plan Agents start before the claim, which goes with the Worker's first start
/// (`dispatch`). What is before an Item's step and what is after it is read in this order.
const RUN_ORDER: [BuiltInStep; 16] = [
    BuiltInStep::Issue,
    BuiltInStep::Rate,
    BuiltInStep::Start,
    BuiltInStep::Design,
    BuiltInStep::Plan,
    BuiltInStep::Claim,
    BuiltInStep::Workspace,
    BuiltInStep::Implement,
    BuiltInStep::Checks,
    BuiltInStep::Review,
    BuiltInStep::Qa,
    BuiltInStep::Publish,
    BuiltInStep::Follow,
    BuiltInStep::Merge,
    BuiltInStep::AfterMerge,
    BuiltInStep::CleanUp,
];

/// Where `step` is in [`RUN_ORDER`].
fn rank(step: BuiltInStep) -> usize {
    RUN_ORDER
        .iter()
        .position(|other| *other == step)
        .unwrap_or_default()
}

/// Where an Item's flow is, as the strip reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The flow has not started the Item: it is read (and maybe rated).
    NotStarted,
    /// The Item's work is on this step.
    At(BuiltInStep),
    /// The flow ended: the Item is `done` and no clean up runs.
    Ended,
}

/// The built-in step `item`'s work is on ([`place_of`]); none before its flow starts and after
/// it ended.
pub(crate) fn step_now(item: &Item) -> Option<BuiltInStep> {
    match place_of(item) {
        Place::At(step) => Some(step),
        Place::NotStarted | Place::Ended => None,
    }
}

/// Where `item`'s flow is: its step record, read as the built-in step it is part of. A `done`
/// Item is past its flow but while its clean up runs; an Item with no step that follows a PR
/// (adopted from the board, or stored before the step record) is in the follow; a
/// cherry-pick's Worker (3A-U1) works after the merge, whatever step its own PR is on.
fn place_of(item: &Item) -> Place {
    let step = item.step;
    if item.class == Class::Done && step != Some(FlowStep::CleanUp) {
        return Place::Ended;
    }
    if item.cherry_pick_of.is_some() && step != Some(FlowStep::CleanUp) {
        return Place::At(BuiltInStep::AfterMerge);
    }
    let Some(step) = step else {
        return if item.class.follows_a_pr() {
            Place::At(BuiltInStep::Follow)
        } else {
            Place::NotStarted
        };
    };
    Place::At(match step {
        FlowStep::Claim => BuiltInStep::Claim,
        FlowStep::Plan => BuiltInStep::Plan,
        FlowStep::Implement => BuiltInStep::Implement,
        FlowStep::Checks => BuiltInStep::Checks,
        FlowStep::Review => BuiltInStep::Review,
        FlowStep::Qa => BuiltInStep::Qa,
        FlowStep::Publish => BuiltInStep::Publish,
        FlowStep::Follow => BuiltInStep::Follow,
        FlowStep::FixRound => round_step(item),
        FlowStep::Merge => BuiltInStep::Merge,
        FlowStep::AfterMerge => BuiltInStep::AfterMerge,
        FlowStep::CleanUp => BuiltInStep::CleanUp,
    })
}

/// The step whose fix round `item` is in: by its PR's newest round's cause, a Check's at the
/// Checks, a reviewer's of the Review step at the Review (Ruling R7), any other in the follow (a
/// conflict, the design check, and a GitHub PR review of step 12); a round before the PR is
/// the Review step's when its newest round line is (`review::in_its_round`), else a Check's.
fn round_step(item: &Item) -> BuiltInStep {
    let cause = item
        .pr
        .as_ref()
        .and_then(|pr| pr.rounds.last())
        .map(|round| round.cause);
    match cause {
        None if review::in_its_round(item) => BuiltInStep::Review,
        None | Some(RoundCause::Checks) => BuiltInStep::Checks,
        Some(RoundCause::Reviewer) => BuiltInStep::Review,
        Some(RoundCause::Review | RoundCause::Conflict | RoundCause::Design) => BuiltInStep::Follow,
    }
}

/// Whether `step`, whose verdict is `verdict` (`flow::verdicts`), is skipped in `item`'s strip,
/// its flow at `place`: its verdict says `Skipped` (switched off, its Run when does not hold,
/// or today's reasons: no `design: needed`, no reviewer, no dev server for QA, no issue), but
/// for a plan the Item has (it ran); and, from what happened, the plan once the Item is past it
/// with none made, and the Review step once it ran with no reviewer that ran (R8: the write
/// guard, or every one left out by the user's Yes).
fn skipped(step: BuiltInStep, verdict: &Verdict, item: &Item, place: Place) -> bool {
    let past = |step| match place {
        Place::NotStarted => false,
        Place::At(at) => rank(at) > rank(step),
        Place::Ended => true,
    };
    match step {
        BuiltInStep::Plan => {
            item.plan.is_none() && (verdict.is_skipped() || past(BuiltInStep::Plan))
        }
        BuiltInStep::Review => verdict.is_skipped() || review::none_ran(item),
        _ => verdict.is_skipped(),
    }
}

/// The step strip of `item` (board 5.14) under its flow `flow` and each step's verdict
/// `verdicts` (`flow::item_verdicts`), `waits` what of it waits on the user
/// ([`waits_on_you`]), and, while it has a Worker, `session` its cell in the provider's words
/// and whether it runs above the ceiling ([`session_of`]) and `host` the Worker's host. On the
/// Review step with a Claude reviewer the box names the reviewer and `session` is its call's
/// ([`session_tier`], issue #107).
///
/// - A step that does not run for the Item ([`skipped`]) is [`Mark::Skipped`], but the step the
///   Item is on keeps its own mark (current, yours, failed).
/// - The steps before the Item's step (in [`RUN_ORDER`]) are [`Mark::Done`], the steps after it
///   [`Mark::Next`], or [`Mark::Asks`] when their verdict asks the user (Ruling R46); the step itself is [`Mark::Yours`] while a Question waits on the user,
///   else [`Mark::Failed`] while the Item is blocked, else [`Mark::Current`]. A fix round is
///   the step whose round it is. An own step is done once the Item is past its point's step.
/// - Before the flow starts the Item, its issue is done, its rating done once made (yours
///   while a Question waits on the user, failed while the Item is blocked before any rating),
///   its start yours while only the usage window card waits on a rated Item, the rest next,
///   and no step is current; after the flow ended every step that ran is done.
/// - A `skipped` Item's steps it did not reach are skipped.
#[must_use]
pub fn strip(
    item: &Item,
    (flow, verdicts): (&ResolvedFlow, &[(StepKey, Verdict)]),
    waits: Waits,
    session: Option<&Session>,
    host: Option<&str>,
) -> StepStrip {
    let waits_on_you = waits != Waits::Nothing;
    let place = place_of(item);
    let left_out = item.class == Class::Skipped;
    // Issue #30: a blocked Item that only waits (for room, the usage window, a machine, another
    // person's work: `dispatch::held_now`) goes on by itself; only a block is a failed step.
    let failed = item.class == Class::Blocked && !held_now(item);
    let on_it = if waits_on_you {
        Mark::Yours
    } else if failed {
        Mark::Failed
    } else {
        Mark::Current
    };
    // While an own step holds the Item, the built-in steps up to its point are done.
    let own_on = item
        .own_runs
        .iter()
        .find(|run| super::own_step::holds(run) && run.phase != OwnPhase::Passed)
        .map(|run| run.point.anchor());
    let reached_mark = |step: BuiltInStep| match place {
        Place::At(at) if own_on.is_some_and(|anchor| rank(at) <= rank(anchor)) => own_on
            .filter(|anchor| rank(step) <= rank(*anchor))
            .map(|_| Mark::Done),
        Place::NotStarted => match step {
            BuiltInStep::Issue => Some(Mark::Done),
            BuiltInStep::Rate if waits == Waits::OnTheStep => Some(Mark::Yours),
            BuiltInStep::Rate if item.rating.is_some() => Some(Mark::Done),
            BuiltInStep::Start if waits == Waits::ForTheStart && item.rating.is_some() => {
                Some(Mark::Yours)
            }
            BuiltInStep::Rate if failed => Some(Mark::Failed),
            _ => None,
        },
        Place::At(at) if step == at && !left_out => Some(on_it),
        Place::At(at) => (rank(step) < rank(at)).then_some(Mark::Done),
        Place::Ended => Some(Mark::Done),
    };
    let marks = flow
        .steps
        .iter()
        .map(|resolved| {
            let verdict = verdicts
                .iter()
                .find_map(|(key, verdict)| (*key == resolved.key).then_some(verdict))
                .unwrap_or(&Verdict::Runs);
            let (is_skipped, reached) = match &resolved.key {
                StepKey::BuiltIn(step) => {
                    (skipped(*step, verdict, item, place), reached_mark(*step))
                }
                // An own step's mark is its real state (P4 Task 5, Task 3's m7): on it while
                // its record holds the Item, done once passed, never done before it ran.
                StepKey::Own(id) => (
                    verdict.is_skipped(),
                    own_mark(item, id, on_it, waits_on_you),
                ),
            };
            // The step the Item is on keeps its own mark over "skipped" (a step whose Run when
            // changed while the Item is on it, a follow switched off while it reads its PR).
            let on_the_step =
                reached.filter(|mark| matches!(mark, Mark::Current | Mark::Yours | Mark::Failed));
            let mark = if let Some(mark) = on_the_step {
                mark
            } else if is_skipped {
                Mark::Skipped
            } else if let Some(mark) = reached {
                mark
            } else if left_out {
                Mark::Skipped
            } else if matches!(verdict, Verdict::AsksYou(_)) {
                // Ruling R46: a coming step that will ask the user says so before the Item
                // reaches it, from the same verdict the Preview shows.
                Mark::Asks
            } else {
                Mark::Next
            };
            StripMark {
                key: resolved.key.clone(),
                number: resolved.number.clone(),
                mark,
            }
        })
        .collect();
    let current = match place {
        Place::At(step) if !left_out => Some(current_step(item, flow, step, session, host)),
        _ => None,
    };
    StepStrip { marks, current }
}

/// The box of `item` on `step` ([`strip`]): on the Review step with a Claude reviewer the
/// reviewer is the session and `session` its call's cell (issue #107, [`session_tier`]); else
/// the Item's Worker, its agent, `session` and `host` only while it has one.
fn current_step(
    item: &Item,
    flow: &ResolvedFlow,
    step: BuiltInStep,
    session: Option<&Session>,
    host: Option<&str>,
) -> CurrentStep {
    let reviewer = step == BuiltInStep::Review && claude_reviewer(flow).is_some();
    let worker = item.worker.is_some();
    let session = session.filter(|_| reviewer || worker);
    CurrentStep {
        step,
        agent: if reviewer {
            Some(CLAUDE_REVIEWER.to_owned())
        } else {
            WorkerName::of_item(item)
                .filter(|_| worker)
                .map(|name| name.as_str().to_owned())
        },
        model: session.map(|session| session.model.clone()),
        above_limit: session.is_some_and(|session| session.above_limit),
        machine: host.filter(|_| reviewer || worker).map(str::to_owned),
        since: since_of(item),
    }
}

/// The mark of the own step `id` on `item` (P4 Task 5): `on_it` (current, failed or yours)
/// while its record holds the Item (yours while its card waits, failed once it failed and no
/// card asks), done once passed, else none (next, or skipped by its verdict).
fn own_mark(item: &Item, id: &OwnStepId, on_it: Mark, waits_on_you: bool) -> Option<Mark> {
    if let Some(run) = item.own_runs.iter().find(|run| {
        run.step == *id && run.phase != OwnPhase::Passed && run.phase != OwnPhase::Again
    }) {
        return Some(match run.phase {
            OwnPhase::Asks | OwnPhase::Gate => Mark::Yours,
            OwnPhase::Failed { .. } if waits_on_you => Mark::Yours,
            OwnPhase::Failed { .. } => Mark::Failed,
            _ if on_it == Mark::Failed => Mark::Current,
            _ => on_it,
        });
    }
    item.own_done
        .iter()
        .any(|done| done.step == *id)
        .then_some(Mark::Done)
}

/// When `item` entered its step: its step record's time, or for an Item stored before that
/// record its newest history line's.
fn since_of(item: &Item) -> Timestamp {
    item.step_at.clone().unwrap_or_else(|| {
        let newest = item.history.keys().next_back().copied().unwrap_or_default();
        Timestamp::from_epoch_millis(i64::try_from(newest).unwrap_or(i64::MAX))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CurrentStep, Mark, Session, StepStrip, Waits, enter_step, keep_step, strip, waits_on_you,
    };
    use crate::domain::carry::examples::{item, question, rated, state};
    use crate::domain::examples::{at, domain_rule_texts, flow_with, item_id, setup_with};
    use crate::domain::flow::{ResolvedFlow, StepFacts, StepKey, verdicts};
    use crate::domain::flow_step::{BuiltInStep, FlowStep};
    use crate::domain::item::{Pr, RoundCause};
    use crate::domain::planner::WorkPlan;
    use crate::domain::rating::Design;
    use crate::domain::repo_setup::ResolvedSetup;

    /// A repository's Setup and its Feature.
    type Both = (ResolvedSetup, ResolvedFlow);
    use crate::domain::{Class, HostName, Item, Worker, WorkerState};
    use serde_json::json;
    use std::collections::BTreeMap;

    const ENTERED: &str = "2026-11-19T09:30:00.000Z";

    /// acme/demo's Setup with the design check on, a dev server and the default reviewer:
    /// no step is skipped by the Setup.
    fn full_setup() -> Both {
        (
            setup_with(json!({
                "devServer": {"command": "node server.mjs", "port": 4100, "workerPorts": 4}
            })),
            flow_with(json!({"design": {"check": true, "system": "acme-ui"}})),
        )
    }

    /// The built-in defaults: no design check, no dev server, one Claude reviewer.
    fn default_setup() -> Both {
        (setup_with(json!({})), flow_with(json!({})))
    }

    /// acme/demo#15, rated `sonnet/high` with `design`, at `step` since [`ENTERED`], its
    /// Worker `working` on host `local`.
    fn at_step(step: FlowStep, design: Design) -> Item {
        let mut item = rated(item("acme/demo", 15, "todo"), "c2/high", "standard", None);
        item.rating.as_mut().unwrap().design = design;
        enter_step(&mut item, Some(step), &at(ENTERED));
        let mut worker = Worker::new(WorkerState::Working, None);
        worker.host = Some(HostName::new("local").unwrap());
        item.worker = Some(worker);
        item
    }

    /// `item` with a written plan.
    fn planned(mut item: Item) -> Item {
        item.plan = Some(WorkPlan::written("1. Add the filter.".to_owned(), None));
        item
    }

    fn mark_of(strip: &StepStrip, step: BuiltInStep) -> Mark {
        strip
            .marks
            .iter()
            .find_map(|mark| (mark.key == StepKey::BuiltIn(step)).then_some(mark.mark))
            .unwrap()
    }

    /// Each built-in step of `strip` and its mark.
    fn pairs(strip: &StepStrip) -> Vec<(BuiltInStep, Mark)> {
        strip
            .marks
            .iter()
            .filter_map(|mark| match mark.key {
                StepKey::BuiltIn(step) => Some((step, mark.mark)),
                StepKey::Own(_) => None,
            })
            .collect()
    }

    /// The strip of `item` under `setup` and its flow, each step's verdict on the Item's facts
    /// (no "Plan first"), the Worker on `sonnet/high` on `local`.
    fn strip_of(item: &Item, (setup, flow): &Both, waits: Waits) -> StepStrip {
        let facts = StepFacts {
            item: Some(item),
            labels: &item.labels,
            rating: item.rating.as_ref(),
            setup,
            changed_paths: item
                .changed_paths
                .as_ref()
                .map(|changed| changed.paths.as_slice()),
            plan_first: None,
            taken_over: false,
            approved: false,
        };
        let verdicts = verdicts(flow, &facts);
        strip(
            item,
            (flow, &verdicts),
            waits,
            Some(&Session {
                model: "sonnet/high".to_owned(),
                above_limit: false,
            }),
            Some("local"),
        )
    }

    /// A new Item: its issue done, the rest next, but the steps its flow's verdict leaves out
    /// already (P4 Task 3): 4b switched off, the QA with no dev server.
    #[test]
    fn a_new_item_is_all_next_but_the_issue() {
        let mut new = item("acme/demo", 15, "todo");
        // An Item of a batch: its start card asks its start.
        new.batch = Some(serde_json::from_value(json!("b2")).unwrap());

        let strip = strip_of(&new, &default_setup(), Waits::Nothing);

        let mut expected: Vec<(BuiltInStep, Mark)> = BuiltInStep::ALL
            .into_iter()
            .map(|step| (step, Mark::Next))
            .collect();
        expected[0].1 = Mark::Done;
        expected[4].1 = Mark::Skipped;
        expected[10].1 = Mark::Skipped;
        // Start and Merge will ask the user (Ruling R46).
        expected[2].1 = Mark::Asks;
        expected[13].1 = Mark::Asks;
        assert_eq!(pairs(&strip), expected);
        assert_eq!(strip.current, None);
    }

    #[test]
    fn an_item_in_checks_has_the_steps_before_done() {
        let item = planned(at_step(FlowStep::Checks, Design::Needed));

        let strip = strip_of(&item, &full_setup(), Waits::Nothing);

        let marks: Vec<Mark> = strip.marks.iter().map(|mark| mark.mark).collect();
        assert_eq!(
            marks,
            [
                [Mark::Done; 8].as_slice(),
                &[Mark::Current, Mark::Next],
                // Manual QA and Merge will ask the user (Ruling R46).
                &[
                    Mark::Asks,
                    Mark::Next,
                    Mark::Next,
                    Mark::Asks,
                    Mark::Next,
                    Mark::Next
                ],
            ]
            .concat()
        );
        assert_eq!(
            strip.current,
            Some(CurrentStep {
                step: BuiltInStep::Checks,
                agent: Some("gh-15".to_owned()),
                model: Some("sonnet/high".to_owned()),
                above_limit: false,
                machine: Some("local".to_owned()),
                since: at(ENTERED),
            })
        );
        assert_eq!(
            serde_json::to_value(&strip).unwrap()["marks"][8],
            json!({"key": "checks", "number": "8", "mark": "current"})
        );
    }

    /// Ruling R46 (boards 5.14, 5.8): a coming step that will ask the user (its verdict
    /// "asks you") is `asks`, gold and still in the HUD; one that runs by itself stays `next`.
    #[test]
    fn a_coming_step_that_will_ask_you_is_asks() {
        let item = planned(at_step(FlowStep::Checks, Design::Needed));

        let strip = strip_of(&item, &full_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Qa), Mark::Asks);
        assert_eq!(mark_of(&strip, BuiltInStep::Merge), Mark::Asks);
        assert_eq!(mark_of(&strip, BuiltInStep::Publish), Mark::Next);
        assert_eq!(
            serde_json::to_value(&strip).unwrap()["marks"][10]["mark"],
            json!("asks")
        );
    }

    /// Ruling R46 on step 3: Start is `asks` only where the start asks the user: an Item of a
    /// batch (its start card) or a loose Item held for the user's Yes. A loose Item under "Start
    /// after rating" starts once rated with no card, so its Start is `next`.
    #[test]
    fn start_asks_only_where_a_start_card_will_ask() {
        let mut loose = item("acme/demo", 15, "todo");
        loose.batch = None;
        loose.held_for_yes = false;
        let strip = strip_of(&loose, &default_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Start), Mark::Next);

        let mut held = loose.clone();
        held.held_for_yes = true;
        let strip = strip_of(&held, &default_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Start), Mark::Asks);

        let mut batched = loose;
        batched.batch = Some(serde_json::from_value(json!("b2")).unwrap());
        let strip = strip_of(&batched, &default_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Start), Mark::Asks);
    }

    /// The design check off, the rating's design none, no plan made, no dev server: each
    /// step that does not run is skipped, before the Item's step and after it.
    #[test]
    fn no_design_and_no_plan_are_skipped() {
        let item = at_step(FlowStep::Implement, Design::None);

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Design), Mark::Skipped);
        assert_eq!(mark_of(&strip, BuiltInStep::Plan), Mark::Skipped);
        assert_eq!(mark_of(&strip, BuiltInStep::Workspace), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Implement), Mark::Current);
        assert_eq!(mark_of(&strip, BuiltInStep::Review), Mark::Next);
        assert_eq!(mark_of(&strip, BuiltInStep::Qa), Mark::Skipped);
        // A design needed but the Setup's check off: the design step does not run.
        let needed = at_step(FlowStep::Implement, Design::Needed);
        assert_eq!(
            mark_of(
                &strip_of(&needed, &default_setup(), Waits::Nothing),
                BuiltInStep::Design
            ),
            Mark::Skipped
        );
        // No reviewer set: the Review step does not run.
        let no_reviewers = (
            setup_with(json!({})),
            flow_with(json!({"review": {"reviewers": [], "blocksOn": [], "fixRounds": 2}})),
        );
        assert_eq!(
            mark_of(
                &strip_of(&item, &no_reviewers, Waits::Nothing),
                BuiltInStep::Review
            ),
            Mark::Skipped
        );
    }

    /// The engine plans before the claim (the claim goes with the Worker's first start): an
    /// Item at its claim is past its plan, an Item at its plan not yet claimed.
    #[test]
    fn the_plan_comes_before_the_claim() {
        let claiming = at_step(FlowStep::Claim, Design::None);
        let strip = strip_of(&claiming, &default_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Plan), Mark::Skipped);
        assert_eq!(mark_of(&strip, BuiltInStep::Claim), Mark::Current);

        let planned_then_claiming = planned(at_step(FlowStep::Claim, Design::None));
        let strip = strip_of(&planned_then_claiming, &default_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Plan), Mark::Done);
    }

    #[test]
    fn a_plan_card_waiting_makes_plan_yours() {
        let item = planned(at_step(FlowStep::Plan, Design::None));

        let strip = strip_of(&item, &default_setup(), Waits::OnTheStep);

        assert_eq!(mark_of(&strip, BuiltInStep::Start), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Plan), Mark::Yours);
        assert_eq!(mark_of(&strip, BuiltInStep::Claim), Mark::Next);
        assert_eq!(strip.current.unwrap().step, BuiltInStep::Plan);
    }

    #[test]
    fn a_blocked_check_is_failed() {
        let mut item = at_step(FlowStep::Checks, Design::None);
        item.class = Class::Blocked;
        item.worker.as_mut().unwrap().state = WorkerState::Failed;

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Checks), Mark::Failed);
        assert_eq!(mark_of(&strip, BuiltInStep::Implement), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Publish), Mark::Next);
    }

    /// Issue #30: a blocked Item whose review round only waits for a place in its batch (the
    /// `Held::Batch` line) starts by itself: its step is current, not failed.
    #[test]
    fn a_blocked_step_that_only_waits_for_room_is_current() {
        let mut item = at_step(FlowStep::Review, Design::None);
        item.class = Class::Blocked;
        item.worker.as_mut().unwrap().state = WorkerState::Failed;
        item.next = Some("waits: My batch runs 2 agents at once".to_owned());

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Review), Mark::Current);
    }

    /// Issue #30: an unrated board Item that waits on another person's work is no failed
    /// rating: the rating is next.
    #[test]
    fn an_unrated_item_that_waits_on_a_person_has_no_failed_rating() {
        let mut item = item("acme/demo", 12, "blocked");
        item.next = Some("waits on @reviewer-a: In Review, and its open work is theirs".to_owned());

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Rate), Mark::Next);
    }

    /// A blocked Item that asks the user (the "Stronger model?" card) waits on the user: the
    /// user acts, so the mark is theirs.
    #[test]
    fn a_question_on_a_blocked_step_is_yours() {
        let mut item = at_step(FlowStep::Checks, Design::None);
        item.class = Class::Blocked;

        let strip = strip_of(&item, &default_setup(), Waits::OnTheStep);

        assert_eq!(mark_of(&strip, BuiltInStep::Checks), Mark::Yours);
    }

    /// A fix round is the step whose round it is: the newest round's cause on a PR, a Check's
    /// at the Checks, any other's (a PR review's, a conflict's, the design check's) in the
    /// follow (Ruling R7: today's review round is a GitHub review, step 12); a round before the
    /// PR is a Check's.
    #[test]
    fn a_fix_round_is_its_causes_step() {
        let mut item = at_step(FlowStep::FixRound, Design::None);
        let mut pr = Pr::opened(31);
        crate::domain::fix_round::add_round(&mut pr, RoundCause::Checks, None, &at(ENTERED));
        item.pr = Some(pr);

        let strip = strip_of(&item, &full_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Checks), Mark::Current);
        assert_eq!(mark_of(&strip, BuiltInStep::Qa), Mark::Asks);

        let mut reviewed = item.clone();
        crate::domain::fix_round::add_round(
            reviewed.pr.as_mut().unwrap(),
            RoundCause::Review,
            Some("reviewer-a".to_owned()),
            &at(ENTERED),
        );
        let strip = strip_of(&reviewed, &full_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Follow), Mark::Current);
        assert_eq!(mark_of(&strip, BuiltInStep::Publish), Mark::Done);
        assert_eq!(strip.current.unwrap().step, BuiltInStep::Follow);

        let mut conflict = item.clone();
        crate::domain::fix_round::add_round(
            conflict.pr.as_mut().unwrap(),
            RoundCause::Conflict,
            None,
            &at(ENTERED),
        );
        let strip = strip_of(&conflict, &full_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Follow), Mark::Current);

        let mut before_the_pr = reviewed;
        before_the_pr.pr = None;
        let strip = strip_of(&before_the_pr, &full_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Checks), Mark::Current);
    }

    /// Ruling R7 (P2 Task 7): a round of the Review step is at step 9, before the PR (its newest
    /// round line is a review round's) and on it (`RoundCause::Reviewer`).
    #[test]
    fn a_reviewers_round_is_the_review_step() {
        let mut item = at_step(FlowStep::FixRound, Design::None);
        item.add_line(&at(ENTERED), "check failed: npm test (round 1)".to_owned());
        item.add_line(&at(ENTERED), crate::domain::review::round_line(1));

        let strip = strip_of(&item, &full_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Review), Mark::Current);
        assert_eq!(mark_of(&strip, BuiltInStep::Checks), Mark::Done);
        let mut on_the_pr = item.clone();
        let mut pr = Pr::opened(31);
        crate::domain::fix_round::add_round(
            &mut pr,
            RoundCause::Reviewer,
            Some("claude".to_owned()),
            &at(ENTERED),
        );
        on_the_pr.pr = Some(pr);
        let strip = strip_of(&on_the_pr, &full_setup(), Waits::Nothing);
        assert_eq!(strip.current.unwrap().step, BuiltInStep::Review);
        // A check's fail after the review round: the Checks' round again.
        item.add_line(&at(ENTERED), "check failed: npm test (round 1)".to_owned());
        let strip = strip_of(&item, &full_setup(), Waits::Nothing);
        assert_eq!(mark_of(&strip, BuiltInStep::Checks), Mark::Current);
    }

    /// Ruling R8 (P2 Task 7): once its review ran with no reviewer (none set, the write guard,
    /// every one left out), the Review step reads skipped; so does a Setup whose only reviewer
    /// is a PR bot (it acts in the follow).
    #[test]
    fn a_review_with_no_reviewer_is_skipped() {
        use crate::domain::review::{ReviewRecord, ReviewStatus};
        let mut item = at_step(FlowStep::Publish, Design::None);
        assert_eq!(
            mark_of(
                &strip_of(&item, &full_setup(), Waits::Nothing),
                BuiltInStep::Review
            ),
            Mark::Done
        );
        item.review = Some(ReviewRecord {
            sha: "3f9a2c1".to_owned(),
            status: ReviewStatus::Held,
            findings: Vec::new(),
            ran: Vec::new(),
            not_run: Vec::new(),
        });
        assert_eq!(
            mark_of(
                &strip_of(&item, &full_setup(), Waits::Nothing),
                BuiltInStep::Review
            ),
            Mark::Skipped
        );
        let bot_only = (
            full_setup().0,
            flow_with(json!({"design": {"check": true, "system": "acme-ui"},
                "review": {"reviewers": [{"kind": "prBot", "bot": "copilot"}],
                    "blocksOn": [], "fixRounds": 2}})),
        );
        item.review = None;
        assert_eq!(
            mark_of(
                &strip_of(&item, &bot_only, Waits::Nothing),
                BuiltInStep::Review
            ),
            Mark::Skipped
        );
    }

    /// A rated Item whose start waits on the usage window card ("Start #15 on … anyway?",
    /// spec §8.7) waits at its start, step 3: its rating is done.
    #[test]
    fn a_usage_card_before_the_start_is_the_starts() {
        let mut held = rated(item("acme/demo", 15, "todo"), "c2/high", "standard", None);
        held.rating.as_mut().unwrap().design = Design::None;
        // An Item of a batch: its start card asks its start.
        held.batch = Some(serde_json::from_value(json!("b2")).unwrap());

        let strip = strip_of(&held, &default_setup(), Waits::ForTheStart);

        assert_eq!(mark_of(&strip, BuiltInStep::Rate), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Start), Mark::Yours);
        assert_eq!(mark_of(&strip, BuiltInStep::Claim), Mark::Next);
        // A rating's own Question still waits at the rating.
        let strip = strip_of(&held, &default_setup(), Waits::OnTheStep);
        assert_eq!(mark_of(&strip, BuiltInStep::Rate), Mark::Yours);
        // The start comes and will ask the user (Ruling R46).
        assert_eq!(mark_of(&strip, BuiltInStep::Start), Mark::Asks);
    }

    #[test]
    fn merge_asked_is_yours() {
        let mut item = at_step(FlowStep::Merge, Design::None);
        item.class = Class::InReview;
        item.worker.as_mut().unwrap().state = WorkerState::Done;

        let strip = strip_of(&item, &default_setup(), Waits::OnTheStep);

        assert_eq!(mark_of(&strip, BuiltInStep::Follow), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Merge), Mark::Yours);
        assert_eq!(mark_of(&strip, BuiltInStep::AfterMerge), Mark::Next);
    }

    /// The clean up's end clears the step of a `done` Item: its flow is over, every step that
    /// ran is done, and no box shows.
    #[test]
    fn an_ended_item_is_all_done_but_the_skipped() {
        let mut item = at_step(FlowStep::CleanUp, Design::None);
        item.class = Class::Done;
        enter_step(&mut item, None, &at(ENTERED));

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::CleanUp), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Merge), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::Plan), Mark::Skipped);
        assert_eq!(strip.current, None);
    }

    /// The cherry-pick Worker after the merge (3A-U1) runs the checks and the publish of its
    /// own PR: all of it is step 14, after the merge.
    #[test]
    fn a_cherry_pick_is_after_the_merge() {
        let mut item = at_step(FlowStep::Checks, Design::None);
        item.class = Class::CherryPick;
        item.cherry_pick_of = Some(31);

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(mark_of(&strip, BuiltInStep::Merge), Mark::Done);
        assert_eq!(mark_of(&strip, BuiltInStep::AfterMerge), Mark::Current);
    }

    #[test]
    fn entering_the_same_step_keeps_its_time() {
        let mut item = at_step(FlowStep::Qa, Design::None);

        enter_step(
            &mut item,
            Some(FlowStep::Qa),
            &at("2026-11-19T10:00:00.000Z"),
        );
        assert_eq!(item.step_at, Some(at(ENTERED)));

        enter_step(
            &mut item,
            Some(FlowStep::Publish),
            &at("2026-11-19T10:00:00.000Z"),
        );
        assert_eq!(
            (item.step, item.step_at.clone()),
            (
                Some(FlowStep::Publish),
                Some(at("2026-11-19T10:00:00.000Z"))
            )
        );

        enter_step(&mut item, None, &at("2026-11-19T10:05:00.000Z"));
        assert_eq!((item.step, item.step_at), (None, None));
    }

    #[test]
    fn the_carry_keeps_the_step_and_its_time() {
        let was = at_step(FlowStep::Follow, Design::None);
        let mut fresh = item("acme/demo", 15, "in-review");

        keep_step(&mut fresh, &was);

        assert_eq!(
            (fresh.step, fresh.step_at),
            (Some(FlowStep::Follow), Some(at(ENTERED)))
        );
    }

    /// An Item stored with a step and before `stepAt` shows its box from its newest history
    /// line, never no time.
    #[test]
    fn a_step_stored_without_its_time_shows_the_newest_line() {
        let mut item = at_step(FlowStep::Implement, Design::None);
        item.step_at = None;
        item.history.insert(1_793_534_400_000, "started".to_owned());

        let strip = strip_of(&item, &default_setup(), Waits::Nothing);

        assert_eq!(
            strip.current.unwrap().since,
            crate::domain::Timestamp::from_epoch_millis(1_793_534_400_000)
        );
    }

    #[test]
    fn a_question_of_the_item_waits_on_you_until_its_answer_is_taken() {
        let items = vec![("acme-demo-15", item("acme/demo", 15, "todo"))];
        let asked = state(
            items.clone(),
            vec![("q-15", question(Some("acme-demo-15")))],
        );
        let other = state(items, vec![("q-16", question(Some("acme-demo-16")))]);
        let id = item_id("acme-demo-15");

        assert_eq!(
            waits_on_you(&asked, &BTreeMap::new(), &id),
            Waits::OnTheStep
        );
        assert_eq!(waits_on_you(&other, &BTreeMap::new(), &id), Waits::Nothing);
    }

    /// The usage window card alone waits for the start; with any other Question the step
    /// waits.
    #[test]
    fn the_usage_window_card_waits_for_the_start() {
        let mut card: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-confirm-usage.json"
        ))
        .unwrap();
        card["item"] = json!("acme-demo-15");
        let card: crate::domain::Question = serde_json::from_value(card).unwrap();
        let items = vec![("acme-demo-15", item("acme/demo", 15, "todo"))];
        let usage = state(items.clone(), vec![("usage-acme-demo-15-1", card.clone())]);
        let both = state(
            items,
            vec![
                ("usage-acme-demo-15-1", card),
                ("q-15", question(Some("acme-demo-15"))),
            ],
        );
        let id = item_id("acme-demo-15");

        assert_eq!(
            waits_on_you(&usage, &BTreeMap::new(), &id),
            Waits::ForTheStart
        );
        assert_eq!(waits_on_you(&both, &BTreeMap::new(), &id), Waits::OnTheStep);
    }

    /// The doc in `fixtures/samples/<name>.json`.
    fn sample<T: serde::de::DeserializeOwned>(name: &str) -> T {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/samples")
            .join(format!("{name}.json"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// A Question closes with its reply, as the HUD reads it (`closes` in
    /// `ui/src/model/question.ts`): an approval of a permission, taken or still waiting for its
    /// relay, and a dismiss, as well as an answer. Found by the P2 end-to-end spec: an answered
    /// PERMISSION card left the Item's step `yours`.
    #[test]
    fn an_approved_permission_waits_on_you_no_more() {
        let items = vec![("acme-demo-102", item("acme/demo", 102, "todo"))];
        let asked = state(
            items,
            vec![("acme-demo-102-1", sample("question-permission"))],
        );
        let id = item_id("acme-demo-102");
        let approval: crate::domain::InboxDoc = sample("inbox-approval");
        let mut taken = approval.clone();
        taken.take(&at(ENTERED), None);
        let inbox = |doc| {
            BTreeMap::from([(
                crate::domain::InboxId::new("1793534400100-approval-a").unwrap(),
                doc,
            )])
        };

        assert_eq!(
            waits_on_you(&asked, &BTreeMap::new(), &id),
            Waits::OnTheStep
        );
        assert_eq!(waits_on_you(&asked, &inbox(approval), &id), Waits::Nothing);
        assert_eq!(waits_on_you(&asked, &inbox(taken), &id), Waits::Nothing);
        let mut dismiss: serde_json::Value = sample("inbox-dismiss");
        dismiss["question"] = json!("acme-demo-102-1");
        dismiss["questionAskedAt"] = json!("2026-10-28T09:31:00Z");
        let dismiss = serde_json::from_value(dismiss).unwrap();
        assert_eq!(waits_on_you(&asked, &inbox(dismiss), &id), Waits::Nothing);
    }

    /// Board 5.8, Task 17's review I1: a Quick task from Describe (a request Item, no issue) at
    /// step 7 on the built-in `quick-task` flow. Its sixteen marks are the golden
    /// `fixtures/strip-quick-task.json`, which the HUD's test and parity spec read.
    #[test]
    fn a_quick_task_at_implement_has_board_5_8s_marks() {
        use crate::domain::FlowId;
        use crate::domain::flow::resolve;
        let mut item = at_step(FlowStep::Implement, Design::None);
        item.n = crate::domain::ItemNumber::Text("req-1".to_owned());
        item.flow = Some(FlowId::quick_task());
        let quick = resolve(&FlowId::quick_task(), &[]).unwrap();

        let strip = strip_of(&item, &(setup_with(json!({})), quick), Waits::Nothing);

        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/strip-quick-task.json")).unwrap();
        assert_eq!(serde_json::to_value(&strip.marks).unwrap(), golden["marks"]);
        assert_eq!(strip.marks.len(), 16);
    }

    /// The step record has one setter (user-flow P2 Task 2): no rule of the domain writes
    /// `Item::step` or `Item::step_at` but through [`enter_step`] and [`keep_step`].
    #[test]
    fn only_enter_step_sets_the_step() {
        let writes = [
            ".step = ",
            ".step_at = ",
            "step_at.clone_from(",
            ".step.take()",
        ];
        let mut found = Vec::new();
        for (file, text) in domain_rule_texts() {
            if file == "step_strip.rs" {
                continue;
            }
            for (n, line) in text.lines().enumerate() {
                // `Route::step` (routing.rs) is the route's own cell, not the Item's step.
                let item_write = writes
                    .iter()
                    .any(|write| line.contains(write) && !line.contains("self.step"));
                if item_write {
                    found.push(format!("{file}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }
}
