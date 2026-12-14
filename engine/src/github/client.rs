//! [`GithubClient`]: one HTTP client for REST and GraphQL, the budgets, the back-off and the
//! state.
//!
//! Each resource (`core` for REST, `graphql`) has a lane: one call at a time, as GitHub's
//! guidance on secondary limits asks ("make requests serially"), so during a back-off exactly
//! one request is in flight when the wait ends. A call takes its lane, refuses itself when the
//! budget forbids it (without sending), waits out the lane's back-off, sends, reads the
//! headers into the budget, and classifies the answer; the back-off and the state follow from
//! that class (`domain::github`).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::header::{
    ACCEPT, AUTHORIZATION, CONTENT_TYPE, ETAG, HeaderValue, IF_NONE_MATCH, USER_AGENT,
};
use reqwest::{RequestBuilder, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::{GithubError, Token, TokenSource};
use crate::domain::design_check::is_public_https;
use crate::domain::{
    BackOff, Budget, CallKind, Classified, GithubHealth, GithubState, MIN_POLL, RateHeaders,
    Resource, Seen, TOKEN_REFUSED, Timestamp, Wait, may_send, poll_interval, retry_after,
};
use crate::store::Clock;

/// GitHub's API, the default base.
pub const GITHUB_API: &str = "https://api.github.com";
/// The REST API version the client speaks.
const API_VERSION: &str = "2022-11-28";
/// How long one call may take, from connect to the last byte.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a connect may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// GraphQL's error type for a rate limit.
const RATE_LIMITED: &str = "RATE_LIMITED";
/// How many URLs the etag memory keeps (a body each); the oldest goes first. Paging makes a
/// URL per page: a repository scope is two, so this holds sixteen of them.
const ETAG_MEMORY: usize = 32;
/// How long the token source may take (a host's `gh auth token`); past it the call fails
/// as having no token, and the lane backs off.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(20);
/// The selection every GraphQL query makes, so its cost is measured.
const RATE_LIMIT_SELECTION: &str = "rateLimit { cost remaining resetAt }";
/// The REST media type of JSON answers.
const JSON_MEDIA: &str = "application/vnd.github+json";
/// The REST media type of a file's own bytes (a contents read).
const RAW_MEDIA: &str = "application/vnd.github.raw+json";

/// How the client runs: defaults for the engine, seams for tests and `--dev`.
#[derive(Debug, Clone, Copy)]
pub struct GithubOptions {
    /// Turn every mutation into a log line (`--write-guard`, with `--dev` only).
    pub write_guard: bool,
    /// The back-off rule; [`BackOff::GITHUB`] waits 60 s first.
    pub back_off: BackOff,
    /// A number in `-1.0..=1.0` for the back-off's ±20 %.
    pub jitter: fn() -> f64,
    /// Builds the HTTP client: at the start, and again on each call after it failed. A seam
    /// for tests (a build that fails); no flag reaches it.
    pub http: fn() -> Result<reqwest::Client, String>,
    /// The poll interval's floor: [`MIN_POLL`], never more than one probe a minute. A seam
    /// for tests (Ruling B-T10b), so a probe follows another in a moment, and for the debug
    /// engine's `--github-poll-floor`, which `serve` lets through only with `--dev` and a
    /// loopback `--github-url` (B-T10b amended 2026-11-29). That is a debug engine and a local
    /// server, not proof of the fake: a loopback proxy to the real GitHub passes it, so the
    /// e2e harness pairs the flag with the fake's own URL only.
    pub min_poll: Duration,
}

impl Default for GithubOptions {
    fn default() -> Self {
        Self {
            write_guard: false,
            back_off: BackOff::GITHUB,
            jitter: random_jitter,
            http: build_http,
            min_poll: MIN_POLL,
        }
    }
}

/// A GraphQL answer: its `data`, partial when `errors` is not empty, its errors, and the cost
/// the query reported (`rateLimit { cost }`, for the probe interval).
#[derive(Debug, Clone, PartialEq)]
pub struct GraphqlData<R> {
    /// `data`, read as `R`; `None` when GitHub sent `null`.
    pub data: Option<R>,
    /// `errors`; an alias that did not resolve is one, next to the rest of `data`.
    pub errors: Vec<GraphqlError>,
    /// `data.rateLimit.cost`, when the query selected it.
    pub cost: Option<u32>,
}

/// One entry of a GraphQL `errors` list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GraphqlError {
    /// `type`, such as `NOT_FOUND` or `RATE_LIMITED`.
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    /// The message.
    #[serde(default)]
    pub message: String,
    /// The path into `data`, such as `["repository", "i24"]`.
    #[serde(default)]
    pub path: Vec<Value>,
}

/// A REST `GET`'s answer.
#[derive(Debug, Clone, PartialEq)]
pub enum RestReply {
    /// A new body.
    Fresh(Value),
    /// `304`: the same as the last body for this URL, which the client kept. It cost nothing.
    NotModified(Value),
}

impl RestReply {
    /// The body, new or unchanged.
    #[must_use]
    pub fn into_body(self) -> Value {
        match self {
            Self::Fresh(body) | Self::NotModified(body) => body,
        }
    }
}

/// What [`GithubClient::mutate`] did.
#[derive(Debug, Clone, PartialEq)]
pub enum Mutation<R> {
    /// It was sent; GitHub's answer.
    Sent(GraphqlData<R>),
    /// The write guard logged it and sent nothing.
    Guarded,
}

/// Why [`GithubClient::mutate_once`] got no answer that reads, split by whether its request
/// left the engine: a write that is not safe to repeat may only be tried again when it never
/// left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationError {
    /// The client held it back before it was sent (its budget, the reserve, no token, a body
    /// that does not encode): GitHub never saw it.
    NotSent(GithubError),
    /// It was sent: GitHub may have applied it, whatever came back (a limit too, as GitHub can
    /// limit the answer of a write it took).
    Sent(GithubError),
}

impl MutationError {
    /// The error, whether or not the request left.
    #[must_use]
    pub fn into_error(self) -> GithubError {
        match self {
            Self::NotSent(error) | Self::Sent(error) => error,
        }
    }
}

