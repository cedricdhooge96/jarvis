//! The `jarvis-engine` binary over stdio: frames on stdout, exit codes, the data-folder lock.
//!
//! Each test spawns the real binary on a temp data folder. Every read waits at most
//! [`READ_TIMEOUT`], so an engine that hangs fails the test instead of blocking it.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_engine::domain::HostName;
use serde_json::{Value, json};
use tempfile::TempDir;

/// The longest wait for a frame that should come. Only a hang reaches it, so it is far above a
/// fast run: 16 test threads on a 4-core hosted runner once took over 5 s for one frame.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// For the 19.9 MiB frames: a debug build on a slow CI runner needs more than 5 s for them.
const LARGE_READ_TIMEOUT: Duration = Duration::from_secs(60);
const MIB: usize = 1024 * 1024;

/// One running engine, with its stdout read line by line on a thread.
///
/// Its home (`HOME`, and `USERPROFILE` for Windows) is an empty temp folder and its `PATH`
/// an empty one, so the `local` host's
/// helper finds no tools (no `claude` or `gh` run, nothing goes to the network) and scans
/// one empty clone root: the host settles in moments.
struct Engine {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stderr: Option<JoinHandle<String>>,
    home: TempDir,
    #[cfg_attr(
        not(unix),
        expect(
            dead_code,
            reason = "held for its drop on every OS; only the unix tests put a fake ssh in it"
        )
    )]
    path_folder: TempDir,
}

impl Engine {
    fn serve(dir: &Path, extra: &[&str]) -> Self {
        Self::spawn_with(dir, extra, &[])
    }

    fn spawn_with(dir: &Path, extra: &[&str], env: &[(&str, &str)]) -> Self {
        let mut args = vec!["serve", "--data-dir", dir.to_str().unwrap()];
        args.extend_from_slice(extra);
        Self::spawn(&args, env)
    }

