//! Pick issues and the source preview (D13), two reads the user starts in the HUD and waits
//! for: no state changes, and each answers at once (a rate limit is an answer, never a wait).
//!
//! - [`pick_issues`]: a connected repository's open issues for Add work's Pick issues, one
//!   search (`PickIssues`, [`pick_query`]: `repo:<r> is:issue is:open`, then `assignee:@me`,
//!   `label:`, `milestone:` and the text), at most [`PICK_LIMIT`], `more` when more matched.
//! - [`preview`]: what a New batch source covers, in words ([`Preview`]): an epic's sub-issues,
//!   a repository's open issues with a label (a milestone, a search), a board's current
//!   iteration or a saved view, a hand-picked list; a source that does not read is
//!   [`Previewed::NotASource`], with what Jarvis read.

use serde::Deserialize;
use serde_json::json;

use super::board::{
    ReadError, Spent, first_error, graphql_as, issue_search, listed_issues, read_scope_as,
    reference_of,
};
use super::{GithubClient, GraphqlData};
use crate::domain::{CallKind, GithubState, IssueKey, RepoName, Repository, Source};

const PICK_ISSUES: &str = include_str!("queries/pick_issues.graphql");

/// The most issues one Pick issues read lists.
pub const PICK_LIMIT: usize = 50;

/// What Pick issues filters on: each `None` (or empty) is no filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickFilter {
    /// Words the issues hold.
    pub search: Option<String>,
    /// Only issues assigned to the token's user.
    pub assigned_to_me: bool,
    /// Only issues with this label.
    pub label: Option<String>,
    /// Only issues of this milestone, by title.
    pub milestone: Option<String>,
}

/// One open issue Pick issues found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    /// The issue.
    pub key: IssueKey,
    /// Its title.
    pub title: String,
    /// Its labels.
    pub labels: Vec<String>,
    /// Its first assignee's login.
    pub assignee: Option<String>,
}

/// What Pick issues read: the issues in GitHub's order, and whether more matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedList {
    /// At most [`PICK_LIMIT`] issues.
    pub issues: Vec<Picked>,
    /// More issues matched than those listed.
    pub more: bool,
}

