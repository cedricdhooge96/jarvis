//! The pull request reads and writes of Plan 3A: one PR's facts (`PrFacts`, into
//! [`PullRequestNode`]), the probe's PR lines (`ProbePulls`), an umbrella's sub-issues and the
//! PRs that closed them (`UmbrellaChildren`), a repository file's bytes for the design check's
//! screenshots ([`read_contents`], claim F2), and four writes: the merge bound to a head
//! (claim A), a thread resolved (B), reviewers asked (C) and an issue closed (E).
//!
//! The engine's publish (user-flow P1 Task 10, facts F4, F5, F12): a repository's node id and
//! default branch ([`repository_id`]), the open PR of a head ([`pull_request_of_head`]), and
//! two writes: the reviewers asked by login ([`request_reviews_by_login`], F15), the PR opened
//! ([`create_pull_request`]: GitHub's `UNPROCESSABLE` "A pull request already exists" is
//! [`Created::Exists`], never an error).
//!
//! The remote branch (user-flow P2 Task 9): a repository's `deleteBranchOnMerge` and one branch's
//! head and ref id ([`branch_head`], `RefOf`), and one write, the branch deleted
//! ([`delete_branch`], `DeleteRef`).
//!
//! A fix round's answers (user-flow P1 Task 11, facts F5, F11): a reply on a review thread
//! ([`reply_to_thread`]) and the tail of a GitHub Actions job's log ([`job_log_tail`], a read).
//!
//! The Review desk, Task 10: a review item's review ([`add_pull_request_review`]), sent at the
//! commit the rules read. Its failure says whether the request left, as a review is never
//! sent twice.
//!
//! The reads run as every read does, under the write guard too; the writes go through
//! [`GithubClient::mutate`], so under the guard nothing is sent and each answers `Guarded`.
//! Numbers, node ids and heads go in `variables` only, never in the query text. A write takes
//! the node id newtype of what it names, so a thread's id cannot reach the merge.
//!
//! No reviewer here is named: the AI reviewer a rule asks again (Copilot, 3A-U5) is the
//! `AiReviewer` seam's, which hands [`request_reviews`] its bot's node id.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;

use super::board::{
    AliasedRead, NullRepository, Spent, failed, first_error, graphql_as, halves, read_aliased,
};
use super::{
    GithubClient, GithubError, GraphqlData, IssueData, Mutation, MutationError, ReadError,
    WriteOutcome, issue_of, sent, write_outcome,
};
use crate::domain::design_check::ContentsRead;
use crate::domain::pr_facts::{MergeMethod, Mergeable, PullRequestNode, ReviewState};
use crate::domain::review_write::{
    DiffSide, ReviewEvent, ReviewThread, SendOutcome, event_of as event_of_state,
};
use crate::domain::{
    CallKind, GithubState, IssueKey, IssueNodeId, IssueState, Nodes, PrNodeId, PullLine,
    PullRequestState, RefNodeId, RepoName, ReviewerId, ThreadId, Timestamp, UmbrellaChild,
};

const PR_FACTS: &str = include_str!("queries/pr_facts.graphql");
const PROBE_PULLS: &str = include_str!("queries/probe_pulls.graphql");
const PROBE_PULLS_READ: AliasedRead = AliasedRead {
    operation: "ProbePulls",
    template: PROBE_PULLS,
    prefix: "p",
    field: "pullRequest",
    fragment: "PullLine",
    mark: " PR #",
    whole: "the PRs of",
    null_repository: NullRepository::Fails,
};
const UMBRELLA_CHILDREN: &str = include_str!("queries/umbrella_children.graphql");
const MERGE_PULL_REQUEST: &str = include_str!("queries/merge_pull_request.graphql");
const RESOLVE_THREAD: &str = include_str!("queries/resolve_thread.graphql");
const REQUEST_REVIEWS: &str = include_str!("queries/request_reviews.graphql");
const CLOSE_ISSUE: &str = include_str!("queries/close_issue.graphql");
const REPOSITORY_ID: &str = include_str!("queries/repository_id.graphql");
const PULL_REQUEST_OF_HEAD: &str = include_str!("queries/pull_request_of_head.graphql");
const CREATE_PULL_REQUEST: &str = include_str!("queries/create_pull_request.graphql");
const UPDATE_PULL_REQUEST: &str = include_str!("queries/update_pull_request.graphql");
const CLOSE_PULL_REQUEST: &str = include_str!("queries/close_pull_request.graphql");
const REOPEN_PULL_REQUEST: &str = include_str!("queries/reopen_pull_request.graphql");
const ADD_PROJECT_ITEM: &str = include_str!("queries/add_project_item.graphql");
const REQUEST_REVIEWS_BY_LOGIN: &str = include_str!("queries/request_reviews_by_login.graphql");
const ADD_THREAD_REPLY: &str = include_str!("queries/add_thread_reply.graphql");
const REF_OF: &str = include_str!("queries/ref_of.graphql");
const DELETE_REF: &str = include_str!("queries/delete_ref.graphql");
const ADD_PULL_REQUEST_REVIEW: &str = include_str!("queries/add_pull_request_review.graphql");

