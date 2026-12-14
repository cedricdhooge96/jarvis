//! The Review step's I/O ([`Work::RunReview`], user-flow spec §6.2 step 9, P2 Task 7): on the
//! host of the repository's clone, in the Worker's worktree (`<clone>/.claude/worktrees/<name>`),
//! the diff of the agent's commit against its merge base with `origin/HEAD` (with an order's PR
//! base, a deep review's, `refs/remotes/origin/<base>` only, and no fallback; fixed `git` reads:
//! the merge base, the diff without the lock files of `review::LEFT_OUT_GLOBS`, and a
//! `--numstat` of those files, which the prompt names with their counts), then each reviewer
//! of the Setup's `review` row but the PR bots, one after another,
//! each given the prompt `review::review_prompt` fills on its stdin:
//!
//! - the Claude reviewer: one read-only `claude -p` (`review::review_call`, the plan reviewer's
//!   shape: `--tools Read,Grep,Glob`, its `--json-schema`, the plan reviewer's budget and
//!   timeout) on `review::claude_tier`, lowered from `c4` to `c3` from 60 % of the week
//!   (`routing::call_for_window`, its routing line sent before the outcome);
//! - a command reviewer: the preset's argv (`review::command_argv`, facts F3 and F4) or the
//!   typed one, through the helper's `command` frame with no shell, its stdout kept whole up to
//!   1 MiB (`OutputKeep::Whole`), at most `review::REVIEW_TIMEOUT`; its findings are the
//!   `FINDING` lines of its block (`review::parse_findings`).
//!
//! Every call and every `git` read runs under the agent's session lock (`SessionLock::env`,
//! `env_remove`: no push reaches GitHub, `gh` signed out), the Claude call's environment its own
//! read-only one with the lock's over it. A reviewer that cannot run (not found, an exit not 0,
//! no `END FINDINGS`, a timeout, an answer that does not read) is tried once more; a second
//! failure is its `NotRun`, which the rules turn into the card. A helper that goes during a call
//! is no try: the same try runs again once the host is back, at most [`HOST_LOSSES`] times. A
//! run with `known` findings runs nothing and sends them (an end at the same commit). After the
//! diff, the run reads where each finding the user dropped stands at the commit (issue #31: one
//! `git diff -U0` per waiver from its commit, `dispute::moved`; a change at its place marks it
//! changed, issue #80), the reviewers read every waiver and the user's other decisions, each
//! with its key (`review_decisions::reviewer_data`), and the outcome carries the waivers. The rules
//! are the domain's (`domain::review`, `rules`); this module sends one
//! [`WorkOutcome::Reviewed`].
//!
//! A review own step (user-flow P4 Task 5) runs the same way with its own reviewers and sends
//! one [`WorkOutcome::OwnReviewed`]; an agent step to a fresh session is one read-only `claude
//! -p` in the Worker's worktree on the step's cell, its last line `PASS` or `FAIL: <reason>`
//! (`own_step::parse_fresh`), one [`WorkOutcome::FreshAgentAnswered`].
//!
//! [`Work::RunReview`]: crate::domain::Work::RunReview

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::checks::HOST_WAIT;
use super::rate::{Git, PrintCall, PrintFailure, fence_id, git_in_env, run_print, said};
use super::workers::session_lock;
use crate::domain::HostTools;
use crate::domain::checks::same_commit;
use crate::domain::cli_agent::SessionLock;
use crate::domain::dispute::{Waiver, moved};
use crate::domain::flow::StepSettings;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::own_step::{
    FRESH_TIMEOUT, FreshInput, FreshVerdict, fresh_call, fresh_prompt, parse_fresh,
};
use crate::domain::review::{
    Finding, MAX_ANSWER_BYTES, NotRun, REVIEW_TIMEOUT, ReviewInput, ReviewResult, ReviewSubject,
    ReviewerRun, ReviewerSpec, claude_tier, command_argv, diff_pathspec, left_out_note,
    left_out_pathspec, parse_findings, parse_structured, review_call, review_prompt,
};
use crate::domain::review_decisions::{Decision, reviewer_data};
use crate::domain::routing::{self, Bounds, Tier, UsageReading};
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{AgentResult, HostName, ItemId, OwnStepId, RepoName, WorkOutcome};
use crate::host::protocol::{CommandCall, OutputKeep};
use crate::host::{HostClient, HostError, HostTokens, RatingHost};

/// How many tries a reviewer has: the first, and one more (spec: one retry).
const TRIES: usize = 2;

