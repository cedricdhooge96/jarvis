//! The issue reads and writes of the Research flow (its comments read, its report comment, its
//! issues) and the On Hold proposal (Plan 2C, spec §7 and
//! §8): the node ids the writes take, whether a repository can open an issue, an issue's
//! comments, and the three writes (a comment, a blocker link, a new issue). The claim (spec
//! §9.1): the token's user ([`viewer_id`]) and the assign ([`add_assignees`]). [`repo_check`]'s
//! `viewerPermission` is also the push right read at a connect (user-flow P5, D13). The split
//! of the user's part (issue #37): an issue opened assigned ([`create_assigned_issue`]), linked
//! as a sub-issue ([`add_sub_issue`]), added to a project ([`add_issue_to_project`]) and given a
//! card's iteration ([`card_iteration`], [`set_iteration`]).
//!
//! The reads run as every read does, under the write guard too; the writes go through
//! [`GithubClient::mutate`], so under the guard nothing is sent and each answers `Guarded`.
//! Numbers, node ids, a repository's owner and name, a title and a body go in `variables`
//! only, never in the query text.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;

use super::board::{
    AliasedRead, NullRepository, Spent, failed, first_error, graphql_as, halves, read_aliased,
};
use super::{
    GithubClient, GraphqlData, IssueData, ReadError, issue_of, required, sent, write_outcome,
};
use crate::domain::{CallKind, IssueState, RepoName};
use crate::domain::{FoundIssue, IssueComment, Timestamp};

const ISSUE_IDS: &str = include_str!("queries/issue_ids.graphql");
const ISSUE_IDS_READ: AliasedRead = AliasedRead {
    operation: "IssueIds",
    template: ISSUE_IDS,
    prefix: "i",
    field: "issue",
    fragment: "IssueId",
    mark: "#",
    whole: "the issue ids of",
    null_repository: NullRepository::Fails,
};
const REPO_CHECK: &str = include_str!("queries/repo_check.graphql");
const ISSUE_COMMENTS: &str = include_str!("queries/issue_comments.graphql");
const ADD_COMMENT: &str = include_str!("queries/add_comment.graphql");
const LINK_BLOCKER: &str = include_str!("queries/link_blocker.graphql");
const CREATE_ISSUE: &str = include_str!("queries/create_issue.graphql");
const ADD_ASSIGNEES: &str = include_str!("queries/add_assignees.graphql");
const VIEWER_ID: &str = include_str!("queries/viewer_id.graphql");
const ADD_SUB_ISSUE: &str = include_str!("queries/add_sub_issue.graphql");
const ADD_PROJECT_ITEM: &str = include_str!("queries/add_project_item.graphql");
const CARD_ITERATION: &str = include_str!("queries/card_iteration.graphql");
const SET_ITERATION: &str = include_str!("queries/set_iteration.graphql");

/// The token's user, as the claim's assign names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Viewer {
    /// Its node id, as GitHub returns it (Ruling P4: the legacy form works in the mutation).
    pub id: String,
    /// Its login.
    pub login: String,
}

#[derive(Deserialize)]
struct ViewerData {
    viewer: Viewer,
}

/// An issue's node id and whether it is open: what a write names it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueNode {
    /// Its GraphQL node id.
    pub id: String,
    /// Whether it is open.
    pub open: bool,
}

/// A repository as the open-an-issue check reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoNode {
    /// Its GraphQL node id, `createIssue`'s `repositoryId`.
    pub id: String,
    /// Whether it has issues enabled.
    pub issues: bool,
    /// Whether the token has a permission there (`viewerPermission` is not `null`).
    pub readable: bool,
    /// GitHub's `viewerPermission` there (`ADMIN`, `WRITE`, `READ`, ...): the push right read
    /// at a connect (user-flow P5, D13, `RepoAccess::of`).
    pub permission: Option<String>,
}

/// What a comment or a link did: the domain's word, which a Run's write result carries.
pub use crate::domain::WriteOutcome;

/// What [`create_issue`] did: the domain's word, which a Run's write result carries.
pub use crate::domain::Opened;

#[derive(Deserialize)]
struct WireNode {
    id: String,
    state: IssueState,
}

