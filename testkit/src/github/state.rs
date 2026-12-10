//! What the fake GitHub answers: its served fixtures, its budgets, the scenario overrides and the
//! requests it saw. One `FakeState` behind the server's lock; no I/O but reading a fixture file.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{FixtureError, IssueEdit, RecordedRequest, Resource, Scenario, ScenarioError};

mod pulls;
mod split;

/// The operation the fake answers from its budget, not from a fixture.
const RATE_LIMIT_OPERATION: &str = "RateLimit";
/// The one mutation the fake knows: it moves a card's Status.
const MOVE_STATUS_OPERATION: &str = "MoveStatus";
/// The operation whose served pages a `MoveStatus` changes.
const PROJECT_ITEMS_OPERATION: &str = "ProjectItems";
/// The issue read by alias, whose fixtures also answer the probe's `ProbeIssues`.
const READ_ISSUES_OPERATION: &str = "ReadIssues";
/// The rating facts read, whose fixtures hold an issue's comments.
const READ_RATING_FACTS_OPERATION: &str = "ReadRatingFacts";
/// The issue node ids by alias, answered from the `ReadIssues` fixtures.
const ISSUE_IDS_OPERATION: &str = "IssueIds";
/// An issue's cards with their projects' Status fields, answered from the `ProjectItems` pages.
const ISSUE_CARDS_OPERATION: &str = "IssueCards";
/// A repository's id, issues and permission, for the served repositories.
const REPO_CHECK_OPERATION: &str = "RepoCheck";
/// An issue's comments, answered from the `ReadRatingFacts` fixtures.
const ISSUE_COMMENTS_OPERATION: &str = "IssueComments";
/// The comment mutation.
const ADD_COMMENT_OPERATION: &str = "AddComment";
/// The blocker link mutation (`addBlockedBy`).
const LINK_BLOCKER_OPERATION: &str = "LinkBlocker";
/// The assign mutation (`addAssigneesToAssignable`).
const ADD_ASSIGNEES_OPERATION: &str = "AddAssignees";
/// The query for the token's user: its node id and login.
const VIEWER_ID_OPERATION: &str = "ViewerId";
/// Pick from GitHub's list (user-flow P5, C10): the viewer's repositories, newest push first.
const VIEWER_REPOSITORIES_OPERATION: &str = "ViewerRepositories";
/// The new issue mutation.
const CREATE_ISSUE_OPERATION: &str = "CreateIssue";
/// Pick issues' search (D13), answered from the served issues.
const PICK_ISSUES_OPERATION: &str = "PickIssues";
/// The login of the token the fake serves (the stub `gh`'s): the author of an applied comment.
pub(super) const VIEWER: &str = "acme-demo";

/// The body of an answer lost after its request applied: what a proxy in front of GitHub
/// answers when GitHub's own answer does not reach it.
const LOST_ANSWER: &str = "<html><body><h1>502 Bad Gateway</h1></body></html>";

/// The fixtures that answer `operation`: the probe's queries select a subset of the board
/// read's and the issue read's data, in the same shape, so one copy of the board answers
/// both, and a control, an edit or a `MoveStatus` reaches the probe too (Ruling B-T10c).
fn served_by(operation: &str) -> &str {
    match operation {
        "ProbeProject" => PROJECT_ITEMS_OPERATION,
        "ProbeIssues" => READ_ISSUES_OPERATION,
        operation => operation,
    }
}
/// The control endpoint, never recorded and never rate limited.
const SCENARIO_PATH: &str = "/_fake/scenario";
/// The readout of what was sent and applied (`e2e-app`'s view of [`super::FakeGithub::requests`]
/// and [`super::FakeGithub::mutations`]), never recorded and never rate limited.
const RECORDED_PATH: &str = "/_fake/recorded";

const LIMIT: u32 = 5000;
/// GitHub's search budget: 30 requests a minute.
const SEARCH_LIMIT: u32 = 30;
const RESET_AFTER_SECS: u64 = 3600;

const SECONDARY_LIMIT_MESSAGE: &str = "You have exceeded a secondary rate limit. Please wait a few minutes before you try again. If you reach out to GitHub Support for help, please include the request ID 0000:0000:0000000:0000000:00000000.";
const SECONDARY_LIMIT_DOCS: &str = "https://docs.github.com/free-pro-team@latest/rest/overview/rate-limits-for-the-rest-api#about-secondary-rate-limits";
const PRIMARY_LIMIT_DOCS: &str =
    "https://docs.github.com/rest/overview/rate-limits-for-the-rest-api";

/// What GitHub is asked: a route and its fixture's key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Route {
    Graphql(String),
    Rest { method: String, path: String },
}

