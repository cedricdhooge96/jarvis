//! The Review desk's runs (step V1, `domain::quick_read`): a review item's change facts read
//! ([`read_changes`], [`Work::ReadChanges`]), its quick read ([`quick_read`],
//! [`Work::QuickRead`]) and the delete of its PR head's ref at its end ([`drop_pr_ref`],
//! [`Work::DropPrRef`]). The rules decide when each goes and what its outcome stores; this
//! module only reads and calls.
//!
//! The change facts read is one GitHub read (`ReviewPrInput`) with no model call and no model
//! place. The quick read reads the same PR again with its title and checks, and its head must be
//! the head the order names: a PR pushed since the rules sent it is read again only after the
//! next Start, never on a head the user did not list. It then fetches the PR's head and base into
//! the clone on the order's machine (`pr_ref::fetch_argv`, every git call hardened: no hook, no
//! file monitor, no transport program a clone setting names), checks the fetched head is still
//! that commit, reads the diff at that oid and cuts it at `QUICK_READ_DIFF_CAP`, and makes one
//! read-only `claude -p` in the clone. It writes nothing others see, so it runs under
//! `--write-guard` as without it.
//!
//! Two tries; a stop at the cost cap ends it at once (a second try would pay again for the same
//! answer). A helper that goes during a try is no try: the same try runs again once the host is
//! back, at most [`HOST_LOSSES`] times. The executor holds one model place for it and drops a
//! read the state no longer wants before it pays.
//!
//! [`Work::ReadChanges`]: crate::domain::Work::ReadChanges
//! [`Work::QuickRead`]: crate::domain::Work::QuickRead
//! [`Work::DropPrRef`]: crate::domain::Work::DropPrRef

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::patiently;
use super::rate::{Early, PrintCall, PrintFailure, collect, duration_words, fence_id, run_print};
use crate::domain::change_facts::PrFiles;
use crate::domain::clean_up::hardened;
use crate::domain::cli_agent::{AgentCall, HostTools, seen_after};
use crate::domain::flow::{ModelChoice, StepSettings};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::pr_ref::{diff_argv, fetch_argv, pr_head_ref};
use crate::domain::publish::{NO_HOOKS, hardened_git, is_https};
use crate::domain::quick_read::{
    PrInput, QUICK_READ_TIMEOUT, QuickRead, cut_diff, quick_read_call, quick_read_prompt, read_of,
};
use crate::domain::routing::{self, Bounds, UsageReading};
use crate::domain::{HostName, ItemId, RepoName, Timestamp, WorkOutcome};
use crate::github::GithubClient;
use crate::github::reviews::{PrInputRead, pr_files, pr_input};
use crate::host::protocol::Exec;
use crate::host::{HostClient, HostTokens, RatingHost};

/// How many tries the read has: the first, and one more after a failure that cost little.
const TRIES: usize = 2;

/// How often the host may go during one try before it counts as failed.
const HOST_LOSSES: usize = 3;

/// How long the fetch of the PR's head and base may take: a first fetch of a big base is slow.
const FETCH_TIMEOUT: Duration = Duration::from_mins(3);

/// How long a local git read (the fetched head, the diff) may take.
const GIT_TIMEOUT: Duration = Duration::from_mins(1);

/// The most of a git call's stdout the read takes but the diff's: an oid, a URL.
const SMALL_OUTPUT: usize = 64 * 1024;

/// The most of the diff's stdout the read takes before it cuts: well past the cap, so a diff
/// over the cap is still cut at a line end near the cap, not where a chunk ended.
const DIFF_OUTPUT: usize = 4 * 1024 * 1024;

/// The reason of a read whose PR's head is no longer the head the order names.
pub const HEAD_MOVED: &str = "the PR's head moved before the read: nothing was read";

/// The reason of a read that stopped at its cost cap.
pub const COST_CAP_STOP: &str = "the quick read stopped at its cost cap";

/// One quick read, as the actor builds it from the store ([`crate::domain::Work::QuickRead`]
/// with what the store holds of the review item).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickReadOrder {
    /// The review item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// Its PR's number.
    pub n: u32,
    /// The full oid of the head to read: the head Start listed.
    pub head: String,
    /// The branch the PR merges into.
    pub base: String,
    /// The machine of the Tie that holds the clone.
    pub host: HostName,
    /// The call (`quick_read::quick_read_call`, within the repository's bounds).
    pub call: AgentCall,
    /// Step V1's settings: its full prompt.
    pub step: StepSettings,
}

