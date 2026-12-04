//! The push of a PR's screenshots (issue #131, [`Work::PushShots`]): the files the PR text's
//! markers name (`shots::files`), read from the Worker's worktree's `shots::SHOTS_DIR`, go to the
//! orphan branch `assets/pr-<n>` of the PR's repository, under `pr-<n>/`. It decides nothing:
//! the words, the URLs and the edit that follows are `domain::shots`' and `rules`'.
//!
//! Git's plumbing builds the branch without a checkout and without touching the worktree's
//! index or branches: `git hash-object -w --no-filters` writes each file as a blob (a file that
//! is not there is left out; a screenshot of the QA run comes as bytes in the order, `--stdin`), `git mktree` makes the tree of the files and the tree of the one
//! folder `pr-<n>`, `git commit-tree` with no `-p` makes a root commit of it (author and
//! committer `Jarvis`), and `git push` sends it as `+<commit>:refs/heads/assets/pr-<n>`: the
//! branch is Jarvis's own, so each upload replaces it. The push is the branch push's
//! (`publish::push_argv`): in the worktree, outside the agent's session lock, with no hook, with
//! the host user's credentials (`gh` for an `https` origin), `GIT_TERMINAL_PROMPT=0`, at most
//! `publish::PUSH_TIMEOUT`, after the pushing host's logins are read again
//! (`HostTokens::before_a_push`). Under the write guard nothing is written: not even a blob.
//!
//! [`Work::PushShots`]: crate::domain::Work::PushShots

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::checks::{Ready, ready};
use super::rate::{Early, collect};
use crate::domain::publish::{NO_HOOKS, PUSH_TIMEOUT, is_https, push_argv, refusal};
use crate::domain::shots::{self, SHOTS_DIR, ShotsOutcome};
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{HostName, ItemId, PrKey, RepoName, WorkOutcome};
use crate::host::HostTokens;
use crate::host::protocol::Exec;

/// The most of a git call's stdout read.
const MAX_GIT_BYTES: usize = 1024 * 1024;

/// The name and address of the screenshots' commit.
const AUTHOR: (&str, &str) = ("Jarvis", "jarvis@localhost");

/// One push of a PR's screenshots, as the actor builds it from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShotsOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository: the host of its clone pushes.
    pub repo: RepoName,
    /// Its Worker's name: the worktree that holds the screenshots.
    pub name: WorkerName,
    /// The machine the Item's work runs on; none: the first machine that holds the clone.
    pub host: Option<HostName>,
    /// The PR.
    pub key: PrKey,
    /// The PR's head branch, sent back for the edit.
    pub head: String,
    /// The PR's title, sent back for the edit.
    pub title: String,
    /// The PR's body, its markers as written.
    pub body: String,
    /// Screenshots of the QA run (issue #131): file name and bytes, read from the HUD's asset
    /// store by the actor. A marker that names one is pushed from these bytes, not from the
    /// worktree.
    pub qa: Vec<(String, Vec<u8>)>,
    /// `--write-guard`: nothing is written.
    pub write_guard: bool,
}

/// Pushes the screenshots `order`'s body names (see the module's doc): one
/// [`WorkOutcome::ShotsPushed`].
pub async fn push_shots(mut hosts: HostTokens, order: ShotsOrder) -> WorkOutcome {
    let files = shots::files(&order.body);
    let outcome = if order.write_guard {
        ShotsOutcome::Guarded
    } else if files.is_empty() {
        ShotsOutcome::NotRun("the PR text names no screenshot".to_owned())
    } else {
        match ready(&mut hosts, &order.repo, order.host.as_ref()).await {
            Ok(ready) => once(&hosts, &ready, &order, &files)
                .await
                .unwrap_or_else(ShotsOutcome::NotRun),
            Err(reason) => ShotsOutcome::NotRun(reason),
        }
    };
    tracing::info!(item = %order.item, outcome = ?outcome, "the screenshots' push ended");
    WorkOutcome::ShotsPushed {
        item: order.item,
        key: order.key,
        head: order.head,
        title: order.title,
        body: order.body,
        outcome,
    }
}

