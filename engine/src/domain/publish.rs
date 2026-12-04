//! The publish (user-flow spec §6.2 step 11, §9.2; P1 Task 10): after the Checks step passed
//! (and the QA, when it ran), the engine pushes the Worker's branch, opens the PR with the
//! agent's text, requests the reviewers and moves the card to the board's review word. The agent
//! itself never pushes and has no `gh` login (Task 8).
//!
//! This module owns the words: the `git push` argv ([`push_argv`], fact F3) and the one builder of
//! the hardening it, the base fetch and the clone share ([`hardened_git`], user-flow P5-R15), how git's refusal
//! reads ([`refusal`]), the PR's title and body ([`pr_text`], [`body_of`], [`manual_qa`], and the
//! Review step's notes, P2 Task 7; the repository's PR template, issue #88, through
//! [`pr_template`]: [`body_misfits`] before the open, [`body_of`] at it; issue #130: the Setup's
//! footer line `prFooter` ends the body, with a template or without), the
//! reviewers ([`reviewers`]: under CODEOWNERS none, as GitHub requests the code owners itself,
//! issue #8), the Item's `next` while it publishes ([`PUSHES`], [`opening`]) and
//! every history line. What a result commits is `rules`' (`Work::Push`, `Work::OpenPr`,
//! `WorkOutcome::Pushed`, `WorkOutcome::PrOpened`); `work::publish` and the poll do the I/O.
//!
//! A flow whose step 11 sets the linked PR to `new` (Quick task, and its copies; §10 rule 12,
//! Ruling R21 of P4) never resumes the issue's linked PR: its first start, its publish and a
//! message's branch start read the linked PR's branch only through [`resumed_branch`], which
//! gives none for it, so it makes its own branch and a new PR.
//!
//! The PR's text (issue #32): its title is the first `Title:` line in the first
//! [`TITLE_WITHIN`] lines of the agent's text, the lines above it left out ([`pr_text`]); with
//! none, a conventional title of the flow ([`conventional_title`], [`no_title_line`]). A title
//! that breaks the Setup's `prTitlePattern` ([`title_misfit`]) asks the same session for its PR
//! text once per commit before the open (a `pr-text:` message, [`pr_text_message`],
//! [`pr_text_asked`]); its answer ([`pr_text_waits`], [`retitled`]) publishes again, or, on an
//! open PR whose check on its text is red, edits the PR ([`edited_line`]). The opened PR gets the
//! user as assignee and joins its issue's project ([`assigned_line`], [`added_to_project`]).
//! Issue #115: the Worker has no `gh` login, so it changes its open PR's title or body by the
//! PR text of its last message; a new one ([`edited_pr_text`]) edits the PR beside the turn's
//! own work (`rules`' `Work::EditPr`). Its section [`DIFFERS_FROM_PLAN`] ([`differs_from_plan`])
//! is what the Review step's reviewers read as the scope changes the user approved (issue #140,
//! `review_decisions`).
//!
//! A result that is not code (issue #90): a branch with no commit beyond the default branch is
//! not pushed (`PushOutcome::NoCommits`). When the Worker's message holds its report
//! (`worker::NoCodeReport`: `No code:`, `Wrote:` and `Ticked:` lines) the Item ends done without
//! a PR ([`done_without_pr`], [`wrote_line`], [`ticked_line`]); else it expected code and
//! blocks ([`no_commits`]).
//!
//! Restart safety (Review Focus 2): a push of the same commit again is harmless, and the open
//! reads the head's open PR first ([`PrOpening::Found`]), so a restart never opens a second.
//!
//! A stale remote branch (P2 Task 9): a first push git refuses because the branch on GitHub
//! holds other commits ([`other_commits`]) reads that branch ([`RemoteBranch`]), but only for the
//! Item's own engine-made branch, the Setup pattern's name or `worktree-<Worker name>`
//! ([`own_branch`], Ruling R40, issue #89; any other branch, and the default branch, blocks as
//! before). With no open PR of it the branch card asks
//! to replace it ([`branch_card`], `branch-<item>-<k>`), and its Yes pushes onto that branch
//! with a lease on the old head's full oid, read again at the Yes ([`yes_for`]); its No blocks
//! ([`old_branch`]). An open PR of that branch blocks ([`has_an_open_pr`], Ruling R38): the
//! engine adopts no PR it did not open.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

// `regex!` hides an `expect` on its literal; it cannot fire: every literal here compiles on
// `the_body_of_an_unfinished_issue_names_it_part_of`.
use regex::regex;

use super::HudState;
use super::flow::{LinkedPr, ResolvedFlow};
use super::follow;
use super::ids::{FlowId, InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item};
use super::pr_template::{self, Addition, Outline};
use super::question::{Question, YesNo};
use super::relay::{QaLine, qa_lines, relayed_nothing};
use super::repo_setup::Reviewers;
use super::review::REVIEW_NOTES;
use super::shots;
use super::worker::{self, WorkerName, sha12};

/// How long one `git push` may run before its process group is killed.
pub const PUSH_TIMEOUT: Duration = Duration::from_mins(2);

/// An Item's `next` while the engine pushes its Worker's branch.
pub const PUSHES: &str = "pushes the branch";

/// The lead of an Item's `next` while the engine opens its PR: "opens a PR for <branch>".
pub const OPENS_A_PR: &str = "opens a PR for ";

/// The lead of the block of a push git refused: "push refused: <git's reason>".
pub const PUSH_REFUSED: &str = "push refused: ";

/// The lead of the block of a push that could not run (no host, no worktree, no branch):
/// "push did not run: <reason>".
pub const PUSH_DID_NOT_RUN: &str = "push did not run: ";

/// The lead of the block of a PR GitHub did not open: "PR not opened: <reason>".
pub const PR_NOT_OPENED: &str = "PR not opened: ";

/// An Item's `next` when the write guard held its publish: nothing was pushed or opened, and a
/// `retry` once the guard is off publishes it.
pub const PUBLISH_HELD: &str = "the write guard is on: the branch is not pushed and no PR opened";

/// An Item's `next` when the write guard held a fix round's push (P1 Task 11): its replies wait
/// with it, and a `retry` once the guard is off pushes and posts them.
pub const FIX_ROUND_HELD: &str =
    "the write guard is on: the fix round is not pushed and no reply posted";

/// Whether `next` is the guard's hold of a publish or a fix round's push.
#[must_use]
pub fn held_by_the_guard(next: &str) -> bool {
    next == PUBLISH_HELD || next == FIX_ROUND_HELD
}

/// The line a `retry` of a publish block writes.
pub const PUBLISH_AGAIN: &str = "retried from the HUD: publish again";

/// The title of the QA results in the PR body: a `##` heading with no PR template, a bold lead
/// line inside the template's test section with one (issue #88).
pub const MANUAL_QA: &str = "Manual QA";

/// The words before `#<n>` that make a PR close issue `n` on its merge (GitHub's, any case).
const CLOSING_KEYWORDS: [&str; 9] = [
    "close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves", "resolved",
];

/// What the push of a Worker's branch came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// Git pushed `head` (its full oid) to the branch `branch` of `origin`.
    Pushed {
        /// The worktree's branch.
        branch: String,
        /// The commit pushed.
        head: String,
        /// The branch the worktree's `HEAD` names when it is another branch than `branch`: the
        /// Worker made one of its own (issue #89). Its commit still went onto `branch`
        /// (Ruling R41), and the history says so ([`committed_on_line`]).
        committed_on: Option<String>,
        /// The text of the Setup's PR template at `head` (issue #88,
        /// `pr_template::outline` reads it); none with no template or a file that did not read.
        template: Option<String>,
    },
    /// The write guard held it: the branch was read, nothing was sent.
    Guarded {
        /// The worktree's branch.
        branch: String,
    },
    /// Git refused it, with its reason ([`refusal`]).
    Refused {
        /// The branch it pushed to.
        branch: String,
        /// Git's reason.
        reason: String,
    },
    /// It could not run: the host stayed down, the worktree is gone or on no branch.
    NotRun(String),
    /// The worktree's `HEAD` has no commit beyond `origin`'s default branch (issue #90):
    /// nothing was pushed, as no PR could open on it.
    NoCommits {
        /// The branch it would have pushed onto.
        branch: String,
    },
    /// The worktree's `HEAD` is not the commit the checks passed on (Ruling R35): nothing was
    /// pushed.
    Moved {
        /// The worktree's `HEAD`.
        head: String,
        /// The commit the checks passed on.
        sha: String,
    },
}

/// What the open of a PR for a pushed branch came to on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrOpening {
    /// GitHub opened PR `number`.
    Created {
        /// Its number.
        number: u32,
        /// Its URL.
        url: String,
    },
    /// The head had an open PR already (a restart after the create): that PR is taken.
    Found {
        /// Its number.
        number: u32,
        /// Its URL.
        url: String,
    },
    /// The write guard held the create: nothing was sent.
    Guarded,
}

/// A branch on GitHub as the engine reads it after a first push git refused (P2 Task 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    /// Its head's full oid: the lease of a replace names it (a short one does not parse when
    /// the clone lacks the commit).
    pub oid: String,
    /// When its head commit was made (ISO 8601), if GitHub says.
    pub committed_at: Option<String>,
    /// The number of the open PR of this branch in the repository itself, if any.
    pub open_pr: Option<u32>,
    /// Whether it is the repository's default branch.
    pub default: bool,
}

/// The branch the engine made for Item `item`'s Worker: the name the Setup's branch name
/// pattern gave it at its first start (`Item.branch`, issue #89, `branch_name`), else
/// `worktree-<Worker name>` (`claude --worktree <name>`'s branch). A cherry-pick's Worker always
/// has its own `worktree-<name>-cherry-pick`. Only this branch is "an earlier try" (Ruling
/// R40).
#[must_use]
pub fn own_branch(item: &Item) -> Option<String> {
    item.branch
        .clone()
        .filter(|_| item.cherry_pick_of.is_none())
        .or_else(|| WorkerName::of_item(item).map(|name| format!("worktree-{name}")))
}