/// The most of a GitHub Actions job's log the engine reads (fact F11: 188 KB for one e2e job).
pub const MAX_JOB_LOG: usize = 16 * 1024 * 1024;

/// The most of a log's tail a checks round carries, in bytes: its last lines up to this, so a
/// line of megabytes cannot fill the Worker's message.
pub const MAX_LOG_TAIL: usize = 16 * 1024;

/// The start of GitHub's message when a head has an open PR already (fact F4).
const PR_EXISTS: &str = "A pull request already exists";

/// The operation name of the facts read, whose measured cost [`GithubClient::last_cost`]
/// gives (claim D: 2 points on a PR with one thread).
pub(crate) const PR_FACTS_OPERATION: &str = "PrFacts";

/// What [`merge_pull_request`] did: the domain's word (`WorkOutcome::MergeTried` carries it).
pub use crate::domain::pr_merge::MergeOutcome;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactsData {
    repository: Option<FactsRepo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactsRepo {
    pull_request: Option<PullRequestNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireLine {
    state: PullRequestState,
    is_draft: bool,
    updated_at: Timestamp,
    head_ref_oid: String,
    mergeable: Mergeable,
    commits: Nodes<WireCommitNode>,
}

#[derive(Deserialize)]
struct WireCommitNode {
    commit: WireCommit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireCommit {
    status_check_rollup: Option<WireRollup>,
}

#[derive(Deserialize)]
struct WireRollup {
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UmbrellaIssue {
    sub_issues: WireChildren,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireChildren {
    page_info: WireHasNext,
    nodes: Vec<WireChild>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireHasNext {
    has_next_page: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireChild {
    number: u32,
    state: IssueState,
    repository: WireRepoName,
    closed_by_pull_requests_references: Nodes<WireClosingPr>,
    /// Its blockers' states (issue #42); none when the read selected none.
    #[serde(default)]
    blocked_by: Option<Nodes<WireState>>,
    /// Its cards' Status (issue #42); none when the read selected none.
    #[serde(default)]
    project_items: Option<Nodes<WireCardStatus>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRepoName {
    name_with_owner: RepoName,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireClosingPr {
    url: String,
    merged_at: Option<Timestamp>,
    /// Open, closed or merged; none from a read before issue #42.
    #[serde(default)]
    state: Option<PullRequestState>,
    #[serde(default)]
    is_draft: bool,
}

#[derive(Deserialize)]
struct WireState {
    state: IssueState,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireCardStatus {
    /// The card's `Status` value: none on a board without the field or a card without a value.
    #[serde(default)]
    status: Option<WireStatusName>,
}

#[derive(Deserialize)]
struct WireStatusName {
    #[serde(default)]
    name: Option<String>,
}

/// The facts node of `repo#number` (`PrFacts`); its cost is noted on the client
/// ([`GithubClient::last_cost`] of [`PR_FACTS_OPERATION`]), which the read budget spreads.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it answers no PR (none of that number, or the token cannot see it), refuses the query, or
/// answers what does not read.
pub async fn read_pr(
    client: &GithubClient,
    repo: &RepoName,
    number: u32,
    kind: CallKind,
) -> Result<PullRequestNode, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<FactsData> = graphql_as(
        client,
        &mut Spent::new(kind),
        PR_FACTS_OPERATION,
        PR_FACTS,
        json!({ "owner": owner, "name": name, "number": number }),
    )
    .await?;
    answer
        .data
        .and_then(|data| data.repository?.pull_request)
        .ok_or_else(|| {
            ReadError::Permanent(format!(
                "{repo}#{number}: {}",
                first_error(&answer.errors, || "not a PR this token can read".to_owned())
            ))
        })
}

/// The bytes of the repository file `read` names, at its ref (`GET
/// /repos/<o>/<r>/contents/<path>?ref=<ref>` with the raw media type), at most `max`: a PR
/// body's screenshot, for the design check (claim F2). A read.
///
/// # Errors
/// As [`GithubClient::rest_raw`].
pub async fn read_contents(
    client: &GithubClient,
    read: &ContentsRead,
    max: usize,
) -> Result<Vec<u8>, GithubError> {
    let path = format!("/{}", read.segments().join("/"));
    client
        .rest_raw(&path, &[("ref", &read.git_ref)], CallKind::UserRead, max)
        .await
}

/// The probe's line of each of `numbers` in `repo` (`ProbePulls`), one query per 100: a
/// number that does not resolve (no such PR, one the token cannot see) is absent.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable (a probe's `kind` stops at the
/// reserve); [`ReadError::Permanent`] when it refuses the query, the repository does not
/// resolve, or a line does not read.
pub async fn probe_pulls(
    client: &GithubClient,
    repo: &RepoName,
    numbers: &[u32],
    kind: CallKind,
) -> Result<BTreeMap<u32, PullLine>, ReadError> {
    pull_lines(client, repo, numbers, &mut Spent::new(kind)).await
}

/// [`probe_pulls`] with its cost added to `spent`: the poll's probe folds it into the board
/// probe's, which sets the poll interval (`probe::probe_with_pulls`).
///
/// # Errors
/// As [`probe_pulls`].
pub(super) async fn pull_lines(
    client: &GithubClient,
    repo: &RepoName,
    numbers: &[u32],
    spent: &mut Spent,
) -> Result<BTreeMap<u32, PullLine>, ReadError> {
    let lines: Vec<(u32, Option<WireLine>)> =
        read_aliased(client, spent, &PROBE_PULLS_READ, repo, numbers).await?;
    Ok(lines
        .into_iter()
        .filter_map(|(number, line)| {
            let line = line?;
            let rollup = line
                .commits
                .nodes
                .into_iter()
                .next()
                .and_then(|node| node.commit.status_check_rollup)
                .map(|rollup| rollup.state);
            let pull = PullLine {
                state: line.state,
                draft: line.is_draft,
                updated_at: line.updated_at,
                head_oid: line.head_ref_oid,
                rollup,
                mergeable: line.mergeable,
            };
            Some((number, pull))
        })
        .collect())
}

/// The sub-issues of the umbrella `repo#number` (`UmbrellaChildren`), each with whether it is
/// open, the first merged PR that closed it and, for its review move (issue #42), whether a
/// ready PR closes it, an open issue blocks it and its cards' Status.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub answers no issue or refuses the query, or the umbrella
/// has more than one page of children ([`crate::domain::umbrella::MORE_THAN_A_PAGE_OF_CHILDREN`]);
/// [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn umbrella_children(
    client: &GithubClient,
    repo: &RepoName,
    number: u32,
    kind: CallKind,
) -> Result<Vec<UmbrellaChild>, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<IssueData<UmbrellaIssue>> = graphql_as(
        client,
        &mut Spent::new(kind),
        "UmbrellaChildren",
        UMBRELLA_CHILDREN,
        json!({ "owner": owner, "name": name, "number": number }),
    )
    .await?;
    let issue = issue_of(answer, repo, number)?;
    // More than a page of children: whether every one is closed cannot be told.
    if issue.sub_issues.page_info.has_next_page {
        return Err(ReadError::Permanent(
            crate::domain::umbrella::MORE_THAN_A_PAGE_OF_CHILDREN.to_owned(),
        ));
    }
    Ok(issue
        .sub_issues
        .nodes
        .into_iter()
        .map(|child| {
            let prs = child.closed_by_pull_requests_references.nodes;
            UmbrellaChild {
                key: IssueKey {
                    repo: child.repository.name_with_owner,
                    number: child.number,
                },
                open: child.state == IssueState::Open,
                ready_pr: prs
                    .iter()
                    .any(|pr| pr.state == Some(PullRequestState::Open) && !pr.is_draft),
                pr: prs.into_iter().find_map(|pr| Some((pr.url, pr.merged_at?))),
                blocked: child.blocked_by.is_some_and(|blockers| {
                    blockers
                        .nodes
                        .iter()
                        .any(|blocker| blocker.state == IssueState::Open)
                }),
                statuses: child
                    .project_items
                    .map(|cards| cards.nodes)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|card| card.status?.name)
                    .collect(),
            }
        })
        .collect())
}

/// Merges the PR `pr` by `method` only while its head is `head_oid` (`expectedHeadOid`,
/// claim A). Under the write guard nothing is sent.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// the call itself fails (a body that does not read). GitHub's refusal is
/// [`MergeOutcome::Refused`], never an error.
pub async fn merge_pull_request(
    client: &GithubClient,
    pr: &PrNodeId,
    head_oid: &str,
    method: MergeMethod,
) -> Result<MergeOutcome, ReadError> {
    let variables = json!({
        "pullRequestId": pr.as_str(),
        "expectedHeadOid": head_oid,
        "mergeMethod": graphql_method(method),
    });
    let Some(answer) = sent(client, "MergePullRequest", MERGE_PULL_REQUEST, variables).await?
    else {
        return Ok(MergeOutcome::Guarded);
    };
    let merged = answer
        .data
        .as_ref()
        .is_some_and(|data| data["mergePullRequest"]["pullRequest"]["state"] == json!("MERGED"));
    if merged {
        Ok(MergeOutcome::Merged)
    } else {
        Ok(MergeOutcome::Refused(first_error(&answer.errors, || {
            format!("{pr} was not merged")
        })))
    }
}

/// GraphQL's `PullRequestMergeMethod` word for `method`.
fn graphql_method(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Squash => "SQUASH",
        MergeMethod::Merge => "MERGE",
        MergeMethod::Rebase => "REBASE",
    }
}

/// Resolves the review thread `thread` (`ResolveReviewThread`). Under the write guard nothing
/// is sent.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub does not apply it (an id that does not resolve, no
/// access), with GitHub's first error; [`ReadError::Wait`] while GitHub is limited or
/// unreachable.
pub async fn resolve_thread(
    client: &GithubClient,
    thread: &ThreadId,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "ResolveReviewThread",
        RESOLVE_THREAD,
        json!({ "threadId": thread.as_str() }),
        |data| data["resolveReviewThread"]["thread"]["isResolved"] == json!(true),
        || format!("{thread} was not resolved"),
    )
    .await
}

/// Posts `body` as a reply on the review thread `thread` (`AddPullRequestReviewThreadReply`,
/// fact F5; user-flow P1 Task 11). Under the write guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn reply_to_thread(
    client: &GithubClient,
    thread: &ThreadId,
    body: &str,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "AddPullRequestReviewThreadReply",
        ADD_THREAD_REPLY,
        json!({ "threadId": thread.as_str(), "body": body }),
        |data| data["addPullRequestReviewThreadReply"]["comment"]["id"].is_string(),
        || format!("no reply was posted on {thread}"),
    )
    .await
}

/// The last `lines` lines of the log of the GitHub Actions job `job` of `repo` (REST `GET
/// /repos/<o>/<r>/actions/jobs/<id>/logs`, fact F11: plain text, which GitHub answers with a
/// redirect to its own storage), at most [`MAX_JOB_LOG`] read and [`MAX_LOG_TAIL`] kept (from
/// the end, at a line's start when one is in reach). A read.
///
/// # Errors
/// As [`GithubClient::rest_text`]: a job GitHub no longer keeps a log of is refused.
pub async fn job_log_tail(
    client: &GithubClient,
    repo: &RepoName,
    job: u64,
    lines: usize,
) -> Result<String, GithubError> {
    let path = format!("/repos/{repo}/actions/jobs/{job}/logs");
    let bytes = client
        .rest_text(&path, CallKind::UserRead, MAX_JOB_LOG)
        .await?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    let tail = all[all.len().saturating_sub(lines)..].join("\n");
    if tail.len() <= MAX_LOG_TAIL {
        return Ok(tail);
    }
    let mut from = tail.len() - MAX_LOG_TAIL;
    while !tail.is_char_boundary(from) {
        from += 1;
    }
    let cut = &tail[from..];
    Ok(cut
        .split_once('\n')
        .map_or(cut, |(_, whole)| whole)
        .to_owned())
}

/// Asks the people `users` and the bots `bots` to review the PR `pr`, beside those already
/// asked (`RequestReviews`, `union: true`). Under the write guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn request_reviews(
    client: &GithubClient,
    pr: &PrNodeId,
    users: &[ReviewerId],
    bots: &[ReviewerId],
) -> Result<WriteOutcome, ReadError> {
    let ids = |reviewers: &[ReviewerId]| -> Vec<String> {
        reviewers
            .iter()
            .map(|reviewer| reviewer.as_str().to_owned())
            .collect()
    };
    let variables = json!({
        "pullRequestId": pr.as_str(),
        "userIds": ids(users),
        "botIds": ids(bots),
        "union": true,
    });
    write_outcome(
        client,
        "RequestReviews",
        REQUEST_REVIEWS,
        variables,
        |data| data["requestReviews"]["pullRequest"]["id"].is_string(),
        || format!("no review was asked on {pr}"),
    )
    .await
}

/// Closes the issue `issue` as completed (`CloseIssue`). Under the write guard nothing is
/// sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn close_issue(
    client: &GithubClient,
    issue: &IssueNodeId,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "CloseIssue",
        CLOSE_ISSUE,
        json!({ "issueId": issue.as_str(), "stateReason": "COMPLETED" }),
        |data| data["closeIssue"]["issue"]["state"] == json!("CLOSED"),
        || format!("{issue} was not closed"),
    )
    .await
}

