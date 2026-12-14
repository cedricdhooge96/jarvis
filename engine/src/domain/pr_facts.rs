//! What the engine knows about one pull request (spec "PR facts and the gates").
//! `fixtures/port-cases/pr-facts.json` holds the cases.
//!
//! [`facts_of`] reads the `pullRequest` node of the facts query ([`PullRequestNode`]) into a
//! [`PrRead`]: an open PR's [`PrFacts`] (G1 mergeable, G2 checks, G3 every human reviewer
//! approved the head with no thread that waits; G4, the design check, is not a fact of the PR),
//! or the merge, or a close. On a PR GitHub reads approved and `CLEAN` with nothing for the
//! Worker, what G3 still waits on is only missing approvals (`waitsOnlyFor`, issue #128), which
//! the merge rule decides. [`hud_of`] is what the HUD shows of the facts: the words of G1 to G3
//! and whose move it is. With the Setup's Reviewers `None` (issue #141) G3 is `na` unless a person
//! is in the review anyway (asked by GitHub, or approved an older head): Jarvis asks nobody, so the
//! gate does not apply, and a review GitHub requires is GitHub's rule that holds the merge.
//!
//! Beside the serialized fields the read keeps the engine's own (`PrFacts`' skipped fields): the
//! node id and full head for the writes, the issues the PR closes, the merge methods the
//! repository allows, the reviewers' node ids, the fork's head repository, and what a review
//! `fix:` round acts on (`newest_review_at`, `review_by_bots_only`), and the bots' reviews that
//! reviewed nothing (`bots_not_reviewed`, fact F5, P2 Task 7). User-flow P1 Task 11: what a
//! fix round's text carries, so the agent reads nothing from GitHub (D3): the open threads with
//! their place and comments ([`OpenThread`]), the trusted comments' text ([`KeptComment`]), the
//! failing checks with their GitHub Actions job ([`FailingCheck`], whose log tail the poll reads
//! only for a checks round, [`PrFacts::needs_logs`]) and the base branch. A thread whose last
//! comment is the user's account's waits on its opener when the opener is another or the comment
//! is the engine's marked reply (`fix_round::is_engine_reply`): one account posts both (P1).
//!
//! Issue #137: each open thread carries the link of its first comment, and a bot's comment on the
//! PR (no review thread) is open bot feedback when its author reviews the PR and wrote it after
//! the head's push (`bot_comments_after_push`, `PrFacts::bot_comments`): the block line of a bot
//! round limit names each by its link.
//!
//! Issue #152: the head commit's `.github/workflows` files are read with the facts, and
//! `PrFacts::ci_workflows` names those that run on a push to the PR (`ci_workflows`), so two
//! reads with zero checks tell "CI did not start" from "no CI"; `PrFacts::ci_on_reopen` names
//! those of them a reopen runs, so Jarvis starts CI by a close and reopen only where it helps
//! (`domain::ci_start`).
//!
//! The Review desk: the user's own latest review of the PR (`PrFacts::my_review`, [`MyReview`]),
//! read from the same latest reviews by the token's login, is what a review item takes as its
//! verdict and its approved head (`review_items::take_my_review`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::ai_reviewer::AiReviewer;
use super::board::{IssueKey, Nodes, PullRequestState};
use super::fix_round;
use super::ids::{RepoName, Timestamp};
use super::item::{GateWord, PrWait, WaitOwner};
use super::repo_setup::Reviewers;

/// The comment author associations that give write access to the repository.
const WRITERS: [&str; 3] = ["OWNER", "MEMBER", "COLLABORATOR"];

/// At most this many failing checks are named on the HUD; more read "the failing checks".
const MAX_NAMED_CHECKS: usize = 2;

/// The length of the short head the facts and the HUD show.
const SHORT_HEAD: usize = 12;

/// The `pullRequest` node of the facts query, as GraphQL answers it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestNode {
    /// The PR's node id.
    pub id: String,
    /// The PR number.
    pub number: u32,
    /// The PR's web URL.
    pub url: String,
    /// Open, closed or merged.
    pub state: PullRequestState,
    /// When it merged; `null` unless merged.
    pub merged_at: Option<Timestamp>,
    /// A draft.
    pub is_draft: bool,
    /// When it was opened.
    pub created_at: Timestamp,
    /// Whether it merges without a conflict.
    pub mergeable: Mergeable,
    /// GitHub's merge state.
    pub merge_state_status: MergeStateStatus,
    /// GitHub's review decision; `null` when the repository requires no review.
    pub review_decision: Option<ReviewDecision>,
    /// The full head commit oid.
    pub head_ref_oid: String,
    /// The branch the PR goes onto (empty in a case recorded before the field).
    #[serde(default)]
    pub base_ref_name: String,
    /// The files the PR changes (0 in a case recorded before the field).
    #[serde(default)]
    pub changed_files: u32,
    /// The lines it adds.
    #[serde(default)]
    pub additions: u32,
    /// The lines it deletes.
    #[serde(default)]
    pub deletions: u32,
    /// The head branch's name.
    pub head_ref_name: String,
    /// The head is in another repository (a fork).
    pub is_cross_repository: bool,
    /// The head's repository; `null` when it is gone.
    pub head_repository: Option<NameWithOwner>,
    /// The PR's body.
    pub body: String,
    /// The issues the PR closes on its merge.
    pub closing_issues_references: Nodes<ClosingIssue>,
    /// The merge methods the base repository allows.
    pub repository: MergeSettings,
    /// The head commit (`commits(last: 1)`).
    pub commits: Nodes<CommitNode>,
    /// Each reviewer's latest review.
    pub latest_reviews: Nodes<Review>,
    /// The reviewers still asked to review.
    pub review_requests: Nodes<ReviewRequest>,
    /// The review threads.
    pub review_threads: Page<Thread>,
    /// The newest PR comments.
    pub comments: Nodes<PrComment>,
}

/// GraphQL's `MergeableState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Mergeable {
    /// Merges cleanly.
    Mergeable,
    /// Conflicts with the base.
    Conflicting,
    /// Not computed yet (just after a push).
    Unknown,
}

/// GraphQL's `MergeStateStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MergeStateStatus {
    /// The head is behind the base.
    Behind,
    /// Blocked by the branch rules (reviews, checks).
    Blocked,
    /// Mergeable and passing.
    Clean,
    /// Conflicts.
    Dirty,
    /// A draft.
    Draft,
    /// Mergeable with passing checks and pre-receive hooks.
    HasHooks,
    /// Not computed yet.
    Unknown,
    /// Mergeable with failing checks that are not required.
    Unstable,
}

/// GraphQL's `PullRequestReviewDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewDecision {
    /// Approved as the branch rules ask.
    Approved,
    /// A reviewer requested changes.
    ChangesRequested,
    /// A review is still required.
    ReviewRequired,
}

/// GraphQL's `PullRequestReviewState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewState {
    /// Not submitted yet.
    Pending,
    /// A comment only.
    Commented,
    /// An approval.
    Approved,
    /// Changes requested.
    ChangesRequested,
    /// Dismissed.
    Dismissed,
}

/// A repository by its `owner/name`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NameWithOwner {
    /// `owner/name`.
    pub name_with_owner: String,
}

/// One issue the PR closes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ClosingIssue {
    /// The issue number.
    pub number: u32,
    /// The issue's repository.
    pub repository: NameWithOwner,
}

/// The merge methods a repository allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeSettings {
    /// Squash allowed.
    pub squash_merge_allowed: bool,
    /// A merge commit allowed.
    pub merge_commit_allowed: bool,
    /// Rebase allowed.
    pub rebase_merge_allowed: bool,
}

/// A connection page: its nodes and whether more follow.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    /// Whether more nodes follow.
    pub page_info: PageInfo,
    /// The nodes.
    pub nodes: Vec<T>,
}

/// A page's `pageInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    /// More nodes follow this page.
    pub has_next_page: bool,
}

/// A `commits` node.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CommitNode {
    /// The commit.
    pub commit: Commit,
}

/// The head commit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    /// When it was committed: the push the comments are counted after.
    pub committed_date: Timestamp,
    /// Its checks; `null` before any.
    pub status_check_rollup: Option<Rollup>,
    /// Its `.github/workflows` folder (issue #152, `ci_workflows`); `null` without one.
    #[serde(default)]
    pub workflows: Option<TreeEntry>,
}

/// A tree entry (`Commit.file`, `Tree.entries`): its name and its object.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TreeEntry {
    /// The file's or folder's name.
    #[serde(default)]
    pub name: String,
    /// A folder's entries or a file's text; `null` for anything else.
    #[serde(default)]
    pub object: Option<GitObject>,
}

/// A tree entry's object: a folder (its entries) or a file (its text, `null` when binary).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum GitObject {
    /// A folder.
    Tree {
        /// Its entries.
        entries: Vec<TreeEntry>,
    },
    /// A file.
    Blob {
        /// Its text.
        text: Option<String>,
    },
}

/// The workflows of the PR's head commit's `.github/workflows` folder that run on a push to it,
/// and those of them a reopen runs (issue #152): their file names.
fn ci_workflows_of(node: &PullRequestNode) -> (Vec<String>, Vec<String>) {
    let base = node.base_ref_name.as_str();
    let head = node.commits.nodes.first().map(|head| &head.commit);
    let Some(Some(GitObject::Tree { entries })) = head
        .and_then(|commit| commit.workflows.as_ref())
        .map(|folder| folder.object.as_ref())
    else {
        return (Vec::new(), Vec::new());
    };
    let files: Vec<(&str, &str)> = entries
        .iter()
        .filter_map(|entry| match &entry.object {
            Some(GitObject::Blob { text: Some(text) }) => {
                Some((entry.name.as_str(), text.as_str()))
            }
            _ => None,
        })
        .collect();
    let on_a_push = super::ci_workflows::ci_on_a_pr_push(files.iter().copied(), base);
    let on_a_reopen = super::ci_workflows::ci_on_a_reopen(files.iter().copied(), base)
        .into_iter()
        .filter(|name| on_a_push.contains(name))
        .collect();
    (on_a_push, on_a_reopen)
}

/// A commit's check rollup.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Rollup {
    /// The first 100 checks.
    pub contexts: Page<CheckNode>,
}

/// One check: a check run or a commit status.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "__typename")]
pub enum CheckNode {
    /// A check run (GitHub Actions and apps).
    CheckRun {
        /// Its name.
        name: String,
        /// `QUEUED`, `IN_PROGRESS`, `COMPLETED`, …
        status: String,
        /// Its conclusion once completed.
        conclusion: Option<String>,
        /// Its number: a GitHub Actions run's is its job's id (fact F11).
        #[serde(default, rename = "databaseId")]
        database_id: Option<u64>,
        /// Its page on the app's side.
        #[serde(default, rename = "detailsUrl")]
        details_url: Option<String>,
        /// The suite it belongs to, whose app made it.
        #[serde(default, rename = "checkSuite")]
        check_suite: Option<CheckSuite>,
    },
    /// A commit status.
    StatusContext {
        /// Its name.
        context: String,
        /// `SUCCESS`, `PENDING`, `FAILURE`, `ERROR` or `EXPECTED`.
        state: String,
        /// Its page on the status's side.
        #[serde(default, rename = "targetUrl")]
        target_url: Option<String>,
    },
}