/// The branch the Worker committed on, from `read` (`git rev-parse --abbrev-ref HEAD` in its
/// worktree), when it is a branch and not `branch`, the one pushed onto (issue #89); none for
/// a detached `HEAD` and for `branch` itself.
#[must_use]
pub fn committed_on(read: &str, branch: &str) -> Option<String> {
    let current = read.trim();
    (super::rating::is_branch_name(current) && current != branch).then(|| current.to_owned())
}

/// The line of a push whose commit the Worker made on a branch of its own (issue #89): "the
/// Worker committed on <its branch>: its commit went onto <branch>".
#[must_use]
pub fn committed_on_line(own: &str, branch: &str) -> String {
    format!("the Worker committed on {own}: its commit went onto {branch}")
}

/// The branch of the issue's linked PR that `item` resumes (Ruling R44): the rating's
/// `resumeBranch` (kept only for a PR whose head is in the repository itself and is not its
/// default branch, `rating::resume_branch_of`, and only when `origin` listed it at the rating);
/// none for a cherry-pick's Worker, and none when `flow` (the Item's: its copy, `flowRun`, else
/// its flow as resolved now) sets step 11's linked PR to `new` (§10 rule 12, Ruling R21 of P4:
/// Quick task, and every flow copied from it). The one reader of the rating's `resumeBranch`:
/// the first start's prompt, the publish and a message's branch start read it here.
#[must_use]
pub fn resumed_branch<'a>(item: &'a Item, flow: &ResolvedFlow) -> Option<&'a str> {
    if item.cherry_pick_of.is_some() || flow.linked_pr() == LinkedPr::New {
        return None;
    }
    item.rating
        .as_ref()
        .map(|rating| rating.resume_branch.trim())
        .filter(|branch| !branch.is_empty())
}

/// The branch a first publish of Item `item` on its flow `flow` goes onto (Rulings R41, R44):
/// the linked PR's branch when the Item resumes it ([`resumed_branch`]), so the open step takes
/// that PR; else the Item's own branch ([`own_branch`]): a fork's PR, from its `main` too, gives
/// none. A cherry-pick's Worker, and a flow whose step 11 says `new` (Quick task), always go onto
/// their own.
#[must_use]
pub fn publish_branch(item: &Item, flow: &ResolvedFlow) -> Option<String> {
    resumed_branch(item, flow)
        .map(str::to_owned)
        .or_else(|| own_branch(item))
}

/// The flow a publish of `item` reads: its copy (`flowRun`, which every started Item holds),
/// else its flow at the built-in layer (an Item with no copy, which no live path gives).
#[must_use]
pub fn publish_flow(item: &Item) -> ResolvedFlow {
    item.flow_run.as_deref().cloned().unwrap_or_else(|| {
        let id = item
            .flow
            .clone()
            .unwrap_or_else(super::ids::FlowId::feature);
        super::flow::resolve_or_feature(&id, &[])
    })
}

/// Why a push onto `onto` is refused as a push onto the repository's default branch (Rulings
/// R45, R47b): "<b> is the default branch" when `onto` is `default`; none otherwise. Every push
/// (a first publish, a fix round, a conflict round, a `retry`, the branch card's Yes) passes it
/// twice: for the name GitHub gives (`defaultBranchRef`, read before the push) and for the
/// clone's `origin/HEAD`, which can be stale. No name is guessed: without GitHub's the push does
/// not run ([`default_branch_did_not_read`]).
#[must_use]
pub fn onto_the_default(onto: &str, default: &str) -> Option<String> {
    (onto == default).then(|| format!("{onto} is the default branch"))
}

/// Why a push does not run when GitHub did not tell the repository's default branch (Ruling
/// R47b): "the default branch did not read: <reason>".
#[must_use]
pub fn default_branch_did_not_read(reason: &str) -> String {
    format!("the default branch did not read: {reason}")
}

/// The block of a branch card's Yes for a branch that is not the Item's own (Ruling R45): "push
/// did not run: <b> is not the Item's own branch".
#[must_use]
pub fn not_own(branch: &str) -> String {
    push_did_not_run(&format!("{branch} is not the Item's own branch"))
}

/// The lead of a branch card's id: `branch-<item id>-<k>`.
const BRANCH_CARD_LEAD: &str = "branch-";

/// The words of git's refusals that say the branch on GitHub holds commits the push would
/// drop: no fast-forward over a commit the clone has, one it lacks (`fetch first`, a stale
/// branch on a fresh clone), and a lease on a head the branch no longer has (`stale info`).
const OTHER_COMMITS: [&str; 3] = [
    "[rejected] (non-fast-forward)",
    "[rejected] (fetch first)",
    "[rejected] (stale info)",
];

/// Whether git's refusal `reason` says the remote branch holds other commits, so a first push of
/// the Item's own branch reads it before it blocks.
#[must_use]
pub fn other_commits(reason: &str) -> bool {
    OTHER_COMMITS.contains(&reason.trim())
}

/// The line of a first push the branch's other commits refused: "the branch <b> on GitHub has
/// other commits: <git's reason>".
#[must_use]
pub fn other_commits_line(branch: &str, reason: &str) -> String {
    format!("the branch {branch} on GitHub has other commits: {reason}")
}

/// Git's reason for the newest refusal of `branch` on `item` ([`other_commits_line`]).
#[must_use]
pub fn other_commits_reason<'a>(item: &'a Item, branch: &str) -> Option<&'a str> {
    let lead = format!("the branch {branch} on GitHub has other commits: ");
    item.lines_since(None)
        .rev()
        .find_map(|line| line.strip_prefix(&lead))
}

/// The block of a branch that has an open PR the engine did not open (Ruling R38): "push
/// refused: the branch <b> has an open PR #<n>"; `retry` publishes again.
#[must_use]
pub fn has_an_open_pr(branch: &str, number: u32) -> String {
    push_refused(&format!("the branch {branch} has an open PR #{number}"))
}

/// The block of a publish whose Item holds no commit the checks passed on: "push did not run:
/// no commit passed the checks".
#[must_use]
pub fn no_checked_commit() -> String {
    push_did_not_run("no commit passed the checks")
}

/// Why the branch card recommends Yes (issue #25): the branch is the Item's own
/// `worktree-<name>` from an earlier try, and no PR is open on it.
const BRANCH_WHY: &str =
    "It holds an earlier try of this Item that no open PR uses, and this try's commit is newer.";

/// The id prefix of Item `item`'s branch card: `branch-<item>`.
#[must_use]
pub fn branch_card_prefix(item: &ItemId) -> String {
    format!("{BRANCH_CARD_LEAD}{}", item.as_str())
}