impl QuickReadOrder {
    /// The order of review item `item`'s quick read of PR #`n` of `repo` at `head`, merging into
    /// `base`, on `host`: step V1's `step` and its call within `bounds` (`step.model` none is the
    /// engine's choice, the quick read's default cell, as a review item has no rating).
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "the store's facts of one review item, each a field of the order"
    )]
    pub fn new(
        item: ItemId,
        repo: RepoName,
        n: u32,
        head: String,
        base: String,
        host: HostName,
        step: StepSettings,
        bounds: &Bounds,
    ) -> Self {
        let model = step.model.clone().unwrap_or(ModelChoice::FromRating);
        Self {
            item,
            repo,
            n,
            head,
            base,
            host,
            call: quick_read_call(&model, bounds),
            step,
        }
    }
}

/// One change facts read ([`crate::domain::Work::ReadChanges`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangesOrder {
    /// The review item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// Its PR's number.
    pub n: u32,
    /// The full oid of the head the rules asked the facts of.
    pub head: String,
}

/// Reads the change facts of `order`'s PR: one [`WorkOutcome::ChangesRead`], with the head
/// GitHub read (the rules drop the facts of a head that is not the item's).
pub async fn read_changes(github: GithubClient, order: ChangesOrder) -> WorkOutcome {
    let outcome: Result<PrFiles, String> =
        patiently(&github, None, || pr_files(&github, &order.repo, order.n)).await;
    if let Err(reason) = &outcome {
        tracing::info!(item = %order.item, reason, "the change facts did not read");
    }
    WorkOutcome::ChangesRead {
        item: order.item,
        outcome,
    }
}

/// The quick read of `order` (see the module's doc): one [`WorkOutcome::QuickRead`], and before
/// it the routing line of a `c4` call lowered (`reading`, the newest usage reading: from 60 % of
/// the week a call on `c4` runs on `c3`) and the `workspace.usage` its last call's stream
/// carried.
pub async fn quick_read(
    hosts: HostTokens,
    github: GithubClient,
    reading: Option<UsageReading>,
    order: QuickReadOrder,
) -> (WorkOutcome, Vec<WorkOutcome>) {
    let (call, lowered) = routing::call_for_window(order.call.clone(), reading.as_ref());
    let mut before: Vec<WorkOutcome> = lowered
        .map(|(from, to)| WorkOutcome::WindowLowered {
            item: order.item.clone(),
            from,
            to,
        })
        .into_iter()
        .collect();
    let (outcome, agent) = match read_input(&github, &order).await {
        Ok(read) => ask(hosts, &order, read, &call).await,
        Err(reason) => (Err(reason), None),
    };
    if let Err(reason) = &outcome {
        tracing::info!(item = %order.item, reason, "the quick read failed");
    }
    before.extend(agent);
    let outcome = WorkOutcome::QuickRead {
        item: order.item,
        head: order.head,
        outcome,
    };
    (outcome, before)
}

/// The PR as GitHub lists it at the order's head; [`HEAD_MOVED`] when its head is another.
async fn read_input(github: &GithubClient, order: &QuickReadOrder) -> Result<PrInputRead, String> {
    let read = patiently(github, None, || pr_input(github, &order.repo, order.n))
        .await
        .map_err(|reason| format!("the PR did not read: {reason}"))?;
    if read.files.head == order.head {
        Ok(read)
    } else {
        Err(HEAD_MOVED.to_owned())
    }
}

/// The clone's host as a try finds it.
struct Ready {
    client: HostClient,
    clone: PathBuf,
    tools: HostTools,
}

/// How a step on the host ended early.
enum Step<T> {
    Done(T),
    Lost,
    Failed(String),
}

