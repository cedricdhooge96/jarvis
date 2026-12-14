//! The Checks step's I/O ([`Work::RunChecks`], user-flow spec §6.2 step 8, P1 Task 9): on the
//! host of the repository's clone, in the Worker's worktree (`<clone>/.claude/worktrees/<name>`),
//! the engine's fixed `git` reads first (`HEAD`, the status, the diff's paths against the merge
//! base of `origin/HEAD`, or of `refs/remotes/origin/<base>` only for an order with a PR's base:
//! a deep review), then each command `checks::commands_for` names for those paths, one
//! by one through the helper's `command` frame, stopping at the first that fails. Each command
//! runs with no shell, at most `checks::CHECK_TIMEOUT` (the helper kills its process group
//! past it), under the agent's session lock (`SessionLock::env`, `env_remove`; Ruling R23: the
//! scripts are the agent's to edit), and only the tail of its output travels. The rules are
//! the domain's (`domain::checks`, `rules`); this module sends one
//! [`WorkOutcome::ChecksRan`].
//!
//! Before the commit check and after the last command the run reads the worktree's ignored
//! files with the clean up's own status read (`clean_up::status_argv`, Ruling R46): what was
//! there before is the agent's, what the commands wrote the engine's; `WorkOutcome::ChecksRan`
//! carries both (`clean_up::IgnoredRead`), so the clean up after the merge counts the agent's
//! only. A host lost during the run keeps the first try's read before.
//!
//! The commit check comes before the install, which may write files: a worktree whose `HEAD`
//! is not the agent's commit, or that holds changes not committed (a tracked file's, or an
//! untracked file's that `.gitignore` does not ignore: Ruling R26), runs nothing
//! (`ChecksResult::Uncommitted`). So a check that rewrites a tracked file (a lockfile, a
//! formatter) makes the next run such a fix round. The engine's `git` reads in the worktree run
//! with `-c core.fsmonitor=false` (an agent-written hook must not run) and under the lock. The
//! Setup's files to copy are no change (`repo_setup::copied_in`, which the clean up shares):
//! they are put in on purpose and never committed. A diff that does not read runs every Part's
//! checks (`checks::every_command`): a change is never let through on a read that failed.
//!
//! What no fix round fixes is `ChecksResult::NotRun`, after one try: a program not found on the
//! host's command `PATH`, a command past its timeout, a worktree that is gone, a host down past
//! [`HOST_WAIT`], or one lost [`HOST_LOSSES`] times (each loss starts the run over).
//!
//! An own command step (user-flow P4 Task 5, D13) runs the same way, with the one command as
//! the Setup's only Check (the install and the files to copy kept, no Part,
//! [`own_command_setup`]), and sends one [`WorkOutcome::OwnCommandRan`].
//!
//! [`Work::RunChecks`]: crate::domain::Work::RunChecks

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::rate::{Git, git_in_env, said};
use super::workers::session_lock;
use crate::domain::checks::{
    CHECK_TIMEOUT, ChecksResult, DIRTY_PATHS, commands_for, every_command,
};
use crate::domain::clean_up::{IgnoredRead, ignored_files, status_argv};
use crate::domain::cli_agent::SessionLock;
use crate::domain::repo_setup::{Command, ResolvedSetup, copied_in};
use crate::domain::worker::{WorkerName, sha12, worktree_of};
use crate::domain::{HostName, ItemId, OwnStepId, RepoName, WorkOutcome};
use crate::host::protocol::{CommandCall, OutputKeep};
use crate::host::{HostClient, HostError, HostTokens, RatingHost};

/// How long the run waits for the host of the clone while it is down.
pub const HOST_WAIT: Duration = Duration::from_mins(5);

/// How many times the host may go during one run before it is not run.
const HOST_LOSSES: usize = 3;

/// The most of a `git` read's stdout the run takes (the diff's paths).
const MAX_GIT_BYTES: usize = 4 * 1024 * 1024;

/// One run of the checks, as the actor builds it from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecksOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository: the host of its clone runs the commands.
    pub repo: RepoName,
    /// Its Worker's name: the worktree the change is in.
    pub name: WorkerName,
    /// The commit the agent named.
    pub sha: String,
    /// The repository's Setup: its install, Checks and Parts.
    pub setup: ResolvedSetup,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
    /// The branch a PR merges into (a review item's deep review): the Parts touched are read
    /// against its fetched `origin/<base>`. None: `origin/HEAD`, the default branch.
    pub base: Option<String>,
    /// When the wait for the clone's host ends; none: [`HOST_WAIT`] from each try's start.
    pub until: Option<tokio::time::Instant>,
}

