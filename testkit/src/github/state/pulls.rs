//! The fake's pull requests (Plan 3A Task 4): the `PrFacts` fixtures hold one node per PR,
//! and every PR read and write works on them, so a control, a merge or a resolve shows in the
//! next read of any PR route.
//!
//! - `PrFacts` answers the node with its `reviewDecision` computed, never served as written:
//!   `CHANGES_REQUESTED` when any latest review requests changes, else `APPROVED` with an
//!   approval of the head, else `REVIEW_REQUIRED`; `null` under the envelope's
//!   `noRequiredReviews`.
//! - `ReviewRequests` (the Review desk) is computed from the same nodes: each open PR whose
//!   `reviewRequests` name the fake's viewer, newest first, paged.
//! - `ProbePulls` answers `p<n>` per PR from the same nodes (an unserved one `null` with a
//!   `NOT_FOUND` entry).
//! - `UmbrellaChildren` answers an umbrella's `subIssues` from its `ReadIssues` fixture, each
//!   child's `state`, `blockedBy` and `projectItems` (`{nodes: [{status: {name}}]}`, none
//!   unless the fixture sets them) from its own, and its `closedByPullRequestsReferences` from
//!   the PR nodes whose `closingIssuesReferences` name it.
//! - The writes, each recorded once applied: `MergePullRequest` (refused with GitHub's words,
//!   claim A, on another head), `ResolveReviewThread`, `RequestReviews` and `CloseIssue`.
//! - The engine's publish (user-flow P1 Task 10, facts F4, F12): `RepositoryId` (a served
//!   repository's node id and default branch `main`), `PullRequestOfHead` (the open PRs of a
//!   head), `CreatePullRequest` (a new open PR node served from then on by every PR route, its
//!   number after every number the repository serves, the issues its body closes as
//!   `closingIssuesReferences`; a second for an open head is GitHub's `UNPROCESSABLE` "A pull
//!   request already exists for <owner>:<branch>.", not recorded) and
//!   `RequestReviewsByLogin` (fact F15: each login's actor, a served one or a new `User` or
//!   `Bot`, asked once under `union`).
//! - The remote branch (user-flow P2 Task 9): `RefOf` (the repository's `deleteBranchOnMerge`,
//!   its default branch `main`, one branch: a control's ([`FakeState::set_branch`]), else a
//!   served PR's head, `null` once deleted; and the first open PR based on it) and `DeleteRef`
//!   (recorded once applied).
//! - A fix round's answers (user-flow P1 Task 11, facts F5, F11): `AddPullRequestReviewThreadReply`
//!   (the viewer's comment added to the thread, its last) and a GitHub Actions job's log (`GET
//!   /repos/<o>/<r>/actions/jobs/<id>/logs`: a `302` to the fake's own path, then the text).
//! - A review item's review (the Review desk, Task 10): `AddPullRequestReview`, the viewer's
//!   review put on `latestReviews` at its `commitOID`, as GitHub stores a stale one (Task 2
//!   Step 1). A thread on a line the fake does not know fails the whole review, as GitHub's
//!   "Line could not be resolved" does (Task 2 Step 2): the fake knows a file of the node's
//!   `files` from line 1 to its `additions`.

use serde_json::{Map, Value, json};

use super::{
    Answer, FakeState, IssueEdit, Route, ScenarioError, iso8601, not_found_at, now_secs,
    repo_of_variables,
};
use crate::github::IssueState;

/// The review search (the Review desk): the open PRs that ask the viewer's review.
pub(super) const REVIEW_REQUESTS_OPERATION: &str = "ReviewRequests";
/// The facts read of one PR, whose fixtures hold every fake PR.
pub(super) const PR_FACTS_OPERATION: &str = "PrFacts";
/// A review item's PR as the change facts read and the quick read read it (the Review desk):
/// the same node as [`PR_FACTS_OPERATION`].
pub(super) const REVIEW_PR_INPUT_OPERATION: &str = "ReviewPrInput";
/// The PR lines of the probe, by alias.
pub(super) const PROBE_PULLS_OPERATION: &str = "ProbePulls";
/// An umbrella's sub-issues and the PRs that closed them.
pub(super) const UMBRELLA_CHILDREN_OPERATION: &str = "UmbrellaChildren";
/// The merge, bound to the head (`expectedHeadOid`).
pub(super) const MERGE_PULL_REQUEST_OPERATION: &str = "MergePullRequest";
/// A review thread resolved.
pub(super) const RESOLVE_THREAD_OPERATION: &str = "ResolveReviewThread";
/// Reviewers (people and bots) asked to review.
pub(super) const REQUEST_REVIEWS_OPERATION: &str = "RequestReviews";
/// An issue closed as completed.
pub(super) const CLOSE_ISSUE_OPERATION: &str = "CloseIssue";
/// A repository's node id and default branch.
pub(super) const REPOSITORY_ID_OPERATION: &str = "RepositoryId";
/// The open PRs of a head branch.
pub(super) const PULL_REQUEST_OF_HEAD_OPERATION: &str = "PullRequestOfHead";
/// A new PR.
pub(super) const CREATE_PULL_REQUEST_OPERATION: &str = "CreatePullRequest";
/// Reviewers (people and bots) asked by their logins.
pub(super) const REQUEST_REVIEWS_BY_LOGIN_OPERATION: &str = "RequestReviewsByLogin";
/// A reply on a review thread (user-flow P1 Task 11).
pub(super) const ADD_THREAD_REPLY_OPERATION: &str = "AddPullRequestReviewThreadReply";
/// A repository's `deleteBranchOnMerge` and one branch (user-flow P2 Task 9).
pub(super) const REF_OF_OPERATION: &str = "RefOf";
/// A branch deleted (user-flow P2 Task 9).
pub(super) const DELETE_REF_OPERATION: &str = "DeleteRef";
/// A PR's title and body edited (issue #32).
pub(super) const UPDATE_PULL_REQUEST_OPERATION: &str = "UpdatePullRequest";
/// A PR closed without a merge (issue #152: the first half of a start of CI).
pub(super) const CLOSE_PULL_REQUEST_OPERATION: &str = "ClosePullRequest";
/// A closed PR reopened (issue #152: the second half of a start of CI).
pub(super) const REOPEN_PULL_REQUEST_OPERATION: &str = "ReopenPullRequest";
/// An issue or a PR added to a project (issue #32).
pub(super) const ADD_PROJECT_ITEM_OPERATION: &str = "AddProjectItem";
/// A review of a PR sent (the Review desk, Task 10).
pub(super) const ADD_PULL_REQUEST_REVIEW_OPERATION: &str = "AddPullRequestReview";

/// GitHub's words for a review thread on a line outside the diff (Task 2 Step 2).
const LINE_NOT_RESOLVED: &str = "Line could not be resolved";

/// GitHub's words for an approval of one's own PR (Task 2 Step 1, measured).
const OWN_APPROVAL: &str = "Review Can not approve your own pull request";

/// Fills a `ReadRatingFacts` answer `body` with the repository facts the rating read asks
/// beside the issue (Ruling R44): `repository.defaultBranchRef` ([`DEFAULT_BRANCH`]) and each
/// linked PR's `headRepository`, the issue's own repository. A value the fixture gives stands:
/// a fork's `{nameWithOwner}`, or `null` for a fork that is gone.
pub(super) fn with_repository_facts(body: &mut Value, variables: &Map<String, Value>) {
    let Some(repo) = repo_of_variables(variables) else {
        return;
    };
    let Some(repository) = body
        .pointer_mut("/data/repository")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    repository
        .entry("defaultBranchRef")
        .or_insert_with(|| json!({ "name": DEFAULT_BRANCH }));
    let linked = repository
        .get_mut("issue")
        .and_then(|issue| issue.pointer_mut("/closedByPullRequestsReferences/nodes"))
        .and_then(Value::as_array_mut);
    for pr in linked
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        pr.entry("headRepository")
            .or_insert_with(|| json!({ "nameWithOwner": repo }));
    }
}

/// A branch's head as `RefOf` answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::github) struct RefHead {
    /// The commit's oid.
    oid: String,
    /// When the commit was made (ISO 8601).
    committed_date: String,
}

