//! The GitHub client against the fake GitHub: budgets from the headers, `304`s, limits,
//! back-off, the state, a refused token, partial GraphQL data and the write guard.
//!
//! The back-off base is 20 ms here (60 s on GitHub), with no jitter, so a test that waits a
//! back-off out stays quick; the fake's reset is an hour away, so a test of a wait until the
//! reset checks the state and never waits.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/github_client.rs"]
mod github_client;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use github_client::{TOKEN, client, client_with, guarded, options};
use jarvis_engine::domain::IssueComment;
use jarvis_engine::domain::PrKey;
use jarvis_engine::domain::design_check::{ContentsRead, MAX_SHOT_BYTES, ShotSource, shot_source};
use jarvis_engine::domain::pr_facts::{
    MergeMethod, Mergeable, PullRequestNode, ReviewDecision, Reviewer,
};
use jarvis_engine::domain::review_write::{
    DiffSide, ReviewEvent, ReviewThread, SendError, SendOutcome,
};
use jarvis_engine::domain::{
    BackOff, CallKind, GithubState, IssueKey, IssueNodeId, IssueState, PrNodeId, PullRequestState,
    RepoName, Resource, ReviewerId, Source, TOKEN_REFUSED, ThreadId, Timestamp, UmbrellaChild,
};
use jarvis_engine::github::issue::{
    CreateRefusal, IssueNode, Opened, RepoNode, WriteOutcome, add_comment, create_issue,
    create_issue_once, issue_comments, issue_ids, issues_made_since, link_blocker, repo_check,
};
use jarvis_engine::github::pick::{PICK_LIMIT, PickFilter, Previewed, pick_issues, preview};
use jarvis_engine::github::pr::{
    MergeOutcome, close_issue, close_pull_request, job_log_tail, merge_pull_request, probe_pulls,
    read_contents, read_pr, reopen_pull_request, reply_to_thread, request_reviews, resolve_thread,
    umbrella_children,
};
use jarvis_engine::github::pr::{ReviewNotSent, add_pull_request_review};
use jarvis_engine::github::{
    GithubClient, GithubError, GithubOptions, Mutation, ReadError, RestReply, Token, TokenFuture,
    TokenSource, Url, read_issues, read_issues_of, read_rating_facts, read_scope,
};
use jarvis_engine::host::Hosts;
use jarvis_engine::protocol::PROTOCOL_VERSION;
use jarvis_engine::stdio::{Config, Sources};
use jarvis_engine::store::{Clock as _, Store, SystemClock};
use jarvis_engine::work::{BoardRunner, submit_review};
use serde_json::{Value, json};
use testkit::github::{
    FakeGithub, Resource as FakeResource, agents_fixtures_dir, fixture, prs_fixtures_dir,
    reviews_fixtures_dir,
};

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

const RATE_LIMIT: &str = "query RateLimit { rateLimit { cost remaining resetAt } }";
const READ_ISSUES: &str =
    "query ReadIssues($owner: String!, $name: String!) { rateLimit { cost remaining resetAt } }";
const MOVE_STATUS: &str = "mutation MoveStatus($projectId: ID!, $itemId: ID!, $fieldId: ID!, $optionId: String!) { updateProjectV2ItemFieldValue(input: {projectId: $projectId, itemId: $itemId, fieldId: $fieldId, value: {singleSelectOptionId: $optionId}}) { projectV2Item { id } } }";
const ISSUES: &str = "/repos/acme/api/issues";

/// Hands out its tokens in order, the last one for good, and counts the asks.
struct Tokens {
    tokens: Vec<&'static str>,
    asked: AtomicUsize,
}

impl Tokens {
    fn new(tokens: &[&'static str]) -> Arc<Self> {
        Arc::new(Self {
            tokens: tokens.to_vec(),
            asked: AtomicUsize::new(0),
        })
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl TokenSource for Tokens {
    fn token(&self) -> TokenFuture<'_> {
        let ask = self.asked.fetch_add(1, Ordering::SeqCst);
        let token = self.tokens[ask.min(self.tokens.len() - 1)];
        Box::pin(async move { Ok(Token::new(token)) })
    }
}

async fn rate_limit(client: &GithubClient, kind: CallKind) -> Result<Value, GithubError> {
    client
        .graphql::<_, Value>("RateLimit", RATE_LIMIT, json!({}), kind)
        .await
        .map(|data| data.data.unwrap())
}

async fn issues(client: &GithubClient) -> Result<RestReply, GithubError> {
    client
        .rest_get(ISSUES, &[("state", "open")], CallKind::UserRead)
        .await
}

fn state(client: &GithubClient) -> GithubState {
    client.state().borrow().clone()
}

#[tokio::test]
async fn rate_headers_update_the_budget() {
    let fake = FakeGithub::start().unwrap();
    let client = client(&fake);
    fake.set_remaining(FakeResource::Core, 1234);

    let answered = rate_limit(&client, CallKind::UserRead).await.unwrap();
    let rest = client
        .rest_get("/rate_limit", &[], CallKind::UserRead)
        .await
        .unwrap();

    let graphql = client.budget(Resource::Graphql).unwrap();
    assert_eq!((graphql.limit, graphql.remaining), (5000, 4999));
    assert_eq!(
        graphql.reset.epoch_millis(),
        Timestamp::new(answered["rateLimit"]["resetAt"].as_str().unwrap())
            .unwrap()
            .epoch_millis(),
        "the same instant as the body's resetAt"
    );
    assert_eq!(client.budget(Resource::Core).unwrap().remaining, 1234);
    assert!(matches!(rest, RestReply::Fresh(_)));
}

#[tokio::test]
async fn a_query_reports_its_cost() {
    let fake = FakeGithub::start().unwrap();
    let client = client(&fake);

    let data = client
        .graphql::<_, Value>("RateLimit", RATE_LIMIT, json!({}), CallKind::Probe)
        .await
        .unwrap();

    assert_eq!(data.cost, Some(1));
}

#[tokio::test]
async fn a_304_is_not_modified_and_costs_nothing() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let client = client(&fake);

    let first = issues(&client).await.unwrap();
    let after_first = client.budget(Resource::Core).unwrap().remaining;
    let again = issues(&client).await.unwrap();

    assert!(
        matches!(first, RestReply::Fresh(Value::Array(_))),
        "{first:?}"
    );
    assert_eq!(again, RestReply::NotModified(first.clone().into_body()));
    assert_eq!(
        client.budget(Resource::Core).unwrap().remaining,
        after_first
    );
    let requests = fake.requests();
    assert_eq!(requests[0].header("if-none-match"), None);
    assert_eq!(
        requests[1].header("if-none-match"),
        fake.etag_for(ISSUES).as_deref()
    );
}

/// A secondary limit: `limited` until `retry-after` from now, and the next call waits that
/// out and goes, which lifts it.
async fn limited_then_resumes(fake: &FakeGithub, client: &GithubClient) {
    let started = Instant::now();
    let limited = issues(client).await.unwrap_err();
    let GithubError::Limited { resource, until } = &limited else {
        panic!("{limited:?}");
    };
    assert_eq!(*resource, Resource::Core);
    assert_eq!(
        state(client),
        GithubState::Limited {
            resource: "core".to_owned(),
            until: until.clone(),
        }
    );
    let wait = until.epoch_millis() - now_millis();
    assert!((0..=1100).contains(&wait), "until is 1 s away: {wait} ms");

    let resumed = issues(client).await.unwrap();

    assert!(matches!(resumed, RestReply::Fresh(_)));
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(state(client), GithubState::Ok);
    assert_eq!(fake.requests().len(), 2, "one request per attempt");
}

fn now_millis() -> i64 {
    SystemClock.now().epoch_millis()
}

#[tokio::test]
async fn a_secondary_403_sets_limited_until_and_resumes_after() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_secondary_limit(Some(1));
    limited_then_resumes(&fake, &client(&fake)).await;
}

#[tokio::test]
async fn a_429_with_retry_after_waits_retry_after() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_secondary_limit_with_status(429, Some(1));
    limited_then_resumes(&fake, &client(&fake)).await;
}

#[tokio::test]
async fn a_secondary_limit_without_retry_after_is_limited_until_the_reset() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_secondary_limit(None);
    let client = client(&fake);

    let limited = issues(&client).await.unwrap_err();

    let reset = client.budget(Resource::Core).unwrap().reset;
    assert_eq!(
        limited,
        GithubError::Limited {
            resource: Resource::Core,
            until: reset.clone(),
        }
    );
    assert_eq!(
        state(&client),
        GithubState::Limited {
            resource: "core".to_owned(),
            until: reset,
        }
    );
}

#[tokio::test]
async fn primary_exhaustion_sets_limited_until_the_reset() {
    let fake = FakeGithub::start().unwrap();
    fake.set_remaining(FakeResource::Graphql, 0);
    let client = client(&fake);

    let limited = rate_limit(&client, CallKind::UserRead).await.unwrap_err();

    let reset = client.budget(Resource::Graphql).unwrap().reset;
    assert_eq!(
        limited,
        GithubError::Limited {
            resource: Resource::Graphql,
            until: reset.clone(),
        }
    );
    assert_eq!(
        state(&client),
        GithubState::Limited {
            resource: "graphql".to_owned(),
            until: reset.clone(),
        }
    );
    // Below the floor the next call is not sent, and does not wait for the reset either.
    let held = tokio::time::timeout(
        Duration::from_secs(5),
        rate_limit(&client, CallKind::UserRead),
    )
    .await
    .expect("a held call returns at once, it does not wait an hour for the reset")
    .unwrap_err();
    assert_eq!(
        held,
        GithubError::Limited {
            resource: Resource::Graphql,
            until: reset,
        }
    );
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn rest_primary_exhaustion_is_the_core_limit() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.set_remaining(FakeResource::Core, 0);
    let client = client(&fake);

    let limited = issues(&client).await.unwrap_err();

    assert!(
        matches!(
            limited,
            GithubError::Limited {
                resource: Resource::Core,
                ..
            }
        ),
        "{limited:?}"
    );
}

#[tokio::test]
async fn a_probe_never_spends_the_reserve_but_a_user_read_does() {
    let fake = FakeGithub::start().unwrap();
    fake.set_remaining(FakeResource::Graphql, 1001);
    let client = client(&fake);
    // 1001 - 1 = 1000 left: the reserve.
    rate_limit(&client, CallKind::Probe).await.unwrap();

    let probe = rate_limit(&client, CallKind::Probe).await.unwrap_err();
    let read = rate_limit(&client, CallKind::UserRead).await;

    assert!(
        matches!(
            probe,
            GithubError::Reserved {
                resource: Resource::Graphql,
                ..
            }
        ),
        "{probe:?}"
    );
    assert!(read.is_ok(), "{read:?}");
    assert_eq!(fake.requests().len(), 2, "the probe was not sent");
    assert_eq!(state(&client), GithubState::Ok, "the reserve is no notice");
}

#[tokio::test]
async fn below_the_floor_nothing_is_sent_and_github_is_limited() {
    let fake = FakeGithub::start().unwrap();
    fake.set_remaining(FakeResource::Graphql, 100);
    let client = client(&fake);
    // 100 - 1 = 99 left: below the floor.
    rate_limit(&client, CallKind::UserRead).await.unwrap();

    let read = rate_limit(&client, CallKind::UserRead).await.unwrap_err();
    let write = client
        .mutate::<_, Value>("MoveStatus", MOVE_STATUS, json!({}))
        .await
        .unwrap_err();

    let reset = client.budget(Resource::Graphql).unwrap().reset;
    for refused in [read, write] {
        assert_eq!(
            refused,
            GithubError::Limited {
                resource: Resource::Graphql,
                until: reset.clone(),
            }
        );
    }
    assert_eq!(fake.requests().len(), 1);
    assert!(matches!(state(&client), GithubState::Limited { .. }));
}

