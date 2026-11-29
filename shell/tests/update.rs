//! The update finder against local HTTP servers on 127.0.0.1, standing in for GitHub's API and
//! its storage host: no token on any read, the redirect, and each answer About shows (plan Task 4;
//! P5 Task 14, D18); and the delete of a token an older build kept.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use jarvis_engine::domain::Timestamp;
use jarvis_engine::protocol::Request;
use jarvis_shell::engine::{EngineControl, SendError};
use jarvis_shell::update::kept_token::{
    FORGOTTEN_MARKER, Forgotten, TOKEN_FILE, TOKEN_TMP, forget_once,
};
use jarvis_shell::update::{
    Finding, Installing, ReleaseSource, UpdateStatus, check, download_and_install, find,
};
use keyring_core::api::CredentialStoreApi as _;
use serde_json::{Value, json};
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

/// The app's own public key: a check reads no signature, a download fails on a fake one.
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDA4MTdBMTg4OTU2NDJDQ0YKUldUUExHU1ZpS0VYQ0lqV29aUGxKbktZdlVJVTdzYm1IbDU5U2EzZjRObjBiR3NOSkZsR3g0dW8K";

const REPO: &str = "acme/demo";
const RELEASE_PATH: &str = "/repos/acme/demo/releases/latest";
const MANIFEST_PATH: &str = "/repos/acme/demo/releases/assets/1";
const BUNDLE_PATH: &str = "/repos/acme/demo/releases/assets/2";

/// The mock app (version 0.1.0) with the updater plugin and its key.
fn app() -> tauri::App<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".to_owned(), json!({ "pubkey": PUBKEY }));
    mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap()
}

/// One answer of a test server.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

fn answer(status: u16, body: &Value) -> Answer {
    Answer {
        status,
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body: body.to_string(),
    }
}

fn redirect(to: &str) -> Answer {
    Answer {
        status: 302,
        headers: vec![("location".to_owned(), to.to_owned())],
        body: String::new(),
    }
}

/// A request a server saw: its path and its headers, names in lower case.
#[derive(Debug, Clone)]
struct Seen {
    path: String,
    headers: Vec<(String, String)>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

type Route = Arc<dyn Fn(&str) -> Answer + Send + Sync>;

/// A one-request-per-connection HTTP/1.1 server on 127.0.0.1.
struct Server {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    async fn start(route: impl Fn(&str) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let route: Route = Arc::new(route);
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let route = Arc::clone(&route);
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut buffer = [0_u8; 4096];
                    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                        match socket.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => head.extend_from_slice(&buffer[..read]),
                        }
                    }
                    let text = String::from_utf8_lossy(&head).into_owned();
                    let mut lines = text.split("\r\n");
                    let path = lines
                        .next()
                        .and_then(|line| line.split(' ').nth(1))
                        .unwrap_or_default()
                        .to_owned();
                    let headers = lines
                        .filter_map(|line| line.split_once(':'))
                        .map(|(key, value)| (key.trim().to_lowercase(), value.trim().to_owned()))
                        .collect();
                    log.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(Seen {
                            path: path.clone(),
                            headers,
                        });
                    let answer = route(&path);
                    let mut reply = format!(
                        "HTTP/1.1 {} X\r\ncontent-length: {}\r\nconnection: close\r\n",
                        answer.status,
                        answer.body.len()
                    );
                    for (key, value) in &answer.headers {
                        let _ = write!(reply, "{key}: {value}\r\n");
                    }
                    reply.push_str("\r\n");
                    reply.push_str(&answer.body);
                    let _ = socket.write_all(reply.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { addr, seen }
    }

    fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn source(&self) -> ReleaseSource {
        ReleaseSource::new(self.base().parse().unwrap(), REPO)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn seen_at(&self, path: &str) -> Seen {
        self.seen()
            .into_iter()
            .find(|seen| seen.path == path)
            .unwrap_or_else(|| panic!("no request to {path}: {:?}", self.seen()))
    }
}

fn release(tag: &str, manifest_url: Option<&str>) -> Value {
    let mut assets =
        vec![json!({"name": "Jarvis.AppImage.sig", "url": "https://elsewhere.invalid/9"})];
    if let Some(url) = manifest_url {
        assets.push(json!({"name": "latest.json", "url": url}));
    }
    json!({"tag_name": tag, "assets": assets})
}

/// `latest.json` with a build for this machine at `bundle_url`.
fn manifest(version: &str, bundle_url: &str) -> Value {
    let target = tauri_plugin_updater::target().unwrap();
    json!({
        "version": version,
        "notes": "What changed.",
        "pub_date": "2026-11-16T00:00:00Z",
        "platforms": { target: { "url": bundle_url, "signature": "not a signature" } }
    })
}

/// A server that answers the release read and its `latest.json` on itself.
async fn github(tag: &'static str, version: &'static str) -> Server {
    let base = Arc::new(Mutex::new(String::new()));
    let routed = Arc::clone(&base);
    let server = Server::start(move |path| {
        let base = routed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match path {
            RELEASE_PATH => answer(200, &release(tag, Some(&format!("{base}{MANIFEST_PATH}")))),
            MANIFEST_PATH => answer(200, &manifest(version, &format!("{base}{BUNDLE_PATH}"))),
            _ => answer(404, &json!({"message": "Not Found"})),
        }
    })
    .await;
    *base.lock().unwrap_or_else(PoisonError::into_inner) = server.base();
    server
}

fn available(version: &str) -> UpdateStatus {
    UpdateStatus::Available {
        current: "0.1.0".to_owned(),
        version: version.to_owned(),
        notes: Some("What changed.".to_owned()),
    }
}

/// D18: the public repository is read with no token. Not the release read, not `latest.json`,
/// not the build (through GitHub's `302` to its storage host) sends `Authorization`.
#[tokio::test(flavor = "multi_thread")]
async fn the_finder_sends_no_authorization() {
    let app = app();
    let storage = Server::start(|_| Answer {
        status: 200,
        headers: vec![(
            "content-type".to_owned(),
            "application/octet-stream".to_owned(),
        )],
        body: "not a build".to_owned(),
    })
    .await;
    let to_bundle = format!("{}/storage/bundle", storage.base());
    let base = Arc::new(Mutex::new(String::new()));
    let routed = Arc::clone(&base);
    let api = Server::start(move |path| {
        let base = routed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match path {
            RELEASE_PATH => answer(
                200,
                &release("v0.2.0", Some(&format!("{base}{MANIFEST_PATH}"))),
            ),
            MANIFEST_PATH => answer(200, &manifest("0.2.0", &format!("{base}{BUNDLE_PATH}"))),
            BUNDLE_PATH => redirect(&to_bundle),
            _ => answer(404, &json!({})),
        }
    })
    .await;
    *base.lock().unwrap() = api.base();

    assert_eq!(check(app.handle(), &api.source()).await, available("0.2.0"));
    let Finding::Ready(update) = find(app.handle(), &api.source()).await else {
        panic!("no update found");
    };
    assert!(update.headers.get("authorization").is_none());
    // The download fails on the fake signature, after the redirect was followed.
    assert!(update.download(|_, _| {}, || {}).await.is_err());

    assert_eq!(
        api.seen_at(RELEASE_PATH).header("accept"),
        Some("application/vnd.github+json")
    );
    assert_eq!(
        api.seen_at(MANIFEST_PATH).header("accept"),
        Some("application/octet-stream")
    );
    let seen: Vec<Seen> = api.seen().into_iter().chain(storage.seen()).collect();
    for path in [RELEASE_PATH, MANIFEST_PATH, BUNDLE_PATH, "/storage/bundle"] {
        assert!(
            seen.iter().any(|seen| seen.path == path),
            "no read of {path}: {seen:?}"
        );
    }
    assert!(
        seen.iter()
            .all(|seen| seen.header("authorization").is_none()),
        "{seen:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_latest_release_that_is_not_newer_is_up_to_date_with_no_manifest_read() {
    let app = app();
    let server = github("v0.1.0", "0.1.0").await;

    let status = check(app.handle(), &server.source()).await;

    assert_eq!(
        status,
        UpdateStatus::UpToDate {
            current: "0.1.0".to_owned()
        }
    );
    assert_eq!(server.seen().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_release_without_latest_json_is_no_build() {
    let app = app();
    let server = Server::start(|_| answer(200, &release("v0.3.0", None))).await;

    let status = check(app.handle(), &server.source()).await;

    assert_eq!(
        status,
        UpdateStatus::NoBuild {
            version: "0.3.0".to_owned()
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_with_no_build_for_this_machine_is_no_build() {
    let app = app();
    let base = Arc::new(Mutex::new(String::new()));
    let routed = Arc::clone(&base);
    let server = Server::start(move |path| {
        let base = routed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match path {
            RELEASE_PATH => answer(
                200,
                &release("v0.3.0", Some(&format!("{base}{MANIFEST_PATH}"))),
            ),
            _ => answer(
                200,
                &json!({"version": "0.3.0", "platforms": {
                    "plan9-mips": {"url": format!("{base}{BUNDLE_PATH}"), "signature": "s"}
                }}),
            ),
        }
    })
    .await;
    *base.lock().unwrap() = server.base();

    let status = check(app.handle(), &server.source()).await;

    assert_eq!(
        status,
        UpdateStatus::NoBuild {
            version: "0.3.0".to_owned()
        }
    );
}

/// The public repository answers every reader alike: a `404` is no release (or no repository),
/// never a token to ask for.
#[tokio::test(flavor = "multi_thread")]
async fn a_404_is_unreachable_with_no_release() {
    let app = app();
    let server = Server::start(|_| answer(404, &json!({"message": "Not Found"}))).await;

    let status = check(app.handle(), &server.source()).await;

    assert_eq!(
        status,
        UpdateStatus::Unreachable {
            reason: "GitHub found no release".to_owned()
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_403_with_x_ratelimit_reset_is_rate_limited_until_it() {
    let app = app();
    let server = Server::start(|_| Answer {
        status: 403,
        headers: vec![
            ("x-ratelimit-limit".to_owned(), "60".to_owned()),
            ("x-ratelimit-remaining".to_owned(), "0".to_owned()),
            ("x-ratelimit-reset".to_owned(), "4102444800".to_owned()),
        ],
        body: r#"{"message":"API rate limit exceeded"}"#.to_owned(),
    })
    .await;

    let status = check(app.handle(), &server.source()).await;

    assert_eq!(
        status,
        UpdateStatus::RateLimited {
            until: Timestamp::from_epoch_millis(4_102_444_800_000)
                .as_str()
                .to_owned()
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_connection_is_unreachable() {
    let app = app();
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let source = ReleaseSource::new(format!("http://{addr}").parse().unwrap(), REPO);

    let status = check(app.handle(), &source).await;

    assert_eq!(
        status,
        UpdateStatus::Unreachable {
            reason: "no connection".to_owned()
        }
    );
}

/// No answer About shows holds what GitHub answered or a URL it named (after a redirect, a signed
/// storage URL that reads the build while it lasts): each failure is a fixed sentence. `u4l`
/// marks the answers' text and the URLs.
#[tokio::test(flavor = "multi_thread")]
async fn no_status_holds_the_answer_or_a_url() {
    let app = app();
    let echo = |status: u16| {
        move |_: &str| Answer {
            status,
            headers: vec![("x-echo".to_owned(), "u4l".to_owned())],
            body: "u4l".to_owned(),
        }
    };
    let mut statuses = Vec::new();
    for status in [401, 403, 404, 500, 200] {
        let server = Server::start(echo(status)).await;
        statuses.push(check(app.handle(), &server.source()).await);
    }
    let broken_manifest = {
        let base = Arc::new(Mutex::new(String::new()));
        let routed = Arc::clone(&base);
        let server = Server::start(move |path| {
            let base = routed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            match path {
                RELEASE_PATH => answer(
                    200,
                    &release("v0.2.0", Some(&format!("{base}{MANIFEST_PATH}?u4l"))),
                ),
                _ => echo(500)(path),
            }
        })
        .await;
        *base.lock().unwrap() = server.base();
        server
    };
    statuses.push(check(app.handle(), &broken_manifest.source()).await);
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let refused = ReleaseSource::new(format!("http://{addr}/u4l").parse().unwrap(), REPO);
    statuses.push(check(app.handle(), &refused).await);

    for status in &statuses {
        let text = serde_json::to_string(status).unwrap();
        assert!(!text.contains("u4l"), "{text}");
    }
    assert!(
        statuses
            .iter()
            .filter(|status| matches!(status, UpdateStatus::Unreachable { .. }))
            .count()
            >= 4,
        "{statuses:?}"
    );
}

/// A server that takes every connection and never answers.
async fn silent() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    });
    format!("http://{addr}")
}

/// An API whose release (newer than the app) names `latest.json` at `manifest_at`, which names
/// the build at `bundle`; with `None`, each on the API itself, the build one that is no build
/// (its signature fails).
async fn api_with_bundle(manifest_at: Option<String>, bundle: Option<String>) -> Server {
    let base = Arc::new(Mutex::new(String::new()));
    let routed = Arc::clone(&base);
    let server = Server::start(move |path| {
        let base = routed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let manifest_url = manifest_at
            .clone()
            .unwrap_or_else(|| format!("{base}{MANIFEST_PATH}"));
        let bundle_url = bundle
            .clone()
            .unwrap_or_else(|| format!("{base}{BUNDLE_PATH}"));
        match path {
            RELEASE_PATH => answer(200, &release("v0.2.0", Some(&manifest_url))),
            MANIFEST_PATH => answer(200, &manifest("0.2.0", &bundle_url)),
            BUNDLE_PATH => Answer {
                status: 200,
                headers: vec![(
                    "content-type".to_owned(),
                    "application/octet-stream".to_owned(),
                )],
                body: "not a build".to_owned(),
            },
            _ => answer(404, &json!({})),
        }
    })
    .await;
    *base.lock().unwrap_or_else(PoisonError::into_inner) = server.base();
    server
}

fn short(source: ReleaseSource) -> ReleaseSource {
    source.with_timeouts(Duration::from_millis(300), Duration::from_millis(300))
}

/// Review item 4: a release read that never answers ends at its bound.
#[tokio::test(flavor = "multi_thread")]
async fn a_release_read_that_never_answers_is_unreachable_at_its_bound() {
    let app = app();
    let source = short(ReleaseSource::new(silent().await.parse().unwrap(), REPO));

    let status = check(app.handle(), &source).await;

    assert_eq!(
        status,
        UpdateStatus::Unreachable {
            reason: "no answer within 300 ms".to_owned()
        }
    );
}

/// The plugin's `latest.json` read ends at the same bound.
#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_that_never_answers_is_unreachable_at_its_bound() {
    let app = app();
    let manifest_at = format!("{}/latest.json", silent().await);
    let api = api_with_bundle(Some(manifest_at), None).await;

    let status = check(app.handle(), &short(api.source())).await;

    assert_eq!(
        status,
        UpdateStatus::Unreachable {
            reason: "no answer within 300 ms".to_owned()
        }
    );
}

/// An engine that records what an install asks of it.
#[derive(Default)]
struct Engine(Mutex<Vec<&'static str>>);

impl Engine {
    fn asked(&self) -> Vec<&'static str> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl EngineControl for Engine {
    fn send(&self, _request: Request) -> Result<(), SendError> {
        Ok(())
    }
    fn restart(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("restart");
    }
    fn shutdown(&self, _timeout: Duration) -> BoxFuture<'_, ()> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("stop");
        Box::pin(async {})
    }
}

/// An install step these tests must never reach.
struct Unreached;

impl Installing for Unreached {
    fn install(&self) -> Result<(), String> {
        Err("reached the install".to_owned())
    }
    fn restart(&self) {}
}

/// Review item 8: an install reads the release again; with nothing newer it stops nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_checks_again_and_with_nothing_newer_leaves_the_engine_running() {
    let app = app();
    let server = github("v0.1.0", "0.1.0").await;
    let engine = Engine::default();

    let refused = download_and_install(app.handle(), &server.source(), &engine, |_, _| {
        Arc::new(Unreached)
    })
    .await;

    assert_eq!(refused, Err("v0.1.0 is the latest release".to_owned()));
    assert_eq!(server.seen().len(), 1);
    assert!(engine.asked().is_empty(), "{:?}", engine.asked());
}

/// The download and its signature come before the engine stops: a build that fails them
/// leaves the engine running.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_that_fails_its_signature_leaves_the_engine_running() {
    let app = app();
    let api = api_with_bundle(None, None).await;
    let engine = Engine::default();

    let refused = download_and_install(app.handle(), &api.source(), &engine, |_, _| {
        Arc::new(Unreached)
    })
    .await;

    assert_eq!(
        refused,
        Err("the download failed: the build's signature does not match this app's key".to_owned())
    );
    assert!(api.seen().iter().any(|seen| seen.path == BUNDLE_PATH));
    assert!(engine.asked().is_empty(), "{:?}", engine.asked());
}

/// Review item 4: a download that never answers ends at its bound, the engine untouched.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_that_never_answers_ends_at_its_bound_and_leaves_the_engine_running() {
    let app = app();
    let bundle = format!("{}/bundle", silent().await);
    let api = api_with_bundle(None, Some(bundle)).await;
    let engine = Engine::default();
    let source = api
        .source()
        .with_timeouts(Duration::from_secs(5), Duration::from_millis(300));

    let refused =
        download_and_install(app.handle(), &source, &engine, |_, _| Arc::new(Unreached)).await;

    assert_eq!(
        refused,
        Err("the download failed: no answer within 300 ms".to_owned())
    );
    assert!(engine.asked().is_empty(), "{:?}", engine.asked());
}

/// D18: a token an older build kept is deleted at the first start, both forms: the `0600` file
/// (and a temp file a write left) in the app data folder, and the OS store's entry, here the
/// store's own test double (`keyring_core::mock`), never the machine's store. A second start asks
/// the store nothing.
#[test]
fn a_kept_token_is_deleted_once_at_start() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(TOKEN_FILE), "t0k").unwrap();
    std::fs::write(dir.path().join(TOKEN_TMP), "t0").unwrap();
    let store = keyring_core::mock::Store::new().unwrap();
    let entry = store.build("jarvis", "update-token", None).unwrap();
    entry.set_password("t0k").unwrap();
    let asked = std::cell::Cell::new(0);

    let first = forget_once(dir.path(), || {
        asked.set(asked.get() + 1);
        entry.delete_credential()
    });

    assert_eq!(
        first,
        Forgotten {
            ran: true,
            file: true,
            keychain: true
        }
    );
    assert!(!dir.path().join(TOKEN_FILE).exists());
    assert!(!dir.path().join(TOKEN_TMP).exists());
    assert!(matches!(
        entry.get_password(),
        Err(keyring_core::Error::NoEntry)
    ));
    assert!(dir.path().join(FORGOTTEN_MARKER).exists());

    let second = forget_once(dir.path(), || {
        asked.set(asked.get() + 1);
        entry.delete_credential()
    });

    assert_eq!(second, Forgotten::default());
    assert_eq!(asked.get(), 1);
}

/// No token kept, or no OS store on the machine (a Linux with no Secret Service): the delete
/// finds nothing, fails nothing, and is still done once.
#[test]
fn no_kept_token_is_no_error_and_is_done_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = keyring_core::mock::Store::new().unwrap();
    let entry = store.build("jarvis", "update-token", None).unwrap();

    let found = forget_once(dir.path(), || entry.delete_credential());
    assert_eq!(
        found,
        Forgotten {
            ran: true,
            file: false,
            keychain: false
        }
    );
    let no_store = forget_once(tempfile::tempdir().unwrap().path(), || {
        Err(keyring_core::Error::NoDefaultStore)
    });
    assert!(no_store.ran && !no_store.keychain);
    assert!(dir.path().join(FORGOTTEN_MARKER).exists());
}
