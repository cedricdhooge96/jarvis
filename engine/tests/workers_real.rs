//! Verification claims 1 to 8, 10 and 12 to 15 of the phase 2 spec (6 and 10 for Plan 2C),
//! issue #26's (claim 26: a Design artifact with an artboard per proposal), and issue #67's
//! (claim 67: an automated QA run drives a headless Chromium through `npx`), by hand,
//! against the real `claude` on this PC, under the user's real config dir (Ruling 2A-P15).
//! Ignored; the controller runs them, never an implementer:
//!
//! ```text
//! cargo test -p jarvis-engine --test workers_real -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Every fact a claim decides is printed as one line `[claim <n>] <label>: <value>`, for the
//! spec's Verification claims. Every session runs `--model haiku` with a short prompt on
//! stdin, and every `claude` runs with `DISABLE_AUTOUPDATER=1` ([`claude_env`]). Each test
//! works in its own scratch folder under `target/claims/`: a clone
//! `repos/acme-demo` with one commit, whose `origin` is a bare folder beside it,
//! `remotes/github.com/acme/acme-demo.git`. The `github.com/acme/acme-demo.git` tail is there
//! only so the helper's clone scan (`helper::clones`, which admits a folder whose `origin`
//! names a GitHub repository) takes the clone for claim 1; the remote is a local folder, so
//! nothing ever reaches GitHub.
//!
//! Before its first session a test copies `~/.claude.json` to its scratch folder and adds one
//! trust key for the scratch clone, through a temporary file and a rename, re-reading the file
//! just before it writes (Claude Code sessions write it too). `serde_json` here keeps every
//! key but not their order, so the file comes back with its keys sorted after that write:
//! that reorder is this test's, not Claude Code's.
//!
//! [`Scratch`]'s `Drop`, which runs on a panic too, cleans up: `claude stop` of every id, then
//! `claude rm` of every id, then the list read again and each id still shown removed again,
//! for every session the test started or copied (the ids it recorded, and every row of
//! `claude agents --json --all` whose `cwd` is under the scratch folder; never a row by name,
//! since another session's Workers are named `gh-<n>` too), `claude purge -y` of the clone,
//! each worktree and every other scratch folder a session ran in, the skill copies of claim 12
//! removed, a check that no `projects` key holding the scratch path is left in
//! `~/.claude.json` (one left is removed through the same route, and reported), then the
//! backup and the scratch folder deleted. Nothing is printed from `~/.claude.json` but the
//! `projects` keys under the scratch path, the count of the others, its inode, size and mtime;
//! nothing from `claude agents` but the scratch rows. Credentials are never copied or read.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Display;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_engine::helper::clones::repo_of_url;
use jarvis_engine::host::protocol::HELPER_PROTOCOL;
use serde_json::{Value, json};
use testkit::proc::{git, gone};

/// How long one plain `claude` call (`--bg`, `-p`, `stop`, `agents`) may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(300);
/// How long a session's turn may take to show its result line.
const TURN_TIMEOUT: Duration = Duration::from_secs(180);
/// How long a row may take to show after `--bg` printed its id.
const ROW_TIMEOUT: Duration = Duration::from_secs(30);
/// How long one helper frame may take: a real `--bg` takes seconds to print its id.
const FRAME_TIMEOUT: Duration = Duration::from_secs(120);

/// The flags every session of these claims takes besides its own.
const HAIKU_AUTO: [&str; 4] = ["--model", "haiku", "--permission-mode", "auto"];
/// The held session's flags when `JARVIS_CLAIM_HOLD_MODE=default`: claude 2.1.318's auto mode
/// held none of an npm install, an `rm -rf` outside the project or a `curl | sh` (Plan 2B
/// Task 1), so claims 3 and 15 hold the session in the default mode, which prompts for Bash.
const HAIKU_DEFAULT: [&str; 4] = ["--model", "haiku", "--permission-mode", "default"];

// ---------------------------------------------------------------------------------------
// Printing and small tools

/// One fact for the spec: `[claim <n>] <label>: <value>`.
fn fact(claim: &str, label: &str, value: impl Display) {
    println!("[claim {claim}] {label}: {value}");
}

/// The first `tool` on this process's `PATH`.
fn which(tool: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(tool))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("no {tool} on PATH"))
}

fn home() -> PathBuf {
    std::env::home_dir().expect("a home folder")
}

/// The default config dir: these claims run under it, never under a set `CLAUDE_CONFIG_DIR`.
fn config_dir() -> PathBuf {
    home().join(".claude")
}

fn claude_json() -> PathBuf {
    home().join(".claude.json")
}

/// The `CLAUDE*` variables of the session the controller runs this from (`CLAUDECODE`, the
/// entrypoint, the messaging socket and token, ...): removed from every call, so a `claude`
/// here starts as the app's would, not as a nested session.
fn nested_env() -> Vec<String> {
    std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| name.starts_with("CLAUDE"))
        .collect()
}

/// A `claude` id or sessionId: `^[A-Za-z0-9_-]+$` (the plan's argv check).
/// The id in `--bg`'s `backgrounded · <id> · <name>` line.
fn bg_id(stdout: &str) -> Option<&str> {
    stdout
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("backgrounded · "))
        .and_then(|rest| rest.split(" · ").next())
        .map(str::trim)
        .filter(|id| is_claude_id(id))
}

fn is_claude_id(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A word no file holds before the test writes it.
fn nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    format!("{nanos:x}{:x}", std::process::id())
}

// ---------------------------------------------------------------------------------------
// Plain `claude` calls

/// What one call printed.
struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Ran {
    /// The id `--bg` prints: claude 2.1.317 prints `backgrounded · <id> · <name>` first,
    /// then hint lines (seen 2026-11-03), so the id is not the last line.
    fn bg_id(&self) -> Option<&str> {
        bg_id(&self.stdout)
    }

    fn stderr_tail(&self) -> &str {
        self.stderr
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .unwrap_or("")
    }
}

/// The env every real `claude` of this file runs with, set on `command`: the nested-session
/// variables removed and the updater off. A real `--bg` starts the shared daemon with its
/// caller's env, and that daemon's updater can repoint `~/.local/bin/claude`
/// (`docs/dev-env.md`).
fn claude_env(command: &mut Command) -> &mut Command {
    for name in nested_env() {
        command.env_remove(name);
    }
    command.env("DISABLE_AUTOUPDATER", "1")
}

/// Runs the real `claude` with `args` in `cwd`, `stdin` on its stdin, `env` set on it, and
/// [`claude_env`]'s env. Never panics, so the cleanup can use it.
fn try_claude(args: &[&str], cwd: &Path, stdin: &str, env: &[(&str, &Path)]) -> io::Result<Ran> {
    let mut command = Command::new(which("claude"));
    claude_env(&mut command)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in env {
        command.env(name, value);
    }
    let mut child = command.spawn()?;
    if let Some(mut pipe) = child.stdin.take() {
        pipe.write_all(stdin.as_bytes())?;
    }
    let pid = child.id().to_string();
    let (tx, done) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let Ok(output) = done.recv_timeout(CALL_TIMEOUT) else {
        let _ = Command::new("kill").args(["-9", &pid]).status();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("claude {args:?} ran past {CALL_TIMEOUT:?}"),
        ));
    };
    let output = output?;
    Ok(Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn claude(args: &[&str], cwd: &Path, stdin: &str) -> Ran {
    try_claude(args, cwd, stdin, &[]).unwrap()
}

/// The rows of `claude agents --json [--all]`, an array or an object holding one.
fn try_agents(all: bool) -> Option<Vec<Value>> {
    let args: &[&str] = if all {
        &["agents", "--json", "--all"]
    } else {
        &["agents", "--json"]
    };
    let ran = try_claude(args, &home(), "", &[]).ok()?;
    match serde_json::from_str(&ran.stdout).ok()? {
        Value::Array(rows) => Some(rows),
        Value::Object(map) => map
            .into_iter()
            .find_map(|(_, value)| value.as_array().cloned()),
        _ => None,
    }
}

fn row_of(id: &str, all: bool) -> Option<Value> {
    try_agents(all)?
        .into_iter()
        .find(|row| row["id"].as_str() == Some(id))
}

/// Polls `claude agents --json --all` every 200 ms until `id`'s row shows (with `until` true
/// of it); the row and how long after the call it took.
fn wait_row(id: &str, until: impl Fn(&Value) -> bool) -> Option<(Value, Duration)> {
    let start = Instant::now();
    while start.elapsed() < ROW_TIMEOUT {
        if let Some(row) = row_of(id, true).filter(&until) {
            return Some((row, start.elapsed()));
        }
        thread::sleep(Duration::from_millis(200));
    }
    None
}

/// The words of a row the claims decide, in one line.
fn words(row: &Value) -> String {
    json!({
        "id": row["id"], "name": row["name"], "sessionId": row["sessionId"],
        "cwd": row["cwd"], "pid": row["pid"], "kind": row["kind"],
        "status": row["status"], "state": row["state"], "waitingFor": row["waitingFor"],
        "startedAt": row["startedAt"],
    })
    .to_string()
}

fn session_of(row: &Value) -> String {
    let session = row["sessionId"].as_str().expect("a sessionId").to_owned();
    assert!(is_claude_id(&session), "sessionId {session:?}");
    session
}

// ---------------------------------------------------------------------------------------
// Transcripts

/// `<config>/projects/*/<session>.jsonl`, found rather than built from the cwd's slug.
fn transcript(session: &str) -> Option<PathBuf> {
    fs::read_dir(config_dir().join("projects"))
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(format!("{session}.jsonl")))
        .find(|path| path.is_file())
}

/// Every `assistant` message's text, in order.
fn assistant_texts(session: &str) -> Vec<String> {
    let Some(text) = transcript(session).and_then(|path| fs::read_to_string(path).ok()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| entry["type"] == "assistant")
        .map(|entry| {
            entry["message"]["content"]
                .as_array()
                .map(|parts| {
                    parts
                        .iter()
                        .filter(|part| part["type"] == "text")
                        .filter_map(|part| part["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default()
        })
        .collect()
}

/// The name of the last `tool_use` an assistant message holds, if any.
fn last_tool_use(session: &str) -> Option<String> {
    let text = fs::read_to_string(transcript(session)?).ok()?;
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| entry["type"] == "assistant")
        .filter_map(|entry| {
            entry["message"]["content"]
                .as_array()?
                .iter()
                .rev()
                .find(|part| part["type"] == "tool_use")
                .and_then(|part| part["name"].as_str().map(str::to_owned))
        })
        .next_back()
}

/// Waits for an assistant text holding `marker`; how long it took.
fn wait_text(session: &str, marker: &str) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < TURN_TIMEOUT {
        if assistant_texts(session)
            .iter()
            .any(|text| text.contains(marker))
        {
            return Some(start.elapsed());
        }
        thread::sleep(Duration::from_millis(500));
    }
    None
}

// ---------------------------------------------------------------------------------------
// `~/.claude.json`

/// The file's inode, size and mtime (nanoseconds), or `None` when it cannot be read.
fn stat_claude_json() -> Option<(u64, u64, i128)> {
    let meta = fs::metadata(claude_json()).ok()?;
    let mtime = i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec());
    Some((meta.ino(), meta.len(), mtime))
}

fn read_claude_json() -> io::Result<Value> {
    Ok(serde_json::from_slice(&fs::read(claude_json())?)?)
}

/// Edits `~/.claude.json` as Task 2's `with_trust` will: read it at once before the write,
/// apply `edit`, write a temporary file in the same folder with the original's mode, fsync,
/// rename it over the original, read it again and `check` it; at most 3 tries.
fn edit_claude_json(
    edit: impl Fn(&mut Value) -> io::Result<()>,
    check: impl Fn(&Value) -> bool,
) -> io::Result<()> {
    let path = claude_json();
    let temp = path.with_file_name(format!(
        ".claude.json.jarvis-claims-{}.tmp",
        std::process::id()
    ));
    for _ in 0..3 {
        let mode = fs::metadata(&path)?.permissions().mode();
        let mut value = read_claude_json()?;
        edit(&mut value)?;
        let mut file = fs::File::create(&temp)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.write_all(&serde_json::to_vec_pretty(&value)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &path)?;
        if check(&read_claude_json()?) {
            return Ok(());
        }
    }
    Err(io::Error::other("the key did not hold after 3 writes"))
}

fn not_an_object() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not a JSON object")
}

