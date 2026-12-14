//! The deep review's run ([`Work::DeepReview`], the Review desk, Task 17b; its rules are
//! `domain::deep_review`'s): a review item's PR at the head the user pressed on, in a worktree
//! of its own, read by the reviewers the domain named, and, only on a head that may run code,
//! the install and the Checks there. It sends one [`WorkOutcome::DeepReviewed`] for every end.
//!
//! 1. The fetch of the PR's head and its base into the clone on the order's machine, under the
//!    clone's fetch lock, and the check that the fetched head is the order's: a push since the
//!    press stops the run with [`HEAD_MOVED`] (the quick read's fetch, `quick_read`). From that
//!    fetch, the lines of the PR's diff a draft's thread may name (`quick_read::diff_lines_at`,
//!    the diff options pinned, `pr_ref::hunks_argv`); a read that fails sends no thread later,
//!    and fails nothing now.
//! 2. The worktree `gh-<n>-deep` at that oid, its branch `worktree-gh-<n>-deep`
//!    (`plan_base::for_review`): for a head in the repository itself made, or, for "Deep review
//!    again", moved there with what an earlier run left untracked removed; for a head that runs
//!    no code made afresh with no filter driver and no symlink, so the fork's `.gitattributes`
//!    runs no program of the user's and a link cannot lead a reviewer to the user's files. A
//!    deep review never writes in it, so nothing of the user's is dropped.
//! 3. The reviewers, one model place for them all, through the Review step's run with the PR's
//!    base (`review::run_review`, every call under the session lock). A reviewer that did not
//!    run fails the deep review: a draft without its findings would read as a review it never
//!    made.
//! 4. Only when the order `runs_code`: the install and the Checks (`checks::run_checks`, under the
//!    session lock) in a build place, the Parts read against the PR's base. A fork's head, or one
//!    whose fork state was not read, runs none of them; the domain's order names only the Claude
//!    reviewer there, whose `-p` call loads no settings file, no MCP server and no hook of the
//!    worktree and has read-only tools (`CliAgent::argv`, `ToolPolicy::read_only`).
//!
//! The machine is the executor's choice, made with the rules' own rule before the run
//! (`Places::tied_clone`); this module runs on the one it is given, and every wait for it while
//! it is down ends at the one deadline the executor set for the whole run. After each place it checks that the
//! state still wants it ([`StillWanted`]): one no longer wanted ends [`stopped`] with no call.
//!
//! [`Work::DeepReview`]: crate::domain::Work::DeepReview

use std::future::Future;

use super::checks::{self, ChecksOrder};
use super::plan_base;
use super::quick_read::{self, FetchLocks, Fetched, StillWanted};
use super::review::{self, ReviewOrder};
use crate::domain::checks::ChecksResult;
use crate::domain::deep_review::{DeepChecks, DeepRun, DiffLines};
use crate::domain::flow::StepSettings;
use crate::domain::repo_setup::{MachineTie, ResolvedSetup};
use crate::domain::review::{ReviewSubject, ReviewerRun, ReviewerSpec, merge};
use crate::domain::routing::{Bounds, UsageReading};
use crate::domain::worker::WorkerName;
use crate::domain::{HostName, ItemId, RepoName, WorkOutcome};
use crate::host::HostTokens;

/// The reason of a run whose PR was pushed between the press and the fetch.
pub const HEAD_MOVED: &str = "head moved: the PR was pushed after the press, nothing was reviewed";

/// How often the host may go during the fetch before the run fails.
const HOST_LOSSES: usize = 3;

/// One deep review, as the actor builds it from [`Work::DeepReview`] and the store.
///
/// [`Work::DeepReview`]: crate::domain::Work::DeepReview
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepReviewOrder {
    /// The review item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// Its PR's number.
    pub n: u32,
    /// The full oid of the head the user pressed on.
    pub head: String,
    /// The branch the PR merges into.
    pub base: String,
    /// The worktree's name, `gh-<n>-deep`.
    pub worker: WorkerName,
    /// The repository's Tie: the executor picks the machine of it that holds the clone.
    pub tie: MachineTie,
    /// The reviewers the domain named, in order: run exactly these.
    pub reviewers: Vec<ReviewerSpec>,
    /// Whether the head may run code: the install and the Checks.
    pub runs_code: bool,
    /// The PR's title.
    pub title: String,
    /// The Feature flow's step 9: its full prompt and "Your instructions".
    pub step: StepSettings,
    /// The repository's floor and ceiling.
    pub bounds: Bounds,
    /// The repository's Setup: its install, Checks and Parts.
    pub setup: ResolvedSetup,
}

/// Where a run takes its places on its machine: the executor's gates (its room first, for a
/// build), a test's own.
pub trait DeepPlaces: Send + Sync {
    /// What holds a place until it drops.
    type Place: Send;