    fn spawn(args: &[&str], env: &[(&str, &str)]) -> Self {
        let home = TempDir::new().unwrap();
        let path = TempDir::new().unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"));
        // `serve`, then a `wsl.exe` that is not there: no test boots this machine's WSL, whose
        // distros, read late, would publish a snapshot at any moment (Windows finds the real
        // one in System32 whatever PATH says).
        let (serve, rest) = args.split_first().expect("a subcommand");
        command
            .arg(serve)
            .arg("--wsl-program")
            .arg(path.path().join("wsl.exe"))
            .args(rest)
            .env_remove("RUST_LOG")
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("PATH", path.path())
            // No shell to ask (issue #24): the helper's own `PATH`, this one, is the one searched.
            .env("SHELL", "/bin/false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in env {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("spawn jarvis-engine");
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        // Drained on its own thread, so a chatty RUST_LOG never fills the pipe.
        let mut stderr = child.stderr.take().unwrap();
        let stderr = thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        Self {
            stdin: child.stdin.take(),
            child,
            lines,
            stderr: Some(stderr),
            home,
            path_folder: path,
        }
    }

    fn send(&mut self, frame: &Value) {
        let mut line = serde_json::to_vec(frame).unwrap();
        line.push(b'\n');
        self.send_raw(&line);
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        stdin.write_all(bytes).unwrap();
        stdin.flush().unwrap();
    }

    /// The next frame, whatever it is. A live fact (a host's probe, a request's task waiting for
    /// a host) publishes a snapshot at any moment after `hello`, so a read that expects a reply
    /// goes through [`Engine::reply`], [`Engine::snapshot_then_reply`] or
    /// [`Engine::reply_committing_nothing`], never through this.
    fn next(&self) -> Value {
        self.next_within(READ_TIMEOUT)
    }

    /// The next reply, past the snapshots (and the `notify` frames) before it.
    fn reply(&self) -> Value {
        self.until_reply().1
    }

    /// The next reply to a request that commits nothing: every snapshot before it is a live
    /// fact's, with the state and the inbox of `before` (the newest snapshot the test holds).
    /// With no snapshot between, the reply's `rev` is `before`'s; a live fact may raise it, but
    /// never past the newest snapshot written before the reply.
    fn reply_committing_nothing(&self, before: &Value) -> Value {
        let (snapshots, reply) = self.until_reply();
        for snapshot in &snapshots {
            assert_eq!(
                (&snapshot["state"], &snapshot["inbox"]),
                (&before["state"], &before["inbox"]),
                "only a live fact's snapshot before {reply}: {snapshot}"
            );
        }
        let rev = reply["rev"].as_u64();
        match snapshots.last() {
            None => assert_eq!(reply["rev"], before["rev"], "{reply}"),
            Some(newest) => assert!(
                before["rev"].as_u64() <= rev && rev <= newest["rev"].as_u64(),
                "{before} {newest} {reply}"
            ),
        }
        reply
    }

    /// The next frame that is not a snapshot.
    fn next_past_snapshots(&self) -> Value {
        loop {
            let frame = self.next();
            if frame["type"] != "snapshot" {
                return frame;
            }
        }
    }

    /// Reads frames up to the next reply: the last snapshot before it, which holds its commit
    /// (its `rev` at least the reply's: a live fact's snapshot may replace the commit's one not
    /// yet written, as the loose group's task reads its hosts), and the reply.
    fn snapshot_then_reply(&self) -> (Value, Value) {
        let mut snapshot = Value::Null;
        loop {
            let frame = self.next();
            match frame["type"].as_str() {
                Some("snapshot") => snapshot = frame,
                Some("reply") => {
                    assert_eq!(snapshot["type"], "snapshot", "a snapshot before {frame}");
                    assert!(
                        snapshot["rev"].as_u64() >= frame["rev"].as_u64(),
                        "{snapshot} {frame}"
                    );
                    return (snapshot, frame);
                }
                _ => {}
            }
        }
    }

    fn next_within(&self, timeout: Duration) -> Value {
        let line = self
            .lines
            .recv_timeout(timeout)
            .unwrap_or_else(|_| panic!("a frame within {timeout:?}"));
        serde_json::from_str(&line).expect("a JSON frame")
    }

    /// Reads frames up to the next reply: returns the snapshots before it and the reply. A
    /// host event may publish a snapshot between a commit's snapshot and its reply, and the
    /// writer writes the newest snapshot first, so a reply follows its commit's snapshot or a
    /// newer one.
    fn until_reply(&self) -> (Vec<Value>, Value) {
        self.until_reply_within(READ_TIMEOUT)
    }

    /// [`Engine::until_reply`], each frame waited for up to `timeout`.
    fn until_reply_within(&self, timeout: Duration) -> (Vec<Value>, Value) {
        let mut snapshots = Vec::new();
        loop {
            let frame = self.next_within(timeout);
            match frame["type"].as_str() {
                Some("snapshot") => snapshots.push(frame),
                Some("reply") => return (snapshots, frame),
                // A connect with no batch reads its Setup at once (P5-C10): its card's `notify`
                // can land between a commit and its reply.
                Some("notify") => {}
                _ => panic!("not a snapshot, a notify or a reply: {frame}"),
            }
        }
    }

    /// Sends `hello` again until the newest snapshot shows the gateway's `error` as `error`.
    /// The report can land before the test reads a frame, so this reads the current snapshot
    /// rather than wait for a next one.
    fn until_gateway_error(&mut self, error: &str) {
        let deadline = Instant::now() + READ_TIMEOUT;
        loop {
            let (_, _, newest) = self.hello_raw();
            if newest["gateway"]["error"] == error {
                return;
            }
            assert!(Instant::now() < deadline, "no gateway report: {newest}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Sends `hello` and reads up to its reply: returns the first snapshot, the reply, and
    /// the newest snapshot before the reply. The reply's `rev` is the store's at `hello`;
    /// the first snapshot is hello's or, when a host event published again before the writer
    /// got to it, a newer one.
    fn hello_raw(&mut self) -> (Value, Value, Value) {
        self.send(&json!({"type": "hello", "req": "h", "protocol": jarvis_engine::protocol::PROTOCOL_VERSION}));
        let (snapshots, reply) = self.until_reply();
        let (Some(first), Some(newest)) = (snapshots.first(), snapshots.last()) else {
            panic!("hello publishes a snapshot before its reply: {reply}");
        };
        assert!(first["rev"].as_u64() >= reply["rev"].as_u64(), "{reply}");
        (first.clone(), reply, newest.clone())
    }

    /// Sends `hello`, reads its frames, and then the host snapshots until every host has
    /// settled (see [`settled`]); returns the newest snapshot and the reply. No host event
    /// follows, so the frames after it are the requests' own.
    fn hello(&mut self) -> (Value, Value) {
        let (_, reply, newest) = self.hello_raw();
        (self.settle(newest), reply)
    }

    /// Reads snapshots from `snapshot` on until every host has settled; returns the last.
    fn settle(&self, mut snapshot: Value) -> Value {
        while !settled(&snapshot) {
            snapshot = self.next();
            assert_eq!(
                snapshot["type"], "snapshot",
                "only host snapshots: {snapshot}"
            );
        }
        snapshot
    }

    fn close_stdin(&mut self) {
        self.stdin = None;
    }

    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + READ_TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "the engine did not exit within 5 s"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Everything the engine wrote to stderr; call after it exited.
    fn stderr(&mut self) -> String {
        self.stderr.take().unwrap().join().unwrap()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Whether every host of `snapshot` is done connecting: `ok` with its logins read, or down
/// (`unreachable`, `out-of-date`) until a retry.
fn settled(snapshot: &Value) -> bool {
    let Some(hosts) = snapshot["hosts"].as_array() else {
        return false;
    };
    let up: Vec<&Value> = hosts
        .iter()
        .filter(|host| host["state"]["type"] == "ok")
        .map(|host| &host["name"])
        .collect();
    hosts
        .iter()
        .all(|host| match host["state"]["type"].as_str() {
            Some("ok") => !host["auth"].is_null(),
            Some("unreachable" | "out-of-date") => true,
            _ => false,
        })
        && swept(snapshot, &up)
}

/// Whether the sweep at start (and the one a helper's connect asks) has read every machine that
/// is up: its report is a live publish that raises `rev` at any moment until then. No sweep runs
/// under the write guard, where `resources` is absent.
fn swept(snapshot: &Value, up: &[&Value]) -> bool {
    snapshot["resources"].as_array().is_none_or(|machines| {
        machines
            .iter()
            .all(|machine| machine["kind"] == "known" || !up.contains(&&machine["host"]))
    })
}

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(format!("{name}.json"))
}

fn settings_add(req: &str, id: &str, max_workers: u8) -> Value {
    json!({"type": "inbox.add", "req": req, "id": id, "doc": {
        "kind": "settings", "usageRules": {"askAbove": max_workers, "holdAbove": 95},
        "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}})
}

/// A text `request` doc: one the engine leaves untaken while no Run is live, so its add is one
/// commit and it can be withdrawn (a `settings` doc is taken at once, Ruling 2A-P10, a
/// `dismiss` since Plan 2A Task 12, and an `approval` since Plan 2B Task 5: one to a Question
/// the state does not hold is `superseded`).
fn request_add(req: &str, id: &str) -> Value {
    json!({"type": "inbox.add", "req": req, "id": id, "doc": {
        "kind": "request", "type": "text", "repo": "acme/demo", "text": "Add a CSV export",
        "attachments": [], "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}})
}

fn inbox_ids(snapshot: &Value) -> Vec<&str> {
    snapshot["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect()
}

#[test]
fn hello_gets_snapshot_then_reply() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (snapshot, reply, _) = engine.hello_raw();
    assert_eq!(reply["req"], "h");
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["rev"], 0);
    assert!(snapshot["rev"].as_u64() >= reply["rev"].as_u64());
}

#[test]
fn version_flag_prints_crate_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim_end(),
        format!("jarvis-engine {}", env!("CARGO_PKG_VERSION"))
    );
}

/// Each usage error exits 2, with the word that names it where it has one.
#[test]
fn a_usage_error_exits_2() {
    for (args, word) in [
        (&["--colour"][..], None),
        (&["--helpers-dir"][..], None),
        (&["--linux-helper", "/gone"][..], None),
        (&["--protocol", "1"][..], None),
        (
            &["--github-url", "http://127.0.0.1:9"][..],
            Some("--github-url needs --dev"),
        ),
        (&["--write-guard"][..], Some("--write-guard needs --dev")),
        (&["--seed", "working.json"][..], Some("--seed needs --dev")),
        (
            &["--github-poll-floor", "3"][..],
            Some("--github-poll-floor needs --dev"),
        ),
        (
            &["--dev", "--github-poll-floor", "3"][..],
            Some("needs a loopback --github-url"),
        ),
        (
            &[
                "--dev",
                "--github-poll-floor",
                "3",
                "--github-url",
                "https://api.github.com",
            ][..],
            Some("needs a loopback --github-url"),
        ),
        (
            &["--dev", "--github-poll-floor", "0"][..],
            Some("from 1 to 59"),
        ),
        (
            &["--dev", "--github-poll-floor", "60"][..],
            Some("from 1 to 59"),
        ),
        (
            &["--dev", "--github-poll-floor", "soon"][..],
            Some("from 1 to 59"),
        ),
        (&["--dev", "--github-url", "not a url"][..], None),
    ] {
        let dir = TempDir::new().unwrap();
        let mut engine = Engine::serve(dir.path(), args);
        assert_eq!(engine.wait().code(), Some(2), "{args:?}");
        if let Some(word) = word {
            let stderr = engine.stderr();
            assert!(stderr.contains(word), "{args:?}: {stderr}");
        }
    }
}

/// The shell passes the folder of helper builds it bundles, for the `wsl` and `ssh` hosts.
#[test]
fn serve_takes_the_helpers_dir_the_shell_bundles() {
    let dir = TempDir::new().unwrap();
    let helpers = dir.path().join("helpers");
    let helpers = helpers.to_str().unwrap();
    let mut engine = Engine::serve(dir.path(), &["--helpers-dir", helpers]);
    let (_, reply) = engine.hello();
    assert_eq!(reply["ok"], true, "{reply}");
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
}

/// The dev seams of the GitHub client: a fake's URL and the write guard. The engine starts,
/// and sends nothing to GitHub until something calls it.
#[test]
fn dev_takes_a_github_url_and_the_write_guard() {
    let dir = TempDir::new().unwrap();
    let fake = testkit::github::FakeGithub::start().unwrap();
    let mut engine = Engine::serve(
        dir.path(),
        &["--dev", "--github-url", fake.url(), "--write-guard"],
    );
    let (snapshot, reply) = engine.hello();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(snapshot["github"], json!({ "state": "ok" }));
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    assert_eq!(fake.requests().len(), 0, "no call to GitHub at start");
}

/// A debug engine on a loopback fake takes the shorter poll floor, and starts as before.
#[test]
fn dev_takes_a_github_poll_floor_for_a_loopback_fake() {
    let dir = TempDir::new().unwrap();
    let fake = testkit::github::FakeGithub::start().unwrap();
    let mut engine = Engine::serve(
        dir.path(),
        &[
            "--dev",
            "--github-url",
            fake.url(),
            "--github-poll-floor",
            "3",
        ],
    );
    let (_, reply) = engine.hello();
    assert_eq!(reply["ok"], true, "{reply}");
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
}

#[test]
fn hello_with_protocol_1_is_a_mismatch_and_exit_3() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.send(&json!({"type": "hello", "req": "h", "protocol": 1}));
    // The first frame on purpose: nothing is published before hello's snapshot, and a
    // mismatched hello has none.
    let reply = engine.next();
    assert_eq!(reply["error"]["code"], "protocol", "{reply}");
    assert_eq!(engine.wait().code(), Some(3));
}

#[test]
fn dev_protocol_override_makes_hello_of_this_version_exit_3() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &["--dev", "--protocol", "1"]);
    engine.send(&json!({"type": "hello", "req": "h", "protocol": jarvis_engine::protocol::PROTOCOL_VERSION}));
    assert_eq!(engine.wait().code(), Some(3));
}

#[test]
fn inbox_add_snapshot_precedes_reply_and_rev_matches() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    engine.send(&request_add("r-1", "1793353560000-request-ab12"));
    let (snapshot, reply) = engine.snapshot_then_reply();
    assert_eq!(reply["rev"], hello["rev"].as_u64().unwrap() + 1);
    assert_eq!(inbox_ids(&snapshot), ["1793353560000-request-ab12"]);
    assert_eq!(reply["req"], "r-1");
    assert_eq!(reply["ok"], true);
}

#[test]
fn inbox_add_resend_replies_ok_at_current_rev_without_snapshot() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(&settings_add("r-1", "1793353560000-settings-ab12", 3));
    let (first, _) = engine.snapshot_then_reply();
    engine.send(&settings_add("r-2", "1793353560000-settings-ab12", 3));
    // A resend commits nothing.
    let again = engine.reply_committing_nothing(&first);
    assert_eq!(again["req"], "r-2");
    assert_eq!(again["ok"], true);
}

/// W3: two devices write the `settings` doc and a repository's `repoSettings` doc, each stamping
/// `at` with its own clock. Device A's runs a minute ahead; device B writes after A, with the
/// earlier `at`. The engine takes each doc as it arrives, so B's is the newest: the snapshot
/// carries B's docs (the ones it applies), and so does the next engine on the same store.
#[test]
fn a_doc_taken_last_is_the_newest_whatever_its_writers_clock() {
    let ahead = "2026-10-30T10:01:00.000Z";
    let behind = "2026-10-30T10:00:00.000Z";
    let docs = [
        (
            "1793354460000-settings-a1",
            json!({"kind": "settings", "usageRules": {"askAbove": 4, "holdAbove": 95}, "at": ahead, "doneAt": null, "note": null}),
        ),
        (
            "1793354460000-repoSettings-a2",
            json!({"kind": "repoSettings", "repo": "acme/demo", "workerCeiling": "c2/high",
                "at": ahead, "doneAt": null, "note": null}),
        ),
        (
            "1793354400000-settings-b1",
            json!({"kind": "settings", "usageRules": {"askAbove": 1, "holdAbove": 95}, "at": behind, "doneAt": null, "note": null}),
        ),
        (
            "1793354400000-repoSettings-b2",
            json!({"kind": "repoSettings", "repo": "acme/demo", "workerCeiling": "c3/medium",
                "at": behind, "doneAt": null, "note": null}),
        ),
    ];
    let b_docs = ["1793354400000-repoSettings-b2", "1793354400000-settings-b1"];
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let mut newest = Value::Null;
    for (n, (id, doc)) in docs.iter().enumerate() {
        engine.send(&json!({"type": "inbox.add", "req": format!("r-{n}"), "id": id, "doc": doc}));
        let (snapshots, reply) = engine.until_reply();
        assert_eq!(reply["ok"], true, "{reply}");
        newest = snapshots.last().cloned().unwrap_or(newest);
    }
    assert_eq!(inbox_ids(&newest), b_docs, "{newest}");
    for entry in newest["inbox"].as_array().unwrap() {
        assert!(!entry["doneAt"].is_null(), "taken at once: {entry}");
    }

    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    drop(engine);
    let mut again = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = again.hello();
    assert_eq!(inbox_ids(&snapshot), b_docs, "{snapshot}");
}

/// The final wave's T3: a `repoSettings` doc whose take did not commit (a remote tab's, its
/// bound checked when it came, or the desktop's) stays untaken in the store, and the next
/// engine takes it late. The doc no longer says who sent it, so that late take runs the bound
/// check again against the settings now: a doc that raises a bound is dropped, one that raises
/// none is taken.
#[test]
fn a_repo_settings_doc_taken_late_that_raises_a_bound_is_dropped() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(
        &json!({"type": "inbox.add", "req": "r-0", "id": "1793354400000-repoSettings-a1",
        "doc": {"kind": "repoSettings", "repo": "acme/demo", "workerCeiling": "c2/high",
            "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    drop(engine);
    // Two takes that never committed: one raises the ceiling back, one lowers it further.
    let path = dir.path().join("store.json");
    let mut store: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    store["inbox"]["1793354460000-repoSettings-b1"] = json!({"kind": "repoSettings",
        "repo": "acme/demo", "workerCeiling": "c3/high",
        "at": "2026-10-30T10:01:00.000Z", "doneAt": null, "note": null});
    store["inbox"]["1793354520000-repoSettings-b2"] = json!({"kind": "repoSettings",
        "repo": "acme/demo", "workerCeiling": "c2/medium",
        "at": "2026-10-30T10:02:00.000Z", "doneAt": null, "note": null});
    // Whole-branch review I2: a stored doc keeps the desktop's access of the moment it came; the
    // desktop is at `facts` now, so its `full` with the tick is a raise too. User-flow P4: the
    // rater's settings are the flows' shared step 2.
    store["inbox"]["1793354580000-flows-b3"] = json!({"kind": "flows",
        "repo": "acme/demo", "layer": {"shared": {"options": {"kind": "rate",
            "model": {"class": "c2", "effort": "low"}, "access": "full", "trusted": true}}},
        "restores": null, "imported": false,
        "at": "2026-10-30T10:03:00.000Z", "doneAt": null, "note": null});
    fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();

    let mut again = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = again.hello();

    let stored: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(
        stored["inbox"]["1793354460000-repoSettings-b1"].is_null(),
        "the raise is dropped: {stored}"
    );
    assert!(
        stored["inbox"]["1793354580000-flows-b3"].is_null(),
        "the access raise is dropped: {stored}"
    );
    assert!(
        !stored["inbox"]["1793354520000-repoSettings-b2"]["doneAt"].is_null(),
        "the lowering is taken: {stored}"
    );
    assert_eq!(
        inbox_ids(&snapshot),
        ["1793354520000-repoSettings-b2"],
        "{snapshot}"
    );
}

/// Ruling R36 on every path (final review, Task 11's deferred minor): a `flows` doc taken late
/// is judged again by the flows' rules (`flow::refusal`), so one that changes a flow's kind
/// against the flows now is dropped, as a late raise is.
#[test]
fn a_flows_doc_taken_late_that_changes_a_flows_kind_is_dropped() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(
        &json!({"type": "inbox.add", "req": "r-0", "id": "1793354400000-flows-a1",
        "doc": {"kind": "flows", "repo": "acme/demo",
            "layer": {"flows": {"fdig": {"name": "Dig", "kind": "research"}}},
            "restores": null, "imported": false,
            "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    drop(engine);
    // A take that never committed: My defaults name Dig a code flow.
    let path = dir.path().join("store.json");
    let mut store: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    store["inbox"]["1793354460000-myDefaults-b1"] = json!({"kind": "myDefaults",
        "flows": {"flows": {"fdig": {"name": "Dig", "kind": "code"}}},
        "at": "2026-10-30T10:01:00.000Z", "doneAt": null, "note": null});
    fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();

    let mut again = Engine::serve(dir.path(), &[]);
    again.hello();

    let stored: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(
        stored["inbox"]["1793354460000-myDefaults-b1"].is_null(),
        "the kind change is dropped: {stored}"
    );
}

/// A usage rule out of range is `invalid` and commits nothing. Issue #35: a batch has no agents
/// at once of its own, so an older HUD's `agentsAtOnce` on a batch doc, even out of range, is
/// read and dropped: the doc is taken.
#[test]
fn inbox_add_with_a_usage_rule_out_of_range_is_invalid_and_an_old_batch_limit_is_dropped() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    for (n, max_workers) in [101_u8, 200].into_iter().enumerate() {
        engine.send(&settings_add(
            &format!("r-{n}"),
            "1793353560000-settings-ab12",
            max_workers,
        ));
        // No snapshot for a refusal.
        let reply = engine.reply_committing_nothing(&hello);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    }
    engine.send(
        &json!({"type": "inbox.add", "req": "r-s", "id": "1793353560000-batchSettings-cd34",
        "doc": {"kind": "batchSettings", "batch": "b7", "agentsAtOnce": 9, "newItems": null,
                "close": false, "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.snapshot_then_reply();
    assert_eq!(reply["req"], "r-s", "{reply}");
    assert_eq!(reply["ok"], true, "{reply}");
    let stored: Value =
        serde_json::from_slice(&fs::read(dir.path().join("store.json")).unwrap()).unwrap();
    let doc = &stored["inbox"]["1793353560000-batchSettings-cd34"];
    assert_eq!(doc["kind"], "batchSettings", "{stored}");
    assert!(doc.get("agentsAtOnce").is_none(), "{doc}");
}

#[test]
fn stdin_eof_exits_0() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
}

#[test]
fn second_engine_on_same_dir_exits_5() {
    let dir = TempDir::new().unwrap();
    let mut first = Engine::serve(dir.path(), &[]);
    first.hello();
    let mut second = Engine::serve(dir.path(), &[]);
    assert_eq!(second.wait().code(), Some(5));
    // The first one is untouched.
    first.send(&settings_add("r-1", "1793353560000-settings-ab12", 2));
    first.snapshot_then_reply();
}

#[test]
fn killed_engine_releases_lock() {
    let dir = TempDir::new().unwrap();
    let mut first = Engine::serve(dir.path(), &[]);
    first.hello();
    first.child.kill().unwrap();
    first.child.wait().unwrap();
    // The first engine's host snapshots raised its `rev` without writing the store.
    let mut second = Engine::serve(dir.path(), &[]);
    let (_, reply, _) = second.hello_raw();
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["rev"], 0);
}

#[test]
fn line_over_32_mib_gets_too_large_with_null_req_and_engine_lives() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let mut line = vec![b'x'; 32 * MIB + 1];
    line.push(b'\n');
    engine.send_raw(&line);
    let reply = engine.reply();
    assert_eq!(reply["req"], Value::Null);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "too_large", "{reply}");
    let (_, after) = engine.hello();
    assert_eq!(after["ok"], true);
}

#[test]
fn non_json_line_gets_protocol_error_and_engine_lives() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send_raw(b"this is not json\n");
    let reply = engine.reply();
    assert_eq!(reply["req"], Value::Null);
    assert_eq!(reply["error"]["code"], "protocol", "{reply}");
    let (_, after) = engine.hello();
    assert_eq!(after["ok"], true);
}

#[test]
fn unknown_request_type_echoes_its_req() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(&json!({"type": "inbox.shout", "req": "r-x"}));
    let reply = engine.reply();
    assert_eq!(reply["req"], "r-x", "{reply}");
    assert_eq!(reply["error"]["code"], "protocol", "{reply}");
}

#[test]
fn dev_apply_refused_without_dev_flag() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    engine.send(&json!({"type": "dev.apply", "req": "d", "patch": {"run": null}}));
    // No snapshot for a refusal.
    let reply = engine.reply_committing_nothing(&hello);
    assert_eq!(reply["req"], "d");
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "protocol", "{reply}");
}

/// Issue #15: a release engine (no `--dev`) sets the fixture docs a debug engine's `--seed`
/// wrote aside, before any rule reads them, says so once in its log, and asks the test data
/// card; the next start says nothing and asks nothing new.
#[test]
fn a_release_engine_sets_a_seeds_inbox_docs_aside_and_asks_the_test_data_card() {
    let fixture_ids = [
        "1793352900000-command-seed",
        "1793353560000-request-seed",
        "1793353680000-request-other",
    ];
    let dir = TempDir::new().unwrap();
    let seed = fixture_path("working");
    let mut debug = Engine::serve(dir.path(), &["--dev", "--seed", seed.to_str().unwrap()]);
    let (seeded, _) = debug.hello();
    assert_eq!(inbox_ids(&seeded), fixture_ids, "a debug engine keeps them");
    debug.close_stdin();
    assert_eq!(debug.wait().code(), Some(0));
    drop(debug);

    let mut release = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = release.hello();
    assert_eq!(inbox_ids(&snapshot), Vec::<&str>::new(), "{snapshot}");
    let card = snapshot["state"]["questions"]["test-data"].clone();
    assert_eq!(card["kind"], "choice", "{snapshot}");
    assert_eq!(card["options"], json!(["Remove it", "Keep it"]));
    assert!(snapshot["state"].get("seeded").is_none(), "engine-only");
    release.close_stdin();
    assert_eq!(release.wait().code(), Some(0));
    let log = release.stderr();
    assert_eq!(log.matches("set aside").count(), 1, "{log}");
    drop(release);
    let kept: Value =
        serde_json::from_slice(&fs::read(dir.path().join("seeded-inbox.json")).unwrap()).unwrap();
    assert_eq!(
        kept.as_object().unwrap().keys().collect::<Vec<_>>(),
        fixture_ids
    );

    let mut again = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = again.hello();
    assert_eq!(
        snapshot["state"]["questions"]["test-data"]["askedAt"],
        card["askedAt"]
    );
    again.close_stdin();
    assert_eq!(again.wait().code(), Some(0));
    let log = again.stderr();
    assert!(!log.contains("set aside"), "{log}");
}

#[test]
fn dev_apply_new_question_emits_notify_with_title() {
    let dir = TempDir::new().unwrap();
    let seed = fixture_path("working");
    let mut engine = Engine::serve(dir.path(), &["--dev", "--seed", seed.to_str().unwrap()]);
    let (_, first, newest) = engine.hello_raw();
    assert_eq!(first["rev"], 1, "a seed starts at rev 1");
    let hello = engine.settle(newest);
    let rev = hello["rev"].as_u64().unwrap();
    let sample =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/samples/question-choice.json");
    let question: Value = serde_json::from_str(&fs::read_to_string(sample).unwrap()).unwrap();
    engine.send(&json!({"type": "dev.apply", "req": "d",
        "patch": {"questions": {"acme-demo-101-9": question}}}));
    // The commit's snapshot (or a newer one), then the reply, then the notify.
    let (_, reply) = engine.snapshot_then_reply();
    let notify = engine.next_past_snapshots();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["rev"], rev + 1);
    assert_eq!(
        notify,
        json!({"type": "notify", "question": "acme-demo-101-9",
               "title": "Add the export button to the run list: Where does the Export button go?"})
    );
}

#[test]
fn dev_apply_of_an_invalid_state_is_invalid() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &["--dev"]);
    engine.hello();
    engine.send(&json!({"type": "dev.apply", "req": "d", "patch": {"items": 7}}));
    let reply = engine.reply();
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
}

#[test]
fn asset_get_returns_base64_of_put() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let bytes: Vec<u8> = (0..=255).collect();
    let base64 = STANDARD.encode(&bytes);
    engine.send(&json!({"type": "asset.put", "req": "p",
        "asset": {"id": "a-1", "name": "é 🎉.png", "contentType": "image/png"}, "base64": base64}));
    // The commit's snapshot (or a newer one) before the reply.
    let (_, put) = engine.snapshot_then_reply();
    assert_eq!(
        put["result"],
        json!({"id": "a-1", "name": "é 🎉.png", "contentType": "image/png", "sizeBytes": 256})
    );

