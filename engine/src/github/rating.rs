//! The rating facts read (spec §3, "The rating read"): one issue's title, body, type, state,
//! comments, parent with its body, blockers, linked pull requests (each with its number,
//! title, body and changed files, 2A gap b, and whether its head branch is in the issue's own
//! repository), the repository's default branch (both for the resume branch, Ruling R44) and
//! the board's named fields, in one `ReadRatingFacts` query, for the rater (which has no `gh`) and for the hash
//! a carried rating is checked against. The owner, name and number go in `variables`; the
//! field names and the board's project are applied to the answer, never sent.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;

use super::board::{Spent, graphql_as, halves};
use super::{GithubClient, GraphqlData, IssueData, ReadError, issue_of};
use crate::domain::{
    Blocker, CallKind, ChangedFile, Comment, FieldValue, IssueKey, IssueState, LinkedPr,
    LinkedPrFacts, Nodes, ParentFacts, RatingFacts, RatingPr, RepoName,
};

const READ_RATING_FACTS: &str = include_str!("queries/read_rating_facts.graphql");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactsIssue {
    title: String,
    #[serde(default)]
    body: String,
    state: IssueState,
    #[serde(default)]
    issue_type: Option<TypeName>,
    comments: Nodes<Option<WireComment>>,
    #[serde(default)]
    parent: Option<ParentFacts>,
    blocked_by: Nodes<Blocker>,
    closed_by_pull_requests_references: Nodes<WirePr>,
    /// Asked only with a board (`@include(if: $withProject)`); absent without one.
    #[serde(default)]
    project_items: Option<Nodes<Option<ProjectItem>>>,
}

/// A linked pull request: the board read's link, its head repository, and its number, title,
/// body and first 100 changed files (gap b).
#[derive(Deserialize)]
struct WirePr {
    #[serde(flatten)]
    link: LinkedPr,
    /// `null` for a PR whose head repository (a fork) is gone.
    #[serde(default, rename = "headRepository")]
    head_repository: Option<HeadRepository>,
    number: u32,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    /// `null` when GitHub cannot list them.
    #[serde(default)]
    files: Option<Nodes<ChangedFile>>,
}

/// The repository a pull request's head branch is in.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeadRepository {
    name_with_owner: String,
}

impl WirePr {
    /// The PR as the rating reads it, linked to an issue of `repo`: its head branch is in the
    /// repository when GitHub names `repo` as its head repository (in any case, as GitHub
    /// compares names), not a fork and not none.
    fn linked_in(self, repo: &RepoName) -> RatingPr {
        RatingPr {
            link: self.link,
            facts: LinkedPrFacts {
                number: self.number,
                title: self.title,
                body: self.body,
                files: self.files.map(|files| files.nodes).unwrap_or_default(),
            },
            in_repository: self
                .head_repository
                .is_some_and(|head| head.name_with_owner.eq_ignore_ascii_case(repo.as_str())),
        }
    }
}

#[derive(Deserialize)]
struct TypeName {
    name: String,
}

#[derive(Deserialize)]
struct WireComment {
    /// `null` for a deleted account.
    author: Option<Login>,
    body: String,
}

#[derive(Deserialize)]
struct Login {
    #[serde(rename = "__typename", default)]
    typename: Option<String>,
    login: String,
}

impl Login {
    /// The login as the bot rule reads it: GraphQL's `Bot.login` has no `[bot]` suffix
    /// (`github-actions`), so a `Bot` gets it, as REST and `gh` write a bot's login.
    fn into_login(self) -> String {
        if self.typename.as_deref() == Some("Bot") && !self.login.ends_with("[bot]") {
            format!("{}[bot]", self.login)
        } else {
            self.login
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectItem {
    project: ProjectId,
    field_values: Nodes<Option<FieldValue>>,
}

#[derive(Deserialize)]
struct ProjectId {
    id: String,
}

/// The facts of the issue `key` for its rating, with the repository's default branch, whether
/// each linked PR's head branch is in `key`'s repository, and its newest 100 comments, oldest first
/// (a new comment on a long issue still changes the hash); a bot's login ends in `[bot]`. `fields` names the Setup's board fields;
/// each gets the value of the issue's item on `project` (the board's project node id),
/// written as the board read writes a field (`FieldValue::text`). A name with no value there,
/// and every name when the issue is not on that project or there is no board, gets no entry;
/// without a board the project items are not asked at all, so a token without
/// `read:project` reads the rest.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub answers no issue (the token cannot see it, or it does
/// not exist) or refuses the query; [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn read_rating_facts(
    client: &GithubClient,
    key: &IssueKey,
    fields: &[String],
    project: Option<&str>,
    kind: CallKind,
) -> Result<RatingFacts, ReadError> {
    let (owner, name) = halves(&key.repo);
    let mut answer: GraphqlData<IssueData<FactsIssue>> = graphql_as(
        client,
        &mut Spent::new(kind),
        "ReadRatingFacts",
        READ_RATING_FACTS,
        json!({
            "owner": owner,
            "name": name,
            "number": key.number,
            "withProject": project.is_some(),
        }),
    )
    .await?;
    let default_branch = answer
        .data
        .as_mut()
        .and_then(|data| data.repository.as_mut()?.default_branch_ref.take())
        .map(|branch| branch.name);
    let issue = issue_of(answer, &key.repo, key.number)?;
    Ok(RatingFacts {
        default_branch,
        ..facts_of(issue, &key.repo, fields, project)
    })
}

/// The facts of `issue`, an issue of `repo`; the repository's default branch is the caller's.
fn facts_of(
    issue: FactsIssue,
    repo: &RepoName,
    names: &[String],
    project: Option<&str>,
) -> RatingFacts {
    let values: Vec<FieldValue> = project
        .and_then(|project| {
            issue
                .project_items?
                .nodes
                .into_iter()
                .flatten()
                .find(|item| item.project.id == project)
        })
        .map(|item| item.field_values.nodes.into_iter().flatten().collect())
        .unwrap_or_default();
    let fields: BTreeMap<String, String> = names
        .iter()
        .filter_map(|name| {
            let value = values
                .iter()
                .find(|value| value.field_name() == Some(name.as_str()))?;
            Some((name.clone(), value.text()?))
        })
        .collect();
    RatingFacts {
        title: issue.title,
        body: issue.body,
        issue_type: issue.issue_type.map(|issue_type| issue_type.name),
        state: issue.state,
        comments: issue
            .comments
            .nodes
            .into_iter()
            .flatten()
            .map(|comment| Comment {
                author: comment.author.map(Login::into_login),
                body: comment.body,
            })
            .collect(),
        parent: issue.parent,
        blocked_by: issue.blocked_by.nodes,
        linked_prs: issue
            .closed_by_pull_requests_references
            .nodes
            .into_iter()
            .map(|pr| pr.linked_in(repo))
            .collect(),
        fields,
        default_branch: None,
    }
}
