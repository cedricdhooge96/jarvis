//! The plan reviewer's call (spec §4, Task 8), as `work/qa.rs` runs the QA author: for a work
//! plan the planner wrote ([`Work::ReviewPlan`]), one read-only `claude -p` in the planner's
//! worktree, pinned at the default branch's commit the planner read (issue #91,
//! `work::plan_base::pinned`: never the user's checkout), on the Item's machine, with that
//! commit, the issue read again from GitHub (a request Item's text instead), the user's taken
//! answers and the plan, all on stdin. The call, the prompt, the schema and the parse are
//! `domain::plan_review`'s; this module makes the calls and sends what they came to, as one
//! [`WorkOutcome::PlanReviewed`].
//!
//! Two tries: the second runs after any failure, a stop at the cost cap included (unlike a
//! rating's, spec §4), with the first one's reason appended. Two failures are `Err(reason)`,
//! which the rules turn into the doubt card. A helper that goes during a call is no try: the
//! same try runs again once the host is back, at most [`HOST_LOSSES`] times. From 60 % of the
//! week a call asked on `c4` runs on `c3` (`routing::call_for_window`), its routing line
//! ([`WorkOutcome::WindowLowered`]) sent before the verdict.
//!
//! [`Work::ReviewPlan`]: crate::domain::Work::ReviewPlan

use std::sync::{Arc, PoisonError};

use serde_json::Value;

use super::plan_base::{Pinned, pinned};
use super::queue::Rater;
use super::rate::{PrintCall, PrintFailure, duration_words, fence_id, run_print};
use crate::domain::cli_agent::seen_after;
use crate::domain::flow_step::BuiltInStep;

use crate::domain::flow::StepSettings;
use crate::domain::plan_review::{
    PLAN_REVIEW_TIMEOUT, PlanVerdict, REVIEW_COST_CAP_STOP, ReviewInput, parse_verdict,
    plan_review_prompt, review_call,
};

use crate::domain::routing::{self, Bounds, Tier};
use crate::domain::worker::{TakenAnswer, WorkerName};
use crate::domain::{
    AgentResult, CallKind, HostName, IssueKey, ItemId, ItemNumber, RepoName, TextHash, WorkOutcome,
    rating_fields,
};
use crate::github::read_rating_facts;
use crate::host::RatingHost;

/// How many tries the reviewer has: the first, and one with the first one's reason.
const TRIES: usize = 2;

/// How often the host may go during one try before it counts as failed.
const HOST_LOSSES: usize = 3;

/// One reviewer call, as the actor builds it from the store ([`Work::ReviewPlan`] with the
/// Item's plan as the store holds it).
///
/// [`Work::ReviewPlan`]: crate::domain::Work::ReviewPlan
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanReviewOrder {
    /// The Item.
    pub item: ItemId,
    /// Its batch, whose board's project fields the issue's read takes; none for loose work.
    pub batch: Option<crate::domain::BatchId>,
    /// Its repository: the host of its clone runs the call.
    pub repo: RepoName,
    /// Its number (`req-<k>` for a request Item).
    pub n: ItemNumber,
    /// The issue to read again; none for a request-born Item.
    pub issue: Option<IssueKey>,
    /// A request-born Item's text.
    pub request: Option<String>,
    /// The user's taken answers to the Item's rating Questions.
    pub answers: Vec<TakenAnswer>,
    /// The plan.
    pub plan: String,
    /// Its round (`plan.reviewing`).
    pub round: u8,
    /// The hash of [`PlanReviewOrder::plan`]: the verdict is for this text alone.
    pub hash: TextHash,
    /// The cell the planner ran on; none when no planner is known (a new Run's).
    pub planner: Option<Tier>,
    /// The repository's floor and ceiling (`repo_settings::bounds_of`): the call runs within
    /// them (issue #108).
    pub bounds: Bounds,
    /// Step 5's settings: its plan reviewer's full prompt (D15).
    pub step: StepSettings,
    /// The planner's name: the reviewer runs in its worktree (issue #91).
    pub planner_name: WorkerName,
    /// The Item's machine (`Item::machine`, the planner's): none, the first that holds the
    /// clone.
    pub host: Option<HostName>,
}

