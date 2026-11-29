//! Finding and installing a release (phase 4 spec, "The updater"; plan Task 4).
//!
//! The finder reads `GET {api}/repos/{repo}/releases/latest` itself, so a `404` (no release), a
//! rate limit and a refused connection each read as their own [`UpdateStatus`]: the updater
//! plugin's `check` turns every non-2xx answer into one `ReleaseNotFound`. Only when the latest
//! tag is newer does the plugin read the release's `latest.json` asset, by its API URL with
//! `Accept: application/octet-stream`; the manifest's platform `url`s are API asset URLs too,
//! which GitHub answers with a `302` to a storage host.
//!
//! The repository is public (D18, P5-R7): no read sends a token, and the shell keeps none. A
//! token an older build kept is deleted once at start (`kept_token.rs`). No error text is built
//! from a request's own `Display` (it holds the URL, after a redirect a signed storage URL); each
//! failure is a fixed sentence.
//!
//! An install never runs on its own: the user's click runs [`install`], which checks again,
//! downloads and verifies, then stops the engine and waits for its exit (its data-folder lock
//! must be free for the new app's engine), installs, and restarts ([`install_sequence`]).

pub mod kept_token;
pub mod slug;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jarvis_engine::domain::Timestamp;
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt as _};
use url::Url;

use crate::engine::EngineControl;

/// The repository releases come from, `owner/name`: `build.rs` sets it from the build's
/// `JARVIS_UPDATE_REPO`, else `GITHUB_REPOSITORY`, else the `origin` remote, so it is written in
/// no committed file.
pub const UPDATE_REPO: &str = env!("JARVIS_UPDATE_REPO");

/// GitHub's REST API.
pub const GITHUB_API: &str = "https://api.github.com";

/// The variable that points a debug build's finder at another API (a test's server). A release
/// build ignores it: what it installs comes from GitHub only.
pub const API_ENV: &str = "JARVIS_UPDATE_API";

/// The release asset the updater reads.
pub const MANIFEST_ASSET: &str = "latest.json";

/// How long one request may take before it reads as unreachable.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a build's download may take (a bundle is tens of MB).
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_mins(10);

/// How long the engine gets to exit before an install kills it: the quit's grace.
pub const ENGINE_STOP_GRACE: Duration = crate::window::QUIT_GRACE;

/// A limit with no reset and no `retry-after`: GitHub's first wait (the engine's 60 s).
const LIMIT_WAIT: Duration = Duration::from_secs(60);

/// The User-Agent GitHub requires: the app's name and version, nothing of the user.
const USER_AGENT: &str = concat!("jarvis-shell/", env!("CARGO_PKG_VERSION"));

/// What the finder found, as Settings' About shows it (camelCase JSON, tagged by `state`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum UpdateStatus {
    /// The latest release is not newer than this app.
    UpToDate {
        /// This app's version.
        current: String,
    },
    /// A newer release with a build for this machine.
    Available {
        /// This app's version.
        current: String,
        /// The release's version.
        version: String,
        /// Its notes, when `latest.json` has any.
        notes: Option<String>,
    },
    /// A newer release with no build for this machine (or no `latest.json`).
    NoBuild {
        /// The release's version.
        version: String,
    },
    /// GitHub did not answer, or answered what cannot be read.
    Unreachable {
        /// Why, a fixed sentence.
        reason: String,
    },
    /// GitHub's rate limit holds until `until` (RFC 3339, UTC).
    RateLimited {
        /// When to try again.
        until: String,
    },
}

/// What a release reply lacks.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// No asset named `latest.json`.
    #[error("the release has no latest.json")]
    NoManifest,
    /// The asset's API `url` is missing or not a URL.
    #[error("the release's latest.json has no API url")]
    BadAssetUrl,
}

/// Where releases are read: the API base and the repository.
#[derive(Debug, Clone)]
pub struct ReleaseSource {
    api: Url,
    repo: String,
    request_timeout: Duration,
    download_timeout: Duration,
}

impl ReleaseSource {
    /// `repo` (`owner/name`) on the API at `api`.
    #[must_use]
    pub fn new(api: Url, repo: impl Into<String>) -> Self {
        Self {
            api,
            repo: repo.into(),
            request_timeout: REQUEST_TIMEOUT,
            download_timeout: DOWNLOAD_TIMEOUT,
        }
    }

