//! One rating: a `claude -p` call through the helper of the Item's host, with the rater's call
//! and the prompt on stdin (spec §3, Rating), and the result checked against the rater's
//! rules. The rules, the call and the prompt are `domain::rating`'s, its argv, environment
//! and stream read `domain::cli_agent`'s; this module makes the call ([`run_print`], the one
//! exec of every `-p` call).
//!
//! A try fails with a reason: a refused or failed call, a timeout, an exit with no result, a
//! result that is not JSON, `is_error`, no `structured_output`, or a rating that breaks a
//! rule. The second try's prompt quotes the first one's reason. A helper that goes during a
//! call is no try: the call runs again, the same try, once the host is back.
//!
//! Also the engine's check that `origin` has a branch (the cherry-pick and resume branches,
//! Ruling B-T2f), a fixed `git ls-remote` through the same helper, its read of the clone's
//! CODEOWNERS at `origin/HEAD` (`{reviewers}`), a fixed `git show`, and its count of the
//! clone's tracked files ([`big_repo`], spec §8.3), a fixed `git ls-files -z` ([`git`], which the
//! setup read lists the clone's paths with too). Each try's
//! prompt is fenced by a new id from the system's random source ([`fence_id`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

use crate::domain::cli_agent::SessionLock;
use crate::domain::cli_agent::agent_seen;
use crate::domain::repo_asks::codeowners_of;
use crate::domain::routing::{self, BIG_REPO_ARGV, BIG_REPO_FILES, FenceId};
use crate::domain::text::quote;
use crate::domain::{
    AgentCall, AgentResult, BranchCheck, COST_CAP_STOP, CliAgent, HostTools, Rating, RatingRules,
    RepoName, WorkOutcome, branch_check_argv, branch_listed, parse_rating, rating_object, validate,
};
use crate::host::protocol::{Exec, Stream};
use crate::host::{ExecEvent, HostClient, HostError, HostTokens, RatingHost};

/// How many tries a rating has: the first, and one retry with the first one's reason.
const TRIES: usize = 2;

/// How many times the host may go during one try before the try counts as failed (Ruling
/// B-T3f): each loss re-runs a paid call.
const HOST_LOSSES: usize = 3;

/// Why a rating fails when no host holds the Item's clone.
pub(crate) const NO_CLONE: &str = "no local clone";

/// Why a try fails when its request would be over the helper's line cap.
const PROMPT_TOO_LARGE: &str = "the prompt is over the 32 MiB line cap";

/// The most stdout a rating call may write; more is a failed try (a result object is a few
/// KiB).
const MAX_RESULT_BYTES: usize = 16 * 1024 * 1024;

/// The CLI every `-p` call runs.
const AGENT: CliAgent = CliAgent::Claude;

/// How long one of the engine's fixed `git` calls (the branch check, the CODEOWNERS read)
/// may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// The most output the branch check reads.
const MAX_LIST_BYTES: usize = 1024 * 1024;

/// The most of a CODEOWNERS file the engine reads (GitHub reads at most 3 MiB of one).
const MAX_CODEOWNERS_BYTES: usize = 3 * 1024 * 1024;

/// One rating call, as the Run built it for one try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateCall {
    /// The Item's clone on its host.
    pub cwd: PathBuf,
    /// `rater_call`'s call.
    pub call: AgentCall,
    /// The tools of the clone's host, for the call's environment.
    pub tools: HostTools,
    /// `rater_prompt`'s prompt, for stdin.
    pub prompt: String,
    /// What the rating is checked against.
    pub rules: RatingRules,
    /// How long the call may run: `RATER_TIMEOUT`, shorter in tests.
    pub timeout: Duration,
}

/// What one try came to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one per call, moved once into the rating's result: never held in bulk"
)]
pub enum Try {
    /// A rating that passed the rules.
    Rated(Rating),
    /// A failed try, with its reason.
    Refused(String),
    /// The call's cost cap ended it ([`COST_CAP_STOP`]): the rating fails at once, with no
    /// second try (A6: it was paid).
    Stopped(String),
    /// The helper went during the call: not a try.
    HostLost,
}