/// Where the fake serves a job's log after its redirect.
const JOB_LOGS_PATH: &str = "/_fake/job-logs/";

/// The default branch of every served repository.
const DEFAULT_BRANCH: &str = "main";

/// The words before `#<n>` that make a PR body close issue `n` on its merge, as GitHub reads
/// them (any case).
const CLOSING_KEYWORDS: [&str; 9] = [
    "close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves", "resolved",
];

/// GitHub's words for a merge whose `expectedHeadOid` is not the head (claim A).
const HEAD_MODIFIED: &str = "Head branch was modified. Review and try the merge again.";
/// GitHub's words for a merge of a PR that cannot merge.
const NOT_MERGEABLE: &str = "Pull Request is not mergeable";

/// The review states a review control takes.
const REVIEW_STATES: [&str; 4] = ["APPROVED", "CHANGES_REQUESTED", "COMMENTED", "DISMISSED"];

impl FakeState {
    /// The served `PrFacts` responses.
    fn pull_pages(&self) -> impl Iterator<Item = &super::Served> {
        self.routes
            .get(&Route::Graphql(PR_FACTS_OPERATION.to_owned()))
            .into_iter()
            .flatten()
    }

    /// The served response of `repo#number`.
    fn pull_page(&self, repo: &str, number: u64) -> Option<&super::Served> {
        self.pull_pages()
            .find(|served| is_pull(served, repo, number))
    }

    /// The node of `repo#number`, to change.
    fn pull_mut(&mut self, repo: &str, number: u64) -> Option<&mut Map<String, Value>> {
        self.routes
            .get_mut(&Route::Graphql(PR_FACTS_OPERATION.to_owned()))?
            .iter_mut()
            .find(|served| is_pull(served, repo, number))?
            .canned
            .body
            .pointer_mut("/data/repository/pullRequest")?
            .as_object_mut()
    }

    /// As [`FakeState::pull_mut`], or `NoPull`.
    fn pull_or_refused(
        &mut self,
        repo: &str,
        number: u32,
    ) -> Result<&mut Map<String, Value>, ScenarioError> {
        self.pull_mut(repo, u64::from(number))
            .ok_or_else(|| ScenarioError::NoPull(format!("{repo}#{number}")))
    }

    /// The `owner/name` and number of the PR whose node id is `id`.
    fn pull_of_id(&self, id: &str) -> Option<(String, u64)> {
        self.pull_pages().find_map(|served| {
            let node = node_of(served)?;
            (node.get("id").and_then(Value::as_str) == Some(id))
                .then(|| repo_of_variables(&served.canned.variables))
                .flatten()
                .zip(node.get("number").and_then(Value::as_u64))
        })
    }

    /// The node of `repo#number` as GitHub answers it: its `reviewDecision` computed.
    fn answered_pull(&self, repo: &str, number: u64) -> Option<Value> {
        let served = self.pull_page(repo, number)?;
        let mut node = node_of(served)?.clone();
        let decision = if served.canned.no_required_reviews {
            Value::Null
        } else {
            json!(review_decision(&node))
        };
        node.insert("reviewDecision".to_owned(), decision);
        Some(Value::Object(node))
    }

    /// A stamp after every earlier one, as `updatedAt` moves.
    fn stamp(&mut self) -> String {
        let stamp = now_secs().max(self.last_edit + 1);
        self.last_edit = stamp;
        iso8601(stamp)
    }

    /// The actor of `login` in the served PR data (a bot stays a bot), else a new `User`.
    fn actor(&self, login: &str) -> Value {
        self.pull_pages()
            .find_map(|served| {
                find_actor(&served.canned.body, &|actor| {
                    actor.get("login").and_then(Value::as_str) == Some(login)
                })
            })
            .unwrap_or_else(|| {
                json!({ "login": login, "__typename": "User", "id": format!("U_{}", login.replace('-', "_")) })
            })
    }

    /// The actor whose node id is `id` in the served PR data.
    fn actor_of_id(&self, id: &str) -> Option<Value> {
        self.pull_pages().find_map(|served| {
            find_actor(&served.canned.body, &|actor| {
                actor.get("id").and_then(Value::as_str) == Some(id)
            })
        })
    }

    /// The answer to one of the publish's reads (`RepositoryId`, `PullRequestOfHead`, `RefOf`).
    pub(super) fn publish_read(&self, operation: &str, variables: &Map<String, Value>) -> Value {
        match operation {
            REPOSITORY_ID_OPERATION => self.repository_id(variables),
            REF_OF_OPERATION => self.ref_of(variables),
            _ => self.pull_request_of_head(variables),
        }
    }

