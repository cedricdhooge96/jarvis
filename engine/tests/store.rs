//! The store's behaviour through its public API, against real files in a temp folder.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use jarvis_engine::domain::flow::flow_of;
use jarvis_engine::domain::repo_settings::OtherPrs;
use jarvis_engine::domain::routing::{Clamped, RoutingEvent, RoutingLine};
use jarvis_engine::domain::seeded::{self, FIXTURE_INBOX_IDS, SeededMark};
use jarvis_engine::domain::{
    AssetId, Device, DeviceId, DeviceName, FlowId, Gateway, GatewaySettings, HostConfig, HostKind,
    HostList, HostName, HostSettings, HudState, InboxDoc, InboxId, ItemId, PairedBy, Patch,
    QuestionId, RepoName, Timestamp, Token,
};
use jarvis_engine::helper::clones::default_roots;
use jarvis_engine::store::{AssetMeta, Clock, Fixture, Store, StoreError, SystemClock};
use serde_json::{Value, json};
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn Error>>;

const MIB: usize = 1024 * 1024;

fn fixture(name: &str) -> Result<Fixture, Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(format!("{name}.json"));
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

/// `state` as an older store held it: an older store with work in it opens with the first
/// launch passed at the migration's time (user-flow P5, schema 10), which the store before it
/// had not.
fn opened(state: &HudState) -> HudState {
    assert!(
        state.workspace.setup_passed.is_some(),
        "a store with work in it has passed setup"
    );
    let mut state = state.clone();
    state.workspace.setup_passed = None;
    state
}

/// A store seeded with the `working` fixture, so it is at rev 1.
fn seeded() -> Result<(TempDir, Store), Box<dyn Error>> {
    let dir = TempDir::new()?;
    let store = Store::seed(dir.path(), fixture("working")?)?;
    Ok((dir, store))
}

/// The `working` fixture as a store before schema 10 held it: no `setupPassed`, which the
/// first launch (user-flow P5) added; the fixture itself has it, so the HUD opens on it.
fn working_before_p5() -> Result<Fixture, Box<dyn Error>> {
    let mut working = fixture("working")?;
    working.hud.workspace.setup_passed = None;
    Ok(working)
}

/// A store seeded with [`working_before_p5`], to be rewritten as an older schema.
fn seeded_before_p5() -> Result<(TempDir, Store), Box<dyn Error>> {
    let dir = TempDir::new()?;
    let store = Store::seed(dir.path(), working_before_p5()?)?;
    Ok((dir, store))
}

fn id(text: &str) -> InboxId {
    InboxId::new(text).unwrap()
}

fn settings(max_workers: u8, done_at: &Value) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "settings",
        "usageRules": {"askAbove": max_workers, "holdAbove": 95},
        "at": "2026-10-30T10:00:00.000Z",
        "doneAt": done_at,
        "note": null,
    }))
    .unwrap()
}

fn meta(asset: &str, name: &str) -> AssetMeta {
    AssetMeta {
        id: AssetId::new(asset).unwrap(),
        name: name.to_owned(),
        content_type: "application/pdf".to_owned(),
    }
}

#[test]
fn add_inbox_same_content_twice_is_one_doc() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let first = store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    let second = store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    assert_eq!(second.rev, first.rev, "a resend is not a second commit");
    let snapshot = store.snapshot();
    let count = snapshot
        .inbox
        .keys()
        .filter(|key| key.as_str() == "1-settings-a")
        .count();
    assert_eq!(count, 1);
    Ok(())
}

#[test]
fn add_inbox_same_id_other_content_is_exists() -> TestResult {
    let (_dir, mut store) = seeded()?;
    store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    let outcome = store.add_inbox(id("1-settings-a"), settings(2, &Value::Null));
    assert!(matches!(outcome, Err(StoreError::Exists)), "{outcome:?}");
    Ok(())
}

#[test]
fn add_inbox_with_a_usage_rule_above_100_is_invalid_and_commits_nothing() -> TestResult {
    let (dir, mut store) = seeded()?;
    let before = fs::read(dir.path().join("store.json"))?;
    let outcome = store.add_inbox(id("1-settings-a"), settings(101, &Value::Null));
    assert!(
        matches!(outcome, Err(StoreError::Invalid(_))),
        "{outcome:?}"
    );
    assert_eq!(store.rev(), 1);
    assert_eq!(fs::read(dir.path().join("store.json"))?, before);
    Ok(())
}

#[test]
fn seed_with_a_worker_cap_of_0_is_invalid() -> TestResult {
    let dir = TempDir::new()?;
    let mut source = fixture("working")?;
    source.inbox.push(serde_json::from_value(json!({
        "id": "1-settings-zero", "kind": "settings", "usageRules": {"askAbove": 101, "holdAbove": 95},
        "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null,
    }))?);
    let outcome = Store::seed(dir.path(), source);
    assert!(
        matches!(outcome, Err(StoreError::Invalid(_))),
        "{:?}",
        outcome.err()
    );
    Ok(())
}

#[test]
fn withdraw_done_settings_is_taken() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let done = settings(3, &json!("2026-10-30T10:01:00.000Z"));
    store.add_inbox(id("1-settings-a"), done)?;
    let outcome = store.withdraw(&id("1-settings-a"));
    assert!(matches!(outcome, Err(StoreError::Taken)), "{outcome:?}");
    Ok(())
}

#[test]
fn withdraw_undone_doc_removes_it() -> TestResult {
    let (_dir, mut store) = seeded()?;
    store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    store.withdraw(&id("1-settings-a"))?;
    assert!(!store.snapshot().inbox.contains_key(&id("1-settings-a")));
    Ok(())
}

#[test]
fn withdraw_unknown_doc_is_not_found() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let outcome = store.withdraw(&id("nope"));
    assert!(matches!(outcome, Err(StoreError::NotFound)), "{outcome:?}");
    Ok(())
}

#[test]
fn commit_raises_rev_by_one() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let before = store.rev();
    let commit = store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    assert_eq!(commit.rev, before + 1);
    assert_eq!(store.rev(), before + 1);
    Ok(())
}

#[test]
fn rev_survives_reopen() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    let rev = store.rev();
    drop(store);
    let reopened = Store::open(dir.path(), clock())?;
    assert_eq!(reopened.rev(), rev);
    assert!(reopened.snapshot().inbox.contains_key(&id("1-settings-a")));
    Ok(())
}

#[test]
fn stale_tmp_is_removed_and_old_store_kept() -> TestResult {
    let (dir, store) = seeded()?;
    let expected = store.snapshot();
    drop(store);
    let tmp = dir.path().join("store.json.tmp");
    fs::write(&tmp, b"{ half a commit")?;
    let reopened = Store::open(dir.path(), clock())?;
    assert!(!tmp.exists(), "the stale temp file must be removed");
    assert_eq!(reopened.snapshot(), expected);
    Ok(())
}

#[test]
fn corrupt_store_is_unreadable_and_bytes_unchanged() -> TestResult {
    let dir = TempDir::new()?;
    let path = dir.path().join("store.json");
    fs::write(&path, b"{\"schema\": 1, \"rev\": ")?;
    let outcome = Store::open(dir.path(), clock());
    assert!(
        matches!(&outcome, Err(StoreError::Unreadable { path: named, reason }) if named == &path && reason.contains("EOF")),
        "{:?}",
        outcome.err()
    );
    assert_eq!(fs::read(&path)?, b"{\"schema\": 1, \"rev\": ");
    Ok(())
}

