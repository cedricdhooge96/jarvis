//! `jarvis-engine host` over stdio: the helper's frames, its tool allow-list and its process
//! groups.
//!
//! Each test spawns the real binary with `PATH` set to a temp folder of stub `claude`, `gh`
//! and `git` scripts (then `/usr/bin` and `/bin` for the stubs' own `sh`, `sleep` and `cat`),
//! and `SHELL` a plain shell that reads no profile (issue #24: the probe looks on the
//! interactive shell's `PATH`, which a machine's profile would change), unless a test gives one.
//! Every read waits at most [`READ_TIMEOUT`], so a helper that hangs fails the test instead of
//! blocking it. Unix only: the stubs are `#!/bin/sh` scripts.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_engine::domain::Timestamp;
use jarvis_engine::host::protocol::HELPER_PROTOCOL;
use jarvis_engine::store::{Clock as _, SystemClock};
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::proc::{gone, plain_shell, script};

/// The longest wait for a frame that should come. Only a hang reaches it, so it is far above a
/// fast run: 16 test threads on a 4-core hosted runner once took over 5 s for one frame.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const FAKE_TOKEN: &str = "gho_FAKEtokenForTheHelperTest0123456789";

const CLAUDE: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "2.1.0 (Claude Code)" ;;
  auth) echo '{"loggedIn":true,"authMethod":"claude.ai"}' ;;
  # As `claude --bg` does: a process left running after the call's own end. It stays in the
  # call's process group (no `setsid`), so only `detached` keeps it alive, and holds none of
  # the call's pipes.
  bg) sleep 600 </dev/null >/dev/null 2>&1 & echo $! > "$2"; echo ready ;;
  bg-held) sleep 600 & echo $! > "$2"; echo ready ;;
  bg-wait) sleep 600 </dev/null >/dev/null 2>&1 & echo $! > "$2"; echo $$ > "$3"; echo ready; wait ;;
  *) exit 64 ;;
esac
"#;

/// The `PATH` launchd gives an app started from the Dock, Finder or Spotlight (issue #24).
const LAUNCHD_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

const GH: &str = r#"#!/bin/sh
case "$1 $2" in
  "--version "*) echo "gh version 2.98.0 (2026-08-20)"; echo "https://github.com/cli/cli/releases/tag/v2.98.0" ;;
  "auth status") echo "You are not logged into any GitHub hosts." >&2; exit 1 ;;
  "auth token") echo "gho_FAKEtokenForTheHelperTest0123456789" ;;
  *) exit 64 ;;
esac
"#;

/// `git` in the tests is the stub that exercises `exec`: each first argument is one behaviour.
const GIT: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "git version 2.50.0" ;;
  cat) exec cat ;;
  out) echo "to stdout"; echo "to stderr" >&2; exit 3 ;;
  env) echo "A=${JARVIS_A-unset} B=${JARVIS_B-unset}" ;;
  pwd) pwd -P ;;
  spawn) sleep 600 & echo $! > "$2"; echo $$ > "$3"; echo ready; wait ;;
  own-session)
    # As `claude` does with its tool shells: a child in a session of its own, out of the
    # group's reach, that the stub kills itself on SIGTERM.
    perl -MPOSIX -e 'POSIX::setsid() or die "setsid: $!"; exec @ARGV' sleep 600 >/dev/null 2>&1 &
    child=$!
    trap 'kill $child; exit 143' TERM
    echo $child > "$2"; echo $$ > "$3"; echo ready; wait ;;
  sleep) sleep 600 & echo $! > "$2"; wait ;;
  hold)
    # A child in a session of its own keeps the call's stdin and reads it only once the call
    # is gone: what it reads past the pipe's buffer is what the helper wrote after the end.
    # (`sh` gives a background job /dev/null for stdin, so the pipe goes over fd 3.)
    exec 3<&0
    perl -MPOSIX -e 'POSIX::setsid() or die "setsid: $!"; exec @ARGV' \
      sh -c 'echo $$ > "$1"; sleep 1; exec cat > "$2"' sh "$2" "$3" <&3 3<&- >/dev/null 2>&1 &
    exec 3<&-
    # Out of the group before the test's cancel can reach it.
    while [ ! -s "$2" ]; do sleep 0.05; done
    echo ready; sleep 600 ;;
  *) exit 64 ;;
esac
"#;

/// A temp host: the stub tools, a home folder and a clone root with one clone, `acme-demo`.
struct Host {
    dir: TempDir,
}

impl Host {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        for (name, text) in [("claude", CLAUDE), ("gh", GH), ("git", GIT)] {
            script(&bin.join(name), text);
        }
        fs::create_dir_all(dir.path().join("home")).unwrap();
        fs::create_dir_all(dir.path().join("config")).unwrap();
        plain_shell(&dir.path().join("plain-shell"));
        let clone = dir.path().join("repos").join("acme-demo");
        fs::create_dir_all(clone.join(".git")).unwrap();
        fs::create_dir_all(clone.join("src")).unwrap();
        fs::write(
            clone.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = git@github.com:acme/acme-demo.git\n",
        )
        .unwrap();
        // Not a clone, and its name starts with the clone's: a string prefix would let it in.
        fs::create_dir_all(dir.path().join("repos").join("acme-demo2")).unwrap();
        Self { dir }
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn bin(&self) -> PathBuf {
        self.path("bin")
    }

    /// `~/.local/bin` of the helper's home, which the probe searches after `PATH` (C4).
    fn local_bin(&self) -> PathBuf {
        self.path("home/.local/bin")
    }

    fn clone_dir(&self) -> PathBuf {
        self.path("repos/acme-demo")
    }

    /// The helper, with `CLAUDE_CONFIG_DIR` at `<temp>/config` and `XDG_STATE_HOME` at
    /// `<temp>/state` (Ruling 2A-P16): no test reads or writes the user's `.claude.json` or
    /// state folder.
    fn helper(&self, env: &[(&str, &str)]) -> Helper {
        self.spawn(env, Some(&self.path("config")))
    }

    /// The helper without `CLAUDE_CONFIG_DIR`: its config is `<temp>/home/.claude`.
    fn helper_with_the_default_config(&self) -> Helper {
        self.spawn(&[], None)
    }

    /// The helper as an `ssh` host's launcher starts it, with `shell` as `$SHELL` (none: empty,
    /// which the helper reads as unset).
    fn login_helper(&self, shell: Option<&Path>) -> Helper {
        let shell = shell.map_or("", |shell| shell.to_str().unwrap());
        self.spawn_with(
            &["--login-env"],
            &[("SHELL", shell)],
            Some(&self.path("config")),
        )
    }

    /// A login shell at `<temp>/<name>`: `body`, called as `$SHELL -lc <script>`.
    fn login_shell(&self, name: &str, body: &str) -> PathBuf {
        let path = self.path(name);
        script(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    fn spawn(&self, env: &[(&str, &str)], config: Option<&Path>) -> Helper {
        self.spawn_with(&[], env, config)
    }

    fn spawn_with(&self, args: &[&str], env: &[(&str, &str)], config: Option<&Path>) -> Helper {
        let path_var = format!("{}:/usr/bin:/bin", self.bin().display());
        let mut command = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"));
        command
            .arg("host")
            .args(args)
            .env_remove("RUST_LOG")
            .env("SHELL", self.path("plain-shell"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .env("PATH", path_var)
            .env("HOME", self.path("home"))
            .env("XDG_STATE_HOME", self.path("state"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(config) = config {
            command.env("CLAUDE_CONFIG_DIR", config);
        }
        for (key, value) in env {
            command.env(key, value);
        }
        // The isolation the trust and stage tests rely on: every folder the helper could
        // write a `.claude.json` or an attachment in is under the temp folder.
        for (key, value) in command.get_envs() {
            let watched = ["HOME", "CLAUDE_CONFIG_DIR", "XDG_STATE_HOME"]
                .iter()
                .any(|name| key == *name);
            // An empty value counts as unset: the folder under `HOME`, checked too, is used.
            if let (true, Some(value)) = (watched, value.filter(|value| !value.is_empty())) {
                let value = Path::new(value);
                assert!(
                    value.starts_with(self.dir.path()),
                    "{} is outside the test's folder: {}",
                    key.display(),
                    value.display()
                );
            }
        }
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
        Helper {
            stdin: child.stdin.take(),
            child,
            frames,
            stderr: Some(stderr),
        }
    }
}

/// One running helper, with its stdout read line by line on a thread.
struct Helper {
    child: Child,
    stdin: Option<ChildStdin>,
    frames: Receiver<String>,
    stderr: Option<JoinHandle<String>>,
}

impl Helper {
    fn send(&mut self, frame: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{frame}").unwrap();
        stdin.flush().unwrap();
    }

    fn recv(&self) -> Value {
        let line = self
            .frames
            .recv_timeout(READ_TIMEOUT)
            .expect("a frame within the read timeout");
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}"))
    }

    /// Sends `frame` and reads the one reply to it.
    fn ask(&mut self, frame: &Value) -> Value {
        self.send(frame);
        let reply = self.recv();
        assert_eq!(reply["id"], frame["id"], "{reply}");
        reply
    }

    /// Probes the stub tools and scans the clone root, as the controller does before an exec.
    fn ready(&mut self, host: &Host) {
        let probe = self.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
        assert_eq!(probe["type"], "probe", "{probe}");
        let clones = self.ask(&json!({"type": "clones", "id": "c", "roots": [host.path("repos")]}));
        assert_eq!(clones["clones"].as_array().unwrap().len(), 1, "{clones}");
        assert_eq!(
            clones["roots"],
            json!([{"path": host.path("repos"), "found": true}]),
            "{clones}"
        );
    }

    /// Reads one call's frames up to its `exit`: its stdout, its stderr and the `exit` frame.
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

    /// Every frame left, up to the end of stdout.
    fn rest(&self) -> Vec<Value> {
        let mut frames = Vec::new();
        loop {
            match self.frames.recv_timeout(READ_TIMEOUT) {
                Ok(line) => frames.push(serde_json::from_str(&line).unwrap()),
                Err(mpsc::RecvTimeoutError::Disconnected) => return frames,
                Err(mpsc::RecvTimeoutError::Timeout) => panic!("stdout did not end"),
            }
        }
    }

    /// Closes stdin and waits for the helper to exit; its stderr.
    fn close(&mut self) -> (ExitStatus, String) {
        drop(self.stdin.take());
        let deadline = Instant::now() + READ_TIMEOUT;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "the helper did not exit");
            thread::sleep(Duration::from_millis(20));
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

fn exec(id: &str, argv: &[&str], cwd: &Path) -> Value {
    json!({
        "type": "exec", "id": id, "argv": argv, "cwd": cwd,
        "env": {}, "envRemove": [], "stdin": null, "timeoutMs": 10_000
    })
}

fn wait_gone(pid: &str) {
    let deadline = Instant::now() + READ_TIMEOUT;
    while !gone(pid) {
        assert!(Instant::now() < deadline, "process {pid} is still running");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Starts `git <behaviour>` (`spawn` or `own-session`), which backgrounds a `sleep 600`, and
/// waits for it to say `ready`; the pids of the call (the stub) and of its child (the sleep).
fn start_spawn(host: &Host, helper: &mut Helper, id: &str, behaviour: &str) -> (String, String) {
    let sleep_pid = host.path(&format!("{id}-sleep.pid"));
    let stub_pid = host.path(&format!("{id}-stub.pid"));
    helper.send(&exec(
        id,
        &[
            "git",
            behaviour,
            sleep_pid.to_str().unwrap(),
            stub_pid.to_str().unwrap(),
        ],
        &host.clone_dir(),
    ));
    let ready = helper.recv();
    assert_eq!(ready["type"], "out", "{ready}");
    assert_eq!(
        STANDARD.decode(ready["base64"].as_str().unwrap()).unwrap(),
        b"ready\n"
    );
    let read = |path: &Path| fs::read_to_string(path).unwrap().trim().to_owned();
    let pids = (read(&stub_pid), read(&sleep_pid));
    assert!(!gone(&pids.0) && !gone(&pids.1), "{pids:?}");
    pids
}

/// Helper 7 (user flow P5, Task 1) goes with engine 0.7.1: a host whose helper is 0.7.0 gets
/// this build at its next `hello`. Issue #9 changed what a `serve` does (its stdout read, its
/// `exit`'s `tail` filled), not a frame's shape: the `exit` frame's `tail` was there, and an
/// engine reads a `serve`'s exit with no `tail` as before, so the protocol stays 7. Helper 8
/// (issue #24: the probe looks on the interactive shell's `PATH`, its reply's `pathFrom` and
/// `startedWithoutShellPath`) goes with engine 0.7.2. Issue #67 changed what a `read` reads (the
/// helper's stage folder too, for an automated QA run's screenshots), not a frame: engine 0.7.3,
/// helper 8. Issue #74 changed what a `clone` does (a failed clone's half-made folder is removed
/// before its `exit`), not a frame: engine 0.7.4, still helper 8. Helper 9 (issue #96: the
/// `transcript` frame's `since`, its reply's `tokens`, `since` and `countedTo`) goes with engine 0.7.5. Issue #96 (the same frame's tokens now count the subagents' files too) goes with engine 0.7.6, still helper 9.
/// Helper 10 (bounded resources: the `room`, `stages`, `unstage`, `sizes` and `procs` frames, and
/// the `--owner` argument) goes with engine 0.7.7: a host whose helper is 0.7.6 refuses `--owner`,
/// so only the version bump gets it the new build at its next `hello`.
#[test]
fn the_version_is_0_7_7_and_helper_10() {
    assert_eq!((env!("CARGO_PKG_VERSION"), HELPER_PROTOCOL), ("0.7.7", 10));
}

#[test]
fn hello_answers_protocol_10() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(
        reply,
        json!({
            "type": "hello", "id": "h", "protocol": 10,
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS, "arch": std::env::consts::ARCH
        })
    );
    let (status, _) = helper.close();
    assert_eq!(status.code(), Some(0));
}

#[test]
fn probe_finds_the_stub_tools() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    let mut reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let bin = host.bin();
    let now = reply.as_object_mut().unwrap().remove("now").unwrap();
    let now = Timestamp::new(now.as_str().unwrap()).unwrap();
    let off = SystemClock.now().epoch_millis() - now.epoch_millis();
    assert!(
        (0..30_000).contains(&off),
        "the helper's clock, {off} ms ago"
    );
    assert_eq!(
        reply,
        json!({
            "type": "probe", "id": "p",
            "claude": {"path": bin.join("claude"), "version": "2.1.0 (Claude Code)"},
            "gh": {"path": bin.join("gh"), "version": "gh version 2.98.0 (2026-08-20)"},
            "git": {"path": bin.join("git"), "version": "git version 2.50.0"},
            "home": host.path("home"),
            "config": host.path("config"),
            "path": [bin, "/usr/bin", "/bin", host.local_bin()],
            "pathFrom": "shell",
            "apiKey": false
        })
    );
}

/// A folder `shell/bin` only the interactive shell's `PATH` holds (as nvm's, which `.zshrc`
/// loads), with `claude` and `gh` there and `fakenode`, which `claude` needs on its `PATH` (an
/// npm install is an `env node` script); and that shell, which puts it and the stubs' folder
/// before the `PATH` it was given.
fn dock_shell(host: &Host) -> (PathBuf, PathBuf) {
    let folder = host.path("shell/bin");
    fs::create_dir_all(&folder).unwrap();
    fs::rename(host.bin().join("gh"), folder.join("gh")).unwrap();
    fs::remove_file(host.bin().join("claude")).unwrap();
    let claude = CLAUDE.replacen(
        "#!/bin/sh\n",
        "#!/bin/sh\ncommand -v fakenode >/dev/null || exit 127\n",
        1,
    );
    script(&folder.join("claude"), &claude);
    script(&folder.join("fakenode"), "#!/bin/sh\n");
    let shell = host.login_shell(
        "interactive",
        &format!(
            "PATH=\"{}:{}:$PATH\"; export PATH\nexec /bin/sh -c \"$2\"",
            folder.display(),
            host.bin().display()
        ),
    );
    (folder, shell)
}

/// Issue #24: Jarvis started from the Dock has launchd's `PATH`. The probe looks for the tools
/// on the interactive shell's `PATH` (as a check runs on), reads their versions and logins on
/// it, reports it as the `PATH` it searched, and says the helper started without it.
#[test]
fn a_dock_start_probes_the_tools_on_the_interactive_shells_path() {
    let host = Host::new();
    let (folder, shell) = dock_shell(&host);
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap()), ("PATH", LAUNCHD_PATH)]);
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(
        reply["claude"],
        json!({"path": folder.join("claude"), "version": "2.1.0 (Claude Code)"}),
        "{reply}"
    );
    assert_eq!(reply["gh"]["path"], json!(folder.join("gh")), "{reply}");
    assert_eq!(
        reply["git"]["path"],
        json!(host.bin().join("git")),
        "{reply}"
    );
    let mut path = vec![
        folder.to_str().unwrap().to_owned(),
        host.bin().to_str().unwrap().to_owned(),
    ];
    path.extend(LAUNCHD_PATH.split(':').map(str::to_owned));
    path.push(host.local_bin().to_str().unwrap().to_owned());
    assert_eq!(searched(&reply), path, "{reply}");
    assert_eq!(reply["pathFrom"], "shell", "{reply}");
    assert_eq!(reply["startedWithoutShellPath"], true, "{reply}");
    let reply = helper.ask(&json!({"type": "auth", "id": "a"}));
    assert_eq!(reply["claude"]["loggedIn"], true, "{reply}");
}

/// Issue #24: a shell that gives no `PATH` leaves the helper's own, launchd's: no tool there,
/// and the probe says where its `PATH` came from.
#[test]
fn a_dock_start_whose_shell_gives_no_path_probes_the_helpers_own() {
    let host = Host::new();
    let shell = host.login_shell("broken", "exit 1");
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap()), ("PATH", LAUNCHD_PATH)]);
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(reply["claude"], Value::Null, "{reply}");
    assert_eq!(reply["pathFrom"], "own", "{reply}");
    assert_eq!(reply["startedWithoutShellPath"], true, "{reply}");
    let mut path: Vec<String> = LAUNCHD_PATH.split(':').map(str::to_owned).collect();
    path.push(host.local_bin().to_str().unwrap().to_owned());
    assert_eq!(searched(&reply), path, "{reply}");
}

