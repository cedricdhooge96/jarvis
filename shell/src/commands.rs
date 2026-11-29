//! The commands the UI invokes. Each one is a thin Tauri wrapper over a function that takes
//! an [`EngineControl`], so the logic is tested without a running app.
//!
//! A refusal is the bare wire `ErrorCode` (`"engine_restarted"`, `"too_large"`, …), never a
//! sentence: the UI's transport turns it into a reply with that code.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_engine::domain::AssetId;
use jarvis_engine::protocol::gate::{Source, admit};
use jarvis_engine::protocol::{ErrorCode, RelayFrame, Request, SHELL_REQ_PREFIX};
use jarvis_engine::store::AssetMeta;
use percent_encoding::percent_decode_str;
use tauri::http::HeaderMap;
use tauri::ipc::{Channel, InvokeBody, Response};
use tauri::{Manager as _, State};

use crate::clipboard::ClipboardError;
use crate::engine::{ChannelSink, EngineControl, SendError, Supervisor};
use crate::notify::NotificationClicks;
use crate::prefs::PrefsStore;
use crate::sign_in::sign_in_address;
use crate::update::{ReleaseSource, UpdateStatus, Updates};
use crate::window::{MAIN_WINDOW, QuitGate};
use crate::window_view::{WindowView, in_view};

/// The largest attachment: the store's own limit.
pub const ASSET_LIMIT: usize = jarvis_engine::store::MAX_ASSET_BYTES;

/// An attachment's media type when the UI names none.
const UNKNOWN_TYPE: &str = "application/octet-stream";

/// Makes `channel` the UI's one channel, replacing any earlier one, and sends it the current
/// status and snapshot.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn engine_subscribe(channel: Channel<RelayFrame>, sink: State<'_, Arc<ChannelSink>>) {
    sink.replace(channel);
}

/// Makes `channel` the HUD's one channel for notification clicks, replacing any earlier one: each
/// click on a notification sends its Question's id there, and a click that came before this
/// subscribe is sent now, once ([`NotificationClicks`]). Its own channel, never the engine's
/// `Channel<RelayFrame>` (a generated type), and no Tauri event (the capability file grants
/// none, on purpose). Allowed to the window as every app command is: `build.rs` sets no
/// `AppManifest::commands`.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn notification_clicks_subscribe(
    channel: Channel<String>,
    clicks: State<'_, NotificationClicks>,
) {
    clicks.subscribe(channel);
}

/// Makes `channel` the HUD's one channel for the window's word (Ruling R26): whether the main
/// window is in view (`true`) or hidden or minimised (`false`), sent now and at each change
/// ([`WindowView`]). Its own channel and no Tauri event, as `notification_clicks_subscribe`.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn window_view_subscribe(
    app: tauri::AppHandle,
    channel: Channel<bool>,
    view: State<'_, WindowView>,
) {
    let shown = app.get_webview_window(MAIN_WINDOW).is_none_or(|window| {
        in_view(
            window.is_visible().unwrap_or(true),
            window.is_minimized().unwrap_or(false),
        )
    });
    view.subscribe(channel, shown);
}

/// Whether a new Question raises an OS notification: the user's choice the shell keeps in
/// `prefs.json` (Ruling I-2). On until the user turns it off.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
#[must_use]
pub fn notifications_get(prefs: State<'_, PrefsStore>) -> bool {
    prefs.notifications()
}

/// Turns OS notifications on or off, kept in `prefs.json` before it takes effect. On the async
/// runtime: a sync command runs on the main thread (`tauri-macros` 2.7.4, the `async` option's
/// docs), and this one creates, syncs and renames a file.
///
/// # Errors
///
/// As [`set_notifications`].
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn notifications_set(on: bool, prefs: State<'_, PrefsStore>) -> Result<(), String> {
    set_notifications(&prefs, on)
}

