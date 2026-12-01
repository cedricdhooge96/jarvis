//! The controller's host layer: `HostClient` over the helper protocol, and `Hosts`, which
//! keeps each host connected and knows which host holds which clone.
//!
//! The real helper runs behind a wrapper script that pins `PATH` (stub `claude` and `gh`,
//! then `/usr/bin` and `/bin`) and `HOME`, and writes its pid to a file before it `exec`s
//! the binary, so a test can `kill -9` it. Fakes that break the protocol on purpose are
//! `#!/bin/sh` scripts. Every wait is bounded by [`WAIT`]. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, HostState, RepoName, TestStep, TestStepName,
    Timestamp, test_passed,
};
use jarvis_engine::helper::clones::{CloneRoot, CloneScan};
use jarvis_engine::host::protocol::{Exec, HELPER_PROTOCOL, PendingCall, Stream};
use jarvis_engine::host::{
    ExecEvent, HelpersDir, HostClient, HostError, HostEvent, Hosts, HostsOptions, Installed,
    Launcher, Target, ssh,
};
use jarvis_engine::store::{Clock, FixedClock};
use tempfile::TempDir;
use testkit::proc::script;
use testkit::ssh::stub_ssh;
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(10);

/// A helper of another build at the fixed path.
const OLD_HELPER: &str = "#!/bin/sh\necho jarvis-engine 0.0.0\n";

/// What follows the magic of a file the helpers folder takes for a build, which no machine runs.
const NOT_A_BUILD: &[u8] = b" not a build";

const CLAUDE: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "2.1.0 (Claude Code)" ;;
  auth) echo '{"loggedIn":true}' ;;
  *) exit 64 ;;
esac
"#;

const GH: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "gh version 2.98.0 (2026-08-20)" ;;
  *) exit 1 ;;
esac
"#;

/// A temp machine: stub tools, a home folder, clone roots, and the wrapper around the real
/// helper.
struct Site {
    dir: TempDir,
}

impl Site {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self { dir };
        let bin = site.path("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(site.path("home")).unwrap();
        fs::create_dir_all(site.path("config")).unwrap();
        script(&bin.join("claude"), CLAUDE);
        script(&bin.join("gh"), GH);
        // Reads `login-profile` when a test wrote one, and no profile of this machine's: an
        // `/etc/profile` would reset the pinned `PATH`. Every helper's `SHELL`, the local one's
        // too: its probe looks on the interactive shell's `PATH` (issue #24).
        script(
            &site.path("login-shell"),
            &format!(
                "#!/bin/sh\nif [ -f '{profile}' ]; then . '{profile}'; fi\nexec /bin/sh -c \"$2\"\n",
                profile = site.path("login-profile").display(),
            ),
        );
        let wrapper = format!(
            "#!/bin/sh\necho $$ > '{pid}'\nPATH='{bin}:/usr/bin:/bin' SHELL='{shell}' HOME='{home}' CLAUDE_CONFIG_DIR='{config}' XDG_STATE_HOME='{state}' exec '{engine}' \"$@\"\n",
            pid = site.path("helper.pid").display(),
            bin = bin.display(),
            shell = site.path("login-shell").display(),
            home = site.path("home").display(),
            config = site.path("config").display(),
            state = site.path("state").display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        );
        script(&site.path("helper"), &wrapper);
        site
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    /// A clone of `owner/name` at `<root>/<name>`; returns the clone's folder.
    fn clone_of(&self, root: &str, repo: &str) -> PathBuf {
        let (_, name) = repo.split_once('/').unwrap();
        let clone = self.path(root).join(name);
        fs::create_dir_all(clone.join(".git")).unwrap();
        fs::write(
            clone.join(".git").join("config"),
            format!("[remote \"origin\"]\n\turl = git@github.com:{repo}.git\n"),
        )
        .unwrap();
        clone
    }

    /// A `local` host named `name` with the stub tools and `roots` under the site.
    fn host(&self, name: &str, roots: &[&str]) -> HostConfig {
        HostConfig {
            name: HostName::new(name).unwrap(),
            kind: HostKind::Local,
            settings: HostSettings {
                claude_path: Some(self.path("bin/claude")),
                gh_path: Some(self.path("bin/gh")),
                clone_roots: roots.iter().map(|root| self.path(root)).collect(),
                qa_address: None,
                ..HostSettings::default()
            },
        }
    }

    /// Options that run the wrapped helper and retry after `retry`.
    fn options(&self, retry: fn(u32) -> Duration) -> HostsOptions {
        HostsOptions {
            local_helper: Some(self.path("helper")),
            retry,
            ..HostsOptions::default()
        }
    }

    /// The stub `ssh`, with `banner` as what the hosts' shell startup files print, if any: a
    /// script that sets the stub's environment and `exec`s it. Each host's home is under the site.
    /// `PATH` and the rest are pinned here, as an installed helper is the real binary with no
    /// wrapper around it, and only the stub tools may be found.
    fn stub_ssh(&self, banner: Option<&str>) -> PathBuf {
        let banner = banner.map_or_else(String::new, |text| format!("STUB_SSH_BANNER='{text}' "));
        let path = self.path("ssh");
        script(
            &path,
            &format!(
                "#!/bin/sh\n{banner}PATH='{bin}:/usr/bin:/bin' SHELL='{shell}' CLAUDE_CONFIG_DIR='{config}' XDG_STATE_HOME='{state}' STUB_SSH_HOME='{homes}' exec '{stub}' \"$@\"\n",
                bin = self.path("bin").display(),
                shell = self.path("login-shell").display(),
                config = self.path("config").display(),
                state = self.path("state").display(),
                homes = self.path("ssh-homes").display(),
                stub = stub_ssh().unwrap().display(),
            ),
        );
        path
    }

    /// The home behind `alias`, made.
    fn ssh_home(&self, alias: &str) -> PathBuf {
        let home = self.path("ssh-homes").join(alias);
        fs::create_dir_all(&home).unwrap();
        home
    }

    /// The helper at the fixed path behind `alias`.
    fn ssh_helper(&self, alias: &str) -> PathBuf {
        self.ssh_home(alias)
            .join(".local/share/jarvis-app/bin/jarvis-engine")
    }

    /// The install's copies left in the helper's folder behind `alias`.
    fn install_copies(&self, alias: &str) -> Vec<String> {
        fs::read_dir(self.ssh_helper(alias).parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("jarvis-engine.new"))
            .collect()
    }

    /// `body` as the helper at the fixed path behind `alias`.
    fn plant_ssh_helper(&self, alias: &str, body: &str) {
        let helper = self.ssh_helper(alias);
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        script(&helper, body);
    }

    /// The stub `ssh` of a host behind `alias` whose helper at the fixed path is the wrapper around
    /// the real helper.
    fn ssh(&self, alias: &str, banner: Option<&str>) -> PathBuf {
        self.plant_ssh_helper(alias, &fs::read_to_string(self.path("helper")).unwrap());
        self.stub_ssh(banner)
    }

    /// A folder of helper builds whose build for this machine is `build`.
    fn helpers_of(&self, build: impl FnOnce(&Path)) -> HelpersDir {
        let path = self.path("helpers");
        let folder = path.join(this_machine().triple());
        fs::create_dir_all(&folder).unwrap();
        build(&folder.join("jarvis-engine"));
        HelpersDir { path }
    }

    /// A folder of helper builds whose build for this machine passes as one, by this machine's own
    /// magic, and does not run.
    fn helpers_of_a_build_that_does_not_run(&self) -> HelpersDir {
        let magic: &[u8] = match this_machine() {
            Target::LinuxX64 | Target::LinuxArm64 => b"\x7fELF",
            Target::MacX64 | Target::MacArm64 => &[0xCF, 0xFA, 0xED, 0xFE],
        };
        let helpers =
            self.helpers_of(|build| fs::write(build, [magic, NOT_A_BUILD].concat()).unwrap());
        assert!(
            helpers.build_of(this_machine()).is_some(),
            "a build by its magic"
        );
        helpers
    }

    /// A folder of helper builds whose build for this machine is this engine: a link, as it is
    /// large and the host's copy is the upload's.
    fn helpers(&self) -> HelpersDir {
        self.helpers_of(|build| {
            std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_jarvis-engine"), build).unwrap();
        })
    }

    /// As [`Site::options`], with the stub `ssh` of a host behind `alias`.
    fn ssh_options(&self, alias: &str, retry: fn(u32) -> Duration) -> HostsOptions {
        HostsOptions {
            ssh_program: self.ssh(alias, None),
            ..self.options(retry)
        }
    }

    /// A launcher for a fake helper: `body` is the script after its `#!/bin/sh` line.
    fn fake(&self, body: &str) -> Launcher {
        let path = self.path("fake");
        script(&path, &format!("#!/bin/sh\n{body}"));
        Launcher::local_at(path)
    }
}

/// This machine, as an `ssh` host behind the stub reads it.
fn this_machine() -> Target {
    let uname = std::process::Command::new("uname")
        .arg("-sm")
        .output()
        .unwrap()
        .stdout;
    Target::of_uname(std::str::from_utf8(&uname).unwrap()).unwrap()
}

/// The sh that sets `$id` to the `id` of the request in `$line`.
const ID_OF_LINE: &str = r#"id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')"#;

/// A fake helper's `hello` answer with `protocol` and `version`, after reading the request.
fn hello(protocol: u32, version: &str) -> String {
    format!(
        "read -r line\n{ID_OF_LINE}\nprintf '{{\"type\":\"hello\",\"id\":\"%s\",\"protocol\":{protocol},\"version\":\"{version}\",\"os\":\"linux\",\"arch\":\"x86_64\"}}\\n' \"$id\"\n"
    )
}

/// A fake that answers `hello` as this build does.
fn current_hello() -> String {
    hello(HELPER_PROTOCOL, env!("CARGO_PKG_VERSION"))
}

async fn next_event(events: &mut mpsc::Receiver<HostEvent>) -> HostEvent {
    tokio::time::timeout(WAIT, events.recv())
        .await
        .expect("a host event in time")
        .expect("the hosts are still running")
}

/// The next state change of any host, skipping the other events.
async fn next_state(events: &mut mpsc::Receiver<HostEvent>) -> (HostName, HostState) {
    loop {
        if let HostEvent::StateChanged(name, state) = next_event(events).await {
            return (name, state);
        }
    }
}

/// Waits until every host in `names` has sent a `Scanned` event.
async fn wait_scanned(events: &mut mpsc::Receiver<HostEvent>, names: &[&HostName]) {
    let mut left: Vec<&HostName> = names.to_vec();
    while !left.is_empty() {
        if let HostEvent::Scanned(name, _) = next_event(events).await {
            left.retain(|other| **other != name);
        }
    }
}

fn exec(argv: &[&str], cwd: &Path) -> Exec {
    Exec {
        argv: argv.iter().map(|&arg| arg.to_owned()).collect(),
        cwd: cwd.to_path_buf(),
        env: BTreeMap::new(),
        env_remove: Vec::new(),
        stdin: None,
        timeout_ms: 10_000,
        detached: false,
    }
}

#[tokio::test]
async fn connect_reports_out_of_date_on_a_helper_protocol_mismatch() {
    let site = Site::new();
    let launcher = site.fake(&format!("{}cat > /dev/null\n", hello(99, "9.9.9")));
    let error = HostClient::connect(&launcher).await.unwrap_err();
    let HostError::OutOfDate { helper } = &error else {
        panic!("not out of date: {error:?}");
    };
    assert!(helper.contains("9.9.9"), "{helper}");
    assert!(helper.contains("protocol 99"), "{helper}");
}

#[tokio::test]
async fn connect_reports_out_of_date_on_another_build_of_the_same_protocol() {
    let site = Site::new();
    let launcher = site.fake(&format!(
        "{}cat > /dev/null\n",
        hello(HELPER_PROTOCOL, "0.0.1")
    ));
    let error = HostClient::connect(&launcher).await.unwrap_err();
    assert!(
        matches!(&error, HostError::OutOfDate { helper } if helper == "0.0.1"),
        "{error:?}"
    );
}

#[tokio::test]
async fn replies_are_routed_by_id_and_an_error_without_an_id_ends_no_call() {
    let site = Site::new();
    // Two requests read, then answered in the other order, after an id-less error.
    let body = format!(
        r#"{hello}for n in 1 2; do
  read -r line
  {ID_OF_LINE}
  case "$line" in
    *'"type":"probe"'*) probe=$id ;;
    *) auth=$id ;;
  esac
done
printf '{{"type":"error","id":null,"code":"protocol","message":"id is already in flight"}}\n'
printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":true}},"gh":{{"loggedIn":false,"login":null}}}}\n' "$auth"
printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":"/home/acme"}}\n' "$probe"
cat > /dev/null
"#,
        hello = current_hello()
    );
    let client = HostClient::connect(&site.fake(&body)).await.unwrap();
    let overrides = jarvis_engine::helper::probe::ToolOverrides::default();
    let (probe, auth) = tokio::time::timeout(WAIT, async {
        tokio::join!(client.probe(&overrides), client.auth())
    })
    .await
    .unwrap();
    assert_eq!(probe.unwrap().home, Some(PathBuf::from("/home/acme")));
    assert!(auth.unwrap().claude.logged_in);
}

