//! Turn on with Tailscale (user-flow P6, Task 9) through the `jarvis-engine` binary, on
//! `fake-tailscale` (D16): `remote.on`, `remote.off` and `remote.check`, the handler rules of D8
//! (Jarvis touches only its own handler at `/` of 443), the Tailscale-only channel's socket in
//! the data folder (D1) and the loopback channel of a Windows program (D17).
//!
//! Each test spawns the real binary with `--dev --tailscale-program <the fake>` on a temp data
//! folder (short: the socket's path must fit the system's limit), and reads the argv the fake
//! logged. No real `tailscale` runs. The 60 s read and the 10 s timeout on tokio's paused clock
//! are the lib's tests (`stdio`, `tailnet`): paused time and a real child do not mix.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use jarvis_engine::protocol::PROTOCOL_VERSION;
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::tailscale::{FakeTailnet, Refusal, STATE_ENV, fake_tailscale};

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const INDEX: &str = "<!doctype html><title>Jarvis</title>";
/// The fake's DNS name, without its last dot.
const SERVED: &str = "https://desk.tail-example.invalid/";

/// One engine on the fake, its stdout read on a thread.
struct Engine {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    snapshot: Value,
    reqs: u32,
}

/// A test's folders: the data folder, the web root, the fake's state and an empty `PATH`.
struct Site {
    data: PathBuf,
    web: PathBuf,
    tailnet: FakeTailnet,
    port: u16,
    _dirs: Vec<TempDir>,
}

impl Site {
    fn new() -> Self {
        let data = TempDir::new().unwrap();
        Self::in_data(data.path().to_owned(), vec![data])
    }

    /// A site whose data folder is `data` (which the caller made).
    fn in_data(data: PathBuf, mut dirs: Vec<TempDir>) -> Self {
        let web = TempDir::new().unwrap();
        std::fs::write(web.path().join("index.html"), INDEX).unwrap();
        let fake = TempDir::new().unwrap();
        let tailnet = FakeTailnet::new(fake.path());
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let web_path = web.path().to_owned();
        dirs.extend([web, fake]);
        Self {
            data,
            web: web_path,
            tailnet,
            port,
            _dirs: dirs,
        }
    }

    /// The engine on the fake, greeted, its gateway's port set (off).
    fn engine(&self) -> Engine {
        self.engine_with(&fake_tailscale().unwrap())
    }

    fn engine_with(&self, program: &Path) -> Engine {
        let path = TempDir::new().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"))
            .arg("serve")
            .arg("--data-dir")
            .arg(&self.data)
            .arg("--web-root")
            .arg(&self.web)
            .arg("--wsl-program")
            .arg(path.path().join("wsl.exe"))
            .arg("--dev")
            .arg("--tailscale-program")
            .arg(program)
            .env_remove("RUST_LOG")
            .env("HOME", path.path())
            .env("PATH", path.path())
            // No shell to ask (issue #24): the helper's own `PATH`, this one, is the one searched.
            .env("SHELL", "/bin/false")
            .env(STATE_ENV, self.tailnet.state_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn jarvis-engine");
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
        let mut engine = Engine {
            stdin: child.stdin.take(),
            child,
            lines,
            snapshot: Value::Null,
            reqs: 0,
        };
        let hello = engine.call(json!({"type": "hello", "protocol": PROTOCOL_VERSION}));
        assert_eq!(hello["ok"], true, "{hello}");
        let set = engine.call(json!({"type": "gateway.set", "enabled": false, "port": self.port}));
        assert_eq!(set["ok"], true, "{set}");
        drop(path);
        engine
    }

    /// The socket's path.
    fn socket(&self) -> PathBuf {
        self.data.join("remote").join("gateway.sock")
    }

    /// The `serve` calls the fake logged that change its config (not `status`).
    fn serve_writes(&self) -> Vec<Vec<String>> {
        self.tailnet
            .argv_log()
            .into_iter()
            .filter(|argv| argv[0] == "serve" && !argv.contains(&"status".to_owned()))
            .collect()
    }

    /// The handlers of port 443, path to target.
    fn handlers(&self) -> Vec<(String, String)> {
        self.tailnet
            .state()
            .handlers
            .get(&443)
            .map(|paths| paths.clone().into_iter().collect())
            .unwrap_or_default()
    }
}

impl Engine {
    fn next(&mut self) -> Value {
        let line = self
            .lines
            .recv_timeout(READ_TIMEOUT)
            .expect("a frame within 30 s");
        let frame: Value = serde_json::from_str(&line).unwrap();
        if frame["type"] == "snapshot" {
            self.snapshot = frame.clone();
        }
        frame
    }