/// [`notifications_set`]'s logic.
///
/// # Errors
///
/// `"io"` when the file cannot be written; the choice is then unchanged.
pub fn set_notifications(prefs: &PrefsStore, on: bool) -> Result<(), String> {
    prefs.set_notifications(on).map_err(|error| {
        log::warn!("could not keep the notifications choice: {error}");
        wire(ErrorCode::Io)
    })
}

/// Forwards one request to the engine. Its reply arrives on the channel. Async, so the
/// request's JSON is handled off the main thread (Ruling 34).
///
/// # Errors
///
/// `"invalid"` when it is not a request, or the gate refuses it for the HUD
/// ([`jarvis_engine::protocol::gate::admit`]); `"too_large"` over
/// [`jarvis_engine::protocol::SEND_LIMIT`]; `"engine_restarted"` when no engine can take it.
#[tauri::command]
pub async fn engine_send(
    request: serde_json::Value,
    engine: State<'_, Arc<Supervisor>>,
) -> Result<(), String> {
    send_json(&**engine, request)
}

/// Restarts the engine, with the exit count reset. Its progress arrives as engine statuses.
///
/// # Errors
///
/// As [`restart_engine`].
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn engine_restart(
    engine: State<'_, Arc<Supervisor>>,
    updates: State<'_, Updates>,
) -> Result<(), String> {
    restart_engine(&**engine, &updates)
}

/// [`engine_restart`]'s logic.
///
/// # Errors
///
/// A sentence while an update installs.
pub fn restart_engine(engine: &dyn EngineControl, updates: &Updates) -> Result<(), String> {
    // An engine started mid-install would hold the data-folder lock the new app's engine needs.
    if updates.installing() {
        return Err("an update is installing; the app restarts when it is done".to_owned());
    }
    engine.restart();
    Ok(())
}

/// Quits the app as the tray's Quit does: the engine stops first ([`crate::window::quit`]).
/// Settings' Quit, for the desktop (Ruling RB-24): under WSL Close minimises and there may be
/// no tray, so without it the app could only be killed. Allowed to the window as every app
/// command is: `build.rs` sets no `AppManifest::commands`.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn app_quit(app: tauri::AppHandle) {
    crate::window::quit(&app);
}

/// Where the desktop keeps its data and its log, as Settings' About shows them (spec S7): the
/// shell's facts, so a remote tab has none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    /// The app data folder, which the engine runs in (`--data-dir`).
    pub data_dir: PathBuf,
    /// The file the log plugin writes, the engine's stderr included.
    pub log_path: PathBuf,
}

/// The data folder and the log file ([`About`]). Allowed to the window as every app command is:
/// `build.rs` sets no `AppManifest::commands`.
///
/// # Errors
///
/// `"io"` when Tauri cannot resolve either folder.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn app_about(app: tauri::AppHandle) -> Result<About, String> {
    about(&app)
}

/// [`app_about`]'s logic, from Tauri's own resolvers: `app_data_dir`, and the log plugin's
/// default target, `app_log_dir()` joined with the package name, its extension set to `log`
/// (`tauri-plugin-log`'s `TargetKind::LogDir { file_name: None }`). `with_extension`, not
/// `format!("{name}.log")`: the plugin's `RotatingFile::new` (2.10.1, `lib.rs:204`) writes
/// `dir.join(name).with_extension("log")`, so a dotted name loses its last part there too, and
/// About names the file the plugin writes.
///
/// # Errors
///
/// As [`app_about`].
pub fn about<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<About, String> {
    let resolve = |folder: tauri::Result<PathBuf>| {
        folder.map_err(|error| {
            log::warn!("About cannot resolve a folder: {error}");
            wire(ErrorCode::Io)
        })
    };
    let path = app.path();
    Ok(About {
        data_dir: resolve(path.app_data_dir())?,
        log_path: resolve(path.app_log_dir())?
            .join(&app.package_info().name)
            .with_extension("log"),
    })
}