/// A reviewer call in flight: one per Item, round and text at a time; a second order of the
/// same is the same call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reviewing {
    item: ItemId,
    round: u8,
    hash: TextHash,
}

impl Reviewing {
    /// The call `order` makes.
    pub(super) fn of(order: &PlanReviewOrder) -> Self {
        Self {
            item: order.item.clone(),
            round: order.round,
            hash: order.hash.clone(),
        }
    }

    /// The outcome of a call that ended without one (it panicked): a failure, which asks the
    /// user.
    pub(super) fn stopped(self) -> WorkOutcome {
        WorkOutcome::PlanReviewed {
            item: self.item,
            round: self.round,
            hash: self.hash,
            outcome: Err("the reviewer stopped".to_owned()),
        }
    }
}

/// Runs the reviewer for `order` (see the module's doc): one [`WorkOutcome::PlanReviewed`], and
/// before it the routing line of a `c4` call lowered and the `workspace.usage` its last call's
/// stream carried.
pub(super) async fn review(
    rater: Arc<Rater>,
    order: PlanReviewOrder,
) -> (WorkOutcome, Vec<WorkOutcome>) {
    let reading = rater
        .reading
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let (call, lowered) =
        routing::call_for_window(review_call(order.planner, &order.bounds), reading.as_ref());
    let mut before: Vec<WorkOutcome> = lowered
        .map(|(from, to)| WorkOutcome::WindowLowered {
            item: order.item.clone(),
            from,
            to,
        })
        .into_iter()
        .collect();
    let read = match facts_of(&rater, &order).await {
        Ok(facts) => pinned(
            &rater.hosts,
            &rater.github,
            (&order.repo, order.host.as_ref()),
            &order.planner_name,
        )
        .await
        .map(|pinned| (facts, pinned)),
        Err(reason) => Err(reason),
    };
    let (outcome, agent) = match read {
        Ok((facts, pinned)) => ask(&rater, &order, (facts.as_deref(), &pinned), call).await,
        Err(reason) => (Err(reason), None),
    };
    if let Err(reason) = &outcome {
        tracing::info!(item = %order.item, reason, "the plan reviewer failed");
    }
    before.extend(agent);
    let outcome = WorkOutcome::PlanReviewed {
        item: order.item,
        round: order.round,
        hash: order.hash,
        outcome,
    };
    (outcome, before)
}

/// The issue as the reviewer reads it: the rating's facts read again under the GraphQL budget
/// (one JSON line); none for a request-born Item (its text is the order's).
async fn facts_of(rater: &Rater, order: &PlanReviewOrder) -> Result<Option<String>, String> {
    let Some(key) = &order.issue else {
        return Ok(None);
    };
    let project = rater.project_of(order.batch.as_ref());
    let fields = rating_fields(
        &rater.setup_of(&key.repo),
        &rater.flow(&key.repo, &order.item),
    );
    // A read that fails gets the same second try as the call.
    let mut failed = String::new();
    for _ in 0..TRIES {
        let read = super::patiently(&rater.github, None, || {
            read_rating_facts(
                &rater.github,
                key,
                &fields,
                project.as_deref(),
                CallKind::UserRead,
            )
        })
        .await;
        match read {
            // The same bounded facts as the planner's and the Worker's (issue #33).
            Ok(facts) => return Ok(Some(crate::domain::issue_facts::prompt_facts(&facts))),
            Err(reason) => {
                tracing::info!(item = %order.item, reason, "the plan reviewer's issue read failed");
                failed = reason;
            }
        }
    }
    Err(failed)
}