#[tokio::test]
async fn a_502_html_body_is_unreachable_not_a_panic() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_status(502, "<html><body>Bad gateway</body></html>");
    let client = client(&fake);

    let failed = issues(&client).await.unwrap_err();
    let reason = "GitHub answered 502".to_owned();
    let GithubState::Unreachable { reason: shown, .. } = state(&client) else {
        panic!("{:?}", state(&client));
    };
    let resumed = issues(&client).await;

    assert_eq!(
        failed,
        GithubError::Unreachable {
            reason: reason.clone()
        }
    );
    assert_eq!(shown, reason);
    assert!(resumed.is_ok(), "after the back-off: {resumed:?}");
    assert_eq!(state(&client), GithubState::Ok);
}

#[tokio::test]
async fn an_empty_200_body_is_unreachable_not_a_panic() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let client = client(&fake);
    let unreadable = GithubError::Unreachable {
        reason: "GitHub answered 200 with a body that does not read".to_owned(),
    };

    fake.next_status(200, "");
    let graphql = rate_limit(&client, CallKind::UserRead).await.unwrap_err();
    fake.next_status(200, "");
    let rest = issues(&client).await.unwrap_err();

    assert_eq!(graphql, unreadable);
    assert_eq!(rest, unreadable);
    assert!(matches!(state(&client), GithubState::Unreachable { .. }));
}

#[tokio::test]
async fn a_network_failure_is_unreachable() {
    let fake = FakeGithub::start().unwrap();
    let url = fake.url().to_owned();
    drop(fake);
    let client = GithubClient::new(
        Url::parse(&url).unwrap(),
        Tokens::new(&[TOKEN]),
        Arc::new(SystemClock),
        options(),
    );

    let failed = rate_limit(&client, CallKind::UserRead).await.unwrap_err();

    let GithubError::Unreachable { reason } = &failed else {
        panic!("{failed:?}");
    };
    assert!(reason.starts_with("GitHub did not answer"), "{reason}");
    assert!(matches!(state(&client), GithubState::Unreachable { .. }));
}

#[tokio::test]
async fn a_401_is_unreachable_with_the_token_reason() {
    let fake = FakeGithub::start().unwrap();
    fake.next_status(401, r#"{"message":"Bad credentials","status":"401"}"#);
    let client = client(&fake);

    let refused = rate_limit(&client, CallKind::UserRead).await.unwrap_err();

    assert_eq!(
        refused,
        GithubError::Unreachable {
            reason: TOKEN_REFUSED.to_owned()
        }
    );
    assert!(matches!(
        state(&client),
        GithubState::Unreachable { reason, .. } if reason == TOKEN_REFUSED
    ));
}

#[tokio::test]
async fn a_new_token_after_a_401_recovers() {
    let fake = FakeGithub::start().unwrap();
    fake.next_status(401, r#"{"message":"Bad credentials","status":"401"}"#);
    let tokens = Tokens::new(&["gho_acme_stale", "gho_acme_fresh"]);
    let client = client_with(&fake, tokens.clone(), options());

    rate_limit(&client, CallKind::UserRead).await.unwrap_err();
    let recovered = rate_limit(&client, CallKind::UserRead).await;
    rate_limit(&client, CallKind::UserRead).await.unwrap();

    assert!(recovered.is_ok(), "{recovered:?}");
    assert_eq!(
        tokens.asked(),
        2,
        "asked once at first and once after the 401"
    );
    let sent: Vec<_> = fake
        .requests()
        .iter()
        .map(|request| request.header("authorization").unwrap().to_owned())
        .collect();
    assert_eq!(
        sent,
        [
            "Bearer gho_acme_stale",
            "Bearer gho_acme_fresh",
            "Bearer gho_acme_fresh"
        ]
    );
    assert_eq!(state(&client), GithubState::Ok);
}

/// Every query measures its cost: a debug build refuses one that does not select it.
#[tokio::test]
#[cfg(debug_assertions)]
#[should_panic(expected = "does not select `rateLimit { cost remaining resetAt }`")]
async fn a_query_without_the_rate_limit_selection_is_refused_in_a_debug_build() {
    let fake = FakeGithub::start().unwrap();
    let client = client(&fake);

    let _ = client
        .graphql::<_, Value>(
            "RateLimit",
            "query RateLimit { viewer { login } }",
            json!({}),
            CallKind::UserRead,
        )
        .await;
}

#[tokio::test]
async fn graphql_errors_keep_partial_data() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("issues-acme-demo.graphql.json").unwrap();
    let client = client(&fake);

    let answered = client
        .graphql::<_, Value>(
            "ReadIssues",
            READ_ISSUES,
            json!({ "owner": "acme", "name": "demo", "i17": 17, "i24": 24 }),
            CallKind::UserRead,
        )
        .await
        .unwrap();

    let data = answered.data.unwrap();
    assert_eq!(data["repository"]["i17"]["number"], 17);
    assert_eq!(data["repository"]["i24"], Value::Null);
    assert_eq!(answered.errors.len(), 1);
    assert_eq!(answered.errors[0].kind.as_deref(), Some("NOT_FOUND"));
    assert_eq!(answered.errors[0].path, [json!("repository"), json!("i24")]);
    assert_eq!(state(&client), GithubState::Ok);
}

#[tokio::test]
async fn a_refused_call_is_an_error_but_github_is_ok() {
    let fake = FakeGithub::start().unwrap();
    let client = client(&fake);

    let refused = client
        .rest_get("/repos/acme/missing/issues", &[], CallKind::UserRead)
        .await
        .unwrap_err();

    assert_eq!(
        refused,
        GithubError::Refused {
            status: 404,
            message: "Not Found".to_owned()
        }
    );
    assert_eq!(state(&client), GithubState::Ok);
}

/// The variables of a real `MoveStatus` on the recorded board: card 15 to On Hold.
fn move_to_on_hold() -> Value {
    let envelope = fixture("project-acme-7-items.graphql.json").unwrap();
    let project = &envelope["responses"][0]["body"]["data"]["repositoryOwner"]["projectV2"];
    let on_hold = project["field"]["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["name"] == "On Hold")
        .unwrap()["id"]
        .clone();
    json!({
        "projectId": project["id"],
        "itemId": "PVTI_acme7_15",
        "fieldId": project["field"]["id"],
        "optionId": on_hold,
    })
}

fn mutations_sent(fake: &FakeGithub) -> usize {
    fake.requests()
        .iter()
        .filter(|request| {
            request.method == "POST"
                && request.path == "/graphql"
                && request.body.as_ref().is_some_and(|body| {
                    body["query"]
                        .as_str()
                        .is_some_and(|query| query.trim_start().starts_with("mutation"))
                })
        })
        .count()
}

#[tokio::test]
async fn the_write_guard_sends_no_mutation() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    let guarded = guarded(&fake);

    let outcome = guarded
        .mutate::<_, Value>("MoveStatus", MOVE_STATUS, move_to_on_hold())
        .await
        .unwrap();

    assert_eq!(outcome, Mutation::Guarded);
    assert_eq!(mutations_sent(&fake), 0);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(fake.requests().len(), 0, "nothing at all was sent");
}

#[tokio::test]
async fn without_the_write_guard_the_mutation_is_sent() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("project-acme-7-items.graphql.json")
        .unwrap();
    let client = client(&fake);

    let outcome = client
        .mutate::<_, Value>("MoveStatus", MOVE_STATUS, move_to_on_hold())
        .await
        .unwrap();

    let Mutation::Sent(answered) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        answered.data.unwrap()["updateProjectV2ItemFieldValue"]["projectV2Item"]["id"],
        "PVTI_acme7_15"
    );
    assert_eq!(mutations_sent(&fake), 1);
    assert_eq!(fake.mutations().len(), 1);
}

/// Dropping a call while it waits out a back-off (a Run stopped) keeps the back-off: the
/// next call still waits it out, and nothing was sent in between.
#[tokio::test]
async fn a_cancelled_wait_keeps_the_back_off() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_status(502, "<html>Bad gateway</html>");
    let client = client_with(
        &fake,
        Tokens::new(&[TOKEN]),
        GithubOptions {
            back_off: BackOff {
                base: Duration::from_millis(300),
            },
            ..options()
        },
    );
    issues(&client).await.unwrap_err();

    let cancelled = tokio::time::timeout(Duration::from_millis(50), issues(&client)).await;
    let started = Instant::now();
    let resumed = issues(&client).await;

    assert!(cancelled.is_err(), "it was still waiting: {cancelled:?}");
    assert!(resumed.is_ok(), "{resumed:?}");
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "the back-off held: {:?}",
        started.elapsed()
    );
    assert_eq!(
        fake.requests().len(),
        2,
        "nothing sent during the cancelled wait"
    );
}

/// Several calls on one resource during a secondary limit go one at a time after the wait,
/// never in a burst: a second limit, met by the first of them, holds the rest back too.
#[tokio::test]
async fn concurrent_calls_during_a_back_off_send_one_at_a_time_and_no_storm() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.next_secondary_limit(Some(1));
    fake.next_secondary_limit(Some(1));
    let client = client(&fake);
    let started = Instant::now();
    issues(&client).await.unwrap_err();

    let (a, b, c, d) = tokio::join!(
        issues(&client),
        issues(&client),
        issues(&client),
        issues(&client)
    );

    let limited = [&a, &b, &c, &d]
        .iter()
        .filter(|outcome| matches!(outcome, Err(GithubError::Limited { .. })))
        .count();
    assert_eq!(
        limited, 1,
        "only the first after the wait met the second limit"
    );
    assert_eq!(
        fake.requests().len(),
        5,
        "one request per call, no retry storm"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(1900),
        "the rest waited out the second limit as well: {:?}",
        started.elapsed()
    );
}

/// An HTTP client that cannot be built (no TLS roots, say) is the state `unreachable`, not a
/// stop; the next call builds it again, on the back-off, and goes.
#[tokio::test]
async fn a_client_that_cannot_start_is_unreachable_and_builds_again_on_the_back_off() {
    static BUILDS: AtomicUsize = AtomicUsize::new(0);
    let fake = FakeGithub::start().unwrap();
    let client = client_with(
        &fake,
        Tokens::new(&[TOKEN]),
        GithubOptions {
            http: || {
                if BUILDS.fetch_add(1, Ordering::SeqCst) < 2 {
                    Err("no TLS roots".to_owned())
                } else {
                    (GithubOptions::default().http)()
                }
            },
            ..options()
        },
    );
    let reason = "the GitHub client cannot start: no TLS roots".to_owned();

    let at_start = state(&client);
    let failed = rate_limit(&client, CallKind::UserRead).await.unwrap_err();
    let sent_while_down = fake.requests().len();
    let resumed = rate_limit(&client, CallKind::UserRead).await;

    assert!(
        matches!(&at_start, GithubState::Unreachable { reason: shown, .. } if *shown == reason),
        "{at_start:?}"
    );
    assert_eq!(failed, GithubError::Unreachable { reason });
    assert_eq!(sent_while_down, 0);
    assert!(resumed.is_ok(), "{resumed:?}");
    assert_eq!(state(&client), GithubState::Ok);
    assert_eq!(BUILDS.load(Ordering::SeqCst), 3);
}

/// The shell's side of an engine served in process: `hello` sent, the frames read.
struct Shell {
    lines: tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
    /// Dropped when the shell's part ends: the engine's stdin ends.
    write: Option<tokio::io::WriteHalf<tokio::io::DuplexStream>>,
}

impl Shell {
    async fn frame(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(30), self.lines.next_line())
            .await
            .expect("a frame within 30 s")
            .unwrap()
            .expect("the engine is still serving");
        serde_json::from_str(&line).unwrap()
    }

    /// The `github` of the next snapshot.
    async fn github(&mut self) -> Value {
        loop {
            let frame = self.frame().await;
            if frame["type"] == "snapshot" {
                return frame["github"].clone();
            }
        }
    }
}