    /// A model place on `host`: the reviewers' calls run in it.
    fn model(&self, host: &HostName) -> impl Future<Output = Self::Place> + Send;

    /// A build place on `host`: the install and the Checks run in it.
    fn build(&self, host: &HostName) -> impl Future<Output = Self::Place> + Send;
}

/// Runs the deep review of `order` on `host` (see the module's doc): one
/// [`WorkOutcome::DeepReviewed`], and before it the routing line of each Claude call lowered by
/// the usage `reading` and the `workspace.usage` the last Claude call's stream carried.
pub async fn run_deep_review<P: DeepPlaces>(
    hosts: HostTokens,
    reading: Option<UsageReading>,
    (fetches, places, wanted): (FetchLocks, P, StillWanted),
    (host, until): (HostName, tokio::time::Instant),
    order: DeepReviewOrder,
) -> (WorkOutcome, Vec<WorkOutcome>) {
    let mut before = Vec::new();
    let on = On {
        fetches: &fetches,
        places: &places,
        wanted: &wanted,
        host: &host,
        until,
    };
    let Some(outcome) = run(hosts, reading, on, &order, &mut before).await else {
        tracing::info!(item = %order.item, head = order.head, "the deep review is no longer wanted: it stops");
        return (stopped(order.item, order.head), before);
    };
    match &outcome {
        Ok(run) => {
            tracing::info!(item = %order.item, head = order.head, findings = run.findings.len(), checks = ?run.checks, "the deep review ran");
        }
        Err(reason) => {
            tracing::info!(item = %order.item, head = order.head, reason, "the deep review failed");
        }
    }
    let outcome = WorkOutcome::DeepReviewed {
        item: order.item,
        head: order.head,
        outcome,
    };
    (outcome, before)
}

/// The outcome of a run that ended without one (it panicked, or the executor cut it).
#[must_use]
pub fn stopped(item: ItemId, head: String) -> WorkOutcome {
    WorkOutcome::DeepReviewed {
        item,
        head,
        outcome: Err("the deep review stopped".to_owned()),
    }
}

/// What a run runs on: the clones' fetch locks, its places, whether the state still wants it,
/// and its machine.
struct On<'a, P> {
    fetches: &'a FetchLocks,
    places: &'a P,
    wanted: &'a StillWanted,
    host: &'a HostName,
    /// When every wait for the host ends: one bound over the whole run, not one per wait.
    until: tokio::time::Instant,
}

/// The run; none when the state stopped wanting it before a place's work: a place can be long
/// in coming, and the item may end or its deep review fail meanwhile.
async fn run<P: DeepPlaces>(
    hosts: HostTokens,
    reading: Option<UsageReading>,
    on: On<'_, P>,
    order: &DeepReviewOrder,
    before: &mut Vec<WorkOutcome>,
) -> Option<Result<DeepRun, String>> {
    let lines = match worktree(&hosts, &on, order).await {
        Ok(lines) => lines,
        Err(reason) => return Some(Err(reason)),
    };
    let (findings, reviewers) = {
        let _place = on.places.model(on.host).await;
        if !on.wanted.now() {
            return None;
        }
        match reviewed(hosts.clone(), reading, (on.host, on.until), order, before).await {
            Ok(ran) => ran,
            Err(reason) => return Some(Err(reason)),
        }
    };
    let checks = if order.runs_code {
        let _place = on.places.build(on.host).await;
        if !on.wanted.now() {
            return None;
        }
        checked(hosts, (on.host, on.until), order).await
    } else {
        DeepChecks::HeadInFork
    };
    Some(Ok(DeepRun {
        findings,
        checks,
        lines,
        machine: Some(on.host.clone()),
        reviewers,
    }))
}

/// The fetch of the PR at the order's head, then its worktree there: made afresh with no filter
/// driver and no symlink for a head that runs no code (`plan_base::for_review`). With it, the
/// lines of the PR's diff a draft's thread may name, read from that fetch; none when they did
/// not read, which sends no thread rather than fail the deep review.
async fn worktree<P>(
    hosts: &HostTokens,
    on: &On<'_, P>,
    order: &DeepReviewOrder,
) -> Result<Option<DiffLines>, String> {
    let fetched = fetch(hosts, on.fetches, (on.host, on.until), order).await?;
    let lines = quick_read::diff_lines_at(&fetched, &order.base, &order.head).await;
    let mut waiting = hosts.clone();
    let ready = checks::ready_until(&mut waiting, &order.repo, Some(on.host), on.until).await?;
    plan_base::for_review(&ready, &order.worker, &order.head, !order.runs_code)
        .await
        .map_err(|reason| format!("the worktree was not made at the head: {reason}"))?;
    Ok(lines)
}

