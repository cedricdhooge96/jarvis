//! The review search of the Review desk: the open PRs that request the user's review, in every
//! repository, as [`ReviewHit`]s (`ReviewRequests`). The search text is a `variables` value.
//!
//! A search that did not read every page fails: an incomplete listing would read as PRs that
//! left the search, and the poll counts a PR missing from two complete reads as a withdrawn
//! request. A draft is kept here; the Class table gives it no row (`domain::board`).
//!
//! One PR's read for a review item ([`pr_files`], [`pr_input`], `ReviewPrInput`): what the
//! change facts and the quick read are made from. A commit is GitHub's signed one for its author
//! only when GitHub says the signature is valid and GitHub made it: an author name or email is a
//! field any person with push access sets. A label list longer than one page fails the read: a
//! security label it did not hold must not read as none.

use serde::Deserialize;
use serde_json::json;

use super::GithubClient;
use super::board::{Connection, PAGE, ReadError, Spent, first_error, graphql_as, halves};
use crate::domain::change_facts::{ChangeType, ChangedFile, PrCommit, PrFiles};
use crate::domain::pr_facts::{CheckCounts, CommitNode, check_counts};
use crate::domain::review_items::ReviewHit;
use crate::domain::{CallKind, Nodes, RepoName, Repository, Timestamp};

const REVIEW_REQUESTS: &str = include_str!("queries/review_requests.graphql");
const REVIEW_PR_INPUT: &str = include_str!("queries/review_pr_input.graphql");

/// The search text: every open PR, of a repository that is not archived, that asks the
/// viewer (or one of the viewer's teams: GitHub resolves them, the engine does not know them).
pub(crate) const REVIEW_SEARCH: &str = "is:pr is:open review-requested:@me archived:false";

/// GitHub's search lists at most 1000 results: ten pages of [`PAGE`].
const SEARCH_PAGES: usize = 10;

/// GitHub's suffix of a bot's login in REST and on the web; GraphQL's `login` lacks it.
const BOT_SUFFIX: &str = "[bot]";

/// Every PR the review search lists, in GitHub's order; drafts too.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable, on any page;
/// [`ReadError::Permanent`] when GitHub refuses the search, or it lists more than its 1000.
pub(super) async fn review_requests(
    client: &GithubClient,
    spent: &mut Spent,
) -> Result<Vec<ReviewHit>, ReadError> {
    let mut hits = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..SEARCH_PAGES {
        let answer = graphql_as::<SearchData>(
            client,
            spent,
            "ReviewRequests",
            REVIEW_REQUESTS,
            json!({ "query": REVIEW_SEARCH, "first": PAGE, "after": after }),
        )
        .await?;
        let Some(data) = answer.data else {
            return Err(ReadError::Permanent(first_error(&answer.errors, || {
                "the review search answered nothing".to_owned()
            })));
        };
        let viewer = data.viewer.map(|viewer| viewer.login);
        hits.extend(hits_of(data.search.nodes, viewer.as_deref()));
        after = data.search.page_info.next();
        if after.is_none() {
            return Ok(hits);
        }
    }
    Err(ReadError::Permanent(
        "more PRs request your review than GitHub's search lists".to_owned(),
    ))
}

/// The PRs of one page: a node that is no PR (an issue, one the token cannot see) is dropped,
/// and so is a PR of `viewer`'s own. A team's request can list it, but no author reviews their
/// PR, and a review item on it would cap the follow of the Item that opened it.
fn hits_of(
    nodes: Vec<Option<SearchNode>>,
    viewer: Option<&str>,
) -> impl Iterator<Item = ReviewHit> + '_ {
    nodes
        .into_iter()
        .flatten()
        .filter_map(move |node| match node {
            SearchNode::PullRequest(pr) => {
                let by_viewer = viewer.is_some_and(|viewer| {
                    pr.author
                        .as_ref()
                        .is_some_and(|author| author.login == viewer)
                });
                (!by_viewer).then(|| pr.into_hit())
            }
            SearchNode::Other => None,
        })
}

