//! The GitHub token is never logged, at `RUST_LOG=trace`, nor put in an error.
//!
//! A test binary of its own: `tracing` caches whether a callsite is enabled, and a test on
//! another thread without a subscriber would mark the client's callsites off for this one.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/github_client.rs"]
mod github_client;

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use github_client::{TOKEN, client, client_with, guarded, options};
use jarvis_engine::domain::CallKind;
use jarvis_engine::github::{Token, TokenFuture, TokenSource};
use serde_json::{Value, json};
use testkit::github::FakeGithub;

const RATE_LIMIT: &str = "query RateLimit { rateLimit { cost remaining resetAt } }";
const MOVE_STATUS: &str = "mutation MoveStatus($projectId: ID!, $itemId: ID!, $fieldId: ID!, $optionId: String!) { updateProjectV2ItemFieldValue(input: {projectId: $projectId, itemId: $itemId, fieldId: $fieldId, value: {singleSelectOptionId: $optionId}}) { projectV2Item { id } } }";

/// A blank token first (a host whose `gh auth token` printed nothing), then the real one.
struct BlankFirst(AtomicBool);

impl TokenSource for BlankFirst {
    fn token(&self) -> TokenFuture<'_> {
        let blank = !self.0.swap(true, Ordering::SeqCst);
        Box::pin(async move { Ok(Token::new(if blank { " \n" } else { TOKEN })) })
    }
}

/// Collects what the tracing subscriber writes.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Every event of the engine and its HTTP stack at `trace` while a call succeeds, fails with
/// a `502`, is refused with a `401`, recovers, is guarded, and meets a blank token.
#[tokio::test]
async fn the_token_is_never_logged_or_put_in_an_error() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let _default = tracing::subscriber::set_default(subscriber);
    let fake = FakeGithub::start().unwrap();
    fake.serve_fixture("repo-acme-api-issues.rest.json")
        .unwrap();
    let guarded = guarded(&fake);
    let client = client(&fake);
    let issues = || client.rest_get("/repos/acme/api/issues", &[], CallKind::UserRead);
    let rate_limit =
        || client.graphql::<_, Value>("RateLimit", RATE_LIMIT, json!({}), CallKind::UserRead);

    let mut errors = Vec::new();
    issues().await.unwrap();
    fake.next_status(502, "<html>Bad gateway</html>");
    errors.push(issues().await.unwrap_err());
    fake.next_status(401, r#"{"message":"Bad credentials"}"#);
    errors.push(rate_limit().await.unwrap_err());
    rate_limit().await.unwrap();
    let variables = json!({ "projectId": "PVT_acme7", "itemId": "PVTI_acme7_15" });
    guarded
        .mutate::<_, Value>("MoveStatus", MOVE_STATUS, variables)
        .await
        .unwrap();
    let blank_first = client_with(
        &fake,
        Arc::new(BlankFirst(AtomicBool::new(false))),
        options(),
    );
    let blank =
        || blank_first.graphql::<_, Value>("RateLimit", RATE_LIMIT, json!({}), CallKind::UserRead);
    errors.push(blank().await.unwrap_err());
    blank().await.unwrap();

    let logs = String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned();
    assert!(
        logs.contains("github answered"),
        "the trace was captured: {logs}"
    );
    assert!(logs.contains("github back-off"), "{logs}");
    assert!(logs.contains("write guard"), "{logs}");
    assert!(
        logs.contains("PVTI_acme7_15"),
        "the guard logs the variables: {logs}"
    );
    assert!(
        logs.lines()
            .any(|line| line.contains("WARN") && line.contains("blank token")),
        "the blank token is a warn: {logs}"
    );
    assert!(!logs.contains(TOKEN), "{logs}");
    assert_eq!(errors.len(), 3);
    for error in &errors {
        assert!(!error.to_string().contains(TOKEN), "{error}");
        assert!(!format!("{error:?}").contains(TOKEN), "{error:?}");
    }
    assert!(!format!("{:?}", Token::new(TOKEN)).contains(TOKEN));
    assert_eq!(
        fake.requests()[0].header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str()),
        "and it was sent"
    );
}