/// What [`GithubClient::mutate_once`] came to, and when its request left.
#[derive(Debug)]
pub struct Attempt<T> {
    /// The answer, or why there is none.
    pub result: Result<T, MutationError>,
    /// The client's clock as the request was handed to the network; none when it never was.
    pub left_at: Option<Timestamp>,
}

/// The engine's one GitHub client. Cheap to clone: the clones share the budgets, the lanes and
/// the state.
#[derive(Clone)]
pub struct GithubClient {
    inner: Arc<Inner>,
}

struct Inner {
    /// `None` while it cannot be built; each call tries again.
    http: Mutex<Option<reqwest::Client>>,
    base: Url,
    tokens: Arc<dyn TokenSource>,
    clock: Arc<dyn Clock>,
    options: GithubOptions,
    core: tokio::sync::Mutex<Lane>,
    graphql: tokio::sync::Mutex<Lane>,
    shared: Mutex<Shared>,
    state: watch::Sender<GithubState>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let shared = self
            .shared
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(timer) = shared.lift.take() {
            timer.abort();
        }
    }
}

/// One resource's back-off, owned by the call holding the lane.
#[derive(Debug, Default, Clone)]
struct Lane {
    /// No call goes before this.
    until: Option<Instant>,
    /// Failed answers in a row; a wait GitHub's headers set is not one.
    failures: u32,
}

#[derive(Default)]
struct Shared {
    budgets: BTreeMap<Resource, Budget>,
    etags: Etags,
    /// The token kept, with the account it was read for (P5-C7).
    token: Option<(Token, Option<String>)>,
    health: GithubHealth,
    /// The last cost each GraphQL operation reported, for the probe's budget check.
    costs: HashMap<&'static str, u32>,
    /// What the last probe of each resource cost (its pages × `rateLimit.cost`), for the
    /// poll interval.
    probe_costs: BTreeMap<Resource, u32>,
    /// The timer that lifts the state's limit at its `until` (M0); at most one.
    lift: Option<AbortHandle>,
}

/// The last `etag` and body of each URL, for `If-None-Match`; at most [`ETAG_MEMORY`] URLs,
/// the oldest dropped first. A `304` answers with the kept body, so a read always has one.
#[derive(Default)]
struct Etags {
    /// Oldest first: `(url, etag, body)`. A call takes its body with the etag, so a body
    /// dropped while it is in flight still answers its `304`.
    entries: VecDeque<(String, String, Arc<Value>)>,
}

impl Etags {
    fn remove(&mut self, url: &str) {
        self.entries.retain(|(key, _, _)| key != url);
    }

    fn get(&self, url: &str) -> Option<(String, Arc<Value>)> {
        self.entries
            .iter()
            .find(|(key, _, _)| key == url)
            .map(|(_, etag, body)| (etag.clone(), Arc::clone(body)))
    }

    fn insert(&mut self, url: String, etag: String, body: Arc<Value>) {
        self.remove(&url);
        if self.entries.len() >= ETAG_MEMORY {
            self.entries.pop_front();
        }
        self.entries.push_back((url, etag, body));
    }
}

/// One HTTP answer, read whole.
struct Raw {
    status: u16,
    etag: Option<String>,
    rate: Option<RateHeaders>,
    retry_after: Option<Duration>,
    body: Vec<u8>,
}

/// The first answer readable as JSON; `None` for an empty or HTML body.
fn json_of(body: &[u8]) -> Option<Value> {
    serde_json::from_slice(body).ok()
}

impl GithubClient {
    /// A client of the API at `base` (`https://api.github.com`, or a fake's URL under `--dev`).
    /// It sends nothing until it is called. When the HTTP client cannot be built, it starts
    /// `unreachable` with the reason, as the first failure of each lane: the next call waits
    /// out the back-off, then builds it again (Ruling T8a). The engine runs on without GitHub.
    #[must_use]
    pub fn new(
        base: Url,
        tokens: Arc<dyn TokenSource>,
        clock: Arc<dyn Clock>,
        options: GithubOptions,
    ) -> Self {
        let mut shared = Shared::default();
        let (http, lane) = match (options.http)() {
            Ok(http) => (Some(http), Lane::default()),
            Err(reason) => {
                let now = clock.now();
                let shown = cannot_start(&reason);
                let failed = Classified::Unreachable {
                    reason: shown.clone(),
                };
                let wait = options.back_off.after(&failed, 0, (options.jitter)());
                shared
                    .health
                    .observe(Resource::Core, Seen::Unreachable { reason: shown }, &now);
                tracing::warn!(%reason, ?wait, "the GitHub client cannot start");
                let lane = Lane {
                    until: Some(Instant::now() + wait.duration(&now)),
                    failures: 1,
                };
                (None, lane)
            }
        };
        let (state, _) = watch::channel(shared.health.state().clone());
        Self {
            inner: Arc::new(Inner {
                http: Mutex::new(http),
                base,
                tokens,
                clock,
                options,
                core: tokio::sync::Mutex::new(lane.clone()),
                graphql: tokio::sync::Mutex::new(lane),
                shared: Mutex::new(shared),
                state,
            }),
        }
    }

    /// Whether the calls go through; a new value only on a real change.
    #[must_use]
    pub fn state(&self) -> watch::Receiver<GithubState> {
        self.inner.state.subscribe()
    }

    /// The client's clock, now.
    pub(crate) fn now(&self) -> Timestamp {
        self.inner.clock.now()
    }

    /// How long until the next probe on `resource`'s budget (`poll_interval`): the budget
    /// above the reserve spread to its reset at the last probe's measured cost
    /// ([`GithubClient::note_probe_cost`]; 1 before a probe measured one), at least the
    /// floor (`GithubOptions::min_poll`, [`MIN_POLL`]); the floor before GitHub reported a
    /// budget, or once it reset.
    #[must_use]
    pub fn poll_interval(&self, resource: Resource) -> Duration {
        let now = self.now();
        let cost = self
            .shared()
            .probe_costs
            .get(&resource)
            .copied()
            .unwrap_or(1);
        let floor = self.inner.options.min_poll;
        self.budget(resource)
            .filter(|budget| !budget.expired(&now))
            .map_or(floor, |budget| poll_interval(&budget, cost, &now, floor))
    }