/// A profile that adds the folder `added` to `PATH`, then what the shell was given.
fn profile_adding(added: &str) -> String {
    format!("PATH=\"{added}:$PATH\"; export PATH\nexec /bin/sh -c \"$2\"")
}

fn searched(reply: &Value) -> Vec<String> {
    reply["path"]
        .as_array()
        .unwrap()
        .iter()
        .map(|folder| folder.as_str().unwrap().to_owned())
        .collect()
}

/// Spec §4.2: a Worker's `PATH` is built from the probe's.
#[test]
fn a_login_env_helper_probes_the_folder_only_its_profile_adds() {
    let host = Host::new();
    let shell = host.login_shell("login", &profile_adding("/opt/only-the-profile/bin"));
    let mut helper = host.login_helper(Some(&shell));
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(searched(&reply)[0], "/opt/only-the-profile/bin", "{reply}");
    assert!(
        searched(&reply).contains(&"/usr/bin".to_owned()),
        "the plain folders stay: {reply}"
    );
}

/// The login read is `$SHELL -lc`; the command `PATH`'s read, which a probe waits for (the
/// command reviewers are looked for there), is `$SHELL -ilc` and is not a login environment.
#[test]
fn a_helper_without_the_flag_runs_no_login_shell() {
    let host = Host::new();
    let ran = host.path("ran");
    let shell = host.login_shell(
        "login",
        &format!("[ \"$1\" = -lc ] && touch '{}'", ran.display()),
    );
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(
        searched(&reply),
        [
            host.bin().to_str().unwrap(),
            "/usr/bin",
            "/bin",
            host.local_bin().to_str().unwrap()
        ]
    );
    assert!(!ran.exists(), "the login shell ran");
}

/// A profile prints, and reads stdin: neither touches the frames.
#[test]
fn a_profile_that_prints_and_reads_stdin_does_not_reach_the_frames() {
    let host = Host::new();
    let shell = host.login_shell(
        "login",
        &format!(
            "printf 'welcome, no newline'\necho '{{\"type\":\"hello\"}}'\necho noisy >&2\ncat >/dev/null\n{}",
            profile_adding("/opt/only-the-profile/bin")
        ),
    );
    let mut helper = host.login_helper(Some(&shell));
    let first = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(first["protocol"], HELPER_PROTOCOL, "{first}");
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(searched(&reply)[0], "/opt/only-the-profile/bin", "{reply}");
    let (status, stderr) = helper.close();
    assert_eq!(status.code(), Some(0));
    assert!(!stderr.contains("noisy"), "{stderr}");
}

#[test]
fn a_login_shell_that_exits_1_keeps_the_plain_environment_and_says_so() {
    let host = Host::new();
    let shell = host.login_shell("login", "PATH=/opt/not-this:$PATH; exit 1");
    let mut helper = host.login_helper(Some(&shell));
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(
        searched(&reply),
        [
            host.bin().to_str().unwrap(),
            "/usr/bin",
            "/bin",
            host.local_bin().to_str().unwrap()
        ]
    );
    let (status, stderr) = helper.close();
    assert_eq!(status.code(), Some(0));
    assert!(stderr.contains("exited"), "the host's log: {stderr}");
    assert!(stderr.contains("plain environment"), "{stderr}");
}

/// The real 10 s limit: no seam shortens it in a release build.
#[test]
fn a_login_shell_that_outlasts_10_s_leaves_the_helper_to_start_on_the_plain_environment() {
    let host = Host::new();
    let pid = host.path("profile.pid");
    let shell = host.login_shell(
        "login",
        &format!("sleep 120 &\necho $! > '{}'\nwait", pid.display()),
    );
    let started = Instant::now();
    let mut helper = host.login_helper(Some(&shell));
    helper.send(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    let line = helper.frames.recv_timeout(Duration::from_secs(30)).unwrap();
    let hello: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(hello["type"], "hello", "{hello}");
    let took = started.elapsed();
    assert!(
        (Duration::from_secs(10)..Duration::from_secs(20)).contains(&took),
        "{took:?}"
    );
    // The probe waits for the command `PATH`, whose `-ilc` read of the same shell hangs its
    // own 10 s too; then the plain environment's folders are the ones searched.
    helper.send(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let line = helper.frames.recv_timeout(Duration::from_secs(30)).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        searched(&reply),
        [
            host.bin().to_str().unwrap(),
            "/usr/bin",
            "/bin",
            host.local_bin().to_str().unwrap()
        ]
    );
    let pid = fs::read_to_string(pid).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !gone(pid.trim()) {
        assert!(Instant::now() < deadline, "the profile's child is alive");
        thread::sleep(Duration::from_millis(20));
    }
    let (_, stderr) = helper.close();
    assert!(stderr.contains("plain environment"), "{stderr}");
}

/// A real shell's profile, after this machine's `/etc/profile`, which may reset `PATH`: so it puts
/// the stub tools back, and no real tool is found.
fn real_profile(host: &Host) -> String {
    format!(
        "echo welcome\nPATH=\"/opt/only-the-profile/bin:{}:$PATH\"; export PATH\n",
        host.bin().display()
    )
}

/// `$SHELL` unset, as a bare `sshd` may leave it: `/bin/sh` reads the home's `.profile`.
#[test]
fn with_no_shell_set_the_login_shell_is_bin_sh() {
    let host = Host::new();
    fs::write(host.path("home/.profile"), real_profile(&host)).unwrap();
    let mut helper = host.login_helper(None);
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert!(
        searched(&reply).contains(&"/opt/only-the-profile/bin".to_owned()),
        "{reply}"
    );
}

/// A real `bash` as a login shell, with a profile that prints and a `.bash_logout` that would print
/// past `env -0`: neither reaches the frames.
#[test]
fn a_real_bash_with_a_printing_profile_and_logout_gives_its_environment() {
    let bash = Path::new("/bin/bash");
    if !bash.exists() {
        return;
    }
    let host = Host::new();
    fs::write(host.path("home/.bash_profile"), real_profile(&host)).unwrap();
    fs::write(host.path("home/.bash_logout"), "echo bye\n").unwrap();
    let mut helper = host.login_helper(Some(bash));
    let first = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(first["protocol"], HELPER_PROTOCOL, "{first}");
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(searched(&reply)[0], "/opt/only-the-profile/bin", "{reply}");
    assert_eq!(
        reply["claude"]["path"],
        json!(host.bin().join("claude")),
        "{reply}"
    );
}

/// Exit 2 and the usage line, for what the launcher never sends.
#[test]
fn host_refuses_any_other_flag() {
    for args in [
        &["--nope"][..],
        &["--login-env", "--nope"],
        &["--nope", "--login-env"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"))
            .arg("host")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("unexpected argument --nope"), "{stderr}");
    }
}

#[test]
fn probe_reports_the_path_entries_it_searched() {
    let host = Host::new();
    let path_var = format!("{}::relative/bin:/usr/bin:/bin", host.bin().display());
    let mut helper = host.helper(&[("PATH", &path_var)]);
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    // The empty and the relative entry are not searched, so they are not reported; the home's
    // `.local/bin` is searched last (C4).
    assert_eq!(
        reply["path"],
        json!([host.bin(), "/usr/bin", "/bin", host.local_bin()]),
        "{reply}"
    );
}

#[test]
fn auth_reads_claude_auth_status_json_and_gh_auth_status_exit_code() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let reply = helper.ask(&json!({"type": "auth", "id": "a"}));
    assert_eq!(
        reply,
        json!({
            "type": "auth", "id": "a",
            "claude": {"loggedIn": true, "account": null},
            "gh": {"loggedIn": false, "login": null}
        })
    );
}

