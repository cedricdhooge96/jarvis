//! The publish's I/O (user-flow spec §6.2 step 11, P1 Task 10): the push of a Worker's branch
//! ([`push`], [`Work::Push`]) on the host of the repository's clone, and the PR's open on GitHub
//! ([`open_pr`], [`request`] by login; the poll's task runs them for [`Work::OpenPr`], beside the card's
//! move). It decides nothing: what an outcome commits is `rules`', the words and the argv
//! are `domain::publish`'s.
//!
//! The push runs in the Worker's worktree (`<clone>/.claude/worktrees/<name>`), outside the
//! agent's session lock (whose git setting blocks every push), with no hook (`core.hooksPath`
//! the engine's unmade `publish::NO_HOOKS` folder, Ruling R34), only when `HEAD` is still the
//! commit the checks passed on (Ruling R35), with the host user's own credentials: an `ssh` origin through its key, an `https` one through `gh` as the credential
//! helper (fact F3). `GIT_TERMINAL_PROMPT=0` and `LC_ALL=C` (git's words are read), at most
//! `publish::PUSH_TIMEOUT`. Under the write guard nothing is pushed. Before any push the
//! repository's default branch is read from GitHub (`RefOf`, one read per push): a push onto it
//! does not run, nor one whose read failed for good, nor one onto the clone's `origin/HEAD`
//! (Rulings R45, R47b). The worktree's `HEAD` commit
//! goes onto [`PushOrder::onto`], the engine's own record of the branch, never the branch the
//! worktree's `HEAD` names (Ruling R41; a branch the Worker made is only named in the history,
//! issue #89): the Item's own branch (`publish::own_branch`) for a first
//! publish, the PR's head branch for a fix round (P1 Task 11: a Worker started on the PR's branch
//! works in a worktree of its own name), a conflict round's with a lease. A `HEAD` with no
//! commit beyond the clone's `origin/<default>` is not pushed (`PushOutcome::NoCommits`, issue
//! #90): the rules end the Item done without a PR or block it, by its Worker's report.
//!
//! One GitHub account (user-flow P5, P5-C7): directly before the `git push` runs, past the
//! default branch's read and the host's wait in `checks::ready`, the pushing host's logins are
//! read again (a `gh auth switch` is seen) and the push waits while the ticked hosts' logins
//! disagree (`HostTokens::before_a_push`); a running Item's push too. A read that does not
//! answer holds the push and is tried again: never a push on the last login read. Known limit: a push over an
//! `ssh` origin goes out as the user of the host's ssh key, which no `gh` login shows; Jarvis
//! does not try to detect it.
//!
//! The open first takes the head's open PR (a restart after the create, Review Focus 2): a
//! second is never opened. GitHub's waits are sat out ([`patiently`]); what fails for good is
//! the reason.
//!
//! The remote branch (P2 Task 9): after a first push git refused for the branch's other commits,
//! the branch's head and its open PR are read ([`read_branch`]); after a merge, the PR's head
//! branch is deleted unless the repository deletes it itself or it is gone ([`delete_head`]).
//!
//! [`Work::Push`]: crate::domain::Work::Push
//! [`Work::OpenPr`]: crate::domain::Work::OpenPr

use std::collections::BTreeMap;
use std::path::Path;

use super::checks::{Ready, ready};
use super::patiently;
use super::rate::{Early, Git, collect, git, said};
use crate::domain::ai_reviewer::AiReviewer;
use crate::domain::clean_up::{DEFAULT_BRANCH_ARGV, default_branch_of};
use crate::domain::pr_merge::BranchDeletion;
use crate::domain::pr_template::MAX_TEMPLATE_BYTES;
use crate::domain::publish::{
    NO_HOOKS, PUSH_TIMEOUT, PrOpening, PushOutcome, RemoteBranch, committed_on,
    default_branch_did_not_read, fetch_argv, is_https, onto_the_default, push_argv, refusal,
};
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{CallKind, HostName, ItemId, PrNodeId, RepoName, WorkOutcome, WriteOutcome};
use crate::github::pr::{
    Created, OpenPull, RepositoryIds, add_project_item, branch_head, create_pull_request,
    delete_branch, pull_request_of_head, repository_id, request_reviews_by_login,
    update_pull_request,
};
use crate::github::{GithubClient, add_assignees};
use crate::host::HostTokens;
use crate::host::protocol::Exec;