#[derive(Deserialize)]
struct RepoData {
    repository: Option<WireRepo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRepo {
    id: String,
    has_issues_enabled: bool,
    viewer_permission: Option<String>,
}

#[derive(Deserialize)]
struct CommentsIssue {
    comments: crate::domain::Nodes<Option<WireComment>>,
}

#[derive(Deserialize)]
struct WireComment {
    /// `null` for a deleted account.
    author: Option<Login>,
    body: String,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

/// The node id and state of each of `numbers` in `repo` (`IssueIds`), one query per 100: a
/// number that does not resolve (no such issue, one the token cannot see) is absent.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it refuses the query or answers what does not read.
pub async fn issue_ids(
    client: &GithubClient,
    repo: &RepoName,
    numbers: &[u32],
    kind: CallKind,
) -> Result<BTreeMap<u32, IssueNode>, ReadError> {
    let nodes: Vec<(u32, Option<WireNode>)> = read_aliased(
        client,
        &mut Spent::new(kind),
        &ISSUE_IDS_READ,
        repo,
        numbers,
    )
    .await?;
    Ok(nodes
        .into_iter()
        .filter_map(|(number, node)| {
            let node = node?;
            let open = node.state == IssueState::Open;
            Some((number, IssueNode { id: node.id, open }))
        })
        .collect())
}

/// `repo`'s node id, whether it has issues and whether the token has a permission there
/// (`RepoCheck`); none when it does not resolve (no such repository, or the token cannot see
/// it).
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it refuses the query.
pub async fn repo_check(
    client: &GithubClient,
    repo: &RepoName,
    kind: CallKind,
) -> Result<Option<RepoNode>, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<RepoData> = graphql_as(
        client,
        &mut Spent::new(kind),
        "RepoCheck",
        REPO_CHECK,
        json!({ "owner": owner, "name": name }),
    )
    .await?;
    let Some(data) = answer.data else {
        return Err(ReadError::Permanent(first_error(&answer.errors, || {
            format!("{repo} answered nothing")
        })));
    };
    Ok(data.repository.map(|repository| RepoNode {
        id: repository.id,
        issues: repository.has_issues_enabled,
        readable: repository.viewer_permission.is_some(),
        permission: repository.viewer_permission,
    }))
}

/// One entry of the REST issue listing: an issue, or a pull request (`pull_request` set).
#[derive(Debug, Deserialize)]
struct ListedIssue {
    number: u32,
    body: Option<String>,
    pull_request: Option<serde_json::Value>,
}

/// The issues of `repo` the user `login` made since `since`, newest first, at most 100 (P4 Task 7,
/// Ruling R24: REST `GET /repos/{o}/{r}/issues?creator=<login>&since=<since>&state=all`, which
/// reads the database and has no search lag); the pull requests the listing holds are skipped.
/// No etag is kept: each read is new.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub refuses the read or answers no list;
/// [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn issues_made_since(
    client: &GithubClient,
    repo: &RepoName,
    login: &str,
    since: &Timestamp,
) -> Result<Vec<FoundIssue>, ReadError> {
    let path = format!("/repos/{repo}/issues");
    let query = [
        ("creator", login),
        ("since", since.as_str()),
        ("state", "all"),
        ("per_page", "100"),
    ];
    let body = client
        .rest_get(&path, &query, CallKind::UserRead)
        .await
        .map_err(|error| failed(client, error))?
        .into_body();
    found_of(body).map_err(|error| ReadError::Permanent(format!("{path} does not read: {error}")))
}

/// The issues of a REST issue listing `body`, its pull requests skipped.
fn found_of(body: serde_json::Value) -> Result<Vec<FoundIssue>, serde_json::Error> {
    let listed: Vec<ListedIssue> = serde_json::from_value(body)?;
    Ok(listed
        .into_iter()
        .filter(|issue| issue.pull_request.is_none())
        .map(|issue| FoundIssue {
            number: issue.number,
            body: issue.body.unwrap_or_default(),
        })
        .collect())
}