    fn call(&mut self, frame: Value) -> Value {
        let req = self.send(frame);
        loop {
            let frame = self.next();
            if frame["type"] == "reply" && frame["req"] == req {
                return frame;
            }
        }
    }

    /// Sends `frame` under a new id, and returns the id; nothing is read.
    fn send(&mut self, mut frame: Value) -> String {
        self.reqs += 1;
        let req = format!("s{}", self.reqs);
        frame["req"] = json!(req);
        let mut line = serde_json::to_vec(&frame).unwrap();
        line.push(b'\n');
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(&line).unwrap();
        stdin.flush().unwrap();
        req
    }

    fn gateway(&self) -> &Value {
        &self.snapshot["gateway"]
    }

    /// Reads stdout until a snapshot passes `check`.
    fn snapshot_where(&mut self, check: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + READ_TIMEOUT;
        while !check(&self.snapshot) {
            assert!(Instant::now() < deadline, "{}", self.snapshot["gateway"]);
            self.next();
        }
        self.snapshot.clone()
    }

    /// `remote.on`, answered `ok`.
    fn turn_on(&mut self) {
        let reply = self.call(json!({"type": "remote.on"}));
        assert_eq!(reply["ok"], true, "{reply}");
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The off argv of Task 7: path `/` of 443 only.
fn off_argv() -> Vec<String> {
    argv(&["serve", "--https=443", "--set-path=/", "off"])
}

/// D12: with no `tailscale` program, the turn-on is `invalid`, says Tailscale is missing, and
/// changes nothing.
#[test]
fn remote_on_with_no_tailscale_is_invalid_and_says_missing() {
    let site = Site::new();
    let mut engine = site.engine_with(&site.data.join("no-tailscale"));

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("missing"), "{message}");
    assert_eq!(engine.gateway()["enabled"], false);
    assert_eq!(engine.gateway()["tailscale"]["state"]["kind"], "missing");
}

/// D1, T3: on Mac and Linux Jarvis serves its socket at `/` of 443, turns the gateway on, and
/// the socket serves the HUD through Tailscale's proxy.
#[cfg(unix)]
#[test]
fn remote_on_serves_the_socket_on_mac_and_linux() {
    let site = Site::new();
    let mut engine = site.engine();

    engine.turn_on();

    let target = format!("unix:{}", site.socket().display());
    assert_eq!(
        site.serve_writes(),
        [argv(&["serve", "--bg", "--https=443", &target])]
    );
    let gateway = engine.gateway().clone();
    assert_eq!(gateway["enabled"], true);
    assert_eq!(gateway["channel"], "socket");
    assert_eq!(
        gateway["tailscale"]["serve"],
        json!({"kind": "on", "url": SERVED})
    );
    assert_eq!(gateway["tailscale"]["state"]["kind"], "running");
    assert_eq!(gateway["tailscale"]["login"], "user@example.invalid");
    engine.snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true);

    let proxy = site.tailnet.proxy_port().unwrap();
    let body = get_index(proxy);
    assert!(body.contains(INDEX), "{body}");
}

/// D2, D17: a Windows `tailscale.exe` (on Windows, or from WSL) proxies to the loopback port.
#[test]
fn remote_on_serves_the_loopback_port_on_windows() {
    let site = Site::new();
    let exe = site.data.join("tailscale.exe");
    std::fs::copy(fake_tailscale().unwrap(), &exe).unwrap();
    let mut engine = site.engine_with(&exe);

    engine.turn_on();

    let target = format!("http://127.0.0.1:{}", site.port);
    assert_eq!(
        site.serve_writes(),
        [argv(&["serve", "--bg", "--https=443", &target])]
    );
    assert_eq!(engine.gateway()["channel"], "loopback");
    assert!(!site.socket().exists());
}

/// Review Focus 2, D8: another handler at `/` of 443 stops the turn-on with D8's line; no
/// `serve` runs and the gateway stays off.
#[test]
fn remote_on_over_another_handler_changes_nothing() {
    let site = Site::new();
    site.tailnet.user_handler(443, "/", "http://127.0.0.1:3000");
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"],
        "Tailscale already serves http://127.0.0.1:3000 on port 443. Jarvis changes nothing."
    );
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
    assert_eq!(
        site.handlers(),
        [("/".to_owned(), "http://127.0.0.1:3000".to_owned())]
    );
    assert_eq!(engine.gateway()["enabled"], false);
    assert_eq!(engine.gateway()["tailscale"]["serve"]["kind"], "failed");
}