/// How often the host may go during one try before it counts as failed.
const HOST_LOSSES: usize = 3;

/// The most of the diff's stdout the run reads before it cuts it to the prompt's 200 KiB.
const MAX_DIFF_READ: usize = 16 * 1024 * 1024;

/// The most of a `git merge-base` read.
const MAX_BASE_BYTES: usize = 4 * 1024;

/// The most of the left-out files' `git diff --numstat` read.
const MAX_NUMSTAT_BYTES: usize = 64 * 1024;

/// One run of the Review step, as the actor builds it from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository: the host of its clone runs the reviewers.
    pub repo: RepoName,
    /// Its Worker's name: the worktree the change is in.
    pub name: WorkerName,
    /// The reviewed commit.
    pub sha: String,
    /// The reviewers the step runs (the Setup's, but the PR bots).
    pub reviewers: Vec<ReviewerSpec>,
    /// The repository's floor and ceiling (`repo_settings::bounds_of`): a Claude reviewer runs
    /// on its row's cell, else the ceiling, within them (`review::claude_tier`, issue #108).
    pub bounds: Bounds,
    /// The Item's number (`req-<k>` for a request).
    pub n: String,
    /// The issue's title (a request's text).
    pub title: String,
    /// The issue's "Done when".
    pub done_when: Option<String>,
    /// The approved Work plan's text, when the Item had one.
    pub plan: Option<String>,
    /// Step 9's settings: its full prompt and "Your instructions" (D15).
    pub step: StepSettings,
    /// The result to send without running a reviewer (an end at the same commit).
    pub known: Option<ReviewResult>,
    /// The findings the user dropped (issue #31): the run reads where each stands at `sha`.
    pub waivers: Vec<Waiver>,
    /// The user's other decisions on the Item (issue #80, `review_decisions::of_item`): the
    /// answers to its rating Questions, the plan approval and its points, the user's own
    /// answers to disputed findings. The reviewers read them with the waivers.
    pub decisions: Vec<Decision>,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
    /// The branch a PR merges into (a review item's deep review): the diff starts at the merge
    /// base with its fetched `origin/<base>` only. None: the first of [`BASES`] that reads.
    pub base: Option<String>,
    /// What the change is for: the reviewer's task line names it.
    pub subject: ReviewSubject,
    /// When the wait for the clone's host ends; none: [`HOST_WAIT`] from the run's start.
    pub until: Option<tokio::time::Instant>,
}

/// Runs the review of `order` (see the module's doc): one [`WorkOutcome::Reviewed`], and before
/// it the routing line of each Claude call lowered by the usage `reading` and the `workspace.usage`
/// the last Claude call's stream carried.
pub async fn run_review(
    hosts: HostTokens,
    reading: Option<UsageReading>,
    order: ReviewOrder,
) -> (WorkOutcome, Vec<WorkOutcome>) {
    if let Some(known) = order.known.clone() {
        return (reviewed(&order, known, None), Vec::new());
    }
    let mut before = Vec::new();
    let (result, waivers) = run(hosts, reading.as_ref(), &order, &mut before).await;
    for run in &result.reviewers {
        match run {
            ReviewerRun::Ran { name, findings } => {
                tracing::info!(item = %order.item, sha = order.sha, reviewer = name, findings = findings.len(), "a reviewer ran");
            }
            ReviewerRun::NotRun(NotRun { name, reason }) => {
                tracing::warn!(item = %order.item, sha = order.sha, reviewer = name, reason, "a reviewer did not run");
            }
        }
    }
    (reviewed(&order, result, waivers), before)
}

/// The outcome of `order` with `result` and the `waivers` that hold at its commit.
fn reviewed(
    order: &ReviewOrder,
    result: ReviewResult,
    waivers: Option<Vec<Waiver>>,
) -> WorkOutcome {
    WorkOutcome::Reviewed {
        item: order.item.clone(),
        sha: order.sha.clone(),
        result,
        waivers,
    }
}

/// The outcome of a run that ended without one (it panicked): each reviewer did not run, which
/// asks the user.
#[must_use]
pub fn stopped(item: ItemId, sha: String, reviewers: &[ReviewerSpec]) -> WorkOutcome {
    let result = ReviewResult {
        reviewers: reviewers
            .iter()
            .map(|reviewer| {
                ReviewerRun::NotRun(NotRun {
                    name: reviewer.name(),
                    reason: "the review stopped".to_owned(),
                })
            })
            .collect(),
    };
    WorkOutcome::Reviewed {
        item,
        sha,
        result,
        waivers: None,
    }
}