    engine.send(&json!({"type": "asset.get", "req": "g", "id": "a-1"}));
    let got = engine.reply();
    assert_eq!(got["req"], "g", "{got}");
    assert_eq!(
        got["result"],
        json!({"contentType": "image/png", "base64": base64})
    );
}

/// Review focus 1: a file just under the 20 MiB cap crosses the 32 MiB line cap both ways.
#[test]
fn asset_put_of_19_9_mib_round_trips_through_stdio() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let size = 19 * MIB + 900 * 1024;
    let bytes: Vec<u8> = (0..=250_u8).cycle().take(size).collect();
    let base64 = STANDARD.encode(&bytes);
    let started = Instant::now();
    engine.send(&json!({"type": "asset.put", "req": "p",
        "asset": {"id": "big", "name": "big.bin", "contentType": "application/octet-stream"},
        "base64": base64}));
    let (snapshots, put) = engine.until_reply_within(LARGE_READ_TIMEOUT);
    assert!(!snapshots.is_empty(), "a snapshot before {}", put["error"]);
    assert_eq!(put["result"]["sizeBytes"], size, "{}", put["error"]);
    engine.send(&json!({"type": "asset.get", "req": "g", "id": "big"}));
    let (_, got) = engine.until_reply_within(LARGE_READ_TIMEOUT);
    assert_eq!(got["result"]["base64"].as_str(), Some(base64.as_str()));
    eprintln!("19.9 MiB put and get took {:?}", started.elapsed());
}