    /// The same source with other bounds: one request's, and a build's download's.
    #[must_use]
    pub fn with_timeouts(mut self, request: Duration, download: Duration) -> Self {
        self.request_timeout = request;
        self.download_timeout = download;
        self
    }

    /// The build's repository on GitHub's API; on a debug build, [`API_ENV`] when it is set.
    ///
    /// # Errors
    ///
    /// A fixed sentence when the base does not parse.
    pub fn of_build() -> Result<Self, String> {
        let api = if cfg!(debug_assertions) {
            std::env::var(API_ENV).unwrap_or_else(|_| GITHUB_API.to_owned())
        } else {
            GITHUB_API.to_owned()
        };
        let api = Url::parse(&api).map_err(|_| format!("{API_ENV} is not a URL"))?;
        Ok(Self::new(api, UPDATE_REPO))
    }

    fn latest_url(&self) -> Option<Url> {
        let base = self.api.as_str().trim_end_matches('/');
        Url::parse(&format!("{base}/repos/{}/releases/latest", self.repo)).ok()
    }
}

/// The API `url` of the asset named `latest.json` in a `GET /repos/{o}/{r}/releases/latest`
/// reply.
///
/// # Errors
///
/// [`UpdateError::NoManifest`] when no asset has that name; [`UpdateError::BadAssetUrl`] when
/// its `url` is missing or not a URL.
pub fn latest_manifest_url(release_json: &serde_json::Value) -> Result<Url, UpdateError> {
    let asset = release_json["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|asset| asset["name"].as_str() == Some(MANIFEST_ASSET))
        .ok_or(UpdateError::NoManifest)?;
    asset["url"]
        .as_str()
        .and_then(|url| Url::parse(url).ok())
        .ok_or(UpdateError::BadAssetUrl)
}

/// What a non-2xx reply to the release read means; `None` for a 2xx. `now_ms` is the epoch
/// milliseconds a `retry-after` counts from. The rule is the engine's (`Classified::of`): a
/// `429`, or a `403` with `retry-after`, is a secondary limit; a `403` with
/// `x-ratelimit-remaining: 0` the primary one.
#[must_use]
pub fn status_of_reply(
    status: StatusCode,
    headers: &HeaderMap,
    now_ms: i64,
) -> Option<UpdateStatus> {
    if status.is_success() {
        return None;
    }
    let number =
        |name: &str| -> Option<i64> { headers.get(name)?.to_str().ok()?.trim().parse().ok() };
    let reset_ms = number("x-ratelimit-reset").map(|reset| reset.saturating_mul(1000));
    let retry_ms =
        number("retry-after").map(|seconds| now_ms.saturating_add(seconds.saturating_mul(1000)));
    let limited = match status.as_u16() {
        429 => true,
        403 => retry_ms.is_some() || number("x-ratelimit-remaining") == Some(0),
        _ => false,
    };
    if limited {
        let fallback =
            now_ms.saturating_add(i64::try_from(LIMIT_WAIT.as_millis()).unwrap_or(60_000));
        let until = retry_ms
            .or(reset_ms)
            .filter(|at| *at > now_ms)
            .unwrap_or(fallback);
        return Some(UpdateStatus::RateLimited {
            until: Timestamp::from_epoch_millis(until).as_str().to_owned(),
        });
    }
    Some(match status.as_u16() {
        404 => unreachable("GitHub found no release"),
        code => unreachable(&format!("GitHub answered {code}")),
    })
}

fn unreachable(reason: &str) -> UpdateStatus {
    UpdateStatus::Unreachable {
        reason: reason.to_owned(),
    }
}

/// A wait in the unit that reads best: `300 ms`, `20 s`, `10 min`.
#[must_use]
pub fn duration_text(wait: Duration) -> String {
    let secs = wait.as_secs();
    if secs == 0 {
        format!("{} ms", wait.as_millis())
    } else if secs >= 60 && secs.is_multiple_of(60) {
        format!("{} min", secs / 60)
    } else {
        format!("{secs} s")
    }
}

/// A failed request as a fixed sentence: never the error's `Display`, which holds the URL.
/// `bound` is the timeout the request ran under.
fn request_reason(error: &reqwest::Error, bound: Duration) -> String {
    if error.is_timeout() {
        format!("no answer within {}", duration_text(bound))
    } else if error.is_connect() {
        "no connection".to_owned()
    } else if error.is_redirect() {
        "too many redirects".to_owned()
    } else if error.is_decode() || error.is_body() {
        "the answer was cut off".to_owned()
    } else {
        "the request failed".to_owned()
    }
}

/// The updater plugin's error as a fixed sentence.
fn plugin_reason(error: &tauri_plugin_updater::Error, bound: Duration) -> String {
    use tauri_plugin_updater::Error;
    match error {
        Error::ReleaseNotFound => "the release's latest.json did not answer".to_owned(),
        Error::Serialization(_) => "the release's latest.json does not read".to_owned(),
        Error::Reqwest(error) => request_reason(error, bound),
        Error::Network(_) => "the download was refused".to_owned(),
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => {
            "the build's signature does not match this app's key".to_owned()
        }
        Error::Io(error) => format!("could not write the update ({})", error.kind()),
        Error::UnsupportedArch | Error::UnsupportedOs => {
            "this machine is not one the updater serves".to_owned()
        }
        Error::InsecureTransportProtocol => "the release names a URL that is not https".to_owned(),
        _ => "the updater failed".to_owned(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|now| i64::try_from(now.as_millis()).ok())
        .unwrap_or(0)
}

/// What [`find`] found: an update to install, or what to tell.
pub enum Finding {
    /// A newer release with a build for this machine, its headers set.
    Ready(Box<Update>),
    /// Anything else, as About shows it.
    Told(UpdateStatus),
}

/// Checks for an update, as About shows the answer.
pub async fn check<R: Runtime>(app: &AppHandle<R>, source: &ReleaseSource) -> UpdateStatus {
    match find(app, source).await {
        Finding::Ready(update) => UpdateStatus::Available {
            current: update.current_version.clone(),
            version: update.version.clone(),
            notes: update.body.clone(),
        },
        Finding::Told(status) => status,
    }
}

/// Reads the latest release and, when it is newer, its `latest.json` through the plugin.
pub async fn find<R: Runtime>(app: &AppHandle<R>, source: &ReleaseSource) -> Finding {
    match find_inner(app, source).await {
        Ok(update) => Finding::Ready(update),
        Err(status) => Finding::Told(status),
    }
}

async fn find_inner<R: Runtime>(
    app: &AppHandle<R>,
    source: &ReleaseSource,
) -> Result<Box<Update>, UpdateStatus> {
    // reqwest is built without a default TLS provider (as the engine's client): name `ring`.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let latest = source
        .latest_url()
        .ok_or_else(|| unreachable("the repository's API URL does not parse"))?;
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(source.request_timeout)
        .build()
        .map_err(|_| unreachable("could not set up the HTTP client"))?;
    let reply = client
        .get(latest)
        .header(ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|error| unreachable(&request_reason(&error, source.request_timeout)))?;
    if let Some(status) = status_of_reply(reply.status(), reply.headers(), now_ms()) {
        return Err(status);
    }
    let release: serde_json::Value = reply
        .json()
        .await
        .map_err(|_| unreachable("GitHub's release answer does not read"))?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|_| unreachable("the latest release's tag is not a version"))?;
    let current = app.package_info().version.clone();
    if version <= current {
        return Err(UpdateStatus::UpToDate {
            current: current.to_string(),
        });
    }
    let no_build = || UpdateStatus::NoBuild {
        version: version.to_string(),
    };
    let manifest = latest_manifest_url(&release).map_err(|_| no_build())?;

    // A 403 or 429 on this read stays `unreachable`: the plugin answers every non-2xx with one
    // `ReleaseNotFound`, so a limit here cannot be told from any other refusal.
    let tell = |error: tauri_plugin_updater::Error| {
        unreachable(&plugin_reason(&error, source.request_timeout))
    };
    let checked = app
        .updater_builder()
        .endpoints(vec![manifest])
        .map_err(tell)?
        .header(ACCEPT, HeaderValue::from_static("application/octet-stream"))
        .map_err(tell)?
        .timeout(source.request_timeout)
        .build()
        .map_err(tell)?
        .check()
        .await;
    match checked {
        Ok(Some(update)) => Ok(Box::new(update)),
        Ok(None) => Err(UpdateStatus::UpToDate {
            current: current.to_string(),
        }),
        Err(
            tauri_plugin_updater::Error::TargetNotFound(_)
            | tauri_plugin_updater::Error::TargetsNotFound(_),
        ) => Err(no_build()),
        Err(error) => Err(tell(error)),
    }
}

/// The updater's state the shell manages: whether an install runs.
#[derive(Debug, Default)]
pub struct Updates {
    installing: AtomicBool,
}

/// Held while an install runs; a second click meanwhile is refused.
pub struct InstallGuard<'a>(&'a AtomicBool);