/// Whether `question` (id `id`) is a branch card: a `confirm` whose id is exactly
/// `branch-<its item id>-<k>`.
#[must_use]
pub fn is_branch_card(id: &QuestionId, question: &Question) -> bool {
    let Some(item) = question
        .item()
        .filter(|_| matches!(question, Question::Confirm { .. }))
    else {
        return false;
    };
    id.as_str()
        .strip_prefix(&format!("{}-", branch_card_prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
}

/// The branch card of Item `item` for `branch` at `remote`: "The branch <b> is on GitHub from
/// an earlier try, with no open PR. Replace it?", evidence "<b> at <sha12>, last commit
/// <date>" (the date of its head commit, or "unknown").
#[must_use]
pub(crate) fn branch_card(
    item: &ItemId,
    branch: &str,
    remote: &RemoteBranch,
    now: &Timestamp,
) -> Question {
    let date = remote
        .committed_at
        .as_deref()
        .and_then(|at| at.get(..10))
        .unwrap_or("unknown");
    Question::yes_no(
        item,
        format!(
            "The branch {branch} is on GitHub from an earlier try, with no open PR. Replace it?"
        ),
        format!("{branch} at {}, last commit {date}", sha12(&remote.oid)),
        None,
        YesNo::Yes.because(BRANCH_WHY),
        now,
    )
}

/// The branch and the head (12 characters) a branch card asks about, from its evidence
/// ([`branch_card`]).
#[must_use]
pub fn card_head(card: &Question) -> Option<(&str, &str)> {
    let Question::Confirm { evidence, .. } = card else {
        return None;
    };
    let (branch, rest) = evidence.split_once(" at ")?;
    let (head, _) = rest.split_once(", last commit ")?;
    Some((branch, head))
}

/// Whether the user's newest answered branch card of Item `id` (its `cards`, each with its
/// answer) said Yes to `branch` at the head `oid`: the lease of a replace may name it.
#[must_use]
pub(crate) fn yes_for<'a>(
    cards: impl Iterator<Item = (&'a Question, YesNo)>,
    branch: &str,
    oid: &str,
) -> bool {
    let newest = cards.max_by_key(|(card, _)| card.asked_at().epoch_millis());
    newest.is_some_and(|(card, said)| {
        said == YesNo::Yes
            && card_head(card).is_some_and(|(named, head)| {
                named == branch && head.len() == 12 && oid.starts_with(head)
            })
    })
}

/// The block of a No on the branch card: "push refused: an old branch <b> is on GitHub";
/// `retry` publishes again.
#[must_use]
pub fn old_branch(branch: &str) -> String {
    push_refused(&format!("an old branch {branch} is on GitHub"))
}

/// The block of a branch read that failed: "push refused: the branch <b> did not read:
/// <reason>".
#[must_use]
pub fn branch_unread(branch: &str, reason: &str) -> String {
    push_refused(&format!("the branch {branch} did not read: {reason}"))
}

/// The block of a branch git refused that GitHub then reads gone: "push refused: the branch
/// <b> had other commits and is gone now"; `retry` pushes again.
#[must_use]
pub fn branch_gone(branch: &str) -> String {
    push_refused(&format!(
        "the branch {branch} had other commits and is gone now"
    ))
}

/// The line of a Yes on the branch card the write guard held: "would replace the branch <b>".
#[must_use]
pub fn would_replace(branch: &str) -> String {
    format!("would replace the branch {branch}")
}

/// The folder, under a host user's home, that the engine's push names as git's hooks folder
/// (Ruling R34): the engine never makes it, so git finds no hook there, whatever
/// `core.hooksPath` the clone or a tool in the worktree (husky's `.husky/_`) set.
pub const NO_HOOKS: &str = ".local/share/jarvis-app/no-hooks";

/// The one builder of the fixed hardening every git command with the user's credentials takes
/// (P5-R15): the push, the base fetch and the clone (`helper::clone`) start with it, so none
/// has a second list. `git`, then, with a `gh` (an `https` remote only), `-c credential.helper=`
/// (every other helper cleared first, so no credential prompt can run) and `-c
/// credential.helper=!<gh> auth git-credential` (the credentials on this command only, never a
/// global setting, P5-R12), then `-c core.hooksPath=<hooks>` (the engine's unmade [`NO_HOOKS`]
/// folder: no hook runs, Ruling R34), `-c core.fsmonitor=false`, `-c protocol.ext.allow=never`
/// and `-c core.sshCommand=ssh` (no program a clone setting names runs as the transport,
/// Ruling R38). The subcommand and its own flags follow.
#[must_use]
pub fn hardened_git(gh: Option<&Path>, hooks: &Path) -> Vec<String> {
    let mut argv = vec!["git".to_owned()];
    if let Some(gh) = gh {
        argv.extend([
            "-c".to_owned(),
            "credential.helper=".to_owned(),
            "-c".to_owned(),
            format!("credential.helper=!{} auth git-credential", gh.display()),
        ]);
    }
    argv.extend([
        "-c".to_owned(),
        format!("core.hooksPath={}", hooks.display()),
        "-c".to_owned(),
        "core.fsmonitor=false".to_owned(),
        "-c".to_owned(),
        "protocol.ext.allow=never".to_owned(),
        "-c".to_owned(),
        "core.sshCommand=ssh".to_owned(),
    ]);
    argv
}

/// `git push` of the commit the checks passed on (`head`, its full oid, Ruling R35) to `branch`
/// of `origin` (fact F3): `--porcelain` (each ref's status on stdout), `-c core.hooksPath=<hooks>`
/// (the engine's empty [`NO_HOOKS`] folder: the push runs with the user's credentials outside
/// the session lock, so no hook from the worktree may run, `reference-transaction` included;
/// Ruling R34), `--no-verify`, `--no-recurse-submodules` (P4 Ruling R35) and `-c
/// core.fsmonitor=false` (the same reason), `-c
/// protocol.ext.allow=never` and `-c core.sshCommand=ssh` (an agent-written clone setting must
/// not run a program as the transport, Ruling R38), and `--force-with-lease=<branch>:<expect>`
/// only when `expect` names the head the remote must still have (a conflict round, P1 Task 11). For an `https` origin, `gh` is the credential
/// helper: `-c credential.helper=` clears every other helper first, so a credential prompt can
/// never run.
#[must_use]
pub fn push_argv(
    (gh, https): (Option<&Path>, bool),
    hooks: &Path,
    (head, branch): (&str, &str),
    expect: Option<&str>,
) -> Vec<String> {
    let mut argv = hardened_git(gh.filter(|_| https), hooks);
    argv.extend([
        "push".to_owned(),
        "--porcelain".to_owned(),
        "--no-verify".to_owned(),
        // A clone setting must not push submodules with the user's credentials (Ruling R35).
        "--no-recurse-submodules".to_owned(),
    ]);
    if let Some(expect) = expect {
        argv.push(format!("--force-with-lease={branch}:{expect}"));
    }
    argv.push("origin".to_owned());
    argv.push(format!("{head}:refs/heads/{branch}"));
    argv
}

/// `git fetch` of `base` from `origin` into the clone's `origin/<base>` before a conflict round
/// (P1 Task 11, Ruling R42): the explicit refspec `+refs/heads/<base>:refs/remotes/origin/<base>`
/// (remote-tracking refs are shared by every worktree of the clone), `--no-tags`,
/// `--no-recurse-submodules` (no submodule a `.gitmodules` names is fetched), with the push's
/// hardening (no hook, no fsmonitor, no `ext::` transport, `ssh` as the ssh program) and, for an
/// `https` origin, `gh` as the one credential helper.
#[must_use]
pub fn fetch_argv((gh, https): (Option<&Path>, bool), hooks: &Path, base: &str) -> Vec<String> {
    let mut argv = hardened_git(gh.filter(|_| https), hooks);
    argv.extend([
        "fetch".to_owned(),
        "--no-tags".to_owned(),
        // The fetch runs with the user's credentials outside the session lock: a `.gitmodules`
        // the agent wrote must not choose what is fetched (as Ruling R38's hardening).
        "--no-recurse-submodules".to_owned(),
        "origin".to_owned(),
        format!("+refs/heads/{base}:refs/remotes/origin/{base}"),
    ]);
    argv
}

/// Whether the push URL of `origin` (`git remote get-url --push origin`) is an `https` one.
#[must_use]
pub fn is_https(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("https://")
}

/// Why git refused a push, from its `--porcelain` stdout and its stderr: the summary of the
/// rejected ref's `!` line (`[rejected] (non-fast-forward)`), else stderr's last line that is no
/// `hint:` (`fatal: Authentication failed …`), else none.
#[must_use]
pub fn refusal(stdout: &str, stderr: &str) -> Option<String> {
    let rejected = stdout
        .lines()
        .filter_map(|line| line.strip_prefix('!'))
        .find_map(|rest| rest.split('\t').nth(2))
        .map(str::trim)
        .filter(|summary| !summary.is_empty());
    rejected
        .or_else(|| {
            stderr
                .lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with("hint:"))
        })
        .map(str::to_owned)
}

/// How many lines of the agent's PR text [`pr_text`] looks in for its `Title:` line (issue #32):
/// a short report may come first.
pub const TITLE_WITHIN: usize = 10;

/// The PR's title and body from the agent's last message `text` (issue #32): the first line
/// that starts with `Title:` within its first [`TITLE_WITHIN`] lines names the title, and the
/// lines after it are the body (the lines above it, a report to Jarvis, are left out). With no
/// such line, no title (the caller makes one, [`conventional_title`], and writes
/// [`no_title_line`]) and the whole text as the body.
#[must_use]
pub fn pr_text(text: Option<&str>) -> (Option<String>, String) {
    let text = text.map(str::trim).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let named = lines
        .iter()
        .take(TITLE_WITHIN)
        .enumerate()
        .find_map(|(at, line)| {
            let named = line.trim().strip_prefix("Title:")?.trim();
            (!named.is_empty()).then_some((at, named))
        });
    match named {
        Some((at, named)) => (
            Some(named.to_owned()),
            lines
                .get(at + 1..)
                .unwrap_or_default()
                .join("\n")
                .trim()
                .to_owned(),
        ),
        None => (None, text.to_owned()),
    }
}

/// The heading of the agent's PR text section that records where the change differs from the
/// approved Work plan (issue #140): the reviewers read it as scope changes the user approved
/// ([`differs_from_plan`]).
pub const DIFFERS_FROM_PLAN: &str = "Where this differs from the approved plan";

/// The lines of the section [`DIFFERS_FROM_PLAN`] of the agent's PR `text` (issue #140): a
/// heading of any level with those words (case aside), up to the next heading, its blank lines
/// left out; none without that heading or with an empty section.
#[must_use]
pub fn differs_from_plan(text: &str) -> Option<Vec<String>> {
    let heading = |line: &str| line.trim_start().starts_with('#');
    let mut lines = text.lines();
    lines.find(|line| {
        heading(line)
            && line
                .trim()
                .trim_start_matches('#')
                .trim()
                .trim_end_matches(':')
                .eq_ignore_ascii_case(DIFFERS_FROM_PLAN)
    })?;
    let section: Vec<String> = lines
        .take_while(|line| !heading(line))
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim_end().to_owned())
        .collect();
    (!section.is_empty()).then_some(section)
}

/// The conventional-commit type of a PR of flow `flow` (issue #32): `feat` for Feature, `fix`
/// for Quick fix, `chore` for Quick task, `docs` for Research and Brainstorm (they open no PR,
/// D7), and `feat` for a user flow.
#[must_use]
pub fn conventional_type(flow: &FlowId) -> &'static str {
    match flow.as_str() {
        "quick-fix" => "fix",
        "quick-task" => "chore",
        "research" | "brainstorm" => "docs",
        _ => "feat",
    }
}

/// The PR title Jarvis makes when the agent's text names none (issue #32): `<type>: <title>`
/// ([`conventional_type`] of `flow`), or `title` itself when it is a conventional title already
/// (`fix(api): …`).
#[must_use]
pub fn conventional_title(flow: &FlowId, title: &str) -> String {
    let title = title.trim();
    if regex!(r"^[a-z]+(\([^)]*\))?!?: \S").is_match(title) {
        return title.to_owned();
    }
    format!("{}: {title}", conventional_type(flow))
}

/// The line of a PR text with no `Title:` line in its first lines (issue #32): "no 'Title:'
/// line in the PR text: the PR is titled <title>".
#[must_use]
pub fn no_title_line(title: &str) -> String {
    format!("no 'Title:' line in the PR text: the PR is titled {title}")
}

/// Why `title` breaks the repository's PR title rule `pattern` (the Setup's `prTitlePattern`,
/// a regular expression the title must match somewhere: anchor it with `^` and `$`); none
/// when it matches, or when there is no rule. A pattern that does not compile is no rule (the
/// Setup refuses one, `repo_setup::SetupRefusal::TitlePattern`).
#[must_use]
pub fn title_misfit(pattern: Option<&str>, title: &str) -> Option<String> {
    let rule = regex::Regex::new(pattern?).ok()?;
    (!rule.is_match(title))
        .then(|| format!("the PR title '{title}' does not match {}", rule.as_str()))
}

/// The lead of the line of a `pr-text:` message sent to an Item's Worker before its PR opens
/// (issue #32): "PR text asked at <sha12>: <why>".
pub const PR_TEXT_ASKED: &str = "PR text asked at ";

/// The lead of the "fix sent" line of a red check on an open PR's text (`follow::Fix::PrText`).
pub const PR_TEXT_FIX_SENT: &str = "fix sent: pr text ";

/// The line of a `pr-text:` message sent before the PR opens, at the commit `sha` the checks
/// passed on: "PR text asked at <sha12>: <why>".
#[must_use]
pub fn pr_text_asked(sha: &str, why: &str) -> String {
    format!("{PR_TEXT_ASKED}{}: {why}", sha12(sha))
}