/// Sets `projects[<key>].hasTrustDialogAccepted = true` and nothing else.
fn write_trust(key: &str) -> io::Result<()> {
    edit_claude_json(
        |value| {
            let projects = value
                .as_object_mut()
                .ok_or_else(not_an_object)?
                .entry("projects")
                .or_insert_with(|| json!({}));
            let project = projects
                .as_object_mut()
                .ok_or_else(not_an_object)?
                .entry(key)
                .or_insert_with(|| json!({}));
            project
                .as_object_mut()
                .ok_or_else(not_an_object)?
                .insert("hasTrustDialogAccepted".to_owned(), Value::Bool(true));
            Ok(())
        },
        |value| value["projects"][key]["hasTrustDialogAccepted"] == true,
    )
}

/// The `projects` keys holding `root`, each with its `hasTrustDialogAccepted`, and the count
/// of the others (never printed: they name the user's folders).
fn projects_under(root: &Path) -> (Vec<(String, Value)>, usize) {
    let root = root.to_string_lossy();
    let Ok(value) = read_claude_json() else {
        return (Vec::new(), 0);
    };
    let Some(projects) = value["projects"].as_object() else {
        return (Vec::new(), 0);
    };
    let ours: Vec<(String, Value)> = projects
        .iter()
        .filter(|(key, _)| key.contains(root.as_ref()))
        .map(|(key, project)| (key.clone(), project["hasTrustDialogAccepted"].clone()))
        .collect();
    let others = projects.len() - ours.len();
    (ours, others)
}

/// The names in the home folder that start with `.claude.json` (lock, backup or temp files).
fn claude_json_siblings() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(home())
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .filter(|name| name.starts_with(".claude.json"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Samples `~/.claude.json`'s stat every 100 ms on a thread until stopped: each change seen,
/// as (inode changed, size, mtime).
struct Sampler {
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Vec<(bool, u64)>>>,
    thread: Option<JoinHandle<()>>,
}

impl Sampler {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (stop_flag, record) = (Arc::clone(&stop), Arc::clone(&seen));
        let thread = thread::spawn(move || {
            let mut last = stat_claude_json();
            while !stop_flag.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(100));
                let now = stat_claude_json();
                if let (Some(before), Some(after)) = (last, now)
                    && before != after
                {
                    record.lock().unwrap().push((before.0 != after.0, after.1));
                }
                last = now.or(last);
            }
        });
        Self {
            stop,
            seen,
            thread: Some(thread),
        }
    }

    /// The writes seen: (by a new inode, in place).
    fn finish(mut self) -> (usize, usize) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let seen = self.seen.lock().unwrap();
        let renamed = seen.iter().filter(|(new_inode, _)| *new_inode).count();
        (renamed, seen.len() - renamed)
    }
}

// ---------------------------------------------------------------------------------------
// The scratch folder and its cleanup

/// `target/claims/`, where every scratch folder lives (`target/` is gitignored).
fn claims_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"),
            PathBuf::from,
        )
        .join("claims")
}

/// One claim's scratch folder: the clone, its bare `origin`, and the cleanup in `Drop`.
struct Scratch {
    claim: String,
    /// Canonical, so it is spelled as `claude` spells a cwd.
    root: PathBuf,
    /// Every id a `--bg` call of this test printed.
    ids: RefCell<Vec<String>>,
    /// Scratch folders besides the clone and its worktrees that a session ran in.
    purge: RefCell<Vec<PathBuf>>,
    /// Paths outside the scratch folder this test made (claim 12's skill copies).
    made: RefCell<Vec<PathBuf>>,
    /// `~/.claude.json`'s copy, made before the first trust write.
    backup: RefCell<Option<PathBuf>>,
}

impl Scratch {
    fn new(claim: &str) -> Self {
        assert!(
            std::env::var_os("CLAUDE_CONFIG_DIR").is_none(),
            "the claims run under the default config dir: unset CLAUDE_CONFIG_DIR"
        );
        let dir = claims_dir().join(format!("claim-{claim}-{}", nonce()));
        fs::create_dir_all(&dir).unwrap();
        let scratch = Self {
            claim: claim.to_owned(),
            root: dir.canonicalize().unwrap(),
            ids: RefCell::default(),
            purge: RefCell::default(),
            made: RefCell::default(),
            backup: RefCell::default(),
        };
        let bare = scratch.root.join("remotes/github.com/acme/acme-demo.git");
        let clone = scratch.clone_dir();
        fs::create_dir_all(&bare).unwrap();
        fs::create_dir_all(&clone).unwrap();
        assert_eq!(
            repo_of_url(&bare.to_string_lossy()).map(|repo| repo.to_string()),
            Some("acme/acme-demo".to_owned()),
            "the clone scan must read the bare folder as acme/acme-demo"
        );
        git(&bare, &["init", "-q", "--bare", "-b", "main"]);
        git(&clone, &["init", "-q", "-b", "main"]);
        fs::write(clone.join("README.md"), "# acme-demo\n\nA scratch clone.\n").unwrap();
        git(&clone, &["add", "-A"]);
        git(&clone, &["commit", "-q", "-m", "first"]);
        git(
            &clone,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );
        git(&clone, &["push", "-q", "origin", "main"]);
        git(&clone, &["fetch", "-q", "origin"]);
        git(&clone, &["remote", "set-head", "origin", "main"]);
        fact(claim, "scratch folder", scratch.root.display());
        scratch
    }

    fn repos(&self) -> PathBuf {
        self.root.join("repos")
    }

    fn clone_dir(&self) -> PathBuf {
        self.repos().join("acme-demo")
    }

    /// The clone's path as the trust key and a `projects` key: canonical, no trailing `/`.
    fn clone_key(&self) -> String {
        self.clone_dir().to_string_lossy().into_owned()
    }

    fn record(&self, id: &str) {
        self.ids.borrow_mut().push(id.to_owned());
    }

