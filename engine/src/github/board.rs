//! The board reads of the start step, through the [`GithubClient`]: each scope type's Items,
//! the issues by alias, the project's board ids, an issue's own cards (`IssueCards`, Ruling
//! R25), and the On Hold move, on the APIs of spec §2
//! ("Which API per scope").
//!
//! The queries are the files in `queries/`, each named by its `operationName`. User text (a
//! filter, a label, a search) goes in GraphQL `variables` or a REST query parameter, never in a
//! query's text; `ReadIssues` is the one query with built text, and it adds numbers only.
//!
//! The Reviews source reads the review search (`reviews`, `ReviewRequests`): each PR that asks
//! the user's review is a [`ScopeItem`] with its [`ReviewHit`], and no issue key.
//!
//! A read that fails for good is [`ReadError::Permanent`] (the start doc's `note`); a rate limit or an unreachable GitHub is [`ReadError::Wait`], to retry.
//!
//! On purpose:
//! - a milestone given by title is sent as its number, which is what the REST filter takes
//!   (`gh issue list --milestone` resolves the title the same way);
//! - a search with a label or a milestone searches for them too, as `gh issue list` does
//!   with `--search` and `--label`;
//! - the issue read asks at most 100 issues per query.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use thiserror::Error;

use super::reviews::review_requests;
use super::{
    GithubClient, GithubError, GraphqlData, GraphqlError, IssueData, WriteOutcome, issue_of,
    required, write_outcome,
};
// The board ids are the Run's data too, so they live in the domain; the reads still name them.
pub use crate::domain::BoardIds;
use crate::domain::review_items::ReviewHit;
use crate::domain::{
    BoardFields, BoardItem, CallKind, FieldValue, GithubState, Issue, IssueCard, IssueKey,
    IssueState, Nodes, RepoName, Repository, Source, Timestamp, project_entry, view_query,
};

const PROJECT_VIEW: &str = include_str!("queries/project_view.graphql");
const PROJECT_ITEMS: &str = include_str!("queries/project_items.graphql");
const EPIC_TREE: &str = include_str!("queries/epic_tree.graphql");
const SEARCH_ISSUES: &str = include_str!("queries/search_issues.graphql");
const READ_ISSUES: &str = include_str!("queries/read_issues.graphql");
const MOVE_STATUS: &str = include_str!("queries/move_status.graphql");
const ISSUE_CARDS: &str = include_str!("queries/issue_cards.graphql");

/// A project scope reads at most this many Items (`gh project item-list --limit 500`).
const PROJECT_LIMIT: usize = 500;
/// A repository scope reads at most this many issues (`gh issue list --limit 200`).
const REPO_LIMIT: usize = 200;
/// One page of a GraphQL connection or a REST list.
pub(super) const PAGE: usize = 100;
/// A REST list stops after this many pages, though each is full of pull requests.
const REST_PAGES: u32 = 10;
/// The issues one `ReadIssues` query asks for; a repository with more takes more queries.
pub(super) const ALIASES_PER_QUERY: usize = 100;
/// A project scope reads at most this many pages.
pub(super) const PROJECT_PAGES: usize = PROJECT_LIMIT / PAGE;

/// The kind of the calls of one read, and what they cost: a user-started read, or a probe
/// whose cost sets the poll interval (`GithubClient::note_probe_cost`).
#[derive(Debug)]
pub(super) struct Spent {
    /// The calls' kind.
    pub(super) kind: CallKind,
    /// The points spent so far: each GraphQL answer's `rateLimit.cost` (1 without one), and
    /// one per REST request.
    pub(super) cost: u32,
}

impl Spent {
    /// A read of `kind`, nothing spent yet.
    pub(super) fn new(kind: CallKind) -> Self {
        Self { kind, cost: 0 }
    }
}

/// One issue of a listing (an epic's tree, a search, a repository's open issues): its key,
/// its title, and what a probe reads of it.
#[derive(Debug, Clone)]
pub(super) struct Listed {
    pub(super) key: IssueKey,
    pub(super) title: String,
    /// Its state; `None` when the listing has none.
    pub(super) state: Option<IssueState>,
    /// When it last changed; `None` when the listing has none.
    pub(super) updated_at: Option<Timestamp>,
}

impl Listed {
    fn into_item(self) -> ScopeItem {
        ScopeItem::issue(self.key.repo, self.key.number, self.title)
    }
}

/// The Items of a scope as read, the project's iteration, and its board ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeRead {
    /// The Items, in the order GitHub lists them.
    pub items: Vec<ScopeItem>,
    /// The title of the first Item's iteration that has one; a project scope only.
    pub iteration: Option<String>,
    /// The ids the On Hold move takes; a project scope with a `Status` field only.
    pub board: Option<BoardIds>,
}