impl Drop for InstallGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Updates {
    /// Whether an install runs: the engine is not to be started meanwhile.
    #[must_use]
    pub fn installing(&self) -> bool {
        self.installing.load(Ordering::Acquire)
    }

    /// The install's guard, `None` while another install runs.
    pub fn begin_install(&self) -> Option<InstallGuard<'_>> {
        self.installing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then_some(InstallGuard(&self.installing))
    }
}

/// The two steps of an install that come after the engine is stopped.
pub trait Installing: Send + Sync + 'static {
    /// Puts the downloaded, verified build in place. On Windows the installer takes over and
    /// this process exits inside it.
    ///
    /// # Errors
    ///
    /// Why it was not installed, a fixed sentence.
    fn install(&self) -> Result<(), String>;
    /// Starts the new app in place of this one.
    fn restart(&self);
}

/// Stops the engine and waits for its exit (or kills it after [`ENGINE_STOP_GRACE`]), then
/// installs (on a blocking thread: it writes the app's files), then stops the engine once more
/// (a stopped one answers at once; one started meanwhile is stopped) and restarts: the old
/// engine's data-folder lock is free before the new app's engine starts (Review Focus 3). An
/// install that fails starts the engine again and says why.
///
/// # Errors
///
/// The install's reason.
pub async fn install_sequence(
    engine: &dyn EngineControl,
    installing: Arc<dyn Installing>,
) -> Result<(), String> {
    engine.shutdown(ENGINE_STOP_GRACE).await;
    let step = Arc::clone(&installing);
    let installed = tauri::async_runtime::spawn_blocking(move || step.install())
        .await
        .unwrap_or_else(|_| Err("the install stopped".to_owned()));
    if let Err(reason) = installed {
        engine.restart();
        return Err(reason);
    }
    engine.shutdown(ENGINE_STOP_GRACE).await;
    installing.restart();
    Ok(())
}