/// Every reviewer of `order` failed with `reason` (the host or the diff did not serve them).
fn none_ran(order: &ReviewOrder, reason: &str) -> ReviewResult {
    ReviewResult {
        reviewers: order
            .reviewers
            .iter()
            .map(|reviewer| {
                ReviewerRun::NotRun(NotRun {
                    name: reviewer.name(),
                    reason: reason.to_owned(),
                })
            })
            .collect(),
    }
}

/// The host of the clone once it is up: its name, the clone, its live client, its tools and
/// the session lock of a session there.
struct Ready {
    host: HostName,
    clone: PathBuf,
    client: HostClient,
    tools: HostTools,
    lock: SessionLock,
}

/// The host went during a call.
struct Lost;

/// The review, again from the host's wait after each loss of the diff's read; each reviewer
/// waits for the host on its own. With it, the waivers that hold at the reviewed commit, as
/// [`waivers_at`] read them; none when the diff did not read.
async fn run(
    mut hosts: HostTokens,
    reading: Option<&UsageReading>,
    order: &ReviewOrder,
    before: &mut Vec<WorkOutcome>,
) -> (ReviewResult, Option<Vec<Waiver>>) {
    let mut losses = 0;
    let (ready, mut change, waivers) = loop {
        let until = order
            .until
            .unwrap_or_else(|| tokio::time::Instant::now() + HOST_WAIT);
        let ready = match ready(&mut hosts, &order.repo, order.host.as_ref(), until).await {
            Ok(ready) => ready,
            Err(reason) => return (none_ran(order, &reason), None),
        };
        let worktree = worktree_of(&ready.clone, &order.name);
        let read = match diff_of(&ready, &worktree, &order.sha, order.base.as_deref()).await {
            Ok(Ok(change)) => match waivers_at(&ready, &worktree, order).await {
                Ok(waivers) => Ok((change, waivers)),
                Err(Lost) => Err(Lost),
            },
            Ok(Err(reason)) => return (none_ran(order, &reason), None),
            Err(Lost) => Err(Lost),
        };
        if let Ok((change, waivers)) = read {
            break (ready, change, waivers);
        }
        losses += 1;
        if losses == HOST_LOSSES {
            let reason = format!("the host was lost {HOST_LOSSES} times during the review");
            return (none_ran(order, &reason), None);
        }
    };
    change.rulings = reviewer_data(&order.decisions, &waivers);
    let mut reviewers = Vec::new();
    for reviewer in &order.reviewers {
        let name = reviewer.name();
        let run = match tries(
            &mut hosts,
            &ready,
            reviewer,
            (order, &change),
            reading,
            before,
        )
        .await
        {
            Ok(findings) => ReviewerRun::Ran { name, findings },
            Err(reason) => ReviewerRun::NotRun(NotRun { name, reason }),
        };
        reviewers.push(run);
    }
    (ReviewResult { reviewers }, Some(waivers))
}

/// The most of one waiver's `git diff -U0` read.
const MAX_WAIVER_DIFF_BYTES: usize = 1024 * 1024;

/// Where each of `order`'s waivers stands at its commit (issue #31), each kept, in order (issue
/// #80): one at that commit, or already changed, as it is; another at its line moved while `git
/// diff -U0 <its commit> <sha> -- <its file>` changes nothing at its place (`dispute::moved`),
/// else marked changed, as when the diff does not read. [`Lost`] when the host went.
async fn waivers_at(
    ready: &Ready,
    worktree: &Path,
    order: &ReviewOrder,
) -> Result<Vec<Waiver>, Lost> {
    let mut held = Vec::new();
    for waiver in &order.waivers {
        if waiver.changed || same_commit(&waiver.sha, &order.sha) {
            held.push(waiver.clone());
            continue;
        }
        let words = [
            "-c",
            "core.quotepath=false",
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            &waiver.sha,
            &order.sha,
            "--",
            &waiver.finding.path,
        ];
        match read(ready, worktree, &words, MAX_WAIVER_DIFF_BYTES).await? {
            Ok(diff) => {
                if let Some(line) = moved(&diff, waiver.finding.line) {
                    held.push(waiver.moved_to(&order.sha, line));
                } else {
                    tracing::info!(item = %order.item, place = %waiver.finding.place(), "the code at a dropped finding's place changed");
                    held.push(waiver.changed());
                }
            }
            Err(reason) => {
                tracing::warn!(item = %order.item, reason, "a dropped finding's place did not read: the reviewers read it as changed");
                held.push(waiver.changed());
            }
        }
    }
    Ok(held)
}