/// Whether `item`'s history holds a `pr-text:` message sent before its PR opens at `sha`: one
/// per commit, so a title that still breaks the rule opens the PR ([`opens_with_misfit`]).
#[must_use]
pub fn pr_text_asked_at(item: &Item, sha: &str) -> bool {
    let lead = format!("{PR_TEXT_ASKED}{}:", sha12(sha));
    item.history.values().any(|line| line.starts_with(&lead))
}

/// The line of a `pr-text:` message the write guard held: "would ask the Worker for its PR
/// text: <why>".
#[must_use]
pub fn would_ask_pr_text(why: &str) -> String {
    format!("would ask the Worker for its PR text: {why}")
}

/// The line of a PR opened with a title that still breaks the rule after one `pr-text:`
/// message: "<why>: the PR opens with it".
#[must_use]
pub fn opens_with_misfit(why: &str) -> String {
    format!("{why}: the PR opens with it")
}

/// The `pr-text:` message (issue #32): the Worker writes its PR text again, told `why` and the
/// title rule `pattern` when there is one, and changes no code.
#[must_use]
pub fn pr_text_message(why: &str, pattern: Option<&str>) -> String {
    let rule = pattern
        .map(|pattern| format!(" The title must match the regular expression {pattern}."))
        .unwrap_or_default();
    format!(
        "pr-text: {why}.{rule} Write your PR text again: its first line 'Title: <the PR \
         title>', then the PR body. Change no code and commit nothing. End with 'READY: <short \
         commit SHA>', the same SHA."
    )
}

/// What a `pr-text:` message to `item`'s Worker waits on (issue #32), when the newest of its
/// `pr-text:`, fix and `READY:` lines is a `pr-text:` one: before the PR opens, the commit it
/// was sent at ([`pr_text_asked`]); on an open PR (a red check on its text,
/// [`PR_TEXT_FIX_SENT`]) none. `None` when no `pr-text:` message waits.
#[must_use]
pub fn pr_text_waits(item: &Item) -> Option<Option<&str>> {
    let newest = item.history.values().rev().find(|line| {
        line.starts_with(PR_TEXT_ASKED)
            || line.starts_with("fix sent: ")
            || line.starts_with("ready at ")
            || line.starts_with("fixed at ")
    })?;
    if newest.starts_with(PR_TEXT_FIX_SENT) {
        return Some(None);
    }
    newest
        .strip_prefix(PR_TEXT_ASKED)
        .and_then(|rest| rest.split_once(':'))
        .map(|(sha, _)| Some(sha))
}

/// The new PR text of `item`'s Worker, whose turn ended on `turn`, that edits its open PR (issue
/// #115): the Worker has no `gh` login, so it changes its PR's title or body by the PR text of
/// its last message ([`worker::pr_text_of_turn`], above its `Reply` and `Dispute` blocks).
/// None when the Item has no open PR of its own: none, no head branch, a fork's, one Jarvis
/// did not open (`follow::is_own`: a person's PR keeps the person's text), or an Item that is
/// not in review (merged, closed, blocked). None too when a
/// `pr-text:` message waits ([`pr_text_waits`]: its own answer edits the PR), when the text
/// names no title, or when its title and body are the PR text kept already: a text the Worker
/// only repeats edits nothing, unless GitHub refused the PR's last edit ([`edit_refused_last`]):
/// then the same text is sent again.
#[must_use]
pub fn edited_pr_text(item: &Item, turn: &str) -> Option<String> {
    let pr = item.pr.as_ref()?;
    let in_review = matches!(item.class, Class::InReview | Class::CherryPick);
    if pr.fork
        || pr.head_ref.is_none()
        || !in_review
        || !follow::is_own(item, None)
        || pr_text_waits(item).is_some()
    {
        return None;
    }
    let text = worker::pr_text_of_turn(turn);
    let new = pr_text(Some(&text));
    let kept = item
        .worker
        .as_ref()
        .and_then(|worker| worker.pr_text.as_deref());
    let changed = kept.is_none_or(|kept| pr_text(Some(kept)) != new);
    (new.0.is_some() && (changed || edit_refused_last(item, pr.number))).then_some(text)
}

/// Whether the newest edit line of PR #`number` in `item`'s history is a refusal
/// ([`could_not_edit`]), not [`edited_line`] or [`would_edit`] (issue #115): the kept PR text
/// never reached the PR, so the same text edits it again.
#[must_use]
pub fn edit_refused_last(item: &Item, number: u32) -> bool {
    let refused = could_not_edit(number, "");
    let leads = [edited_line(number, ""), would_edit(number), refused.clone()];
    item.history
        .values()
        .rev()
        .find(|line| leads.iter().any(|lead| line.starts_with(lead.as_str())))
        .is_some_and(|line| line.starts_with(&refused))
}

/// The PR text after the Worker's answer `reply` to a `pr-text:` message (issue #32): the
/// reply when it names a title and a body; its title over the old text's (`old`) body when it
/// names only a title; else the old text (the reply when there is none).
#[must_use]
pub fn retitled(old: Option<&str>, reply: &str) -> String {
    match (pr_text(Some(reply)), old) {
        ((Some(_), body), _) if !body.is_empty() => reply.trim().to_owned(),
        ((Some(title), _), Some(old)) => {
            let (_, body) = pr_text(Some(old));
            format!("Title: {title}\n\n{body}").trim().to_owned()
        }
        ((None, _), Some(old)) => old.to_owned(),
        _ => reply.trim().to_owned(),
    }
}

/// The line of the user added to the assignees of PR #`number` (issue #32).
#[must_use]
pub fn assigned_line(number: u32) -> String {
    format!("assigned you to PR #{number}")
}

/// The line of a PR assign the guard held.
pub const WOULD_ASSIGN: &str = "would assign you to the PR";

/// The line of a PR assign GitHub refused (never a block).
#[must_use]
pub fn could_not_assign(number: u32, reason: &str) -> String {
    format!("could not assign you to PR #{number}: {reason}")
}

/// The line of PR #`number` added to its issue's project (issue #32).
#[must_use]
pub fn added_to_project(number: u32) -> String {
    format!("added PR #{number} to the issue's project")
}

/// The line of a project add the guard held.
pub const WOULD_ADD_TO_PROJECT: &str = "would add the PR to the issue's project";

/// The line of a project add GitHub refused (never a block).
#[must_use]
pub fn could_not_add_to_project(number: u32, reason: &str) -> String {
    format!("could not add PR #{number} to the issue's project: {reason}")
}

/// The line of PR #`number`'s title and body edited after a red check on its text (issue #32).
#[must_use]
pub fn edited_line(number: u32, title: &str) -> String {
    format!("edited PR #{number}'s text: {title}")
}

/// The line of a PR edit the guard held.
#[must_use]
pub fn would_edit(number: u32) -> String {
    format!("would edit PR #{number}'s text")
}

/// The line of a PR edit GitHub refused (never a block: the PR waits on the user).
#[must_use]
pub fn could_not_edit(number: u32, reason: &str) -> String {
    format!("could not edit PR #{number}'s text: {reason}")
}

/// How a PR's body names its Item's issue (issue #42).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueLink {
    /// `Closes #<n>`: GitHub closes the issue at the merge.
    Closes(u32),
    /// `Part of #<n>`: the issue has unfinished work (`epic::Unfinished`), so it stays open.
    PartOf(u32),
}

/// The PR body: the agent's `body`, the line of its issue's `link`:
/// [`IssueLink::Closes`] `Closes #<n>` when the body does not close it already,
/// [`IssueLink::PartOf`] `Part of #<n>` when the body does not name it so, the body's own
/// closing keyword for that issue made `Part of` (issue #42); none for a request's Item and a
/// cherry-pick's, which close nothing. Then the QA results `qa` ([`manual_qa`]) when the QA
/// ran, and the Review step's `notes` (its findings that do not block, each with why it stays,
/// `review::review_notes`) when it had some.
///
/// With the repository's PR template's outline `template` (issue #88) the body follows it
/// ([`pr_template::fit`]): the template's headings, in its order, with the body's own sections in
/// front of them (issue #130), the QA results and the notes at the end of the section in front
/// that says what was tested ("How this was tested"), else of the template's test section, under
/// a bold lead line, the link line, then the template's footer last. With none, the link line, then each part under its own `##`
/// heading ([`MANUAL_QA`], `review::REVIEW_NOTES`), as before.
#[must_use]
pub fn body_of(
    body: &str,
    link: Option<IssueLink>,
    (qa, notes): (Option<&str>, Option<&str>),
    template: Option<&Outline>,
    footer: Option<&str>,
) -> String {
    let body = match link {
        Some(IssueLink::PartOf(number)) => only_part_of(body, number),
        _ => body.to_owned(),
    };
    let link_line = match link {
        Some(IssueLink::Closes(number)) if !closes_already(&body, number) => {
            Some(format!("Closes #{number}"))
        }
        Some(IssueLink::PartOf(number)) if !names_part_of(&body, number) => {
            Some(format!("Part of #{number}"))
        }
        _ => None,
    };
    let additions: Vec<Addition<'_>> = [(MANUAL_QA, qa), (REVIEW_NOTES, notes)]
        .into_iter()
        .filter_map(|(title, text)| Some(Addition { title, text: text? }))
        .collect();
    if let Some(template) = template {
        return pr_template::fit(template, footer, &body, link_line.as_deref(), &additions).body;
    }
    let body = match footer {
        Some(footer) => pr_template::without_footer(&body, footer).body,
        None => body,
    };
    let mut parts: Vec<String> = Vec::new();
    if !body.trim().is_empty() {
        parts.push(body.trim().to_owned());
    }
    parts.extend(link_line);
    for addition in additions {
        parts.push(format!("## {}\n\n{}", addition.title, addition.text.trim()));
    }
    parts.extend(footer.map(|line| line.trim().to_owned()));
    parts.join("\n\n")
}