    /// Records what the last probe of `resource` cost: its pages × `rateLimit.cost`. The
    /// next [`GithubClient::poll_interval`] spreads the budget by it.
    pub fn note_probe_cost(&self, resource: Resource, cost: u32) {
        self.shared().probe_costs.insert(resource, cost);
    }

    /// The cost the GraphQL `operation` last reported (`rateLimit.cost`), none before one
    /// answered: what a batch of such reads is measured by (the PR read budget).
    #[must_use]
    pub fn last_cost(&self, operation: &str) -> Option<u32> {
        self.shared().costs.get(operation).copied()
    }

    /// The last budget GitHub reported for `resource`, for the poll interval.
    #[must_use]
    pub fn budget(&self, resource: Resource) -> Option<Budget> {
        self.shared().budgets.get(&resource).cloned()
    }

    /// A GraphQL query named `operation`. Every value goes in `variables`, never into `query`;
    /// every query selects `rateLimit { cost remaining resetAt }`, so its cost is measured (a
    /// debug build checks it; a mutation cannot, `rateLimit` is a field of `Query`).
    ///
    /// # Errors
    /// See [`GithubError`]. `errors` with partial `data` are not an error.
    pub async fn graphql<V: Serialize, R: DeserializeOwned>(
        &self,
        operation: &'static str,
        query: &str,
        variables: V,
        kind: CallKind,
    ) -> Result<GraphqlData<R>, GithubError> {
        self.graphql_once(operation, query, variables, kind, &mut None)
            .await
            .map_err(MutationError::into_error)
    }

    /// [`GithubClient::graphql`], its error split by whether the request left, and `left` set
    /// to the client's clock as the request is handed to the network.
    async fn graphql_once<V: Serialize, R: DeserializeOwned>(
        &self,
        operation: &'static str,
        query: &str,
        variables: V,
        kind: CallKind,
        left: &mut Option<Timestamp>,
    ) -> Result<GraphqlData<R>, MutationError> {
        debug_assert!(
            kind == CallKind::Mutation
                || query
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .contains(RATE_LIMIT_SELECTION),
            "the query {operation} does not select `{RATE_LIMIT_SELECTION}`"
        );
        let body = serde_json::to_vec(&serde_json::json!({
            "query": query,
            "operationName": operation,
            "variables": variables,
        }))
        .map_err(|error| {
            MutationError::NotSent(GithubError::Shape(format!("{operation}: {error}")))
        })?;
        let url = self.url("/graphql").map_err(MutationError::NotSent)?;
        tracing::debug!(operation, ?kind, "github graphql");
        let cost = self.shared().costs.get(operation).copied().unwrap_or(1);
        let data = self
            .attempt(
                left,
                Resource::Graphql,
                kind,
                cost,
                |http, token| {
                    authorized(http.post(url.clone()), token)
                        .header(CONTENT_TYPE, "application/json")
                        .body(body.clone())
                },
                read_graphql,
            )
            .await?;
        let errors = data.errors;
        let cost = data.cost;
        if let Some(cost) = cost {
            self.shared().costs.insert(operation, cost);
        }
        let data = data
            .data
            .map(serde_json::from_value)
            .transpose()
            .map_err(|error| {
                MutationError::Sent(GithubError::Shape(format!("{operation}: {error}")))
            })?;
        Ok(GraphqlData { data, errors, cost })
    }

    /// A REST `GET` of `path` (from the API root, such as `/repos/acme/api/issues`) with
    /// `query`, sent with the last `etag` of that URL: a `304` is [`RestReply::NotModified`]
    /// with the body kept from that answer.
    ///
    /// # Errors
    /// See [`GithubError`].
    pub async fn rest_get(
        &self,
        path: &str,
        query: &[(&str, &str)],
        kind: CallKind,
    ) -> Result<RestReply, GithubError> {
        let mut url = self.url(path)?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let key = url.to_string();
        let kept = self.shared().etags.get(&key);
        let etag = kept.as_ref().map(|(etag, _)| etag.clone());
        tracing::debug!(path, ?kind, cached = etag.is_some(), "github rest");
        let (body, etag) = self
            .call(
                Resource::Core,
                kind,
                1,
                |http, token| {
                    let request = authorized(http.get(url.clone()), token);
                    match &etag {
                        Some(etag) => request.header(IF_NONE_MATCH, etag),
                        None => request,
                    }
                },
                |raw, _| match raw.status {
                    304 => Ok((None, None)),
                    _ => json_of(&raw.body)
                        .map(|body| (Some(body), raw.etag.clone()))
                        .ok_or_else(|| unreadable(raw.status)),
                },
            )
            .await?;
        let Some(body) = body else {
            // A `304` answers only an `If-None-Match`, which is sent only with a kept body.
            return match kept {
                Some((_, body)) => Ok(RestReply::NotModified(Value::clone(&body))),
                None => Err(GithubError::Shape(format!(
                    "{path}: a 304 to a request without an etag"
                ))),
            };
        };
        // A new body without an etag leaves nothing to revalidate: the kept one is stale.
        match etag {
            Some(etag) => self
                .shared()
                .etags
                .insert(key, etag, Arc::new(body.clone())),
            None => self.shared().etags.remove(&key),
        }
        Ok(RestReply::Fresh(body))
    }

    /// A REST `GET` of `path` (from the API root, its segments percent-encoded as a URL's,
    /// such as `/repos/acme/demo/contents/docs/a.png`) with `query`, asking the raw media type:
    /// the file's own bytes, on the `core` lane and budget like any REST read, at most `max`
    /// of them. No etag is kept.
    ///
    /// # Errors
    /// See [`GithubError`]; [`GithubError::Shape`] for an answer larger than `max`.
    pub(crate) async fn rest_raw(
        &self,
        path: &str,
        query: &[(&str, &str)],
        kind: CallKind,
        max: usize,
    ) -> Result<Vec<u8>, GithubError> {
        self.rest_bytes(path, query, kind, max, RAW_MEDIA).await
    }

