//! The fake Tailscale (`fake-tailscale`, D16) for the engine's tests and the gateway e2e: its
//! state file, what its CLI prints from it, and [`FakeTailnet`], a test's handle on that file.
//!
//! The state is one JSON file, named by `FAKE_TAILSCALE_STATE` ([`State`]; a file that does not
//! exist yet is [`State::default`]: running, logged in, not tagged, Serve allowed). Beside it the
//! fake keeps `argv.log` (each call's argv, one JSON array a line), `peer.pid` (the pid of the
//! proxy it started last: the engine's `--tailscale-peer-pid`, D1) and `proxy-<port>.log` (a
//! proxy's stderr). `status --json` answers with the shape of `fixtures/tailscale/` (T2) and the
//! state's values; `serve status --json` with T6's. Every value is invented (`.invalid`).

#![expect(
    clippy::unwrap_used,
    reason = "test set-up: a failed step of FakeTailnet ends the test, as an unwrap in it would"
)]

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The variable that names the fake's state file.
pub const STATE_ENV: &str = "FAKE_TAILSCALE_STATE";
/// Each call's argv, one JSON array a line, beside the state file.
pub const ARGV_LOG: &str = "argv.log";
/// The pid of the proxy the fake started last, beside the state file (D1's peer pid).
pub const PEER_PID: &str = "peer.pid";
/// A request header the proxy turns into `Tailscale-User-Login` (absent: no login, as from a
/// tagged source).
pub const LOGIN_HEADER: &str = "x-fake-tailnet-login";
/// A request header the proxy puts in `X-Forwarded-For` instead of the request's own source,
/// so a test can be "the desktop itself".
pub const SOURCE_HEADER: &str = "x-fake-tailnet-source";
/// The argv word of the proxy role, which `serve --bg` starts.
pub const PROXY_FORM: &str = "__proxy";
/// The HTTPS port of Jarvis's handler (D8).
pub const JARVIS_PORT: u16 = 443;

/// `status --json`'s base: the running sample, whose values the state replaces (T2).
const STATUS_SAMPLE: &str = include_str!("../../fixtures/tailscale/status-running.json");

/// What `serve --bg` prints when Serve is not enabled on the tailnet (T7, assumed), to stderr,
/// before its exit 1.
#[must_use]
pub fn serve_not_enabled(node_id: &str) -> String {
    format!(
        "Serve is not enabled on your tailnet.\nTo enable, visit:\n\n         https://login.tailscale.com/f/serve?node={node_id}\n"
    )
}

/// The fake tailnet as the state file holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    /// `Running`, `Stopped` or `NeedsLogin` (T2's `BackendState` words).
    pub backend_state: String,
    /// The desktop's own login (`User[<Self.UserID>].LoginName`).
    pub login: String,
    /// Whether the desktop's node has a tag (`Self.Tags`).
    pub tagged: bool,
    /// `Self.ID`, the node of Serve's enable link.
    pub node_id: String,
    /// `Self.DNSName`, with its trailing dot.
    pub dns_name: String,
    /// The desktop's own Tailscale addresses (`Self.TailscaleIPs`).
    pub ips: Vec<String>,
    /// Whether the tailnet lets this node serve (else `serve --bg` fails as T7).
    pub serve_allowed: bool,
    /// The serve handlers: HTTPS port, then path, then target (`unix:<path>` or `http://…`).
    pub handlers: BTreeMap<u16, BTreeMap<String, String>>,
    /// The running proxy of each HTTPS port that has handlers.
    pub proxies: BTreeMap<u16, Proxy>,
    /// Whether Funnel is on for port 443 (`AllowFunnel`, T6): set by a test only, as the user
    /// would turn it on (the fake's CLI has no `funnel` command).
    pub funnel: bool,
    /// How `serve --bg` refuses while Serve is not allowed: [`Refusal::Stderr`] (T7 as the
    /// brief assumed it), or as the real CLI's `enableFeatureInteractive` does (review I1).
    pub refusal: Refusal,
}

/// How the fake's `serve --bg` refuses while Serve is not allowed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// T7's lines on stderr, then exit 1.
    #[default]
    Stderr,
    /// The lines on stdout, then exit 0: the real CLI when control says not to wait.
    StdoutExit0,
    /// The lines on stdout, then it waits (for the user to enable Serve) and never ends by
    /// itself: the real CLI when control says to wait.
    StdoutHang,
}

/// A proxy role of the fake: its loopback port and its pid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proxy {
    pub port: u16,
    pub pid: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            backend_state: "Running".to_owned(),
            login: "user@example.invalid".to_owned(),
            tagged: false,
            node_id: "nExample1".to_owned(),
            dns_name: "desk.tail-example.invalid.".to_owned(),
            ips: vec!["100.64.0.1".to_owned(), "fd7a:115c:a1e0::1".to_owned()],
            serve_allowed: true,
            handlers: BTreeMap::new(),
            proxies: BTreeMap::new(),
            funnel: false,
            refusal: Refusal::Stderr,
        }
    }
}