/// The fetch of the order's PR at its head on `host`, again after each loss of the host: the
/// machine it fetched on.
async fn fetch(
    hosts: &HostTokens,
    fetches: &FetchLocks,
    (host, until): (&HostName, tokio::time::Instant),
    order: &DeepReviewOrder,
) -> Result<quick_read::Ready, String> {
    let mut hosts = hosts.clone();
    for _ in 0..HOST_LOSSES {
        let ready = quick_read::ready_on(&mut hosts, &order.repo, host, Some(until)).await?;
        let at = (order.n, order.base.as_str(), order.head.as_str());
        match quick_read::fetch_at_head(&ready, fetches, host, at).await {
            Fetched::AtHead => return Ok(ready),
            Fetched::Moved => return Err(HEAD_MOVED.to_owned()),
            Fetched::Failed(reason) => return Err(reason),
            Fetched::Lost => {
                tracing::info!(item = %order.item, "the host went during the deep review's fetch");
            }
        }
    }
    Err(format!(
        "the host was lost {HOST_LOSSES} times during the deep review's fetch"
    ))
}

/// The findings of the order's reviewers at its head, merged, and how many reviewers ran; why
/// not when one did not run.
async fn reviewed(
    hosts: HostTokens,
    reading: Option<UsageReading>,
    (host, until): (&HostName, tokio::time::Instant),
    order: &DeepReviewOrder,
    before: &mut Vec<WorkOutcome>,
) -> Result<(Vec<crate::domain::review::Finding>, u32), String> {
    let review = ReviewOrder {
        item: order.item.clone(),
        repo: order.repo.clone(),
        name: order.worker.clone(),
        sha: order.head.clone(),
        reviewers: order.reviewers.clone(),
        bounds: order.bounds.clone(),
        n: order.n.to_string(),
        title: order.title.clone(),
        done_when: None,
        plan: None,
        step: order.step.clone(),
        known: None,
        waivers: Vec::new(),
        decisions: Vec::new(),
        host: Some(host.clone()),
        base: Some(order.base.clone()),
        subject: ReviewSubject::PullRequest,
        until: Some(until),
    };
    let (outcome, lines) = review::run_review(hosts, reading, review).await;
    before.extend(lines);
    let WorkOutcome::Reviewed { result, .. } = outcome else {
        return Err("the reviewers sent no result".to_owned());
    };
    let mut found = Vec::new();
    let ran = u32::try_from(result.reviewers.len()).unwrap_or(u32::MAX);
    for run in result.reviewers {
        match run {
            ReviewerRun::Ran { name, findings } => {
                found.extend(findings.into_iter().map(|finding| (name.clone(), finding)));
            }
            ReviewerRun::NotRun(not_run) => {
                return Err(format!(
                    "reviewer {} did not run: {}",
                    not_run.name, not_run.reason
                ));
            }
        }
    }
    Ok((merge(found), ran))
}

/// The install and the Checks at the order's head on `host`, in its worktree.
async fn checked(
    hosts: HostTokens,
    (host, until): (&HostName, tokio::time::Instant),
    order: &DeepReviewOrder,
) -> DeepChecks {
    let checks = ChecksOrder {
        item: order.item.clone(),
        repo: order.repo.clone(),
        name: order.worker.clone(),
        sha: order.head.clone(),
        setup: order.setup.clone(),
        host: Some(host.clone()),
        base: Some(order.base.clone()),
        until: Some(until),
    };
    let WorkOutcome::ChecksRan { result, .. } = checks::run_checks(hosts, checks).await else {
        return DeepChecks::Failed("the checks sent no result".to_owned());
    };
    deep_checks(result)
}

/// What the Checks' `result` says on the draft.
fn deep_checks(result: ChecksResult) -> DeepChecks {
    match result {
        ChecksResult::Passed => DeepChecks::Passed,
        ChecksResult::Failed { command, code, .. } => DeepChecks::Failed(match code {
            Some(code) => format!("`{command}` exited {code}"),
            None => format!("`{command}` ended on a signal"),
        }),
        ChecksResult::Uncommitted { head, .. } => DeepChecks::Failed(format!(
            "the worktree was not at the PR's head (it was at {head})"
        )),
        ChecksResult::NotRun(reason) => DeepChecks::Failed(format!("they did not run: {reason}")),
    }
}

#[cfg(test)]
mod tests {
    use super::deep_checks;
    use crate::domain::checks::ChecksResult;
    use crate::domain::deep_review::DeepChecks;

    #[test]
    fn a_failed_check_names_its_command_and_exit() {
        let failed = ChecksResult::Failed {
            command: "npm test".to_owned(),
            code: Some(1),
            tail: "1 failing".to_owned(),
        };
        assert_eq!(
            deep_checks(failed),
            DeepChecks::Failed("`npm test` exited 1".to_owned())
        );
    }
}
