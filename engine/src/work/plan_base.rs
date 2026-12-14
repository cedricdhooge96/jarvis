//! The code a plan is written and reviewed on, pinned (issue #91; the rules are
//! `domain::plan_base`'s): before a planner starts, [`pin`] fetches the repository's default
//! branch (its name GitHub's, one `RepositoryId` read) into the clone's `origin/<branch>` with
//! the host user's credentials (`publish::fetch_once`, as a conflict round's base), reads its
//! commit and makes or moves the planner's worktree to it. The plan reviewer takes the same
//! worktree with [`pinned`]: its `HEAD`, never fetched again, so both name one commit; it pins
//! one first only when none is there (a plan stored before this rule). The user's checkout is
//! only the clone these `git` calls run in: its branch, its `HEAD` and its files never move.
//!
//! The Worker's worktree on the Item's own branch (issue #89, `domain::plan_base`): before a
//! Worker's start whose branch the Setup's pattern named, [`make_worktree`] makes the worktree
//! on it (the clone's branch when there, else a new one at the fetched default branch), so
//! `claude --worktree` takes it and the Worker makes no branch. A take over's Worker starts on
//! the bot's branch only while it is still at the head the user took over ([`branch_head`]).
//!
//! A review item's deep review (Task 17b) shares the planner's make-or-move, [`at_commit`],
//! through [`for_review`]: a head in the repository itself is moved to and cleaned of an
//! earlier run's untracked files; a head that runs no code (a fork's) goes into a worktree made
//! afresh, checked out with no filter driver of the user's config and with symlinks as plain
//! files (`plan_base::untrusted_checkout`), so the fork's `.gitattributes` runs no program of the
//! user's and a reviewer's read cannot follow a link to the user's files.
//!
//! Every `git` call runs hardened (`clean_up::hardened`: no hook, no file monitor): a
//! `post-checkout` hook of the repository must not run with the user's rights.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::checks::{Ready, ready};
use super::patiently;
use super::publish::fetch_once;
use super::rate::{Git, git_in_env, said};
use crate::domain::clean_up::{PRUNE_ARGV, hardened};
use crate::domain::plan_base::{
    CLEAN_ARGV, CONFIG_NAMES_ARGV, HEAD_ARGV, PlanBase, UNTRUSTED_ENV, add_argv, branch_list_argv,
    commit_argv, filter_drivers, move_argv, remove_argv, untrusted_checkout, worktree_on_argv,
};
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

/// Makes the worktree of the Worker `name` on `branch`, the Item's own branch (see the module's
/// doc), on `host`; nothing when the worktree is there (an escalation's, a retry's).
///
/// # Errors
///
/// Why it is not made: the host is not ready, the default branch did not read or fetch, or a
/// `git` call failed.
pub(super) async fn make_worktree(
    hosts: &HostTokens,
    github: &GithubClient,
    (repo, host): (&RepoName, Option<&HostName>),
    name: &WorkerName,
    branch: &str,
) -> Result<(), String> {
    let mut hosts = hosts.clone();
    let ready = ready(&mut hosts, repo, host).await?;
    let worktree = worktree_of(&ready.clone, name);
    if is_there(&ready.client, &worktree).await? {
        return Ok(());
    }
    // A worktree removed by hand stays registered: prune it before the add.
    run(&ready, &ready.clone, PRUNE_ARGV.map(str::to_owned).to_vec()).await?;
    let listed = run(&ready, &ready.clone, branch_list_argv(branch)).await?;
    let argv = if listed.is_empty() {
        let default = default_branch(github, repo).await?;
        fetch_once(&ready, &default)
            .await
            .map_err(|reason| format!("the default branch {default} did not fetch: {reason}"))?;
        let argv = commit_argv(&default).ok_or_else(|| format!("{default} is no branch name"))?;
        let read = run(&ready, &ready.clone, argv).await?;
        let base = PlanBase::of(&default, &read)
            .ok_or_else(|| format!("origin/{default} names no commit: {read}"))?;
        worktree_on_argv(&worktree, branch, Some(&base.commit))
    } else {
        worktree_on_argv(&worktree, branch, None)
    };
    run(&ready, &ready.clone, argv).await?;
    tracing::info!(%name, branch, "the Worker's worktree is made on the Item's own branch");
    Ok(())
}