impl State {
    /// The state at `path`; the default when the file does not exist yet.
    ///
    /// # Errors
    /// The file could not be read or is not a state.
    pub fn read(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Applies `change` to the state at `path` and writes it back, one writer at a time (a lock
    /// file beside it); a reader sees the old file or the new one, never a part (a rename).
    ///
    /// # Errors
    /// The lock, the read or the write failed.
    pub fn update<T>(path: &Path, change: impl FnOnce(&mut Self) -> T) -> io::Result<T> {
        let lock_file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(sibling(path, ".lock"))?;
        let mut lock = fd_lock::RwLock::new(lock_file);
        let _held = lock.write()?;
        let mut state = Self::read(path)?;
        let answer = change(&mut state);
        let fresh = sibling(path, &format!(".{}.tmp", std::process::id()));
        let text = serde_json::to_string_pretty(&state).map_err(io::Error::other)?;
        File::create(&fresh)?.write_all(text.as_bytes())?;
        fs::rename(&fresh, path)?;
        Ok(answer)
    }

    /// The DNS name without its trailing dot: the host of serve's address.
    #[must_use]
    pub fn host(&self) -> &str {
        self.dns_name.trim_end_matches('.')
    }

    /// The target of the handler that serves `path` on HTTPS port `https`: the longest
    /// handler path that `path` starts with.
    #[must_use]
    pub fn handler_for(&self, https: u16, path: &str) -> Option<&str> {
        self.handlers
            .get(&https)?
            .iter()
            .filter(|(mount, _)| path.starts_with(mount.as_str()))
            .max_by_key(|(mount, _)| mount.len())
            .map(|(_, target)| target.as_str())
    }

    /// `tailscale status --json`: the shape of `fixtures/tailscale/` (T2), the state's values.
    #[must_use]
    pub fn status_json(&self) -> Value {
        let running = self.backend_state == "Running";
        let needs_login = self.backend_state == "NeedsLogin";
        let host = self.host();
        let (first_label, suffix) = host.split_once('.').unwrap_or((host, ""));
        let mut status: Value = serde_json::from_str(STATUS_SAMPLE).unwrap_or_else(|_| json!({}));
        status["BackendState"] = json!(self.backend_state);
        status["HaveNodeKey"] = json!(!needs_login);
        status["AuthURL"] = json!(if needs_login {
            "https://login.tailscale.com/a/example"
        } else {
            ""
        });
        status["TailscaleIPs"] = if running { json!(self.ips) } else { json!([]) };
        status["MagicDNSSuffix"] = json!(suffix);
        status["CurrentTailnet"]["MagicDNSSuffix"] = json!(suffix);
        status["CertDomains"] = json!([host]);
        let me = &mut status["Self"];
        me["ID"] = json!(self.node_id);
        me["HostName"] = json!(first_label);
        me["DNSName"] = json!(self.dns_name);
        me["TailscaleIPs"] = json!(self.ips);
        me["AllowedIPs"] = json!(
            self.ips
                .iter()
                .map(|ip| format!("{ip}/{}", if ip.contains(':') { 128 } else { 32 }))
                .collect::<Vec<_>>()
        );
        me["Online"] = json!(running);
        if self.tagged {
            me["Tags"] = json!(["tag:server"]);
        }
        let user = me["UserID"].to_string();
        status["User"][user]["LoginName"] = json!(self.login);
        status
    }

    /// `tailscale serve status --json` (T6): `{}` with no handler.
    #[must_use]
    pub fn serve_status_json(&self) -> Value {
        let ports = self.handlers.iter().filter(|(_, paths)| !paths.is_empty());
        let mut tcp = serde_json::Map::new();
        let mut web = serde_json::Map::new();
        for (port, paths) in ports {
            tcp.insert(port.to_string(), json!({ "HTTPS": true }));
            let handlers: serde_json::Map<String, Value> = paths
                .iter()
                .map(|(path, target)| (path.clone(), json!({ "Proxy": target })))
                .collect();
            web.insert(
                format!("{}:{port}", self.host()),
                json!({ "Handlers": handlers }),
            );
        }
        let mut status = if tcp.is_empty() {
            json!({})
        } else {
            json!({ "TCP": tcp, "Web": web })
        };
        if self.funnel {
            status["AllowFunnel"] = json!({ format!("{}:{JARVIS_PORT}", self.host()): true });
        }
        status
    }
}

/// `<path><suffix>`: a file beside the state file.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The built `fake-tailscale` binary, built once per test process, as
/// [`crate::reviewer::fake_reviewer`] builds its fake.
///
/// # Errors
/// The build failed or named no executable: the reason, cargo's output with it.
pub fn fake_tailscale() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT
        .get_or_init(|| crate::claude::build_bin("fake-tailscale"))
        .clone()
}

/// A test's fake tailnet: the state file in its folder, which the fake reads at each call (set
/// `FAKE_TAILSCALE_STATE` to [`FakeTailnet::state_path`]). A setter changes the file at once,
/// so a test may change the tailnet between two calls. Dropping it stops the fake's proxies.
/// A step that fails panics, as an `unwrap` in the test would.
#[derive(Debug)]
pub struct FakeTailnet {
    state: PathBuf,
}

#[expect(
    clippy::must_use_candidate,
    reason = "a setter is called for its write to the state file; its `&Self` only chains"
)]
impl FakeTailnet {
    /// A running tailnet, logged in as `user@example.invalid`, not tagged, Serve allowed, no
    /// handler; its state file `<dir>/tailscale.json`.
    ///
    /// # Panics
    /// The state file could not be written.
    #[must_use]
    pub fn new(dir: &Path) -> Self {
        let state = dir.join("tailscale.json");
        State::update(&state, |current| *current = State::default()).unwrap();
        Self { state }
    }