/// A check run's suite.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CheckSuite {
    /// The app that made it; `null` when gone.
    pub app: Option<CheckApp>,
}

/// The app of a check suite.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CheckApp {
    /// Its slug: `github-actions` for GitHub Actions.
    pub slug: String,
}

/// The app slug of GitHub Actions, whose check runs have a job log (fact F11).
pub const ACTIONS_APP: &str = "github-actions";

/// A comment's or review's author: an actor.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Author {
    /// The login.
    pub login: String,
    /// `User`, `Bot`, …
    #[serde(rename = "__typename")]
    pub typename: String,
    /// The node id (a `User` or `Bot`).
    #[serde(default)]
    pub id: Option<String>,
}

/// One reviewer's latest review.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    /// Its state.
    pub state: ReviewState,
    /// When it was submitted; `null` while pending.
    pub submitted_at: Option<Timestamp>,
    /// Its author; `null` for a deleted account.
    pub author: Option<Author>,
    /// The commit it reviewed.
    pub commit: Option<Oid>,
    /// Its text (fact F5: a bot that could not run says why here); empty in a case recorded
    /// before the field.
    #[serde(default)]
    pub body: String,
}

/// The user's own latest review of a PR, as read: its state (a `Pending` or `Dismissed` one too),
/// the full oid it is on and when it was submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyReview {
    /// What it says.
    pub state: ReviewState,
    /// The full oid of the commit it reviewed.
    pub commit: String,
    /// When it was submitted; none while pending.
    pub submitted_at: Option<Timestamp>,
}

/// A commit by its oid.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Oid {
    /// The full oid.
    pub oid: String,
}

/// One review request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRequest {
    /// Who is asked; `null` when gone.
    pub requested_reviewer: Option<Reviewer>,
}

/// A requested reviewer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "__typename")]
pub enum Reviewer {
    /// A person.
    User {
        /// The login.
        login: String,
        /// The node id.
        #[serde(default)]
        id: Option<String>,
    },
    /// A bot (Copilot).
    Bot {
        /// The login.
        login: String,
        /// The node id.
        #[serde(default)]
        id: Option<String>,
    },
    /// A team.
    Team {
        /// The team's slug.
        slug: String,
        /// The node id.
        #[serde(default)]
        id: Option<String>,
    },
    /// Any other kind of reviewer.
    #[serde(other)]
    Other,
}

impl Reviewer {
    /// A user's or bot's login.
    fn login(&self) -> Option<&str> {
        match self {
            Self::User { login, .. } | Self::Bot { login, .. } => Some(login),
            Self::Team { .. } | Self::Other => None,
        }
    }

    /// The login, else the team's slug.
    fn name(&self) -> Option<&str> {
        match self {
            Self::Team { slug, .. } => Some(slug),
            other => other.login(),
        }
    }

    fn id(&self) -> Option<&str> {
        match self {
            Self::User { id, .. } | Self::Bot { id, .. } | Self::Team { id, .. } => id.as_deref(),
            Self::Other => None,
        }
    }

    /// Whether the reviewer is a bot, as [`is_bot`] reads an author.
    fn is_bot(&self) -> bool {
        match self {
            Self::Bot { .. } => true,
            Self::User { login, .. } => login.ends_with("[bot]"),
            Self::Team { .. } | Self::Other => false,
        }
    }
}

/// One review thread.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    /// Its node id.
    pub id: String,
    /// Resolved.
    pub is_resolved: bool,
    /// The file it is on; `null` once the file is gone from the diff.
    #[serde(default)]
    pub path: Option<String>,
    /// The line it is on; `null` when it is outdated.
    #[serde(default)]
    pub line: Option<u32>,
    /// Its first comment (the opener's), and how many it has.
    pub comments: Counted<ThreadComment>,
    /// Its last 19 comments (absent in a case recorded before the field: then `comments` holds
    /// them all).
    #[serde(default)]
    pub recent: Option<Nodes<ThreadComment>>,
    /// Its last comment.
    pub last_comment: Nodes<ThreadComment>,
}

/// A connection's nodes and its total count (absent in a case recorded before the field).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counted<T> {
    /// How many there are.
    #[serde(default)]
    pub total_count: Option<u32>,
    /// The nodes read.
    pub nodes: Vec<T>,
}

/// A thread comment.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadComment {
    /// Its author; `null` for a deleted account.
    pub author: Option<Author>,
    /// Its text.
    #[serde(default)]
    pub body: String,
    /// When it was written (the last comment's only).
    #[serde(default)]
    pub created_at: Option<Timestamp>,
    /// Its link on GitHub (the opener's only; absent in a case recorded before the field).
    #[serde(default)]
    pub url: Option<String>,
}

/// A PR comment.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrComment {
    /// When it was written.
    pub created_at: Timestamp,
    /// The author's association with the repository (`OWNER`, `MEMBER`, `NONE`, …).
    pub author_association: String,
    /// Its author; `null` for a deleted account.
    pub author: Option<Author>,
    /// Its text.
    #[serde(default)]
    pub body: String,
    /// Its link on GitHub (absent in a case recorded before the field).
    #[serde(default)]
    pub url: Option<String>,
}

/// What one read of a PR found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrRead {
    /// Open: its facts.
    Open(Box<PrFacts>),
    /// Merged.
    Merged {
        /// When; `None` only when GitHub named no time.
        merged_at: Option<Timestamp>,
        /// The issues it closed.
        closes: Vec<IssueKey>,
    },
    /// Closed without a merge.
    Closed,
}

impl PrRead {
    /// Whether GitHub had yet to compute the PR's mergeability at this read: `UNKNOWN` as its
    /// `mergeable` or its merge state, the normal case right after a push. Neither word's
    /// settling moves the probe's line (`probe::BoardProbe::pull`), nor `updatedAt`, so the
    /// poll reads such a PR again (`work/poll`'s `read_due`), or no rule that waits on it would
    /// ever run.
    #[must_use]
    pub(crate) fn awaits_mergeability(&self) -> bool {
        match self {
            Self::Open(facts) => {
                facts.mergeable == Mergeable::Unknown
                    || facts.merge_state == MergeStateStatus::Unknown
            }
            Self::Merged { .. } | Self::Closed => false,
        }
    }

    /// The head (its full oid) of an open read with zero checks (`pr_merge::ran_no_checks`):
    /// CI may not have registered yet, and a head no CI reports on moves no probe line, so the
    /// poll reads it once more (final review 2: "No checks ran." is asked on that later read).
    #[must_use]
    pub(crate) fn no_checks_head(&self) -> Option<&str> {
        match self {
            Self::Open(facts) if super::pr_merge::ran_no_checks(facts) => {
                Some(facts.head_oid.as_str())
            }
            Self::Open(_) | Self::Merged { .. } | Self::Closed => None,
        }
    }
}

/// The checks of the head per `gh pr checks` bucket.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckCounts {
    /// Passed.
    pub pass: u32,
    /// Failed.
    pub fail: u32,
    /// Queued or running.
    pub pending: u32,
    /// Skipped or neutral.
    pub skipping: u32,
    /// Cancelled.
    pub cancel: u32,
}

/// A check's `gh pr checks` bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bucket {
    /// Passed.
    Pass,
    /// Skipped or neutral.
    Skipping,
    /// Failed, errored, timed out or needs an action.
    Fail,
    /// Cancelled.
    Cancel,
    /// Anything else: queued, running, expected.
    Pending,
}

/// The merge methods a repository allows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeMethods {
    /// Squash.
    pub squash: bool,
    /// A merge commit.
    pub merge: bool,
    /// Rebase.
    pub rebase: bool,
}

/// A merge method, in the Setup's words (`mergeMethod`) on the wire: the MERGE? card names
/// it (`MergeFacts.method`). GitHub's `PullRequestMergeMethod` word is the GitHub client's
/// (`github::pr::merge_pull_request`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum MergeMethod {
    /// Squash and merge.
    Squash,
    /// A merge commit.
    Merge,
    /// Rebase and merge.
    Rebase,
}

