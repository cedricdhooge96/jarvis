//! Installs from Jarvis (user-flow P5 Task 3, D6, P5-R15): the helper's `install` frame against
//! the fake installer (`testkit::installer`), never a real download, and the engine's
//! `tool.install` and `tool.cancel` on a `local` machine.
//!
//! Each helper runs `jarvis-engine host` with a temp `HOME`, a `PATH` of an empty folder (the
//! recipe adds the system's folders itself) and the e2e network fence: every proxy variable at
//! `127.0.0.1:9`, where nothing listens, and `NO_PROXY` for loopback, so only the fake answers.
//! Every wait is bounded. Unix only: the recipes are `sh` scripts.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_engine::host::protocol::HELPER_PROTOCOL;
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::installer::{FakeInstaller, Fault, HOME_LOG, SiteSpec, gh_archive, gh_checksums};
use testkit::proc::script;

/// The longest an install against the fake takes here.
const INSTALL_WAIT: Duration = Duration::from_secs(60);

/// The e2e fence (`e2e-app/support.mjs`, `NETWORK_FENCE`): a download that misses the base
/// meets a dead proxy.
const FENCE: [(&str, &str); 8] = [
    ("HTTPS_PROXY", "http://127.0.0.1:9"),
    ("https_proxy", "http://127.0.0.1:9"),
    ("HTTP_PROXY", "http://127.0.0.1:9"),
    ("http_proxy", "http://127.0.0.1:9"),
    ("ALL_PROXY", "http://127.0.0.1:9"),
    ("all_proxy", "http://127.0.0.1:9"),
    ("NO_PROXY", "127.0.0.1,localhost"),
    ("no_proxy", "127.0.0.1,localhost"),
];

/// The file the fake release carries as `bin/gh`.
const FAKE_GH: &str = "#!/bin/sh\necho 'gh version 2.106.0 (fake)'\n";

/// A temp machine: its home, an empty `PATH` folder, and the fake installer's site.
struct Machine {
    dir: TempDir,
}

impl Machine {
    fn new() -> Self {
        let machine = Self {
            dir: TempDir::new().unwrap(),
        };
        for folder in ["home", "path", "site"] {
            fs::create_dir_all(machine.path(folder)).unwrap();
        }
        script(
            &machine.path("claude-target"),
            "#!/bin/sh\necho 'fake claude'\n",
        );
        fs::write(machine.path("gh-file"), FAKE_GH).unwrap();
        machine
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn local_bin(&self) -> PathBuf {
        self.path("home/.local/bin")
    }

    /// The recipes' temp folders (`mktemp -d`, in this machine's `TMPDIR`) still there.
    fn temp_folders(&self) -> Vec<String> {
        temp_folders_in(self.dir.path())
    }

    /// The fake installer with `fault`, serving from this machine's site folder.
    fn installer(&self, fault: Fault) -> FakeInstaller {
        FakeInstaller::start(&SiteSpec {
            root: self.path("site"),
            claude: self.path("claude-target"),
            gh: self.path("gh-file"),
            fault,
        })
        .unwrap()
    }

    /// `jarvis-engine host` on this machine, past its `hello`.
    fn helper(&self) -> Helper {
        let mut child = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"))
            .arg("host")
            .env_clear()
            .env("HOME", self.path("home"))
            .env("PATH", self.path("path"))
            // No shell to ask (issue #24): the helper's own `PATH`, this one, is the one searched.
            .env("SHELL", "/bin/false")
            .env("TMPDIR", self.dir.path())
            .env("XDG_STATE_HOME", self.path("state"))
            .env("CLAUDE_CONFIG_DIR", self.path("config"))
            .envs(FENCE)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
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
        let stdin = child.stdin.take().unwrap();
        let mut helper = Helper {
            child,
            stdin,
            frames,
        };
        helper.send(&json!({"type": "hello", "id": "h", "protocol": HELPER_PROTOCOL}));
        assert_eq!(helper.recv(INSTALL_WAIT)["type"], "hello");
        helper
    }
}

struct Helper {
    child: Child,
    stdin: ChildStdin,
    frames: Receiver<String>,
}

/// What one `install` call came to: its output, as the `out` frames carried it, and its end.
struct Installed {
    out: String,
    exit: Value,
}

impl Helper {
    fn send(&mut self, frame: &Value) {
        let mut line = serde_json::to_vec(frame).unwrap();
        line.push(b'\n');
        self.stdin.write_all(&line).unwrap();
        self.stdin.flush().unwrap();
    }

