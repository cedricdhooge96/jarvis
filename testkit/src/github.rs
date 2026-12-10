//! A fake GitHub (REST and GraphQL) on `127.0.0.1`, for the engine's tests and, through the
//! `fake-github` binary, for `e2e-app`. It answers from the recorded acme responses in
//! `fixtures/github/` (or Plan 2C's board, `fixtures/github-agents/`, or Plan 3A's board and PRs,
//! `fixtures/github-prs/`) and from a few scenario controls.
//!
//! # GraphQL operations
//!
//! `POST /graphql` routes on the body's `operationName`, never on the query text (Ruling P5): a
//! request without one is a `400`, and an operation no fixture serves is a `501`. The engine's
//! queries use exactly these names and variables; the fixtures carry at least the fields listed,
//! so a query may select any subset of them.
//!
//! | `operationName` | Variables | Answer |
//! | --- | --- | --- |
//! | `ProjectItems` | `owner`, `number`, `query`, `after` | `repositoryOwner(login: $owner) { ... on ProjectV2Owner { projectV2(number: $number) { id title field(name: "Status") { ... on ProjectV2SingleSelectField { __typename id name options { id name } } } items(first: 100, after: $after, query: $query) { totalCount pageInfo { hasNextPage endCursor } nodes { id type isArchived content { __typename ... on Issue/PullRequest { number title state url updatedAt repository { nameWithOwner } } ... on DraftIssue { title updatedAt } } fieldValues(first: 20) { nodes { __typename ... on ProjectV2ItemFieldTextValue { text } ... on ProjectV2ItemFieldSingleSelectValue { name optionId } ... on ProjectV2ItemFieldNumberValue { number } ... on ProjectV2ItemFieldIterationValue { title iterationId startDate duration } field { ... on ProjectV2FieldCommon { id name } } } } } } } } }`, paged on `after` (`RepositoryOwner` has no `projectV2`; `ProjectV2Owner` covers an organization and a user) |
//! | `ProjectView` | `owner`, `number`, `view` | `repositoryOwner(login: $owner) { ... on ProjectV2Owner { projectV2(number: $number) { view(number: $view) { number name filter } } } }`; view 9 of `acme/7` is `view: null` (no such view) |
//! | `ReadIssues` | `owner`, `name`, and `i<n>: <n>` per issue | `repository { i<n>: issue(number: $i<n>) { number url ISSUE_FIELDS } }` (`engine/src/github/queries/read_issues.graphql`); an alias that does not resolve is `null` with a `NOT_FOUND` entry in `errors` |
//! | `ReadRatingFacts` | `owner`, `name`, `number`, `withProject` | `repository { defaultBranchRef { name } issue { number url title body issueType { name } state comments(last: 100) { nodes { author { __typename login } body } } parent { number title body url } blockedBy(first: 20) { ... } closedByPullRequestsReferences(first: 10, includeClosedPrs: false) { nodes { url state isDraft headRefName headRepository { nameWithOwner } number title body files(first: 100) { nodes { path additions deletions } } } } projectItems(first: 20) @include(if: $withProject) { nodes { project { id } fieldValues(first: 50) { ... } } } } }`: the default branch `main` and each linked PR's `headRepository` the issue's own repository unless the fixture gives one (a fork's, or `null`; Ruling R44), the blockers as `ReadIssues` selects them, each PR with its number (PR 42 of issue 19 with its title, body and files) and the field values as `ProjectItems` does; a bot author is `{__typename: Bot, login: github-actions}` (no `[bot]` suffix, as on GitHub); `withProject: false` answers without `projectItems`; issue 24 is `issue: null` with a `NOT_FOUND` entry in `errors` (the token cannot see it) |
//! | `EpicTree` | `owner`, `name`, `number` | `repository.issue { number title state repository { nameWithOwner } subIssues(first: 50) { pageInfo { hasNextPage } nodes { ... } } }` (one level since issue #133); issue 200 has more than 50 sub-issues (`hasNextPage: true`) |
//! | `PickIssues` | `query`, `first` | `search(type: ISSUE, query: $query, first: $first) { issueCount nodes { __typename ... on Issue { number title repository { nameWithOwner } labels { nodes { name } } assignees(first: 1) { nodes { login } } } } }` (user-flow P3 Task 8): computed over the served `ReadIssues` issues (a created one too) of the query's `repo:`, newest first: `is:open`, `assignee:@me` (the fake's viewer), `label:` and `milestone:` (quoted or one word) filter, every other word must be in the title; at most `first` nodes, `issueCount` all the matches |
//! | `ReviewRequests` | `query`, `first`, `after` | `search(type: ISSUE, query: $query, first: $first, after: $after) { issueCount pageInfo { hasNextPage endCursor } nodes { __typename ... on PullRequest { number title createdAt repository { nameWithOwner } headRefOid baseRefName isDraft isCrossRepository author { __typename login } } } } viewer { login }` (the Review desk): computed from the served PRs (`PrFacts`, `fixtures/github-reviews/`), as `PickIssues` is from the served issues: each open PR whose `reviewRequests` name the fake's viewer, newest `createdAt` first, a node's missing `title` or `author` `null`, `viewer` the fake's; a review by the viewer drops the request (`add_review`), so the PR leaves the search. The search text is not read; `fixtures/github/search-review-requests.graphql.json` is the real shape (Task 2 Step 4, made anonymous), the parser's golden case, and is never answered |
//! | `SearchIssues` | `query`, `after` | `search(type: ISSUE) { issueCount pageInfo { hasNextPage endCursor } nodes { __typename ... on Issue { number title state url repository { nameWithOwner } } } }` |
//! | `ProbeProject`, `ProbeIssues` | as `ProjectItems`, `ReadIssues` | the same fixtures' answers: the probe selects a subset of their data in the same shape (Ruling B-T10c), so a control, an edit or a `MoveStatus` shows in the probe too |
//! | `MoveStatus` | `projectId`, `itemId`, `fieldId`, `optionId` | the mutation `updateProjectV2ItemFieldValue(input: {projectId, itemId, fieldId, value: {singleSelectOptionId: $optionId}}) { projectV2Item { id } }`: applied to the served `ProjectItems` pages, so the next read sees the new Status, and then recorded in [`FakeGithub::mutations`]. An unknown id is a `NOT_FOUND` error, and not recorded |
//! | `IssueIds` | `owner`, `name`, and `i<n>: <n>` per issue | `repository { i<n>: issue(number: $i<n>) { id state } }` from the `ReadIssues` fixtures, each issue's `id` the stable `I_<owner>_<name>_<n>`; an alias that is not served is `null` with a `NOT_FOUND` entry in `errors`, a repository no `ReadIssues` fixture serves `repository: null` |
//! | `IssueCards` | `owner`, `name`, `number` | `repository.issue { projectItems(first: 20, includeArchived: false) { nodes { id project { id field(name: "Status") { ... on ProjectV2SingleSelectField { id name options { id name } } } } } } }`: each card of the issue on the served `ProjectItems` pages not `isArchived` (a `MoveStatus` applied among them), once, with its project's id and Status field; an issue with no card that no `ReadIssues` fixture serves is `issue: null` with a `NOT_FOUND` entry |
//! | `RepoCheck` | `owner`, `name` | `repository { id hasIssuesEnabled viewerPermission }`: a repository a `ReadIssues` fixture serves (or one [`FakeGithub::set_permission`] named) is `R_<owner>_<name>`, issues on, `ADMIN` unless `setPermission` set another (user-flow P5, D13: the push right); any other `repository: null` with a `NOT_FOUND` entry |
//! | `ViewerRepositories` | none | `viewer { login repositories(first: 100, affiliations: [...], orderBy: {field: PUSHED_AT, direction: DESC}) { nodes { nameWithOwner viewerPermission isPrivate isArchived } } }` (user-flow P5, C10): the list [`FakeGithub::set_viewer_repositories`] set, in its order (the fake does not sort), else each served repository `ADMIN`, public, not archived; a `setPermission` repository's node carries that permission |
//! | `IssueComments` | `owner`, `name`, `number` | `repository.issue { comments(last: 100) { nodes { body author { login } } } }` from the issue's `ReadRatingFacts` fixture (an applied `AddComment` among them); an issue without one is `issue: null` with a `NOT_FOUND` entry |
//! | `AddComment` | `subjectId`, `body` | the mutation `addComment(input: {subjectId, body}) { commentEdge { node { id url } } }`: the comment, by the fake's viewer `acme-demo`, added to every served answer of the issue that has `comments` (its `updatedAt` moved, as [`FakeGithub::edit_issue`] does), then recorded |
//! | `LinkBlocker` | `issueId`, `blockingIssueId` | the mutation `addBlockedBy(input: {issueId, blockingIssueId}) { issue { id } }`: the blocker added once to the issue's served `blockedBy.nodes` (`ReadIssues`, so the probe, and `ReadRatingFacts`), then recorded |
//! | `CreateIssue` | `repositoryId`, `title`, `body` | the mutation `createIssue(input: {repositoryId, title, body}) { issue { id number url } }`: a new open issue numbered after the highest the fake serves in that repository, served from then on by `ReadIssues` and `ReadRatingFacts`, then recorded |
//! | `PrFacts` | `owner`, `name`, `number` | `repository.pullRequest { … }`, the node of the `pulls-<owner>-<name>.graphql.json` response for that number (Plan 3A, `fixtures/github-prs/`), every field `engine/src/github/queries/pr_facts.graphql` selects (the size of the change, `changedFiles`, `additions` and `deletions`, as each node holds it); `reviewDecision` computed, never served as written: `CHANGES_REQUESTED` when any latest review requests changes, else `APPROVED` with an approval whose `commit.oid` is the head, else `REVIEW_REQUIRED`, and `null` when the envelope says `"noRequiredReviews": true`; an unserved number `pullRequest: null` with a `NOT_FOUND` entry; the fixture's `rateLimit.cost` spent |
//! | `ReviewPrInput` | `owner`, `name`, `number` | the `PrFacts` node of that number (the Review desk's change facts read and quick read, `engine/src/github/queries/review_pr_input.graphql`): its `files`, `prCommits` (each commit's `message`, `signature { isValid wasSignedByGitHub signer { login } }` and `author { user { login } }`) and `labels` as `fixtures/github-reviews/` holds them, `title`, `body` and the head's checks; an unserved number as `PrFacts` answers it |
//! | `ProbePulls` | `owner`, `name`, and `p<n>: <n>` per PR | `repository { p<n>: pullRequest(number: $p<n>) { state isDraft updatedAt headRefOid commits(last: 1) { … statusCheckRollup { state } } } }` from the same nodes; an unserved one `null` with a `NOT_FOUND` entry |
//! | `UmbrellaChildren` | `owner`, `name`, `number` | `repository.issue.subIssues { pageInfo { hasNextPage } nodes { number state repository { nameWithOwner } closedByPullRequestsReferences { nodes { number url mergedAt state isDraft } } blockedBy projectItems } }`: the sub-issues of the umbrella's `ReadIssues` alias, each child's `state`, `blockedBy` and `projectItems` from its own alias, its PRs those whose `closingIssuesReferences` name it |
//! | `MergePullRequest` | `pullRequestId`, `expectedHeadOid`, `mergeMethod` | the mutation `mergePullRequest(input) { pullRequest { id state mergedAt } }`: refused, not recorded, with claim A's `{type: UNPROCESSABLE, message: "Head branch was modified. Review and try the merge again."}` and `data.mergePullRequest: null` on another head (`Pull Request is not mergeable` for a PR not open or `CONFLICTING`); else `MERGED`, `mergedAt` now, the PR's other served copies `MERGED`, and each issue of `closingIssuesReferences` closed as an `editIssue` does |
//! | `ClosePullRequest`, `ReopenPullRequest` | `pullRequestId` | the mutations `closePullRequest(input) { pullRequest { id } }` and `reopenPullRequest(input) { pullRequest { id } }` (issue #152, a start of CI): an open PR `CLOSED`, a closed one `OPEN` again, `updatedAt` moved and its probe line at that state, its reviews and the issues it closes as they were; a PR not in the state the mutation starts from is refused (`UNPROCESSABLE`), not recorded |
//! | `ResolveReviewThread` | `threadId` | the mutation `resolveReviewThread(input) { thread { id isResolved } }`: the thread resolved, the PR's `updatedAt` moved |
//! | `RequestReviews` | `pullRequestId`, `userIds`, `botIds`, `union` | the mutation `requestReviews(input) { pullRequest { id } }`: each id's actor (found by its node id in the served PRs: a review's author, a thread's, a request's) added to `reviewRequests` once (the list replaced without `union`); an id no served actor has is a `NOT_FOUND` error |
//! | `CloseIssue` | `issueId`, `stateReason` | the mutation `closeIssue(input) { issue { id state } }`: the issue closed as an `editIssue` does |
//! | `AddAssignees` | `assignableId`, `assigneeIds` | the mutation `addAssigneesToAssignable(input: {assignableId, assigneeIds}) { assignable { id } }`: each login (a user id is `U_<login>`) added once to the issue's served `assignees.nodes` (`ReadIssues`, so the probe, and the blockers that carry them), `updatedAt` moved when one was added; an assignee already there is no error, as on GitHub; then recorded |
//! | `RepositoryId` | `owner`, `name` | `repository { id defaultBranchRef { name } }`: a served repository's `R_<owner>_<name>` and `main`; any other `repository: null` with a `NOT_FOUND` entry |
//! | `PullRequestOfHead` | `owner`, `name`, `head` | `repository.pullRequests(headRefName: $head, states: OPEN) { nodes { id number url headRefOid isDraft headRepository { nameWithOwner } } }` from the PR nodes |
//! | `CreatePullRequest` | `repositoryId`, `baseRefName`, `headRefName`, `title`, `body`, `draft` | the mutation `createPullRequest(input) { pullRequest { id number url headRefOid isDraft } }`: a new open PR node (its number after every issue and PR number the repository serves, `REVIEW_REQUIRED`, no checks, the issues its body closes as `closingIssuesReferences`), served from then on by `PrFacts`, `ProbePulls` and `PullRequestOfHead`; a head with an open PR answers fact F4's `{type: UNPROCESSABLE, message: "A pull request already exists for <owner>:<branch>."}`, not recorded |
//! | `RequestReviewsByLogin` | `pullRequestId`, `userLogins`, `botLogins`, `union` | the mutation `requestReviewsByLogin(input) { pullRequest { id } }` (fact F15): each login's actor (a served one, else a new `User` `U_<login>` or `Bot` `BOT_<login>`, `-` read as `_`) added to `reviewRequests` once (the list replaced without `union`) |
//! | `AddPullRequestReviewThreadReply` | `threadId`, `body` | the mutation `addPullRequestReviewThreadReply(input: {pullRequestReviewThreadId, body}) { comment { id url } }` (fact F5, user-flow P1 Task 11): the comment, by the fake's viewer `acme-demo`, added to the thread's `comments` and made its `lastComment`, the PR's `updatedAt` moved; an id no served thread has is a `NOT_FOUND` error |
//! | `RefOf` | `owner`, `name`, `qualifiedName`, `branch` | `repository { deleteBranchOnMerge defaultBranchRef { name } ref(qualifiedName: $qualifiedName) { id target { oid ... on Commit { committedDate } } } pullRequests(baseRefName: $branch, states: OPEN, first: 1) { nodes { number } } }` (user-flow P2 Task 9): `deleteBranchOnMerge` false until [`FakeGithub::set_delete_branch_on_merge`], the default branch `main`, the first open served PR whose `baseRefName` is `branch`; the ref (id `REF_<owner>_<name>_<branch>`) a [`FakeGithub::set_branch`] put, else the head of a served PR of that repository (its `headRefOid`, its last commit's `committedDate`), `null` once deleted or for any other; a repository not served `repository: null` with a `NOT_FOUND` entry |
//! | `AddPullRequestReview` | `pullRequestId`, `commitOID`, `event`, `body`, `threads` | the mutation `addPullRequestReview(input) { pullRequestReview { state submittedAt commit { oid } } }` (the Review desk, Task 10): the viewer's review (`APPROVE` is `APPROVED`, `REQUEST_CHANGES` `CHANGES_REQUESTED`, `COMMENT` `COMMENTED`) put on the PR's `latestReviews` at `commitOID` (the head when absent: GitHub stores a stale one at that older commit, Task 2 Step 1), the viewer's request dropped; a thread (`path`, `line`) on a line outside the node's `files` (line 1 to the file's `additions`) refuses the whole review with `{type: UNPROCESSABLE, message: "Line could not be resolved"}` (Task 2 Step 2), and an id no PR has is a `NOT_FOUND` error, neither recorded; [`FakeGithub::lose_next_answer_on`] applies it and loses its answer |
//! | `DeleteRef` | `refId` | the mutation `deleteRef(input: {refId}) { clientMutationId }`: the ref deleted, so `RefOf` reads `null`; an id no ref has is a `NOT_FOUND` error |
//! | `ViewerId` | none | `viewer { id login }`: the fake's viewer, `{ id: "U_acme-demo", login: "acme-demo" }` |
//! | `RateLimit` | none | `rateLimit { cost limit nodeCount remaining resetAt used }` from the live budget |
//!
//! Every query's `data.rateLimit` is the live budget after the call (`cost` is the fixture's
//! `rateLimit.cost`, else 1); a mutation's `data` has none, as on GitHub (`rateLimit` is on
//! `Query`). Each mutation (`MoveStatus`, `AddComment`, `LinkBlocker`, `AddAssignees`, `CreateIssue`, the seven PR writes, `AddPullRequestReview` and `DeleteRef`) is
//! recorded in [`FakeGithub::mutations`] once applied; one naming an id that does not resolve
//! answers a `NOT_FOUND` error and is not recorded. The fake does not filter on `query`: `ProjectItems` answers the recorded board
//! whatever the filter, and the test reads the sent filter from [`FakeGithub::requests`].
//!
//! The PR controls (each also a `POST /_fake/scenario` control, `{"control": "pushHead", "repo":
//! "acme/demo", "number": 31, …}`): [`FakeGithub::push_head`], [`FakeGithub::add_review`],
//! [`FakeGithub::add_thread`], [`FakeGithub::reply_thread`], [`FakeGithub::set_checks`],
//! [`FakeGithub::set_mergeable`], [`FakeGithub::close_pr`] and [`FakeGithub::merge_pr`]; a PR's `updatedAt` moves on a
//! push, a review, a thread, a reply, a resolve, a review request and a close, never on its
//! checks. A thread [`FakeGithub::add_thread`] opens is at `src/app.rs`, line `10 × k`, its first
//! comment "Thread <k>: handle the empty list."; a reply ([`FakeGithub::reply_thread`], or
//! `AddPullRequestReviewThreadReply`) is a comment too, kept as the facts read them: the opener's in
//! `comments` with every comment's `totalCount`, the last 19 in `recent`, and its text in
//! `lastComment`. [`FakeGithub::set_job_log`] (`setJobLog`) serves a GitHub Actions job's log.
//!
//! [`FakeGithub::edit_issue`] (or the `editIssue` control) changes an issue in every served
//! answer that holds it, and moves its `updatedAt`, so the next read of any route sees the edit.
//! [`FakeGithub::set_status`] (`setStatus`) moves an issue's card to a Status option by name,
//! as a person on the board would: not a mutation, so [`FakeGithub::mutations`] stays.
//!
//! # REST
//!
//! A `GET` is served from a `rest` fixture for its path, with an `etag` (`W/"<hash of the
//! body>"`, see [`FakeGithub::etag_for`]); a matching `If-None-Match` answers `304` without
//! lowering `remaining`. `GET /rate_limit` reads the live budgets and costs nothing. A path no
//! fixture serves answers GitHub's `404` `{"message": "Not Found"}`. A response with `"file":
//! "<name>"` in place of a `body` answers that file's bytes (beside the fixture) with its
//! `"contentType"` and no `etag`: a contents read with the raw media type (Plan 3A's PR #31
//! screenshot, `fixtures/github-prs/contents-acme-demo-settings.json` at the head
//! `3131…31`). `GET /repos/{owner}/{name}/issues` with a `creator` (P4 Task 7, Ruling R24) lists,
//! newest first,
//! the issues a `createIssue` made in that repository by the fake's viewer at or after `since`
//! (to the second), each `{number, title, body, state, created_at, updated_at, user}` with no
//! `pull_request`; a `creator` that is not the viewer lists none.
//!
//! # Rate limits
//!
//! Three budgets, `core` (REST), `graphql` and `search` (REST's `/search/…` paths, limit 30):
//! `core` and `graphql` limit 5000, each reset one hour after start, or where
//! [`FakeGithub::set_reset`] (`setReset`) moves it. Every answer carries
//! `x-ratelimit-{limit,remaining,reset,used,resource}`, a `413` for a body over the cap too.
//! At `remaining: 0` REST answers `403` "API rate limit exceeded", and GraphQL answers `200`
//! with an `errors` entry of `type: RATE_LIMITED` (GitHub's GraphQL docs: "the response status
//! will still be 200"). The budget does not refill at the reset.
//!
//! # Fixtures
//!
//! A served fixture is a JSON envelope: `{"graphql": "<operationName>", "responses": [...]}` or
//! `{"rest": "GET <path>", "responses": [...]}`. Each response is `{"variables": {...}, "body":
//! <what GitHub answers>}` (REST: `"query"` in place of `"variables"`, string values compared with
//! the decoded query parameters). The first response whose every key equals the request's
//! (a `null` also matches an absent key) answers; no keys match any request. Responses add up
//! across fixtures for one route (`issues-acme-demo` and `issues-acme-api` both serve
//! `ReadIssues`, told apart by `owner` and `name`); serving a fixture again resets its responses.
//! Other files in the folder (`project-acme-7-items.gh.json`, the `gh project item-list` listing
//! of the same board) are read by tests with [`fixture`] and never served.