    /// A REST `GET` of `path` whose answer is plain text, not JSON (a GitHub Actions job's log,
    /// which GitHub answers with a redirect to the log's own storage, followed here): its bytes,
    /// on the `core` lane and budget like any REST read, at most `max` of them.
    ///
    /// # Errors
    /// See [`GithubError`]; [`GithubError::Shape`] for an answer larger than `max`.
    pub(crate) async fn rest_text(
        &self,
        path: &str,
        kind: CallKind,
        max: usize,
    ) -> Result<Vec<u8>, GithubError> {
        self.rest_bytes(path, &[], kind, max, JSON_MEDIA).await
    }

    /// A REST `GET` of `path` with `query`, asking the media type `accept`: its bytes, at most
    /// `max` of them. No etag is kept.
    async fn rest_bytes(
        &self,
        path: &str,
        query: &[(&str, &str)],
        kind: CallKind,
        max: usize,
        accept: &'static str,
    ) -> Result<Vec<u8>, GithubError> {
        let mut url = self.url(path)?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        tracing::debug!(path, ?kind, "github rest raw");
        let body = self
            .call(
                Resource::Core,
                kind,
                1,
                |http, token| authorized_as(http.get(url.clone()), token, accept),
                |raw, _| Ok(raw.body.clone()),
            )
            .await?;
        if body.len() > max {
            return Err(GithubError::Shape(format!(
                "{path}: larger than {} MiB",
                max / (1024 * 1024)
            )));
        }
        Ok(body)
    }