/// A store of a newer engine's schema is unreadable (exit 4) and left as it is: going back to
/// an older build means moving the file aside, not a downgrade.
#[test]
fn an_engine_refuses_schema_14() -> TestResult {
    let dir = TempDir::new()?;
    let path = dir.path().join("store.json");
    let original = br#"{"schema": 14, "rev": 8}"#;
    fs::write(&path, original)?;
    let outcome = Store::open(dir.path(), clock());
    assert!(
        matches!(&outcome, Err(StoreError::Unreadable { reason, .. }) if reason == "schema 14, not 13"),
        "{:?}",
        outcome.err()
    );
    assert_eq!(fs::read(&path)?, original);
    Ok(())
}

/// The hosts a first start makes: the `local` host, named after the machine, with the usual
/// clone folders of this user's home that exist.
fn first_start_hosts() -> HostList {
    let roots = std::env::home_dir()
        .map(|home| default_roots(&home))
        .unwrap_or_default();
    HostList::first_start(roots)
}

#[test]
fn a_schema_1_store_migrates_with_the_local_host() -> TestResult {
    let (dir, store) = seeded_before_p5()?;
    let path = dir.path().join("store.json");
    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    old["schema"] = json!(1);
    old.as_object_mut().unwrap().remove("hosts");
    fs::write(&path, serde_json::to_vec(&old)?)?;
    let before = store.snapshot();
    drop(store);

    let mut store = Store::open(dir.path(), clock())?;
    let snapshot = store.snapshot();
    assert_eq!(snapshot.hosts, first_start_hosts());
    let local = &snapshot.hosts.as_slice()[0];
    assert_eq!(local.name, HostName::this_machine());
    assert_eq!(local.kind, HostKind::Local);
    assert_eq!(
        (snapshot.rev, &opened(&snapshot.state)),
        (before.rev, &before.state)
    );
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], 1, "opening writes nothing");

    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["hosts"], serde_json::to_value(first_start_hosts())?);
    Ok(())
}

/// The inbox id of the `chase` command doc a store from before Plan 3C holds.
const CHASE_DOC: &str = "1793353500000-command-chase";
/// The inbox id of the `retry` command doc beside it, which stays.
const RETRY_DOC: &str = "1793353500000-command-retry";

/// The seeded `working` store rewritten as a store from before Plan 3C: a `chase` and a `retry`
/// command doc in its inbox, every Item `chased`, and a Run and a start doc with a chase toggle.
/// Returns the file's inbox ids but the `chase` doc's, and the state it must open with.
fn store_from_before_3c(schema: u32) -> Result<(TempDir, Vec<String>, HudState), Box<dyn Error>> {
    let (dir, store) = seeded_before_p5()?;
    let state = store.snapshot().state.clone();
    drop(store);
    let path = dir.path().join("store.json");
    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    old["schema"] = json!(schema);
    let command = |kind: &str| {
        json!({"kind": "command", "type": kind, "item": "acme-demo-101",
            "at": "2026-10-28T09:35:00Z", "doneAt": null, "note": null})
    };
    old["inbox"][CHASE_DOC] = command("chase");
    old["inbox"][RETRY_DOC] = command("retry");
    old["inbox"]["1793353500000-start-ab12"] = json!({
        "kind": "start", "scope": {"type": "epic", "ref": "acme/demo#100"},
        "toggles": {"chase": true, "copilot": false}, "maxWorkers": 2,
        "at": "2026-10-28T09:20:00Z", "doneAt": "2026-10-28T09:21:00Z", "note": null,
    });
    old["hud"]["workspace"]["batches"]["run"]["toggles"] = json!({"chase": true, "copilot": false});
    for item in old["hud"]["items"].as_object_mut().unwrap().values_mut() {
        item["chased"] = json!(true);
        item["chaseQueued"] = json!(true);
    }
    old.as_object_mut().unwrap().remove("skills");
    if schema == 1 {
        old.as_object_mut().unwrap().remove("hosts");
    }
    fs::write(&path, serde_json::to_vec(&old)?)?;
    let kept = old["inbox"]
        .as_object()
        .unwrap()
        .keys()
        // The chase doc goes (schema 3), and the taken `start` doc (schema 8).
        .filter(|key| *key != CHASE_DOC && *key != "1793353500000-start-ab12")
        .cloned()
        .collect();
    Ok((dir, kept, state))
}

fn inbox_ids(store_file: &Value) -> Vec<String> {
    store_file["inbox"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

#[test]
fn a_schema_2_store_opens_without_its_chase_command_docs() -> TestResult {
    let (dir, kept, state) = store_from_before_3c(2)?;
    let path = dir.path().join("store.json");
    let bytes = fs::read(&path)?;

    let mut store = Store::open(dir.path(), clock())?;

    let snapshot = store.snapshot();
    assert_eq!(opened(&snapshot.state), state, "the rest is unchanged");
    assert_eq!(snapshot.rev, 1);
    assert!(!snapshot.inbox.contains_key(&id(CHASE_DOC)));
    assert!(snapshot.inbox.contains_key(&id(RETRY_DOC)));
    assert_eq!(fs::read(&path)?, bytes, "opening writes nothing");

    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let mut expected = kept;
    expected.push("1793353560000-settings-ab12".to_owned());
    expected.sort();
    assert_eq!(inbox_ids(&on_disk), expected);
    Ok(())
}

#[test]
fn a_schema_1_store_reaches_schema_7() -> TestResult {
    let (dir, kept, state) = store_from_before_3c(1)?;
    let path = dir.path().join("store.json");

    let mut store = Store::open(dir.path(), clock())?;

    let snapshot = store.snapshot();
    assert_eq!(opened(&snapshot.state), state);
    assert_eq!(snapshot.hosts, first_start_hosts());
    assert!(!snapshot.inbox.contains_key(&id(CHASE_DOC)));

    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], 13);
    assert!(
        on_disk.get("skills").is_none(),
        "the skills went into the flows (P4)"
    );
    assert_eq!(on_disk["hosts"], serde_json::to_value(first_start_hosts())?);
    assert_eq!(
        on_disk["gateway"],
        serde_json::to_value(Gateway::default())?
    );
    let mut expected = kept;
    expected.push("1793353560000-settings-ab12".to_owned());
    expected.sort();
    assert_eq!(inbox_ids(&on_disk), expected);
    Ok(())
}

#[test]
fn a_stored_chased_field_and_chase_toggle_are_ignored() -> TestResult {
    let (dir, _kept, state) = store_from_before_3c(2)?;
    let path = dir.path().join("store.json");

    let mut store = Store::open(dir.path(), clock())?;
    assert_eq!(opened(&store.snapshot().state), state);
    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;

    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    // R20: a batch's toggles (the chase and Copilot switches) are read and dropped.
    assert_eq!(
        on_disk["hud"]["workspace"]["batches"]["run"].get("toggles"),
        None
    );
    assert_eq!(
        on_disk["inbox"].get("1793353500000-start-ab12"),
        None,
        "a taken start doc goes with schema 8"
    );
    for item in on_disk["hud"]["items"].as_object().unwrap().values() {
        assert_eq!(item.get("chased"), None);
    }
    Ok(())
}

#[test]
fn the_next_commit_writes_schema_7() -> TestResult {
    let (dir, store) = seeded()?;
    let path = dir.path().join("store.json");
    drop(store);
    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    old["schema"] = json!(2);
    fs::write(&path, serde_json::to_vec(&old)?)?;

    let mut store = Store::open(dir.path(), clock())?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], 2, "opening writes nothing");

    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], 13);
    Ok(())
}

