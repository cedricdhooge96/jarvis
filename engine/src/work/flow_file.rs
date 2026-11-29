//! A repository's flow file on its clone (user-flow P4 Task 11, D18, D19): the read of
//! `.jarvis/flows.json` at `origin/<default branch>` ([`read`], [`Work::ReadFlowFile`]) and Save
//! to the repository ([`save`]). It decides nothing: what a read commits is `rules::file_card`'s,
//! the argvs are `domain::flow_file`'s and `domain::publish`'s.
//!
//! **The read** (C2, Ruling R31): the default branch's name from GitHub (the clone's
//! `origin/HEAD` may be unset or stale), one fetch of it through the publish's own
//! `publish::fetch_argv` (none when a publish just fetched it; nothing when the publish fetched
//! another base, [`flow_file::read_plan`]), then `git ls-tree` of the file at
//! `refs/remotes/origin/<default>` for its blob (an empty answer is "no file") and, when the blob
//! is not the one the engine named as known, `git cat-file blob` for its text (at most
//! `flow_file::MAX_FILE`). A failed fetch or read is a [`FileRead::Failed`] with git's reason,
//! never a block.
//!
//! **Save to the repository** (C3, D19, Ruling R35): on the user's click. Under the write guard
//! no object is written and nothing is pushed or opened: the answer holds the "would push" and
//! "would open a PR" lines (`guard::holds`). Else the default branch from GitHub, the clone's git
//! user name and email (none: [`SaveError::NoIdentity`]), a fetch of the default branch, then the
//! plumbing commit with no index at all: `hash-object -w --stdin` of the text (on stdin, never on
//! a command line), the `.jarvis` tree and the root tree each made with `mktree -z` from the
//! base's `ls-tree -z`, and `commit-tree -p origin/<default>`, so the working tree, the clone's
//! index and its git folder are never touched. A tree equal to the base's is
//! [`SaveError::AlreadySaved`]; a plumbing step that fails is [`SaveError::ExportOnly`]
//! (`flow_file::EXPORT_ONLY`: that kind of clone offers Export only). Then the push of that
//! commit to the new branch `jarvis/flows-<first 12 hex of the commit>` (`publish::push_argv`:
//! no hook, no submodule, the user's credentials, no prompt) and the PR onto the default branch
//! (`publish::open_pr`).
//!
//! [`Work::ReadFlowFile`]: crate::domain::Work::ReadFlowFile

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::checks::{Ready, ready};
use super::patiently;
use super::publish::{OpenOrder, fetch_once, open_pr};
use super::rate::{Early, Git, collect, git, said};
use crate::domain::file_card::FileRead;
use crate::domain::flow::FlowsSaved;
use crate::domain::flow_file::{
    self, ALREADY_SAVED, EXPORT_ONLY, FILE_NAME, FOLDER, GUARDED_BRANCH, MAX_FILE, NO_IDENTITY,
    ReadPlan, SAVE_BODY, SAVE_MESSAGE, TreeEntry, blob_argv, blob_of, origin_ref, plumbing_argv,
    read_plan, save_branch, save_title, text_argv, tree_entry, tree_with,
};
use crate::domain::guard::holds;
use crate::domain::publish::{
    NO_HOOKS, PUSH_TIMEOUT, PrOpening, is_https, push_argv, refusal, would_open, would_push,
};
use crate::domain::{CallKind, RepoName, WorkOutcome};
use crate::github::GithubClient;
use crate::github::pr::repository_id;
use crate::host::HostTokens;
use crate::host::protocol::Exec;

/// The most of a plumbing call's stdout Save takes.
const MAX_GIT_BYTES: usize = 1024 * 1024;

/// One read of a repository's flow file, as the actor builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOrder {
    /// The repository: the first host that holds its clone reads.
    pub repo: RepoName,
    /// The blob the engine read last; its text is not read again.
    pub known: Option<String>,
    /// The base a publish fetched just before; none: the read fetches the default branch.
    pub after: Option<String>,
}

/// Reads `order`'s flow file (see the module's head): one [`WorkOutcome::FlowFileRead`].
pub async fn read(mut hosts: HostTokens, github: GithubClient, order: ReadOrder) -> WorkOutcome {
    let read = read_once(&mut hosts, &github, &order).await;
    if let FileRead::Failed(reason) = &read {
        tracing::warn!(repo = %order.repo, reason, "the flow file did not read");
    }
    WorkOutcome::FlowFileRead {
        repo: order.repo,
        read,
    }
}

