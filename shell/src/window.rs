//! The window's behaviour and the one way out of the app (design section 4, "Window, tray
//! and quit").

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use tauri::plugin::TauriPlugin;
use tauri::{
    AppHandle, ExitRequestApi, Manager, Runtime, Url, WebviewWindowBuilder, Window, WindowEvent,
};

use crate::engine::{EngineControl, Supervisor};
use crate::window_view::{self, WindowView, in_view};

/// The label of the one window, as declared in `tauri.conf.json`.
pub const MAIN_WINDOW: &str = "main";

/// Builds the main window from its `tauri.conf.json` entry, which says `create: false` so Tauri
/// does not build it first: the config stays the source of its size, title and drop handling,
/// and the window gains what the config cannot carry, the download handler that saves an
/// attachment ([`crate::download::on_download`]; without one wry cancels every download).
///
/// # Errors
///
/// [`tauri::Error::WindowNotFound`] when the config has no `main` window, or the window's own
/// error when it cannot be built.
pub fn build_main_window(app: &AppHandle) -> tauri::Result<()> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW)
        .ok_or(tauri::Error::WindowNotFound)?;
    WebviewWindowBuilder::from_config(app, config)?
        .on_download(|webview, event| crate::download::on_download(&webview, event))
        .build()?;
    Ok(())
}

/// How long the engine may take to exit after its stdin closes, before it is killed.
pub const QUIT_GRACE: Duration = Duration::from_secs(5);

/// Stops the engine, then calls `exit`. This is the only way out: the tray's Quit and
/// `RunEvent::ExitRequested` (Cmd+Q, the dock's Quit) both end here.
///
/// The engine gets [`QUIT_GRACE`] to exit on its own; the supervisor kills it after that.
pub async fn quit_sequence(engine: &dyn EngineControl, exit: impl FnOnce()) {
    engine.shutdown(QUIT_GRACE).await;
    exit();
}

/// Where a quit is. `quit_sequence` ends in `app.exit`, which raises `ExitRequested` again;
/// this is how that second request is told from a first one, so the handler cannot loop.
#[derive(Debug, Default)]
pub struct QuitGate(AtomicU8);

impl QuitGate {
    const IDLE: u8 = 0;
    const STOPPING: u8 = 1;
    const STOPPED: u8 = 2;

    /// Starts a quit. `false` when one is already running or done, so a second Cmd+Q while
    /// the engine stops does not start a second sequence.
    pub fn begin(&self) -> bool {
        self.0
            .compare_exchange(
                Self::IDLE,
                Self::STOPPING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// Records that the engine is stopped, so the next `ExitRequested` is let through.
    pub fn finish(&self) {
        self.0.store(Self::STOPPED, Ordering::Release);
    }

    /// Whether the engine is stopped, so the app may now exit.
    #[must_use]
    pub fn engine_stopped(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::STOPPED
    }
}

/// Quits the app: `app.exit` raises `ExitRequested`, whose handler ([`on_exit_requested`]) stops
/// the engine first. The tray's Quit and Settings' Quit (`app_quit`) both call it.
pub fn quit(app: &AppHandle) {
    app.exit(0);
}

/// Shows the main window and gives it focus. A window hidden to the tray needs both calls.
pub fn show_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        log::warn!("no `{MAIN_WINDOW}` window to show");
        return;
    };
    if let Err(error) = window.show().and_then(|()| window.set_focus()) {
        log::warn!("could not show the `{MAIN_WINDOW}` window: {error}");
    }
    if let Some(view) = app.try_state::<WindowView>() {
        view.set(in_view(
            window.is_visible().unwrap_or(true),
            window.is_minimized().unwrap_or(false),
        ));
    }
}

/// What a Close does to the window: it never quits the app (Quit is the tray's, Settings', or
/// Cmd+Q).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// Hidden to the tray, whose click shows it again.
    Hide,
    /// Minimised, for a session with no tray: a hidden window would have no way back.
    Minimise,
}

/// Close hides the window when a tray can show it again, else minimises it (spec §5.6).
#[must_use]
pub const fn close_action(has_tray: bool) -> CloseAction {
    if has_tray {
        CloseAction::Hide
    } else {
        CloseAction::Minimise
    }
}

/// Whether this session has a tray to come back from: not under WSL (`WSL_DISTRO_NAME` set),
/// whose `WSLg` may show none. Ruling RB-9: no tray detection, as `tray::build` succeeds with or
/// without a tray host; under a `WSLg` that does show one, Close minimises where it could hide.
fn session_has_tray() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_none()
}