/// Schema 4: a store from before the bundled skills opens, and writes nothing until its next
/// commit, which writes schema 9 with no `skills` (user-flow P4: the skills moved into the
/// flows).
#[test]
fn a_schema_4_store_opens_with_no_skill_overrides() -> TestResult {
    let (dir, store) = seeded_before_p5()?;
    let state = store.snapshot().state.clone();
    drop(store);
    let path = dir.path().join("store.json");
    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    old["schema"] = json!(4);
    old.as_object_mut().unwrap().remove("skills");
    fs::write(&path, serde_json::to_vec(&old)?)?;
    let bytes = fs::read(&path)?;

    let mut store = Store::open(dir.path(), clock())?;

    assert_eq!(opened(&store.snapshot().state), state);
    assert_eq!(fs::read(&path)?, bytes, "opening writes nothing");
    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], 13);
    assert!(on_disk.get("skills").is_none());
    Ok(())
}

/// Review Focus 7: the e2e seeds' shape (`e2e-app/scenarios.mjs`' `storeWithLocalHost`, schema 3:
/// no `gateway`, no `skills`, rev 0) opens at schema 7 with the gateway off and no override.
#[test]
fn a_schema_3_store_reaches_schema_7() -> TestResult {
    let dir = TempDir::new()?;
    let path = dir.path().join("store.json");
    let local = json!({"name": "This machine", "kind": {"type": "local"},
        "settings": {"claudePath": null, "ghPath": null, "cloneRoots": []}});
    fs::write(
        &path,
        serde_json::to_vec(&json!({"schema": 3, "rev": 0,
            "hud": {"run": null, "items": {}, "questions": {}}, "inbox": {}, "assets": {},
            "profiles": [], "hosts": [local]}))?,
    )?;

    let mut store = Store::open(dir.path(), clock())?;

    assert_eq!(store.gateway(), &Gateway::default());
    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], 13);
    assert!(on_disk.get("skills").is_none());
    assert_eq!(
        on_disk["gateway"],
        json!({"settings": {"enabled": false, "port": 18765}, "pairByItself": true,
            "devices": []})
    );
    Ok(())
}

/// The rater's object for Item `n` as a store written before the routing holds it: its Tier
/// one of the three words of the time.
fn stored_rating(n: u32, tier: &str) -> Value {
    json!({
        "n": n, "issueType": "Feature", "tier": tier, "tierReason": "two files",
        "track": "standard", "trackReason": "the usual way", "copilot": false,
        "design": "none", "designRef": "", "tldr": "What the issue asks. Done when it ships.",
        "links": [], "questions": [], "cherryPick": "", "dependsOn": [], "resumeBranch": ""
    })
}

/// A store as the build before the routing wrote it (Task 4a), at today's schema: the three Tier words
/// of the time on the Items and their ratings, and one word that is neither a cell nor one of
/// them (a hand edit, or a later build's).
fn store_with_old_tier_words() -> Result<(TempDir, Vec<u8>), Box<dyn Error>> {
    let (dir, store) = seeded()?;
    drop(store);
    let path = dir.path().join("store.json");
    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(old["schema"], 13);
    let items = old["hud"]["items"].as_object_mut().unwrap();
    for (id, n, word) in [
        ("acme-demo-102", 102, "sonnet/medium"),
        ("acme-demo-105", 105, "sonnet/high"),
        ("acme-demo-111", 111, "opus/medium"),
        ("acme-demo-101", 101, "fable/max"),
    ] {
        items[id]["tier"] = json!(word);
        items[id]["rating"] = stored_rating(n, word);
    }
    let bytes = serde_json::to_vec(&old)?;
    fs::write(&path, &bytes)?;
    Ok((dir, bytes))
}

/// Task 4a: a store written before the routing opens, and each Item shows the Tier it had, as
/// its cell on the wire: `sonnet/medium` is `c2/medium`, `sonnet/high` `c2/high`,
/// `opus/medium` `c3/medium`. No migration: the schema stays and opening writes nothing.
#[test]
fn a_store_with_the_old_tier_words_opens_with_the_same_tiers_as_cells() -> TestResult {
    let (dir, bytes) = store_with_old_tier_words()?;

    let store = Store::open(dir.path(), clock())?;

    let state = serde_json::to_value(&store.snapshot().state)?;
    for (id, cell) in [
        ("acme-demo-102", "c2/medium"),
        ("acme-demo-105", "c2/high"),
        ("acme-demo-111", "c3/medium"),
    ] {
        assert_eq!(state["items"][id]["tier"], cell, "{id}");
        assert_eq!(state["items"][id]["rating"]["tier"], cell, "{id}");
    }
    assert_eq!(
        fs::read(dir.path().join("store.json"))?,
        bytes,
        "opening writes nothing"
    );
    Ok(())
}

/// Task 4a: a stored Tier word that is neither a cell nor one of the three old words reads as
/// none (the Item and its rating), so the Item is rated again; the store still opens (never
/// exit 4), and the next commit writes the cells.
#[test]
fn an_unknown_stored_tier_word_reads_as_none_and_the_store_opens() -> TestResult {
    let (dir, _) = store_with_old_tier_words()?;

    let mut store = Store::open(dir.path(), clock())?;

    let state = serde_json::to_value(&store.snapshot().state)?;
    let unknown = &state["items"]["acme-demo-101"];
    assert_eq!(unknown.get("tier"), None);
    assert_eq!(unknown.get("rating"), None);
    store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(dir.path().join("store.json"))?)?;
    assert_eq!(on_disk["schema"], 13);
    assert_eq!(on_disk["hud"]["items"]["acme-demo-105"]["tier"], "c2/high");
    assert_eq!(
        on_disk["hud"]["items"]["acme-demo-105"]["rating"]["tier"],
        "c2/high"
    );
    assert_eq!(on_disk["hud"]["items"]["acme-demo-101"].get("tier"), None);
    Ok(())
}

/// Task 4b: a stored `repoSettings` doc naming a step the ladder no longer holds (a later
/// build's, or a hand edit) reads as that setting left out, its default; the store opens
/// (never exit 4), the doc's other values kept. A request naming one stays refused.
#[test]
fn a_store_with_an_unknown_floor_opens_with_the_default_floor() -> TestResult {
    let (dir, store) = seeded()?;
    drop(store);
    let path = dir.path().join("store.json");
    let mut file: Value = serde_json::from_slice(&fs::read(&path)?)?;
    file["inbox"]["1793353560000-repoSettings-ab12"] = json!({
        "kind": "repoSettings", "repo": "acme/demo", "workerFloor": "c5/medium",
        "workerCeiling": "c2/high",
        "at": "2026-11-12T09:00:00Z", "doneAt": "2026-11-12T09:00:01Z", "note": null
    });
    fs::write(&path, serde_json::to_vec(&file)?)?;

    let store = Store::open(dir.path(), clock())?;

    let inbox = serde_json::to_value(&store.snapshot().inbox)?;
    let doc = &inbox["1793353560000-repoSettings-ab12"];
    assert_eq!(doc.get("workerFloor"), None, "{doc}");
    assert_eq!(doc["workerCeiling"], json!("c2/high"), "{doc}");
    Ok(())
}