/// The host of `repo`'s clone once it is up, waiting until `until` while it is down; why not
/// when it stays down, cannot run a session, holds no clone, or the hosts stopped.
async fn ready(
    hosts: &mut HostTokens,
    repo: &RepoName,
    host: Option<&HostName>,
    until: tokio::time::Instant,
) -> Result<Ready, String> {
    loop {
        match hosts.rating_host_on(repo, host) {
            RatingHost::Ready {
                host,
                clone,
                client,
                tools,
            } => {
                let lock = session_lock(&tools.home);
                return Ok(Ready {
                    host,
                    clone,
                    client,
                    tools: *tools,
                    lock,
                });
            }
            RatingHost::Down { host } => {
                tracing::info!(%repo, %host, "the review waits for its host");
                match tokio::time::timeout_at(until, hosts.changed()).await {
                    Ok(true) => {}
                    Ok(false) => return Err("the hosts stopped".to_owned()),
                    Err(_) => {
                        return Err(format!(
                            "host {host} stayed down for {} minutes",
                            HOST_WAIT.as_secs() / 60
                        ));
                    }
                }
            }
            RatingHost::Unfit { reason, .. } => return Err(reason),
            RatingHost::NoClone => return Err(crate::host::no_clone_reason(host)),
        }
    }
}

/// The branches the merge base is read against, in order: the clone's default branch, then the
/// usual names of it (a clone made with `git init` and a remote has no `origin/HEAD`).
const BASES: [&str; 3] = ["origin/HEAD", "origin/main", "origin/master"];

/// What the reviewers read of a commit: where its diff starts, the diff, and the note of the
/// files the diff leaves out (`review::LEFT_OUT_GLOBS`; empty when none changed).
struct Change {
    base: String,
    diff: String,
    left_out: String,
    /// The user's decisions the reviewers read (`review_decisions::reviewer_data`); empty with
    /// none.
    rulings: String,
}

/// The merge base of `sha` with the first of [`BASES`] that reads, and the diff from it
/// (`git diff <base>...<sha>`) in `worktree`; with no merge base (no remote branch, a first commit), `sha`'s
/// own change (`git show`), its base named `<sha>^`. With a PR's `pr_base`, its fetched
/// `refs/remotes/origin/<pr_base>` only, and no `git show` after: a PR's change is its whole
/// diff from its base, never its last commit alone. Both leave out `review::LEFT_OUT_GLOBS`
/// (`review::diff_pathspec`) and a second `--numstat` read of the same range, those files only, gives
/// the note of what changed there. Or why they did not read; [`Lost`] when the host went.
async fn diff_of(
    ready: &Ready,
    worktree: &Path,
    sha: &str,
    pr_base: Option<&str>,
) -> Result<Result<Change, String>, Lost> {
    let mut failed = String::new();
    let branches: Vec<String> = match pr_base {
        Some(base) => vec![format!("refs/remotes/origin/{base}")],
        None => BASES.map(str::to_owned).to_vec(),
    };
    for branch in &branches {
        let base = match read(
            ready,
            worktree,
            &["merge-base", branch.as_str(), sha],
            MAX_BASE_BYTES,
        )
        .await?
        {
            Ok(base) => base.trim().to_owned(),
            Err(reason) => {
                failed = reason;
                continue;
            }
        };
        let range = format!("{base}...{sha}");
        return changed(
            ready,
            worktree,
            &["diff", "--no-color", "--no-ext-diff", "--no-textconv"],
            NUMSTAT_DIFF,
            &range,
            base,
            "",
        )
        .await;
    }
    if pr_base.is_some() {
        return Ok(Err(format!(
            "the diff did not read: no merge base with the PR's base: {failed}"
        )));
    }
    tracing::info!(
        sha,
        failed,
        "no merge base with the default branch: the review reads the commit's own change"
    );
    changed(
        ready,
        worktree,
        &[
            "show",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--format=",
        ],
        NUMSTAT_SHOW,
        sha,
        format!("{sha}^"),
        &failed,
    )
    .await
}