use std::future::IntoFuture;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::Method;
use axum::response::Response;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::oneshot;

use state::{FakeState, Incoming, Route, decode_query, etag_of, now_secs, read_json, served};

mod state;

/// A request body larger than this is refused; GitHub's own cap is far lower than any test needs.
const BODY_LIMIT: usize = 16 * 1024 * 1024;

/// The folder of the recorded responses, `fixtures/github/` at the repository root.
#[must_use]
pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join("github")
}

/// The folder of Plan 2C's board, `fixtures/github-agents/` (the shape of [`fixtures_dir`]): the
/// hand-off, design, blocker and Worker Items, which the shared folder holds none of. Serve it
/// with [`FakeGithub::serve_dir`].
#[must_use]
pub fn agents_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join("github-agents")
}

/// The folder of Plan 3A's board and PRs, `fixtures/github-prs/` (the shape of
/// [`fixtures_dir`], plus `pulls-acme-demo.graphql.json`, the `PrFacts` node of each PR): serve
/// it with [`FakeGithub::serve_dir`].
#[must_use]
pub fn prs_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join("github-prs")
}

/// The folder of the Review desk's PRs, `fixtures/github-reviews/`: the `PrFacts` nodes of
/// `acme/api` and `acme/web-app` the review search (`ReviewRequests`) is computed from, apart
/// from [`fixtures_dir`] so no other test's PR numbers move. Serve it with
/// [`FakeGithub::serve_dir`].
#[must_use]
pub fn reviews_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join("github-reviews")
}