/// Whole-branch review M14: the same for the rater's words. User-flow P4: they live in the
/// flows' shared step 2 now, so a schema 8 store's `repoSettings` doc naming a `raterClass`,
/// `raterEffort` or `raterAccess` this build does not know migrates with that value left out
/// (the built-in rater's), its known values kept, never an unreadable store.
#[test]
fn a_store_with_unknown_rater_words_opens_with_their_defaults() -> TestResult {
    let (dir, store) = seeded()?;
    drop(store);
    let path = dir.path().join("store.json");
    let mut file: Value = serde_json::from_slice(&fs::read(&path)?)?;
    file["schema"] = json!(8);
    file["inbox"]["1793353560000-repoSettings-ab13"] = json!({
        "kind": "repoSettings", "repo": "acme/demo", "raterClass": "c9",
        "raterEffort": "ultra", "raterAccess": "everything", "otherPRs": "showOnly",
        "at": "2026-11-12T09:00:00Z", "doneAt": "2026-11-12T09:00:01Z", "note": null
    });
    fs::write(&path, serde_json::to_vec(&file)?)?;

    let store = Store::open(dir.path(), clock())?;

    let snapshot = store.snapshot();
    let feature = FlowId::new("feature")?;
    let migrated = flow_of(&snapshot.state, &snapshot.inbox, "acme/demo", &feature);
    let built_in = flow_of(&snapshot.state, &BTreeMap::new(), "acme/demo", &feature);
    assert_eq!(migrated.rater(), built_in.rater());
    assert_eq!(migrated.other_prs(), OtherPrs::ShowOnly);
    Ok(())
}

/// Task 4b: a stored rating whose `signals` hold a word no signal takes reads as no rating, as
/// an unknown Tier word does: the store opens, and the Item is rated again.
#[test]
fn a_stored_rating_with_an_unknown_signal_word_opens_and_is_rated_again() -> TestResult {
    let (dir, store) = seeded()?;
    drop(store);
    let path = dir.path().join("store.json");
    let mut file: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let mut rating = stored_rating(105, "c2/high");
    rating["signals"] = json!({"size": "huge", "clarity": "named", "novelty": "edit",
        "risk": "none", "tests": "present"});
    file["hud"]["items"]["acme-demo-105"]["tier"] = json!("c2/high");
    file["hud"]["items"]["acme-demo-105"]["rating"] = rating;
    fs::write(&path, serde_json::to_vec(&file)?)?;

    let store = Store::open(dir.path(), clock())?;

    let state = serde_json::to_value(&store.snapshot().state)?;
    let item = &state["items"]["acme-demo-105"];
    assert_eq!(item.get("tier"), None, "{item}");
    assert_eq!(item.get("rating"), None, "{item}");
    Ok(())
}