/// The `type` of a stream's last line, with its `subtype` (`system/task_summary`), for the log
/// of a call that gave no result object: what "no result line" alone does not say.
fn last_line_type(stdout: &str) -> String {
    let Some(last) = stdout.lines().rfind(|line| !line.trim().is_empty()) else {
        return "none".to_owned();
    };
    let Ok(line) = serde_json::from_str::<Value>(last) else {
        return "not JSON".to_owned();
    };
    let field = |key: &str| line.get(key).and_then(Value::as_str);
    match (field("type"), field("subtype")) {
        (Some(kind), Some(subtype)) => format!("{kind}/{subtype}"),
        (Some(kind), None) => kind.to_owned(),
        (None, _) => "no type".to_owned(),
    }
}

/// A new fence id for one try's prompt (spec §1): 8 bytes of the system's random source, so no
/// text written before the try can know it.
///
/// # Errors
/// The random source failed: the try fails with that reason rather than send a fixed id.
pub fn fence_id() -> Result<FenceId, String> {
    let mut bytes = [0_u8; 8];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("the system's random source failed: {error}"))?;
    Ok(FenceId::from_bytes(bytes))
}

/// Rates one Item: two tries, the second made by `make` with the first one's reason, but a cost
/// cap stop ends it at once ([`Try::Stopped`]) (a `make`
/// that fails, with no fence id, ends the rating with its own reason, no call made). `host`
/// gives the client of the Item's host, waiting while it is down, and `None` once no host
/// holds the clone. A try the helper's exit cut short runs again, as it was, on the next
/// client `host` gives, up to [`HOST_LOSSES`] times: the third loss ends the try as a
/// failed one, so a helper that goes during every call cannot re-run a paid call forever.
/// Beside the rating (or the last try's reason, or [`NO_CLONE`]): the `workspace.usage` of the last
/// call whose stream carried the account's windows ([`agent_seen`]).
pub async fn rate(
    mut host: impl AsyncFnMut() -> Option<HostClient>,
    make: impl Fn(Option<&str>) -> Result<RateCall, String>,
) -> (Result<Rating, String>, Option<WorkOutcome>) {
    let mut refused: Option<String> = None;
    let mut seen = None;
    for _ in 0..TRIES {
        let call = match make(refused.as_deref()) {
            Ok(call) => call,
            // No try can be made (the random source failed): the rating ends with that
            // reason, which is no refusal of an answer for a retry to quote.
            Err(reason) => {
                tracing::warn!(reason, "a rating try could not be made");
                return (Err(reason), seen);
            }
        };
        let mut losses = 0;
        let reason = loop {
            let Some(client) = host().await else {
                return (Err(NO_CLONE.to_owned()), seen);
            };
            let (tried, agent) = rate_once(&client, &call).await;
            seen = agent.or(seen);
            match tried {
                Try::Rated(rating) => return (Ok(rating), seen),
                Try::Refused(reason) => break reason,
                Try::Stopped(reason) => {
                    tracing::info!(cwd = %call.cwd.display(), reason, "a rating stopped at its cost cap");
                    return (Err(reason), seen);
                }
                Try::HostLost => {
                    losses += 1;
                    if losses == HOST_LOSSES {
                        break format!("the host was lost {HOST_LOSSES} times during this rating");
                    }
                    tracing::info!(cwd = %call.cwd.display(), losses, "the host went during a rating: it runs again");
                }
            }
        };
        tracing::info!(cwd = %call.cwd.display(), reason, "a rating try failed");
        refused = Some(reason);
    }
    (Err(refused.unwrap_or_default()), seen)
}

/// One `claude -p` call through a host's helper, as the rater, the QA author and the design
/// check make it: the call, the host's tools (its environment), the prompt on stdin, and how
/// long it may run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrintCall {
    /// Where it runs: the clone, or a Worker's worktree.
    pub cwd: PathBuf,
    /// The call: its argv and environment are [`AGENT`]'s.
    pub call: AgentCall,
    /// The tools of the host it runs on.
    pub tools: HostTools,
    /// The prompt, for stdin.
    pub prompt: String,
    /// How long it may run.
    pub timeout: Duration,
    /// The agent's session lock the call runs under (a reviewer's, P2 Task 7): its variables
    /// over the call's own, and each it unsets. None for the other calls.
    pub lock: Option<SessionLock>,
}

/// Why a [`run_print`] gave no result object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PrintFailure {
    /// The call failed, with its reason (a refusal, a timeout, an exit with no result).
    Refused(String),
    /// It ran past its timeout.
    TimedOut,
    /// The helper went during the call: it may run again.
    HostLost,
}