/// The newest 100 comments of `repo#number`, oldest first (`IssueComments`), as the domain
/// reads them; a deleted account's comment has no author.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub answers no issue (the token cannot see it, or it does
/// not exist) or refuses the query; [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn issue_comments(
    client: &GithubClient,
    repo: &RepoName,
    number: u32,
    kind: CallKind,
) -> Result<Vec<IssueComment>, ReadError> {
    let (owner, name) = halves(repo);
    let answer: GraphqlData<IssueData<CommentsIssue>> = graphql_as(
        client,
        &mut Spent::new(kind),
        "IssueComments",
        ISSUE_COMMENTS,
        json!({ "owner": owner, "name": name, "number": number }),
    )
    .await?;
    let issue = issue_of(answer, repo, number)?;
    Ok(issue
        .comments
        .nodes
        .into_iter()
        .flatten()
        .map(|comment| IssueComment {
            author: comment.author.map(|author| author.login),
            body: comment.body,
        })
        .collect())
}

/// Comments `body` on the issue `subject_id` (`AddComment`). Under the write guard nothing is
/// sent.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub does not apply it (an id that does not resolve, no
/// access), with GitHub's first error; [`ReadError::Wait`] while GitHub is limited or
/// unreachable.
pub async fn add_comment(
    client: &GithubClient,
    subject_id: &str,
    body: &str,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "AddComment",
        ADD_COMMENT,
        json!({ "subjectId": subject_id, "body": body }),
        |data| data["addComment"]["commentEdge"]["node"]["id"].is_string(),
        || format!("the comment on {subject_id} was not added"),
    )
    .await
}

/// Links `blocker_id` as an issue that blocks `issue_id` (`LinkBlocker`, `addBlockedBy`).
/// Under the write guard nothing is sent.
///
/// # Errors
/// As [`add_comment`].
pub async fn link_blocker(
    client: &GithubClient,
    issue_id: &str,
    blocker_id: &str,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "LinkBlocker",
        LINK_BLOCKER,
        json!({ "issueId": issue_id, "blockingIssueId": blocker_id }),
        |data| data["addBlockedBy"]["issue"]["id"].is_string(),
        || format!("{blocker_id} was not linked as a blocker of {issue_id}"),
    )
    .await
}

/// Opens an issue titled `title` with `body` in the repository `repo_id` (`CreateIssue`).
/// Under the write guard nothing is sent.
///
/// # Errors
/// As [`add_comment`]; an answer without the new issue's id and number is
/// [`ReadError::Permanent`].
pub async fn create_issue(
    client: &GithubClient,
    repo_id: &str,
    title: &str,
    body: &str,
) -> Result<Opened, ReadError> {
    let variables = json!({ "repositoryId": repo_id, "title": title, "body": body });
    let Some(answer) = sent(client, "CreateIssue", CREATE_ISSUE, variables).await? else {
        return Ok(Opened::Guarded);
    };
    required(
        answer,
        |data| {
            let issue = &data["createIssue"]["issue"];
            Some(Opened::Sent {
                id: issue["id"].as_str()?.to_owned(),
                number: u32::try_from(issue["number"].as_u64()?).ok()?,
            })
        },
        || format!("no issue opened in {repo_id}"),
    )
}

/// Why [`create_issue_once`] opened no issue, told apart by whether GitHub may have opened one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateRefusal {
    /// It never reached GitHub (the client's budget or reserve held it, or no token): safe to
    /// send again once this lifts.
    NotSent(ReadError),
    /// It went out and no answer came (a timeout, a reset, a 5xx): GitHub may have opened the
    /// issue, so it is never sent again by itself.
    Unanswered(String),
    /// GitHub refused it, or its answer does not read: why.
    Refused(String),
}