/// D8: Jarvis's own handler is kept as it is: a second turn-on runs no second `serve`.
#[test]
fn remote_on_twice_runs_serve_once() {
    let site = Site::new();
    let mut engine = site.engine();

    engine.turn_on();
    engine.turn_on();

    assert_eq!(site.serve_writes().len(), 1, "{:?}", site.serve_writes());
}

/// Re-review 1, issue 1: a second turn-on sent before the first one answers serves the same
/// socket; its file stays, and the HUD is reached through Tailscale's proxy.
#[cfg(unix)]
#[test]
fn two_turn_ons_at_once_keep_the_socket() {
    let site = Site::new();
    let mut engine = site.engine();

    let first = engine.send(json!({"type": "remote.on"}));
    let second = engine.send(json!({"type": "remote.on"}));
    let mut replies = Vec::new();
    while replies.len() < 2 {
        let frame = engine.next();
        if frame["type"] == "reply" && (frame["req"] == first || frame["req"] == second) {
            replies.push(frame);
        }
    }

    for reply in &replies {
        assert_eq!(reply["ok"], true, "{reply}");
    }
    assert_eq!(site.serve_writes().len(), 1, "{:?}", site.serve_writes());
    engine.snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true);
    let deadline = Instant::now() + READ_TIMEOUT;
    while !site.socket().exists() {
        assert!(Instant::now() < deadline, "no socket");
        thread::sleep(Duration::from_millis(20));
    }
    let body = get_index(site.tailnet.proxy_port().unwrap());
    assert!(body.contains(INDEX), "{body}");
}

/// D7, D8: the turn-off removes Jarvis's handler (path `/` only) and turns the gateway off.
#[test]
fn remote_off_removes_only_jarvis_handler() {
    let site = Site::new();
    let mut engine = site.engine();
    engine.turn_on();

    let reply = engine.call(json!({"type": "remote.off"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes().last(), Some(&off_argv()));
    assert_eq!(site.handlers(), Vec::<(String, String)>::new());
    assert_eq!(engine.gateway()["enabled"], false);
    assert_eq!(engine.gateway()["tailscale"]["serve"]["kind"], "off");
}

/// Review Focus 2: the turn-off with someone else's handler at `/` runs nothing.
#[test]
fn remote_off_with_another_handler_runs_nothing() {
    let site = Site::new();
    site.tailnet.user_handler(443, "/", "http://127.0.0.1:3000");
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.off"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
    assert_eq!(site.handlers().len(), 1);
}

/// D8: the handler the P5 section's copy line made (to Jarvis's own loopback port) is
/// Jarvis's old one: on Mac and Linux the turn-on replaces it with the socket.
#[cfg(unix)]
#[test]
fn remote_on_replaces_jarvis_old_loopback_handler() {
    let site = Site::new();
    site.tailnet
        .user_handler(443, "/", &format!("http://127.0.0.1:{}", site.port));
    let mut engine = site.engine();

    engine.turn_on();

    let target = format!("unix:{}", site.socket().display());
    assert_eq!(site.handlers(), [("/".to_owned(), target)]);
}

/// D8: a handler of the user's at another path of 443 is no conflict, and stays after the
/// turn-off.
#[test]
fn remote_off_keeps_the_users_other_path_on_443() {
    let site = Site::new();
    site.tailnet
        .user_handler(443, "/notes", "http://127.0.0.1:3000");
    let mut engine = site.engine();
    engine.turn_on();
    assert_eq!(site.handlers().len(), 2);

    engine.call(json!({"type": "remote.off"}));

    assert_eq!(
        site.handlers(),
        [("/notes".to_owned(), "http://127.0.0.1:3000".to_owned())]
    );
}

/// D1: a socket path over the system's limit gives the loopback channel, and the section says
/// why.
#[cfg(unix)]
#[test]
fn a_socket_path_that_is_too_long_falls_back_to_loopback_and_says_so() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("d".repeat(120));
    std::fs::create_dir_all(&data).unwrap();
    let site = Site::in_data(data, vec![root]);
    let mut engine = site.engine();

    engine.turn_on();

    let target = format!("http://127.0.0.1:{}", site.port);
    assert_eq!(
        site.serve_writes(),
        [argv(&["serve", "--bg", "--https=443", &target])]
    );
    assert_eq!(engine.gateway()["channel"], "loopback");
    let error = engine.gateway()["error"].as_str().unwrap_or_default();
    assert!(error.contains("longer than"), "{error}");
}

/// T7, D14: Serve not enabled on the tailnet: the turn-on is `invalid` with Tailscale's line,
/// the section shows the link Tailscale printed, and the gateway stays off.
#[test]
fn serve_not_allowed_shows_tailscales_link() {
    let site = Site::new();
    site.tailnet.serve_allowed(false);
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"],
        "Serve is not enabled on your tailnet."
    );
    let serve = &engine.gateway()["tailscale"]["serve"];
    assert_eq!(serve["kind"], "failed", "{serve}");
    assert_eq!(
        serve["link"],
        "https://login.tailscale.com/f/serve?node=nExample1"
    );
    assert_eq!(engine.gateway()["enabled"], false);
}