/// One Item of the scope as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeItem {
    /// The project item's node id; project scopes only.
    pub item_id: Option<String>,
    /// `owner/name` of an issue; none for a draft item or a pull request on the board.
    pub repo: Option<RepoName>,
    /// The issue's (or the board PR's) number; none for a draft.
    pub n: Option<u32>,
    /// Its title; a list scope's Item is titled by its ref until the issue is read.
    pub title: String,
    /// Its project fields; empty off a board.
    pub fields: BoardFields,
    /// The review search's PR it is; none for every other scope's Item. Its `n` is then a
    /// PR's number, so no issue key is made of it.
    pub review: Option<ReviewHit>,
}

impl ScopeItem {
    /// The Item as the Class table reads it.
    #[must_use]
    pub(crate) fn board_item(&self) -> BoardItem {
        BoardItem {
            repo: self.repo.clone(),
            n: self.n,
            title: self.title.clone(),
            fields: self.fields.clone(),
            review: self.review.clone(),
        }
    }

    /// Its issue; none for a draft, a board's PR or a review search's PR, whose number is no
    /// issue's (an issue read of it answers `NOT_FOUND`, which reads as gone).
    pub(crate) fn key(&self) -> Option<IssueKey> {
        if self.review.is_some() {
            return None;
        }
        Some(IssueKey {
            repo: self.repo.clone()?,
            number: self.n?,
        })
    }

    /// The review search's PR `hit`, as the Item it makes.
    pub(crate) fn review(hit: ReviewHit) -> Self {
        Self {
            item_id: None,
            repo: Some(hit.repo.clone()),
            n: Some(hit.n),
            title: hit.title.clone(),
            fields: BoardFields::default(),
            review: Some(hit),
        }
    }

    /// An issue's Item off a board.
    fn issue(repo: RepoName, n: u32, title: String) -> Self {
        Self {
            item_id: None,
            repo: Some(repo),
            n: Some(n),
            title,
            fields: BoardFields::default(),
            review: None,
        }
    }
}

/// Why a board read gave no answer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReadError {
    /// It fails for good: the reason.
    #[error("{0}")]
    Permanent(String),
    /// GitHub holds it back (a rate limit) or does not answer: retry once this state lifts.
    #[error("GitHub is not answering now: {0}")]
    Wait(GithubState),
}

/// What a Status move did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveOutcome {
    /// GitHub set the Status.
    Moved,
    /// The write guard logged it and sent nothing.
    Guarded,
}

/// The Items of a user-started read of `scope` (`readScope`). A list scope reads nothing:
/// its Items come from the refs, and the issue read gives their titles.
///
/// # Errors
/// [`ReadError::Permanent`] when the scope cannot be read (a view, a project, an epic or a
/// milestone that does not exist, an epic level of more than 50 sub-issues, a refusal);
/// [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn read_scope(client: &GithubClient, scope: &Source) -> Result<ScopeRead, ReadError> {
    read_scope_as(client, scope, CallKind::UserRead).await
}

/// [`read_scope`] with calls of `kind`: the start step's are a user's read, the poll's
/// reaction a probe's, which stops at the budget's reserve (Ruling B-T10e).
///
/// # Errors
/// As [`read_scope`].
pub async fn read_scope_as(
    client: &GithubClient,
    scope: &Source,
    kind: CallKind,
) -> Result<ScopeRead, ReadError> {
    let mut spent = Spent::new(kind);
    let off_board = |items| ScopeRead {
        items,
        iteration: None,
        board: None,
    };
    match scope {
        Source::Iteration { .. } | Source::View { .. } => {
            let (project, query, view) = scope.project().unwrap_or_default();
            read_project(client, project, query, view, &mut spent).await
        }
        Source::Epic { .. } | Source::Label { .. } => {
            let listed = listed_issues(client, scope, &mut spent).await?;
            Ok(off_board(
                listed.into_iter().map(Listed::into_item).collect(),
            ))
        }
        Source::List { refs } => refs
            .iter()
            .map(|reference| {
                let (repo, n) = reference_of(reference)?;
                Ok(ScopeItem::issue(repo, n, reference.clone()))
            })
            .collect::<Result<_, _>>()
            .map(off_board),
        Source::Reviews {} => review_requests(client, &mut spent)
            .await
            .map(|hits| off_board(hits.into_iter().map(ScopeItem::review).collect())),
    }
}

/// The issues an epic or a repository scope lists, in GitHub's order: an epic's tree, a
/// repository's search hits in that repository, or its open issues with the label and the
/// milestone. Another scope lists none.
///
/// # Errors
/// As [`read_scope`].
pub(super) async fn listed_issues(
    client: &GithubClient,
    scope: &Source,
    spent: &mut Spent,
) -> Result<Vec<Listed>, ReadError> {
    match scope {
        Source::Epic { reference } => read_epic(client, reference, spent).await,
        Source::Label {
            repo,
            label,
            milestone,
            search,
        } => {
            let repo = repo_of(repo)?;
            let named = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
            let (label, milestone) = (named(label), named(milestone));
            match named(search) {
                Some(search) => {
                    search_issues(
                        client,
                        &repo,
                        label.as_deref(),
                        milestone.as_deref(),
                        &search,
                        spent,
                    )
                    .await
                }
                None => {
                    list_issues(client, &repo, label.as_deref(), milestone.as_deref(), spent).await
                }
            }
        }
        Source::Iteration { .. }
        | Source::View { .. }
        | Source::List { .. }
        | Source::Reviews {} => Ok(Vec::new()),
    }
}