/// What the agent's PR `body` breaks of the template's outline `template` (issue #88) and of
/// the Setup's footer line `footer` (issue #130): a heading the template does not have, the
/// headings out of its order, a heading twice, no summary above the template's first heading,
/// the footer line missing or text after it; one phrase each, empty when it fits. With no
/// template only the footer line is checked.
#[must_use]
pub fn body_misfits(template: Option<&Outline>, footer: Option<&str>, body: &str) -> Vec<String> {
    match (template, footer) {
        (Some(template), _) => pr_template::fit(template, footer, body, None, &[]).misfits,
        (None, Some(footer)) => pr_template::without_footer(body, footer).misfits,
        (None, None) => Vec::new(),
    }
}

/// `body` with each closing keyword before `#<number>` (`Closes #15`, `fixes: #15`) made
/// `Part of #<number>`, so GitHub leaves issue `number` open at the merge (issue #42); a keyword
/// before another issue stays.
fn only_part_of(body: &str, number: u32) -> String {
    regex!(r"(?i)\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+#([0-9]+)\b")
        .replace_all(body, |found: &regex::Captures<'_>| {
            if found[1].parse::<u32>().ok() == Some(number) {
                format!("Part of #{number}")
            } else {
                found[0].to_owned()
            }
        })
        .into_owned()
}

/// Whether `body` names issue `number` with `Part of #<number>`, in any case.
fn names_part_of(body: &str, number: u32) -> bool {
    regex!(r"(?i)\bpart of #([0-9]+)\b")
        .captures_iter(body)
        .any(|found| found[1].parse::<u32>().ok() == Some(number))
}