/// Closing the window hides it to the tray, or minimises it where there is none
/// ([`close_action`]): `prevent_close` first. The app lives on until Quit; neither raises
/// `ExitRequested`. After that, and at each event that can show, hide, minimise or restore the
/// window, the HUD is told whether it is in view (Ruling R26, [`window_view::report`]).
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let done = match close_action(session_has_tray()) {
                CloseAction::Hide => window.hide(),
                CloseAction::Minimise => window.minimize(),
            };
            if let Err(error) = done {
                log::warn!("could not hide or minimise the window: {error}");
            }
            window_view::report(window);
        }
        WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::Moved(_) => {
            window_view::report(window);
        }
        _ => {}
    }
}

/// Handles `RunEvent::ExitRequested`: stops the engine first, then exits.
///
/// The handler runs on the main thread, so the wait happens on the async runtime. The first
/// request is prevented and starts [`quit_sequence`]; its closing `app.exit` raises the
/// request again, and that one passes (see [`QuitGate`]).
pub fn on_exit_requested(app: &AppHandle, api: &ExitRequestApi, code: Option<i32>) {
    let Some(gate) = app.try_state::<QuitGate>() else {
        return;
    };
    if gate.engine_stopped() {
        return;
    }
    let Some(engine) = app.try_state::<Arc<Supervisor>>() else {
        // The shell never got as far as starting an engine: nothing to wait for.
        return;
    };
    api.prevent_exit();
    if !gate.begin() {
        return;
    }
    let engine = Arc::clone(engine.inner());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        quit_sequence(&*engine, || {
            if let Some(gate) = app.try_state::<QuitGate>() {
                gate.finish();
            }
            app.exit(code.unwrap_or(0));
        })
        .await;
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use futures_util::future::BoxFuture;
    use jarvis_engine::protocol::Request;
    use tokio::time::{sleep, timeout};

    use super::{CloseAction, QUIT_GRACE, QuitGate, close_action, quit_sequence};
    use crate::engine::{EngineControl, SendError};

    /// An engine that exits `exits_after` into a shutdown, or is killed at the timeout it
    /// was given, whichever comes first: the supervisor's contract for `shutdown`.
    struct FakeEngine {
        exits_after: Duration,
        timeouts: Mutex<Vec<Duration>>,
    }

    impl FakeEngine {
        fn exiting_after(exits_after: Duration) -> Self {
            Self {
                exits_after,
                timeouts: Mutex::new(Vec::new()),
            }
        }
    }

    impl EngineControl for FakeEngine {
        fn send(&self, _request: Request) -> Result<(), SendError> {
            Ok(())
        }
        fn restart(&self) {}
        fn shutdown(&self, timeout: Duration) -> BoxFuture<'_, ()> {
            self.timeouts.lock().unwrap().push(timeout);
            let wait = self.exits_after.min(timeout);
            Box::pin(sleep(wait))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn quit_waits_for_engine_then_exits() {
        let engine = FakeEngine::exiting_after(Duration::from_secs(2));
        let exited = AtomicBool::new(false);
        let mut quit =
            std::pin::pin!(quit_sequence(&engine, || exited.store(true, Ordering::SeqCst)));

        assert!(timeout(Duration::from_secs(1), &mut quit).await.is_err());
        assert!(
            !exited.load(Ordering::SeqCst),
            "exit came while the engine was still stopping"
        );

        timeout(Duration::from_secs(2), &mut quit).await.unwrap();
        assert!(exited.load(Ordering::SeqCst));
    }

    #[tokio::test(start_paused = true)]
    async fn quit_kills_after_5s_then_exits() {
        let engine = FakeEngine::exiting_after(Duration::from_secs(3600));
        let exited = AtomicBool::new(false);
        let mut quit =
            std::pin::pin!(quit_sequence(&engine, || exited.store(true, Ordering::SeqCst)));

        assert!(timeout(Duration::from_secs(4), &mut quit).await.is_err());
        assert!(!exited.load(Ordering::SeqCst));

        timeout(Duration::from_secs(2), &mut quit).await.unwrap();
        assert!(exited.load(Ordering::SeqCst));
        assert_eq!(*engine.timeouts.lock().unwrap(), [QUIT_GRACE]);
        assert_eq!(QUIT_GRACE, Duration::from_secs(5));
    }

    #[test]
    fn a_second_quit_request_does_not_start_a_second_sequence() {
        let gate = QuitGate::default();
        assert!(gate.begin());
        assert!(!gate.begin());
    }

    /// With a tray to come back from, Close hides the window to it.
    #[test]
    fn close_hides_the_window_when_a_tray_shows_it_again() {
        assert_eq!(close_action(true), CloseAction::Hide);
    }

    /// With no tray (`WSLg`, Ruling RB-9), a hidden window would have no way back: Close minimises.
    #[test]
    fn close_minimises_the_window_when_no_tray_could_show_it_again() {
        assert_eq!(close_action(false), CloseAction::Minimise);
    }

    #[test]
    fn exit_is_let_through_only_once_the_engine_stopped() {
        let gate = QuitGate::default();
        assert!(!gate.engine_stopped());
        gate.begin();
        assert!(!gate.engine_stopped());
        gate.finish();
        assert!(gate.engine_stopped());
    }
}

/// Whether `url` is the HUD's own page: the bundled assets (`tauri://localhost` on macOS and
/// Linux, `http(s)://tauri.localhost` on Windows) or, when given, the dev server's origin; a
/// `blob:` URL counts when its inner origin does (an attachment the HUD saves). Any
/// other main-frame navigation would replace the HUD: a file dropped outside a field (the
/// webview's own drop handling is on, `dragDropEnabled: false`) or a stray link. Links leave
/// through the opener plugin, which is no navigation.
#[must_use]
pub fn is_app_url(url: &Url, dev_url: Option<&Url>) -> bool {
    if url.scheme() == "blob" {
        // A blob URL is `blob:<origin>/<uuid>`: the page's own when its inner origin is.
        return Url::parse(url.path())
            .is_ok_and(|inner| inner.scheme() != "blob" && is_app_url(&inner, dev_url));
    }
    let bundled = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost") && url.port().is_none(),
        _ => false,
    };
    bundled || dev_url.is_some_and(|dev| dev.origin() == url.origin())
}