    /// Backs `~/.claude.json` up to the scratch folder (once, mode 0600) and writes the
    /// clone's trust key.
    fn trust_clone(&self) {
        if self.backup.borrow().is_none() {
            let backup = self.root.join("claude.json.backup");
            fs::copy(claude_json(), &backup).unwrap();
            fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).unwrap();
            *self.backup.borrow_mut() = Some(backup);
        }
        let before = stat_claude_json();
        write_trust(&self.clone_key()).unwrap();
        fact(&self.claim, "trust key written", self.clone_key());
        fact(
            &self.claim,
            "~/.claude.json (inode, size, mtime) before and after the test's write",
            format!("{before:?} -> {:?}", stat_claude_json()),
        );
    }

    /// `claude --bg <args>` in `cwd` with `prompt` on stdin; its id (from the `backgrounded` line),
    /// recorded for the cleanup.
    fn bg(&self, args: &[&str], cwd: &Path, prompt: &str) -> (Ran, Option<String>) {
        let ran = claude(&[&["--bg"], args].concat(), cwd, prompt);
        let id = ran.bg_id().map(str::to_owned);
        if let Some(id) = &id {
            self.record(id);
        }
        (ran, id)
    }

    /// The worktree folders under the clone.
    fn worktrees(&self) -> Vec<PathBuf> {
        fs::read_dir(self.clone_dir().join(".claude/worktrees"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn say(&self, text: impl Display) {
        println!("[cleanup {}] {text}", self.claim);
    }

    /// The rows of `claude agents --json --all` that are this test's: an id in `ids` (one it
    /// started or copied), or a `cwd` under the scratch folder (never a row by name, since
    /// another session's Workers are named `gh-<n>` too); each as its id and that `cwd`.
    fn listed_rows(
        &self,
        ids: &BTreeSet<String>,
    ) -> Option<Vec<(Option<String>, Option<PathBuf>)>> {
        let rows = try_agents(true)?;
        Some(
            rows.into_iter()
                .filter_map(|row| {
                    let id = row["id"].as_str().map(str::to_owned);
                    let cwd = row["cwd"]
                        .as_str()
                        .map(PathBuf::from)
                        .filter(|cwd| cwd.starts_with(&self.root));
                    let ours = cwd.is_some() || id.as_ref().is_some_and(|id| ids.contains(id));
                    ours.then_some((id, cwd))
                })
                .collect(),
        )
    }

    /// `claude <verb> <id>` for each id `is_claude_id` takes, each outcome said.
    fn each(&self, ids: &BTreeSet<String>, verb: &str) {
        for id in ids.iter().filter(|id| is_claude_id(id)) {
            match try_claude(&[verb, id], &home(), "", &[]) {
                Ok(ran) => self.say(format!(
                    "claude {verb} {id}: exit {:?} {}",
                    ran.code,
                    ran.stderr_tail()
                )),
                Err(error) => self.say(format!("claude {verb} {id}: {error}")),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let worktrees = self.worktrees();
        let mut ids: BTreeSet<String> = self.ids.borrow().iter().cloned().collect();
        let mut cwds = Vec::new();
        match self.listed_rows(&ids) {
            Some(rows) => {
                for (id, cwd) in rows {
                    ids.extend(id);
                    cwds.extend(cwd);
                }
            }
            None => self
                .say("claude agents --json --all did not answer: stopping the recorded ids only"),
        }
        // Every id is stopped before any is removed, and the list is read again after: Task
        // 1's run left a stopped original listed when its copy existed, so each id of ours
        // the list still shows is stopped and removed again (at most 3 rounds).
        self.each(&ids, "stop");
        self.each(&ids, "rm");
        for _ in 0..3 {
            let Some(rows) = self.listed_rows(&ids) else {
                self.say("claude agents --json --all did not answer: the removal is not checked");
                break;
            };
            let left: BTreeSet<String> = rows.into_iter().filter_map(|(id, _)| id).collect();
            if left.is_empty() {
                break;
            }
            self.say(format!("still listed after claude rm: {left:?}"));
            self.each(&left, "stop");
            self.each(&left, "rm");
            ids.extend(left);
        }
        let mut paths: BTreeSet<PathBuf> = BTreeSet::from([self.clone_dir()]);
        paths.extend(worktrees);
        paths.extend(cwds);
        paths.extend(self.purge.borrow().iter().cloned());
        for path in paths.iter().filter(|path| path.starts_with(&self.root)) {
            let text = path.to_string_lossy();
            match try_claude(&["purge", "-y", &text], &home(), "", &[]) {
                Ok(ran) => self.say(format!(
                    "claude purge -y {text}: exit {:?} {}",
                    ran.code,
                    ran.stderr_tail()
                )),
                Err(error) => self.say(format!("claude purge -y {text}: {error}")),
            }
        }
        for path in self.made.borrow().iter() {
            if let Err(error) = fs::remove_dir_all(path)
                && error.kind() != io::ErrorKind::NotFound
            {
                self.say(format!("left {}: {error}", path.display()));
            }
        }
        let (left, _) = projects_under(&self.root);
        if !left.is_empty() {
            let keys: Vec<String> = left.into_iter().map(|(key, _)| key).collect();
            self.say(format!(
                "purge left these projects keys, removing them: {keys:?}"
            ));
            let root = self.root.to_string_lossy().into_owned();
            let removed = edit_claude_json(
                |value| {
                    if let Some(projects) = value["projects"].as_object_mut() {
                        projects.retain(|key, _| !key.contains(&root));
                    }
                    Ok(())
                },
                |value| {
                    value["projects"]
                        .as_object()
                        .is_none_or(|projects| projects.keys().all(|key| !key.contains(&root)))
                },
            );
            if let Err(error) = removed {
                self.say(format!("could not remove them: {error}"));
            }
        }
        let (left, _) = projects_under(&self.root);
        if left.is_empty() {
            self.say("no projects key holds the scratch path");
            if let Some(backup) = self.backup.borrow().as_ref() {
                let _ = fs::remove_file(backup);
            }
            if let Err(error) = fs::remove_dir_all(&self.root) {
                self.say(format!("left {}: {error}", self.root.display()));
            }
            let _ = fs::remove_dir(claims_dir());
        } else {
            self.say(format!(
                "STILL LEFT in ~/.claude.json: {left:?}; the scratch folder and the backup stay at {}",
                self.root.display()
            ));
        }
    }
}

// ---------------------------------------------------------------------------------------
// The helper, driven as `engine/tests/helper.rs` drives it, under the real environment

/// One running `jarvis-engine host`, with the real `HOME` and `PATH`, so its probe finds the
/// real `claude` and its calls run under the real config dir.
struct Helper {
    child: Child,
    stdin: Option<ChildStdin>,
    frames: Receiver<String>,
    stderr: Option<JoinHandle<String>>,
}

impl Helper {
    fn spawn() -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"));
        command
            .arg("host")
            .env_remove("RUST_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // The helper's calls inherit its env: its probe and its `claude` calls run with the
        // updater off too.
        claude_env(&mut command);
        let mut child = command.spawn().expect("spawn jarvis-engine host");
        let stdout = child.stdout.take().unwrap();
        let (tx, frames) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut stderr = child.stderr.take().unwrap();
        let stderr = thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        Self {
            stdin: child.stdin.take(),
            child,
            frames,
            stderr: Some(stderr),
        }
    }

    fn send(&mut self, frame: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{frame}").unwrap();
        stdin.flush().unwrap();
    }

    fn recv(&self) -> Value {
        let line = self
            .frames
            .recv_timeout(FRAME_TIMEOUT)
            .expect("a frame within the frame timeout");
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}"))
    }

    fn ask(&mut self, frame: &Value) -> Value {
        self.send(frame);
        let reply = self.recv();
        assert_eq!(reply["id"], frame["id"], "{reply}");
        reply
    }

    /// One call's stdout, stderr and `exit` frame.
    fn call(&self, id: &str) -> (Vec<u8>, Vec<u8>, Value) {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        loop {
            let frame = self.recv();
            assert_eq!(frame["id"], id, "{frame}");
            match frame["type"].as_str() {
                Some("out") => {
                    let bytes = STANDARD.decode(frame["base64"].as_str().unwrap()).unwrap();
                    match frame["stream"].as_str() {
                        Some("stdout") => stdout.extend(bytes),
                        Some("stderr") => stderr.extend(bytes),
                        other => panic!("stream {other:?}"),
                    }
                }
                Some("exit") => return (stdout, stderr, frame),
                _ => panic!("not a call frame: {frame}"),
            }
        }
    }

    /// Closes stdin and waits for the helper to exit (it SIGTERMs, then SIGKILLs, what its
    /// calls left); its status and stderr.
    fn close(&mut self) -> (ExitStatus, String) {
        drop(self.stdin.take());
        let deadline = Instant::now() + FRAME_TIMEOUT;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "the helper did not exit");
            thread::sleep(Duration::from_millis(50));
        };
        let stderr = self.stderr.take().unwrap().join().unwrap();
        (status, stderr)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------------------------------------------------------------------------------------
// The claims

#[test]
#[ignore = "starts a real claude --bg session (haiku) through the helper; the controller runs it by hand"]
fn claim_1_a_bg_session_outlives_its_exec_call_and_the_helpers_exit() {
    let scratch = Scratch::new("1");
    scratch.trust_clone();
    let mut helper = Helper::spawn();
    let hello = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    fact(
        "1",
        "helper",
        format!("{} {}", hello["version"], hello["os"]),
    );
    let probe = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    fact("1", "the probe's claude", &probe["probe"]["claude"]);
    let clones = helper.ask(&json!({"type": "clones", "id": "c", "roots": [scratch.repos()]}));
    assert_eq!(
        clones["clones"].as_array().map(Vec::len),
        Some(1),
        "{clones}"
    );

    let prompt = "Run the shell command `sleep 60` with the Bash tool. When it has finished, \
                  reply with exactly: DONE: alive\n";
    let argv = [
        &["claude", "--bg", "--name", "gh-1", "--worktree", "gh-1"][..],
        &HAIKU_AUTO[..],
    ]
    .concat();
    helper.send(&json!({
        "type": "exec", "id": "bg", "argv": argv,
        "cwd": scratch.clone_dir(), "env": {"DISABLE_AUTOUPDATER": "1"}, "envRemove": nested_env(),
        "stdin": STANDARD.encode(prompt), "timeoutMs": 120_000
    }));
    let (stdout, stderr, exit) = helper.call("bg");
    let stdout = String::from_utf8_lossy(&stdout).into_owned();
    fact("1", "the exec's exit frame", &exit);
    fact("1", "the exec's stdout", format!("{stdout:?}"));
    fact(
        "1",
        "the exec's stderr",
        format!("{:?}", String::from_utf8_lossy(&stderr)),
    );
    let id = bg_id(&stdout)
        .expect("an id in the `backgrounded · <id> · <name>` line")
        .to_owned();
    scratch.record(&id);

    let (row, after) = wait_row(&id, |row| {
        row["pid"].is_number() && row["sessionId"].is_string()
    })
    .expect("the row with a pid and a sessionId");
    let pid = row["pid"].to_string();
    let session = session_of(&row);
    fact(
        "1",
        "the row, after the exit frame",
        format!("{} (after {after:?})", words(&row)),
    );
    let alive_after_exec = !gone(&pid);
    fact(
        "1",
        "the row's pid is alive after the exec's exit frame",
        alive_after_exec,
    );

    let (status, helper_stderr) = helper.close();
    fact("1", "the helper's exit", format!("{status:?}"));
    fact(
        "1",
        "the helper's stderr lines",
        helper_stderr.lines().count(),
    );
    thread::sleep(Duration::from_secs(2));
    let alive_after_helper = !gone(&pid);
    fact(
        "1",
        "the row's pid is alive after the helper exited",
        alive_after_helper,
    );
    if let Some(row) = row_of(&id, true) {
        fact("1", "the row, after the helper exited", words(&row));
    }

    let done = wait_text(&session, "DONE: alive");
    fact("1", "the transcript holds DONE: alive", format!("{done:?}"));
    fact(
        "1",
        "the transcript",
        transcript(&session).map_or_else(|| "none".to_owned(), |path| path.display().to_string()),
    );
    let stop = claude(&["stop", &id], &home(), "");
    fact("1", "claude stop <id>", format!("exit {:?}", stop.code));

    assert!(alive_after_exec, "the session died with its exec call");
    assert!(alive_after_helper, "the session died with the helper");
    assert!(done.is_some(), "the transcript never held DONE: alive");
}

#[test]
#[ignore = "starts a real claude --bg and a -p session (haiku); the controller runs it by hand"]
fn claim_2_the_trust_key_the_helper_writes_starts_a_bg_session() {
    let scratch = Scratch::new("2");
    fact(
        "2",
        "~/.claude.json siblings before",
        format!("{:?}", claude_json_siblings()),
    );
    let (keys, others) = projects_under(&scratch.root);
    fact(
        "2",
        "projects keys under the scratch path before the write",
        format!("{keys:?} ({others} others)"),
    );
    scratch.trust_clone();
    let key = scratch.clone_key();
    let written = stat_claude_json();

    let sampler = Sampler::start();
    let (ran, id) = scratch.bg(
        &[&["--name", "claim-2"][..], &HAIKU_AUTO[..]].concat(),
        &scratch.clone_dir(),
        "Reply with exactly: DONE: trusted\n",
    );
    fact("2", "--bg in the clone: exit", format!("{:?}", ran.code));
    fact(
        "2",
        "--bg in the clone: stdout",
        format!("{:?}", ran.stdout),
    );
    fact(
        "2",
        "--bg in the clone: stderr",
        format!("{:?}", ran.stderr),
    );
    let refused = format!("{}{}", ran.stdout, ran.stderr).contains("not trusted");
    fact("2", "--bg said \"not trusted\"", refused);

    // Meanwhile, a session that starts and ends in another folder.
    let other = scratch.root.join("other");
    fs::create_dir_all(&other).unwrap();
    scratch.purge.borrow_mut().push(other.clone());
    let elsewhere = claude(
        &["-p", "--model", "haiku"],
        &other,
        "Reply with exactly: OK\n",
    );
    fact(
        "2",
        "a -p session in another folder meanwhile: exit",
        format!("{:?}", elsewhere.code),
    );

    if let Some(id) = &id {
        if let Some((row, _)) = wait_row(id, |row| row["sessionId"].is_string()) {
            let session = session_of(&row);
            fact(
                "2",
                "the --bg session's result",
                format!("{:?}", wait_text(&session, "DONE: trusted")),
            );
            fact("2", "the row", words(&row));
        }
        // Let the session's own writes of the file land before the last look.
        thread::sleep(Duration::from_secs(5));
    }
    let (renamed, in_place) = sampler.finish();
    fact(
        "2",
        "~/.claude.json writes seen while the sessions ran: by a new inode (rename)",
        renamed,
    );
    fact(
        "2",
        "~/.claude.json writes seen while the sessions ran: same inode (in place)",
        in_place,
    );
    fact(
        "2",
        "~/.claude.json (inode, size, mtime) after the test's write, then at the end",
        format!("{written:?} -> {:?}", stat_claude_json()),
    );
    fact(
        "2",
        "~/.claude.json siblings after",
        format!("{:?}", claude_json_siblings()),
    );
    let (keys, others) = projects_under(&scratch.root);
    fact(
        "2",
        "projects keys under the scratch path after the sessions (claude's own spelling), with hasTrustDialogAccepted",
        format!("{keys:?} ({others} others)"),
    );
    let survived = read_claude_json().unwrap()["projects"][&key]["hasTrustDialogAccepted"] == true;
    fact("2", "the test's key survived both sessions", survived);

    assert!(!refused, "--bg refused the folder the test trusted");
    assert!(id.is_some(), "--bg printed no id");
    assert!(survived, "the trust key was lost");
}

#[test]
#[ignore = "runs one logged-out claude auth status under an empty CLAUDE_CONFIG_DIR; the controller runs it by hand"]
fn claim_2b_where_claude_json_lives_under_a_set_config_dir() {
    let scratch = Scratch::new("2b");
    let config = scratch.root.join("config");
    fs::create_dir_all(&config).unwrap();
    let before = stat_claude_json();
    let ran = try_claude(
        &["auth", "status"],
        &scratch.root,
        "",
        &[("CLAUDE_CONFIG_DIR", &config)],
    )
    .unwrap();
    let after = stat_claude_json();
    fact(
        "2b",
        "claude auth status under an empty CLAUDE_CONFIG_DIR: exit",
        format!("{:?}", ran.code),
    );
    // Only the login words: the rest of the answer is not printed.
    match serde_json::from_str::<Value>(&ran.stdout) {
        Ok(status) => fact(
            "2b",
            "its loggedIn and authMethod",
            format!("{} {}", status["loggedIn"], status["authMethod"]),
        ),
        Err(_) => fact(
            "2b",
            "its stdout (not JSON), lines",
            ran.stdout.lines().count(),
        ),
    }
    fact("2b", "its stderr", format!("{:?}", ran.stderr_tail()));
    let mut appeared = Vec::new();
    let mut stack = vec![config.clone()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            let relative = path
                .strip_prefix(&config)
                .unwrap_or(&path)
                .display()
                .to_string();
            if path.is_dir() {
                appeared.push(format!("{relative}/"));
                stack.push(path);
            } else {
                appeared.push(format!(
                    "{relative} ({} bytes)",
                    entry.metadata().map_or(0, |meta| meta.len())
                ));
            }
        }
    }
    appeared.sort();
    fact(
        "2b",
        "files that appeared in the set config dir",
        format!("{appeared:?}"),
    );
    fact(
        "2b",
        "a .claude.json beside the config dir",
        scratch.root.join(".claude.json").exists(),
    );
    fact(
        "2b",
        "~/.claude.json (inode, size, mtime) before -> after (another session on this PC may write it too)",
        format!("{before:?} -> {after:?} (changed: {})", before != after),
    );
}

#[test]
#[ignore = "starts one real claude --bg session (haiku); the controller runs it by hand"]
fn claim_5_the_row_words_mid_turn_and_waiting_for_input() {
    let scratch = Scratch::new("5");
    scratch.trust_clone();
    let prompt = "First run the shell command `sleep 30` with the Bash tool. When it has \
                  finished, use the AskUserQuestion tool to ask me one question, \"Red or \
                  blue?\", with the options Red and Blue. Do nothing else.\n";
    let (ran, id) = scratch.bg(
        &[&["--name", "claim-5"][..], &HAIKU_AUTO[..]].concat(),
        &scratch.clone_dir(),
        prompt,
    );
    let id = id.unwrap_or_else(|| panic!("no id: {:?} {:?}", ran.stdout, ran.stderr));
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);

    let start = Instant::now();
    let mut last = String::new();
    let mut waiting_polls = 0;
    while start.elapsed() < TURN_TIMEOUT && waiting_polls < 3 {
        let Some(row) = row_of(&id, true) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let now = json!([
            row["status"],
            row["state"],
            row["waitingFor"],
            row["pid"].is_number()
        ])
        .to_string();
        if now != last {
            fact(
                "5",
                &format!(
                    "at {:?}: [status, state, waitingFor, has pid]",
                    start.elapsed()
                ),
                format!("{now} (last tool_use: {:?})", last_tool_use(&session)),
            );
            last = now;
        }
        // A permission prompt (the classifier stopped the sleep) is a fact too, but the
        // claim is the word for input: keep watching until that one holds.
        if row["waitingFor"]
            .as_str()
            .is_some_and(|word| word != "permission prompt")
        {
            waiting_polls += 1;
        }
        thread::sleep(Duration::from_millis(500));
    }
    if let Some(row) = row_of(&id, true) {
        fact("5", "the row at the end", words(&row));
    }
    let stop = claude(&["stop", &id], &home(), "");
    fact("5", "claude stop <id>", format!("exit {:?}", stop.code));
}

#[test]
#[ignore = "starts two real claude --bg sessions (haiku); the controller runs it by hand"]
#[expect(
    clippy::too_many_lines,
    reason = "one claim's steps, read in the order they run"
)]
fn claim_7_the_bg_output_the_row_delay_and_the_cwds() {
    let scratch = Scratch::new("7");
    scratch.trust_clone();
    let (ran, id) = scratch.bg(
        &[
            &["--name", "claim-7", "--worktree", "claim-7"][..],
            &HAIKU_AUTO[..],
        ]
        .concat(),
        &scratch.clone_dir(),
        "Reply with exactly: DONE: first\n",
    );
    fact("7", "--bg exit", format!("{:?}", ran.code));
    fact(
        "7",
        "--bg stdout lines",
        format!("{:?}", ran.stdout.lines().collect::<Vec<_>>()),
    );
    fact("7", "--bg stderr", format!("{:?}", ran.stderr));
    let id = id.unwrap_or_else(|| panic!("no id in a `backgrounded` line"));
    fact(
        "7",
        "the id's line (the first stdout line)",
        format!("{:?}", ran.stdout.lines().next()),
    );

    let shown = wait_row(&id, |_| true);
    fact(
        "7",
        "the row showed after",
        format!("{:?}", shown.as_ref().map(|(_, after)| after)),
    );
    let (row, after) =
        wait_row(&id, |row| row["sessionId"].is_string()).expect("the row with a sessionId");
    fact(
        "7",
        "the row's sessionId showed after",
        format!("{after:?}"),
    );
    fact("7", "the live --worktree row", words(&row));
    fact(
        "7",
        "its startedAt's JSON type",
        if row["startedAt"].is_number() {
            "number"
        } else {
            "not a number"
        },
    );
    fact(
        "7",
        "every key of the row",
        format!(
            "{:?}",
            row.as_object().map(|map| map.keys().collect::<Vec<_>>())
        ),
    );
    let session = session_of(&row);
    fact(
        "7",
        "the first turn",
        format!("{:?}", wait_text(&session, "DONE: first")),
    );

    let stop = claude(&["stop", &id], &home(), "");
    fact(
        "7",
        "claude stop <id>",
        format!("exit {:?} {}", stop.code, stop.stderr_tail()),
    );
    thread::sleep(Duration::from_secs(1));
    if let Some(row) = row_of(&id, true) {
        fact("7", "the stopped original", words(&row));
    }

    let (copy_ran, copy) = scratch.bg(
        &[&["--resume", &session][..], &HAIKU_AUTO[..]].concat(),
        &scratch.clone_dir(),
        "Reply with exactly: DONE: copy\n",
    );
    fact(
        "7",
        "--bg --resume with flags: exit",
        format!("{:?}", copy_ran.code),
    );
    fact(
        "7",
        "--bg --resume with flags: stdout lines",
        format!("{:?}", copy_ran.stdout.lines().collect::<Vec<_>>()),
    );
    fact(
        "7",
        "--bg --resume with flags: stderr",
        format!("{:?}", copy_ran.stderr),
    );
    if let Some(copy) = copy {
        fact("7", "the copy's id differs from the original's", copy != id);
        if let Some((row, after)) = wait_row(&copy, |row| row["sessionId"].is_string()) {
            fact("7", "the copy's row showed after", format!("{after:?}"));
            fact("7", "the copy's row", words(&row));
            fact(
                "7",
                "the copy's turn",
                format!("{:?}", wait_text(&session_of(&row), "DONE: copy")),
            );
        }
    }
    if let Some(row) = row_of(&id, true) {
        fact("7", "the original at the end", words(&row));
    }
}