impl Route {
    pub(super) fn rest(method: &Method, path: &str) -> Self {
        Self::Rest {
            method: method.as_str().to_owned(),
            path: path.to_owned(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Envelope {
    graphql: Option<String>,
    rest: Option<String>,
    responses: Vec<Canned>,
    /// A `PrFacts` fixture's repository requires no review: its `reviewDecision` is `null`.
    #[serde(default, rename = "noRequiredReviews")]
    no_required_reviews: bool,
}

/// One recorded answer and the request keys it answers.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Canned {
    #[serde(default)]
    variables: Map<String, Value>,
    #[serde(default)]
    query: Map<String, Value>,
    /// The JSON answer; none for a `file` one.
    #[serde(default)]
    body: Value,
    /// A REST answer of raw bytes (a contents read with the raw media type): the file beside
    /// the fixture whose bytes it answers, with `contentType`.
    #[serde(default)]
    file: Option<String>,
    #[serde(default, rename = "contentType")]
    content_type: Option<String>,
    /// The bytes of `file`, read when the fixture is served.
    #[serde(skip)]
    bytes: Option<Arc<Vec<u8>>>,
    /// Its envelope's `noRequiredReviews`.
    #[serde(skip)]
    no_required_reviews: bool,
}

impl Canned {
    fn matches_variables(&self, variables: &Map<String, Value>) -> bool {
        self.variables.iter().all(|(key, expected)| {
            variables
                .get(key)
                .map_or(expected.is_null(), |actual| actual == expected)
        })
    }

    fn matches_query(&self, query: &[(String, String)]) -> bool {
        self.query.iter().all(|(key, expected)| {
            let actual = query.iter().find(|(name, _)| name == key);
            match (actual, expected) {
                (None, Value::Null) => true,
                (Some((_, actual)), Value::String(expected)) => actual == expected,
                _ => false,
            }
        })
    }

    /// The fixture's `rateLimit.cost`, else 1.
    fn cost(&self) -> u32 {
        self.body["data"]["rateLimit"]["cost"]
            .as_u64()
            .and_then(|cost| u32::try_from(cost).ok())
            .unwrap_or(1)
    }
}

pub(super) fn read_json(path: &Path) -> Result<Value, FixtureError> {
    let text = std::fs::read_to_string(path).map_err(|source| FixtureError::Read {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_str(&text).map_err(|source| FixtureError::Json {
        path: path.to_owned(),
        source,
    })
}

/// The route and responses of a fixture envelope; `NotServed` for any other JSON.
pub(super) fn served(path: &Path, value: Value) -> Result<(Route, Vec<Canned>), FixtureError> {
    if value.get("graphql").is_none() && value.get("rest").is_none() {
        return Err(FixtureError::NotServed {
            path: path.to_owned(),
        });
    }
    let envelope: Envelope =
        serde_json::from_value(value).map_err(|source| FixtureError::Json {
            path: path.to_owned(),
            source,
        })?;
    let route = match (envelope.graphql, envelope.rest) {
        (Some(operation), None) => Route::Graphql(operation),
        (None, Some(route)) => {
            let bad = || FixtureError::BadRoute {
                path: path.to_owned(),
                route: route.clone(),
            };
            let (method, rest_path) = route.split_once(' ').ok_or_else(bad)?;
            if method != "GET" || !rest_path.starts_with('/') {
                return Err(bad());
            }
            Route::rest(&Method::GET, rest_path)
        }
        _ => {
            return Err(FixtureError::NotServed {
                path: path.to_owned(),
            });
        }
    };
    let no_required_reviews = envelope.no_required_reviews;
    let mut responses = Vec::new();
    for canned in envelope.responses {
        let bytes = match &canned.file {
            Some(file) => {
                let beside = path.parent().unwrap_or(Path::new(".")).join(file);
                let bytes = std::fs::read(&beside).map_err(|source| FixtureError::Read {
                    path: beside.clone(),
                    source,
                })?;
                Some(Arc::new(bytes))
            }
            None => None,
        };
        responses.push(Canned {
            bytes,
            no_required_reviews,
            ..canned
        });
    }
    Ok((route, responses))
}

/// One request as the fake reads it.
pub(super) struct Incoming {
    method: Method,
    path: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body: Bytes,
}

impl Incoming {
    pub(super) fn new(parts: &Parts, body: Bytes) -> Self {
        Self {
            method: parts.method.clone(),
            path: parts.uri.path().to_owned(),
            query: decode_query(parts.uri.query().unwrap_or("")),
            headers: parts
                .headers
                .iter()
                .map(|(name, value)| {
                    (
                        name.as_str().to_owned(),
                        String::from_utf8_lossy(value.as_bytes()).into_owned(),
                    )
                })
                .collect(),
            body,
        }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn recorded(&self) -> RecordedRequest {
        RecordedRequest {
            method: self.method.as_str().to_owned(),
            path: self.path.clone(),
            query: self.query.clone(),
            headers: self.headers.clone(),
            body: serde_json::from_slice(&self.body).ok(),
        }
    }
}

pub(super) fn decode_query(query: &str) -> Vec<(String, String)> {
    form_urlencoded::parse(query.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

/// An answer before its rate-limit headers.
pub(super) struct Answer {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            headers: vec![("content-type", "application/json; charset=utf-8".to_owned())],
            body: body.to_string().into_bytes(),
        }
    }

    /// GitHub's REST error body.
    fn message(status: u16, message: &str, documentation_url: &str) -> Self {
        Self::json(
            status,
            &json!({ "message": message, "documentation_url": documentation_url, "status": status.to_string() }),
        )
    }

    fn raw(status: u16, body: String) -> Self {
        let content_type = if serde_json::from_str::<Value>(&body).is_ok() {
            "application/json; charset=utf-8"
        } else {
            "text/html; charset=utf-8"
        };
        Self {
            status,
            headers: vec![("content-type", content_type.to_owned())],
            body: body.into_bytes(),
        }
    }

    /// The fake's own refusal: a test asked for something no fixture serves.
    fn fake_refusal(status: u16, message: &str) -> Self {
        eprintln!("fake-github: {message}");
        Self::json(
            status,
            &json!({ "message": format!("fake-github: {message}") }),
        )
    }

    pub(super) fn into_response(self) -> Response {
        let mut builder = Response::builder().status(self.status);
        for (name, value) in self.headers {
            builder = builder.header(name, value);
        }
        builder
            .body(Body::from(self.body))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
    }
}

#[derive(Debug, Clone, Copy)]
struct Budget {
    limit: u32,
    remaining: u32,
    reset: u64,
}

impl Budget {
    fn new(limit: u32, reset: u64) -> Self {
        Self {
            limit,
            remaining: limit,
            reset,
        }
    }

    fn used(self) -> u32 {
        self.limit.saturating_sub(self.remaining)
    }

    fn spend(&mut self, cost: u32) {
        self.remaining = self.remaining.saturating_sub(cost);
    }

    /// The `/rate_limit` shape of one resource.
    fn window(self) -> Value {
        json!({ "limit": self.limit, "used": self.used(), "remaining": self.remaining, "reset": self.reset })
    }

    /// The GraphQL `rateLimit` object after a call of that cost.
    fn rate_limit(self, cost: u32) -> Value {
        json!({
            "cost": cost,
            "limit": self.limit,
            "nodeCount": 0,
            "remaining": self.remaining,
            "resetAt": iso8601(self.reset),
            "used": self.used(),
        })
    }
}

#[derive(Debug)]
enum Override {
    SecondaryLimit {
        status: u16,
        retry_after: Option<u64>,
    },
    Status(u16, String),
    /// The request is answered as usual (a write applies), then the answer is replaced by
    /// GitHub's HTML `502`: a lost answer after the request left.
    AnswerLost,
}

struct Served {
    source: PathBuf,
    canned: Canned,
}

pub(super) struct FakeState {
    routes: BTreeMap<Route, Vec<Served>>,
    core: Budget,
    graphql: Budget,
    search: Budget,
    overrides: VecDeque<Override>,
    /// Answers armed for the next request of one GraphQL operation, in order.
    overrides_on: VecDeque<(String, Override)>,
    failing_on: BTreeMap<String, (u16, String)>,
    pub(super) requests: Vec<RecordedRequest>,
    pub(super) mutations: Vec<Value>,
    /// The Unix seconds of the last issue edit's `updatedAt`.
    last_edit: u64,
    /// Each GitHub Actions job's log by repository and job id ([`super::FakeGithub::set_job_log`]).
    pub(super) job_logs: BTreeMap<(String, u64), String>,
    /// The branches a control put or a `DeleteRef` deleted (`None`), by repository and name,
    /// over the served PRs' heads (user-flow P2 Task 9).
    pub(super) refs: BTreeMap<(String, String), Option<pulls::RefHead>>,
    /// The repositories whose `deleteBranchOnMerge` is on.
    pub(super) delete_on_merge: BTreeSet<String>,
    /// The cards a control put on other boards, by issue key (`acme/demo#21`): each an
    /// `IssueCards` node, `{ id project { id field } }`.
    extra_cards: BTreeMap<String, Vec<Value>>,
    /// The issues a `createIssue` made, in order: what the REST listing
    /// `GET /repos/{owner}/{name}/issues?creator=…&since=…` serves (P4 Task 7, Ruling R24).
    created: Vec<CreatedIssue>,
    /// The viewer's repositories `ViewerRepositories` lists, as a control set them (user-flow
    /// P5, C10); none set: each served repository, `ADMIN`, public, not archived.
    viewer_repos: Option<Vec<Value>>,
    /// The viewer's permission on a repository as a control set it (`null`: none), over the
    /// served repositories' `ADMIN`: what `RepoCheck` and `ViewerRepositories` answer.
    permissions: BTreeMap<String, Option<String>>,
    /// Delays armed for the next request of one GraphQL operation whose `number` variable is
    /// this ([`super::FakeGithub::delay_next_on`]), in order.
    delays_on: Vec<(String, u64, Duration)>,
    /// Each PR's heads before a control pushed a new one, by repository and number: a review
    /// may still name one (a deep review's draft), and only the PR's own commits take one.
    pub(super) former_heads: BTreeMap<(String, u64), BTreeSet<String>>,
}

/// An issue a `createIssue` made: its repository, number, body and `createdAt` (Unix seconds).
struct CreatedIssue {
    repo: String,
    number: u64,
    title: String,
    body: String,
    at: u64,
}

impl FakeState {
    pub(super) fn new(now: u64) -> Self {
        let reset = now + RESET_AFTER_SECS;
        Self {
            routes: BTreeMap::new(),
            core: Budget::new(LIMIT, reset),
            graphql: Budget::new(LIMIT, reset),
            search: Budget::new(SEARCH_LIMIT, reset),
            overrides: VecDeque::new(),
            overrides_on: VecDeque::new(),
            failing_on: BTreeMap::new(),
            requests: Vec::new(),
            mutations: Vec::new(),
            last_edit: 0,
            job_logs: BTreeMap::new(),
            refs: BTreeMap::new(),
            delete_on_merge: BTreeSet::new(),
            extra_cards: BTreeMap::new(),
            created: Vec::new(),
            viewer_repos: None,
            permissions: BTreeMap::new(),
            delays_on: Vec::new(),
            former_heads: BTreeMap::new(),
        }
    }

    /// `GET /repos/{owner}/{name}/issues?creator=…` (Ruling R24): the issues a `createIssue` made
    /// in that repository, newest first, by the fake's viewer (a `creator` that is not the
    /// viewer lists none), at or after `since` (to the second, as GitHub reads it), each with no
    /// `pull_request`. None for any other path, and for the path with no `creator` (a fixture
    /// serves it).
    fn created_listing(&self, path: &str, query: &[(String, String)]) -> Option<Answer> {
        let repo = path.strip_prefix("/repos/")?.strip_suffix("/issues")?;
        if repo.matches('/').count() != 1 {
            return None;
        }
        let param = |key: &str| {
            query
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };
        // Only the listing by `creator` is this one: the other reads of the path keep their
        // fixtures (their etags too).
        let by_viewer = param("creator")?.eq_ignore_ascii_case(VIEWER);
        let since: String = param("since").unwrap_or("").chars().take(19).collect();
        let listed: Vec<Value> = self
            .created
            .iter()
            .rev()
            .filter(|issue| by_viewer && issue.repo == repo)
            .filter(|issue| iso8601(issue.at).chars().take(19).collect::<String>() >= since)
            .map(|issue| {
                json!({
                    "number": issue.number,
                    "title": issue.title,
                    "body": issue.body,
                    "state": "open",
                    "created_at": iso8601(issue.at),
                    "updated_at": iso8601(issue.at),
                    "user": { "login": VIEWER },
                })
            })
            .collect();
        Some(Answer::json(200, &Value::Array(listed)))
    }

    /// Serves the responses of one fixture file, in place of what that file served before.
    pub(super) fn serve(&mut self, route: Route, source: &Path, responses: Vec<Canned>) {
        let served = self.routes.entry(route).or_default();
        served.retain(|served| served.source != source);
        served.extend(responses.into_iter().map(|canned| Served {
            source: source.to_owned(),
            canned,
        }));
    }

    pub(super) fn apply(&mut self, scenario: Scenario) -> Result<(), ScenarioError> {
        match scenario {
            Scenario::SetRemaining {
                resource,
                remaining,
            } => self.set_remaining(resource, remaining),
            Scenario::NextSecondaryLimit {
                retry_after,
                status,
            } => self.next_secondary_limit(status, retry_after),
            Scenario::NextStatus { status, body } => self.next_status(status, body),
            Scenario::NextSecondaryLimitOn {
                operation,
                retry_after,
            } => self.next_secondary_limit_on(operation, retry_after),
            Scenario::NextStatusOn {
                operation,
                status,
                body,
            } => self.next_status_on(operation, status, body),
            Scenario::EditIssue { key, edit } => return self.edit_issue(&key, &edit),
            Scenario::SetReset { resource, at } => self.budget_mut(resource).reset = at,
            Scenario::SetStatus { key, status } => return self.set_status(&key, &status),
            Scenario::PushHead { repo, number, oid } => return self.push_head(&repo, number, &oid),
            Scenario::AddReview {
                repo,
                number,
                login,
                state,
            } => return self.add_review(&repo, number, &login, &state),
            Scenario::AddThread {
                repo,
                number,
                login,
            } => return self.add_thread(&repo, number, &login).map(|_| ()),
            Scenario::ReplyThread {
                repo,
                number,
                id,
                login,
            } => return self.reply_thread(&repo, number, &id, &login),
            Scenario::SetChecks {
                repo,
                number,
                rollup,
            } => return self.set_checks(&repo, number, rollup),
            Scenario::SetMergeable {
                repo,
                number,
                value,
            } => return self.set_mergeable(&repo, number, &value),
            Scenario::ClosePr { repo, number } => return self.close_pr(&repo, number),
            Scenario::MergePr { repo, number } => return self.merge_pr(&repo, number),
            Scenario::SetJobLog { repo, job, log } => {
                self.job_logs.insert((repo, job), log);
            }
            Scenario::SetBranch {
                repo,
                branch,
                oid,
                committed_date,
            } => return self.set_branch(repo, branch, oid, committed_date),
            Scenario::SetDeleteBranchOnMerge { repo, on } => {
                return self.set_delete_branch_on_merge(repo, on);
            }
            Scenario::SetViewerRepositories { repositories } => {
                self.viewer_repos = Some(repositories);
            }
            Scenario::SetPermission { repo, permission } => {
                self.permissions.insert(repo, permission);
            }
            Scenario::AddCard {
                key,
                card,
                project,
                options,
            } => {
                IssueRef::parse(&key)?;
                let options: Vec<Value> = options
                    .iter()
                    .map(|name| json!({ "id": format!("{project}-{name}"), "name": name }))
                    .collect();
                let node = json!({
                    "id": card,
                    "project": {
                        "id": project,
                        "field": {
                            "__typename": "ProjectV2SingleSelectField",
                            "id": format!("{project}-status"),
                            "name": "Status",
                            "options": options,
                        },
                    },
                });
                self.extra_cards.entry(key).or_default().push(node);
            }
        }
        Ok(())
    }

    pub(super) fn set_remaining(&mut self, resource: Resource, remaining: u32) {
        self.budget_mut(resource).remaining = remaining;
    }

    pub(super) fn next_secondary_limit(&mut self, status: Option<u16>, retry_after: Option<u64>) {
        self.overrides.push_back(Override::SecondaryLimit {
            status: status.unwrap_or(403),
            retry_after,
        });
    }

    pub(super) fn next_secondary_limit_on(&mut self, operation: String, retry_after: Option<u64>) {
        let limit = Override::SecondaryLimit {
            status: 403,
            retry_after,
        };
        self.overrides_on.push_back((operation, limit));
    }

    pub(super) fn fail_on(&mut self, operation: String, status: u16, body: String) {
        self.failing_on.insert(operation, (status, body));
    }

    pub(super) fn stop_failing_on(&mut self, operation: &str) {
        self.failing_on.remove(operation);
    }

    pub(super) fn next_status_on(&mut self, operation: String, status: u16, body: String) {
        self.overrides_on
            .push_back((operation, Override::Status(status, body)));
    }

    pub(super) fn lose_next_answer_on(&mut self, operation: String) {
        self.overrides_on
            .push_back((operation, Override::AnswerLost));
    }

    pub(super) fn delay_next_on(&mut self, operation: String, number: u64, delay: Duration) {
        self.delays_on.push((operation, number, delay));
    }

    /// The delay armed for this request (its GraphQL operation and its `number` variable),
    /// taken.
    pub(super) fn delay_of(&mut self, incoming: &Incoming) -> Option<Duration> {
        if incoming.path != "/graphql" || self.delays_on.is_empty() {
            return None;
        }
        let request = serde_json::from_slice::<Value>(&incoming.body).ok()?;
        let operation = request.get("operationName")?.as_str()?;
        let number = request.get("variables")?.get("number")?.as_u64()?;
        let at = self
            .delays_on
            .iter()
            .position(|(armed, on, _)| armed == operation && *on == number)?;
        Some(self.delays_on.remove(at).2)
    }

    /// The answer armed for this request's GraphQL operation, taken.
    fn override_on(&mut self, incoming: &Incoming) -> Option<Override> {
        if incoming.path != "/graphql"
            || (self.overrides_on.is_empty() && self.failing_on.is_empty())
        {
            return None;
        }
        let request = serde_json::from_slice::<Value>(&incoming.body).ok()?;
        let operation = request.get("operationName")?.as_str()?;
        if let Some((status, body)) = self.failing_on.get(operation) {
            return Some(Override::Status(*status, body.clone()));
        }
        let at = self
            .overrides_on
            .iter()
            .position(|(armed, _)| armed == operation)?;
        let (_, answer) = self.overrides_on.remove(at)?;
        Some(answer)
    }

    pub(super) fn next_status(&mut self, status: u16, body: String) {
        self.overrides.push_back(Override::Status(status, body));
    }

    /// [`super::FakeGithub::edit_issue`]: the edit applied to every served answer.
    fn edit_issue(&mut self, key: &str, edit: &IssueEdit) -> Result<(), ScenarioError> {
        let issue = IssueRef::parse(key)?;
        let is_issue = |object: &Map<String, Value>| issue.is(object);
        let stamp = now_secs().max(self.last_edit + 1);
        let updated_at = iso8601(stamp);
        let mut found = false;
        for served in self.routes.values_mut().flatten() {
            for_each_object_mut(&mut served.canned.body, &mut |object| {
                if !is_issue(object) {
                    return;
                }
                found = true;
                let mut set = |name: &str, value: Value| {
                    if let Some(slot) = object.get_mut(name) {
                        *slot = value;
                    }
                };
                if let Some(title) = &edit.title {
                    set("title", json!(title));
                }
                if let Some(body) = &edit.body {
                    set("body", json!(body));
                }
                if let Some(state) = edit.state {
                    set("state", json!(state.as_str()));
                }
                set("updatedAt", json!(updated_at));
                if let Some(comment) = &edit.comment
                    && let Some(nodes) = object
                        .get_mut("comments")
                        .and_then(|comments| comments.get_mut("nodes"))
                        .and_then(Value::as_array_mut)
                {
                    nodes.push(json!({
                        "author": {
                            "__typename": if comment.bot { "Bot" } else { "User" },
                            "login": comment.author,
                        },
                        "body": comment.body,
                    }));
                }
            });
        }
        if !found {
            return Err(ScenarioError::NoIssue(key.to_owned()));
        }
        self.last_edit = stamp;
        Ok(())
    }

    /// [`super::FakeGithub::set_status`]: the card of `key` set to the option `status`.
    fn set_status(&mut self, key: &str, status: &str) -> Result<(), ScenarioError> {
        let issue = IssueRef::parse(key)?;
        let pages: &mut [Served] = self
            .routes
            .get_mut(&Route::Graphql(PROJECT_ITEMS_OPERATION.to_owned()))
            .map_or(&mut [], Vec::as_mut_slice);
        if pages.is_empty() {
            return Err(ScenarioError::NoBoard);
        }
        let is_card = |object: &Map<String, Value>| {
            object.contains_key("fieldValues")
                && object
                    .get("content")
                    .and_then(Value::as_object)
                    .is_some_and(|content| issue.is(content))
        };
        let is_status = |object: &Map<String, Value>| {
            object.get("name").and_then(Value::as_str) == Some("Status")
                && object.contains_key("options")
        };
        // The Status field of the board that holds the card, not of the first one served.
        let Some(page) = pages
            .iter()
            .find(|served| find_object(&served.canned.body, &is_card).is_some())
        else {
            return Err(ScenarioError::NoCard(key.to_owned()));
        };
        let Some(field) = find_object(&page.canned.body, &is_status).cloned() else {
            return Err(ScenarioError::NoBoard);
        };
        let Some(option_id) = field["options"].as_array().and_then(|options| {
            options
                .iter()
                .find(|option| option["name"] == status)
                .map(|option| option["id"].clone())
        }) else {
            return Err(ScenarioError::NoStatus(status.to_owned()));
        };
        let option = StatusOption {
            field_id: &field["id"],
            field_name: &field["name"],
            id: &option_id,
            name: &json!(status),
        };
        // Only that board's pages: they carry its Status field.
        let board = pages.iter_mut().filter(|served| {
            find_object(&served.canned.body, &|object| {
                is_status(object) && object.get("id") == Some(&field["id"])
            })
            .is_some()
        });
        write_status(board, &is_card, &option);
        Ok(())
    }

    fn budget(&self, resource: Resource) -> Budget {
        match resource {
            Resource::Core => self.core,
            Resource::Graphql => self.graphql,
            Resource::Search => self.search,
        }
    }

    fn budget_mut(&mut self, resource: Resource) -> &mut Budget {
        match resource {
            Resource::Core => &mut self.core,
            Resource::Graphql => &mut self.graphql,
            Resource::Search => &mut self.search,
        }
    }

    /// A body over the cap: GitHub's `413`, with the rate headers every answer carries.
    pub(super) fn too_large(&self, path: &str) -> Answer {
        let answer = Answer::message(413, "Payload Too Large", "https://docs.github.com/rest");
        self.with_rate_headers(resource_of(path), answer)
    }

    /// The REST response a `GET` of that route and query gets.
    pub(super) fn rest_body(&self, route: &Route, query: &[(String, String)]) -> Option<&Value> {
        self.routes
            .get(route)?
            .iter()
            .map(|served| &served.canned)
            .find(|canned| canned.bytes.is_none() && canned.matches_query(query))
            .map(|canned| &canned.body)
    }

    /// The raw bytes and content type a `file` fixture answers `route` with.
    fn rest_bytes(
        &self,
        route: &Route,
        query: &[(String, String)],
    ) -> Option<(Arc<Vec<u8>>, String)> {
        self.routes
            .get(route)?
            .iter()
            .map(|served| &served.canned)
            .filter(|canned| canned.matches_query(query))
            .find_map(|canned| {
                let bytes = canned.bytes.clone()?;
                let content_type = canned
                    .content_type
                    .clone()
                    .unwrap_or_else(|| "application/octet-stream".to_owned());
                Some((bytes, content_type))
            })
    }

    pub(super) fn answer(&mut self, incoming: &Incoming) -> Answer {
        if incoming.path == SCENARIO_PATH && incoming.method == Method::POST {
            return match serde_json::from_slice::<Scenario>(&incoming.body) {
                Ok(scenario) => match self.apply(scenario) {
                    Ok(()) => Answer::raw(204, String::new()),
                    Err(error) => Answer::fake_refusal(400, &format!("bad scenario: {error}")),
                },
                Err(error) => Answer::fake_refusal(400, &format!("bad scenario: {error}")),
            };
        }
        if incoming.path == RECORDED_PATH && incoming.method == Method::GET {
            return Answer::json(200, &self.recorded());
        }
        self.requests.push(incoming.recorded());
        let resource = resource_of(&incoming.path);
        let armed = self.override_on(incoming);
        let answer = match armed.or_else(|| self.overrides.pop_front()) {
            Some(Override::SecondaryLimit {
                status,
                retry_after,
            }) => {
                let mut answer =
                    Answer::message(status, SECONDARY_LIMIT_MESSAGE, SECONDARY_LIMIT_DOCS);
                if let Some(seconds) = retry_after {
                    answer.headers.push(("retry-after", seconds.to_string()));
                }
                answer
            }
            Some(Override::Status(status, body)) => Answer::raw(status, body),
            Some(Override::AnswerLost) => {
                let _applied = if resource == Resource::Graphql {
                    self.graphql(incoming)
                } else {
                    self.rest(incoming)
                };
                Answer::raw(502, LOST_ANSWER.to_owned())
            }
            None if resource == Resource::Graphql && incoming.method == Method::POST => {
                self.graphql(incoming)
            }
            None => self.rest(incoming),
        };
        self.with_rate_headers(resource, answer)
    }

    /// `GET /_fake/recorded`: each request's `operationName` in order (`null` for a REST one or
    /// a body without it) and the bodies of the mutations GitHub applied.
    fn recorded(&self) -> Value {
        let operations: Vec<Value> = self
            .requests
            .iter()
            .map(|request| {
                request
                    .body
                    .as_ref()
                    .and_then(|body| body.get("operationName"))
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .collect();
        json!({ "operations": operations, "mutations": self.mutations })
    }

    fn with_rate_headers(&self, resource: Resource, mut answer: Answer) -> Answer {
        let budget = self.budget(resource);
        answer.headers.extend([
            ("x-ratelimit-limit", budget.limit.to_string()),
            ("x-ratelimit-remaining", budget.remaining.to_string()),
            ("x-ratelimit-reset", budget.reset.to_string()),
            ("x-ratelimit-used", budget.used().to_string()),
            ("x-ratelimit-resource", resource.as_str().to_owned()),
        ]);
        answer
    }

    fn rest(&mut self, incoming: &Incoming) -> Answer {
        let route = Route::rest(&incoming.method, &incoming.path);
        if incoming.method == Method::GET && incoming.path == "/rate_limit" {
            return Answer::json(200, &self.rate_limit_body(&route));
        }
        let resource = resource_of(&incoming.path);
        if self.budget(resource).remaining == 0 {
            return Answer::message(
                403,
                "API rate limit exceeded for user ID 1.",
                PRIMARY_LIMIT_DOCS,
            );
        }
        if incoming.method == Method::GET
            && let Some(answer) = self.created_listing(&incoming.path, &incoming.query)
        {
            self.budget_mut(resource).spend(1);
            return answer;
        }
        if incoming.method == Method::GET
            && let Some(answer) = self.job_log(&incoming.path)
        {
            self.budget_mut(resource).spend(1);
            return answer;
        }
        if let Some((bytes, content_type)) = self.rest_bytes(&route, &incoming.query) {
            self.budget_mut(resource).spend(1);
            return Answer {
                status: 200,
                headers: vec![("content-type", content_type)],
                body: bytes.to_vec(),
            };
        }
        let Some(body) = self
            .rest_body(&route, &incoming.query)
            .map(Value::to_string)
        else {
            eprintln!(
                "fake-github: no fixture for {} {}",
                incoming.method, incoming.path
            );
            self.budget_mut(resource).spend(1);
            return Answer::message(404, "Not Found", "https://docs.github.com/rest");
        };
        let etag = etag_of(&body);
        if incoming.header("if-none-match") == Some(etag.as_str()) {
            return Answer {
                status: 304,
                headers: vec![("etag", etag)],
                body: Vec::new(),
            };
        }
        self.budget_mut(resource).spend(1);
        Answer {
            status: 200,
            headers: vec![
                ("content-type", "application/json; charset=utf-8".to_owned()),
                ("etag", etag),
            ],
            body: body.into_bytes(),
        }
    }

    /// `GET /rate_limit`: the fixture's shape when one is served, with the live budgets.
    fn rate_limit_body(&self, route: &Route) -> Value {
        let mut body = self
            .rest_body(route, &[])
            .cloned()
            .unwrap_or_else(|| json!({ "resources": {} }));
        let core = self.budget(Resource::Core).window();
        body["resources"]["core"] = core.clone();
        body["resources"]["graphql"] = self.budget(Resource::Graphql).window();
        body["resources"]["search"] = self.budget(Resource::Search).window();
        body["rate"] = core;
        body
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per operation, each a call into its own answer"
    )]
    fn graphql(&mut self, incoming: &Incoming) -> Answer {
        let Ok(request) = serde_json::from_slice::<Value>(&incoming.body) else {
            return Answer::message(
                400,
                "Problems parsing JSON",
                "https://docs.github.com/graphql",
            );
        };
        let Some(operation) = request.get("operationName").and_then(Value::as_str) else {
            return Answer::fake_refusal(
                400,
                "a GraphQL request must name its operation (operationName)",
            );
        };
        if self.budget(Resource::Graphql).remaining == 0 {
            return Answer::json(
                200,
                &json!({ "errors": [{
                    "type": "RATE_LIMITED",
                    "code": "graphql_rate_limit",
                    "message": "API rate limit already exceeded for user ID 1.",
                }] }),
            );
        }
        let variables = request
            .get("variables")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        match operation {
            RATE_LIMIT_OPERATION => {
                let budget = self.budget_mut(Resource::Graphql);
                budget.spend(1);
                Answer::json(
                    200,
                    &json!({ "data": { "rateLimit": budget.rate_limit(1) } }),
                )
            }
            MOVE_STATUS_OPERATION
            | ADD_COMMENT_OPERATION
            | LINK_BLOCKER_OPERATION
            | ADD_ASSIGNEES_OPERATION
            | CREATE_ISSUE_OPERATION
            | pulls::MERGE_PULL_REQUEST_OPERATION
            | pulls::RESOLVE_THREAD_OPERATION
            | pulls::REQUEST_REVIEWS_OPERATION
            | pulls::CLOSE_ISSUE_OPERATION
            | pulls::CREATE_PULL_REQUEST_OPERATION
            | pulls::REQUEST_REVIEWS_BY_LOGIN_OPERATION
            | pulls::ADD_THREAD_REPLY_OPERATION
            | pulls::DELETE_REF_OPERATION
            | pulls::UPDATE_PULL_REQUEST_OPERATION
            | pulls::CLOSE_PULL_REQUEST_OPERATION
            | pulls::REOPEN_PULL_REQUEST_OPERATION
            | pulls::ADD_PROJECT_ITEM_OPERATION
            | pulls::ADD_PULL_REQUEST_REVIEW_OPERATION
            | split::ADD_SUB_ISSUE_OPERATION
            | split::SET_ITERATION_OPERATION => {
                self.budget_mut(Resource::Graphql).spend(1);
                let applied = self.apply_write(operation, &variables);
                // Recorded once GitHub applied it: one naming an id that does not resolve
                // changed nothing.
                match applied {
                    Ok(answer) => {
                        self.mutations.push(request.clone());
                        Answer::json(200, &answer)
                    }
                    Err(refused) => Answer::json(200, &refused),
                }
            }
            VIEWER_ID_OPERATION => self.read(json!({ "data": { "viewer": {
                "id": viewer_node_id(VIEWER),
                "login": VIEWER,
            } } })),
            ISSUE_IDS_OPERATION => {
                let body = self.issue_ids(&variables);
                self.read(body)
            }
            ISSUE_CARDS_OPERATION => {
                let body = self.issue_cards(&variables);
                self.read(body)
            }
            REPO_CHECK_OPERATION => {
                let body = self.repo_check(&variables);
                self.read(body)
            }
            VIEWER_REPOSITORIES_OPERATION => {
                let body = self.viewer_repositories();
                self.read(body)
            }
            PICK_ISSUES_OPERATION => {
                let body = self.pick_issues(&variables);
                self.read(body)
            }
            split::CARD_ITERATION_OPERATION => {
                let body = self.card_iteration(&variables);
                self.read(body)
            }
            ISSUE_COMMENTS_OPERATION => {
                let body = self.issue_comments(&variables);
                self.read(body)
            }
            pulls::PR_FACTS_OPERATION | pulls::REVIEW_PR_INPUT_OPERATION => {
                self.pr_facts(&variables)
            }
            pulls::REVIEW_REQUESTS_OPERATION => {
                let body = self.review_requests(&variables);
                self.read(body)
            }
            pulls::PROBE_PULLS_OPERATION => {
                let body = self.probe_pulls(&variables);
                self.read(body)
            }
            pulls::UMBRELLA_CHILDREN_OPERATION => {
                let body = self.umbrella_children(&variables);
                self.read(body)
            }
            pulls::REPOSITORY_ID_OPERATION
            | pulls::PULL_REQUEST_OF_HEAD_OPERATION
            | pulls::REF_OF_OPERATION => {
                let body = self.publish_read(operation, &variables);
                self.read(body)
            }
            _ => self.query(operation, variables),
        }
    }

    /// The mutation `operation` applied: GitHub's answer, or its refusal (nothing changed).
    fn apply_write(
        &mut self,
        operation: &str,
        variables: &Map<String, Value>,
    ) -> Result<Value, Value> {
        match operation {
            MOVE_STATUS_OPERATION => self.move_status(variables),
            ADD_COMMENT_OPERATION => self.add_comment(variables),
            LINK_BLOCKER_OPERATION => self.link_blocker(variables),
            ADD_ASSIGNEES_OPERATION => self.add_assignees(variables),
            CREATE_ISSUE_OPERATION => self.create_issue(variables),
            pulls::MERGE_PULL_REQUEST_OPERATION => self.merge_pull_request(variables),
            pulls::RESOLVE_THREAD_OPERATION => self.resolve_thread(variables),
            pulls::REQUEST_REVIEWS_OPERATION => self.request_reviews(variables),
            pulls::CREATE_PULL_REQUEST_OPERATION => self.create_pull_request(variables),
            pulls::REQUEST_REVIEWS_BY_LOGIN_OPERATION => self.request_reviews_by_login(variables),
            pulls::ADD_THREAD_REPLY_OPERATION => self.add_thread_reply(variables),
            pulls::DELETE_REF_OPERATION => self.delete_ref(variables),
            pulls::UPDATE_PULL_REQUEST_OPERATION => self.update_pull_request(variables),
            pulls::CLOSE_PULL_REQUEST_OPERATION => {
                self.set_pull_open(variables, "closePullRequest")
            }
            pulls::REOPEN_PULL_REQUEST_OPERATION => {
                self.set_pull_open(variables, "reopenPullRequest")
            }
            pulls::ADD_PROJECT_ITEM_OPERATION => self.add_project_item(variables),
            pulls::ADD_PULL_REQUEST_REVIEW_OPERATION => self.add_pull_request_review(variables),
            split::ADD_SUB_ISSUE_OPERATION => self.add_sub_issue(variables),
            split::SET_ITERATION_OPERATION => self.set_iteration(variables),
            _ => self.close_issue(variables),
        }
    }

    /// A query served from its fixtures, with the live budget as its `rateLimit`.
    fn query(&mut self, operation: &str, variables: Map<String, Value>) -> Answer {
        let canned = self
            .routes
            .get(&Route::Graphql(served_by(operation).to_owned()))
            .and_then(|served| {
                served
                    .iter()
                    .map(|served| &served.canned)
                    .find(|canned| canned.matches_variables(&variables))
            });
        let Some(canned) = canned else {
            return Answer::fake_refusal(
                501,
                &format!(
                    "no fixture answers {operation} with the variables {}",
                    Value::Object(variables)
                ),
            );
        };
        let cost = canned.cost();
        let mut body = canned.body.clone();
        if operation == READ_RATING_FACTS_OPERATION {
            pulls::with_repository_facts(&mut body, &variables);
        }
        let budget = self.budget_mut(Resource::Graphql);
        budget.spend(cost);
        if let Some(data) = body.get_mut("data").and_then(Value::as_object_mut) {
            data.insert("rateLimit".to_owned(), budget.rate_limit(cost));
        }
        Answer::json(200, &body)
    }

    /// `updateProjectV2ItemFieldValue` applied to the served `ProjectItems` pages: GitHub's
    /// answer, or its `NOT_FOUND` answer when an id does not resolve (nothing changed).
    fn move_status(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let id = |key: &str| variables.get(key).and_then(Value::as_str).unwrap_or("");
        let (project_id, item_id, field_id, option_id) =
            (id("projectId"), id("itemId"), id("fieldId"), id("optionId"));
        let pages: &mut [Served] = self
            .routes
            .get_mut(&Route::Graphql(PROJECT_ITEMS_OPERATION.to_owned()))
            .map_or(&mut [], Vec::as_mut_slice);
        let object_with = |pages: &[Served], id: &str, key: &str| {
            pages.iter().find_map(|served| {
                find_object(&served.canned.body, &|object| {
                    object.get("id").and_then(Value::as_str) == Some(id) && object.contains_key(key)
                })
                .cloned()
            })
        };
        if object_with(pages, project_id, "items").is_none() {
            return Err(not_found(project_id));
        }
        let Some(field) = object_with(pages, field_id, "options") else {
            return Err(not_found(field_id));
        };
        let Some(option_name) = field["options"].as_array().and_then(|options| {
            options
                .iter()
                .find(|option| option["id"] == option_id)
                .map(|option| option["name"].clone())
        }) else {
            return Err(not_found(option_id));
        };
        let is_item =
            |object: &Map<String, Value>| object.get("id").and_then(Value::as_str) == Some(item_id);
        let option = StatusOption {
            field_id: &field["id"],
            field_name: &field["name"],
            id: &json!(option_id),
            name: &option_name,
        };
        if !write_status(pages.iter_mut(), &is_item, &option) {
            return Err(not_found(item_id));
        }
        Ok(
            json!({ "data": { "updateProjectV2ItemFieldValue": { "projectV2Item": { "id": item_id } } } }),
        )
    }

    /// A read's answer with the live budget as its `rateLimit`, one point spent.
    fn read(&mut self, mut body: Value) -> Answer {
        let budget = self.budget_mut(Resource::Graphql);
        budget.spend(1);
        if let Some(data) = body.get_mut("data").and_then(Value::as_object_mut) {
            data.insert("rateLimit".to_owned(), budget.rate_limit(1));
        }
        Answer::json(200, &body)
    }

    /// The served `ReadIssues` answers: one per repository, its `variables` the `owner` and
    /// `name`.
    fn issue_pages(&self) -> impl Iterator<Item = &Served> {
        self.routes
            .get(&Route::Graphql(READ_ISSUES_OPERATION.to_owned()))
            .into_iter()
            .flatten()
    }

    /// The served repositories: those a `ReadIssues` fixture answers, `owner/name`.
    fn served_repos(&self) -> Vec<String> {
        self.issue_pages()
            .filter_map(|served| repo_of_variables(&served.canned.variables))
            .collect()
    }

    /// The `ReadIssues` alias object of `repo#number`, when one is served.
    fn served_issue(&self, repo: &str, number: u64) -> Option<&Map<String, Value>> {
        self.issue_pages()
            .filter(|served| repo_of_variables(&served.canned.variables).as_deref() == Some(repo))
            .find_map(|served| {
                served.canned.body["data"]["repository"][format!("i{number}")].as_object()
            })
    }

    /// The `owner/name` and number of the issue whose node id is `id`, when one is served.
    fn issue_of_id(&self, id: &str) -> Option<(String, u64)> {
        self.issue_pages().find_map(|served| {
            let repo = repo_of_variables(&served.canned.variables)?;
            let issues = served.canned.body["data"]["repository"].as_object()?;
            issues.values().find_map(|issue| {
                let number = issue["number"].as_u64()?;
                (issue_node_id(&repo, number) == id).then(|| (repo.clone(), number))
            })
        })
    }

    /// `IssueIds`: each `i<n>` alias's `id` and `state` from the `ReadIssues` fixtures; one
    /// that is not served is `null` with a `NOT_FOUND` error, as on GitHub.
    fn issue_ids(&self, variables: &Map<String, Value>) -> Value {
        let Some(repo) = repo_of_variables(variables) else {
            return repo_not_found(variables);
        };
        if !self.served_repos().contains(&repo) {
            return repo_not_found(variables);
        }
        let mut aliases = Map::new();
        let mut errors = Vec::new();
        for (alias, number) in variables {
            let Some(number) = alias.strip_prefix('i').and(number.as_u64()) else {
                continue;
            };
            let node = self.served_issue(&repo, number).map(
                |issue| json!({ "id": issue_node_id(&repo, number), "state": issue["state"] }),
            );
            if node.is_none() {
                errors.push(json!({
                    "type": "NOT_FOUND",
                    "path": ["repository", alias],
                    "message": format!("Could not resolve to an Issue with the number of {number}."),
                }));
            }
            aliases.insert(alias.clone(), node.unwrap_or(Value::Null));
        }
        let mut body = json!({ "data": { "repository": aliases } });
        if !errors.is_empty() {
            body["errors"] = Value::Array(errors);
        }
        body
    }

    /// `IssueCards`: each card of the issue on the served `ProjectItems` pages that is not
    /// archived (a `MoveStatus` applied among them), once, as `{ id project { id field } }`, its project's Status field
    /// as the page serves it. An issue with no card that no `ReadIssues` fixture serves is
    /// `issue: null` with a `NOT_FOUND` entry.
    fn issue_cards(&self, variables: &Map<String, Value>) -> Value {
        let repo = repo_of_variables(variables).unwrap_or_default();
        let number = variables.get("number").and_then(Value::as_u64).unwrap_or(0);
        let key = format!("{repo}#{number}");
        let Ok(issue) = IssueRef::parse(&key) else {
            return repo_not_found(variables);
        };
        let mut nodes: Vec<Value> = Vec::new();
        let pages = self
            .routes
            .get(&Route::Graphql(PROJECT_ITEMS_OPERATION.to_owned()))
            .into_iter()
            .flatten();
        for served in pages {
            let project = &served.canned.body["data"]["repositoryOwner"]["projectV2"];
            let Some(cards) = project["items"]["nodes"].as_array() else {
                continue;
            };
            for card in cards {
                // `includeArchived: false`: an archived card is not listed.
                let holds = card["isArchived"] != true
                    && card["content"]
                        .as_object()
                        .is_some_and(|content| issue.is(content));
                let id = &card["id"];
                if holds && !nodes.iter().any(|node| node["id"] == *id) {
                    nodes.push(json!({
                        "id": id,
                        "project": { "id": project["id"], "field": project["field"] },
                    }));
                }
            }
        }
        nodes.extend(self.extra_cards.get(&key).into_iter().flatten().cloned());
        if nodes.is_empty() && self.served_issue(&repo, number).is_none() {
            return json!({
                "data": { "repository": { "issue": null } },
                "errors": [{
                    "type": "NOT_FOUND",
                    "path": ["repository", "issue"],
                    "message": format!("Could not resolve to an Issue with the number of {number}."),
                }],
            });
        }
        json!({ "data": { "repository": { "issue": { "projectItems": { "nodes": nodes } } } } })
    }

    /// `RepoCheck`: a served repository (or one a control gave a permission) with issues and
    /// its permission, `ADMIN` unless a control set another; any other does not resolve.
    fn repo_check(&self, variables: &Map<String, Value>) -> Value {
        match repo_of_variables(variables) {
            Some(repo)
                if self.served_repos().contains(&repo) || self.permissions.contains_key(&repo) =>
            {
                json!({ "data": { "repository": {
                    "id": repo_node_id(&repo),
                    "hasIssuesEnabled": true,
                    "viewerPermission": self.permission_of(&repo),
                } } })
            }
            _ => repo_not_found(variables),
        }
    }

    /// The viewer's permission on `repo`: a control's, else `ADMIN`.
    fn permission_of(&self, repo: &str) -> Value {
        self.permissions
            .get(repo)
            .map_or_else(|| json!("ADMIN"), |permission| json!(permission))
    }

    /// `ViewerRepositories` (user-flow P5, C10): the list a control set, in its order (GitHub
    /// sorts by `PUSHED_AT`; the fake answers as set), else each served repository, public and
    /// not archived; each node's `viewerPermission` a control's for it when one is set.
    fn viewer_repositories(&self) -> Value {
        let nodes: Vec<Value> = self.viewer_repos.clone().unwrap_or_else(|| {
            self.served_repos()
                .into_iter()
                .map(|repo| {
                    json!({ "nameWithOwner": repo, "viewerPermission": "ADMIN",
                        "isPrivate": false, "isArchived": false })
                })
                .collect()
        });
        let nodes: Vec<Value> = nodes
            .into_iter()
            .map(|mut node| {
                let repo = node["nameWithOwner"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if let Some(permission) = self.permissions.get(&repo) {
                    node["viewerPermission"] = json!(permission);
                }
                node
            })
            .collect();
        json!({ "data": { "viewer": { "login": VIEWER, "repositories": { "nodes": nodes } } } })
    }

    /// `PickIssues` (D13): the search its `query` names over the served issues (`ReadIssues`, so
    /// a created issue too) of the `repo:` it names, newest first: `is:open` keeps the open
    /// ones, `assignee:@me` those assigned to the fake's viewer, `label:` and `milestone:` (a
    /// quoted name, or one word) those with that label or milestone title, and every other word
    /// must be in the title, ignoring case. At most `first` nodes; `issueCount` counts them all.
    fn pick_issues(&self, variables: &Map<String, Value>) -> Value {
        let query = variables.get("query").and_then(Value::as_str).unwrap_or("");
        let first = variables
            .get("first")
            .and_then(Value::as_u64)
            .and_then(|first| usize::try_from(first).ok())
            .unwrap_or(30);
        let terms = search_terms(query);
        let named = |key: &str| {
            terms
                .iter()
                .find_map(|(term_key, value)| (term_key.as_deref() == Some(key)).then_some(value))
        };
        let repo = named("repo").cloned().unwrap_or_default();
        let words: Vec<String> = terms
            .iter()
            .filter(|(key, _)| key.is_none())
            .map(|(_, word)| word.to_lowercase())
            .collect();
        let mut found: Vec<(u64, &Map<String, Value>)> = self
            .issue_pages()
            .filter(|served| {
                repo_of_variables(&served.canned.variables).as_deref() == Some(repo.as_str())
            })
            .filter_map(|served| served.canned.body["data"]["repository"].as_object())
            .flat_map(|issues| issues.iter())
            .filter_map(|(alias, issue)| {
                let number = alias.strip_prefix('i')?.parse().ok()?;
                Some((number, issue.as_object()?))
            })
            .filter(|(_, issue)| {
                let text = |path: &[&str]| {
                    let mut at = Value::Object((*issue).clone());
                    for key in path {
                        at = at.get(*key).cloned().unwrap_or(Value::Null);
                    }
                    at
                };
                let node_names = |list: &str, field: &str| -> Vec<String> {
                    text(&[list, "nodes"])
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|node| node.get(field).and_then(Value::as_str))
                        .map(str::to_owned)
                        .collect()
                };
                let open = named("is").is_none_or(|_| {
                    !terms.contains(&(Some("is".to_owned()), "open".to_owned()))
                        || text(&["state"]) == "OPEN"
                });
                let mine = named("assignee").is_none_or(|_| {
                    node_names("assignees", "login")
                        .iter()
                        .any(|login| login == VIEWER)
                });
                let label =
                    named("label").is_none_or(|label| node_names("labels", "name").contains(label));
                let milestone = named("milestone")
                    .is_none_or(|milestone| text(&["milestone", "title"]) == milestone.as_str());
                let title = text(&["title"]).as_str().unwrap_or("").to_lowercase();
                open && mine && label && milestone && words.iter().all(|word| title.contains(word))
            })
            .collect();
        found.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
        found.dedup_by_key(|(number, _)| *number);
        let count = found.len();
        let nodes: Vec<Value> = found
            .into_iter()
            .take(first)
            .map(|(number, issue)| {
                json!({
                    "__typename": "Issue",
                    "number": number,
                    "title": issue.get("title").cloned().unwrap_or(Value::Null),
                    "repository": { "nameWithOwner": repo },
                    "labels": issue.get("labels").cloned().unwrap_or(json!({ "nodes": [] })),
                    "assignees": {
                        "nodes": issue["assignees"]["nodes"]
                            .as_array()
                            .and_then(|nodes| nodes.first())
                            .map(|first| vec![first.clone()])
                            .unwrap_or_default(),
                    },
                })
            })
            .collect();
        json!({ "data": { "search": { "issueCount": count, "nodes": nodes } } })
    }

    /// `IssueComments`: the comments of the issue's `ReadRatingFacts` fixture (an applied
    /// `AddComment` among them), each `{ body author { login } }`.
    fn issue_comments(&self, variables: &Map<String, Value>) -> Value {
        let number = variables.get("number").and_then(Value::as_u64);
        let repo = repo_of_variables(variables);
        let comments = self
            .routes
            .get(&Route::Graphql(READ_RATING_FACTS_OPERATION.to_owned()))
            .into_iter()
            .flatten()
            .filter(|served| {
                repo_of_variables(&served.canned.variables) == repo
                    && served
                        .canned
                        .variables
                        .get("number")
                        .and_then(Value::as_u64)
                        == number
            })
            .find_map(|served| {
                served.canned.body["data"]["repository"]["issue"]["comments"]["nodes"].as_array()
            });
        let Some(comments) = comments else {
            return json!({
                "data": { "repository": { "issue": null } },
                "errors": [{
                    "type": "NOT_FOUND",
                    "path": ["repository", "issue"],
                    "message": format!(
                        "Could not resolve to an Issue with the number of {}.",
                        number.unwrap_or_default()
                    ),
                }],
            });
        };
        let nodes: Vec<Value> = comments
            .iter()
            .map(|comment| {
                let author = comment["author"]
                    .get("login")
                    .map_or(Value::Null, |login| json!({ "login": login }));
                json!({ "body": comment["body"], "author": author })
            })
            .collect();
        json!({ "data": { "repository": { "issue": { "comments": { "nodes": nodes } } } } })
    }

    /// `addComment`: the comment, by [`VIEWER`], added to every served answer of the issue
    /// that has `comments` (its `updatedAt` moved, as an edit does).
    fn add_comment(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let subject = variables
            .get("subjectId")
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some((repo, number)) = self.issue_of_id(subject) else {
            return Err(not_found_at("addComment", subject));
        };
        let body = variables.get("body").and_then(Value::as_str).unwrap_or("");
        let edit = IssueEdit {
            comment: Some(super::IssueComment {
                author: VIEWER.to_owned(),
                body: body.to_owned(),
                bot: false,
            }),
            ..IssueEdit::default()
        };
        self.edit_issue(&format!("{repo}#{number}"), &edit)
            .map_err(|_| not_found_at("addComment", subject))?;
        let k = self.mutations.len() + 1;
        Ok(json!({ "data": { "addComment": { "commentEdge": { "node": {
            "id": format!("IC_fake_{k}"),
            "url": format!("https://github.com/{repo}/issues/{number}#issuecomment-{k}"),
        } } } } }))
    }

    /// `addBlockedBy`: the blocker added to the `blockedBy` of every served answer of the
    /// issue, once.
    fn link_blocker(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let id = |key: &str| variables.get(key).and_then(Value::as_str).unwrap_or("");
        let (issue_id, blocker_id) = (id("issueId"), id("blockingIssueId"));
        let Some((repo, number)) = self.issue_of_id(issue_id) else {
            return Err(not_found_at("addBlockedBy", issue_id));
        };
        let Some((blocker_repo, blocker_number)) = self.issue_of_id(blocker_id) else {
            return Err(not_found_at("addBlockedBy", blocker_id));
        };
        let Some(blocker) = self.served_issue(&blocker_repo, blocker_number) else {
            return Err(not_found_at("addBlockedBy", blocker_id));
        };
        let node = json!({
            "number": blocker_number,
            "state": blocker["state"],
            "url": blocker["url"],
            "repository": { "nameWithOwner": blocker_repo },
            "assignees": blocker.get("assignees").cloned().unwrap_or(json!({ "nodes": [] })),
        });
        let key = format!("{repo}#{number}");
        let issue = IssueRef::parse(&key).map_err(|_| not_found_at("addBlockedBy", issue_id))?;
        let blocker_key = format!("{blocker_repo}#{blocker_number}");
        let blocker_ref =
            IssueRef::parse(&blocker_key).map_err(|_| not_found_at("addBlockedBy", blocker_id))?;
        for served in self.routes.values_mut().flatten() {
            for_each_object_mut(&mut served.canned.body, &mut |object| {
                if !issue.is(object) {
                    return;
                }
                let Some(nodes) = object
                    .get_mut("blockedBy")
                    .and_then(|blocked_by| blocked_by.get_mut("nodes"))
                    .and_then(Value::as_array_mut)
                else {
                    return;
                };
                let linked = nodes
                    .iter()
                    .any(|node| node.as_object().is_some_and(|node| blocker_ref.is(node)));
                if !linked {
                    nodes.push(node.clone());
                }
            });
        }
        Ok(json!({ "data": { "addBlockedBy": { "issue": { "id": issue_id } } } }))
    }

    /// `addAssigneesToAssignable`: each login added once to the `assignees` of every served
    /// answer of the issue (its `updatedAt` moved when one was added, as any change does). A
    /// user already there is no error, as on GitHub (Fact F3). A user id is `U_<login>`
    /// ([`viewer_node_id`]); any other id does not resolve, and nothing changes.
    fn add_assignees(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let issue_id = variables
            .get("assignableId")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut logins = Vec::new();
        let ids = variables.get("assigneeIds").and_then(Value::as_array);
        for id in ids.into_iter().flatten().filter_map(Value::as_str) {
            let Some(login) = id
                .strip_prefix(USER_ID_PREFIX)
                .filter(|login| !login.is_empty())
            else {
                return Err(not_found_at("addAssigneesToAssignable", id));
            };
            logins.push(login);
        }
        let Some((repo, number)) = self.issue_of_id(issue_id) else {
            // A PR's id (issue #32): the PR's own assignees.
            return self
                .assign_pull(issue_id, &logins)
                .ok_or_else(|| not_found_at("addAssigneesToAssignable", issue_id));
        };
        let key = format!("{repo}#{number}");
        let issue = IssueRef::parse(&key)
            .map_err(|_| not_found_at("addAssigneesToAssignable", issue_id))?;
        let stamp = now_secs().max(self.last_edit + 1);
        let mut added = false;
        for served in self.routes.values_mut().flatten() {
            for_each_object_mut(&mut served.canned.body, &mut |object| {
                if !issue.is(object) {
                    return;
                }
                let Some(nodes) = object
                    .get_mut("assignees")
                    .and_then(|assignees| assignees.get_mut("nodes"))
                    .and_then(Value::as_array_mut)
                else {
                    return;
                };
                let mut changed = false;
                for login in &logins {
                    if !nodes.iter().any(|node| node["login"] == *login) {
                        nodes.push(json!({ "login": login }));
                        changed = true;
                    }
                }
                if changed {
                    added = true;
                    if let Some(slot) = object.get_mut("updatedAt") {
                        *slot = json!(iso8601(stamp));
                    }
                }
            });
        }
        if added {
            self.last_edit = stamp;
        }
        Ok(json!({ "data": { "addAssigneesToAssignable": {
            "assignable": { "id": issue_id },
        } } }))
    }

    /// `createIssue`: a new open issue of the repository, numbered after the highest the
    /// fake serves there, served from then on by `ReadIssues` (so `IssueIds` and the probe)
    /// and `ReadRatingFacts` (so `IssueComments`).
    fn create_issue(&mut self, variables: &Map<String, Value>) -> Result<Value, Value> {
        let repo_id = variables
            .get("repositoryId")
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(repo) = self
            .served_repos()
            .into_iter()
            .find(|repo| repo_node_id(repo) == repo_id)
        else {
            return Err(not_found_at("createIssue", repo_id));
        };
        let text = |key: &str| variables.get(key).and_then(Value::as_str).unwrap_or("");
        let (title, body) = (text("title"), text("body"));
        let assignees = split::assignees_of(variables)?;
        let mut highest = 0;
        for served in self.routes.values().flatten() {
            each_object(&served.canned.body, &mut |object| {
                if let Some(number) = number_in(object, &repo) {
                    highest = highest.max(number);
                }
            });
        }
        let number = highest + 1;
        let url = format!("https://github.com/{repo}/issues/{number}");
        let stamp = now_secs().max(self.last_edit + 1);
        self.last_edit = stamp;
        self.created.push(CreatedIssue {
            repo: repo.clone(),
            number,
            title: title.to_owned(),
            body: body.to_owned(),
            at: now_secs(),
        });
        let fields = json!({
            "number": number,
            "url": url,
            "state": "OPEN",
            "title": title,
            "updatedAt": iso8601(stamp),
            "body": body,
            "issueType": null,
            "assignees": { "nodes": assignees },
            "parent": null,
            "blockedBy": { "nodes": [] },
            "subIssuesSummary": { "total": 0, "completed": 0, "percentCompleted": 0 },
            "subIssues": { "nodes": [] },
            "closedByPullRequestsReferences": { "nodes": [] },
        });
        let pages = self
            .routes
            .get_mut(&Route::Graphql(READ_ISSUES_OPERATION.to_owned()))
            .into_iter()
            .flatten();
        for served in pages {
            if repo_of_variables(&served.canned.variables).as_deref() != Some(repo.as_str()) {
                continue;
            }
            if let Some(issues) = served.canned.body["data"]["repository"].as_object_mut() {
                issues.insert(format!("i{number}"), fields.clone());
                break;
            }
        }
        let (owner, name) = repo.split_once('/').unwrap_or((repo.as_str(), ""));
        let facts = Canned {
            variables: json!({ "owner": owner, "name": name, "number": number })
                .as_object()
                .cloned()
                .unwrap_or_default(),
            query: Map::new(),
            no_required_reviews: false,
            file: None,
            content_type: None,
            bytes: None,
            body: json!({ "data": { "repository": { "issue": {
                "number": number,
                "url": url,
                "title": title,
                "body": body,
                "issueType": null,
                "state": "OPEN",
                "comments": { "nodes": [] },
                "parent": null,
                "blockedBy": { "nodes": [] },
                "closedByPullRequestsReferences": { "nodes": [] },
                "projectItems": { "nodes": [] },
            } } } }),
        };
        self.routes
            .entry(Route::Graphql(READ_RATING_FACTS_OPERATION.to_owned()))
            .or_default()
            .push(Served {
                source: PathBuf::from(format!("<created {repo}#{number}>")),
                canned: facts,
            });
        let id = issue_node_id(&repo, number);
        Ok(json!({ "data": { "createIssue": { "issue": {
            "id": id,
            "number": number,
            "url": url,
        } } } }))
    }
}

/// `owner/name` of a request's or a fixture's `owner` and `name` variables.
/// The terms of a search's text: `key:value` (a quoted value may hold spaces), or a bare word
/// with no key.
fn search_terms(query: &str) -> Vec<(Option<String>, String)> {
    let mut terms = Vec::new();
    let mut rest = query.trim_start();
    while !rest.is_empty() {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        match word.split_once(':') {
            Some((key, value)) if value.starts_with('"') => {
                let after = &rest[key.len() + 2..];
                let close = after.find('"').unwrap_or(after.len());
                terms.push((Some(key.to_owned()), after[..close].to_owned()));
                rest = after.get(close + 1..).unwrap_or("").trim_start();
                continue;
            }
            Some((key, value)) => terms.push((Some(key.to_owned()), value.to_owned())),
            None => terms.push((None, word.to_owned())),
        }
        rest = rest[end..].trim_start();
    }
    terms
}

fn repo_of_variables(variables: &Map<String, Value>) -> Option<String> {
    let owner = variables.get("owner")?.as_str()?;
    let name = variables.get("name")?.as_str()?;
    Some(format!("{owner}/{name}"))
}

/// The stable node id the fake gives the issue `repo#number`: `I_<owner>_<name>_<n>`.
pub(super) fn issue_node_id(repo: &str, number: u64) -> String {
    format!("I_{}_{number}", repo.replace('/', "_"))
}

/// What a user's node id starts with: `U_<login>`.
const USER_ID_PREFIX: &str = "U_";

/// The node id the fake gives the user `login`: `U_<login>`.
fn viewer_node_id(login: &str) -> String {
    format!("{USER_ID_PREFIX}{login}")
}

/// The node id the fake gives a served repository: `R_<owner>_<name>`.
pub(super) fn repo_node_id(repo: &str) -> String {
    format!("R_{}", repo.replace('/', "_"))
}

/// GitHub's answer to a `repository(owner:, name:)` that does not resolve.
pub(super) fn repo_not_found(variables: &Map<String, Value>) -> Value {
    let repo = repo_of_variables(variables).unwrap_or_default();
    json!({
        "data": { "repository": null },
        "errors": [{
            "type": "NOT_FOUND",
            "path": ["repository"],
            "message": format!("Could not resolve to a Repository with the name '{repo}'."),
        }],
    })
}

/// The number of an issue object of `repo` (by its `url`, or its `number` and
/// `repository.nameWithOwner`).
fn number_in(object: &Map<String, Value>, repo: &str) -> Option<u64> {
    let number = object.get("number")?.as_u64()?;
    let by_url = object
        .get("url")
        .and_then(Value::as_str)
        .is_some_and(|url| url.starts_with(&format!("https://github.com/{repo}/issues/")));
    let by_repo = object
        .get("repository")
        .and_then(|repository| repository.get("nameWithOwner"))
        .and_then(Value::as_str)
        == Some(repo);
    (by_url || by_repo).then_some(number)
}

/// The budget a path spends: `graphql`, `search` for REST's `/search/…`, else `core`.
fn resource_of(path: &str) -> Resource {
    if path == "/graphql" {
        Resource::Graphql
    } else if path.starts_with("/search/") {
        Resource::Search
    } else {
        Resource::Core
    }
}

/// An issue named `owner/name#n`, matched as [`super::FakeGithub::edit_issue`] says: by its
/// `url`, or by its `number` and `repository.nameWithOwner`.
struct IssueRef<'a> {
    repo: &'a str,
    number: u64,
    url: String,
}

impl<'a> IssueRef<'a> {
    fn parse(key: &'a str) -> Result<Self, ScenarioError> {
        let bad_key = || ScenarioError::BadKey(key.to_owned());
        let (repo, number) = key.split_once('#').ok_or_else(bad_key)?;
        let number: u64 = number.parse().map_err(|_| bad_key())?;
        if repo.split('/').filter(|half| !half.is_empty()).count() != 2 {
            return Err(bad_key());
        }
        Ok(Self {
            repo,
            number,
            url: format!("https://github.com/{repo}/issues/{number}"),
        })
    }

    fn is(&self, object: &Map<String, Value>) -> bool {
        object.get("url").and_then(Value::as_str) == Some(self.url.as_str())
            || (object.get("number").and_then(Value::as_u64) == Some(self.number)
                && object
                    .get("repository")
                    .and_then(|repository| repository.get("nameWithOwner"))
                    .and_then(Value::as_str)
                    == Some(self.repo))
    }
}

/// A Status option to write into a card's `fieldValues`.
struct StatusOption<'a> {
    field_id: &'a Value,
    field_name: &'a Value,
    id: &'a Value,
    name: &'a Value,
}

/// Sets `option` on every card in `pages` that `is_card`; whether there was one.
fn write_status<'a>(
    pages: impl IntoIterator<Item = &'a mut Served>,
    is_card: &dyn Fn(&Map<String, Value>) -> bool,
    option: &StatusOption<'_>,
) -> bool {
    let mut moved = false;
    for served in pages {
        for_each_object_mut(&mut served.canned.body, &mut |object| {
            if !is_card(object) {
                return;
            }
            let Some(nodes) = object
                .get_mut("fieldValues")
                .and_then(|values| values.get_mut("nodes"))
                .and_then(Value::as_array_mut)
            else {
                return;
            };
            moved = true;
            if let Some(node) = nodes
                .iter_mut()
                .find(|node| node["field"]["id"] == *option.field_id)
            {
                node["name"] = option.name.clone();
                node["optionId"] = option.id.clone();
            } else {
                nodes.push(json!({
                    "__typename": "ProjectV2ItemFieldSingleSelectValue",
                    "name": option.name,
                    "optionId": option.id,
                    "field": { "id": option.field_id, "name": option.field_name },
                }));
            }
        });
    }
    moved
}

/// GitHub's answer to a `MoveStatus` naming an id that does not resolve.
fn not_found(id: &str) -> Value {
    not_found_at("updateProjectV2ItemFieldValue", id)
}

/// GitHub's answer to the mutation `field` naming an id that does not resolve.
fn not_found_at(field: &str, id: &str) -> Value {
    json!({
        "data": { field: null },
        "errors": [{
            "type": "NOT_FOUND",
            "path": [field],
            "locations": [{ "line": 1, "column": 120 }],
            "message": format!("Could not resolve to a node with the global id of '{id}'"),
        }],
    })
}

/// Calls `visit` on every object in the tree, parents first.
fn each_object(value: &Value, visit: &mut dyn FnMut(&Map<String, Value>)) {
    match value {
        Value::Object(object) => {
            visit(object);
            for value in object.values() {
                each_object(value, visit);
            }
        }
        Value::Array(values) => {
            for value in values {
                each_object(value, visit);
            }
        }
        _ => {}
    }
}

/// The first object in the tree that `matches`, depth first.
fn find_object<'a>(
    value: &'a Value,
    matches: &dyn Fn(&Map<String, Value>) -> bool,
) -> Option<&'a Map<String, Value>> {
    match value {
        Value::Object(object) if matches(object) => Some(object),
        Value::Object(object) => object
            .values()
            .find_map(|value| find_object(value, matches)),
        Value::Array(values) => values.iter().find_map(|value| find_object(value, matches)),
        _ => None,
    }
}

/// Calls `visit` on every object in the tree, parents first.
fn for_each_object_mut(value: &mut Value, visit: &mut dyn FnMut(&mut Map<String, Value>)) {
    match value {
        Value::Object(object) => {
            visit(object);
            for value in object.values_mut() {
                for_each_object_mut(value, visit);
            }
        }
        Value::Array(values) => {
            for value in values {
                for_each_object_mut(value, visit);
            }
        }
        _ => {}
    }
}

/// A weak entity tag from the body, stable for one body.
pub(super) fn etag_of(body: &str) -> String {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    let mut etag = String::from("W/\"");
    let _ = write!(etag, "{:016x}", hasher.finish());
    etag.push('"');
    etag
}

pub(super) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

/// `2026-11-01T13:00:00Z` from Unix seconds (the civil-from-days algorithm, proleptic Gregorian).
fn iso8601(secs: u64) -> String {
    let days = secs / 86_400;
    let rest = secs % 86_400;
    let (hour, minute, second) = (rest / 3600, rest % 3600 / 60, rest % 60);
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_formats_unix_seconds() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_793_538_000), "2026-11-01T13:00:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn a_null_key_matches_an_absent_variable() {
        let canned: Canned =
            serde_json::from_value(json!({ "variables": { "after": null }, "body": {} })).unwrap();

        assert!(canned.matches_variables(&Map::new()));
        assert!(canned.matches_variables(json!({ "after": null }).as_object().unwrap()));
        assert!(!canned.matches_variables(json!({ "after": "Y3Vyc29yOjg=" }).as_object().unwrap()));
    }
}