/// Whether `body` closes issue `number` already: a closing keyword, then `#<number>`.
fn closes_already(body: &str, number: u32) -> bool {
    let words: Vec<&str> = body.split_whitespace().collect();
    words.windows(2).any(|pair| {
        let keyword = pair[0].trim_end_matches(':').to_ascii_lowercase();
        let named = pair[1]
            .strip_prefix('#')
            .map(|rest| rest.trim_end_matches(|c: char| !c.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u32>().ok());
        CLOSING_KEYWORDS.contains(&keyword.as_str()) && named == Some(number)
    })
}

/// The QA results of Item `id` for its PR body ([`body_of`] puts them under [`MANUAL_QA`]): one
/// line per test of its newest `qa` Question whose answer reached the Worker (`- QA1 <title>: PASS`, `- QA1 <title>:
/// PASS. Note: <note>`, `- QA2 <title>: FAIL: <note>`), then the tests the tester could not
/// run apart, each with its reason, under [`NOT_TESTABLE`] (issue #82); none when no answer to
/// it was relayed (no QA ran, or the QA author found nothing to test).
///
/// Issue #77: the decision on the change's QA leads, when the rule took one
/// (`QaDecision::pr_line`: "QA decision: No manual QA: test files only. You chose Skip QA."),
/// the user's Skip QA on the `qa` card counted as their choice.
#[must_use]
pub fn manual_qa(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<String> {
    let answer = relayed_qa_answer(state, inbox, id);
    let skipped = answer.is_some_and(|(_, answer)| super::qa_need::is_skip(answer));
    let decision = state
        .items
        .get(id)
        .and_then(|item| item.qa_decision.as_ref())
        .map(|decision| decision.pr_line(skipped));
    let results = answer.and_then(|(asked, answer)| qa_results(asked, answer));
    let parts: Vec<String> = decision.into_iter().chain(results).collect();
    (!parts.is_empty()).then(|| {
        parts.join(
            "

",
        )
    })
}

/// The screenshots of the QA run that are Item `id`'s "after" shots (issue #131): one per test of
/// its newest `qa` Question whose relayed answer is a PASS and whose automated run saved a
/// screenshot, at most [`shots::MAX_QA_SHOTS`]. None when no answer was relayed (no QA, or the
/// user skipped it) or no test has one.
#[must_use]
pub fn qa_shots(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<shots::QaShot> {
    let Some((Question::Qa { tests, .. }, answer)) = relayed_qa_answer(state, inbox, id) else {
        return Vec::new();
    };
    let Ok(lines) = qa_lines(answer) else {
        return Vec::new();
    };
    tests
        .iter()
        .filter(|test| {
            lines
                .iter()
                .any(|line| matches!(line, QaLine::Pass(passed, _) if *passed == test.id))
        })
        .filter_map(|test| {
            let screenshot = test.automated.as_ref()?.screenshot.as_ref()?;
            Some(shots::QaShot {
                file: shots::qa_file(&test.id)?,
                alt: format!("After: {}", test.title),
                asset: screenshot.id.clone(),
            })
        })
        .take(shots::MAX_QA_SHOTS)
        .collect()
}

/// The PR text `body` of Item `id` with the QA run's screenshots as its "after" shots when it
/// names none (issue #131): a Worker's own "after" marker wins.
#[must_use]
pub fn with_qa_shots(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    body: &str,
) -> String {
    if shots::names_after(body) {
        return body.to_owned();
    }
    shots::with_qa(body, &qa_shots(state, inbox, id))
}

/// Why `item`'s PR text `body` goes back to its Worker for a screenshot (issue #131), before the
/// PR opens at `head` (none under the write guard): the PR template has a Screenshots section,
/// the change touches a file that renders (`qa_need::first_rendering_file`, at that commit) and
/// the body shows no image. None otherwise; the Worker's one line that the change does not
/// render differently is no image, so the ask is once ([`pr_text_asked_at`]).
#[must_use]
pub fn screenshot_misfit(item: &Item, body: &str, head: Option<&str>) -> Option<String> {
    let template = item.pr_template.as_ref()?;
    template
        .headings
        .iter()
        .any(|heading| heading.to_ascii_lowercase().contains("screenshot"))
        .then_some(())?;
    let path = super::qa_need::first_rendering_file(item.changed_paths_at(head)?)?;
    (!shots::has_image(body)).then(|| {
        format!(
            "the change touches the UI file {path} and the PR text has no screenshot: add the \
             screenshots as shot: markers, or say in one line under Screenshots why the change \
             does not render differently"
        )
    })
}

/// The newest `qa` Question of Item `id` and its answer that reached the Worker, if any.
fn relayed_qa_answer<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<(&'a Question, &'a str)> {
    let (qid, asked) = state
        .questions
        .iter()
        .filter(|(_, question)| question.item() == Some(id))
        .filter(|(_, question)| matches!(question, Question::Qa { .. }))
        .max_by_key(|(_, question)| question.asked_at())?;
    inbox.values().find_map(|doc| match doc {
        InboxDoc::Answer {
            clarify: false,
            done_at: Some(_),
            note,
            answer,
            ..
        } if super::answers::answers(doc, qid, asked) && !relayed_nothing(note.as_deref()) => {
            Some((asked, answer.as_str()))
        }
        _ => None,
    })
}

/// The lines of [`manual_qa`] for the answer `answer` to the `qa` Question `asked`; none
/// for an answer with no QA line (Skip QA).
fn qa_results(asked: &Question, answer: &str) -> Option<String> {
    let Question::Qa { tests, .. } = asked else {
        return None;
    };
    let lines = qa_lines(answer).ok()?;
    let title = |test_id: &str| {
        tests
            .iter()
            .find(|test| test.id == test_id)
            .map(|test| format!(" {}", test.title))
            .unwrap_or_default()
    };
    let tested = lines
        .iter()
        .filter_map(|line| match line {
            QaLine::Pass(test, None) => Some(format!("- {test}{}: PASS", title(test))),
            QaLine::Pass(test, Some(note)) => {
                Some(format!("- {test}{}: PASS. Note: {note}", title(test)))
            }
            QaLine::Fail(test, note) => Some(format!("- {test}{}: FAIL: {note}", title(test))),
            QaLine::NotTestable(..) => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    // Issue #82: a test the tester could not run is never counted with the passes.
    let untested = lines
        .iter()
        .filter_map(|line| match line {
            QaLine::NotTestable(test, reason) => Some(format!("- {test}{}: {reason}", title(test))),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let untested = (!untested.is_empty()).then(|| format!("{NOT_TESTABLE}\n{untested}"));
    Some(
        [(!tested.is_empty()).then_some(tested), untested]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n\n"),
    )
}

/// The lead of the PR body's list of the tests the tester could not run (issue #82).
const NOT_TESTABLE: &str = "Not testable (not counted as passed):";

/// The reviewers the engine requests on the PR it opens, from the Setup's reviewers row
/// (`from`): the row's logins, never the user (`me`, any case) and never a team (an `org/team`
/// entry: `requestReviews` takes a team by its own id), each once; nobody for `none`, and
/// nobody for CODEOWNERS: GitHub itself requests the code owners of the files a PR changes
/// when a PR that is no draft opens (the engine opens each ready for review), by the file's
/// own rules, teams included (issue #8).
#[must_use]
pub fn reviewers(from: &Reviewers, me: &str) -> Vec<String> {
    let named: &[String] = match from {
        Reviewers::Logins { logins } => logins,
        Reviewers::Codeowners | Reviewers::None => &[],
    };
    let mut kept: Vec<String> = Vec::new();
    for login in named {
        let login = login.trim().trim_start_matches('@');
        if login.is_empty()
            || login.contains('/')
            || login.eq_ignore_ascii_case(me)
            || kept.iter().any(|known| known.eq_ignore_ascii_case(login))
        {
            continue;
        }
        kept.push(login.to_owned());
    }
    kept
}

/// The Item's `next` while the engine opens its PR for `branch`: "opens a PR for <branch>".
#[must_use]
pub fn opening(branch: &str) -> String {
    format!("{OPENS_A_PR}{branch}")
}

/// The branch `item`'s PR is being opened for, as its `next` names it ([`opening`]).
#[must_use]
pub fn opening_branch(item: &Item) -> Option<&str> {
    item.next.as_deref()?.strip_prefix(OPENS_A_PR)
}

/// Whether `item` publishes now: its branch is pushed ([`PUSHES`]) or its PR opened
/// ([`opening`]). Its Worker's queue waits, and a reconcile sends the publish again.
#[must_use]
pub fn publishing(item: &Item) -> bool {
    item.next.as_deref() == Some(PUSHES) || opening_branch(item).is_some()
}

/// Whether `next` is a publish block or the guard's hold, which a `retry` publishes again.
#[must_use]
pub fn is_publish_block(next: &str) -> bool {
    next.starts_with(PUSH_REFUSED)
        || next.starts_with(PUSH_DID_NOT_RUN)
        || next.starts_with(HEAD_MOVED)
        || next.starts_with(PR_NOT_OPENED)
        || next.starts_with(NO_COMMITS)
        || held_by_the_guard(next)
}

/// The lead of the block of a branch with no commit whose Worker reported no result without
/// code (issue #90): "no commits on <branch>: …".
pub const NO_COMMITS: &str = "no commits on ";

/// The block of branch `branch` with no commit beyond the default branch, its Worker's report
/// no [`NoCodeReport`](super::worker::NoCodeReport): the Item expected code and has none.
#[must_use]
pub fn no_commits(branch: &str) -> String {
    format!("{NO_COMMITS}{branch}: the Worker reported no result without code")
}

/// The lead of the `next` and the line of an Item done without a PR (issue #90): its branch has
/// no commit and its Worker reported a result that is not code.
pub const DONE_WITHOUT_PR: &str = "done without a PR: ";

/// The `next` and the line of an Item done without a PR: "done without a PR: <why>".
#[must_use]
pub fn done_without_pr(why: &str) -> String {
    format!("{DONE_WITHOUT_PR}{why}")
}

/// The line of one write a Worker reported in its result that is not code: "wrote <what>".
#[must_use]
pub fn wrote_line(write: &str) -> String {
    format!("wrote {write}")
}

/// The line of one task box a Worker reported it ticked: "ticked <task>".
#[must_use]
pub fn ticked_line(task: &str) -> String {
    format!("ticked {task}")
}

/// The line of a landed push: "pushed <branch> at <head12>".
#[must_use]
pub fn pushed_line(branch: &str, head: &str) -> String {
    format!("pushed {branch} at {}", sha12(head))
}

/// The line of a push the guard held: "would push <branch>".
#[must_use]
pub fn would_push(branch: &str) -> String {
    format!("would push {branch}")
}

/// The block of a refused push: "push refused: <reason>".
#[must_use]
pub fn push_refused(reason: &str) -> String {
    format!("{PUSH_REFUSED}{reason}")
}

/// The lead of the block of a worktree whose `HEAD` is not the commit the checks passed on
/// (Ruling R35): "HEAD moved since the checks: <head12>, not <sha12>".
pub const HEAD_MOVED: &str = "HEAD moved since the checks: ";

/// The block of a worktree at `head`, not at `sha` the checks passed on.
#[must_use]
pub fn head_moved(head: &str, sha: &str) -> String {
    format!("{HEAD_MOVED}{}, not {}", sha12(head), sha12(sha))
}

/// The block of a push that did not run: "push did not run: <reason>".
#[must_use]
pub fn push_did_not_run(reason: &str) -> String {
    format!("{PUSH_DID_NOT_RUN}{reason}")
}

/// The line of a PR the engine opened, or found open for the branch it pushed (a restart after
/// the create): "PR #<n> opened: <url>", which makes the PR the Run's own (`follow::is_own`).
#[must_use]
pub fn opened_line(number: u32, url: &str) -> String {
    format!("PR #{number} opened: {url}")
}

/// The line of a PR open the guard held: "would open a PR for <branch>".
#[must_use]
pub fn would_open(branch: &str) -> String {
    format!("would open a PR for {branch}")
}

/// The block of a PR GitHub did not open: "PR not opened: <reason>".
#[must_use]
pub fn not_opened(reason: &str) -> String {
    format!("{PR_NOT_OPENED}{reason}")
}

/// The line of the reviewers asked: "requested <logins>", each `@login`, joined by ", ".
#[must_use]
pub fn requested_line(logins: &[String]) -> String {
    format!("requested {}", at_logins(logins))
}

/// The line of a reviewer request the guard held: "would request <logins>".
#[must_use]
pub fn would_request(logins: &[String]) -> String {
    format!("would request {}", at_logins(logins))
}

/// The line of a reviewer request GitHub refused: "could not request <logins>: <reason>".
#[must_use]
pub fn could_not_request(logins: &[String], reason: &str) -> String {
    format!("could not request {}: {reason}", at_logins(logins))
}

/// Each login as `@login`, joined by ", ".
fn at_logins(logins: &[String]) -> String {
    logins
        .iter()
        .map(|login| format!("@{login}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::domain::examples::item_id;

    /// Ruling R47: the HUD reads these `next` lines as "Jarvis publishes" (WORKING, not
    /// BLOCKED), by the words `fixtures/hud-lines.json` shares.
    #[test]
    fn the_publish_lines_match_the_shared_words() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["pushesTheBranch"], json!(PUSHES));
        assert_eq!(lines["opensAPrFor"], json!(OPENS_A_PR));
    }

    const HEAD: &str = "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567";

    fn hooks() -> PathBuf {
        PathBuf::from("/home/me/.local/share/jarvis-app/no-hooks")
    }

    #[test]
    fn an_ssh_origin_pushes_the_checked_commit_to_its_branch_with_no_hook() {
        assert_eq!(
            push_argv(
                (Some(Path::new("/usr/bin/gh")), false),
                &hooks(),
                (HEAD, "gh-17-sort"),
                None
            ),
            [
                "git",
                "-c",
                "core.hooksPath=/home/me/.local/share/jarvis-app/no-hooks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "protocol.ext.allow=never",
                "-c",
                "core.sshCommand=ssh",
                "push",
                "--porcelain",
                "--no-verify",
                "--no-recurse-submodules",
                "origin",
                "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567:refs/heads/gh-17-sort"
            ]
        );
    }

    #[test]
    fn an_https_origin_uses_gh_as_credential_helper() {
        let gh = PathBuf::from("/home/me/bin/gh");

        let argv = push_argv((Some(&gh), true), &hooks(), (HEAD, "gh-17-sort"), None);

        assert_eq!(
            argv[..5],
            [
                "git",
                "-c",
                "credential.helper=",
                "-c",
                "credential.helper=!/home/me/bin/gh auth git-credential"
            ]
        );
        assert!(
            argv.contains(&"core.hooksPath=/home/me/.local/share/jarvis-app/no-hooks".to_owned())
        );
        // With no `gh` on the host, no helper: git's own refusal says why.
        let bare = push_argv((None, true), &hooks(), (HEAD, "b"), None);
        assert!(!bare.contains(&"credential.helper=".to_owned()));
    }

    #[test]
    fn a_lease_is_named_only_when_a_head_is_expected() {
        let argv = push_argv(
            (None, false),
            &hooks(),
            (HEAD, "gh-17"),
            Some("3f9a2c1d4e5f"),
        );

        assert!(argv.contains(&"--force-with-lease=gh-17:3f9a2c1d4e5f".to_owned()));
        assert!(
            !push_argv((None, false), &hooks(), (HEAD, "gh-17"), None)
                .iter()
                .any(|word| word.starts_with("--force"))
        );
    }

    /// Ruling R42: the base fetch takes the push's hardening and an explicit refspec; no
    /// submodule is fetched (a `.gitmodules` the agent wrote chooses nothing).
    #[test]
    fn the_base_fetch_names_its_refspec_with_no_hook() {
        assert_eq!(
            fetch_argv((Some(Path::new("/usr/bin/gh")), false), &hooks(), "main"),
            [
                "git",
                "-c",
                "core.hooksPath=/home/me/.local/share/jarvis-app/no-hooks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "protocol.ext.allow=never",
                "-c",
                "core.sshCommand=ssh",
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "origin",
                "+refs/heads/main:refs/remotes/origin/main"
            ]
        );
        let https = fetch_argv((Some(Path::new("/usr/bin/gh")), true), &hooks(), "main");
        assert_eq!(
            https[..5],
            [
                "git",
                "-c",
                "credential.helper=",
                "-c",
                "credential.helper=!/usr/bin/gh auth git-credential"
            ]
        );
    }

    #[test]
    fn an_https_url_is_told_from_an_ssh_one() {
        assert!(is_https("https://github.com/acme/demo.git\n"));
        assert!(is_https("HTTPS://github.com/acme/demo"));
        assert!(!is_https("git@github.com:acme/demo.git"));
        assert!(!is_https("ssh://git@github.com/acme/demo.git"));
        assert!(!is_https("/srv/origins/demo.git"));
    }

    /// Git's own output, read from a refused push to a local bare repository (git 2.53).
    #[test]
    fn a_refusal_reads_the_rejected_ref_then_the_last_error() {
        let stdout =
            "To /srv/origin.git\n!\tHEAD:refs/heads/feat\t[rejected] (non-fast-forward)\nDone\n";
        let stderr = "error: failed to push some refs to '/srv/origin.git'\nhint: Updates were \
                      rejected\nhint: before pushing again.\n";

        assert_eq!(
            refusal(stdout, stderr).as_deref(),
            Some("[rejected] (non-fast-forward)")
        );
        assert_eq!(
            refusal(
                "",
                "remote: Permission to acme/demo.git denied.\nfatal: unable to access 'x': The \
                 requested URL returned error: 403\n"
            )
            .as_deref(),
            Some("fatal: unable to access 'x': The requested URL returned error: 403")
        );
        assert_eq!(refusal("", "hint: only a hint\n"), None);
    }

    #[test]
    fn the_title_line_names_the_pr_and_the_rest_is_its_body() {
        assert_eq!(
            pr_text(Some("Title: Sort the list\n\nIt sorts by name.\n\nTested.")),
            (
                Some("Sort the list".to_owned()),
                "It sorts by name.\n\nTested.".to_owned()
            )
        );
        assert_eq!(pr_text(None), (None, String::new()));
    }

    /// Issue #32: a report before the `Title:` line is no part of the PR.
    #[test]
    fn a_title_line_on_line_3_names_the_pr_and_drops_the_report_above_it() {
        let text =
            "QA passed all six rows.\n\nTitle: feat: show the signup name\n\n## Checklist\n- done";

        let (title, body) = pr_text(Some(text));

        assert_eq!(
            (title.as_deref(), body.as_str()),
            (Some("feat: show the signup name"), "## Checklist\n- done")
        );
    }

    /// Issue #32: past its first ten lines a `Title:` line is the body's, not the PR's title.
    #[test]
    fn a_title_line_past_line_10_is_body() {
        let text = format!("{}Title: late", "report\n".repeat(TITLE_WITHIN));

        assert_eq!(pr_text(Some(&text)), (None, text.trim().to_owned()));
    }

    /// Issue #32: with no `Title:` line the PR takes a conventional title of its flow and its
    /// issue's title, and the whole text is its body.
    #[test]
    fn no_title_line_makes_a_conventional_title_of_the_flow() {
        assert_eq!(pr_text(Some("Made it.")), (None, "Made it.".to_owned()));
        assert_eq!(
            conventional_title(&FlowId::feature(), "Show the signup name"),
            "feat: Show the signup name"
        );
        assert_eq!(
            conventional_title(&FlowId::quick_fix(), "Login loops"),
            "fix: Login loops"
        );
        assert_eq!(
            conventional_title(&FlowId::quick_task(), "Bump the lockfile"),
            "chore: Bump the lockfile"
        );
        assert_eq!(
            conventional_title(&FlowId::feature(), "fix(api): Login loops"),
            "fix(api): Login loops"
        );
        assert_eq!(
            no_title_line("feat: Show the signup name"),
            "no 'Title:' line in the PR text: the PR is titled feat: Show the signup name"
        );
    }

    /// Issue #32: the Setup's PR title pattern; a title that breaks it says why, no rule (or a
    /// pattern that does not compile) passes every title.
    #[test]
    fn a_title_that_fails_the_rule_says_why() {
        let rule = Some(r"^(feat|fix|chore)(\(.+\))?: .+$");

        assert_eq!(title_misfit(rule, "feat: show the signup name"), None);
        assert_eq!(
            title_misfit(rule, "Show the signup name").as_deref(),
            Some(
                r"the PR title 'Show the signup name' does not match ^(feat|fix|chore)(\(.+\))?: .+$"
            )
        );
        assert_eq!(title_misfit(None, "anything"), None);
        assert_eq!(title_misfit(Some("(unclosed"), "anything"), None);
    }

    /// Issue #32: the Worker's answer to a `pr-text:` message keeps the old body when it names
    /// only a title.
    #[test]
    fn a_title_only_answer_keeps_the_old_body() {
        let old = "Report.\n\nTitle: Show it\n\nIt shows the name.";

        assert_eq!(
            retitled(Some(old), "Title: feat: show it"),
            "Title: feat: show it\n\nIt shows the name."
        );
        assert_eq!(
            retitled(Some(old), "Title: feat: show it\n\nA new body."),
            "Title: feat: show it\n\nA new body."
        );
        assert_eq!(retitled(Some(old), "Nothing."), old);
    }

    /// Issue #32: a `pr-text:` message waits on its commit until a `READY:` end.
    #[test]
    fn the_pr_text_section_that_differs_from_the_plan_reads_up_to_the_next_heading() {
        let text = "Title: Sort\n\nIt sorts.\n\n### Where this differs from the approved plan:\n\
                    - src/b.rs: renamed too.\n\n  - and its test.\n## Testing\nRan it.";

        assert_eq!(
            differs_from_plan(text),
            Some(vec![
                "- src/b.rs: renamed too.".to_owned(),
                "  - and its test.".to_owned()
            ])
        );
        assert_eq!(differs_from_plan("Title: Sort\n\nIt sorts."), None);
        assert_eq!(
            differs_from_plan("## Where this differs from the approved plan\n\n## Testing"),
            None
        );
    }

    #[test]
    fn a_pr_text_message_waits_until_the_next_ready() {
        let mut item: Item =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        item.history.clear();
        let at = |k: u64| Timestamp::new(format!("2026-12-01T10:0{k}:00.000Z")).unwrap();
        item.add_line(&at(1), "ready at 3f9a2c1d4e5f".to_owned());
        assert_eq!(pr_text_waits(&item), None);

        item.add_line(&at(2), pr_text_asked(HEAD, "the title"));
        assert_eq!(pr_text_waits(&item), Some(Some("3f9a2c1d4e5f")));
        assert!(pr_text_asked_at(&item, HEAD));

        item.add_line(&at(3), "ready at 3f9a2c1d4e5f".to_owned());
        assert_eq!(pr_text_waits(&item), None);

        item.add_line(
            &at(4),
            format!("{PR_TEXT_FIX_SENT}pr-title-lint @ 3f9a2c1d4e5f"),
        );
        assert_eq!(pr_text_waits(&item), Some(None));
    }

    #[test]
    fn the_body_closes_its_issue_once() {
        assert_eq!(
            body_of(
                "It sorts.",
                Some(IssueLink::Closes(15)),
                (None, None),
                None,
                None
            ),
            "It sorts.\n\nCloses #15"
        );
        assert_eq!(
            body_of(
                "Fixes #15.",
                Some(IssueLink::Closes(15)),
                (None, None),
                None,
                None
            ),
            "Fixes #15."
        );
        assert_eq!(
            body_of("It sorts.", None, (None, None), None, None),
            "It sorts."
        );
        assert_eq!(
            body_of("", Some(IssueLink::Closes(15)), (None, None), None, None),
            "Closes #15"
        );
    }

    /// Issue #42: an issue with unfinished work is only named, `Part of #<n>`, so GitHub does
    /// not close it at the merge; the agent's own closing keyword for it becomes `Part of`.
    #[test]
    fn the_body_of_an_unfinished_issue_names_it_part_of() {
        let part_of = Some(IssueLink::PartOf(15));
        assert_eq!(
            body_of("It sorts.", part_of, (None, None), None, None),
            "It sorts.\n\nPart of #15"
        );
        assert_eq!(
            body_of(
                "It sorts. Closes #15, fixes #3.",
                part_of,
                (None, None),
                None,
                None
            ),
            "It sorts. Part of #15, fixes #3."
        );
        assert_eq!(
            body_of("Resolved: #15", part_of, (None, None), None, None),
            "Part of #15"
        );
        assert_eq!(
            body_of("Fixes #150.", part_of, (None, None), None, None),
            "Fixes #150.\n\nPart of #15"
        );
        assert_eq!(
            body_of("", part_of, (None, None), None, None),
            "Part of #15"
        );
        assert_eq!(
            body_of("It sorts (part of #15).", part_of, (None, None), None, None),
            "It sorts (part of #15)."
        );
    }

    fn qa_state(answer: &str, note: Option<&str>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let question: Question = serde_json::from_value(json!({
            "kind": "qa",
            "item": "acme-demo-15",
            "question": "Test the sort: 2 tests",
            "recommended": null,
            "evidence": "the list",
            "options": [],
            "draft": null,
            "env": {"url": "http://x:1", "sha": "3f9a2c1", "login": "admin"},
            "round": 1,
            "tests": [
                {"id": "QA1", "criterion": "A1", "role": "user", "title": "Sorts by name",
                 "steps": ["open"], "expected": "sorted", "result": null},
                {"id": "QA2", "criterion": "Edge", "role": "user", "title": "Empty list",
                 "steps": ["open"], "expected": "empty", "result": null}
            ],
            "askedAt": "2026-11-18T10:00:00Z"
        }))
        .unwrap();
        let mut state = HudState::default();
        let qid = crate::domain::QuestionId::new("acme-demo-15-qa-1").unwrap();
        state.questions.insert(qid, question);
        let doc: InboxDoc = serde_json::from_value(json!({
            "kind": "answer",
            "question": "acme-demo-15-qa-1",
            "questionAskedAt": "2026-11-18T10:00:00Z",
            "answer": answer,
            "attachments": [],
            "at": "2026-11-18T10:05:00Z",
            "doneAt": "2026-11-18T10:05:01Z",
            "note": note,
        }))
        .unwrap();
        let inbox = BTreeMap::from([(InboxId::new("a1").unwrap(), doc)]);
        (state, inbox)
    }

    #[test]
    fn the_body_holds_the_qa_results() {
        let (state, inbox) = qa_state("QA1 PASS\nQA2 FAIL: shows a dash", Some("sent to gh-15"));

        let qa = manual_qa(&state, &inbox, &item_id("acme-demo-15")).unwrap();

        assert_eq!(
            qa,
            "- QA1 Sorts by name: PASS\n- QA2 Empty list: FAIL: shows a dash"
        );
        assert_eq!(
            body_of(
                "It sorts.",
                Some(IssueLink::Closes(15)),
                (Some(&qa), None),
                None,
                None
            ),
            format!("It sorts.\n\nCloses #15\n\n## Manual QA\n\n{qa}")
        );
        let (unsent, inbox) = qa_state("QA1 PASS", Some(crate::domain::guard::NOTHING_SENT));
        assert_eq!(manual_qa(&unsent, &inbox, &item_id("acme-demo-15")), None);
        assert_eq!(
            manual_qa(&HudState::default(), &inbox, &item_id("acme-demo-15")),
            None
        );
    }

    /// Issue #82: a test the tester could not run is never counted as passed: the body lists
    /// it apart, with its reason, and a PASS keeps its note.
    #[test]
    fn the_body_lists_a_not_testable_test_apart_from_the_passes() {
        let (state, inbox) = qa_state(
            "QA1 PASS: only on a phone\nQA2 NOT TESTABLE: unit tests only",
            Some("sent to gh-15"),
        );

        let qa = manual_qa(&state, &inbox, &item_id("acme-demo-15")).unwrap();

        assert_eq!(
            qa,
            "- QA1 Sorts by name: PASS. Note: only on a phone\n\n\
             Not testable (not counted as passed):\n\
             - QA2 Empty list: unit tests only"
        );
    }

    /// With no PR template the Review step's findings that do not block go under
    /// `## Review notes`, after the QA.
    #[test]
    fn a_minor_finding_goes_to_the_pr_body() {
        let notes = "- Minor `src/a.rs:3` (claude): a long name. Why it stays: it is the API.";
        assert_eq!(
            body_of(
                "It sorts.",
                Some(IssueLink::Closes(15)),
                (Some("- QA1 Sorts: PASS"), Some(notes)),
                None,
                None
            ),
            format!(
                "It sorts.\n\nCloses #15\n\n## Manual QA\n\n- QA1 Sorts: PASS\n\n## Review \
                 notes\n\n{notes}"
            )
        );
    }

    /// Issue #88: with the repository's PR template the body has only its headings, in its
    /// order, the QA and the notes in its test section, and its footer last.
    #[test]
    fn with_a_template_the_body_keeps_its_headings_and_its_footer_last() {
        let template = crate::domain::pr_template::outline(
            "## Summary\n\n## How to test\n\n---\nMade with care.",
        );
        let body =
            "## Summary\n\nIt sorts.\n\n## How to test\n\nUnit tests.\n\n---\nMade with care.";

        let fitted = body_of(
            body,
            Some(IssueLink::Closes(15)),
            (
                Some("- QA1 Sorts: PASS"),
                Some("- Minor `a.rs:3` (claude): x. Why it stays: y."),
            ),
            Some(&template),
            None,
        );

        assert_eq!(
            fitted,
            "## Summary\n\nIt sorts.\n\n## How to test\n\nUnit tests.\n\n**Manual QA**\n\n\
             - QA1 Sorts: PASS\n\n**Review notes**\n\n- Minor `a.rs:3` (claude): x. Why it \
             stays: y.\n\nCloses #15\n\n---\nMade with care."
        );
        assert!(!fitted.contains("## Manual QA") && !fitted.contains("## Review notes"));
        assert!(fitted.ends_with("Made with care."));
    }

    /// Issue #130: the repository's PR rules put its own sections (Summary, How to test, How this
    /// was tested) in front of the template's headings; the fit keeps them, the QA results and
    /// the notes end "How this was tested", and the body shows no Jarvis heading.
    #[test]
    fn with_a_template_the_sections_in_front_of_it_stay_and_hold_the_qa() {
        let template = crate::domain::pr_template::outline(
            "## Checklist\n\n- [ ] Tests pass\n\n## Notes\n\n---\nMade with care.",
        );
        let body = "## Summary\n\nIt sorts.\n\n## How to test\n\nOpen the list.\n\n\
                    ## How this was tested\n\n| Test | Result |\n\n## Checklist\n\n\
                    - [ ] Tests pass\n\n## Notes\n\nNone.\n\n---\nMade with care.";

        let fitted = body_of(
            body,
            Some(IssueLink::Closes(15)),
            (
                Some("- QA1 Sorts: PASS"),
                Some("- Minor `a.rs:3` (claude): x. Why it stays: y."),
            ),
            Some(&template),
            None,
        );

        assert_eq!(
            fitted,
            "## Summary\n\nIt sorts.\n\n## How to test\n\nOpen the list.\n\n\
             ## How this was tested\n\n| Test | Result |\n\n**Manual QA**\n\n- QA1 Sorts: PASS\n\n\
             **Review notes**\n\n- Minor `a.rs:3` (claude): x. Why it stays: y.\n\n\
             ## Checklist\n\n- [ ] Tests pass\n\n## Notes\n\nNone.\n\nCloses #15\n\n\
             ---\nMade with care."
        );
        let misfits = body_misfits(Some(&template), None, body);
        assert!(misfits.is_empty(), "{misfits:?}");
    }

    /// Issue #130: the Setup's footer line ends the body with no template too: the body's own
    /// copy moves last, and a body without it is a misfit that names the line.
    #[test]
    fn with_no_template_the_setups_footer_line_ends_the_body() {
        let footer = Some("Signed by the team.");

        assert_eq!(
            body_of(
                "It sorts.\n\nSigned by the team.",
                Some(IssueLink::Closes(15)),
                (Some("- QA1 Sorts: PASS"), None),
                None,
                footer,
            ),
            "It sorts.\n\nCloses #15\n\n## Manual QA\n\n- QA1 Sorts: PASS\n\nSigned by the team."
        );
        assert_eq!(
            body_misfits(None, footer, "It sorts.\n\nSigned by the team."),
            Vec::<String>::new()
        );
        assert_eq!(
            body_misfits(None, footer, "It sorts."),
            ["the footer line 'Signed by the team.' is missing"]
        );
        assert_eq!(body_misfits(None, None, "It sorts."), Vec::<String>::new());
    }

    /// Issue #130: with a template, the Setup's footer line replaces the template's.
    #[test]
    fn with_a_template_the_setups_footer_line_replaces_its_footer() {
        let template =
            crate::domain::pr_template::outline("## Summary\n\n## Notes\n\n---\nMade with care.");

        let fitted = body_of(
            "## Summary\n\nIt sorts.\n\n---\nSigned by the team.",
            Some(IssueLink::Closes(15)),
            (None, None),
            Some(&template),
            Some("Signed by the team."),
        );

        assert_eq!(
            fitted,
            "## Summary\n\nIt sorts.\n\nCloses #15\n\n---\nSigned by the team."
        );
    }

    #[test]
    fn reviewers_from_the_setup_minus_me() {
        let logins = Reviewers::Logins {
            logins: vec![
                "reviewer-a".to_owned(),
                "Acme-Demo".to_owned(),
                "@reviewer-b".to_owned(),
                "reviewer-a".to_owned(),
            ],
        };
        let with_a_team = Reviewers::Logins {
            logins: vec!["acme/web-team".to_owned(), "reviewer-c".to_owned()],
        };

        assert_eq!(
            reviewers(&logins, "acme-demo"),
            ["reviewer-a", "reviewer-b"]
        );
        assert_eq!(reviewers(&with_a_team, "acme-demo"), ["reviewer-c"]);
        assert_eq!(
            reviewers(&Reviewers::Codeowners, "acme-demo"),
            Vec::<String>::new(),
            "GitHub requests the code owners of the changed files itself (issue #8)"
        );
        assert_eq!(
            reviewers(&Reviewers::None, "acme-demo"),
            Vec::<String>::new()
        );
    }

    /// Git's words, read from refused pushes to a local bare repository (git 2.53): a commit
    /// the clone has, one it lacks, and a lease on a head the branch no longer has.
    #[test]
    fn a_refusal_for_other_commits_reads_the_branch() {
        assert!(other_commits("[rejected] (non-fast-forward)"));
        assert!(other_commits("[rejected] (fetch first)"));
        assert!(other_commits("[rejected] (stale info)"));
        assert!(!other_commits("fatal: Authentication failed"));
        assert!(!other_commits(
            "[remote rejected] (protected branch hook declined)"
        ));
    }

    #[test]
    fn the_branch_card_names_the_old_head_and_reads_it_back() {
        let item = item_id("acme-demo-15");
        let remote = RemoteBranch {
            oid: "c98d7a08b661f3e4d5c6b7a8091a2b3c4d5e6f70".to_owned(),
            committed_at: Some("2026-11-10T09:00:00Z".to_owned()),
            open_pr: None,
            default: false,
        };
        let now = Timestamp::new("2026-11-19T10:00:00Z").unwrap();

        let card = branch_card(&item, "gh-15-sort", &remote, &now);

        assert_eq!(card_head(&card), Some(("gh-15-sort", "c98d7a08b661")));
        let id = QuestionId::new("branch-acme-demo-15-1").unwrap();
        assert!(is_branch_card(&id, &card));
        assert!(!is_branch_card(
            &QuestionId::new("branch-acme-demo-15-x").unwrap(),
            &card
        ));
        assert!(yes_for(
            [(&card, YesNo::Yes)].into_iter(),
            "gh-15-sort",
            &remote.oid
        ));
        assert!(!yes_for(
            [(&card, YesNo::No)].into_iter(),
            "gh-15-sort",
            &remote.oid
        ));
        assert!(!yes_for(
            [(&card, YesNo::Yes)].into_iter(),
            "gh-15-sort",
            "d43624b0a1b2c3d4e5f60718293a4b5c6d7e8f90"
        ));
        let unknown = RemoteBranch {
            committed_at: None,
            ..remote
        };
        let Question::Confirm { evidence, .. } = branch_card(&item, "b", &unknown, &now) else {
            panic!("a confirm");
        };
        assert_eq!(evidence, "b at c98d7a08b661, last commit unknown");
    }

    /// Rulings R45, R47b: a push onto the default branch is refused by its name as read, and no
    /// usual name is guessed.
    #[test]
    fn a_push_onto_the_default_branch_is_refused() {
        assert_eq!(
            onto_the_default("main", "main").as_deref(),
            Some("main is the default branch")
        );
        assert_eq!(
            onto_the_default("develop", "develop").as_deref(),
            Some("develop is the default branch")
        );
        assert_eq!(onto_the_default("worktree-gh-15", "main"), None);
        assert_eq!(onto_the_default("main", "develop"), None);
        assert_eq!(onto_the_default("master", "trunk"), None);
        assert_eq!(
            default_branch_did_not_read("acme/demo names none"),
            "the default branch did not read: acme/demo names none"
        );
    }

    /// Issue #89: a Worker that committed on a branch of its own is named, its commit pushed
    /// onto the Item's branch; a detached `HEAD` or the Item's branch itself is not.
    #[test]
    fn the_branch_the_worker_committed_on_is_named_when_it_is_another() {
        assert_eq!(
            committed_on("fix/17-sort\n", "feat/17-sort").as_deref(),
            Some("fix/17-sort")
        );
        assert_eq!(committed_on("feat/17-sort\n", "feat/17-sort"), None);
        assert_eq!(committed_on("HEAD\n", "feat/17-sort"), None);
        assert_eq!(
            committed_on_line("fix/17-sort", "feat/17-sort"),
            "the Worker committed on fix/17-sort: its commit went onto feat/17-sort"
        );
    }

    #[test]
    fn the_next_words_say_where_the_publish_is() {
        let mut item = crate::domain::carry::examples::item("acme/demo", 15, "todo");
        assert!(!publishing(&item));
        item.next = Some(PUSHES.to_owned());
        assert!(publishing(&item));
        item.next = Some(opening("gh-15-sort"));
        assert_eq!(opening_branch(&item), Some("gh-15-sort"));
        assert!(publishing(&item));
        assert!(is_publish_block(&push_refused("[rejected] (fetch first)")));
        assert!(is_publish_block(PUBLISH_HELD));
        assert!(is_publish_block(&old_branch("gh-15-sort")));
        assert!(!is_publish_block("checks still fail: npm test"));
    }
}