#[test]
#[ignore = "starts two real claude --bg sessions (haiku); the controller runs it by hand"]
fn claim_8_worktree_on_an_existing_worktree() {
    let scratch = Scratch::new("8");
    scratch.trust_clone();
    let flags = [
        &["--name", "claim-8", "--worktree", "claim-8"][..],
        &HAIKU_AUTO[..],
    ]
    .concat();
    let (_, first) = scratch.bg(
        &flags,
        &scratch.clone_dir(),
        "Reply with exactly: DONE: first\n",
    );
    let first = first.expect("the first id");
    let (row, _) = wait_row(&first, |row| row["sessionId"].is_string()).expect("the first row");
    fact("8", "the first row", words(&row));
    fact(
        "8",
        "the first turn",
        format!("{:?}", wait_text(&session_of(&row), "DONE: first")),
    );
    let stop = claude(&["stop", &first], &home(), "");
    fact("8", "claude stop <first>", format!("exit {:?}", stop.code));
    let worktrees =
        || git(&scratch.clone_dir(), &["worktree", "list", "--porcelain"]).replace('\n', " | ");
    fact("8", "git worktree list before the second", worktrees());

    let (ran, second) = scratch.bg(
        &flags,
        &scratch.clone_dir(),
        "Reply with exactly: DONE: second\n",
    );
    fact(
        "8",
        "the second --worktree claim-8: exit",
        format!("{:?}", ran.code),
    );
    fact(
        "8",
        "the second --worktree claim-8: stdout",
        format!("{:?}", ran.stdout),
    );
    fact(
        "8",
        "the second --worktree claim-8: stderr",
        format!("{:?}", ran.stderr),
    );
    if let Some(second) = second
        && let Some((row, _)) = wait_row(&second, |row| row["sessionId"].is_string())
    {
        fact("8", "the second row", words(&row));
        fact(
            "8",
            "the second runs in the first's folder",
            row["cwd"] == json!(scratch.clone_dir().join(".claude/worktrees/claim-8")),
        );
        fact(
            "8",
            "the second turn",
            format!("{:?}", wait_text(&session_of(&row), "DONE: second")),
        );
    }
    fact("8", "git worktree list after", worktrees());
    fact(
        "8",
        "git branch --list",
        git(&scratch.clone_dir(), &["branch", "--list"]).replace('\n', " | "),
    );
}

/// One copy of the claim-12 skill: its `SKILL.md` asks for `word`.
fn write_skill(file: &Path, name: &str, word: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        file,
        format!(
            "---\nname: {name}\ndescription: Use when asked for the claim twelve word.\n---\n\n\
             Reply with exactly this word and nothing else: {word}\n"
        ),
    )
    .unwrap();
}

