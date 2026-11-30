//! The fake `claude`'s Worker state, all under `$CLAUDE_CONFIG_DIR` (the real tool honours
//! the variable, so it is the only seam): the agents list `fake-agents.json`, every fake
//! Worker's pid in `fake-pids`, and the transcripts under `projects/<slug>/<sessionId>.jsonl`.
//! The `fake-claude` binary writes them; [`crate::claude::FakeConfig`] reads them and kills
//! what they name. Separate fake processes share one state through these files.
//!
//! The agents list is a JSON array of rows with the real tool's keys (claim 7: `cwd, id,
//! kind, name, pid, sessionId, startedAt, state, status, waitingFor`) and the fake's own,
//! each starting with `_`, which [`public`] drops before a row is printed or read by a test.
//! It is written whole, by a rename, under a lock on `fake-agents.lock`, so a reader never
//! sees half a file and two writers never lose a row.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The agents list's file, in the config folder.
pub const AGENTS: &str = "fake-agents.json";
/// One line per fake Worker process ever started, its pid: written by the Worker itself as
/// its first act, so a test kills it even before its row names it.
pub const PIDS: &str = "fake-pids";
const LOCK: &str = "fake-agents.lock";

/// The folder name the real tool gives a cwd under `<config>/projects`: every character
/// outside `[A-Za-z0-9]` becomes `-` (the folders this PC's `claude` made:
/// `/tmp/.tmp6id3HN/demo` is `-tmp--tmp6id3HN-demo`, `<clone>/.claude/worktrees/wt-probe` is
/// `<clone slug>--claude-worktrees-wt-probe`).
#[must_use]
pub fn slug(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Where a session started in `cwd` writes its transcript.
#[must_use]
pub fn transcript_path(config: &Path, cwd: &Path, session_id: &str) -> PathBuf {
    config
        .join("projects")
        .join(slug(cwd))
        .join(format!("{session_id}.jsonl"))
}

/// The transcript of `session_id` in any project folder.
#[must_use]
pub fn find_transcript(config: &Path, session_id: &str) -> Option<PathBuf> {
    fs::read_dir(config.join("projects"))
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(format!("{session_id}.jsonl")))
        .find(|path| path.is_file())
}

/// The rows as stored, the fake's `_` keys too; none when there is no list yet.
///
/// # Errors
/// The list could not be read, or is not a JSON array.
pub fn read_rows(config: &Path) -> io::Result<Vec<Value>> {
    match fs::read_to_string(config.join(AGENTS)) {
        Ok(text) => serde_json::from_str(&text).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Runs `change` on the rows under the lock and writes them back whole, by a rename.
///
/// # Errors
/// The lock, the read or the write failed.
pub fn update_rows<T>(config: &Path, change: impl FnOnce(&mut Vec<Value>) -> T) -> io::Result<T> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(config.join(LOCK))?;
    let mut lock = fd_lock::RwLock::new(file);
    let _held = lock.write()?;
    let mut rows = read_rows(config)?;
    let changed = change(&mut rows);
    let next = config.join(format!("{AGENTS}.{}", std::process::id()));
    fs::write(&next, Value::Array(rows).to_string())?;
    fs::rename(&next, config.join(AGENTS))?;
    Ok(changed)
}

/// `row` without the fake's own `_` keys: what the real tool prints.
#[must_use]
pub fn public(row: &Value) -> Value {
    match row {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| !key.starts_with('_'))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Every pid a fake Worker under `config` had: the rows' and `fake-pids`'.
#[must_use]
pub fn worker_pids(config: &Path) -> Vec<u32> {
    let listed = read_rows(config).unwrap_or_default();
    let from_rows = listed
        .iter()
        .filter_map(|row| row["pid"].as_u64())
        .filter_map(|pid| u32::try_from(pid).ok());
    let started = fs::read_to_string(config.join(PIDS)).unwrap_or_default();
    let from_file = started.lines().filter_map(|line| line.trim().parse().ok());
    let mut pids: Vec<u32> = from_rows.chain(from_file).collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Whether `pid` is a fake Worker still running (its command line is `fake-claude __play`),
/// so a pid the system gave to another process since is never killed. Linux reads
/// `/proc/<pid>/cmdline` (a container may have no `ps`); macOS asks `ps`.
#[must_use]
pub fn is_fake_worker(pid: u32) -> bool {
    command_line(pid)
        .is_some_and(|command| command.contains("fake-claude") && command.contains("__play"))
}

#[cfg(target_os = "linux")]
pub(crate) fn command_line(pid: u32) -> Option<String> {
    let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    Some(String::from_utf8_lossy(&bytes).replace('\0', " "))
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn command_line(pid: u32) -> Option<String> {
    let output = std::process::Command::new("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The real tool's trust key for `path`: the plain absolute path, no trailing `/` (claim 2).
#[must_use]
pub fn trust_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.trim_end_matches('/') {
        "" if text.starts_with('/') => "/".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

/// Whether `<config>/.claude.json` holds `projects[<path>].hasTrustDialogAccepted: true`
/// under exactly that key (a trusted parent does not count, fact 1).
#[must_use]
pub fn is_trusted(config: &Path, path: &Path) -> bool {
    fs::read_to_string(config.join(".claude.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|settings| {
            settings["projects"][trust_key(path)]["hasTrustDialogAccepted"] == true
        })
}

/// SIGKILLs `pid` when it is a fake Worker; whether it was one.
#[cfg(unix)]
pub fn kill(pid: u32) -> bool {
    let Some(raw) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return false;
    };
    is_fake_worker(pid) && rustix::process::kill_process(raw, rustix::process::Signal::KILL).is_ok()
}

/// No fake Worker runs on another OS: nothing to kill.
#[cfg(not(unix))]
#[must_use]
pub fn kill(_pid: u32) -> bool {
    false
}