/// Why a check found nothing to install, for `update_install`'s refusal.
#[must_use]
pub fn nothing_to_install(status: &UpdateStatus) -> String {
    match status {
        UpdateStatus::UpToDate { current } => format!("v{current} is the latest release"),
        UpdateStatus::Available { version, .. } => format!("v{version} is not ready to install"),
        UpdateStatus::NoBuild { version } => format!("v{version} has no build for this machine"),
        UpdateStatus::Unreachable { reason } => format!("cannot reach GitHub: {reason}"),
        UpdateStatus::RateLimited { until } => format!("GitHub's rate limit holds until {until}"),
    }
}

/// The plugin's install of a downloaded build, then the app's restart.
struct PluginInstall<R: Runtime> {
    app: AppHandle<R>,
    update: Box<Update>,
    bytes: Vec<u8>,
    on_restart: Box<dyn Fn() + Send + Sync>,
}

impl<R: Runtime> Installing for PluginInstall<R> {
    fn install(&self) -> Result<(), String> {
        self.update.install(&self.bytes).map_err(|error| {
            format!(
                "the install failed: {}",
                plugin_reason(&error, DOWNLOAD_TIMEOUT)
            )
        })
    }

    fn restart(&self) {
        (self.on_restart)();
        self.app.request_restart();
    }
}

/// The user's install: check again, download and verify, then [`install_sequence`]. A failure
/// before the engine stops leaves everything running and says why. `on_restart` runs just before
/// the restart is requested (the shell lets its quit gate through, the engine being stopped).
///
/// # Errors
///
/// Why nothing was installed, a fixed sentence.
pub async fn install<R: Runtime>(
    app: &AppHandle<R>,
    source: &ReleaseSource,
    engine: &dyn EngineControl,
    on_restart: Box<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager as _;
        if app.env().appimage.is_none() {
            return Err(
                "this copy is not the AppImage, which is the one the updater replaces: \
                 install the new version by hand"
                    .to_owned(),
            );
        }
    }
    download_and_install(app, source, engine, |update, bytes| {
        Arc::new(PluginInstall {
            app: app.clone(),
            update,
            bytes,
            on_restart,
        })
    })
    .await
}