/// One push on `ready` of `files`: each one the worktree holds, as a root commit of the folder
/// `pr-<n>`, onto `assets/pr-<n>`.
async fn once(
    hosts: &HostTokens,
    ready: &Ready,
    order: &ShotsOrder,
    files: &[String],
) -> Result<ShotsOutcome, String> {
    let worktree = worktree_of(&ready.clone, &order.name);
    let number = order.key.number;
    let mut entries = String::new();
    let mut found = Vec::new();
    for file in files {
        let path = format!("{SHOTS_DIR}/{file}");
        let words = ["hash-object", "-w", "--no-filters", "--", path.as_str()];
        let qa = order.qa.iter().find(|(name, _)| name == file);
        let read = match qa {
            // `--stdin`: the QA run's bytes, never a file of the worktree.
            Some((_, bytes)) => {
                let words = ["hash-object", "-w", "--no-filters", "--stdin"];
                run(ready, &worktree, &words, Some(bytes)).await
            }
            None => run(ready, &worktree, &words, None).await,
        };
        match read {
            Ok(blob) => {
                let _ = writeln!(entries, "100644 blob {blob}\t{file}");
                found.push(file.clone());
            }
            Err(reason) => {
                tracing::info!(item = %order.item, file, reason, "a screenshot did not read");
            }
        }
    }
    if found.is_empty() {
        return Err(format!("none of them is in {SHOTS_DIR}"));
    }
    let inner = run(ready, &worktree, &["mktree"], Some(entries.as_bytes())).await?;
    let folder = format!("040000 tree {inner}\tpr-{number}\n");
    let tree = run(ready, &worktree, &["mktree"], Some(folder.as_bytes())).await?;
    let message = format!("Screenshots of PR #{number}");
    let commit = run(
        ready,
        &worktree,
        &["commit-tree", tree.as_str(), "-m", message.as_str()],
        None,
    )
    .await?;
    let url = run(
        ready,
        &worktree,
        &["remote", "get-url", "--push", "origin"],
        None,
    )
    .await?;
    let branch = shots::branch(number);
    let argv = push_argv(
        (ready.gh.as_deref(), is_https(&url)),
        &crate::domain::path_on(&ready.home, NO_HOOKS),
        // `+`: the branch is Jarvis's own; each upload replaces it.
        (&format!("+{commit}"), &branch),
        None,
    );
    hosts.before_a_push(&ready.host).await;
    let mut exec = Exec::fixed(argv, &worktree, PUSH_TIMEOUT);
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
    if out.code != Some(0) {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(refusal(&stdout, &stderr).unwrap_or_else(|| {
            out.code.map_or_else(
                || "git push ended on a signal".to_owned(),
                |code| format!("git push exited {code}"),
            )
        }));
    }
    Ok(ShotsOutcome::Pushed {
        files: found,
        version: tree.chars().take(12).collect(),
    })
}

/// One fixed `git` call in `worktree` (`-c core.fsmonitor=false`), `stdin` its input, the
/// commit's author and committer [`AUTHOR`]: its trimmed stdout, or why not.
async fn run(
    ready: &Ready,
    worktree: &Path,
    words: &[&str],
    stdin: Option<&[u8]>,
) -> Result<String, String> {
    let argv = ["git", "-c", "core.fsmonitor=false"]
        .into_iter()
        .chain(words.iter().copied())
        .map(str::to_owned)
        .collect();
    let (name, email) = AUTHOR;
    let env: BTreeMap<String, String> = [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("LC_ALL", "C"),
        ("GIT_AUTHOR_NAME", name),
        ("GIT_AUTHOR_EMAIL", email),
        ("GIT_COMMITTER_NAME", name),
        ("GIT_COMMITTER_EMAIL", email),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    let exec = Exec {
        env,
        stdin: stdin.map(|bytes| STANDARD.encode(bytes)),
        ..Exec::fixed(argv, worktree, PUSH_TIMEOUT)
    };
    let (out, early) = collect(&ready.client, exec, MAX_GIT_BYTES).await;
    let what = words.first().copied().unwrap_or("git");
    match early {
        Some(Early::Lost) => return Err(format!("host {} went", ready.host)),
        Some(Early::OverCap) => return Err(format!("git {what} printed over 1 MiB")),
        Some(Early::Refused(error)) => return Err(error.to_string()),
        None => {}
    }
    if out.late {
        return Err(format!("git {what} ran past its timeout"));
    }
    if out.code == Some(0) {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let said = stderr.lines().last().unwrap_or("").trim();
    Err(format!("git {what} failed: {said}"))
}