/// Runs `call` on `client`'s helper once, with [`AGENT`]'s argv and environment: the result
/// object of its stdout, or the [`PrintFailure`] why there is none; and beside it, whichever
/// way the call ended, the `workspace.usage` of the stdout that arrived ([`agent_seen`]: none
/// without the account's windows). What the object says (`is_error`, `structured`) is the
/// caller's. The stdout cap stays 16 MiB: the `--verbose` stream holds every message and tool
/// result of the call, and a rater reads a few files.
pub(crate) async fn run_print(
    client: &HostClient,
    call: &PrintCall,
) -> (Result<AgentResult, PrintFailure>, Option<WorkOutcome>) {
    let mut env = AGENT.env(&call.call.tools, &call.tools);
    if let Some(lock) = &call.lock {
        env.env.extend(lock.env());
        for name in lock.env_remove() {
            if !env.env_remove.contains(&name) {
                env.env_remove.push(name);
            }
        }
    }
    let exec = Exec {
        env: env.env,
        env_remove: env.env_remove,
        stdin: Some(STANDARD.encode(&call.prompt)),
        ..Exec::fixed(AGENT.argv(&call.call), &call.cwd, call.timeout)
    };
    let (out, early) = collect(client, exec, MAX_RESULT_BYTES).await;
    let refused = |reason: String| Err(PrintFailure::Refused(reason));
    let ended = match early {
        Some(Early::OverCap) => refused("claude wrote over 16 MiB of output".to_owned()),
        Some(Early::Lost) => Err(PrintFailure::HostLost),
        Some(Early::Refused(HostError::TooLarge { .. })) => refused(PROMPT_TOO_LARGE.to_owned()),
        Some(Early::Refused(error)) => refused(format!("the call failed: {error}")),
        None if out.late => Err(PrintFailure::TimedOut),
        None => Ok((out.code, out.signal)),
    };
    let (stdout, stderr) = (out.stdout, out.stderr);
    let text = String::from_utf8_lossy(&stdout);
    let output = AGENT.read_output(&text);
    let agent = agent_seen(&call.call, &output);
    if let (Ok((code, signal)), Err(reason)) = (&ended, &output.result) {
        tracing::warn!(
            cwd = %call.cwd.display(),
            ?code,
            ?signal,
            stdout_bytes = stdout.len(),
            last_line_type = %last_line_type(&text),
            stderr_tail = %String::from_utf8_lossy(&stderr),
            reason,
            "a claude -p call ended with no result object"
        );
    }
    let result = ended.and_then(|(code, signal)| {
        output
            .result
            .map_err(|reason| PrintFailure::Refused(no_result(code, signal, &stderr, &reason)))
    });
    (result, agent)
}

/// How long the usage window's probe may run ([C8]: about 2 s).
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

/// The usage window's probe ([`Work::ReadWindows`], spec §8.7) on the rating host of `repo`
/// under its Tie `tie`:
/// one [`routing::probe_call`] in its clone, [`routing::PROBE_PROMPT`] on stdin. Its outcome
/// carries the `workspace.usage` its stream wrote (a call that ended at its rate limit reads the
/// limited window as used up, `cli_agent`), and why it read no week: a host that is down or
/// holds no clone, a call that failed with no event, a stream that named no week. Never
/// waits for a host: a start it holds goes unread instead.
///
/// [`Work::ReadWindows`]: crate::domain::Work::ReadWindows
pub(super) async fn read_windows(
    hosts: HostTokens,
    repo: RepoName,
    tie: crate::domain::repo_setup::MachineTie,
) -> WorkOutcome {
    // P5-C14: on the repository's Tie, whose machine's account the window is.
    let (client, clone, tools) = match hosts.rating_host_tied(&repo, &tie) {
        RatingHost::Ready {
            clone,
            client,
            tools,
            ..
        } => (client, clone, tools),
        RatingHost::Down { host } => return windows_unread(format!("{host} is down")),
        RatingHost::Unfit { reason, .. } => return windows_unread(reason),
        RatingHost::NoClone => return windows_unread("no host holds a clone".to_owned()),
    };
    let call = PrintCall {
        cwd: clone,
        call: routing::probe_call(),
        tools: *tools,
        prompt: routing::PROBE_PROMPT.to_owned(),
        timeout: PROBE_TIMEOUT,
        lock: None,
    };
    let (read, agent) = run_print(&client, &call).await;
    let week = matches!(
        &agent,
        Some(WorkOutcome::Agent {
            seven_day: Some(_),
            ..
        })
    );
    let failed = (!week).then(|| match read {
        Err(PrintFailure::Refused(reason)) => reason,
        Err(PrintFailure::TimedOut) => "the probe ran past its timeout".to_owned(),
        Err(PrintFailure::HostLost) => "the host went during the probe".to_owned(),
        Ok(_) => "the probe's reading names no week".to_owned(),
    });
    if let Some(reason) = &failed {
        tracing::info!(%repo, reason, "the usage window's probe read no week");
    }
    WorkOutcome::WindowsRead {
        agent: agent.map(Box::new),
        failed,
    }
}

