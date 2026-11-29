//! What the store logs as it opens: the count of the Item `history` keys that are not
//! milliseconds, which it skips (Ruling 48), for a store of each schema (Ruling B-T11a).
//!
//! A test binary of its own: `tracing` caches whether a callsite is enabled, and a test on
//! another thread without a subscriber would mark the store's callsite off for this one.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use jarvis_engine::store::{Fixture, Store, SystemClock};
use serde_json::{Value, json};
use tempfile::TempDir;

/// The warn line of a store whose Items have history keys that are not milliseconds.
const SKIPPED: &str = "Item history keys that are not milliseconds were skipped";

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

/// A store seeded with the `working` fixture whose first Item gets two bad history keys,
/// written as schema `schema` (schema 1 has no `hosts`).
fn store_with_bad_keys(schema: u32) -> TempDir {
    let dir = TempDir::new().unwrap();
    let fixture: Fixture = serde_json::from_str(
        &fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/working.json"))
            .unwrap(),
    )
    .unwrap();
    drop(Store::seed(dir.path(), fixture).unwrap());
    let path = dir.path().join("store.json");
    let mut saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let items = saved["hud"]["items"].as_object_mut().unwrap();
    let first = items.values_mut().next().unwrap();
    first["history"]["yesterday"] = json!("a line with a bad key");
    first["history"]["-5"] = json!("another");
    saved["schema"] = json!(schema);
    saved.as_object_mut().unwrap().remove("skills");
    if schema == 1 {
        saved.as_object_mut().unwrap().remove("hosts");
    }
    fs::write(&path, saved.to_string()).unwrap();
    dir
}

#[test]
fn the_skipped_history_keys_are_logged_for_a_store_of_each_schema() {
    for schema in [4, 3, 2, 1] {
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();
        let dir = store_with_bad_keys(schema);

        tracing::subscriber::with_default(subscriber, || {
            Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
        });

        let logs = String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned();
        let line = logs.lines().find(|line| line.contains(SKIPPED));
        assert!(
            line.is_some_and(|line| line.contains("WARN") && line.contains("skipped=2")),
            "schema {schema}: {logs}"
        );
    }
}

/// The warn line of a store with Items whose stored Tier word or signals this build does not read.
const UNREAD: &str = "this build does not read lost their Tier and rating";

/// Task 4a: a schema-5 store whose first Item and its rating hold `word` as their Tier.
fn store_with_tier_word(word: &str) -> TempDir {
    store_with_rating(word, None)
}

/// Task 4b: a schema-5 store whose first Item holds `c2/high` as its Tier and whose rating holds
/// it with the signals `size` of `size`.
fn store_with_size_word(size: &str) -> TempDir {
    let signals = json!({"size": size, "clarity": "named", "novelty": "edit", "risk": "none",
        "tests": "present"});
    store_with_rating("c2/high", Some(signals))
}

/// A schema-5 store whose first Item and its rating hold `word` as their Tier, its rating with
/// `signals` when given.
fn store_with_rating(word: &str, signals: Option<Value>) -> TempDir {
    let dir = store_with_bad_keys(5);
    let path = dir.path().join("store.json");
    let mut saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    saved["skills"] = json!({});
    let items = saved["hud"]["items"].as_object_mut().unwrap();
    let first = items.values_mut().next().unwrap();
    first["history"] = json!({});
    first["tier"] = json!(word);
    first["rating"] = json!({
        "n": 101, "issueType": "Feature", "tier": word, "tierReason": "two files",
        "track": "standard", "trackReason": "the usual way", "copilot": false,
        "design": "none", "designRef": "", "tldr": "Done when it ships.", "links": [],
        "questions": [], "cherryPick": "", "dependsOn": [], "resumeBranch": ""
    });
    if let Some(signals) = signals {
        first["rating"]["signals"] = signals;
    }
    fs::write(&path, saved.to_string()).unwrap();
    dir
}

/// The warn line `UNREAD` names when `dir`'s store opens, if any.
fn unread_line(dir: &TempDir) -> Option<String> {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();

    tracing::subscriber::with_default(subscriber, || {
        Store::open(dir.path(), Arc::new(SystemClock)).unwrap();
    });

    let logs = String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned();
    logs.lines()
        .find(|line| line.contains(UNREAD))
        .map(str::to_owned)
}

/// Task 4a: an Item whose stored Tier word (its own, its rating's) is no Tier loses both and is
/// counted once in the log; the words stored before the routing are read, and log nothing.
#[test]
fn the_stored_tier_words_read_as_none_are_logged() {
    for (word, unread) in [("fable/max", Some(1)), ("sonnet/high", None)] {
        let line = unread_line(&store_with_tier_word(word));
        match unread {
            Some(count) => assert!(
                line.as_ref()
                    .is_some_and(|line| line.contains(&format!("items={count}"))),
                "{word}: {line:?}"
            ),
            None => assert_eq!(line, None, "{word}"),
        }
    }
}

/// Task 4b: a stored rating whose signals hold a word this build does not read loses its Tier and
/// rating as an unknown Tier word does, and is counted in the same line; known words log nothing.
#[test]
fn the_stored_signal_words_read_as_none_are_logged() {
    for (size, unread) in [("huge", Some(1)), ("few", None)] {
        let line = unread_line(&store_with_size_word(size));
        match unread {
            Some(count) => assert!(
                line.as_ref()
                    .is_some_and(|line| line.contains(&format!("items={count}"))),
                "{size}: {line:?}"
            ),
            None => assert_eq!(line, None, "{size}"),
        }
    }
}