/// The read of `order` (see [`read`]).
async fn read_once(hosts: &mut HostTokens, github: &GithubClient, order: &ReadOrder) -> FileRead {
    let default = match default_branch(github, &order.repo).await {
        Ok(default) => default,
        Err(reason) => return FileRead::Failed(reason),
    };
    let plan = read_plan(order.after.as_deref(), &default);
    if plan == ReadPlan::Nothing {
        return FileRead::NotRead;
    }
    let ready = match ready(hosts, &order.repo, None).await {
        Ok(ready) => ready,
        Err(reason) => return FileRead::Failed(reason),
    };
    if plan == ReadPlan::Fetch
        && let Err(reason) = fetch_once(&ready, &default).await
    {
        return FileRead::Failed(format!("the fetch of {default} failed: {reason}"));
    }
    let listed = match out(&ready, blob_argv(&default), MAX_GIT_BYTES).await {
        Ok(listed) => listed,
        Err(reason) => return FileRead::Failed(reason),
    };
    let Some(blob) = blob_of(&String::from_utf8_lossy(&listed)) else {
        return FileRead::Missing;
    };
    if order.known.as_deref() == Some(blob.as_str()) {
        return FileRead::Unchanged;
    }
    let bytes = match out(&ready, text_argv(&blob), MAX_FILE + 1).await {
        Ok(bytes) => bytes,
        Err(reason) => return FileRead::Failed(reason),
    };
    match String::from_utf8(bytes) {
        Ok(text) => FileRead::Found { blob, text },
        Err(_) => FileRead::Failed(format!("{} is not UTF-8 text", flow_file::PATH)),
    }
}

/// The repository's default branch as GitHub names it (a wait is sat out).
///
/// # Errors
/// GitHub's words when the read fails for good.
async fn default_branch(github: &GithubClient, repo: &RepoName) -> Result<String, String> {
    patiently(github, None, || {
        repository_id(github, repo, CallKind::UserRead)
    })
    .await
    .map(|ids| ids.default_branch)
    .map_err(|reason| format!("the default branch did not read: {reason}"))
}

/// One fixed `git` read in `ready`'s clone: its stdout, at most `max` bytes, or why not.
async fn out(ready: &Ready, argv: Vec<String>, max: usize) -> Result<Vec<u8>, String> {
    match git(&ready.client, &ready.clone, argv, max).await {
        Git::Out(stdout) => Ok(stdout),
        Git::Lost => Err(format!("host {} went", ready.host)),
        Git::TooLong => Err(format!("its output is over {} KiB", max / 1024)),
        Git::TimedOut => Err("it ran past its timeout".to_owned()),
        Git::Failed { ended, stderr } => Err(format!("git {ended}{}", said(&stderr))),
        Git::Refused(error) => Err(error.to_string()),
    }
}

/// One Save to the repository, as the actor builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOrder {
    /// The repository.
    pub repo: RepoName,
    /// The flow file's text (`flow_file::write` of the repository's own layer).
    pub text: String,
    /// `--write-guard`: nothing is written or pushed; the answer holds the "would …" lines.
    pub write_guard: bool,
}

/// Why Save to the repository did not save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// The plumbing commit failed on this kind of clone (C3): git's reason, for the log; the
    /// answer is [`EXPORT_ONLY`].
    ExportOnly(String),
    /// The clone has no git user name or email ([`NO_IDENTITY`], Ruling R35).
    NoIdentity,
    /// The commit's tree is the default branch's: the repository has this file ([`ALREADY_SAVED`]).
    AlreadySaved,
    /// The read, the fetch, the push or the PR failed: why.
    Failed(String),
}