/// An open PR's facts. The serialized fields are the cases' (`pr-facts.json`, its names and
/// omissions); the skipped ones are the engine's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the facts are independent flags, not a state machine"
)]
pub struct PrFacts {
    /// The PR's web URL.
    pub url: String,
    /// A draft.
    pub draft: bool,
    /// The head's first 12 characters.
    pub head: String,
    /// When it was opened.
    pub created_at: Timestamp,
    /// Whether it merges without a conflict.
    pub mergeable: Mergeable,
    /// GitHub's merge state.
    pub merge_state: MergeStateStatus,
    /// GitHub's review decision.
    pub review: Option<ReviewDecision>,
    /// The head's checks per bucket.
    pub checks: CheckCounts,
    /// The failing and cancelled checks' names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failing: Vec<String>,
    /// More than 100 checks: the list is cut.
    #[serde(skip_serializing_if = "is_false")]
    pub checks_truncated: bool,
    /// The people (not the user) who approved the head.
    pub approved_on_head: Vec<String>,
    /// The people (not the user) whose approval is of an older head.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub approved_earlier: Vec<String>,
    /// Whoever's latest review requests changes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes_requested: Vec<String>,
    /// The latest reviews of people other than the user.
    pub human_reviews: usize,
    /// Every requested reviewer (login, else team slug, else `ghost`).
    pub requested: Vec<String>,
    /// The human reviewers G3 still waits on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub awaiting: Vec<String>,
    /// Only these approvals stand between G3 and a pass; or, on a PR GitHub reads approved
    /// and `CLEAN` with nothing for the Worker, between it and the merge: a stale approver,
    /// one asked again, a replied thread's opener (issue #128).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_only_for: Option<Vec<String>>,
    /// The openers of the threads that wait on the Worker (a bot's as `<login> (bot)`).
    pub unresolved: Vec<String>,
    /// The openers of the threads the user replied to, which wait on them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answered: Vec<String>,
    /// The thread ids the engine may resolve.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resolvable: Vec<String>,
    /// More than 100 threads: the list is cut.
    #[serde(skip_serializing_if = "is_false")]
    pub threads_truncated: bool,
    /// The trusted comments after the push, as `<login>@<time>`.
    pub comments_after_push: Vec<String>,
    /// G1 mergeable, G2 checks, G3 reviews.
    pub gates: [bool; 3],
    /// The PR's node id.
    #[serde(skip)]
    pub id: String,
    /// The full head oid.
    #[serde(skip)]
    pub head_oid: String,
    /// The files the PR changes: the MERGE? card's size.
    #[serde(skip)]
    pub changed_files: u32,
    /// The lines it adds.
    #[serde(skip)]
    pub additions: u32,
    /// The lines it deletes.
    #[serde(skip)]
    pub deletions: u32,
    /// The head branch.
    #[serde(skip)]
    pub head_ref_name: String,
    /// The PR's description: a take over's Worker reads it as data (Review desk Task 18a).
    #[serde(skip)]
    pub body: String,
    /// The issues it closes on its merge.
    #[serde(skip)]
    pub closes: Vec<IssueKey>,
    /// The merge methods the repository allows.
    #[serde(skip)]
    pub merge_methods: MergeMethods,
    /// The AI reviewer that opened a resolvable thread (3A-U5): asked to review again once
    /// its threads are resolved.
    #[serde(skip)]
    pub resolvable_by: Option<AiReviewer>,
    /// Each reviewer's node id by login (a team's by slug).
    #[serde(skip)]
    pub reviewer_ids: BTreeMap<String, String>,
    /// The head is in another repository.
    #[serde(skip)]
    pub is_cross_repository: bool,
    /// The head's repository; `None` when gone.
    #[serde(skip)]
    pub head_repo: Option<RepoName>,
    /// The newest of the waiting threads' last comments, the kept comments after the push and
    /// the changes-requested reviews: what a review fix acts on.
    #[serde(skip)]
    pub newest_review_at: Option<Timestamp>,
    /// What a review fix acts on comes from bots alone.
    #[serde(skip)]
    pub review_by_bots_only: bool,
    /// The login the facts were read as (`me`, the token's); none when no login was read,
    /// and then the follow sends no fix (Global Constraints: `NO_LOGIN`).
    #[serde(skip)]
    pub me: Option<String>,
    /// The user's own latest review (the Review desk); none with no review of `me`, or no login.
    #[serde(skip)]
    pub my_review: Option<MyReview>,
    /// When the work layer asked GitHub for this read (its clock, before the call); none from
    /// a read nobody stamped. A lost review send is decided "not found" only from a read
    /// fetched long enough after the send left: an earlier one may not show it yet.
    #[serde(skip)]
    pub fetched_at: Option<Timestamp>,
    /// The branch the PR goes onto: a conflict round merges it in (P1 Task 11).
    #[serde(skip)]
    pub base: String,
    /// The threads that wait on the Worker (`unresolved`'s), oldest first, with what a review
    /// round's text carries (P1 Task 11).
    #[serde(skip)]
    pub open_threads: Vec<OpenThread>,
    /// The trusted comments after the push (`commentsAfterPush`'), with their text.
    #[serde(skip)]
    pub kept_comments: Vec<KeptComment>,
    /// Open bot feedback that is no review thread (issue #137): the issue comments, written
    /// after the head's push, of a bot that reviews this PR (`bot_comments_after_push`).
    #[serde(skip)]
    pub bot_comments: Vec<KeptComment>,
    /// The failing and cancelled checks (`failing`'s), with what a checks round's text carries.
    #[serde(skip)]
    pub failing_checks: Vec<FailingCheck>,
    /// Each thread's last comment, its author's login and its text, by thread id: a fix
    /// round's reply that landed shows here as the user's, with the reply's text.
    #[serde(skip)]
    pub last_comments: BTreeMap<String, (String, String)>,
    /// The bots' reviews that reviewed nothing (fact F5): a `COMMENTED` review by a bot with
    /// a text and no thread of that bot, its login and its text. Never an approval.
    #[serde(skip)]
    pub bots_not_reviewed: Vec<(String, String)>,
    /// The head's workflows that run on a push to this PR (issue #152, `ci_workflows`): with
    /// one, zero checks on two reads is CI that did not start, not a repository with no CI.
    #[serde(skip)]
    pub ci_workflows: Vec<String>,
    /// Those of `ci_workflows` a reopen of the PR runs (issue #152, `ci_workflows::ci_on_a_reopen`):
    /// with one, Jarvis starts CI that did not start by closing and reopening the PR once
    /// (`domain::ci_start`).
    #[serde(skip)]
    pub ci_on_reopen: Vec<String>,
}

/// A review thread that waits on the Worker, as a review round's text carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenThread {
    /// Its node id: the reply's target.
    pub id: String,
    /// The file it is on, when GitHub names one.
    pub path: Option<String>,
    /// The line it is on, when it is not outdated.
    pub line: Option<u32>,
    /// Its comments in order, each author's login (`ghost` for a deleted account) and text: the
    /// opener's first, then its last ones (`earlier` left out between them).
    pub comments: Vec<(String, String)>,
    /// How many comments after the opener's are left out (a long thread: its last 19 are read).
    pub earlier: u32,
    /// The opener's node id, which asks them to review again once answered.
    pub opener_id: Option<String>,
    /// The opener is a bot.
    pub by_bot: bool,
    /// The link of the opener's comment (issue #137): a person opens the thread by it.
    pub url: Option<String>,
}

impl OpenThread {
    /// The opener's login.
    #[must_use]
    pub fn opener(&self) -> &str {
        self.comments.first().map_or("ghost", |(login, _)| login)
    }

    /// Where it is: `<path>:<line>`, `<path>` without a line, `the PR` without a path.
    #[must_use]
    pub fn place(&self) -> String {
        match (&self.path, self.line) {
            (Some(path), Some(line)) => format!("{path}:{line}"),
            (Some(path), None) => path.clone(),
            (None, _) => "the PR".to_owned(),
        }
    }
}

/// A trusted PR comment after the push, as a review round's text carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptComment {
    /// Its author's login.
    pub author: String,
    /// Its text.
    pub body: String,
    /// Its link on GitHub (issue #137), when it was read.
    pub url: Option<String>,
}

/// A failing or cancelled check, as a checks round's text carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailingCheck {
    /// Its name.
    pub name: String,
    /// Its conclusion (a status's state): `FAILURE`, `CANCELLED`, `TIMED_OUT`, …
    pub conclusion: String,
    /// Its GitHub Actions job's id: the job's log holds the failing lines (fact F11); none
    /// for another app's check or a status.
    pub job: Option<u64>,
    /// Its page on the app's side (`detailsUrl`, a status's `targetUrl`).
    pub link: Option<String>,
    /// The last lines of its job's log, or why they did not read; none before the engine read
    /// them (`work::poll`, only when a checks round is about to be sent).
    pub log: Option<Result<String, String>>,
}

impl PrFacts {
    /// Whether a checks round on these facts waits for its logs: a GitHub Actions check whose
    /// job log the engine did not read yet.
    #[must_use]
    pub fn needs_logs(&self) -> bool {
        self.failing_checks
            .iter()
            .any(|check| check.job.is_some() && check.log.is_none())
    }
}

/// What the HUD shows of an open PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrHud {
    /// The words of G1 to G3.
    pub gates: [GateWord; 3],
    /// Whose move it is.
    pub wait: PrWait,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// The `gh pr checks` bucket of one check (cli/cli `pkg/cmd/pr/checks`): the conclusion of a
/// completed run, else its status; a status context's state.
#[must_use]
fn bucket_of(check: &CheckNode) -> Bucket {
    let state = match check {
        CheckNode::StatusContext { state, .. } => Some(state.as_str()),
        CheckNode::CheckRun {
            status, conclusion, ..
        } if status == "COMPLETED" => conclusion.as_deref(),
        CheckNode::CheckRun { status, .. } => Some(status.as_str()),
    };
    match state {
        Some("SUCCESS") => Bucket::Pass,
        Some("SKIPPED" | "NEUTRAL") => Bucket::Skipping,
        Some("ERROR" | "FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED") => Bucket::Fail,
        Some("CANCELLED") => Bucket::Cancel,
        _ => Bucket::Pending,
    }
}

/// Whether an author is a bot: no author (a deleted account), a `Bot`, or a `[bot]` login.
fn is_bot(author: Option<&Author>) -> bool {
    author.is_none_or(|author| author.typename == "Bot" || author.login.ends_with("[bot]"))
}

/// An author's login, `ghost` for a deleted account.
fn login_of(author: Option<&Author>) -> &str {
    author.map_or("ghost", |author| author.login.as_str())
}

/// The AI reviewer `author` is (the `AiReviewer` seam, 3A-U5).
fn ai_reviewer_of(author: Option<&Author>) -> Option<AiReviewer> {
    author.and_then(|author| AiReviewer::of_login(&author.login))
}

/// Whether `login` is the token's own.
fn is_me(login: &str, me: Option<&str>) -> bool {
    me == Some(login)
}

/// `list` without repeats, in first-seen order.
fn unique(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for entry in list {
        if !seen.contains(&entry) {
            seen.push(entry);
        }
    }
    seen
}

/// `read` stamped with when it was fetched ([`PrFacts::fetched_at`]).
#[must_use]
pub(crate) fn fetched_at(mut read: PrRead, at: Timestamp) -> PrRead {
    if let PrRead::Open(facts) = &mut read {
        facts.fetched_at = Some(at);
    }
    read
}

/// The facts of one pull request; `me` is the token's login (none: no thread reads as answered,
/// no comment is the user's).
#[must_use]
pub(crate) fn facts_of(node: &PullRequestNode, me: Option<&str>) -> PrRead {
    match node.state {
        PullRequestState::Merged => PrRead::Merged {
            merged_at: node.merged_at.clone(),
            closes: closes_of(node),
        },
        PullRequestState::Closed => PrRead::Closed,
        PullRequestState::Open => PrRead::Open(Box::new(open_facts(node, me))),
    }
}

fn closes_of(node: &PullRequestNode) -> Vec<IssueKey> {
    node.closing_issues_references
        .nodes
        .iter()
        .filter_map(|issue| {
            RepoName::new(issue.repository.name_with_owner.as_str())
                .ok()
                .map(|repo| IssueKey {
                    repo,
                    number: issue.number,
                })
        })
        .collect()
}

/// The head's checks.
struct Checks {
    counts: CheckCounts,
    failing: Vec<FailingCheck>,
    complete: bool,
    total: usize,
}

/// `check` as a failing one: its name, conclusion, Actions job and link.
fn failing_of(check: &CheckNode) -> FailingCheck {
    match check {
        CheckNode::CheckRun {
            name,
            status,
            conclusion,
            database_id,
            details_url,
            check_suite,
        } => FailingCheck {
            name: name.clone(),
            conclusion: conclusion.clone().unwrap_or_else(|| status.clone()),
            job: database_id.filter(|_| {
                check_suite
                    .as_ref()
                    .and_then(|suite| suite.app.as_ref())
                    .is_some_and(|app| app.slug == ACTIONS_APP)
            }),
            link: details_url.clone(),
            log: None,
        },
        CheckNode::StatusContext {
            context,
            state,
            target_url,
        } => FailingCheck {
            name: context.clone(),
            conclusion: state.clone(),
            job: None,
            link: target_url.clone(),
            log: None,
        },
    }
}

/// The checks of `head` per bucket, as a PR's facts count them (the quick read's input).
#[must_use]
pub(crate) fn check_counts(head: Option<&Commit>) -> CheckCounts {
    checks_of(head).counts
}

fn checks_of(head: Option<&Commit>) -> Checks {
    let (nodes, complete) = head
        .and_then(|commit| commit.status_check_rollup.as_ref())
        .map_or((&[][..], true), |rollup| {
            (
                rollup.contexts.nodes.as_slice(),
                !rollup.contexts.page_info.has_next_page,
            )
        });
    let mut counts = CheckCounts::default();
    let mut failing = Vec::new();
    for check in nodes {
        let bucket = bucket_of(check);
        let count = match bucket {
            Bucket::Pass => &mut counts.pass,
            Bucket::Skipping => &mut counts.skipping,
            Bucket::Fail => &mut counts.fail,
            Bucket::Cancel => &mut counts.cancel,
            Bucket::Pending => &mut counts.pending,
        };
        *count += 1;
        if matches!(bucket, Bucket::Fail | Bucket::Cancel) {
            failing.push(failing_of(check));
        }
    }
    Checks {
        counts,
        failing,
        complete,
        total: nodes.len(),
    }
}