/// D16: the probe says whether an API key is set, in the helper's own environment or in the
/// user's interactive shell's, and never carries its value.
#[test]
fn the_probe_says_an_api_key_is_set_and_never_its_value() {
    let host = Host::new();
    let mut plain = host.helper(&[]);
    let reply = plain.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(reply["apiKey"], false, "{reply}");

    let secret = "sk-ant-api03-FAKEkeyOfTheProbeTest0123456789";
    let mut own = host.helper(&[("ANTHROPIC_API_KEY", secret)]);
    let reply = own.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(reply["apiKey"], true, "{reply}");
    assert!(!reply.to_string().contains(secret));

    let token = "FAKEauthTokenOfTheShell0123456789";
    let shell = host.login_shell(
        "interactive-shell",
        &format!("export ANTHROPIC_AUTH_TOKEN={token}\nexec /bin/sh -c \"$2\""),
    );
    let mut interactive = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let reply = interactive.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(reply["apiKey"], true, "{reply}");
    assert!(!reply.to_string().contains(token));
}

/// C1 (user-flow P5): the agent tool's account is the `email` of `claude auth status --json`.
#[test]
fn auth_reads_the_agent_tools_account() {
    let host = Host::new();
    let claude = host.bin().join("claude");
    fs::write(
        &claude,
        CLAUDE.replace(
            r#"{"loggedIn":true,"authMethod":"claude.ai"}"#,
            r#"{"loggedIn":true,"authMethod":"claude.ai","email":"dev@example.org"}"#,
        ),
    )
    .unwrap();
    let mut helper = host.helper(&[]);
    helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let reply = helper.ask(&json!({"type": "auth", "id": "a"}));
    assert_eq!(
        reply["claude"],
        json!({"loggedIn": true, "account": "dev@example.org"}),
        "{reply}"
    );
}

/// A `gh` from before 2.40: no `--active` flag (an unknown flag exits 1, as `gh` does) and
/// the "Logged in to github.com as <login>" wording, on stderr.
const OLD_GH: &str = r#"#!/bin/sh
for arg in "$@"; do
  case "$arg" in --*) [ "$arg" = --hostname ] || [ "$arg" = --version ] || { echo "unknown flag: $arg" >&2; exit 1; } ;; esac
done
case "$1 $2" in
  "--version "*) echo "gh version 2.39.2 (2023-11-29)" ;;
  "auth status") echo "github.com" >&2; echo "  ✓ Logged in to github.com as acme-demo (/home/acme/.config/gh/hosts.yml)" >&2 ;;
  *) exit 64 ;;
esac
"#;

#[test]
fn auth_reads_a_logged_in_gh_that_has_no_active_flag() {
    let host = Host::new();
    let gh = host.bin().join("gh");
    fs::write(&gh, OLD_GH).unwrap();
    let mut helper = host.helper(&[]);
    helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let reply = helper.ask(&json!({"type": "auth", "id": "a"}));
    assert_eq!(
        reply["gh"],
        json!({"loggedIn": true, "login": "acme-demo"}),
        "{reply}"
    );
}

#[test]
fn exec_streams_stdout_and_exit_code() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    helper.send(&exec("x", &["git", "out"], &host.clone_dir()));
    let (stdout, stderr, exit) = helper.call("x");
    assert_eq!(stdout, b"to stdout\n");
    assert_eq!(stderr, b"to stderr\n");
    assert_eq!(
        exit,
        json!({"type": "exit", "id": "x", "code": 3, "signal": null, "timedOut": false})
    );
}

#[test]
fn exec_passes_stdin_bytes_unchanged() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let input: &[u8] = b"it's \"quoted\" $HOME `id` \\n\nline two\n\xff\xfe no newline";
    let mut frame = exec("x", &["git", "cat"], &host.clone_dir());
    frame["stdin"] = json!(STANDARD.encode(input));
    helper.send(&frame);
    let (stdout, _, exit) = helper.call("x");
    assert_eq!(stdout, input);
    assert_eq!(exit["code"], 0, "{exit}");
}

#[test]
fn exec_writes_a_large_stdin_and_a_cancelled_call_stops_its_writer() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let input: Vec<u8> = (0..8 * 1024 * 1024_u32)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let mut frame = exec("x", &["git", "cat"], &host.clone_dir());
    frame["stdin"] = json!(STANDARD.encode(&input));
    helper.send(&frame);
    let (stdout, _, exit) = helper.call("x");
    assert_eq!(exit["code"], 0, "{exit}");
    assert!(
        stdout == input,
        "{} bytes back of {}",
        stdout.len(),
        input.len()
    );

    // A call that never reads its 4 MiB: the writer waits on a full pipe until the call
    // ends, and then stops, so the stdin the call's own-session child kept sees its end.
    let (reader_pid, read) = (host.path("reader.pid"), host.path("read.bin"));
    let mut frame = exec(
        "y",
        &[
            "git",
            "hold",
            reader_pid.to_str().unwrap(),
            read.to_str().unwrap(),
        ],
        &host.clone_dir(),
    );
    let unread = vec![b'z'; 4 * 1024 * 1024];
    frame["stdin"] = json!(STANDARD.encode(&unread));
    helper.send(&frame);
    let ready = helper.recv();
    assert_eq!(ready["type"], "out", "{ready}");
    helper.send(&json!({"type": "cancel", "id": "y"}));
    let (_, _, exit) = helper.call("y");
    assert_eq!(exit["signal"], 15, "{exit}");
    let pid = fs::read_to_string(&reader_pid).unwrap().trim().to_owned();
    // It ends only on its stdin's end: no writer is left once the call is gone.
    wait_gone(&pid);
    let got = fs::metadata(&read).unwrap().len();
    assert!(
        got < u64::try_from(unread.len()).unwrap(),
        "the writer went on after the call: {got} bytes read"
    );
}

#[test]
fn exec_refuses_a_program_that_is_not_claude_gh_or_git() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let git = host.bin().join("git");
    for argv in [
        vec!["sh", "-c", "echo hi"],
        vec![git.to_str().unwrap(), "out"],
        vec![],
    ] {
        let reply = helper.ask(&exec("x", &argv, &host.clone_dir()));
        assert_eq!(reply["type"], "error", "{argv:?}: {reply}");
        assert_eq!(reply["code"], "refused", "{argv:?}: {reply}");
    }
}

#[test]
fn exec_refuses_a_cwd_outside_the_scanned_clones() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    // Before any scan, no folder is a clone.
    let reply = helper.ask(&exec("x", &["git", "pwd"], &host.clone_dir()));
    assert_eq!(reply["code"], "refused", "{reply}");

    helper.ask(&json!({"type": "clones", "id": "c", "roots": [host.path("repos")]}));
    for cwd in [
        host.path("repos"),
        host.path("repos/acme-demo2"),
        host.path("repos/acme-demo/../acme-demo2"),
        host.path("home"),
        host.path("missing"),
    ] {
        let reply = helper.ask(&exec("x", &["git", "pwd"], &cwd));
        assert_eq!(reply["type"], "error", "{}: {reply}", cwd.display());
        assert_eq!(reply["code"], "refused", "{}: {reply}", cwd.display());
    }

    // The clone itself and a folder inside it are allowed.
    for (id, cwd) in [
        ("in", host.clone_dir()),
        ("sub", host.clone_dir().join("src")),
    ] {
        helper.send(&exec(id, &["git", "pwd"], &cwd));
        let (stdout, _, exit) = helper.call(id);
        assert_eq!(exit["code"], 0, "{exit}");
        let real = cwd.canonicalize().unwrap();
        assert_eq!(
            String::from_utf8(stdout).unwrap().trim(),
            real.to_str().unwrap()
        );
    }
}

#[test]
fn exec_without_a_probe_is_not_found() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ask(&json!({"type": "clones", "id": "c", "roots": [host.path("repos")]}));
    let reply = helper.ask(&exec("x", &["git", "pwd"], &host.clone_dir()));
    assert_eq!(reply["code"], "not_found", "{reply}");
}

#[test]
fn exec_applies_env_and_env_remove() {
    let host = Host::new();
    let mut helper = host.helper(&[("JARVIS_B", "inherited")]);
    helper.ready(&host);
    let mut frame = exec("x", &["git", "env"], &host.clone_dir());
    frame["env"] = json!({"JARVIS_A": "set"});
    frame["envRemove"] = json!(["JARVIS_B"]);
    helper.send(&frame);
    let (stdout, _, _) = helper.call("x");
    assert_eq!(stdout, b"A=set B=unset\n");

    // Without envRemove the child inherits the helper's environment.
    helper.send(&exec("y", &["git", "env"], &host.clone_dir()));
    let (stdout, _, _) = helper.call("y");
    assert_eq!(stdout, b"A=unset B=inherited\n");
}

#[test]
fn cancel_kills_the_call_and_its_grandchild() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let (stub, sleep) = start_spawn(&host, &mut helper, "x", "spawn");
    helper.send(&json!({"type": "cancel", "id": "x"}));
    let (_, _, exit) = helper.call("x");
    // The group's SIGTERM ended the stub (`sh` does not trap it here).
    assert_eq!(
        exit,
        json!({"type": "exit", "id": "x", "code": null, "signal": 15, "timedOut": false})
    );
    wait_gone(&stub);
    wait_gone(&sleep);
    // A cancel for a call that ended is ignored: the next reply is the next request's.
    helper.send(&json!({"type": "cancel", "id": "x"}));
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
}

/// A `gh` whose `auth status` hangs with a child of its own, whose pid it records.
fn hanging_gh_auth(pid_file: &Path) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo \"gh version 2.98.0\" ;;\n  auth) sleep 600 & echo $! > '{}'; wait ;;\n  *) exit 64 ;;\nesac\n",
        pid_file.display()
    )
}