/// The left-out files' counts, for a range (`git diff`) and for one commit (`git show`). The
/// paths come back as they are, not quoted and escaped when they are not ASCII (`quotepath`):
/// the reviewer reads a file by that path.
const NUMSTAT_DIFF: &[&str] = &[
    "-c",
    "core.quotepath=false",
    "diff",
    "--numstat",
    "--no-renames",
];
const NUMSTAT_SHOW: &[&str] = &[
    "-c",
    "core.quotepath=false",
    "show",
    "--numstat",
    "--no-renames",
    "--format=",
];

/// The diff and the left-out note of one `range` (`diff_words` and `numstat_words` are the
/// `git` words before it), on the same pathspecs on every host: `git` runs where the clone is.
async fn changed(
    ready: &Ready,
    worktree: &Path,
    diff_words: &[&str],
    numstat_words: &[&str],
    range: &str,
    base: String,
    failed: &str,
) -> Result<Result<Change, String>, Lost> {
    let words = |head: &[&str], spec: &[String]| -> Vec<String> {
        head.iter()
            .map(|word| (*word).to_owned())
            .chain([range.to_owned()])
            .chain(spec.iter().cloned())
            .collect()
    };
    let diff_words = words(diff_words, &diff_pathspec());
    let numstat_words = words(numstat_words, &left_out_pathspec());
    let diff_words: Vec<&str> = diff_words.iter().map(String::as_str).collect();
    let numstat_words: Vec<&str> = numstat_words.iter().map(String::as_str).collect();
    let why = |reason: String| {
        if failed.is_empty() {
            format!("the diff did not read: {reason}")
        } else {
            format!("the diff did not read: {failed}; {reason}")
        }
    };
    let diff = match read(ready, worktree, &diff_words, MAX_DIFF_READ).await? {
        Ok(diff) => diff,
        Err(reason) => return Ok(Err(why(reason))),
    };
    // The note is a courtesy: a numstat that does not read leaves the diff as it is.
    let left_out = match read(ready, worktree, &numstat_words, MAX_NUMSTAT_BYTES).await? {
        Ok(numstat) => left_out_note(&numstat),
        Err(reason) => {
            tracing::warn!(reason, "the left-out files' counts did not read");
            String::new()
        }
    };
    Ok(Ok(Change {
        base,
        diff,
        left_out,
        rulings: String::new(),
    }))
}

/// One fixed `git` read in `worktree` under the lock (`core.fsmonitor` off: an agent-written
/// hook must not run): its stdout, or why not; [`Lost`] when the host went.
async fn read(
    ready: &Ready,
    worktree: &Path,
    words: &[&str],
    max_bytes: usize,
) -> Result<Result<String, String>, Lost> {
    let call = ["git", "-c", "core.fsmonitor=false"]
        .into_iter()
        .chain(words.iter().copied())
        .map(str::to_owned)
        .collect();
    let env = (ready.lock.env(), ready.lock.env_remove());
    Ok(
        match git_in_env(&ready.client, worktree, call, max_bytes, env).await {
            Git::Out(stdout) => Ok(String::from_utf8_lossy(&stdout).into_owned()),
            Git::Lost => return Err(Lost),
            Git::TooLong => Err(format!(
                "its output is over {} MiB",
                max_bytes / (1024 * 1024)
            )),
            Git::TimedOut => Err("it ran past its timeout".to_owned()),
            Git::Failed { ended, stderr } => Err(format!("git {ended}{}", said(&stderr))),
            Git::Refused(error) => Err(error.to_string()),
        },
    )
}