/// Every store on disk reaches this schema through the migration, and the Items keep the
/// dispatch order the file holds (`HudState.items`): a `Value`'s objects would sort them.
#[test]
fn a_migrated_store_keeps_its_items_in_the_files_order() -> TestResult {
    let source = fixture("working")?;
    let item = serde_json::to_string(source.hud.items.values().next().unwrap())?;
    let chase_doc = r#"{"kind": "command", "type": "chase", "item": "acme-demo-9",
        "at": "2026-10-28T09:35:00Z", "doneAt": null, "note": null}"#;
    let hosts = serde_json::to_string(&first_start_hosts())?;
    let gateway = serde_json::to_string(&Gateway::default())?;
    for (schema, inbox) in [
        (5, String::new()),
        (4, String::new()),
        (3, String::new()),
        (2, String::new()),
        (2, format!(r#""{CHASE_DOC}": {chase_doc}"#)),
        (1, format!(r#""{CHASE_DOC}": {chase_doc}"#)),
    ] {
        let dir = TempDir::new()?;
        let hosts = match schema {
            1 => String::new(),
            4 => format!(r#", "hosts": {hosts}, "gateway": {gateway}"#),
            5 => format!(r#", "hosts": {hosts}, "gateway": {gateway}, "skills": {{}}"#),
            _ => format!(r#", "hosts": {hosts}"#),
        };
        fs::write(
            dir.path().join("store.json"),
            format!(
                r#"{{"schema": {schema}, "rev": 7, "inbox": {{{inbox}}}, "assets": {{}}, "profiles": []{hosts},
                "hud": {{"run": null, "questions": {{}},
                    "items": {{"acme-demo-9": {item}, "acme-demo-10": {item}, "acme-demo-8": {item}}}}}}}"#
            ),
        )?;

        let store = Store::open(dir.path(), clock())?;

        let snapshot = store.snapshot();
        let order: Vec<&str> = snapshot.state.items.keys().map(ItemId::as_str).collect();
        assert_eq!(
            order,
            ["acme-demo-9", "acme-demo-10", "acme-demo-8"],
            "schema {schema}, inbox {inbox}"
        );
    }
    Ok(())
}

/// The seeded store rewritten as one of `schema`, from before the gateway: no `gateway` and no
/// `skills` key (and, for schema 1, no `hosts`).
fn store_before_the_gateway(schema: u32) -> Result<(TempDir, HudState), Box<dyn Error>> {
    let (dir, store) = seeded_before_p5()?;
    let state = store.snapshot().state.clone();
    drop(store);
    let path = dir.path().join("store.json");
    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    old["schema"] = json!(schema);
    let fields = old.as_object_mut().unwrap();
    fields.remove("gateway");
    fields.remove("skills");
    if schema == 1 {
        fields.remove("hosts");
    }
    fs::write(&path, serde_json::to_vec(&old)?)?;
    Ok((dir, state))
}

/// Schema 3 to 4, and every older schema through it: the gateway off, on its default port,
/// with no device; the next commit writes schema 7.
#[test]
fn a_store_of_each_older_schema_opens_with_the_gateway_off_and_no_device() -> TestResult {
    for schema in [3, 2, 1] {
        let (dir, state) = store_before_the_gateway(schema)?;
        let path = dir.path().join("store.json");
        let bytes = fs::read(&path)?;

        let mut store = Store::open(dir.path(), clock())?;

        let snapshot = store.snapshot();
        assert_eq!(snapshot.gateway, Gateway::default(), "schema {schema}");
        assert_eq!(opened(&snapshot.state), state, "schema {schema}");
        assert_eq!(
            fs::read(&path)?,
            bytes,
            "schema {schema}: opening writes nothing"
        );
        store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
        let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
        assert_eq!(on_disk["schema"], 13, "schema {schema}");
        assert_eq!(
            on_disk["gateway"],
            json!({"settings": {"enabled": false, "port": 18765}, "pairByItself": true,
                "devices": []}),
            "schema {schema}"
        );
    }
    Ok(())
}

#[test]
fn a_new_and_a_seeded_store_hold_the_gateway_off() -> TestResult {
    let dir = TempDir::new()?;
    assert_eq!(
        Store::open(dir.path(), clock())?.gateway(),
        &Gateway::default()
    );
    let (_dir, store) = seeded()?;
    assert_eq!(store.gateway(), &Gateway::default());
    Ok(())
}

fn device(id: &str, token: &Token, at: &str) -> Device {
    Device {
        id: DeviceId::new(id).unwrap(),
        name: DeviceName::new("Pixel 9").unwrap(),
        paired_by: PairedBy::Code,
        token_hash: token.hash(),
        paired_at: Timestamp::new(at).unwrap(),
        last_seen_at: Timestamp::new(at).unwrap(),
    }
}

#[test]
fn set_gateway_commits_the_settings() -> TestResult {
    let (dir, mut store) = seeded()?;
    let settings = GatewaySettings::new(true, 18800)?;

    let commit = store.set_gateway(settings, None)?;

    assert_eq!(commit.rev, 2);
    let reopened = Store::open(dir.path(), clock())?;
    assert_eq!(reopened.gateway().settings, settings);
    Ok(())
}

/// The store keeps a device's token only as its SHA-256: the token's text is nowhere on disk.
#[test]
fn a_paired_device_is_stored_with_its_token_only_hashed() -> TestResult {
    let (dir, mut store) = seeded()?;
    let token = Token::from_bytes([0x5a; 32]);

    store.pair_device(device(
        "00000000000000a1",
        &token,
        "2026-11-09T12:00:00.000Z",
    ))?;

    let text = fs::read_to_string(dir.path().join("store.json"))?;
    assert!(!text.contains(token.as_str()), "the token is not stored");
    assert!(text.contains(token.hash().as_str()), "its hash is");
    let reopened = Store::open(dir.path(), clock())?;
    assert_eq!(reopened.gateway().devices.len(), 1);
    Ok(())
}

#[test]
fn a_revoked_device_leaves_no_hash_on_disk() -> TestResult {
    let (dir, mut store) = seeded()?;
    let token = Token::from_bytes([0x5a; 32]);
    let kept = Token::from_bytes([0x6b; 32]);
    store.pair_device(device(
        "00000000000000a1",
        &token,
        "2026-11-09T12:00:00.000Z",
    ))?;
    store.pair_device(device(
        "00000000000000a2",
        &kept,
        "2026-11-09T12:00:00.000Z",
    ))?;

    store.revoke_device(&DeviceId::new("00000000000000a1")?)?;

    let text = fs::read_to_string(dir.path().join("store.json"))?;
    assert!(!text.contains(token.hash().as_str()));
    assert!(text.contains(kept.hash().as_str()));
    assert!(matches!(
        store.revoke_device(&DeviceId::new("00000000000000a1")?),
        Err(StoreError::NotFound)
    ));
    Ok(())
}

/// Ruling RB-4: a sight commits only when the stored `lastSeenAt` is over 60 s old.
#[test]
fn a_device_seen_commits_at_most_once_a_minute() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let token = Token::from_bytes([0x5a; 32]);
    let id = DeviceId::new("00000000000000a1")?;
    store.pair_device(device(id.as_str(), &token, "2026-11-09T12:00:00.000Z"))?;
    let rev = store.rev();

    let early = store.device_seen(&id, &Timestamp::new("2026-11-09T12:00:30.000Z")?)?;
    assert_eq!((early, store.rev()), (None, rev));
    let late = store.device_seen(&id, &Timestamp::new("2026-11-09T12:01:30.000Z")?)?;
    assert_eq!(late.map(|commit| commit.rev), Some(rev + 1));
    assert_eq!(
        store.gateway().devices[0].last_seen_at,
        Timestamp::new("2026-11-09T12:01:30.000Z")?
    );
    Ok(())
}

#[test]
fn set_hosts_commits_the_list_and_advance_raises_rev_without_writing() -> TestResult {
    let (dir, mut store) = seeded()?;
    let mut hosts = first_start_hosts().as_slice().to_vec();
    hosts.push(HostConfig {
        name: HostName::new("acme-box")?,
        kind: HostKind::Ssh {
            alias: "acme-box".to_owned(),
        },
        settings: HostSettings::default(),
    });
    let list = HostList::new(hosts)?;
    let commit = store.set_hosts(list.clone())?;
    assert_eq!(commit.rev, 2);
    let path = dir.path().join("store.json");
    let bytes = fs::read(&path)?;

    let advanced = store.advance();
    assert_eq!(advanced.rev, 3);
    assert_eq!(store.snapshot().rev, 3);
    assert_eq!(fs::read(&path)?, bytes, "a live fact writes nothing");

    let next = store.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    assert_eq!(next.rev, 4, "the next commit goes on from the raised rev");
    let reopened = Store::open(dir.path(), clock())?;
    assert_eq!(reopened.rev(), 4);
    assert_eq!(reopened.snapshot().hosts, list);
    Ok(())
}

/// `qaAddress` came after schema 3: a store written before it reads with no address, and no bump.
#[test]
fn a_stored_host_without_a_qa_address_reads_none_at_the_same_schema() -> TestResult {
    let (dir, mut store) = seeded()?;
    let path = dir.path().join("store.json");
    let mut hosts = first_start_hosts().as_slice().to_vec();
    hosts.push(HostConfig {
        name: HostName::new("acme-box")?,
        kind: HostKind::Ssh {
            alias: "acme-box".to_owned(),
        },
        settings: HostSettings {
            qa_address: Some("acme-box.ts.net".to_owned()),
            ..HostSettings::default()
        },
    });
    store.set_hosts(HostList::new(hosts)?)?;
    drop(store);

    let mut old: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let schema = old["schema"].clone();
    assert_eq!(old["hosts"][1]["settings"]["qaAddress"], "acme-box.ts.net");
    for host in old["hosts"].as_array_mut().unwrap() {
        host["settings"]
            .as_object_mut()
            .unwrap()
            .remove("qaAddress");
    }
    fs::write(&path, serde_json::to_vec(&old)?)?;

    let mut reopened = Store::open(dir.path(), clock())?;
    let snapshot = reopened.snapshot();
    assert!(
        snapshot
            .hosts
            .as_slice()
            .iter()
            .all(|host| host.settings.qa_address.is_none())
    );
    reopened.add_inbox(id("1793353560000-settings-ab12"), settings(2, &Value::Null))?;
    let on_disk: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(on_disk["schema"], schema, "no bump");
    assert!(on_disk["hosts"][1]["settings"]["qaAddress"].is_null());
    Ok(())
}

#[test]
fn open_of_an_empty_folder_starts_at_rev_0() -> TestResult {
    let dir = TempDir::new()?;
    let store = Store::open(&dir.path().join("fresh"), clock())?;
    assert_eq!(store.rev(), 0);
    assert_eq!(store.snapshot().state, HudState::default());
    assert_eq!(store.snapshot().hosts, first_start_hosts());
    Ok(())
}

#[test]
fn put_asset_19_9_mib_round_trips() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let size = 20 * MIB - 100 * 1024;
    let bytes: Vec<u8> = (0..size)
        .map(|index| u8::try_from(index % 251).unwrap())
        .collect();
    let (record, commit) = store.put_asset(meta("a1", "big.pdf"), &bytes)?;
    assert_eq!(record.size_bytes, size as u64);
    assert_eq!(commit.rev, store.rev());
    let (content_type, read_back) = store.get_asset(&AssetId::new("a1")?)?;
    assert_eq!(content_type, "application/pdf");
    assert!(read_back == bytes, "the bytes differ");
    Ok(())
}

#[test]
fn put_asset_of_exactly_20_mib_is_accepted() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let bytes = vec![7u8; 20 * MIB];
    store.put_asset(meta("a1", "edge.bin"), &bytes)?;
    Ok(())
}

#[test]
fn put_asset_over_20_mib_is_too_large() -> TestResult {
    let (dir, mut store) = seeded()?;
    let before = store.rev();
    let bytes = vec![0u8; 20 * MIB + 1];
    let outcome = store.put_asset(meta("a1", "huge.bin"), &bytes);
    assert!(matches!(outcome, Err(StoreError::TooLarge)));
    assert_eq!(store.rev(), before, "a refused file is not a commit");
    assert!(!dir.path().join("assets/a1").exists());
    Ok(())
}

#[test]
fn asset_name_keeps_unicode() -> TestResult {
    let (dir, mut store) = seeded()?;
    let (record, _) = store.put_asset(meta("a1", "résumé 📎.pdf"), b"%PDF")?;
    assert_eq!(record.name, "résumé 📎.pdf");
    let saved: Value = serde_json::from_str(&fs::read_to_string(dir.path().join("store.json"))?)?;
    assert_eq!(saved["assets"]["a1"]["name"], "résumé 📎.pdf");
    Ok(())
}

#[test]
fn put_asset_resend_is_ok_and_rev_unchanged() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let (first, put) = store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    let (again, resent) = store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    assert_eq!((again, resent.rev), (first, put.rev));
    assert_eq!(store.rev(), put.rev, "a resend is no commit");
    Ok(())
}