/// The reviewer's tries in the planner's worktree `pinned`, on its machine, waited for while it
/// is down; beside what they came to, the `workspace.usage` of the last call whose stream
/// carried the windows.
async fn ask(
    rater: &Rater,
    order: &PlanReviewOrder,
    (facts, pinned): (Option<&str>, &Pinned),
    call: crate::domain::AgentCall,
) -> (Result<PlanVerdict, String>, Option<WorkOutcome>) {
    let mut refused: Option<String> = None;
    let mut seen = None;
    let mut hosts = rater.hosts.clone();
    for _ in 0..TRIES {
        let mut losses = 0;
        let reason = loop {
            // The machine of the pinned worktree (issue #91), the planner's.
            let (client, tools) = match hosts.rating_host_on(&order.repo, Some(&pinned.host)) {
                RatingHost::Ready { client, tools, .. } => (client, tools),
                RatingHost::Down { .. } => {
                    if hosts.changed().await {
                        continue;
                    }
                    return (Err("the hosts stopped".to_owned()), seen);
                }
                RatingHost::Unfit { reason, .. } => return (Err(reason), seen),
                RatingHost::NoClone => return (Err("no host holds a clone".to_owned()), seen),
            };
            let fence = match fence_id() {
                Ok(fence) => fence,
                Err(reason) => return (Err(reason), seen),
            };
            let prompt = plan_review_prompt(&ReviewInput {
                n: &order.n,
                repo: order.repo.as_str(),
                facts,
                request: order.request.as_deref(),
                answers: &order.answers,
                plan: &order.plan,
                fence: &fence,
                step: &order.step,
                refused: refused.as_deref(),
                base: &pinned.base,
            });
            let print = PrintCall {
                cwd: pinned.worktree.clone(),
                call: call.clone(),
                tools: *tools,
                prompt,
                timeout: PLAN_REVIEW_TIMEOUT,
                lock: None,
                spent_on: Some((order.item.clone(), BuiltInStep::Plan)),
            };
            let (read, agent) = run_print(&client, &print).await;
            // Every arm: a stream cut short keeps the windows that arrived.
            seen = seen_after(agent, seen);
            match read {
                // Paid, but tried once more (spec §4): no plan reaches a Worker unchecked.
                Ok(result) if result.stopped_at_cost_cap() => {
                    tracing::info!(item = %order.item, cost_usd = result.cost_usd, "the plan reviewer stopped at its cost cap");
                    break REVIEW_COST_CAP_STOP.to_owned();
                }
                Ok(result) => match verdict_of(&order.item, result) {
                    Ok(verdict) => return (Ok(verdict), seen),
                    Err(reason) => break reason,
                },
                Err(PrintFailure::Refused(reason)) => break reason,
                Err(PrintFailure::TimedOut) => {
                    break format!(
                        "the reviewer ran past its {} timeout",
                        duration_words(PLAN_REVIEW_TIMEOUT)
                    );
                }
                Err(PrintFailure::HostLost) => {
                    losses += 1;
                    if losses == HOST_LOSSES {
                        break format!("the host was lost {HOST_LOSSES} times during the reviewer");
                    }
                    tracing::info!(item = %order.item, losses, "the host went during the plan reviewer: it runs again");
                }
            }
        };
        tracing::info!(item = %order.item, reason, "a plan reviewer try failed");
        refused = Some(reason);
    }
    (Err(refused.unwrap_or_default()), seen)
}

/// The reviewer's verdict in `result`, logged with its cost as a rating's is; or why there is
/// none: `is_error`, no `structured_output`, or an object `parse_verdict` refuses.
fn verdict_of(item: &ItemId, result: AgentResult) -> Result<PlanVerdict, String> {
    // Outside the macro: `tracing` has a `Value` of its own.
    let usage = result.usage.clone().unwrap_or(Value::Null);
    tracing::info!(
        %item,
        cost_usd = result.cost_usd,
        %usage,
        is_error = result.is_error,
        "a plan reviewer call ended"
    );
    if result.is_error {
        return Err(format!(
            "claude reported an error: {}",
            result.text.unwrap_or_default()
        ));
    }
    let object = result
        .structured
        .ok_or_else(|| "the result has no structured_output".to_owned())?;
    parse_verdict(&object)
}