/// Review I1: the real CLI prints Serve's enable link on stdout and exits 0 without serving.
/// The handler is read again, so the turn-on fails with Tailscale's line and its link.
#[test]
fn serve_not_enabled_on_stdout_with_exit_0_is_a_failure_with_its_link() {
    let site = Site::new();
    site.tailnet
        .serve_allowed(false)
        .refusal(Refusal::StdoutExit0);
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"],
        "Serve is not enabled on your tailnet."
    );
    let serve = &engine.gateway()["tailscale"]["serve"];
    assert_eq!(
        serve["link"], "https://login.tailscale.com/f/serve?node=nExample1",
        "{serve}"
    );
    assert_eq!(engine.gateway()["enabled"], false);
    assert!(!site.socket().exists(), "the socket bound for it went");
}

/// Review I1: a `serve` that waits for the user to enable Serve is cut at 10 s, and what it
/// printed until then still gives the section its link.
#[test]
fn a_serve_that_waits_for_serve_to_be_enabled_gives_its_link_at_10_s() {
    let site = Site::new();
    site.tailnet
        .serve_allowed(false)
        .refusal(Refusal::StdoutHang);
    let mut engine = site.engine();
    let started = Instant::now();

    let reply = engine.call(json!({"type": "remote.on"}));

    let took = started.elapsed();
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert!(
        took >= Duration::from_secs(10) && took < Duration::from_secs(25),
        "{took:?}"
    );
    assert_eq!(
        engine.gateway()["tailscale"]["serve"]["link"],
        "https://login.tailscale.com/f/serve?node=nExample1"
    );
    assert_eq!(engine.gateway()["enabled"], false);
}

/// Review I2: the socket is bound before `serve` names it; one that cannot be made stops the
/// turn-on with nothing changed in Tailscale.
#[cfg(unix)]
#[test]
fn a_socket_that_cannot_be_made_stops_the_turn_on() {
    let site = Site::new();
    std::fs::write(site.data.join("remote"), "a file, not a folder").unwrap();
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("cannot make its socket") && message.contains("Nothing changed"),
        "{message}"
    );
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
    assert_eq!(engine.gateway()["enabled"], false);
}