#[test]
fn asset_put_of_bad_base64_is_invalid() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(&json!({"type": "asset.put", "req": "p",
        "asset": {"id": "a-1", "name": "x", "contentType": "image/png"}, "base64": "!!"}));
    let reply = engine.reply();
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
}

#[test]
fn asset_delete_reports_whether_there_was_one() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(&json!({"type": "asset.delete", "req": "d0", "id": "a-1"}));
    let missing = engine.reply();
    assert_eq!(missing["result"], json!({"deleted": false}), "{missing}");
    engine.send(&json!({"type": "asset.put", "req": "p",
        "asset": {"id": "a-1", "name": "x", "contentType": "text/plain"}, "base64": "AAEC"}));
    engine.snapshot_then_reply();
    engine.send(&json!({"type": "asset.delete", "req": "d1", "id": "a-1"}));
    let (_, deleted) = engine.snapshot_then_reply();
    assert_eq!(deleted["result"], json!({"deleted": true}), "{deleted}");
}

#[test]
fn inbox_withdraw_commits_and_missing_is_not_found() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    engine.send(&request_add("a", "1793353560000-request-ab12"));
    engine.snapshot_then_reply();
    engine.send(&json!({"type": "inbox.withdraw", "req": "w", "id": "1793353560000-request-ab12"}));
    let (snapshot, reply) = engine.snapshot_then_reply();
    assert!(inbox_ids(&snapshot).is_empty(), "{snapshot}");
    assert_eq!(reply["ok"], true);
    engine
        .send(&json!({"type": "inbox.withdraw", "req": "w2", "id": "1793353560000-request-ab12"}));
    let reply = engine.reply();
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
}

#[test]
fn stdout_has_only_json_lines() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::spawn_with(dir.path(), &["--dev"], &[("RUST_LOG", "trace")]);
    engine.hello();
    engine.send(&settings_add("a", "1793353560000-settings-ab12", 2));
    engine.send_raw(b"not json\n");
    engine.send(&json!({"type": "dev.apply", "req": "d", "patch": {"run": null}}));
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    let mut lines = Vec::new();
    while let Ok(line) = engine.lines.recv_timeout(READ_TIMEOUT) {
        lines.push(line);
    }
    let types: Vec<String> = lines
        .iter()
        .map(|line| {
            let frame: Value = serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}"));
            frame["type"]
                .as_str()
                .unwrap_or_else(|| panic!("{line}"))
                .to_owned()
        })
        .collect();
    let count = |kind: &str| types.iter().filter(|frame| *frame == kind).count();
    // Exactly three replies (inbox.add, the line that is not JSON, dev.apply) and nothing but
    // replies and snapshots. The snapshots number at least one: the writer keeps only the
    // newest unwritten one, so the inbox.add and dev.apply snapshots may go out as one.
    assert_eq!(count("reply"), 3, "{types:?}");
    assert!(count("snapshot") >= 1, "{types:?}");
    assert_eq!(count("reply") + count("snapshot"), types.len(), "{types:?}");
    let stderr = engine.stderr();
    assert!(!stderr.is_empty(), "RUST_LOG=trace logs to stderr");
}

#[test]
fn corrupt_store_exits_4_with_path_on_stderr() {
    let dir = TempDir::new().unwrap();
    let store = dir.path().join("store.json");
    fs::write(&store, b"{ not a store").unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    assert_eq!(engine.wait().code(), Some(4));
    let stderr = engine.stderr();
    assert!(
        stderr.contains(store.to_str().unwrap()),
        "stderr names {}",
        store.display()
    );
    assert!(
        stderr.contains("line 1 column"),
        "stderr names the reason: {stderr}"
    );
    assert_eq!(
        fs::read(&store).unwrap(),
        b"{ not a store",
        "left as it was"
    );
}

/// Sends `frame`, which commits, and reads up to its reply; returns the newest snapshot
/// before it (the commit's, or a newer one a host event published) and the reply.
fn committed(engine: &mut Engine, frame: &Value) -> (Value, Value) {
    engine.send(frame);
    let (snapshots, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    let snapshot = snapshots
        .last()
        .expect("a commit publishes a snapshot")
        .clone();
    assert!(
        snapshot["rev"].as_u64() >= reply["rev"].as_u64(),
        "{snapshot} before {reply}"
    );
    (snapshot, reply)
}

/// Reads snapshots from `snapshot` (the newest the test holds) on until the first
/// repository's first clone is in the state `kind`; returns that snapshot. The state, not the
/// next frame: under load the clone can land before the commit's reply, in the snapshot
/// `committed` returned (issue #71). Only the Unix clone tests use it.
#[cfg(unix)]
fn until_first_clone(engine: &Engine, mut snapshot: Value, kind: &str) -> Value {
    let deadline = Instant::now() + READ_TIMEOUT;
    while snapshot["repos"][0]["clones"][0]["state"]["kind"] != kind {
        assert!(Instant::now() < deadline, "no clone {kind}: {snapshot}");
        let frame = engine.next();
        if frame["type"] == "snapshot" {
            snapshot = frame;
        }
    }
    snapshot
}

/// The `local` host of a first start, as `hosts.set` takes it back.
fn local_host(snapshot: &Value) -> Value {
    let local = snapshot["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|host| host["kind"]["type"] == "local")
        .expect("a local host");
    json!({"name": local["name"], "kind": local["kind"], "settings": {
        "claudePath": null, "ghPath": null,
        "cloneRoots": local["cloneRoots"].as_array().unwrap().iter()
            .map(|root| root["path"].clone()).collect::<Vec<_>>()}})
}

/// The `local` host's name on this platform ("This Mac", "This PC", "This machine").
fn this_machine() -> &'static str {
    static NAME: std::sync::LazyLock<HostName> = std::sync::LazyLock::new(HostName::this_machine);
    NAME.as_str()
}

fn ssh_host(name: &str) -> Value {
    json!({"name": name, "kind": {"type": "ssh", "alias": name},
           "settings": {"claudePath": null, "ghPath": null, "cloneRoots": []}})
}

fn hosts_set(req: &str, hosts: &[Value]) -> Value {
    json!({"type": "hosts.set", "req": req, "hosts": hosts})
}

fn host_names(snapshot: &Value) -> Vec<&str> {
    snapshot["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|host| host["name"].as_str().unwrap())
        .collect()
}

#[test]
fn a_first_start_lists_the_local_host_with_its_clone_roots_and_github_ok() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = engine.hello();
    let hosts = snapshot["hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 1, "{snapshot}");
    assert_eq!(hosts[0]["name"], this_machine());
    assert_eq!(hosts[0]["kind"], json!({"type": "local"}));
    assert_eq!(hosts[0]["state"], json!({"type": "ok"}));
    // The empty home holds none of the usual folders, so the home itself is the one root.
    let home = engine.home.path().to_str().unwrap();
    assert_eq!(
        hosts[0]["cloneRoots"],
        json!([{"path": home, "found": true}])
    );
    assert_eq!(hosts[0]["clones"], json!([]));
    assert_eq!(snapshot["github"], json!({"state": "ok"}));
    if cfg!(not(windows)) {
        assert_eq!(
            snapshot["hostCandidates"],
            json!([]),
            "WSL distros are offered on Windows only"
        );
    }
}

/// Remote Part B, Task 3: a first start shows the gateway off on 18765 with no device;
/// `gateway.set` commits and the store is written at today's schema; `gateway.pair` answers a
/// code and commits nothing; revoking an unknown device is `not_found`. User-flow P6: PAIR
/// answers `not_found` until Task 10.
#[test]
fn the_gateway_requests_through_stdin() {
    let dir = TempDir::new().unwrap();
    // The gateway goes on here: a `tailscale` that is not there, so its reads (at a start, on
    // the 60 s tick) can never reach this machine's own (Task 9 review, Minor 1).
    let absent = dir.path().join("no-tailscale");
    let mut engine = Engine::serve(
        dir.path(),
        &["--dev", "--tailscale-program", absent.to_str().unwrap()],
    );
    let (snapshot, _) = engine.hello();
    assert_eq!(
        snapshot["gateway"],
        json!({"enabled": false, "port": 18765, "listening": false, "error": null,
            "pairByItself": true, "channel": "loopback",
            "tailscale": {"state": {"kind": "missing"}, "dnsName": null, "login": null,
                "tagged": false, "serve": {"kind": "off"}},
            "asks": [], "devices": [], "devicesChangeWhatRuns": false, "changes": []})
    );

    engine.send(&json!({"type": "gateway.set", "req": "s", "enabled": true, "port": 18800}));
    let (snapshots, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    let shown = &snapshots.last().unwrap()["gateway"];
    assert_eq!(
        (&shown["enabled"], &shown["port"]),
        (&json!(true), &json!(18800))
    );
    let stored: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("store.json")).unwrap()).unwrap();
    assert_eq!(stored["schema"], 12);

    // The gateway task reports its status (here "no web root": the test passes none) on its
    // own schedule, as a snapshot with no commit. Wait for it, so it cannot land in the
    // pairing's reply and read as a commit.
    engine.until_gateway_error("no web root");

    engine.send(&json!({"type": "gateway.pair", "req": "p"}));
    let (snapshots, reply) = engine.until_reply();
    assert_eq!(snapshots, Vec::<Value>::new(), "a pairing commits nothing");
    assert_eq!(
        reply["result"]["code"].as_str().map(str::len),
        Some(8),
        "{reply}"
    );

    engine.send(&json!({"type": "gateway.revoke", "req": "v", "device": "00000000000000a1"}));
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");

    // `remote.on` and `remote.off` run Tailscale since Task 9: `engine/tests/tailnet.rs` runs
    // them on the fake, never here, where the engine would search for this machine's own.
    engine.send(
        &json!({"type": "gateway.answer", "req": "a", "ask": "5e1f0a2b3c4d6e7f", "pair": true}),
    );
    let (snapshots, reply) = engine.until_reply();
    assert_eq!(reply["req"], "a", "{reply}");
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    assert_eq!(
        snapshots,
        Vec::<Value>::new(),
        "gateway.answer commits nothing"
    );
}

#[test]
fn hosts_set_without_a_local_host_is_invalid() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    engine.send(&hosts_set("s", &[ssh_host("acme-box")]));
    // A refusal commits nothing.
    let reply = engine.reply_committing_nothing(&hello);
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(reply["error"]["message"], "the list has no local host");
}