/// Saves `order`'s flow file to its repository (see the module's head).
///
/// # Errors
/// A [`SaveError`].
pub async fn save(
    mut hosts: HostTokens,
    github: GithubClient,
    order: SaveOrder,
) -> Result<FlowsSaved, SaveError> {
    if order.write_guard {
        return Ok(guarded());
    }
    let ids = patiently(&github, None, || {
        repository_id(&github, &order.repo, CallKind::UserRead)
    })
    .await
    .map_err(|reason| SaveError::Failed(format!("the default branch did not read: {reason}")))?;
    let default = ids.default_branch.clone();
    let ready = ready(&mut hosts, &order.repo, None)
        .await
        .map_err(SaveError::Failed)?;
    for key in ["user.name", "user.email"] {
        let argv = ["git", "-c", "core.fsmonitor=false", "config", "--get", key]
            .map(str::to_owned)
            .to_vec();
        match out(&ready, argv, MAX_GIT_BYTES).await {
            Ok(value) if !String::from_utf8_lossy(&value).trim().is_empty() => {}
            _ => return Err(SaveError::NoIdentity),
        }
    }
    fetch_once(&ready, &default)
        .await
        .map_err(|reason| SaveError::Failed(format!("the fetch of {default} failed: {reason}")))?;
    let commit = plumbing(&ready, &default, &order.text).await?;
    let branch = save_branch(&commit);
    push(&hosts, &ready, &commit, &branch)
        .await
        .map_err(SaveError::Failed)?;
    let mut known = BTreeMap::from([(order.repo.clone(), ids)]);
    let title = save_title(&order.repo);
    let opened = open_pr(
        &github,
        &mut known,
        &OpenOrder {
            repo: &order.repo,
            branch: &branch,
            base: Some(&default),
            title: &title,
            body: SAVE_BODY,
        },
    )
    .await
    .map_err(SaveError::Failed)?;
    let (number, url) = match opened.0 {
        PrOpening::Created { number, url } | PrOpening::Found { number, url } => {
            (Some(u64::from(number)), Some(url))
        }
        PrOpening::Guarded => (None, None),
    };
    Ok(FlowsSaved {
        branch,
        number,
        url,
        held: Vec::new(),
    })
}

/// Save under the write guard: no object, no push, no PR; the "would …" lines the publish writes
/// for the same writes (`publish::would_push`, `publish::would_open`), each read through
/// `guard::holds` as a line the guard held.
fn guarded() -> FlowsSaved {
    let held: Vec<String> = [would_push(GUARDED_BRANCH), would_open(GUARDED_BRANCH)]
        .into_iter()
        .filter(|line| holds(line, true))
        .collect();
    for line in &held {
        tracing::info!(line, "the write guard held Save to the repository");
    }
    FlowsSaved {
        branch: GUARDED_BRANCH.to_owned(),
        number: None,
        url: None,
        held,
    }
}

/// C3's plumbing commit of `text` as `.jarvis/flows.json` on `origin/<default>`, with no index
/// at all: the blob (`hash-object -w`, the text on stdin), the `.jarvis` tree and the root tree
/// each made with `mktree` from the base's `ls-tree`, then `commit-tree`. The commit's oid.
///
/// # Errors
/// [`SaveError::AlreadySaved`] when the new tree is the base's; else
/// [`SaveError::ExportOnly`] with the step that failed and git's reason.
async fn plumbing(ready: &Ready, default: &str, text: &str) -> Result<String, SaveError> {
    let hooks = crate::domain::path_on(&ready.home, NO_HOOKS);
    let export_only = |reason: String| {
        tracing::warn!(reason, "the flow file's plumbing commit failed");
        SaveError::ExportOnly(reason)
    };
    let base_ref = format!("{}^{{commit}}", origin_ref(default));
    let base = step(ready, &hooks, &["rev-parse", "--verify", &base_ref], None)
        .await
        .map_err(export_only)?;
    let base = String::from_utf8_lossy(&base).trim().to_owned();
    let base_tree_ref = format!("{base}^{{tree}}");
    let base_tree = step(ready, &hooks, &["rev-parse", &base_tree_ref], None)
        .await
        .map_err(export_only)?;
    let base_tree = String::from_utf8_lossy(&base_tree).trim().to_owned();
    let blob = step(
        ready,
        &hooks,
        &["hash-object", "-w", "--no-filters", "--stdin"],
        Some(text.as_bytes()),
    )
    .await
    .map_err(export_only)?;
    let blob = String::from_utf8_lossy(&blob).trim().to_owned();
    let root = step(ready, &hooks, &["ls-tree", "-z", &base_tree], None)
        .await
        .map_err(export_only)?;
    let folder = match tree_entry(&root, FOLDER).filter(|entry| entry.kind == "tree") {
        Some(entry) => step(ready, &hooks, &["ls-tree", "-z", &entry.oid], None)
            .await
            .map_err(export_only)?,
        None => Vec::new(),
    };
    let file = TreeEntry {
        mode: "100644".to_owned(),
        kind: "blob".to_owned(),
        oid: blob,
    };
    let folder = step(
        ready,
        &hooks,
        &["mktree", "-z"],
        Some(&tree_with(&folder, FILE_NAME, &file)),
    )
    .await
    .map_err(export_only)?;
    let folder = TreeEntry {
        mode: "040000".to_owned(),
        kind: "tree".to_owned(),
        oid: String::from_utf8_lossy(&folder).trim().to_owned(),
    };
    let tree = step(
        ready,
        &hooks,
        &["mktree", "-z"],
        Some(&tree_with(&root, FOLDER, &folder)),
    )
    .await
    .map_err(export_only)?;
    let tree = String::from_utf8_lossy(&tree).trim().to_owned();
    if tree == base_tree {
        return Err(SaveError::AlreadySaved);
    }
    let commit = step(
        ready,
        &hooks,
        &["commit-tree", &tree, "-p", &base, "-m", SAVE_MESSAGE],
        None,
    )
    .await
    .map_err(export_only)?;
    Ok(String::from_utf8_lossy(&commit).trim().to_owned())
}