/// The most of a git call's stdout the push takes.
const MAX_GIT_BYTES: usize = 1024 * 1024;

/// One push, as the actor builds it from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository: the host of its clone pushes.
    pub repo: RepoName,
    /// Its Worker's name: the worktree whose branch goes.
    pub name: WorkerName,
    /// The commit the checks passed on: what is pushed, and what `HEAD` must still be.
    pub sha: String,
    /// The head the remote branch must still have (`--force-with-lease`); none for a plain push.
    pub expect: Option<String>,
    /// The branch pushed onto: the Item's own `worktree-<name>`, or a fix round's PR head branch;
    /// never the branch the worktree's `HEAD` names (Ruling R41).
    pub onto: String,
    /// `--write-guard`: nothing is pushed.
    pub write_guard: bool,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
    /// The Setup's PR template, its path in the repository (issue #88): read at the pushed
    /// commit and sent back with the push ([`PushOutcome::Pushed`]'s `template`).
    pub template: Option<String>,
}

/// Pushes the branch of `order` (see the module's doc): one [`WorkOutcome::Pushed`]. The
/// repository's default branch is read from `github` first ([`default_branch`]): a push onto it,
/// or one whose read failed for good, does not run (Rulings R45, R47b), under the write guard
/// too.
pub async fn push(mut hosts: HostTokens, github: GithubClient, order: PushOrder) -> WorkOutcome {
    let outcome = match default_branch(&github, &order).await {
        Ok(default) => match ready(&mut hosts, &order.repo, order.host.as_ref()).await {
            Ok(ready) => once(&hosts, &ready, &order, &default).await,
            Err(reason) => PushOutcome::NotRun(reason),
        },
        Err(reason) => PushOutcome::NotRun(reason),
    };
    tracing::info!(item = %order.item, outcome = ?outcome, "the push ended");
    WorkOutcome::Pushed {
        item: order.item,
        outcome,
    }
}

/// The default branch of `order`'s repository as GitHub names it (`RefOf`'s `defaultBranchRef`,
/// one read per push: the clone's `origin/HEAD` is what the default branch was at the clone,
/// and git never moves it), when the push may go onto `order.onto`.
///
/// # Errors
///
/// Why the push does not run: `order.onto` is that branch (Ruling R45), or the name did not
/// read (GitHub's words when the read fails for good, a wait is sat out; a repository that
/// names none), Ruling R47b.
async fn default_branch(github: &GithubClient, order: &PushOrder) -> Result<String, String> {
    let head = patiently(github, None, || {
        branch_head(github, &order.repo, &order.onto, CallKind::UserRead)
    })
    .await
    .map_err(|reason| default_branch_did_not_read(&reason))?;
    let default = head
        .default_branch
        .ok_or_else(|| default_branch_did_not_read(&format!("{} names none", order.repo)))?;
    match onto_the_default(&order.onto, &default) {
        Some(reason) => Err(reason),
        None => Ok(default),
    }
}