/// Plays the tray's "Play a sequence" ([`crate::tray::sequence`]), the e2e seam: `WebDriver` cannot
/// click a tray. Each step waits `JARVIS_SEQUENCE_STEP_MS` when set, else the tray's 2.5 s. It
/// returns once the seed landed; the steps play on. Debug builds only: a release build has
/// neither this command nor its handler entry.
///
/// # Errors
///
/// Why it did not play, as a sentence: a sequence plays already, no snapshot yet, a real Run,
/// or the engine refused the seed.
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn dev_play_sequence(
    engine: State<'_, Arc<Supervisor>>,
    sink: State<'_, Arc<ChannelSink>>,
) -> Result<(), String> {
    use crate::tray::sequence::{STEP_ENV, begin, step_of};
    let step = step_of(std::env::var(STEP_ENV).ok().as_deref());
    begin(Arc::clone(&*engine) as _, Arc::clone(&*sink), step)
        .await
        .map_err(|error| error.to_string())
}

/// Stores an attachment: the raw file as the body, its metadata in the headers `x-req`,
/// `x-asset-id`, `x-asset-name` (percent-encoded UTF-8) and `x-asset-type`. The reply
/// arrives on the channel under `x-req`. Async, so the base64 of up to 20 MiB is encoded
/// off the main thread (Ruling 34).
///
/// # Errors
///
/// `"too_large"` over 20 MiB, `"invalid"` for a missing header or a JSON body, and
/// `"engine_restarted"` when no engine can take it.
#[tauri::command]
pub async fn asset_put(
    request: tauri::ipc::Request<'_>,
    engine: State<'_, Arc<Supervisor>>,
) -> Result<(), String> {
    let request = asset_put_request(request.body(), request.headers())?;
    send_request(&**engine, request)
}

/// Reads an attachment and answers with its bare bytes.
///
/// # Errors
///
/// The engine's error code (`"not_found"`, …), or `"engine_restarted"`.
#[tauri::command]
pub async fn asset_get(
    id: String,
    engine: State<'_, Arc<Supervisor>>,
    sink: State<'_, Arc<ChannelSink>>,
) -> Result<Response, String> {
    get_asset(&**engine, &sink, id).await.map(Response::new)
}

/// The clipboard's picture as PNG bytes, bare as [`asset_get`]'s, or an empty answer when the
/// clipboard holds none (a PNG is never empty): the HUD asks for it on a paste that carries
/// nothing, which is how `WebKitGTK` hands the page a picture ([`crate::clipboard`]). Linux only;
/// on macOS and Windows it answers none without touching the clipboard. Allowed to the window as
/// every app command is: `build.rs` sets no `AppManifest::commands`. Async: the read waits for the
/// main thread, which a sync command would run on.
///
/// # Errors
///
/// `"too_large"` when the PNG is over 20 MiB; `"io"` when it does not encode or the clipboard
/// does not answer.
#[tauri::command]
pub async fn clipboard_image(app: tauri::AppHandle) -> Result<Response, String> {
    crate::clipboard::read(&app)
        .await
        .map(|png| Response::new(png.unwrap_or_default()))
        .map_err(|error| clipboard_refusal(&error))
}

/// A clipboard read that failed, as its wire code; the reason goes to the log, never the bytes.
fn clipboard_refusal(error: &ClipboardError) -> String {
    log::warn!("the clipboard's image was not handed over: {error}");
    wire(match error {
        ClipboardError::TooLarge { .. } => ErrorCode::TooLarge,
        ClipboardError::Encode(_) | ClipboardError::Unanswered(_) => ErrorCode::Io,
    })
}

/// [`engine_send`]'s logic: the request is parsed and put to the engine's gate as the HUD's
/// ([`Source::Hud`]), which keeps the shell's own `hello` and `shell-` ids and the gateway's
/// marks out; a refused request never reaches the engine.
///
/// # Errors
///
/// As [`engine_send`]: the refusal's code.
pub fn send_json(engine: &dyn EngineControl, request: serde_json::Value) -> Result<(), String> {
    let request: Request = serde_json::from_value(request).map_err(|error| {
        log::warn!("the UI sent a request the engine does not know: {error}");
        wire(ErrorCode::Invalid)
    })?;
    send_request(engine, admitted(request)?)
}

