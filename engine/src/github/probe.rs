//! The probe while a Run waits (spec §2, "Cheap change detection"; §3, Polling): one cheap
//! look at the scope, as [`BoardProbe`] lines, through the [`GithubClient`] with
//! [`CallKind::Probe`], so it never spends the budget's reserve. Its cost (the points of its
//! GraphQL answers, one per REST request) sets the poll interval
//! ([`GithubClient::note_probe_cost`]).
//!
//! | Scope | The probe |
//! | --- | --- |
//! | `project` | `ProbeProject` (each item's Status and its issue's `updatedAt`, by 100 to 500) |
//! | `epic` | the `EpicTree` read |
//! | `repo` with a label or a milestone | the REST list the read sends, at the same URLs, so the etag memory answers `304` |
//! | `repo` with a search | `SearchIssues`, its hits in the scope's repository only |
//! | `list` | `ProbeIssues` of the listed issues |
//! | `reviews` | the review search itself (`ReviewRequests`): a line per PR, its head and draft state |
//!
//! Then, in every scope, `ProbeIssues` for the blockers of each held Item: On Hold, or blocked
//! or chained on an open blocker (issue #30), whether or not its Setup moves cards.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::board::{
    AliasedRead, Connection, NullRepository, OwnerData, PROJECT_PAGES, ReadError, Spent,
    graphql_as, listed_issues, project_filter, project_of, read_aliased_keys, reference_of,
};
use super::pr::pull_lines;
use super::reviews::review_requests;
use super::{GithubClient, required};
use crate::domain::review_items::ReviewHit;
use crate::domain::{
    BoardProbe, CallKind, IssueKey, IssueState, PrKey, RepoName, Repository, Resource, Source,
    Timestamp, probe_resource,
};

const PROBE_PROJECT: &str = include_str!("queries/probe_project.graphql");
const PROBE_ISSUES: &str = include_str!("queries/probe_issues.graphql");

/// The board's Status field, by name.
const STATUS: &str = "Status";

/// One probe of `scope`; `held` are the Items whose blockers it probes too (On Hold, or
/// blocked or chained on an open blocker, issue #30), in any scope. Its cost is recorded for
/// the poll interval.
///
/// # Errors
/// As the reads: [`ReadError::Wait`] while GitHub is limited (a probe stops at the reserve)
/// or unreachable; [`ReadError::Permanent`] when it refuses the probe.
pub async fn probe_scope(
    client: &GithubClient,
    scope: &Source,
    held: &[IssueKey],
) -> Result<BoardProbe, ReadError> {
    Ok(probe_with_pulls(client, scope, held, &[]).await?.probe)
}

/// What [`probe_with_pulls`] saw: the scope's lines with each followed PR's line added, and
/// why each repository whose PR lines did not read failed (the scope's lines stand: a
/// `ProbePulls` that fails never fails the probe, and one repository's never the others').
#[derive(Debug)]
pub struct Probed {
    /// The lines.
    pub probe: BoardProbe,
    /// Each repository whose PR lines did not read, with why: none of its PR lines is in
    /// `probe`; every other repository's are.
    pub unread: BTreeMap<RepoName, ReadError>,
    /// The review search's PRs, whole: the poll's reaction takes them as the scope, so a
    /// second search cannot list other PRs than the lines this probe holds. Empty for every
    /// other source.
    pub reviews: Vec<ReviewHit>,
}