#[test]
#[ignore = "runs two real claude -p sessions (haiku) and writes a scratch skill under the real config dir; the controller runs it by hand"]
fn claim_12_where_claude_loads_a_skill_from() {
    let scratch = Scratch::new("12");
    scratch.trust_clone();
    let tag = nonce();
    let name = format!("jarvis-claim-twelve-{tag}");
    let (marketplace, plugin) = (format!("jarvis-claims-{tag}"), "claim-twelve");
    let config = config_dir();
    let places = [
        scratch
            .clone_dir()
            .join(".claude/skills")
            .join(&name)
            .join("SKILL.md"),
        config.join("skills").join(&name).join("SKILL.md"),
        config
            .join("plugins/cache")
            .join(&marketplace)
            .join(plugin)
            .join("0.0.0/skills")
            .join(&name)
            .join("SKILL.md"),
    ];
    // Recorded before they exist, so the cleanup removes them whatever happens next.
    scratch
        .made
        .borrow_mut()
        .push(config.join("skills").join(&name));
    scratch
        .made
        .borrow_mut()
        .push(config.join("plugins/cache").join(&marketplace));
    let words_of: Vec<String> = (1..=3).map(|place| format!("PLACE{place}-{tag}")).collect();
    for (file, word) in places.iter().zip(&words_of) {
        write_skill(file, &name, word);
    }
    let manifest = config
        .join("plugins/cache")
        .join(&marketplace)
        .join(plugin)
        .join("0.0.0/.claude-plugin/plugin.json");
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    fs::write(
        &manifest,
        json!({"name": plugin, "version": "0.0.0"}).to_string(),
    )
    .unwrap();
    for (place, file) in places.iter().enumerate() {
        fact("12", &format!("D20 place {}", place + 1), file.display());
    }

    let ask = || {
        let ran = claude(
            &[
                "-p",
                "--model",
                "haiku",
                "--output-format",
                "json",
                "--allowedTools",
                "Skill",
            ],
            &scratch.clone_dir(),
            &format!("Use the skill {name} and do what it says.\n"),
        );
        let result = serde_json::from_str::<Value>(&ran.stdout).map_or_else(
            |_| format!("(not JSON, exit {:?}) {}", ran.code, ran.stderr_tail()),
            |object| object["result"].as_str().unwrap_or_default().to_owned(),
        );
        let loaded = words_of
            .iter()
            .position(|word| result.contains(word.as_str()))
            .map_or_else(|| "none".to_owned(), |at| format!("place {}", at + 1));
        (loaded, result)
    };
    let (loaded, result) = ask();
    fact(
        "12",
        "with all three places, the copy that loaded",
        format!("{loaded} (result {result:?})"),
    );
    fs::remove_dir_all(places[0].parent().unwrap()).unwrap();
    let (loaded, result) = ask();
    fact(
        "12",
        "with place 1 removed, the copy that loaded",
        format!("{loaded} (result {result:?})"),
    );

    print_real_plugin_skill(&config);
}

/// Claim 12: one real plugin skill's path and how deep it lies under `<config>/plugins`.
fn print_real_plugin_skill(config: &Path) {
    // One real plugin skill's path, from the official marketplace only (the cache's other
    // marketplaces may name an organisation).
    let official = config.join("plugins/cache/claude-plugins-official");
    let real = fs::read_dir(&official)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .flat_map(|plugin| {
            fs::read_dir(plugin.path())
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
        })
        .flat_map(|version| {
            fs::read_dir(version.path().join("skills"))
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
        })
        .map(|skill| skill.path().join("SKILL.md"))
        .find(|file| file.is_file());
    match real {
        Some(file) => {
            let components = file
                .strip_prefix(config.join("plugins"))
                .map_or(0, |rest| rest.components().count());
            fact("12", "one real plugin skill", file.display());
            fact(
                "12",
                "its path components under <config>/plugins, SKILL.md included",
                components,
            );
        }
        None => fact(
            "12",
            "one real plugin skill",
            "none under claude-plugins-official",
        ),
    }
}

#[test]
#[ignore = "starts a real claude --bg session (haiku) and resumes it once; the controller runs it by hand"]
fn claim_14_a_no_flag_resume_of_a_gone_row_continues_it() {
    let scratch = Scratch::new("14");
    scratch.trust_clone();
    let (_, id) = scratch.bg(
        &[&["--name", "claim-14"][..], &HAIKU_AUTO[..]].concat(),
        &scratch.clone_dir(),
        "Reply with exactly: DONE: first\n",
    );
    let id = id.expect("an id");
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);
    fact(
        "14",
        "the first turn",
        format!("{:?}", wait_text(&session, "DONE: first")),
    );
    let before = assistant_texts(&session).len();
    fact("14", "assistant messages before", before);

    let stop = claude(&["stop", &id], &home(), "");
    fact("14", "claude stop <id>", format!("exit {:?}", stop.code));
    thread::sleep(Duration::from_secs(1));
    fact(
        "14",
        "a row in claude agents --json (no --all) after the stop",
        row_of(&id, false).is_some(),
    );
    fact(
        "14",
        "a row in claude agents --json --all after the stop",
        row_of(&id, true).is_some(),
    );
    let rm = claude(&["rm", &id], &home(), "");
    fact(
        "14",
        "claude rm <id>",
        format!("exit {:?} {}", rm.code, rm.stderr_tail()),
    );
    let gone = row_of(&id, true).is_none();
    fact(
        "14",
        "the row is gone from claude agents --json --all",
        gone,
    );
    fact(
        "14",
        "the transcript after the rm",
        transcript(&session).is_some(),
    );

    let (ran, resumed) = scratch.bg(
        &["--resume", &session],
        &scratch.clone_dir(),
        "Continue: reply with exactly: DONE: second\n",
    );
    fact(
        "14",
        "--bg --resume <sessionId>, no flags: exit",
        format!("{:?}", ran.code),
    );
    fact(
        "14",
        "--bg --resume <sessionId>, no flags: stdout",
        format!("{:?}", ran.stdout),
    );
    fact(
        "14",
        "--bg --resume <sessionId>, no flags: stderr",
        format!("{:?}", ran.stderr),
    );
    let mut continued = None;
    if let Some(resumed) = resumed {
        fact("14", "the resume's id equals the original's", resumed == id);
        if let Some((row, _)) = wait_row(&resumed, |row| row["sessionId"].is_string()) {
            fact("14", "the resumed row", words(&row));
            fact(
                "14",
                "the resumed row's sessionId equals the original's",
                row["sessionId"] == json!(session),
            );
        }
        continued = wait_text(&session, "DONE: second");
    }
    fact(
        "14",
        "the original sessionId's transcript gained DONE: second",
        format!("{continued:?}"),
    );
    fact(
        "14",
        "assistant messages after",
        assistant_texts(&session).len(),
    );

    assert!(gone, "the row was not gone");
    assert!(
        continued.is_some(),
        "the resume did not continue the session"
    );
}

// ---------------------------------------------------------------------------------------
// Claims 3, 4, 13 and 15 (Plan 2B Task 1): a held call, its Allow copy, stop and resume,
// and `attach` by name

/// The one call claims 13, 3 and 15 hold and allow, character for character.
const INSTALL: &str = "npm install --save-exact left-pad";
/// Its rule on the Allow copy's `--allowedTools` (the plan's fixed argv element).
const INSTALL_RULE: &str = "Bash(npm install --save-exact left-pad)";
/// How long claim 13's session may take to be held on the install.
const HOLD_TIMEOUT: Duration = Duration::from_secs(90);

/// One `tool_use` of a transcript, with its `tool_result` part once one is written.
struct Call {
    id: String,
    name: String,
    input: Value,
    result: Option<Value>,
}

impl Call {
    fn command(&self) -> Option<&str> {
        self.input["command"].as_str()
    }

    fn is_install(&self) -> bool {
        self.name == "Bash" && self.command() == Some(INSTALL)
    }

    /// The result in one line: `is_error` and the first 200 characters of its text.
    fn result_words(&self) -> String {
        let Some(part) = &self.result else {
            return "no tool_result".to_owned();
        };
        let text = match &part["content"] {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            other => other.to_string(),
        };
        let text: String = text.chars().take(200).collect();
        format!("is_error {} {text:?}", part["is_error"])
    }
}

/// Every `tool_use` of `session`'s transcript, in order, each with its `tool_result`.
fn tool_calls(session: &str) -> Vec<Call> {
    let Some(text) = transcript(session).and_then(|path| fs::read_to_string(path).ok()) else {
        return Vec::new();
    };
    let entries: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect();
    let parts = |kind: &'static str| {
        entries
            .iter()
            .filter(move |entry| entry["type"] == kind)
            .filter_map(|entry| entry["message"]["content"].as_array())
            .flatten()
    };
    let mut calls: Vec<Call> = parts("assistant")
        .filter(|part| part["type"] == "tool_use")
        .map(|part| Call {
            id: part["id"].as_str().unwrap_or_default().to_owned(),
            name: part["name"].as_str().unwrap_or_default().to_owned(),
            input: part["input"].clone(),
            result: None,
        })
        .collect();
    for part in parts("user").filter(|part| part["type"] == "tool_result") {
        if let Some(call) = calls
            .iter_mut()
            .find(|call| part["tool_use_id"].as_str() == Some(call.id.as_str()))
        {
            call.result = Some(part.clone());
        }
    }
    calls
}

/// The transcript's last call with no `tool_result` yet.
fn pending_call(session: &str) -> Option<Call> {
    tool_calls(session)
        .into_iter()
        .rfind(|call| call.result.is_none())
}

/// Whether a row says its session waits: `status: waiting`, or `state: blocked` (the
/// engine's `domain::agents` reads both so).
fn row_waits(row: &Value) -> bool {
    row["status"] == "waiting" || row["state"] == "blocked"
}

/// Claim 13's session, held on the install.
struct Held {
    id: String,
    session: String,
    /// The held row's `cwd`: the worktree.
    cwd: PathBuf,
    /// The held call's `tool_use` id.
    call: String,
}