/// One file of `fixtures/github/`, parsed: for tests that read a fixture the fake does not serve.
///
/// # Errors
///
/// When the file cannot be read or is not JSON.
pub fn fixture(name: &str) -> Result<Value, FixtureError> {
    read_json(&fixtures_dir().join(name))
}

/// A fixture that cannot be served.
#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    #[error("cannot read the fixture {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("the fixture {path} is not what the fake serves: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("the fixture {path} names neither a `graphql` operation nor a `rest` route")]
    NotServed { path: PathBuf },
    #[error("the fixture {path} has the route {route:?}; a REST route is `GET <path>`")]
    BadRoute { path: PathBuf, route: String },
}

/// A rate-limit budget of GitHub's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resource {
    /// The REST API.
    Core,
    /// The GraphQL API.
    Graphql,
    /// REST's `/search/…` paths, a budget of their own on GitHub.
    Search,
}

impl Resource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Graphql => "graphql",
            Self::Search => "search",
        }
    }
}

/// A scenario control, the same from the library and from `POST /_fake/scenario`, where it is
/// JSON such as `{"control": "nextSecondaryLimit", "retryAfter": 3}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "control",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Scenario {
    /// Sets the budget's `remaining`; the reset stays.
    SetRemaining { resource: Resource, remaining: u32 },
    /// The next request answers a secondary limit: `403` (or `status`, such as `429`), with
    /// `retry-after` when given.
    NextSecondaryLimit {
        retry_after: Option<u64>,
        #[serde(default)]
        status: Option<u16>,
    },
    /// The next request answers this status and raw body.
    NextStatus { status: u16, body: String },
    /// The next request of this GraphQL operation (`operationName`) answers a secondary
    /// limit, `403`, with `retry-after` when given; the others go through:
    /// `{"control": "nextSecondaryLimitOn", "operation": "MoveStatus", "retryAfter": 3}`.
    NextSecondaryLimitOn {
        operation: String,
        retry_after: Option<u64>,
    },
    /// The next request of this GraphQL operation answers this status and raw body; the
    /// others go through:
    /// `{"control": "nextStatusOn", "operation": "ReadIssues", "status": 422, "body": "{}"}`.
    NextStatusOn {
        operation: String,
        status: u16,
        body: String,
    },
    /// Edits an issue in every served answer that holds it, as [`FakeGithub::edit_issue`]
    /// does: `{"control": "editIssue", "key": "acme/demo#101", "edit": {"body": "…"}}`.
    EditIssue { key: String, edit: IssueEdit },
    /// Moves the budget's reset to `at`, Unix seconds, as [`FakeGithub::set_reset`] does:
    /// `{"control": "setReset", "resource": "core", "at": 1793538000}`.
    SetReset { resource: Resource, at: u64 },
    /// Sets an issue's card to a Status option, as [`FakeGithub::set_status`] does:
    /// `{"control": "setStatus", "key": "acme/demo#15", "status": "On Hold"}`.
    SetStatus { key: String, status: String },
    /// A push to the PR's branch, as [`FakeGithub::push_head`] does:
    /// `{"control": "pushHead", "repo": "acme/demo", "number": 31, "oid": "ab…"}`.
    PushHead {
        repo: String,
        number: u32,
        oid: String,
    },
    /// A review, as [`FakeGithub::add_review`] does:
    /// `{"control": "addReview", "repo": "acme/demo", "number": 31, "login": "reviewer-a", "state": "APPROVED"}`.
    AddReview {
        repo: String,
        number: u32,
        login: String,
        state: String,
    },
    /// A new review thread, as [`FakeGithub::add_thread`] does (its id is
    /// `PRRT_<owner>_<name>_<n>_<k>`, `k` the PR's thread count after it).
    AddThread {
        repo: String,
        number: u32,
        login: String,
    },
    /// A reply on a thread, as [`FakeGithub::reply_thread`] does.
    ReplyThread {
        repo: String,
        number: u32,
        id: String,
        login: String,
    },
    /// The head commit's `statusCheckRollup`, as [`FakeGithub::set_checks`] does.
    SetChecks {
        repo: String,
        number: u32,
        rollup: Value,
    },
    /// `mergeable`, as [`FakeGithub::set_mergeable`] does.
    SetMergeable {
        repo: String,
        number: u32,
        value: String,
    },
    /// Closes the PR without a merge, as [`FakeGithub::close_pr`] does.
    ClosePr { repo: String, number: u32 },
    /// Merges the PR on GitHub, not through the app, as [`FakeGithub::merge_pr`] does:
    /// `{"control": "mergePr", "repo": "acme/demo", "number": 31}`.
    MergePr { repo: String, number: u32 },
    /// A GitHub Actions job's log, as [`FakeGithub::set_job_log`] does:
    /// `{"control": "setJobLog", "repo": "acme/demo", "job": 9001, "log": "…"}`.
    SetJobLog { repo: String, job: u64, log: String },
    /// A branch of a served repository at `oid`, its commit made at `committedDate`, as
    /// [`FakeGithub::set_branch`] does: `{"control": "setBranch", "repo": "acme/demo", "branch":
    /// "gh-17-sort", "oid": "ab…", "committedDate": "2026-11-10T09:00:00Z"}`.
    SetBranch {
        repo: String,
        branch: String,
        oid: String,
        committed_date: String,
    },
    /// The repository's "Automatically delete head branches", as
    /// [`FakeGithub::set_delete_branch_on_merge`] does:
    /// `{"control": "setDeleteBranchOnMerge", "repo": "acme/demo", "on": true}`.
    SetDeleteBranchOnMerge { repo: String, on: bool },
    /// The viewer's repositories `ViewerRepositories` lists, in GitHub's order (newest push
    /// first), as [`FakeGithub::set_viewer_repositories`] does: `{"control":
    /// "setViewerRepositories", "repositories": [{"nameWithOwner": "acme/demo",
    /// "viewerPermission": "WRITE", "isPrivate": false, "isArchived": false}]}`.
    SetViewerRepositories { repositories: Vec<Value> },
    /// The viewer's permission on a repository (`null`: none), as
    /// [`FakeGithub::set_permission`] does: `{"control": "setPermission", "repo": "acme/demo",
    /// "permission": "READ"}`.
    SetPermission {
        repo: String,
        permission: Option<String>,
    },
    /// A card of the issue `key` on another board, as [`FakeGithub::add_card`] does:
    /// `{"control": "addCard", "key": "acme/demo#21", "card": "PVTI_b_21", "project":
    /// "PVT_b", "options": ["Todo", "Done"]}`.
    AddCard {
        key: String,
        card: String,
        project: String,
        options: Vec<String>,
    },
}