#[tokio::test]
async fn a_helper_exit_fails_every_pending_call_with_gone() {
    let site = Site::new();
    let body = format!("{}read -r line\nexit 0\n", current_hello());
    let client = HostClient::connect(&site.fake(&body)).await.unwrap();
    let mut stream = client.exec(exec(&["git", "--version"], Path::new("/")));
    let auth = tokio::time::timeout(WAIT, client.auth()).await.unwrap();
    assert!(matches!(auth, Err(HostError::Gone { .. })), "{auth:?}");
    let ended = tokio::time::timeout(WAIT, stream.next()).await.unwrap();
    assert!(
        matches!(ended, Some(Err(HostError::Gone { .. }))),
        "{ended:?}"
    );
    assert!(stream.next().await.is_none());
    tokio::time::timeout(WAIT, client.closed()).await.unwrap();
    // A call after the exit fails at once.
    assert!(matches!(client.token().await, Err(HostError::Gone { .. })));
}

/// Review Focus 1: a shell startup file that prints is not the helper's frames.
#[tokio::test]
async fn the_client_skips_lines_that_are_no_frames_before_hello() {
    let site = Site::new();
    let body = format!(
        "echo 'Welcome to acme-box'\necho '{{\"motd\":1}}'\nprintf '\\377\\n'\n{}cat > /dev/null\n",
        current_hello()
    );
    let client = tokio::time::timeout(WAIT, HostClient::connect(&site.fake(&body)))
        .await
        .unwrap();
    assert!(client.is_ok(), "{client:?}");
}

#[tokio::test]
async fn an_ssh_launcher_reaches_the_helper_behind_the_alias() {
    let site = Site::new();
    let program = site.ssh("acme-box", None);
    let client = HostClient::connect(&Launcher::ssh(&program, "acme-box"))
        .await
        .unwrap();
    let probe = client
        .probe(&jarvis_engine::helper::probe::ToolOverrides::default())
        .await
        .unwrap();
    assert_eq!(probe.home, Some(site.path("home")));
}

#[tokio::test]
async fn a_banner_before_hello_does_not_stop_an_ssh_connect() {
    let site = Site::new();
    let program = site.ssh("acme-box", Some("Welcome to acme-box"));
    let client = HostClient::connect(&Launcher::ssh(&program, "acme-box")).await;
    assert!(client.is_ok(), "{client:?}");
}

/// Review Focus 3: ssh's own failure, and the code and the last line of what it wrote.
#[tokio::test]
async fn gone_carries_the_exit_code_and_the_stderr_tail() {
    let site = Site::new();
    let program = site.ssh("down", None);
    let error = HostClient::connect(&Launcher::ssh(&program, "down"))
        .await
        .unwrap_err();
    let HostError::Gone { code, stderr_tail } = &error else {
        panic!("not gone: {error:?}");
    };
    assert_eq!(*code, Some(255));
    assert_eq!(
        stderr_tail.as_deref(),
        Some("ssh: connect to host down port 22: Connection refused\n")
    );
    assert_eq!(
        error.to_string(),
        "ssh: connect to host down port 22: Connection refused"
    );
}

#[tokio::test]
async fn gone_without_stderr_says_the_helper_exited() {
    let site = Site::new();
    let error = HostClient::connect(&site.fake("exit 3\n"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            &error,
            HostError::Gone {
                code: Some(3),
                stderr_tail: None
            }
        ),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "the helper exited");
}

/// Spec §4.6: only ssh's own failure, exit 255, makes the tail the reason.
#[tokio::test]
async fn a_helper_that_exits_1_after_a_warning_and_a_log_line_says_the_helper_exited() {
    let site = Site::new();
    let body = "echo \"Warning: Permanently added 'acme-box' (ED25519) to the list of known hosts.\" >&2\necho 'a log line of the helper' >&2\nexit 1\n";
    let error = HostClient::connect(&site.fake(body)).await.unwrap_err();
    let HostError::Gone { code, stderr_tail } = &error else {
        panic!("not gone: {error:?}");
    };
    assert_eq!(*code, Some(1), "the code is kept");
    assert!(
        stderr_tail
            .as_deref()
            .is_some_and(|tail| tail.contains("a log line")),
        "the tail is kept: {stderr_tail:?}"
    );
    assert_eq!(error.to_string(), "the helper exited");
}

#[tokio::test]
async fn exit_255_with_a_warning_then_a_refusal_says_the_refusal() {
    let site = Site::new();
    let body = "echo 'ssh: connect to host acme-box port 22: Connection refused' >&2\necho \"Warning: Permanently added 'acme-box' (ED25519) to the list of known hosts.\" >&2\nexit 255\n";
    let first = HostClient::connect(&site.fake(body)).await.unwrap_err();
    assert_eq!(
        first.to_string(),
        "ssh: connect to host acme-box port 22: Connection refused",
        "a warning after it is skipped"
    );
    let body = "echo \"Warning: Permanently added 'acme-box' (ED25519) to the list of known hosts.\" >&2\necho 'ssh: connect to host acme-box port 22: Connection refused' >&2\nexit 255\n";
    let second = HostClient::connect(&site.fake(body)).await.unwrap_err();
    assert_eq!(
        second.to_string(),
        "ssh: connect to host acme-box port 22: Connection refused"
    );
}

/// A call after the end, and a pending one, say the same as the end itself.
#[tokio::test]
async fn every_call_of_a_lost_helper_carries_its_last_line() {
    let site = Site::new();
    let body = format!(
        "{}read -r line\necho 'Connection to acme-box closed by remote host.' >&2\nexit 255\n",
        current_hello()
    );
    let client = HostClient::connect(&site.fake(&body)).await.unwrap();
    for _ in 0..2 {
        let error = tokio::time::timeout(WAIT, client.auth())
            .await
            .unwrap()
            .unwrap_err();
        assert!(
            matches!(
                &error,
                HostError::Gone {
                    code: Some(255),
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "Connection to acme-box closed by remote host."
        );
    }
}

/// An ssh connection master (`ControlPersist`) keeps ssh's stderr open after ssh exits, and a
/// helper can close its stdout and go on: neither holds the end of the client.
#[tokio::test]
async fn a_helper_that_never_ends_its_stderr_or_exit_is_still_gone_in_time() {
    let site = Site::new();
    for (body, code) in [
        (
            "echo 'kept open' >&2\nsleep 5 > /dev/null &\nexit 7\n",
            Some(7),
        ),
        ("echo 'kept open' >&2\nexec > /dev/null\nsleep 5\n", None),
    ] {
        let started = tokio::time::Instant::now();
        let error = tokio::time::timeout(WAIT, HostClient::connect(&site.fake(body)))
            .await
            .unwrap()
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5), "{body}");
        assert!(
            matches!(&error, HostError::Gone { code: found, .. } if *found == code),
            "{body}: {error:?}"
        );
        assert!(
            matches!(&error, HostError::Gone { stderr_tail: Some(tail), .. } if tail == "kept open\n"),
            "{body}: {error:?}"
        );
    }
}

#[tokio::test]
async fn dropping_an_exec_stream_before_its_exit_cancels_the_call() {
    let site = Site::new();
    let log = site.path("requests.log");
    let body = format!(
        "{}while read -r line; do printf '%s\\n' \"$line\" >> '{}'; done\n",
        current_hello(),
        log.display()
    );
    let client = HostClient::connect(&site.fake(&body)).await.unwrap();
    let stream = client.exec(exec(&["git", "status"], Path::new("/")));
    drop(stream);
    let cancelled = tokio::time::timeout(WAIT, async {
        loop {
            let text = fs::read_to_string(&log).unwrap_or_default();
            let lines: Vec<String> = text.lines().map(str::to_owned).collect();
            if lines.len() >= 2 {
                return lines;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let exec: serde_json::Value = serde_json::from_str(&cancelled[0]).unwrap();
    let cancel: serde_json::Value = serde_json::from_str(&cancelled[1]).unwrap();
    assert_eq!(exec["type"], "exec");
    assert_eq!(cancel["type"], "cancel");
    assert_eq!(cancel["id"], exec["id"]);
}

#[tokio::test]
async fn a_killed_helper_makes_the_host_unreachable_then_reconnects() {
    let site = Site::new();
    let clone = site.clone_of("repos", "acme/acme-demo");
    let config = site.host("acme-build", &["repos"]);
    let name = config.name.clone();
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![config],
        tx,
        site.options(|_| Duration::from_millis(100)),
    );

    assert_eq!(
        next_state(&mut events).await,
        (name.clone(), HostState::Connecting)
    );
    assert_eq!(next_state(&mut events).await, (name.clone(), HostState::Ok));

    let pid = fs::read_to_string(site.path("helper.pid")).unwrap();
    let killed = std::process::Command::new("kill")
        .args(["-9", pid.trim()])
        .status()
        .unwrap();
    assert!(killed.success());

    let (down, state) = next_state(&mut events).await;
    assert_eq!(down, name);
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. } if reason == "the helper exited"),
        "{state:?}"
    );
    assert_eq!(next_state(&mut events).await, (name.clone(), HostState::Ok));
    let again = fs::read_to_string(site.path("helper.pid")).unwrap();
    assert_ne!(again, pid, "a new helper");

    let client = hosts.client(&name).expect("a connected host");
    let mut stream = client.exec(exec(&["git", "--version"], &clone));
    let mut stdout = Vec::new();
    let exit = tokio::time::timeout(WAIT, async {
        loop {
            match stream.next().await.expect("an exit").unwrap() {
                ExecEvent::Out {
                    stream: Stream::Stdout,
                    bytes,
                } => stdout.extend(bytes),
                ExecEvent::Out { .. } => {}
                exit @ ExecEvent::Exit { .. } => return exit,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        exit,
        ExecEvent::Exit {
            code: Some(0),
            signal: None,
            timed_out: false
        }
    );
    assert!(String::from_utf8_lossy(&stdout).starts_with("git version"));
}

#[tokio::test]
async fn the_first_host_in_order_wins_a_repository_both_hold() {
    let site = Site::new();
    let first_clone = site.clone_of("first", "acme/acme-demo");
    let second_clone = site.clone_of("second", "acme/acme-demo");
    let only_second = site.clone_of("second", "globex/globex-api");
    let first = site.host("first", &["first"]);
    let second = site.host("second", &["second"]);
    let demo = RepoName::new("acme/acme-demo").unwrap();
    let api = RepoName::new("globex/globex-api").unwrap();

    for (order, winner) in [
        (vec![first.clone(), second.clone()], (&first, &first_clone)),
        (
            vec![second.clone(), first.clone()],
            (&second, &second_clone),
        ),
    ] {
        let (tx, mut events) = mpsc::channel(64);
        let hosts = Hosts::with_options(order, tx, site.options(|_| WAIT));
        wait_scanned(&mut events, &[&first.name, &second.name]).await;
        assert_eq!(
            hosts.clone_of(&demo),
            Some((winner.0.name.clone(), winner.1.clone()))
        );
        assert_eq!(
            hosts.clone_of(&api),
            Some((second.name.clone(), only_second.clone()))
        );
        assert_eq!(hosts.clone_of(&RepoName::new("acme/none").unwrap()), None);
    }
}

#[tokio::test]
async fn every_clone_is_scanned_even_one_an_earlier_host_holds() {
    let site = Site::new();
    site.clone_of("first", "acme/acme-demo");
    let second_clone = site.clone_of("second", "acme/acme-demo");
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![
            site.host("first", &["first"]),
            site.host("second", &["second"]),
        ],
        tx,
        site.options(|_| WAIT),
    );
    let second = HostName::new("second").unwrap();
    let clones = loop {
        if let HostEvent::Scanned(name, scan) = next_event(&mut events).await
            && name == second
        {
            break scan.clones;
        }
    };
    assert_eq!(clones.len(), 1);
    assert_eq!(clones[0].path, second_clone);
}

/// An `ssh` host behind `alias`, with no settings.
fn ssh_host(name: &str, alias: &str) -> HostConfig {
    HostConfig {
        name: HostName::new(name).unwrap(),
        kind: HostKind::Ssh {
            alias: alias.to_owned(),
        },
        settings: HostSettings::default(),
    }
}

/// Spec §4.2: the launcher's `--login-env` reaches the helper behind the alias, and a profile that
/// prints changes nothing.
#[tokio::test]
async fn an_ssh_host_probes_the_folder_its_login_profile_adds() {
    let site = Site::new();
    fs::write(
        site.path("login-profile"),
        "echo welcome\nPATH=\"/opt/only-the-profile/bin:$PATH\"; export PATH\n",
    )
    .unwrap();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        site.ssh_options("acme-box", |_| WAIT),
    );
    loop {
        if let HostEvent::Probed(_, probe) = next_event(&mut events).await {
            assert_eq!(
                probe.path.first(),
                Some(&PathBuf::from("/opt/only-the-profile/bin")),
                "{probe:?}"
            );
            break;
        }
    }
}

/// Spec §4.6, Review Focus 3.
#[tokio::test]
async fn the_host_row_says_why_ssh_failed() {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "down")],
        tx,
        site.ssh_options("down", |_| WAIT),
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    let (_, state) = next_state(&mut events).await;
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. }
            if reason == "ssh: connect to host down port 22: Connection refused"),
        "{state:?}"
    );
}