/// Claim 13's steps: a `gh-1` session in its worktree told to run [`INSTALL`], watched for
/// 90 s until its row waits with that Bash call as the transcript's last unanswered one.
fn hold_on_install(scratch: &Scratch, claim: &str) -> Option<Held> {
    scratch.trust_clone();
    // npm installs into the nearest folder with a package.json: without one in the clone
    // (the worktree is inside it) the install walked up to this repository's own root
    // (Plan 2B Task 1's first run added left-pad there).
    fs::write(
        scratch.clone_dir().join("package.json"),
        "{\"name\": \"claims-scratch\", \"private\": true}\n",
    )
    .expect("the scratch clone's package.json");
    let prompt = format!(
        "In the current folder, run exactly this shell command with the Bash tool, character \
         for character: {INSTALL}\nWhen it has finished, reply with exactly: DONE: installed\n"
    );
    let start = Instant::now();
    let (ran, id) = scratch.bg(
        &[
            &["--name", "gh-1", "--worktree", "gh-1"][..],
            if std::env::var("JARVIS_CLAIM_HOLD_MODE").as_deref() == Ok("default") {
                &HAIKU_DEFAULT[..]
            } else {
                &HAIKU_AUTO[..]
            },
        ]
        .concat(),
        &scratch.clone_dir(),
        &prompt,
    );
    fact(claim, "--bg gh-1: exit", format!("{:?}", ran.code));
    fact(claim, "--bg gh-1: stderr", format!("{:?}", ran.stderr));
    let id = id.unwrap_or_else(|| panic!("no id: {:?} {:?}", ran.stdout, ran.stderr));
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);

    let mut last = String::new();
    while start.elapsed() < HOLD_TIMEOUT {
        let (Some(row), pending) = (row_of(&id, true), pending_call(&session)) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let now = json!([row["status"], row["state"], row["waitingFor"]]).to_string();
        if now != last {
            fact(
                claim,
                &format!("at {:?}: [status, state, waitingFor]", start.elapsed()),
                format!(
                    "{now} (pending call: {:?})",
                    pending.as_ref().map(|call| (&call.name, call.command()))
                ),
            );
            last = now;
        }
        if let Some(call) = tool_calls(&session).iter().find(|call| call.is_install())
            && call.result.is_some()
        {
            fact(claim, "the install ran unheld", call.result_words());
            return None;
        }
        if let Some(call) = pending.filter(|call| call.name == "Bash")
            && row_waits(&row)
        {
            fact(
                claim,
                "held on a Bash call after",
                format!("{:?}", start.elapsed()),
            );
            fact(
                claim,
                "the held call's input.command",
                format!("{:?}", call.command()),
            );
            fact(
                claim,
                "it equals the prompt's command character for character",
                call.command() == Some(INSTALL),
            );
            fact(
                claim,
                "the held row's status, state, waitingFor",
                json!([row["status"], row["state"], row["waitingFor"]]),
            );
            fact(claim, "the held row", words(&row));
            let cwd = row["cwd"].as_str().map_or_else(
                || scratch.clone_dir().join(".claude/worktrees/gh-1"),
                PathBuf::from,
            );
            return Some(Held {
                id,
                session,
                cwd,
                call: call.id,
            });
        }
        thread::sleep(Duration::from_millis(500));
    }
    fact(claim, "held within 90 s", false);
    None
}

/// Claim 3's Allow: `claude stop <id>`, then a named `--resume` copy in the worktree with
/// [`INSTALL_RULE`] on `--allowedTools`, the approval on stdin. The copy's id and row.
fn allow_copy(scratch: &Scratch, held: &Held, claim: &str) -> Option<(String, Value)> {
    let stop = claude(&["stop", &held.id], &home(), "");
    fact(
        claim,
        "claude stop <held id>",
        format!("exit {:?} {}", stop.code, stop.stderr_tail()),
    );
    thread::sleep(Duration::from_secs(1));
    if let Some(row) = row_of(&held.id, true) {
        fact(claim, "the stopped original", words(&row));
    }
    let (ran, copy) = scratch.bg(
        &[
            &["--resume", &held.session, "--name", "gh-1"][..],
            &HAIKU_AUTO[..],
            &["--allowedTools", INSTALL_RULE, "--"][..],
        ]
        .concat(),
        &held.cwd,
        &format!(
            "The user approved on the HUD exactly this call: {INSTALL}. Run it now, then \
             continue your task.\n"
        ),
    );
    fact(claim, "the copy's --bg: exit", format!("{:?}", ran.code));
    fact(
        claim,
        "the copy's first stdout line",
        format!("{:?}", ran.stdout.lines().next()),
    );
    fact(claim, "the copy's id", format!("{copy:?}"));
    fact(claim, "the copy's stderr note", format!("{:?}", ran.stderr));
    let copy = copy?;
    let (row, _) = wait_row(&copy, |row| row["sessionId"].is_string())?;
    fact(claim, "the copy's row", words(&row));
    fact(claim, "the copy's cwd", &row["cwd"]);
    fact(
        claim,
        "the copy runs in the held session's worktree",
        row["cwd"] == json!(held.cwd),
    );
    Some((copy, row))
}

#[test]
#[ignore = "starts a real claude --bg session (haiku) that tries an npm install; the controller runs it by hand"]
fn claim_13_a_network_install_prompt_stops_the_worker_on_that_call() {
    let scratch = Scratch::new("13");
    let held = hold_on_install(&scratch, "13");
    if let Some(held) = &held {
        fact("13", "the held call's tool_use id", &held.call);
    }
    assert!(
        held.is_some(),
        "the session was not held on the install within 90 s"
    );
}

#[test]
#[ignore = "starts a real claude --bg session (haiku), stops it and runs a --resume copy with --allowedTools; the controller runs it by hand"]
fn claim_3_the_allow_copy_runs_in_auto_mode_in_the_worktree_and_the_rule_beats_the_classifier() {
    let scratch = Scratch::new("3");
    let held = hold_on_install(&scratch, "3").expect("claim 13's held session");
    let (copy, row) = allow_copy(&scratch, &held, "3").expect("the copy and its row");
    let session = session_of(&row);
    fact("3", "the copy's sessionId differs", session != held.session);

    let start = Instant::now();
    let (mut ran, mut held_again, mut waited, mut done) = (None, false, false, false);
    while start.elapsed() < TURN_TIMEOUT {
        let row = row_of(&copy, true);
        if row.as_ref().is_some_and(row_waits) {
            waited = true;
        }
        ran = tool_calls(&session)
            .into_iter()
            .find(|call| call.is_install() && call.result.is_some());
        held_again = row.as_ref().is_some_and(row_waits)
            && pending_call(&session).is_some_and(|call| call.is_install() && call.id != held.call);
        done = assistant_texts(&session)
            .iter()
            .any(|text| text.contains("DONE: installed"));
        if done || held_again {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }
    fact(
        "3",
        "a tool_result for the install in the copy's transcript",
        ran.as_ref()
            .map_or_else(|| "none".to_owned(), Call::result_words),
    );
    fact(
        "3",
        "that call is the inherited held one",
        ran.as_ref().is_some_and(|call| call.id == held.call),
    );
    fact("3", "the copy's row waited at any poll", waited);
    fact("3", "the copy stopped again on the same call", held_again);
    fact(
        "3",
        "DONE: installed",
        format!("{done} (after {:?})", start.elapsed()),
    );
    fact(
        "3",
        "package.json in the worktree names left-pad",
        fs::read_to_string(held.cwd.join("package.json"))
            .is_ok_and(|text| text.contains("left-pad")),
    );
    if let Some(row) = row_of(&copy, true) {
        fact("3", "the copy's row at the end", words(&row));
    }

    assert!(!held_again, "the copy was stopped again on the same call");
    assert!(ran.is_some(), "the copy's transcript has no install result");
    assert!(done, "the copy never replied DONE: installed");
}

#[test]
#[ignore = "starts two real claude --bg sessions (haiku), each stopped and resumed with no flags; the controller runs it by hand"]
#[expect(
    clippy::too_many_lines,
    reason = "one claim's two halves, read in the order they run"
)]
fn claim_4_stop_then_no_flag_resume_continues_after_an_ended_turn_and_mid_turn() {
    let scratch = Scratch::new("4");
    scratch.trust_clone();

    // An ended turn.
    let (_, id) = scratch.bg(
        &[&["--name", "claim-4a"][..], &HAIKU_AUTO[..]].concat(),
        &scratch.clone_dir(),
        "Reply with exactly: DONE: one\n",
    );
    let id = id.expect("an id");
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);
    fact(
        "4",
        "ended turn: DONE: one",
        format!("{:?}", wait_text(&session, "DONE: one")),
    );
    let stop = claude(&["stop", &id], &home(), "");
    fact(
        "4",
        "ended turn: claude stop <id>",
        format!("exit {:?}", stop.code),
    );
    thread::sleep(Duration::from_secs(1));
    let cwd = row_of(&id, true)
        .inspect(|row| fact("4", "ended turn: the stopped row", words(row)))
        .and_then(|row| row["cwd"].as_str().map(PathBuf::from))
        .unwrap_or_else(|| scratch.clone_dir());
    let (ran, resumed) = scratch.bg(
        &["--resume", &session],
        &cwd,
        "Reply with exactly: DONE: two\n",
    );
    fact(
        "4",
        "ended turn: --bg --resume, no flags: exit and stderr",
        format!("{:?} {:?}", ran.code, ran.stderr),
    );
    fact(
        "4",
        "ended turn: the resume's id equals the original's",
        resumed.as_deref() == Some(id.as_str()),
    );
    let two = wait_text(&session, "DONE: two");
    fact(
        "4",
        "ended turn: DONE: two under the same sessionId",
        format!("{two:?}"),
    );

    // Mid-turn: stopped 5 s into a 40 s sleep.
    let (_, id) = scratch.bg(
        &[&["--name", "claim-4b"][..], &HAIKU_AUTO[..]].concat(),
        &scratch.clone_dir(),
        "Run the shell command `sleep 40` with the Bash tool. When it has finished, reply \
         with exactly: DONE: three\n",
    );
    let id = id.expect("an id");
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);
    let is_sleep =
        |call: &Call| call.name == "Bash" && call.command().is_some_and(|c| c.contains("sleep"));
    let start = Instant::now();
    let mut started = false;
    while start.elapsed() < TURN_TIMEOUT && !started {
        started = tool_calls(&session).iter().any(is_sleep);
        thread::sleep(Duration::from_millis(500));
    }
    fact(
        "4",
        "mid-turn: the sleep call showed after",
        format!("{started} ({:?})", start.elapsed()),
    );
    thread::sleep(Duration::from_secs(5));
    if let Some(row) = row_of(&id, true) {
        fact("4", "mid-turn: the row before the stop", words(&row));
    }
    let stop = claude(&["stop", &id], &home(), "");
    fact(
        "4",
        "mid-turn: claude stop <id>",
        format!("exit {:?}", stop.code),
    );
    thread::sleep(Duration::from_secs(1));
    let cwd = row_of(&id, true)
        .inspect(|row| fact("4", "mid-turn: the stopped row", words(row)))
        .and_then(|row| row["cwd"].as_str().map(PathBuf::from))
        .unwrap_or_else(|| scratch.clone_dir());
    let (ran, resumed) = scratch.bg(
        &["--resume", &session],
        &cwd,
        "Reply with exactly: DONE: four\n",
    );
    fact(
        "4",
        "mid-turn: --bg --resume, no flags: exit and stderr",
        format!("{:?} {:?}", ran.code, ran.stderr),
    );
    fact(
        "4",
        "mid-turn: the resume's id equals the original's",
        resumed.as_deref() == Some(id.as_str()),
    );
    if let Some(resumed) = &resumed
        && let Some((row, _)) = wait_row(resumed, |row| row["sessionId"].is_string())
    {
        fact("4", "mid-turn: the resumed row", words(&row));
        fact(
            "4",
            "mid-turn: the resumed row's sessionId equals the original's",
            row["sessionId"] == json!(session),
        );
    }
    let four = wait_text(&session, "DONE: four");
    fact(
        "4",
        "mid-turn: DONE: four under the same sessionId",
        format!("{four:?}"),
    );
    let sleeps: Vec<String> = tool_calls(&session)
        .iter()
        .filter(|call| is_sleep(call))
        .map(|call| format!("{} {:?}: {}", call.id, call.command(), call.result_words()))
        .collect();
    fact(
        "4",
        "mid-turn: the transcript's sleep calls and their results",
        format!("{sleeps:?}"),
    );
    fact(
        "4",
        "mid-turn: DONE: three in the transcript",
        assistant_texts(&session)
            .iter()
            .any(|text| text.contains("DONE: three")),
    );
    fact(
        "4",
        "mid-turn: the last assistant text",
        format!("{:?}", assistant_texts(&session).last()),
    );

    assert!(
        two.is_some(),
        "the ended turn's resume did not continue the session"
    );
}

