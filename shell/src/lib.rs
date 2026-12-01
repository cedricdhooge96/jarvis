//! The Jarvis shell: a Tauri v2 app that hosts the HUD and supervises the engine.

pub mod clipboard;
pub mod commands;
pub mod download;
pub mod engine;
pub mod identity;
pub mod notify;
pub mod prefs;
pub mod sign_in;
pub mod tray;
pub mod update;
pub mod window;
pub mod window_view;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;

use crate::engine::{ChannelSink, LaunchSpec, Supervisor, native_launch};
use crate::window::QuitGate;

/// Why the engine could not be set up.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// The shell's own path, next to which the engine sits, is unknown.
    #[error("cannot find the shell's own executable: {0}")]
    CurrentExe(#[source] std::io::Error),
}

/// The engine sidecar: `jarvis-engine[.exe]` next to the shell's executable, where the
/// bundle puts `externalBin` (and `tauri-build` copies it for a dev build).
///
/// # Errors
///
/// [`SetupError::CurrentExe`] when the shell's own path is unknown.
pub fn sidecar_path() -> Result<PathBuf, SetupError> {
    let name = if cfg!(windows) {
        "jarvis-engine.exe"
    } else {
        "jarvis-engine"
    };
    let exe = std::env::current_exe().map_err(SetupError::CurrentExe)?;
    Ok(exe.with_file_name(name))
}

/// The one engine the shell runs: the sidecar, natively, on whatever OS, with its data in
/// the app data folder itself, the bundle's helper builds (`tauri.conf.json`), which it
/// installs onto each `wsl` and `ssh` host (design D1: a host kind is the engine's, not a mode of
/// the shell), and the bundle's built HUD, which its gateway serves to paired browsers once the
/// user turns it on (Ruling RB-7). The engine's own default folder is for the bare binary only.
#[must_use]
pub fn engine_launch(sidecar: &Path, app_data_dir: &Path, resource_dir: &Path) -> LaunchSpec {
    native_launch(
        sidecar,
        app_data_dir,
        &resource_dir.join("helpers"),
        &resource_dir.join("web"),
    )
}

/// Manages the relay and the engine's supervisor, and starts the engine.
///
/// A missing engine is not an error here: the supervisor reports it as "stopped" with the OS
/// error, and the window stays usable.
///
/// # Errors
///
/// [`SetupError`] when the engine's path cannot be resolved; Tauri's error when the app
/// data or resource folder cannot be.
pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // First, so everything below that looks the window up (notifications, the tray) finds it.
    window::build_main_window(app.handle())?;
    let app_data_dir = app.path().app_data_dir()?;
    let spec = engine_launch(&sidecar_path()?, &app_data_dir, &app.path().resource_dir()?);

    // The relay hands each new question's id and title to the notifier, which is started before
    // the engine, so its click handler exists before the first notification; the clicks' holder
    // and the user's notifications choice are managed before it, so both are there for it.
    app.manage(notify::NotificationClicks::default());
    // The window's word for the HUD's away clock (Ruling R26): managed before any window event.
    app.manage(window_view::WindowView::default());
    app.manage(prefs::PrefsStore::open(
        app_data_dir.join(prefs::PREFS_FILE),
    ));
    app.manage(update::Updates::default());
    // D18: a token an older build kept is deleted once, on a thread of its own (an OS store may
    // wait on the user). A debug build leaves it: a developer's or a test's run must not delete
    // the token the installed app still reads its releases with.
    if !cfg!(debug_assertions) {
        let dir = app_data_dir.clone();
        std::thread::spawn(move || {
            let forgotten =
                update::kept_token::forget_once(&dir, update::kept_token::delete_os_entry);
            if forgotten.file || forgotten.keychain {
                log::info!("deleted the update token an older build kept");
            }
        });
    }
    let (notify_notices, notices) = tokio::sync::mpsc::unbounded_channel();
    notify::start(app.handle(), notices)?;
    let sink = Arc::new(ChannelSink::with_notifier(notify_notices));
    log::info!("starting the engine");
    let engine = Supervisor::start(spec, Arc::clone(&sink) as _);
    app.manage(sink);
    app.manage(engine);
    app.manage(QuitGate::default());
    tray::build(app.handle())?;
    Ok(())
}