/// [`probe_scope`], then one `ProbePulls` per repository of the followed PRs `pulls` (Plan
/// 3A), with [`CallKind::Probe`] too. Their cost is folded into the probe's when the scope is
/// probed on GraphQL's budget, so the poll interval spreads both.
///
/// # Errors
/// As [`probe_scope`]; a repository whose PR lines did not read is in [`Probed::unread`].
pub async fn probe_with_pulls(
    client: &GithubClient,
    scope: &Source,
    held: &[IssueKey],
    pulls: &[PrKey],
) -> Result<Probed, ReadError> {
    let mut spent = Spent::new(CallKind::Probe);
    let mut probe = BoardProbe::default();
    let mut reviews = Vec::new();
    match scope {
        Source::Iteration { .. } | Source::View { .. } => {
            let (project, query, view) = scope.project().unwrap_or_default();
            probe_project(client, project, query, view, &mut probe, &mut spent).await?;
        }
        Source::Epic { .. } | Source::Label { .. } => {
            for listed in listed_issues(client, scope, &mut spent).await? {
                probe.item(listed.key, listed.state.map(state_word), listed.updated_at);
            }
        }
        Source::Reviews {} => {
            reviews = review_requests(client, &mut spent).await?;
            for hit in &reviews {
                probe.review(hit);
            }
        }
        Source::List { refs } => {
            let keys = refs
                .iter()
                .map(|reference| {
                    let (repo, number) = reference_of(reference)?;
                    Ok(IssueKey { repo, number })
                })
                .collect::<Result<Vec<_>, ReadError>>()?;
            for (key, issue) in
                read_aliased_keys::<ProbedIssue>(client, &mut spent, &PROBE_ISSUES_READ, &keys)
                    .await?
            {
                match issue {
                    Some(issue) => probe.item(key, Some(state_word(issue.state)), issue.updated_at),
                    None => probe.item(key, None, None),
                }
            }
        }
    }
    // Issue #30: the blockers of each held Item, whatever the scope (a list's or an epic's
    // blocked Item is watched as a project's is).
    for (key, issue) in
        read_aliased_keys::<ProbedIssue>(client, &mut spent, &PROBE_ISSUES_READ, held).await?
    {
        let Some(issue) = issue else { continue };
        let blockers = issue.blocked_by.nodes.into_iter().map(|blocker| {
            let key = IssueKey {
                repo: blocker.repository.name_with_owner,
                number: blocker.number,
            };
            (key, blocker.state)
        });
        probe.hold(&key, blockers);
    }
    let resource = probe_resource(scope);
    let mut pulled = Spent::new(CallKind::Probe);
    let unread = pull_lines_of(client, pulls, &mut probe, &mut pulled).await;
    if resource == Resource::Graphql {
        spent.cost = spent.cost.saturating_add(pulled.cost);
    }
    client.note_probe_cost(resource, spent.cost);
    Ok(Probed {
        probe,
        unread,
        reviews,
    })
}

/// The lines of the followed PRs `pulls` alone (3B-U6): what the poll reads while a resumed Run's
/// board does not read, so its PR follow goes on. A repository whose read fails is returned with
/// why, as in [`probe_with_pulls`].
pub(crate) async fn probe_pulls_only(client: &GithubClient, pulls: &[PrKey]) -> Probed {
    let mut probe = BoardProbe::default();
    let mut spent = Spent::new(CallKind::Probe);
    let unread = pull_lines_of(client, pulls, &mut probe, &mut spent).await;
    Probed {
        probe,
        unread,
        reviews: Vec::new(),
    }
}

/// The line of each followed PR of `pulls` into `probe`, one `ProbePulls` per repository: a
/// PR that does not resolve has none. A repository whose read fails has no PR line in
/// `probe` and is returned with why; the others' lines read still (final review I6).
async fn pull_lines_of(
    client: &GithubClient,
    pulls: &[PrKey],
    probe: &mut BoardProbe,
    spent: &mut Spent,
) -> BTreeMap<RepoName, ReadError> {
    let mut by_repo: BTreeMap<&RepoName, Vec<&PrKey>> = BTreeMap::new();
    for pull in pulls {
        by_repo.entry(&pull.repo).or_default().push(pull);
    }
    let mut unread = BTreeMap::new();
    for (repo, keys) in by_repo {
        let numbers: Vec<u32> = keys.iter().map(|key| key.number).collect();
        let lines = match pull_lines(client, repo, &numbers, spent).await {
            Ok(lines) => lines,
            Err(error) => {
                unread.insert(repo.clone(), error);
                continue;
            }
        };
        for key in keys {
            if let Some(line) = lines.get(&key.number) {
                probe.pull(key.item.clone(), key.number, line);
            }
        }
    }
    unread
}