    /// One `GET` of `url` outside the API (an image a PR body links), with this client's
    /// token as a bearer only when `token`; not on a lane nor a budget, so a failed download
    /// backs nothing off. Its body and content type on a success status within `max` bytes
    /// (read in chunks, so a larger one stops there), else why not.
    ///
    /// # Errors
    /// Why the download did not land, in words.
    pub async fn download(
        &self,
        url: &Url,
        token: bool,
        max: usize,
    ) -> Result<(Vec<u8>, Option<String>), String> {
        // A client of its own: the redirect policy is a client's, and a hop the engine
        // follows is as much a fetch as the first URL (checked by the caller).
        let http = build_http_with(download_redirects(&self.inner.base))?;
        let mut request = http.get(url.clone()).header(
            USER_AGENT,
            concat!("jarvis-engine/", env!("CARGO_PKG_VERSION")),
        );
        if token {
            let token = self.token().await.map_err(|error| error.to_string())?;
            if let Ok(mut value) = HeaderValue::from_str(&format!("Bearer {}", token.expose())) {
                value.set_sensitive(true);
                request = request.header(AUTHORIZATION, value);
            }
        }
        let too_large = || format!("larger than {} MiB", max / (1024 * 1024));
        let mut response = request
            .timeout(CALL_TIMEOUT)
            .send()
            .await
            .map_err(|error| error_chain(&error.without_url()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the URL answered {status}"));
        }
        if response
            .content_length()
            .is_some_and(|length| length > max as u64)
        {
            return Err(too_large());
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| error_chain(&error.without_url()))?
        {
            if body.len() + chunk.len() > max {
                return Err(too_large());
            }
            body.extend_from_slice(&chunk);
        }
        Ok((body, content_type))
    }

    /// A GraphQL mutation. Under the write guard it is logged (`operation` and `variables`,
    /// at info) and not sent.
    ///
    /// # Errors
    /// As [`GithubClient::graphql`].
    pub async fn mutate<V: Serialize, R: DeserializeOwned>(
        &self,
        operation: &'static str,
        query: &'static str,
        variables: V,
    ) -> Result<Mutation<R>, GithubError> {
        self.mutate_once(operation, query, variables)
            .await
            .result
            .map_err(MutationError::into_error)
    }

    /// [`GithubClient::mutate`] for a write that is not safe to send twice: its error says
    /// whether the request left ([`MutationError`]), and when it left, if it did. That time is
    /// taken after every wait (the account, the back-off): a write held back for hours left
    /// only then.
    pub async fn mutate_once<V: Serialize, R: DeserializeOwned>(
        &self,
        operation: &'static str,
        query: &'static str,
        variables: V,
    ) -> Attempt<Mutation<R>> {
        let mut left_at = None;
        let result = self
            .mutation_once(operation, query, variables, &mut left_at)
            .await;
        Attempt { result, left_at }
    }

    async fn mutation_once<V: Serialize, R: DeserializeOwned>(
        &self,
        operation: &'static str,
        query: &'static str,
        variables: V,
        left: &mut Option<Timestamp>,
    ) -> Result<Mutation<R>, MutationError> {
        if self.inner.options.write_guard {
            let variables = serde_json::to_string(&variables)
                .map_err(|error| MutationError::NotSent(GithubError::Shape(error.to_string())))?;
            tracing::info!(operation, %variables, "write guard: the mutation was not sent");
            return Ok(Mutation::Guarded);
        }
        // P5-C7: a write waits, before it is sent, while the machines' accounts disagree.
        if let Err(line) = self.inner.tokens.account() {
            tracing::info!(operation, %line, "a GitHub write waits for one account");
        }
        self.inner.tokens.one_account().await;
        self.graphql_once(operation, query, variables, CallKind::Mutation, left)
            .await
            .map(Mutation::Sent)
    }

    /// One call on `resource`'s lane, expected to cost `cost`: `build` the request with the
    /// token, send it, `read` the `2xx` or `304` answer. Every outcome sets the back-off and the
    /// state.
    async fn call<T>(
        &self,
        resource: Resource,
        kind: CallKind,
        cost: u32,
        build: impl Fn(&reqwest::Client, &Token) -> RequestBuilder,
        read: impl FnOnce(&Raw, &Timestamp) -> Result<T, Classified>,
    ) -> Result<T, GithubError> {
        self.attempt(&mut None, resource, kind, cost, build, read)
            .await
            .map_err(MutationError::into_error)
    }

    /// [`GithubClient::call`], its error split by whether the request was handed to the
    /// network: everything before `send` never reached GitHub. `left` is set to the client's
    /// clock right before `send`.
    async fn attempt<T>(
        &self,
        left: &mut Option<Timestamp>,
        resource: Resource,
        kind: CallKind,
        cost: u32,
        build: impl Fn(&reqwest::Client, &Token) -> RequestBuilder,
        read: impl FnOnce(&Raw, &Timestamp) -> Result<T, Classified>,
    ) -> Result<T, MutationError> {
        let mut lane = self.lane(resource).lock().await;
        self.check_budget(resource, kind, cost)
            .map_err(MutationError::NotSent)?;
        // Read, wait, then clear: a call dropped during the wait leaves the back-off in place.
        if let Some(until) = lane.until {
            tokio::time::sleep_until(until).await;
            lane.until = None;
            // The wait may have ended at a reset, or past one that a refusal reported.
            self.check_budget(resource, kind, cost)
                .map_err(MutationError::NotSent)?;
        }
        let http = match self.http() {
            Ok(http) => http,
            Err(reason) => {
                let failed = Classified::Unreachable { reason };
                let error = self.settle(&mut lane, resource, &failed);
                return Err(MutationError::NotSent(
                    error.unwrap_or_else(|| unreachable_error(&failed)),
                ));
            }
        };
        let token = match self.token().await {
            Ok(token) => token,
            Err(error) => {
                let failed = Classified::Unreachable {
                    reason: error.to_string(),
                };
                self.settle(&mut lane, resource, &failed);
                return Err(MutationError::NotSent(error));
            }
        };
        *left = Some(self.inner.clock.now());
        let raw = match self.send(build(&http, &token)).await {
            Ok(raw) => raw,
            Err(failed) => {
                let error = self.settle(&mut lane, resource, &failed);
                return Err(MutationError::Sent(
                    error.unwrap_or_else(|| unreachable_error(&failed)),
                ));
            }
        };
        if let Some(rate) = &raw.rate {
            // The budget the headers name: a `/search/…` answer reports `search`'s, which
            // says nothing of `core`'s. Without the header, the call's own.
            if let Some(named) = rate
                .resource
                .as_deref()
                .map_or(Some(resource), Resource::named)
            {
                self.shared().budgets.insert(named, rate.budget());
            } else {
                tracing::debug!(
                    resource = rate.resource.as_deref(),
                    "a budget the client does not keep"
                );
            }
        }
        let classified = Classified::of(
            raw.status,
            raw.rate.as_ref(),
            raw.retry_after,
            &String::from_utf8_lossy(&raw.body),
            &self.inner.clock.now(),
        );
        let outcome = match classified {
            Classified::Answered | Classified::NotModified => read(&raw, &self.inner.clock.now()),
            other => Err(other),
        };
        match outcome {
            Ok(value) => {
                self.settle(&mut lane, resource, &Classified::Answered);
                Ok(value)
            }
            Err(Classified::Refused { status }) => {
                self.settle(&mut lane, resource, &Classified::Refused { status });
                Err(MutationError::Sent(GithubError::Refused {
                    status,
                    message: message_of(&raw.body),
                }))
            }
            Err(failed) => {
                if failed == Classified::Unauthorized {
                    // The next attempt, after the back-off, asks the source again.
                    self.shared().token = None;
                }
                let error = self.settle(&mut lane, resource, &failed);
                Err(MutationError::Sent(
                    error.unwrap_or_else(|| unreachable_error(&failed)),
                ))
            }
        }
    }

    /// Refuses the call before it is sent when the budget forbids it: a probe into the
    /// reserve, anything below the floor (which is the state `limited` until the reset).
    fn check_budget(
        &self,
        resource: Resource,
        kind: CallKind,
        cost: u32,
    ) -> Result<(), GithubError> {
        let now = self.inner.clock.now();
        let mut shared = self.shared();
        let Some(budget) = shared.budgets.get(&resource).cloned() else {
            return Ok(());
        };
        if budget.expired(&now) {
            shared.budgets.remove(&resource);
            return Ok(());
        }
        if may_send(&budget, kind, cost) {
            return Ok(());
        }
        let until = budget.reset.clone();
        if kind == CallKind::Probe && may_send(&budget, CallKind::UserRead, cost) {
            return Err(GithubError::Reserved { resource, until });
        }
        let seen = Seen::Limited {
            until: until.clone(),
        };
        if let Some(state) = shared.health.observe(resource, seen, &now) {
            self.publish(&mut shared, state);
        }
        Err(GithubError::Limited { resource, until })
    }

    /// Sets the lane's back-off and folds the outcome into the state; the error a limit or a
    /// failure is reported as (`None` for an answer).
    fn settle(
        &self,
        lane: &mut Lane,
        resource: Resource,
        classified: &Classified,
    ) -> Option<GithubError> {
        let now = self.inner.clock.now();
        let wait = self.inner.options.back_off.after(
            classified,
            lane.failures,
            (self.inner.options.jitter)(),
        );
        if wait == Wait::Now {
            lane.failures = 0;
            lane.until = None;
        } else {
            // A wait GitHub's headers set is its schedule: only a failed answer doubles the
            // next wait.
            if !classified.waits_on_headers() {
                lane.failures = lane.failures.saturating_add(1);
            }
            lane.until = Some(Instant::now() + wait.duration(&now));
        }
        let until = wait.ends(&now);
        let (seen, error) = match classified {
            Classified::Answered | Classified::NotModified | Classified::Refused { .. } => {
                (Seen::Answered, None)
            }
            Classified::SecondaryLimit { .. } | Classified::PrimaryLimit { .. } => (
                Seen::Limited {
                    until: until.clone(),
                },
                Some(GithubError::Limited { resource, until }),
            ),
            Classified::Unauthorized => (
                Seen::Unreachable {
                    reason: TOKEN_REFUSED.to_owned(),
                },
                Some(GithubError::Unreachable {
                    reason: TOKEN_REFUSED.to_owned(),
                }),
            ),
            Classified::Unreachable { reason } => (
                Seen::Unreachable {
                    reason: reason.clone(),
                },
                Some(GithubError::Unreachable {
                    reason: reason.clone(),
                }),
            ),
        };
        if wait != Wait::Now {
            tracing::info!(%resource, ?classified, ?wait, "github back-off");
        }
        let mut shared = self.shared();
        if let Some(state) = shared.health.observe(resource, seen, &now) {
            self.publish(&mut shared, state);
        }
        error
    }

    /// Publishes a new state, under the lock that changed it so states go out in order. A
    /// `limited` state gets the one timer that lifts it at its `until` (M0); any other change
    /// stops the old timer.
    fn publish(&self, shared: &mut Shared, state: GithubState) {
        tracing::info!(?state, "github state");
        if let Some(timer) = shared.lift.take() {
            timer.abort();
        }
        if let GithubState::Limited { until, .. } = &state {
            shared.lift = self.lift_at(until.clone());
        }
        self.inner.state.send_replace(state);
    }

    /// M0: at `until`, the limits that passed lift with no call, so the state goes `ok` by
    /// itself unless a call changed it since (`GithubHealth::lift_passed` keeps a later
    /// limit). The timer holds the client weakly: a dropped client is not kept alive, and its
    /// drop aborts the timer.
    fn lift_at(&self, until: Timestamp) -> Option<AbortHandle> {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            tracing::warn!("no runtime for the limit's timer: the next call lifts it");
            return None;
        };
        let inner = Arc::downgrade(&self.inner);
        let timer = runtime.spawn(async move {
            loop {
                let left = {
                    let Some(inner) = inner.upgrade() else { return };
                    Wait::Until(until.clone()).duration(&inner.clock.now())
                };
                if left.is_zero() {
                    break;
                }
                tokio::time::sleep(left).await;
            }
            let Some(inner) = inner.upgrade() else { return };
            let client = GithubClient { inner };
            let now = client.inner.clock.now();
            let mut shared = client.shared();
            if let Some(state) = shared.health.lift_passed(&now) {
                client.publish(&mut shared, state);
            }
        });
        Some(timer.abort_handle())
    }