#[test]
fn cancel_stops_a_pending_auth_and_its_tool_run() {
    let host = Host::new();
    let pid_file = host.path("auth.pid");
    fs::write(host.bin().join("gh"), hanging_gh_auth(&pid_file)).unwrap();
    let mut helper = host.helper(&[]);
    helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    helper.send(&json!({"type": "auth", "id": "a"}));
    let deadline = Instant::now() + READ_TIMEOUT;
    while !fs::read_to_string(&pid_file).is_ok_and(|pid| !pid.trim().is_empty()) {
        assert!(Instant::now() < deadline, "gh auth status never ran");
        thread::sleep(Duration::from_millis(20));
    }
    let pid = fs::read_to_string(&pid_file).unwrap().trim().to_owned();
    helper.send(&json!({"type": "cancel", "id": "a"}));
    let reply = helper.recv();
    assert_eq!(
        (&reply["type"], &reply["id"], &reply["code"]),
        (&json!("error"), &json!("a"), &json!("cancelled")),
        "{reply}"
    );
    wait_gone(&pid);
    // The id is free again: a new request with it is no duplicate.
    let reply = helper.ask(&json!({"type": "hello", "id": "a", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
}

#[test]
fn closing_stdin_kills_running_calls_and_their_grandchildren() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let plain = start_spawn(&host, &mut helper, "x", "spawn");
    let own_session = start_spawn(&host, &mut helper, "y", "own-session");
    wait_own_session(&own_session);
    let started = Instant::now();
    let (status, _) = helper.close();
    assert_eq!(status.code(), Some(0));
    // Both ended on the SIGTERM, together, well before the 5 s grace.
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    for pid in [plain.0, plain.1, own_session.0, own_session.1] {
        wait_gone(&pid);
    }
}

/// Ruling B-T3a: SIGTERM stops the helper as stdin's end does: its calls' groups get TERM
/// (then KILL after the grace), each stopped call is answered `exiting`, not with an exit
/// the controller would take for the call's own, and the helper exits 0.
#[test]
fn sigterm_stops_running_calls_as_stdin_eof_does_and_answers_them_exiting() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let (stub, sleep) = start_spawn(&host, &mut helper, "x", "spawn");
    let killed = Command::new("kill")
        .args(["-TERM", &helper.child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let reply = helper.recv();
    assert_eq!(
        (&reply["type"], &reply["id"], &reply["code"]),
        (&json!("error"), &json!("x"), &json!("exiting")),
        "{reply}"
    );
    let deadline = Instant::now() + READ_TIMEOUT;
    let status = loop {
        if let Some(status) = helper.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "the helper did not exit");
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(0));
    wait_gone(&stub);
    wait_gone(&sleep);
}

/// The process group of process `pid`.
fn pgid_of(pid: &str) -> String {
    let output = Command::new("ps")
        .args(["-o", "pgid=", "-p", pid])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Waits until the `own-session` child has left the stub's process group, so a test of it
/// is not vacuous: a group kill alone cannot reach it.
fn wait_own_session((stub, child): &(String, String)) {
    let deadline = Instant::now() + READ_TIMEOUT;
    while pgid_of(child) == pgid_of(stub) {
        assert!(
            Instant::now() < deadline,
            "{child} never left the group of {stub}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn cancel_sends_term_first_and_a_setsid_child_that_its_parent_cleans_up_gone() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let pids = start_spawn(&host, &mut helper, "x", "own-session");
    wait_own_session(&pids);
    helper.send(&json!({"type": "cancel", "id": "x"}));
    let (_, _, exit) = helper.call("x");
    // The stub's own exit on SIGTERM, as `claude` exits 143.
    assert_eq!(
        exit,
        json!({"type": "exit", "id": "x", "code": 143, "signal": null, "timedOut": false})
    );
    wait_gone(&pids.0);
    wait_gone(&pids.1);
}

#[test]
fn a_call_past_its_timeout_reports_timed_out() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let sleep_pid = host.path("sleep.pid");
    let mut frame = exec(
        "x",
        &["git", "sleep", sleep_pid.to_str().unwrap()],
        &host.clone_dir(),
    );
    frame["timeoutMs"] = json!(200);
    let started = Instant::now();
    helper.send(&frame);
    let (_, _, exit) = helper.call("x");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    // Stopped by the group's SIGTERM, which `sh` and its `sleep` do not trap.
    assert_eq!(
        exit,
        json!({"type": "exit", "id": "x", "code": null, "signal": 15, "timedOut": true})
    );
    wait_gone(fs::read_to_string(sleep_pid).unwrap().trim());
}

#[test]
fn every_reply_to_a_request_read_before_eof_arrives() {
    let host = Host::new();
    for round in 0..20 {
        let mut helper = host.helper(&[]);
        helper.send(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
        helper.send(&json!({"type": "probe", "id": "p", "overrides": {}}));
        helper.send(&json!({"type": "auth", "id": "a"}));
        helper.send(&json!({"type": "clones", "id": "c", "roots": [host.path("repos")]}));
        let (status, _) = helper.close();
        assert_eq!(status.code(), Some(0), "round {round}");
        let mut replies: Vec<(String, String)> = helper
            .rest()
            .iter()
            .map(|frame| (frame["id"].to_string(), frame["type"].to_string()))
            .collect();
        replies.sort();
        assert_eq!(
            replies,
            [
                ("\"a\"".to_owned(), "\"auth\"".to_owned()),
                ("\"c\"".to_owned(), "\"clones\"".to_owned()),
                ("\"h\"".to_owned(), "\"hello\"".to_owned()),
                ("\"p\"".to_owned(), "\"probe\"".to_owned()),
            ],
            "round {round}"
        );
    }
}

#[test]
fn a_duplicate_id_is_refused_with_a_null_id_and_the_running_call_is_untouched() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let (stub, sleep) = start_spawn(&host, &mut helper, "x", "spawn");
    for duplicate in [
        exec("x", &["git", "pwd"], &host.clone_dir()),
        json!({"type": "probe", "id": "x", "overrides": {}}),
        json!({"type": "hello", "id": "x", "protocol": HELPER_PROTOCOL}),
    ] {
        helper.send(&duplicate);
        let reply = helper.recv();
        assert_eq!(reply["type"], "error", "{reply}");
        assert_eq!(reply["id"], Value::Null, "{reply}");
        assert_eq!(reply["code"], "protocol", "{reply}");
        assert!(
            reply["message"].as_str().unwrap().contains("\"x\""),
            "{reply}"
        );
    }
    assert!(!gone(&stub) && !gone(&sleep));
    // The call is still the one `x` names: its cancel and exit are its own.
    helper.send(&json!({"type": "cancel", "id": "x"}));
    let (_, _, exit) = helper.call("x");
    assert_eq!(exit["signal"], 15, "{exit}");
}

#[test]
fn token_is_never_written_to_stderr() {
    let host = Host::new();
    let mut helper = host.helper(&[("RUST_LOG", "trace")]);
    helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let reply = helper.ask(&json!({"type": "token", "id": "t"}));
    assert_eq!(
        reply,
        json!({"type": "token", "id": "t", "token": FAKE_TOKEN})
    );
    let (status, stderr) = helper.close();
    assert_eq!(status.code(), Some(0));
    // The trace logs are there, so the check below is not vacuous.
    assert!(stderr.contains("token"), "{stderr}");
    assert!(!stderr.contains(FAKE_TOKEN), "{stderr}");
}

#[test]
fn a_line_that_is_not_a_request_is_a_protocol_error_and_reading_goes_on() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.send(&json!({"type": "shout", "id": "s"}));
    let reply = helper.recv();
    assert_eq!(reply["type"], "error", "{reply}");
    assert_eq!(reply["code"], "protocol", "{reply}");
    assert_eq!(reply["id"], "s", "{reply}");
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
}

/// The helper loop in-process, so a test can give it a short grace (the binary's is 5 s).
mod short_grace {
    use std::fs;
    use std::time::{Duration, Instant};

    use jarvis_engine::helper::server;
    use serde_json::{Value, json};
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, Lines};
    use tokio::task::JoinHandle;

    use super::{Host, READ_TIMEOUT, exec, script, wait_gone};

    const GRACE: Duration = Duration::from_millis(400);

    /// Ignores SIGTERM (an ignored signal stays ignored across `exec`, so its `sleep` does
    /// too), records its pid and says `ready`.
    const STUBBORN: &str = r#"#!/bin/sh
[ "$1" = --version ] && { echo "stubborn 1"; exit 0; }
trap '' TERM
echo $$ > "$1"
echo ready
sleep 600
"#;

    struct Loop {
        input: Option<DuplexStream>,
        output: Lines<BufReader<DuplexStream>>,
        server: JoinHandle<std::io::Result<()>>,
    }

    impl Loop {
        /// The loop, with the stubborn script as the `gh` override, probed and scanned.
        async fn ready(host: &Host) -> Self {
            let gh = host.path("stubborn");
            script(&gh, STUBBORN);
            let (input, server_input) = tokio::io::duplex(1 << 16);
            let (server_output, output) = tokio::io::duplex(1 << 16);
            let server = tokio::spawn(server::run(server_input, server_output, GRACE));
            let mut this = Self {
                input: Some(input),
                output: BufReader::new(output).lines(),
                server,
            };
            this.send(&json!({"type": "probe", "id": "p", "overrides": {"gh": gh}}))
                .await;
            assert_eq!(this.recv().await["gh"]["path"], json!(gh));
            this.send(&json!({"type": "clones", "id": "c", "roots": [host.path("repos")]}))
                .await;
            assert_eq!(this.recv().await["type"], "clones");
            this
        }

        async fn send(&mut self, frame: &Value) {
            let input = self.input.as_mut().unwrap();
            input
                .write_all(format!("{frame}\n").as_bytes())
                .await
                .unwrap();
        }

        async fn recv(&mut self) -> Value {
            let line = tokio::time::timeout(READ_TIMEOUT, self.output.next_line())
                .await
                .expect("a frame within the read timeout")
                .unwrap()
                .expect("the loop is still writing");
            serde_json::from_str(&line).unwrap()
        }

        /// Starts the stubborn call `id` and waits for its `ready`; its pid.
        async fn start_stubborn(&mut self, host: &Host, id: &str) -> String {
            let pid_file = host.path(&format!("{id}.pid"));
            self.send(&exec(
                id,
                &["gh", pid_file.to_str().unwrap()],
                &host.clone_dir(),
            ))
            .await;
            let ready = self.recv().await;
            assert_eq!(ready["type"], "out", "{ready}");
            fs::read_to_string(pid_file).unwrap().trim().to_owned()
        }
    }

    #[tokio::test]
    async fn a_call_that_ignores_term_is_killed_after_the_grace() {
        let host = Host::new();
        let mut helper = Loop::ready(&host).await;
        let pid = helper.start_stubborn(&host, "x").await;
        let cancelled = Instant::now();
        helper.send(&json!({"type": "cancel", "id": "x"})).await;
        let exit = helper.recv().await;
        assert!(cancelled.elapsed() >= GRACE, "{:?}", cancelled.elapsed());
        assert_eq!(
            exit,
            json!({"type": "exit", "id": "x", "code": null, "signal": 9, "timedOut": false})
        );
        wait_gone(&pid);
    }

    #[tokio::test]
    async fn a_tool_run_still_going_at_the_helpers_exit_takes_its_group_with_it() {
        let host = Host::new();
        // A `gh --version` that hangs, with a child of its own.
        let gh = host.path("hanging-gh");
        let pid_file = host.path("777.pid");
        let text = format!(
            "#!/bin/sh\nsleep 777 &\necho $! > '{}'\nsleep 778\n",
            pid_file.display()
        );
        script(&gh, &text);
        let (mut input, server_input) = tokio::io::duplex(1 << 16);
        let (server_output, _output) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(server::run(server_input, server_output, GRACE));
        let probe = json!({"type": "probe", "id": "p", "overrides": {"gh": gh}});
        input
            .write_all(format!("{probe}\n").as_bytes())
            .await
            .unwrap();
        let deadline = Instant::now() + READ_TIMEOUT;
        while !pid_file.exists() {
            assert!(Instant::now() < deadline, "gh --version never ran");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        drop(input);
        server.await.unwrap().unwrap();
        let pid = fs::read_to_string(&pid_file).unwrap();
        wait_gone(pid.trim());
    }

    #[tokio::test]
    async fn the_helpers_exit_stops_every_call_together_within_one_grace() {
        let host = Host::new();
        let mut helper = Loop::ready(&host).await;
        let first = helper.start_stubborn(&host, "x").await;
        let second = helper.start_stubborn(&host, "y").await;
        let closed = Instant::now();
        drop(helper.input.take());
        helper.server.await.unwrap().unwrap();
        let took = closed.elapsed();
        // One grace for both, not one each.
        assert!(took >= GRACE && took < 2 * GRACE, "{took:?}");
        wait_gone(&first);
        wait_gone(&second);
    }
}

#[test]
fn probe_reports_the_config_folder_from_claude_config_dir_else_home_claude() {
    let host = Host::new();
    let mut set = host.helper(&[]);
    let reply = set.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(reply["config"], json!(host.path("config")), "{reply}");
    let mut unset = host.helper_with_the_default_config();
    let reply = unset.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(reply["config"], json!(host.path("home/.claude")), "{reply}");
}

/// Kills the pid in the file at its path when dropped, so a failed assert leaves no sleeper.
struct KillOnDrop(PathBuf);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Ok(pid) = fs::read_to_string(&self.0) {
            let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
        }
    }
}

fn detached(mut frame: Value) -> Value {
    frame["detached"] = json!(true);
    frame
}

#[test]
fn a_detached_exec_leaves_its_grandchild_alive_after_the_call_and_the_helpers_exit() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let sleep_pid = host.path("bg-sleep.pid");
    let _sleeper = KillOnDrop(sleep_pid.clone());
    helper.send(&detached(exec(
        "x",
        &["claude", "bg", sleep_pid.to_str().unwrap()],
        &host.clone_dir(),
    )));
    let (stdout, _, exit) = helper.call("x");
    assert_eq!(stdout, b"ready\n");
    assert_eq!(exit["code"], 0, "{exit}");
    let sleep = fs::read_to_string(&sleep_pid).unwrap().trim().to_owned();
    // The call's end killed nothing: a plain exec kills what is left in its group here.
    thread::sleep(Duration::from_millis(200));
    assert!(!gone(&sleep), "the call's end killed {sleep}");
    let (status, _) = helper.close();
    assert_eq!(status.code(), Some(0));
    thread::sleep(Duration::from_millis(200));
    assert!(!gone(&sleep), "the helper's exit killed {sleep}");
}

#[test]
fn a_detached_call_whose_child_keeps_its_pipes_still_ends() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let sleep_pid = host.path("bg-sleep.pid");
    let _sleeper = KillOnDrop(sleep_pid.clone());
    let started = Instant::now();
    helper.send(&detached(exec(
        "x",
        &["claude", "bg-held", sleep_pid.to_str().unwrap()],
        &host.clone_dir(),
    )));
    let (stdout, _, exit) = helper.call("x");
    assert_eq!(stdout, b"ready\n");
    assert_eq!(exit["code"], 0, "{exit}");
    // The output is read for 1 s past the call's end, then cut: the exit still comes.
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(!gone(fs::read_to_string(&sleep_pid).unwrap().trim()));
}

#[test]
fn a_plain_exec_still_kills_what_its_call_left_in_its_group() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let sleep_pid = host.path("bg-sleep.pid");
    let _sleeper = KillOnDrop(sleep_pid.clone());
    helper.send(&exec(
        "x",
        &["claude", "bg", sleep_pid.to_str().unwrap()],
        &host.clone_dir(),
    ));
    let (_, _, exit) = helper.call("x");
    assert_eq!(exit["code"], 0, "{exit}");
    wait_gone(fs::read_to_string(&sleep_pid).unwrap().trim());
}

#[test]
fn cancel_of_a_detached_call_kills_only_the_call() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let (sleep_pid, stub_pid) = (host.path("bg-sleep.pid"), host.path("bg-stub.pid"));
    let _sleeper = KillOnDrop(sleep_pid.clone());
    let _stub = KillOnDrop(stub_pid.clone());
    helper.send(&detached(exec(
        "x",
        &[
            "claude",
            "bg-wait",
            sleep_pid.to_str().unwrap(),
            stub_pid.to_str().unwrap(),
        ],
        &host.clone_dir(),
    )));
    let ready = helper.recv();
    assert_eq!(ready["type"], "out", "{ready}");
    helper.send(&json!({"type": "cancel", "id": "x"}));
    let (_, _, exit) = helper.call("x");
    assert_eq!(exit["signal"], 15, "{exit}");
    wait_gone(fs::read_to_string(&stub_pid).unwrap().trim());
    let sleep = fs::read_to_string(&sleep_pid).unwrap().trim().to_owned();
    thread::sleep(Duration::from_millis(200));
    assert!(
        !gone(&sleep),
        "the cancel killed {sleep}, not only the call"
    );
}