/// An issue's state as a probe line writes it, as GraphQL does.
fn state_word(state: IssueState) -> String {
    match state {
        IssueState::Open => "OPEN",
        IssueState::Closed => "CLOSED",
    }
    .to_owned()
}

#[derive(Deserialize)]
struct ProbedProject {
    items: Connection<Option<ProbedItem>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbedItem {
    content: Option<ProbedContent>,
    field_values: ProbedValues,
}

/// A project item's content: an issue is probed; a pull request, a draft or one the token
/// cannot see is not an Item the probe follows.
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum ProbedContent {
    #[serde(rename_all = "camelCase")]
    Issue {
        number: u32,
        repository: Repository,
        #[serde(default)]
        state: Option<IssueState>,
        #[serde(default)]
        updated_at: Option<Timestamp>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct ProbedValues {
    nodes: Vec<Option<ProbedValue>>,
}

/// A field value: the probe selects the single-select ones, the others answer their type
/// alone.
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum ProbedValue {
    #[serde(rename = "ProjectV2ItemFieldSingleSelectValue")]
    SingleSelect {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        field: Option<ProbedField>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct ProbedField {
    #[serde(default)]
    name: Option<String>,
}

impl ProbedValues {
    /// The Status option's name, if the item has one.
    fn status(&self) -> Option<String> {
        self.nodes.iter().flatten().find_map(|value| match value {
            ProbedValue::SingleSelect {
                name,
                field: Some(ProbedField { name: Some(field) }),
            } if field == STATUS => name.clone(),
            ProbedValue::SingleSelect { .. } | ProbedValue::Other => None,
        })
    }
}

/// Each issue item of the project as `filter` (the read's) finds it, with its Status and its
/// `updatedAt`, paged as the read pages.
async fn probe_project(
    client: &GithubClient,
    name: &str,
    query: Option<&str>,
    view: Option<u32>,
    probe: &mut BoardProbe,
    spent: &mut Spent,
) -> Result<(), ReadError> {
    let (owner, number) = project_of(name)?;
    let filter = project_filter(client, name, query, view, spent).await?;
    let mut after: Option<String> = None;
    for _ in 0..PROJECT_PAGES {
        let answer = graphql_as::<OwnerData<ProbedProject>>(
            client,
            spent,
            "ProbeProject",
            PROBE_PROJECT,
            serde_json::json!({ "owner": owner, "number": number, "query": filter, "after": after }),
        )
        .await?;
        let project = required(
            answer,
            |data| data.owner?.project,
            || format!("no project {name}"),
        )?;
        for item in project.items.nodes.into_iter().flatten() {
            let status = item.field_values.status();
            if let Some(ProbedContent::Issue {
                number,
                repository,
                state,
                updated_at,
            }) = item.content
            {
                let key = IssueKey {
                    repo: repository.name_with_owner,
                    number,
                };
                // An item without a Status is probed by its issue's state, as off a board.
                probe.item(key, status.or(state.map(state_word)), updated_at);
            }
        }
        after = project.items.page_info.next();
        if after.is_none() {
            break;
        }
    }
    Ok(())
}

const PROBE_ISSUES_READ: AliasedRead = AliasedRead {
    operation: "ProbeIssues",
    template: PROBE_ISSUES,
    prefix: "i",
    field: "issue",
    fragment: "ProbeFields",
    mark: "#",
    whole: "the probe of",
    null_repository: NullRepository::NoNodes,
};

/// What `ProbeIssues` reads of one issue.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbedIssue {
    state: IssueState,
    #[serde(default)]
    updated_at: Option<Timestamp>,
    blocked_by: ProbedBlockers,
}

#[derive(Deserialize)]
struct ProbedBlockers {
    nodes: Vec<ProbedBlocker>,
}

#[derive(Deserialize)]
struct ProbedBlocker {
    number: u32,
    state: IssueState,
    repository: Repository,
}