/// Runs `stdio::run`, as `serve` does, in process with `client` and no hosts, while `shell`
/// drives the shell's side (after `hello`); stdin ends when `shell` returns, and the shell
/// reads on until the engine stops, as the real shell does: a frame the engine publishes in
/// between (the sweep's report at start) is read, never a broken pipe. The engine's result
/// and the shell's.
async fn serve_in_process<T>(
    client: &GithubClient,
    shell: impl AsyncFnOnce(&mut Shell) -> T,
) -> (Result<(), jarvis_engine::serve::ServeError>, T) {
    let dir = tempfile::TempDir::new().unwrap();
    let store = Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
    let (host_tx, host_events) = tokio::sync::mpsc::channel(8);
    let hosts = Hosts::new(Vec::new(), host_tx);
    let sources = Sources {
        github: client.state(),
        runner: Arc::new(BoardRunner::new(client.clone(), hosts.tokens())),
        hosts,
        host_events,
        tailnet: Arc::new(jarvis_engine::tailnet::NoTailnet),
    };
    let config = Config {
        dev: false,
        protocol: PROTOCOL_VERSION,
        write_guard: false,
    };
    let (shell_end, engine) = tokio::io::duplex(1 << 20);
    let (input, output) = tokio::io::split(engine);
    let (shell_read, mut shell_write) = tokio::io::split(shell_end);
    let shell_side = async move {
        let hello = json!({"type": "hello", "req": "h", "protocol": PROTOCOL_VERSION});
        shell_write
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .unwrap();
        let mut side = Shell {
            lines: BufReader::new(shell_read).lines(),
            write: Some(shell_write),
        };
        let result = shell(&mut side).await;
        if let Some(mut write) = side.write.take() {
            write.shutdown().await.unwrap();
        }
        while let Ok(Some(_)) = side.lines.next_line().await {}
        result
    };
    tokio::join!(
        jarvis_engine::stdio::run(store, sources, config, input, output),
        shell_side
    )
}

fn client_at(url: &str, options: GithubOptions) -> GithubClient {
    GithubClient::new(
        Url::parse(url).unwrap(),
        Tokens::new(&[TOKEN]),
        Arc::new(SystemClock),
        options,
    )
}

/// The engine serves on when its GitHub client cannot start: `hello` is answered, and the
/// snapshot's `github` is `unreachable` with the reason.
#[tokio::test]
async fn an_engine_whose_github_client_cannot_start_serves_on_with_github_unreachable() {
    let client = client_at(
        "http://127.0.0.1:9",
        GithubOptions {
            http: || Err("no TLS roots".to_owned()),
            ..options()
        },
    );

    let (served, github) = serve_in_process(&client, async |shell: &mut Shell| {
        let mut replied = false;
        let mut github = Value::Null;
        while !(replied && github["state"] == "unreachable") {
            let frame = shell.frame().await;
            match frame["type"].as_str() {
                Some("reply") => replied = frame["ok"] == true,
                Some("snapshot") => github = frame["github"].clone(),
                _ => {}
            }
        }
        github
    })
    .await;

    assert_eq!(
        github["reason"],
        "the GitHub client cannot start: no TLS roots"
    );
    assert!(github["since"].is_string(), "{github}");
    assert!(served.is_ok(), "stdin's end is a clean stop: {served:?}");
}

/// Ruling T8a (B-T9a: in process, as `serve` runs `stdio::run`; the build failure is the
/// `http` seam, which no flag reaches): the engine serves on `unreachable`, and the first
/// call (a Run's read) builds the client again only after the back-off, not at once; the
/// snapshot then shows `ok`.
#[tokio::test]
async fn a_failed_client_build_waits_for_its_back_off_before_the_rebuild() {
    static BUILDS: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
    const BACK_OFF: Duration = Duration::from_millis(400);
    let fake = FakeGithub::start().unwrap();
    let client = client_at(
        fake.url(),
        GithubOptions {
            back_off: BackOff { base: BACK_OFF },
            http: || {
                let mut builds = BUILDS
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                builds.push(Instant::now());
                if builds.len() == 1 {
                    Err("no TLS roots".to_owned())
                } else {
                    (GithubOptions::default().http)()
                }
            },
            ..options()
        },
    );

    let (served, (at_start, read, after)) = serve_in_process(&client, async |shell: &mut Shell| {
        let at_start = shell.github().await;
        let read = rate_limit(&client, CallKind::UserRead).await;
        let mut after = shell.github().await;
        while after["state"] != "ok" {
            after = shell.github().await;
        }
        (at_start, read, after)
    })
    .await;

    assert_eq!(at_start["state"], "unreachable", "{at_start}");
    assert_eq!(
        at_start["reason"],
        "the GitHub client cannot start: no TLS roots"
    );
    assert!(read.is_ok(), "{read:?}");
    assert_eq!(after["state"], "ok");
    let builds = BUILDS.lock().unwrap().clone();
    assert_eq!(builds.len(), 2, "one failed build, one rebuild");
    assert!(
        builds[1] - builds[0] >= BACK_OFF,
        "the rebuild waited the back-off: {:?}",
        builds[1] - builds[0]
    );
    assert!(served.is_ok(), "{served:?}");
}

fn now_secs() -> u64 {
    u64::try_from(now_millis() / 1000).unwrap()
}

/// The client's state once it is `wanted`, or `None` when it was not within `within`.
async fn state_within(
    client: &GithubClient,
    within: Duration,
    wanted: impl Fn(&GithubState) -> bool,
) -> Option<GithubState> {
    let mut state = client.state();
    tokio::time::timeout(within, state.wait_for(|state| wanted(state)))
        .await
        .ok()
        .and_then(Result::ok)
        .map(|state| state.clone())
}

/// M0: a limit lifts at its `until` with no call; GitHub sees nothing more.
#[tokio::test]
async fn a_limit_lifts_by_itself_at_its_reset() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let reset = now_secs() + 2;
    fake.set_reset(FakeResource::Core, reset).unwrap();
    fake.set_remaining(FakeResource::Core, 0);
    let client = client(&fake);

    let limited = issues(&client).await.unwrap_err();
    let lifted = state_within(&client, Duration::from_secs(10), |state| {
        *state == GithubState::Ok
    })
    .await;

    assert!(
        matches!(limited, GithubError::Limited { ref until, .. } if until.epoch_millis() == i64::try_from(reset).unwrap() * 1000),
        "{limited:?}"
    );
    assert_eq!(lifted, Some(GithubState::Ok));
    assert!(
        now_millis() >= i64::try_from(reset).unwrap() * 1000,
        "not before the reset"
    );
    assert_eq!(fake.requests().len(), 1, "no call lifted it");
}

/// A call that moves the limit to a later `until` before the first one passes: the first
/// limit's timer leaves it, and the later one lifts it.
#[tokio::test]
async fn a_limit_changed_by_a_call_before_its_reset_is_not_lifted_by_the_old_timer() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let reset = now_secs() + 4;
    fake.set_reset(FakeResource::Core, reset).unwrap();
    fake.set_remaining(FakeResource::Core, 0);
    fake.next_secondary_limit(Some(1));
    let client = client(&fake);
    let at_reset = Timestamp::from_epoch_millis(i64::try_from(reset).unwrap() * 1000);

    // `retry-after: 1`: limited for a second, and the budget left (0) is stored.
    let first = issues(&client).await.unwrap_err();
    // Below the floor: refused unsent, limited until the reset.
    let second = issues(&client).await.unwrap_err();
    // Watched until half a second past the first limit's `until`, well before the reset.
    let first_until = match &first {
        GithubError::Limited { until, .. } => until.epoch_millis(),
        other => panic!("{other:?}"),
    };
    let past_first =
        Duration::from_millis(u64::try_from(first_until + 500 - now_millis()).unwrap_or(0));
    let lifted_early = state_within(&client, past_first, |state| *state == GithubState::Ok).await;
    let held = state(&client);
    let lifted = state_within(&client, Duration::from_secs(10), |state| {
        *state == GithubState::Ok
    })
    .await;

    let GithubError::Limited { until, .. } = &first else {
        panic!("{first:?}");
    };
    assert!(*until < at_reset, "{until:?}");
    assert_eq!(
        second,
        GithubError::Limited {
            resource: Resource::Core,
            until: at_reset.clone(),
        }
    );
    assert_eq!(
        lifted_early, None,
        "the first limit's timer did not lift it"
    );
    assert_eq!(
        held,
        GithubState::Limited {
            resource: "core".to_owned(),
            until: at_reset,
        }
    );
    assert_eq!(lifted, Some(GithubState::Ok));
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn the_poll_interval_follows_the_measured_probe_cost() {
    let fake = FakeGithub::start().unwrap();
    fake.set_remaining(FakeResource::Graphql, 1010);
    let client = client(&fake);
    // 1010 - 1 = 1009 left: 9 above the reserve, an hour to the reset.
    rate_limit(&client, CallKind::Probe).await.unwrap();

    let at_one = client.poll_interval(Resource::Graphql);
    client.note_probe_cost(Resource::Graphql, 3);
    let at_three = client.poll_interval(Resource::Graphql);

    // About 3600 s × 1 ÷ 9 = 400 s, and three times that.
    assert!(
        (Duration::from_secs(390)..=Duration::from_secs(400)).contains(&at_one),
        "{at_one:?}"
    );
    assert!(
        at_three.abs_diff(at_one * 3) <= Duration::from_secs(2),
        "{at_three:?} is not 3 × {at_one:?}"
    );
    assert_eq!(
        client.poll_interval(Resource::Core),
        Duration::from_mins(1),
        "core has no budget yet: the minimum"
    );
}

/// A fixture of one response that answers every page: no nodes, and always a next page.
fn endless(dir: &tempfile::TempDir, operation: &str, data: &Value) -> std::path::PathBuf {
    let path = dir.path().join(format!("{operation}.graphql.json"));
    let envelope = json!({ "graphql": operation, "responses": [{ "variables": {}, "body": { "data": data } }] });
    std::fs::write(&path, envelope.to_string()).unwrap();
    path
}

fn sent(fake: &FakeGithub, operation: &str) -> usize {
    fake.requests()
        .iter()
        .filter(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == operation)
        })
        .count()
}

/// M2: a GraphQL answer that keeps `hasNextPage: true` with no nodes ends at the page cap:
/// 5 pages of a project (500 ÷ 100), 2 of a search (200 ÷ 100).
#[tokio::test]
async fn a_page_with_has_next_page_and_no_nodes_ends_at_the_cap() {
    let fake = FakeGithub::start().unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let page_info = json!({ "hasNextPage": true, "endCursor": "Y3Vyc29yOmxvb3A=" });
    let project = json!({ "repositoryOwner": { "projectV2": {
        "id": "PVT_acme7", "title": "Acme", "field": null,
        "items": { "totalCount": 0, "pageInfo": page_info, "nodes": [] },
    } } });
    let search = json!({ "search": { "issueCount": 0, "pageInfo": page_info, "nodes": [] } });
    fake.serve_file(&endless(&dir, "ProjectItems", &project))
        .unwrap();
    fake.serve_file(&endless(&dir, "SearchIssues", &search))
        .unwrap();
    let client = client(&fake);
    let board = Source::Iteration {
        project: "acme/7".to_owned(),
        query: None,
        view: None,
    };
    let searched = Source::Label {
        repo: "acme/api".to_owned(),
        label: None,
        milestone: None,
        search: Some("slow".to_owned()),
    };

    let read = tokio::time::timeout(Duration::from_secs(10), read_scope(&client, &board))
        .await
        .expect("the project read ends");
    let found = tokio::time::timeout(Duration::from_secs(10), read_scope(&client, &searched))
        .await
        .expect("the search ends");

    assert_eq!(read.unwrap().items.len(), 0);
    assert_eq!(found.unwrap().items.len(), 0);
    assert_eq!(sent(&fake, "ProjectItems"), 5);
    assert_eq!(sent(&fake, "SearchIssues"), 2);
}

#[tokio::test]
async fn a_200_without_an_etag_drops_the_kept_body() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let client = client(&fake);
    issues(&client).await.unwrap();

    fake.next_status(200, "[]");
    let fresh = issues(&client).await.unwrap();
    let again = issues(&client).await.unwrap();

    assert_eq!(fresh, RestReply::Fresh(json!([])));
    assert!(
        matches!(again, RestReply::Fresh(Value::Array(ref issues)) if !issues.is_empty()),
        "{again:?}"
    );
    assert_eq!(fake.requests()[2].header("if-none-match"), None);
}