    /// The HTTP client, built now if it could not be before.
    fn http(&self) -> Result<reqwest::Client, String> {
        let mut http = self
            .inner
            .http
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(http) = http.as_ref() {
            return Ok(http.clone());
        }
        let built = (self.inner.options.http)().map_err(|reason| cannot_start(&reason))?;
        *http = Some(built.clone());
        Ok(built)
    }

    /// The token in memory, else a new one from the source, which has [`TOKEN_TIMEOUT`] to
    /// give it. An empty or blank token is no token; it is not kept, so the next call asks
    /// again.
    async fn token(&self) -> Result<Token, GithubError> {
        // P5-C7: none while the machines' accounts disagree, and a token kept for another
        // account than the source's now is dropped: it never follows a login switch.
        let account = self.inner.tokens.account().map_err(GithubError::NoToken)?;
        if let Some((token, of)) = self.shared().token.clone() {
            if of == account {
                return Ok(token);
            }
            tracing::info!("the GitHub account changed: the kept token is dropped");
        }
        let token = tokio::time::timeout(TOKEN_TIMEOUT, self.inner.tokens.token())
            .await
            .map_err(|_| {
                GithubError::NoToken(format!(
                    "the token was not read within {} s",
                    TOKEN_TIMEOUT.as_secs()
                ))
            })??;
        if token.expose().trim().is_empty() {
            tracing::warn!("the token source gave a blank token: no token");
            return Err(GithubError::NoToken("the token is blank".to_owned()));
        }
        self.shared().token = Some((token.clone(), account));
        Ok(token)
    }

    /// Sends `request` and reads the whole answer; a failure to connect or to read is
    /// [`Classified::Unreachable`].
    async fn send(&self, request: RequestBuilder) -> Result<Raw, Classified> {
        let did_not_answer = |error: reqwest::Error| Classified::Unreachable {
            reason: format!(
                "GitHub did not answer: {}",
                error_chain(&error.without_url())
            ),
        };
        let response = request.send().await.map_err(did_not_answer)?;
        let status = response.status().as_u16();
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
            })
            .collect();
        let pairs: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let rate = RateHeaders::parse(&pairs);
        let retry_after = retry_after(&pairs);
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = response.bytes().await.map_err(did_not_answer)?.to_vec();
        tracing::debug!(
            status,
            remaining = rate.as_ref().map(|rate| rate.remaining),
            "github answered"
        );
        Ok(Raw {
            status,
            etag,
            rate,
            retry_after,
            body,
        })
    }

    fn url(&self, path: &str) -> Result<Url, GithubError> {
        let base = self.inner.base.as_str().trim_end_matches('/');
        Url::parse(&format!("{base}{path}"))
            .map_err(|error| GithubError::Shape(format!("no URL for {path}: {error}")))
    }

    fn lane(&self, resource: Resource) -> &tokio::sync::Mutex<Lane> {
        match resource {
            Resource::Core => &self.inner.core,
            Resource::Graphql => &self.inner.graphql,
        }
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        // Each step under the lock is one assignment, so a panic leaves it whole.
        self.inner
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// The request with the client's headers and the token, marked sensitive so no layer logs it.
fn authorized(request: RequestBuilder, token: &Token) -> RequestBuilder {
    authorized_as(request, token, JSON_MEDIA)
}

/// [`authorized`], asking the media type `accept`.
fn authorized_as(request: RequestBuilder, token: &Token, accept: &'static str) -> RequestBuilder {
    let mut request = request
        .header(ACCEPT, accept)
        .header("x-github-api-version", API_VERSION);
    if let Ok(mut value) = HeaderValue::from_str(&format!("Bearer {}", token.expose())) {
        value.set_sensitive(true);
        request = request.header(AUTHORIZATION, value);
    }
    request.header(
        USER_AGENT,
        concat!("jarvis-engine/", env!("CARGO_PKG_VERSION")),
    )
}

/// The GraphQL envelope, before `data` is read as the caller's type.
#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    data: Option<Value>,
    #[serde(default)]
    errors: Option<Vec<GraphqlError>>,
}

