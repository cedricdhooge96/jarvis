//! Clone trust (D4): the key a clone has in a host's `.claude.json`, whether it is trusted,
//! and the settings with its trust set.
//!
//! Claim 2 (2026-11-03): `claude` keys `projects` by the plain absolute path, and a key the
//! helper writes is enough to start a `--bg` session there. The helper writes the file whole,
//! through a temporary file and a rename, as `claude` does.

use std::path::Path;

use serde_json::{Map, Value};

/// The `projects` entry field that says the folder is trusted.
const TRUSTED: &str = "hasTrustDialogAccepted";

/// A clone's key under `projects`: its absolute path as text, without a trailing separator
/// (the root stays `/`). A Windows host is phase 4.
///
/// The caller passes the clone path the helper's scan found, which is already canonical
/// (`helper/clones.rs` canonicalizes every folder it visits), never a configured clone root:
/// this pure function resolves no symlink and no `..`, so another spelling of the same folder
/// gives another key.
#[must_use]
pub(crate) fn trust_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches('/');
    if trimmed.is_empty() && text.starts_with('/') {
        "/".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Whether `projects[<key>].hasTrustDialogAccepted` is `true`, under that exact key.
#[must_use]
pub(crate) fn is_trusted(settings: &Value, key: &str) -> bool {
    settings
        .get("projects")
        .and_then(|projects| projects.get(key))
        .and_then(|project| project.get(TRUSTED))
        == Some(&Value::Bool(true))
}

/// The settings with `projects[<key>].hasTrustDialogAccepted` set to `true`, creating a
/// missing `projects` or `projects[<key>]` object, and nothing else changed. A `settings`, a
/// `projects` or an entry that is not an object becomes one.
#[must_use]
pub(crate) fn with_trust(settings: Value, key: &str) -> Value {
    // Each object is taken out of its slot and put back in the same slot, so every key keeps
    // its place also when `serde_json` keeps insertion order.
    let mut root = into_object(settings);
    let projects_slot = root.entry("projects").or_insert(Value::Null);
    let mut projects = into_object(std::mem::take(projects_slot));
    let entry_slot = projects.entry(key).or_insert(Value::Null);
    let mut entry = into_object(std::mem::take(entry_slot));
    entry.insert(TRUSTED.to_owned(), Value::Bool(true));
    *entry_slot = Value::Object(entry);
    *projects_slot = Value::Object(projects);
    Value::Object(root)
}

/// The object a value holds; an empty one when it holds anything else.
fn into_object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    const KEY: &str = "/home/reviewer-a/src/demo";

    fn settings() -> Value {
        json!({
            "numStartups": 42,
            "theme": "dark",
            "autoUpdates": false,
            "tipsHistory": { "a": 1, "b": [1, 2, { "c": null }] },
            "oauthAccount": { "emailAddress": "reviewer-a@example.com" },
            "projects": {
                "/home/reviewer-a/src/other": {
                    "allowedTools": [],
                    "hasTrustDialogAccepted": true,
                    "lastCost": 0.25,
                    "mcpServers": { "x": { "command": "y" } }
                },
                KEY: { "hasTrustDialogAccepted": false, "lastSessionId": "s-1", "history": [] }
            },
            "float": 1.5e-7,
            "unicode": "café ✓"
        })
    }

    #[test]
    fn with_trust_keeps_every_other_key() {
        let before = settings();
        let after = with_trust(before.clone(), KEY);
        assert!(is_trusted(&after, KEY));
        let mut expected = before;
        expected["projects"][KEY]["hasTrustDialogAccepted"] = Value::Bool(true);
        assert_eq!(
            serde_json::to_string(&after).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
    }

    #[test]
    fn a_rewrite_keeps_every_value_but_not_the_files_bytes() {
        // What the helper's write of `.claude.json` really does to a file `claude` wrote: every
        // key and value survives, but `serde_json` (no `preserve_order` in this build) writes
        // the keys sorted, a number in its shortest form and no whitespace.
        let text = r#"{
  "zeta": 1,
  "projects": { "/b": { "lastCost": 1.50 }, "/a": {} },
  "alpha": [3, 2, 1]
}"#;
        let settings: Value = serde_json::from_str(text).unwrap();
        let rewritten = serde_json::to_string(&with_trust(settings, "/a")).unwrap();
        assert_eq!(
            rewritten,
            r#"{"alpha":[3,2,1],"projects":{"/a":{"hasTrustDialogAccepted":true},"/b":{"lastCost":1.5}},"zeta":1}"#
        );
    }

    #[test]
    fn with_trust_creates_the_missing_objects() {
        assert_eq!(
            with_trust(json!({ "theme": "dark" }), KEY),
            json!({ "theme": "dark", "projects": { KEY: { "hasTrustDialogAccepted": true } } })
        );
        assert_eq!(
            with_trust(json!({ "projects": { "/x": { "a": 1 } } }), KEY),
            json!({ "projects": { "/x": { "a": 1 }, KEY: { "hasTrustDialogAccepted": true } } })
        );
        for not_an_object in [Value::Null, json!([1]), json!("text"), json!(3)] {
            assert_eq!(
                with_trust(not_an_object, KEY),
                json!({ "projects": { KEY: { "hasTrustDialogAccepted": true } } })
            );
        }
        assert_eq!(
            with_trust(json!({ "projects": [], "theme": "dark" }), KEY),
            json!({ "projects": { KEY: { "hasTrustDialogAccepted": true } }, "theme": "dark" })
        );
    }

    #[test]
    fn is_trusted_needs_true_under_the_exact_key() {
        let settings = settings();
        assert!(is_trusted(&settings, "/home/reviewer-a/src/other"));
        assert!(!is_trusted(&settings, KEY));
        assert!(!is_trusted(&settings, "/home/reviewer-a/src/other/"));
        assert!(!is_trusted(&settings, "/home/reviewer-a/src"));
        assert!(!is_trusted(
            &json!({ "projects": { KEY: { "hasTrustDialogAccepted": "true" } } }),
            KEY
        ));
        assert!(!is_trusted(&json!({ "hasTrustDialogAccepted": true }), KEY));
        assert!(!is_trusted(&Value::Null, KEY));
    }

    #[test]
    fn the_trust_key_is_the_plain_absolute_path() {
        assert_eq!(trust_key(Path::new(KEY)), KEY);
        assert_eq!(trust_key(&PathBuf::from(format!("{KEY}/"))), KEY);
        assert_eq!(trust_key(Path::new("/")), "/");
    }
}