/// The etag memory keeps 32 URLs: the 33rd pushes the first out.
#[tokio::test]
async fn an_evicted_url_is_sent_without_if_none_match() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let client = client(&fake);
    for page in 0..=32 {
        let page = page.to_string();
        client
            .rest_get(ISSUES, &[("page", page.as_str())], CallKind::UserRead)
            .await
            .unwrap();
    }

    let again = client
        .rest_get(ISSUES, &[("page", "0")], CallKind::UserRead)
        .await
        .unwrap();
    let kept = client
        .rest_get(ISSUES, &[("page", "32")], CallKind::UserRead)
        .await
        .unwrap();

    let requests = fake.requests();
    assert_eq!(requests[33].header("if-none-match"), None);
    assert!(matches!(again, RestReply::Fresh(_)), "{again:?}");
    assert!(requests[34].header("if-none-match").is_some());
    assert!(matches!(kept, RestReply::NotModified(_)), "{kept:?}");
}

#[tokio::test]
async fn a_search_budget_does_not_overwrite_core() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let client = client(&fake);
    issues(&client).await.unwrap();

    // No fixture serves it: GitHub's 404, with the search budget's headers.
    let searched = client
        .rest_get(
            "/search/issues",
            &[("q", "repo:acme/api")],
            CallKind::UserRead,
        )
        .await;

    assert!(
        matches!(searched, Err(GithubError::Refused { status: 404, .. })),
        "{searched:?}"
    );
    let core = client.budget(Resource::Core).unwrap();
    assert_eq!((core.limit, core.remaining), (5000, 4999));
}

/// Whether `until` is `wait` after the call: between `wait` after its start and `wait` after
/// its end, so the check reads the value, not a clock window.
fn ends_after(until: &Timestamp, wait: Duration, started: i64, ended: i64) -> bool {
    let wait = i64::try_from(wait.as_millis()).unwrap();
    (started + wait..=ended + wait).contains(&until.epoch_millis())
}

/// A `retry-after` wait is GitHub's schedule, not a failure: the first doubling after it
/// waits the base (60 s), not its double. The doubling is a secondary limit whose reset is
/// already gone (Ruling T8d), so it shows as the `until` it reports.
#[tokio::test]
async fn header_waits_do_not_count_as_failures() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.set_reset(FakeResource::Core, now_secs()).unwrap();
    fake.next_secondary_limit(Some(1));
    fake.next_secondary_limit(None);
    let client = client_with(
        &fake,
        Tokens::new(&[TOKEN]),
        GithubOptions {
            back_off: BackOff::GITHUB,
            ..options()
        },
    );
    issues(&client).await.unwrap_err();

    // It waits out the `retry-after: 1` and is limited again, without a usable reset.
    let started = now_millis();
    let doubled = issues(&client).await.unwrap_err();
    let ended = now_millis();

    let GithubError::Limited { until, .. } = &doubled else {
        panic!("{doubled:?}");
    };
    assert!(
        ends_after(until, Duration::from_mins(1), started, ended),
        "the base (60 s), not its double (120 s): {} ms after the end",
        until.epoch_millis() - ended
    );
}

#[tokio::test]
async fn a_blank_token_is_no_token() {
    let fake = FakeGithub::start().unwrap();
    let tokens = Tokens::new(&["  \t ", TOKEN]);
    let client = client_with(&fake, tokens.clone(), options());

    let blank = rate_limit(&client, CallKind::UserRead).await.unwrap_err();
    let sent_with_blank = fake.requests().len();
    let next = rate_limit(&client, CallKind::UserRead).await;

    assert!(matches!(blank, GithubError::NoToken(_)), "{blank:?}");
    assert_eq!(sent_with_blank, 0);
    assert!(
        next.is_ok(),
        "the next call asks the source again: {next:?}"
    );
    assert_eq!(tokens.asked(), 2);
}

/// A token source that never answers (a host that hangs on `gh auth token`).
struct Hanging;

impl TokenSource for Hanging {
    fn token(&self) -> TokenFuture<'_> {
        Box::pin(std::future::pending())
    }
}

#[tokio::test(start_paused = true)]
async fn a_hanging_token_fetch_ends_at_its_timeout() {
    let fake = FakeGithub::start().unwrap();
    let client = client_with(&fake, Arc::new(Hanging), options());
    let started = tokio::time::Instant::now();

    let failed = tokio::time::timeout(
        Duration::from_secs(60),
        rate_limit(&client, CallKind::UserRead),
    )
    .await
    .expect("the call ends")
    .unwrap_err();

    assert!(matches!(failed, GithubError::NoToken(_)), "{failed:?}");
    assert_eq!(started.elapsed(), Duration::from_secs(20));
    assert!(matches!(state(&client), GithubState::Unreachable { .. }));
    assert_eq!(fake.requests().len(), 0);
}

/// Ruling T8d: a secondary limit whose reset is at or before now has no usable reset, so it
/// waits the doubling, not until a reset already gone.
#[tokio::test]
async fn a_secondary_limit_whose_reset_is_now_is_a_doubling_wait() {
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    fake.set_reset(FakeResource::Core, now_secs()).unwrap();
    fake.next_secondary_limit(None);
    let client = client_with(
        &fake,
        Tokens::new(&[TOKEN]),
        GithubOptions {
            back_off: BackOff::GITHUB,
            ..options()
        },
    );

    let started = now_millis();
    let limited = issues(&client).await.unwrap_err();
    let ended = now_millis();

    let GithubError::Limited { until, .. } = &limited else {
        panic!("{limited:?}");
    };
    assert!(
        ends_after(until, Duration::from_mins(1), started, ended),
        "the doubling's 60 s from the call, not the reset: {} ms after it",
        until.epoch_millis() - ended
    );
}

#[test]
fn a_wait_reads_as_the_state_s_words() {
    let wait = ReadError::Wait(GithubState::Limited {
        resource: "graphql".to_owned(),
        until: Timestamp::new("2026-11-01T13:00:00.000Z").unwrap(),
    });

    assert_eq!(
        wait.to_string(),
        "GitHub is not answering now: rate-limited on graphql until 2026-11-01T13:00:00.000Z"
    );
}

// --- Plan 2C Task 3: the issue reads and writes, on the agents board -------------------------

/// A fake serving this plan's board, `fixtures/github-agents/`, whole.
fn agents_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    let skipped = fake.serve_dir(&agents_fixtures_dir()).unwrap();
    assert_eq!(skipped, Vec::<std::path::PathBuf>::new());
    fake
}

fn repo_name(text: &str) -> RepoName {
    RepoName::new(text).unwrap()
}