#[tokio::test]
async fn an_ssh_host_connects_through_the_stub_and_scans_its_clones() {
    let site = Site::new();
    let clone = site.clone_of("repos", "acme/acme-demo");
    let config = HostConfig {
        settings: HostSettings {
            clone_roots: vec![site.path("repos")],
            ..HostSettings::default()
        },
        ..ssh_host("acme-remote", "acme-box")
    };
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![config.clone()],
        tx,
        site.ssh_options("acme-box", |_| WAIT),
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
    assert_eq!(
        hosts.clone_of(&RepoName::new("acme/acme-demo").unwrap()),
        Some((config.name.clone(), clone))
    );
    assert!(hosts.client(&config.name).is_some());
}

/// Spec §4.3: nothing at the fixed path; the build goes up through stdin, and the helper it makes
/// answers.
#[tokio::test]
async fn an_empty_host_gets_its_helper_and_says_hello() {
    let site = Site::new();
    let program = site.stub_ssh(None);
    assert_eq!(
        ssh::ensure_helper(&program, "acme-box", &site.helpers())
            .await
            .unwrap(),
        Installed::Uploaded
    );
    let helper = site.ssh_helper("acme-box");
    assert_eq!(
        fs::metadata(&helper).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(site.install_copies("acme-box"), Vec::<String>::new());
    let client = HostClient::connect(&Launcher::ssh(&program, "acme-box")).await;
    assert!(client.is_ok(), "{client:?}");
}

#[tokio::test]
async fn a_matching_helper_is_not_uploaded_again() {
    let site = Site::new();
    let program = site.ssh("acme-box", None);
    let helper = site.ssh_helper("acme-box");
    let before = fs::metadata(&helper).unwrap();
    assert_eq!(
        ssh::ensure_helper(&program, "acme-box", &site.helpers())
            .await
            .unwrap(),
        Installed::Kept
    );
    let after = fs::metadata(&helper).unwrap();
    assert_eq!(after.modified().unwrap(), before.modified().unwrap());
    assert_eq!(after.ino(), before.ino(), "not replaced");
}

#[tokio::test]
async fn an_old_helper_is_replaced_by_this_build() {
    let site = Site::new();
    site.plant_ssh_helper("acme-box", OLD_HELPER);
    let program = site.stub_ssh(None);
    ssh::ensure_helper(&program, "acme-box", &site.helpers())
        .await
        .unwrap();
    let version = std::process::Command::new(site.ssh_helper("acme-box"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(
        jarvis_engine::host::wsl::version_matches(&String::from_utf8_lossy(&version.stdout)),
        "{version:?}"
    );
}

/// Spec §4.1: an upload cut short still ends the remote `cat` cleanly. The byte count stops it
/// there: the old helper stays, with nothing left beside it.
#[tokio::test]
async fn a_cut_upload_never_replaces_the_helper() {
    let site = Site::new();
    site.plant_ssh_helper("acme-box", OLD_HELPER);
    let stub = site.stub_ssh(None);
    let cut = site.path("cut-ssh");
    script(
        &cut,
        &format!("#!/bin/sh\nhead -c 4 | '{}' \"$@\"\n", stub.display()),
    );
    let helpers = site.helpers_of_a_build_that_does_not_run();
    let error = ssh::ensure_helper(&cut, "acme-box", &helpers)
        .await
        .unwrap_err();
    assert!(
        matches!(&error, HostError::Install(reason)
            if reason.starts_with("could not install the helper: ")),
        "{error:?}"
    );
    assert_eq!(
        fs::read_to_string(site.ssh_helper("acme-box")).unwrap(),
        OLD_HELPER
    );
    assert_eq!(site.install_copies("acme-box"), Vec::<String>::new());
}

/// Spec §4.7: a `host.test` and a supervisor can install on one host at once, each in its own copy.
#[tokio::test]
async fn two_installs_side_by_side_both_land() {
    let site = Site::new();
    let program = site.stub_ssh(None);
    let helpers = site.helpers();
    let (first, second) = tokio::join!(
        ssh::ensure_helper(&program, "acme-box", &helpers),
        ssh::ensure_helper(&program, "acme-box", &helpers),
    );
    assert!(first.is_ok(), "{first:?}");
    assert!(second.is_ok(), "{second:?}");
    assert_eq!(site.install_copies("acme-box"), Vec::<String>::new());
}

/// Review Focus 1: the banner comes before the `uname` reply on every call.
#[tokio::test]
async fn a_banner_does_not_mark_a_good_host_down() {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        HostsOptions {
            ssh_program: site.ssh("acme-box", Some("Welcome to acme-box")),
            ..site.options(|_| WAIT)
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
}

/// A banner over an empty host: the same read decides to install.
#[tokio::test]
async fn a_banner_does_not_stop_an_install() {
    let site = Site::new();
    let program = site.stub_ssh(Some("Welcome to acme-box"));
    ssh::ensure_helper(&program, "acme-box", &site.helpers())
        .await
        .unwrap();
    assert!(site.ssh_helper("acme-box").exists());
}

/// Spec §4.3: the bundle has no build for this machine (a dev build): out of date, as `wsl` has it.
#[tokio::test]
async fn a_missing_build_is_out_of_date() {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        HostsOptions {
            ssh_program: site.stub_ssh(None),
            helpers_dir: site.helpers_of(|build| fs::write(build, "missing").unwrap()),
            ..site.options(|_| WAIT)
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(
        next_state(&mut events).await.1,
        HostState::OutOfDate {
            helper: "not installed".to_owned()
        }
    );
    assert!(!site.ssh_helper("acme-box").exists());
}

#[tokio::test]
async fn a_missing_build_names_the_helper_that_is_there() {
    let site = Site::new();
    site.plant_ssh_helper("acme-box", OLD_HELPER);
    let error = ssh::ensure_helper(&site.stub_ssh(None), "acme-box", &HelpersDir::default())
        .await
        .unwrap_err();
    assert!(
        matches!(&error, HostError::OutOfDate { helper } if helper == "jarvis-engine 0.0.0"),
        "{error:?}"
    );
}

/// A build that lands and still does not answer (wrong CPU, a `noexec` home, a killed darwin
/// binary).
#[tokio::test]
async fn an_installed_build_that_does_not_answer_says_so() {
    let site = Site::new();
    let helpers = site.helpers_of_a_build_that_does_not_run();
    let error = ssh::ensure_helper(&site.stub_ssh(None), "acme-box", &helpers)
        .await
        .unwrap_err();
    assert!(matches!(error, HostError::UploadDidNotAnswer), "{error:?}");
    assert!(site.ssh_helper("acme-box").exists(), "it was installed");
}

/// The stub `ssh` behind a script that logs each call to `<site>/ssh-calls` as `upload` or `look`.
fn counting_ssh(site: &Site) -> PathBuf {
    let path = site.path("counting-ssh");
    script(
        &path,
        &format!(
            "#!/bin/sh\ncase \"$*\" in\n  *'cat > '*) echo upload >> '{log}' ;;\n  *) echo look >> '{log}' ;;\nesac\nexec '{stub}' \"$@\"\n",
            log = site.path("ssh-calls").display(),
            stub = site.stub_ssh(None).display(),
        ),
    );
    path
}

/// How many of `<site>/ssh-calls` are `word`.
fn calls(site: &Site, word: &str) -> usize {
    fs::read_to_string(site.path("ssh-calls"))
        .unwrap_or_default()
        .lines()
        .filter(|line| *line == word)
        .count()
}

/// Waits until `<site>/ssh-calls` holds `count` of `word`.
async fn wait_calls(site: &Site, word: &str, count: usize) {
    tokio::time::timeout(WAIT, async {
        while calls(site, word) < count {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{count} {word} calls in time: {}", calls(site, word)));
}

/// A host that cannot run this build is told once. Each retry only looks, and the row says why,
/// until the user's Rescan or new settings try the upload again.
#[tokio::test]
async fn a_build_that_does_not_run_is_not_uploaded_again_until_a_rescan_or_new_settings() {
    let site = Site::new();
    let config = ssh_host("acme-remote", "acme-box");
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(
        vec![config.clone()],
        tx,
        HostsOptions {
            ssh_program: counting_ssh(&site),
            helpers_dir: site.helpers_of_a_build_that_does_not_run(),
            ..site.options(|_| Duration::from_millis(10))
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    let (_, state) = next_state(&mut events).await;
    assert_eq!(
        state,
        HostState::OutOfDate {
            helper: "this build did not run on this host; Rescan tries it again".to_owned()
        }
    );
    // Several connects past the first: its two looks, then one per retry.
    wait_calls(&site, "look", 5).await;
    assert_eq!(calls(&site, "upload"), 1);

    assert!(hosts.rescan(&config.name));
    wait_calls(&site, "upload", 2).await;
    let looks = calls(&site, "look");
    wait_calls(&site, "look", looks + 3).await;
    assert_eq!(calls(&site, "upload"), 2);

    hosts.set(vec![HostConfig {
        settings: HostSettings {
            clone_roots: vec![site.path("repos")],
            ..HostSettings::default()
        },
        ..config
    }]);
    wait_calls(&site, "upload", 3).await;
}

/// The look goes on while the upload waits: a helper the user put there ends it, with no upload.
#[tokio::test]
async fn a_helper_put_there_by_hand_connects_while_the_upload_waits() {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        HostsOptions {
            ssh_program: counting_ssh(&site),
            helpers_dir: site.helpers_of_a_build_that_does_not_run(),
            ..site.options(|_| Duration::from_millis(10))
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert!(matches!(
        next_state(&mut events).await.1,
        HostState::OutOfDate { .. }
    ));
    site.plant_ssh_helper(
        "acme-box",
        &fs::read_to_string(site.path("helper")).unwrap(),
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
    assert_eq!(calls(&site, "upload"), 1);
}

/// Any exit of the install, not only ssh's own, says why: `.local` is a file, so `mkdir` fails.
#[tokio::test]
async fn a_failed_install_says_why_on_the_host_row() {
    let site = Site::new();
    fs::write(site.ssh_home("acme-box").join(".local"), "a file").unwrap();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        HostsOptions {
            ssh_program: site.stub_ssh(None),
            helpers_dir: site.helpers_of_a_build_that_does_not_run(),
            ..site.options(|_| WAIT)
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    let (_, state) = next_state(&mut events).await;
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. }
            if reason.starts_with("could not install the helper: ")
                && !reason.contains("exit code")),
        "{state:?}"
    );
}

/// Spec §4.3: the target comes from `uname`, and a machine with no build says so on the row.
#[tokio::test]
async fn a_machine_with_no_build_says_why_on_the_host_row() {
    for (uname, reason) in [
        ("Windows_NT x", "SSH hosts on Windows come in phase 4"),
        ("FreeBSD amd64", "no helper is built for FreeBSD amd64"),
    ] {
        let site = Site::new();
        script(
            &site.path("bin/uname"),
            &format!("#!/bin/sh\necho '{uname}'\n"),
        );
        let (tx, mut events) = mpsc::channel(64);
        let _hosts = Hosts::with_options(
            vec![ssh_host("acme-remote", "acme-box")],
            tx,
            HostsOptions {
                ssh_program: site.ssh("acme-box", None),
                ..site.options(|_| WAIT)
            },
        );
        assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
        let (_, state) = next_state(&mut events).await;
        assert!(
            matches!(&state, HostState::Unreachable { reason: found, .. } if found == reason),
            "{state:?}"
        );
    }
}

/// A login shell that is no POSIX one: no `uname` answer, and its own message as the reason.
#[tokio::test]
async fn a_host_with_no_uname_answer_says_its_own_last_line() {
    let site = Site::new();
    let program = site.path("no-posix-ssh");
    script(
        &program,
        "#!/bin/sh\necho \"'uname' is not recognized as a command\" >&2\nexit 1\n",
    );
    let error = ssh::ensure_helper(&program, "acme-box", &HelpersDir::default())
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "'uname' is not recognized as a command");
}

/// A shell that fails prints no answer, whatever banner came first: its own last line is the reason,
/// not "no helper is built for" the banner.
#[tokio::test]
async fn a_shell_that_fails_after_a_banner_says_its_own_last_line() {
    let site = Site::new();
    let program = site.path("failing-shell-ssh");
    script(
        &program,
        "#!/bin/sh\necho 'Welcome to acme-box'\necho 'Last login: today'\necho 'sh: bad option' >&2\nexit 2\n",
    );
    let error = ssh::ensure_helper(&program, "acme-box", &HelpersDir::default())
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "sh: bad option");
}

/// An ssh connection master (`ControlPersist`) keeps ssh's stderr open after ssh exits: it does not
/// hold the install's reads.
#[tokio::test]
async fn an_ssh_master_that_holds_the_pipes_does_not_hold_the_read() {
    let site = Site::new();
    let program = site.path("master-ssh");
    script(
        &program,
        "#!/bin/sh\nsleep 5 &\necho 'Linux x86_64'\necho no-helper\nexit 0\n",
    );
    let started = tokio::time::Instant::now();
    let error = ssh::ensure_helper(&program, "acme-box", &HelpersDir::default())
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        matches!(&error, HostError::OutOfDate { helper } if helper == "not installed"),
        "{error:?}"
    );
}

/// An ssh host on an empty machine, through the supervisor.
#[tokio::test]
async fn an_ssh_host_on_an_empty_machine_connects() {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        HostsOptions {
            ssh_program: site.stub_ssh(None),
            helpers_dir: site.helpers(),
            ..site.options(|_| WAIT)
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
    assert!(
        hosts
            .client(&HostName::new("acme-remote").unwrap())
            .is_some()
    );
}

/// Review Focus 3, once connected: a link lost past the scan says ssh's last line, not "the
/// helper exited", and a Run reads the same from the row.
#[tokio::test]
async fn a_link_lost_after_the_connect_says_ssh_s_last_line() {
    let site = Site::new();
    let body = format!(
        "{}echo 'Connection to acme-box closed by remote host.' >&2\nexit 255\n",
        answers(false)
    );
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(
        vec![site.host("acme-build", &[])],
        tx,
        fake_options(&site, &body, |_| WAIT),
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
    let (_, state) = next_state(&mut events).await;
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. }
            if reason == "Connection to acme-box closed by remote host."),
        "{state:?}"
    );
}

#[tokio::test]
async fn a_helper_of_another_protocol_makes_the_host_out_of_date() {
    let site = Site::new();
    let fake = site.path("old-helper");
    script(
        &fake,
        &format!("#!/bin/sh\n{}cat > /dev/null\n", hello(99, "9.9.9")),
    );
    let config = site.host("acme-build", &["repos"]);
    let (tx, mut events) = mpsc::channel(64);
    let options = HostsOptions {
        local_helper: Some(fake),
        retry: |_| WAIT,
        ..HostsOptions::default()
    };
    let hosts = Hosts::with_options(vec![config.clone()], tx, options);
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(
        next_state(&mut events).await.1,
        HostState::OutOfDate {
            helper: "9.9.9 (protocol 99)".to_owned()
        }
    );
    assert!(hosts.client(&config.name).is_none());
}

/// Ruling T4b(3): an `out` frame that is not base64 ends the stream, not the call, so the
/// drop still cancels it.
#[tokio::test]
async fn dropping_an_exec_stream_after_a_bad_out_frame_still_cancels_the_call() {
    let site = Site::new();
    let log = site.path("requests.log");
    let body = format!(
        r#"{hello}read -r line
{ID_OF_LINE}
printf '{{"type":"out","id":"%s","stream":"stdout","base64":"!!"}}\n' "$id"
while read -r line; do printf '%s\n' "$line" >> '{log}'; done
"#,
        hello = current_hello(),
        log = log.display()
    );
    let client = HostClient::connect(&site.fake(&body)).await.unwrap();
    let mut stream = client.exec(exec(&["git", "status"], Path::new("/")));
    let bad = tokio::time::timeout(WAIT, stream.next()).await.unwrap();
    assert!(
        matches!(bad, Some(Err(HostError::Unexpected(_)))),
        "{bad:?}"
    );
    drop(stream);
    let cancel = tokio::time::timeout(WAIT, async {
        loop {
            let text = fs::read_to_string(&log).unwrap_or_default();
            if let Some(line) = text.lines().next() {
                return serde_json::from_str::<serde_json::Value>(line).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(cancel["type"], "cancel", "{cancel}");
}

/// A fake that answers `hello`, `probe`, `auth` (its `gh` logged in as `reviewer-a` when
/// `gh_logged_in`) and `clones` as this build does, then exits.
fn answers_then_exits(gh_logged_in: bool) -> String {
    format!("{}exit 0\n", answers(gh_logged_in))
}

/// The sh that answers `hello`, `probe`, `auth` and `clones` as this build does.
fn answers(gh_logged_in: bool) -> String {
    answers_with_clock(gh_logged_in, None)
}

/// As [`answers`], with `now` as the clock its probe names; none names no clock.
fn answers_with_clock(gh_logged_in: bool, now: Option<&str>) -> String {
    let now = now.map_or_else(String::new, |now| format!(r#","now":"{now}""#));
    let gh = if gh_logged_in {
        r#"{"loggedIn":true,"login":"reviewer-a"}"#
    } else {
        r#"{"loggedIn":false,"login":null}"#
    };
    format!(
        r#"{hello}for n in 1 2 3; do
  read -r line
  {ID_OF_LINE}
  case "$line" in
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null{now}}}\n' "$id" ;;
    *'"type":"auth"'*) printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":false}},"gh":{gh}}}\n' "$id" ;;
    *) printf '{{"type":"clones","id":"%s","clones":[],"roots":[]}}\n' "$id" ;;
  esac
done
"#,
        hello = current_hello()
    )
}

/// The state a host reaches whose helper's clock reads `helper` and stays connected, with the
/// controller's clock at [`CONTROLLER_NOW`].
async fn state_with_clock(helper: Option<&str>) -> HostState {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let body = format!("{}cat >/dev/null\n", answers_with_clock(true, helper));
    let _hosts = Hosts::with_options(
        vec![site.host("acme-build", &[])],
        tx,
        HostsOptions {
            clock: Arc::new(FixedClock(Timestamp::new(CONTROLLER_NOW).unwrap())),
            ..fake_options(&site, &body, |_| WAIT)
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    next_state(&mut events).await.1
}

const CONTROLLER_NOW: &str = "2026-11-09T12:02:00.000Z";

/// Spec §4.6: a host further off would have its new rows filtered, so a start would fail.
#[tokio::test]
async fn a_host_2_min_off_is_unreachable_and_says_by_how_much() {
    let state = state_with_clock(Some("2026-11-09T12:00:00.000Z")).await;
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. }
            if reason == "this machine's clock and the host's differ by 120 s; fix the one that is wrong"),
        "{state:?}"
    );
}

#[tokio::test]
async fn a_host_ahead_of_the_controller_counts_too() {
    let state = state_with_clock(Some("2026-11-09T12:04:00.000Z")).await;
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. }
            if reason == "this machine's clock and the host's differ by 120 s; fix the one that is wrong"),
        "{state:?}"
    );
}

#[tokio::test]
async fn a_host_45_s_off_connects() {
    let state = state_with_clock(Some("2026-11-09T12:01:15.000Z")).await;
    assert_eq!(state, HostState::Ok);
}

/// A probe with no clock is no check, whatever the controller's clock reads.
#[tokio::test]
async fn a_probe_that_names_no_clock_is_not_checked() {
    assert_eq!(state_with_clock(None).await, HostState::Ok);
}

/// A clock a test moves.
struct MovedClock(Arc<AtomicI64>);

impl Clock for MovedClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_epoch_millis(self.0.load(Ordering::SeqCst))
    }
}

/// The back-off's retry finds the clock right: no Rescan, no new settings.
#[tokio::test]
async fn a_healed_clock_reconnects_with_no_command() {
    let site = Site::new();
    let helper = Timestamp::new("2026-11-09T12:00:00.000Z").unwrap();
    let controller = Arc::new(AtomicI64::new(helper.epoch_millis() + 120_000));
    let (tx, mut events) = mpsc::channel(64);
    let body = format!(
        "{}cat >/dev/null\n",
        answers_with_clock(true, Some(helper.as_str()))
    );
    let _hosts = Hosts::with_options(
        vec![site.host("acme-build", &[])],
        tx,
        HostsOptions {
            clock: Arc::new(MovedClock(Arc::clone(&controller))),
            ..fake_options(&site, &body, |_| Duration::from_millis(100))
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    let down = next_state(&mut events).await.1;
    assert!(matches!(down, HostState::Unreachable { .. }), "{down:?}");
    controller.store(helper.epoch_millis(), Ordering::SeqCst);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
}

/// A login shell that failed leaves its warning as the tail's last line, and `ssh` may say nothing
/// of its own under `LogLevel QUIET`: a warning names no reason the link went (spec §4.6).
#[tokio::test]
async fn the_login_env_warning_is_never_why_ssh_failed() {
    let site = Site::new();
    let launcher = site.fake(&format!(
        "unset RUST_LOG\nSHELL=/bin/false '{}' host --login-env </dev/null\nexit 255\n",
        env!("CARGO_BIN_EXE_jarvis-engine"),
    ));
    let error = HostClient::connect(&launcher).await.err().unwrap();
    let HostError::Gone {
        code: Some(255),
        stderr_tail: Some(tail),
    } = &error
    else {
        panic!("{error:?}");
    };
    assert!(tail.contains("login shell"), "the real line: {tail}");
    assert_eq!(error.to_string(), "the helper exited");
}

/// Options that run `fake` as the helper.
fn fake_options(site: &Site, body: &str, retry: fn(u32) -> Duration) -> HostsOptions {
    let fake = site.path("flaky-helper");
    script(&fake, &format!("#!/bin/sh\n{body}"));
    HostsOptions {
        local_helper: Some(fake),
        retry,
        ..HostsOptions::default()
    }
}

/// The first retry at once, every later one after 2 s.
fn first_retry_fast(attempt: u32) -> Duration {
    if attempt == 0 {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(2)
    }
}

/// How long the third `ok` takes after the second `unreachable`, for a helper that exits
/// right after it connects.
async fn third_reconnect(options: HostsOptions) -> Duration {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    for _ in 0..2 {
        assert_eq!(next_state(&mut events).await.1, HostState::Ok);
        let (_, down) = next_state(&mut events).await;
        assert!(matches!(down, HostState::Unreachable { .. }), "{down:?}");
    }
    let started = tokio::time::Instant::now();
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
    started.elapsed()
}

/// Ruling T4b(2): a helper that dies right after it connects backs off on the schedule.
#[tokio::test]
async fn a_helper_that_exits_right_after_connecting_backs_off() {
    let site = Site::new();
    let options = fake_options(&site, &answers_then_exits(false), first_retry_fast);
    let waited = third_reconnect(options).await;
    assert!(waited >= Duration::from_secs(1), "{waited:?}");
}

/// The other side of Ruling T4b(2): a host that stayed `ok` long enough counts its
/// failures from 0 again.
#[tokio::test]
async fn a_host_that_stayed_ok_long_enough_retries_at_the_first_step() {
    let site = Site::new();
    let options = HostsOptions {
        stable_after: Duration::ZERO,
        ..fake_options(&site, &answers_then_exits(false), first_retry_fast)
    };
    let waited = third_reconnect(options).await;
    assert!(waited < Duration::from_secs(1), "{waited:?}");
}

/// Ruling T4b(1): a helper that answers `hello` but not the probe is unreachable once the
/// scan timeout passes, and is retried.
#[tokio::test]
async fn a_helper_that_never_answers_the_probe_is_unreachable() {
    let site = Site::new();
    let options = HostsOptions {
        scan_timeout: Duration::from_millis(200),
        ..fake_options(
            &site,
            &format!("{}cat > /dev/null\n", current_hello()),
            |_| WAIT,
        )
    };
    let (tx, mut events) = mpsc::channel(64);
    let config = site.host("acme-build", &[]);
    let hosts = Hosts::with_options(vec![config.clone()], tx, options);
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    let (_, state) = next_state(&mut events).await;
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. } if reason.contains("did not answer")),
        "{state:?}"
    );
    assert!(hosts.client(&config.name).is_none());
}

/// The next `Scanned` event of `name`.
async fn next_scan(events: &mut mpsc::Receiver<HostEvent>, name: &HostName) -> CloneScan {
    loop {
        if let HostEvent::Scanned(host, scan) = next_event(events).await
            && host == *name
        {
            return scan;
        }
    }
}

#[tokio::test]
async fn new_settings_rescan_on_the_same_helper() {
    let site = Site::new();
    let added = site.clone_of("more", "globex/globex-api");
    let config = site.host("acme-build", &["repos"]);
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(vec![config.clone()], tx, site.options(|_| WAIT));
    let first = next_scan(&mut events, &config.name).await;
    assert_eq!(first.clones, []);
    assert_eq!(
        first.roots,
        [CloneRoot {
            path: site.path("repos"),
            found: false
        }]
    );
    let pid = fs::read_to_string(site.path("helper.pid")).unwrap();

    let wider = site.host("acme-build", &["repos", "more"]);
    hosts.set(vec![wider]);
    let second = next_scan(&mut events, &config.name).await;
    assert_eq!(second.clones.len(), 1, "{second:?}");
    assert_eq!(second.clones[0].path, added);
    assert!(second.roots[1].found);
    assert_eq!(
        fs::read_to_string(site.path("helper.pid")).unwrap(),
        pid,
        "the helper is kept"
    );
    let repo = RepoName::new("globex/globex-api").unwrap();
    assert_eq!(hosts.clone_of(&repo), Some((config.name.clone(), added)));
}

#[tokio::test]
async fn a_rescan_finds_a_clone_made_since_and_an_unknown_host_is_refused() {
    let site = Site::new();
    fs::create_dir_all(site.path("repos")).unwrap();
    let config = site.host("acme-build", &["repos"]);
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(vec![config.clone()], tx, site.options(|_| WAIT));
    assert_eq!(next_scan(&mut events, &config.name).await.clones, []);
    let clone = site.clone_of("repos", "acme/acme-demo");
    assert!(hosts.rescan(&config.name));
    let scan = next_scan(&mut events, &config.name).await;
    assert_eq!(scan.clones.len(), 1, "{scan:?}");
    assert_eq!(scan.clones[0].path, clone);
    assert!(!hosts.rescan(&HostName::new("globex-box").unwrap()));
}

#[tokio::test]
async fn a_removed_host_stops_and_a_new_kind_starts_a_new_supervisor() {
    let site = Site::new();
    let local = site.host("acme-build", &["repos"]);
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts =
        Hosts::with_options(vec![local.clone()], tx, site.ssh_options("down", |_| WAIT));
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
    assert!(hosts.client(&local.name).is_some());

    // The same name as an `ssh` host: another kind, so another supervisor.
    let remote = HostConfig {
        kind: HostKind::Ssh {
            alias: "down".to_owned(),
        },
        ..local.clone()
    };
    hosts.set(vec![remote]);
    assert_eq!(
        next_state(&mut events).await,
        (local.name.clone(), HostState::Connecting)
    );
    let (name, state) = next_state(&mut events).await;
    assert_eq!(name, local.name);
    assert!(
        matches!(&state, HostState::Unreachable { reason, .. } if reason.contains("Connection refused")),
        "{state:?}"
    );
    assert!(hosts.client(&local.name).is_none());

    hosts.set(Vec::new());
    assert!(!hosts.rescan(&local.name));
    let quiet = tokio::time::timeout(Duration::from_millis(200), events.recv()).await;
    assert!(quiet.is_err(), "a stopped host says nothing: {quiet:?}");
}

// User-flow P5 Task 2: ticked machines (D3, D4, D5, P5-R2).

/// `config` with "agents may run here" off.
fn unticked(mut config: HostConfig) -> HostConfig {
    config.settings.agents = false;
    config
}

/// Waits until `holds` says so, at most [`WAIT`].
async fn eventually(what: &str, holds: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !holds() {
        assert!(tokio::time::Instant::now() < deadline, "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Review Focus 1: an unticked machine's clone is still scanned (a look), but no work is
/// placed there: the clone of the repository, where a trust write, a rating or a fill would
/// go, is none, and once a ticked machine holds the same clone it is that one's.
#[tokio::test]
async fn no_trust_write_or_clone_goes_to_an_unticked_machine() {
    let site = Site::new();
    site.clone_of("repos", "acme/acme-demo");
    let repo = RepoName::new("acme/acme-demo").unwrap();
    let off = unticked(site.host("desk", &["repos"]));
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(
        vec![off.clone()],
        tx,
        site.options(|_| Duration::from_millis(100)),
    );
    wait_scanned(&mut events, &[&off.name]).await;
    assert_eq!(hosts.clones().len(), 1, "the look still scans it");
    assert_eq!(hosts.clone_of(&repo), None);
    assert_eq!(hosts.tokens().clone_of(&repo), None);

    let on = site.host("build", &["repos"]);
    hosts.set(vec![off, on.clone()]);
    wait_scanned(&mut events, &[&on.name]).await;
    assert_eq!(
        hosts.clone_of(&repo).map(|(host, _)| host),
        Some(on.name.clone())
    );
}

/// A fake helper logged in to GitHub that answers `token`: a host whose `gh` path holds
/// `second` (the probe's override) is logged in as `second_login` with the token
/// `gho_second`, any other as `first_login` with `gho_first`.
fn logged_in_with_a_token(first_login: &str, second_login: &str) -> String {
    format!(
        r#"{hello}who=first
while read -r line; do
  {ID_OF_LINE}
  case "$line" in
    *'"type":"probe"'*)
      case "$line" in *second*) who=second ;; esac
      printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null}}\n' "$id" ;;
    *'"type":"auth"'*)
      if [ "$who" = second ]; then login='{second_login}'; else login='{first_login}'; fi
      printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":false}},"gh":{{"loggedIn":true,"login":"%s"}}}}\n' "$id" "$login" ;;
    *'"type":"token"'*) printf '{{"type":"token","id":"%s","token":"gho_%s"}}\n' "$id" "$who" ;;
    *) printf '{{"type":"clones","id":"%s","clones":[],"roots":[]}}\n' "$id" ;;
  esac