/// A repository's node id and default branch ([`repository_id`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryIds {
    /// Its node id (`createPullRequest`'s `repositoryId`).
    pub id: String,
    /// Its default branch's name: the base of a PR onto it.
    pub default_branch: String,
}

/// An open PR: its node id, number and URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPull {
    /// Its node id.
    pub id: PrNodeId,
    /// Its number.
    pub number: u32,
    /// Its URL.
    pub url: String,
}

/// What [`create_pull_request`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Created {
    /// GitHub opened it.
    Sent(OpenPull),
    /// The head has an open PR already (`UNPROCESSABLE`, fact F4): read it with
    /// [`pull_request_of_head`].
    Exists,
    /// The write guard logged it and sent nothing.
    Guarded,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryIdData {
    repository: Option<WireRepositoryId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRepositoryId {
    id: String,
    default_branch_ref: Option<WireBranch>,
}

#[derive(Deserialize)]
struct WireBranch {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OfHeadData {
    repository: Option<OfHeadRepo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OfHeadRepo {
    pull_requests: Nodes<WireOpenPull>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireOpenPull {
    id: String,
    number: u32,
    url: String,
    /// Absent for a PR whose head repository is gone.
    head_repository: Option<WireRepoName>,
}

impl From<WireOpenPull> for OpenPull {
    fn from(wire: WireOpenPull) -> Self {
        Self {
            id: PrNodeId::new(wire.id),
            number: wire.number,
            url: wire.url,
        }
    }
}

/// `repo`'s node id and default branch (`RepositoryId`).
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub answers no repository (none, or one the token cannot
/// see) or one with no default branch, or refuses the query; [`ReadError::Wait`] while GitHub
/// is limited or unreachable.
pub async fn repository_id(
    client: &GithubClient,
    repo: &RepoName,
    kind: CallKind,
) -> Result<RepositoryIds, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<RepositoryIdData> = graphql_as(
        client,
        &mut Spent::new(kind),
        "RepositoryId",
        REPOSITORY_ID,
        json!({ "owner": owner, "name": name }),
    )
    .await?;
    let errors = answer.errors;
    answer
        .data
        .and_then(|data| data.repository)
        .and_then(|repository| {
            Some(RepositoryIds {
                id: repository.id,
                default_branch: repository.default_branch_ref?.name,
            })
        })
        .ok_or_else(|| {
            ReadError::Permanent(first_error(&errors, || {
                format!("{repo} has no default branch this token can read")
            }))
        })
}

/// The open PR of `repo` whose head branch is `head` in `repo` itself (`PullRequestOfHead`; a
/// fork's PR of the same branch name is not it), if any.
///
/// # Errors
/// As [`repository_id`].
pub async fn pull_request_of_head(
    client: &GithubClient,
    repo: &RepoName,
    head: &str,
    kind: CallKind,
) -> Result<Option<OpenPull>, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<OfHeadData> = graphql_as(
        client,
        &mut Spent::new(kind),
        "PullRequestOfHead",
        PULL_REQUEST_OF_HEAD,
        json!({ "owner": owner, "name": name, "head": head }),
    )
    .await?;
    let errors = answer.errors;
    let repository = answer
        .data
        .and_then(|data| data.repository)
        .ok_or_else(|| {
            ReadError::Permanent(first_error(&errors, || {
                format!("{repo} is not a repository this token can read")
            }))
        })?;
    // A fork's PR of the same branch name is not this head's.
    Ok(repository
        .pull_requests
        .nodes
        .into_iter()
        .find(|pull| {
            pull.head_repository
                .as_ref()
                .is_some_and(|head| head.name_with_owner == *repo)
        })
        .map(OpenPull::from))
}

/// Asks the people `users` and the bots `bots` to review the PR `pr` by their logins, beside
/// those already asked (`RequestReviewsByLogin`, `union: true`; fact F15). Under the write guard
/// nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn request_reviews_by_login(
    client: &GithubClient,
    pr: &PrNodeId,
    users: &[String],
    bots: &[String],
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "RequestReviewsByLogin",
        REQUEST_REVIEWS_BY_LOGIN,
        json!({
            "pullRequestId": pr.as_str(),
            "userLogins": users,
            "botLogins": bots,
            "union": true,
        }),
        |data| data["requestReviewsByLogin"]["pullRequest"]["id"].is_string(),
        || format!("no review was asked on {pr}"),
    )
    .await
}

/// Sets the title and body of the PR `pr` (`UpdatePullRequest`, issue #32). Under the write
/// guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn update_pull_request(
    client: &GithubClient,
    pr: &PrNodeId,
    title: &str,
    body: &str,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "UpdatePullRequest",
        UPDATE_PULL_REQUEST,
        json!({ "pullRequestId": pr.as_str(), "title": title, "body": body }),
        |data| data["updatePullRequest"]["pullRequest"]["id"].is_string(),
        || format!("{pr} was not edited"),
    )
    .await
}

