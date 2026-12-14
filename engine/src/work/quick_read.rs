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
//! that commit ([`fetch_at_head`], which the deep review shares), reads the diff at that oid and cuts it at `QUICK_READ_DIFF_CAP`, and makes one
//! read-only `claude -p` in the clone. It writes nothing others see, so it runs under
//! `--write-guard` as without it.
//!
//! It pays for at most [`PAID_CALLS`] calls in all: a second after a failed answer or a helper
//! that went during the call, and a stop at the cost cap ends it at once (a second call would pay
//! again for the same answer). A helper that goes before the call (the fetch, the diff) costs
//! nothing: the read runs again once the host is back, at most [`HOST_LOSSES`] times. The
//! executor holds one model place for it; the read checks that the state still wants it
//! ([`StillWanted`]) once GitHub answered, while it waits for its machine, and before each call,
//! and ends with nothing sent once it does not. The fetches of one clone run one at a time
//! ([`FetchLocks`]): two at once race for git's lock of `refs/remotes/origin/<base>`.
//!
//! [`Work::ReadChanges`]: crate::domain::Work::ReadChanges
//! [`Work::QuickRead`]: crate::domain::Work::QuickRead
//! [`Work::DropPrRef`]: crate::domain::Work::DropPrRef

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;

use serde_json::Value;

use super::patiently;
use super::rate::{Early, PrintCall, PrintFailure, collect, duration_words, fence_id, run_print};
use crate::domain::change_facts::PrFiles;
use crate::domain::clean_up::hardened;
use crate::domain::cli_agent::{AgentCall, HostTools, seen_after};
use crate::domain::flow::{ModelChoice, StepSettings};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::pr_ref::{diff_argv, fetch_argv, hunks_argv, pr_head_ref};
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

/// How many paid calls one read makes at most, the reruns after a host that went included.
const PAID_CALLS: usize = 2;

/// How often the host may go before the call (the fetch, the diff) before the read fails.
const HOST_LOSSES: usize = 3;

/// The reason of a read whose last call lost its host.
const HOST_WENT: &str = "the host went during the quick read's call";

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

/// Whether the state still wants a read of one review item at one head, as the actor last told
/// (`quick_read::reads_wanted`).
#[derive(Debug, Clone)]
pub struct StillWanted {
    key: (ItemId, String),
    wanted: watch::Receiver<BTreeSet<(ItemId, String)>>,
}

impl StillWanted {
    /// The read of `item` at `head`, wanted while `wanted` holds the pair.
    #[must_use]
    pub fn new(
        item: ItemId,
        head: String,
        wanted: watch::Receiver<BTreeSet<(ItemId, String)>>,
    ) -> Self {
        Self {
            key: (item, head),
            wanted,
        }
    }

    pub(super) fn now(&self) -> bool {
        self.wanted.borrow().contains(&self.key)
    }

    /// Ends once the pair is no longer wanted; never while the actor that tells it is gone
    /// (the engine is ending).
    async fn gone(&mut self) {
        let key = self.key.clone();
        if self
            .wanted
            .wait_for(|wanted| !wanted.contains(&key))
            .await
            .is_err()
        {
            std::future::pending::<()>().await;
        }
    }
}

/// One lock per machine and clone, held by a quick read's fetch and a PR ref's delete: two
/// fetches at once in one clone race for git's lock of `refs/remotes/origin/<base>`, and one
/// fails. The executor owns one for the engine's life.
#[derive(Debug, Clone, Default)]
pub struct FetchLocks(Arc<Mutex<HashMap<(HostName, PathBuf), CloneLock>>>);

/// The lock of one clone on one machine.
type CloneLock = Arc<tokio::sync::Mutex<()>>;

impl FetchLocks {
    /// Holds the lock of `clone` on `host` until the guard drops.
    pub async fn lock(&self, host: &HostName, clone: &Path) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(
                locks
                    .entry((host.clone(), clone.to_path_buf()))
                    .or_default(),
            )
        };
        lock.lock_owned().await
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

/// The quick read of `order` (see the module's doc): one [`WorkOutcome::QuickRead`], none when
/// the state stopped wanting it before a call (`wanted`); beside it the routing line of a `c4`
/// call lowered (`reading`, the newest usage reading: from 60 % of the week a call on `c4` runs
/// on `c3`) and the `workspace.usage` its last call's stream carried. Its fetch holds the clone's
/// lock in `fetches`.
pub async fn quick_read(
    hosts: HostTokens,
    github: GithubClient,
    reading: Option<UsageReading>,
    (fetches, mut wanted): (FetchLocks, StillWanted),
    order: QuickReadOrder,
) -> (Option<WorkOutcome>, Vec<WorkOutcome>) {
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
        Ok(read) => {
            let on = On {
                order: &order,
                fetches: &fetches,
            };
            ask(hosts, on, &mut wanted, read, &call).await
        }
        Err(reason) => (Some(Err(reason)), None),
    };
    before.extend(agent);
    let Some(outcome) = outcome else {
        tracing::info!(item = %order.item, "the quick read is no longer wanted: nothing sent");
        return (None, before);
    };
    if let Err(reason) = &outcome {
        tracing::info!(item = %order.item, reason, "the quick read failed");
    }
    let outcome = WorkOutcome::QuickRead {
        item: order.item,
        head: order.head,
        outcome,
    };
    (Some(outcome), before)
}