/// The tries on the order's machine, waited for while it is down; beside what they came to,
/// the `workspace.usage` of the last call whose stream carried the windows.
async fn ask(
    mut hosts: HostTokens,
    order: &QuickReadOrder,
    read: PrInputRead,
    call: &AgentCall,
) -> (Result<QuickRead, String>, Option<WorkOutcome>) {
    let mut seen = None;
    let mut diff: Option<(String, bool)> = None;
    let mut refused: Option<String> = None;
    for _ in 0..TRIES {
        let mut losses = 0;
        let reason = loop {
            let ready = match ready(&mut hosts, order).await {
                Ok(ready) => ready,
                Err(reason) => return (Err(reason), seen),
            };
            if diff.is_none() {
                match read_diff(&ready, order).await {
                    Step::Done(read) => diff = Some(read),
                    Step::Failed(reason) => return (Err(reason), seen),
                    Step::Lost => {
                        losses += 1;
                        if losses == HOST_LOSSES {
                            break lost_line();
                        }
                        continue;
                    }
                }
            }
            let Some((text, cut)) = &diff else {
                continue;
            };
            let fence = match fence_id() {
                Ok(fence) => fence,
                Err(reason) => return (Err(reason), seen),
            };
            let input = PrInput {
                repo: order.repo.clone(),
                n: order.n,
                title: read.title.clone(),
                body: read.files.body.clone(),
                files: read.files.files.clone(),
                checks: read.checks,
                diff: Some(text.clone()),
                cut: *cut,
            };
            let prompt = match quick_read_prompt(&input, &order.step, &fence) {
                Ok(prompt) => prompt,
                Err(error) => return (Err(format!("the prompt did not fill: {error}")), seen),
            };
            let print = PrintCall {
                cwd: ready.clone.clone(),
                call: call.clone(),
                tools: ready.tools.clone(),
                prompt,
                timeout: QUICK_READ_TIMEOUT,
                lock: None,
                spent_on: Some((order.item.clone(), BuiltInStep::QuickRead)),
            };
            let (result, agent) = run_print(&ready.client, &print).await;
            // Every arm: a stream cut short keeps the windows that arrived.
            seen = seen_after(agent, seen);
            match result {
                Ok(result) if result.stopped_at_cost_cap() => {
                    tracing::info!(item = %order.item, cost_usd = result.cost_usd, "the quick read stopped at its cost cap");
                    return (Err(COST_CAP_STOP.to_owned()), seen);
                }
                Ok(result) => match read_of_result(order, result, *cut) {
                    Ok(read) => return (Ok(read), seen),
                    Err(reason) => break reason,
                },
                Err(PrintFailure::Refused(reason)) => break reason,
                Err(PrintFailure::TimedOut) => {
                    break format!(
                        "the quick read ran past its {} timeout",
                        duration_words(QUICK_READ_TIMEOUT)
                    );
                }
                Err(PrintFailure::HostLost) => {
                    losses += 1;
                    if losses == HOST_LOSSES {
                        break lost_line();
                    }
                    tracing::info!(item = %order.item, losses, "the host went during the quick read: it runs again");
                }
            }
        };
        tracing::info!(item = %order.item, reason, "a quick read try failed");
        refused = Some(reason);
    }
    (Err(refused.unwrap_or_default()), seen)
}

fn lost_line() -> String {
    format!("the host was lost {HOST_LOSSES} times during the quick read")
}

/// The read in `result`, logged with its cost; or why there is none: `is_error`, no
/// `structured_output`, or an answer `read_of` refuses.
fn read_of_result(
    order: &QuickReadOrder,
    result: crate::domain::AgentResult,
    cut: bool,
) -> Result<QuickRead, String> {
    // Outside the macro: `tracing` has a `Value` of its own.
    let usage = result.usage.clone().unwrap_or(Value::Null);
    tracing::info!(item = %order.item, cost_usd = result.cost_usd, %usage, is_error = result.is_error, "a quick read call ended");
    if result.is_error {
        return Err(format!(
            "claude reported an error: {}",
            result.text.unwrap_or_default()
        ));
    }
    let answer = result
        .structured
        .ok_or_else(|| "the result has no structured_output".to_owned())?;
    let now = Timestamp::from_epoch_millis(super::now_ms());
    read_of(&answer, &order.head, cut, &now)
}

/// The order's machine, once it is up and holds the clone.
async fn ready(hosts: &mut HostTokens, order: &QuickReadOrder) -> Result<Ready, String> {
    loop {
        match hosts.rating_host_on(&order.repo, Some(&order.host)) {
            RatingHost::Ready {
                client,
                clone,
                tools,
                ..
            } => {
                return Ok(Ready {
                    client,
                    clone,
                    tools: *tools,
                });
            }
            RatingHost::Down { .. } => {
                if !hosts.changed().await {
                    return Err("the hosts stopped".to_owned());
                }
            }
            RatingHost::Unfit { reason, .. } => return Err(reason),
            RatingHost::NoClone => return Err("no machine holds a clone".to_owned()),
        }
    }
}