/// A probe that did not run: no reading, and why.
fn windows_unread(reason: String) -> WorkOutcome {
    tracing::info!(reason, "the usage window's probe did not run");
    WorkOutcome::WindowsRead {
        agent: None,
        failed: Some(reason),
    }
}

/// One try of `call` on `client`'s helper, and the `workspace.usage` its stream carried.
pub async fn rate_once(client: &HostClient, call: &RateCall) -> (Try, Option<WorkOutcome>) {
    let print = PrintCall {
        cwd: call.cwd.clone(),
        call: call.call.clone(),
        tools: call.tools.clone(),
        prompt: call.prompt.clone(),
        timeout: call.timeout,
        lock: None,
    };
    let (read, agent) = run_print(client, &print).await;
    let result = match read {
        Ok(result) => result,
        Err(PrintFailure::Refused(reason)) => return (Try::Refused(reason), agent),
        Err(PrintFailure::TimedOut) => {
            let reason = format!(
                "the rating ran past its {} timeout",
                duration_words(call.timeout)
            );
            return (Try::Refused(reason), agent);
        }
        Err(PrintFailure::HostLost) => return (Try::HostLost, agent),
    };
    // Outside the macro: `tracing` has a `Value` of its own.
    let usage = result.usage.clone().unwrap_or(Value::Null);
    let denials = Value::Array(result.permission_denials.clone());
    tracing::info!(
        cwd = %call.cwd.display(),
        cost_usd = result.cost_usd,
        %usage,
        permission_denials = %denials,
        is_error = result.is_error,
        "a rating call ended"
    );
    (checked(result, &call.rules), agent)
}

/// The try a result object comes to: a cost cap stop before any other reading of it.
fn checked(result: AgentResult, rules: &RatingRules) -> Try {
    if result.stopped_at_cost_cap() {
        return Try::Stopped(COST_CAP_STOP.to_owned());
    }
    let object = match rating_object(result) {
        Ok(object) => object,
        Err(reason) => return Try::Refused(reason),
    };
    match parse_rating(&object).and_then(|rating| validate(&rating, rules).map(|()| rating)) {
        Ok(rating) => Try::Rated(rating),
        Err(refusal) => Try::Refused(refusal.to_string()),
    }
}

/// Why a call whose stdout is no result object failed: its exit, and its last stderr line;
/// at exit 0, why the stream read none.
fn no_result(code: Option<i32>, signal: Option<i32>, stderr: &[u8], unread: &str) -> String {
    match (code, signal) {
        (Some(0), _) => unread.to_owned(),
        (Some(code), _) => format!("claude exited {code}{}", said(stderr)),
        (None, Some(signal)) => format!("claude ended on signal {signal}"),
        (None, None) => "claude ended with no exit code".to_owned(),
    }
}

/// Why a branch check did not run when the host is gone.
const HOST_UNREACHABLE: &str = "the host is unreachable";