    fn recv(&self, within: Duration) -> Value {
        let line = self.frames.recv_timeout(within).expect("a frame in time");
        serde_json::from_str(&line).unwrap()
    }

    /// Sends `install` of `tool` from `base` as call `id`, and reads its frames until its
    /// `exit` (or an `error`), calling `on_out` with the output so far after each `out`.
    fn install_with(
        &mut self,
        id: &str,
        tool: &str,
        base: &str,
        mut on_out: impl FnMut(&mut Self, &str),
    ) -> Installed {
        self.send(&json!({"type": "install", "id": id, "tool": tool, "base": base}));
        let deadline = Instant::now() + INSTALL_WAIT;
        let mut out = String::new();
        loop {
            let frame = self.recv(deadline.saturating_duration_since(Instant::now()));
            assert_eq!(frame["id"], id, "{frame}");
            match frame["type"].as_str() {
                Some("out") => {
                    let bytes = STANDARD.decode(frame["base64"].as_str().unwrap()).unwrap();
                    out.push_str(&String::from_utf8_lossy(&bytes));
                    on_out(self, &out);
                }
                Some("exit" | "error") => return Installed { out, exit: frame },
                other => panic!("an unexpected frame {other:?}: {frame}"),
            }
        }
    }

    fn install(&mut self, tool: &str, base: &str) -> Installed {
        self.install_with("i1", tool, base, |_, _| {})
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The archive the fake release holds for this test machine's CPU.
fn this_archive() -> String {
    let arch = if std::env::consts::ARCH == "aarch64" {
        "arm64"
    } else {
        "amd64"
    };
    gh_archive("linux", arch)
}

/// C4: the official script runs from a file with stdin `/dev/null` (never piped into `bash`),
/// writes `~/.local/bin/claude`, and the recipe ends 0 only once it is there.
#[test]
fn install_of_claude_runs_the_official_script_with_no_stdin() {
    let machine = Machine::new();
    let fake = machine.installer(Fault::None);
    let mut helper = machine.helper();

    let installed = helper.install("claude", fake.url());

    assert_eq!(installed.exit["type"], "exit", "{}", installed.exit);
    assert_eq!(installed.exit["code"], 0, "{}", installed.out);
    assert!(
        installed.out.contains("Installation complete"),
        "{}",
        installed.out
    );
    let claude = machine.local_bin().join("claude");
    assert!(claude.is_file(), "{}", installed.out);
    assert_eq!(
        fs::read_to_string(machine.path("home").join(HOME_LOG)).unwrap(),
        "claude\n"
    );
    assert_eq!(fake.requests(), ["GET /install.sh"]);
}

/// Review Focus 3: an installer that reads its stdin to the end gets `/dev/null`, so it ends.
#[test]
fn an_installer_that_reads_stdin_ends_and_does_not_hang() {
    let machine = Machine::new();
    let fake = machine.installer(Fault::ReadsStdin);
    let mut helper = machine.helper();

    let begun = Instant::now();
    let installed = helper.install("claude", fake.url());

    assert_eq!(installed.exit["code"], 0, "{}", installed.out);
    assert!(
        begun.elapsed() < Duration::from_secs(30),
        "{:?}",
        begun.elapsed()
    );
    assert!(machine.local_bin().join("claude").is_file());
}

/// P5-R15: the newest release's archive and checksums, its exact line checked, `bin/gh` moved
/// into `~/.local/bin` last, executable.
#[test]
fn install_of_gh_checks_its_checksum_and_puts_gh_in_local_bin() {
    let machine = Machine::new();
    let fake = machine.installer(Fault::None);
    let mut helper = machine.helper();

    let installed = helper.install("gh", fake.url());

    assert_eq!(installed.exit["code"], 0, "{}", installed.out);
    assert!(
        installed.out.contains("Checking the download... ok"),
        "{}",
        installed.out
    );
    let gh = machine.local_bin().join("gh");
    assert_eq!(fs::read_to_string(&gh).unwrap(), FAKE_GH);
    assert_eq!(
        fs::metadata(&gh).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert!(!machine.local_bin().join(".gh.part").exists());
    let release = "/cli/cli/releases/download/v2.106.0";
    assert_eq!(
        fake.requests(),
        [
            "GET /repos/cli/cli/releases/latest".to_owned(),
            format!("GET {release}/{}", this_archive()),
            format!("GET {release}/{}", gh_checksums()),
        ]
    );
}

/// A fail-closed end: exit not 0, the recipe's reason in the output, and nothing in the home
/// (no `~/.local` at all).
fn installs_nothing(machine: &Machine, installed: &Installed, reason: &str) {
    assert_eq!(installed.exit["type"], "exit", "{}", installed.exit);
    assert_ne!(installed.exit["code"], 0, "{}", installed.out);
    assert!(
        installed.out.contains(reason) && installed.out.contains("nothing installed"),
        "{reason}: {}",
        installed.out
    );
    assert!(!machine.path("home/.local").exists(), "{}", installed.out);
}

/// P5-R15: a checksum line with another sum stops the recipe before anything is unpacked.
#[test]
fn a_checksum_that_differs_installs_nothing() {
    let machine = Machine::new();
    let fake = machine.installer(Fault::BadSum);
    let mut helper = machine.helper();

    let installed = helper.install("gh", fake.url());

    installs_nothing(&machine, &installed, "differs from the release's");
}

/// P5-R15: no checksums file, or no line for the archive, stops the recipe.
#[test]
fn a_missing_checksums_file_or_line_installs_nothing() {
    for (fault, reason) in [
        (Fault::NoSums, "the release has no checksums file"),
        (Fault::NoLine, "the checksums file has no line for"),
    ] {
        let machine = Machine::new();
        let fake = machine.installer(fault);
        let mut helper = machine.helper();

        let installed = helper.install("gh", fake.url());

        installs_nothing(&machine, &installed, reason);
    }
}

/// P5-R15: a line that only holds the archive's name inside another file's name
/// (`<archive>.sbom.json`), with the archive's true sum, is no line for the archive.
#[test]
fn a_checksum_line_that_only_contains_the_archive_name_does_not_match() {
    let machine = Machine::new();
    let fake = machine.installer(Fault::LookalikeLine);
    let mut helper = machine.helper();

    let installed = helper.install("gh", fake.url());

    installs_nothing(&machine, &installed, "the checksums file has no line for");
}

/// The `mktemp -d` folders (`tmp.*`) in `dir`.
fn temp_folders_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("tmp."))
        .collect()
}

/// The command lines of every process whose command line holds `marker`.
fn processes_with(marker: &str) -> Vec<String> {
    let out = Command::new("ps")
        .args(["-A", "-o", "command="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.contains(marker) && !line.contains("ps -A"))
        .map(str::to_owned)
        .collect()
}

/// Review Focus 3, D6: `cancel` of an install whose download hangs (a server that never
/// answers) ends the call, and the installer's whole group (the recipe's `sh` and its `curl`)
/// is gone.
#[test]
fn cancel_kills_the_installer_group() {
    let machine = Machine::new();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    let mut helper = machine.helper();

    let mut cancelled = false;
    let installed = helper.install_with("i1", "claude", &base, |helper, out| {
        if !cancelled && out.contains("Downloading the Claude Code installer") {
            // The download hangs on the silent server: its `curl` runs now.
            let deadline = Instant::now() + INSTALL_WAIT;
            while processes_with(&base).is_empty() {
                assert!(Instant::now() < deadline, "curl never started");
                thread::sleep(Duration::from_millis(50));
            }
            helper.send(&json!({"type": "cancel", "id": "i1"}));
            cancelled = true;
        }
    });

    assert!(cancelled, "{}", installed.out);
    assert_eq!(installed.exit["type"], "exit", "{}", installed.exit);
    assert_ne!(installed.exit["code"], 0, "{}", installed.exit);
    assert!(
        processes_with(&base).is_empty(),
        "{:?}",
        processes_with(&base)
    );
    assert!(!machine.path("home/.local").exists());
    assert!(
        machine.temp_folders().is_empty(),
        "review I1: {:?}",
        machine.temp_folders()
    );
}

/// Review M3: an installer that ends 0 with a `claude` that does not run (C4's "success" with
/// nothing usable, or a reinstall that left an old file) is no install.
#[test]
fn a_claude_that_does_not_run_after_its_install_fails_the_install() {
    let machine = Machine::new();
    script(
        &machine.path("claude-target"),
        "#!/bin/sh
exit 3
",
    );
    let fake = machine.installer(Fault::None);
    let mut helper = machine.helper();

    let installed = helper.install("claude", fake.url());

    assert_eq!(installed.exit["type"], "exit", "{}", installed.exit);
    assert_ne!(installed.exit["code"], 0, "{}", installed.out);
    assert!(
        installed.out.contains("~/.local/bin/claude does not run"),
        "{}",
        installed.out
    );
}

/// The site's engine with the fake installer as its install base, and its local machine set
/// with no `claude` path (so the probe looks on `PATH` and in `~/.local/bin`) and `agents`.
fn engine_with_installer(
    site: &common::Site,
    fake: &FakeInstaller,
    agents: bool,
) -> (common::Engine, testkit::github::FakeGithub, Value) {
    engine_with_base(site, fake.url(), agents)
}

/// As [`engine_with_installer`], with the install base `base`.
fn engine_with_base(
    site: &common::Site,
    base: &str,
    agents: bool,
) -> (common::Engine, testkit::github::FakeGithub, Value) {
    let github = common::fake();
    let mut engine = common::Engine::spawn_with(site, &github, &["--install-base", base]);
    let hello = engine.hello();
    let name = hello["hosts"][0]["name"].clone();
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": [{
        "name": name, "kind": {"type": "local"},
        "settings": {"ghPath": site.path("bin/gh"), "cloneRoots": [site.path("code")],
                     "agents": agents}}]}));
    assert_eq!(engine.reply_to("hosts")["ok"], true);
    // The state, not the next frame: a snapshot may go out before the reply it follows.
    engine.current_once(|frame| frame["hosts"][0]["state"]["type"] == "ok");
    (engine, github, name)
}