/// The open review threads, sorted by whose move they wait on.
#[derive(Default)]
struct Threads {
    unresolved: Vec<String>,
    answered: Vec<String>,
    resolvable: Vec<String>,
    resolvable_by: Option<AiReviewer>,
    /// Every `unresolved` opener is a bot.
    unresolved_by_bots: bool,
    /// The newest last comment of an `unresolved` thread.
    newest: Option<Timestamp>,
    /// The `unresolved` threads, as a review round's text carries them.
    open: Vec<OpenThread>,
    /// Each thread's last comment: its author and text, by thread id.
    last_comments: BTreeMap<String, (String, String)>,
}

/// An open thread waits on the Worker until the user's account replied last, then on its
/// opener: a person's thread is resolvable once its opener approved the head after that reply,
/// a bot's at once (no person can agree).
fn threads_of(node: &PullRequestNode, me: Option<&str>) -> Threads {
    let approved_at: BTreeMap<&str, Option<i64>> = node
        .latest_reviews
        .nodes
        .iter()
        .filter(|review| {
            review.state == ReviewState::Approved && on_head(review, &node.head_ref_oid)
        })
        .map(|review| {
            (
                login_of(review.author.as_ref()),
                review.submitted_at.as_ref().map(Timestamp::epoch_millis),
            )
        })
        .collect();
    let mut threads = Threads {
        unresolved_by_bots: true,
        // Every thread's, a resolved one's too: a reply that landed before a reviewer resolved
        // the thread still shows.
        last_comments: node
            .review_threads
            .nodes
            .iter()
            .filter_map(|thread| {
                let last = thread.last_comment.nodes.first()?;
                Some((
                    thread.id.clone(),
                    (login_of(last.author.as_ref()).to_owned(), last.body.clone()),
                ))
            })
            .collect(),
        ..Threads::default()
    };
    for thread in node
        .review_threads
        .nodes
        .iter()
        .filter(|open| !open.is_resolved)
    {
        let opener = thread
            .comments
            .nodes
            .first()
            .and_then(|comment| comment.author.as_ref());
        let last = thread.last_comment.nodes.first();
        let last_author = last.and_then(|comment| comment.author.as_ref());
        let last_at = last.and_then(|comment| comment.created_at.as_ref());
        // The user's account replied last: on another's thread that is the user's answer; on
        // the user's own thread only the engine's marked reply answers it (one account posts
        // both, P1), and the thread then waits on the user.
        let is_answered = is_me(login_of(last_author), me)
            && (!is_me(login_of(opener), me)
                || last.is_some_and(|comment| fix_round::is_engine_reply(&comment.body)));
        if !is_answered {
            let login = login_of(opener);
            threads.unresolved.push(if is_bot(opener) {
                format!("{login} (bot)")
            } else {
                login.to_owned()
            });
            threads.unresolved_by_bots &= is_bot(opener);
            threads.newest = threads.newest.max(last_at.cloned());
            threads.open.push(open_thread(thread, opener));
            continue;
        }
        if is_bot(opener)
            || matches!(
                (approved_at.get(login_of(opener)).copied().flatten(), last_at),
                (Some(approved), Some(at)) if approved > at.epoch_millis()
            )
        {
            threads.resolvable.push(thread.id.clone());
            threads.resolvable_by = threads.resolvable_by.or(ai_reviewer_of(opener));
        } else {
            threads.answered.push(login_of(opener).to_owned());
        }
    }
    threads
}

/// A trusted comment after the push as `commentsAfterPush` names it: `<login>@<time>`.
fn at_time(comment: &PrComment) -> String {
    format!(
        "{}@{}",
        login_of(comment.author.as_ref()),
        comment.created_at.as_str()
    )
}

/// A trusted comment after the push, as a review round's text carries it.
fn kept_comment(comment: &PrComment) -> KeptComment {
    KeptComment {
        author: login_of(comment.author.as_ref()).to_owned(),
        body: comment.body.clone(),
        url: comment.url.clone(),
    }
}

/// `thread`, opened by `opener`, as a review round's text carries it.
fn open_thread(thread: &Thread, opener: Option<&Author>) -> OpenThread {
    let pair = |comment: &ThreadComment| {
        (
            login_of(comment.author.as_ref()).to_owned(),
            comment.body.clone(),
        )
    };
    let first = thread.comments.nodes.iter().map(pair);
    let (comments, earlier) = match thread
        .recent
        .as_ref()
        .filter(|recent| !recent.nodes.is_empty())
    {
        // A case recorded before `recent`: `comments` holds every comment read.
        None => (first.collect(), 0),
        Some(recent) => {
            let read = u32::try_from(recent.nodes.len()).unwrap_or(u32::MAX);
            let total = thread.comments.total_count.unwrap_or(read);
            if total <= read {
                // The last ones are all of them, the opener's first.
                (recent.nodes.iter().map(pair).collect(), 0)
            } else {
                (
                    first.chain(recent.nodes.iter().map(pair)).collect(),
                    total - read - 1,
                )
            }
        }
    };
    OpenThread {
        id: thread.id.clone(),
        path: thread.path.clone().filter(|path| !path.is_empty()),
        line: thread.line,
        comments,
        earlier,
        opener_id: opener.and_then(|author| author.id.clone()),
        by_bot: is_bot(opener),
        url: thread
            .comments
            .nodes
            .first()
            .and_then(|comment| comment.url.clone()),
    }
}

fn on_head(review: &Review, head: &str) -> bool {
    review
        .commit
        .as_ref()
        .is_some_and(|commit| commit.oid == head)
}

/// Each reviewer's node id: the review authors', then the requested reviewers' (a team's by
/// slug).
fn reviewer_ids_of(node: &PullRequestNode) -> BTreeMap<String, String> {
    let authors = node
        .latest_reviews
        .nodes
        .iter()
        .filter_map(|review| review.author.as_ref())
        .filter_map(|author| Some((author.login.clone(), author.id.clone()?)));
    let requested = node
        .review_requests
        .nodes
        .iter()
        .filter_map(|request| request.requested_reviewer.as_ref())
        .filter_map(|reviewer| Some((reviewer.name()?.to_owned(), reviewer.id()?.to_owned())));
    authors.chain(requested).collect()
}

/// The comments the engine may act on, after the push: the user's, a requested reviewer's or a
/// writer's. On a public repository anyone else's comment is untrusted text, and a `fix:`
/// message would hand it to the Worker as an instruction.
fn comments_after_push<'a>(node: &'a PullRequestNode, me: Option<&str>) -> Vec<&'a PrComment> {
    let pushed_at = node
        .commits
        .nodes
        .first()
        .map_or(0, |head| head.commit.committed_date.epoch_millis());
    let requested: Vec<&str> = node
        .review_requests
        .nodes
        .iter()
        .filter_map(|request| request.requested_reviewer.as_ref()?.login())
        .collect();
    node.comments
        .nodes
        .iter()
        .filter(|comment| {
            let login = login_of(comment.author.as_ref());
            !is_bot(comment.author.as_ref())
                && (is_me(login, me)
                    || requested.contains(&login)
                    || WRITERS.contains(&comment.author_association.as_str()))
                && comment.created_at.epoch_millis() > pushed_at
        })
        .collect()
}

/// Open bot feedback that is no review thread (issue #137), by one plain rule: a comment on the
/// PR written after the head's push by a bot that reviews this PR (it has a review on it, or
/// is asked to review). The text is not read: a bot that reviews and then comments is taken to
/// ask for a change, and a bot that reviews nothing (a CI summary, a preview link) is not. A
/// push of the head answers every earlier comment, as it does for a person's
/// ([`comments_after_push`]).
fn bot_comments_after_push(node: &PullRequestNode) -> Vec<&PrComment> {
    let pushed_at = node
        .commits
        .nodes
        .first()
        .map_or(0, |head| head.commit.committed_date.epoch_millis());
    let reviewers: Vec<&str> = node
        .latest_reviews
        .nodes
        .iter()
        .filter_map(|review| review.author.as_ref())
        .map(|author| author.login.as_str())
        .chain(
            node.review_requests
                .nodes
                .iter()
                .filter_map(|request| request.requested_reviewer.as_ref()?.login()),
        )
        .collect();
    node.comments
        .nodes
        .iter()
        .filter(|comment| {
            comment.author.as_ref().is_some_and(|author| {
                is_bot(Some(author)) && reviewers.contains(&author.login.as_str())
            }) && comment.created_at.epoch_millis() > pushed_at
        })
        .collect()
}

/// Every requested reviewer: the login, else the team's slug, else `ghost`.
fn requested_of(node: &PullRequestNode) -> Vec<String> {
    node.review_requests
        .nodes
        .iter()
        .map(|request| {
            request
                .requested_reviewer
                .as_ref()
                .and_then(Reviewer::name)
                .unwrap_or("ghost")
                .to_owned()
        })
        .collect()
}

/// What the latest reviews and the review requests say.
struct ReviewFacts {
    approved_on_head: Vec<String>,
    approved_earlier: Vec<String>,
    changes_requested: Vec<String>,
    human_reviews: usize,
    awaiting: Vec<String>,
    /// The newest changes-requested review.
    newest_changes: Option<Timestamp>,
    /// A person requested changes.
    person_changes: bool,
    /// A bot requested changes.
    bot_changes: bool,
}

fn reviews_of(node: &PullRequestNode, me: Option<&str>) -> ReviewFacts {
    let head = node.head_ref_oid.as_str();
    let reviews = &node.latest_reviews.nodes;
    let human_other = |review: &&Review| {
        !is_bot(review.author.as_ref()) && !is_me(login_of(review.author.as_ref()), me)
    };
    let approved = |review: &&Review| review.state == ReviewState::Approved;
    let logins = |list: Vec<&Review>| -> Vec<String> {
        list.into_iter()
            .map(|review| login_of(review.author.as_ref()).to_owned())
            .collect()
    };
    let approved_on_head = logins(
        reviews
            .iter()
            .filter(approved)
            .filter(|review| on_head(review, head))
            .filter(human_other)
            .collect(),
    );
    let approved_earlier = logins(
        reviews
            .iter()
            .filter(approved)
            .filter(|review| !on_head(review, head))
            .filter(human_other)
            .collect(),
    );
    let changes: Vec<&Review> = reviews
        .iter()
        .filter(|review| review.state == ReviewState::ChangesRequested)
        .collect();
    let changes_requested = logins(changes.clone());
    let human_reviews = reviews.iter().filter(human_other).count();

    // Every human reviewer approves the head, not only as many as the branch rules need: one
    // still asked to review (a person or a team) or whose latest review is not an approval of
    // the head holds G3. Bots and the user do not.
    let requested_humans = node
        .review_requests
        .nodes
        .iter()
        .filter_map(|request| request.requested_reviewer.as_ref())
        .filter_map(|reviewer| match reviewer {
            Reviewer::Team { slug, .. } => Some(slug.clone()),
            Reviewer::User { login, .. } | Reviewer::Bot { login, .. }
                if !reviewer.is_bot() && !is_me(login, me) =>
            {
                Some(login.clone())
            }
            _ => None,
        });
    let not_approved_on_head = reviews
        .iter()
        .filter(human_other)
        .filter(|review| !(review.state == ReviewState::Approved && on_head(review, head)))
        .map(|review| login_of(review.author.as_ref()).to_owned());
    ReviewFacts {
        approved_on_head,
        approved_earlier,
        changes_requested,
        human_reviews,
        awaiting: unique(requested_humans.chain(not_approved_on_head)),
        newest_changes: changes
            .iter()
            .filter_map(|review| review.submitted_at.clone())
            .max(),
        person_changes: changes.iter().any(|review| !is_bot(review.author.as_ref())),
        bot_changes: changes.iter().any(|review| is_bot(review.author.as_ref())),
    }
}

