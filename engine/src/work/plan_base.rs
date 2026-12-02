//! The code a plan is written and reviewed on, pinned (issue #91; the rules are
//! `domain::plan_base`'s): before a planner starts, [`pin`] fetches the repository's default
//! branch (its name GitHub's, one `RepositoryId` read) into the clone's `origin/<branch>` with
//! the host user's credentials (`publish::fetch_once`, as a conflict round's base), reads its
//! commit and makes or moves the planner's worktree to it. The plan reviewer takes the same
//! worktree with [`pinned`]: its `HEAD`, never fetched again, so both name one commit; it pins
//! one first only when none is there (a plan stored before this rule). The user's checkout is
//! only the clone these `git` calls run in: its branch, its `HEAD` and its files never move.
//!
//! Every `git` call runs hardened (`clean_up::hardened`: no hook, no file monitor): a
//! `post-checkout` hook of the repository must not run with the user's rights.

use std::path::{Path, PathBuf};

use super::checks::{Ready, ready};
use super::patiently;
use super::publish::fetch_once;
use super::rate::{Git, git, said};
use crate::domain::clean_up::{PRUNE_ARGV, hardened};
use crate::domain::plan_base::{HEAD_ARGV, PlanBase, add_argv, commit_argv, move_argv};
use crate::domain::publish::NO_HOOKS;
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{CallKind, HostName, RepoName};
use crate::github::GithubClient;
use crate::github::pr::repository_id;
use crate::host::{HostClient, HostTokens};

/// The most of a `git` call's stdout a pin reads.
const MAX_GIT_BYTES: usize = 64 * 1024;

/// A pinned worktree: the commit it is at, the worktree, and the machine that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pinned {
    /// The default branch and its commit.
    pub(super) base: PlanBase,
    /// The planner's worktree, at [`Pinned::base`]'s commit.
    pub(super) worktree: PathBuf,
    /// The machine of the clone.
    pub(super) host: HostName,
}

/// Fetches `repo`'s default branch on `host` (none: the first machine that holds the clone)
/// and pins the worktree of the planner `name` at its commit (see the module's doc).
///
/// # Errors
///
/// Why it is not pinned: the default branch did not read on GitHub, the host is not ready, the
/// fetch failed, or a `git` call failed.
pub(super) async fn pin(
    hosts: &HostTokens,
    github: &GithubClient,
    (repo, host): (&RepoName, Option<&HostName>),
    name: &WorkerName,
) -> Result<Pinned, String> {
    let branch = default_branch(github, repo).await?;
    let mut hosts = hosts.clone();
    let ready = ready(&mut hosts, repo, host).await?;
    pin_on(&ready, &branch, name).await
}

/// The worktree of the planner `name` as the plan reviewer reads it: the commit its `HEAD` is
/// at, with no fetch; [`pin`] when it is not there.
///
/// # Errors
///
/// As [`pin`], or its `HEAD` did not read.
pub(super) async fn pinned(
    hosts: &HostTokens,
    github: &GithubClient,
    (repo, host): (&RepoName, Option<&HostName>),
    name: &WorkerName,
) -> Result<Pinned, String> {
    let branch = default_branch(github, repo).await?;
    let mut hosts = hosts.clone();
    let ready = ready(&mut hosts, repo, host).await?;
    let worktree = worktree_of(&ready.clone, name);
    if !is_there(&ready.client, &worktree).await? {
        return pin_on(&ready, &branch, name).await;
    }
    let head = run(&ready, &worktree, HEAD_ARGV.map(str::to_owned).to_vec()).await?;
    let base = PlanBase::of(&branch, &head)
        .ok_or_else(|| format!("the planner's worktree is at no commit: {head}"))?;
    Ok(Pinned {
        base,
        worktree,
        host: ready.host,
    })
}

/// The default branch of `repo` as GitHub names it (the clone's `origin/HEAD` is what it was at
/// the clone; `work::publish` reads it the same way).
async fn default_branch(github: &GithubClient, repo: &RepoName) -> Result<String, String> {
    patiently(github, None, || {
        repository_id(github, repo, CallKind::UserRead)
    })
    .await
    .map(|ids| ids.default_branch)
    .map_err(|reason| format!("the default branch did not read: {reason}"))
}

/// The fetch of `branch` on `ready`, its commit read, and the planner's worktree made or moved
/// there.
async fn pin_on(ready: &Ready, branch: &str, name: &WorkerName) -> Result<Pinned, String> {
    fetch_once(ready, branch)
        .await
        .map_err(|reason| format!("the default branch {branch} did not fetch: {reason}"))?;
    let argv = commit_argv(branch).ok_or_else(|| format!("{branch} is no branch name"))?;
    let read = run(ready, &ready.clone, argv).await?;
    let base = PlanBase::of(branch, &read)
        .ok_or_else(|| format!("origin/{branch} names no commit: {read}"))?;
    let worktree = worktree_of(&ready.clone, name);
    if is_there(&ready.client, &worktree).await? {
        run(ready, &worktree, move_argv(name, &base.commit)).await?;
    } else {
        // A worktree removed by hand stays registered: prune it before the add.
        run(ready, &ready.clone, PRUNE_ARGV.map(str::to_owned).to_vec()).await?;
        run(ready, &ready.clone, add_argv(&worktree, name, &base.commit)).await?;
    }
    tracing::info!(%name, branch, commit = base.commit, "the planner's worktree is pinned");
    Ok(Pinned {
        base,
        worktree,
        host: ready.host.clone(),
    })
}

/// Whether `worktree` holds its `.git`.
async fn is_there(client: &HostClient, worktree: &Path) -> Result<bool, String> {
    client
        .read(&crate::domain::path_on(worktree, ".git"), 4096)
        .await
        .map(|found| found.is_some())
        .map_err(|error| format!("the planner's worktree did not read: {error}"))
}

/// One hardened `git` call `argv` in `cwd` on `ready`'s host: its trimmed stdout, or why not.
async fn run(ready: &Ready, cwd: &Path, argv: Vec<String>) -> Result<String, String> {
    let hooks = crate::domain::path_on(&ready.home, NO_HOOKS);
    let words = argv
        .get(1..3)
        .map(|words| words.join(" "))
        .unwrap_or_default();
    match git(&ready.client, cwd, hardened(argv, &hooks), MAX_GIT_BYTES).await {
        Git::Out(stdout) => Ok(String::from_utf8_lossy(&stdout).trim().to_owned()),
        Git::Lost => Err(format!("host {} went", ready.host)),
        Git::TooLong => Err(format!("git {words} printed too much")),
        Git::TimedOut => Err(format!("git {words} ran past its timeout")),
        Git::Failed { ended, stderr } => Err(format!("git {words} {ended}{}", said(&stderr))),
        Git::Refused(error) => Err(error.to_string()),
    }
}