/// [`install`] past its `AppImage` check, its install step made by `installer` from the verified
/// download (the seam the tests take): check again, download and verify, and only then
/// [`install_sequence`]. Nothing before the engine's stop touches the engine.
///
/// # Errors
///
/// Why nothing was installed, a fixed sentence.
pub async fn download_and_install<R: Runtime>(
    app: &AppHandle<R>,
    source: &ReleaseSource,
    engine: &dyn EngineControl,
    installer: impl FnOnce(Box<Update>, Vec<u8>) -> Arc<dyn Installing>,
) -> Result<(), String> {
    let mut update = match find(app, source).await {
        Finding::Ready(update) => update,
        Finding::Told(status) => return Err(nothing_to_install(&status)),
    };
    // The plugin leaves the download with no timeout; a stalled one would hold the install.
    update.timeout = Some(source.download_timeout);
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|error| {
        format!(
            "the download failed: {}",
            plugin_reason(&error, source.download_timeout)
        )
    })?;
    install_sequence(engine, installer(update, bytes)).await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use futures_util::future::BoxFuture;
    use jarvis_engine::domain::Timestamp;
    use jarvis_engine::protocol::Request;
    use reqwest::StatusCode;
    use reqwest::header::{HeaderMap, HeaderValue};
    use serde_json::json;

    use super::{
        Installing, UpdateError, UpdateStatus, duration_text, install_sequence,
        latest_manifest_url, status_of_reply,
    };
    use crate::engine::{EngineControl, SendError};

    #[test]
    fn latest_manifest_url_picks_the_latest_json_asset() {
        let release = json!({
            "tag_name": "v0.2.0",
            "assets": [
                {"name": "Jarvis.app.tar.gz", "url": "https://api.example/assets/1"},
                {"name": "latest.json", "url": "https://api.example/assets/2",
                 "browser_download_url": "https://example/download/latest.json"},
            ]
        });
        assert_eq!(
            latest_manifest_url(&release).unwrap().as_str(),
            "https://api.example/assets/2"
        );
    }

    #[test]
    fn a_release_without_latest_json_has_no_manifest() {
        let release =
            json!({"tag_name": "v0.2.0", "assets": [{"name": "x.sig", "url": "https://a/1"}]});
        assert_eq!(latest_manifest_url(&release), Err(UpdateError::NoManifest));
        let no_url = json!({"assets": [{"name": "latest.json"}]});
        assert_eq!(latest_manifest_url(&no_url), Err(UpdateError::BadAssetUrl));
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn a_403_with_remaining_0_is_the_primary_limit_until_its_reset() {
        let reply = headers(&[
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "1800000000"),
        ]);
        assert_eq!(
            status_of_reply(StatusCode::FORBIDDEN, &reply, 1_700_000_000_000),
            Some(UpdateStatus::RateLimited {
                until: Timestamp::from_epoch_millis(1_800_000_000_000)
                    .as_str()
                    .to_owned()
            })
        );
    }

    #[test]
    fn a_429_or_a_403_with_retry_after_waits_that_long() {
        let now = 1_700_000_000_000;
        let reply = headers(&[("retry-after", "30")]);
        let until = Timestamp::from_epoch_millis(now + 30_000)
            .as_str()
            .to_owned();
        for status in [StatusCode::FORBIDDEN, StatusCode::TOO_MANY_REQUESTS] {
            assert_eq!(
                status_of_reply(status, &reply, now),
                Some(UpdateStatus::RateLimited {
                    until: until.clone()
                })
            );
        }
        let bare = status_of_reply(StatusCode::TOO_MANY_REQUESTS, &HeaderMap::new(), now);
        let minute = Timestamp::from_epoch_millis(now + 60_000)
            .as_str()
            .to_owned();
        assert_eq!(bare, Some(UpdateStatus::RateLimited { until: minute }));
    }

    #[test]
    fn a_403_that_is_no_limit_is_unreachable() {
        let reply = headers(&[
            ("x-ratelimit-remaining", "12"),
            ("x-ratelimit-reset", "1800000000"),
        ]);
        assert_eq!(
            status_of_reply(StatusCode::FORBIDDEN, &reply, 0),
            Some(UpdateStatus::Unreachable {
                reason: "GitHub answered 403".to_owned()
            })
        );
    }

    #[test]
    fn a_404_is_no_release_and_a_2xx_is_no_status() {
        let none = HeaderMap::new();
        assert_eq!(
            status_of_reply(StatusCode::NOT_FOUND, &none, 0),
            Some(UpdateStatus::Unreachable {
                reason: "GitHub found no release".to_owned()
            })
        );
        assert_eq!(status_of_reply(StatusCode::OK, &none, 0), None);
    }

    /// Task 5 reads this shape.
    #[test]
    fn the_status_is_camel_case_json_tagged_by_state() {
        let cases = [
            (
                UpdateStatus::UpToDate {
                    current: "0.2.0".into(),
                },
                json!({"state": "upToDate", "current": "0.2.0"}),
            ),
            (
                UpdateStatus::Available {
                    current: "0.2.0".into(),
                    version: "0.2.1".into(),
                    notes: None,
                },
                json!({"state": "available", "current": "0.2.0", "version": "0.2.1", "notes": null}),
            ),
            (
                UpdateStatus::NoBuild {
                    version: "0.2.1".into(),
                },
                json!({"state": "noBuild", "version": "0.2.1"}),
            ),
            (
                UpdateStatus::Unreachable {
                    reason: "no connection".into(),
                },
                json!({"state": "unreachable", "reason": "no connection"}),
            ),
            (
                UpdateStatus::RateLimited {
                    until: "2027-01-15T08:00:00.000Z".into(),
                },
                json!({"state": "rateLimited", "until": "2027-01-15T08:00:00.000Z"}),
            ),
        ];
        for (status, wire) in cases {
            assert_eq!(serde_json::to_value(&status).unwrap(), wire);
        }
    }

    #[test]
    fn a_wait_reads_in_its_own_unit() {
        assert_eq!(duration_text(Duration::from_secs(20)), "20 s");
        assert_eq!(duration_text(Duration::from_mins(10)), "10 min");
        assert_eq!(duration_text(Duration::from_millis(300)), "300 ms");
    }

    /// Records the order of what an install does.
    #[derive(Default)]
    struct Steps(Mutex<Vec<&'static str>>);

    impl Steps {
        fn push(&self, step: &'static str) {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(step);
        }
        fn taken(&self) -> Vec<&'static str> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }
    }

    /// An engine whose shutdown takes a while to join, as a real exit does.
    struct FakeEngine(Arc<Steps>);

    impl EngineControl for FakeEngine {
        fn send(&self, _request: Request) -> Result<(), SendError> {
            Ok(())
        }
        fn restart(&self) {
            self.0.push("engine restart");
        }
        fn shutdown(&self, _timeout: Duration) -> BoxFuture<'_, ()> {
            self.0.push("stop");
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(50)).await;
                self.0.push("joined");
            })
        }
    }

    struct FakeInstall {
        steps: Arc<Steps>,
        fails: bool,
    }

    impl Installing for FakeInstall {
        fn install(&self) -> Result<(), String> {
            self.steps.push("install");
            if self.fails {
                Err("the install failed".to_owned())
            } else {
                Ok(())
            }
        }
        fn restart(&self) {
            self.steps.push("restart");
        }
    }

    /// The engine is stopped again just before the restart: an engine started meanwhile (by
    /// anything the install guard does not hold) must not meet the new app on its lock.
    #[tokio::test]
    async fn install_stops_and_joins_the_engine_before_it_installs() {
        let steps = Arc::new(Steps::default());
        let engine = FakeEngine(Arc::clone(&steps));
        let installing = Arc::new(FakeInstall {
            steps: Arc::clone(&steps),
            fails: false,
        });
        install_sequence(&engine, installing).await.unwrap();
        assert_eq!(
            steps.taken(),
            ["stop", "joined", "install", "stop", "joined", "restart"]
        );
    }

    #[tokio::test]
    async fn a_failed_install_starts_the_engine_again_and_does_not_restart() {
        let steps = Arc::new(Steps::default());
        let engine = FakeEngine(Arc::clone(&steps));
        let installing = Arc::new(FakeInstall {
            steps: Arc::clone(&steps),
            fails: true,
        });
        let failed = install_sequence(&engine, installing).await;
        assert_eq!(failed, Err("the install failed".to_owned()));
        assert_eq!(
            steps.taken(),
            ["stop", "joined", "install", "engine restart"]
        );
    }
}