#[test]
fn put_asset_other_bytes_under_the_same_id_is_exists_and_bytes_unchanged() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    let before = store.rev();
    let outcome = store.put_asset(meta("a1", "x.pdf"), b"%PDX");
    assert!(matches!(outcome, Err(StoreError::Exists)), "{outcome:?}");
    assert_eq!(fs::read(dir.path().join("assets/a1"))?, b"%PDF");
    assert_eq!(store.rev(), before);
    Ok(())
}

#[test]
fn put_asset_other_name_or_type_under_the_same_id_is_exists() -> TestResult {
    let (_dir, mut store) = seeded()?;
    store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    let renamed = store.put_asset(meta("a1", "y.pdf"), b"%PDF");
    let mut retyped = meta("a1", "x.pdf");
    retyped.content_type = "text/plain".to_owned();
    let retyped = store.put_asset(retyped, b"%PDF");
    assert!(matches!(renamed, Err(StoreError::Exists)), "{renamed:?}");
    assert!(matches!(retyped, Err(StoreError::Exists)), "{retyped:?}");
    Ok(())
}

fn request_attaching(asset: &str) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "request", "type": "text", "repo": null, "text": "see the file",
        "attachments": [{"id": asset, "name": "x.pdf", "contentType": "application/pdf", "sizeBytes": 4}],
        "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null,
    }))
    .unwrap()
}

#[test]
fn delete_of_an_asset_an_inbox_doc_names_is_taken_and_the_bytes_stay() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    store.add_inbox(id("1793353560000-request-a1"), request_attaching("a1"))?;
    let before = store.rev();
    let outcome = store.delete_asset(&AssetId::new("a1")?);
    assert!(matches!(outcome, Err(StoreError::Taken)), "{outcome:?}");
    assert_eq!(fs::read(dir.path().join("assets/a1"))?, b"%PDF");
    assert_eq!(store.rev(), before);
    Ok(())
}

#[test]
fn delete_of_an_asset_no_inbox_doc_names_removes_it() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    store.put_asset(meta("a2", "y.pdf"), b"%PDF")?;
    store.add_inbox(id("1793353560000-request-a2"), request_attaching("a2"))?;
    let (removed, _) = store.delete_asset(&AssetId::new("a1")?)?;
    assert!(removed);
    assert!(!dir.path().join("assets/a1").exists());
    Ok(())
}

/// Ruling T12: a current-schema store is parsed once, typed, with no `Value` of it first: a
/// `Value` refuses a number out of the `f64` range, which a typed read skips in a field it
/// does not know without reading the number.
#[test]
fn a_current_schema_store_is_parsed_once() -> TestResult {
    let (dir, store) = seeded()?;
    let path = dir.path().join("store.json");
    let rev = store.rev();
    drop(store);
    let mut saved = fs::read_to_string(&path)?;
    assert!(saved.starts_with('{'));
    saved.insert_str(1, r#""huge": 1e400, "#);
    fs::write(&path, saved)?;

    let reopened = Store::open(dir.path(), clock())?;

    assert_eq!(reopened.rev(), rev);
    Ok(())
}

#[test]
fn get_unknown_asset_is_not_found() -> TestResult {
    let (_dir, store) = seeded()?;
    let outcome = store.get_asset(&AssetId::new("ghost")?);
    assert!(matches!(outcome, Err(StoreError::NotFound)));
    Ok(())
}

#[test]
fn delete_asset_removes_bytes_and_a_second_delete_reports_false() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    let (removed, commit) = store.delete_asset(&AssetId::new("a1")?)?;
    assert!(removed);
    assert_eq!(commit.rev, store.rev());
    assert!(!dir.path().join("assets/a1").exists());
    let (removed_again, again) = store.delete_asset(&AssetId::new("a1")?)?;
    assert!(!removed_again);
    assert_eq!(again.rev, store.rev(), "nothing to delete is no commit");
    Ok(())
}

#[test]
fn assets_survive_reopen() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.put_asset(meta("a1", "x.pdf"), b"%PDF")?;
    drop(store);
    let reopened = Store::open(dir.path(), clock())?;
    let (content_type, bytes) = reopened.get_asset(&AssetId::new("a1")?)?;
    assert_eq!(
        (content_type.as_str(), bytes.as_slice()),
        ("application/pdf", &b"%PDF"[..])
    );
    Ok(())
}

#[test]
fn seed_starts_at_rev_1_with_fixture_clock() -> TestResult {
    let dir = TempDir::new()?;
    let source = fixture("working")?;
    let now = source.now.clone();
    let store = Store::seed(dir.path(), source)?;
    assert_eq!(store.rev(), 1);
    assert_eq!(store.now(), now);
    assert_eq!(store.now().as_str(), "2026-10-30T10:00:00.000Z");
    Ok(())
}

#[test]
fn seed_keeps_the_fixture_state() -> TestResult {
    let dir = TempDir::new()?;
    let source = fixture("working")?;
    let store = Store::seed(dir.path(), source.clone())?;
    let snapshot = store.snapshot();
    let mut marked = source.hud.clone();
    marked.seeded = Some(SeededMark::of(
        &source.hud,
        source.inbox.iter().map(|entry| &entry.id),
    ));
    assert_eq!(snapshot.state, marked);
    Ok(())
}

/// Issue #15: a seed marks each inbox doc, Item, Question and batch it wrote.
#[test]
fn a_seed_marks_what_it_wrote() -> TestResult {
    let (_dir, store) = seeded()?;
    let mark = store.state().seeded.clone().ok_or("no mark")?;
    assert_eq!(
        mark.inbox.iter().map(InboxId::as_str).collect::<Vec<_>>(),
        FIXTURE_INBOX_IDS
    );
    assert_eq!(mark.items.len(), 12);
    assert_eq!(mark.questions.len(), 5);
    Ok(())
}

/// Issue #15: a release start sets the fixture docs aside, beside the store, and asks the
/// test data card, in one commit; the next start finds nothing to do and commits nothing.
#[test]
fn a_release_start_sets_the_fixture_docs_aside_once() -> TestResult {
    let (dir, mut store) = seeded()?;
    let mine = id("1796112000000-settings-mine");
    store.add_inbox(mine.clone(), settings(80, &Value::Null))?;
    let rev = store.rev();
    let set_aside = store.set_aside_seeded()?;
    assert_eq!(
        set_aside
            .docs
            .iter()
            .map(InboxId::as_str)
            .collect::<Vec<_>>(),
        FIXTURE_INBOX_IDS
    );
    assert!(set_aside.asked);
    assert_eq!(store.rev(), rev + 1);
    let kept: Value = serde_json::from_slice(&fs::read(dir.path().join("seeded-inbox.json"))?)?;
    let kept_ids: Vec<&str> = kept
        .as_object()
        .ok_or("not an object")?
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(kept_ids, FIXTURE_INBOX_IDS);
    assert_eq!(
        kept["1793353560000-request-seed"]["text"],
        "Show the run duration in the export file"
    );
    let reopened = Store::open(dir.path(), clock())?;
    let snapshot = reopened.snapshot();
    let fixture_docs: Vec<&str> = snapshot
        .inbox
        .keys()
        .map(InboxId::as_str)
        .filter(|key| FIXTURE_INBOX_IDS.contains(key))
        .collect();
    assert_eq!(fixture_docs, Vec::<&str>::new());
    assert!(snapshot.inbox.contains_key(&mine));
    assert!(
        reopened
            .state()
            .questions
            .contains_key(&QuestionId::new(seeded::CARD)?)
    );
    let mut reopened = reopened;
    let again = reopened.set_aside_seeded()?;
    assert!(again.docs.is_empty() && !again.asked, "{again:?}");
    assert_eq!(reopened.rev(), rev + 1);
    Ok(())
}

