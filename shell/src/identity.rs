//! The identifier the app runs under, per build (issue #15).
//!
//! `tauri.conf.json` names one identifier, `dev.jarvis.hud`, and no Tauri CLI command merges a
//! debug-only config: `cargo tauri build --debug`, `cargo tauri dev`, `cargo build` and the
//! tests all read `tauri.conf.json` with the OS's `tauri.<os>.conf.json` and whatever `--config`
//! names (`tauri-utils` `config::parse`). So the binary sets it: a debug build
//! (`debug_assertions`) runs under [`identifier`]'s `dev.jarvis.hud.debug`, set on the
//! generated context's config before the app is built ([`for_this_build`]). A release build
//! (`release.yml`'s `tauri build`, no `--debug`) keeps the configured one.
//!
//! What reads the identifier at run time follows it: the app data folder (the store, its lock,
//! `prefs.json`, the gateway's socket), the log folder (`Jarvis.log`), the webview's data folder
//! on Linux and Windows, the GTK application id when it is on, and the single-instance plugin
//! (its D-Bus name on Linux, its socket on macOS, its mutex on Windows), so a debug build and the
//! release app run side by side, each on its own store. A macOS bundle's `Info.plist`
//! (`CFBundleIdentifier`, which notifications and `NSUserDefaults` read) is written at build time
//! from the config and stays `dev.jarvis.hud` on a debug bundle.

/// What a debug build adds to the configured identifier.
pub const DEBUG_SUFFIX: &str = ".debug";

/// The identifier a build runs under: `configured` for a release build; for a debug build
/// `configured` with [`DEBUG_SUFFIX`], once.
#[must_use]
pub fn identifier(configured: &str, debug: bool) -> String {
    if debug && !configured.ends_with(DEBUG_SUFFIX) {
        format!("{configured}{DEBUG_SUFFIX}")
    } else {
        configured.to_owned()
    }
}

/// Sets `config`'s identifier for this build, before the app is built from it.
pub fn for_this_build(config: &mut tauri::Config) {
    config.identifier = identifier(&config.identifier, cfg!(debug_assertions));
}

#[cfg(test)]
mod tests {
    use super::identifier;

    #[test]
    fn a_release_build_runs_under_the_configured_identifier() {
        assert_eq!(identifier("dev.jarvis.hud", false), "dev.jarvis.hud");
    }

    #[test]
    fn a_debug_build_runs_under_an_identifier_of_its_own() {
        assert_eq!(identifier("dev.jarvis.hud", true), "dev.jarvis.hud.debug");
    }

    /// A debug bundle built with the debug identifier in its config keeps it, never `.debug.debug`.
    #[test]
    fn a_debug_identifier_is_not_marked_twice() {
        assert_eq!(
            identifier("dev.jarvis.hud.debug", true),
            "dev.jarvis.hud.debug"
        );
    }
}