/// What [`FakeGithub::edit_issue`] changes; a field left out stays. Every edit, even an empty
/// one, moves the issue's `updatedAt`, as any change on GitHub does.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct IssueEdit {
    /// The new title.
    pub title: Option<String>,
    /// The new body.
    pub body: Option<String>,
    /// Opens or closes it.
    pub state: Option<IssueState>,
    /// A comment added after the others.
    pub comment: Option<IssueComment>,
}

/// An issue's state, as GraphQL writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum IssueState {
    Open,
    Closed,
}

impl IssueState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Closed => "CLOSED",
        }
    }
}

/// A comment an [`IssueEdit`] adds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IssueComment {
    /// Its author's login, such as `reviewer-a`; a bot's as GraphQL writes it, `dependabot`
    /// (no `[bot]` suffix).
    pub author: String,
    /// Its body.
    pub body: String,
    /// Whether the author is a bot: its `__typename` is `Bot`, else `User`.
    #[serde(default)]
    pub bot: bool,
}

/// A scenario control the fake cannot apply.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScenarioError {
    #[error("an issue key is `owner/name#n`, not {0:?}")]
    BadKey(String),
    #[error("no served fixture holds the issue {0}")]
    NoIssue(String),
    #[error("no served board holds a card of {0}")]
    NoCard(String),
    #[error("no served board has a Status field")]
    NoBoard,
    #[error("the served board's Status has no option {0:?}")]
    NoStatus(String),
    #[error("no served fixture holds the PR {0}")]
    NoPull(String),
    #[error("the PR holds no review thread {0}")]
    NoThread(String),
    #[error("the fake takes no such value: {0:?}")]
    BadValue(String),
    #[error("no served fixture holds the repository {0}")]
    NoRepository(String),
}