/// The issue facts of each issue Item (`readIssues`, `ISSUE_FIELDS`), one query per repository
/// (and per 100 issues): none for an issue the token cannot read. An alias
/// that does not resolve leaves the others' data.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when
/// it refuses the query or answers what does not read as an issue.
pub async fn read_issues(
    client: &GithubClient,
    items: &[ScopeItem],
) -> Result<BTreeMap<IssueKey, Option<Issue>>, ReadError> {
    let keys: Vec<IssueKey> = items.iter().filter_map(ScopeItem::key).collect();
    read_issues_of(client, &keys, CallKind::UserRead).await
}

/// The issue facts of each of `keys`, as [`read_issues`] reads them, with calls of `kind`
/// (the poll's reaction reads as a probe, Ruling B-T10e).
///
/// # Errors
/// As [`read_issues`].
pub async fn read_issues_of(
    client: &GithubClient,
    keys: &[IssueKey],
    kind: CallKind,
) -> Result<BTreeMap<IssueKey, Option<Issue>>, ReadError> {
    read_aliased_keys(client, &mut Spent::new(kind), &READ_ISSUES_READ, keys).await
}

/// The facts of the one issue `key` as [`read_issues`] reads them (a flow's preview, user-flow
/// P4 Task 3: its title and labels); none when GitHub knows no such issue.
///
/// # Errors
/// As [`read_issues`].
pub async fn read_issue(client: &GithubClient, key: &IssueKey) -> Result<Option<Issue>, ReadError> {
    let mut read = read_issues_of(client, std::slice::from_ref(key), CallKind::UserRead).await?;
    Ok(read.remove(key).flatten())
}

/// The numbers of `keys` per repository, each once, in order.
pub(crate) fn by_repo(keys: &[IssueKey]) -> BTreeMap<RepoName, Vec<u32>> {
    let mut by_repo: BTreeMap<RepoName, BTreeSet<u32>> = BTreeMap::new();
    for key in keys {
        by_repo
            .entry(key.repo.clone())
            .or_default()
            .insert(key.number);
    }
    by_repo
        .into_iter()
        .map(|(repo, numbers)| (repo, numbers.into_iter().collect()))
        .collect()
}

/// Sets a project item's Status (`updateProjectV2ItemFieldValue`): the On Hold move. Under
/// the write guard nothing is sent.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub does not apply it (an id that does not resolve, no
/// write access); [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn move_status(
    client: &GithubClient,
    project_id: &str,
    item_id: &str,
    field_id: &str,
    option_id: &str,
) -> Result<MoveOutcome, ReadError> {
    let variables = json!({
        "projectId": project_id,
        "itemId": item_id,
        "fieldId": field_id,
        "optionId": option_id,
    });
    let outcome = write_outcome(
        client,
        "MoveStatus",
        MOVE_STATUS,
        variables,
        |data| data["updateProjectV2ItemFieldValue"]["projectV2Item"]["id"].is_string(),
        || format!("the Status of {item_id} did not change"),
    )
    .await?;
    Ok(match outcome {
        WriteOutcome::Sent => MoveOutcome::Moved,
        WriteOutcome::Guarded => MoveOutcome::Guarded,
    })
}

/// The cards of the issue `key` (Ruling R25): each of its project items, in GitHub's order,
/// with its project's board ids. A card whose project has no `Status` field (or one of
/// another kind) is left out: no move can name it.
///
/// # Errors
/// [`ReadError::Permanent`] when GitHub answers no issue (the token cannot see it, or it does
/// not exist) or refuses the query; [`ReadError::Wait`] while GitHub is limited or unreachable.
pub async fn issue_cards(
    client: &GithubClient,
    key: &IssueKey,
    kind: CallKind,
) -> Result<Vec<IssueCard>, ReadError> {
    let (owner, name) = halves(&key.repo);
    let answer: GraphqlData<IssueData<CardsIssue>> = graphql_as(
        client,
        &mut Spent::new(kind),
        "IssueCards",
        ISSUE_CARDS,
        json!({ "owner": owner, "name": name, "number": key.number }),
    )
    .await?;
    let issue = issue_of(answer, &key.repo, key.number)?;
    Ok(issue
        .project_items
        .nodes
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let field = node.project.field?;
            Some(IssueCard {
                card: node.id,
                board: BoardIds {
                    project_id: node.project.id,
                    status_field_id: field.id?,
                    options: field
                        .options
                        .into_iter()
                        .map(|option| (option.name, option.id))
                        .collect(),
                },
            })
        })
        .collect())
}