/// Issue #128: the reviewers G3 still waits on when GitHub reads the PR approved and `CLEAN`
/// (its branch rules let the merge through) and nothing waits on the Worker: an approval of an
/// older head, a reviewer asked again, the opener of a thread the engine replied to. They are
/// only missing approvals, so the merge rule decides (step 13), never a wait with no end. None
/// otherwise, or when no one is left.
fn only_approvals_left(
    node: &PullRequestNode,
    me: Option<&str>,
    (awaiting, changes_requested): (&[String], &[String]),
    threads: &Threads,
) -> Option<Vec<String>> {
    let github_lets_it_through = node.review_decision == Some(ReviewDecision::Approved)
        && node.mergeable == Mergeable::Mergeable
        && node.merge_state_status == MergeStateStatus::Clean
        && !node.review_threads.page_info.has_next_page
        && threads.unresolved.is_empty()
        && threads.resolvable.is_empty()
        && changes_requested.is_empty();
    if !github_lets_it_through {
        return None;
    }
    let holders = unique(
        awaiting
            .iter()
            .chain(&threads.answered)
            .filter(|login| !is_me(login, me))
            .cloned(),
    );
    (!holders.is_empty()).then_some(holders)
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat read of the node into its facts, field by field"
)]
fn open_facts(node: &PullRequestNode, me: Option<&str>) -> PrFacts {
    let (ci_workflows, ci_on_reopen) = ci_workflows_of(node);
    let ReviewFacts {
        approved_on_head,
        approved_earlier,
        changes_requested,
        human_reviews,
        awaiting,
        newest_changes,
        person_changes,
        bot_changes,
    } = reviews_of(node, me);
    let checks = checks_of(node.commits.nodes.first().map(|head| &head.commit));
    let threads = threads_of(node, me);
    let threads_complete = !node.review_threads.page_info.has_next_page;
    let kept = comments_after_push(node, me);
    let bot_kept = bot_comments_after_push(node);
    let is_approved_otherwise = threads_complete
        && threads.unresolved.is_empty()
        && threads.answered.is_empty()
        && threads.resolvable.is_empty()
        && node.review_decision == Some(ReviewDecision::Approved)
        && !approved_on_head.is_empty();

    let g1 = node.mergeable == Mergeable::Mergeable
        && !matches!(
            node.merge_state_status,
            MergeStateStatus::Blocked | MergeStateStatus::Dirty
        );
    let g2 = checks.complete
        && checks.total > 0
        && (checks.counts.pass + checks.counts.skipping) as usize == checks.total;
    let g3 = is_approved_otherwise && awaiting.is_empty();
    let waits_only_for = if is_approved_otherwise && !awaiting.is_empty() {
        Some(awaiting.clone())
    } else if g3 {
        None
    } else {
        only_approvals_left(node, me, (&awaiting, &changes_requested), &threads)
    };

    let newest_review_at = [
        threads.newest.clone(),
        kept.iter().map(|comment| comment.created_at.clone()).max(),
        bot_kept
            .iter()
            .map(|comment| comment.created_at.clone())
            .max(),
        newest_changes,
    ]
    .into_iter()
    .flatten()
    .max();
    let review_by_bots_only =
        (!threads.unresolved.is_empty() || bot_changes || !bot_kept.is_empty())
            && threads.unresolved_by_bots
            && kept.is_empty()
            && !person_changes;

    PrFacts {
        url: node.url.clone(),
        draft: node.is_draft,
        head: node.head_ref_oid.chars().take(SHORT_HEAD).collect(),
        created_at: node.created_at.clone(),
        mergeable: node.mergeable,
        merge_state: node.merge_state_status,
        review: node.review_decision,
        checks: checks.counts,
        failing: checks
            .failing
            .iter()
            .map(|check| check.name.clone())
            .collect(),
        checks_truncated: !checks.complete,
        approved_on_head,
        approved_earlier,
        changes_requested,
        human_reviews,
        requested: requested_of(node),
        waits_only_for,
        awaiting,
        unresolved: threads.unresolved,
        answered: unique(threads.answered),
        resolvable: threads.resolvable,
        threads_truncated: !threads_complete,
        comments_after_push: kept.iter().map(|comment| at_time(comment)).collect(),
        gates: [g1, g2, g3],
        id: node.id.clone(),
        head_oid: node.head_ref_oid.clone(),
        changed_files: node.changed_files,
        additions: node.additions,
        deletions: node.deletions,
        head_ref_name: node.head_ref_name.clone(),
        body: node.body.clone(),
        closes: closes_of(node),
        merge_methods: MergeMethods {
            squash: node.repository.squash_merge_allowed,
            merge: node.repository.merge_commit_allowed,
            rebase: node.repository.rebase_merge_allowed,
        },
        resolvable_by: threads.resolvable_by,
        reviewer_ids: reviewer_ids_of(node),
        is_cross_repository: node.is_cross_repository,
        head_repo: node
            .head_repository
            .as_ref()
            .and_then(|repo| RepoName::new(repo.name_with_owner.as_str()).ok()),
        newest_review_at,
        review_by_bots_only,
        me: me.map(str::to_owned),
        base: node.base_ref_name.clone(),
        ci_workflows,
        ci_on_reopen,
        open_threads: threads.open,
        kept_comments: kept.iter().map(|comment| kept_comment(comment)).collect(),
        bot_comments: bot_kept
            .iter()
            .map(|comment| kept_comment(comment))
            .collect(),
        failing_checks: checks.failing,
        last_comments: threads.last_comments,
        bots_not_reviewed: bots_not_reviewed(node),
        my_review: my_review_of(node, me),
        fetched_at: None,
    }
}

/// The latest review of `me` on the PR. A review GitHub names no commit of reads as none: a
/// verdict and an approval must name the exact commit they hold at.
fn my_review_of(node: &PullRequestNode, me: Option<&str>) -> Option<MyReview> {
    let me = me?;
    let review = node.latest_reviews.nodes.iter().find(|review| {
        review
            .author
            .as_ref()
            .is_some_and(|author| author.login == me)
    })?;
    Some(MyReview {
        state: review.state,
        commit: review.commit.as_ref()?.oid.clone(),
        submitted_at: review.submitted_at.clone(),
    })
}

/// The bots' `COMMENTED` reviews with a text that opened no thread (fact F5: a bot that could
/// not run answers so, its reason as the text): each one's login and text.
fn bots_not_reviewed(node: &PullRequestNode) -> Vec<(String, String)> {
    let openers: Vec<&str> = node
        .review_threads
        .nodes
        .iter()
        .filter_map(|thread| thread.comments.nodes.first())
        .map(|comment| login_of(comment.author.as_ref()))
        .collect();
    node.latest_reviews
        .nodes
        .iter()
        .filter(|review| review.state == ReviewState::Commented && is_bot(review.author.as_ref()))
        .filter(|review| !review.body.trim().is_empty())
        .filter(|review| !openers.contains(&login_of(review.author.as_ref())))
        .map(|review| {
            (
                login_of(review.author.as_ref()).to_owned(),
                review.body.trim().to_owned(),
            )
        })
        .collect()
}

/// "a", "a and b", "a, b and c".
fn listed<S: AsRef<str>>(parts: &[S]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [rest @ .., last] => format!(
            "{} and {}",
            rest.iter()
                .map(AsRef::as_ref)
                .collect::<Vec<_>>()
                .join(", "),
            last.as_ref()
        ),
    }
}

fn wait(owner: WaitOwner, who: Option<&str>, text: impl Into<String>) -> PrWait {
    PrWait {
        owner,
        who: who.map(ToOwned::to_owned),
        text: text.into(),
    }
}

/// The HUD's view of an open PR from its facts: the words of G1 to G3, and whose move it is.
///
/// G1 is `conflict` only on a real conflict (`CONFLICTING` or `DIRTY`); a `BLOCKED` merge state
/// fails the G1 boolean but is the other gates' doing, so it shows `ok`. G2 is `red` on a
/// failing or cancelled check, `run` while one is pending (or the list is cut at 100), `na` with
/// no check yet. G3 is `changes` on requested changes or a thread that waits on the Worker,
/// `stale` when the only approvals are on an older head, `wait` otherwise until every human
/// reviewer approved the head.
#[cfg(test)]
#[must_use]
pub(crate) fn hud_of(facts: &PrFacts) -> PrHud {
    hud_of_with(
        facts,
        &PrBasis {
            follow: true,
            reviewers: Reviewers::Codeowners,
        },
    )
}

/// The user's merge on a repository whose branch rules ask no review.
const NO_REVIEW_REQUIRED: &str = "You decide the merge: the repository requires no review";

/// `BLOCKED` with no review asked of anyone: a branch rule that is not a review holds the merge.
const BRANCH_RULE_HOLDS: &str = "GitHub holds the merge: a branch rule other than a review";

/// GitHub requires a review and the Setup's Reviewers is None: Jarvis asks nobody, so GitHub's
/// own rule holds the merge (issue #141).
const REVIEW_RULE_HOLDS: &str =
    "GitHub's rule holds the merge: it requires a review, and the Setup's Reviewers is None";

/// Why a fix or a resolve is the user's while the flow's step 12 is switched off (P4 Task 3,
/// Ruling R3): Jarvis sends none.
pub(crate) const FOLLOW_IS_OFF: &str = "Follow CI and reviews is switched off";

/// What the HUD's view of a PR reads beside the PR's facts.
#[derive(Debug, Clone)]
pub(crate) struct PrBasis {
    /// Whether the Item's step 12 runs: while it does not, the fixes and the agreed threads
    /// Jarvis would see to are the user's move (P4 Task 3, fix round 2), so the PR waits on the
    /// user, not on Jarvis.
    pub follow: bool,
    /// The repository's Setup row `reviewers`: with `None` the review gate does not apply (G3
    /// `na`: nobody is asked), and a review GitHub requires is GitHub's rule that holds the
    /// merge (issue #141).
    pub reviewers: Reviewers,
}