/// What a read runs on: its order, and the clones' fetch locks.
#[derive(Clone, Copy)]
struct On<'a> {
    order: &'a QuickReadOrder,
    fetches: &'a FetchLocks,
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
pub(super) struct Ready {
    pub(super) client: HostClient,
    pub(super) clone: PathBuf,
    pub(super) tools: HostTools,
}

/// How a step on the host ended early.
enum Step<T> {
    Done(T),
    Lost,
    Failed(String),
}

/// The calls on the order's machine, waited for while it is down; beside what they came to
/// (none: the state no longer wants the read), the `workspace.usage` of the last call whose
/// stream carried the windows.
async fn ask(
    mut hosts: HostTokens,
    on: On<'_>,
    wanted: &mut StillWanted,
    read: PrInputRead,
    call: &AgentCall,
) -> (Option<Result<QuickRead, String>>, Option<WorkOutcome>) {
    let order = on.order;
    let mut seen = None;
    let mut diff: Option<(String, bool)> = None;
    let mut losses = 0;
    let mut paid = 0;
    loop {
        if !wanted.now() {
            return (None, seen);
        }
        let ready = tokio::select! {
            ready = ready(&mut hosts, order) => ready,
            () = wanted.gone() => return (None, seen),
        };
        let ready = match ready {
            Ok(ready) => ready,
            Err(reason) => return (Some(Err(reason)), seen),
        };
        let (text, cut) = match diff.clone() {
            Some(read) => read,
            None => match read_diff(&ready, on).await {
                Step::Done(read) => {
                    diff = Some(read.clone());
                    read
                }
                Step::Failed(reason) => return (Some(Err(reason)), seen),
                Step::Lost => {
                    losses += 1;
                    if losses == HOST_LOSSES {
                        return (Some(Err(lost_line())), seen);
                    }
                    continue;
                }
            },
        };
        if !wanted.now() {
            return (None, seen);
        }
        let fence = match fence_id() {
            Ok(fence) => fence,
            Err(reason) => return (Some(Err(reason)), seen),
        };
        let input = PrInput {
            repo: order.repo.clone(),
            n: order.n,
            title: read.title.clone(),
            body: read.files.body.clone(),
            files: read.files.files.clone(),
            checks: read.checks,
            diff: Some(text),
            cut,
        };
        let prompt = match quick_read_prompt(&input, &order.step, &fence) {
            Ok(prompt) => prompt,
            Err(error) => return (Some(Err(format!("the prompt did not fill: {error}"))), seen),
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
        paid += 1;
        let (result, agent) = run_print(&ready.client, &print).await;
        // Every arm: a stream cut short keeps the windows that arrived.
        seen = seen_after(agent, seen);
        let reason = match result {
            Ok(result) if result.stopped_at_cost_cap() => {
                tracing::info!(item = %order.item, cost_usd = result.cost_usd, "the quick read stopped at its cost cap");
                return (Some(Err(COST_CAP_STOP.to_owned())), seen);
            }
            Ok(result) => match read_of_result(order, result, cut) {
                Ok(read) => return (Some(Ok(read)), seen),
                Err(reason) => reason,
            },
            Err(PrintFailure::Refused(reason)) => reason,
            Err(PrintFailure::TimedOut) => format!(
                "the quick read ran past its {} timeout",
                duration_words(QUICK_READ_TIMEOUT)
            ),
            Err(PrintFailure::HostLost) => HOST_WENT.to_owned(),
        };
        tracing::info!(item = %order.item, reason, paid, "a quick read call gave no read");
        if paid == PAID_CALLS {
            return (Some(Err(reason)), seen);
        }
    }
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
    // No limit: the read ends once the state no longer wants it (`StillWanted`).
    ready_on(hosts, &order.repo, &order.host, None).await
}

/// Machine `host`, once it is up and holds `repo`'s clone, waiting while it is down until
/// `until` (none: no limit).
pub(super) async fn ready_on(
    hosts: &mut HostTokens,
    repo: &RepoName,
    host: &HostName,
    until: Option<tokio::time::Instant>,
) -> Result<Ready, String> {
    loop {
        match hosts.rating_host_on(repo, Some(host)) {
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
                let changed = match until {
                    Some(until) => tokio::time::timeout_at(until, hosts.changed())
                        .await
                        .map_err(|_| format!("host {host} stayed down"))?,
                    None => hosts.changed().await,
                };
                if !changed {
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
async fn read_diff(ready: &Ready, on: On<'_>) -> Step<(String, bool)> {
    let order = on.order;
    let (Some(_), Some(diff)) = (
        fetch_argv(order.n, &order.base),
        diff_argv(&order.base, &order.head),
    ) else {
        return Step::Failed(format!(
            "the PR's base {:?} or head {:?} is no name git takes",
            order.base, order.head
        ));
    };
    match fetch_at_head(
        ready,
        on.fetches,
        &order.host,
        (order.n, &order.base, &order.head),
    )
    .await
    {
        Fetched::AtHead => {}
        Fetched::Moved => return Step::Failed(HEAD_MOVED.to_owned()),
        Fetched::Lost => return Step::Lost,
        Fetched::Failed(reason) => return Step::Failed(reason),
    }
    let hooks = crate::domain::path_on(&ready.tools.home, NO_HOOKS);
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

/// The lines of the PR's diff from `base` to `head` that a review thread may name, read in
/// `ready`'s clone after a fetch of both; none when the read failed. A diff over the output cap
/// keeps every hunk whose header line was read whole, with the added lines of it that arrived:
/// a subset of the diff's lines, so a thread past the cut goes into the summary rather than
/// fail the review.
pub(super) async fn diff_lines_at(
    ready: &Ready,
    base: &str,
    head: &str,
) -> Option<crate::domain::deep_review::DiffLines> {
    let words = hunks_argv(base, head)?;
    let hooks = crate::domain::path_on(&ready.tools.home, NO_HOOKS);
    let mut argv = vec!["git".to_owned()];
    argv.extend(words);
    let exec = git_exec(hardened(argv, &hooks), &ready.clone, GIT_TIMEOUT);
    let (out, early) = collect(&ready.client, exec, DIFF_OUTPUT).await;
    let text = String::from_utf8_lossy(&out.stdout);
    let read = match early {
        // Its last line may be cut: only lines that ended are read.
        Some(Early::OverCap) => text.rsplit_once('\n').map_or("", |(whole, _)| whole),
        None if !out.late && out.code == Some(0) => &text,
        _ => {
            tracing::info!(head, "the diff's lines did not read: no thread is sent");
            return None;
        }
    };
    Some(crate::domain::deep_review::diff_lines(read))
}

/// What a fetch of a PR's head and base came to.
pub(super) enum Fetched {
    /// The fetched head is the commit asked for.
    AtHead,
    /// The PR was pushed since: its fetched head is another commit.
    Moved,
    /// The host went.
    Lost,
    /// Why the fetch or the head's read failed.
    Failed(String),
}

/// Fetches PR #`n`'s head and its base `base` into `ready`'s clone on `host` (`pr_ref::fetch_argv`,
/// hardened, the host user's `gh` as the credential helper over HTTPS only), holding the clone's
/// lock in `locks`, then reads whether the fetched head is `head`. The quick read and the deep
/// review share it: both must read the commit the user listed, never one pushed after.
pub(super) async fn fetch_at_head(
    ready: &Ready,
    locks: &FetchLocks,
    host: &HostName,
    (n, base, head): (u32, &str, &str),
) -> Fetched {
    let Some(fetch) = fetch_argv(n, base) else {
        return Fetched::Failed(format!("the PR's base {base:?} is no name git takes"));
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
        Step::Lost => return Fetched::Lost,
        Step::Failed(reason) => return Fetched::Failed(format!("origin did not read: {reason}")),
    };
    let mut argv = hardened_git(ready.tools.gh.as_deref().filter(|_| is_https(&url)), &hooks);
    argv.extend(fetch);
    let locked = locks.lock(host, &ready.clone).await;
    let ran = run(ready, argv, FETCH_TIMEOUT, SMALL_OUTPUT).await;
    drop(locked);
    match ran {
        Step::Done(_) => {}
        Step::Lost => return Fetched::Lost,
        Step::Failed(reason) => {
            return Fetched::Failed(format!("the PR did not fetch: {reason}"));
        }
    }
    let verify = owned(&[
        "git",
        "rev-parse",
        "--verify",
        &format!("{}^{{commit}}", pr_head_ref(n)),
    ]);
    match git(ready, verify, &hooks).await {
        Step::Done(oid) if oid.trim() == head => Fetched::AtHead,
        Step::Done(_) => Fetched::Moved,
        Step::Lost => Fetched::Lost,
        Step::Failed(reason) => Fetched::Failed(format!("the PR's head did not read: {reason}")),
    }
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
pub async fn drop_pr_ref(hosts: HostTokens, fetches: FetchLocks, repo: RepoName, n: u32) {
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
        let deleting = fetches.lock(&host, &ready.clone).await;
        let deleted = git(&ready, argv, &hooks).await;
        drop(deleting);
        match deleted {
            Step::Done(_) => tracing::info!(%repo, n, %host, "the PR head's ref is deleted"),
            Step::Lost => tracing::info!(%repo, n, %host, "the host went during the ref's delete"),
            Step::Failed(reason) => {
                tracing::warn!(%repo, n, %host, reason, "the PR head's ref was not deleted");
            }
        }
    }
}