/// A GraphQL `200`: its data and errors, or the limit its errors name, or unreachable when
/// the body is not a GraphQL answer.
fn read_graphql(raw: &Raw, now: &Timestamp) -> Result<GraphqlData<Value>, Classified> {
    let envelope: Envelope =
        serde_json::from_slice(&raw.body).map_err(|_| unreadable(raw.status))?;
    if envelope.data.is_none() && envelope.errors.is_none() {
        return Err(unreadable(raw.status));
    }
    let errors = envelope.errors.unwrap_or_default();
    if errors
        .iter()
        .any(|error| error.kind.as_deref() == Some(RATE_LIMITED))
    {
        return Err(Classified::graphql_rate_limited(
            raw.rate.as_ref(),
            raw.retry_after,
            now,
        ));
    }
    let data = envelope.data.filter(|data| !data.is_null());
    let cost = data
        .as_ref()
        .and_then(|data| data["rateLimit"]["cost"].as_u64())
        .and_then(|cost| u32::try_from(cost).ok());
    Ok(GraphqlData { data, errors, cost })
}

/// The reqwest client the engine uses: rustls with the `ring` provider, the timeouts, the
/// user agent.
fn build_http() -> Result<reqwest::Client, String> {
    build_http_with(reqwest::redirect::Policy::default())
}

/// The redirect policy of a download: at most [`MAX_REDIRECTS`] hops, each one public `https`
/// ([`is_public_https`]). The one exemption is the configured GitHub base's own origin, so the
/// fake GitHub (`http://127.0.0.1`) a test points the engine at can redirect to itself; with
/// the real base (`https://api.github.com`) it names a public host anyway.
fn download_redirects(base: &Url) -> reqwest::redirect::Policy {
    let base = base.origin();
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if is_public_https(attempt.url()) || attempt.url().origin() == base {
            attempt.follow()
        } else {
            attempt.error(NOT_PUBLIC_REDIRECT)
        }
    })
}

/// How many redirects a download follows (reqwest's own default).
const MAX_REDIRECTS: usize = 10;

/// Why a download stopped at a redirect.
const NOT_PUBLIC_REDIRECT: &str = "redirect to a host that is not public https";