/// [`hud_of`] with its `basis`.
#[must_use]
pub(crate) fn hud_of_with(facts: &PrFacts, basis: &PrBasis) -> PrHud {
    let PrBasis { follow, reviewers } = basis;
    let follow = *follow;
    let is_conflict =
        facts.mergeable == Mergeable::Conflicting || facts.merge_state == MergeStateStatus::Dirty;
    let is_running = facts.checks.pending > 0 || facts.checks_truncated;
    let has_no_checks = facts.checks == CheckCounts::default();
    let has_open_threads = !facts.unresolved.is_empty() || facts.threads_truncated;

    let g1 = if is_conflict {
        GateWord::Conflict
    } else {
        GateWord::Ok
    };
    let g2 = if !facts.failing.is_empty() {
        GateWord::Red
    } else if is_running {
        GateWord::Run
    } else if has_no_checks {
        GateWord::Na
    } else {
        GateWord::Ok
    };
    let g3 = if facts.gates[2] {
        GateWord::Ok
    } else if !facts.changes_requested.is_empty() || has_open_threads {
        GateWord::Changes
    } else if facts.approved_on_head.is_empty() && !facts.approved_earlier.is_empty() {
        GateWord::Stale
    } else {
        GateWord::Wait
    };

    // Issue #141: with the Setup's Reviewers None Jarvis asks nobody, so the review gate does not
    // apply, unless a person is in the review anyway (asked by GitHub, or approved an older head).
    let g3 = if g3 == GateWord::Wait
        && *reviewers == Reviewers::None
        && facts.awaiting.is_empty()
        && facts.requested.is_empty()
        && facts.approved_on_head.is_empty()
        && facts.approved_earlier.is_empty()
    {
        GateWord::Na
    } else {
        g3
    };

    let mut fixes = Vec::new();
    if is_conflict {
        fixes.push("the conflict".to_owned());
    }
    if facts.failing.len() > MAX_NAMED_CHECKS {
        fixes.push("the failing checks".to_owned());
    } else if !facts.failing.is_empty() {
        fixes.push(listed(&facts.failing));
    }
    match facts.changes_requested.as_slice() {
        [] if has_open_threads => fixes.push("the open threads".to_owned()),
        [] => {}
        [one] => fixes.push(format!("{one}'s changes")),
        _ => fixes.push("the requested changes".to_owned()),
    }

    PrHud {
        gates: [g1, g2, g3],
        wait: move_of(facts, (&fixes, follow), (g2, g3), reviewers),
    }
}

/// Whose move, first match: Jarvis fixes; Jarvis resolves the agreed threads; another opener
/// answers a replied thread; the user resolves its own replied thread (the engine's reply
/// answered it, and no one else may agree); the reviewer approves; the user names a reviewer (with the Setup's Reviewers `None`, G3 is `na` and the words name GitHub's rule that asks the review; with no review rule and no request, no reviewer is missing and the merge is the user's, issue #141) or decides a merge without
/// the reviews; the checks run; else the user decides the merge (the MERGE? card asks: no merge
/// starts without the user's "Merge now", Ruling 2-R27).
fn move_of(
    facts: &PrFacts,
    (fixes, follow): (&[String], bool),
    (g2, g3): (GateWord, GateWord),
    reviewers: &Reviewers,
) -> PrWait {
    fn first(list: &[String]) -> Option<&str> {
        list.first().map(String::as_str)
    }

    let plural = |list: &[String], many: &'static str, one: &'static str| {
        if list.len() > 1 { many } else { one }
    };
    // The user's own threads the engine answered wait on the user alone (`threads_of`): kept
    // apart from other people's, which wait on them.
    let (own, answered): (Vec<String>, Vec<String>) = facts
        .answered
        .iter()
        .cloned()
        .partition(|login| facts.me.as_deref() == Some(login.as_str()));
    let answered = &answered;
    let awaiting = &facts.awaiting;
    if !fixes.is_empty() && !follow {
        wait(
            WaitOwner::You,
            None,
            format!("You fix {}: {FOLLOW_IS_OFF}", listed(fixes)),
        )
    } else if !facts.resolvable.is_empty() && !follow {
        wait(
            WaitOwner::You,
            None,
            format!("You resolve the agreed threads: {FOLLOW_IS_OFF}"),
        )
    } else if !fixes.is_empty() {
        wait(
            WaitOwner::Jarvis,
            None,
            format!("Jarvis fixes {}", listed(fixes)),
        )
    } else if !facts.resolvable.is_empty() {
        wait(
            WaitOwner::Jarvis,
            None,
            "Jarvis resolves the agreed threads",
        )
    } else if !answered.is_empty() {
        wait(
            WaitOwner::Reviewer,
            first(answered),
            format!(
                "{} {} the replied {}",
                listed(answered),
                plural(answered, "answer", "answers"),
                plural(answered, "threads", "thread"),
            ),
        )
    } else if !own.is_empty() {
        wait(WaitOwner::You, None, "You resolve the replied thread")
    } else if g3 == GateWord::Stale {
        let who = first(&facts.approved_earlier);
        wait(
            WaitOwner::Reviewer,
            who,
            format!("{} approves the new head", who.unwrap_or_default()),
        )
    } else if g3 == GateWord::Wait && facts.waits_only_for.is_some() {
        wait(
            WaitOwner::Reviewer,
            first(awaiting),
            format!(
                "{} {} the head, or you decide the merge",
                listed(awaiting),
                plural(awaiting, "approve", "approves"),
            ),
        )
    } else if g3 == GateWord::Wait && facts.review.is_none() && !facts.approved_on_head.is_empty() {
        wait(WaitOwner::You, None, NO_REVIEW_REQUIRED)
    } else if let (GateWord::Wait, Some(reviewer)) = (g3, first(&facts.requested)) {
        wait(
            WaitOwner::Reviewer,
            Some(reviewer),
            format!("{reviewer} approves the head"),
        )
    } else if g3 == GateWord::Wait && !facts.approved_on_head.is_empty() {
        wait(
            WaitOwner::Reviewer,
            None,
            "A second reviewer approves the head",
        )
    } else if let (GateWord::Wait | GateWord::Na, Some(unasked)) =
        (g3, unasked_review(facts, g2, reviewers))
    {
        unasked
    } else if g3 == GateWord::Wait {
        wait(WaitOwner::You, None, "You name a reviewer")
    } else if g2 == GateWord::Run {
        wait(WaitOwner::Ci, None, "Checks are running")
    } else if g2 == GateWord::Na {
        wait(WaitOwner::Ci, None, "Checks have not started")
    } else {
        wait(WaitOwner::You, None, "You decide the merge")
    }
}