/// The reviewer `reviewer`'s tries (see the module's doc): its findings, or why it did not run
/// twice.
async fn tries(
    hosts: &mut HostTokens,
    ready: &Ready,
    reviewer: &ReviewerSpec,
    (order, change): (&ReviewOrder, &Change),
    reading: Option<&UsageReading>,
    before: &mut Vec<WorkOutcome>,
) -> Result<Vec<Finding>, String> {
    let worktree = worktree_of(&ready.clone, &order.name);
    let mut failed = String::new();
    for _ in 0..TRIES {
        let mut losses = 0;
        let reason = loop {
            // A host that went comes back with a new client: each try reads it again.
            let client = match hosts.rating_host_on(&order.repo, order.host.as_ref()) {
                RatingHost::Ready { client, .. } => client,
                _ => ready.client.clone(),
            };
            let prompt = match prompt_of(order, change) {
                Ok(prompt) => prompt,
                Err(reason) => return Err(reason),
            };
            let once = match reviewer {
                ReviewerSpec::Claude { class, effort } => {
                    let tier = claude_tier(*class, *effort, &order.bounds);
                    let at = (&order.item, tier, reading);
                    claude_once(ready, &client, &worktree, at, prompt, before).await
                }
                ReviewerSpec::Command { preset, argv } => {
                    let argv = command_argv(*preset, argv);
                    command_once(ready, &client, &worktree, argv, prompt).await
                }
                // The step never runs a PR bot: it acts on the PR in the follow.
                ReviewerSpec::PrBot { .. } => return Ok(Vec::new()),
            };
            match once {
                Ok(Ok(findings)) => return Ok(findings),
                Ok(Err(reason)) => break reason,
                Err(Lost) => {
                    losses += 1;
                    if losses == HOST_LOSSES {
                        break format!("the host was lost {HOST_LOSSES} times during the reviewer");
                    }
                    tracing::info!(item = %order.item, losses, "the host went during a reviewer: it runs again");
                    match tokio::time::timeout(HOST_WAIT, hosts.changed()).await {
                        Ok(true) => {}
                        Ok(false) => break "the hosts stopped".to_owned(),
                        Err(_) => {
                            break format!(
                                "the host stayed down for {} minutes",
                                HOST_WAIT.as_secs() / 60
                            );
                        }
                    }
                }
            }
        };
        tracing::info!(item = %order.item, reviewer = %reviewer.name(), reason, "a reviewer try failed");
        failed = reason;
    }
    Err(failed)
}

/// The prompt of `order` on `change`, with a new fence.
fn prompt_of(order: &ReviewOrder, change: &Change) -> Result<String, String> {
    let fence = fence_id()?;
    review_prompt(&ReviewInput {
        n: &order.n,
        repo: order.repo.as_str(),
        title: &order.title,
        done_when: order.done_when.as_deref(),
        plan: order.plan.as_deref(),
        base: &change.base,
        sha: &order.sha,
        diff: &change.diff,
        left_out: &change.left_out,
        rulings: &change.rulings,
        step: &order.step,
        fence: &fence,
        subject: order.subject,
    })
    .map_err(|error| format!("the reviewer prompt did not fill: {error}"))
}

/// One Claude reviewer call of Item `item` on `tier` (lowered from `c4` by `reading`, its
/// routing line into `before`): its findings, or why not.
async fn claude_once(
    ready: &Ready,
    client: &HostClient,
    worktree: &Path,
    (item, tier, reading): (&ItemId, Tier, Option<&UsageReading>),
    prompt: String,
    before: &mut Vec<WorkOutcome>,
) -> Result<Result<Vec<Finding>, String>, Lost> {
    let (call, lowered) = routing::call_for_window(review_call(tier), reading);
    if let Some((from, to)) = lowered {
        before.push(WorkOutcome::WindowLowered {
            item: item.clone(),
            from,
            to,
        });
    }
    let print = PrintCall {
        cwd: worktree.to_path_buf(),
        call,
        tools: ready.tools.clone(),
        prompt,
        timeout: REVIEW_TIMEOUT,
        lock: Some(ready.lock.clone()),
        spent_on: Some((item.clone(), BuiltInStep::Review)),
    };
    let (read, agent) = run_print(client, &print).await;
    before.extend(agent);
    Ok(match read {
        Ok(result) if result.stopped_at_cost_cap() => {
            Err("the reviewer stopped at its cost cap".to_owned())
        }
        Ok(result) => findings_of(result),
        Err(PrintFailure::Refused(reason)) => Err(reason),
        Err(PrintFailure::TimedOut) => Err(format!(
            "the reviewer ran past its {} minute timeout",
            REVIEW_TIMEOUT.as_secs() / 60
        )),
        Err(PrintFailure::HostLost) => return Err(Lost),
    })
}

/// The Claude reviewer's findings in `result`, logged with its cost; or why there are none.
fn findings_of(result: AgentResult) -> Result<Vec<Finding>, String> {
    let usage = result.usage.clone().unwrap_or(Value::Null);
    tracing::info!(cost_usd = result.cost_usd, %usage, is_error = result.is_error, "a Claude reviewer call ended");
    if result.is_error {
        return Err(format!(
            "claude reported an error: {}",
            result.text.unwrap_or_default()
        ));
    }
    let object = result
        .structured
        .ok_or_else(|| "the result has no structured_output".to_owned())?;
    parse_structured(&object)
}