/// Closes the PR `pr` (`ClosePullRequest`, issue #152: the first half of a start of CI). Under
/// the write guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn close_pull_request(
    client: &GithubClient,
    pr: &PrNodeId,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "ClosePullRequest",
        CLOSE_PULL_REQUEST,
        json!({ "pullRequestId": pr.as_str() }),
        |data| data["closePullRequest"]["pullRequest"]["id"].is_string(),
        || format!("{pr} was not closed"),
    )
    .await
}

/// Reopens the PR `pr` (`ReopenPullRequest`, issue #152: the second half of a start of CI).
/// Under the write guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn reopen_pull_request(
    client: &GithubClient,
    pr: &PrNodeId,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "ReopenPullRequest",
        REOPEN_PULL_REQUEST,
        json!({ "pullRequestId": pr.as_str() }),
        |data| data["reopenPullRequest"]["pullRequest"]["id"].is_string(),
        || format!("{pr} was not reopened"),
    )
    .await
}

/// Adds the PR `pr` to the project `project_id` (`AddProjectItem`, `addProjectV2ItemById`;
/// issue #32); one already there is no error. Under the write guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn add_project_item(
    client: &GithubClient,
    project_id: &str,
    pr: &PrNodeId,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "AddProjectItem",
        ADD_PROJECT_ITEM,
        json!({ "projectId": project_id, "contentId": pr.as_str() }),
        |data| data["addProjectV2ItemById"]["item"]["id"].is_string(),
        || format!("{pr} was not added to the project"),
    )
    .await
}