/// One plumbing call, with `stdin` when given: its stdout, or why not.
async fn step(
    ready: &Ready,
    hooks: &std::path::Path,
    words: &[&str],
    stdin: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let argv = plumbing_argv(hooks, words);
    let mut exec = Exec::fixed(argv, &ready.clone, PUSH_TIMEOUT);
    exec.env
        .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    exec.env.insert("LC_ALL".to_owned(), "C".to_owned());
    exec.stdin = stdin.map(|bytes| STANDARD.encode(bytes));
    let what = words.first().copied().unwrap_or("git");
    let (out, early) = collect(&ready.client, exec, MAX_GIT_BYTES).await;
    match early {
        Some(Early::Lost) => return Err(format!("host {} went during {what}", ready.host)),
        Some(Early::OverCap) => return Err(format!("git {what} printed over 1 MiB")),
        Some(Early::Refused(error)) => return Err(format!("git {what}: {error}")),
        None => {}
    }
    if out.late {
        return Err(format!("git {what} ran past its timeout"));
    }
    if out.code == Some(0) {
        return Ok(out.stdout);
    }
    Err(format!("git {what} failed{}", said(&out.stderr)))
}

/// The push of `commit` to the new branch `branch` of `origin`, with the user's credentials.
///
/// # Errors
/// git's reason.
async fn push(hosts: &HostTokens, ready: &Ready, commit: &str, branch: &str) -> Result<(), String> {
    let url = out(
        ready,
        [
            "git",
            "-c",
            "core.fsmonitor=false",
            "remote",
            "get-url",
            "--push",
            "origin",
        ]
        .map(str::to_owned)
        .to_vec(),
        MAX_GIT_BYTES,
    )
    .await
    .map_err(|reason| format!("origin did not read: {reason}"))?;
    let url = String::from_utf8_lossy(&url).trim().to_owned();
    let argv = push_argv(
        (ready.gh.as_deref(), is_https(&url)),
        &crate::domain::path_on(&ready.home, NO_HOOKS),
        (commit, branch),
        None,
    );
    // P5-C7 (N1, N2): directly before the push, the pushing host's logins read again, then one
    // account.
    hosts.before_a_push(&ready.host).await;
    let mut exec = Exec::fixed(argv, &ready.clone, PUSH_TIMEOUT);
    exec.env
        .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    exec.env.insert("LC_ALL".to_owned(), "C".to_owned());
    let (out, early) = collect(&ready.client, exec, MAX_GIT_BYTES).await;
    match early {
        Some(Early::Lost) => return Err(format!("host {} went during the push", ready.host)),
        Some(Early::OverCap) => return Err("git push printed over 1 MiB".to_owned()),
        Some(Early::Refused(error)) => return Err(error.to_string()),
        None => {}
    }
    if out.late {
        return Err("git push ran past its timeout".to_owned());
    }
    if out.code == Some(0) {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(refusal(&stdout, &stderr).unwrap_or_else(|| "git push failed".to_owned()))
}

/// The answer of a [`SaveError`]: [`EXPORT_ONLY`] for a plumbing that failed, the reason else.
#[must_use]
pub fn save_refusal(error: &SaveError) -> String {
    match error {
        SaveError::ExportOnly(_) => EXPORT_ONLY.to_owned(),
        SaveError::NoIdentity => NO_IDENTITY.to_owned(),
        SaveError::AlreadySaved => ALREADY_SAVED.to_owned(),
        SaveError::Failed(reason) => reason.clone(),
    }
}