/// One command reviewer call of `argv` in `worktree`, the prompt on its stdin: its findings,
/// or why not.
async fn command_once(
    ready: &Ready,
    client: &HostClient,
    worktree: &Path,
    argv: Vec<String>,
    prompt: String,
) -> Result<Result<Vec<Finding>, String>, Lost> {
    let program = argv.first().cloned().unwrap_or_default();
    let call = CommandCall {
        argv,
        cwd: worktree.to_path_buf(),
        timeout_ms: u64::try_from(REVIEW_TIMEOUT.as_millis()).unwrap_or(u64::MAX),
        env: ready.lock.env(),
        env_remove: ready.lock.env_remove(),
        stdin: Some(prompt),
        output: OutputKeep::Whole {
            max_bytes: MAX_ANSWER_BYTES,
        },
    };
    let exit = match client.command(call).await {
        Ok(exit) => exit,
        Err(HostError::Gone { .. }) => return Err(Lost),
        Err(error) => {
            return Ok(Err(format!(
                "`{program}` did not run on host {}: {error}",
                ready.host
            )));
        }
    };
    if let Some(reason) = exit.not_run {
        return Ok(Err(format!("{reason} (host {})", ready.host)));
    }
    if exit.timed_out {
        return Ok(Err(format!(
            "`{program}` ran past its {} minute timeout and was killed",
            REVIEW_TIMEOUT.as_secs() / 60
        )));
    }
    if exit.code != Some(0) {
        let ended = exit.code.map_or_else(
            || "ended on a signal".to_owned(),
            |code| format!("exited {code}"),
        );
        let last = exit
            .tail
            .trim()
            .lines()
            .last()
            .unwrap_or_default()
            .to_owned();
        let said = if last.is_empty() {
            String::new()
        } else {
            format!(": {last}")
        };
        return Ok(Err(format!("`{program}` {ended}{said}")));
    }
    let stdout = exit.stdout.unwrap_or_default();
    Ok(parse_findings(&stdout).ok_or_else(|| {
        format!(
            "`{program}` printed no END FINDINGS line ({} bytes of output)",
            stdout.len()
        )
    }))
}

/// One run of a review own step (user-flow P4 Task 5, [`Work::RunOwnReview`]): the Review step's
/// run with the step's own reviewers, sent as one [`WorkOutcome::OwnReviewed`].
///
/// [`Work::RunOwnReview`]: crate::domain::Work::RunOwnReview
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnReviewOrder {
    /// The own step.
    pub step: OwnStepId,
    /// The run, its reviewers the step's own.
    pub review: ReviewOrder,
}

/// Runs the review own step of `order` as the Review step runs: one
/// [`WorkOutcome::OwnReviewed`], and before it the routing lines and the usage, as
/// [`run_review`]'s.
pub async fn run_own_review(
    hosts: HostTokens,
    reading: Option<UsageReading>,
    order: OwnReviewOrder,
) -> (WorkOutcome, Vec<WorkOutcome>) {
    let step = order.step;
    let (outcome, before) = run_review(hosts, reading, order.review).await;
    let outcome = match outcome {
        WorkOutcome::Reviewed {
            item, sha, result, ..
        } => WorkOutcome::OwnReviewed {
            item,
            step,
            sha,
            result,
        },
        other => other,
    };
    (outcome, before)
}

/// One fresh agent's call of an own step (user-flow P4 Task 5, D13, [`Work::AskFreshAgent`]),
/// as the actor builds it from the store.
///
/// [`Work::AskFreshAgent`]: crate::domain::Work::AskFreshAgent
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshOrder {
    /// The Item.
    pub item: ItemId,
    /// The own step.
    pub step: OwnStepId,
    /// Its repository: the host of its clone runs the call.
    pub repo: RepoName,
    /// The Worker's name: the call runs in its worktree; none: in the clone.
    pub name: Option<WorkerName>,
    /// The commit it checks.
    pub sha: Option<String>,
    /// The Item's number (`req-<k>` for a request).
    pub n: String,
    /// The step's name.
    pub step_name: String,
    /// The step's text.
    pub text: String,
    /// The step's "Your instructions".
    pub instructions: Option<String>,
    /// The approved work plan.
    pub plan: Option<String>,
    /// The cell it runs on.
    pub tier: Tier,
    /// The machine the Item's work runs on; none: the first machine that holds the clone.
    pub host: Option<HostName>,
}