/// Opens a PR of `head` onto `base` in the repository `repo_id`, ready for review
/// (`CreatePullRequest`, `draft: false`). Under the write guard nothing is sent.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] with
/// GitHub's first error when it does not open it for another reason than an open PR of the head
/// ([`Created::Exists`]).
pub async fn create_pull_request(
    client: &GithubClient,
    repo_id: &str,
    (base, head): (&str, &str),
    title: &str,
    body: &str,
) -> Result<Created, ReadError> {
    let variables = json!({
        "repositoryId": repo_id,
        "baseRefName": base,
        "headRefName": head,
        "title": title,
        "body": body,
        "draft": false,
    });
    let Some(answer) = sent(client, "CreatePullRequest", CREATE_PULL_REQUEST, variables).await?
    else {
        return Ok(Created::Guarded);
    };
    let exists = answer.errors.iter().any(|error| {
        error.kind.as_deref() == Some("UNPROCESSABLE") && error.message.starts_with(PR_EXISTS)
    });
    if exists {
        return Ok(Created::Exists);
    }
    let pull = answer.data.as_ref().and_then(|data| {
        let pull = &data["createPullRequest"]["pullRequest"];
        Some(OpenPull {
            id: PrNodeId::new(pull["id"].as_str()?.to_owned()),
            number: u32::try_from(pull["number"].as_u64()?).ok()?,
            url: pull["url"].as_str()?.to_owned(),
        })
    });
    pull.map(Created::Sent).ok_or_else(|| {
        ReadError::Permanent(first_error(&answer.errors, || {
            format!("no PR opened for {head}")
        }))
    })
}