fn trust(id: &str, path: &Path, set: bool) -> Value {
    json!({"type": "trust", "id": id, "path": path, "set": set})
}

fn settings_of(host: &Host) -> Value {
    serde_json::from_str(&fs::read_to_string(host.path("config/.claude.json")).unwrap()).unwrap()
}

#[test]
fn trust_reads_false_then_writes_the_key_and_reads_true() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let reply = helper.ask(&trust("t1", &host.clone_dir(), false));
    assert_eq!(
        reply,
        json!({"type": "trust", "id": "t1", "trusted": false})
    );
    assert!(!host.path("config/.claude.json").exists(), "a read wrote");
    let reply = helper.ask(&trust("t2", &host.clone_dir(), true));
    assert_eq!(reply, json!({"type": "trust", "id": "t2", "trusted": true}));
    let key = host.clone_dir().canonicalize().unwrap();
    assert_eq!(
        settings_of(&host),
        json!({"projects": {key.to_str().unwrap(): {"hasTrustDialogAccepted": true}}})
    );
    let reply = helper.ask(&trust("t3", &host.clone_dir(), false));
    assert_eq!(reply["trusted"], true, "{reply}");
    // The default config's file is `<home>/.claude.json`, never inside `<home>/.claude`.
    let mut default = host.helper_with_the_default_config();
    default.ready(&host);
    let reply = default.ask(&trust("t4", &host.clone_dir(), true));
    assert_eq!(reply["trusted"], true, "{reply}");
    assert!(host.path("home/.claude.json").is_file());
    assert!(!host.path("home/.claude/.claude.json").exists());
}

#[test]
fn trust_keeps_every_other_key_of_the_file() {
    let host = Host::new();
    let file = host.path("config/.claude.json");
    let before = json!({
        "numStartups": 7,
        "theme": "dark",
        "projects": {"/elsewhere/globex": {"hasTrustDialogAccepted": true, "history": [{"display": "hi"}]}},
        "oauthAccount": {"emailAddress": "reviewer-a@example.com"},
        "tipsHistory": {"a": 1, "b": 2.5, "c": null}
    });
    fs::write(&file, serde_json::to_string_pretty(&before).unwrap()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let reply = helper.ask(&trust("t", &host.clone_dir(), true));
    assert_eq!(reply["trusted"], true, "{reply}");
    let mut after = settings_of(&host);
    let key = host.clone_dir().canonicalize().unwrap();
    let added = after["projects"]
        .as_object_mut()
        .unwrap()
        .remove(key.to_str().unwrap());
    assert_eq!(added, Some(json!({"hasTrustDialogAccepted": true})));
    assert_eq!(after, before);
    let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "the rename changed the file's mode");
    // No temporary file is left beside it.
    let names: Vec<_> = fs::read_dir(host.path("config"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, [".claude.json"]);
}

#[test]
fn trust_refuses_a_path_outside_the_scanned_clones() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    for (id, path) in [
        ("a", host.path("repos/acme-demo2")),
        ("b", host.clone_dir().join("src")),
        ("c", host.path("repos")),
        ("d", host.path("missing")),
    ] {
        let reply = helper.ask(&trust(id, &path, true));
        assert_eq!(reply["type"], "error", "{}: {reply}", path.display());
        assert_eq!(reply["code"], "refused", "{}: {reply}", path.display());
    }
    assert!(!host.path("config/.claude.json").exists());
}

fn read(id: &str, path: &Path, max_bytes: u64) -> Value {
    json!({"type": "read", "id": id, "path": path, "maxBytes": max_bytes})
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The text of a `read` reply that found its file.
fn text_of(reply: &Value) -> String {
    assert_eq!(reply["found"], true, "{reply}");
    String::from_utf8(STANDARD.decode(reply["base64"].as_str().unwrap()).unwrap()).unwrap()
}

#[test]
fn read_finds_a_file_under_a_clone_and_under_the_config_skills() {
    let host = Host::new();
    let in_clone = host.clone_dir().join(".claude/skills/acme-skill/SKILL.md");
    let in_config = host.path("config/skills/acme-skill/SKILL.md");
    put(&in_clone, "the clone's copy");
    put(&in_config, "the config's copy");
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let reply = helper.ask(&read("r1", &in_clone, 4096));
    assert_eq!(text_of(&reply), "the clone's copy");
    assert_eq!(reply["path"], json!(in_clone), "{reply}");
    let reply = helper.ask(&read("r2", &in_config, 4096));
    assert_eq!(text_of(&reply), "the config's copy");
    assert_eq!(reply["path"], json!(in_config), "{reply}");
}

#[test]
fn read_expands_star_components_under_plugins_in_name_order() {
    let host = Host::new();
    let cache = host.path("config/plugins/cache");
    put(
        &cache.join("mk-b/acme-plugin/1.0/skills/x/SKILL.md"),
        "mk-b",
    );
    put(
        &cache.join("mk-a/acme-plugin/2.0/skills/x/SKILL.md"),
        "mk-a plugin 2.0",
    );
    // A version folder without the skill: the expansion goes on past it.
    fs::create_dir_all(cache.join("mk-a/acme-plugin/1.0/skills")).unwrap();
    put(
        &cache.join("mk-a/acme-other/1.0/skills/x/SKILL.md"),
        "mk-a other",
    );
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    // A plain name: three `*`, the first match in name order, depth first.
    let reply = helper.ask(&read("r1", &cache.join("*/*/*/skills/x/SKILL.md"), 4096));
    assert_eq!(text_of(&reply), "mk-a other");
    assert_eq!(
        reply["path"],
        json!(cache.join("mk-a/acme-other/1.0/skills/x/SKILL.md"))
    );
    // A `plugin:name`: two `*` around the plugin.
    let reply = helper.ask(&read(
        "r2",
        &cache.join("*/acme-plugin/*/skills/x/SKILL.md"),
        4096,
    ));
    assert_eq!(text_of(&reply), "mk-a plugin 2.0");
    let reply = helper.ask(&read(
        "r3",
        &cache.join("*/globex/*/skills/x/SKILL.md"),
        4096,
    ));
    assert_eq!(
        reply,
        json!({"type": "read", "id": "r3", "found": false, "path": null, "base64": null})
    );
}

#[test]
fn read_refuses_a_star_elsewhere_and_a_path_outside() {
    let host = Host::new();
    put(&host.clone_dir().join("a/SKILL.md"), "in the clone");
    put(&host.path("config/skills/x/SKILL.md"), "in the skills");
    put(&host.path("home/secret.txt"), "secret");
    put(&host.path("config/.credentials.json"), "secret");
    fs::create_dir_all(host.path("config/plugins")).unwrap();
    std::os::unix::fs::symlink(
        host.path("home/secret.txt"),
        host.path("config/skills/link.md"),
    )
    .unwrap();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    for (id, path) in [
        ("a", host.clone_dir().join("*/SKILL.md")),
        ("b", host.path("config/skills/*/SKILL.md")),
        ("c", host.path("home/secret.txt")),
        ("d", host.path("config/.credentials.json")),
        ("e", host.path("config/plugins/../.credentials.json")),
        ("f", host.path("config/skills/link.md")),
        ("g", host.path("repos/acme-demo2/x")),
        ("h", host.path("config/*/x/SKILL.md")),
        ("i", PathBuf::from("relative/SKILL.md")),
    ] {
        let reply = helper.ask(&read(id, &path, 4096));
        assert_eq!(reply["type"], "error", "{}: {reply}", path.display());
        assert_eq!(reply["code"], "refused", "{}: {reply}", path.display());
    }
}

/// F8: the held call's text is in `<config>/jobs/<id>/state.json` (`needs`); that one file of a
/// job is read, and nothing else under `<config>/jobs`.
#[test]
fn a_jobs_state_file_is_readable_and_other_jobs_files_are_not() {
    let host = Host::new();
    let jobs = host.path("config/jobs");
    put(
        &jobs.join("a1b2-c3_D4/state.json"),
        r#"{"needs":"approve Bash: make"}"#,
    );
    put(&jobs.join("a1b2-c3_D4/other.json"), "{}");
    put(&jobs.join("index.json"), "{}");
    put(&host.path("home/secret.txt"), "secret");
    fs::create_dir_all(jobs.join("linked")).unwrap();
    std::os::unix::fs::symlink(host.path("home/secret.txt"), jobs.join("linked/state.json"))
        .unwrap();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let state = jobs.join("a1b2-c3_D4/state.json");
    let reply = helper.ask(&read("s", &state, 4096));
    assert_eq!(text_of(&reply), r#"{"needs":"approve Bash: make"}"#);
    assert_eq!(reply["path"], json!(state), "{reply}");
    // A job with no state file yet is not found, not an error.
    let reply = helper.ask(&read("n", &jobs.join("e5f6/state.json"), 4096));
    assert_eq!(reply["found"], false, "{reply}");
    for (id, path) in [
        ("a", jobs.join("a1b2-c3_D4/other.json")),
        ("b", jobs.join("index.json")),
        ("c", jobs.join("a1b2-c3_D4")),
        ("d", jobs.join("a1b2-c3_D4/state.json/x")),
        ("e", jobs.join("a1b2-c3_D4/sub/state.json")),
        ("f", jobs.join("linked/state.json")),
        ("g", jobs.join("*/state.json")),
    ] {
        let reply = helper.ask(&read(id, &path, 4096));
        assert_eq!(
            (&reply["type"], &reply["code"]),
            (&json!("error"), &json!("refused")),
            "{}: {reply}",
            path.display()
        );
    }
}

/// A job id is a `claude` id (`is_claude_id`): a letter, digit or `_` first, then those and `-`.
#[test]
fn a_bad_job_id_is_refused() {
    let host = Host::new();
    let jobs = host.path("config/jobs");
    for id in ["-a1", ".hidden", "a b", "a.b"] {
        put(&jobs.join(id).join("state.json"), "{}");
    }
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    for (n, id) in ["-a1", ".hidden", "a b", "a.b"].iter().enumerate() {
        let path = jobs.join(id).join("state.json");
        let reply = helper.ask(&read(&format!("r{n}"), &path, 4096));
        assert_eq!(
            (&reply["type"], &reply["code"]),
            (&json!("error"), &json!("refused")),
            "{}: {reply}",
            path.display()
        );
    }
}

#[test]
fn read_of_a_missing_file_is_not_found_not_an_error() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    for (id, path) in [
        ("a", host.path("config/skills/none/SKILL.md")),
        ("b", host.clone_dir().join(".claude/skills/none/SKILL.md")),
        (
            "c",
            host.path("config/plugins/cache/*/*/*/skills/none/SKILL.md"),
        ),
    ] {
        let reply = helper.ask(&read(id, &path, 4096));
        assert_eq!(
            reply,
            json!({"type": "read", "id": id, "found": false, "path": null, "base64": null}),
            "{}",
            path.display()
        );
    }
}

#[test]
fn read_over_256_kib_is_refused() {
    let host = Host::new();
    let big = host.path("config/skills/big/SKILL.md");
    put(&big, &"x".repeat(300 * 1024));
    let small = host.path("config/skills/small/SKILL.md");
    put(&small, "ten bytes!");
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let reply = helper.ask(&read("a", &small, 256 * 1024 + 1));
    assert_eq!(reply["code"], "refused", "{reply}");
    // A file over the asked size is not found, never cut short.
    let reply = helper.ask(&read("b", &big, 256 * 1024));
    assert_eq!(reply["found"], false, "{reply}");
    let reply = helper.ask(&read("c", &small, 5));
    assert_eq!(reply["found"], false, "{reply}");
    let reply = helper.ask(&read("d", &small, 10));
    assert_eq!(text_of(&reply), "ten bytes!");
}

#[test]
fn ports_lists_only_the_listening_ones() {
    let host = Host::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let open = listener.local_addr().unwrap().port();
    let closed = {
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        gone.local_addr().unwrap().port()
    };
    let mut helper = host.helper(&[]);
    let reply = helper.ask(&json!({"type": "ports", "id": "p", "ports": [closed, open]}));
    assert_eq!(
        reply,
        json!({"type": "ports", "id": "p", "listening": [open]})
    );
}

fn stage(id: &str, folder: &str, files: &[(&str, &[u8])]) -> Value {
    let files: Vec<Value> = files
        .iter()
        .map(|(name, bytes)| json!({"name": name, "base64": STANDARD.encode(bytes)}))
        .collect();
    json!({"type": "stage", "id": id, "folder": folder, "files": files})
}

#[test]
fn stage_writes_the_files_under_the_state_dir_and_answers_their_paths() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    let folder = host.path("state/jarvis-app/attachments/acme-demo-7");
    let reply = helper.ask(&stage(
        "s1",
        "acme-demo-7",
        &[("shot.png", b"\x89PNG\r\n"), ("notes.txt", b"first")],
    ));
    assert_eq!(
        reply,
        json!({"type": "stage", "id": "s1", "paths": [folder.join("shot.png"), folder.join("notes.txt")]})
    );
    assert_eq!(fs::read(folder.join("shot.png")).unwrap(), b"\x89PNG\r\n");
    // An existing file is replaced.
    helper.ask(&stage("s2", "acme-demo-7", &[("notes.txt", b"second")]));
    assert_eq!(fs::read(folder.join("notes.txt")).unwrap(), b"second");
    // Without `XDG_STATE_HOME`, the state dir is `<home>/.local/state/jarvis-app`.
    let mut plain = host.helper(&[("XDG_STATE_HOME", "")]);
    let reply = plain.ask(&stage("s3", "f", &[("a", b"a")]));
    let home = host.path("home/.local/state/jarvis-app/attachments/f/a");
    assert_eq!(reply["paths"], json!([home]), "{reply}");
}