/// Whether `origin` has `branch`, by the engine's fixed check ([`branch_check_argv`]) in the
/// clone at `cwd`. The branch is one argument and never a flag: callers pass a name
/// `cherry_pick_branch` or `resume_branch_of` gave. A check that could not ask `origin`
/// (`ls-remote` exited non-zero or ran out of time, the helper refused the call, the host
/// went) is [`BranchCheck::NotChecked`] with its reason, never "not listed" (Ruling B-T3e).
pub async fn branch_on_origin(client: &HostClient, cwd: &Path, branch: &str) -> BranchCheck {
    let check = match git(client, cwd, branch_check_argv(branch), MAX_LIST_BYTES).await {
        Git::Out(stdout) => {
            if branch_listed(&String::from_utf8_lossy(&stdout), branch) {
                BranchCheck::Listed
            } else {
                BranchCheck::NotListed
            }
        }
        Git::TooLong => BranchCheck::NotChecked("git ls-remote listed over 1 MiB".to_owned()),
        Git::TimedOut => BranchCheck::NotChecked(format!(
            "git ls-remote ran past {}",
            duration_words(GIT_TIMEOUT)
        )),
        Git::Failed { ended, stderr } => {
            BranchCheck::NotChecked(format!("git ls-remote {ended}{}", said(&stderr)))
        }
        Git::Lost => BranchCheck::NotChecked(HOST_UNREACHABLE.to_owned()),
        Git::Refused(error) => BranchCheck::NotChecked(error.to_string()),
    };
    if let BranchCheck::NotChecked(reason) = &check {
        tracing::warn!(branch, reason, "the branch check did not run");
    }
    check
}

/// The engine's fixed read of the clone's CODEOWNERS at its default branch, as `origin` last
/// told it (spec §2, `{reviewers}`): `git show origin/HEAD:.github/CODEOWNERS`.
#[must_use]
fn codeowners_argv() -> Vec<String> {
    ["git", "show", "origin/HEAD:.github/CODEOWNERS"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The logins and teams of the clone's CODEOWNERS at `origin/HEAD` ([`codeowners_argv`],
/// parsed by `repo_asks::codeowners_of`); none when the read fails (no such file or ref, no
/// git repository, a lost host), which is logged.
pub(crate) async fn codeowners(client: &HostClient, cwd: &Path) -> Vec<String> {
    match git(client, cwd, codeowners_argv(), MAX_CODEOWNERS_BYTES).await {
        Git::Out(stdout) => codeowners_of(&String::from_utf8_lossy(&stdout)),
        other => {
            tracing::info!(cwd = %cwd.display(), read = ?other, "no CODEOWNERS read: none");
            Vec::new()
        }
    }
}

/// A size read whose host went during it: no answer, so the next rating reads it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HostLostRead;

/// Whether the clone at `cwd` is big (spec §8.3, M2): more than [`BIG_REPO_FILES`] names in
/// [`BIG_REPO_ARGV`]'s NUL-ended list, or a list cut at its cap (1 MiB of names is far more
/// than that). A read that fails (no git repository, no `git`, a timeout, a refusal) is not
/// big, logged at warn: the caller keeps it for the Run, so it logs once (A17).
///
/// # Errors
/// [`HostLostRead`] when the host went during the read: the caller reads again next time.
#[expect(
    clippy::naive_bytecount,
    reason = "one count per repository and Run, of at most 1 MiB: no crate for it"
)]
pub(super) async fn big_repo(client: &HostClient, cwd: &Path) -> Result<bool, HostLostRead> {
    let argv = BIG_REPO_ARGV.map(str::to_owned).to_vec();
    match git(client, cwd, argv, MAX_LIST_BYTES).await {
        Git::Out(stdout) => Ok(stdout.iter().filter(|byte| **byte == 0).count() > BIG_REPO_FILES),
        Git::TooLong => Ok(true),
        Git::Lost => {
            tracing::info!(cwd = %cwd.display(), "the host went during the clone's size read: read again at the next rating");
            Err(HostLostRead)
        }
        other => {
            tracing::warn!(cwd = %cwd.display(), read = ?other, "the clone's tracked files did not read: it counts as not big");
            Ok(false)
        }
    }
}

/// The most output one of the engine's fixed `git diff` reads takes.
const MAX_DIFF_BYTES: usize = 1024 * 1024;

/// The stdout of the engine's fixed `git` read `argv` in `cwd` (the QA author's diff stat
/// and files); none when it did not read (a non-zero exit, a timeout, a lost host, a
/// refusal, over 1 MiB), which is logged.
pub(super) async fn git_read(client: &HostClient, cwd: &Path, argv: Vec<String>) -> Option<String> {
    match git(client, cwd, argv, MAX_DIFF_BYTES).await {
        Git::Out(stdout) => Some(String::from_utf8_lossy(&stdout).into_owned()),
        other => {
            tracing::info!(cwd = %cwd.display(), read = ?other, "a git read did not read");
            None
        }
    }
}