/// The PR's diff at the order's head in `ready`'s clone, cut at the cap, and whether it was
/// cut: the fetch, the check that the fetched head is the order's, then the diff.
async fn read_diff(ready: &Ready, order: &QuickReadOrder) -> Step<(String, bool)> {
    let (Some(fetch), Some(diff)) = (
        fetch_argv(order.n, &order.base),
        diff_argv(&order.base, &order.head),
    ) else {
        return Step::Failed(format!(
            "the PR's base {:?} or head {:?} is no name git takes",
            order.base, order.head
        ));
    };
    let hooks = crate::domain::path_on(&ready.tools.home, NO_HOOKS);
    let url = match git(
        ready,
        owned(&["git", "remote", "get-url", "origin"]),
        &hooks,
    )
    .await
    {
        Step::Done(out) => out,
        Step::Lost => return Step::Lost,
        Step::Failed(reason) => return Step::Failed(format!("origin did not read: {reason}")),
    };
    let mut argv = hardened_git(ready.tools.gh.as_deref().filter(|_| is_https(&url)), &hooks);
    argv.extend(fetch);
    match run(ready, argv, FETCH_TIMEOUT, SMALL_OUTPUT).await {
        Step::Done(_) => {}
        Step::Lost => return Step::Lost,
        Step::Failed(reason) => {
            return Step::Failed(format!("the PR did not fetch: {reason}"));
        }
    }
    let verify = owned(&[
        "git",
        "rev-parse",
        "--verify",
        &format!("{}^{{commit}}", pr_head_ref(order.n)),
    ]);
    match git(ready, verify, &hooks).await {
        Step::Done(fetched) if fetched.trim() == order.head => {}
        Step::Done(_) => return Step::Failed(HEAD_MOVED.to_owned()),
        Step::Lost => return Step::Lost,
        Step::Failed(reason) => {
            return Step::Failed(format!("the PR's head did not read: {reason}"));
        }
    }
    let mut argv = vec!["git".to_owned()];
    argv.extend(diff);
    let argv = hardened(argv, &hooks);
    let exec = git_exec(argv, &ready.clone, GIT_TIMEOUT);
    let (out, early) = collect(&ready.client, exec, DIFF_OUTPUT).await;
    let text = match early {
        Some(Early::Lost) => return Step::Lost,
        Some(Early::Refused(error)) => return Step::Failed(error.to_string()),
        // Past what is read whole: what arrived is far over the cap, so the cut is the same.
        Some(Early::OverCap) => String::from_utf8_lossy(&out.stdout).into_owned(),
        None if out.late => return Step::Failed("git diff ran past its timeout".to_owned()),
        None if out.code == Some(0) => String::from_utf8_lossy(&out.stdout).into_owned(),
        None => return Step::Failed(format!("git diff failed: {}", out.why("git diff"))),
    };
    let (kept, cut) = cut_diff(&text);
    Step::Done((kept.to_owned(), cut || early.is_some()))
}

/// One hardened local git read `argv` in `ready`'s clone: its trimmed stdout.
async fn git(ready: &Ready, argv: Vec<String>, hooks: &Path) -> Step<String> {
    run(ready, hardened(argv, hooks), GIT_TIMEOUT, SMALL_OUTPUT).await
}

/// Runs the fixed `argv` in `ready`'s clone with no prompt for credentials: its trimmed stdout.
async fn run(ready: &Ready, argv: Vec<String>, timeout: Duration, max: usize) -> Step<String> {
    let what = argv
        .iter()
        .find(|word| matches!(word.as_str(), "fetch" | "rev-parse" | "remote"))
        .map_or_else(|| "git".to_owned(), |word| format!("git {word}"));
    let (out, early) = collect(&ready.client, git_exec(argv, &ready.clone, timeout), max).await;
    match early {
        Some(Early::Lost) => Step::Lost,
        Some(Early::OverCap) => Step::Failed(format!("{what} printed too much")),
        Some(Early::Refused(error)) => Step::Failed(error.to_string()),
        None if out.late => Step::Failed(format!("{what} ran past its timeout")),
        None if out.code == Some(0) => {
            Step::Done(String::from_utf8_lossy(&out.stdout).trim().to_owned())
        }
        None => Step::Failed(out.why(&what)),
    }
}

/// `argv` as a call with no prompt for credentials and the C locale (git's words are read).
fn git_exec(argv: Vec<String>, cwd: &Path, timeout: Duration) -> Exec {
    let mut exec = Exec::fixed(argv, cwd, timeout);
    exec.env
        .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    exec.env.insert("LC_ALL".to_owned(), "C".to_owned());
    exec
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// Deletes the ref review item PR #`n`'s head was fetched into from each clone of `repo` on
/// each machine that is up (the item ended: the ref would keep the PR's objects from gc). A
/// machine that is down keeps its ref until a later end of the same PR's item; a delete of a
/// ref that is not there does nothing.
pub async fn drop_pr_ref(hosts: HostTokens, repo: RepoName, n: u32) {
    for (host, _) in hosts.settings() {
        if !hosts.clones_on(&host).contains_key(&repo) {
            continue;
        }
        let RatingHost::Ready {
            client,
            clone,
            tools,
            ..
        } = hosts.rating_host_on(&repo, Some(&host))
        else {
            continue;
        };
        let ready = Ready {
            client,
            clone,
            tools: *tools,
        };
        let hooks = crate::domain::path_on(&ready.tools.home, NO_HOOKS);
        let argv = owned(&["git", "update-ref", "-d", &pr_head_ref(n)]);
        match git(&ready, argv, &hooks).await {
            Step::Done(_) => tracing::info!(%repo, n, %host, "the PR head's ref is deleted"),
            Step::Lost => tracing::info!(%repo, n, %host, "the host went during the ref's delete"),
            Step::Failed(reason) => {
                tracing::warn!(%repo, n, %host, reason, "the PR head's ref was not deleted");
            }
        }
    }
}