/// A repository's branch as [`branch_head`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchHead {
    /// The repository's "Automatically delete head branches" (`deleteBranchOnMerge`).
    pub delete_on_merge: bool,
    /// The repository's default branch, if it has one.
    pub default_branch: Option<String>,
    /// An open PR based on the branch (a delete would close it), if any.
    pub based_on: Option<u32>,
    /// The branch; none when the repository has no such branch.
    pub branch: Option<RemoteRef>,
}

/// One branch on GitHub: its ref's node id, its head and when that commit was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRef {
    /// The ref's node id (`deleteRef`'s `refId`).
    pub id: RefNodeId,
    /// The head commit's full oid.
    pub oid: String,
    /// When the head commit was made (ISO 8601); none for a head that is no commit.
    pub committed_at: Option<String>,
}

#[derive(Deserialize)]
struct RefOfData {
    repository: Option<WireRefOfRepo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRefOfRepo {
    delete_branch_on_merge: bool,
    default_branch_ref: Option<WireBranch>,
    #[serde(rename = "ref")]
    branch: Option<WireRef>,
    pull_requests: Nodes<WireNumber>,
}

#[derive(Deserialize)]
struct WireNumber {
    number: u32,
}

#[derive(Deserialize)]
struct WireRef {
    id: String,
    target: WireTarget,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTarget {
    oid: String,
    committed_date: Option<String>,
}

/// `repo`'s `deleteBranchOnMerge`, its default branch, its branch `branch` and the first open
/// PR based on that branch (`RefOf`, user-flow P2 Task 9). A read.
///
/// # Errors
/// As [`repository_id`].
pub async fn branch_head(
    client: &GithubClient,
    repo: &RepoName,
    branch: &str,
    kind: CallKind,
) -> Result<BranchHead, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<RefOfData> = graphql_as(
        client,
        &mut Spent::new(kind),
        "RefOf",
        REF_OF,
        json!({
            "owner": owner,
            "name": name,
            "qualifiedName": format!("refs/heads/{branch}"),
            "branch": branch,
        }),
    )
    .await?;
    let errors = answer.errors;
    let repository = answer
        .data
        .and_then(|data| data.repository)
        .ok_or_else(|| {
            ReadError::Permanent(first_error(&errors, || {
                format!("{repo} is not a repository this token can read")
            }))
        })?;
    Ok(BranchHead {
        delete_on_merge: repository.delete_branch_on_merge,
        default_branch: repository.default_branch_ref.map(|branch| branch.name),
        based_on: repository
            .pull_requests
            .nodes
            .first()
            .map(|pull| pull.number),
        branch: repository.branch.map(|wire| RemoteRef {
            id: RefNodeId::new(wire.id),
            oid: wire.target.oid,
            committed_at: wire.target.committed_date,
        }),
    })
}

/// Deletes the branch whose ref is `branch` (`DeleteRef`, user-flow P2 Task 9). Under the write
/// guard nothing is sent.
///
/// # Errors
/// As [`resolve_thread`].
pub async fn delete_branch(
    client: &GithubClient,
    branch: &RefNodeId,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "DeleteRef",
        DELETE_REF,
        json!({ "refId": branch.as_str() }),
        |data| data["deleteRef"].is_object(),
        || format!("{branch} was not deleted"),
    )
    .await
}