fn build_http_with(redirect: reqwest::redirect::Policy) -> Result<reqwest::Client, String> {
    // rustls takes its crypto from the process default; `ring` is the one built in. A second
    // client finds it installed, which is the `Err` ignored here.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .redirect(redirect)
        .timeout(CALL_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("jarvis-engine/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| error_chain(&error))
}

fn cannot_start(reason: &str) -> String {
    format!("the GitHub client cannot start: {reason}")
}

fn unreadable(status: u16) -> Classified {
    Classified::Unreachable {
        reason: format!("GitHub answered {status} with a body that does not read"),
    }
}

/// The error of a failure `settle` did not name (it names every one but an answer).
fn unreachable_error(failed: &Classified) -> GithubError {
    GithubError::Unreachable {
        reason: format!("{failed:?}"),
    }
}

/// GitHub's REST `message`, else the start of the body.
fn message_of(body: &[u8]) -> String {
    json_of(body)
        .and_then(|body| body["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| String::from_utf8_lossy(body).chars().take(200).collect())
}

/// An error and its sources, one line.
fn error_chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let _ = write!(text, ": {cause}");
        source = cause.source();
    }
    text
}

/// A number in `-1.0..=1.0` from the standard library's per-process random hash keys.
fn random_jitter() -> f64 {
    let bits = RandomState::new().build_hasher().finish();
    let high = u32::try_from(bits >> 32).unwrap_or(0);
    f64::from(high) / f64::from(u32::MAX) * 2.0 - 1.0
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use std::sync::Arc;
    use std::time::Duration;

    use super::{ETAG_MEMORY, Etags, GithubClient, GithubOptions, Url};
    use crate::domain::{Budget, CallKind, GithubState, MIN_POLL, Resource, Timestamp};
    use crate::github::{GithubError, Token, TokenFuture, TokenSource};
    use crate::store::{Clock as _, SystemClock};

    struct NoCalls;

    impl TokenSource for NoCalls {
        fn token(&self) -> TokenFuture<'_> {
            Box::pin(async { Ok(Token::new("gho_acme_unit")) })
        }
    }

    /// A token source of a workspace whose account can change: each fetch is a new token,
    /// and `one_account` waits until `agree` is set.
    struct Switching {
        account: std::sync::Mutex<Result<Option<String>, String>>,
        fetched: std::sync::atomic::AtomicUsize,
        agree: tokio::sync::watch::Sender<bool>,
    }

    impl Switching {
        fn new(account: Result<Option<String>, String>) -> Arc<Self> {
            Arc::new(Self {
                account: std::sync::Mutex::new(account),
                fetched: std::sync::atomic::AtomicUsize::new(0),
                agree: tokio::sync::watch::channel(false).0,
            })
        }

        fn set(&self, account: Result<Option<String>, String>) {
            *self.account.lock().unwrap() = account;
        }
    }

    impl TokenSource for Switching {
        fn token(&self) -> TokenFuture<'_> {
            let n = self
                .fetched
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1;
            Box::pin(async move { Ok(Token::new(format!("gho_fetch_{n}"))) })
        }

        fn account(&self) -> Result<Option<String>, String> {
            self.account.lock().unwrap().clone()
        }

        fn one_account(&self) -> crate::github::AccountWait<'_> {
            let mut agree = self.agree.subscribe();
            Box::pin(async move {
                let _ = agree.wait_for(|agree| *agree).await;
            })
        }
    }

    fn client_of(source: Arc<Switching>) -> GithubClient {
        GithubClient::new(
            Url::parse("http://127.0.0.1:9").unwrap(),
            source,
            Arc::new(SystemClock),
            GithubOptions::default(),
        )
    }

    /// P5-C7: the token is kept for the account it was read for: while the machines' logins
    /// disagree there is none (the line names them), and once the workspace is another account
    /// the kept token is dropped, never used as the new one's.
    #[tokio::test]
    async fn the_token_never_follows_a_login_switch_to_another_account() {
        let source = Switching::new(Ok(Some("reviewer-a".to_owned())));
        let client = client_of(Arc::clone(&source));
        assert_eq!(client.token().await.unwrap().expose(), "gho_fetch_1");
        assert_eq!(
            client.token().await.unwrap().expose(),
            "gho_fetch_1",
            "kept"
        );
        source.set(Err("Machines are signed in to GitHub as @reviewer-a and @reviewer-b: sign them in to one account".to_owned()));
        let refused = client.token().await.unwrap_err();
        assert!(
            matches!(&refused, GithubError::NoToken(line) if line.contains("@reviewer-b")),
            "{refused:?}"
        );
        source.set(Ok(Some("reviewer-b".to_owned())));
        assert_eq!(client.token().await.unwrap().expose(), "gho_fetch_2");
    }

    /// P5-C7: a write waits, before it is sent, while the machines' logins disagree; one
    /// account again lets it go.
    #[tokio::test]
    async fn a_write_waits_while_the_accounts_disagree() {
        let source = Switching::new(Err("Machines disagree".to_owned()));
        let client = client_of(Arc::clone(&source));
        let write = client.mutate::<_, serde_json::Value>("addLabels", "mutation { x }", json!({}));
        let mut write = std::pin::pin!(write);
        let waited = tokio::time::timeout(Duration::from_millis(200), &mut write).await;
        assert!(waited.is_err(), "the write went out: {waited:?}");
        assert_eq!(
            source.fetched.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "no token was read for it"
        );
        source.set(Ok(Some("reviewer-a".to_owned())));
        source.agree.send_replace(true);
        // The write goes on to read its token (its send then fails on the closed port, and the
        // client's back-off is not this test's).
        let _ = tokio::time::timeout(Duration::from_secs(2), &mut write).await;
        assert_eq!(
            source.fetched.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the write went on once the accounts agree"
        );
    }

    /// A client limited on `core` for an hour, by a call refused below the floor.
    fn limited_client() -> GithubClient {
        let client = GithubClient::new(
            Url::parse("http://127.0.0.1:9").unwrap(),
            Arc::new(NoCalls),
            Arc::new(SystemClock),
            GithubOptions::default(),
        );
        let reset = Timestamp::from_epoch_millis(SystemClock.now().epoch_millis() + 3_600_000);
        client.shared().budgets.insert(
            Resource::Core,
            Budget {
                limit: 5000,
                remaining: 0,
                reset,
            },
        );
        let refused = client.check_budget(Resource::Core, CallKind::UserRead, 1);
        assert!(matches!(refused, Err(GithubError::Limited { .. })));
        assert!(matches!(
            *client.state().borrow(),
            GithubState::Limited { .. }
        ));
        client
    }

    /// Ruling B-T10b: the poll's floor is a minute; only a test lowers it here (the one flag,
    /// `--github-poll-floor`, is gated in `serve`), with or without a budget.
    #[test]
    fn the_poll_floor_is_min_poll_unless_a_test_lowers_it() {
        assert_eq!(GithubOptions::default().min_poll, MIN_POLL);
        let floor = Duration::from_millis(200);
        let client = GithubClient::new(
            Url::parse("http://127.0.0.1:9").unwrap(),
            Arc::new(NoCalls),
            Arc::new(SystemClock),
            GithubOptions {
                min_poll: floor,
                ..GithubOptions::default()
            },
        );
        assert_eq!(
            client.poll_interval(Resource::Graphql),
            floor,
            "no budget yet"
        );
        client.shared().budgets.insert(
            Resource::Graphql,
            Budget {
                limit: 5000,
                remaining: 4000,
                reset: Timestamp::from_epoch_millis(SystemClock.now().epoch_millis() + 60_000),
            },
        );
        assert_eq!(
            client.poll_interval(Resource::Graphql),
            floor,
            "a budget spread thin"
        );
    }

    #[tokio::test]
    async fn a_limit_timer_does_not_keep_a_dropped_client_alive() {
        let client = limited_client();
        let timer = client.shared().lift.clone().unwrap();
        let inner = Arc::downgrade(&client.inner);
        // The timer runs up to its sleep: an hour, unless the drop aborts it.
        tokio::task::yield_now().await;

        drop(client);
        tokio::task::yield_now().await;

        assert!(
            inner.upgrade().is_none(),
            "the timer holds the client weakly"
        );
        assert!(timer.is_finished(), "the client's drop aborted its timer");
    }

    #[tokio::test]
    async fn a_new_limit_replaces_the_old_timer() {
        let client = limited_client();
        let first = client.shared().lift.clone().unwrap();
        client.shared().budgets.insert(
            Resource::Graphql,
            Budget {
                limit: 5000,
                remaining: 0,
                reset: Timestamp::from_epoch_millis(SystemClock.now().epoch_millis() + 7_200_000),
            },
        );

        let refused = client.check_budget(Resource::Graphql, CallKind::UserRead, 1);
        tokio::task::yield_now().await;

        assert!(refused.is_err());
        assert!(first.is_finished(), "one timer at a time");
        assert!(
            client
                .shared()
                .lift
                .as_ref()
                .is_some_and(|timer| !timer.is_finished())
        );
    }

    #[test]
    fn the_etag_memory_drops_the_oldest_url_past_its_bound() {
        let mut etags = Etags::default();
        for page in 0..=ETAG_MEMORY {
            etags.insert(
                format!("/issues?page={page}"),
                format!("W/\"{page}\""),
                Arc::new(json!([page])),
            );
        }

        assert_eq!(etags.entries.len(), ETAG_MEMORY);
        assert_eq!(etags.get("/issues?page=0"), None);
        assert_eq!(
            etags.get("/issues?page=1"),
            Some(("W/\"1\"".to_owned(), Arc::new(json!([1]))))
        );
    }

    #[test]
    fn a_new_etag_for_a_url_replaces_its_old_one_and_counts_as_new() {
        let mut etags = Etags::default();
        etags.insert("/a".to_owned(), "W/\"1\"".to_owned(), Arc::new(json!(1)));
        for page in 0..ETAG_MEMORY - 1 {
            etags.insert(
                format!("/b?page={page}"),
                "W/\"b\"".to_owned(),
                Arc::new(json!(0)),
            );
        }
        etags.insert("/a".to_owned(), "W/\"2\"".to_owned(), Arc::new(json!(2)));
        etags.insert("/c".to_owned(), "W/\"c\"".to_owned(), Arc::new(json!(3)));

        assert_eq!(
            etags.get("/a"),
            Some(("W/\"2\"".to_owned(), Arc::new(json!(2))))
        );
        assert_eq!(etags.get("/b?page=0"), None);
    }
}