/// The wait of a PR that no approval, no request and no reviewer of a thread stands behind
/// (issue #141), or none while a reviewer can be named. No review rule on the repository: no
/// reviewer is missing, so the checks, GitHub's other rules or the user's merge are the move.
/// A review GitHub requires while the Setup's Reviewers is `None`: the review gate does not
/// apply (G3 `na`), and the words name GitHub's rule, which holds the merge.
fn unasked_review(facts: &PrFacts, g2: GateWord, reviewers: &Reviewers) -> Option<PrWait> {
    if facts.review.is_none() && facts.awaiting.is_empty() {
        Some(if g2 == GateWord::Run {
            wait(WaitOwner::Ci, None, "Checks are running")
        } else if g2 == GateWord::Na {
            wait(WaitOwner::Ci, None, "Checks have not started")
        } else if facts.merge_state == MergeStateStatus::Blocked {
            wait(WaitOwner::You, None, BRANCH_RULE_HOLDS)
        } else {
            wait(WaitOwner::You, None, NO_REVIEW_REQUIRED)
        })
    } else if *reviewers == Reviewers::None {
        Some(wait(WaitOwner::You, None, REVIEW_RULE_HOLDS))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn cases() -> Vec<Value> {
        let file: Value =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/pr-facts.json"))
                .unwrap();
        file["cases"].as_array().unwrap().clone()
    }

    fn case(name: &str) -> Value {
        cases()
            .into_iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("no case {name}"))
    }

    /// Issue #152: the head's `.github/workflows` files that run on a push to the PR are named;
    /// a push-only workflow and a folder are not.
    #[test]
    fn the_heads_workflows_that_run_on_a_pr_push_are_read() {
        let mut found = case("no checks yet");
        found["pr"]["commits"]["nodes"][0]["commit"]["workflows"] = json!({"object": {"entries": [
            {"name": "pr.yml", "object": {"text": "on:\n  pull_request:\n    types: [synchronize]\n"}},
            {"name": "pages.yml", "object": {"text": "on: push\n"}},
            {"name": "scripts", "object": {}},
        ]}});

        let (_, read) = read_of(&found);

        let PrRead::Open(facts) = read else { panic!() };
        assert_eq!(facts.ci_workflows, ["pr.yml"]);
        assert!(
            facts.ci_on_reopen.is_empty(),
            "its types leave out reopened"
        );
    }

    /// Issue #152: a workflow with no `types` filter also runs on a reopen.
    #[test]
    fn the_heads_workflows_a_reopen_runs_are_read() {
        let mut found = case("no checks yet");
        found["pr"]["commits"]["nodes"][0]["commit"]["workflows"] = json!({"object": {"entries": [
            {"name": "pr.yml", "object": {"text": "on: pull_request\n"}},
        ]}});

        let (_, read) = read_of(&found);

        let PrRead::Open(facts) = read else { panic!() };
        assert_eq!(facts.ci_on_reopen, ["pr.yml"]);
    }

    fn read_of(case: &Value) -> (PullRequestNode, PrRead) {
        let node: PullRequestNode = serde_json::from_value(case["pr"].clone()).unwrap();
        let me = case["me"].as_str();
        let read = facts_of(&node, me);
        (node, read)
    }

    fn open(case: &Value) -> PrFacts {
        match read_of(case).1 {
            PrRead::Open(facts) => *facts,
            other => panic!("not open: {other:?}"),
        }
    }

    /// The read in the cases' form: the facts without their `hud`.
    fn script_form(node: &PullRequestNode, read: &PrRead) -> Value {
        match read {
            PrRead::Open(facts) => {
                let mut value = serde_json::to_value(facts).unwrap();
                value["state"] = json!("OPEN");
                value
            }
            PrRead::Merged { merged_at, .. } => {
                json!({"url": node.url, "state": "MERGED", "mergedAt": merged_at, "gates": null})
            }
            PrRead::Closed => {
                json!({"url": node.url, "state": "CLOSED", "mergedAt": node.merged_at, "gates": null})
            }
        }
    }

    fn rust_only_form(read: &PrRead) -> Value {
        let keys = |closes: &[IssueKey]| -> Vec<String> {
            closes.iter().map(ToString::to_string).collect()
        };
        match read {
            PrRead::Open(facts) => json!({
                "id": facts.id,
                "headOid": facts.head_oid,
                "headRefName": facts.head_ref_name,
                "closes": keys(&facts.closes),
                "mergeMethods": {
                    "squash": facts.merge_methods.squash,
                    "merge": facts.merge_methods.merge,
                    "rebase": facts.merge_methods.rebase,
                },
                "resolvableByCopilot": facts.resolvable_by.is_some(),
                "reviewerIds": facts.reviewer_ids,
                "isCrossRepository": facts.is_cross_repository,
                "headRepo": facts.head_repo.as_ref().map(RepoName::as_str),
                "newestReviewAt": facts.newest_review_at,
                "reviewByBotsOnly": facts.review_by_bots_only,
                "myReview": facts.my_review.as_ref().map(|mine| json!({
                    "state": format!("{:?}", mine.state),
                    "commit": mine.commit,
                })),
            }),
            PrRead::Merged { merged_at, closes } => {
                json!({"closes": keys(closes), "mergedAt": merged_at})
            }
            PrRead::Closed => json!({}),
        }
    }

    #[test]
    fn every_shared_case_gives_the_scripts_facts_and_hud() {
        let cases = cases();
        assert!(cases.len() > 30);
        for case in &cases {
            let name = case["name"].as_str().unwrap();
            let (node, read) = read_of(case);
            assert_eq!(script_form(&node, &read), case["facts"], "{name}");
            let hud = match &read {
                PrRead::Open(facts) => serde_json::to_value(hud_of(facts)).unwrap(),
                PrRead::Merged { .. } | PrRead::Closed => Value::Null,
            };
            assert_eq!(hud, case["hud"], "{name}");
        }
    }

    #[test]
    fn the_rust_only_fields_of_each_case() {
        let cases: Vec<Value> = cases()
            .into_iter()
            .filter(|case| case.get("rustOnly").is_some())
            .collect();
        assert!(cases.len() > 10);
        for case in &cases {
            let name = case["name"].as_str().unwrap();
            let form = rust_only_form(&read_of(case).1);
            for (key, expected) in case["rustOnly"].as_object().unwrap() {
                assert_eq!(&form[key], expected, "{name}: {key}");
            }
        }
    }

    /// Issue #128: GitHub reads the PR approved and `CLEAN`, but its one approval is of an older
    /// head. G3 still waits on that reviewer, and only that approval stands between the PR and
    /// the merge, so the merge rule (step 13's missing approvals) decides, not a wait forever.
    #[test]
    fn an_approved_clean_pr_with_a_stale_approval_waits_only_for_that_reviewer() {
        let mut stale = case("an approval on an older head (stale)");
        stale["pr"]["reviewDecision"] = json!("APPROVED");

        let facts = open(&stale);

        assert!(!facts.gates[2]);
        assert_eq!(
            facts.waits_only_for.as_deref(),
            Some(&["reviewer-a".to_owned()][..])
        );
    }

    /// Issue #128: an approved, `CLEAN` PR whose reviewer did not answer the engine's reply on
    /// their thread waits only for that reviewer.
    #[test]
    fn an_approved_clean_pr_with_a_replied_thread_waits_only_for_its_opener() {
        let facts = open(&case(
            "a person's thread replied, not approved after (answered)",
        ));

        assert_eq!(
            facts.waits_only_for.as_deref(),
            Some(&["reviewer-a".to_owned()][..])
        );
    }

    /// A stale approval GitHub does not count (`REVIEW_REQUIRED`), or a merge state GitHub
    /// blocks, waits for the review: nothing is left only to the missing approvals.
    #[test]
    fn a_stale_approval_github_does_not_count_waits_for_the_review() {
        let facts = open(&case("an approval on an older head (stale)"));
        assert_eq!(facts.waits_only_for, None);

        let mut blocked = case("an approval on an older head (stale)");
        blocked["pr"]["reviewDecision"] = json!("APPROVED");
        blocked["pr"]["mergeStateStatus"] = json!("BLOCKED");
        assert_eq!(open(&blocked).waits_only_for, None);
    }

    /// Task 12 (fact F9): the size of the change, which the MERGE? card shows.
    #[test]
    fn the_size_of_the_change_is_read() {
        let mut ready = case("ready to merge");
        ready["pr"]["changedFiles"] = json!(5);
        ready["pr"]["additions"] = json!(182);
        ready["pr"]["deletions"] = json!(12);
        let facts = open(&ready);
        assert_eq!(
            (facts.changed_files, facts.additions, facts.deletions),
            (5, 182, 12)
        );
    }

    /// Issue #141: "no review and no request" on a repository whose branch rules ask no review
    /// (`reviewDecision: null`): nobody is asked and nobody approved, so no reviewer is missing.
    /// The merge is the user's ("You are the only check"): the MERGE? card asks it.
    fn no_review_rule(edit: impl FnOnce(&mut Value)) -> PrFacts {
        let mut case = case("no review and no request");
        case["pr"]["reviewDecision"] = Value::Null;
        edit(&mut case["pr"]);
        open(&case)
    }

    #[test]
    fn a_repository_that_asks_no_review_never_waits_on_naming_a_reviewer() {
        let facts = no_review_rule(|_| {});
        assert_eq!(facts.review, None);

        assert_eq!(
            hud_of(&facts).wait,
            wait(
                WaitOwner::You,
                None,
                "You decide the merge: the repository requires no review"
            )
        );
    }

    #[test]
    fn a_repository_that_asks_no_review_waits_on_its_checks_first() {
        let mut facts = no_review_rule(|_| {});
        facts.checks.pending = 1;
        facts.checks.pass = 1;
        facts.gates[1] = false;

        assert_eq!(
            hud_of(&facts).wait,
            wait(WaitOwner::Ci, None, "Checks are running")
        );
    }

    /// Branch rules hold the merge (`BLOCKED`) with no review asked of anyone: the user's move,
    /// and the words name GitHub's rules, not a reviewer.
    #[test]
    fn a_blocked_merge_with_no_review_rule_names_the_branch_rules() {
        let facts = no_review_rule(|pr| pr["mergeStateStatus"] = json!("BLOCKED"));

        assert_eq!(
            hud_of(&facts).wait,
            wait(
                WaitOwner::You,
                None,
                "GitHub holds the merge: a branch rule other than a review"
            )
        );
    }

    /// The facts of `case` read under a Setup whose Reviewers row is `reviewers`.
    fn hud_under(facts: &PrFacts, reviewers: Reviewers) -> PrHud {
        hud_of_with(
            facts,
            &PrBasis {
                follow: true,
                reviewers,
            },
        )
    }

    /// Issue #141: with the Setup's Reviewers None, the review gate does not apply: no person is
    /// asked, so the PR waits for none, and G3 reads `na`, as a gate that is off. GitHub's rule
    /// that asks a review still holds the merge, and the wait names that rule. Another Reviewers
    /// row keeps G3 `wait` and "You name a reviewer".
    #[test]
    fn reviewers_none_makes_the_review_gate_not_apply_and_github_s_rule_holds_the_merge() {
        let facts = open(&case("no review and no request"));
        assert_eq!(facts.review, Some(ReviewDecision::ReviewRequired));

        let none = hud_under(&facts, Reviewers::None);
        assert_eq!(none.gates[2], GateWord::Na);
        assert_eq!(
            none.wait,
            wait(
                WaitOwner::You,
                None,
                "GitHub's rule holds the merge: it requires a review, and the Setup's Reviewers is None"
            )
        );

        let codeowners = hud_under(&facts, Reviewers::Codeowners);
        assert_eq!(codeowners.gates[2], GateWord::Wait);
        assert_eq!(
            codeowners.wait,
            wait(WaitOwner::You, None, "You name a reviewer")
        );
    }

    /// Issue #141: no review rule on the repository, Reviewers None: G3 is `na` too, and the
    /// words are the ones a repository with no review rule has always had.
    #[test]
    fn reviewers_none_on_a_repository_with_no_review_rule_is_gate_na() {
        let facts = no_review_rule(|_| {});

        let hud = hud_under(&facts, Reviewers::None);
        assert_eq!(hud.gates[2], GateWord::Na);
        assert_eq!(
            hud.wait,
            wait(
                WaitOwner::You,
                None,
                "You decide the merge: the repository requires no review"
            )
        );
    }

    /// Issue #141: Reviewers None changes nothing when a person is in the review: one asked by
    /// GitHub (CODEOWNERS), or one whose approval is of an older head. The gate still waits for
    /// them.
    #[test]
    fn reviewers_none_still_waits_for_a_person_github_asked_or_who_approved_an_older_head() {
        let asked = open(&case("a team requested"));
        assert_ne!(asked.requested.len(), 0, "a reviewer is asked");
        let hud = hud_under(&asked, Reviewers::None);
        assert_eq!(hud.gates[2], GateWord::Wait);
        assert_eq!(hud.wait.owner, WaitOwner::Reviewer);

        let stale = open(&case("an approval on an older head (stale)"));
        assert_eq!(hud_under(&stale, Reviewers::None).gates[2], GateWord::Stale);
    }

    #[test]
    fn unknown_mergeable_is_no_conflict_word_and_no_g1() {
        let facts = open(&case("mergeable UNKNOWN just after a push"));
        assert!(!facts.gates[0]);
        let hud = hud_of(&facts);
        assert_eq!(hud.gates[0], GateWord::Ok);
        assert!(!hud.wait.text.contains("conflict"), "{}", hud.wait.text);
    }

    #[test]
    fn a_strangers_comment_after_the_push_is_left_out() {
        let facts = open(&case("a stranger's comment after the push (left out)"));
        assert_eq!(facts.comments_after_push, Vec::<String>::new());
        assert_eq!(facts.newest_review_at, None);

        let kept = open(&case(
            "a writer's and the user's comments after the push (kept)",
        ));
        assert_eq!(
            kept.comments_after_push,
            [
                "reviewer-c@2026-11-02T10:50:00Z",
                "dev-a@2026-11-02T10:55:00Z",
                "reviewer-d@2026-11-02T10:57:00Z",
            ]
        );
    }

    /// "a person's open thread", opened by the user (`dev-a`) on its own PR, its last comment
    /// the user's account's with `body`: a one-account repository, where the engine's reply is
    /// the user's login too.
    fn own_thread_last(body: &str) -> PrFacts {
        let mut case = case("a person's open thread");
        let me = json!({"login": "dev-a", "__typename": "User", "id": "U_dev_a"});
        let thread = &mut case["pr"]["reviewThreads"]["nodes"][0];
        thread["comments"]["nodes"][0]["author"] = me.clone();
        thread["lastComment"]["nodes"][0]["author"] = me;
        thread["lastComment"]["nodes"][0]["body"] = json!(body);
        open(&case)
    }

    /// The merge try's three rounds at one head (P1): the engine's marked reply on the user's own
    /// thread answers it, and the thread waits on the user, not on the Worker.
    #[test]
    fn the_engines_reply_answers_the_users_own_thread() {
        let facts = own_thread_last("Done in `3f9a2c1`.\n\n<!-- jarvis: reply -->");

        assert_eq!(facts.unresolved, Vec::<String>::new());
        assert_eq!(facts.open_threads, Vec::<OpenThread>::new());
        assert_eq!(facts.answered, ["dev-a"]);
        assert_eq!(facts.newest_review_at, None);
    }

    /// Board 0.1 (colour says who acts): the user's own thread the engine answered waits on the
    /// user alone (the PR's author cannot approve it, and no one is asked), so the move is the
    /// user's, gold, never a reviewer's.
    #[test]
    fn the_users_own_answered_thread_is_the_users_move() {
        let facts = own_thread_last("Done in `3f9a2c1`.\n\n<!-- jarvis: reply -->");

        assert_eq!(
            hud_of(&facts).wait,
            wait(WaitOwner::You, None, "You resolve the replied thread")
        );
    }

    /// Another person's answered thread beside the user's own stays the reviewer's move, naming
    /// only that person.
    #[test]
    fn another_persons_answered_thread_beside_the_users_own_is_theirs() {
        let mut case = case("a person's thread replied, not approved after (answered)");
        let me = json!({"login": "dev-a", "__typename": "User", "id": "U_dev_a"});
        let thread = &mut case["pr"]["reviewThreads"]["nodes"][1];
        thread["comments"]["nodes"][0]["author"] = me;
        thread["lastComment"]["nodes"][0]["body"] = json!("Done.\n\n<!-- jarvis: reply -->");

        let facts = open(&case);

        assert_eq!(
            hud_of(&facts).wait,
            wait(
                WaitOwner::Reviewer,
                Some("reviewer-a"),
                "reviewer-a answers the replied thread"
            )
        );
    }

    /// The user's own later comment on its own thread, with no marker, still waits on the Worker.
    #[test]
    fn the_users_own_comment_on_its_own_thread_waits_on_the_worker() {
        let facts = own_thread_last("One more: the empty list too.");

        assert_eq!(facts.unresolved, ["dev-a"]);
        assert_eq!(facts.answered, Vec::<String>::new());
    }

    #[test]
    fn a_copilot_thread_marks_resolvable_by_copilot() {
        let facts = open(&case("a bot thread replied (resolvable)"));
        assert_eq!(facts.resolvable, ["PRRT_bot1"]);
        assert_eq!(facts.resolvable_by, Some(AiReviewer::Copilot));

        let other_bot = open(&case(
            "a check bot's thread replied (resolvable, not Copilot)",
        ));
        assert_eq!(other_bot.resolvable, ["PRRT_bot2"]);
        assert_eq!(other_bot.resolvable_by, None);
    }

    #[test]
    fn copilots_thread_alone_is_bots_only() {
        let facts = open(&case("Copilot's thread alone (bots only)"));
        assert!(facts.review_by_bots_only);
        assert_eq!(
            facts.newest_review_at,
            Some(Timestamp::new("2026-11-02T10:20:00Z").unwrap())
        );
        for name in [
            "Copilot's thread and a person's comment after the push",
            "a person's open thread",
            "one person's changes requested",
            "ready to merge",
        ] {
            assert!(!open(&case(name)).review_by_bots_only, "{name}");
        }
    }

    /// Issue #137: the link of an open thread's first comment is read with the thread.
    #[test]
    fn an_open_threads_url_is_its_first_comments() {
        let mut case = case("Copilot's thread alone (bots only)");
        let url = "https://github.com/acme/demo/pull/12#discussion_r901";
        case["pr"]["reviewThreads"]["nodes"][0]["comments"]["nodes"][0]["url"] = json!(url);

        let facts = open(&case);

        assert_eq!(facts.open_threads[0].url.as_deref(), Some(url));
    }

    /// "ready to merge" with no thread, and one issue comment of `login` (a `kind` account) at
    /// `at`, after the head's push (10:00); `reviews` gives the account a review of its own.
    fn with_issue_comment(login: &str, kind: &str, reviews: bool, at: &str) -> PrFacts {
        let mut case = case("ready to merge");
        let author = json!({"login": login, "__typename": kind, "id": format!("ID_{login}")});
        if reviews {
            case["pr"]["latestReviews"]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "state": "COMMENTED",
                    "submittedAt": "2026-11-02T10:05:00Z",
                    "author": author,
                    "commit": {"oid": "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0"},
                }));
        }
        case["pr"]["comments"]["nodes"] = json!([{
            "createdAt": at,
            "authorAssociation": "NONE",
            "author": author,
            "body": "Please handle the empty list.",
            "url": "https://github.com/acme/demo/pull/12#issuecomment-77",
        }]);
        open(&case)
    }

    /// Issue #137: the plain rule. A bot that reviews the PR (it has a review on it or is
    /// asked to review) and comments on the PR after the head's push leaves open bot feedback;
    /// the comment is named by its link, and the bots-only review round takes it.
    #[test]
    fn a_reviewer_bots_comment_after_the_push_is_open_bot_feedback() {
        let facts = with_issue_comment("review-bot[bot]", "Bot", true, "2026-11-02T10:30:00Z");

        assert_eq!(
            facts.bot_comments,
            [KeptComment {
                author: "review-bot[bot]".to_owned(),
                body: "Please handle the empty list.".to_owned(),
                url: Some("https://github.com/acme/demo/pull/12#issuecomment-77".to_owned()),
            }]
        );
        assert!(facts.review_by_bots_only);
        assert_eq!(
            facts.newest_review_at,
            Some(Timestamp::new("2026-11-02T10:30:00Z").unwrap())
        );
        assert_eq!(facts.comments_after_push, Vec::<String>::new());
    }

    /// A bot's comment before the head's push is answered by that push.
    #[test]
    fn a_reviewer_bots_comment_before_the_push_is_left_out() {
        let facts = with_issue_comment("review-bot[bot]", "Bot", true, "2026-11-02T09:30:00Z");

        assert_eq!(facts.bot_comments, Vec::<KeptComment>::new());
        assert!(!facts.review_by_bots_only);
    }

    /// A bot that reviews nothing (a CI summary, a preview link) asks for no change.
    #[test]
    fn a_bots_comment_with_no_review_of_it_is_left_out() {
        let facts = with_issue_comment("ci-summary[bot]", "Bot", false, "2026-11-02T10:30:00Z");

        assert_eq!(facts.bot_comments, Vec::<KeptComment>::new());
        assert!(!facts.review_by_bots_only);
    }

    /// A bot asked to review counts too, before it reviewed.
    #[test]
    fn a_bot_asked_to_review_is_a_reviewer_bot() {
        let mut case = case("ready to merge");
        case["pr"]["reviewRequests"]["nodes"] = json!([{ "requestedReviewer": {
            "__typename": "Bot", "login": "review-bot[bot]", "id": "ID_review-bot"
        } }]);
        case["pr"]["comments"]["nodes"] = json!([{
            "createdAt": "2026-11-02T10:30:00Z",
            "authorAssociation": "NONE",
            "author": {"login": "review-bot[bot]", "__typename": "Bot", "id": "ID_review-bot"},
            "body": "Rename it.",
        }]);

        let facts = open(&case);

        assert_eq!(facts.bot_comments.len(), 1);
        assert_eq!(facts.bot_comments[0].url, None);
    }

    /// A person's own comment after the push is no bot feedback and keeps its rule: a round
    /// that carries a person's words is not a bots-only round.
    #[test]
    fn a_persons_comment_beside_a_bots_is_not_bots_only() {
        let mut case = case("ready to merge");
        let bot = json!({"login": "review-bot[bot]", "__typename": "Bot", "id": "ID_b"});
        case["pr"]["latestReviews"]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"state": "COMMENTED", "author": bot, "commit": null}));
        case["pr"]["comments"]["nodes"] = json!([
            {"createdAt": "2026-11-02T10:30:00Z", "authorAssociation": "NONE", "author": bot, "body": "x"},
            {"createdAt": "2026-11-02T10:40:00Z", "authorAssociation": "MEMBER",
             "author": {"login": "reviewer-c", "__typename": "User", "id": "U_c"}, "body": "y"},
        ]);

        let facts = open(&case);

        assert_eq!(facts.bot_comments.len(), 1);
        assert_eq!(facts.comments_after_push.len(), 1);
        assert!(!facts.review_by_bots_only);
    }

    #[test]
    fn a_fork_reads_its_head_repository() {
        let facts = open(&case("a fork"));
        assert!(facts.is_cross_repository);
        assert_eq!(facts.head_repo, Some(RepoName::new("globex/demo").unwrap()));
        assert_eq!(facts.head_ref_name, "main");
        assert_eq!(
            facts.merge_methods,
            MergeMethods {
                squash: true,
                merge: false,
                rebase: true
            }
        );
        let gone = open(&case("a fork whose repository is gone"));
        assert!(gone.is_cross_repository);
        assert_eq!(gone.head_repo, None);
    }

    /// GitHub computes mergeability lazily: `UNKNOWN` right after a push is the normal case,
    /// and neither word of it moves the probe's line, so such a read is read again.
    #[test]
    fn a_read_awaits_mergeability_while_either_word_is_unknown() {
        use super::examples::{read_of_case, read_of_edited_case};

        assert!(read_of_case("mergeable UNKNOWN just after a push").awaits_mergeability());
        let state_only = read_of_edited_case("ready to merge", |pr| {
            pr["mergeStateStatus"] = "UNKNOWN".into();
        });
        assert!(state_only.awaits_mergeability());

        for settled in [
            "ready to merge",
            "a conflict (DIRTY)",
            "BLOCKED merge state is no conflict word",
            "merged",
            "closed without a merge",
        ] {
            assert!(!read_of_case(settled).awaits_mergeability(), "{settled}");
        }
    }

    /// Final review 6: on the wire a merge method is the Setup's word, as the MERGE? card
    /// names it; GitHub's word is the client's (`engine/tests/github.rs` pins `SQUASH`).
    #[test]
    fn a_merge_method_is_the_setups_word() {
        assert_eq!(
            serde_json::to_value([MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase])
                .unwrap(),
            json!(["squash", "merge", "rebase"])
        );
    }
}