/// [`create_issue`] for a create the user asked (the issue draft's Create, P3 Task 8 fix round
/// 1, I5), which must never open two issues: its error says whether the call left the engine
/// ([`CreateRefusal`]). Under the write guard nothing is sent.
///
/// # Errors
/// See [`CreateRefusal`].
pub async fn create_issue_once(
    client: &GithubClient,
    repo_id: &str,
    title: &str,
    body: &str,
) -> Result<Opened, CreateRefusal> {
    let variables = json!({ "repositoryId": repo_id, "title": title, "body": body });
    let answer = match client
        .mutate::<_, serde_json::Value>("CreateIssue", CREATE_ISSUE, variables)
        .await
    {
        Ok(super::Mutation::Sent(answer)) => answer,
        Ok(super::Mutation::Guarded) => return Ok(Opened::Guarded),
        Err(
            error @ (super::GithubError::Limited { .. }
            | super::GithubError::Reserved { .. }
            | super::GithubError::NoToken(_)),
        ) => return Err(CreateRefusal::NotSent(super::board::failed(client, error))),
        Err(error @ super::GithubError::Unreachable { .. }) => {
            return Err(CreateRefusal::Unanswered(error.to_string()));
        }
        Err(error) => return Err(CreateRefusal::Refused(error.to_string())),
    };
    required(
        answer,
        |data| {
            let issue = &data["createIssue"]["issue"];
            Some(Opened::Sent {
                id: issue["id"].as_str()?.to_owned(),
                number: u32::try_from(issue["number"].as_u64()?).ok()?,
            })
        },
        || format!("no issue opened in {repo_id}"),
    )
    .map_err(|error| match error {
        ReadError::Permanent(reason) => CreateRefusal::Refused(reason),
        ReadError::Wait(state) => CreateRefusal::Unanswered(state.to_string()),
    })
}

/// The token's user: its node id and login (`ViewerId`). The answer's `extensions` (a
/// deprecation warning on the legacy id form) are not read.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it refuses the query or answers no viewer.
pub async fn viewer_id(client: &GithubClient, kind: CallKind) -> Result<Viewer, ReadError> {
    let answer: GraphqlData<ViewerData> = graphql_as(
        client,
        &mut Spent::new(kind),
        "ViewerId",
        VIEWER_ID,
        json!({}),
    )
    .await?;
    required(answer, |data| Some(data.viewer), || "no viewer".to_owned())
}

/// Adds the users `assignee_ids` to the assignees of the issue `assignable_id`
/// (`AddAssignees`, `addAssigneesToAssignable`); one already there is no error, and nobody is
/// removed. Under the write guard nothing is sent.
///
/// # Errors
/// As [`add_comment`].
pub async fn add_assignees(
    client: &GithubClient,
    assignable_id: &str,
    assignee_ids: &[&str],
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "AddAssignees",
        ADD_ASSIGNEES,
        json!({ "assignableId": assignable_id, "assigneeIds": assignee_ids }),
        |data| data["addAssigneesToAssignable"]["assignable"]["id"].is_string(),
        || format!("{assignable_id} was not assigned"),
    )
    .await
}

/// Opens an issue titled `title` with `body` in the repository `repo_id`, assigned to the
/// users `assignee_ids` in the same write (`CreateIssue` with `assigneeIds`, issue #37: the
/// user's split part). Under the write guard nothing is sent.
///
/// # Errors
/// As [`create_issue`].
pub async fn create_assigned_issue(
    client: &GithubClient,
    repo_id: &str,
    (title, body): (&str, &str),
    assignee_ids: &[&str],
) -> Result<Opened, ReadError> {
    let variables = json!({
        "repositoryId": repo_id,
        "title": title,
        "body": body,
        "assigneeIds": assignee_ids,
    });
    let Some(answer) = sent(client, "CreateIssue", CREATE_ISSUE, variables).await? else {
        return Ok(Opened::Guarded);
    };
    required(
        answer,
        |data| {
            let issue = &data["createIssue"]["issue"];
            Some(Opened::Sent {
                id: issue["id"].as_str()?.to_owned(),
                number: u32::try_from(issue["number"].as_u64()?).ok()?,
            })
        },
        || format!("no issue opened in {repo_id}"),
    )
}

/// Links the issue `sub_issue_id` as a sub-issue of `issue_id` (`AddSubIssue`, `addSubIssue`;
/// issue #37). Under the write guard nothing is sent.
///
/// # Errors
/// As [`add_comment`].
pub async fn add_sub_issue(
    client: &GithubClient,
    issue_id: &str,
    sub_issue_id: &str,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "AddSubIssue",
        ADD_SUB_ISSUE,
        json!({ "issueId": issue_id, "subIssueId": sub_issue_id }),
        |data| data["addSubIssue"]["issue"]["id"].is_string(),
        || format!("{sub_issue_id} was not linked as a sub-issue of {issue_id}"),
    )
    .await
}