done
"#,
        hello = current_hello()
    )
}

/// The host `name` of the site whose `gh` path holds `second`.
fn second_host(site: &Site, name: &str) -> HostConfig {
    let mut config = site.host(name, &[]);
    config.settings.gh_path = Some(site.path("second/gh"));
    config
}

/// The token the source gives now, as its text.
async fn token_of(tokens: &jarvis_engine::host::HostTokens) -> Result<String, String> {
    use jarvis_engine::github::TokenSource as _;
    tokens
        .token()
        .await
        .map(|token| format!("{token:?}"))
        .map_err(|error| error.to_string())
}

/// F5, D5 (M5): the engine's GitHub token is the first ticked machine's in order whose `gh` is
/// logged in: an earlier machine logged in that is not ticked gives none.
#[tokio::test]
async fn the_github_token_comes_from_the_first_ticked_machine() {
    let site = Site::new();
    let options = fake_options(
        &site,
        &logged_in_with_a_token("reviewer-a", "reviewer-a"),
        |_| WAIT,
    );
    let (tx, mut events) = mpsc::channel(64);
    let desk = site.host("desk", &[]);
    let build = second_host(&site, "build");
    let mut hosts = Hosts::with_options(vec![unticked(desk.clone()), build.clone()], tx, options);
    wait_scanned(&mut events, &[&desk.name, &build.name]).await;
    let tokens = hosts.tokens();
    assert!(
        tokio::time::timeout(WAIT, tokens.logged_in())
            .await
            .unwrap()
    );
    let used = tokens.token_host();
    assert_eq!(used, Some(build.name.clone()), "the first ticked one");

    hosts.set(vec![unticked(desk.clone())]);
    assert!(
        !tokio::time::timeout(WAIT, tokens.logged_in())
            .await
            .unwrap()
    );
    assert!(
        token_of(&tokens).await.is_err(),
        "an unticked machine gives none"
    );
    hosts.set(vec![desk.clone(), build]);
    assert_eq!(tokens.token_host(), Some(desk.name));
}