/// One push on `ready`: the worktree's head and `origin`'s push URL, then the push of that head
/// onto `order.onto` (Ruling R41: the branch the worktree's `HEAD` names plays no part), which
/// is not `default`, GitHub's name of the default branch ([`default_branch`]). A push onto the
/// clone's own default branch (`origin/HEAD`, when it names another: a stale one) is not run
/// either, a second check that needs no network (Rulings R45, R47b), under the write guard too.
async fn once(hosts: &HostTokens, ready: &Ready, order: &PushOrder, default: &str) -> PushOutcome {
    let worktree = worktree_of(&ready.clone, &order.name);
    let branch = order.onto.clone();
    // Ruling R45: never onto the repository's default branch, whichever path sent the push.
    let cloned = read(ready, &ready.clone, &DEFAULT_BRANCH_ARGV[1..])
        .await
        .ok()
        .and_then(|read| default_branch_of(&read));
    let refused = [Some(default), cloned.as_deref()]
        .into_iter()
        .flatten()
        .find_map(|default| onto_the_default(&branch, default));
    if let Some(reason) = refused {
        return PushOutcome::NotRun(reason);
    }
    if order.write_guard {
        return PushOutcome::Guarded { branch };
    }
    let head = match read(ready, &worktree, &["rev-parse", "HEAD"]).await {
        Ok(head) => head,
        Err(reason) => return PushOutcome::NotRun(format!("HEAD did not read: {reason}")),
    };
    // Ruling R35: only the commit the checks passed on goes to the PR.
    if order.sha.len() < 7 || !head.starts_with(&order.sha.to_ascii_lowercase()) {
        return PushOutcome::Moved {
            head,
            sha: order.sha.clone(),
        };
    }
    // Issue #90: a `HEAD` the default branch already holds has no commit a PR could carry, so
    // nothing is pushed; the rules read the Worker's report. A count that does not read (no
    // `origin/<default>` in the clone) pushes as before.
    let ahead = format!("refs/remotes/origin/{default}..HEAD");
    if order.expect.is_none()
        && read(ready, &worktree, &["rev-list", "--count", &ahead])
            .await
            .is_ok_and(|count| count == "0")
    {
        return PushOutcome::NoCommits { branch };
    }
    // Issue #89: a Worker that made a branch of its own is named in the history; its commit
    // still goes onto `branch` (Ruling R41).
    let other = read(ready, &worktree, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()
        .and_then(|read| committed_on(&read, &branch));
    let url = match read(ready, &worktree, &["remote", "get-url", "--push", "origin"]).await {
        Ok(url) => url,
        Err(reason) => return PushOutcome::NotRun(format!("origin did not read: {reason}")),
    };
    let argv = push_argv(
        (ready.gh.as_deref(), is_https(&url)),
        &crate::domain::path_on(&ready.home, NO_HOOKS),
        (&head, &branch),
        order.expect.as_deref(),
    );
    // P5-C7 (N1, N2): directly before the push, past every wait that can bring in a new login
    // (the default branch's read, the host's reconnect in `ready`): the pushing host's logins
    // read again, then one account. A running Item's push waits here too.
    hosts.before_a_push(&ready.host).await;
    let mut exec = Exec::fixed(argv, &worktree, PUSH_TIMEOUT);
    exec.env
        .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    exec.env.insert("LC_ALL".to_owned(), "C".to_owned());
    let (out, early) = collect(&ready.client, exec, MAX_GIT_BYTES).await;
    match early {
        Some(Early::Lost) => {
            return PushOutcome::NotRun(format!("host {} went during the push", ready.host));
        }
        Some(Early::OverCap) => {
            return PushOutcome::NotRun("git push printed over 1 MiB".to_owned());
        }
        Some(Early::Refused(error)) => return PushOutcome::NotRun(error.to_string()),
        None => {}
    }
    if out.late {
        return PushOutcome::NotRun(format!(
            "git push ran past its {} minute timeout",
            PUSH_TIMEOUT.as_secs() / 60
        ));
    }
    if out.code == Some(0) {
        let template = match order.template.as_deref() {
            Some(path) => template_at(ready, &worktree, &head, path).await,
            None => None,
        };
        return PushOutcome::Pushed {
            branch,
            head,
            committed_on: other,
            template,
        };
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let reason = refusal(&stdout, &stderr).unwrap_or_else(|| {
        out.code.map_or_else(
            || "git push ended on a signal".to_owned(),
            |code| format!("git push exited {code}"),
        )
    });
    PushOutcome::Refused { branch, reason }
}

/// One fetch of a PR's base branch before its conflict round, as the actor builds it (P1 Task 11,
/// Ruling R42).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository: the host of its clone fetches.
    pub repo: RepoName,
    /// The PR's base branch.
    pub base: String,
    /// The PR's head (12 characters) the round is for.
    pub head: String,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
}

/// Fetches `origin`'s `base` into the clone's `origin/<base>` (`publish::fetch_argv`): in the
/// clone, outside the session lock, with the host user's credentials (`gh` for an `https`
/// origin), `GIT_TERMINAL_PROMPT=0`, at most `publish::PUSH_TIMEOUT`. Under the write guard too:
/// it writes nothing outside the clone's remote-tracking refs. One [`WorkOutcome::BaseFetched`].
pub async fn fetch_base(mut hosts: HostTokens, order: FetchOrder) -> WorkOutcome {
    let outcome = match ready(&mut hosts, &order.repo, order.host.as_ref()).await {
        Ok(ready) => fetch_once(&ready, &order.base).await,
        Err(reason) => Err(reason),
    };
    if let Err(reason) = &outcome {
        tracing::warn!(item = %order.item, reason, "the base was not fetched");
    }
    WorkOutcome::BaseFetched {
        item: order.item,
        base: order.base,
        head: order.head,
        outcome,
    }
}

/// One fetch of `base` in `ready`'s clone.
pub(super) async fn fetch_once(ready: &Ready, base: &str) -> Result<(), String> {
    let url = read(ready, &ready.clone, &["remote", "get-url", "origin"])
        .await
        .map_err(|reason| format!("origin did not read: {reason}"))?;
    let argv = fetch_argv(
        (ready.gh.as_deref(), is_https(&url)),
        &crate::domain::path_on(&ready.home, NO_HOOKS),
        base,
    );
    let mut exec = Exec::fixed(argv, &ready.clone, PUSH_TIMEOUT);
    exec.env
        .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    exec.env.insert("LC_ALL".to_owned(), "C".to_owned());
    let (out, early) = collect(&ready.client, exec, MAX_GIT_BYTES).await;
    match early {
        Some(Early::Lost) => return Err(format!("host {} went during the fetch", ready.host)),
        Some(Early::OverCap) => return Err("git fetch printed over 1 MiB".to_owned()),
        Some(Early::Refused(error)) => return Err(error.to_string()),
        None => {}
    }
    if out.late {
        return Err("git fetch ran past its timeout".to_owned());
    }
    if out.code == Some(0) {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(refusal("", &stderr).unwrap_or_else(|| {
        out.code.map_or_else(
            || "git fetch ended on a signal".to_owned(),
            |code| format!("git fetch exited {code}"),
        )
    }))
}

/// The PR template at `path` in the commit `head` (issue #88): `git show <head>:<path>` in the
/// worktree, at most `pr_template::MAX_TEMPLATE_BYTES`; none when it does not read (no such
/// file, a path that is no file), and the PR body falls back to no template.
async fn template_at(ready: &Ready, worktree: &Path, head: &str, path: &str) -> Option<String> {
    let path = path.trim().trim_start_matches("./");
    if path.is_empty() {
        return None;
    }
    let object = format!("{head}:{path}");
    match read(ready, worktree, &["show", &object]).await {
        Ok(text) if text.len() <= MAX_TEMPLATE_BYTES => Some(text),
        Ok(_) => {
            tracing::info!(path, "the PR template is too long: the body follows none");
            None
        }
        Err(reason) => {
            tracing::info!(
                path,
                reason,
                "the PR template did not read: the body follows none"
            );
            None
        }
    }
}

/// One fixed `git` read in `worktree` (`-c core.fsmonitor=false`: an agent-written monitor must
/// not run with the user's rights): its trimmed stdout, or why not.
async fn read(ready: &Ready, worktree: &Path, words: &[&str]) -> Result<String, String> {
    let argv = ["git", "-c", "core.fsmonitor=false"]
        .into_iter()
        .chain(words.iter().copied())
        .map(str::to_owned)
        .collect();
    match git(&ready.client, worktree, argv, MAX_GIT_BYTES).await {
        Git::Out(stdout) => Ok(String::from_utf8_lossy(&stdout).trim().to_owned()),
        Git::Lost => Err(format!("host {} went", ready.host)),
        Git::TooLong => Err("its output is over 1 MiB".to_owned()),
        Git::TimedOut => Err("it ran past its timeout".to_owned()),
        Git::Failed { ended, stderr } => Err(format!("git {ended}{}", said(&stderr))),
        Git::Refused(error) => Err(error.to_string()),
    }
}

/// One PR to open, as the poll hands it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenOrder<'a> {
    /// The repository.
    pub repo: &'a RepoName,
    /// The pushed branch: the PR's head.
    pub branch: &'a str,
    /// The branch it goes onto; none for the repository's default branch.
    pub base: Option<&'a str>,
    /// Its title.
    pub title: &'a str,
    /// Its body.
    pub body: &'a str,
}

/// Opens the PR of `order` (facts F4, F12): the repository's ids (kept in `ids`, once per
/// Run), then the head's open PR, which is taken (a restart never opens a second); else
/// `createPullRequest`, ready, onto the base. A create GitHub refuses because the head has an
/// open PR (a race) reads the head again. The PR and its node id (none under the guard).
///
/// # Errors
///
/// GitHub's words when a read or the create fails for good (a wait is sat out).
pub async fn open_pr(
    github: &GithubClient,
    ids: &mut BTreeMap<RepoName, RepositoryIds>,
    order: &OpenOrder<'_>,
) -> Result<(PrOpening, Option<PrNodeId>), String> {
    let repo_ids = if let Some(known) = ids.get(order.repo) {
        known.clone()
    } else {
        let read = patiently(github, None, || {
            repository_id(github, order.repo, CallKind::UserRead)
        })
        .await?;
        ids.insert(order.repo.clone(), read.clone());
        read
    };
    if let Some(open) = of_head(github, order).await? {
        return Ok(found(open));
    }
    let base = order.base.unwrap_or(&repo_ids.default_branch);
    let created = patiently(github, None, || {
        create_pull_request(
            github,
            &repo_ids.id,
            (base, order.branch),
            order.title,
            order.body,
        )
    })
    .await?;
    match created {
        Created::Sent(pull) => Ok((
            PrOpening::Created {
                number: pull.number,
                url: pull.url,
            },
            Some(pull.id),
        )),
        Created::Guarded => Ok((PrOpening::Guarded, None)),
        Created::Exists => of_head(github, order).await?.map(found).ok_or_else(|| {
            format!(
                "GitHub says {} has a PR, and no open one reads",
                order.branch
            )
        }),
    }
}

/// Edits the title and body of `repo`'s open PR #`number`, whose head branch is `head` (issue
/// #32): its node id read (`PullRequestOfHead`, a read: under the guard too), then
/// `UpdatePullRequest` (nothing sent under the guard).
///
/// # Errors
///
/// GitHub's words when a read or the edit fails for good, or when the head's open PR is not
/// #`number` any more.
pub async fn edit(
    github: &GithubClient,
    repo: &RepoName,
    (head, number): (&str, u32),
    title: &str,
    body: &str,
) -> Result<WriteOutcome, String> {
    let open = patiently(github, None, || {
        pull_request_of_head(github, repo, head, CallKind::UserRead)
    })
    .await?;
    let pull = open
        .filter(|pull| pull.number == number)
        .ok_or_else(|| format!("PR #{number} is not the open PR of {head}"))?;
    patiently(github, None, || {
        update_pull_request(github, &pull.id, title, body)
    })
    .await
}

/// The user (`user_id`, a node id) added to the PR `pr`'s assignees, and the PR added to the
/// project `project` (its node id) when there is one (issue #32): what came of each. Under the
/// guard nothing is sent.
pub async fn place(
    github: &GithubClient,
    pr: &PrNodeId,
    user_id: Option<&str>,
    project: Option<&str>,
) -> (
    Option<Result<WriteOutcome, String>>,
    Option<Result<WriteOutcome, String>>,
) {
    let assigned = match user_id {
        Some(user) => {
            let users = [user];
            Some(patiently(github, None, || add_assignees(github, pr.as_str(), &users)).await)
        }
        None => None,
    };
    let added = match project {
        Some(project) => {
            Some(patiently(github, None, || add_project_item(github, project, pr)).await)
        }
        None => None,
    };
    (assigned, added)
}

/// The open PR of `order`'s head, if any.
async fn of_head(github: &GithubClient, order: &OpenOrder<'_>) -> Result<Option<OpenPull>, String> {
    patiently(github, None, || {
        pull_request_of_head(github, order.repo, order.branch, CallKind::UserRead)
    })
    .await
}

/// An open PR the head had already.
fn found(pull: OpenPull) -> (PrOpening, Option<PrNodeId>) {
    (
        PrOpening::Found {
            number: pull.number,
            url: pull.url,
        },
        Some(pull.id),
    )
}

/// Asks `users` and the AI reviewer `ai` to review the PR `pr` by their logins
/// (`requestReviewsByLogin`, beside those already asked; fact F15, Ruling R33), in one call. When
/// that call fails with the bot in it, the people are asked alone, so a bot GitHub refuses (no
/// Copilot on the repository) never costs the people their request. What came of each: none
/// when there was no one of that kind to ask. Under the guard nothing is sent.
pub async fn request(
    github: &GithubClient,
    pr: &PrNodeId,
    users: &[String],
    ai: Option<AiReviewer>,
) -> (
    Option<Result<WriteOutcome, String>>,
    Option<Result<WriteOutcome, String>>,
) {
    let bots: Vec<String> = ai.iter().map(|ai| ai.login().to_owned()).collect();
    if users.is_empty() && bots.is_empty() {
        return (None, None);
    }
    let together = patiently(github, None, || {
        request_reviews_by_login(github, pr, users, &bots)
    })
    .await;
    match together {
        Err(reason) if !bots.is_empty() && !users.is_empty() => {
            let alone = patiently(github, None, || {
                request_reviews_by_login(github, pr, users, &[])
            })
            .await;
            (Some(alone), Some(Err(reason)))
        }
        outcome => (
            (!users.is_empty()).then(|| outcome.clone()),
            (!bots.is_empty()).then_some(outcome),
        ),
    }
}

/// `repo`'s branch `branch` on GitHub after a first push git refused for its other commits (P2
/// Task 9): its head (`RefOf`) and the open PR of it in `repo` itself (`PullRequestOfHead`);
/// none when the branch is gone. Reads, under the write guard too.
///
/// # Errors
///
/// GitHub's words when a read fails for good (a wait is sat out).
pub async fn read_branch(
    github: &GithubClient,
    repo: &RepoName,
    branch: &str,
) -> Result<Option<RemoteBranch>, String> {
    let head = patiently(github, None, || {
        branch_head(github, repo, branch, CallKind::UserRead)
    })
    .await?;
    let Some(found) = head.branch else {
        return Ok(None);
    };
    let open = patiently(github, None, || {
        pull_request_of_head(github, repo, branch, CallKind::UserRead)
    })
    .await?;
    Ok(Some(RemoteBranch {
        oid: found.oid,
        committed_at: found.committed_at,
        open_pr: open.map(|pull| pull.number),
        default: head.default_branch.as_deref() == Some(branch),
    }))
}

/// Deletes `repo`'s branch `branch`, a merged PR's head at `merged` (its full oid; P2 Task 9).
/// Nothing is written when the repository deletes head branches on merge itself
/// ([`BranchDeletion::DeletesOnMerge`]), the branch is gone ([`BranchDeletion::Gone`]), it is
/// the default branch ([`BranchDeletion::IsDefault`]), an open PR is based on it
/// ([`BranchDeletion::BasedOn`], Ruling R39: a delete would close it), or its head moved past
/// `merged` ([`BranchDeletion::Moved`]: a later push would be lost); else `DeleteRef` through the
/// client's guard ([`BranchDeletion::Guarded`] under the write guard).
///
/// # Errors
///
/// GitHub's words when the read or the delete fails for good (a wait is sat out).
pub async fn delete_head(
    github: &GithubClient,
    repo: &RepoName,
    branch: &str,
    merged: &str,
) -> Result<BranchDeletion, String> {
    let head = patiently(github, None, || {
        branch_head(github, repo, branch, CallKind::UserRead)
    })
    .await?;
    if head.delete_on_merge {
        return Ok(BranchDeletion::DeletesOnMerge);
    }
    let Some(found) = head.branch else {
        return Ok(BranchDeletion::Gone);
    };
    if head.default_branch.as_deref() == Some(branch) {
        return Ok(BranchDeletion::IsDefault);
    }
    if let Some(pr) = head.based_on {
        return Ok(BranchDeletion::BasedOn { pr });
    }
    if !found.oid.eq_ignore_ascii_case(merged) {
        return Ok(BranchDeletion::Moved);
    }
    let written = patiently(github, None, || delete_branch(github, &found.id)).await?;
    Ok(match written {
        WriteOutcome::Sent => BranchDeletion::Deleted,
        WriteOutcome::Guarded => BranchDeletion::Guarded,
    })
}