/// The `operationName` of each GraphQL request the fake received, in order.
fn operations(fake: &FakeGithub) -> Vec<String> {
    fake.requests()
        .iter()
        .filter_map(|request| {
            request.body.as_ref()?["operationName"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

fn node(id: &str, open: bool) -> IssueNode {
    IssueNode {
        id: id.to_owned(),
        open,
    }
}

#[tokio::test]
async fn issue_ids_reads_each_numbers_node_and_state() {
    let agents = agents_fake();
    let shared = FakeGithub::start().unwrap();
    shared
        .serve_fixture("issues-acme-demo.graphql.json")
        .unwrap();

    let read = issue_ids(
        &client(&agents),
        &repo_name("acme/demo"),
        &[5, 6, 99],
        CallKind::UserRead,
    )
    .await
    .unwrap();
    let closed = issue_ids(
        &client(&shared),
        &repo_name("acme/demo"),
        &[10],
        CallKind::Probe,
    )
    .await
    .unwrap();

    assert_eq!(
        read,
        BTreeMap::from([
            (5, node("I_acme_demo_5", true)),
            (6, node("I_acme_demo_6", true)),
        ]),
        "#99 does not resolve, so it is absent"
    );
    assert_eq!(
        closed,
        BTreeMap::from([(10, node("I_acme_demo_10", false))])
    );
    assert_eq!(operations(&agents), ["IssueIds"]);
}

#[tokio::test]
async fn issue_ids_of_a_repository_that_does_not_resolve_is_an_error() {
    let agents = agents_fake();

    let read = issue_ids(
        &client(&agents),
        &repo_name("acme/other"),
        &[5],
        CallKind::UserRead,
    )
    .await;

    match read {
        Err(ReadError::Permanent(why)) => assert!(why.contains("acme/other"), "{why}"),
        other => panic!("an unreadable repository is not \"no issues\": {other:?}"),
    }
}

/// `{"data": {"repository": null}}`, once: what a repository that does not resolve answers.
const NULL_REPOSITORY: &str = r#"{"data": {"repository": null}}"#;

/// The other side of [`issue_ids_of_a_repository_that_does_not_resolve_is_an_error`]: the
/// board's read of a null repository has no nodes, and is no error.
#[tokio::test]
async fn the_issues_of_a_null_repository_are_no_nodes() {
    let agents = agents_fake();
    agents.next_status_on("ReadIssues", 200, NULL_REPOSITORY);
    let key = IssueKey {
        repo: repo_name("acme/demo"),
        number: 5,
    };

    let read = read_issues_of(
        &client(&agents),
        std::slice::from_ref(&key),
        CallKind::UserRead,
    )
    .await
    .unwrap();

    assert_eq!(read, BTreeMap::from([(key, None)]));
}

#[tokio::test]
async fn the_pull_lines_of_a_null_repository_are_an_error() {
    let fake = prs_fake();
    fake.next_status_on("ProbePulls", 200, NULL_REPOSITORY);

    let read = probe_pulls(
        &client(&fake),
        &repo_name("acme/demo"),
        &[31],
        CallKind::Probe,
    )
    .await;

    match read {
        Err(ReadError::Permanent(why)) => assert_eq!(why, "acme/demo does not resolve"),
        other => panic!("an unreadable repository is not \"no PRs\": {other:?}"),
    }
}

#[tokio::test]
async fn repo_check_reads_a_served_repository_and_not_another() {
    let fake = agents_fake();
    let client = client(&fake);

    let demo = repo_check(&client, &repo_name("acme/demo"), CallKind::UserRead)
        .await
        .unwrap();
    let other = repo_check(&client, &repo_name("acme/other"), CallKind::UserRead)
        .await
        .unwrap();

    assert_eq!(
        demo,
        Some(RepoNode {
            id: "R_acme_demo".to_owned(),
            issues: true,
            readable: true,
            permission: Some("ADMIN".to_owned()),
        })
    );
    assert_eq!(other, None);
}

/// User-flow P5, D13: the push right of a connect is `RepoCheck`'s `viewerPermission`: `READ`
/// is a repository Jarvis cannot open a PR in.
#[tokio::test]
async fn repo_check_reads_the_viewers_permission() {
    let fake = agents_fake();
    fake.set_permission("acme/demo", Some("READ")).unwrap();
    let client = client(&fake);

    let demo = repo_check(&client, &repo_name("acme/demo"), CallKind::UserRead)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(demo.permission.as_deref(), Some("READ"));
    assert_eq!(
        jarvis_engine::domain::repo_setup::RepoAccess::of(demo.permission.as_deref()),
        jarvis_engine::domain::repo_setup::RepoAccess::Read
    );
}

/// User-flow P5, C10: the viewer's repositories, as GitHub lists them (newest push first),
/// each with its permission, whether it is private and whether it is archived; one call.
#[tokio::test]
async fn viewer_repositories_reads_each_node() {
    let fake = agents_fake();
    fake.set_viewer_repositories(vec![
        json!({"nameWithOwner": "acme/new", "viewerPermission": "WRITE", "isPrivate": true, "isArchived": false}),
        json!({"nameWithOwner": "acme/old", "viewerPermission": null, "isPrivate": false, "isArchived": true}),
    ])
    .unwrap();
    let client = client(&fake);

    let listed = jarvis_engine::github::repos::viewer_repositories(&client)
        .await
        .unwrap();

    assert_eq!(
        listed,
        vec![
            jarvis_engine::domain::repo_setup::ListedRepo {
                repo: repo_name("acme/new"),
                permission: Some("WRITE".to_owned()),
                private: true,
                archived: false,
            },
            jarvis_engine::domain::repo_setup::ListedRepo {
                repo: repo_name("acme/old"),
                permission: None,
                private: false,
                archived: true,
            },
        ]
    );
    assert_eq!(fake.requests().len(), 1, "one call");
}

#[tokio::test]
async fn issue_comments_reads_an_applied_comment_with_its_author() {
    let fake = agents_fake();
    let client = client(&fake);

    let posted = add_comment(
        &client,
        "I_acme_api_8",
        "The cause is the card token's expiry.",
    )
    .await
    .unwrap();
    let comments = issue_comments(&client, &repo_name("acme/api"), 8, CallKind::UserRead)
        .await
        .unwrap();

    assert_eq!(posted, WriteOutcome::Sent);
    assert_eq!(
        comments,
        [
            IssueComment {
                author: Some("reviewer-a".to_owned()),
                body: "Seen on the staging site too.".to_owned(),
            },
            IssueComment {
                author: Some("acme-demo".to_owned()),
                body: "The cause is the card token's expiry.".to_owned(),
            },
        ]
    );
}

#[tokio::test]
async fn add_comment_comments_on_the_fakes_issue_and_the_next_read_sees_it() {
    let fake = agents_fake();
    let client = client(&fake);
    let key = IssueKey {
        repo: repo_name("acme/api"),
        number: 8,
    };
    let before = read_rating_facts(&client, &key, &[], None, CallKind::UserRead)
        .await
        .unwrap();

    let posted = add_comment(&client, "I_acme_api_8", "Handed off.")
        .await
        .unwrap();
    let after = read_rating_facts(&client, &key, &[], None, CallKind::UserRead)
        .await
        .unwrap();

    assert_eq!(posted, WriteOutcome::Sent);
    assert_eq!(after.comments.len(), before.comments.len() + 1);
    assert_eq!(after.comments.last().unwrap().body, "Handed off.");
    assert_eq!(fake.mutations().len(), 1);
    assert_eq!(fake.mutations()[0]["operationName"], "AddComment");
}

#[tokio::test]
async fn link_blocker_makes_the_next_read_show_blocked_by() {
    let fake = agents_fake();
    let client = client(&fake);
    let key = IssueKey {
        repo: repo_name("acme/demo"),
        number: 6,
    };

    let linked = link_blocker(&client, "I_acme_demo_6", "I_acme_demo_5")
        .await
        .unwrap();
    let read = read_issues_of(&client, std::slice::from_ref(&key), CallKind::UserRead)
        .await
        .unwrap();

    assert_eq!(linked, WriteOutcome::Sent);
    let issue = read[&key].as_ref().unwrap();
    let blockers: Vec<u32> = issue
        .blocked_by
        .nodes
        .iter()
        .map(|blocker| blocker.number)
        .collect();
    assert_eq!(blockers, [5]);
    assert_eq!(fake.mutations()[0]["operationName"], "LinkBlocker");
}

/// P4 Task 7, Ruling R24: the REST listing of the issues the engine's login made since an
/// answer serves each issue a `createIssue` made, with its body (its key line), and none made
/// before `since` nor by another login.
#[tokio::test]
async fn the_issues_made_since_list_a_created_issue_with_its_body() {
    let fake = agents_fake();
    let client = client(&fake);
    let demo = repo_name("acme/demo");
    let since = jarvis_engine::domain::Timestamp::new("2026-01-01T00:00:00.000Z").unwrap();
    let repo = repo_check(&client, &demo, CallKind::UserRead)
        .await
        .unwrap()
        .unwrap();
    let body = "From the research of #15.\n\n<!-- jarvis: research acme-demo-15 next 1 -->";
    create_issue(&client, &repo.id, "Refuse a null card id", body)
        .await
        .unwrap();

    let found = issues_made_since(&client, &demo, "acme-demo", &since)
        .await
        .unwrap();
    let later = jarvis_engine::domain::Timestamp::new("2099-01-01T00:00:00.000Z").unwrap();
    let none_later = issues_made_since(&client, &demo, "acme-demo", &later)
        .await
        .unwrap();
    let by_another = issues_made_since(&client, &demo, "someone-else", &since)
        .await
        .unwrap();

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].number, found[0].body.as_str()), (13, body));
    assert_eq!((none_later.len(), by_another.len()), (0, 0));
}

#[tokio::test]
async fn create_issue_serves_the_new_issue() {
    let fake = agents_fake();
    let client = client(&fake);
    let demo = repo_name("acme/demo");
    let repo = repo_check(&client, &demo, CallKind::UserRead)
        .await
        .unwrap()
        .unwrap();

    let opened = create_issue(
        &client,
        &repo.id,
        "The staging database is down",
        "Found while working on #11.",
    )
    .await
    .unwrap();
    let ids = issue_ids(&client, &demo, &[13], CallKind::UserRead)
        .await
        .unwrap();
    let key = IssueKey {
        repo: demo.clone(),
        number: 13,
    };
    let read = read_issues_of(&client, std::slice::from_ref(&key), CallKind::UserRead)
        .await
        .unwrap();

    assert_eq!(
        opened,
        Opened::Sent {
            id: "I_acme_demo_13".to_owned(),
            number: 13,
        },
        "numbered after the highest, #12"
    );
    assert_eq!(ids, BTreeMap::from([(13, node("I_acme_demo_13", true))]));
    assert_eq!(
        read[&key].as_ref().unwrap().title,
        "The staging database is down"
    );
    assert_eq!(fake.mutations()[0]["operationName"], "CreateIssue");
}

#[tokio::test]
async fn under_the_write_guard_no_write_is_sent_and_the_reads_run() {
    let fake = agents_fake();
    let client = guarded(&fake);
    let demo = repo_name("acme/demo");

    let ids = issue_ids(&client, &demo, &[6], CallKind::UserRead)
        .await
        .unwrap();
    let repo = repo_check(&client, &demo, CallKind::UserRead)
        .await
        .unwrap();
    let comments = issue_comments(&client, &repo_name("acme/api"), 8, CallKind::UserRead)
        .await
        .unwrap();
    let commented = add_comment(&client, "I_acme_api_8", "Handed off.")
        .await
        .unwrap();
    let linked = link_blocker(&client, "I_acme_demo_6", "I_acme_demo_5")
        .await
        .unwrap();
    let opened = create_issue(&client, "R_acme_demo", "A blocker", "Its reason.")
        .await
        .unwrap();

    assert_eq!(ids.len(), 1);
    assert!(repo.is_some());
    assert_eq!(comments.len(), 1);
    assert_eq!(
        (commented, linked, opened),
        (
            WriteOutcome::Guarded,
            WriteOutcome::Guarded,
            Opened::Guarded
        )
    );
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(
        operations(&fake),
        ["IssueIds", "RepoCheck", "IssueComments"]
    );
}

#[tokio::test]
async fn the_agents_folder_serves_its_board() {
    let fake = agents_fake();
    let client = client(&fake);
    let scope = Source::Iteration {
        project: "acme/7".to_owned(),
        query: None,
        view: None,
    };

    let read = read_scope(&client, &scope).await.unwrap();
    let issues = read_issues(&client, &read.items).await.unwrap();

    let listed: Vec<(&str, u32)> = read
        .items
        .iter()
        .map(|item| (item.repo.as_ref().unwrap().as_str(), item.n.unwrap()))
        .collect();
    assert_eq!(
        listed,
        [
            ("acme/api", 8),
            ("acme/demo", 5),
            ("acme/demo", 6),
            ("acme/demo", 7),
            ("acme/demo", 9),
            ("acme/demo", 11),
            ("acme/demo", 12),
        ]
    );
    assert!(read.board.is_some(), "the board has its Status field");
    assert_eq!(issues.len(), 7);
    assert!(
        issues
            .values()
            .all(|issue| issue.as_ref().unwrap().state == IssueState::Open),
        "{issues:?}"
    );
}

#[tokio::test]
async fn an_unknown_subject_is_a_permanent_refusal() {
    let fake = agents_fake();
    let client = client(&fake);

    let commented = add_comment(&client, "I_acme_demo_404", "Handed off.")
        .await
        .map(|_| ());
    let linked = link_blocker(&client, "I_acme_demo_6", "I_nowhere_1")
        .await
        .map(|_| ());
    let opened = create_issue(&client, "R_acme_nowhere", "A blocker", "Its reason.")
        .await
        .map(|_| ());

    for refused in [commented, linked, opened] {
        let Err(ReadError::Permanent(reason)) = &refused else {
            panic!("{refused:?}");
        };
        assert!(reason.contains("Could not resolve"), "{reason}");
    }
    assert_eq!(fake.mutations(), Vec::<Value>::new(), "nothing applied");
}

// Plan 3A Task 4: the PR reads and writes, against `fixtures/github-prs/`.

fn prs_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    let skipped = fake.serve_dir(&prs_fixtures_dir()).unwrap();
    assert_eq!(skipped, Vec::<std::path::PathBuf>::new());
    fake
}

fn demo() -> RepoName {
    RepoName::new("acme/demo").unwrap()
}

async fn pr_of(client: &GithubClient, number: u32) -> PullRequestNode {
    read_pr(client, &demo(), number, CallKind::UserRead)
        .await
        .unwrap()
}

async fn issue_state(client: &GithubClient, number: u32) -> IssueState {
    let key = IssueKey {
        repo: demo(),
        number,
    };
    let issues = read_issues_of(client, &[key], CallKind::UserRead)
        .await
        .unwrap();
    issues.values().next().unwrap().as_ref().unwrap().state
}

#[tokio::test]
async fn read_pr_reads_the_served_node_and_notes_its_cost() {
    let fake = prs_fake();
    let client = client(&fake);

    let node = pr_of(&client, 31).await;

    assert_eq!(node.id, "PR_acme_demo_31");
    assert_eq!(node.head_ref_name, "gh-21");
    assert_eq!(node.head_ref_oid, "31".repeat(20));
    assert_eq!(node.review_threads.nodes.len(), 1);
    assert_eq!(
        client.last_cost("PrFacts"),
        Some(2),
        "the fixture's cost, [D]'s"
    );
    let sent = fake.requests();
    let read = sent.last().unwrap().body.as_ref().unwrap();
    assert_eq!(
        read["variables"]["number"], 31,
        "the number in variables only"
    );
    let unserved = read_pr(&client, &demo(), 99, CallKind::UserRead).await;
    assert!(
        matches!(&unserved, Err(ReadError::Permanent(reason)) if reason.contains("#99")),
        "{unserved:?}"
    );
}

#[tokio::test]
async fn probe_pulls_reads_head_state_and_rollup_by_alias() {
    let fake = prs_fake();
    let client = client(&fake);

    let lines = probe_pulls(&client, &demo(), &[31, 32, 34, 36, 99], CallKind::Probe)
        .await
        .unwrap();

    assert_eq!(
        lines.keys().copied().collect::<Vec<_>>(),
        [31, 32, 34, 36],
        "an unserved number is absent"
    );
    let line = &lines[&31];
    assert_eq!(line.state, PullRequestState::Open);
    assert_eq!(line.head_oid, "31".repeat(20));
    assert_eq!(line.rollup.as_deref(), Some("SUCCESS"));
    assert_eq!(lines[&32].rollup.as_deref(), Some("PENDING"));
    assert_eq!(lines[&34].state, PullRequestState::Merged);
    assert!(lines[&36].draft);
    let sent = fake.requests();
    let probe = sent.last().unwrap().body.as_ref().unwrap();
    assert_eq!(probe["operationName"], "ProbePulls");
    assert_eq!(probe["variables"]["p31"], 31, "numbers in variables only");

    fake.push_head("acme/demo", 31, &"ab".repeat(20)).unwrap();
    let pushed = probe_pulls(&client, &demo(), &[31], CallKind::Probe)
        .await
        .unwrap();
    assert_eq!(pushed[&31].head_oid, "ab".repeat(20));
    assert!(pushed[&31].updated_at.epoch_millis() > line.updated_at.epoch_millis());
}