/// Asks the fresh agent of `order`: one read-only `claude -p` in the Worker's worktree (the
/// clone with none), on the step's cell lowered from `c4` by the usage `reading`, tried twice;
/// one [`WorkOutcome::FreshAgentAnswered`] (its last line `PASS` or `FAIL: <reason>`, else why
/// the call gave none), and before it the routing line and the usage.
pub async fn ask_fresh_agent(
    mut hosts: HostTokens,
    reading: Option<UsageReading>,
    order: FreshOrder,
) -> (WorkOutcome, Vec<WorkOutcome>) {
    let mut before = Vec::new();
    let mut failed = String::new();
    let mut outcome = None;
    for _ in 0..TRIES {
        match fresh_try(&mut hosts, reading.as_ref(), &order, &mut before).await {
            FreshTry::Answered(verdict) => {
                outcome = Some(Ok(verdict));
                break;
            }
            FreshTry::Stop(reason) => {
                outcome = Some(Err(reason));
                break;
            }
            FreshTry::Failed(reason) => {
                tracing::info!(item = %order.item, step = %order.step, reason, "a fresh agent's try failed");
                failed = reason;
            }
        }
    }
    let outcome = outcome.unwrap_or(Err(failed));
    tracing::info!(item = %order.item, step = %order.step, outcome = ?outcome, "a fresh agent answered");
    (
        WorkOutcome::FreshAgentAnswered {
            item: order.item,
            step: order.step,
            sha: order.sha,
            outcome,
        },
        before,
    )
}

/// What one try of a fresh agent came to.
enum FreshTry {
    /// Its verdict.
    Answered(FreshVerdict),
    /// It failed; a second try may run.
    Failed(String),
    /// No try can run (the host, the fence): no second one.
    Stop(String),
}

/// One try of the fresh agent of `order` (see [`ask_fresh_agent`]); a host that went is no try,
/// at most [`HOST_LOSSES`] times.
async fn fresh_try(
    hosts: &mut HostTokens,
    reading: Option<&UsageReading>,
    order: &FreshOrder,
    before: &mut Vec<WorkOutcome>,
) -> FreshTry {
    let mut losses = 0;
    loop {
        let until = tokio::time::Instant::now() + HOST_WAIT;
        let ready = match ready(hosts, &order.repo, order.host.as_ref(), until).await {
            Ok(ready) => ready,
            Err(reason) => return FreshTry::Stop(reason),
        };
        let fence = match fence_id() {
            Ok(fence) => fence,
            Err(reason) => return FreshTry::Stop(reason),
        };
        let prompt = fresh_prompt(&FreshInput {
            n: &order.n,
            repo: order.repo.as_str(),
            name: &order.step_name,
            text: &order.text,
            instructions: order.instructions.as_deref(),
            plan: order.plan.as_deref(),
            sha: order.sha.as_deref(),
            fence: fence.as_str(),
        });
        let (call, lowered) = routing::call_for_window(fresh_call(order.tier), reading);
        if let Some((from, to)) = lowered {
            before.push(WorkOutcome::WindowLowered {
                item: order.item.clone(),
                from,
                to,
            });
        }
        let print = PrintCall {
            cwd: order.name.as_ref().map_or_else(
                || ready.clone.clone(),
                |name| worktree_of(&ready.clone, name),
            ),
            call,
            tools: ready.tools.clone(),
            prompt,
            timeout: FRESH_TIMEOUT,
            lock: Some(ready.lock.clone()),
            spent_on: None,
        };
        let (read, agent) = run_print(&ready.client, &print).await;
        before.extend(agent);
        return FreshTry::Failed(match read {
            Ok(result) if result.stopped_at_cost_cap() => {
                "the agent stopped at its cost cap".to_owned()
            }
            Ok(result) if result.is_error => format!(
                "claude reported an error: {}",
                result.text.unwrap_or_default()
            ),
            Ok(result) => match parse_fresh(result.text.as_deref().unwrap_or_default()) {
                Some(verdict) => return FreshTry::Answered(verdict),
                None => "its last line is neither PASS nor FAIL: <reason>".to_owned(),
            },
            Err(PrintFailure::Refused(reason)) => reason,
            Err(PrintFailure::TimedOut) => format!(
                "the agent ran past its {} minute timeout",
                FRESH_TIMEOUT.as_secs() / 60
            ),
            Err(PrintFailure::HostLost) => {
                losses += 1;
                if losses < HOST_LOSSES {
                    continue;
                }
                format!("the host was lost {HOST_LOSSES} times during the agent")
            }
        });
    }
}