#[derive(Deserialize)]
struct SearchData {
    search: Connection<Option<SearchNode>>,
    /// Absent from the recorded golden answer, which predates the field.
    #[serde(default)]
    viewer: Option<Viewer>,
}

#[derive(Deserialize)]
struct Viewer {
    login: String,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum SearchNode {
    PullRequest(Box<SearchPr>),
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPr {
    number: u32,
    #[serde(default)]
    title: Option<String>,
    created_at: Timestamp,
    repository: Repository,
    head_ref_oid: String,
    base_ref_name: String,
    is_draft: bool,
    #[serde(default)]
    is_cross_repository: Option<bool>,
    #[serde(default)]
    author: Option<Author>,
}

#[derive(Deserialize)]
struct Author {
    #[serde(rename = "__typename")]
    typename: String,
    login: String,
}

/// GitHub's login of a user whose account is gone.
const GHOST: &str = "ghost";

impl SearchPr {
    fn into_hit(self) -> ReviewHit {
        let is_bot = self
            .author
            .as_ref()
            .is_some_and(|author| author.typename == "Bot");
        let login = self
            .author
            .map_or_else(|| GHOST.to_owned(), |author| author.login);
        // The suffix makes the login the one REST and the trusted-bot list name.
        let author = if is_bot && !login.ends_with(BOT_SUFFIX) {
            format!("{login}{BOT_SUFFIX}")
        } else {
            login
        };
        ReviewHit {
            repo: self.repository.name_with_owner,
            n: self.number,
            title: self.title.unwrap_or_default(),
            created_at: self.created_at,
            head: self.head_ref_oid,
            base: self.base_ref_name,
            draft: self.is_draft,
            head_in_fork: self.is_cross_repository,
            author,
            author_is_bot: is_bot,
        }
    }
}

/// What the quick read is given of a PR beyond its change facts' read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrInputRead {
    /// The files, the commits, the body and the labels, as [`pr_files`] reads them.
    pub(crate) files: PrFiles,
    /// The title.
    pub(crate) title: String,
    /// The head's checks.
    pub(crate) checks: CheckCounts,
}

/// The change facts' read of `repo#number` (`ReviewPrInput`): its head, files, commits, body and
/// labels. A read the user's Start or a reader's read asked for.
///
/// # Errors
/// [`ReadError::Wait`] while GitHub is limited or unreachable; [`ReadError::Permanent`] when it
/// answers no PR, refuses the query, or lists more labels than one page.
pub(crate) async fn pr_files(
    client: &GithubClient,
    repo: &RepoName,
    number: u32,
) -> Result<PrFiles, ReadError> {
    pr_input(client, repo, number).await.map(|read| read.files)
}

/// [`pr_files`] with the title and the head's checks: the quick read's input.
///
/// # Errors
/// As [`pr_files`].
pub(crate) async fn pr_input(
    client: &GithubClient,
    repo: &RepoName,
    number: u32,
) -> Result<PrInputRead, ReadError> {
    let (owner, name) = halves(repo);
    let answer = graphql_as::<InputData>(
        client,
        &mut Spent::new(CallKind::UserRead),
        "ReviewPrInput",
        REVIEW_PR_INPUT,
        json!({ "owner": owner, "name": name, "number": number }),
    )
    .await?;
    let pr = answer
        .data
        .and_then(|data| data.repository?.pull_request)
        .ok_or_else(|| {
            ReadError::Permanent(format!(
                "{repo}#{number}: {}",
                first_error(&answer.errors, || "not a PR this token can read".to_owned())
            ))
        })?;
    pr.into_read()
        .map_err(|reason| ReadError::Permanent(format!("{repo}#{number}: {reason}")))
}

#[derive(Deserialize)]
struct InputData {
    repository: Option<InputRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InputRepository {
    pull_request: Option<InputPr>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InputPr {
    head_ref_oid: String,
    changed_files: u32,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: Option<String>,
    labels: Paged<Label>,
    files: Paged<WireFile>,
    pr_commits: Paged<WireCommitNode>,
    #[serde(default)]
    commits: Nodes<CommitNode>,
}

/// A connection read with its one page's `hasNextPage`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Paged<T> {
    page_info: HasNext,
    #[serde(default = "Vec::new")]
    nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HasNext {
    has_next_page: bool,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFile {
    path: String,
    additions: u32,
    deletions: u32,
    change_type: String,
}

#[derive(Deserialize)]
struct WireCommitNode {
    commit: WireCommit,
}

#[derive(Deserialize)]
struct WireCommit {
    #[serde(default)]
    message: String,
    #[serde(default)]
    signature: Option<Signature>,
    #[serde(default)]
    author: Option<GitActor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Signature {
    is_valid: bool,
    was_signed_by_git_hub: bool,
    #[serde(default)]
    signer: Option<Viewer>,
}

/// The account GitHub signs with for a commit it made for its author (a bot's commit, a commit
/// in the web page).
const WEB_FLOW: &str = "web-flow";

#[derive(Deserialize)]
struct GitActor {
    #[serde(default)]
    user: Option<Viewer>,
}

impl InputPr {
    fn into_read(self) -> Result<PrInputRead, String> {
        if self.labels.page_info.has_next_page {
            return Err("more labels than one page: the labels are not read whole".to_owned());
        }
        let checks = check_counts(self.commits.nodes.first().map(|node| &node.commit));
        let files = PrFiles {
            head: self.head_ref_oid,
            changed_files: self.changed_files,
            files: self
                .files
                .nodes
                .into_iter()
                .map(WireFile::into_file)
                .collect(),
            commits_complete: !self.pr_commits.page_info.has_next_page,
            commits: self
                .pr_commits
                .nodes
                .into_iter()
                .map(|node| node.commit.into_commit())
                .collect(),
            body: self.body.unwrap_or_default(),
            labels: self
                .labels
                .nodes
                .into_iter()
                .map(|label| label.name)
                .collect(),
        };
        Ok(PrInputRead {
            files,
            title: self.title,
            checks,
        })
    }
}

impl WireFile {
    fn into_file(self) -> ChangedFile {
        // A change type GitHub adds later reads as a rename: its kind is then "other", so an
        // unknown word never admits a read by rule.
        let change_type = serde_json::from_value(serde_json::Value::String(self.change_type))
            .unwrap_or(ChangeType::Renamed);
        ChangedFile {
            path: self.path,
            additions: self.additions,
            deletions: self.deletions,
            change_type,
        }
    }
}

impl WireCommit {
    fn into_commit(self) -> PrCommit {
        let author_login = self
            .author
            .and_then(|author| author.user)
            .map(|user| user.login);
        // Fail closed: a signature GitHub made with any other key is no GitHub signature.
        let signed_by_github = self.signature.is_some_and(|signature| {
            signature.is_valid
                && signature.was_signed_by_git_hub
                && signature
                    .signer
                    .is_some_and(|signer| signer.login == WEB_FLOW)
        });
        PrCommit {
            message: self.message,
            signed_by_github_for: author_login.clone().filter(|_| signed_by_github),
            author_login,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{SearchData, hits_of};
    use crate::domain::review_items::ReviewHit;

    const GOLDEN: &str =
        include_str!("../../../fixtures/github/search-review-requests.graphql.json");

    /// A hit's repository, number, author, bot, draft and fork state.
    type Seen<'a> = (String, u32, &'a str, bool, bool, Option<bool>);

    fn golden_hits() -> Vec<ReviewHit> {
        let envelope: Value = serde_json::from_str(GOLDEN).unwrap();
        let data: SearchData =
            serde_json::from_value(envelope["responses"][0]["body"]["data"].clone()).unwrap();
        hits_of(data.search.nodes, None).collect()
    }

    /// The shape GitHub answered (Task 2 Step 4, made anonymous): a bot's login gains `[bot]`,
    /// an issue node is dropped, a draft and a fork's PR are kept with what they are.
    #[test]
    fn the_recorded_search_reads_as_hits() {
        let hits = golden_hits();
        let seen: Vec<Seen<'_>> = hits
            .iter()
            .map(|hit| {
                (
                    hit.repo.as_str().to_owned(),
                    hit.n,
                    hit.author.as_str(),
                    hit.author_is_bot,
                    hit.draft,
                    hit.head_in_fork,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (
                    "acme/api".to_owned(),
                    480,
                    "dependabot[bot]",
                    true,
                    false,
                    Some(false)
                ),
                (
                    "acme/api".to_owned(),
                    482,
                    "teammate-a",
                    false,
                    false,
                    Some(false)
                ),
                (
                    "acme/web-app".to_owned(),
                    75,
                    "teammate-b",
                    false,
                    false,
                    Some(true)
                ),
                (
                    "acme/web-app".to_owned(),
                    77,
                    "teammate-a",
                    false,
                    true,
                    Some(false)
                ),
            ]
        );
        assert!(hits.iter().all(|hit| hit.head.len() == 40));
    }

    /// A team request can list the user's own PR: the user cannot review it, so it is no hit.
    #[test]
    fn a_pr_of_the_viewer_is_no_hit() {
        let envelope: Value = serde_json::from_str(GOLDEN).unwrap();
        let data: SearchData =
            serde_json::from_value(envelope["responses"][0]["body"]["data"].clone()).unwrap();

        let numbers: Vec<u32> = hits_of(data.search.nodes, Some("teammate-a"))
            .map(|hit| hit.n)
            .collect();

        assert_eq!(numbers, [480, 75]);
    }

    // Task 9 fix round 1: the change facts read fails closed.

    use super::{InputPr, PrInputRead};

    /// A PR node of `ReviewPrInput` with one commit of `signature`, `labels_next` its labels'
    /// `hasNextPage`, and one file of `change_type`.
    fn input(
        signature: &Value,
        labels_next: bool,
        change_type: &str,
    ) -> Result<PrInputRead, String> {
        let node = serde_json::json!({
            "headRefOid": "48".repeat(20), "changedFiles": 1, "title": "Bump", "body": "",
            "labels": {"pageInfo": {"hasNextPage": labels_next}, "nodes": [{"name": "dependencies"}]},
            "files": {"pageInfo": {"hasNextPage": false}, "nodes": [
                {"path": "package.json", "additions": 1, "deletions": 1, "changeType": change_type}
            ]},
            "prCommits": {"pageInfo": {"hasNextPage": false}, "nodes": [{"commit": {
                "message": "Bump", "signature": signature,
                "author": {"user": {"login": "dependabot[bot]"}}
            }}]},
            "commits": {"nodes": []}
        });
        serde_json::from_value::<InputPr>(node).unwrap().into_read()
    }

    fn signed_for(signature: &Value) -> Option<String> {
        input(signature, false, "MODIFIED").unwrap().files.commits[0]
            .signed_by_github_for
            .clone()
    }

    #[test]
    fn only_a_valid_web_flow_signature_is_signed_by_github() {
        let signature = |valid: bool, by_github: bool, signer: Value| serde_json::json!({"isValid": valid, "wasSignedByGitHub": by_github, "signer": signer});
        let web_flow = serde_json::json!({"login": "web-flow"});
        assert_eq!(
            signed_for(&signature(true, true, web_flow.clone())).as_deref(),
            Some("dependabot[bot]")
        );
        assert_eq!(
            signed_for(&signature(false, true, web_flow)),
            None,
            "not valid"
        );
        assert_eq!(
            signed_for(&signature(
                true,
                true,
                serde_json::json!({"login": "teammate-a"})
            )),
            None,
            "another signer"
        );
        assert_eq!(
            signed_for(&signature(true, true, Value::Null)),
            None,
            "no signer"
        );
        assert_eq!(signed_for(&Value::Null), None, "no signature");
    }

    #[test]
    fn a_second_page_of_labels_is_an_error() {
        let read = input(&Value::Null, true, "MODIFIED");
        assert!(read.unwrap_err().starts_with("more labels than one page"));
    }

    #[test]
    fn an_unknown_change_type_reads_as_a_rename() {
        let read = input(&Value::Null, false, "TELEPORTED").unwrap();
        assert_eq!(
            read.files.files[0].change_type,
            crate::domain::change_facts::ChangeType::Renamed
        );
    }
}