/// Runs the checks of `order` (see the module's doc): one [`WorkOutcome::ChecksRan`].
pub async fn run_checks(hosts: HostTokens, order: ChecksOrder) -> WorkOutcome {
    let (result, ignored, changed) = run(hosts, &order).await;
    match &result {
        ChecksResult::Passed => {
            tracing::info!(item = %order.item, sha = order.sha, "the checks passed");
        }
        other => {
            tracing::info!(item = %order.item, sha = order.sha, result = ?other, "the checks did not pass");
        }
    }
    WorkOutcome::ChecksRan {
        item: order.item,
        sha: order.sha,
        result,
        ignored,
        changed,
    }
}

/// One run of an own command step (user-flow P4 Task 5, D13, [`Work::RunOwnCommand`]): the
/// Checks' run of [`own_command_setup`]'s Setup, sent as one [`WorkOutcome::OwnCommandRan`].
///
/// [`Work::RunOwnCommand`]: crate::domain::Work::RunOwnCommand
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnCommandOrder {
    /// The own step.
    pub step: OwnStepId,
    /// The run: the Item, its Worker's worktree, the commit and the command's Setup.
    pub checks: ChecksOrder,
}

/// The Setup an own command runs with: the repository's install and files to copy (the
/// worktree is as the Checks see it), the one command as its only Check, no Part.
#[must_use]
pub fn own_command_setup(mut setup: ResolvedSetup, command: Command) -> ResolvedSetup {
    setup.checks.value = vec![command];
    setup.parts.value = Vec::new();
    setup
}

/// Runs the own command of `order` as the Checks run: one [`WorkOutcome::OwnCommandRan`].
pub async fn run_own_command(hosts: HostTokens, order: OwnCommandOrder) -> WorkOutcome {
    let (result, ignored, _) = run(hosts, &order.checks).await;
    tracing::info!(item = %order.checks.item, step = %order.step, sha = order.checks.sha, result = ?result, "an own command ran");
    WorkOutcome::OwnCommandRan {
        item: order.checks.item,
        step: order.step,
        sha: order.checks.sha,
        result,
        ignored,
    }
}

/// The host of the clone once it is up: its name, the clone, its live client, the session
/// lock of a session there and its `gh` (the publish's credential helper, `work::publish`).
pub(super) struct Ready {
    pub(super) host: HostName,
    pub(super) clone: PathBuf,
    pub(super) client: HostClient,
    lock: SessionLock,
    pub(super) gh: Option<PathBuf>,
    /// The host user's home folder.
    pub(super) home: PathBuf,
}

/// The host went during a step of the run.
struct Lost;

/// The run, again from the host's wait after each loss, and the worktree's ignored files
/// before and after its commands (Ruling R46; none when they did not read). The read before is
/// the first try's: what a lost try's commands wrote is the engine's, not the agent's. And the
/// paths the change touches, as its diff read them (user-flow P4 Task 3; none when it did not
/// read).
async fn run(
    mut hosts: HostTokens,
    order: &ChecksOrder,
) -> (ChecksResult, Option<IgnoredRead>, Option<Vec<String>>) {
    let mut before = None;
    for _ in 0..HOST_LOSSES {
        let until = order
            .until
            .unwrap_or_else(|| tokio::time::Instant::now() + HOST_WAIT);
        let ready = match ready_until(&mut hosts, &order.repo, order.host.as_ref(), until).await {
            Ok(ready) => ready,
            Err(reason) => return (ChecksResult::NotRun(reason), None, None),
        };
        let mut changed = None;
        match once(&ready, order, &mut before, &mut changed).await {
            Ok((result, after)) => {
                let ignored = before.map(|before| IgnoredRead { before, after });
                return (result, ignored, changed);
            }
            Err(Lost) => {
                tracing::info!(item = %order.item, "the host went during the checks: they run again");
            }
        }
    }
    let lost = format!("the host was lost {HOST_LOSSES} times during the checks");
    (ChecksResult::NotRun(lost), None, None)
}

/// The host of `repo`'s clone once it is up, waiting at most [`HOST_WAIT`] while it is down:
/// the Item's machine `host` when it holds the clone (P3 Task 7), else the first that does; why
/// not when it stays down, cannot run a session, holds no clone, or the hosts stopped.
pub(super) async fn ready(
    hosts: &mut HostTokens,
    repo: &RepoName,
    host: Option<&HostName>,
) -> Result<Ready, String> {
    ready_until(hosts, repo, host, tokio::time::Instant::now() + HOST_WAIT).await
}