fn site_installer(site: &common::Site, fault: Fault) -> FakeInstaller {
    script(
        &site.path("claude-target"),
        "#!/bin/sh\necho '2.1.332 (Claude Code)'\n",
    );
    fs::write(site.path("gh-file"), FAKE_GH).unwrap();
    FakeInstaller::start(&SiteSpec {
        root: site.path("installer"),
        claude: site.path("claude-target"),
        gh: site.path("gh-file"),
        fault,
    })
    .unwrap()
}

/// D6, C4: `tool.install` answers `ok` with the action `running` in the snapshot, and an
/// install that ends `done` probes the machine again, which finds the new `claude` in
/// `~/.local/bin` although `PATH` lacks it. A second press while it runs is `invalid`.
#[test]
fn a_done_install_probes_the_machine_again() {
    let site = common::Site::new();
    let fake = site_installer(&site, Fault::None);
    let (mut engine, _github, host) = engine_with_installer(&site, &fake, true);
    let installed = site.path("home/.local/bin/claude");

    engine.send(&json!({"type": "tool.install", "req": "i", "host": host, "tool": "claude"}));
    engine.send(&json!({"type": "tool.install", "req": "i2", "host": host, "tool": "claude"}));

    assert_eq!(engine.reply_to("i")["ok"], true);
    let second = engine.reply_to("i2");
    // The first may have ended already on a fast machine: then the second is a new install.
    if second["ok"] == false {
        assert_eq!(second["error"]["code"], "invalid", "{second}");
    }
    let done = engine.current_once(|frame| {
        let row = &frame["hosts"][0];
        row["actions"][0]["state"]["kind"] == "done"
            && row["probe"]["claude"]["path"] == json!(installed)
    });
    let action = &done["hosts"][0]["actions"][0];
    assert_eq!(action["tool"], "claude");
    assert_eq!(action["kind"], "install");
    assert!(installed.is_file());
}