    /// The branch `branch` of `repo`: a control's or a `DeleteRef`'s word on it, else the head
    /// of the newest served PR of `repo` from that branch in `repo` itself.
    fn branch_head(&self, repo: &str, branch: &str) -> Option<RefHead> {
        if let Some(known) = self.refs.get(&(repo.to_owned(), branch.to_owned())) {
            return known.clone();
        }
        self.pull_pages()
            .filter(|served| repo_of_variables(&served.canned.variables).as_deref() == Some(repo))
            .filter_map(node_of)
            .filter(|node| node.get("headRefName").and_then(Value::as_str) == Some(branch))
            .filter(|node| {
                node.get("headRepository")
                    .and_then(|head| head.get("nameWithOwner"))
                    .and_then(Value::as_str)
                    == Some(repo)
            })
            .max_by_key(|node| node.get("number").and_then(Value::as_u64))
            .and_then(|node| {
                let oid = node.get("headRefOid")?.as_str()?.to_owned();
                let committed_date = node
                    .get("commits")
                    .and_then(|commits| commits.pointer("/nodes/0/commit/committedDate"))
                    .or_else(|| node.get("updatedAt"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                Some(RefHead {
                    oid,
                    committed_date,
                })
            })
    }

    /// `RefOf`: `repo`'s `deleteBranchOnMerge`, its default branch, its branch `qualifiedName`
    /// (`refs/heads/<branch>`, `null` when it has none) and the first open PR whose base is that
    /// branch.
    fn ref_of(&self, variables: &Map<String, Value>) -> Value {
        let Some(repo) =
            repo_of_variables(variables).filter(|repo| self.served_repos().contains(repo))
        else {
            return super::repo_not_found(variables);
        };
        let branch = text(variables, "qualifiedName")
            .strip_prefix("refs/heads/")
            .unwrap_or_default();
        let found = self.branch_head(&repo, branch).map(|head| {
            json!({
                "id": ref_node_id(&repo, branch),
                "target": { "oid": head.oid, "committedDate": head.committed_date },
            })
        });
        let based: Vec<Value> = self
            .pull_pages()
            .filter(|served| repo_of_variables(&served.canned.variables).as_deref() == Some(&repo))
            .filter_map(node_of)
            .filter(|node| node.get("baseRefName").and_then(Value::as_str) == Some(branch))
            .filter(|node| node.get("state").and_then(Value::as_str) == Some("OPEN"))
            .take(1)
            .map(|node| json!({ "number": node.get("number") }))
            .collect();
        json!({ "data": { "repository": {
            "deleteBranchOnMerge": self.delete_on_merge.contains(&repo),
            "defaultBranchRef": { "name": DEFAULT_BRANCH },
            "ref": found,
            "pullRequests": { "nodes": based },
        } } })
    }

    /// `deleteRef`: the branch whose node id is `refId` deleted; a `NOT_FOUND` error when no
    /// branch has it.
    pub(super) fn delete_ref(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let id = text(variables, "refId").to_owned();
        let pulled = self.pull_pages().filter_map(|served| {
            let repo = repo_of_variables(&served.canned.variables)?;
            let branch = node_of(served)?.get("headRefName")?.as_str()?.to_owned();
            Some((repo, branch))
        });
        let named: Vec<(String, String)> = self.refs.keys().cloned().chain(pulled).collect();
        let Some((repo, branch)) = named
            .into_iter()
            .find(|(repo, branch)| ref_node_id(repo, branch) == id)
            .filter(|(repo, branch)| self.branch_head(repo, branch).is_some())
        else {
            return Err(not_found_at("deleteRef", &id));
        };
        self.refs.insert((repo, branch), None);
        Ok(json!({ "data": { "deleteRef": { "clientMutationId": null } } }))
    }

    /// Puts `repo`'s branch `branch` at `oid` (the `setBranch` control).
    pub(super) fn set_branch(
        &mut self,
        repo: String,
        branch: String,
        oid: String,
        committed_date: String,
    ) -> Result<(), ScenarioError> {
        if !self.served_repos().contains(&repo) {
            return Err(ScenarioError::NoRepository(repo));
        }
        self.refs.insert(
            (repo, branch),
            Some(RefHead {
                oid,
                committed_date,
            }),
        );
        Ok(())
    }

    /// Sets `repo`'s `deleteBranchOnMerge` (the `setDeleteBranchOnMerge` control).
    pub(super) fn set_delete_branch_on_merge(
        &mut self,
        repo: String,
        on: bool,
    ) -> Result<(), ScenarioError> {
        if !self.served_repos().contains(&repo) {
            return Err(ScenarioError::NoRepository(repo));
        }
        if on {
            self.delete_on_merge.insert(repo);
        } else {
            self.delete_on_merge.remove(&repo);
        }
        Ok(())
    }

    /// `RepositoryId`: a served repository's node id and its default branch; any other
    /// `repository: null` with a `NOT_FOUND` entry.
    fn repository_id(&self, variables: &Map<String, Value>) -> Value {
        match repo_of_variables(variables).filter(|repo| self.served_repos().contains(repo)) {
            Some(repo) => json!({ "data": { "repository": {
                "id": super::repo_node_id(&repo),
                "defaultBranchRef": { "name": DEFAULT_BRANCH },
            } } }),
            None => super::repo_not_found(variables),
        }
    }

    /// `PullRequestOfHead`: the open PRs of `repo` whose head branch is `head`.
    fn pull_request_of_head(&self, variables: &Map<String, Value>) -> Value {
        let Some(repo) = repo_of_variables(variables) else {
            return super::repo_not_found(variables);
        };
        let head = text(variables, "head");
        let nodes: Vec<Value> = self
            .pull_pages()
            .filter(|served| repo_of_variables(&served.canned.variables).as_deref() == Some(&repo))
            .filter_map(node_of)
            .filter(|node| node.get("headRefName").and_then(Value::as_str) == Some(head))
            .filter(|node| node.get("state").and_then(Value::as_str) == Some("OPEN"))
            .map(|node| {
                json!({
                    "id": node.get("id"),
                    "number": node.get("number"),
                    "url": node.get("url"),
                    "headRefOid": node.get("headRefOid"),
                    "isDraft": node.get("isDraft"),
                    "headRepository": node.get("headRepository"),
                })
            })
            .collect();
        json!({ "data": { "repository": { "pullRequests": { "nodes": nodes } } } })
    }

    /// `requestReviewsByLogin` (fact F15): each of `userLogins` and `botLogins` asked once
    /// beside those already asked (`union`; else the list replaced), its actor the served one of
    /// that login, else a new `User` (`U_<login>`, `-` read as `_`) or `Bot` (`BOT_<login>`).
    pub(super) fn request_reviews_by_login(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let id = text(variables, "pullRequestId").to_owned();
        let Some((repo, number)) = self.pull_of_id(&id) else {
            return Err(not_found_at("requestReviewsByLogin", &id));
        };
        let logins = |key: &str| -> Vec<String> {
            variables
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let mut asked: Vec<Value> = logins("userLogins")
            .iter()
            .map(|login| self.actor(login))
            .collect();
        for login in logins("botLogins") {
            let served = self.pull_pages().find_map(|served| {
                find_actor(&served.canned.body, &|actor| {
                    actor.get("login").and_then(Value::as_str) == Some(login.as_str())
                })
            });
            asked.push(served.unwrap_or_else(|| {
                json!({ "login": login, "__typename": "Bot", "id": format!("BOT_{}", login.replace('-', "_")) })
            }));
        }
        let union = variables.get("union").and_then(Value::as_bool) == Some(true);
        let stamp = self.stamp();
        let requests = self
            .pull_mut(&repo, number)
            .and_then(|node| {
                node.insert("updatedAt".to_owned(), json!(stamp));
                node.get_mut("reviewRequests")?
                    .get_mut("nodes")?
                    .as_array_mut()
            })
            .ok_or_else(|| not_found_at("requestReviewsByLogin", &id))?;
        if !union {
            requests.clear();
        }
        for actor in asked {
            let request = json!({ "requestedReviewer": actor });
            let same = |known: &Value| {
                known.pointer("/requestedReviewer/login")
                    == request.pointer("/requestedReviewer/login")
            };
            if !requests.iter().any(same) {
                requests.push(request);
            }
        }
        Ok(json!({ "data": { "requestReviewsByLogin": { "pullRequest": { "id": id } } } }))
    }

    /// `updatePullRequest` (issue #32): the PR's `title` and `body` as sent, its `updatedAt`
    /// moved; a PR id that does not resolve changes nothing.
    pub(super) fn update_pull_request(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let id = text(variables, "pullRequestId");
        let Some((repo, number)) = self.pull_of_id(id) else {
            return Err(not_found_at("updatePullRequest", id));
        };
        let stamp = self.stamp();
        let Some(node) = self.pull_mut(&repo, number) else {
            return Err(not_found_at("updatePullRequest", id));
        };
        for field in ["title", "body"] {
            if let Some(value) = variables.get(field) {
                node.insert(field.to_owned(), value.clone());
            }
        }
        node.insert("updatedAt".to_owned(), json!(stamp));
        Ok(json!({ "data": { "updatePullRequest": { "pullRequest": { "id": id } } } }))
    }

    /// `closePullRequest` and `reopenPullRequest` (issue #152), the mutation `field`: an open PR
    /// `CLOSED` (a closed one `OPEN`), its `updatedAt` moved and its other served copies (the
    /// probe's line) at that state, its reviews and the issues it closes as they were; a PR id
    /// that does not resolve, or a PR not in the state the mutation starts from (a merged one),
    /// changes nothing.
    pub(super) fn set_pull_open(
        &mut self,
        variables: &Map<String, Value>,
        field: &str,
    ) -> Result<Value, Value> {
        let (from, to) = if field == "closePullRequest" {
            ("OPEN", "CLOSED")
        } else {
            ("CLOSED", "OPEN")
        };
        let id = text(variables, "pullRequestId");
        let Some((repo, number)) = self.pull_of_id(id) else {
            return Err(not_found_at(field, id));
        };
        let stamp = self.stamp();
        let Some(node) = self.pull_mut(&repo, number) else {
            return Err(not_found_at(field, id));
        };
        if node.get("state").and_then(Value::as_str) != Some(from) {
            return Err(json!({
                "data": { field: null },
                "errors": [{
                    "type": "UNPROCESSABLE",
                    "path": [field],
                    "message": format!("Pull request is not {from}"),
                }],
            }));
        }
        node.insert("state".to_owned(), json!(to));
        node.insert("updatedAt".to_owned(), json!(stamp));
        let url = node.get("url").cloned().unwrap_or(Value::Null);
        self.set_pull_line_state(&url, to);
        Ok(json!({ "data": { field: { "pullRequest": { "id": id } } } }))
    }

    /// The `state` of each other served copy of the PR at `url` (the probe's line), its issues'
    /// `closedByPullRequestsReferences` left as they are.
    fn set_pull_line_state(&mut self, url: &Value, state: &str) {
        for served in self.routes.values_mut().flatten() {
            super::for_each_object_mut(&mut served.canned.body, &mut |object| {
                if object.get("url") == Some(url)
                    && !object.contains_key("headRefOid")
                    && let Some(slot) = object.get_mut("state")
                {
                    *slot = json!(state);
                }
            });
        }
    }

    /// `addProjectV2ItemById` (issue #32): a PR or an issue the fake serves added to the
    /// project `projectId` (none blank); the item's id is `PVTI_<content id>`, the same for the
    /// same content, as GitHub answers an item already there. Nothing else changes.
    pub(super) fn add_project_item(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let project = text(variables, "projectId");
        let content = text(variables, "contentId");
        if project.is_empty() {
            return Err(not_found_at("addProjectV2ItemById", project));
        }
        if self.pull_of_id(content).is_none() && self.issue_of_id(content).is_none() {
            return Err(not_found_at("addProjectV2ItemById", content));
        }
        // An issue (the engine's issue #37: a split part) gets its card on the project's served
        // pages, so the next scope read lists it.
        if let Some(added) = self.add_issue_card(project, content) {
            return Ok(added);
        }
        Ok(json!({ "data": { "addProjectV2ItemById": {
            "item": { "id": format!("PVTI_{content}") },
        } } }))
    }

    /// `addAssigneesToAssignable` on a PR (issue #32): each login in `logins` added once to the
    /// PR node's `assignees`; none when `id` is no PR the fake serves.
    pub(super) fn assign_pull(&mut self, id: &str, logins: &[&str]) -> Option<Value> {
        let (repo, number) = self.pull_of_id(id)?;
        let node = self.pull_mut(&repo, number)?;
        let assignees = node
            .entry("assignees")
            .or_insert_with(|| json!({ "nodes": [] }));
        if let Some(nodes) = assignees.get_mut("nodes").and_then(Value::as_array_mut) {
            for login in logins {
                if !nodes.iter().any(|node| node["login"] == *login) {
                    nodes.push(json!({ "login": login }));
                }
            }
        }
        Some(json!({ "data": { "addAssigneesToAssignable": {
            "assignable": { "id": id },
        } } }))
    }

    /// `createPullRequest`: a new open PR of the repository `repositoryId` names, served by
    /// every PR route from then on; GitHub's `UNPROCESSABLE` when the head has an open PR.
    pub(super) fn create_pull_request(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let repo_id = text(variables, "repositoryId");
        let Some(repo) = self
            .served_repos()
            .into_iter()
            .find(|repo| super::repo_node_id(repo) == repo_id)
        else {
            return Err(not_found_at("createPullRequest", repo_id));
        };
        let head = text(variables, "headRefName").to_owned();
        let (owner, name) = repo.split_once('/').unwrap_or((repo.as_str(), ""));
        let mut of_head = Map::new();
        of_head.insert("owner".to_owned(), json!(owner));
        of_head.insert("name".to_owned(), json!(name));
        of_head.insert("head".to_owned(), json!(head));
        let open = self.pull_request_of_head(&of_head);
        if open
            .pointer("/data/repository/pullRequests/nodes/0")
            .is_some()
        {
            return Err(json!({
                "data": { "createPullRequest": null },
                "errors": [{
                    "type": "UNPROCESSABLE",
                    "path": ["createPullRequest"],
                    "message": format!("A pull request already exists for {owner}:{head}."),
                }],
            }));
        }
        let number = self.next_number(&repo);
        let stamp = self.stamp();
        let (id, url, oid, draft) = (
            format!("PR_{}_{number}", repo.replace('/', "_")),
            format!("https://github.com/{repo}/pull/{number}"),
            format!("{number:0>40}"),
            variables.get("draft").and_then(Value::as_bool) == Some(true),
        );
        let node = new_pull(&repo, number, &stamp, &head, variables);
        let canned = super::Canned {
            variables: json!({ "owner": owner, "name": name, "number": number })
                .as_object()
                .cloned()
                .unwrap_or_default(),
            query: Map::new(),
            no_required_reviews: false,
            file: None,
            content_type: None,
            bytes: None,
            body: json!({ "data": { "repository": { "pullRequest": node } } }),
        };
        self.routes
            .entry(Route::Graphql(PR_FACTS_OPERATION.to_owned()))
            .or_default()
            .push(super::Served {
                source: std::path::PathBuf::from(format!("<created {repo}#{number}>")),
                canned,
            });
        Ok(json!({ "data": { "createPullRequest": { "pullRequest": {
            "id": id,
            "number": number,
            "url": url,
            "headRefOid": oid,
            "isDraft": draft,
        } } } }))
    }

    /// The number a new issue or PR of `repo` takes: one after every number the fake serves
    /// there, issues and PRs.
    fn next_number(&self, repo: &str) -> u64 {
        let mut highest = 0;
        for served in self.routes.values().flatten() {
            super::each_object(&served.canned.body, &mut |object| {
                if let Some(number) = super::number_in(object, repo) {
                    highest = highest.max(number);
                }
            });
        }
        for served in self.pull_pages() {
            if repo_of_variables(&served.canned.variables).as_deref() == Some(repo)
                && let Some(number) = node_of(served)
                    .and_then(|node| node.get("number"))
                    .and_then(Value::as_u64)
            {
                highest = highest.max(number);
            }
        }
        highest + 1
    }

    /// `PrFacts` and `ReviewPrInput`: the node with its computed `reviewDecision`, the fixture's
    /// cost spent; an unserved PR `null` with a `NOT_FOUND` entry.
    pub(super) fn pr_facts(&mut self, variables: &Map<String, Value>) -> Answer {
        let repo = repo_of_variables(variables).unwrap_or_default();
        let number = variables
            .get("number")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let Some(node) = self.answered_pull(&repo, number) else {
            return self.read(json!({
                "data": { "repository": { "pullRequest": null } },
                "errors": [not_a_pull(&["repository", "pullRequest"], number)],
            }));
        };
        let cost = self
            .pull_page(&repo, number)
            .map_or(1, |served| served.canned.cost());
        let budget = self.budget_mut(crate::github::Resource::Graphql);
        budget.spend(cost);
        let rate_limit = budget.rate_limit(cost);
        Answer::json(
            200,
            &json!({ "data": { "repository": { "pullRequest": node }, "rateLimit": rate_limit } }),
        )
    }

    /// `ProbePulls`: each `p<n>` alias's node.
    pub(super) fn probe_pulls(&self, variables: &Map<String, Value>) -> Value {
        let repo = repo_of_variables(variables).unwrap_or_default();
        let mut aliases = Map::new();
        let mut errors = Vec::new();
        for (alias, number) in variables {
            let Some(number) = alias.strip_prefix('p').and(number.as_u64()) else {
                continue;
            };
            let node = self.answered_pull(&repo, number);
            if node.is_none() {
                errors.push(not_a_pull(&["repository", alias], number));
            }
            aliases.insert(alias.clone(), node.unwrap_or(Value::Null));
        }
        let mut body = json!({ "data": { "repository": aliases } });
        if !errors.is_empty() {
            body["errors"] = Value::Array(errors);
        }
        body
    }

    /// `ReviewRequests`: the review search computed from the served PRs, as `PickIssues` is
    /// from the served issues. A PR is listed while it is open and its `reviewRequests` name the
    /// fake's viewer (a review by the viewer drops the request, as on GitHub); newest
    /// `createdAt` first. The search text is not read. Paged on `first` and `after` (a cursor
    /// is the index of the next node); `issueCount` counts every match; `viewer` is the fake's.
    pub(super) fn review_requests(&self, variables: &Map<String, Value>) -> Value {
        let first = variables
            .get("first")
            .and_then(Value::as_u64)
            .and_then(|first| usize::try_from(first).ok())
            .unwrap_or(100);
        let from = variables
            .get("after")
            .and_then(Value::as_str)
            .and_then(|cursor| cursor.parse::<usize>().ok())
            .unwrap_or(0);
        let mut found: Vec<Value> = self
            .pull_pages()
            .filter_map(|served| {
                let repo = repo_of_variables(&served.canned.variables)?;
                let node = node_of(served)?;
                let asks_the_viewer = node
                    .get("reviewRequests")
                    .and_then(|requests| requests.get("nodes"))
                    .and_then(Value::as_array)
                    .is_some_and(|requests| {
                        requests.iter().any(|request| {
                            request
                                .pointer("/requestedReviewer/login")
                                .and_then(Value::as_str)
                                == Some(super::VIEWER)
                        })
                    });
                let open = node.get("state").and_then(Value::as_str) == Some("OPEN");
                (open && asks_the_viewer).then(|| search_hit(&repo, node))
            })
            .collect();
        found.sort_by(|left, right| {
            let created = |hit: &Value| hit["createdAt"].as_str().unwrap_or("").to_owned();
            created(right).cmp(&created(left))
        });
        let count = found.len();
        let nodes: Vec<Value> = found.into_iter().skip(from).take(first).collect();
        let next = from + nodes.len();
        json!({ "data": {
            "search": {
                "issueCount": count,
                "pageInfo": { "hasNextPage": next < count, "endCursor": next.to_string() },
                "nodes": nodes,
            },
            "viewer": { "login": super::VIEWER },
        } })
    }

    /// `UmbrellaChildren`: the umbrella's sub-issues, each with its state and the PRs that
    /// name it in `closingIssuesReferences`.
    pub(super) fn umbrella_children(&self, variables: &Map<String, Value>) -> Value {
        let repo = repo_of_variables(variables).unwrap_or_default();
        let number = variables
            .get("number")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let Some(umbrella) = self.served_issue(&repo, number) else {
            return json!({
                "data": { "repository": { "issue": null } },
                "errors": [{
                    "type": "NOT_FOUND",
                    "path": ["repository", "issue"],
                    "message": format!("Could not resolve to an Issue with the number of {number}."),
                }],
            });
        };
        let children: Vec<Value> = umbrella
            .get("subIssues")
            .and_then(|sub| sub.get("nodes"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|child| {
                let child_repo = child.pointer("/repository/nameWithOwner")?.as_str()?;
                let child_number = child.get("number")?.as_u64()?;
                let served = self.served_issue(child_repo, child_number);
                let field = |name: &str, empty: Value| {
                    served
                        .as_ref()
                        .and_then(|issue| issue.get(name).cloned())
                        .unwrap_or(empty)
                };
                Some(json!({
                    "number": child_number,
                    "state": field("state", json!("OPEN")),
                    "repository": { "nameWithOwner": child_repo },
                    "closedByPullRequestsReferences": { "nodes": self.closing_pulls(child_repo, child_number) },
                    "blockedBy": field("blockedBy", json!({ "nodes": [] })),
                    "projectItems": field("projectItems", json!({ "nodes": [] })),
                }))
            })
            .collect();
        let has_next_page = umbrella
            .get("subIssues")
            .and_then(|sub| sub.pointer("/pageInfo/hasNextPage"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        json!({ "data": { "repository": { "issue": { "subIssues": {
            "pageInfo": { "hasNextPage": has_next_page },
            "nodes": children,
        } } } } })
    }

    /// The PRs whose `closingIssuesReferences` name `repo#number`: `{number url mergedAt state
    /// isDraft}`.
    fn closing_pulls(&self, repo: &str, number: u64) -> Vec<Value> {
        self.pull_pages()
            .filter_map(node_of)
            .filter(|node| {
                closing_issues(node)
                    .iter()
                    .any(|(issue_repo, issue)| issue_repo == repo && *issue == number)
            })
            .map(|node| {
                json!({
                    "number": node["number"],
                    "url": node["url"],
                    "mergedAt": node["mergedAt"],
                    "state": node["state"],
                    "isDraft": node.get("isDraft").cloned().unwrap_or(json!(false)),
                })
            })
            .collect()
    }

    /// `mergePullRequest`: refused (not recorded) on another head or a PR that cannot merge;
    /// else `MERGED`, and each issue it closes closed.
    pub(super) fn merge_pull_request(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let id = text(variables, "pullRequestId");
        let Some((repo, number)) = self.pull_of_id(id) else {
            return Err(not_found_at("mergePullRequest", id));
        };
        let stamp = self.stamp();
        let Some(node) = self.pull_mut(&repo, number) else {
            return Err(not_found_at("mergePullRequest", id));
        };
        if node.get("state").and_then(Value::as_str) != Some("OPEN")
            || node.get("mergeable").and_then(Value::as_str) == Some("CONFLICTING")
            || node.get("mergeStateStatus").and_then(Value::as_str) == Some("BLOCKED")
            || node.get("isDraft").and_then(Value::as_bool) == Some(true)
        {
            return Err(unprocessable(NOT_MERGEABLE));
        }
        let expected = variables.get("expectedHeadOid").and_then(Value::as_str);
        if expected.is_some_and(|oid| node.get("headRefOid").and_then(Value::as_str) != Some(oid)) {
            return Err(unprocessable(HEAD_MODIFIED));
        }
        node.insert("state".to_owned(), json!("MERGED"));
        node.insert("mergedAt".to_owned(), json!(stamp));
        node.insert("updatedAt".to_owned(), json!(stamp));
        let url = node.get("url").cloned().unwrap_or(Value::Null);
        let closes = closing_issues(node);
        self.set_pull_state(&url, "MERGED");
        for (issue_repo, issue) in closes {
            let edit = IssueEdit {
                state: Some(IssueState::Closed),
                ..IssueEdit::default()
            };
            // An issue no fixture serves has nothing to close here.
            let _ = self.edit_issue(&format!("{issue_repo}#{issue}"), &edit);
        }
        Ok(json!({ "data": { "mergePullRequest": { "pullRequest": {
            "id": id, "state": "MERGED", "mergedAt": stamp,
        } } } }))
    }

    /// Writes `state` on every served object of the PR `url` but its node (a board card's
    /// content, an issue's `closedByPullRequestsReferences`). A `CLOSED` (not merged) PR is
    /// dropped from the issues' `closedByPullRequestsReferences`, which are served under
    /// `includeClosedPrs: false`; a `MERGED` one stays, as on GitHub.
    fn set_pull_state(&mut self, url: &Value, state: &str) {
        for served in self.routes.values_mut().flatten() {
            super::for_each_object_mut(&mut served.canned.body, &mut |object| {
                if state == "CLOSED"
                    && let Some(nodes) = object
                        .get_mut("closedByPullRequestsReferences")
                        .and_then(|references| references.get_mut("nodes"))
                        .and_then(Value::as_array_mut)
                {
                    nodes.retain(|node| node.get("url") != Some(url));
                }
                if object.get("url") == Some(url)
                    && !object.contains_key("headRefOid")
                    && let Some(slot) = object.get_mut("state")
                {
                    *slot = json!(state);
                }
            });
        }
    }

    /// `resolveReviewThread`: the thread `isResolved`, the PR's `updatedAt` moved.
    pub(super) fn resolve_thread(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let id = text(variables, "threadId");
        let pull = self.pull_pages().find_map(|served| {
            let node = node_of(served)?;
            thread_index(node, id)?;
            repo_of_variables(&served.canned.variables).zip(node.get("number")?.as_u64())
        });
        let Some((repo, number)) = pull else {
            return Err(not_found_at("resolveReviewThread", id));
        };
        let stamp = self.stamp();
        let thread = self
            .pull_mut(&repo, number)
            .and_then(|node| {
                node.insert("updatedAt".to_owned(), json!(stamp));
                let at = thread_index(node, id)?;
                node.get_mut("reviewThreads")?
                    .get_mut("nodes")?
                    .as_array_mut()?
                    .get_mut(at)?
                    .as_object_mut()
            })
            .ok_or_else(|| not_found_at("resolveReviewThread", id))?;
        thread.insert("isResolved".to_owned(), json!(true));
        Ok(
            json!({ "data": { "resolveReviewThread": { "thread": { "id": id, "isResolved": true } } } }),
        )
    }

    /// `requestReviews`: each id's actor asked (added once under `union`, else the list
    /// replaced); an id no served actor has refuses the whole call.
    pub(super) fn request_reviews(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let id = text(variables, "pullRequestId");
        let Some((repo, number)) = self.pull_of_id(id) else {
            return Err(not_found_at("requestReviews", id));
        };
        let mut asked = Vec::new();
        for key in ["userIds", "botIds"] {
            let ids = variables
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for reviewer in ids.filter_map(Value::as_str) {
                let Some(actor) = self.actor_of_id(reviewer) else {
                    return Err(not_found_at("requestReviews", reviewer));
                };
                asked.push(json!({ "requestedReviewer": actor }));
            }
        }
        let union = variables.get("union").and_then(Value::as_bool) == Some(true);
        let stamp = self.stamp();
        let requests = self
            .pull_mut(&repo, number)
            .and_then(|node| {
                node.insert("updatedAt".to_owned(), json!(stamp));
                node.get_mut("reviewRequests")?
                    .get_mut("nodes")?
                    .as_array_mut()
            })
            .ok_or_else(|| not_found_at("requestReviews", id))?;
        if !union {
            requests.clear();
        }
        for request in asked {
            let same = |known: &Value| {
                known.pointer("/requestedReviewer/id") == request.pointer("/requestedReviewer/id")
            };
            if !requests.iter().any(same) {
                requests.push(request);
            }
        }
        Ok(json!({ "data": { "requestReviews": { "pullRequest": { "id": id } } } }))
    }

    /// `closeIssue`: the issue closed in every served answer.
    pub(super) fn close_issue(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let id = text(variables, "issueId");
        let Some((repo, number)) = self.issue_of_id(id) else {
            return Err(not_found_at("closeIssue", id));
        };
        let edit = IssueEdit {
            state: Some(IssueState::Closed),
            ..IssueEdit::default()
        };
        self.edit_issue(&format!("{repo}#{number}"), &edit)
            .map_err(|_| not_found_at("closeIssue", id))?;
        Ok(json!({ "data": { "closeIssue": { "issue": { "id": id, "state": "CLOSED" } } } }))
    }

    /// [`super::super::FakeGithub::push_head`]. It leaves `mergeable` and the check rollup
    /// unchanged; real GitHub goes `UNKNOWN` with no rollup right after a push, so a test sets
    /// them explicitly.
    pub(super) fn push_head(
        &mut self,
        repo: &str,
        number: u32,
        oid: &str,
    ) -> Result<(), ScenarioError> {
        let stamp = self.stamp();
        let node = self.pull_or_refused(repo, number)?;
        let former = node
            .get("headRefOid")
            .and_then(Value::as_str)
            .map(str::to_owned);
        node.insert("headRefOid".to_owned(), json!(oid));
        node.insert("updatedAt".to_owned(), json!(stamp));
        if let Some(commit) = node
            .get_mut("commits")
            .and_then(|commits| commits.pointer_mut("/nodes/0/commit"))
            .and_then(Value::as_object_mut)
        {
            commit.insert("committedDate".to_owned(), json!(stamp));
        }
        if let Some(former) = former {
            self.former_heads
                .entry((repo.to_owned(), u64::from(number)))
                .or_default()
                .insert(former);
        }
        Ok(())
    }

    /// [`super::super::FakeGithub::add_review`].
    pub(super) fn add_review(
        &mut self,
        repo: &str,
        number: u32,
        login: &str,
        state: &str,
    ) -> Result<(), ScenarioError> {
        if !REVIEW_STATES.contains(&state) {
            return Err(ScenarioError::BadValue(state.to_owned()));
        }
        self.put_review(repo, number, login, state, None, "")
            .map(|_| ())
    }

    /// `login`'s review `state` with `body` on `repo#number` at `commit` (the head when none):
    /// its `latestReviews` entry and its request dropped. The review's `submittedAt` stamp.
    fn put_review(
        &mut self,
        repo: &str,
        number: u32,
        login: &str,
        state: &str,
        commit: Option<&str>,
        body: &str,
    ) -> Result<String, ScenarioError> {
        let author = self.actor(login);
        let stamp = self.stamp();
        let node = self.pull_or_refused(repo, number)?;
        let head = commit.map_or_else(
            || node.get("headRefOid").cloned().unwrap_or(Value::Null),
            |commit| json!(commit),
        );
        node.insert("updatedAt".to_owned(), json!(stamp));
        let by_login = |entry: &Value, pointer: &str| {
            entry.pointer(pointer).and_then(Value::as_str) == Some(login)
        };
        if let Some(reviews) = node
            .get_mut("latestReviews")
            .and_then(|reviews| reviews.get_mut("nodes"))
            .and_then(Value::as_array_mut)
        {
            // Like `reviewDecision`, only opinionated reviews (APPROVED, CHANGES_REQUESTED,
            // DISMISSED) count: a later COMMENTED leaves the reviewer's opinion standing.
            let keeps_opinion = state == "COMMENTED"
                && reviews.iter().any(|review| {
                    by_login(review, "/author/login")
                        && self::state(review).is_some_and(|prior| prior != "COMMENTED")
                });
            if !keeps_opinion {
                reviews.retain(|review| !by_login(review, "/author/login"));
                reviews.push(json!({
                    "state": state,
                    "submittedAt": stamp,
                    "author": author,
                    "commit": { "oid": head },
                    "body": body,
                }));
            }
        }
        if let Some(requests) = node
            .get_mut("reviewRequests")
            .and_then(|requests| requests.get_mut("nodes"))
            .and_then(Value::as_array_mut)
        {
            requests.retain(|request| !by_login(request, "/requestedReviewer/login"));
        }
        Ok(stamp)
    }

    /// `addPullRequestReview`: the viewer's review put on the PR at `commitOID` (the head when
    /// none) and GitHub's answer. Refused, and not recorded: an id no PR has (`NOT_FOUND`), a
    /// thread on a line the PR's `files` do not hold, an approval of the viewer's own PR (Task 2
    /// Step 1's words), and a `commitOID` that is neither the head nor an earlier head.
    pub(super) fn add_pull_request_review(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        const FIELD: &str = "addPullRequestReview";
        let id = text(variables, "pullRequestId");
        let Some((repo, number)) = self.pull_of_id(id) else {
            return Err(not_found_at(FIELD, id));
        };
        let state = match text(variables, "event") {
            "APPROVE" => "APPROVED",
            "REQUEST_CHANGES" => "CHANGES_REQUESTED",
            "COMMENT" => "COMMENTED",
            other => return Err(unprocessable_at(FIELD, &format!("no event {other}"))),
        };
        let node = self
            .pull_mut(&repo, number)
            .ok_or_else(|| not_found_at(FIELD, id))?;
        let threads = variables
            .get("threads")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !threads.iter().all(|thread| knows_line(node, thread)) {
            return Err(unprocessable_at(FIELD, LINE_NOT_RESOLVED));
        }
        let authored = node
            .get("author")
            .and_then(|author| author.get("login"))
            .and_then(Value::as_str)
            == Some(super::VIEWER);
        if state == "APPROVED" && authored {
            return Err(unprocessable_at(FIELD, OWN_APPROVAL));
        }
        let head = node
            .get("headRefOid")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let commit = variables
            .get("commitOID")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let of_the_pr = |oid: &str| {
            head.as_deref() == Some(oid)
                || self
                    .former_heads
                    .get(&(repo.clone(), number))
                    .is_some_and(|heads| heads.contains(oid))
        };
        if commit.as_deref().is_some_and(|oid| !of_the_pr(oid)) {
            // GitHub's words for a commit outside the PR were not measured: the type is what
            // the engine reads.
            return Err(unprocessable_at(
                FIELD,
                "the commit is not a commit of the PR",
            ));
        }
        let number = u32::try_from(number).map_err(|_| not_found_at(FIELD, id))?;
        let stamp = self
            .put_review(
                &repo,
                number,
                super::VIEWER,
                state,
                commit.as_deref(),
                text(variables, "body"),
            )
            .map_err(|_| not_found_at(FIELD, id))?;
        let oid = commit.map_or_else(
            || {
                self.pull_mut(&repo, u64::from(number))
                    .and_then(|node| node.get("headRefOid").cloned())
                    .unwrap_or(Value::Null)
            },
            Value::String,
        );
        Ok(json!({ "data": { FIELD: { "pullRequestReview": {
            "state": state, "submittedAt": stamp, "commit": { "oid": oid },
        } } } }))
    }

    /// [`super::super::FakeGithub::add_thread`]: the new thread's id.
    pub(in crate::github) fn add_thread(
        &mut self,
        repo: &str,
        number: u32,
        login: &str,
    ) -> Result<String, ScenarioError> {
        let author = self.actor(login);
        let stamp = self.stamp();
        let node = self.pull_or_refused(repo, number)?;
        node.insert("updatedAt".to_owned(), json!(stamp));
        let threads = node
            .get_mut("reviewThreads")
            .and_then(|threads| threads.get_mut("nodes"))
            .and_then(Value::as_array_mut)
            .ok_or_else(|| ScenarioError::NoPull(format!("{repo}#{number}")))?;
        let id = format!(
            "PRRT_{}_{number}_{}",
            repo.replace('/', "_"),
            threads.len() + 1
        );
        let k = threads.len() + 1;
        let first = json!({
            "author": author,
            "body": format!("Thread {k}: handle the empty list."),
            // The facts query reads `comments { url }` (issue #137), as `addPullRequestReviewThreadReply` answers one.
            "url": format!("https://github.com/{repo}/pull/{number}#discussion_r{}", 100 + k),
        });
        threads.push(json!({
            "id": id,
            "isResolved": false,
            "path": "src/app.rs",
            "line": 10 * k,
            "comments": { "totalCount": 1, "nodes": [first] },
            "recent": { "nodes": [first] },
            "lastComment": { "nodes": [{
                "createdAt": stamp,
                "author": author,
                "body": first["body"],
            }] },
        }));
        Ok(id)
    }

    /// [`super::super::FakeGithub::reply_thread`].
    pub(super) fn reply_thread(
        &mut self,
        repo: &str,
        number: u32,
        id: &str,
        login: &str,
    ) -> Result<(), ScenarioError> {
        let author = self.actor(login);
        let stamp = self.stamp();
        let node = self.pull_or_refused(repo, number)?;
        let at = thread_index(node, id).ok_or_else(|| ScenarioError::NoThread(id.to_owned()))?;
        node.insert("updatedAt".to_owned(), json!(stamp));
        if let Some(thread) = node
            .get_mut("reviewThreads")
            .and_then(|threads| threads.pointer_mut(&format!("/nodes/{at}")))
        {
            add_comment_to(thread, &author, "Answered.", &stamp);
        }
        Ok(())
    }

    /// `addPullRequestReviewThreadReply`: the viewer's comment `body` added to the thread, its
    /// last comment now; the PR's `updatedAt` moved.
    pub(super) fn add_thread_reply(
        &mut self,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let id = text(variables, "threadId");
        let body = text(variables, "body").to_owned();
        let pull = self.pull_pages().find_map(|served| {
            let node = node_of(served)?;
            thread_index(node, id)?;
            repo_of_variables(&served.canned.variables).zip(node.get("number")?.as_u64())
        });
        let Some((repo, number)) = pull else {
            return Err(not_found_at("addPullRequestReviewThreadReply", id));
        };
        let author = self.actor(super::VIEWER);
        let stamp = self.stamp();
        let k = self.mutations.len() + 1;
        let thread = self
            .pull_mut(&repo, number)
            .and_then(|node| {
                node.insert("updatedAt".to_owned(), json!(stamp));
                let at = thread_index(node, id)?;
                node.get_mut("reviewThreads")?
                    .get_mut("nodes")?
                    .as_array_mut()?
                    .get_mut(at)
            })
            .ok_or_else(|| not_found_at("addPullRequestReviewThreadReply", id))?;
        add_comment_to(thread, &author, &body, &stamp);
        Ok(
            json!({ "data": { "addPullRequestReviewThreadReply": { "comment": {
            "id": format!("PRRC_fake_{k}"),
            "url": format!("https://github.com/{repo}/pull/{number}#discussion_r{k}"),
        } } } }),
        )
    }

    /// `GET /repos/<o>/<r>/actions/jobs/<id>/logs`: a `302` to the fake's own path when the job
    /// has a log ([`super::super::FakeGithub::set_job_log`]), GitHub's `404` when not; the fake's
    /// own path answers the text. None for any other path.
    pub(super) fn job_log(&self, path: &str) -> Option<Answer> {
        if let Some(rest) = path.strip_prefix(JOB_LOGS_PATH) {
            let (repo, job) = rest.rsplit_once('/')?;
            let log = self.job_logs.get(&(repo.to_owned(), job.parse().ok()?))?;
            return Some(Answer {
                status: 200,
                headers: vec![("content-type", "text/plain; charset=utf-8".to_owned())],
                body: log.clone().into_bytes(),
            });
        }
        let rest = path.strip_prefix("/repos/")?;
        let (repo, job) = rest.strip_suffix("/logs")?.split_once("/actions/jobs/")?;
        let job: u64 = job.parse().ok()?;
        if !self.job_logs.contains_key(&(repo.to_owned(), job)) {
            return Some(Answer::message(
                404,
                "Not Found",
                "https://docs.github.com/rest",
            ));
        }
        Some(Answer {
            status: 302,
            headers: vec![("location", format!("{JOB_LOGS_PATH}{repo}/{job}"))],
            body: Vec::new(),
        })
    }

    /// [`super::super::FakeGithub::set_checks`].
    pub(super) fn set_checks(
        &mut self,
        repo: &str,
        number: u32,
        rollup: Value,
    ) -> Result<(), ScenarioError> {
        let node = self.pull_or_refused(repo, number)?;
        if let Some(commit) = node
            .get_mut("commits")
            .and_then(|commits| commits.pointer_mut("/nodes/0/commit"))
            .and_then(Value::as_object_mut)
        {
            commit.insert("statusCheckRollup".to_owned(), rollup);
        }
        Ok(())
    }

    /// [`super::super::FakeGithub::set_mergeable`].
    pub(super) fn set_mergeable(
        &mut self,
        repo: &str,
        number: u32,
        value: &str,
    ) -> Result<(), ScenarioError> {
        let merge_state = match value {
            "MERGEABLE" => "CLEAN",
            "CONFLICTING" => "DIRTY",
            "UNKNOWN" => "UNKNOWN",
            other => return Err(ScenarioError::BadValue(other.to_owned())),
        };
        let node = self.pull_or_refused(repo, number)?;
        node.insert("mergeable".to_owned(), json!(value));
        node.insert("mergeStateStatus".to_owned(), json!(merge_state));
        Ok(())
    }

    /// [`super::super::FakeGithub::merge_pr`]: as [`Self::merge_pull_request`] leaves the PR and
    /// its issues, with no check and no recorded mutation.
    pub(super) fn merge_pr(&mut self, repo: &str, number: u32) -> Result<(), ScenarioError> {
        let stamp = self.stamp();
        let node = self.pull_or_refused(repo, number)?;
        node.insert("state".to_owned(), json!("MERGED"));
        node.insert("mergedAt".to_owned(), json!(stamp));
        node.insert("updatedAt".to_owned(), json!(stamp));
        let url = node.get("url").cloned().unwrap_or(Value::Null);
        let closes = closing_issues(node);
        self.set_pull_state(&url, "MERGED");
        for (issue_repo, issue) in closes {
            let edit = IssueEdit {
                state: Some(IssueState::Closed),
                ..IssueEdit::default()
            };
            // An issue no fixture serves has nothing to close here.
            let _ = self.edit_issue(&format!("{issue_repo}#{issue}"), &edit);
        }
        Ok(())
    }

    /// [`super::super::FakeGithub::close_pr`].
    pub(super) fn close_pr(&mut self, repo: &str, number: u32) -> Result<(), ScenarioError> {
        let stamp = self.stamp();
        let node = self.pull_or_refused(repo, number)?;
        node.insert("state".to_owned(), json!("CLOSED"));
        node.insert("mergedAt".to_owned(), Value::Null);
        node.insert("updatedAt".to_owned(), json!(stamp));
        let url = node.get("url").cloned().unwrap_or(Value::Null);
        self.set_pull_state(&url, "CLOSED");
        Ok(())
    }
}

/// Whether `served` is the `PrFacts` response of `repo#number`.
/// `thread` gains `author`'s comment `body` at `stamp`, as the facts read it: `comments` keeps
/// the opener's and counts every one, `recent` the last 19 (a thread of a fixture recorded before
/// them starts from its `comments`), and it is the `lastComment`.
fn add_comment_to(thread: &mut Value, author: &Value, body: &str, stamp: &str) {
    let comment = json!({ "author": author, "body": body });
    let first: Vec<Value> = thread
        .pointer("/comments/nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = thread
        .pointer("/comments/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(first.len() as u64);
    let mut recent: Vec<Value> = thread
        .pointer("/recent/nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or(first.clone());
    recent.push(comment);
    let keep = recent.len().saturating_sub(19);
    recent.drain(..keep);
    thread["comments"] =
        json!({ "totalCount": total + 1, "nodes": first.into_iter().take(1).collect::<Vec<_>>() });
    thread["recent"] = json!({ "nodes": recent });
    thread["lastComment"] =
        json!({ "nodes": [{ "createdAt": stamp, "author": author, "body": body }] });
}

/// A PR node as the review search lists it: the node's own fields, `author` and `title` `null`
/// where the fixture has none.
fn search_hit(repo: &str, node: &Map<String, Value>) -> Value {
    let field = |key: &str| node.get(key).cloned().unwrap_or(Value::Null);
    json!({
        "__typename": "PullRequest",
        "number": field("number"),
        "title": field("title"),
        "createdAt": field("createdAt"),
        "repository": { "nameWithOwner": repo },
        "headRefOid": field("headRefOid"),
        "baseRefName": field("baseRefName"),
        "isDraft": field("isDraft"),
        "isCrossRepository": field("isCrossRepository"),
        "author": field("author"),
    })
}

fn is_pull(served: &super::Served, repo: &str, number: u64) -> bool {
    repo_of_variables(&served.canned.variables).as_deref() == Some(repo)
        && served
            .canned
            .variables
            .get("number")
            .and_then(Value::as_u64)
            == Some(number)
}

/// The PR node of a `PrFacts` response.
fn node_of(served: &super::Served) -> Option<&Map<String, Value>> {
    served
        .canned
        .body
        .pointer("/data/repository/pullRequest")?
        .as_object()
}

/// The `owner/name` and number of each issue the PR closes.
fn closing_issues(node: &Map<String, Value>) -> Vec<(String, u64)> {
    node.get("closingIssuesReferences")
        .and_then(|refs| refs.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|issue| {
            let repo = issue.pointer("/repository/nameWithOwner")?.as_str()?;
            Some((repo.to_owned(), issue.get("number")?.as_u64()?))
        })
        .collect()
}

/// The place of the thread `id` among the PR's threads.
fn thread_index(node: &Map<String, Value>, id: &str) -> Option<usize> {
    node.get("reviewThreads")?
        .get("nodes")?
        .as_array()?
        .iter()
        .position(|thread| thread.get("id").and_then(Value::as_str) == Some(id))
}

/// A review's state.
fn state(review: &Value) -> Option<&str> {
    review.get("state").and_then(Value::as_str)
}

/// The computed `reviewDecision` of a node.
fn review_decision(node: &Map<String, Value>) -> &'static str {
    let head = node.get("headRefOid");
    let reviews: Vec<&Value> = node
        .get("latestReviews")
        .and_then(|reviews| reviews.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    if reviews
        .iter()
        .any(|review| state(review) == Some("CHANGES_REQUESTED"))
    {
        "CHANGES_REQUESTED"
    } else if reviews
        .iter()
        .any(|review| state(review) == Some("APPROVED") && review.pointer("/commit/oid") == head)
    {
        "APPROVED"
    } else {
        "REVIEW_REQUIRED"
    }
}

/// The first actor (an object with a `login`, a `__typename` and an `id`) that `matches`.
fn find_actor(value: &Value, matches: &dyn Fn(&Map<String, Value>) -> bool) -> Option<Value> {
    let mut found = None;
    super::each_object(value, &mut |object| {
        if found.is_none()
            && object.contains_key("__typename")
            && object.contains_key("id")
            && object.contains_key("login")
            && matches(object)
        {
            found = Some(Value::Object(object.clone()));
        }
    });
    found
}

/// The node of a new open PR `number` of `repo` with head `head`, made at `stamp` from a
/// `createPullRequest`'s `variables` (its title, body, base and draft).
fn new_pull(
    repo: &str,
    number: u64,
    stamp: &str,
    head: &str,
    variables: &Map<String, Value>,
) -> Value {
    let body = text(variables, "body");
    let closes: Vec<Value> = closed_by(body)
        .into_iter()
        .map(|issue| json!({ "number": issue, "repository": { "nameWithOwner": repo } }))
        .collect();
    json!({
        "id": format!("PR_{}_{number}", repo.replace('/', "_")),
        "number": number,
        "url": format!("https://github.com/{repo}/pull/{number}"),
        "title": text(variables, "title"),
        "state": "OPEN",
        "mergedAt": null,
        "isDraft": variables.get("draft").and_then(Value::as_bool) == Some(true),
        "createdAt": stamp,
        "updatedAt": stamp,
        "mergeable": "MERGEABLE",
        "mergeStateStatus": "BLOCKED",
        "headRefOid": format!("{number:0>40}"),
        "changedFiles": 1,
        "additions": 1,
        "deletions": 0,
        "headRefName": head,
        "baseRefName": text(variables, "baseRefName"),
        "isCrossRepository": false,
        "headRepository": { "nameWithOwner": repo },
        "body": body,
        "closingIssuesReferences": { "nodes": closes },
        "repository": {
            "squashMergeAllowed": true,
            "mergeCommitAllowed": true,
            "rebaseMergeAllowed": false,
        },
        "commits": { "nodes": [{ "commit": {
            "committedDate": stamp,
            "statusCheckRollup": null,
        } }] },
        "latestReviews": { "nodes": [] },
        "reviewRequests": { "nodes": [] },
        "reviewThreads": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
        "comments": { "nodes": [] },
    })
}

/// The issue numbers `body` closes: each `#<n>` right after a closing keyword
/// ([`CLOSING_KEYWORDS`]) and one space, in order, each once.
fn closed_by(body: &str) -> Vec<u64> {
    let words: Vec<&str> = body.split_whitespace().collect();
    let mut numbers = Vec::new();
    for pair in words.windows(2) {
        let keyword = pair[0].trim_end_matches(':').to_ascii_lowercase();
        let number = pair[1]
            .strip_prefix('#')
            .map(|rest| rest.trim_end_matches(|c: char| !c.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u64>().ok());
        if let Some(number) = number.filter(|_| CLOSING_KEYWORDS.contains(&keyword.as_str()))
            && !numbers.contains(&number)
        {
            numbers.push(number);
        }
    }
    numbers
}

/// The node id the fake gives `repo`'s branch `branch`: `REF_<owner>_<name>_<branch>`.
fn ref_node_id(repo: &str, branch: &str) -> String {
    format!("REF_{}_{branch}", repo.replace('/', "_"))
}

/// A string variable, or empty.
fn text<'a>(variables: &'a Map<String, Value>, key: &str) -> &'a str {
    variables.get(key).and_then(Value::as_str).unwrap_or("")
}

/// GitHub's `NOT_FOUND` entry for a PR number that does not resolve.
fn not_a_pull(path: &[&str], number: u64) -> Value {
    json!({
        "type": "NOT_FOUND",
        "path": path,
        "message": format!("Could not resolve to a PullRequest with the number of {number}."),
    })
}

/// Whether the PR `node`'s diff holds `thread`'s line: one of its `files` by `path`, from
/// line 1 to that file's `additions`.
fn knows_line(node: &Map<String, Value>, thread: &Value) -> bool {
    let Some(line) = thread.get("line").and_then(Value::as_u64) else {
        return false;
    };
    let path = thread.get("path").and_then(Value::as_str);
    node.get("files")
        .and_then(|files| files.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|file| {
            file.get("path").and_then(Value::as_str) == path
                && file
                    .get("additions")
                    .and_then(Value::as_u64)
                    .is_some_and(|additions| (1..=additions).contains(&line))
        })
}

/// GitHub's `UNPROCESSABLE` refusal of the mutation `field`.
fn unprocessable_at(field: &str, message: &str) -> Value {
    json!({
        "data": { field: null },
        "errors": [{ "type": "UNPROCESSABLE", "path": [field], "message": message }],
    })
}

/// GitHub's refusal of a merge (claim A's shape).
fn unprocessable(message: &str) -> Value {
    json!({
        "data": { "mergePullRequest": null },
        "errors": [{ "type": "UNPROCESSABLE", "path": ["mergePullRequest"], "message": message }],
    })
}