/// `request` once the engine's gate admits it as the HUD's ([`Source::Hud`]). Every request
/// whose `req` the UI chose passes here: [`send_json`]'s and [`asset_put_request`]'s. The
/// shell's own frames (`hello`, its `shell-` ids) do not.
///
/// # Errors
///
/// The refusal's wire code (`"invalid"`, `"too_large"`).
fn admitted(request: Request) -> Result<Request, String> {
    admit(&request, Source::Hud).map_err(|refusal| {
        log::warn!("the UI's request was refused: {refusal}");
        wire(refusal.code)
    })?;
    Ok(request)
}

/// Forwards `request`.
///
/// # Errors
///
/// `"engine_restarted"` when no engine can take it.
pub fn send_request(engine: &dyn EngineControl, request: Request) -> Result<(), String> {
    engine.send(request).map_err(refusal)
}

/// [`asset_put`]'s `asset.put` request, built from the invoke's body and headers and admitted
/// by the engine's gate as the HUD's, since the UI chose its `x-req`. The size is checked
/// first, so a file over the limit is neither encoded nor forwarded.
///
/// # Errors
///
/// As [`asset_put`], but for `"engine_restarted"`; `"invalid"` too for a `req` the gate
/// refuses (a `shell-` or `web<n>-` id).
pub fn asset_put_request(body: &InvokeBody, headers: &HeaderMap) -> Result<Request, String> {
    let InvokeBody::Raw(bytes) = body else {
        return Err(invalid("the asset_put body is not raw bytes"));
    };
    if bytes.len() > ASSET_LIMIT {
        return Err(wire(ErrorCode::TooLarge));
    }
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| invalid(&format!("asset_put has no readable `{name}` header")))
    };
    let req = header("x-req")?.to_owned();
    let id = AssetId::new(header("x-asset-id")?).map_err(|error| invalid(&error.to_string()))?;
    let name = percent_decode_str(header("x-asset-name")?)
        .decode_utf8()
        .map_err(|error| invalid(&format!("the asset name is not UTF-8: {error}")))?
        .into_owned();
    // Not `content-type`: Tauri's IPC script sets that to `application/octet-stream` for a
    // raw body, over the UI's value (Ruling 33).
    let content_type = headers
        .get("x-asset-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or(UNKNOWN_TYPE)
        .to_owned();
    admitted(Request::AssetPut {
        req,
        asset: AssetMeta {
            id,
            name,
            content_type,
        },
        base64: STANDARD.encode(bytes),
    })
}