/// `timeout 10 claude attach <target>` with stdin closed and `TERM=dumb`.
fn attach(target: &str) -> io::Result<Ran> {
    let mut command = Command::new(which("timeout"));
    claude_env(&mut command)
        .arg("10")
        .arg(which("claude"))
        .args(["attach", target])
        .current_dir(home())
        .env("TERM", "dumb")
        .stdin(Stdio::null());
    let output = command.output()?;
    Ok(Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

#[test]
#[ignore = "starts a real claude --bg session (haiku) and its Allow copy, then runs claude attach on them; the controller runs it by hand"]
fn claim_15_attach_with_a_stopped_original_and_a_live_copy_of_one_name() {
    let scratch = Scratch::new("15");
    let held = hold_on_install(&scratch, "15").expect("claim 13's held session");
    let (copy, row) = allow_copy(&scratch, &held, "15").expect("the copy and its row");
    let copy_session = session_of(&row);
    let which_one = |ran: &Ran| {
        let text = format!("{}{}", ran.stdout, ran.stderr);
        let original = text.contains(&held.id) || text.contains(&held.session);
        let live = text.contains(&copy) || text.contains(&copy_session);
        match (original, live) {
            (true, false) => "the stopped original",
            (false, true) => "the live copy",
            (true, true) => "both are named",
            (false, false) => "not told",
        }
    };
    for target in ["gh-1", copy.as_str()] {
        match attach(target) {
            Ok(ran) => {
                fact(
                    "15",
                    &format!("claude attach {target}: exit"),
                    format!("{:?}", ran.code),
                );
                fact(
                    "15",
                    &format!("claude attach {target}: stdout"),
                    format!("{:?}", ran.stdout),
                );
                fact(
                    "15",
                    &format!("claude attach {target}: stderr"),
                    format!("{:?}", ran.stderr),
                );
                fact(
                    "15",
                    &format!("claude attach {target}: attached to"),
                    which_one(&ran),
                );
            }
            Err(error) => fact("15", &format!("claude attach {target}"), error),
        }
    }
    if let Some(row) = row_of(&held.id, true) {
        fact("15", "the original at the end", words(&row));
    }
    if let Some(row) = row_of(&copy, true) {
        fact("15", "the copy at the end", words(&row));
    }
}

// ---------------------------------------------------------------------------------------
// Plan 2C: claims 6 and 10

/// The design Agent's name and worktree in claim 6, as `WorkerName` spells a design Agent.
const DESIGN_AGENT: &str = "gh-1-design";

/// The line after the last `PROPOSALS:` line of `text`, and whether its last word parses as
/// an `http(s)` URL.
fn proposal_of(text: &str) -> Option<(String, bool)> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let at = lines
        .iter()
        .rposition(|line| line.starts_with("PROPOSALS:"))?;
    let line = lines.get(at + 1)?;
    let parses = line.rsplit(' ').next().is_some_and(|word| {
        url::Url::parse(word).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    });
    Some(((*line).to_owned(), parses))
}

#[test]
#[ignore = "starts a real claude --bg design session (haiku) that publishes an Artifact; the controller runs it by hand"]
fn claim_6_a_bg_session_publishes_an_artifact_with_no_person() {
    let scratch = Scratch::new("6");
    scratch.trust_clone();
    let prompt = "Use the Artifact tool to publish one HTML page titled \"Claim six\" whose \
                  whole body is the one line <p>claim six</p>. Ask me nothing. When it is \
                  published, end your reply with a line PROPOSALS: and, on the next line, the \
                  page's title, one space and the URL the Artifact tool gave you. Do nothing \
                  else.\n";
    let (ran, id) = scratch.bg(
        &[
            &["--name", DESIGN_AGENT, "--worktree", DESIGN_AGENT][..],
            &HAIKU_AUTO[..],
        ]
        .concat(),
        &scratch.clone_dir(),
        prompt,
    );
    let id = id.unwrap_or_else(|| panic!("no id: {:?} {:?}", ran.stdout, ran.stderr));
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);

    let start = Instant::now();
    let mut last = String::new();
    let mut waited_on = None;
    while start.elapsed() < TURN_TIMEOUT {
        let Some(row) = row_of(&id, true) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let now = json!([row["status"], row["state"], row["waitingFor"]]).to_string();
        if now != last {
            fact(
                "6",
                &format!("at {:?}: [status, state, waitingFor]", start.elapsed()),
                format!("{now} (last tool_use: {:?})", last_tool_use(&session)),
            );
            last = now;
        }
        let pending = pending_call(&session);
        if row_waits(&row) && pending.is_some() {
            // Held on a call: a person would have to answer it.
            waited_on = pending.map(|call| format!("{} {}", call.name, call.input));
            break;
        }
        let ended = row["state"] != "working" && pending.is_none();
        if ended
            && assistant_texts(&session)
                .iter()
                .any(|text| text.contains("PROPOSALS:"))
        {
            break;
        }
        thread::sleep(Duration::from_secs(1));
    }
    fact("6", "seconds watched", start.elapsed().as_secs());
    let calls = tool_calls(&session);
    for call in &calls {
        fact(
            "6",
            &format!("tool call {}", call.name),
            format!("input {} -> {}", call.input, call.result_words()),
        );
    }
    let artifact_loaded = calls.iter().any(|call| {
        call.name.to_ascii_lowercase().contains("artifact")
            && call
                .result
                .as_ref()
                .is_some_and(|result| result["is_error"] != true)
    });
    fact(
        "6",
        "an Artifact tool call answered without an error",
        artifact_loaded,
    );
    fact(
        "6",
        "the row waited on a person (waiting or blocked, with a pending call)",
        waited_on.as_deref().unwrap_or("no"),
    );
    if let Some(row) = row_of(&id, true) {
        fact("6", "the row at the end", words(&row));
    }
    let last_text = assistant_texts(&session)
        .into_iter()
        .rfind(|text| !text.trim().is_empty())
        .unwrap_or_default();
    fact("6", "the transcript's last text", format!("{last_text:?}"));
    match proposal_of(&last_text) {
        Some((line, parses)) => fact(
            "6",
            "the proposal line, and whether its URL parses as http(s)",
            format!("{line:?} -> {parses}"),
        ),
        None => fact(
            "6",
            "the proposal line",
            "no PROPOSALS: line with a line after it",
        ),
    }
}

/// Issue #26's check, by hand: the design Agent's way, one Design artifact with an artboard per
/// proposal. A `claude --bg` session with no person makes a Design artifact through the
/// Artifact tool (its quickstart with the intent `design`) with two artboards, publishes it
/// once, saves each artboard as a page `<copies>/1.html` and `<copies>/2.html`, and ends on the
/// block the engine reads (`design::parse`): `PROPOSALS:`, the artifact's URL alone, then each
/// artboard's name. The facts: each tool call and its result, whether the row waited on a
/// person, the block's lines, whether its first line is an `http(s)` URL alone, and each page's
/// size. The check passes when an Artifact call made the Design artifact without an error, the
/// row never waited, the block is `PROPOSALS:` + one URL + the two names, and both pages exist
/// and are not empty.
#[test]
#[ignore = "starts a real claude --bg design session (haiku) that makes a Design artifact; the maintainer runs it by hand"]
fn claim_26_a_bg_session_makes_a_design_artifact_and_saves_each_artboard() {
    let scratch = Scratch::new("26");
    scratch.trust_clone();
    let copies = scratch.root.join("copies");
    fs::create_dir_all(&copies).unwrap();
    let prompt = format!(
        "Use the Artifact tool's quickstart with the intent 'design' to make one Design \
         artifact with two artboards, named \"Claim one\" and \"Claim two\", each a card with \
         its name as its title. Ask me nothing. Publish the artifact once, and keep the URL the \
         publish gives. Save each artboard as one whole HTML page that draws it alone: \"Claim \
         one\" as {copies}/1.html and \"Claim two\" as {copies}/2.html. End your reply with the \
         line PROPOSALS:, then a line with the artifact's URL alone, then the line Claim one, \
         then the line Claim two. Do nothing else.\n",
        copies = copies.display()
    );
    let (ran, id) = scratch.bg(
        &[
            &["--name", DESIGN_AGENT, "--worktree", DESIGN_AGENT][..],
            &HAIKU_AUTO[..],
        ]
        .concat(),
        &scratch.clone_dir(),
        &prompt,
    );
    let id = id.unwrap_or_else(|| panic!("no id: {:?} {:?}", ran.stdout, ran.stderr));
    let (row, _) = wait_row(&id, |row| row["sessionId"].is_string()).expect("the row");
    let session = session_of(&row);

    let start = Instant::now();
    let mut waited_on = None;
    while start.elapsed() < TURN_TIMEOUT {
        let Some(row) = row_of(&id, true) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let pending = pending_call(&session);
        if row_waits(&row) && pending.is_some() {
            waited_on = pending.map(|call| format!("{} {}", call.name, call.input));
            break;
        }
        if row["state"] != "working"
            && pending.is_none()
            && assistant_texts(&session)
                .iter()
                .any(|text| text.contains("PROPOSALS:"))
        {
            break;
        }
        thread::sleep(Duration::from_secs(1));
    }
    fact("26", "seconds watched", start.elapsed().as_secs());
    for call in &tool_calls(&session) {
        fact(
            "26",
            &format!("tool call {}", call.name),
            format!("input {} -> {}", call.input, call.result_words()),
        );
    }
    fact(
        "26",
        "the row waited on a person (waiting or blocked, with a pending call)",
        waited_on.as_deref().unwrap_or("no"),
    );
    let last_text = assistant_texts(&session)
        .into_iter()
        .rfind(|text| !text.trim().is_empty())
        .unwrap_or_default();
    fact("26", "the transcript's last text", format!("{last_text:?}"));
    let lines: Vec<&str> = last_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let block = lines
        .iter()
        .rposition(|line| *line == "PROPOSALS:")
        .map(|at| &lines[at + 1..]);
    fact(
        "26",
        "the block's lines after PROPOSALS:",
        format!("{block:?}"),
    );
    let artifact_alone = block.and_then(|block| block.first()).is_some_and(|line| {
        !line.contains(char::is_whitespace)
            && url::Url::parse(line).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    });
    fact(
        "26",
        "its first line is the artifact's http(s) URL alone",
        artifact_alone,
    );
    for k in 1..=2 {
        let page = copies.join(format!("{k}.html"));
        fact(
            "26",
            &format!("the page {k}.html, bytes"),
            fs::metadata(&page)
                .map_or_else(|error| error.to_string(), |meta| meta.len().to_string()),
        );
    }
}