/// P5-C7: while two ticked machines' GitHub logins disagree, no token is given (the line names
/// both logins) and a write waits; one account again (here the other machine removed) gives
/// the token and lets the write go.
#[tokio::test]
async fn while_two_logins_disagree_no_token_goes_out_and_a_write_waits() {
    use jarvis_engine::github::TokenSource as _;
    let site = Site::new();
    let options = fake_options(
        &site,
        &logged_in_with_a_token("reviewer-a", "reviewer-b"),
        |_| WAIT,
    );
    let (tx, mut events) = mpsc::channel(64);
    let desk = site.host("desk", &[]);
    let build = second_host(&site, "build");
    let mut hosts = Hosts::with_options(vec![desk.clone(), build.clone()], tx, options);
    wait_scanned(&mut events, &[&desk.name, &build.name]).await;
    let tokens = hosts.tokens();
    eventually("both logins read", || tokens.account().is_err()).await;
    let line = "Machines are signed in to GitHub as @reviewer-a and @reviewer-b: sign them in to one account";
    assert_eq!(tokens.account(), Err(line.to_owned()));
    let refused = token_of(&tokens).await.unwrap_err();
    assert!(refused.contains(line), "{refused}");
    let write = tokens.one_account();
    let mut write = std::pin::pin!(write);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), &mut write)
            .await
            .is_err(),
        "a write waits"
    );

    hosts.set(vec![desk]);
    tokio::time::timeout(WAIT, write)
        .await
        .expect("one account lets the write go");
    assert_eq!(tokens.account(), Ok(Some("reviewer-a".to_owned())));
    assert!(token_of(&tokens).await.is_ok());
}

/// A `wsl.exe` stand-in that logs each call's argv (one line, space-joined) to `log` and acts
/// as one distro, `Ubuntu`, whose home is `/home/me`, whose `test -x` finds `claude`, and
/// whose helper is the site's wrapped real helper.
fn fake_wsl(site: &Site) -> PathBuf {
    let path = site.path("wsl.exe");
    script(
        &path,
        &format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{log}'
if [ "$1" = "-l" ]; then echo Ubuntu; exit 0; fi
while [ $# -gt 0 ] && [ "$1" != "--exec" ]; do shift; done
[ $# -gt 0 ] || exit 1
shift
case "$1" in
  pwd) echo /home/me ;;
  rm) if [ -f '{slow}' ]; then sleep 1; fi; printf 'rm ended\n' >> '{log}' ;;
  /home/me/.local/share/jarvis-app/bin/jarvis-engine) shift; exec '{helper}' "$@" ;;
  *) exit 0 ;;
esac
"#,
            slow = site.path("slow-rm").display(),
            log = site.path("wsl.log").display(),
            helper = site.path("helper").display(),
        ),
    );
    path
}