/// What adding an issue to a project did: the new card's node id, or none under the guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Carded {
    /// GitHub added it: its project item's node id.
    Sent(String),
    /// The write guard logged it and sent nothing.
    Guarded,
}

/// Adds the issue `issue_id` to the project `project_id` (`AddProjectItem`,
/// `addProjectV2ItemById`, issue #37); one already there is no error. Under the write guard
/// nothing is sent.
///
/// # Errors
/// As [`add_comment`].
pub async fn add_issue_to_project(
    client: &GithubClient,
    project_id: &str,
    issue_id: &str,
) -> Result<Carded, ReadError> {
    let variables = json!({ "projectId": project_id, "contentId": issue_id });
    let Some(answer) = sent(client, "AddProjectItem", ADD_PROJECT_ITEM, variables).await? else {
        return Ok(Carded::Guarded);
    };
    required(
        answer,
        |data| {
            data["addProjectV2ItemById"]["item"]["id"]
                .as_str()
                .map(|id| Carded::Sent(id.to_owned()))
        },
        || format!("{issue_id} was not added to the project"),
    )
}

/// A card's iteration: its iteration field's id and the iteration's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardIteration {
    /// The iteration field's node id.
    pub field: String,
    /// The iteration's id.
    pub iteration: String,
}

#[derive(Deserialize)]
struct NodeData {
    node: Option<CardNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardNode {
    #[serde(default)]
    field_values: Option<crate::domain::Nodes<Option<WireIterationValue>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireIterationValue {
    #[serde(default)]
    iteration_id: Option<String>,
    #[serde(default)]
    field: Option<WireField>,
}

#[derive(Deserialize)]
struct WireField {
    id: String,
}

/// The iteration of the project item `card` (`CardIteration`, issue #37): the first iteration
/// field value it has; none when it has no iteration.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it refuses the query or answers no such card.
pub async fn card_iteration(
    client: &GithubClient,
    card: &str,
    kind: CallKind,
) -> Result<Option<CardIteration>, ReadError> {
    let answer: GraphqlData<NodeData> = graphql_as(
        client,
        &mut Spent::new(kind),
        "CardIteration",
        CARD_ITERATION,
        json!({ "card": card }),
    )
    .await?;
    let node = required(answer, |data| data.node, || format!("no card {card}"))?;
    Ok(node
        .field_values
        .into_iter()
        .flat_map(|values| values.nodes)
        .flatten()
        .find_map(|value| {
            Some(CardIteration {
                field: value.field?.id,
                iteration: value.iteration_id?,
            })
        }))
}

/// Sets the project item `item_id`'s iteration field `iteration` (`SetIteration`, issue #37).
/// Under the write guard nothing is sent.
///
/// # Errors
/// As [`add_comment`].
pub async fn set_iteration(
    client: &GithubClient,
    project_id: &str,
    item_id: &str,
    iteration: &CardIteration,
) -> Result<WriteOutcome, ReadError> {
    write_outcome(
        client,
        "SetIteration",
        SET_ITERATION,
        json!({
            "projectId": project_id,
            "itemId": item_id,
            "fieldId": iteration.field,
            "iterationId": iteration.iteration,
        }),
        |data| data["updateProjectV2ItemFieldValue"]["projectV2Item"]["id"].is_string(),
        || format!("the iteration of {item_id} did not change"),
    )
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// Ruling R24: the REST listing holds pull requests too; they are skipped, and an issue with
    /// no body reads as an empty one.
    #[test]
    fn the_listing_skips_pull_requests() {
        let body = json!([
            {"number": 41, "body": "From the research of #15.", "pull_request": null},
            {"number": 42, "body": "A PR.", "pull_request": {"url": "https://x/pulls/42"}},
            {"number": 43, "body": null}
        ]);
        let found = super::found_of(body).unwrap();
        let numbers: Vec<(u32, &str)> = found
            .iter()
            .map(|issue| (issue.number, issue.body.as_str()))
            .collect();
        assert_eq!(numbers, [(41, "From the research of #15."), (43, "")]);
    }
}