/// Review Focus 1: a machine that is not ticked gets no install, and the fake installer
/// was never asked for anything.
#[test]
fn an_install_on_an_unticked_machine_is_refused_and_downloads_nothing() {
    let site = common::Site::new();
    let fake = site_installer(&site, Fault::None);
    let (mut engine, _github, host) = engine_with_installer(&site, &fake, false);

    engine.send(&json!({"type": "tool.install", "req": "i", "host": host, "tool": "gh"}));

    let reply = engine.reply_to("i");
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert!(fake.requests().is_empty(), "{:?}", fake.requests());
    assert!(!Path::new(&site.path("home/.local/bin/gh")).exists());
}

/// The state of the machine's `claude` action in `frame`, when it has one.
fn claude_action(frame: &Value) -> &Value {
    &frame["hosts"][0]["actions"][0]
}

/// The site's engine, its install base a server that never answers, with an install of
/// `claude` running (its `curl` waits on that server), and the address that `curl` names.
fn hanging_install(
    site: &common::Site,
    silent: &TcpListener,
) -> (common::Engine, testkit::github::FakeGithub, Value, String) {
    let base = format!("http://{}", silent.local_addr().unwrap());
    let (mut engine, github, host) = engine_with_base(site, &base, true);
    engine.send(&json!({"type": "tool.install", "req": "i", "host": host, "tool": "claude"}));
    assert_eq!(engine.reply_to("i")["ok"], true);
    // The recipe's `curl` names the script's address; the engine's own command line names
    // only the base.
    let download = format!("{base}/install.sh");
    let deadline = Instant::now() + INSTALL_WAIT;
    while processes_with(&download).is_empty() {
        assert!(Instant::now() < deadline, "curl never started");
        thread::sleep(Duration::from_millis(50));
    }
    (engine, github, host, download)
}