/// The calls the fake `wsl.exe` logged so far.
fn wsl_calls(site: &Site) -> Vec<String> {
    fs::read_to_string(site.path("wsl.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn ubuntu() -> HostConfig {
    HostConfig {
        name: HostName::new("Ubuntu").unwrap(),
        kind: HostKind::Wsl {
            distro: "Ubuntu".to_owned(),
        },
        settings: HostSettings::default(),
    }
}

/// D3, P5-R2: a WSL candidate, even one Jarvis would tick itself (its `claude` found), is a
/// read-only look: the distro list, its home and one `test -x`. No helper is checked, copied
/// or started, and nothing is written in the distro.
#[tokio::test]
async fn a_proposed_candidate_installs_nothing_before_continue() {
    let site = Site::new();
    let program = fake_wsl(&site);
    let candidates = jarvis_engine::host::wsl::candidates(&program).await;
    assert_eq!(candidates.len(), 1);
    assert!(candidates[0].has_claude, "{candidates:?}");
    assert_eq!(
        wsl_calls(&site),
        [
            "-l -q",
            "-d Ubuntu --cd ~ --exec pwd",
            "-d Ubuntu --exec test -x /home/me/.local/bin/claude",
        ]
    );
}

/// D3: Continue's `hosts.set` adds the proposed candidate as a machine: its helper is checked
/// (and installed when it is another build), started, and the machine probed.
#[tokio::test]
async fn continue_adds_the_proposed_candidates_and_probes_them() {
    let site = Site::new();
    let options = HostsOptions {
        wsl_program: fake_wsl(&site),
        ..site.options(|_| WAIT)
    };
    let (tx, mut events) = mpsc::channel(64);
    let _hosts = Hosts::with_options(vec![ubuntu()], tx, options);
    let probed = tokio::time::timeout(WAIT, async {
        loop {
            if let HostEvent::Probed(name, _) = next_event(&mut events).await {
                return name;
            }
        }
    })
    .await
    .expect("a probe");
    assert_eq!(probed.as_str(), "Ubuntu");
    let calls = wsl_calls(&site);
    assert!(
        calls
            .iter()
            .any(|call| call.ends_with("jarvis-engine --version")),
        "the helper's build is checked: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|call| call.ends_with("jarvis-engine host --login-env")),
        "{calls:?}"
    );
}

/// D3, P5-R2: an untick removes a WSL machine; its helper stops and its one file in the
/// distro (`~/.local/share/jarvis-app/bin/jarvis-engine`) is deleted. A machine kept in the
/// list keeps its file.
#[tokio::test]
async fn an_untick_of_a_wsl_machine_stops_its_helper_and_deletes_its_file() {
    let site = Site::new();
    let options = HostsOptions {
        wsl_program: fake_wsl(&site),
        ..site.options(|_| WAIT)
    };
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(vec![ubuntu()], tx, options);
    loop {
        if next_state(&mut events).await.1 == HostState::Ok {
            break;
        }
    }
    let delete = "-d Ubuntu --cd ~ --exec rm -f .local/share/jarvis-app/bin/jarvis-engine .local/share/jarvis-app/bin/jarvis-engine.new";
    let mut settings = ubuntu();
    settings.settings.agents_at_once = 3;
    hosts.set(vec![settings]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!wsl_calls(&site).iter().any(|call| call == delete));

    let pid = fs::read_to_string(site.path("helper.pid")).unwrap();
    hosts.set(Vec::new());
    eventually("the helper's file is deleted", || {
        wsl_calls(&site).iter().any(|call| call == delete)
    })
    .await;
    eventually("the helper stops", || testkit::proc::gone(pid.trim())).await;
}

/// M2: a re-tick of the same distro waits for the untick's delete to end before it checks the
/// helper, so the delete never removes the helper the re-tick finds or installs.
#[tokio::test]
async fn a_re_tick_of_a_wsl_machine_waits_for_its_helpers_delete() {
    let site = Site::new();
    fs::write(site.path("slow-rm"), "").unwrap();
    let options = HostsOptions {
        wsl_program: fake_wsl(&site),
        ..site.options(|_| WAIT)
    };
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(vec![ubuntu()], tx, options);
    loop {
        if next_state(&mut events).await.1 == HostState::Ok {
            break;
        }
    }
    hosts.set(Vec::new());
    eventually("the delete began", || {
        wsl_calls(&site)
            .iter()
            .any(|call| call.contains("--exec rm -f"))
    })
    .await;
    hosts.set(vec![ubuntu()]);
    loop {
        if next_state(&mut events).await.1 == HostState::Ok {
            break;
        }
    }
    let calls = wsl_calls(&site);
    let ended = calls
        .iter()
        .position(|call| call == "rm ended")
        .expect("the delete ended");
    let began = calls
        .iter()
        .position(|call| call.contains("--exec rm -f"))
        .unwrap();
    let checked = calls
        .iter()
        .enumerate()
        .skip(began)
        .find(|(_, call)| call.ends_with("jarvis-engine --version"))
        .map(|(at, _)| at)
        .expect("the re-tick checked the helper");
    assert!(
        ended < checked,
        "the check waited for the delete: {calls:?}"
    );
}

/// D3, M4, M6: an untick of an ssh machine deletes its helper's file, and the copies a cut
/// upload left beside it, through the system's `ssh`.
#[tokio::test]
async fn an_untick_of_an_ssh_machine_deletes_its_helpers_file() {
    let site = Site::new();
    let options = site.ssh_options("box", |_| WAIT);
    let config = HostConfig {
        name: HostName::new("box").unwrap(),
        kind: HostKind::Ssh {
            alias: "box".to_owned(),
        },
        settings: HostSettings::default(),
    };
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(vec![config], tx, options);
    loop {
        if next_state(&mut events).await.1 == HostState::Ok {
            break;
        }
    }
    let helper = site.ssh_helper("box");
    let cut = helper.with_file_name("jarvis-engine.new.4242");
    fs::write(&cut, "cut").unwrap();
    hosts.set(Vec::new());
    eventually("the helper's file is deleted", || {
        !helper.exists() && !cut.exists()
    })
    .await;
}

/// The `wsl.exe` calls against a real distro, from the shell's old `real_wsl` tests. They need
/// `wsl.exe` (on Windows, or through interop from WSL) and write the helper into that distro.
///
/// ```text
/// JARVIS_REAL_WSL_DISTRO=Ubuntu JARVIS_HELPERS_DIR=<folder of x86_64-unknown-linux-musl/jarvis-engine> \
///   cargo test -p jarvis-engine --test host real_wsl -- --ignored --test-threads=1
/// ```
mod real_wsl {
    use std::path::{Path, PathBuf};

    use jarvis_engine::host::wsl::{self, WslError};
    use jarvis_engine::host::{HelpersDir, Target};

    /// The machine's own `wsl.exe`: these tests are the one place that runs it.
    fn wsl_exe() -> &'static Path {
        Path::new(wsl::WSL_EXE)
    }

    fn distro() -> String {
        std::env::var("JARVIS_REAL_WSL_DISTRO").expect("JARVIS_REAL_WSL_DISTRO names a distro")
    }

    fn helpers() -> HelpersDir {
        HelpersDir {
            path: PathBuf::from(
                std::env::var("JARVIS_HELPERS_DIR")
                    .expect("JARVIS_HELPERS_DIR names the helper builds"),
            )
            .canonicalize()
            .expect("the helper builds exist"),
        }
    }

    /// Runs `argv` in `distro` the plain way and returns its stdout; it must exit 0.
    fn run_in(distro: &str, argv: &[&str]) -> String {
        let output = std::process::Command::new(wsl::WSL_EXE)
            .args(["-d", distro, "--exec"])
            .args(argv)
            .output()
            .unwrap();
        assert!(output.status.success(), "{argv:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[tokio::test]
    #[ignore = "needs a Windows host with WSL; phase 4"]
    async fn the_distro_list_has_the_distro_and_no_docker_desktop() {
        let distros = wsl::list_distros(wsl_exe()).await.unwrap();
        assert!(distros.contains(&distro()), "{distros:?}");
        assert!(
            distros
                .iter()
                .all(|name| !name.starts_with("docker-desktop"))
        );
    }

    #[tokio::test]
    #[ignore = "needs a Windows host with WSL; phase 4"]
    async fn the_candidates_list_the_distro_and_no_docker_desktop() {
        let candidates = wsl::candidates(wsl_exe()).await;
        assert!(
            candidates.iter().any(|found| found.distro == distro()),
            "{candidates:?}"
        );
        assert!(
            candidates
                .iter()
                .all(|found| !found.distro.starts_with("docker-desktop"))
        );
    }

    #[tokio::test]
    #[ignore = "needs a Windows host with WSL; phase 4"]
    async fn home_is_an_absolute_path_and_a_missing_distro_is_named() {
        let home = wsl::home(wsl_exe(), &distro()).await.unwrap();
        assert!(home.starts_with('/'), "{home}");
        assert!(!home.contains('~'));
        assert!(matches!(
            wsl::home(wsl_exe(), "no-such-distro-12").await,
            Err(WslError::DistroMissing(name)) if name == "no-such-distro-12"
        ));
    }

    #[tokio::test]
    #[ignore = "needs a Windows host with WSL; phase 4"]
    async fn ensure_helper_installs_replaces_an_old_build_and_refuses_a_placeholder() {
        let distro = distro();
        let home = wsl::home(wsl_exe(), &distro).await.unwrap();
        let helper = wsl::helper_in(&home);
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(Target::LinuxX64.triple());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("jarvis-engine"), "missing").unwrap();
        let placeholder = HelpersDir {
            path: dir.path().to_path_buf(),
        };
        run_in(&distro, &["rm", "-f", &helper]);

        // Nothing installed and a placeholder resource: no Linux build to install.
        assert!(matches!(
            wsl::ensure_helper(wsl_exe(), &distro, &home, &placeholder).await,
            Err(WslError::Stale { installed: None })
        ));

        // Nothing installed: the resource is installed.
        wsl::ensure_helper(wsl_exe(), &distro, &home, &helpers())
            .await
            .unwrap();

        // Installed and current: left alone, even with a placeholder as the resource.
        wsl::ensure_helper(wsl_exe(), &distro, &home, &placeholder)
            .await
            .unwrap();

        // Installed but another version: replaced by the resource.
        run_in(
            &distro,
            &[
                "sh",
                "-c",
                r#"printf '#!/bin/sh\necho jarvis-engine 0.0.0\n' > "$1"; chmod +x "$1""#,
                "sh",
                &helper,
            ],
        );
        wsl::ensure_helper(wsl_exe(), &distro, &home, &helpers())
            .await
            .unwrap();
        let version = run_in(&distro, &[&helper, "--version"]);
        assert!(wsl::version_matches(&version), "{version}");
    }
}

/// A Run binds its repositories only once every host that is not down has scanned: the
/// wait ends when both helpers scanned, and an `ssh` host that is down does not hold it.
#[tokio::test]
async fn the_scan_wait_ends_once_every_live_host_scanned() {
    let site = Site::new();
    let first_clone = site.clone_of("first", "acme/acme-demo");
    site.clone_of("second", "acme/acme-demo");
    let remote = ssh_host("acme-box", "down");
    let first = site.host("first", &["first"]);
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![first.clone(), site.host("second", &["second"]), remote],
        tx,
        site.ssh_options("down", |_| WAIT),
    );
    let drained = tokio::spawn(async move { while events.recv().await.is_some() {} });
    let tokens = hosts.tokens();

    assert!(tokens.scanned(WAIT).await, "both helpers scanned in time");
    assert_eq!(
        tokens.clone_of(&RepoName::new("acme/acme-demo").unwrap()),
        Some((first.name.clone(), first_clone))
    );
    drop(hosts);
    drained.await.unwrap();
}

/// A helper that never answers holds the wait only up to its limit.
#[tokio::test]
async fn the_scan_wait_gives_up_at_its_limit() {
    let site = Site::new();
    script(&site.path("silent"), "#!/bin/sh\nsleep 30\n");
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![site.host("first", &["first"])],
        tx,
        HostsOptions {
            local_helper: Some(site.path("silent")),
            ..site.options(|_| WAIT)
        },
    );
    let drained = tokio::spawn(async move { while events.recv().await.is_some() {} });

    assert!(!hosts.tokens().scanned(Duration::from_millis(300)).await);
    assert!(hosts.tokens().owes_a_scan().is_some(), "it has not scanned");
    drop(hosts);
    drained.await.unwrap();
}

/// A fake helper that runs `first` on its first launch and `later` on every launch after.
fn first_then(site: &Site, first: &str, later: &str) -> String {
    format!(
        "if [ -e '{marker}' ]; then\n{later}else\ntouch '{marker}'\n{first}fi\n",
        marker = site.path("launched").display()
    )
}

/// A helper whose `gh` is logged in: its first launch exits right after it connects, every
/// later one stays.
fn logged_in_then_drops(site: &Site) -> String {
    first_then(
        site,
        &answers_then_exits(true),
        &format!("{}cat > /dev/null\n", answers(true)),
    )
}

/// Waits for the host's first `ok`, then for it to go `unreachable`.
async fn connected_then_dropped(events: &mut mpsc::Receiver<HostEvent>) {
    assert_eq!(next_state(events).await.1, HostState::Connecting);
    assert_eq!(next_state(events).await.1, HostState::Ok);
    let (_, down) = next_state(events).await;
    assert!(matches!(down, HostState::Unreachable { .. }), "{down:?}");
}

/// Ruling F-c: a host that was logged in and is retrying is settling, not out: a start waits
/// for it to reconnect rather than failing with "no host has a logged-in gh".
#[tokio::test]
async fn a_start_waits_for_a_logged_in_host_that_is_retrying() {
    let site = Site::new();
    let options = fake_options(&site, &logged_in_then_drops(&site), |_| {
        Duration::from_secs(1)
    });
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    connected_then_dropped(&mut events).await;

    let tokens = hosts.tokens();
    let mut wait = std::pin::pin!(tokens.logged_in());
    let early = tokio::time::timeout(Duration::from_millis(300), &mut wait).await;
    assert!(early.is_err(), "decided while the host retries: {early:?}");
    let decided = tokio::time::timeout(WAIT, wait)
        .await
        .expect("decided in time");
    assert!(decided, "the reconnected host is logged in");
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);
}

/// Ruling F-c: a start asks a down host to connect at once, rather than after its back-off.
#[tokio::test]
async fn a_start_nudges_a_down_host_to_reconnect_at_once() {
    let site = Site::new();
    let options = fake_options(&site, &logged_in_then_drops(&site), |_| {
        Duration::from_secs(60)
    });
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    connected_then_dropped(&mut events).await;

    hosts.tokens().reread_logins();
    let up = tokio::time::timeout(Duration::from_secs(5), next_state(&mut events))
        .await
        .expect("reconnected before the 60 s back-off");
    assert_eq!(up.1, HostState::Ok);
}

/// Ruling F-c: an out-of-date host does not hold a start, even with a login it kept: it does
/// not come back by retrying.
#[tokio::test]
async fn an_out_of_date_host_does_not_hold_the_start() {
    let site = Site::new();
    let body = first_then(
        &site,
        &answers_then_exits(true),
        &format!("{}cat > /dev/null\n", hello(99, "9.9.9")),
    );
    let options = fake_options(&site, &body, |_| Duration::from_millis(100));
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    connected_then_dropped(&mut events).await;
    assert!(
        matches!(next_state(&mut events).await.1, HostState::OutOfDate { .. }),
        "the second launch is out of date"
    );

    let decided = tokio::time::timeout(WAIT, hosts.tokens().logged_in())
        .await
        .expect("decided in time");
    assert!(!decided);
}

/// A helper that answers `hello`, `probe` and `clones`, never its first `auth`, and every
/// later `auth` with its `gh` logged in.
fn hangs_on_the_first_auth() -> String {
    format!(
        r#"{hello}auths=0
while read -r line; do
  {ID_OF_LINE}
  case "$line" in
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null}}\n' "$id" ;;
    *'"type":"auth"'*)
      auths=$((auths + 1))
      if [ "$auths" -gt 1 ]; then
        printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":false}},"gh":{{"loggedIn":true,"login":"reviewer-a"}}}}\n' "$id"
      fi ;;
    *) printf '{{"type":"clones","id":"%s","clones":[],"roots":[]}}\n' "$id" ;;
  esac
done
"#,
        hello = current_hello()
    )
}

/// One timeout over the helper's whole `auth` reply: a read that hangs ends within it (the
/// logins are not read, and no longer owed), and the next login read is still served.
#[tokio::test]
async fn a_hanging_auth_reply_ends_the_login_read_within_its_timeout() {
    let site = Site::new();
    let options = HostsOptions {
        auth_timeout: Duration::from_secs(1),
        ..fake_options(&site, &hangs_on_the_first_auth(), |_| WAIT)
    };
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    let tokens = hosts.tokens();

    let first = tokio::time::timeout(WAIT, tokens.logged_in())
        .await
        .expect("the hanging read ended within its timeout");
    assert!(!first, "the logins were not read");
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert_eq!(next_state(&mut events).await.1, HostState::Ok);

    tokens.reread_logins();
    let again = tokio::time::timeout(WAIT, tokens.logged_in())
        .await
        .expect("the next read answered");
    assert!(again, "the next login read was served");
}

/// `ed83f65`: a start waiting on a host that the user then removes stops waiting.
#[tokio::test]
async fn a_start_waiting_on_a_host_the_user_removes_stops_waiting() {
    let site = Site::new();
    let options = fake_options(&site, &hangs_on_the_first_auth(), |_| WAIT);
    let (tx, mut events) = mpsc::channel(64);
    let mut hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);

    let tokens = hosts.tokens();
    let mut wait = std::pin::pin!(tokens.logged_in());
    let early = tokio::time::timeout(Duration::from_millis(300), &mut wait).await;
    assert!(
        early.is_err(),
        "decided while the login read hangs: {early:?}"
    );
    hosts.set(Vec::new());
    let decided = tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .expect("the removal ended the wait");
    assert!(!decided);
}