/// `issue { projectItems { nodes { id project { id field } } } }`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardsIssue {
    project_items: Nodes<Option<CardNode>>,
}

#[derive(Deserialize)]
struct CardNode {
    id: String,
    project: CardProject,
}

#[derive(Deserialize)]
struct CardProject {
    id: String,
    field: Option<StatusField>,
}

// --- project ---------------------------------------------------------------------------------

/// `repositoryOwner { ... on ProjectV2Owner { projectV2 } }`: an owner that is neither an
/// organization nor a user answers `{}`, which reads as no project.
#[derive(Deserialize)]
pub(super) struct OwnerData<P> {
    #[serde(rename = "repositoryOwner")]
    pub(super) owner: Option<Owner<P>>,
}

#[derive(Deserialize)]
pub(super) struct Owner<P> {
    #[serde(rename = "projectV2")]
    pub(super) project: Option<P>,
}

#[derive(Deserialize)]
struct ViewProject {
    view: Option<View>,
}

#[derive(Deserialize)]
struct View {
    filter: Option<String>,
}

#[derive(Deserialize)]
struct ItemsProject {
    id: String,
    field: Option<StatusField>,
    items: Connection<Option<ProjectNode>>,
}

/// The `Status` field; another kind of field of that name answers `{}`.
#[derive(Deserialize)]
struct StatusField {
    id: Option<String>,
    #[serde(default)]
    options: Vec<StatusOption>,
}