/// The shared cases' reads, for the tests of the rules that act on them.
#[cfg(test)]
pub(crate) mod examples {
    use serde_json::Value;

    use super::{PrRead, PullRequestNode, facts_of};

    /// The read of the shared case `name` (`fixtures/port-cases/pr-facts.json`), as its `me`.
    pub(crate) fn read_of_case(name: &str) -> PrRead {
        read_of_edited_case(name, |_| {})
    }

    /// [`read_of_case`] with `edit` applied to the case's PR node first: the facts stay
    /// `facts_of`'s own, never a hand-set field that no node could give.
    pub(crate) fn read_of_edited_case(name: &str, edit: impl FnOnce(&mut Value)) -> PrRead {
        let file: Value =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/pr-facts.json"))
                .unwrap();
        let mut case = file["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("no case {name}"))
            .clone();
        edit(&mut case["pr"]);
        let node: PullRequestNode = serde_json::from_value(case["pr"].clone()).unwrap();
        facts_of(&node, case["me"].as_str())
    }

    /// "ready to merge" with reviewer-b's approval of an older head beside reviewer-a's of
    /// this one: green, no thread, GitHub's decision `APPROVED`, waiting only for reviewer-b.
    pub(crate) fn stale_beside_an_approval() -> PrRead {
        read_of_edited_case("ready to merge", |pr| {
            pr["latestReviews"]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "state": "APPROVED",
                    "submittedAt": "2026-11-01T12:00:00Z",
                    "author": {"login": "reviewer-b", "__typename": "User", "id": "U_reviewer_b"},
                    "commit": {"oid": "0f9e8d7c6b5a0f9e8d7c6b5a0f9e8d7c6b5a0f9e"},
                }));
        })
    }
}