/// The commit `branch` of `repo` is at on its origin now, fetched on `host` (none: the first
/// machine that holds the clone) into the clone's `origin/<branch>`, as [`make_worktree`]
/// fetches a base. A take over's start reads it to refuse a head pushed after the user's press.
///
/// # Errors
///
/// Why it did not read: the host is not ready, the fetch failed, or a `git` call failed.
pub(super) async fn branch_head(
    hosts: &HostTokens,
    (repo, host): (&RepoName, Option<&HostName>),
    branch: &str,
) -> Result<String, String> {
    let mut hosts = hosts.clone();
    let ready = ready(&mut hosts, repo, host).await?;
    fetch_once(&ready, branch)
        .await
        .map_err(|reason| format!("the branch {branch} did not fetch: {reason}"))?;
    let argv = commit_argv(branch).ok_or_else(|| format!("{branch} is no branch name"))?;
    let read = run(&ready, &ready.clone, argv).await?;
    PlanBase::of(branch, &read)
        .map(|base| base.commit)
        .ok_or_else(|| format!("origin/{branch} names no commit: {read}"))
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
    let worktree = at_commit(ready, name, &base.commit).await?;
    tracing::info!(%name, branch, commit = base.commit, "the planner's worktree is pinned");
    Ok(Pinned {
        base,
        worktree,
        host: ready.host.clone(),
    })
}

/// The worktree of `name` on `ready`'s clone, made at `commit`, or moved there with its branch
/// `worktree-<name>` when it is there: a planner's pin, and a deep review run again on its
/// worktree ("Deep review again"). Neither writes in it, so the move drops nothing of the
/// user's.
///
/// # Errors
///
/// Why not: the worktree did not read, or a `git` call failed.
pub(super) async fn at_commit(
    ready: &Ready,
    name: &WorkerName,
    commit: &str,
) -> Result<PathBuf, String> {
    let worktree = worktree_of(&ready.clone, name);
    if is_there(&ready.client, &worktree).await? {
        run(ready, &worktree, move_argv(name, commit)).await?;
    } else {
        // A worktree removed by hand stays registered: prune it before the add.
        run(ready, &ready.clone, PRUNE_ARGV.map(str::to_owned).to_vec()).await?;
        run(ready, &ready.clone, add_argv(&worktree, name, commit)).await?;
    }
    Ok(worktree)
}

/// The deep review's worktree of `name` at `commit` (a PR's head). A head in the repository
/// itself is [`at_commit`] with what an earlier run left untracked removed
/// (`plan_base::CLEAN_ARGV`), so its checks start from the head's tree. An `untrusted` head (a
/// fork's, or one whose fork state was not read) goes into a worktree made afresh, checked out
/// with no filter driver and no symlink (`plan_base::untrusted_checkout`).
///
/// # Errors
///
/// As [`at_commit`], or the config's names did not read.
pub(super) async fn for_review(
    ready: &Ready,
    name: &WorkerName,
    commit: &str,
    untrusted: bool,
) -> Result<PathBuf, String> {
    if !untrusted {
        let worktree = at_commit(ready, name, commit).await?;
        run(ready, &worktree, CLEAN_ARGV.map(str::to_owned).to_vec()).await?;
        return Ok(worktree);
    }
    let worktree = worktree_of(&ready.clone, name);
    if is_there(&ready.client, &worktree).await? {
        run(ready, &ready.clone, remove_argv(&worktree)).await?;
    }
    run(ready, &ready.clone, PRUNE_ARGV.map(str::to_owned).to_vec()).await?;
    let names = run(
        ready,
        &ready.clone,
        CONFIG_NAMES_ARGV.map(str::to_owned).to_vec(),
    )
    .await?;
    let argv = untrusted_checkout(add_argv(&worktree, name, commit), &filter_drivers(&names));
    let env = UNTRUSTED_ENV
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    run_in(ready, &ready.clone, argv, env).await?;
    Ok(worktree)
}

/// Whether `worktree` holds its `.git`.
async fn is_there(client: &HostClient, worktree: &Path) -> Result<bool, String> {
    client
        .read(&crate::domain::path_on(worktree, ".git"), 4096)
        .await
        .map(|found| found.is_some())
        .map_err(|error| format!("the worktree did not read: {error}"))
}

/// One hardened `git` call `argv` in `cwd` on `ready`'s host: its trimmed stdout, or why not.
async fn run(ready: &Ready, cwd: &Path, argv: Vec<String>) -> Result<String, String> {
    run_in(ready, cwd, argv, BTreeMap::new()).await
}

async fn run_in(
    ready: &Ready,
    cwd: &Path,
    argv: Vec<String>,
    env: BTreeMap<String, String>,
) -> Result<String, String> {
    let hooks = crate::domain::path_on(&ready.home, NO_HOOKS);
    let words = argv
        .get(1..3)
        .map(|words| words.join(" "))
        .unwrap_or_default();
    let call = hardened(argv, &hooks);
    match git_in_env(&ready.client, cwd, call, MAX_GIT_BYTES, (env, Vec::new())).await {
        Git::Out(stdout) => Ok(String::from_utf8_lossy(&stdout).trim().to_owned()),
        Git::Lost => Err(format!("host {} went", ready.host)),
        Git::TooLong => Err(format!("git {words} printed too much")),
        Git::TimedOut => Err(format!("git {words} ran past its timeout")),
        Git::Failed { ended, stderr } => Err(format!("git {words} {ended}{}", said(&stderr))),
        Git::Refused(error) => Err(error.to_string()),
    }
}