#[derive(Deserialize)]
struct StatusOption {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Connection<T> {
    pub(super) page_info: PageInfo,
    pub(super) nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PageInfo {
    has_next_page: bool,
    #[serde(default)]
    end_cursor: Option<String>,
}

impl PageInfo {
    /// The cursor of the next page, when there is one.
    pub(super) fn next(self) -> Option<String> {
        self.end_cursor.filter(|_| self.has_next_page)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectNode {
    id: String,
    content: Option<Content>,
    field_values: FieldValues,
}

#[derive(Deserialize)]
struct FieldValues {
    nodes: Vec<Option<FieldValue>>,
}

/// A project item's content; a redacted one (the token cannot see it) has no type.
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum Content {
    Issue {
        number: u32,
        title: String,
        repository: Repository,
    },
    PullRequest {
        number: u32,
        title: String,
    },
    DraftIssue {
        title: String,
    },
    #[serde(other)]
    Other,
}

impl From<ProjectNode> for ScopeItem {
    /// As `projectItems` maps a listing: a pull request has a number and no repository.
    fn from(node: ProjectNode) -> Self {
        let values: Vec<FieldValue> = node.field_values.nodes.into_iter().flatten().collect();
        let (repo, n, title) = match node.content {
            Some(Content::Issue {
                number,
                title,
                repository,
            }) => (Some(repository.name_with_owner), Some(number), title),
            Some(Content::PullRequest { number, title }) => (None, Some(number), title),
            Some(Content::DraftIssue { title }) => (None, None, title),
            Some(Content::Other) | None => (None, None, String::new()),
        };
        Self {
            item_id: Some(node.id),
            repo,
            n,
            title,
            fields: project_entry(&values),
            review: None,
        }
    }
}

async fn read_project(
    client: &GithubClient,
    name: &str,
    query: Option<&str>,
    view: Option<u32>,
    spent: &mut Spent,
) -> Result<ScopeRead, ReadError> {
    let (owner, number) = project_of(name)?;
    let filter = project_filter(client, name, query, view, spent).await?;
    let mut items = Vec::new();
    let mut board = None;
    let mut after: Option<String> = None;
    // At most the pages the cap needs, whatever `hasNextPage` says (M2): a page of nulls,
    // or none at all, would otherwise page on for ever.
    for _ in 0..PROJECT_PAGES {
        let answer: GraphqlData<OwnerData<ItemsProject>> = graphql_as(
            client,
            spent,
            "ProjectItems",
            PROJECT_ITEMS,
            json!({ "owner": owner, "number": number, "query": filter, "after": after }),
        )
        .await?;
        let project = required(
            answer,
            |data| data.owner?.project,
            || format!("no project {name}"),
        )?;
        if board.is_none() {
            board = project.field.and_then(|field| {
                Some(BoardIds {
                    project_id: project.id.clone(),
                    status_field_id: field.id?,
                    options: field
                        .options
                        .into_iter()
                        .map(|option| (option.name, option.id))
                        .collect(),
                })
            });
        }
        let room = PROJECT_LIMIT - items.len();
        items.extend(
            project
                .items
                .nodes
                .into_iter()
                .flatten()
                .take(room)
                .map(ScopeItem::from),
        );
        after = project.items.page_info.next();
        if after.is_none() || items.len() >= PROJECT_LIMIT {
            break;
        }
    }
    let iteration = items.iter().find_map(|item| item.fields.iteration.clone());
    Ok(ScopeRead {
        items,
        iteration,
        board,
    })
}

/// The filter a project scope reads its items with: the scope's query, joined with the saved
/// filter of its view when it names one (`projectFilter`).
pub(super) async fn project_filter(
    client: &GithubClient,
    name: &str,
    query: Option<&str>,
    view: Option<u32>,
    spent: &mut Spent,
) -> Result<String, ReadError> {
    let (owner, number) = project_of(name)?;
    let Some(view) = view else {
        return Ok(query.unwrap_or_default().to_owned());
    };
    let answer: GraphqlData<OwnerData<ViewProject>> = graphql_as(
        client,
        spent,
        "ProjectView",
        PROJECT_VIEW,
        json!({ "owner": owner, "number": number, "view": view }),
    )
    .await?;
    let Some(found) = answer.data.and_then(|data| data.owner?.project?.view) else {
        return Err(ReadError::Permanent(format!(
            "no view {view} in project {name}"
        )));
    };
    Ok(view_query(found.filter.as_deref(), query))
}

// --- epic ------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct EpicData {
    repository: Option<EpicRepository>,
}

#[derive(Deserialize)]
struct EpicRepository {
    issue: Option<EpicNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EpicNode {
    number: u32,
    title: String,
    repository: Repository,
    #[serde(default)]
    state: Option<IssueState>,
    #[serde(default)]
    updated_at: Option<Timestamp>,
    #[serde(default)]
    sub_issues: Option<SubIssues>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubIssues {
    page_info: PageInfo,
    /// `null` for a sub-issue the token cannot see (one in a private repository).
    nodes: Vec<Option<EpicNode>>,
}

impl EpicNode {
    fn listed(&self) -> Listed {
        Listed {
            key: IssueKey {
                repo: self.repository.name_with_owner.clone(),
                number: self.number,
            },
            title: self.title.clone(),
            state: self.state,
            updated_at: self.updated_at.clone(),
        }
    }
}

/// The epic and its own sub-issues, each once, but those the token cannot see (`epicItems`).
/// One level only (issue #133): a sub-issue's own sub-issues, often in other repositories,
/// are not the epic's work and never join its batch. More than one page of sub-issues fails
/// the read: a silently cut epic would run part of the work.
async fn read_epic(
    client: &GithubClient,
    reference: &str,
    spent: &mut Spent,
) -> Result<Vec<Listed>, ReadError> {
    let (repo, number) = reference_of(reference)?;
    let (owner, name) = halves(&repo);
    let answer: GraphqlData<EpicData> = graphql_as(
        client,
        spent,
        "EpicTree",
        EPIC_TREE,
        json!({ "owner": owner, "name": name, "number": number }),
    )
    .await?;
    let Some(epic) = answer.data.and_then(|data| data.repository?.issue) else {
        return Err(ReadError::Permanent(format!("{reference} is not an issue")));
    };
    let Some(sub_issues) = epic.sub_issues.as_ref() else {
        return Ok(vec![epic.listed()]);
    };
    if sub_issues.page_info.has_next_page {
        return Err(ReadError::Permanent(format!(
            "{}#{} has more than 50 sub-issues; use a project or list scope",
            epic.repository.name_with_owner, epic.number
        )));
    }
    let mut seen = BTreeSet::new();
    Ok(std::iter::once(&epic)
        .chain(sub_issues.nodes.iter().flatten())
        .map(EpicNode::listed)
        .filter(|listed| seen.insert(listed.key.clone()))
        .collect())
}

// --- repository ------------------------------------------------------------------------------

#[derive(Deserialize)]
struct RestIssue {
    number: u32,
    title: String,
    #[serde(default)]
    updated_at: Option<Timestamp>,
    /// Present on a pull request: the REST issue list holds both.
    #[serde(default)]
    pull_request: Option<Value>,
}

#[derive(Deserialize)]
struct RestMilestone {
    number: u32,
    title: String,
}

/// The open issues with the label and the milestone, over REST, paged until a short page
/// (`issueListArgs`). Each page is sent with its last `etag`; a `304` answers the kept body.
/// A user's read and a probe build the same URLs ([`issue_list_query`]), so the probe of an
/// unchanged repository is answered `304`, for nothing.
async fn list_issues(
    client: &GithubClient,
    repo: &RepoName,
    label: Option<&str>,
    milestone: Option<&str>,
    spent: &mut Spent,
) -> Result<Vec<Listed>, ReadError> {
    let milestone = match milestone {
        Some(milestone) => Some(milestone_number(client, repo, milestone, spent).await?),
        None => None,
    };
    let path = format!("/repos/{repo}/issues");
    let mut items = Vec::new();
    for page in 1..=REST_PAGES {
        let query = issue_list_query(label, milestone.as_deref(), page);
        let query: Vec<(&str, &str)> = query
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let issues: Vec<RestIssue> = rest_list(client, &path, &query, spent).await?;
        let full = issues.len() >= PAGE;
        items.extend(
            issues
                .into_iter()
                .filter(|issue| issue.pull_request.is_none())
                .map(|issue| Listed {
                    key: IssueKey {
                        repo: repo.clone(),
                        number: issue.number,
                    },
                    title: issue.title,
                    state: Some(IssueState::Open),
                    updated_at: issue.updated_at,
                }),
        );
        if items.len() >= REPO_LIMIT {
            items.truncate(REPO_LIMIT);
            break;
        }
        if !full {
            break;
        }
    }
    Ok(items)
}

/// The query of one page of a repository's open issues: the one place its URL is built, so
/// the etag memory (keyed on the exact URL) answers a probe as it answers the read.
fn issue_list_query(
    label: Option<&str>,
    milestone: Option<&str>,
    page: u32,
) -> Vec<(&'static str, String)> {
    let mut query = vec![("state", "open".to_owned())];
    query.extend(label.map(|label| ("labels", label.to_owned())));
    query.extend(milestone.map(|milestone| ("milestone", milestone.to_owned())));
    query.extend([("per_page", PAGE.to_string()), ("page", page.to_string())]);
    query
}

/// The number the REST filter takes for a milestone: as given when it is one, else the number
/// of the milestone of that title (in any state, ignoring case, as `gh` matches it).
async fn milestone_number(
    client: &GithubClient,
    repo: &RepoName,
    milestone: &str,
    spent: &mut Spent,
) -> Result<String, ReadError> {
    if !milestone.is_empty() && milestone.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(milestone.to_owned());
    }
    let path = format!("/repos/{repo}/milestones");
    let per_page = PAGE.to_string();
    for page in 1..=REST_PAGES {
        let page = page.to_string();
        let query = [
            ("state", "all"),
            ("per_page", per_page.as_str()),
            ("page", page.as_str()),
        ];
        let milestones: Vec<RestMilestone> = rest_list(client, &path, &query, spent).await?;
        let full = milestones.len() >= PAGE;
        if let Some(found) = milestones
            .iter()
            .find(|found| found.title.to_lowercase() == milestone.to_lowercase())
        {
            return Ok(found.number.to_string());
        }
        if !full {
            break;
        }
    }
    Err(ReadError::Permanent(format!(
        "no milestone \"{milestone}\" in {repo}"
    )))
}

#[derive(Deserialize)]
struct SearchData {
    search: Connection<Option<SearchNode>>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum SearchNode {
    #[serde(rename_all = "camelCase")]
    Issue {
        number: u32,
        title: String,
        repository: Repository,
        #[serde(default)]
        state: Option<IssueState>,
        #[serde(default)]
        updated_at: Option<Timestamp>,
    },
    #[serde(other)]
    Other,
}

/// The text of a search of `repo`'s open issues (a label batch's search, and Pick issues):
/// `repo:<r> is:issue is:open`, then `assignee:@me` with `assigned_to_me`, `label:"<l>"`,
/// `milestone:"<m>"` and the `words`, each when given and not empty. A `"` in a label or a
/// milestone is dropped: it would end the quoted name (P3 Task 8 fix round 1, M1).
pub(super) fn issue_search(
    repo: &RepoName,
    assigned_to_me: bool,
    label: Option<&str>,
    milestone: Option<&str>,
    words: Option<&str>,
) -> String {
    let quoted = |text: Option<&str>| {
        text.map(|text| text.replace('"', "").trim().to_owned())
            .filter(|text| !text.is_empty())
    };
    let mut text = format!("repo:{repo} is:issue is:open");
    if assigned_to_me {
        text.push_str(" assignee:@me");
    }
    if let Some(label) = quoted(label) {
        let _ = write!(text, " label:\"{label}\"");
    }
    if let Some(milestone) = quoted(milestone) {
        let _ = write!(text, " milestone:\"{milestone}\"");
    }
    if let Some(words) = words.map(str::trim).filter(|words| !words.is_empty()) {
        let _ = write!(text, " {words}");
    }
    text
}

/// The open issues a search finds in `repo`, over GraphQL, up to 200. The search's text can
/// name another repository (`… OR repo:globex/api`): a hit there is not the scope's.
async fn search_issues(
    client: &GithubClient,
    repo: &RepoName,
    label: Option<&str>,
    milestone: Option<&str>,
    search: &str,
    spent: &mut Spent,
) -> Result<Vec<Listed>, ReadError> {
    let text = issue_search(repo, false, label, milestone, Some(search));
    let mut items = Vec::new();
    let mut after: Option<String> = None;
    // At most the pages the cap needs, whatever `hasNextPage` says (M2).
    for _ in 0..REPO_LIMIT / PAGE {
        let answer: GraphqlData<SearchData> = graphql_as(
            client,
            spent,
            "SearchIssues",
            SEARCH_ISSUES,
            json!({ "query": text, "after": after }),
        )
        .await?;
        let Some(data) = answer.data else {
            return Err(ReadError::Permanent(first_error(&answer.errors, || {
                format!("the search of {repo} answered nothing")
            })));
        };
        let room = REPO_LIMIT - items.len();
        items.extend(
            data.search
                .nodes
                .into_iter()
                .flatten()
                .filter_map(|node| match node {
                    SearchNode::Issue {
                        number,
                        title,
                        repository,
                        state,
                        updated_at,
                    } if repository.name_with_owner == *repo => Some(Listed {
                        key: IssueKey {
                            repo: repo.clone(),
                            number,
                        },
                        title,
                        state,
                        updated_at,
                    }),
                    SearchNode::Issue { .. } | SearchNode::Other => None,
                })
                .take(room),
        );
        after = data.search.page_info.next();
        if after.is_none() || items.len() >= REPO_LIMIT {
            break;
        }
    }
    Ok(items)
}

// --- issues ----------------------------------------------------------------------------------

const READ_ISSUES_READ: AliasedRead = AliasedRead {
    operation: "ReadIssues",
    template: READ_ISSUES,
    prefix: "i",
    field: "issue",
    fragment: "IssueFields",
    mark: "#",
    whole: "the issues of",
    null_repository: NullRepository::NoNodes,
};

/// What a read of numbers by alias does with a `null` repository.
#[derive(Clone, Copy)]
pub(super) enum NullRepository {
    /// Each number has no node.
    NoNodes,
    /// An error, never "no such issues": a caller would read it as no open blocker (and propose
    /// opening one there).
    Fails,
}

/// One read of numbers by alias ([`read_aliased`]).
pub(super) struct AliasedRead {
    pub(super) operation: &'static str,
    pub(super) template: &'static str,
    /// `<prefix><n>`: the alias and the variable of the number `n`.
    pub(super) prefix: &'static str,
    /// `issue` or `pullRequest`.
    pub(super) field: &'static str,
    /// The fragment each alias selects.
    pub(super) fragment: &'static str,
    /// Between a repository and a number in a node's "does not read".
    pub(super) mark: &'static str,
    /// What leads "<repo> answered nothing".
    pub(super) whole: &'static str,
    pub(super) null_repository: NullRepository,
}

#[derive(Deserialize)]
struct AliasedData {
    repository: Option<serde_json::Map<String, Value>>,
}

/// Each of `numbers` in `repo` with its node, none when it does not resolve, one query per 100.
pub(super) async fn read_aliased<T: DeserializeOwned>(
    client: &GithubClient,
    spent: &mut Spent,
    read: &AliasedRead,
    repo: &RepoName,
    numbers: &[u32],
) -> Result<Vec<(u32, Option<T>)>, ReadError> {
    let (prefix, mark) = (read.prefix, read.mark);
    let mut nodes = Vec::with_capacity(numbers.len());
    for chunk in numbers.chunks(ALIASES_PER_QUERY) {
        let (query, variables) = aliased(read, repo, chunk);
        let answer: GraphqlData<AliasedData> =
            graphql_as(client, spent, read.operation, &query, variables).await?;
        let Some(data) = answer.data else {
            return Err(ReadError::Permanent(first_error(&answer.errors, || {
                format!("{} {repo} answered nothing", read.whole)
            })));
        };
        let mut found = match (data.repository, read.null_repository) {
            (Some(found), _) => found,
            (None, NullRepository::NoNodes) => serde_json::Map::new(),
            (None, NullRepository::Fails) => {
                return Err(ReadError::Permanent(first_error(&answer.errors, || {
                    format!("{repo} does not resolve")
                })));
            }
        };
        for &number in chunk {
            let node = match found.remove(&format!("{prefix}{number}")) {
                None | Some(Value::Null) => None,
                Some(value) => Some(serde_json::from_value(value).map_err(|error| {
                    ReadError::Permanent(format!("{repo}{mark}{number} does not read: {error}"))
                })?),
            };
            nodes.push((number, node));
        }
    }
    Ok(nodes)
}

/// [`read_aliased`] of `keys`, per repository: none for an issue the token cannot read.
pub(super) async fn read_aliased_keys<T: DeserializeOwned>(
    client: &GithubClient,
    spent: &mut Spent,
    read: &AliasedRead,
    keys: &[IssueKey],
) -> Result<BTreeMap<IssueKey, Option<T>>, ReadError> {
    let mut nodes = BTreeMap::new();
    for (repo, numbers) in by_repo(keys) {
        for (number, node) in read_aliased(client, spent, read, &repo, &numbers).await? {
            let repo = repo.clone();
            nodes.insert(IssueKey { repo, number }, node);
        }
    }
    Ok(nodes)
}

/// `read`'s query from its template: one variable and one alias
/// `<prefix><n>: <field>(number: $<prefix><n>) { ...<fragment> }` per number, filled into the
/// template's two marked lines (numbers only, never text), and its variables.
fn aliased(read: &AliasedRead, repo: &RepoName, numbers: &[u32]) -> (String, Value) {
    let (prefix, field, fragment) = (read.prefix, read.field, read.fragment);
    let (owner, name) = halves(repo);
    let mut declared = String::new();
    let mut aliases = String::new();
    let mut variables = serde_json::Map::new();
    variables.insert("owner".to_owned(), json!(owner));
    variables.insert("name".to_owned(), json!(name));
    for number in numbers {
        let _ = write!(declared, ", ${prefix}{number}: Int!");
        let _ = writeln!(
            aliases,
            "{prefix}{number}: {field}(number: ${prefix}{number}) {{ ...{fragment} }}"
        );
        variables.insert(format!("{prefix}{number}"), json!(number));
    }
    let query = read
        .template
        .replace("# {variables}", &declared)
        .replace("# {aliases}", &aliases);
    (query, Value::Object(variables))
}

// --- shared ----------------------------------------------------------------------------------

/// A GraphQL read of `spent`'s kind, its cost added to `spent`.
pub(super) async fn graphql_as<R: DeserializeOwned>(
    client: &GithubClient,
    spent: &mut Spent,
    operation: &'static str,
    query: &str,
    variables: Value,
) -> Result<GraphqlData<R>, ReadError> {
    let answer = client
        .graphql(operation, query, variables, spent.kind)
        .await
        .map_err(|error| failed(client, error))?;
    spent.cost = spent.cost.saturating_add(answer.cost.unwrap_or(1));
    Ok(answer)
}

/// A REST read of a list, of `spent`'s kind, new or the kept body of a `304`; one request
/// added to `spent`.
async fn rest_list<T: DeserializeOwned>(
    client: &GithubClient,
    path: &str,
    query: &[(&str, &str)],
    spent: &mut Spent,
) -> Result<Vec<T>, ReadError> {
    let body = client
        .rest_get(path, query, spent.kind)
        .await
        .map_err(|error| failed(client, error))?
        .into_body();
    spent.cost = spent.cost.saturating_add(1);
    serde_json::from_value(body)
        .map_err(|error| ReadError::Permanent(format!("{path} does not read: {error}")))
}

/// A client error as the board read reports it: a limit or no answer waits, in the state the
/// client publishes (the HUD's notice); a refusal or an answer that does not read fails.
pub(super) fn failed(client: &GithubClient, error: GithubError) -> ReadError {
    match error {
        GithubError::Limited { resource, until } | GithubError::Reserved { resource, until } => {
            match client.state().borrow().clone() {
                GithubState::Ok => ReadError::Wait(GithubState::Limited {
                    resource: resource.as_str().to_owned(),
                    until,
                }),
                state => ReadError::Wait(state),
            }
        }
        GithubError::Unreachable { .. } | GithubError::NoToken(_) => {
            match client.state().borrow().clone() {
                GithubState::Ok => ReadError::Wait(GithubState::Unreachable {
                    since: client.now(),
                    reason: error.to_string(),
                }),
                state => ReadError::Wait(state),
            }
        }
        GithubError::Refused { .. } | GithubError::Shape(_) => {
            ReadError::Permanent(error.to_string())
        }
    }
}

/// The first GraphQL error's message, else `otherwise`.
pub(super) fn first_error(errors: &[GraphqlError], otherwise: impl FnOnce() -> String) -> String {
    errors
        .first()
        .map(|error| error.message.clone())
        .filter(|message| !message.is_empty())
        .unwrap_or_else(otherwise)
}

/// `owner/number` of a project scope (`scope_errors` checked it before the read).
pub(super) fn project_of(name: &str) -> Result<(&str, u32), ReadError> {
    name.split_once('/')
        .and_then(|(owner, number)| Some((owner, number.parse().ok()?)))
        .filter(|(owner, _)| !owner.is_empty())
        .ok_or_else(|| ReadError::Permanent("project: owner/number".to_owned()))
}

/// `owner/repo#n` of an epic or a list.
pub(super) fn reference_of(reference: &str) -> Result<(RepoName, u32), ReadError> {
    reference
        .split_once('#')
        .and_then(|(repo, number)| Some((RepoName::new(repo).ok()?, number.parse().ok()?)))
        .ok_or_else(|| ReadError::Permanent("ref: owner/repo#n".to_owned()))
}

fn repo_of(repo: &str) -> Result<RepoName, ReadError> {
    RepoName::new(repo).map_err(|_| ReadError::Permanent("repo: owner/repo".to_owned()))
}

/// `(owner, name)` of a repository; a `RepoName` always has both.
pub(super) fn halves(repo: &RepoName) -> (&str, &str) {
    repo.as_str().split_once('/').unwrap_or((repo.as_str(), ""))
}