#[test]
fn hosts_set_commits_and_the_snapshot_lists_the_hosts_in_order() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    let local = local_host(&hello);
    let (snapshot, reply) = committed(
        &mut engine,
        &hosts_set(
            "s",
            &[ssh_host("globex-box"), local.clone(), ssh_host("acme-box")],
        ),
    );
    assert_eq!(reply["rev"], hello["rev"].as_u64().unwrap() + 1);
    assert_eq!(
        host_names(&snapshot),
        ["globex-box", this_machine(), "acme-box"]
    );
    // The local host kept its helper: its state stays `ok`.
    assert_eq!(snapshot["hosts"][1]["state"], json!({"type": "ok"}));
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));

    let mut again = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = again.hello();
    assert_eq!(
        host_names(&snapshot),
        ["globex-box", this_machine(), "acme-box"],
        "the list is stored"
    );
}

/// D15: the desktop's snapshot carries the ssh config's aliases (its `Include` files too),
/// minus the patterns and the aliases listed as machines; the engine reads the file again at
/// each `hosts.set`, and runs no ssh for them.
#[test]
fn the_desktop_gets_the_ssh_aliases() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    assert_eq!(hello.get("sshAliases"), None, "no config: none, left out");
    let ssh = engine.home.path().join(".ssh");
    fs::create_dir_all(ssh.join("config.d")).unwrap();
    fs::write(
        ssh.join("config"),
        "Include config.d/*\nHost *\n  ServerAliveInterval 30\nHost acme-box globex-box\n",
    )
    .unwrap();
    fs::write(ssh.join("config.d").join("work"), "Host build-01\n").unwrap();
    let local = local_host(&hello);
    let (snapshot, _) = committed(&mut engine, &hosts_set("s", &[local, ssh_host("acme-box")]));
    assert_eq!(snapshot["sshAliases"], json!(["globex-box", "build-01"]));
}

#[test]
fn host_rescan_of_an_unknown_host_is_not_found() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    engine.send(&json!({"type": "host.rescan", "req": "r", "name": "globex-box"}));
    let reply = engine.reply_committing_nothing(&hello);
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
}

/// A fact that changes nothing (the same probe, logins and clones again) publishes nothing.
#[test]
fn host_rescan_replies_at_once_and_its_scan_publishes_a_snapshot() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    let clone = engine.home.path().join("acme-demo");
    fs::create_dir_all(clone.join(".git")).unwrap();
    fs::write(
        clone.join(".git/config"),
        "[remote \"origin\"]\n\turl = git@github.com:acme/acme-demo.git\n",
    )
    .unwrap();
    engine.send(&json!({"type": "host.rescan", "req": "r", "name": this_machine()}));
    let (mut snapshots, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["rev"], hello["rev"], "a rescan commits nothing");
    if snapshots.is_empty() {
        snapshots.push(engine.next());
    }
    let scanned = &snapshots[0];
    assert_eq!(scanned["type"], "snapshot", "{scanned}");
    assert_eq!(
        scanned["rev"],
        hello["rev"].as_u64().unwrap() + 1,
        "the new scan raises rev"
    );
    assert_eq!(
        scanned["hosts"][0]["clones"],
        json!([{"repo": "acme/acme-demo", "path": clone}])
    );
}

#[test]
fn a_host_state_change_publishes_a_snapshot_without_writing_store_json() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    let local = local_host(&hello);
    let (newest, reply) = committed(&mut engine, &hosts_set("s", &[local, ssh_host("acme-box")]));
    let store = dir.path().join("store.json");
    let bytes = fs::read(&store).unwrap();
    let modified = fs::metadata(&store).unwrap().modified().unwrap();
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["rev"], reply["rev"], "the commit wrote its rev");

    // The `ssh` host's helper starts after the commit and reports it unreachable.
    let changed = engine.settle(newest);
    let reason = changed["hosts"][1]["state"]["reason"].as_str().unwrap();
    assert!(
        reason.starts_with("the helper did not start"),
        "no ssh on this engine's PATH: {reason}"
    );
    assert_eq!(
        changed["rev"],
        reply["rev"].as_u64().unwrap() + 1,
        "the host change raised rev once"
    );
    assert_eq!(
        fs::read(&store).unwrap(),
        bytes,
        "store.json is not written"
    );
    assert_eq!(fs::metadata(&store).unwrap().modified().unwrap(), modified);
}

fn host_test(req: &str, kind: &Value) -> Value {
    json!({"type": "host.test", "req": req, "kind": kind,
           "settings": {"claudePath": null, "ghPath": null, "cloneRoots": []}})
}

fn an_ssh_kind() -> Value {
    json!({"type": "ssh", "alias": "acme-box"})
}

fn a_local_kind() -> Value {
    json!({"type": "local"})
}

/// The names in a `host.test` reply, with the ones that passed.
fn test_outline(reply: &Value) -> Vec<(&str, bool)> {
    reply["result"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| (step["step"].as_str().unwrap(), step["ok"] == true))
        .collect()
}

/// The `ssh` this engine finds on its `PATH` hangs at once, as a host behind a dead hop does, and
/// says its pid in `pid`.
#[cfg(unix)]
fn a_hanging_ssh(engine: &Engine, pid: &Path) {
    testkit::proc::script(
        &engine.path_folder.path().join("ssh"),
        &format!(
            "#!/bin/sh\necho $$ > '{}'\nexec /bin/sleep 30\n",
            pid.display()
        ),
    );
}

/// Waits until the file `path` has text in it.
#[cfg(unix)]
fn text_of(path: &Path) -> String {
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && text.ends_with('\n')
        {
            return text.trim().to_owned();
        }
        assert!(Instant::now() < deadline, "no {} in time", path.display());
        thread::sleep(Duration::from_millis(10));
    }
}

/// Review Focus 4: run in the actor's `handle`, a test would hold every reply for as long as it takes.
#[cfg(unix)]
#[test]
fn a_hanging_test_does_not_hold_other_replies() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let pid = dir.path().join("ssh.pid");
    a_hanging_ssh(&engine, &pid);
    engine.hello();
    engine.send(&host_test("t", &an_ssh_kind()));
    text_of(&pid);
    let at = Instant::now();
    engine.send(&json!({
        "type": "inbox.add",
        "req": "r",
        "id": "1793353560000-settings-ab12",
        "doc": {"kind": "settings", "usageRules": {"askAbove": 3, "holdAbove": 95}, "at": "2026-10-30T10:00:00.000Z",
                "doneAt": null, "note": null},
    }));
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["req"], "r", "{reply}");
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(at.elapsed() < Duration::from_secs(1), "{:?}", at.elapsed());
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
}

/// The ruling on a second test: each runs apart, so one that hangs holds no other.
#[cfg(unix)]
#[test]
fn a_second_test_runs_apart_from_one_that_hangs() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let pid = dir.path().join("ssh.pid");
    a_hanging_ssh(&engine, &pid);
    engine.hello();
    engine.send(&host_test("hangs", &an_ssh_kind()));
    text_of(&pid);
    engine.send(&host_test("answers", &a_local_kind()));
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["req"], "answers", "{reply}");
    assert_eq!(reply["result"]["passed"], true, "{reply}");
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
}

/// A test still running when the engine ends takes its connection with it: a hung remote shell reads
/// no stdin's end, and nothing else would stop this `ssh`.
#[cfg(unix)]
#[test]
fn the_engines_end_ends_a_running_tests_connection() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let pid = dir.path().join("ssh.pid");
    testkit::proc::script(
        &engine.path_folder.path().join("ssh"),
        &format!(
            "#!/bin/sh\ncase \"$*\" in\n  *uname*) echo 'Linux x86_64'; echo 'jarvis-engine {version}' ;;\n  *) echo $$ > '{pid}'; exec /bin/sleep 30 ;;\nesac\n",
            version = env!("CARGO_PKG_VERSION"),
            pid = pid.display(),
        ),
    );
    engine.hello();
    engine.send(&host_test("t", &an_ssh_kind()));
    let helper = text_of(&pid);
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    let deadline = Instant::now() + READ_TIMEOUT;
    while !testkit::proc::gone(&helper) {
        assert!(Instant::now() < deadline, "the ssh {helper} still runs");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_test_changes_no_state_and_raises_no_rev() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    let store = dir.path().join("store.json");
    let bytes = fs::read(&store).ok();
    engine.send(&host_test("t", &a_local_kind()));
    let (snapshots, reply) = engine.until_reply();
    assert_eq!(snapshots, Vec::<Value>::new());
    assert_eq!(reply["req"], "t", "{reply}");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["rev"], hello["rev"], "{reply}");
    // This engine as its own helper, with an empty `PATH` and no clone folders.
    assert_eq!(reply["result"]["passed"], true, "{reply}");
    assert_eq!(
        test_outline(&reply),
        [
            ("reach", true),
            ("platform", true),
            ("helper", true),
            ("clock", true),
            ("claude", false),
            ("gh", false),
            ("logins", false),
            ("clones", false),
        ],
        "{reply}"
    );
    assert_eq!(fs::read(&store).ok(), bytes, "nothing written");
    assert!(
        engine
            .lines
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "no frame after the reply"
    );
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
}