/// Why [`add_pull_request_review`] did not send a review, split by whether the request left:
/// a review is not safe to send twice, so only a request that never left may be tried again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewNotSent {
    /// It never left: the client held it back (its budget or reserve) or there is no token.
    /// A limit GitHub answered to the request itself is not this: the request had left.
    Wait(GithubState),
    /// GitHub answered and refused it, with its first error: nothing was posted.
    Refused(String),
    /// It left and no answer that says what GitHub did came back (a limit, a 5xx, an error
    /// that does not say it refused): GitHub may hold the review.
    Lost {
        /// Why.
        reason: String,
        /// The client's clock as the request left.
        left_at: Timestamp,
    },
}

/// The GraphQL error types that say GitHub refused a mutation and applied nothing. Any other
/// error, or one with no type, does not say so.
const REFUSING_TYPES: [&str; 3] = ["UNPROCESSABLE", "FORBIDDEN", "NOT_FOUND"];

/// Sends a review of the PR `pr` saying `event`, with `body` and its line `threads`, at the
/// commit `commit` (`AddPullRequestReview`, every value a variable). Under the write guard
/// nothing is sent ([`SendOutcome::Guarded`]). Applied when the answer's
/// `pullRequestReview.state` is the event's state: the commit GitHub put it on and its
/// `submittedAt` come back with it.
///
/// # Errors
/// As [`ReviewNotSent`] says: a thread on a line outside the diff fails the whole review
/// ("Line could not be resolved", Task 2 Step 2), as does an approval of one's own PR.
pub async fn add_pull_request_review(
    client: &GithubClient,
    pr: &PrNodeId,
    commit: &str,
    event: ReviewEvent,
    (body, threads): (&str, &[ReviewThread]),
) -> Result<SendOutcome, ReviewNotSent> {
    let threads: Vec<_> = threads
        .iter()
        .map(|thread| {
            json!({
                "path": thread.path,
                "line": thread.line,
                "side": match thread.side { DiffSide::Right => "RIGHT" },
                "body": thread.body,
            })
        })
        .collect();
    let variables = json!({
        "pullRequestId": pr.as_str(),
        "commitOID": commit,
        "event": graphql_event(event),
        "body": body,
        "threads": threads,
    });
    let attempt = client
        .mutate_once::<_, serde_json::Value>(
            "AddPullRequestReview",
            ADD_PULL_REQUEST_REVIEW,
            variables,
        )
        .await;
    // A request that left always carries its time; were it missing, now is later than the
    // request left, so a lost send would only wait longer before a read decides it.
    let left_at = attempt.left_at.unwrap_or_else(|| client.now());
    let lost = |reason: String| ReviewNotSent::Lost {
        reason,
        left_at: left_at.clone(),
    };
    let answer = match attempt.result {
        Ok(Mutation::Guarded) => return Ok(SendOutcome::Guarded),
        Ok(Mutation::Sent(answer)) => answer,
        Err(MutationError::Sent(error @ GithubError::Refused { .. })) => {
            return Err(ReviewNotSent::Refused(error.to_string()));
        }
        Err(MutationError::Sent(error)) => return Err(lost(error.to_string())),
        Err(MutationError::NotSent(error)) => {
            return Err(match failed(client, error) {
                ReadError::Wait(state) => ReviewNotSent::Wait(state),
                ReadError::Permanent(reason) => ReviewNotSent::Refused(reason),
            });
        }
    };
    let review = answer
        .data
        .as_ref()
        .map(|data| &data["addPullRequestReview"]["pullRequestReview"])
        .filter(|review| !review.is_null());
    let Some(review) = review else {
        let refused = answer.errors.first().is_some_and(|error| {
            error
                .kind
                .as_deref()
                .is_some_and(|kind| REFUSING_TYPES.contains(&kind))
        });
        let reason = first_error(&answer.errors, || format!("{pr} got no review"));
        return Err(if refused {
            ReviewNotSent::Refused(reason)
        } else {
            lost(reason)
        });
    };
    let state = serde_json::from_value::<ReviewState>(review["state"].clone()).ok();
    let commit = review["commit"]["oid"].as_str();
    match (state.and_then(event_of_state), commit) {
        (Some(took), Some(commit)) if took == event => Ok(SendOutcome::Sent {
            commit: commit.to_owned(),
            at: serde_json::from_value(review["submittedAt"].clone()).ok(),
            left_at,
        }),
        _ => Err(lost(format!(
            "GitHub's answer does not say the review was taken: {review}"
        ))),
    }
}

/// GraphQL's `PullRequestReviewEvent` word for `event`.
fn graphql_event(event: ReviewEvent) -> &'static str {
    match event {
        ReviewEvent::Approve => "APPROVE",
        ReviewEvent::RequestChanges => "REQUEST_CHANGES",
        ReviewEvent::Comment => "COMMENT",
    }
}