/// A request the fake received (the control endpoint's are not kept).
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedRequest {
    pub method: String,
    /// The path without the query string.
    pub path: String,
    /// The query parameters, decoded, in order.
    pub query: Vec<(String, String)>,
    /// The headers, names in lower case, in order.
    pub headers: Vec<(String, String)>,
    /// The body when it is JSON.
    pub body: Option<Value>,
}

impl RecordedRequest {
    /// The first header of that name (any case).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The first query parameter of that name, decoded.
    #[must_use]
    pub fn query_param(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A read of a running fake's requests ([`FakeGithub::recorder`]).
#[derive(Clone)]
pub struct Recorder(Arc<Mutex<FakeState>>);

impl Recorder {
    /// Every request received so far, in order, except the control endpoint's.
    #[must_use]
    pub fn requests(&self) -> Vec<RecordedRequest> {
        lock(&self.0).requests.clone()
    }
}

/// The running fake. It stops when dropped.
pub struct FakeGithub {
    url: String,
    state: Arc<Mutex<FakeState>>,
    shutdown: Option<oneshot::Sender<()>>,
    server: Option<JoinHandle<()>>,
}

impl FakeGithub {
    /// Starts an empty fake on `127.0.0.1` and a free port; serve fixtures into it.
    ///
    /// # Errors
    ///
    /// When the port cannot be bound or the server thread cannot start.
    pub fn start() -> std::io::Result<Self> {
        Self::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
    }

    /// Starts an empty fake on that address.
    ///
    /// # Errors
    ///
    /// When the address cannot be bound or the server thread cannot start.
    pub fn bind(address: SocketAddr) -> std::io::Result<Self> {
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}", listener.local_addr()?);
        // Its own runtime on its own thread, so a sync test and a `#[tokio::test]` start it alike.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()?;
        let state = Arc::new(Mutex::new(FakeState::new(now_secs())));
        let app = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&state));
        let (shutdown, stopped) = oneshot::channel::<()>();
        let server = std::thread::Builder::new()
            .name("fake-github".to_owned())
            .spawn(move || {
                runtime.block_on(async move {
                    let listener = match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => listener,
                        Err(error) => {
                            eprintln!("fake-github: cannot listen: {error}");
                            return;
                        }
                    };
                    // Dropping the runtime after this returns ends every open connection, so
                    // a client's keep-alive cannot hold the fake's drop.
                    tokio::select! {
                        result = axum::serve(listener, app).into_future() => {
                            if let Err(error) = result {
                                eprintln!("fake-github: {error}");
                            }
                        }
                        _ = stopped => {}
                    }
                });
            })?;
        Ok(Self {
            url,
            state,
            shutdown: Some(shutdown),
            server: Some(server),
        })
    }

    /// The base URL, `http://127.0.0.1:<port>`: REST paths hang off it, GraphQL is `/graphql`.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Serves one file of `fixtures/github/`.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is not a served fixture.
    pub fn serve_fixture(&self, name: &str) -> Result<(), FixtureError> {
        self.serve_file(&fixtures_dir().join(name))
    }

    /// Serves a fixture file from anywhere.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is not a served fixture.
    pub fn serve_file(&self, path: &Path) -> Result<(), FixtureError> {
        let (route, responses) = served(path, read_json(path)?)?;
        self.lock().serve(route, path, responses);
        Ok(())
    }

    /// Serves every `*.json` fixture in the folder and returns the files it skipped: those that
    /// are not envelopes. A `gh` listing (`*.gh.json`) is none by design: it is left out unread,
    /// and not returned.
    ///
    /// # Errors
    ///
    /// When the folder or a file cannot be read, or an envelope is malformed.
    pub fn serve_dir(&self, dir: &Path) -> Result<Vec<PathBuf>, FixtureError> {
        let read_error = |source| FixtureError::Read {
            path: dir.to_owned(),
            source,
        };
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).map_err(read_error)? {
            let path = entry.map_err(read_error)?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.ends_with(".json") && !name.ends_with(".gh.json") {
                files.push(path);
            }
        }
        files.sort();
        let mut skipped = Vec::new();
        for path in files {
            match served(&path, read_json(&path)?) {
                Ok((route, responses)) => self.lock().serve(route, &path, responses),
                Err(FixtureError::NotServed { path }) => skipped.push(path),
                Err(error) => return Err(error),
            }
        }
        Ok(skipped)
    }

    /// Applies a scenario control.
    ///
    /// # Errors
    ///
    /// When a [`Scenario::EditIssue`] names no issue a served fixture holds, or a malformed key.
    pub fn scenario(&self, scenario: Scenario) -> Result<(), ScenarioError> {
        self.lock().apply(scenario)
    }

    /// Edits the issue `key` (`acme/demo#101`) in every served answer that holds it: the
    /// `ReadRatingFacts` issue, the `ReadIssues` alias, a project item's content, an epic's
    /// node, a blocker or a parent. An object is the issue when its `url` is the issue's, or
    /// when its `number` and `repository.nameWithOwner` are; only the keys it already has
    /// change (a blocker has a `state` but no `title`), and the comment is added where the
    /// object has `comments`. `updatedAt` moves to now, and always past the last edit's.
    ///
    /// # Errors
    ///
    /// When the key is no `owner/name#n`, or no served fixture holds that issue.
    pub fn edit_issue(&self, key: &str, edit: IssueEdit) -> Result<(), ScenarioError> {
        self.scenario(Scenario::EditIssue {
            key: key.to_owned(),
            edit,
        })
    }

    /// Moves a budget's reset to `at`, Unix seconds: every answer of that resource carries it
    /// in `x-ratelimit-reset` (and GraphQL's `rateLimit.resetAt`). The budget still does not
    /// refill when it passes.
    ///
    /// # Errors
    ///
    /// None today; it returns as every scenario control does.
    pub fn set_reset(&self, resource: Resource, at: u64) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetReset { resource, at })
    }

    /// Puts a card of the issue `key` (`acme/demo#21`) on another board: the project `project`,
    /// whose Status field has the options `options`. `IssueCards` lists it after the served
    /// boards' cards; no board read serves it (Ruling R25-b: an issue on two boards).
    ///
    /// # Errors
    ///
    /// When the key is no `owner/name#n`.
    pub fn add_card(
        &self,
        key: &str,
        card: &str,
        project: &str,
        options: &[&str],
    ) -> Result<(), ScenarioError> {
        self.scenario(Scenario::AddCard {
            key: key.to_owned(),
            card: card.to_owned(),
            project: project.to_owned(),
            options: options.iter().map(|option| (*option).to_owned()).collect(),
        })
    }

    /// Sets the Status of the card of the issue `key` (`acme/demo#15`) to the option named
    /// `status` (`On Hold`), in every served `ProjectItems` page, as someone moving the card on
    /// the board would: the next read sees it. Not a mutation: [`FakeGithub::mutations`] stays.
    ///
    /// # Errors
    ///
    /// When the key is no `owner/name#n`, no board is served or the one holding the card has
    /// no Status field, no served board holds a card of that issue, or that board's Status
    /// has no option of that name.
    pub fn set_status(&self, key: &str, status: &str) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetStatus {
            key: key.to_owned(),
            status: status.to_owned(),
        })
    }

    /// A push to the PR `repo#number`: `headRefOid` becomes `oid`, the head commit's
    /// `committedDate` and the PR's `updatedAt` move to now. The reviews keep the oid they
    /// reviewed, so an approval of the old head is an approval of an older head.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR.
    pub fn push_head(&self, repo: &str, number: u32, oid: &str) -> Result<(), ScenarioError> {
        self.scenario(Scenario::PushHead {
            repo: repo.to_owned(),
            number,
            oid: oid.to_owned(),
        })
    }

    /// `login`'s review in `state` (`APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`, `DISMISSED`) on
    /// the PR's head, now: it replaces `login`'s latest review and answers `login`'s review
    /// request, and the PR's `updatedAt` moves. The author is the actor of that login the PR
    /// data already holds (a bot stays a bot), else a `User` `U_<login>`.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR, or for another state.
    pub fn add_review(
        &self,
        repo: &str,
        number: u32,
        login: &str,
        state: &str,
    ) -> Result<(), ScenarioError> {
        self.scenario(Scenario::AddReview {
            repo: repo.to_owned(),
            number,
            login: login.to_owned(),
            state: state.to_owned(),
        })
    }

    /// A new unresolved review thread opened by `login` now; its id.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR.
    pub fn add_thread(
        &self,
        repo: &str,
        number: u32,
        login: &str,
    ) -> Result<String, ScenarioError> {
        self.lock().add_thread(repo, number, login)
    }

    /// `login`'s reply on the thread `id`: its last comment, now; the PR's `updatedAt` moves.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR, or the PR has no such thread.
    pub fn reply_thread(
        &self,
        repo: &str,
        number: u32,
        id: &str,
        login: &str,
    ) -> Result<(), ScenarioError> {
        self.scenario(Scenario::ReplyThread {
            repo: repo.to_owned(),
            number,
            id: id.to_owned(),
            login: login.to_owned(),
        })
    }

    /// The log of the GitHub Actions job `job` of `repo`: `GET
    /// /repos/<o>/<r>/actions/jobs/<job>/logs` answers a `302` to the fake's own
    /// `/_fake/job-logs/<o>/<r>/<job>`, which answers the text (fact F11: GitHub redirects to
    /// the log's storage). A job with no log set answers GitHub's `404`.
    ///
    /// # Errors
    ///
    /// None today; a control's `Result` as the others.
    pub fn set_job_log(&self, repo: &str, job: u64, log: &str) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetJobLog {
            repo: repo.to_owned(),
            job,
            log: log.to_owned(),
        })
    }

    /// The head commit's `statusCheckRollup` (`{state, contexts}`, or `null`); the PR's
    /// `updatedAt` stays, as a check run does not move it.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR.
    pub fn set_checks(&self, repo: &str, number: u32, rollup: Value) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetChecks {
            repo: repo.to_owned(),
            number,
            rollup,
        })
    }

    /// `mergeable` (`MERGEABLE`, `CONFLICTING`, `UNKNOWN`) and the `mergeStateStatus` it goes
    /// with (`CLEAN`, `DIRTY`, `UNKNOWN`).
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR, or for another value.
    pub fn set_mergeable(&self, repo: &str, number: u32, value: &str) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetMergeable {
            repo: repo.to_owned(),
            number,
            value: value.to_owned(),
        })
    }

    /// Closes the PR without a merge (`CLOSED`, no `mergedAt`); no issue closes.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR.
    pub fn close_pr(&self, repo: &str, number: u32) -> Result<(), ScenarioError> {
        self.scenario(Scenario::ClosePr {
            repo: repo.to_owned(),
            number,
        })
    }

    /// Merges the PR on GitHub, as a person does there (`MERGED`, `mergedAt` now, each issue it
    /// closes closed), with no mutation recorded: the app did not write it (user-flow P4, R3:
    /// a PR merged on GitHub while Merge is switched off).
    ///
    /// # Errors
    ///
    /// When no served fixture holds the PR.
    pub fn merge_pr(&self, repo: &str, number: u32) -> Result<(), ScenarioError> {
        self.scenario(Scenario::MergePr {
            repo: repo.to_owned(),
            number,
        })
    }

    /// Puts the branch `branch` of `repo` at `oid`, its commit made at `committed_date` (an
    /// ISO 8601 time): `RefOf` reads it, `DeleteRef` deletes it (user-flow P2 Task 9). A PR's
    /// head is a branch too, at its `headRefOid`, until it is deleted.
    ///
    /// # Errors
    ///
    /// When no served fixture holds the repository.
    pub fn set_branch(
        &self,
        repo: &str,
        branch: &str,
        oid: &str,
        committed_date: &str,
    ) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetBranch {
            repo: repo.to_owned(),
            branch: branch.to_owned(),
            oid: oid.to_owned(),
            committed_date: committed_date.to_owned(),
        })
    }

    /// Sets `repo`'s `deleteBranchOnMerge` (off until set).
    ///
    /// # Errors
    ///
    /// When no served fixture holds the repository.
    pub fn set_delete_branch_on_merge(&self, repo: &str, on: bool) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetDeleteBranchOnMerge {
            repo: repo.to_owned(),
            on,
        })
    }

    /// Sets the viewer's repositories `ViewerRepositories` lists (user-flow P5, C10), in
    /// GitHub's order: each node `{nameWithOwner, viewerPermission, isPrivate, isArchived}`.
    ///
    /// # Errors
    ///
    /// Never; a control's `Result` as the others'.
    pub fn set_viewer_repositories(&self, repositories: Vec<Value>) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetViewerRepositories { repositories })
    }

    /// Sets the viewer's permission on `repo` (`None`: none), what `RepoCheck` and
    /// `ViewerRepositories` answer for it; a repository no fixture serves resolves from then on.
    ///
    /// # Errors
    ///
    /// Never; a control's `Result` as the others'.
    pub fn set_permission(
        &self,
        repo: &str,
        permission: Option<&str>,
    ) -> Result<(), ScenarioError> {
        self.scenario(Scenario::SetPermission {
            repo: repo.to_owned(),
            permission: permission.map(str::to_owned),
        })
    }

    /// Sets a budget's `remaining`; at 0 the next call of that resource answers the primary limit.
    pub fn set_remaining(&self, resource: Resource, remaining: u32) {
        self.lock().set_remaining(resource, remaining);
    }

    /// The next request (REST or GraphQL) answers a secondary limit, `403`, once.
    pub fn next_secondary_limit(&self, retry_after: Option<u64>) {
        self.lock().next_secondary_limit(None, retry_after);
    }

    /// As [`FakeGithub::next_secondary_limit`], with another status: GitHub also answers a
    /// secondary limit with `429`.
    pub fn next_secondary_limit_with_status(&self, status: u16, retry_after: Option<u64>) {
        self.lock().next_secondary_limit(Some(status), retry_after);
    }

    /// The next request of the GraphQL `operation` answers a secondary limit, `403`, once,
    /// with `retry-after` when given; requests of other operations go through before it.
    pub fn next_secondary_limit_on(&self, operation: &str, retry_after: Option<u64>) {
        self.lock()
            .next_secondary_limit_on(operation.to_owned(), retry_after);
    }

    /// The next request of the GraphQL `operation` answers this status and raw body, once;
    /// requests of other operations go through before it.
    pub fn next_status_on(&self, operation: &str, status: u16, body: impl Into<String>) {
        self.lock()
            .next_status_on(operation.to_owned(), status, body.into());
    }

    /// The next request of the GraphQL `operation` is applied as usual (a mutation is
    /// recorded) and its answer lost: GitHub's HTML `502` comes back in its place, once.
    pub fn lose_next_answer_on(&self, operation: &str) {
        self.lock().lose_next_answer_on(operation.to_owned());
    }

    /// The next request of the GraphQL `operation` whose `number` variable is `number` is
    /// answered only after `delay` (a slow read); other requests are answered meanwhile.
    pub fn delay_next_on(&self, operation: &str, number: u64, delay: std::time::Duration) {
        self.lock()
            .delay_next_on(operation.to_owned(), number, delay);
    }

    /// Every request of this GraphQL operation answers this status and raw body, until
    /// [`Self::stop_failing_on`]: an outage of that read.
    pub fn fail_on(&self, operation: &str, status: u16, body: impl Into<String>) {
        self.lock()
            .fail_on(operation.to_owned(), status, body.into());
    }

    /// Ends [`Self::fail_on`] of this operation.
    pub fn stop_failing_on(&self, operation: &str) {
        self.lock().stop_failing_on(operation);
    }

    /// The next request answers this status and raw body, once (an HTML `502`, an empty `200`).
    pub fn next_status(&self, status: u16, body: impl Into<String>) {
        self.lock().next_status(status, body.into());
    }

    /// The `etag` a `GET` of that path (and query, if given) is answered with.
    #[must_use]
    pub fn etag_for(&self, target: &str) -> Option<String> {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let state = self.lock();
        state
            .rest_body(&Route::rest(&Method::GET, path), &decode_query(query))
            .map(|body| etag_of(&body.to_string()))
    }

    /// The bodies of the mutations GitHub applied, in order: one refused for an id that does
    /// not resolve is not among them.
    #[must_use]
    pub fn mutations(&self) -> Vec<Value> {
        self.lock().mutations.clone()
    }

    /// Every request received, in order, except the control endpoint's.
    #[must_use]
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.lock().requests.clone()
    }

    /// A handle that reads the requests received while the fake runs, for a test that holds
    /// the engine but not the fake.
    #[must_use]
    pub fn recorder(&self) -> Recorder {
        Recorder(Arc::clone(&self.state))
    }

    fn lock(&self) -> MutexGuard<'_, FakeState> {
        lock(&self.state)
    }
}