/// [`asset_get`]'s logic: it sends `asset.get` under a `req` of the shell's own, takes the
/// reply off the relay, and decodes its base64.
///
/// # Errors
///
/// As [`asset_get`]; `"protocol"` when the reply holds no base64.
pub async fn get_asset(
    engine: &dyn EngineControl,
    replies: &ChannelSink,
    id: String,
) -> Result<Vec<u8>, String> {
    /// Numbers the shell's own `asset.get` requests; the prefix keeps them apart from the
    /// UI's ids and from `shell-hello-<generation>`.
    static NEXT: AtomicU64 = AtomicU64::new(1);

    let id = AssetId::new(id).map_err(|error| invalid(&error.to_string()))?;
    let req = format!(
        "{SHELL_REQ_PREFIX}asset-get-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let reply = replies.await_reply(req.clone());
    if let Err(error) = engine.send(Request::AssetGet {
        req: req.clone(),
        id,
    }) {
        replies.forget(&req);
        return Err(refusal(error));
    }
    // The supervisor answers every forwarded request, with `engine_restarted` at worst; a
    // dropped waiter means the sink itself is gone.
    let reply = reply.await.map_err(|_| wire(ErrorCode::EngineRestarted))?;
    if !reply.ok {
        return Err(wire(reply.error.map_or(ErrorCode::Io, |error| error.code)));
    }
    let base64 = reply
        .result
        .as_ref()
        .and_then(|result| result.get("base64"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            log::warn!("the engine's asset.get reply holds no base64");
            wire(ErrorCode::Protocol)
        })?;
    STANDARD.decode(base64).map_err(|error| {
        log::warn!("the engine's asset.get base64 does not decode: {error}");
        wire(ErrorCode::Protocol)
    })
}

/// Checks for a newer release ([`crate::update::check`]), with no token (D18). Allowed to the
/// window as every app command is; no updater plugin permission is granted, so the HUD reaches
/// the updater only through these commands.
///
/// # Errors
///
/// A sentence when the build's API base does not parse; GitHub's answers are all `Ok` statuses.
#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> Result<UpdateStatus, String> {
    let source = ReleaseSource::of_build()?;
    let status = crate::update::check(&app, &source).await;
    // The shell's own line: the plugin's logs are off (`lib.rs`), since its error lines can
    // hold a signed storage URL. A status holds no URL and no token.
    log::info!("update check: {status:?}");
    Ok(status)
}

/// Installs the newer release on the user's click ([`crate::update::install`]): checks again,
/// downloads and verifies, stops the engine and waits for its exit, installs, and restarts the
/// app. A failure before the engine stops leaves the app as it was.
///
/// # Errors
///
/// Why nothing was installed: another install runs, no update, a download or install failure.
#[tauri::command]
pub async fn update_install(
    app: tauri::AppHandle,
    updates: State<'_, Updates>,
    engine: State<'_, Arc<Supervisor>>,
) -> Result<(), String> {
    let Some(_installing) = updates.begin_install() else {
        return Err("an install is already running".to_owned());
    };
    let source = ReleaseSource::of_build()?;
    // The engine is stopped by then: the restart's exit request passes the quit gate, rather
    // than start a second stop (`window::on_exit_requested`; a restart cannot be prevented).
    let gate_app = app.clone();
    let on_restart = Box::new(move || {
        if let Some(gate) = gate_app.try_state::<QuitGate>() {
            gate.begin();
            gate.finish();
        }
    });
    crate::update::install(&app, &source, &**engine, on_restart)
        .await
        .inspect_err(|reason| log::warn!("the update was not installed: {reason}"))
}

/// Opens a tool's sign-in page in the desktop's browser (D7, P5-R13, ruling P5-C9): only an
/// address [`sign_in_address`] takes (GitHub's device page exactly, or Claude Code's sign-in
/// page with its query), checked here before anything opens. The opener plugin's Rust side checks no scope, so this check is the only one;
/// the capability file's wide `https` scope stays for the QA links the HUD opens itself.
///
/// # Errors
///
/// Why nothing opened: the address is not a listed one, or the desktop has no browser to open it.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub fn open_sign_in(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt as _;
    let address = sign_in_address(&url).map_err(|refusal| {
        // The address stays out of the log: a sign-in address can carry a one-time state.
        log::warn!("open_sign_in refused an address that is not a listed sign-in address");
        refusal.to_string()
    })?;
    app.opener()
        .open_url(address, None::<&str>)
        .map_err(|error| {
            log::warn!("the sign-in page did not open: {error}");
            "the browser did not open; copy the command instead".to_owned()
        })
}

/// A send the engine refused. A restart or a stop is `engine_restarted`, the one code the
/// wire has for "no engine took it": the UI resends once after the next generation's first
/// snapshot, and gives up when the status is terminal.
fn refusal(error: SendError) -> String {
    match error {
        SendError::Restarted | SendError::NotRunning => wire(ErrorCode::EngineRestarted),
    }
}