    /// The state file (the value of `FAKE_TAILSCALE_STATE`).
    #[must_use]
    pub fn state_path(&self) -> &Path {
        &self.state
    }

    /// The file that holds the proxy's pid (`--tailscale-peer-pid`).
    #[must_use]
    pub fn peer_pid_file(&self) -> PathBuf {
        self.folder().join(PEER_PID)
    }

    /// The state as the file holds it now.
    ///
    /// # Panics
    /// The state file could not be read.
    #[must_use]
    pub fn state(&self) -> State {
        State::read(&self.state).unwrap()
    }

    /// Each call's argv so far, in order.
    ///
    /// # Panics
    /// A line of the log is not an argv.
    #[must_use]
    pub fn argv_log(&self) -> Vec<Vec<String>> {
        crate::claude::log_lines(&self.folder().join(ARGV_LOG))
            .into_iter()
            .map(|line| serde_json::from_value(line).unwrap())
            .collect()
    }

    /// Logged in as `login`, running.
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn login(&self, login: &str) -> &Self {
        self.change(|state| {
            login.clone_into(&mut state.login);
            "Running".clone_into(&mut state.backend_state);
        })
    }

    /// Logged out (`NeedsLogin`).
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn logged_out(&self) -> &Self {
        self.change(|state| "NeedsLogin".clone_into(&mut state.backend_state))
    }

    /// The node tagged (`Self.Tags`) or not.
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn tagged(&self, tagged: bool) -> &Self {
        self.change(|state| state.tagged = tagged)
    }

    /// Tailscale stopped (`Stopped`).
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn stopped(&self) -> &Self {
        self.change(|state| "Stopped".clone_into(&mut state.backend_state))
    }

    /// Funnel on for port 443 or not (T6's `AllowFunnel`), as the user turns it on.
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn funnel(&self, on: bool) -> &Self {
        self.change(|state| state.funnel = on)
    }

    /// A handler of the user's at `path` of HTTPS port `https`, as the user's own `serve`
    /// makes it (no proxy runs for it).
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn user_handler(&self, https: u16, path: &str, target: &str) -> &Self {
        self.change(|state| {
            state
                .handlers
                .entry(https)
                .or_default()
                .insert(path.to_owned(), target.to_owned());
        })
    }

    /// How `serve --bg` refuses while Serve is not allowed (review I1).
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn refusal(&self, refusal: Refusal) -> &Self {
        self.change(|state| state.refusal = refusal)
    }

    /// Serve enabled on the tailnet or not (T7).
    ///
    /// # Panics
    /// The state file could not be written.
    pub fn serve_allowed(&self, allowed: bool) -> &Self {
        self.change(|state| state.serve_allowed = allowed)
    }

    /// The loopback port of the proxy of Jarvis's HTTPS port (443, D8), while one runs.
    #[must_use]
    pub fn proxy_port(&self) -> Option<u16> {
        self.proxy_port_of(JARVIS_PORT)
    }

    /// The loopback port of the proxy of HTTPS port `https`, while one runs.
    #[must_use]
    pub fn proxy_port_of(&self, https: u16) -> Option<u16> {
        self.state().proxies.get(&https).map(|proxy| proxy.port)
    }

    fn change(&self, change: impl FnOnce(&mut State)) -> &Self {
        State::update(&self.state, change).unwrap();
        self
    }

    fn folder(&self) -> &Path {
        self.state.parent().unwrap_or(Path::new("."))
    }
}

impl Drop for FakeTailnet {
    fn drop(&mut self) {
        if let Ok(state) = State::read(&self.state) {
            for proxy in state.proxies.values() {
                stop_proxy(proxy.pid);
            }
        }
    }
}

/// Whether `pid` is a running proxy role of the fake (`fake-tailscale __proxy`), so a pid the
/// system gave to another process since is never stopped.
#[must_use]
pub fn is_proxy(pid: u32) -> bool {
    crate::workers::command_line(pid)
        .is_some_and(|command| command.contains("fake-tailscale") && command.contains(PROXY_FORM))
}

/// SIGTERMs `pid` when it is a proxy of the fake.
#[cfg(unix)]
pub fn stop_proxy(pid: u32) {
    let Some(raw) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return;
    };
    if is_proxy(pid) {
        rustix::process::kill_process(raw, rustix::process::Signal::TERM).ok();
    }
}

/// Another OS: a proxy ends by itself within a second once its port is off or its state file
/// is gone.
#[cfg(not(unix))]
pub fn stop_proxy(_pid: u32) {}