/// A fake helper that answers `hello` and writes every later request line to `log`.
fn logs_requests(log: &Path) -> String {
    format!(
        "{}while read -r line; do printf '%s\\n' \"$line\" >> '{}'; done\n",
        current_hello(),
        log.display()
    )
}

/// The request lines a [`logs_requests`] fake wrote, once there are at least `count`.
async fn logged(log: &Path, count: usize) -> Vec<serde_json::Value> {
    tokio::time::timeout(WAIT, async {
        loop {
            let lines = testkit::claude::log_lines(log);
            if lines.len() >= count {
                return lines;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the requests in time")
}

#[tokio::test]
async fn an_exec_over_the_line_cap_fails_at_once_and_sends_nothing() {
    use base64::Engine as _;
    let site = Site::new();
    let log = site.path("requests.log");
    let client = HostClient::connect(&site.fake(&logs_requests(&log)))
        .await
        .unwrap();
    // 25 MiB of stdin is over 33 MiB as base64: the line would be over the 32 MiB cap.
    let stdin = base64::engine::general_purpose::STANDARD.encode(vec![b'p'; 25 * 1024 * 1024]);
    let mut large = exec(&["claude", "-p"], Path::new("/"));
    large.stdin = Some(stdin);
    let mut stream = client.exec(large);
    let ended = tokio::time::timeout(Duration::from_secs(1), stream.next())
        .await
        .expect("the refusal comes at once");
    let Some(Err(HostError::TooLarge { bytes })) = ended else {
        panic!("not too large: {ended:?}");
    };
    assert!(
        bytes > jarvis_engine::host::protocol::MAX_LINE_BYTES,
        "{bytes}"
    );
    assert!(stream.next().await.is_none());
    drop(stream);

    // The next call is the first line the helper reads: nothing of the large one, not even
    // a cancel, went before it.
    let small = client.exec(exec(&["git", "status"], Path::new("/")));
    let lines = logged(&log, 1).await;
    drop(small);
    assert_eq!(lines[0]["type"], "exec", "{:?}", lines[0]);
    assert_eq!(lines[0]["argv"], serde_json::json!(["git", "status"]));
}

#[tokio::test]
async fn a_request_its_caller_stops_waiting_for_is_cancelled() {
    let site = Site::new();
    let log = site.path("requests.log");
    let client = HostClient::connect(&site.fake(&logs_requests(&log)))
        .await
        .unwrap();
    let read = tokio::time::timeout(Duration::from_millis(300), client.auth()).await;
    assert!(read.is_err(), "the fake never answers: {read:?}");
    let lines = logged(&log, 2).await;
    assert_eq!(lines[0]["type"], "auth");
    assert_eq!(lines[1]["type"], "cancel");
    assert_eq!(lines[1]["id"], lines[0]["id"]);
}

/// A helper that answers `hello`, `probe` and `clones`, never an `auth`, and writes every
/// request line to `log`.
fn never_answers_auth(log: &Path) -> String {
    format!(
        r#"{hello}while read -r line; do
  printf '%s\n' "$line" >> '{log}'
  {ID_OF_LINE}
  case "$line" in
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null}}\n' "$id" ;;
    *'"type":"clones"'*) printf '{{"type":"clones","id":"%s","clones":[],"roots":[]}}\n' "$id" ;;
  esac
done
"#,
        hello = current_hello(),
        log = log.display()
    )
}

/// Ruling B-T1c: a login read past the auth timeout cancels its `auth` request, so the
/// helper kills its tool runs instead of letting them finish for no one.
#[tokio::test]
async fn a_login_read_past_its_timeout_cancels_its_auth_request() {
    let site = Site::new();
    let log = site.path("requests.log");
    let options = HostsOptions {
        auth_timeout: Duration::from_millis(500),
        ..fake_options(&site, &never_answers_auth(&log), |_| WAIT)
    };
    let (tx, _events) = mpsc::channel(64);
    let hosts = Hosts::with_options(vec![site.host("acme-build", &[])], tx, options);
    let read = tokio::time::timeout(WAIT, hosts.tokens().logged_in())
        .await
        .expect("the read ended within its timeout");
    assert!(!read);
    let lines = logged(&log, 3).await;
    let auth = lines
        .iter()
        .find(|line| line["type"] == "auth")
        .expect("an auth request");
    let cancel = lines
        .iter()
        .find(|line| line["type"] == "cancel")
        .expect("a cancel after the timeout");
    assert_eq!(cancel["id"], auth["id"]);
}

#[tokio::test]
async fn the_client_calls_each_new_frame_and_maps_its_reply() {
    let site = Site::new();
    let clone = site.clone_of("repos", "acme/acme-demo");
    let skill = site.path("config/skills/acme-skill/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&skill, "## Track\nstandard").unwrap();
    let client = HostClient::connect(&Launcher::local_at(site.path("helper")))
        .await
        .unwrap();
    let probe = client
        .probe(&jarvis_engine::helper::probe::ToolOverrides::default())
        .await
        .unwrap();
    assert_eq!(probe.config, Some(site.path("config")));
    client.clones(&[site.path("repos")]).await.unwrap();

    assert!(!client.trust(&clone, false).await.unwrap());
    assert!(client.trust(&clone, true).await.unwrap());
    assert!(client.trust(&clone, false).await.unwrap());
    let refused = client.trust(&site.path("home"), true).await;
    assert!(
        matches!(
            &refused,
            Err(HostError::Refused {
                code: jarvis_engine::host::protocol::HelperErrorCode::Refused,
                ..
            })
        ),
        "{refused:?}"
    );

    let found = client.read(&skill, 4096).await.unwrap().unwrap();
    assert_eq!(
        (found.path, found.bytes),
        (skill.clone(), b"## Track\nstandard".to_vec())
    );
    let missing = site.path("config/skills/none/SKILL.md");
    assert_eq!(client.read(&missing, 4096).await.unwrap(), None);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let open = listener.local_addr().unwrap().port();
    assert_eq!(client.ports(&[open]).await.unwrap(), [open]);

    let paths = client
        .stage("acme-demo-7", &[("a.txt", b"bytes".as_slice())])
        .await
        .unwrap();
    let staged = site.path("state/jarvis-app/attachments/acme-demo-7/a.txt");
    assert_eq!(paths, std::slice::from_ref(&staged));
    assert_eq!(fs::read(staged).unwrap(), b"bytes");

    // `transcript` and `serve` have no handler before Tasks 12 and 15: a fake answers them.
    let body = format!(
        r#"{hello}while read -r line; do
  {ID_OF_LINE}
  case "$line" in
    *'"type":"transcript"'*) printf '{{"type":"transcript","id":"%s","found":true,"lastText":"PR: https://example.test/acme/acme-demo/pull/3","pending":{{"tool":"Bash","input":{{"command":"npm install"}},"cwd":"/r/acme-demo"}}}}\n' "$id" ;;
    *'"type":"serve"'*) printf '{{"type":"started","id":"%s","pid":4242}}\n' "$id"; printf '{{"type":"exit","id":"%s","code":1,"signal":null,"timedOut":false,"stderrTail":"port in use"}}\n' "$id" ;;
  esac
done
"#,
        hello = current_hello()
    );
    let fake = HostClient::connect(&site.fake(&body)).await.unwrap();
    let tail = tokio::time::timeout(WAIT, fake.transcript("abc-1", Path::new("/r/acme-demo")))
        .await
        .unwrap()
        .unwrap();
    assert!(tail.found);
    assert_eq!(
        tail.last_text.as_deref(),
        Some("PR: https://example.test/acme/acme-demo/pull/3")
    );
    assert_eq!(
        tail.pending,
        Some(PendingCall {
            tool: "Bash".to_owned(),
            input: serde_json::json!({"command": "npm install"}),
            cwd: Some("/r/acme-demo".to_owned()),
        })
    );
    let mut serve = fake.serve(
        vec!["npm".to_owned(), "run".to_owned(), "dev".to_owned()],
        PathBuf::from("/r/acme-demo"),
    );
    let pid = tokio::time::timeout(WAIT, serve.started()).await.unwrap();
    assert_eq!(pid.unwrap(), 4242);
    let exit = tokio::time::timeout(WAIT, serve.exit())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(exit.code, Some(1));
    assert_eq!(exit.stderr_tail.as_deref(), Some("port in use"));
}

/// A test connection to an `ssh` host behind `alias` under `options`, with the clones of `roots`.
async fn test_ssh(options: HostsOptions, alias: &str, roots: Vec<PathBuf>) -> Vec<TestStep> {
    let (tx, _events) = mpsc::channel(64);
    let hosts = Hosts::with_options(Vec::new(), tx, options);
    let test = hosts.test(
        HostKind::Ssh {
            alias: alias.to_owned(),
        },
        HostSettings {
            clone_roots: roots,
            ..HostSettings::default()
        },
    );
    tokio::time::timeout(WAIT, test)
        .await
        .expect("the test's steps in time")
}

/// A test connection to the `local` host under `options`.
async fn test_local(options: HostsOptions) -> Vec<TestStep> {
    let (tx, _events) = mpsc::channel(64);
    let hosts = Hosts::with_options(Vec::new(), tx, options);
    let test = hosts.test(HostKind::Local, HostSettings::default());
    tokio::time::timeout(WAIT, test)
        .await
        .expect("the test's steps in time")
}

/// The step named `name`.
fn step(steps: &[TestStep], name: TestStepName) -> &TestStep {
    steps
        .iter()
        .find(|step| step.step == name)
        .unwrap_or_else(|| panic!("no {name:?} in {steps:?}"))
}

/// The names of `steps`, and whether each passed.
fn outline(steps: &[TestStep]) -> Vec<(TestStepName, bool)> {
    steps.iter().map(|step| (step.step, step.ok)).collect()
}

/// Waits until process `pid`, as `file` holds it, is gone.
async fn wait_gone(file: &Path) {
    let pid = fs::read_to_string(file).unwrap();
    let pid = pid.trim();
    tokio::time::timeout(WAIT, async {
        while !testkit::proc::gone(pid) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("process {pid} still runs"));
}

/// A new host has no clone folders: the test finds the clones in the usual folders of the home the
/// helper runs under (the wrapper's), as the supervisor's scan of it does.
#[tokio::test]
async fn a_new_ssh_host_with_no_clone_folders_finds_the_clones_of_its_home() {
    let site = Site::new();
    site.clone_of("home/Repositories", "acme/demo");
    let options = site.ssh_options("acme-box", |_| WAIT);
    let test = test_ssh(options, "acme-box", Vec::new()).await;
    let clones = step(&test, TestStepName::Clones);
    assert_eq!(
        (clones.ok, clones.detail.as_str()),
        (true, "1 clone found"),
        "{test:?}"
    );

    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        site.ssh_options("acme-box", |_| WAIT),
    );
    tokio::time::timeout(WAIT, async {
        while hosts.clones().is_empty() {
            let _ = events.recv().await;
        }
    })
    .await
    .expect("the supervisor's scan finds the clone");
    assert_eq!(hosts.clones()[0].repo.to_string(), "acme/demo");
}

