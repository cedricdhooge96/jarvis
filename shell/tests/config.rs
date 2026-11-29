//! The window's security config, as `tauri.conf.json` and the capability file declare it.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use serde_json::Value;

fn json(path: &str) -> Value {
    let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn directives(policy: &Value) -> Vec<String> {
    policy
        .as_str()
        .unwrap()
        .split(';')
        .map(|directive| directive.trim().to_owned())
        .collect()
}

#[test]
fn both_csps_forbid_plugins_and_a_foreign_base() {
    let config = json("tauri.conf.json");
    for key in ["csp", "devCsp"] {
        let policy = directives(&config["app"]["security"][key]);
        assert!(
            policy.contains(&"object-src 'none'".to_owned()),
            "{key}: {policy:?}"
        );
        assert!(
            policy.contains(&"base-uri 'self'".to_owned()),
            "{key}: {policy:?}"
        );
    }
}

#[test]
fn the_main_window_gets_no_blanket_core_default() {
    let capability = json("capabilities/main.json");
    let permissions: Vec<&str> = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!permissions.contains(&"core:default"), "{permissions:?}");
}

#[test]
fn any_http_or_https_link_opens_in_the_default_browser() {
    // Any http or https link opens in the default browser, and nothing runs on this machine. A QA
    // link takes the host's QA address, a name only the user's settings know, so a static scope
    // cannot name it (spec §4.8). The plugin matches each scope as a glob over the whole URL, so
    // `http://*:*` is no narrower: it takes `http://evil.test/a:b`.
    let capability = json("capabilities/main.json");
    let opener = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|permission| permission["identifier"] == "opener:allow-open-url")
        .expect("the opener's permission");
    assert_eq!(
        opener["allow"],
        serde_json::json!([{ "url": "https://*" }, { "url": "http://*" }])
    );
}

#[test]
fn the_main_window_is_built_in_code_from_its_config_entry() {
    // `setup` builds it with `WebviewWindowBuilder::from_config`, to add the download handler;
    // Tauri must not build a second one from the same entry.
    let window = &json("tauri.conf.json")["app"]["windows"][0];
    assert_eq!(window["label"], "main");
    assert_eq!(window["create"], false);
    assert_eq!(window["dragDropEnabled"], false);
}

#[test]
fn the_mac_bundle_needs_the_webkit_that_checks_for_a_download_first() {
    // wry asks WKNavigationAction.shouldPerformDownload (macOS 11.3+) before the navigation
    // handler; earlier, an attachment link would navigate the window away (Ruling 10g).
    let config = json("tauri.conf.json");
    assert_eq!(config["bundle"]["macOS"]["minimumSystemVersion"], "11.3");
}

/// The engine reads `<resources>/helpers` on every OS, so the one bundle config carries that
/// folder, and `stage-engine.mjs` fills it before any build.
#[test]
fn every_bundle_carries_the_helper_builds() {
    assert_eq!(
        json("tauri.conf.json")["bundle"]["resources"]["resources/helpers"],
        "helpers"
    );
}

/// The updater checks against its own public key, at endpoints the shell sets per check
/// (`update.rs`), and the HUD reaches it only through the shell's commands.
#[test]
fn the_updater_has_its_key_no_endpoints_and_no_permission() {
    let config = json("tauri.conf.json");
    let updater = &config["plugins"]["updater"];
    assert!(
        updater["pubkey"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    assert!(updater.get("endpoints").is_none(), "{updater}");
    // No insecure transport, no invalid certificate or host name, in any spelling the plugin
    // reads (`dangerousInsecureTransportProtocol`, `dangerous-accept-invalid-certs`, …).
    let keys: Vec<&String> = updater.as_object().unwrap().keys().collect();
    assert!(
        keys.iter()
            .all(|key| !key.to_ascii_lowercase().starts_with("dangerous")),
        "{keys:?}"
    );
    let capability = json("capabilities/main.json");
    assert!(
        !capability["permissions"].to_string().contains("updater"),
        "{capability}"
    );
}