/// A failed test is still an answer.
#[test]
fn a_test_that_fails_is_an_ok_reply_that_did_not_pass() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    // No `ssh` and no `wsl.exe` on this engine's `PATH`.
    for kind in [
        an_ssh_kind(),
        json!({"type": "wsl", "distro": "acme-distro"}),
    ] {
        engine.send(&host_test("t", &kind));
        let (_, reply) = engine.until_reply();
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["result"]["passed"], false, "{reply}");
        assert_eq!(test_outline(&reply), [("reach", false)], "{reply}");
    }
}

/// What `hosts.set` would refuse goes no further: a passed test must not offer an Add that fails.
#[test]
fn a_test_of_a_name_the_host_list_refuses_is_invalid() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    for alias in ["", "-oProxyCommand=x", "acme box"] {
        engine.send(&host_test("t", &json!({"type": "ssh", "alias": alias})));
        let (_, reply) = engine.until_reply();
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    }
}

/// User-flow P4 (D15): the skill overrides became each step's editable text, so the `skill.*`
/// frames are gone (a protocol error that commits nothing) and the snapshot carries no `skills`.
#[test]
fn the_skill_frames_are_gone() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    assert!(hello.get("skills").is_none(), "{hello}");
    for kind in ["skill.get", "skill.put", "skill.remove"] {
        engine.send(&json!({"type": kind, "req": "s", "repo": "acme/demo",
            "skill": "rater", "file": "main.md", "text": "Text.\n"}));
        let (snapshots, reply) = engine.until_reply();
        assert!(snapshots.is_empty(), "nothing committed: {reply}");
        assert_eq!(reply["error"]["code"], "protocol", "{reply}");
    }
}

/// P4 Task 10 (D15): `prompt.get` answers a reply only, no commit: a layer's own text exactly
/// (no "Your instructions" appended), the text below it with `below`, for a repository and for
/// My defaults (`@mine`), and the engine's frame with its `{editable}` line; the built-in text
/// where no layer sets one; `not_found` for a step no agent runs.
#[test]
fn prompt_get_answers_the_editable_text_and_the_frame() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    // A commit writes the store; the test then sets the two layers in it, taken.
    engine.send(
        &json!({"type": "inbox.add", "req": "r-0", "id": "1793354340000-repoSettings-a1",
        "doc": {"kind": "repoSettings", "repo": "acme/demo", "workerCeiling": "c2/high",
            "at": "2026-10-30T09:59:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));
    drop(engine);
    let path = dir.path().join("store.json");
    let mut store: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let implement = |patch: Value| json!({"flows": {"feature": {"steps": {"implement": patch}}}});
    store["inbox"]["1793354400000-myDefaults"] = json!({"kind": "myDefaults",
        "flows": implement(json!({"prompt": "Mine {n}.\n"})),
        "at": "2026-10-30T10:00:00.000Z", "doneAt": "2026-10-30T10:00:01.000Z", "note": null});
    store["inbox"]["1793354460000-flows-demo"] = json!({"kind": "flows", "repo": "acme/demo",
        "layer": implement(json!({"prompt": "Here.  ", "instructions": "Lint first."})),
        "restores": null, "imported": false,
        "at": "2026-10-30T10:01:00.000Z", "doneAt": "2026-10-30T10:01:01.000Z", "note": null});
    fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();

    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let mut read = |repo: &str, step: &str, below: Option<bool>| {
        let mut frame = json!({"type": "prompt.get", "req": "p", "repo": repo,
            "flow": "feature", "step": step, "which": "main"});
        if let Some(below) = below {
            frame["below"] = json!(below);
        }
        engine.send(&frame);
        let (snapshots, reply) = engine.until_reply();
        assert!(snapshots.is_empty(), "a reply only: {reply}");
        reply
    };
    let here = read("acme/demo", "implement", None);
    assert_eq!(here["ok"], true, "{here}");
    assert_eq!(here["result"]["editable"], "Here.  ", "{here}");
    assert_eq!(here["result"]["source"], "setHere", "{here}");
    let frame = here["result"]["frame"].as_str().unwrap();
    assert!(frame.lines().any(|line| line == "{editable}"), "{frame}");
    assert!(
        frame.starts_with("Implement GitHub issue #{n} in {repo}."),
        "{frame}"
    );
    let under = read("acme/demo", "implement", Some(true));
    assert_eq!(
        (&under["result"]["editable"], &under["result"]["source"]),
        (&json!("Mine {n}.\n"), &json!("myDefault")),
        "{under}"
    );
    let mine = read("@mine", "implement", Some(false));
    assert_eq!(mine["result"]["editable"], "Mine {n}.\n", "{mine}");
    let built_in = read("@mine", "implement", Some(true));
    assert_eq!(built_in["result"]["source"], "default", "{built_in}");
    assert!(
        built_in["result"]["editable"]
            .as_str()
            .unwrap()
            .starts_with("Work with your own plan"),
        "{built_in}"
    );
    let merge = read("acme/demo", "merge", None);
    assert_eq!(merge["error"]["code"], "not_found", "{merge}");
    let nowhere = read("not a repo", "implement", None);
    assert_eq!(nowhere["error"]["code"], "not_found", "{nowhere}");
}

/// P4 Task 11 (Ruling R9): `flows.export`, `flows.history`, `flows.compare`, `flows.import` and
/// `flows.restore` answer a reply only, no commit; a `flows` doc with `restores` takes the
/// version's whole layer, prompts included; `flows.save` of a repository not connected is
/// `invalid`.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one request after another on one engine, each with its answer"
)]
fn the_flow_requests_answer_and_a_restore_takes_the_whole_version() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let saved = json!({"flows": {
        "feature": {"steps": {"qa": {"on": false}, "implement": {"prompt": "My own prompt."}}}
    }});
    engine.send(
        &json!({"type": "inbox.add", "req": "r-1", "id": "1793354400000-flows-a",
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": saved,
            "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    engine.send(
        &json!({"type": "inbox.add", "req": "r-2", "id": "1793354460000-flows-b",
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": {},
            "at": "2026-10-30T10:01:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    let ask = |engine: &mut Engine, frame: Value| {
        engine.send(&frame);
        let (snapshots, reply) = engine.until_reply();
        assert!(snapshots.is_empty(), "a reply only: {reply}");
        reply
    };

    let history = ask(
        &mut engine,
        json!({"type": "flows.history", "req": "h", "repo": "acme/demo"}),
    );
    assert_eq!(
        history["result"][0]["doc"], "1793354460000-flows-b",
        "{history}"
    );
    assert_eq!(history["result"][1]["by"], "desktop", "{history}");
    let restore = ask(
        &mut engine,
        json!({"type": "flows.restore", "req": "s", "repo": "acme/demo",
        "version": "1793354400000-flows-a"}),
    );
    let keys: Vec<&str> = restore["result"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|change| change["key"].as_str())
        .collect();
    assert!(keys.contains(&"feature.qa.on"), "{restore}");
    assert!(
        restore["result"].get("layer").is_none(),
        "no prompt text: {restore}"
    );
    let gone = ask(
        &mut engine,
        json!({"type": "flows.restore", "req": "s2", "repo": "acme/demo",
        "version": "1793354999999-nope"}),
    );
    assert_eq!(gone["error"]["code"], "not_found", "{gone}");
    let import = ask(
        &mut engine,
        json!({"type": "flows.import", "req": "i", "repo": "acme/demo",
        "text": "{\"jarvis\": 1, \"flows\": {\"quick-fix\": {\"steps\": {\"review\": {\"on\": false}}}}}"}),
    );
    assert!(import["result"]["layer"].is_object(), "{import}");
    let bad = ask(
        &mut engine,
        json!({"type": "flows.import", "req": "i2", "repo": "acme/demo",
        "text": "{\n  \"jarvis\": 1,\n  \"allowList\": []\n}"}),
    );
    assert_eq!(bad["result"]["line"], 3, "{bad}");
    let compare = ask(
        &mut engine,
        json!({"type": "flows.compare", "req": "c", "repo": "acme/demo",
        "flow": "feature"}),
    );
    assert_eq!(
        compare["result"],
        json!([]),
        "the newest version sets nothing: {compare}"
    );
    let save = ask(
        &mut engine,
        json!({"type": "flows.save", "req": "v", "repo": "acme/demo"}),
    );
    assert_eq!(save["error"]["code"], "invalid", "{save}");

    engine.send(
        &json!({"type": "inbox.add", "req": "r-3", "id": "1793354520000-flows-c",
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": {},
            "restores": "1793354400000-flows-a",
            "at": "2026-10-30T10:02:00.000Z", "doneAt": null, "note": null}}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    let prompt = ask(
        &mut engine,
        json!({"type": "prompt.get", "req": "p", "repo": "acme/demo",
        "flow": "feature", "step": "implement", "which": "main"}),
    );
    assert_eq!(prompt["result"]["editable"], "My own prompt.", "{prompt}");
    let export = ask(
        &mut engine,
        json!({"type": "flows.export", "req": "e", "repo": "acme/demo",
        "flow": null}),
    );
    let text = export["result"]["text"].as_str().unwrap();
    let file: Value = serde_json::from_str(text).unwrap();
    assert_eq!(file["jarvis"], 1, "{text}");
    assert_eq!(
        file["flows"]["feature"]["steps"]["qa"]["on"], false,
        "{text}"
    );
}

/// Ruling R36 over the frames: a `myDefaults` doc that names another kind for a flow than the
/// My defaults it replaces, or than a repository's own layer, is `invalid` with the flow, its
/// kind and the layer that fixes it; the same kinds are taken.
#[test]
fn a_my_defaults_doc_that_would_change_a_flows_kind_is_invalid() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let mut add = |req: &str, id: &str, doc: Value| {
        engine.send(&json!({"type": "inbox.add", "req": req, "id": id, "doc": doc}));
        engine.until_reply().1
    };
    let mine = |flows: Value, at: &str| {
        json!({"kind": "myDefaults", "flows": {"flows": flows},
            "at": at, "doneAt": null, "note": null})
    };
    let reply = add(
        "r-1",
        "1793354400000-flows",
        json!({"kind": "flows", "repo": "acme/demo",
            "layer": {"flows": {"f3": {"name": "Spikes", "kind": "research"}}},
            "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let reply = add(
        "r-2",
        "1793354460000-mine",
        mine(
            json!({"f1": {"name": "Mine", "kind": "code"},
                "f3": {"name": "Spikes", "kind": "research"}}),
            "2026-10-30T10:01:00.000Z",
        ),
    );
    assert_eq!(reply["ok"], true, "the same kind merges by id: {reply}");

    let reply = add(
        "r-3",
        "1793354520000-mine",
        mine(
            json!({"f1": {"name": "Mine", "kind": "research"}}),
            "2026-10-30T10:02:00.000Z",
        ),
    );
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"], "Mine is a code flow in My defaults",
        "{reply}"
    );
}

/// User-flow P5, D10, P5-R5: removing a machine (`hosts.set`) drops it from every Tie in the
/// same commit: the repository's Tie keeps its other machines, in their order.
#[test]
fn removing_a_machine_drops_it_from_every_tie() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    let local = local_host(&hello);
    committed(
        &mut engine,
        &hosts_set("s1", &[local.clone(), ssh_host("acme-box")]),
    );
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": ["acme-box", this_machine()]}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    let (tied, _) = committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-t", "doc": doc}),
    );
    let tie = |snapshot: &Value| snapshot["repos"][0]["setup"]["machines"]["value"].clone();
    assert_eq!(
        tie(&tied),
        json!({"kind": "order", "machines": ["acme-box", this_machine()]}),
        "{tied}"
    );

    // The reply's snapshot holds both: the list and the Tie are one commit. (`rev` is not
    // compared: the ssh machine's live facts raise it too.)
    let (snapshot, _) = committed(&mut engine, &hosts_set("s2", &[local]));

    assert_eq!(host_names(&snapshot), [this_machine()]);
    assert_eq!(
        tie(&snapshot),
        json!({"kind": "order", "machines": [this_machine()]})
    );
}

/// P5-C12: a Tie `Order` with no machine is refused; it never means All.
#[test]
fn a_tie_with_no_machine_is_invalid() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    engine.hello();
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": []}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    engine.send(
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-t", "doc": doc}),
    );
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Pick at least one machine, or All"),
        "{reply}"
    );
}