/// Final review I6: one repository whose `ProbePulls` fails is only its own: the other
/// repository's PR lines read, and the failed one is named with why.
#[tokio::test]
async fn a_failed_repositorys_pull_lines_leave_the_others() {
    use jarvis_engine::domain::{BoardProbe, ItemId, PrKey, probe_diff};
    let fake = prs_fake();
    let client = client(&fake);
    let scope = Source::Iteration {
        project: "acme/7".to_owned(),
        query: None,
        view: None,
    };
    let other = RepoName::new("acme/aaa").unwrap();
    let pulls = [
        PrKey {
            repo: other.clone(),
            number: 1,
            item: ItemId::of_issue(&other, 1),
        },
        PrKey {
            repo: demo(),
            number: 31,
            item: ItemId::of_issue(&demo(), 21),
        },
    ];
    // `acme/aaa` sorts first: its read takes the armed failure.
    fake.next_status_on(
        "ProbePulls",
        200,
        json!({"errors": [{"message": "Something went wrong"}]}).to_string(),
    );

    let probed = jarvis_engine::github::probe_with_pulls(&client, &scope, &[], &pulls)
        .await
        .unwrap();

    let lines = probe_diff(&BoardProbe::default(), &probed.probe).pulls;
    assert_eq!(lines, vec![(ItemId::of_issue(&demo(), 21), 31)]);
    assert_eq!(
        probed.unread.keys().collect::<Vec<_>>(),
        vec![&other],
        "{:?}",
        probed.unread
    );
}

/// A conflict moves no `updatedAt`, so the probe line carries `mergeable`.
#[tokio::test]
async fn probe_pulls_reads_mergeable() {
    let fake = prs_fake();
    let client = client(&fake);
    let before = probe_pulls(&client, &demo(), &[31], CallKind::Probe)
        .await
        .unwrap();
    assert_eq!(before[&31].mergeable, Mergeable::Mergeable);

    fake.set_mergeable("acme/demo", 31, "CONFLICTING").unwrap();
    let after = probe_pulls(&client, &demo(), &[31], CallKind::Probe)
        .await
        .unwrap();

    assert_eq!(after[&31].mergeable, Mergeable::Conflicting);
    assert_eq!(after[&31].updated_at, before[&31].updated_at);
}

#[tokio::test]
async fn merge_with_the_head_merges_and_closes_the_issue() {
    let fake = prs_fake();
    let client = client(&fake);
    let node = pr_of(&client, 31).await;

    let merged = merge_pull_request(
        &client,
        &PrNodeId::new(node.id),
        &node.head_ref_oid,
        MergeMethod::Squash,
    )
    .await
    .unwrap();

    assert_eq!(merged, MergeOutcome::Merged);
    let after = pr_of(&client, 31).await;
    assert_eq!(after.state, PullRequestState::Merged);
    assert!(after.merged_at.is_some());
    assert_eq!(
        issue_state(&client, 21).await,
        IssueState::Closed,
        "Closes #21"
    );
    let applied = fake.mutations();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0]["variables"]["expectedHeadOid"], "31".repeat(20));
    assert_eq!(applied[0]["variables"]["mergeMethod"], "SQUASH");
}

#[tokio::test]
async fn merge_with_a_moved_head_is_refused_with_githubs_words() {
    let fake = prs_fake();
    let client = client(&fake);
    let node = pr_of(&client, 31).await;
    fake.push_head("acme/demo", 31, &"ab".repeat(20)).unwrap();

    let refused = merge_pull_request(
        &client,
        &PrNodeId::new(node.id),
        &node.head_ref_oid,
        MergeMethod::Squash,
    )
    .await
    .unwrap();

    assert_eq!(
        refused,
        MergeOutcome::Refused(
            "Head branch was modified. Review and try the merge again.".to_owned()
        )
    );
    assert_eq!(pr_of(&client, 31).await.state, PullRequestState::Open);
    assert_eq!(issue_state(&client, 21).await, IssueState::Open);
    assert_eq!(fake.mutations(), Vec::<Value>::new(), "nothing applied");
}

#[tokio::test]
async fn resolve_thread_resolves_on_the_fake() {
    let fake = prs_fake();
    let client = client(&fake);

    let resolved = resolve_thread(&client, &ThreadId::new("PRRT_acme_demo_31_1"))
        .await
        .unwrap();
    let unknown = resolve_thread(&client, &ThreadId::new("PRRT_nowhere"))
        .await
        .map(|_| ());

    assert_eq!(resolved, WriteOutcome::Sent);
    assert!(pr_of(&client, 31).await.review_threads.nodes[0].is_resolved);
    assert!(
        matches!(&unknown, Err(ReadError::Permanent(reason)) if reason.contains("Could not resolve")),
        "{unknown:?}"
    );
    assert_eq!(fake.mutations().len(), 1);
}

/// P1 Task 11 (fact F5): a reply lands on its thread as the user's last comment, so the next
/// read finds the thread answered; an unknown thread is refused, nothing applied.
#[tokio::test]
async fn reply_to_thread_answers_it_on_the_fake() {
    let fake = prs_fake();
    let client = client(&fake);
    let thread = fake.add_thread("acme/demo", 31, "reviewer-a").unwrap();

    let replied = reply_to_thread(&client, &ThreadId::new(thread.clone()), "Sorted first.")
        .await
        .unwrap();
    let unknown = reply_to_thread(&client, &ThreadId::new("PRRT_nowhere"), "x")
        .await
        .map(|_| ());

    assert_eq!(replied, WriteOutcome::Sent);
    let node = pr_of(&client, 31).await;
    let read = node
        .review_threads
        .nodes
        .iter()
        .find(|read| read.id == thread)
        .unwrap();
    let recent = &read.recent.as_ref().unwrap().nodes;
    assert_eq!(
        recent
            .iter()
            .map(|comment| comment.body.as_str())
            .collect::<Vec<_>>(),
        ["Thread 2: handle the empty list.", "Sorted first."],
        "the opener's, then the reply"
    );
    assert_eq!(read.comments.total_count, Some(2));
    assert_eq!(read.last_comment.nodes[0].body, "Sorted first.");
    assert_eq!(read.path.as_deref(), Some("src/app.rs"));
    assert_eq!(
        read.last_comment.nodes[0].author.as_ref().unwrap().login,
        "acme-demo"
    );
    assert!(
        matches!(unknown, Err(ReadError::Permanent(_))),
        "{unknown:?}"
    );
    assert_eq!(fake.mutations().len(), 1);
}

/// P1 Task 11 (fact F11): a GitHub Actions job's log is read through GitHub's redirect to its
/// storage, and only its last lines are kept; a job with no log is refused.
#[tokio::test]
async fn job_log_tail_follows_the_redirect_and_keeps_the_last_lines() {
    let fake = prs_fake();
    let client = client(&fake);
    let log: Vec<String> = (1..=200)
        .map(|n| format!("2026-11-18T10:00:00Z line {n}"))
        .collect();
    fake.set_job_log("acme/demo", 9_001, &log.join("\n"))
        .unwrap();
    let repo = RepoName::new("acme/demo").unwrap();

    let tail = job_log_tail(&client, &repo, 9_001, 120).await.unwrap();
    let missing = job_log_tail(&client, &repo, 9_002, 120).await;

    assert_eq!(tail, log[80..].join("\n"));
    assert!(missing.is_err(), "{missing:?}");
    // A log of long lines keeps its last bytes only, from a line's start.
    let wide: Vec<String> = (1..=10)
        .map(|n| format!("{n}:{}", "x".repeat(4_000)))
        .collect();
    fake.set_job_log("acme/demo", 9_003, &wide.join("\n"))
        .unwrap();
    let cut = job_log_tail(&client, &repo, 9_003, 120).await.unwrap();
    assert!(
        cut.len() <= jarvis_engine::github::pr::MAX_LOG_TAIL,
        "{}",
        cut.len()
    );
    assert!(
        cut.starts_with("7:") && cut.ends_with('x'),
        "{}",
        &cut[..10]
    );
}

#[tokio::test]
async fn request_reviews_asks_the_reviewer_and_copilot() {
    let fake = prs_fake();
    let client = client(&fake);

    // The bot's id comes from the read (its review's author), as the `AiReviewer` seam takes it.
    let asked = request_reviews(
        &client,
        &PrNodeId::new("PR_acme_demo_31"),
        &[ReviewerId::new("U_reviewer_a")],
        &[ReviewerId::new("BOT_copilot_pull_request_reviewer")],
    )
    .await
    .unwrap();

    assert_eq!(asked, WriteOutcome::Sent);
    let requested: Vec<_> = pr_of(&client, 31)
        .await
        .review_requests
        .nodes
        .into_iter()
        .filter_map(|request| request.requested_reviewer)
        .collect();
    assert_eq!(requested.len(), 2, "{requested:?}");
    assert!(matches!(&requested[0], Reviewer::User { login, .. } if login == "reviewer-a"));
    assert!(
        matches!(&requested[1], Reviewer::Bot { login, .. } if login == "copilot-pull-request-reviewer")
    );
    let applied = fake.mutations();
    assert_eq!(applied[0]["variables"]["union"], true);
    assert_eq!(
        applied[0]["variables"]["botIds"],
        json!(["BOT_copilot_pull_request_reviewer"])
    );
}

#[tokio::test]
async fn close_issue_closes_on_the_fake() {
    let fake = prs_fake();
    let client = client(&fake);

    let closed = close_issue(&client, &IssueNodeId::new("I_acme_demo_23"))
        .await
        .unwrap();

    assert_eq!(closed, WriteOutcome::Sent);
    assert_eq!(issue_state(&client, 23).await, IssueState::Closed);
    assert_eq!(fake.mutations()[0]["variables"]["stateReason"], "COMPLETED");
}

#[tokio::test]
async fn umbrella_children_reads_each_childs_merged_pr() {
    let fake = prs_fake();
    let client = client(&fake);

    let children = umbrella_children(&client, &demo(), 23, CallKind::UserRead)
        .await
        .unwrap();

    let child = |number, url: &str, merged_at: &str| UmbrellaChild {
        key: IssueKey {
            repo: demo(),
            number,
        },
        open: false,
        pr: Some((url.to_owned(), Timestamp::new(merged_at).unwrap())),
        ready_pr: false,
        blocked: false,
        statuses: Vec::new(),
    };
    assert_eq!(
        children,
        [
            child(
                24,
                "https://github.com/acme/demo/pull/34",
                "2026-11-01T15:00:00Z"
            ),
            child(
                25,
                "https://github.com/acme/demo/pull/35",
                "2026-11-01T16:00:00Z"
            ),
        ]
    );
}

/// Issue #42: the review move reads whether a ready PR closes each open child, whether an open
/// issue blocks it and its cards' Status.
#[tokio::test]
async fn umbrella_children_read_each_open_childs_review_facts() {
    let dir = tempfile::TempDir::new().unwrap();
    for entry in std::fs::read_dir(prs_fixtures_dir()).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, dir.path().join(path.file_name().unwrap())).unwrap();
    }
    let file = dir.path().join("issues-acme-demo.graphql.json");
    let mut issues: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let repository = &mut issues["responses"][0]["body"]["data"]["repository"];
    let sub =
        |number: u32| json!({ "number": number, "repository": { "nameWithOwner": "acme/demo" } });
    repository["i23"]["subIssues"]["nodes"] = json!([sub(21), sub(26), sub(27)]);
    repository["i21"]["blockedBy"]["nodes"] = json!([{
        "number": 3, "state": "OPEN", "url": "https://github.com/acme/demo/issues/3",
        "repository": { "nameWithOwner": "acme/demo" }, "assignees": { "nodes": [] }
    }]);
    repository["i27"]["projectItems"] = json!({ "nodes": [{ "status": { "name": "On Hold" } }] });
    std::fs::write(&file, serde_json::to_string_pretty(&issues).unwrap()).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(dir.path()).unwrap();
    let client = client(&fake);

    let children = umbrella_children(&client, &demo(), 23, CallKind::UserRead)
        .await
        .unwrap();

    let facts: Vec<(u32, bool, bool, bool, Vec<String>)> = children
        .into_iter()
        .map(|child| {
            (
                child.key.number,
                child.open,
                child.ready_pr,
                child.blocked,
                child.statuses,
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            (21, true, true, true, Vec::new()),
            (26, true, false, false, Vec::new()),
            (27, true, true, false, vec!["On Hold".to_owned()]),
        ],
        "#21's PR #31 is ready, #26's PR #36 a draft, #37 closes #27"
    );
}

