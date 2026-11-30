//! Every sample document and every fixture state round-trips through its domain type.
//!
//! The types are strict about their fields (no `deny_unknown_fields`, because `InboxEntry`
//! flattens), so equality of the re-serialized `Value` with the file is the typo guard.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use jarvis_engine::domain::flow::PromptView;
use jarvis_engine::domain::{
    Batch, HudState, InboxDoc, InboxEntry, Item, Question, Usage, Workspace,
};
use jarvis_engine::protocol::{GatewayView, HostTestResult, HostView, RepoView};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

type TestResult = Result<(), Box<dyn Error>>;

fn repo_file(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(relative)
}

fn json_files(dir: &str) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(repo_file(dir))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Deserializes `original` as `T` and returns what `T` serializes back to.
fn through<T: Serialize + DeserializeOwned>(original: &Value) -> Result<Value, serde_json::Error> {
    let typed: T = serde_json::from_value(original.clone())?;
    serde_json::to_value(&typed)
}

/// The type a sample is read as: `usage.json` is the workspace's `usage`, so it is named
/// exactly; the other files go by their prefix.
fn sample_through(name: &str, original: &Value) -> Result<Value, Box<dyn Error>> {
    let round = if name == "usage.json" {
        through::<Usage>(original)
    } else if name == "host-test-result.json" {
        through::<HostTestResult>(original)
    } else if name.starts_with("gateway-view") {
        through::<GatewayView>(original)
    } else if name == "pairing-ask.json" {
        // An open pairing ask, as `GatewayView.asks` holds it (user-flow P6).
        through::<jarvis_engine::protocol::PairingAskView>(original)
    } else if name == "repo-choices.json" {
        // `github.repos`'s result (user-flow P5, C10).
        through::<Vec<jarvis_engine::protocol::RepoChoice>>(original)
    } else if name.starts_with("tool-action") {
        // A tool's running action (user-flow P5): what `HostView.actions` holds.
        through::<jarvis_engine::domain::tools::ToolAction>(original)
    } else if name.starts_with("repo-view") {
        through::<RepoView>(original)
    } else if name.starts_with("host-view") {
        through::<HostView>(original)
    } else if name.starts_with("prompt-view") {
        through::<PromptView>(original)
    } else if name.starts_with("inbox-") {
        through::<InboxDoc>(original)
    } else if name.starts_with("question-") {
        through::<Question>(original)
    } else if name.starts_with("item") {
        through::<Item>(original)
    } else if name.starts_with("batch") {
        through::<Batch>(original)
    } else if name.starts_with("workspace") {
        through::<Workspace>(original)
    } else {
        return Err(format!("{name}: no domain type for this sample").into());
    };
    round.map_err(|error| format!("{name}: {error}").into())
}

#[test]
fn every_sample_round_trips() -> TestResult {
    let files = json_files("fixtures/samples")?;
    assert!(
        files.len() >= 26,
        "expected the 26 samples, found {}",
        files.len()
    );
    for path in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let original: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
        assert_eq!(
            sample_through(&name, &original)?,
            original,
            "{name} does not round-trip"
        );
    }
    Ok(())
}

#[test]
fn every_fixture_state_round_trips() -> TestResult {
    let mut seen = 0;
    for path in json_files("fixtures")? {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let fixture: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
        // A fixture state has its `now`; the shared cases and tables have none.
        if fixture.get("now").is_none() {
            continue;
        }
        let hud = &fixture["hud"];
        let inbox = &fixture["inbox"];
        assert_eq!(&through::<HudState>(hud)?, hud, "{name}: hud");
        assert_eq!(&through::<Vec<InboxEntry>>(inbox)?, inbox, "{name}: inbox");
        seen += 1;
    }
    assert!(seen >= 6, "expected the 6 fixture states, found {seen}");
    Ok(())
}