#[test]
fn stage_refuses_a_bad_folder_or_name() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    for (id, folder, name) in [
        ("a", "..", "x"),
        ("b", ".", "x"),
        ("c", "a/b", "x"),
        ("d", "", "x"),
        ("e", "ok", ".."),
        ("f", "ok", "a b"),
        ("g", "ok", "../x"),
        ("h", "ok", ""),
    ] {
        let reply = helper.ask(&stage(id, folder, &[(name, b"x")]));
        assert_eq!(reply["code"], "refused", "{folder:?} {name:?}: {reply}");
    }
    let reply = helper.ask(&json!({"type": "stage", "id": "i", "folder": "ok", "files": [{"name": "x", "base64": "not base64!"}]}));
    assert_eq!(reply["code"], "protocol", "{reply}");
    assert!(!host.path("state").exists(), "a refused stage wrote");
}

fn serve(id: &str, argv: &[&str], cwd: &Path) -> Value {
    json!({"type": "serve", "id": id, "argv": argv, "cwd": cwd})
}

/// Sends a `serve` and reads its `started` frame; the server's pid.
fn served(helper: &mut Helper, id: &str, argv: &[&str], cwd: &Path) -> String {
    let started = helper.ask(&serve(id, argv, cwd));
    assert_eq!(started["type"], "started", "{started}");
    started["pid"].as_u64().unwrap().to_string()
}

#[test]
fn serve_starts_a_program_in_a_clone_and_answers_started_then_exit_with_its_stderr_tail() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    // Any program: `git` here only because the stub is on `PATH`; `serve` maps no tool.
    let pid = served(&mut helper, "s", &["git", "out"], &host.clone_dir());
    let mut exit = helper.recv();
    // No `out` frame: a served program's output is not streamed. Issue #9: its stdout and
    // stderr together are the `exit`'s `tail` (each pipe read apart, so in either order here).
    let tail = exit["tail"].take();
    assert_eq!(
        exit,
        json!({"type": "exit", "id": "s", "code": 3, "signal": null, "timedOut": false,
               "stderrTail": "to stderr\n", "tail": null})
    );
    let mut lines: Vec<&str> = tail.as_str().unwrap().lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["to stderr", "to stdout"], "{tail}");
    wait_gone(&pid);
}

#[test]
fn serve_keeps_the_last_64_kib_of_stderr() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    // `perl` from `/usr/bin`: 100 KiB of `a`, then a last line.
    let script = "print STDERR 'a' x 102400; print STDERR \"\\nlast\\n\"; exit 1";
    served(&mut helper, "s", &["perl", "-e", script], &host.clone_dir());
    let exit = helper.recv();
    let tail = exit["stderrTail"].as_str().unwrap();
    assert_eq!(tail.len(), 64 * 1024, "{}", &tail[tail.len() - 10..]);
    assert!(tail.ends_with("\nlast\n"), "{}", &tail[tail.len() - 10..]);
}

/// Issue #9: a server stopped before it listened (a start past its timeout) is ended by
/// `cancel`, and its `exit` carries what it printed on stdout, as Maven prints its build.
#[test]
fn a_cancelled_server_names_what_it_printed_on_stdout() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let script = "$| = 1; print \"[INFO] Compiling 12 source files\\n\"; sleep 60";
    let pid = served(&mut helper, "s", &["perl", "-e", script], &host.clone_dir());
    thread::sleep(Duration::from_millis(500));
    helper.send(&json!({"type": "cancel", "id": "s"}));
    let exit = helper.recv();
    assert_eq!(
        (&exit["type"], &exit["tail"]),
        (&json!("exit"), &json!("[INFO] Compiling 12 source files\n")),
        "{exit}"
    );
    wait_gone(&pid);
}

#[test]
fn serve_refuses_a_cwd_outside_the_clones() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let outside = host.path("repos/acme-demo2");
    let reply = helper.ask(&serve("s", &["git", "out"], &outside));
    assert_eq!(
        (&reply["type"], &reply["code"]),
        (&json!("error"), &json!("refused")),
        "{reply}"
    );
}

/// D19: the command is split on whitespace with no shell, so a first word that is no
/// program (an assignment, a typo) is refused with the reason, and an empty argv too.
#[test]
fn serve_refuses_a_first_word_that_is_no_program() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let reply = helper.ask(&serve(
        "s",
        &["PORT=4100", "npm", "run", "dev"],
        &host.clone_dir(),
    ));
    assert_eq!(reply["code"], "not_found", "{reply}");
    assert_eq!(
        reply["message"], "PORT=4100 not found on this machine's PATH",
        "{reply}"
    );
    let reply = helper.ask(&serve("e", &[], &host.clone_dir()));
    assert_eq!(reply["code"], "refused", "{reply}");
}

/// A relative path in argv[0] is the clone's (`./node_modules/.bin/vite`), whatever the
/// OS does with a relative program and a `current_dir` (Task 15 review).
#[test]
fn serve_runs_a_relative_path_from_the_clone() {
    let host = Host::new();
    let bin = host.clone_dir().join("tools");
    fs::create_dir_all(&bin).unwrap();
    let tool = bin.join("dev");
    script(&tool, "#!/bin/sh\necho \"in $(pwd -P)\" >&2\nexit 4\n");
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let src = host.clone_dir().join("src");
    served(&mut helper, "s", &["../tools/dev"], &src);
    let exit = helper.recv();
    assert_eq!(exit["code"], 4, "{exit}");
    let real = src.canonicalize().unwrap();
    assert_eq!(exit["stderrTail"], format!("in {}\n", real.display()));
    let reply = helper.ask(&serve("m", &["./nope"], &src));
    assert_eq!(reply["code"], "not_found", "{reply}");
    assert_eq!(
        reply["message"],
        format!("./nope not found in {}", real.display()),
        "{reply}"
    );
}

#[test]
fn cancel_and_the_helpers_exit_stop_a_served_program() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    // `git spawn` backgrounds a `sleep 600` in its group, writes both pids, and waits.
    let pids = |id: &str| {
        let (sleep, stub) = (
            host.path(&format!("{id}-sleep.pid")),
            host.path(&format!("{id}-stub.pid")),
        );
        (
            sleep.to_str().unwrap().to_owned(),
            stub.to_str().unwrap().to_owned(),
        )
    };
    let read = |path: &str| {
        let deadline = Instant::now() + READ_TIMEOUT;
        loop {
            if let Ok(pid) = fs::read_to_string(path)
                && !pid.trim().is_empty()
            {
                return pid.trim().to_owned();
            }
            assert!(Instant::now() < deadline, "{path} was not written");
            thread::sleep(Duration::from_millis(20));
        }
    };
    let (sleep_x, stub_x) = pids("x");
    let pid_x = served(
        &mut helper,
        "x",
        &["git", "spawn", &sleep_x, &stub_x],
        &host.clone_dir(),
    );
    let child_x = read(&sleep_x);
    helper.send(&json!({"type": "cancel", "id": "x"}));
    let exit = helper.recv();
    assert_eq!(
        (&exit["type"], &exit["id"], &exit["signal"]),
        (&json!("exit"), &json!("x"), &json!(15)),
        "{exit}"
    );
    wait_gone(&pid_x);
    wait_gone(&child_x);

    let (sleep_y, stub_y) = pids("y");
    let pid_y = served(
        &mut helper,
        "y",
        &["git", "spawn", &sleep_y, &stub_y],
        &host.clone_dir(),
    );
    let child_y = read(&sleep_y);
    let (status, _) = helper.close();
    assert_eq!(status.code(), Some(0));
    wait_gone(&pid_y);
    wait_gone(&child_y);
}

/// One transcript line: an `assistant` entry with one text block.
fn said(text: &str) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "message": {"id": "m", "content": [{"type": "text", "text": text}]}})
    )
}

fn transcript(id: &str, session: &str, cwd: &Path) -> Value {
    json!({"type": "transcript", "id": id, "sessionId": session, "cwd": cwd})
}