impl Drop for FakeGithub {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            // The server may have stopped already; then there is nobody to tell.
            let _ = shutdown.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

type Shared = Arc<Mutex<FakeState>>;

/// The request's body, or `None` past [`BODY_LIMIT`] (or when it did not read). A body over the
/// cap is still read to its end and kept nowhere: answering with bytes left unread makes the
/// close a reset, and on Windows a reset drops the `413` the client has not read yet.
async fn read_body(mut body: axum::body::Body) -> Option<axum::body::Bytes> {
    use axum::body::HttpBody;
    let mut kept = Vec::new();
    let mut over = false;
    while let Some(frame) =
        std::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx)).await
    {
        let Ok(data) = frame.ok()?.into_data() else {
            continue;
        };
        if over || kept.len() + data.len() > BODY_LIMIT {
            over = true;
            kept.clear();
        } else {
            kept.extend_from_slice(&data);
        }
    }
    (!over).then(|| kept.into())
}

fn lock(state: &Mutex<FakeState>) -> MutexGuard<'_, FakeState> {
    // A test that panicked while holding the lock must not hide the next test's answers.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn handle(State(state): State<Shared>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let Some(body) = read_body(body).await else {
        return lock(&state).too_large(parts.uri.path()).into_response();
    };
    let incoming = Incoming::new(&parts, body);
    let delay = lock(&state).delay_of(&incoming);
    if let Some(delay) = delay {
        // On the blocking pool: the other requests are answered while this one waits.
        let _ = tokio::task::spawn_blocking(move || std::thread::sleep(delay)).await;
    }
    let answer = lock(&state).answer(&incoming);
    answer.into_response()
}