/// How one of the engine's fixed `git` calls ended.
#[derive(Debug)]
pub(super) enum Git {
    /// Exit 0, with its stdout.
    Out(Vec<u8>),
    /// Its stdout passed the cap.
    TooLong,
    /// It ran past [`GIT_TIMEOUT`].
    TimedOut,
    /// It exited non-zero or on a signal: how, and its stderr's tail.
    Failed { ended: String, stderr: Vec<u8> },
    /// The host went.
    Lost,
    /// The helper refused the call, or answered oddly.
    Refused(HostError),
}

/// Runs the fixed `argv` in the clone at `cwd`, with no prompt for credentials (no one is
/// there to answer one), [`GIT_TIMEOUT`] and a stdout cap of `max_bytes`.
pub(super) async fn git(
    client: &HostClient,
    cwd: &Path,
    argv: Vec<String>,
    max_bytes: usize,
) -> Git {
    git_in_env(client, cwd, argv, max_bytes, (BTreeMap::new(), Vec::new())).await
}

/// [`git`] with `env` set over the helper's environment and `env_remove` unset (a worktree
/// read under the agent's session lock, `work::checks`).
pub(super) async fn git_in_env(
    client: &HostClient,
    cwd: &Path,
    argv: Vec<String>,
    max_bytes: usize,
    (env, env_remove): (BTreeMap<String, String>, Vec<String>),
) -> Git {
    let mut env = env;
    env.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    let exec = Exec {
        env,
        env_remove,
        ..Exec::fixed(argv, cwd, GIT_TIMEOUT)
    };
    let (out, early) = collect(client, exec, max_bytes).await;
    match early {
        Some(Early::OverCap) => Git::TooLong,
        Some(Early::Lost) => Git::Lost,
        Some(Early::Refused(error)) => Git::Refused(error),
        None if out.late => Git::TimedOut,
        None if out.code == Some(0) => Git::Out(out.stdout),
        None => {
            let ended = out.code.map_or_else(
                || format!("ended on signal {}", out.signal.unwrap_or_default()),
                |code| format!("exited {code}"),
            );
            Git::Failed {
                ended,
                stderr: out.stderr,
            }
        }
    }
}

/// What a call printed and how it ended.
pub(super) struct Out {
    pub(super) stdout: Vec<u8>,
    /// Its last 4 KiB.
    pub(super) stderr: Vec<u8>,
    pub(super) code: Option<i32>,
    pub(super) signal: Option<i32>,
    pub(super) late: bool,
}

impl Out {
    /// Why `what` failed: stderr's last line, else how it ended.
    pub(super) fn why(&self, what: &str) -> String {
        last_line(&self.stderr).unwrap_or_else(|| {
            if self.late {
                format!("{what} ran past its timeout")
            } else if let Some(code) = self.code {
                format!("{what} exited {code}")
            } else {
                format!("{what} ended on signal {}", self.signal.unwrap_or_default())
            }
        })
    }
}

/// Why a call ended before its exit.
pub(super) enum Early {
    /// Its stdout passed the cap.
    OverCap,
    /// The host went.
    Lost,
    /// The helper refused the call, or answered oddly.
    Refused(HostError),
}

/// Runs `exec` on `client`'s helper to its end, its stdout at most `max`. An early end cancels the
/// call and says why: no exit was read then, and the [`Out`] holds what arrived before it.
pub(super) async fn collect(client: &HostClient, exec: Exec, max: usize) -> (Out, Option<Early>) {
    let mut stream = client.exec(exec);
    let mut out = Out {
        stdout: Vec::new(),
        stderr: Vec::new(),
        code: None,
        signal: None,
        late: false,
    };
    let early = loop {
        match stream.next().await {
            Some(Ok(ExecEvent::Out { stream, bytes })) => match stream {
                Stream::Stdout if out.stdout.len() + bytes.len() > max => {
                    break Some(Early::OverCap);
                }
                Stream::Stdout => out.stdout.extend(bytes),
                Stream::Stderr => keep_tail(&mut out.stderr, &bytes),
            },
            Some(Ok(ExecEvent::Exit {
                code,
                signal,
                timed_out,
            })) => {
                (out.code, out.signal, out.late) = (code, signal, timed_out);
                break None;
            }
            Some(Err(HostError::Gone { .. })) | None => break Some(Early::Lost),
            Some(Err(error)) => break Some(Early::Refused(error)),
        }
    };
    (out, early)
}