/// The folder name the real tool gives a session started in `cwd`.
fn slug(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

#[test]
fn transcript_finds_the_file_by_slug_then_by_session_id_and_reads_only_the_tail() {
    let host = Host::new();
    let cwd = host.clone_dir().join(".claude/worktrees/gh-17");
    let by_slug = host.path(&format!("config/projects/{}/sess-1.jsonl", slug(&cwd)));
    put(&by_slug, &said("Reading the issue."));
    let elsewhere = host.path("config/projects/-somewhere-else/sess-2.jsonl");
    put(&elsewhere, &said("Found by its id."));
    let mut helper = host.helper(&[]);

    let reply = helper.ask(&transcript("t1", "sess-1", &cwd));
    assert_eq!(
        reply,
        json!({"type": "transcript", "id": "t1", "found": true,
               "lastText": "Reading the issue.", "pending": null, "ended": false, "tokens": 0})
    );
    let reply = helper.ask(&transcript("t2", "sess-2", &cwd));
    assert_eq!(reply["lastText"], "Found by its id.", "{reply}");

    // The bytes read already change in place, and a line is appended: a helper that read
    // the whole file again would see the changed line, one that reads from its offset sees
    // the old parse and the new line. A half-written line waits for its end.
    let first = fs::read_to_string(&by_slug).unwrap();
    let changed = first.replace("Reading", "REWRITE");
    assert_eq!(changed.len(), first.len());
    let tool = json!({"type": "assistant", "message": {"id": "m", "content": [
        {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "make"}}]}})
    .to_string();
    let (head, rest) = tool.split_at(tool.len() / 2);
    fs::write(&by_slug, format!("{changed}{head}")).unwrap();
    let reply = helper.ask(&transcript("t3", "sess-1", &cwd));
    assert_eq!(reply["lastText"], "Reading the issue.", "{reply}");
    assert_eq!(reply["pending"], Value::Null, "half a line: {reply}");
    fs::write(
        &by_slug,
        format!(
            "{changed}{head}{rest}\n{}",
            said("PR: https://github.com/acme/demo/pull/171")
        ),
    )
    .unwrap();
    let reply = helper.ask(&transcript("t4", "sess-1", &cwd));
    assert_eq!(
        reply["lastText"], "PR: https://github.com/acme/demo/pull/171",
        "{reply}"
    );
    assert_eq!(
        reply["pending"],
        json!({"tool": "Bash", "input": {"command": "make"}, "cwd": null}),
        "{reply}"
    );
    assert_eq!(reply["ended"], false, "a call waits: {reply}");

    // The call answered, then a turn ended on `end_turn` and a `system` line after it (claude
    // 2.1.318): the reply says the turn ended.
    let answered = json!({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": "toolu_1", "content": "ok"}]}});
    let ended = json!({"type": "assistant", "message": {"id": "m2", "stop_reason": "end_turn",
        "content": [{"type": "text", "text": "QA: http://x/ @ 5d45b10"}]}});
    let duration = json!({"type": "system", "subtype": "turn_duration", "durationMs": 9});
    let mut file = fs::OpenOptions::new().append(true).open(&by_slug).unwrap();
    std::io::Write::write_all(
        &mut file,
        format!("{answered}\n{ended}\n{duration}\n").as_bytes(),
    )
    .unwrap();
    let reply = helper.ask(&transcript("t5", "sess-1", &cwd));
    assert_eq!(reply["ended"], true, "{reply}");
    assert_eq!(reply["pending"], Value::Null, "{reply}");
}

/// Issue #96: the tail counts each message's tokens once, and with `since` only the messages
/// written after it (a resumed session's copy of the earlier ones keeps their times).
#[test]
fn transcript_counts_the_tokens_after_since() {
    let host = Host::new();
    let cwd = host.clone_dir();
    let file = host.path(&format!("config/projects/{}/sess-1.jsonl", slug(&cwd)));
    let used = |id: &str, at: &str| {
        json!({"type": "assistant", "timestamp": at, "message": {"id": id,
            "usage": {"input_tokens": 10, "cache_creation_input_tokens": 90,
                "cache_read_input_tokens": 800, "output_tokens": 100,
                "cache_creation": {"ephemeral_5m_input_tokens": 90}},
            "content": [{"type": "text", "text": "x"}]}})
    };
    let (t1, t2) = ("2026-12-03T10:00:00.000Z", "2026-12-03T10:05:00.000Z");
    put(
        &file,
        &format!(
            "{}\n{}\n{}\n",
            used("m1", t1),
            used("m1", t1),
            used("m2", t2)
        ),
    );
    let mut helper = host.helper(&[]);

    let all = helper.ask(&transcript("t1", "sess-1", &cwd));
    assert_eq!(
        (all["tokens"].clone(), all["countedTo"].clone()),
        (json!(2000), json!(t2)),
        "{all}"
    );
    let mut since = transcript("t2", "sess-1", &cwd);
    since["since"] = json!(t1);
    let after = helper.ask(&since);
    assert_eq!(
        (after["tokens"].clone(), after["since"].clone()),
        (json!(1000), json!(t1)),
        "{after}"
    );
}

/// Issue #96: the real tool keeps a subagent's messages in their own files, beside the
/// session's: `<slug>/<sessionId>/subagents/agent-<id>.jsonl` (checked on a real folder on
/// 2026-12-04: the session's own file holds none of them). The tail counts them with the
/// session's, each file read from its own offset, and a file that grows is counted after `since`.
#[test]
fn transcript_counts_the_subagents_files_of_the_session() {
    let host = Host::new();
    let cwd = host.clone_dir();
    let folder = format!("config/projects/{}", slug(&cwd));
    let main = host.path(&format!("{folder}/sess-1.jsonl"));
    let sub = host.path(&format!("{folder}/sess-1/subagents/agent-a1.jsonl"));
    let used = |id: &str, at: &str, side: bool| {
        json!({"type": "assistant", "isSidechain": side, "timestamp": at, "message": {"id": id,
            "usage": {"input_tokens": 10, "cache_creation_input_tokens": 90,
                "cache_read_input_tokens": 800, "output_tokens": 100},
            "content": [{"type": "text", "text": "x"}]}})
    };
    let (t1, t2, t3) = (
        "2026-12-03T10:00:00.000Z",
        "2026-12-03T10:05:00.000Z",
        "2026-12-03T10:09:00.000Z",
    );
    put(&main, &format!("{}\n", used("m1", t1, false)));
    put(
        &sub,
        &format!("{}\n{}\n", used("s1", t2, true), used("s1", t2, true)),
    );
    let mut helper = host.helper(&[]);

    let all = helper.ask(&transcript("t1", "sess-1", &cwd));
    assert_eq!(
        (all["tokens"].clone(), all["countedTo"].clone()),
        (json!(2000), json!(t2)),
        "{all}"
    );
    let mut file = fs::OpenOptions::new().append(true).open(&sub).unwrap();
    std::io::Write::write_all(&mut file, format!("{}\n", used("s2", t3, true)).as_bytes()).unwrap();
    let mut since = transcript("t2", "sess-1", &cwd);
    since["since"] = json!(t2);
    let after = helper.ask(&since);
    assert_eq!(
        (after["tokens"].clone(), after["countedTo"].clone()),
        (json!(1000), json!(t3)),
        "{after}"
    );
}

#[test]
fn transcript_of_an_unknown_session_is_not_found() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    let reply = helper.ask(&transcript("t1", "no-such-session", &host.clone_dir()));
    assert_eq!(
        reply,
        json!({"type": "transcript", "id": "t1", "found": false, "lastText": null, "pending": null,
               "ended": false, "tokens": 0})
    );
    // A sessionId names a file: one that is no `claude` id is refused.
    let reply = helper.ask(&transcript("t2", "../x", &host.clone_dir()));
    assert_eq!(reply["code"], "refused", "{reply}");
}

fn purge(id: &str, session: &str, cwd: &Path) -> Value {
    json!({"type": "purge", "id": id, "sessionId": session, "cwd": cwd})
}

#[test]
fn the_helper_deletes_only_the_named_session_file() {
    let host = Host::new();
    let cwd = host.clone_dir().join(".claude/worktrees/gh-17");
    let folder = host.path(&format!("config/projects/{}", slug(&cwd)));
    let named = folder.join("sess-1.jsonl");
    put(&named, &said("Reading the issue."));
    put(
        &folder.join("sess-1/subagents/agent-a.jsonl"),
        &said("A subagent."),
    );
    let other = folder.join("sess-2.jsonl");
    put(&other, &said("Another session."));
    // The same session's file under another folder's slug is another `cwd`'s: kept.
    let elsewhere = host.path("config/projects/-somewhere-else/sess-1.jsonl");
    put(&elsewhere, &said("Found by its id."));
    let mut helper = host.helper(&[]);

    let reply = helper.ask(&purge("p1", "sess-1", &cwd));

    assert_eq!(
        reply,
        json!({"type": "purged", "id": "p1",
               "removed": [named, folder.join("sess-1")]})
    );
    assert!(!named.exists() && !folder.join("sess-1").exists());
    assert!(other.is_file() && elsewhere.is_file());

    // Nothing left of it: nothing deleted, no error.
    let reply = helper.ask(&purge("p2", "sess-1", &cwd));
    assert_eq!(reply, json!({"type": "purged", "id": "p2", "removed": []}));
}

#[test]
fn a_bad_session_id_is_refused() {
    let host = Host::new();
    let cwd = host.clone_dir().join(".claude/worktrees/gh-17");
    let folder = host.path(&format!("config/projects/{}", slug(&cwd)));
    put(&folder.join("sess-1.jsonl"), &said("Reading the issue."));
    let mut helper = host.helper(&[]);

    for bad in ["../x", "-rf", "", "a/b", "*"] {
        let reply = helper.ask(&purge("p", bad, &cwd));
        assert_eq!(reply["code"], "refused", "{bad:?}: {reply}");
    }
    // A `cwd` that is not absolute names no session's folder.
    let reply = helper.ask(&purge("p", "sess-1", Path::new("relative/gh-17")));
    assert_eq!(reply["code"], "refused", "{reply}");
    assert!(folder.join("sess-1.jsonl").is_file());
}

#[test]
fn a_linked_slug_folder_is_not_followed() {
    let host = Host::new();
    let cwd = host.clone_dir().join(".claude/worktrees/gh-17");
    let target = host.path("elsewhere");
    put(
        &target.join("sess-1.jsonl"),
        &said("Not a slug folder of its own."),
    );
    put(&target.join("sess-1/notes.md"), "kept");
    let folder = host.path(&format!("config/projects/{}", slug(&cwd)));
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &folder).unwrap();
    let mut helper = host.helper(&[]);

    let reply = helper.ask(&purge("p1", "sess-1", &cwd));

    assert_eq!(reply, json!({"type": "purged", "id": "p1", "removed": []}));
    assert!(target.join("sess-1.jsonl").is_file());
    assert!(target.join("sess-1/notes.md").is_file());
    assert!(
        fs::symlink_metadata(&folder)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn an_empty_slug_folder_is_removed() {
    let host = Host::new();
    let cwd = host.clone_dir().join(".claude/worktrees/gh-17");
    let folder = host.path(&format!("config/projects/{}", slug(&cwd)));
    put(&folder.join("sess-1.jsonl"), &said("One."));
    put(&folder.join("sess-2.jsonl"), &said("Two."));
    let mut helper = host.helper(&[]);

    let first = helper.ask(&purge("p1", "sess-1", &cwd));
    assert_eq!(
        first["removed"],
        json!([folder.join("sess-1.jsonl")]),
        "{first}"
    );
    assert!(folder.is_dir(), "sess-2 is still in it");

    let last = helper.ask(&purge("p2", "sess-2", &cwd));
    assert_eq!(
        last["removed"],
        json!([folder.join("sess-2.jsonl"), folder]),
        "{last}"
    );
    assert!(!folder.exists());
    assert!(host.path("config/projects").is_dir());
}

#[test]
fn a_read_that_meets_a_non_utf8_folder_answers_and_the_helper_lives_on() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let host = Host::new();
    let cache = host.path("config/plugins/cache");
    // The bad name sorts first (`a-` before `mk-`), so the expansion meets it before the
    // good one.
    let bad = cache.join(OsStr::from_bytes(b"a-\xff"));
    put(&bad.join("acme-plugin/1.0/skills/x/SKILL.md"), "not UTF-8");
    put(
        &cache.join("mk-z/acme-plugin/1.0/skills/x/SKILL.md"),
        "mk-z",
    );
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let reply = helper.ask(&read("r", &cache.join("*/*/*/skills/x/SKILL.md"), 4096));
    assert_eq!(text_of(&reply), "mk-z");
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
}

#[test]
fn stage_replaces_a_planted_symlink_and_never_writes_through_it() {
    let host = Host::new();
    let target = host.path("home/target.txt");
    put(&target, "untouched");
    let folder = host.path("state/jarvis-app/attachments/f");
    fs::create_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink(&target, folder.join("a.txt")).unwrap();
    let mut helper = host.helper(&[]);
    let reply = helper.ask(&stage("s1", "f", &[("a.txt", b"staged")]));
    assert_eq!(reply["paths"], json!([folder.join("a.txt")]), "{reply}");
    assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
    let meta = fs::symlink_metadata(folder.join("a.txt")).unwrap();
    assert!(meta.file_type().is_file(), "still a link");
    assert_eq!(fs::read(folder.join("a.txt")).unwrap(), b"staged");

    // A folder planted as a link elsewhere is refused, and nothing is written through it.
    let elsewhere = host.path("home/elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, host.path("state/jarvis-app/attachments/g")).unwrap();
    let reply = helper.ask(&stage("s2", "g", &[("b.txt", b"x")]));
    assert_eq!(reply["code"], "io", "{reply}");
    assert!(!elsewhere.join("b.txt").exists());
}

fn command(id: &str, argv: &[&str], cwd: &Path) -> Value {
    json!({"type": "command", "id": id, "argv": argv, "cwd": cwd, "timeoutMs": 10_000})
}

/// A clone's worktree, as `claude --worktree` makes it; its real path.
fn worktree(host: &Host) -> PathBuf {
    let worktree = host.clone_dir().join(".claude/worktrees/gh-1");
    fs::create_dir_all(&worktree).unwrap();
    worktree.canonicalize().unwrap()
}

/// F10: an interactive shell whose `.bashrc` prints, then adds nvm's folder to `PATH`.
fn nvm_shell(host: &Host) -> PathBuf {
    let nvm = host.path("nvm/bin");
    fs::create_dir_all(&nvm).unwrap();
    // `npm` is an `env node` script: it finds `node` on the `PATH` it runs with.
    script(
        &nvm.join("node"),
        "#!/bin/sh\necho \"node $1 in $(pwd -P)\"\necho 'a warning' >&2\nexit 1\n",
    );
    script(&nvm.join("npm"), "#!/bin/sh\nexec node \"$@\"\n");
    host.login_shell(
        "interactive",
        &format!(
            "echo 'bashrc noise'\nPATH=\"{}:$PATH\"; export PATH\nexec /bin/sh -c \"$2\"",
            nvm.display()
        ),
    )
}

/// Spec §10 rule 6, F10: a repository command runs in a worktree on the `PATH` the interactive
/// shell gave at `hello`, which the helper's own lacks; one `exit` with its code and its tail.
#[test]
fn a_command_runs_in_a_worktree_on_the_interactive_path() {
    let host = Host::new();
    let shell = nvm_shell(&host);
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
    helper.ready(&host);
    let worktree = worktree(&host);

    let reply = helper.ask(&command("k", &["npm", "test"], &worktree));
    assert_eq!(
        (&reply["type"], &reply["code"], &reply["timedOut"]),
        (&json!("exit"), &json!(1), &json!(false)),
        "{reply}"
    );
    assert!(reply.get("stderrTail").is_none(), "{reply}");
    // stdout and stderr are read on two tasks: both lines, in no promised order.
    let tail = reply["tail"].as_str().unwrap();
    let mut lines: Vec<&str> = tail.lines().collect();
    lines.sort_unstable();
    let ran = format!("node test in {}", worktree.display());
    assert_eq!(lines, ["a warning", ran.as_str()], "{tail:?}");
    let reply = helper.ask(&command("m", &["pnpm", "test"], &worktree));
    assert_eq!(
        reply,
        json!({
            "type": "exit", "id": "m", "code": null, "signal": null, "timedOut": false,
            "stderrTail": "pnpm not found on this machine's PATH", "tail": ""
        })
    );
    let reply = helper.ask(&command("o", &["npm"], &host.path("repos/acme-demo2")));
    assert_eq!(
        (&reply["type"], &reply["code"]),
        (&json!("error"), &json!("refused")),
        "{reply}"
    );
    let (status, stderr) = helper.close();
    assert_eq!(status.code(), Some(0));
    assert!(!stderr.contains("bashrc noise"), "{stderr}");
}

/// A `command` sent before any `hello` reads the command `PATH` itself.
#[test]
fn a_command_before_hello_waits_for_the_interactive_path() {
    let host = Host::new();
    let shell = nvm_shell(&host);
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    helper.ready(&host);
    let reply = helper.ask(&command("k", &["npm", "x"], &worktree(&host)));
    assert_eq!(
        (&reply["type"], &reply["code"]),
        (&json!("exit"), &json!(1)),
        "{reply}"
    );
}

/// A `.bashrc` that hangs holds neither `hello` (well within the read's 10 s) nor the helper's
/// exit, and its group goes with the helper.
#[test]
fn a_hanging_interactive_shell_holds_neither_hello_nor_the_exit() {
    let host = Host::new();
    let pid = host.path("bashrc.pid");
    let shell = host.login_shell(
        "interactive",
        &format!("sleep 600 &\necho $! > '{}'\nwait", pid.display()),
    );
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let started = Instant::now();
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let deadline = Instant::now() + READ_TIMEOUT;
    while fs::read_to_string(&pid).map_or(true, |text| text.trim().is_empty()) {
        assert!(Instant::now() < deadline, "the shell did not start");
        thread::sleep(Duration::from_millis(20));
    }
    let (status, _) = helper.close();
    assert_eq!(status.code(), Some(0));
    wait_gone(fs::read_to_string(&pid).unwrap().trim());
}

/// `cancel` stops a command and what it started, as it stops an `exec`.
#[test]
fn cancel_kills_a_command_and_its_group() {
    let host = Host::new();
    let pid = host.path("sleep.pid");
    script(
        &host.bin().join("hang"),
        &format!(
            "#!/bin/sh\nsleep 600 &\necho $! > '{}'\nwait\n",
            pid.display()
        ),
    );
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    helper.send(&command("k", &["hang"], &host.clone_dir()));
    let deadline = Instant::now() + READ_TIMEOUT;
    while fs::read_to_string(&pid).map_or(true, |text| text.trim().is_empty()) {
        assert!(Instant::now() < deadline, "the command did not start");
        thread::sleep(Duration::from_millis(20));
    }
    helper.send(&json!({"type": "cancel", "id": "k"}));
    let reply = helper.recv();
    assert_eq!(
        (&reply["type"], &reply["id"]),
        (&json!("exit"), &json!("k")),
        "{reply}"
    );
    assert_eq!(reply["timedOut"], false, "{reply}");
    assert!(reply["signal"].is_number(), "{reply}");
    wait_gone(fs::read_to_string(&pid).unwrap().trim());
}

/// A folder `rev/bin` that only the interactive shell's `PATH` holds, and that shell.
fn reviewer_shell(host: &Host) -> (PathBuf, PathBuf) {
    let rev = host.path("rev/bin");
    fs::create_dir_all(&rev).unwrap();
    let shell = host.login_shell(
        "interactive",
        &format!(
            "PATH=\"{}:$PATH\"; export PATH\nexec /bin/sh -c \"$2\"",
            rev.display()
        ),
    );
    (rev, shell)
}

/// The fake reviewer on the command `PATH` as `name`.
fn link_fake_reviewer(folder: &Path, name: &str) -> PathBuf {
    let fake = testkit::reviewer::fake_reviewer().unwrap();
    let link = folder.join(name);
    std::os::unix::fs::symlink(fake, &link).unwrap();
    link
}

/// D10: a command reviewer gets its prompt on stdin, which the helper writes and closes (the
/// fake reads to the end before it answers, so an open pipe would hold it to the timeout).
#[test]
fn a_command_reads_its_stdin() {
    let host = Host::new();
    link_fake_reviewer(&host.bin(), "codex");
    put(
        &host.path("reviewer/codex.json"),
        r#"{"mode": "findings", "findings": "BEGIN FINDINGS\nnone\nEND FINDINGS\n"}"#,
    );
    let fixtures = host.path("reviewer");
    let log = host.path("reviewer.log");
    let mut helper = host.helper(&[
        ("FAKE_REVIEWER_FIXTURES", fixtures.to_str().unwrap()),
        ("FAKE_REVIEWER_LOG", log.to_str().unwrap()),
    ]);
    helper.ready(&host);
    let worktree = worktree(&host);
    let mut frame = command("k", &["codex", "exec", "-"], &worktree);
    frame["stdin"] = json!("Review the change.\nIt is in this worktree.\n");
    let reply = helper.ask(&frame);
    assert_eq!(
        (&reply["type"], &reply["code"], &reply["timedOut"]),
        (&json!("exit"), &json!(0), &json!(false)),
        "{reply}"
    );
    assert_eq!(
        reply["tail"], "BEGIN FINDINGS\nnone\nEND FINDINGS\n",
        "{reply}"
    );
    let line: Value = serde_json::from_str(&fs::read_to_string(&log).unwrap()).unwrap();
    assert_eq!(
        line["stdin"],
        "Review the change.\nIt is in this worktree.\n"
    );
    assert_eq!(line["argv"], json!(["exec", "-"]));
    assert_eq!(line["cwd"], json!(worktree));
}

/// D10: a reviewer's answer is read whole: all of stdout up to `maxBytes` (past it
/// `truncated`), and its stderr's tail apart.
#[test]
fn whole_output_keeps_all_stdout_up_to_the_cap() {
    let host = Host::new();
    script(
        &host.bin().join("loud"),
        "#!/bin/sh\nhead -c 40000 /dev/zero | tr '\\0' a\nprintf end\necho 'a warning' >&2\n",
    );
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let whole = |id: &str, max_bytes: u64| {
        let mut frame = command(id, &["loud"], &host.clone_dir());
        frame["output"] = json!({"kind": "whole", "maxBytes": max_bytes});
        frame
    };
    let reply = helper.ask(&whole("a", 1024 * 1024));
    assert_eq!(reply["type"], "exit", "{reply}");
    assert_eq!(reply["code"], 0, "{reply}");
    let stdout = reply["stdout"].as_str().unwrap();
    assert_eq!(stdout.len(), 40_003);
    assert!(
        stdout.starts_with("aaa") && stdout.ends_with("aend"),
        "{stdout:.20}"
    );
    assert!(reply.get("truncated").is_none(), "{reply:.200}");
    assert_eq!(reply["stderrTail"], "a warning\n");
    assert!(reply.get("tail").is_none(), "{reply:.200}");

    let reply = helper.ask(&whole("b", 1000));
    assert_eq!(reply["stdout"], "a".repeat(1000));
    assert_eq!(reply["truncated"], true, "{reply}");
    assert_eq!(reply["stderrTail"], "a warning\n");

    let reply = helper.ask(&whole("c", 1024 * 1024 + 1));
    assert_eq!(
        (&reply["type"], &reply["code"]),
        (&json!("error"), &json!("refused")),
        "{reply}"
    );
}

/// D10: the probe names `codex` and `gemini` when the command `PATH` (the interactive shell's,
/// not the helper's own) holds them, with the first line of each one's `--version`, which runs
/// on that `PATH` (an npm shim is an `env node` script).
#[test]
fn the_probe_finds_codex_and_gemini_on_the_path() {
    let host = Host::new();
    let (rev, shell) = reviewer_shell(&host);
    let gemini = link_fake_reviewer(&rev, "gemini");
    let codex = rev.join("codex");
    script(&codex, "#!/bin/sh\necho \"codex-cli $(codex-version)\"\n");
    script(&rev.join("codex-version"), "#!/bin/sh\necho 0.170.0\n");
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
    let reply = helper.ask(&json!({"type": "probe", "id": "p", "overrides": {}}));
    assert_eq!(
        reply["reviewers"],
        json!({
            "codex": {"path": codex, "version": "codex-cli 0.170.0"},
            "gemini": {"path": gemini, "version": "gemini 1.0.0 (fake-reviewer)"}
        }),
        "{reply}"
    );
    // Not one of the tools an `exec` may run.
    helper.ask(&json!({"type": "clones", "id": "c", "roots": [host.path("repos")]}));
    let reply = helper.ask(&exec("x", &["codex", "--version"], &host.clone_dir()));
    assert_eq!(reply["code"], "refused", "{reply}");
}

/// A reviewer whose `--version` hangs holds the probe 5 s at most, both at once (the probe, the
/// logins and the scan share the controller's 60 s): it is listed with no version, and its
/// group is killed.
#[test]
fn a_reviewer_whose_version_hangs_is_listed_without_one_within_5_s() {
    let host = Host::new();
    let (rev, shell) = reviewer_shell(&host);
    for name in ["codex", "gemini"] {
        let pid = host.path(&format!("{name}.pid"));
        script(
            &rev.join(name),
            &format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 600\n", pid.display()),
        );
    }
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
    let started = Instant::now();
    helper.send(&json!({"type": "probe", "id": "p", "overrides": {}}));
    let line = helper.frames.recv_timeout(Duration::from_secs(90)).unwrap();
    let took = started.elapsed();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert!(took < Duration::from_secs(9), "{took:?}");
    assert_eq!(
        reply["reviewers"],
        json!({
            "codex": {"path": rev.join("codex"), "version": null},
            "gemini": {"path": rev.join("gemini"), "version": null}
        }),
        "{reply}"
    );
    for name in ["codex", "gemini"] {
        wait_gone(
            fs::read_to_string(host.path(&format!("{name}.pid")))
                .unwrap()
                .trim(),
        );
    }
}

/// R22, F10: a dev server is looked up on, and runs with, the interactive shell's `PATH`, as a
/// `command` is (`npm run dev` with nvm's `npm`).
#[test]
fn a_server_runs_on_the_interactive_path() {
    let host = Host::new();
    let shell = nvm_shell(&host);
    let mut helper = host.helper(&[("SHELL", shell.to_str().unwrap())]);
    let reply = helper.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(reply["type"], "hello", "{reply}");
    helper.ready(&host);
    let started = helper.ask(&serve("s", &["npm", "run"], &host.clone_dir()));
    assert_eq!(started["type"], "started", "{started}");
    // `npm` (nvm's) ran `node` by its bare name, so on the same `PATH`.
    let mut exit = helper.recv();
    let tail = exit["tail"].take();
    assert_eq!(
        exit,
        json!({"type": "exit", "id": "s", "code": 1, "signal": null, "timedOut": false,
               "stderrTail": "a warning\n", "tail": null})
    );
    assert!(tail.as_str().unwrap().contains("a warning\n"), "{tail}");
    let reply = helper.ask(&serve("m", &["pnpm", "dev"], &host.clone_dir()));
    assert_eq!(
        (&reply["code"], &reply["message"]),
        (
            &json!("not_found"),
            &json!("pnpm not found on this machine's PATH")
        ),
        "{reply}"
    );
}

/// An owner as the engine passes it (`--owner`): 16 hex characters.
const OWNER: &str = "0123456789abcdef";

impl Host {
    /// The helper, started with `--owner` as the engine starts it.
    fn owned_helper(&self) -> Helper {
        self.spawn_with(&["--owner", OWNER], &[], Some(&self.path("config")))
    }

    /// Where an owned helper records the groups of its running calls.
    fn calls_dir(&self) -> PathBuf {
        self.path("state/jarvis-app/calls").join(OWNER)
    }
}

#[test]
fn an_owned_helper_records_a_running_call_and_forgets_it_at_its_end() {
    let host = Host::new();
    let mut helper = host.owned_helper();
    helper.ready(&host);
    start_spawn(&host, &mut helper, "x", "spawn");
    let file = host
        .calls_dir()
        .join(format!("{}-x.json", helper.child.id()));
    let record: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(record["pid"], record["group"], "{record}");
    assert_eq!(record["helper"], helper.child.id(), "{record}");
    helper.send(&json!({"type": "cancel", "id": "x"}));
    helper.call("x");
    assert!(!file.exists(), "the record goes with the call");
}

#[test]
fn a_helper_with_no_owner_records_nothing() {
    let host = Host::new();
    let mut helper = host.helper(&[]);
    helper.ready(&host);
    let (stub, sleep) = start_spawn(&host, &mut helper, "x", "spawn");
    assert!(!host.path("state/jarvis-app/calls").exists());
    // The call's group ends with the test (final review minor): no `sleep` outlives it.
    helper.send(&json!({"type": "cancel", "id": "x"}));
    helper.call("x");
    wait_gone(&stub);
    wait_gone(&sleep);
}

#[test]
fn a_new_helper_stops_the_groups_a_helper_that_was_killed_left() {
    let host = Host::new();
    let mut old = host.owned_helper();
    old.ready(&host);
    let (stub, sleep) = start_spawn(&host, &mut old, "x", "spawn");
    // SIGKILL cannot be caught: nothing stops the call, which lives on, adopted by init.
    old.child.kill().unwrap();
    old.child.wait().unwrap();
    assert!(
        !gone(&stub) && !gone(&sleep),
        "the call survived its helper"
    );
    let file = host.calls_dir().join(format!("{}-x.json", old.child.id()));
    assert!(file.exists());
    let mut new = host.owned_helper();
    let reply = new.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    assert_eq!(
        reply["type"], "hello",
        "the reap does not hold hello: {reply}"
    );
    wait_gone(&stub);
    wait_gone(&sleep);
    let deadline = Instant::now() + READ_TIMEOUT;
    while file.exists() {
        assert!(Instant::now() < deadline, "the record stays");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_second_helper_of_the_owner_leaves_the_calls_of_a_running_one_alone() {
    let host = Host::new();
    let mut first = host.owned_helper();
    first.ready(&host);
    let (stub, sleep) = start_spawn(&host, &mut first, "x", "spawn");
    // The test connection's helper starts beside the real one.
    let mut second = host.owned_helper();
    second.ask(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
    let (status, _) = second.close();
    assert_eq!(status.code(), Some(0));
    assert!(
        !gone(&stub) && !gone(&sleep),
        "the first helper's call was stopped"
    );
    let record = host
        .calls_dir()
        .join(format!("{}-x.json", first.child.id()));
    assert!(record.exists());
    first.send(&json!({"type": "cancel", "id": "x"}));
    first.call("x");
}