fn invalid(why: &str) -> String {
    log::warn!("{why}");
    wire(ErrorCode::Invalid)
}

/// The code as the wire spells it (`too_large`), from its serde form.
fn wire(code: ErrorCode) -> String {
    match serde_json::to_value(code) {
        Ok(serde_json::Value::String(text)) => text,
        _ => format!("{code:?}"),
    }
}

#[cfg(test)]
mod tests {
    use tauri::Manager as _;

    use std::time::Duration;

    use futures_util::future::BoxFuture;
    use jarvis_engine::protocol::Request;

    use super::{about, clipboard_refusal, refusal, restart_engine, set_notifications};
    use crate::clipboard::ClipboardError;
    use crate::engine::{EngineControl, SendError};
    use crate::prefs::{PREFS_FILE, PrefsStore};
    use crate::update::Updates;

    #[test]
    fn notifications_set_keeps_the_choice_that_get_reads() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = PrefsStore::open(dir.path().join(PREFS_FILE));

        assert_eq!(set_notifications(&prefs, false), Ok(()));
        assert!(!prefs.notifications());
        assert_eq!(set_notifications(&prefs, true), Ok(()));
        assert!(prefs.notifications());
    }

    #[test]
    fn notifications_set_that_cannot_write_is_io_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("not-a-folder");
        std::fs::write(&blocker, "").unwrap();
        let prefs = PrefsStore::open(blocker.join(PREFS_FILE));

        assert_eq!(set_notifications(&prefs, false), Err("io".to_owned()));
        assert!(prefs.notifications());
    }

    /// Spec S7: About's two paths are Tauri's own: the app data folder the engine runs in, and
    /// the file the log plugin writes, `<app log dir>/<package name>.log`.
    #[test]
    fn about_names_tauris_data_folder_and_the_log_plugins_file() {
        let app = tauri::test::mock_app();
        let path = app.path();

        let about = about(app.handle()).unwrap();

        assert_eq!(about.data_dir, path.app_data_dir().unwrap());
        assert_eq!(
            about.log_path,
            path.app_log_dir()
                .unwrap()
                .join(format!("{}.log", app.package_info().name))
        );
    }

    #[test]
    fn a_clipboard_image_over_the_limit_is_too_large_and_any_other_failure_io() {
        let too_large = ClipboardError::TooLarge {
            bytes: 21,
            limit: 20,
        };

        assert_eq!(
            [
                clipboard_refusal(&too_large),
                clipboard_refusal(&ClipboardError::Encode("no saver".to_owned())),
                clipboard_refusal(&ClipboardError::Unanswered("timed out".to_owned())),
            ],
            ["too_large", "io", "io"]
        );
    }

    /// Counts the restarts asked of it.
    #[derive(Default)]
    struct CountingEngine(std::sync::atomic::AtomicUsize);

    impl EngineControl for CountingEngine {
        fn send(&self, _request: Request) -> Result<(), SendError> {
            Ok(())
        }
        fn restart(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        fn shutdown(&self, _timeout: Duration) -> BoxFuture<'_, ()> {
            Box::pin(async {})
        }
    }

    /// Review item 2: an engine the user restarts mid-install would hold the data-folder lock
    /// the new app's engine needs.
    #[test]
    fn a_restart_is_refused_while_an_update_installs() {
        let updates = Updates::default();
        let engine = CountingEngine::default();

        let installing = updates.begin_install().unwrap();
        assert!(restart_engine(&engine, &updates).is_err());
        assert_eq!(engine.0.load(std::sync::atomic::Ordering::SeqCst), 0);

        drop(installing);
        assert_eq!(restart_engine(&engine, &updates), Ok(()));
        assert_eq!(engine.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn a_restart_or_a_stop_is_still_engine_restarted() {
        assert_eq!(refusal(SendError::Restarted), "engine_restarted");
        assert_eq!(refusal(SendError::NotRunning), "engine_restarted");
    }
}
