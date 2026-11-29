//! Where the `fake-claude` binary is, for the engine's tests, and [`FakeConfig`], the
//! `$CLAUDE_CONFIG_DIR` its Worker forms keep their state in.
//!
//! `CARGO_BIN_EXE_*` names only a package's own binaries, so the engine's tests ask for this
//! package's one here: the first call in a test process builds it with the cargo that built
//! the tests (`cargo build -p testkit --bin fake-claude --locked`, in the same target folder,
//! a no-op once it is fresh) and reads its path from cargo's JSON messages.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::workers;

/// Every complete JSON line of a fake's log at `path` (none when it does not exist yet). A fake
/// may still be appending its line: one `write_all` reaches the file in page-sized pieces, and
/// the size grows after each, so a reader can see the start of a line that crosses a page
/// (public run 46321765086, under 16 nextest threads). A last segment without its newline is
/// therefore not read yet.
///
/// # Panics
/// A complete line that is not JSON.
#[must_use]
pub fn log_lines(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{line}: {error}")))
        .collect()
}

/// The path of the built `fake-claude`.
///
/// # Errors
/// The build failed or named no executable: the reason, cargo's output with it.
pub fn fake_claude() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT.get_or_init(|| build_bin("fake-claude")).clone()
}

/// Builds testkit's bin target `name` and finds the executable cargo names.
///
/// # Errors
/// The build failed or named no executable: the reason, cargo's output with it.
pub(crate) fn build_bin(name: &str) -> Result<PathBuf, String> {
    let output = Command::new(env!("CARGO"))
        .args([
            "build",
            "-p",
            "testkit",
            "--bin",
            name,
            "--locked",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .map_err(|error| format!("cargo did not run: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo build of {name} failed ({}):\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["target"]["name"] == name)
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
        .ok_or_else(|| format!("cargo named no {name} executable"))
}

/// A `claude` config folder for the fake (`$CLAUDE_CONFIG_DIR`): its `.claude.json` with a
/// trust key per trusted folder (claim 2: `$CLAUDE_CONFIG_DIR/.claude.json`, keyed by the
/// plain absolute path), and the fake's agents list and transcripts once a `--bg` ran.
///
/// The fake Workers are detached processes: a test ends every one it started with
/// [`FakeConfig::kill_all`]. `Drop` kills them too, but `Drop` does not run when the test
/// process is aborted, so `e2e-app`'s `XDG_DATA_HOME` marker kill is the backstop there.
pub struct FakeConfig {
    root: Root,
}

/// The config folder: one of its own, removed after `Drop`'s kill, or one the caller owns.
enum Root {
    Owned(TempDir),
    At(PathBuf),
}

impl FakeConfig {
    /// A fresh config folder of its own, trusting exactly `trusted`.
    ///
    /// # Errors
    /// The folder or its `.claude.json` could not be written.
    pub fn new(trusted: &[&Path]) -> io::Result<Self> {
        let owned = TempDir::new()?;
        write_settings(owned.path(), trusted)?;
        Ok(Self {
            root: Root::Owned(owned),
        })
    }

    /// The config folder `dir` (made if missing; the caller owns it), trusting exactly
    /// `trusted`.
    ///
    /// # Errors
    /// The folder or its `.claude.json` could not be written.
    pub fn at(dir: PathBuf, trusted: &[&Path]) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        write_settings(&dir, trusted)?;
        Ok(Self {
            root: Root::At(dir),
        })
    }

    /// The folder: what `CLAUDE_CONFIG_DIR` is set to.
    #[must_use]
    pub fn dir(&self) -> &Path {
        match &self.root {
            Root::Owned(owned) => owned.path(),
            Root::At(dir) => dir,
        }
    }

    /// Every row of the fake's agents list, stopped ones too, as `agents --json --all`
    /// prints them.
    #[must_use]
    pub fn agents(&self) -> Vec<Value> {
        workers::read_rows(self.dir())
            .unwrap_or_default()
            .iter()
            .map(workers::public)
            .collect()
    }

    /// Every row of the agents list named `name`, stopped ones too: an Allow copy and its
    /// stopped original share one (Task 1, claim 15).
    #[must_use]
    pub fn rows_named(&self, name: &str) -> Vec<Value> {
        self.agents()
            .into_iter()
            .filter(|row| row["name"].as_str() == Some(name))
            .collect()
    }

    /// Every entry of `session_id`'s transcript, in any project folder; none without one.
    #[must_use]
    pub fn transcript(&self, session_id: &str) -> Vec<Value> {
        workers::find_transcript(self.dir(), session_id)
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Whether `.claude.json` holds `projects[<path>].hasTrustDialogAccepted: true`.
    #[must_use]
    pub fn trusted(&self, path: &Path) -> bool {
        workers::is_trusted(self.dir(), path)
    }

    /// SIGKILLs every fake Worker the agents list or `fake-pids` names, and waits (bounded)
    /// until none runs; the pids it killed.
    #[expect(
        clippy::must_use_candidate,
        reason = "a test's teardown kills without reading the pids"
    )]
    pub fn kill_all(&self) -> Vec<u32> {
        let killed: Vec<u32> = workers::worker_pids(self.dir())
            .into_iter()
            .filter(|pid| workers::kill(*pid))
            .collect();
        let deadline = Instant::now() + Duration::from_secs(5);
        while killed.iter().any(|pid| workers::is_fake_worker(*pid)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        killed
    }
}

impl Drop for FakeConfig {
    fn drop(&mut self) {
        self.kill_all();
    }
}

/// Writes `dir/.claude.json` trusting exactly `trusted`.
fn write_settings(dir: &Path, trusted: &[&Path]) -> io::Result<()> {
    let projects: Map<String, Value> = trusted
        .iter()
        .map(|path| {
            (
                workers::trust_key(path),
                json!({"hasTrustDialogAccepted": true}),
            )
        })
        .collect();
    fs::write(
        dir.join(".claude.json"),
        json!({"projects": projects}).to_string(),
    )
}