/// The dev server's URL in a debug build, which counts as the HUD's own page; none in a release
/// build, which serves only the bundled assets.
#[must_use]
pub fn debug_dev_url(config: &tauri::Config) -> Option<&Url> {
    if cfg!(debug_assertions) {
        config.build.dev_url.as_ref()
    } else {
        None
    }
}

/// A plugin that refuses every navigation away from the HUD's own page ([`is_app_url`]); the
/// dev server counts in a debug build only.
#[must_use]
pub fn navigation_guard<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("navigation-guard")
        .on_navigation(|webview, url| {
            let allowed = is_app_url(url, debug_dev_url(webview.config()));
            if !allowed {
                log::warn!("refused a navigation away from the HUD to {url}");
            }
            allowed
        })
        .build()
}

#[cfg(test)]
mod navigation_tests {
    use tauri::Url;

    use super::is_app_url;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_app_s_own_origins_are_allowed() {
        for allowed in [
            "tauri://localhost",
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/assets/index.js",
        ] {
            assert!(is_app_url(&url(allowed), None), "{allowed}");
        }
    }

    #[test]
    fn the_dev_server_is_allowed_only_when_given() {
        let dev = url("http://localhost:5173");
        assert!(is_app_url(
            &url("http://localhost:5173/?fixture=working"),
            Some(&dev)
        ));
        assert!(!is_app_url(&url("http://localhost:5173/"), None));
        assert!(!is_app_url(&url("http://localhost:5174/"), Some(&dev)));
    }

    #[test]
    fn a_dropped_file_is_refused() {
        assert!(!is_app_url(
            &url("file:///Users/reviewer-a/Downloads/shot.png"),
            None
        ));
    }

    #[test]
    fn a_blob_of_the_app_s_own_origin_is_allowed() {
        let dev = url("http://localhost:5173");
        for allowed in [
            "blob:tauri://localhost/7c9e6679-7425-40de-944b-e07fc1f90ae7",
            "blob:http://tauri.localhost/7c9e6679-7425-40de-944b-e07fc1f90ae7",
        ] {
            assert!(is_app_url(&url(allowed), None), "{allowed}");
        }
        assert!(is_app_url(
            &url("blob:http://localhost:5173/7c9e6679-7425-40de-944b-e07fc1f90ae7"),
            Some(&dev)
        ));
    }

    #[test]
    fn a_blob_of_another_origin_is_refused() {
        for refused in [
            "blob:https://github.com/7c9e6679-7425-40de-944b-e07fc1f90ae7",
            "blob:http://localhost:5173/7c9e6679-7425-40de-944b-e07fc1f90ae7",
            "blob:null/7c9e6679-7425-40de-944b-e07fc1f90ae7",
            "blob:blob:tauri://localhost/7c9e6679",
        ] {
            assert!(!is_app_url(&url(refused), None), "{refused}");
        }
    }

    #[test]
    fn a_web_page_is_refused() {
        assert!(!is_app_url(
            &url("https://github.com/acme/demo/pull/120"),
            None
        ));
        assert!(!is_app_url(&url("tauri://elsewhere/"), None));
        assert!(!is_app_url(&url("http://tauri.localhost.example/"), None));
    }
}