/// The last non-empty line of stderr, quoted; none when stderr is empty.
pub(super) fn last_line(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(|line| quote(line.trim()))
}

/// [`last_line`] as `": <line>"`, for the end of a reason; empty when stderr is.
pub(super) fn said(stderr: &[u8]) -> String {
    last_line(stderr).map_or_else(String::new, |line| format!(": {line}"))
}

/// Appends `bytes` to `tail`, keeping the last 4 KiB: enough for the last line a reason
/// quotes.
fn keep_tail(tail: &mut Vec<u8>, bytes: &[u8]) {
    const KEEP: usize = 4 * 1024;
    tail.extend_from_slice(bytes);
    if tail.len() > KEEP {
        tail.drain(..tail.len() - KEEP);
    }
}

/// `15 min`, or `2 s` for a duration that is no whole number of minutes.
pub(super) fn duration_words(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 60 && seconds.is_multiple_of(60) {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} s")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::{AGENT, Try, checked, duration_words, last_line_type, no_result};
    use crate::domain::{AgentResult, ItemNumber, RatingRules};

    fn rules() -> RatingRules {
        RatingRules::of_item(ItemNumber::Int(101))
    }

    /// The result object of a stream whose `result` line holds `fields`.
    fn result(fields: &serde_json::Value) -> AgentResult {
        let mut line = fields.clone();
        line["type"] = json!("result");
        AGENT.read_output(&format!("{line}\n")).result.unwrap()
    }

    #[test]
    fn a_result_without_structured_output_is_a_failed_try() {
        let try_ = checked(
            result(&json!({"is_error": false, "result": "done"})),
            &rules(),
        );
        assert_eq!(
            try_,
            Try::Refused("the result has no structured_output".to_owned())
        );
    }

    #[test]
    fn an_error_result_is_a_failed_try_with_its_text_quoted() {
        let try_ = checked(
            result(&json!({"is_error": true, "result": "é".repeat(400)})),
            &rules(),
        );
        let Try::Refused(reason) = try_ else {
            panic!("{try_:?}");
        };
        assert!(
            reason.starts_with("claude reported an error: é"),
            "{reason}"
        );
        assert!(reason.ends_with('…'), "{reason}");
    }

    #[test]
    fn an_object_that_is_no_rating_is_a_failed_try_with_the_schemas_words() {
        let signals = json!({"size": "one", "clarity": "named", "novelty": "edit",
            "risk": "none", "tests": "present"});
        let try_ = checked(
            result(&json!({"is_error": false,
                "structured_output": {"n": 101, "signals": signals}})),
            &rules(),
        );
        let Try::Refused(reason) = try_ else {
            panic!("{try_:?}");
        };
        assert!(
            reason.starts_with("the object does not fit the schema:"),
            "{reason}"
        );
    }

    #[test]
    fn an_exit_without_a_result_quotes_its_last_stderr_line() {
        let error = AGENT.read_output("").result.unwrap_err();
        assert_eq!(
            no_result(Some(1), None, b"first\nthe call failed\n\n", &error),
            "claude exited 1: the call failed"
        );
        assert_eq!(no_result(Some(1), None, b"", &error), "claude exited 1");
        assert_eq!(
            no_result(None, Some(9), b"", &error),
            "claude ended on signal 9"
        );
        assert_eq!(
            no_result(Some(0), None, b"", &error),
            "the stream ends with no result line"
        );
    }

    #[test]
    fn a_stream_with_no_result_names_its_last_lines_type() {
        let event = json!({"type": "rate_limit_event", "rate_limit_info": {}});
        let clear = json!({"type": "system", "subtype": "task_summary"});
        assert_eq!(last_line_type(""), "none");
        assert_eq!(last_line_type("{\"type\":\"result\",\"is_er"), "not JSON");
        assert_eq!(last_line_type("[1]\n"), "no type");
        assert_eq!(last_line_type(&format!("{event}\n")), "rate_limit_event");
        assert_eq!(
            last_line_type(&format!("{event}\n{{}}\n{clear}\n")),
            "system/task_summary"
        );
    }

    #[test]
    fn a_timeout_reads_in_minutes_or_seconds() {
        assert_eq!(duration_words(Duration::from_mins(15)), "15 min");
        assert_eq!(duration_words(Duration::from_secs(2)), "2 s");
        assert_eq!(duration_words(Duration::from_secs(90)), "90 s");
    }
}