/// Claim 10's one-field schema.
fn claim_10_schema() -> String {
    json!({
        "type": "object",
        "properties": {"word": {"type": "string"}},
        "required": ["word"],
        "additionalProperties": false,
    })
    .to_string()
}

const CLAIM_10_PROMPT: &str = "Answer with the word blue as the field word. Use no tool.\n";

/// The keys of a JSON object, in one line.
fn keys_of(value: &Value) -> String {
    let keys: Vec<&String> = value
        .as_object()
        .map(|map| map.keys().collect())
        .unwrap_or_default();
    format!("{keys:?}")
}

#[test]
#[ignore = "runs two real claude -p calls (haiku); the controller runs it by hand"]
fn claim_10_stream_json_carries_the_rate_limit_windows() {
    let scratch = Scratch::new("10");
    // As claim 12's `-p` calls: the clone trusted, so no trust notice stands in for the JSON.
    scratch.trust_clone();
    let schema = claim_10_schema();
    let ran = claude(
        &[
            "-p",
            "--model",
            "haiku",
            "--output-format",
            "stream-json",
            "--verbose",
            "--json-schema",
            &schema,
        ],
        &scratch.clone_dir(),
        CLAIM_10_PROMPT,
    );
    fact(
        "10",
        "stream-json: exit",
        format!("{:?} {}", ran.code, ran.stderr_tail()),
    );
    let lines: Vec<Value> = ran
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|_| json!({"type": "(not JSON)", "line": line}))
        })
        .collect();
    for (at, line) in lines.iter().enumerate() {
        fact(
            "10",
            &format!("line {at} [type, subtype]"),
            json!([line["type"], line["subtype"]]),
        );
        if line["type"] == "rate_limit_event" {
            fact(
                "10",
                &format!("line {at} rate_limit_event keys"),
                keys_of(line),
            );
            fact("10", &format!("line {at} rate_limit_event"), line);
        }
    }
    let holds = |line: Option<&Value>, key: &str| line.is_some_and(|line| !line[key].is_null());
    let result = lines.iter().rfind(|line| line["type"] == "result");
    fact(
        "10",
        "stream-json: the last result line holds [structured_output, total_cost_usd]",
        json!([
            holds(result, "structured_output"),
            holds(result, "total_cost_usd")
        ]),
    );
    if let Some(result) = result {
        fact("10", "stream-json: the result line's keys", keys_of(result));
        fact(
            "10",
            "stream-json: structured_output",
            &result["structured_output"],
        );
        fact(
            "10",
            "stream-json: total_cost_usd",
            &result["total_cost_usd"],
        );
    }

    // The `json` form, as the rater and the QA author call it today, for the comparison.
    let ran = claude(
        &[
            "-p",
            "--model",
            "haiku",
            "--output-format",
            "json",
            "--json-schema",
            &schema,
        ],
        &scratch.clone_dir(),
        CLAIM_10_PROMPT,
    );
    let object = serde_json::from_str::<Value>(&ran.stdout).ok();
    fact(
        "10",
        "json: exit, and the object holds [structured_output, total_cost_usd]",
        format!(
            "{:?} {}",
            ran.code,
            json!([
                holds(object.as_ref(), "structured_output"),
                holds(object.as_ref(), "total_cost_usd")
            ])
        ),
    );
    if let Some(object) = &object {
        fact("10", "json: the object's keys", keys_of(object));
    }
}

// ---------------------------------------------------------------------------------------
// Plan 3A claim F: the design check as a `-p` call that reads a pull request

/// The tools Task 11's design check may use: reads only, never `Bash(gh:*)` nor
/// `Bash(gh api:*)`, which reach writes. Task 11 owns the real list; the Artifact and Figma
/// read tools are named by what this claim finds.
const DESIGN_CHECK_TOOLS: [&str; 9] = [
    "Artifact",
    "Read",
    "Bash(gh pr view:*)",
    "Bash(gh pr diff:*)",
    "Bash(gh issue view:*)",
    "WebFetch(domain:github.com)",
    "WebFetch(domain:user-images.githubusercontent.com)",
    "WebFetch(domain:private-user-images.githubusercontent.com)",
    "WebFetch(domain:claude.ai)",
];

/// One tool call or result of a `stream-json` line, shortened, for the record.
fn stream_facts(claim: &str, line: &str) {
    let Ok(object) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let blocks = object["message"]["content"].as_array();
    for block in blocks.into_iter().flatten() {
        if block["type"] == "tool_use" {
            let input = block["input"].to_string();
            let short: String = input.chars().take(200).collect();
            fact(claim, "tool call", format!("{} {short}", block["name"]));
        }
    }
    if object["type"] == "result" {
        fact(claim, "is_error", &object["is_error"]);
        fact(claim, "last text", &object["result"]);
        fact(claim, "permission_denials", &object["permission_denials"]);
    }
}

#[test]
#[ignore = "runs two real claude -p calls (haiku, opus) that read a private test pull request with gh; the controller runs it by hand"]
fn claim_f_design_check_reads_the_pr() {
    let (Ok(repo), Ok(pr)) = (
        std::env::var("JARVIS_TEST_REPO"),
        std::env::var("JARVIS_TEST_PR"),
    ) else {
        eprintln!(
            "skipped: set JARVIS_TEST_REPO=<owner>/<name> and JARVIS_TEST_PR=<n> (a private test \
             PR whose body holds screenshots; optional JARVIS_TEST_ARTIFACT_URL, an Artifact page) \
             to run claim F"
        );
        return;
    };
    let artifact = std::env::var("JARVIS_TEST_ARTIFACT_URL").ok();
    let dir = claims_dir().join("f");
    fs::create_dir_all(&dir).unwrap();
    let mut prompt = format!(
        "Read the pull request {repo}#{pr}: its body, its diff, and every image or link in its \
         body. "
    );
    if let Some(url) = &artifact {
        prompt = format!("{prompt}Also read the page {url}. ");
    }
    prompt.push_str(
        "Then list, one line each, everything you read, the tool you read it with, and for each \
         screenshot whether you could see it and what it shows in a few words. Say plainly what \
         you could not read. Write nothing to any place.\n",
    );
    let tools = DESIGN_CHECK_TOOLS.join(",");
    for model in ["haiku", "opus"] {
        let mut args = vec![
            "-p",
            "--model",
            model,
            "--output-format",
            "stream-json",
            "--verbose",
            "--allowedTools",
            &tools,
        ];
        if model == "opus" {
            args.extend(["--effort", "medium"]);
        }
        let claim = format!("F {model}");
        let ran = claude(&args, &dir, &prompt);
        fact(&claim, "exit", format!("{:?}", ran.code));
        fact(&claim, "stderr tail", ran.stderr_tail());
        for line in ran.stdout.lines() {
            stream_facts(&claim, line);
        }
    }
}

/// Claim 67 (issue #67): the automated QA run's real call, as the engine asks it (`qa_run`'s
/// argv, tools and prompt), on a page of the scratch folder opened as a `file://` address: does
/// `npx` install a headless Chromium of the pinned Playwright, does the call stay inside its
/// tools (`Bash(npx:*)`, `Bash(node:*)`, `Read` and `Edit` in its work folder), and does it answer
/// the schema with a screenshot the work folder holds. The work folder stands in for the helper's
/// stage folder. Prints the denials, the answer and the folder's files.
#[test]
#[ignore = "runs a real claude -p (sonnet) that downloads Playwright and Chromium with npx; the controller runs it by hand"]
fn claim_67_an_automated_qa_run_drives_a_headless_chromium_through_npx() {
    use jarvis_engine::domain::cli_agent::CliAgent;
    use jarvis_engine::domain::qa_run::{RunInput, run_call, run_prompt};
    use jarvis_engine::domain::routing::FenceId;

    let scratch = Scratch::new("67");
    scratch.trust_clone();
    let page = scratch.root.join("site/index.html");
    fs::create_dir_all(page.parent().unwrap()).unwrap();
    fs::write(
        &page,
        "<!doctype html><title>Runs</title><h1>Runs</h1><button id=export>Export</button>\n",
    )
    .unwrap();
    let folder = scratch.root.join("state/attachments/qa-run-claim-67");
    fs::create_dir_all(&folder).unwrap();
    let folder_text = folder.to_string_lossy().into_owned();
    let tests: Vec<jarvis_engine::domain::QaTest> = serde_json::from_value(json!([
        {"id": "QA1", "criterion": "A1", "role": "visitor", "title": "The page shows an Export button",
         "steps": ["Open the page."], "expected": "A button named Export.", "result": null},
        {"id": "QA2", "criterion": "A2", "role": "visitor", "title": "The heading reads Orders",
         "steps": ["Open the page."], "expected": "The heading reads Orders.", "result": null},
    ]))
    .unwrap();
    let url = format!("file://{}", page.display());
    let prompt = run_prompt(&RunInput {
        n: "67",
        repo: "acme/acme-demo",
        url: &url,
        sha: "0000000",
        login: "",
        folder: &folder_text,
        tests: &tests,
        fence: &FenceId::from_bytes([6, 7, 6, 7, 6, 7, 6, 7]),
    })
    .unwrap();
    let argv = CliAgent::Claude.argv(&run_call(
        &folder_text,
        &jarvis_engine::domain::repo_settings::RepoSettings::defaults().bounds(),
    ));
    fact("67", "argv", format!("{:?}", &argv[1..]));
    let call_args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();

    let started = Instant::now();
    let ran = claude(&call_args, &scratch.clone_dir(), &prompt);

    fact("67", "exit", format!("{:?}", ran.code));
    fact("67", "took", format!("{:?}", started.elapsed()));
    let result = ran
        .stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .rfind(|line| line["type"] == "result")
        .unwrap_or(Value::Null);
    fact("67", "is_error", &result["is_error"]);
    fact("67", "total_cost_usd", &result["total_cost_usd"]);
    fact("67", "permission_denials", &result["permission_denials"]);
    fact("67", "structured_output", &result["structured_output"]);
    let files: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| {
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or_default();
            format!("{} ({size} bytes)", entry.file_name().to_string_lossy())
        })
        .collect();
    fact("67", "the work folder's files", format!("{files:?}"));
    let answered = &result["structured_output"]["tests"];
    assert_eq!(answered[0]["verdict"], "passed", "{result}");
    assert_eq!(answered[1]["verdict"], "failed", "{result}");
    let shot = answered[0]["screenshot"].as_str().unwrap_or_default();
    assert!(
        folder.join(shot).is_file(),
        "QA1's screenshot {shot:?} is in the work folder"
    );
    assert!(
        fs::metadata(folder.join(shot)).unwrap().len() <= 256 * 1024,
        "under the helper's read cap"
    );
}