#[tokio::test]
async fn umbrella_children_with_more_than_a_page_cannot_be_told() {
    let dir = tempfile::TempDir::new().unwrap();
    for entry in std::fs::read_dir(prs_fixtures_dir()).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, dir.path().join(path.file_name().unwrap())).unwrap();
    }
    let file = dir.path().join("issues-acme-demo.graphql.json");
    let mut issues: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    issues["responses"][0]["body"]["data"]["repository"]["i23"]["subIssues"]["pageInfo"] =
        json!({ "hasNextPage": true });
    std::fs::write(&file, serde_json::to_string_pretty(&issues).unwrap()).unwrap();
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(dir.path()).unwrap();
    let client = client(&fake);

    let read = umbrella_children(&client, &demo(), 23, CallKind::UserRead).await;

    assert_eq!(
        read,
        Err(ReadError::Permanent(
            jarvis_engine::domain::umbrella::MORE_THAN_A_PAGE_OF_CHILDREN.to_owned()
        ))
    );
}

#[tokio::test]
async fn under_the_write_guard_no_pr_write_is_sent_and_the_reads_run() {
    let fake = prs_fake();
    let client = guarded(&fake);
    let pr = PrNodeId::new("PR_acme_demo_31");

    let merged = merge_pull_request(&client, &pr, &"31".repeat(20), MergeMethod::Squash)
        .await
        .unwrap();
    let resolved = resolve_thread(&client, &ThreadId::new("PRRT_acme_demo_31_1"))
        .await
        .unwrap();
    let asked = request_reviews(&client, &pr, &[ReviewerId::new("U_reviewer_a")], &[])
        .await
        .unwrap();
    let closed = close_issue(&client, &IssueNodeId::new("I_acme_demo_21"))
        .await
        .unwrap();

    assert_eq!(merged, MergeOutcome::Guarded);
    assert_eq!(
        [resolved, asked, closed],
        [
            WriteOutcome::Guarded,
            WriteOutcome::Guarded,
            WriteOutcome::Guarded
        ]
    );
    let pr_writes = [
        "MergePullRequest",
        "ResolveReviewThread",
        "RequestReviews",
        "CloseIssue",
    ];
    let sent: Vec<_> = fake
        .requests()
        .iter()
        .filter_map(|request| {
            request.body.as_ref()?["operationName"]
                .as_str()
                .map(str::to_owned)
        })
        .filter(|operation| pr_writes.contains(&operation.as_str()))
        .collect();
    assert_eq!(sent, Vec::<String>::new(), "no PR write was sent");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(pr_of(&client, 31).await.state, PullRequestState::Open);
    probe_pulls(&client, &demo(), &[31], CallKind::Probe)
        .await
        .unwrap();
    umbrella_children(&client, &demo(), 23, CallKind::UserRead)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_review_decision_follows_the_latest_reviews() {
    let fake = prs_fake();
    let client = client(&fake);

    assert_eq!(
        pr_of(&client, 31).await.review_decision,
        Some(ReviewDecision::Approved),
        "reviewer-a approved the head"
    );
    fake.push_head("acme/demo", 31, &"ab".repeat(20)).unwrap();
    assert_eq!(
        pr_of(&client, 31).await.review_decision,
        Some(ReviewDecision::ReviewRequired),
        "the approval is on the older head"
    );
    fake.add_review("acme/demo", 31, "reviewer-a", "APPROVED")
        .unwrap();
    assert_eq!(
        pr_of(&client, 31).await.review_decision,
        Some(ReviewDecision::Approved)
    );
    fake.add_review("acme/demo", 31, "reviewer-b", "CHANGES_REQUESTED")
        .unwrap();
    assert_eq!(
        pr_of(&client, 31).await.review_decision,
        Some(ReviewDecision::ChangesRequested)
    );
}

#[tokio::test]
async fn close_pr_closes_without_a_merge() {
    let fake = prs_fake();
    let client = client(&fake);

    fake.close_pr("acme/demo", 32).unwrap();

    let node = pr_of(&client, 32).await;
    assert_eq!(node.state, PullRequestState::Closed);
    assert_eq!(node.merged_at, None);
    assert_eq!(
        issue_state(&client, 22).await,
        IssueState::Open,
        "a close closes no issue"
    );
}

/// Issue #152: a start of CI closes the PR and reopens it; the fake records both, the PR is open
/// again with its approvals, and the issue it closes stays open.
#[tokio::test]
async fn close_then_reopen_leaves_the_pr_open_with_its_review() {
    let fake = prs_fake();
    let client = client(&fake);
    let node = pr_of(&client, 31).await;
    let pr = PrNodeId::new(node.id.clone());

    let closed = close_pull_request(&client, &pr).await.unwrap();
    assert_eq!(closed, WriteOutcome::Sent);
    assert_eq!(pr_of(&client, 31).await.state, PullRequestState::Closed);
    let reopened = reopen_pull_request(&client, &pr).await.unwrap();

    assert_eq!(reopened, WriteOutcome::Sent);
    let after = pr_of(&client, 31).await;
    assert_eq!(after.state, PullRequestState::Open);
    assert_eq!(after.review_decision, node.review_decision);
    assert_eq!(issue_state(&client, 21).await, IssueState::Open);
    let names: Vec<_> = fake
        .mutations()
        .iter()
        .map(|mutation| {
            mutation["operationName"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    assert_eq!(names, ["ClosePullRequest", "ReopenPullRequest"]);
}

// Plan 3A Task 11, claim F2: the design check's screenshots, read by the engine.

#[tokio::test]
async fn a_contents_read_answers_the_files_bytes_at_its_ref_with_the_raw_media_type() {
    let fake = prs_fake();
    let client = client(&fake);
    let ShotSource::Contents(read) = shot_source(
        "https://github.com/acme/demo/blob/3131313131313131313131313131313131313131/docs/shots/settings.png?raw=true",
        &["acme/demo"],
    )
    .unwrap() else {
        panic!("a repository file link")
    };

    let bytes = read_contents(&client, &read, MAX_SHOT_BYTES).await.unwrap();

    assert_eq!(
        bytes,
        std::fs::read(prs_fixtures_dir().join("settings.png")).unwrap()
    );
    let request = fake
        .requests()
        .into_iter()
        .find(|request| request.path == "/repos/acme/demo/contents/docs/shots/settings.png")
        .unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(
        request.header("accept"),
        Some("application/vnd.github.raw+json"),
        "one Accept, the raw media type"
    );
    assert_eq!(
        request.query,
        vec![("ref".to_owned(), "31".repeat(20))],
        "the link's ref"
    );
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    assert!(
        matches!(
            read_contents(&client, &read, 16).await,
            Err(GithubError::Shape(_))
        ),
        "bounded"
    );
    let other = ContentsRead {
        git_ref: "35".repeat(20),
        ..read
    };
    assert!(
        matches!(
            read_contents(&client, &other, MAX_SHOT_BYTES).await,
            Err(GithubError::Refused { status: 404, .. })
        ),
        "another ref is not served"
    );
}

/// A server on a local port that answers every request with a redirect to `location`.
async fn redirecting_to(location: &'static str) -> Url {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!(
        "http://{}/shot.png",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = [0_u8; 2048];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buffer).await;
            let reply = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    url
}

/// A download follows a redirect only to a public `https` host: a hop to a loopback address,
/// a plain `http` URL or a `.local` name stops it with the reason.
#[tokio::test]
async fn a_download_refuses_a_redirect_to_a_host_that_is_not_public_https() {
    let fake = FakeGithub::start().unwrap();
    let client = client(&fake);
    for location in [
        "https://127.0.0.1/secret",
        "http://cdn.example.test/shot.png",
        "https://printer.local/shot.png",
        "https://intranet/shot.png",
    ] {
        let url = redirecting_to(location).await;
        let reason = client.download(&url, false, 1024).await.unwrap_err();
        assert!(
            reason.contains("redirect to a host that is not public https"),
            "{location}: {reason}"
        );
    }
}

// --- Pick issues and the source preview (user-flow P3 Task 8, D13) ---------------------------

/// The recorded acme repositories, board and epics.
fn recorded_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(&testkit::github::fixtures_dir()).unwrap();
    fake
}

#[tokio::test]
async fn issues_list_caps_at_fifty() {
    let fake = recorded_fake();
    let client = client(&fake);
    let demo = repo_name("acme/demo");
    for k in 0..55 {
        create_issue(&client, "R_acme_demo", &format!("Tidy part {k}"), "")
            .await
            .unwrap();
    }
    let all = pick_issues(&client, &demo, &PickFilter::default())
        .await
        .unwrap();
    assert_eq!(all.issues.len(), PICK_LIMIT);
    assert!(all.more, "more open issues than fifty");
    assert!(all.issues.iter().all(|issue| issue.key.repo == demo));
    // The search the user typed is sent in the query's variable, with the filters.
    let few = pick_issues(
        &client,
        &demo,
        &PickFilter {
            search: Some("part 54".to_owned()),
            ..PickFilter::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        few.issues
            .iter()
            .map(|issue| issue.title.as_str())
            .collect::<Vec<_>>(),
        ["Tidy part 54"]
    );
    assert!(!few.more);
    let sent = fake
        .requests()
        .into_iter()
        .rev()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "PickIssues")
        .map(|body| body["variables"]["query"].clone())
        .next();
    assert_eq!(sent, Some(json!("repo:acme/demo is:issue is:open part 54")));
}

#[tokio::test]
async fn issues_list_answers_a_rate_limit_at_once() {
    let fake = recorded_fake();
    fake.set_remaining(FakeResource::Graphql, 0);
    let client = client(&fake);
    let read = pick_issues(&client, &repo_name("acme/demo"), &PickFilter::default()).await;
    assert!(
        matches!(read, Err(ReadError::Wait(GithubState::Limited { .. }))),
        "{read:?}"
    );
}

#[tokio::test]
async fn the_preview_names_an_epic_and_counts_its_sub_issues() {
    let fake = recorded_fake();
    let client = client(&fake);
    let epic = Source::Epic {
        reference: "acme/demo#100".to_owned(),
    };
    let Previewed::Read(read) = preview(&client, &epic).await else {
        panic!("the epic reads");
    };
    assert_eq!(read.understood, "epic #100 · 2 sub-issues in acme/demo");
    assert_eq!((read.count, read.repo), (2, Some(repo_name("acme/demo"))));
    let board = Source::Iteration {
        project: "acme/7".to_owned(),
        query: None,
        view: None,
    };
    let Previewed::Read(read) = preview(&client, &board).await else {
        panic!("the board reads");
    };
    assert!(
        read.understood.starts_with("iteration 4 · "),
        "{}",
        read.understood
    );
}

#[tokio::test]
async fn a_bad_source_says_what_it_read() {
    let fake = recorded_fake();
    let client = client(&fake);
    // An epic with no number, and a list with a line that is no issue: nothing is read.
    for (source, read) in [
        (
            Source::Epic {
                reference: "acme/demo".to_owned(),
            },
            "acme/demo",
        ),
        (
            Source::List {
                refs: vec!["acme/demo#4".to_owned(), "the login page".to_owned()],
            },
            "acme/demo#4 the login page",
        ),
    ] {
        assert_eq!(
            preview(&client, &source).await,
            Previewed::NotASource(format!(
                "Not a source: {read}. Give an issue, an epic, a board link or a label."
            ))
        );
    }
    assert!(fake.requests().is_empty(), "{:?}", fake.requests());
}

/// Task 8 fix round 1, I5: the draft's create is sent at most once. A create that went out and
/// got a 5xx is `Unanswered` (GitHub may have opened the issue), never sent again by itself.
#[tokio::test]
async fn the_drafts_create_is_never_sent_twice() {
    let fake = recorded_fake();
    let client = client(&fake);
    fake.next_status_on("CreateIssue", 502, "<html>Bad gateway</html>");
    let lost =
        create_issue_once(&client, "R_acme_demo", "Export as CSV", "Users want a CSV.").await;
    assert!(
        matches!(lost, Err(CreateRefusal::Unanswered(_))),
        "{lost:?}"
    );
    let sent = fake
        .requests()
        .into_iter()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "CreateIssue")
        .count();
    assert_eq!(sent, 1, "one try");
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// M8: under the write guard the draft's create sends nothing and says so.
#[tokio::test]
async fn under_the_guard_the_drafts_create_sends_nothing() {
    let fake = recorded_fake();
    let client = guarded(&fake);
    let held = create_issue_once(&client, "R_acme_demo", "Export as CSV", "Users want a CSV.")
        .await
        .unwrap();
    assert_eq!(held, Opened::Guarded);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert!(
        !fake
            .requests()
            .into_iter()
            .filter_map(|request| request.body)
            .any(|body| body["operationName"] == "CreateIssue")
    );
}

// Review desk Task 10: the review write. The fake serves the review fixtures, where acme/api#482
// is a teammate's PR that asks the fake's viewer for a review.

/// The head of acme/api#482 as the review fixtures serve it.
const REVIEW_HEAD: &str = "4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a";

fn reviews_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(&reviews_fixtures_dir()).unwrap();
    fake
}

fn review_key() -> PrKey {
    PrKey {
        repo: RepoName::new("acme/api").unwrap(),
        number: 482,
        item: jarvis_engine::domain::ItemId::new("acme-api-482").unwrap(),
    }
}

fn review_pr() -> PrNodeId {
    PrNodeId::new("PR_acme_api_482")
}

/// Sends acme/api#482's review `event` at `commit` with `threads` through the client.
async fn send_review(
    client: &GithubClient,
    (commit, event): (&str, ReviewEvent),
    threads: &[ReviewThread],
) -> Result<SendOutcome, SendError> {
    submit_review(
        client,
        &review_key(),
        &review_pr(),
        (commit, event, false),
        ("Looks right.", threads),
    )
    .await
}

/// The viewer's latest review of #482, as the fake holds it now.
async fn my_latest_review(client: &GithubClient) -> Option<(String, String)> {
    let node = read_pr(
        client,
        &RepoName::new("acme/api").unwrap(),
        482,
        CallKind::UserRead,
    )
    .await
    .unwrap();
    node.latest_reviews
        .nodes
        .iter()
        .find(|review| {
            review
                .author
                .as_ref()
                .is_some_and(|author| author.login == "acme-demo")
        })
        .map(|review| {
            (
                format!("{:?}", review.state),
                review.commit.as_ref().unwrap().oid.clone(),
            )
        })
}

/// Every review names the commit Jarvis read (`commitOID`), and the answer says where GitHub
/// put it and when.
#[tokio::test]
async fn an_approval_carries_the_commit_it_read() {
    let fake = reviews_fake();
    let client = client(&fake);

    let sent = send_review(&client, (REVIEW_HEAD, ReviewEvent::Approve), &[])
        .await
        .unwrap();

    let SendOutcome::Sent { commit, at, .. } = sent else {
        panic!("{sent:?}")
    };
    assert_eq!(commit, REVIEW_HEAD);
    assert!(at.is_some(), "GitHub's submittedAt");
    let applied = fake.mutations();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0]["operationName"], "AddPullRequestReview");
    assert_eq!(applied[0]["variables"]["commitOID"], REVIEW_HEAD);
    assert_eq!(applied[0]["variables"]["event"], "APPROVE");
    assert_eq!(applied[0]["variables"]["pullRequestId"], "PR_acme_api_482");
    assert!(
        !applied[0]["query"].as_str().unwrap().contains(REVIEW_HEAD),
        "the values go as variables"
    );
}