/// [`ready`], its wait ending at `until`: a deep review's one deadline over all its waits.
pub(super) async fn ready_until(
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
                return Ok(Ready {
                    host,
                    clone,
                    client,
                    lock: session_lock(&tools.home),
                    gh: tools.gh,
                    home: tools.home,
                });
            }
            RatingHost::Down { host } => {
                tracing::info!(%repo, %host, "the checks wait for their host");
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

/// One run on `ready`: the ignored files the agent left (into `before`, once per run), the
/// commit check, the diff, then the commands; with what came of it, the ignored files after
/// the last command (none when no command ran, or they did not read); the diff's paths into
/// `changed`.
async fn once(
    ready: &Ready,
    order: &ChecksOrder,
    before: &mut Option<Vec<String>>,
    changed: &mut Option<Vec<String>>,
) -> Result<(ChecksResult, Option<Vec<String>>), Lost> {
    let worktree = worktree_of(&ready.clone, &order.name);
    let head = match read(ready, &worktree, &["rev-parse", "HEAD"]).await? {
        Ok(head) => head.trim().to_owned(),
        Err(reason) => {
            let gone = format!("the worktree {} is gone: {reason}", worktree.display());
            return Ok((ChecksResult::NotRun(gone), None));
        }
    };
    // Ruling R46: the agent's ignored files are what is there before the install writes any.
    if before.is_none() {
        *before = ignored(ready, &worktree).await?;
    }
    let result = commit_and_commands(ready, order, &worktree, &head, changed).await?;
    Ok(result)
}

/// The worktree's ignored files (`clean_up::ignored_files` of the clean up's own status read,
/// so the paths are spelled as it reads them); none when git did not read them.
async fn ignored(ready: &Ready, worktree: &Path) -> Result<Option<Vec<String>>, Lost> {
    let argv = status_argv();
    let words: Vec<&str> = argv.iter().skip(1).map(String::as_str).collect();
    Ok(match read(ready, worktree, &words).await? {
        Ok(status) => Some(ignored_files(&status)),
        Err(reason) => {
            tracing::info!(worktree = %worktree.display(), reason, "the ignored files did not read");
            None
        }
    })
}

/// The commit check at `head`, the diff (its paths into `changed`), then the commands in
/// `worktree`; with what came of it, the ignored files after the last command that ran (none
/// when none ran or they did not read: a host lost then keeps the result).
async fn commit_and_commands(
    ready: &Ready,
    order: &ChecksOrder,
    worktree: &Path,
    head: &str,
    changed_out: &mut Option<Vec<String>>,
) -> Result<(ChecksResult, Option<Vec<String>>), Lost> {
    // Changes not committed (Ruling R26): a tracked file's, and an untracked file's that
    // `.gitignore` does not ignore (a new file not added). An ignored one (an install's output)
    // is none; nor is one a run of the checks wrote and the repository ignores.
    // `--untracked-files=normal`: an agent's `status.showUntrackedFiles` cannot hide a file.
    let status = ["status", "--porcelain=v1", "-z", "--untracked-files=normal"];
    let dirty = match read(ready, worktree, &status).await? {
        Ok(status) => changed_paths(&status)
            .into_iter()
            .filter(|path| !copied_in(path, &order.setup.files_to_copy.value))
            .collect::<Vec<_>>(),
        Err(reason) => {
            let unread = format!(
                "git status did not read in {}: {reason}",
                worktree.display()
            );
            return Ok((ChecksResult::NotRun(unread), None));
        }
    };
    if !dirty.is_empty() || !at_commit(head, &order.sha) {
        let head = sha12(head).to_owned();
        return Ok((ChecksResult::Uncommitted { head, dirty }, None));
    }
    // `-z`: a path with a sign git quotes comes as it is.
    let range = match &order.base {
        Some(base) => format!("refs/remotes/origin/{base}...HEAD"),
        None => "origin/HEAD...HEAD".to_owned(),
    };
    let diff = ["diff", "-z", "--name-only", "--no-renames", range.as_str()];
    let commands = match read(ready, worktree, &diff).await? {
        Ok(paths) => {
            let changed: Vec<String> = paths
                .split('\0')
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
                .collect();
            let commands = commands_for(&order.setup, &changed);
            *changed_out = Some(changed);
            commands
        }
        Err(reason) => {
            tracing::info!(item = %order.item, reason, "the diff did not read: every part's checks run");
            every_command(&order.setup)
        }
    };
    let mut result = ChecksResult::Passed;
    for command in &commands {
        if let Some(ended) = run_one(ready, worktree, command).await? {
            result = ended;
            break;
        }
    }
    if commands.is_empty() {
        return Ok((result, None));
    }
    // What the commands wrote is the engine's (Ruling R46). A host lost now keeps the result:
    // with no read after, a file they wrote counts as the agent's next time, which asks.
    let after = ignored(ready, worktree).await.ok().flatten();
    Ok((result, after))
}

/// Whether the worktree's `head` (40 hex) is the agent's commit `sha` (its short form, or the
/// whole).
fn at_commit(head: &str, sha: &str) -> bool {
    sha.len() >= 7 && head.starts_with(&sha.to_ascii_lowercase())
}

/// One fixed `git` read in `worktree`: its stdout, or why not; [`Lost`] when the host went.
async fn read(
    ready: &Ready,
    worktree: &Path,
    words: &[&str],
) -> Result<Result<String, String>, Lost> {
    // The worktree is the agent's to write: a `core.fsmonitor` it set must not run (its
    // program would run outside the agent's session), and the read runs under the lock.
    let call = ["git", "-c", "core.fsmonitor=false"]
        .into_iter()
        .chain(words.iter().copied())
        .map(str::to_owned)
        .collect();
    let env = (ready.lock.env(), ready.lock.env_remove());
    Ok(
        match git_in_env(&ready.client, worktree, call, MAX_GIT_BYTES, env).await {
            Git::Out(stdout) => Ok(String::from_utf8_lossy(&stdout).into_owned()),
            Git::Lost => return Err(Lost),
            Git::TooLong => Err("its output is over 4 MiB".to_owned()),
            Git::TimedOut => Err("it ran past its timeout".to_owned()),
            Git::Failed { ended, stderr } => Err(format!("git {ended}{}", said(&stderr))),
            Git::Refused(error) => Err(error.to_string()),
        },
    )
}

/// The paths `git status --porcelain=v1 -z` lists (`XY <path>` entries, NUL-ended; a rename's
/// or a copy's entry followed by its old path, which is skipped), at most [`DIRTY_PATHS`].
fn changed_paths(status: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut entries = status.split('\0').filter(|entry| !entry.is_empty());
    while let Some(entry) = entries.next() {
        let renamed = matches!(entry.as_bytes().first(), Some(b'R' | b'C'));
        if let Some(path) = entry.get(3..).filter(|path| !path.is_empty()) {
            paths.push(path.to_owned());
        }
        if renamed {
            entries.next();
        }
    }
    paths.truncate(DIRTY_PATHS);
    paths
}

/// Runs `command` in `worktree`: none when it passed; else what the run came to.
async fn run_one(
    ready: &Ready,
    worktree: &Path,
    command: &Command,
) -> Result<Option<ChecksResult>, Lost> {
    let call = CommandCall {
        argv: command.words().to_vec(),
        cwd: worktree.to_path_buf(),
        timeout_ms: u64::try_from(CHECK_TIMEOUT.as_millis()).unwrap_or(u64::MAX),
        env: ready.lock.env(),
        env_remove: ready.lock.env_remove(),
        stdin: None,
        output: OutputKeep::Tail,
    };
    let exit = match ready.client.command(call).await {
        Ok(exit) => exit,
        Err(HostError::Gone { .. }) => return Err(Lost),
        Err(error) => {
            return Ok(Some(ChecksResult::NotRun(format!(
                "`{command}` did not run on host {}: {error}",
                ready.host
            ))));
        }
    };
    if let Some(reason) = exit.not_run {
        return Ok(Some(ChecksResult::NotRun(format!(
            "{reason} (host {})",
            ready.host
        ))));
    }
    if exit.timed_out {
        return Ok(Some(ChecksResult::NotRun(format!(
            "`{command}` ran past its {} minute timeout and was killed",
            CHECK_TIMEOUT.as_secs() / 60
        ))));
    }
    if exit.code == Some(0) {
        return Ok(None);
    }
    Ok(Some(ChecksResult::Failed {
        command: command.to_string(),
        code: exit.code,
        tail: exit.tail,
    }))
}

#[cfg(test)]
mod tests {
    use super::{at_commit, changed_paths};

    #[test]
    fn a_status_lists_each_path_once_and_skips_a_renames_old_path() {
        let status = " M src/a.ts\0R  new name.ts\0old name.ts\0?? caf\u{e9}.txt\0";
        assert_eq!(
            changed_paths(status),
            ["src/a.ts", "new name.ts", "caf\u{e9}.txt"]
        );
        assert_eq!(changed_paths(""), Vec::<String>::new());
        // A short entry or one cut inside a character never panics.
        assert_eq!(changed_paths("M\0\u{e9}\u{e9}"), Vec::<String>::new());
    }

    #[test]
    fn a_short_sha_names_its_head() {
        let head = "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567";
        assert!(at_commit(head, "3f9a2c1"));
        assert!(at_commit(head, "3F9A2C1D4E5F"));
        assert!(at_commit(head, head));
        assert!(!at_commit(head, "3f9a2c2"));
        // Too short to name one commit.
        assert!(!at_commit(head, "3f9a"));
    }
}