/// User-flow P5, D11, D12, through the actor: a `repoSetup` doc that ties acme/demo to this
/// machine, which has no clone, makes the engine clone it (from a local bare repository: the
/// engine's git reads a test-only global config that points GitHub there). Its `clones` reads
/// `cloning`, never `missing`, until the machine's scan finds the clone, then `found`; the
/// connect was the user's, so the new clone is trusted; no `~/.gitconfig` is written.
#[cfg(unix)]
#[test]
fn a_tie_without_a_clone_clones_it_and_the_scan_shows_it() {
    let site = CloneSite::new();
    let dir = TempDir::new().unwrap();
    let mut engine = site.engine(dir.path());
    let claude = site.claude();
    let (hello, _) = engine.hello();
    let code = engine.home.path().join("code");
    let mut local = local_host(&hello);
    local["settings"]["cloneRoots"] = json!([code]);
    committed(&mut engine, &hosts_set("s", &[local]));
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": [this_machine()]}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    let (connected, _) = committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-c", "doc": doc}),
    );
    let state = |snapshot: &Value| snapshot["repos"][0]["clones"][0]["state"].clone();
    assert_eq!(state(&connected)["kind"], "cloning", "{connected}");

    let deadline = Instant::now() + READ_TIMEOUT;
    let found = loop {
        let frame = engine.next();
        if frame["type"] != "snapshot" {
            continue;
        }
        let kind = state(&frame)["kind"].clone();
        assert_ne!(
            kind, "missing",
            "never missing between the clone and the scan"
        );
        assert_ne!(kind, "failed", "{frame}");
        if kind == "found" {
            break frame;
        }
        assert!(Instant::now() < deadline, "no scan found the clone");
    };
    let path = PathBuf::from(state(&found)["path"].as_str().unwrap());
    assert_eq!(path, code.join("demo").canonicalize().unwrap());
    assert!(path.join("README.md").is_file());
    assert!(!engine.home.path().join(".gitconfig").exists());
    let settings: Value =
        serde_json::from_str(&fs::read_to_string(claude.join(".claude.json")).unwrap()).unwrap();
    assert_eq!(
        settings["projects"][path.display().to_string()]["hasTrustDialogAccepted"],
        true,
        "{settings}"
    );
}

/// D10 against P5-C12: removing a repository's only tied machine leaves its Tie an empty
/// `order` (its Items wait; it never means All), which the store keeps across a restart.
#[test]
fn removing_the_only_tied_machine_leaves_an_empty_order_that_reopens() {
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::serve(dir.path(), &[]);
    let (hello, _) = engine.hello();
    let local = local_host(&hello);
    committed(
        &mut engine,
        &hosts_set("s1", &[local.clone(), ssh_host("acme-box")]),
    );
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": ["acme-box"]}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-t", "doc": doc}),
    );
    let (snapshot, _) = committed(&mut engine, &hosts_set("s2", &[local]));
    let tie = |snapshot: &Value| snapshot["repos"][0]["setup"]["machines"]["value"].clone();
    assert_eq!(tie(&snapshot), json!({"kind": "order", "machines": []}));
    engine.close_stdin();
    assert_eq!(engine.wait().code(), Some(0));

    let mut again = Engine::serve(dir.path(), &[]);
    let (snapshot, _) = again.hello();
    assert_eq!(tie(&snapshot), json!({"kind": "order", "machines": []}));
}

/// A local bare `acme/demo` (one commit on `main`), a test-only git config that points GitHub
/// at it, and a claude config folder: what an engine that clones needs, with no GitHub.
#[cfg(unix)]
struct CloneSite(TempDir);

#[cfg(unix)]
impl CloneSite {
    fn new() -> Self {
        let site = TempDir::new().unwrap();
        let work = site.path().join("work");
        fs::create_dir_all(&work).unwrap();
        testkit::proc::git(&work, &["init", "-q", "-b", "main"]);
        fs::write(work.join("README.md"), "demo\n").unwrap();
        testkit::proc::git(&work, &["add", "-A"]);
        testkit::proc::git(&work, &["commit", "-q", "-m", "first"]);
        let bare = site.path().join("bare/acme/demo.git");
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        testkit::proc::git(
            site.path(),
            &[
                "clone",
                "-q",
                "--bare",
                work.to_str().unwrap(),
                bare.to_str().unwrap(),
            ],
        );
        fs::write(
            site.path().join("gitconfig"),
            format!(
                "[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n",
                site.path().join("bare").display()
            ),
        )
        .unwrap();
        fs::create_dir_all(site.path().join("claude")).unwrap();
        Self(site)
    }

    fn claude(&self) -> PathBuf {
        self.0.path().join("claude")
    }

    /// An engine on `dir` whose git clones from the bare repository.
    fn engine(&self, dir: &Path) -> Engine {
        let config = self.0.path().join("gitconfig");
        let claude = self.claude();
        Engine::spawn_with(
            dir,
            &[],
            &[
                ("PATH", "/usr/bin:/bin"),
                ("GIT_CONFIG_GLOBAL", config.to_str().unwrap()),
                ("GIT_CONFIG_NOSYSTEM", "1"),
                ("CLAUDE_CONFIG_DIR", claude.to_str().unwrap()),
            ],
        )
    }
}

/// Review M4: `repo.clone` (Try again) through the engine: refused for a name that is no
/// repository, a repository not connected, a machine not listed (`not_found`), one out of the
/// repository's Tie, and one that holds the clone already; else it clones.
#[cfg(unix)]
#[test]
fn repo_clone_checks_the_repository_the_machine_and_the_tie() {
    let site = CloneSite::new();
    let dir = TempDir::new().unwrap();
    let mut engine = site.engine(dir.path());
    let (hello, _) = engine.hello();
    let code = engine.home.path().join("code");
    let mut local = local_host(&hello);
    local["settings"]["cloneRoots"] = json!([code]);
    committed(&mut engine, &hosts_set("s", &[local, ssh_host("acme-box")]));
    let clone = |req: &str, repo: &str, host: &str| json!({"type": "repo.clone", "req": req, "repo": repo, "host": host});
    let refused = |engine: &mut Engine, frame: Value| {
        engine.send(&frame);
        let (_, reply) = engine.until_reply();
        reply["error"]["code"].as_str().unwrap_or("ok").to_owned()
    };
    assert_eq!(
        refused(&mut engine, clone("a", "not a repo", this_machine())),
        "invalid"
    );
    assert_eq!(
        refused(&mut engine, clone("b", "acme/demo", this_machine())),
        "invalid"
    );
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": ["acme-box"]}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-c", "doc": doc}),
    );
    assert_eq!(
        refused(&mut engine, clone("c", "acme/demo", "nowhere")),
        "not_found"
    );
    assert_eq!(
        refused(&mut engine, clone("e", "acme/demo", this_machine())),
        "invalid",
        "this machine is out of the Tie"
    );
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": [this_machine()]}},
        "at": "2026-11-28T10:01:00.000Z", "doneAt": null, "note": null});
    let (tied, _) = committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d2", "id": "1795860060000-repoSetup-d", "doc": doc}),
    );
    // The Tie's doc sent the clone itself; Try again while it runs is the same clone, and once
    // the scan found it, it is refused.
    until_first_clone(&engine, tied, "found");
    assert_eq!(
        refused(&mut engine, clone("f", "acme/demo", this_machine())),
        "invalid"
    );
}