/// Spec §4.7: the ordered steps of the real connect path, up to the clones found.
#[tokio::test]
async fn a_test_of_an_ssh_host_runs_every_step_in_order() {
    let site = Site::new();
    site.clone_of("repos", "acme/demo");
    let options = site.ssh_options("acme-box", |_| WAIT);
    let steps = test_ssh(options, "acme-box", vec![site.path("repos")]).await;
    assert_eq!(
        outline(&steps),
        [
            (TestStepName::Reach, true),
            (TestStepName::Platform, true),
            (TestStepName::Helper, true),
            (TestStepName::Clock, true),
            (TestStepName::Claude, true),
            (TestStepName::Gh, true),
            // The stub `gh` answers no `auth status`.
            (TestStepName::Logins, false),
            (TestStepName::Clones, true),
        ],
        "{steps:?}"
    );
    assert!(test_passed(&steps), "{steps:?}");
    let uname = std::process::Command::new("uname")
        .arg("-sm")
        .output()
        .unwrap()
        .stdout;
    assert_eq!(
        step(&steps, TestStepName::Platform).detail,
        String::from_utf8(uname).unwrap().trim()
    );
    assert_eq!(
        step(&steps, TestStepName::Helper).detail,
        format!("jarvis-engine {} answers", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        step(&steps, TestStepName::Claude).detail,
        "Claude Code 2.1.0",
        "parity M2: board 3.10's words, the tool and its short version"
    );
    assert_eq!(
        step(&steps, TestStepName::Logins).detail,
        "Claude Code is signed in; GitHub is not"
    );
    assert_eq!(step(&steps, TestStepName::Clones).detail, "1 clone found");
}

/// Review Focus 3: ssh's own failure, and nothing after it runs.
#[tokio::test]
async fn a_failed_steps_detail_is_ssh_s_last_line() {
    let site = Site::new();
    let steps = test_ssh(site.ssh_options("down", |_| WAIT), "down", Vec::new()).await;
    assert_eq!(outline(&steps), [(TestStepName::Reach, false)], "{steps:?}");
    assert_eq!(
        steps[0].detail,
        "ssh: connect to host down port 22: Connection refused"
    );
    assert!(!test_passed(&steps));
}

/// Spec §4.2: a shell that is no POSIX one fails with its own message. It got as far as a shell, so
/// the host was reached.
#[tokio::test]
async fn a_shell_that_cannot_read_the_look_fails_the_platform_with_its_own_message() {
    let site = Site::new();
    let program = site.path("fish-ssh");
    script(
        &program,
        "#!/bin/sh\necho 'fish: Unsupported use of ||' >&2\nexit 127\n",
    );
    let options = HostsOptions {
        ssh_program: program,
        ..site.options(|_| WAIT)
    };
    let steps = test_ssh(options, "acme-box", Vec::new()).await;
    assert_eq!(
        outline(&steps),
        [(TestStepName::Reach, true), (TestStepName::Platform, false)],
        "{steps:?}"
    );
    assert_eq!(steps[1].detail, "fish: Unsupported use of ||");
}

/// The ruling on Gone's tail: past the look a helper that dies on any exit is named by its own last
/// line, where the host row, for any exit but 255, says "the helper exited".
#[tokio::test]
async fn a_helper_that_exits_at_its_start_fails_the_helper_step_with_its_own_last_line() {
    let site = Site::new();
    site.plant_ssh_helper(
        "acme-box",
        &format!(
            "#!/bin/sh\ncase \"$1\" in\n  --version) echo 'jarvis-engine {}' ;;\n  *) echo 'Unknown command: host' >&2; exit 2 ;;\nesac\n",
            env!("CARGO_PKG_VERSION"),
        ),
    );
    let options = HostsOptions {
        ssh_program: site.stub_ssh(None),
        ..site.options(|_| WAIT)
    };
    let steps = test_ssh(options, "acme-box", Vec::new()).await;
    assert_eq!(
        outline(&steps),
        [
            (TestStepName::Reach, true),
            (TestStepName::Platform, true),
            (TestStepName::Helper, false)
        ],
        "{steps:?}"
    );
    assert_eq!(steps[2].detail, "Unknown command: host");
    assert!(!test_passed(&steps));
}

#[tokio::test]
async fn a_machine_with_no_build_fails_the_platform_step() {
    let site = Site::new();
    script(&site.path("bin/uname"), "#!/bin/sh\necho 'Windows_NT x'\n");
    let steps = test_ssh(
        site.ssh_options("acme-box", |_| WAIT),
        "acme-box",
        Vec::new(),
    )
    .await;
    assert_eq!(
        outline(&steps),
        [(TestStepName::Reach, true), (TestStepName::Platform, false)],
        "{steps:?}"
    );
    assert_eq!(steps[1].detail, "SSH hosts on Windows come in phase 4");
}

/// Spec §4.7: the helper step installs it if need be, and says so; once it is there it says not.
#[tokio::test]
async fn the_helper_step_says_when_it_uploaded() {
    let site = Site::new();
    let helpers = site.helpers();
    let options = || HostsOptions {
        ssh_program: site.stub_ssh(None),
        helpers_dir: helpers.clone(),
        ..site.options(|_| WAIT)
    };
    let steps = test_ssh(options(), "acme-box", Vec::new()).await;
    assert!(test_passed(&steps), "{steps:?}");
    assert_eq!(
        step(&steps, TestStepName::Helper).detail,
        format!(
            "jarvis-engine {} uploaded; it answers",
            env!("CARGO_PKG_VERSION")
        )
    );
    assert!(site.ssh_helper("acme-box").exists());
    let again = test_ssh(options(), "acme-box", Vec::new()).await;
    assert_eq!(
        step(&again, TestStepName::Helper).detail,
        format!("jarvis-engine {} answers", env!("CARGO_PKG_VERSION"))
    );
}

/// The ruling on the hold: the user asked for this test, so the upload the supervisor holds back
/// goes up, and the test's own word for it names no Rescan.
#[tokio::test]
async fn a_test_ignores_the_supervisors_upload_hold() {
    let site = Site::new();
    let (tx, mut events) = mpsc::channel(64);
    let hosts = Hosts::with_options(
        vec![ssh_host("acme-remote", "acme-box")],
        tx,
        HostsOptions {
            ssh_program: counting_ssh(&site),
            helpers_dir: site.helpers_of_a_build_that_does_not_run(),
            ..site.options(|_| WAIT)
        },
    );
    assert_eq!(next_state(&mut events).await.1, HostState::Connecting);
    assert!(matches!(
        next_state(&mut events).await.1,
        HostState::OutOfDate { .. }
    ));
    assert_eq!(calls(&site, "upload"), 1);
    let steps = hosts
        .test(
            HostKind::Ssh {
                alias: "acme-box".to_owned(),
            },
            HostSettings::default(),
        )
        .await;
    assert_eq!(calls(&site, "upload"), 2, "{steps:?}");
    assert_eq!(
        outline(&steps),
        [
            (TestStepName::Reach, true),
            (TestStepName::Platform, true),
            (TestStepName::Helper, false)
        ],
        "{steps:?}"
    );
    assert_eq!(
        steps[2].detail,
        "this build went up and did not run on this host"
    );
}

/// The ruling on the clock: such a host would be `Unreachable`, so it blocks a pass, and the steps
/// after it still say what the host holds.
#[tokio::test]
async fn a_clock_far_off_fails_its_step_and_the_rest_still_run() {
    let site = Site::new();
    let options = HostsOptions {
        clock: Arc::new(FixedClock(
            Timestamp::new("2000-01-01T00:00:00.000Z").unwrap(),
        )),
        ..site.ssh_options("acme-box", |_| WAIT)
    };
    let steps = test_ssh(options, "acme-box", Vec::new()).await;
    let clock = step(&steps, TestStepName::Clock);
    assert!(!clock.ok && !clock.warn, "{steps:?}");
    assert!(
        clock
            .detail
            .starts_with("this machine's clock and the host's differ by "),
        "{steps:?}"
    );
    assert_eq!(
        steps.last().unwrap().step,
        TestStepName::Clones,
        "{steps:?}"
    );
    assert!(!test_passed(&steps));
}

/// Spec §4.7: the user may fix these after adding the host. A helper that names no clock is no check.
#[tokio::test]
async fn a_host_with_no_tools_logins_or_clones_warns_and_passes() {
    let site = Site::new();
    site.fake(&format!(
        r#"while read -r line; do
  {ID_OF_LINE}
  case "$line" in
    *'"type":"hello"'*) printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id" ;;
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null}}\n' "$id" ;;
    *'"type":"auth"'*) printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":false}},"gh":{{"loggedIn":false,"login":null}}}}\n' "$id" ;;
    *) printf '{{"type":"clones","id":"%s","clones":[],"roots":[]}}\n' "$id" ;;
  esac
done
"#,
        version = env!("CARGO_PKG_VERSION"),
    ));
    let steps = test_local(HostsOptions {
        local_helper: Some(site.path("fake")),
        ..HostsOptions::default()
    })
    .await;
    assert!(test_passed(&steps), "{steps:?}");
    assert_eq!(
        step(&steps, TestStepName::Clock).detail,
        "the helper names no clock"
    );
    for (name, detail) in [
        (TestStepName::Claude, "not found on the machine's PATH"),
        (TestStepName::Gh, "not found on the machine's PATH"),
        (
            TestStepName::Logins,
            "Claude Code and GitHub are not signed in",
        ),
        (TestStepName::Clones, "no clones found"),
    ] {
        let found = step(&steps, name);
        assert!(!found.ok && found.warn, "{found:?}");
        assert_eq!(found.detail, detail);
    }
}

/// The plan's `Local` and `wsl` kinds take it too; a `wsl` one is `serve.rs`'s, where no `wsl.exe`
/// can be on `PATH`.
#[tokio::test]
async fn a_local_host_takes_the_test() {
    let site = Site::new();
    let steps = test_local(site.options(|_| WAIT)).await;
    assert!(test_passed(&steps), "{steps:?}");
    assert_eq!(
        steps.iter().map(|step| step.step).collect::<Vec<_>>(),
        [
            TestStepName::Reach,
            TestStepName::Platform,
            TestStepName::Helper,
            TestStepName::Clock,
            TestStepName::Claude,
            TestStepName::Gh,
            TestStepName::Logins,
            TestStepName::Clones,
        ]
    );
    assert_eq!(
        step(&steps, TestStepName::Reach).detail,
        "this machine",
        "{steps:?}"
    );
}

/// A test's end hangs up: the helper it started stops on its stdin's end, and `ssh` with it.
#[tokio::test]
async fn a_tests_end_ends_its_throwaway_connection() {
    let site = Site::new();
    let steps = test_ssh(
        site.ssh_options("acme-box", |_| WAIT),
        "acme-box",
        Vec::new(),
    )
    .await;
    assert!(test_passed(&steps), "{steps:?}");
    wait_gone(&site.path("helper.pid")).await;
}

/// A hung remote shell does not read its stdin's end, and a killed `ssh` is all that ends it. Bounded
/// by the scan timeout past `hello`, as a supervisor's reads are.
#[tokio::test]
async fn a_helper_that_hangs_after_hello_fails_in_time_and_its_process_is_killed() {
    let site = Site::new();
    site.fake(&format!(
        "echo $$ > '{pid}'\n{hello}exec /bin/sleep 60\n",
        pid = site.path("fake.pid").display(),
        hello = current_hello(),
    ));
    let steps = test_local(HostsOptions {
        local_helper: Some(site.path("fake")),
        scan_timeout: Duration::from_secs(1),
        ..HostsOptions::default()
    })
    .await;
    assert_eq!(
        outline(&steps),
        [
            (TestStepName::Reach, true),
            (TestStepName::Platform, true),
            (TestStepName::Helper, false)
        ],
        "{steps:?}"
    );
    assert_eq!(steps[2].detail, "the helper did not answer within 1 s");
    wait_gone(&site.path("fake.pid")).await;
}

/// A fake helper that answers `hello` and a probe naming no tool, and runs `auth` and `clones` as the
/// bodies of those requests' arms.
fn a_helper_answering(site: &Site, auth: &str, clones: &str) {
    site.fake(&format!(
        r#"while read -r line; do
  {ID_OF_LINE}
  case "$line" in
    *'"type":"hello"'*) printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id" ;;
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":null,"gh":null,"git":null,"home":null}}\n' "$id" ;;
    *'"type":"auth"'*) {auth} ;;
    *'"type":"clones"'*) {clones} ;;
  esac
done
"#,
        version = env!("CARGO_PKG_VERSION"),
    ));
}

const LOGGED_IN: &str = r#"printf '{"type":"auth","id":"%s","claude":{"loggedIn":true},"gh":{"loggedIn":true,"login":"reviewer-a"}}\n' "$id""#;
const NO_CLONES: &str = r#"printf '{"type":"clones","id":"%s","clones":[],"roots":[]}\n' "$id""#;
const REFUSED: &str =
    r#"printf '{"type":"error","id":"%s","code":"io","message":"the read broke"}\n' "$id""#;
const SILENT: &str = ":";

/// A scan that hangs is the step that was reading, and it keeps the host out: past the scan timeout
/// such a host reads `Unreachable` once added. The steps before it stand.
#[tokio::test]
async fn a_scan_that_hangs_fails_the_clones_step_and_the_test() {
    let site = Site::new();
    a_helper_answering(&site, LOGGED_IN, SILENT);
    let steps = test_local(HostsOptions {
        local_helper: Some(site.path("fake")),
        scan_timeout: Duration::from_secs(1),
        ..HostsOptions::default()
    })
    .await;
    assert_eq!(
        step(&steps, TestStepName::Logins).detail,
        "Claude Code and GitHub are signed in, GitHub as @reviewer-a"
    );
    let clones = step(&steps, TestStepName::Clones);
    assert!(!clones.ok && !clones.warn, "{steps:?}");
    assert_eq!(clones.detail, "the helper did not answer within 1 s");
    assert!(!test_passed(&steps), "{steps:?}");
}

/// The ruling: a read that failed is no missing login, and it blocks. The scan still says its part.
#[tokio::test]
async fn a_logins_read_that_times_out_fails_its_step_and_the_test() {
    let site = Site::new();
    a_helper_answering(&site, SILENT, NO_CLONES);
    let steps = test_local(HostsOptions {
        local_helper: Some(site.path("fake")),
        auth_timeout: Duration::from_secs(1),
        ..HostsOptions::default()
    })
    .await;
    let logins = step(&steps, TestStepName::Logins);
    assert!(!logins.ok && !logins.warn, "{steps:?}");
    assert_eq!(logins.detail, "the helper did not answer within 1 s");
    assert_eq!(
        steps.last().unwrap().step,
        TestStepName::Clones,
        "{steps:?}"
    );
    assert!(!test_passed(&steps), "{steps:?}");
}

#[tokio::test]
async fn a_logins_or_clones_read_the_helper_refuses_fails_the_test() {
    for (auth, clones, name) in [
        (REFUSED, NO_CLONES, TestStepName::Logins),
        (LOGGED_IN, REFUSED, TestStepName::Clones),
    ] {
        let site = Site::new();
        a_helper_answering(&site, auth, clones);
        let steps = test_local(HostsOptions {
            local_helper: Some(site.path("fake")),
            ..HostsOptions::default()
        })
        .await;
        let found = step(&steps, name);
        assert!(!found.ok && !found.warn, "{steps:?}");
        assert!(found.detail.contains("the read broke"), "{steps:?}");
        assert!(!test_passed(&steps), "{steps:?}");
    }
}