/// A store no seed wrote: nothing set aside, no commit, no file.
#[test]
fn a_release_start_leaves_a_users_store_as_it_is() -> TestResult {
    let dir = TempDir::new()?;
    let mut store = Store::open(dir.path(), clock())?;
    store.add_inbox(
        id("1796112000000-settings-mine"),
        settings(80, &Value::Null),
    )?;
    let rev = store.rev();
    let set_aside = store.set_aside_seeded()?;
    assert!(set_aside.docs.is_empty() && !set_aside.asked);
    assert_eq!(store.rev(), rev);
    assert!(!dir.path().join("seeded-inbox.json").exists());
    Ok(())
}

#[test]
fn seed_over_an_older_store_starts_again_at_rev_1() -> TestResult {
    let (dir, mut store) = seeded()?;
    store.add_inbox(id("1-settings-a"), settings(3, &Value::Null))?;
    drop(store);
    let again = Store::seed(dir.path(), fixture("stopped")?)?;
    assert_eq!(again.rev(), 1);
    assert!(!again.snapshot().inbox.contains_key(&id("1-settings-a")));
    Ok(())
}

#[test]
fn snapshot_inbox_is_the_slice_not_the_whole_inbox() -> TestResult {
    let (_dir, mut store) = seeded()?;
    // An old settings doc that is done and not the newest one is not sent.
    let mut old = settings(2, &json!("2026-10-30T09:01:00.000Z"));
    if let InboxDoc::Settings { at, .. } = &mut old {
        *at = Timestamp::new("2026-10-30T09:00:00.000Z")?;
    }
    store.add_inbox(id("0-settings-old"), old)?;
    store.add_inbox(
        id("1-settings-new"),
        settings(3, &json!("2026-10-30T10:01:00.000Z")),
    )?;
    let inbox = store.snapshot().inbox;
    assert!(!inbox.contains_key(&id("0-settings-old")));
    assert!(inbox.contains_key(&id("1-settings-new")));
    Ok(())
}

#[test]
fn apply_patch_returns_new_question_ids() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let before = store.snapshot().state;
    let mut question = serde_json::to_value(
        before
            .questions
            .values()
            .next()
            .ok_or("the working fixture has a question")?,
    )?;
    question["askedAt"] = json!("2026-10-30T10:05:00.000Z");
    let existing: Vec<String> = before
        .questions
        .keys()
        .map(|key| key.as_str().to_owned())
        .collect();
    let patch = json!({"questions": {"run-77": question}});
    let (ids, commit) = store.apply_patch(&patch)?;
    assert_eq!(ids, vec![QuestionId::new("run-77")?]);
    assert_eq!(commit.rev, store.rev());
    let after = store.snapshot().state;
    assert_eq!(after.questions.len(), existing.len() + 1);
    Ok(())
}

#[test]
fn apply_patch_that_breaks_the_state_is_invalid_and_changes_nothing() -> TestResult {
    let (_dir, mut store) = seeded()?;
    let before = store.snapshot();
    let outcome = store.apply_patch(&json!({"items": "not a map"}));
    assert!(matches!(outcome, Err(StoreError::Invalid(_))));
    assert_eq!(store.snapshot(), before);
    Ok(())
}

#[test]
fn every_fixture_seeds_a_store() -> TestResult {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
    let mut seeded = 0;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let read: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
        // A fixture state has its `now`; the shared cases and tables have none.
        if read.get("now").is_some() {
            let source: Fixture = serde_json::from_value(read)?;
            let dir = TempDir::new()?;
            assert_eq!(Store::seed(dir.path(), source)?.rev(), 1, "{path:?}");
            seeded += 1;
        }
    }
    // P3's HUD track added `paused.json` and `working-quiet.json`; the Review desk, `reviews.json`.
    assert_eq!(seeded, 11, "fixture states seeded");
    Ok(())
}

#[test]
fn failed_commit_leaves_rev_and_snapshot_unchanged() -> TestResult {
    let (dir, mut store) = seeded()?;
    let (rev, snapshot) = (store.rev(), store.snapshot());
    // A folder where the temp file goes makes `File::create` fail, before any rename.
    fs::create_dir(dir.path().join("store.json.tmp"))?;
    let outcome = store.add_inbox(id("1-settings-a"), settings(3, &Value::Null));
    assert!(matches!(outcome, Err(StoreError::Io(_))), "{outcome:?}");
    assert_eq!(store.rev(), rev);
    assert_eq!(store.snapshot(), snapshot);
    Ok(())
}

/// A store seeded with one doc that Jarvis has already taken, and the doc as the HUD sent it.
fn seeded_with_a_taken_request() -> Result<(TempDir, Store, InboxDoc), Box<dyn Error>> {
    let sent = json!({
        "kind": "request", "type": "text", "repo": null, "text": "Add a duration column",
        "attachments": [], "at": "2026-10-30T09:46:00.000Z", "doneAt": null, "note": null,
    });
    let mut taken = sent.clone();
    taken["doneAt"] = json!("2026-10-30T09:47:00.000Z");
    taken["note"] = json!("accepted");
    taken["item"] = json!("acme-demo-req-1");
    let mut source = fixture("working")?;
    taken["id"] = json!("1-request-a");
    source.inbox = serde_json::from_value(json!([taken]))?;
    let dir = TempDir::new()?;
    let store = Store::seed(dir.path(), source)?;
    Ok((dir, store, serde_json::from_value(sent)?))
}

#[test]
fn add_inbox_resend_after_done_is_success() -> TestResult {
    let (_dir, mut store, sent) = seeded_with_a_taken_request()?;
    let rev = store.rev();
    let commit = store.add_inbox(id("1-request-a"), sent)?;
    assert_eq!(commit.rev, rev, "a resend is not a commit");
    assert_eq!(store.rev(), rev);
    Ok(())
}

#[test]
fn add_inbox_resend_after_done_keeps_what_jarvis_wrote() -> TestResult {
    let (dir, mut store, sent) = seeded_with_a_taken_request()?;
    store.add_inbox(id("1-request-a"), sent)?;
    let saved: Value = serde_json::from_str(&fs::read_to_string(dir.path().join("store.json"))?)?;
    assert_eq!(
        saved["inbox"]["1-request-a"]["doneAt"], "2026-10-30T09:47:00.000Z",
        "the resend must not undo doneAt"
    );
    Ok(())
}

#[test]
fn add_inbox_other_text_after_done_is_exists() -> TestResult {
    let (_dir, mut store, _) = seeded_with_a_taken_request()?;
    let other: InboxDoc = serde_json::from_value(json!({
        "kind": "request", "type": "text", "repo": null, "text": "Something else",
        "attachments": [], "at": "2026-10-30T09:46:00.000Z", "doneAt": null, "note": null,
    }))?;
    let outcome = store.add_inbox(id("1-request-a"), other);
    assert!(matches!(outcome, Err(StoreError::Exists)), "{outcome:?}");
    Ok(())
}

#[test]
fn schema_1_store_with_a_default_profile_entry_opens() -> TestResult {
    // What a seed wrote before profiles were imported: the fixture's list, default included.
    // User-flow P1 Task 6: the profiles go.
    let dir = TempDir::new()?;
    let source = working_before_p5()?;
    let stored = json!({
        "schema": 1,
        "rev": 3,
        "hud": source.hud,
        "inbox": {},
        "assets": {},
        "profiles": [{"name": "default", "tracks": ["standard"]}],
    });
    fs::write(dir.path().join("store.json"), serde_json::to_vec(&stored)?)?;
    let store = Store::open(dir.path(), clock())?;
    assert_eq!(store.rev(), 3);
    assert_eq!(opened(&store.snapshot().state), source.hud);
    Ok(())
}