/// The engine `engine`'s local helper (its child `<engine> host`), stopped (`SIGSTOP`) until
/// the guard drops: a call it runs can neither end nor report its `exit` meanwhile.
struct FrozenHelper(u32);

impl FrozenHelper {
    fn of(engine: &common::Engine) -> Self {
        let parent = engine.child.as_ref().expect("a spawned engine").id();
        let out = Command::new("ps")
            .args(["-A", "-o", "pid=,ppid=,args="])
            .output()
            .unwrap();
        let helpers: Vec<u32> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                let child = words.next()?.parse().ok()?;
                let parent_of: u32 = words.next()?.parse().ok()?;
                let args: Vec<&str> = words.collect();
                (parent_of == parent && args.get(1).is_some_and(|arg| *arg == "host"))
                    .then_some(child)
            })
            .collect();
        let [helper] = helpers[..] else {
            panic!("one local helper of engine {parent}: {helpers:?}");
        };
        signal(helper, "-STOP");
        Self(helper)
    }
}

impl Drop for FrozenHelper {
    fn drop(&mut self) {
        signal(self.0, "-CONT");
    }
}

fn signal(pid: u32, signal: &str) {
    let status = Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "kill {signal} {pid}");
}

/// Review M4, M5: `tool.cancel` stops a running install: the action reads `failed`,
/// `cancelled`, once its installer's group is gone, and an install of the same tool pressed
/// while the cancelled one still ends is refused (two never write `~/.local/bin` at once).
/// The helper is held stopped across both requests, so the cancelled install cannot end
/// before the second press reaches the engine, however slow the machine (issue #71).
#[test]
fn tool_cancel_stops_the_install_and_a_new_one_waits_for_its_end() {
    let site = common::Site::new();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let (mut engine, _github, host, base) = hanging_install(&site, &silent);

    let frozen = FrozenHelper::of(&engine);
    engine.send(&json!({"type": "tool.cancel", "req": "c", "host": host, "tool": "claude"}));
    engine.send(&json!({"type": "tool.install", "req": "again", "host": host, "tool": "claude"}));

    assert_eq!(engine.reply_to("c")["ok"], true);
    let again = engine.reply_to("again");
    drop(frozen);
    assert_eq!(again["ok"], false, "{again}");
    assert_eq!(again["error"]["code"], "invalid", "{again}");
    // The state, not the next frame: a fast end's snapshot may go out before the replies.
    let cancelled = engine.current_once(|frame| claude_action(frame)["state"]["kind"] == "failed");
    assert_eq!(
        claude_action(&cancelled)["state"]["reason"],
        "cancelled",
        "{cancelled}"
    );
    assert!(
        processes_with(&base).is_empty(),
        "{:?}",
        processes_with(&base)
    );
    engine.send(&json!({"type": "tool.cancel", "req": "c2", "host": host, "tool": "claude"}));
    assert_eq!(engine.reply_to("c2")["error"]["code"], "not_found");
}

/// Review M4, Review Focus 1: unticking a machine while an install runs there stops it.
#[test]
fn an_untick_stops_a_running_install() {
    let site = common::Site::new();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let (mut engine, _github, host, base) = hanging_install(&site, &silent);

    engine.send(&json!({"type": "hosts.set", "req": "untick", "hosts": [{
        "name": host, "kind": {"type": "local"},
        "settings": {"ghPath": site.path("bin/gh"), "cloneRoots": [site.path("code")],
                     "agents": false}}]}));

    assert_eq!(engine.reply_to("untick")["ok"], true);
    // The state, not the next frame: a fast end's snapshot may go out before the reply.
    let stopped = engine.current_once(|frame| claude_action(frame)["state"]["kind"] == "failed");
    assert_eq!(
        claude_action(&stopped)["state"]["reason"],
        "stopped: agents may not run on this machine",
        "{stopped}"
    );
    assert!(
        processes_with(&base).is_empty(),
        "{:?}",
        processes_with(&base)
    );
}