/// The search text of Pick issues in `repo` with `filter` (`board::issue_search`, the label
/// batch's too): `repo:<r> is:issue is:open`, then `assignee:@me`, `label:"<l>"`,
/// `milestone:"<m>"` and the words, each when given. A `"` in a label or a milestone is dropped.
#[must_use]
pub fn pick_query(repo: &RepoName, filter: &PickFilter) -> String {
    issue_search(
        repo,
        filter.assigned_to_me,
        filter.label.as_deref(),
        filter.milestone.as_deref(),
        filter.search.as_deref(),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PickData {
    search: PickSearch,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PickSearch {
    issue_count: u64,
    nodes: Vec<Option<PickNode>>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum PickNode {
    Issue {
        number: u32,
        title: String,
        repository: Repository,
        labels: Names<Label>,
        assignees: Names<Login>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Names<T> {
    nodes: Vec<T>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

/// The open issues of `repo` that `filter` finds, at most [`PICK_LIMIT`] (see the module's
/// doc): one search, a user's read.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when it
/// refuses the search.
pub async fn pick_issues(
    client: &GithubClient,
    repo: &RepoName,
    filter: &PickFilter,
) -> Result<PickedList, ReadError> {
    let mut spent = Spent::new(CallKind::UserRead);
    let answer: GraphqlData<PickData> = graphql_as(
        client,
        &mut spent,
        "PickIssues",
        PICK_ISSUES,
        json!({ "query": pick_query(repo, filter), "first": PICK_LIMIT }),
    )
    .await?;
    let Some(data) = answer.data else {
        return Err(ReadError::Permanent(first_error(&answer.errors, || {
            format!("the search of {repo} answered nothing")
        })));
    };
    let found = data.search.nodes.len();
    let issues: Vec<Picked> = data
        .search
        .nodes
        .into_iter()
        .flatten()
        .filter_map(|node| match node {
            PickNode::Issue {
                number,
                title,
                repository,
                labels,
                assignees,
            } if repository.name_with_owner == *repo => Some(Picked {
                key: IssueKey {
                    repo: repo.clone(),
                    number,
                },
                title,
                labels: labels.nodes.into_iter().map(|label| label.name).collect(),
                assignee: assignees.nodes.into_iter().next().map(|user| user.login),
            }),
            PickNode::Issue { .. } | PickNode::Other => None,
        })
        .take(PICK_LIMIT)
        .collect();
    let more = data.search.issue_count > u64::try_from(found).unwrap_or(u64::MAX);
    Ok(PickedList { issues, more })
}

/// What a source covers, in words (D13, board 4.3): "epic #40 · 9 sub-issues in acme/demo",
/// "label bug · 14 open issues", "iteration 12 · 6 Items", "view 3 of acme/6 · 4 Items",
/// "2 issues in acme/demo".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// What Jarvis understood, in words.
    pub understood: String,
    /// How many Items it covers.
    pub count: u32,
    /// Its repository, when it has one.
    pub repo: Option<RepoName>,
    /// The Reviews source's: how many repositories the listed PRs are in; none for any other.
    pub repos: Option<u32>,
    /// The Reviews source's: how many draft PRs request the review and get no row until they
    /// are marked ready; none for any other.
    pub drafts: Option<u32>,
    /// The Reviews source's first PRs, no draft, in GitHub's order (board R.1); empty for any
    /// other.
    pub rows: Vec<ReviewRequest>,
}

/// One PR of the Reviews source's preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRequest {
    /// Its repository.
    pub repo: RepoName,
    /// Its number.
    pub number: u32,
    /// Its title.
    pub title: String,
    /// Its author's login; a bot's ends in `[bot]`.
    pub author: String,
}

/// How many PRs the Reviews preview lists (board R.1): the rest is a count.
const REVIEW_PREVIEW_ROWS: usize = 5;

/// What a source preview came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Previewed {
    /// The source reads.
    Read(Preview),
    /// It is no source: "Not a source: <what Jarvis read>. Give an issue, an epic, a board link
    /// or a label." ([`not_a_source`]).
    NotASource(String),
    /// GitHub refused the read: "No access: <GitHub's reason>" ([`no_access`]; spec §5.4, P4
    /// Task 6).
    NoAccess(String),
    /// GitHub holds the read back now (a rate limit, no answer).
    Wait(GithubState),
}

/// The words of a source that does not read, naming `what` Jarvis read (board 4.3).
#[must_use]
pub fn not_a_source(what: &str) -> String {
    format!("Not a source: {what}. Give an issue, an epic, a board link or a label.")
}

/// `n` and the word for one, `s` added for any other number.
fn counted(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// What Jarvis read of `source` when it names it: an epic's or a list's ref, a repository, a
/// board, a board's view.
#[must_use]
pub fn what_was_read(source: &Source) -> String {
    match source {
        Source::Epic { reference } => reference.clone(),
        Source::Label { repo, .. } => repo.clone(),
        Source::Iteration { project, .. } => project.clone(),
        Source::View { project, view, .. } => format!("{project} view {view}"),
        Source::List { refs } => refs.join(" "),
        Source::Reviews {} => "the PRs that request your review".to_owned(),
    }
}

/// The words of what a label source filters on: `label <l>`, `milestone <m>`, `"<words>"`, joined
/// by ", "; "open issues" alone with none.
fn label_words(label: Option<&str>, milestone: Option<&str>, search: Option<&str>) -> String {
    fn named(text: Option<&str>) -> Option<&str> {
        text.map(str::trim).filter(|text| !text.is_empty())
    }
    let mut parts = Vec::new();
    if let Some(label) = named(label) {
        parts.push(format!("label {label}"));
    }
    if let Some(milestone) = named(milestone) {
        parts.push(format!("milestone {milestone}"));
    }
    if let Some(search) = named(search) {
        parts.push(format!("\"{search}\""));
    }
    parts.join(", ")
}

/// The words of a board's iteration: its title's number as "iteration <n>" ("Iteration 12" reads
/// "iteration 12"), another title as "iteration <title>", "the current iteration" with none.
fn iteration_words(title: Option<&str>) -> String {
    match title.map(str::trim).filter(|title| !title.is_empty()) {
        Some(title) => {
            let lower = title.to_lowercase();
            match lower.strip_prefix("iteration") {
                Some(rest) => format!("iteration {}", rest.trim()),
                None => format!("iteration {title}"),
            }
        }
        None => "the current iteration".to_owned(),
    }
}

/// The count of `n` read Items, for the wire.
fn count_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// What `source` covers (see the module's doc): a user's read, answered at once.
pub async fn preview(client: &GithubClient, source: &Source) -> Previewed {
    let read = match source {
        Source::Epic { reference } => preview_epic(client, source, reference).await,
        Source::Label {
            repo,
            label,
            milestone,
            search,
        } => {
            let mut spent = Spent::new(CallKind::UserRead);
            listed_issues(client, source, &mut spent)
                .await
                .map(|listed| {
                    let what =
                        label_words(label.as_deref(), milestone.as_deref(), search.as_deref());
                    let issues = counted(listed.len(), "open issue");
                    Preview {
                        understood: if what.is_empty() {
                            issues
                        } else {
                            format!("{what} · {issues}")
                        },
                        count: count_of(listed.len()),
                        repo: RepoName::new(repo).ok(),
                        ..Preview::default()
                    }
                })
        }
        Source::Iteration { .. } | Source::View { .. } => {
            read_scope_as(client, source, CallKind::UserRead)
                .await
                .map(|read| {
                    let what = match source {
                        Source::View { project, view, .. } => format!("view {view} of {project}"),
                        _ => iteration_words(read.iteration.as_deref()),
                    };
                    Preview {
                        understood: format!("{what} · {}", counted(read.items.len(), "Item")),
                        count: count_of(read.items.len()),
                        repo: None,
                        ..Preview::default()
                    }
                })
        }
        Source::List { refs } => preview_list(refs),
        Source::Reviews {} => read_scope_as(client, source, CallKind::UserRead)
            .await
            .map(|read| reviews_preview(&read.items)),
    };
    previewed(source, read)
}

/// What a preview's `read` of `source` comes to: a source Jarvis cannot read itself (an epic
/// or a list line that names no issue, a repository that is no `owner/name`) is "Not a source"
/// ([`not_a_source`]); one GitHub refused says GitHub's reason ([`no_access`], spec §5.4, P4
/// Task 6); a read GitHub holds back waits.
fn previewed(source: &Source, read: Result<Preview, ReadError>) -> Previewed {
    match read {
        Ok(preview) => Previewed::Read(preview),
        Err(ReadError::Wait(state)) => Previewed::Wait(state),
        Err(ReadError::Permanent(reason)) if malformed(source) => {
            tracing::info!(reason, "a source preview does not read");
            Previewed::NotASource(not_a_source(&what_was_read(source)))
        }
        Err(ReadError::Permanent(reason)) => {
            tracing::info!(reason, "GitHub refused a source preview");
            Previewed::NoAccess(no_access(&reason))
        }
    }
}

/// Whether Jarvis cannot read `source` itself, before any call: an epic's ref or a list's line
/// that names no issue, an empty list, a label source's repository that is no `owner/name`.
fn malformed(source: &Source) -> bool {
    match source {
        Source::Epic { reference } => reference_of(reference).is_err(),
        Source::List { refs } => preview_list(refs).is_err(),
        Source::Label { repo, .. } => RepoName::new(repo).is_err(),
        Source::Iteration { .. } | Source::View { .. } | Source::Reviews {} => false,
    }
}

/// How many of the review search's `items` are no draft: a draft asks no review yet, so the
/// Reviews batch lists none (`board::rows_of`), and its preview counts none.
fn ready_for_review(items: &[super::board::ScopeItem]) -> usize {
    items
        .iter()
        .filter(|item| !item.review.as_ref().is_some_and(|hit| hit.draft))
        .count()
}

/// The Reviews source's preview of the search's `items`: the PRs that are no draft (the batch
/// lists no draft, `board::rows_of`) counted with their repositories, the first
/// [`REVIEW_PREVIEW_ROWS`] of them, and the drafts counted apart.
fn reviews_preview(items: &[super::board::ScopeItem]) -> Preview {
    let hits: Vec<&crate::domain::review_items::ReviewHit> = items
        .iter()
        .filter_map(|item| item.review.as_ref())
        .collect();
    let ready: Vec<_> = hits.iter().filter(|hit| !hit.draft).collect();
    let mut repos: Vec<&RepoName> = Vec::new();
    for hit in &ready {
        if !repos.contains(&&hit.repo) {
            repos.push(&hit.repo);
        }
    }
    let count = ready_for_review(items);
    Preview {
        understood: reviews_words(count),
        count: count_of(count),
        repo: None,
        repos: Some(count_of(repos.len())),
        drafts: Some(count_of(hits.len() - ready.len())),
        rows: ready
            .iter()
            .take(REVIEW_PREVIEW_ROWS)
            .map(|hit| ReviewRequest {
                repo: hit.repo.clone(),
                number: hit.n,
                title: hit.title.clone(),
                author: hit.author.clone(),
            })
            .collect(),
    }
}

/// The words of the Reviews source's preview: how many open PRs request the user's review.
fn reviews_words(n: usize) -> String {
    if n == 1 {
        "1 PR requests your review".to_owned()
    } else {
        format!("{n} PRs request your review")
    }
}

/// The words of a source GitHub refused to read: "No access: <GitHub's reason>" (board 4.1's
/// FAILS, spec §5.4: the code host's reason).
#[must_use]
pub fn no_access(reason: &str) -> String {
    format!("No access: {reason}")
}

/// An epic's preview: its sub-issues (every level the tree reads), the epic itself left out.
async fn preview_epic(
    client: &GithubClient,
    source: &Source,
    reference: &str,
) -> Result<Preview, ReadError> {
    let (repo, number) = reference_of(reference)?;
    let mut spent = Spent::new(CallKind::UserRead);
    let listed = listed_issues(client, source, &mut spent).await?;
    let subs = listed.len().saturating_sub(1);
    Ok(Preview {
        understood: format!("epic #{number} · {} in {repo}", counted(subs, "sub-issue")),
        count: count_of(subs),
        repo: Some(repo),
        ..Preview::default()
    })
}

/// A hand-picked list's preview, read from its refs alone: "<n> issues in <repo>" when they
/// share one repository, else "<n> issues".
///
/// # Errors
/// A ref that is no `owner/repo#n`.
fn preview_list(refs: &[String]) -> Result<Preview, ReadError> {
    let mut repos: Vec<RepoName> = Vec::new();
    for reference in refs {
        let (repo, _) = reference_of(reference)?;
        if !repos.contains(&repo) {
            repos.push(repo);
        }
    }
    if refs.is_empty() {
        return Err(ReadError::Permanent("an empty list".to_owned()));
    }
    let issues = counted(refs.len(), "issue");
    let (understood, repo) = match repos.as_slice() {
        [one] => (format!("{issues} in {one}"), Some(one.clone())),
        _ => (issues, None),
    };
    Ok(Preview {
        understood,
        count: count_of(refs.len()),
        repo,
        ..Preview::default()
    })
}

#[cfg(test)]
mod tests {
    use super::{
        PickFilter, Previewed, ReadError, counted, iteration_words, label_words, not_a_source,
        pick_query, preview_list, previewed, ready_for_review, reviews_preview,
    };
    use crate::domain::{RepoName, Source};

    /// The Reviews preview counts no draft PR: the batch would list none.
    #[test]
    fn the_reviews_preview_counts_no_draft() {
        let hit = |n: u32, draft: bool| crate::domain::review_items::ReviewHit {
            repo: RepoName::new("acme/api").unwrap(),
            n,
            title: format!("Change {n}"),
            created_at: crate::domain::Timestamp::new("2026-12-07T09:00:00.000Z").unwrap(),
            head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
            base: "main".to_owned(),
            draft,
            head_in_fork: Some(false),
            author: "teammate-a".to_owned(),
            author_is_bot: false,
        };
        let items = [
            super::super::board::ScopeItem::review(hit(1, false)),
            super::super::board::ScopeItem::review(hit(2, true)),
        ];
        assert_eq!(ready_for_review(&items), 1);
    }

    /// Board R.1's preview: the requests counted with no draft, their repositories, the drafts
    /// that get no row, and the first five PRs in GitHub's order.
    #[test]
    fn the_reviews_preview_lists_the_first_prs_their_repositories_and_the_drafts() {
        let hit = |repo: &str, n: u32, draft: bool| crate::domain::review_items::ReviewHit {
            repo: RepoName::new(repo).unwrap(),
            n,
            title: format!("Change {n}"),
            created_at: crate::domain::Timestamp::new("2026-12-07T09:00:00.000Z").unwrap(),
            head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
            base: "main".to_owned(),
            draft,
            head_in_fork: Some(false),
            author: if n.is_multiple_of(2) {
                "dependabot[bot]"
            } else {
                "teammate-a"
            }
            .to_owned(),
            author_is_bot: n.is_multiple_of(2),
        };
        let items: Vec<_> = [
            hit("acme/api", 482, false),
            hit("acme/web-app", 415, false),
            hit("acme/api", 9, true),
            hit("acme/engine-core", 324, false),
            hit("acme/docs-site", 88, false),
            hit("acme/api", 497, false),
            hit("acme/web-app", 7, true),
            hit("acme/api", 501, false),
        ]
        .into_iter()
        .map(super::super::board::ScopeItem::review)
        .collect();

        let preview = reviews_preview(&items);

        assert_eq!(preview.understood, "6 PRs request your review");
        assert_eq!(preview.count, 6);
        assert_eq!((preview.repos, preview.drafts), (Some(4), Some(2)));
        let rows: Vec<(String, u32, &str)> = preview
            .rows
            .iter()
            .map(|row| (row.repo.to_string(), row.number, row.author.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("acme/api".to_owned(), 482, "dependabot[bot]"),
                ("acme/web-app".to_owned(), 415, "teammate-a"),
                ("acme/engine-core".to_owned(), 324, "dependabot[bot]"),
                ("acme/docs-site".to_owned(), 88, "dependabot[bot]"),
                ("acme/api".to_owned(), 497, "teammate-a"),
            ]
        );
        assert_eq!(preview.rows[0].title, "Change 482");
    }

    #[test]
    fn issues_list_builds_the_search() {
        let repo = RepoName::new("acme/demo").unwrap();
        assert_eq!(
            pick_query(&repo, &PickFilter::default()),
            "repo:acme/demo is:issue is:open"
        );
        let filter = PickFilter {
            search: Some(" export csv ".to_owned()),
            assigned_to_me: true,
            label: Some("good \"first\" issue".to_owned()),
            milestone: Some("v2".to_owned()),
        };
        assert_eq!(
            pick_query(&repo, &filter),
            "repo:acme/demo is:issue is:open assignee:@me label:\"good first issue\" milestone:\"v2\" export csv"
        );
        let empty = PickFilter {
            search: Some("  ".to_owned()),
            label: Some(String::new()),
            ..PickFilter::default()
        };
        assert_eq!(pick_query(&repo, &empty), "repo:acme/demo is:issue is:open");
    }

    #[test]
    fn the_preview_words_count_and_name() {
        assert_eq!(counted(1, "sub-issue"), "1 sub-issue");
        assert_eq!(counted(9, "sub-issue"), "9 sub-issues");
        assert_eq!(label_words(Some("bug"), None, None), "label bug");
        assert_eq!(
            label_words(Some("bug"), Some("v2"), Some("csv")),
            "label bug, milestone v2, \"csv\""
        );
        assert_eq!(iteration_words(Some("Iteration 12")), "iteration 12");
        assert_eq!(iteration_words(Some("Sprint A")), "iteration Sprint A");
        assert_eq!(iteration_words(None), "the current iteration");
        let list = preview_list(&["acme/demo#4".to_owned(), "acme/demo#5".to_owned()]).unwrap();
        assert_eq!(list.understood, "2 issues in acme/demo");
        let mixed = preview_list(&["acme/demo#4".to_owned(), "acme/api#5".to_owned()]).unwrap();
        assert_eq!((mixed.understood.as_str(), mixed.repo), ("2 issues", None));
        assert!(preview_list(&["acme/demo".to_owned()]).is_err());
    }

    /// P3's gap (Task 8 M7, spec §5.4 "No access: the code host's reason"): a source GitHub
    /// refuses to read says GitHub's reason; one Jarvis cannot read itself is "Not a source".
    #[test]
    fn no_access_says_the_code_hosts_reason() {
        let refused = || {
            Err(ReadError::Permanent(
                "Could not resolve to a Repository with the name 'globex/secret'.".to_owned(),
            ))
        };
        let board = Source::Iteration {
            project: "globex/9".to_owned(),
            query: None,
            view: None,
        };
        assert_eq!(
            previewed(&board, refused()),
            Previewed::NoAccess(
                "No access: Could not resolve to a Repository with the name 'globex/secret'."
                    .to_owned()
            )
        );
        let epic = Source::Epic {
            reference: "globex/secret#3".to_owned(),
        };
        assert!(matches!(
            previewed(&epic, refused()),
            Previewed::NoAccess(_)
        ));
        let no_number = Source::Epic {
            reference: "globex/secret".to_owned(),
        };
        assert_eq!(
            previewed(&no_number, refused()),
            Previewed::NotASource(not_a_source("globex/secret"))
        );
    }

    #[test]
    fn a_bad_source_says_what_it_read() {
        assert_eq!(
            not_a_source("acme/demo#999"),
            "Not a source: acme/demo#999. Give an issue, an epic, a board link or a label."
        );
    }
}