/// D11: a `tailscale` that hangs is cut at 10 s: the turn-on answers, it does not wait.
#[cfg(unix)]
#[test]
fn a_tailscale_that_hangs_times_out_in_10_s() {
    use std::os::unix::fs::PermissionsExt as _;
    let site = Site::new();
    let program = site.data.join("hangs");
    std::fs::write(&program, "#!/bin/sh\nexec /bin/sleep 600\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut engine = site.engine_with(&program);
    let started = Instant::now();

    let reply = engine.call(json!({"type": "remote.on"}));

    let took = started.elapsed();
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert!(
        reply["error"]["message"].as_str().unwrap().contains("10 s"),
        "{reply}"
    );
    assert!(
        took >= Duration::from_secs(10) && took < Duration::from_secs(20),
        "{took:?}"
    );
}

/// D14, ruling of Task 11: `remote.check` reads Tailscale while the Remote HUD is off; it
/// shows stopped, then signed out with Tailscale's sign-in address, then running.
#[test]
fn the_view_shows_stopped_and_needs_login() {
    let site = Site::new();
    let mut engine = site.engine();

    site.tailnet.stopped();
    let reply = engine.call(json!({"type": "remote.check"}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        engine.gateway()["tailscale"]["state"],
        json!({"kind": "stopped"})
    );

    site.tailnet.logged_out();
    engine.call(json!({"type": "remote.check"}));
    assert_eq!(
        engine.gateway()["tailscale"]["state"],
        json!({"kind": "needsLogin", "url": "https://login.tailscale.com/a/example"})
    );

    site.tailnet.login("user@example.invalid");
    engine.call(json!({"type": "remote.check"}));
    assert_eq!(engine.gateway()["tailscale"]["state"]["kind"], "running");
    assert_eq!(engine.gateway()["enabled"], false);
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
}

/// D14: a turn-on while Tailscale is stopped is `invalid` with the line to start it.
#[test]
fn remote_on_while_tailscale_is_stopped_is_invalid() {
    let site = Site::new();
    site.tailnet.stopped();
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("stopped"),
        "{reply}"
    );
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
}

/// D11: a release engine refuses both Tailscale flags (exit 2, the flag named).
#[test]
fn a_release_engine_refuses_the_tailscale_flags() {
    for flag in ["--tailscale-program", "--tailscale-peer-pid"] {
        let data = TempDir::new().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"))
            .args(["serve", "--data-dir"])
            .arg(data.path())
            .args([flag, "/nowhere"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(2), "{flag}: {stderr}");
        assert!(stderr.contains(&format!("{flag} needs --dev")), "{stderr}");
    }
}

/// D1: the socket's folder is the user's only.
#[cfg(unix)]
#[test]
fn the_socket_folder_is_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let site = Site::new();
    let mut engine = site.engine();

    engine.turn_on();
    engine.snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true);

    let deadline = Instant::now() + READ_TIMEOUT;
    while !site.socket().exists() {
        assert!(Instant::now() < deadline, "no socket");
        thread::sleep(Duration::from_millis(20));
    }
    let mode = std::fs::metadata(site.data.join("remote"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// D1: the socket goes when the gateway stops.
#[cfg(unix)]
#[test]
fn the_socket_goes_when_the_gateway_stops() {
    let site = Site::new();
    let mut engine = site.engine();
    engine.turn_on();
    let deadline = Instant::now() + READ_TIMEOUT;
    while !site.socket().exists() {
        assert!(Instant::now() < deadline, "no socket");
        thread::sleep(Duration::from_millis(20));
    }

    engine.call(json!({"type": "remote.off"}));

    let deadline = Instant::now() + READ_TIMEOUT;
    while site.socket().exists() {
        assert!(Instant::now() < deadline, "the socket stayed");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Task 7's review: a Funnel that comes on 443 while Jarvis serves turns Jarvis's handler off
/// at the next read, and the section says why. (The 60 s read and `remote.check` are the same
/// read.)
#[test]
fn a_funnel_over_jarvis_turns_jarvis_off() {
    let site = Site::new();
    let mut engine = site.engine();
    engine.turn_on();

    site.tailnet.funnel(true);
    let reply = engine.call(json!({"type": "remote.check"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes().last(), Some(&off_argv()));
    assert_eq!(site.handlers(), Vec::<(String, String)>::new());
    // Review Minor 2: the gateway goes off too, so the switch and the store agree.
    assert_eq!(engine.gateway()["enabled"], false);
    assert_eq!(
        engine.gateway()["tailscale"]["serve"],
        json!({"kind": "failed",
            "reason": "Tailscale Funnel is on for port 443. Jarvis stays off the public internet.",
            "link": null, "command": null})
    );
}

/// Final review I1: the user's `tailscale funnel --bg 3000` puts the user's handler at `/` of
/// 443 and turns Funnel on. The next read runs no off (the handler is the user's), shows the
/// Funnel line, and turns the gateway off.
#[test]
fn a_funnel_over_the_users_handler_runs_no_off() {
    let site = Site::new();
    let mut engine = site.engine();
    engine.turn_on();
    let writes = site.serve_writes();

    site.tailnet.user_handler(443, "/", "http://127.0.0.1:3000");
    site.tailnet.funnel(true);
    let reply = engine.call(json!({"type": "remote.check"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes(), writes);
    assert_eq!(
        site.handlers(),
        [("/".to_owned(), "http://127.0.0.1:3000".to_owned())]
    );
    assert_eq!(engine.gateway()["enabled"], false);
    assert_eq!(
        engine.gateway()["tailscale"]["serve"]["reason"],
        "Tailscale Funnel is on for port 443. Jarvis stays off the public internet."
    );
}

/// Final review I1: `remote.off` under a Funnel with the user's handler at `/` runs no off.
#[test]
fn remote_off_under_a_funnel_over_the_users_handler_runs_nothing() {
    let site = Site::new();
    let mut engine = site.engine();
    engine.turn_on();
    let writes = site.serve_writes();

    site.tailnet.user_handler(443, "/", "http://127.0.0.1:3000");
    site.tailnet.funnel(true);
    let reply = engine.call(json!({"type": "remote.off"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes(), writes);
    assert_eq!(
        site.handlers(),
        [("/".to_owned(), "http://127.0.0.1:3000".to_owned())]
    );
}

/// D7: a Funnel on 443 stops the turn-on: Jarvis is never on a public Funnel.
#[test]
fn remote_on_under_a_funnel_changes_nothing() {
    let site = Site::new();
    site.tailnet.funnel(true);
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.on"}));

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Funnel"),
        "{reply}"
    );
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
}

/// D9: an engine that starts with the Remote HUD on reads Tailscale, and shows Jarvis's
/// handler on.
#[test]
fn an_engine_that_starts_on_reads_tailscale() {
    let site = Site::new();
    {
        let mut engine = site.engine();
        engine.turn_on();
    }
    let path = TempDir::new().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"))
        .arg("serve")
        .arg("--data-dir")
        .arg(&site.data)
        .arg("--web-root")
        .arg(&site.web)
        .arg("--wsl-program")
        .arg(path.path().join("wsl.exe"))
        .args(["--dev", "--tailscale-program"])
        .arg(fake_tailscale().unwrap())
        .env_remove("RUST_LOG")
        .env("HOME", path.path())
        .env("PATH", path.path())
        // No shell to ask (issue #24): the helper's own `PATH`, this one, is the one searched.
        .env("SHELL", "/bin/false")
        .env(STATE_ENV, site.tailnet.state_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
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
    let mut engine = Engine {
        stdin: child.stdin.take(),
        child,
        lines,
        snapshot: Value::Null,
        reqs: 0,
    };
    engine.call(json!({"type": "hello", "protocol": PROTOCOL_VERSION}));

    engine.snapshot_where(|snapshot| {
        snapshot["gateway"]["tailscale"]["serve"] == json!({"kind": "on", "url": SERVED})
    });
}

/// Task 15: an engine that starts with the Remote HUD off removes Jarvis's own handler, the one
/// a cut-off engine left in Tailscale (here its old loopback one: the port the store holds),
/// once the store shows the Remote HUD was ever on (final review, Task 15 M1). The user's
/// handler at another path stays. `remote.check` runs after the start's removal on the one
/// Tailscale task, so its reply says the removal is done.
#[test]
fn an_engine_that_starts_off_removes_jarviss_own_leftover_handler() {
    let site = Site::new();
    let mut first = site.engine();
    first.turn_on();
    let off = first.call(json!({"type": "remote.off"}));
    assert_eq!(off["ok"], true, "{off}");
    drop(first);
    let before = site.serve_writes().len();
    site.tailnet
        .user_handler(443, "/", &format!("http://127.0.0.1:{}", site.port))
        .user_handler(443, "/notes", "http://127.0.0.1:3000");
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.check"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes()[before..], [off_argv()]);
    assert_eq!(
        site.handlers(),
        [("/notes".to_owned(), "http://127.0.0.1:3000".to_owned())]
    );
    assert_eq!(engine.gateway()["tailscale"]["serve"]["kind"], "off");
}

/// Final review, Task 15 M1: in a store that never turned the Remote HUD on, a handler at `/`
/// that proxies to the gateway's port is the user's own: the start leaves it.
#[test]
fn an_engine_that_never_served_leaves_a_handler_on_its_port() {
    let site = Site::new();
    drop(site.engine());
    let users = format!("http://127.0.0.1:{}", site.port);
    site.tailnet.user_handler(443, "/", &users);
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.check"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
    assert_eq!(site.handlers(), [("/".to_owned(), users)]);
}

/// Task 15: a handler at `/` that is not Jarvis's stays at the start, and no `serve` call
/// changes Tailscale.
#[test]
fn an_engine_that_starts_off_leaves_the_users_handler_at_root() {
    let site = Site::new();
    drop(site.engine());
    site.tailnet.user_handler(443, "/", "http://127.0.0.1:3000");
    let mut engine = site.engine();

    let reply = engine.call(json!({"type": "remote.check"}));

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(site.serve_writes(), Vec::<Vec<String>>::new());
    assert_eq!(site.handlers().len(), 1);
}

/// `GET /` through the fake's proxy: the body.
#[cfg(unix)]
fn get_index(port: u16) -> String {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(READ_TIMEOUT)).unwrap();
    write!(
        stream,
        "GET / HTTP/1.1\r\nHost: desk.tail-example.invalid\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    text
}