/// The head moved after the rules' read: the approval is not sent at all.
#[tokio::test]
async fn an_approve_on_a_moved_head_is_refused() {
    let fake = reviews_fake();
    let client = client(&fake);
    fake.push_head("acme/api", 482, &"5b".repeat(20)).unwrap();

    let refused = send_review(&client, (REVIEW_HEAD, ReviewEvent::Approve), &[]).await;

    assert_eq!(refused, Err(SendError::HeadMoved));
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// A line comment goes with its file, line and side.
#[tokio::test]
async fn a_review_carries_its_threads_with_line_and_side() {
    let fake = reviews_fake();
    let client = client(&fake);
    let thread = ReviewThread {
        path: "src/export.rs".to_owned(),
        line: 3,
        side: DiffSide::Right,
        body: "The last row is dropped.".to_owned(),
    };

    let sent = send_review(
        &client,
        (REVIEW_HEAD, ReviewEvent::RequestChanges),
        std::slice::from_ref(&thread),
    )
    .await
    .unwrap();

    assert!(matches!(sent, SendOutcome::Sent { .. }), "{sent:?}");
    assert_eq!(
        fake.mutations()[0]["variables"]["threads"],
        json!([{"path": "src/export.rs", "line": 3, "side": "RIGHT",
            "body": "The last row is dropped."}])
    );
    assert_eq!(
        my_latest_review(&client).await,
        Some(("ChangesRequested".to_owned(), REVIEW_HEAD.to_owned()))
    );
}

/// Task 2 Step 2: a thread on a line outside the diff fails the whole review with GitHub's
/// words, and nothing is posted.
#[tokio::test]
async fn a_thread_outside_the_diff_fails_the_whole_review() {
    let fake = reviews_fake();
    let client = client(&fake);
    let outside = ReviewThread {
        path: "README.md".to_owned(),
        line: 50,
        side: DiffSide::Right,
        body: "Say this in the README.".to_owned(),
    };

    let refused = send_review(
        &client,
        (REVIEW_HEAD, ReviewEvent::Comment),
        std::slice::from_ref(&outside),
    )
    .await;

    assert_eq!(
        refused,
        Err(SendError::Refused("Line could not be resolved".to_owned()))
    );
    assert_eq!(fake.mutations(), Vec::<Value>::new());
    assert_eq!(my_latest_review(&client).await, None);
}

/// Under the write guard the head is read and nothing is sent.
#[tokio::test]
async fn the_write_guard_sends_no_review() {
    let fake = reviews_fake();
    let client = guarded(&fake);

    let held = send_review(&client, (REVIEW_HEAD, ReviewEvent::Approve), &[]).await;

    assert_eq!(held, Ok(SendOutcome::Guarded));
    assert_eq!(sent(&fake, "ProbePulls"), 1, "the head was read");
    assert_eq!(sent(&fake, "AddPullRequestReview"), 0);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// GitHub applied the review and its answer was lost: the send is told lost, and it is never
/// tried again.
#[tokio::test]
async fn a_review_whose_answer_was_lost_is_not_sent_again() {
    let fake = reviews_fake();
    let client = client(&fake);
    fake.lose_next_answer_on("AddPullRequestReview");

    let lost = send_review(&client, (REVIEW_HEAD, ReviewEvent::Approve), &[]).await;

    assert!(matches!(lost, Err(SendError::Lost { .. })), "{lost:?}");
    assert_eq!(sent(&fake, "AddPullRequestReview"), 1, "one try");
    assert_eq!(fake.mutations().len(), 1, "GitHub holds it");
}

/// GitHub answered the mutation itself with a rate limit: the request left, and GitHub may
/// have applied it before it limited the answer, so the send is lost and never tried again.
#[tokio::test]
async fn a_limit_answered_to_the_review_is_lost_and_sent_once() {
    let fake = reviews_fake();
    let client = client(&fake);
    fake.next_secondary_limit_on("AddPullRequestReview", Some(1));

    let lost = send_review(&client, (REVIEW_HEAD, ReviewEvent::Approve), &[]).await;

    assert!(matches!(lost, Err(SendError::Lost { .. })), "{lost:?}");
    assert_eq!(sent(&fake, "AddPullRequestReview"), 1, "one try");
}

/// A 429 answered to the mutation alone is lost too: only a limit the client refused before
/// sending is a wait.
#[tokio::test]
async fn a_limit_answered_to_the_mutation_is_lost() {
    let fake = reviews_fake();
    let client = client(&fake);
    fake.next_status_on(
        "AddPullRequestReview",
        429,
        r#"{"message": "You have exceeded a secondary rate limit."}"#,
    );

    let lost = add_pull_request_review(
        &client,
        &review_pr(),
        REVIEW_HEAD,
        ReviewEvent::Approve,
        ("", &[]),
    )
    .await;

    assert!(matches!(lost, Err(ReviewNotSent::Lost { .. })), "{lost:?}");
    assert_eq!(sent(&fake, "AddPullRequestReview"), 1);
}

/// The client's own budget refuses the mutation before it leaves: a wait, and nothing reached
/// GitHub.
#[tokio::test]
async fn a_review_the_budget_held_back_did_not_leave() {
    let fake = reviews_fake();
    let client = client(&fake);
    fake.set_remaining(FakeResource::Graphql, 0);
    let _limited = rate_limit(&client, CallKind::UserRead).await;

    let waited = add_pull_request_review(
        &client,
        &review_pr(),
        REVIEW_HEAD,
        ReviewEvent::Approve,
        ("", &[]),
    )
    .await;

    assert!(matches!(waited, Err(ReviewNotSent::Wait(_))), "{waited:?}");
    assert_eq!(sent(&fake, "AddPullRequestReview"), 0);
}

/// GitHub answered no review and an error with no type (or a type that does not say it
/// refused): it may hold the review, so the send is lost, not refused.
#[tokio::test]
async fn a_null_review_with_an_untyped_error_is_lost() {
    for errors in [
        json!([{"message": "Something went wrong"}]),
        json!([{"type": "INTERNAL", "message": "Something went wrong"}]),
    ] {
        let fake = reviews_fake();
        let client = client(&fake);
        fake.next_status_on(
            "AddPullRequestReview",
            200,
            json!({"data": {"addPullRequestReview": null}, "errors": errors}).to_string(),
        );

        let lost = send_review(&client, (REVIEW_HEAD, ReviewEvent::Comment), &[]).await;

        assert!(
            matches!(lost, Err(SendError::Lost { .. })),
            "{errors}: {lost:?}"
        );
    }
}

/// A null review with a refusing type is GitHub's refusal: its words.
#[tokio::test]
async fn a_null_review_with_a_refusing_type_is_refused() {
    for kind in ["UNPROCESSABLE", "FORBIDDEN", "NOT_FOUND"] {
        let fake = reviews_fake();
        let client = client(&fake);
        fake.next_status_on(
            "AddPullRequestReview",
            200,
            json!({"data": {"addPullRequestReview": null},
                "errors": [{"type": kind, "message": "No."}]})
            .to_string(),
        );

        let refused = send_review(&client, (REVIEW_HEAD, ReviewEvent::Comment), &[]).await;

        assert_eq!(refused, Err(SendError::Refused("No.".to_owned())), "{kind}");
    }
}

/// A Comment of a head that moved is not sent either: only a deep review's draft goes at the
/// commit it reviewed.
#[tokio::test]
async fn a_comment_on_a_moved_head_is_refused_unless_drafted() {
    let fake = reviews_fake();
    let client = client(&fake);
    fake.push_head("acme/api", 482, &"5b".repeat(20)).unwrap();

    let refused = send_review(&client, (REVIEW_HEAD, ReviewEvent::Comment), &[]).await;
    let drafted = submit_review(
        &client,
        &review_key(),
        &review_pr(),
        (REVIEW_HEAD, ReviewEvent::Comment, true),
        ("The draft.", &[]),
    )
    .await;

    assert_eq!(refused, Err(SendError::HeadMoved));
    assert!(
        matches!(drafted, Ok(SendOutcome::Sent { .. })),
        "{drafted:?}"
    );
    assert_eq!(fake.mutations().len(), 1);
}