/// The Items keep the order they were committed in (dispatch order), in `store.json` and
/// when the store opens again: not the order of their ids.
#[test]
fn items_committed_out_of_id_order_load_back_in_that_order() -> TestResult {
    let (dir, mut store) = seeded()?;
    let mut state = store.state().clone();
    let template = state
        .items
        .values()
        .next()
        .cloned()
        .ok_or("the fixture has Items")?;
    state.items.clear();
    let order = ["acme-demo-9", "acme-api-12", "acme-demo-10"];
    for item in order {
        state.items.insert(ItemId::new(item)?, template.clone());
    }
    store.commit_patch(Patch {
        state: Some(state),
        ..Patch::default()
    })?;
    drop(store);

    let text = fs::read_to_string(dir.path().join("store.json"))?;
    let at = |id: &str| text.find(&format!("\"{id}\":"));
    assert!(
        at(order[0]) < at(order[1]) && at(order[1]) < at(order[2]),
        "{text}"
    );
    let reopened = Store::open(dir.path(), clock())?;
    let ids: Vec<&str> = reopened.state().items.keys().map(ItemId::as_str).collect();
    assert_eq!(ids, order);
    Ok(())
}

// --- The routing log (spec §8.10, Task 4c) ---

/// The instant a rule decided the lines below: not the store's clock (the fixture's `now`,
/// 2026-10-30), as the clock moves on between a rule and its commit.
const DECIDED: &str = "2026-11-13T09:00:00.000Z";

/// A rating's line.
fn rated() -> RoutingLine {
    RoutingEvent::Rated {
        repo: RepoName::new("acme/demo").unwrap(),
        item: ItemId::new("acme-demo-7").unwrap(),
        signals: serde_json::from_value(json!({
            "size": "few", "clarity": "named", "novelty": "edit", "risk": "none", "tests": "present"
        }))
        .unwrap(),
        big_repo: false,
        rated: "c3/high".parse().unwrap(),
        clamped: "c2/high".parse().unwrap(),
        clamped_by: Some(Clamped::Ceiling),
    }
    .at(&Timestamp::new(DECIDED).unwrap())
}

/// A reading of the account's windows.
fn window_read() -> RoutingLine {
    RoutingEvent::Window {
        five_hour: Some(40),
        seven_day: Some(85),
    }
    .at(&Timestamp::new(DECIDED).unwrap())
}

/// The seeded store's state with its Items gone: a change to commit.
fn emptied(store: &Store) -> HudState {
    let mut state = store.state().clone();
    state.items.clear();
    state
}

/// Each line of `routing.jsonl` in `dir`, parsed.
fn routing_lines(dir: &Path) -> Vec<Value> {
    fs::read_to_string(dir.join("routing.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_routing_log_appends_one_line_per_event_after_the_commit() -> TestResult {
    let (dir, mut store) = seeded()?;
    let commit = store.commit_patch(Patch {
        state: Some(emptied(&store)),
        ..Patch::default()
    })?;
    assert_eq!(commit.rev, 2);
    assert!(
        !dir.path().join("routing.jsonl").exists(),
        "a commit with no event writes no log"
    );

    let commit = store.commit_patch(Patch {
        state: Some(store.state().clone()),
        events: vec![rated(), window_read()],
        ..Patch::default()
    })?;
    assert_eq!(commit.rev, 3);
    let lines = routing_lines(dir.path());
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines[0],
        json!({
            "at": DECIDED, "kind": "rated", "repo": "acme/demo", "item": "acme-demo-7",
            "signals": {"size": "few", "clarity": "named", "novelty": "edit", "risk": "none", "tests": "present"},
            "bigRepo": false, "rated": "c3/high", "clamped": "c2/high", "clampedBy": "ceiling"
        }),
        "each line at its rule's instant, not the store's clock ({:?})",
        store.now()
    );
    assert_eq!(
        lines[1],
        json!({"at": DECIDED, "kind": "window", "fiveHour": 40, "sevenDay": 85})
    );

    // Lines with nothing to store commit nothing: no rev, no rewrite of store.json. They are
    // appended, and the lines before stay as they were.
    let log_before = fs::read(dir.path().join("routing.jsonl"))?;
    let file_before = fs::read(dir.path().join("store.json"))?;
    let commit = store.commit_patch(Patch {
        events: vec![window_read()],
        ..Patch::default()
    })?;
    assert_eq!(commit.rev, 3);
    assert_eq!(store.rev(), 3);
    assert_eq!(fs::read(dir.path().join("store.json"))?, file_before);
    let log_after = fs::read(dir.path().join("routing.jsonl"))?;
    assert!(log_after.starts_with(&log_before));
    assert_eq!(routing_lines(dir.path()).len(), 3);

    // A commit that fails writes no line: its events never happened.
    fs::create_dir(dir.path().join("store.json.tmp"))?;
    let failed = store.commit_patch(Patch {
        state: Some(emptied(&store)),
        events: vec![rated()],
        ..Patch::default()
    });
    assert!(failed.is_err(), "{failed:?}");
    assert_eq!(store.rev(), 3);
    assert_eq!(routing_lines(dir.path()).len(), 3);
    Ok(())
}

#[test]
fn a_failed_append_changes_nothing() -> TestResult {
    let (dir, mut store) = seeded()?;
    // A folder where the log goes: the append fails, and the commit stands.
    fs::create_dir(dir.path().join("routing.jsonl"))?;
    let state = emptied(&store);
    let commit = store.commit_patch(Patch {
        state: Some(state.clone()),
        events: vec![rated()],
        ..Patch::default()
    })?;
    assert_eq!(commit.rev, 2);
    assert_eq!(store.rev(), 2);
    assert_eq!(store.state(), &state);
    let reopened = Store::open(dir.path(), clock())?;
    assert_eq!(reopened.rev(), 2);
    assert_eq!(reopened.state(), &state);
    assert!(dir.path().join("routing.jsonl").is_dir());
    Ok(())
}

#[test]
fn the_routing_log_never_enters_a_snapshot() -> TestResult {
    // Two stores take the same commit, one with routing lines: they stay the same store.
    let (dir, mut store) = seeded()?;
    let (twin_dir, mut twin) = seeded()?;
    let state = emptied(&store);
    store.commit_patch(Patch {
        state: Some(state.clone()),
        events: vec![rated(), window_read()],
        ..Patch::default()
    })?;
    twin.commit_patch(Patch {
        state: Some(state),
        ..Patch::default()
    })?;
    assert_eq!(routing_lines(dir.path()).len(), 2, "the events were logged");
    assert_eq!(store.snapshot(), twin.snapshot());
    let file = |dir: &Path| -> Result<Value, Box<dyn Error>> {
        Ok(serde_json::from_slice(&fs::read(dir.join("store.json"))?)?)
    };
    assert_eq!(file(dir.path())?, file(twin_dir.path())?);

    // Lines alone leave the snapshot as it was, its rev too, and so does a reopen.
    let before = store.snapshot();
    store.commit_patch(Patch {
        events: vec![window_read()],
        ..Patch::default()
    })?;
    assert_eq!(store.snapshot(), before);
    let reopened = Store::open(dir.path(), clock())?;
    assert_eq!(reopened.snapshot(), before);
    Ok(())
}