/// Runs the app until it exits.
///
/// Plugin order matters: single-instance first, so a second launch stops
/// before anything else starts; log second, so the later plugins can log.
///
/// # Panics
///
/// Panics when Tauri cannot start: a missing or invalid `tauri.conf.json`,
/// an unavailable webview, or a failed [`setup`] (logged first, and named in
/// the panic). There is nothing to recover to at that point.
#[expect(
    clippy::expect_used,
    reason = "Tauri's own template: a failed start has no recovery and must say why"
)]
pub fn run() {
    // The plugin's own default is `Trace`, which would fill a release log.
    let level = if cfg!(debug_assertions) {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };
    let log_plugin = tauri_plugin_log::Builder::new()
        .level(level)
        .max_file_size(1_000_000)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
        // The updater plugin logs reqwest's errors, whose URL can be a signed storage URL that
        // reads the build while it lasts; `update.rs` and `update_check` log their own lines.
        .level_for("tauri_plugin_updater", log::LevelFilter::Off)
        .build();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::show_main_window(app);
        }))
        .plugin(log_plugin);
    // macOS posts through the shell's own layer (`notify`), not the plugin.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .plugin(tauri_plugin_opener::init())
        // The key is `plugins.updater.pubkey`; the endpoint is set per check (`update.rs`). The
        // HUD gets no updater permission: it reaches the plugin only through the shell's commands.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(window::navigation_guard())
        .setup(|app| {
            setup(app).inspect_err(|error| log::error!("the shell could not start: {error}"))
        })
        .invoke_handler(tauri::generate_handler![
            commands::engine_subscribe,
            commands::engine_send,
            commands::engine_restart,
            commands::app_quit,
            commands::app_about,
            commands::asset_put,
            commands::asset_get,
            commands::clipboard_image,
            commands::notification_clicks_subscribe,
            commands::window_view_subscribe,
            commands::notifications_get,
            commands::notifications_set,
            commands::update_check,
            commands::update_install,
            commands::open_sign_in,
            #[cfg(debug_assertions)]
            commands::dev_play_sequence,
        ])
        .on_window_event(window::on_window_event)
        .on_page_load(notify::on_page_load)
        .build(context_for_this_build())
        .expect("the Tauri app failed to start")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                window::on_exit_requested(app, &api, code);
            }
            // The dock icon: show the window again (macOS only).
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => window::show_main_window(app),
            _ => {}
        });
}

/// The app's context, under this build's identifier (`identity`, issue #15): a debug build's
/// data folder, log folder and single instance are never the release app's.
fn context_for_this_build() -> tauri::Context {
    let mut context = tauri::generate_context!();
    identity::for_this_build(context.config_mut());
    context
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::engine_launch;

    fn arg_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        let at = args.iter().position(|arg| arg == flag)?;
        args.get(at + 1).map(String::as_str)
    }

    #[test]
    fn the_shell_launches_the_native_engine_with_its_data_dir() {
        let spec = engine_launch(
            Path::new("/opt/jarvis/jarvis-engine"),
            Path::new("/data/dev.jarvis.hud"),
            Path::new("/res"),
        );
        assert_eq!(spec.program, Path::new("/opt/jarvis/jarvis-engine"));
        assert_eq!(spec.args.first().map(String::as_str), Some("serve"));
        assert_eq!(
            arg_after(&spec.args, "--data-dir"),
            Some("/data/dev.jarvis.hud")
        );
    }

    /// On every OS: an `ssh` host needs them wherever the shell runs.
    #[test]
    fn the_shell_passes_the_bundled_helpers_folder() {
        let resources = Path::new("/res");
        let spec = engine_launch(Path::new("/e"), Path::new("/d"), resources);
        assert_eq!(
            arg_after(&spec.args, "--helpers-dir"),
            resources.join("helpers").to_str()
        );
    }

    /// The built HUD the gateway serves (Ruling RB-7): the bundle's `web` resource, which
    /// `tauri.conf.json` copies from `ui/dist`.
    #[test]
    fn the_shell_passes_the_bundled_web_root() {
        let resources = Path::new("/res");
        let spec = engine_launch(Path::new("/e"), Path::new("/d"), resources);
        assert_eq!(
            arg_after(&spec.args, "--web-root"),
            resources.join("web").to_str()
        );
    }
}