/// Review I2: a clone that failed is not started again by a later commit that asks for it (a
/// dispatch or a doc does, at each commit): only Try again (`repo.clone`) clones again.
#[cfg(unix)]
#[test]
fn a_failed_clone_waits_for_try_again() {
    let site = CloneSite::new();
    let dir = TempDir::new().unwrap();
    let mut engine = site.engine(dir.path());
    let (hello, _) = engine.hello();
    let mut local = local_host(&hello);
    local["settings"]["cloneRoots"] = json!([engine.home.path().join("code")]);
    committed(&mut engine, &hosts_set("s", &[local]));
    // No bare repository of acme/other: its clone fails.
    let tie = |id: &str, at: &str, rows: Value| {
        json!({"type": "inbox.add", "req": id, "id": format!("{at}-repoSetup-{id}"),
            "doc": {"kind": "repoSetup", "repo": "acme/other", "rows": rows,
            "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null}})
    };
    let order = json!({"kind": "order", "machines": [this_machine()]});
    let (tied, _) = committed(
        &mut engine,
        &tie("a", "1795860000000", json!({"machines": order})),
    );
    let state = |snapshot: &Value| snapshot["repos"][0]["clones"][0]["state"]["kind"].clone();
    until_first_clone(&engine, tied, "failed");

    engine.send(&tie(
        "b",
        "1795860060000",
        json!({"machines": order, "install": "npm ci"}),
    ));
    let (snapshots, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    // Any word that comes within a while: none says `cloning`.
    let later: Vec<Value> = engine
        .lines
        .recv_timeout(Duration::from_millis(500))
        .ok()
        .map(|line| serde_json::from_str(&line).unwrap())
        .into_iter()
        .collect();
    for snapshot in snapshots.iter().chain(&later) {
        if snapshot["type"] == "snapshot" {
            assert_eq!(state(snapshot), "failed", "{snapshot}");
        }
    }

    // Try again, now that the repository is there, clones it.
    let bare = site.0.path().join("bare/acme");
    testkit::proc::git(&bare, &["clone", "-q", "--bare", "demo.git", "other.git"]);
    committed(
        &mut engine,
        &json!({"type": "repo.clone", "req": "t", "repo": "acme/other", "host": this_machine()}),
    );
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        let frame = engine.next();
        if frame["type"] == "snapshot" && state(&frame) == "found" {
            break;
        }
        assert!(Instant::now() < deadline, "Try again did not clone");
    }
}

/// Issue #74: git writes a clone's `.git/config`, its `origin` with it, long before the clone
/// ends. A scan of the machine in that while finds the half-made folder as a clone of the
/// repository; once the clone failed, nothing of it stays: the folder is gone, the machine is
/// scanned again so its clones no longer list it, and Try again (`repo.clone`) is taken, not
/// refused as "holds a clone already".
#[cfg(unix)]
#[test]
fn a_clone_that_fails_after_a_scan_found_its_folder_leaves_no_clone_behind() {
    let site = CloneSite::new();
    let marks = site.0.path().join("marks");
    fs::create_dir_all(&marks).unwrap();
    let bin = held_git(site.0.path(), &marks);
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::spawn_with(
        dir.path(),
        &[],
        &[
            ("PATH", &format!("{}:/usr/bin:/bin", bin.display())),
            (
                "GIT_CONFIG_GLOBAL",
                site.0.path().join("gitconfig").to_str().unwrap(),
            ),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("CLAUDE_CONFIG_DIR", site.claude().to_str().unwrap()),
        ],
    );
    let (hello, _) = engine.hello();
    let code = engine.home.path().join("code");
    let mut local = local_host(&hello);
    local["settings"]["cloneRoots"] = json!([code]);
    committed(&mut engine, &hosts_set("s", &[local]));
    let doc = json!({"kind": "repoSetup", "repo": "acme/other",
        "rows": {"machines": {"kind": "order", "machines": [this_machine()]}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-o", "doc": doc}),
    );

    // The clone wrote its config and waits: a scan now finds the half-made folder.
    let deadline = Instant::now() + READ_TIMEOUT;
    while !marks.join("started").exists() {
        assert!(Instant::now() < deadline, "the clone did not start");
        thread::sleep(Duration::from_millis(20));
    }
    engine.send(&json!({"type": "host.rescan", "req": "r", "name": this_machine()}));
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    let lists_other = |snapshot: &Value| {
        snapshot["hosts"][0]["clones"]
            .as_array()
            .is_some_and(|clones| clones.iter().any(|clone| clone["repo"] == "acme/other"))
    };
    let state = |snapshot: &Value| snapshot["repos"][0]["clones"][0]["state"]["kind"].clone();
    let found = newest_until(
        &mut engine,
        lists_other,
        "no scan found the half-made folder",
    );
    assert_eq!(state(&found), "cloning", "{found}");

    // The clone fails; the machine's clones then no longer list its folder.
    fs::write(marks.join("go"), "").unwrap();
    newest_until(
        &mut engine,
        |snapshot| state(snapshot) == "failed" && !lists_other(snapshot),
        "the failed clone's folder is still listed",
    );
    assert!(!code.join("other").exists(), "the half-made folder is gone");

    // Try again is taken, and clones once the repository is there.
    let bare = site.0.path().join("bare/acme");
    testkit::proc::git(&bare, &["clone", "-q", "--bare", "demo.git", "other.git"]);
    committed(
        &mut engine,
        &json!({"type": "repo.clone", "req": "t", "repo": "acme/other", "host": this_machine()}),
    );
    newest_until(
        &mut engine,
        |snapshot| state(snapshot) == "found",
        "Try again did not clone",
    );
    assert!(code.join("other").join("README.md").is_file());
}

/// A scan while git ran (a Rescan, or a scan the engine asked for earlier and that a busy machine
/// ran late) lists the clone's folder before the clone ends; the scan after the clone landed
/// then finds nothing new. That scan still ends `cloning`: the clone shows `found`.
#[cfg(unix)]
#[test]
fn a_clone_a_scan_found_before_it_ended_is_found_by_the_scan_after_it() {
    let site = CloneSite::new();
    let marks = site.0.path().join("marks");
    fs::create_dir_all(&marks).unwrap();
    let bin = held_git(site.0.path(), &marks);
    let dir = TempDir::new().unwrap();
    let mut engine = Engine::spawn_with(
        dir.path(),
        &[],
        &[
            ("PATH", &format!("{}:/usr/bin:/bin", bin.display())),
            (
                "GIT_CONFIG_GLOBAL",
                site.0.path().join("gitconfig").to_str().unwrap(),
            ),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("CLAUDE_CONFIG_DIR", site.claude().to_str().unwrap()),
        ],
    );
    let (hello, _) = engine.hello();
    let code = engine.home.path().join("code");
    let mut local = local_host(&hello);
    local["settings"]["cloneRoots"] = json!([code]);
    committed(&mut engine, &hosts_set("s", &[local]));
    let doc = json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"machines": {"kind": "order", "machines": [this_machine()]}},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    committed(
        &mut engine,
        &json!({"type": "inbox.add", "req": "d", "id": "1795860000000-repoSetup-c", "doc": doc}),
    );

    // The clone is whole and has not ended: a scan now lists it.
    let deadline = Instant::now() + READ_TIMEOUT;
    while !marks.join("started").exists() {
        assert!(Instant::now() < deadline, "the clone did not start");
        thread::sleep(Duration::from_millis(20));
    }
    engine.send(&json!({"type": "host.rescan", "req": "r", "name": this_machine()}));
    let (_, reply) = engine.until_reply();
    assert_eq!(reply["ok"], true, "{reply}");
    let lists_demo = |snapshot: &Value| {
        snapshot["hosts"][0]["clones"]
            .as_array()
            .is_some_and(|clones| clones.iter().any(|clone| clone["repo"] == "acme/demo"))
    };
    let state = |snapshot: &Value| snapshot["repos"][0]["clones"][0]["state"]["kind"].clone();
    let listed = newest_until(&mut engine, lists_demo, "no scan listed the clone");
    assert_eq!(state(&listed), "cloning", "{listed}");

    // The clone ends; the scan after it finds what the one before found, and lands it.
    fs::write(marks.join("go"), "").unwrap();
    newest_until(
        &mut engine,
        |snapshot| state(snapshot) == "found",
        "the clone stayed cloning",
    );
}

/// The newest snapshot, read again (a `hello`) until `holds` is true of it, within
/// [`READ_TIMEOUT`]: a fact can land in a snapshot the writer sends before a reply, so no one
/// snapshot is waited for.
#[cfg(unix)]
fn newest_until(engine: &mut Engine, holds: impl Fn(&Value) -> bool, what: &str) -> Value {
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        engine.send(&json!({"type": "hello", "req": "h", "protocol": jarvis_engine::protocol::PROTOCOL_VERSION}));
        // hello publishes the current snapshot before its reply: the last one read is the newest.
        let (snapshots, _) = engine.until_reply();
        let newest = snapshots
            .last()
            .expect("hello publishes a snapshot")
            .clone();
        if holds(&newest) {
            return newest;
        }
        assert!(Instant::now() < deadline, "{what}: {newest}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// A folder in `site` with a `git` that runs the real one, but for the first clone of
/// acme/other: that one writes the clone's `.git/config` with its `origin`, as git does before
/// it fetches, touches `<marks>/started`, waits for `<marks>/go` (at most 30 s) and fails,
/// leaving its folder behind. A clone after `go` is the real git's. A clone of acme/demo is the
/// real git's, held at its end: made whole, it touches `<marks>/started`, waits for `<marks>/go`
/// (at most 30 s) and ends `0`.
#[cfg(unix)]
fn held_git(site: &Path, marks: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let bin = site.join("held-git");
    fs::create_dir_all(&bin).unwrap();
    let script = format!(
        r#"#!/bin/sh
marks='{marks}'
for arg; do last=$arg; done
case " $* " in
*" clone "*)
    case "$last" in
    */other)
        if [ ! -e "$marks/go" ]; then
            mkdir -p "$last/.git"
            printf '[remote "origin"]\n\turl = https://github.com/acme/other.git\n' > "$last/.git/config"
            : > "$marks/started"
            i=0
            while [ ! -e "$marks/go" ] && [ "$i" -lt 300 ]; do sleep 0.1; i=$((i + 1)); done
            echo "fatal: the held clone failed" >&2
            exit 128
        fi
        ;;
    */demo)
        /usr/bin/git "$@" || exit $?
        : > "$marks/started"
        i=0
        while [ ! -e "$marks/go" ] && [ "$i" -lt 300 ]; do sleep 0.1; i=$((i + 1)); done
        exit 0
        ;;
    esac
    ;;
esac
exec /usr/bin/git "$@"
"#,
        marks = marks.display()
    );
    let git = bin.join("git");
    fs::write(&git, script).unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}
