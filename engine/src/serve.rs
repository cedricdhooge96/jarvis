//! `serve`: lock the data folder, open or seed the store, start the hosts' helpers, and speak
//! the protocol on stdio until stdin ends. Each way it can stop has its exit code.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use fd_lock::RwLock;
use thiserror::Error;
use url::Host;

use crate::domain::InboxId;
use crate::gateway::{self, GatewayOptions};
use crate::github::{GITHUB_API, GithubClient, GithubOptions, Url};
use crate::host::{HelpersDir, Hosts, HostsOptions};
use crate::protocol::PROTOCOL_VERSION;
use crate::stdio::{self, Config, Sources};
use crate::store::{Fixture, SEEDED_INBOX_FILE, Store, StoreError, SystemClock};
use crate::tailnet::CliTailnet;
use crate::work::BoardRunner;

/// The file a running engine holds a write lock on, in its data folder.
const LOCK_FILE: &str = "engine.lock";
/// How many host events may wait for the actor before a supervisor waits.
const HOST_EVENT_QUEUE: usize = 64;

/// How `serve` was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeOptions {
    /// The folder of `store.json`, `assets/` and `engine.lock`.
    pub data_dir: PathBuf,
    /// The helper builds installed onto a `wsl` or `ssh` host whose helper is not this build (the
    /// folder the shell bundles); the default holds none, which leaves such a host out of date.
    pub helpers_dir: HelpersDir,
    /// The built HUD the gateway serves (`--web-root`, the bundle's `web` resource); without
    /// one, turning the gateway on shows "no web root" and nothing listens.
    pub web_root: Option<PathBuf>,
    /// A fixture to write into the folder first, replacing the store there.
    pub seed: Option<PathBuf>,
    /// Accept `dev.apply`.
    pub dev: bool,
    /// The protocol to claim instead of [`PROTOCOL_VERSION`], to provoke "out of date".
    /// Only with `dev`.
    pub protocol_override: Option<u32>,
    /// The `wsl.exe` to list the WSL distros and start a `wsl` host's helper with
    /// (`--wsl-program`): a test's stub, so no test boots the machine's own WSL; none is
    /// [`crate::host::wsl::WSL_EXE`].
    pub wsl_program: Option<PathBuf>,
    /// The GitHub API to call instead of [`GITHUB_API`] (a fake's). Only with `dev`.
    pub github_url: Option<Url>,
    /// The floor of the GitHub poll in place of [`crate::domain::MIN_POLL`] (`--github-poll-floor`,
    /// whole seconds): a probe follows another sooner, so an e2e spec does not wait a minute for
    /// one. Only with `dev` and a loopback `github_url` (Ruling B-T10b, amended 2026-11-29). The
    /// engine takes a loopback address to be the fake GitHub, but a loopback proxy to the real
    /// one (the merge try's reviewer proxy) passes the same check: the e2e harness is what
    /// pairs the flag with the fake's own URL only (`withShortPoll`).
    pub github_poll_floor: Option<Duration>,
    /// Log GitHub mutations instead of sending them (D14). Only with `dev`.
    pub write_guard: bool,
    /// The download base an install from Jarvis takes in place of the official installers'
    /// addresses (`--install-base`, the fake installer's; user-flow P5). Only with `dev`, and a
    /// release helper refuses it too.
    pub install_base: Option<Url>,
    /// The `tailscale` program to run instead of searching for one (`--tailscale-program`,
    /// `fake-tailscale` in the tests; user-flow P6, D11): a path that is not there is no
    /// Tailscale. Only with `dev`.
    pub tailscale_program: Option<PathBuf>,
    /// The file that holds the one pid that counts as Tailscale's on the Tailscale-only
    /// channel (`--tailscale-peer-pid`, the fake's proxy writes it; D1, read at each join). Only
    /// with `dev`.
    pub tailscale_peer_pid: Option<PathBuf>,
}

/// Why `serve` stopped. Each variant has its exit code; see the [`ExitCode`] conversion.
#[derive(Debug, Error)]
pub enum ServeError {
    /// The command line is wrong (exit 2).
    #[error("usage: {0}")]
    Usage(String),
    /// The shell's `hello` named another protocol (exit 3).
    #[error("protocol mismatch: the engine speaks {engine}, the shell {shell}")]
    ProtocolMismatch {
        /// The protocol the engine speaks.
        engine: u32,
        /// The protocol the shell named.
        shell: u32,
    },
    /// `store.json` is corrupt or of another schema; it is left as it is (exit 4).
    #[error("the store file is unreadable: {}: {reason}", .path.display())]
    Unreadable {
        /// The file.
        path: PathBuf,
        /// Why it cannot be read.
        reason: String,
    },
    /// Another engine holds the data folder's lock (exit 5).
    #[error("the data folder is in use by another engine: {}", .0.display())]
    Locked(PathBuf),
    /// Any other I/O error (exit 1).
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<&ServeError> for ExitCode {
    fn from(error: &ServeError) -> Self {
        Self::from(match error {
            ServeError::Usage(_) => 2,
            ServeError::ProtocolMismatch { .. } => 3,
            ServeError::Unreadable { .. } => 4,
            ServeError::Locked(_) => 5,
            ServeError::Io(_) => 1,
        })
    }
}

impl From<StoreError> for ServeError {
    /// Opening or seeding the store fails only with `Unreadable`, `Io` or `Invalid`
    /// (a seed that repeats an inbox id or holds an inbox doc that does not validate); the
    /// request-only variants become `Io`.
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Unreadable { path, reason } => Self::Unreadable { path, reason },
            StoreError::Io(error) => Self::Io(error),
            StoreError::Invalid(reason) => Self::Usage(format!("the seed is invalid: {reason}")),
            other => Self::Io(io::Error::other(other)),
        }
    }
}

/// Serves the store in `opts.data_dir` on stdin and stdout until stdin ends.
///
/// The data folder's lock is taken before the store is opened, so a second engine never
/// touches a folder in use, and held until `serve` returns. The OS drops it when the process
/// dies, however it dies.
///
/// # Errors
/// See [`ServeError`]: each variant is one way the engine stops, with its exit code.
pub async fn serve(opts: ServeOptions) -> Result<(), ServeError> {
    let protocol = match (opts.protocol_override, opts.dev) {
        (None, _) => PROTOCOL_VERSION,
        (Some(protocol), true) => protocol,
        (Some(_), false) => return Err(ServeError::Usage("--protocol needs --dev".to_owned())),
    };
    if !opts.dev {
        if opts.github_url.is_some() {
            return Err(ServeError::Usage("--github-url needs --dev".to_owned()));
        }
        if opts.write_guard {
            return Err(ServeError::Usage("--write-guard needs --dev".to_owned()));
        }
        if opts.install_base.is_some() {
            return Err(ServeError::Usage("--install-base needs --dev".to_owned()));
        }
        if opts.tailscale_program.is_some() {
            return Err(usage("--tailscale-program needs --dev"));
        }
        if opts.tailscale_peer_pid.is_some() {
            return Err(usage("--tailscale-peer-pid needs --dev"));
        }
        // Issue #15: only a debug engine writes a fixture into its folder.
        if opts.seed.is_some() {
            return Err(usage("--seed needs --dev"));
        }
    }
    // Refused before the data folder is touched, like the seams above.
    let github_options = github_options(&opts)?;
    let dir = &opts.data_dir;
    fs::create_dir_all(dir)?;

    let lock_path = dir.join(LOCK_FILE);
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    let mut lock = RwLock::new(lock_file);
    // `try_write`, never `write`: a second engine must fail now, not wait for the first.
    let _guard = lock.try_write().map_err(|error| match error.kind() {
        ErrorKind::WouldBlock => ServeError::Locked(lock_path.clone()),
        _ => ServeError::Io(error),
    })?;

    let mut store = match &opts.seed {
        Some(seed) => Store::seed(dir, read_fixture(seed)?)?,
        None => Store::open(dir, Arc::new(SystemClock))?,
    };
    if !opts.dev {
        set_aside_seeded(&mut store, dir)?;
    }
    tracing::info!(data_dir = %dir.display(), rev = store.rev(), protocol, "serving");
    let config = Config {
        dev: opts.dev,
        protocol,
        write_guard: opts.write_guard,
    };
    let (host_tx, host_events) = tokio::sync::mpsc::channel(HOST_EVENT_QUEUE);
    let hosts = Hosts::with_options(store.hosts().as_slice().to_vec(), host_tx, {
        let defaults = HostsOptions::default();
        HostsOptions {
            helpers_dir: opts.helpers_dir.clone(),
            wsl_program: opts
                .wsl_program
                .clone()
                .unwrap_or(defaults.wsl_program.clone()),
            install_base: opts.install_base.as_ref().map(ToString::to_string),
            // The helpers record their calls under this owner and stop a dead helper's.
            owner: Some(crate::host::owner_of(dir)),
            ..defaults
        }
    });
    let github = github_client(&opts, &hosts, github_options)?;
    let sources = Sources {
        github: github.state(),
        runner: Arc::new(BoardRunner::new(github, hosts.tokens())),
        hosts,
        host_events,
        tailnet: Arc::new(CliTailnet::new(opts.tailscale_program.clone())),
    };
    let gateway_options = GatewayOptions {
        web_root: opts.web_root.clone(),
        protocol,
        peer_pid_file: opts.tailscale_peer_pid.clone(),
    };
    // The gateway's task ends with the runtime, as the engine does on stdin's end.
    stdio::run_with_gateway(
        store,
        sources,
        config,
        tokio::io::stdin(),
        tokio::io::stdout(),
        move |link| {
            tokio::spawn(gateway::run(link, gateway_options));
        },
    )
    .await
}

/// A release engine's start (issue #15, `domain::seeded`): the inbox docs a debug engine's
/// `--seed` wrote go out of the inbox before the actor reads it, into `seeded-inbox.json`,
/// said once here (a doc set aside never comes back), and the test data card is asked while
/// the seed's Items, Questions or batches are there.
fn set_aside_seeded(store: &mut Store, dir: &Path) -> Result<(), ServeError> {
    let set_aside = store.set_aside_seeded()?;
    if !set_aside.docs.is_empty() {
        let docs: Vec<&str> = set_aside.docs.iter().map(InboxId::as_str).collect();
        tracing::warn!(
            docs = %docs.join(", "),
            file = %dir.join(SEEDED_INBOX_FILE).display(),
            "set aside the inbox docs a debug build's --seed wrote; they are test data"
        );
    }
    if set_aside.asked {
        tracing::warn!(
            "this data folder holds a debug build's test data: the HUD asks to remove it"
        );
    }
    Ok(())
}

/// The one GitHub client, with its token from the hosts. It sends nothing until called, and
/// one that cannot start is the state `unreachable`, not a stop.
fn github_client(
    opts: &ServeOptions,
    hosts: &Hosts,
    options: GithubOptions,
) -> Result<GithubClient, ServeError> {
    let base = match &opts.github_url {
        Some(url) => url.clone(),
        None => Url::parse(GITHUB_API).map_err(io::Error::other)?,
    };
    if opts.github_url.is_some() || opts.write_guard {
        tracing::info!(base = %base, write_guard = opts.write_guard, "github dev seams");
    }
    Ok(GithubClient::new(
        base,
        Arc::new(hosts.tokens()),
        Arc::new(SystemClock),
        options,
    ))
}

/// The client's options. The poll floor is lowered only for a debug engine (`--dev`) whose
/// `--github-url` is a loopback address (Ruling B-T10b, amended 2026-11-29). That bounds the flag
/// to a debug engine and a local server, not to the fake GitHub: a loopback proxy to the real
/// GitHub would pass it, so the harness alone keeps the flag off such a run.
fn github_options(opts: &ServeOptions) -> Result<GithubOptions, ServeError> {
    let mut options = GithubOptions {
        write_guard: opts.write_guard,
        ..GithubOptions::default()
    };
    if let Some(floor) = opts.github_poll_floor {
        if !opts.dev {
            return Err(usage("--github-poll-floor needs --dev"));
        }
        if !opts.github_url.as_ref().is_some_and(is_loopback) {
            return Err(usage("--github-poll-floor needs a loopback --github-url"));
        }
        options.min_poll = floor;
    }
    Ok(options)
}

/// Whether `url` names this machine: `localhost`, `127.0.0.0/8` or `[::1]`.
fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

fn usage(message: &str) -> ServeError {
    ServeError::Usage(message.to_owned())
}

/// The folder the engine keeps its store in when `--data-dir` is not given:
/// `$XDG_STATE_HOME/jarvis-app`, else `~/.local/state/jarvis-app`, on Linux; the platform's
/// data folder for `dev.jarvis.hud` elsewhere (`dev.jarvis.hud.debug` for a debug build). `None`
/// without a home folder.
#[must_use]
pub fn default_data_dir() -> Option<PathBuf> {
    platform_data_dir()
}

#[cfg(target_os = "linux")]
fn platform_data_dir() -> Option<PathBuf> {
    // The XDG spec ignores a relative path.
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|home| home.is_absolute())
                .map(|home| home.join(".local/state"))
        })?;
    Some(state.join("jarvis-app"))
}

#[cfg(not(target_os = "linux"))]
fn platform_data_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "jarvis", app_folder_name(cfg!(debug_assertions)))
        .map(|dirs| dirs.data_dir().to_owned())
}

/// The application part of the default folder's name off Linux: `hud` (on macOS
/// `dev.jarvis.hud`, the release app's folder), `hud.debug` for a debug build (issue #15), the
/// debug shell's (`shell/src/identity.rs`), so a debug engine never opens the release store.
#[cfg_attr(
    all(target_os = "linux", not(test)),
    expect(
        dead_code,
        reason = "Linux's default folder is the XDG state one; the test runs here"
    )
)]
const fn app_folder_name(debug: bool) -> &'static str {
    if debug { "hud.debug" } else { "hud" }
}

/// A seed fixture. A missing or malformed file is a usage error: it was named on the
/// command line.
fn read_fixture(path: &Path) -> Result<Fixture, ServeError> {
    let text = fs::read_to_string(path).map_err(|error| {
        ServeError::Usage(format!("cannot read the seed {}: {error}", path.display()))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        ServeError::Usage(format!(
            "the seed {} is not a fixture: {error}",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::ExitCode;

    use std::time::Duration;

    use super::{ServeError, ServeOptions, github_options};
    use crate::domain::MIN_POLL;
    use crate::github::Url;
    use crate::host::HelpersDir;
    use crate::store::StoreError;

    const FLOOR: Duration = Duration::from_secs(3);

    fn options(dev: bool, github_url: Option<&str>, floor: Option<Duration>) -> ServeOptions {
        ServeOptions {
            data_dir: PathBuf::from("data"),
            helpers_dir: HelpersDir::default(),
            web_root: None,
            seed: None,
            dev,
            protocol_override: None,
            wsl_program: None,
            github_url: github_url.map(|url| Url::parse(url).unwrap()),
            github_poll_floor: floor,
            write_guard: false,
            install_base: None,
            tailscale_program: None,
            tailscale_peer_pid: None,
        }
    }

    /// The release engine and a plain debug one poll at the real floor.
    #[test]
    fn the_poll_floor_is_a_minute_unless_the_flag_lowers_it() {
        for dev in [false, true] {
            let got = github_options(&options(dev, Some("http://127.0.0.1:9"), None)).unwrap();
            assert_eq!(got.min_poll, MIN_POLL, "dev {dev}");
        }
    }

    /// The flag needs `--dev`, even with a loopback fake.
    #[test]
    fn the_poll_floor_flag_is_refused_without_dev() {
        let error =
            github_options(&options(false, Some("http://127.0.0.1:9"), Some(FLOOR))).unwrap_err();
        assert!(
            matches!(&error, ServeError::Usage(text) if text.contains("--github-poll-floor needs --dev")),
            "{error}"
        );
    }

    /// The flag needs a `--github-url`, and one that is this machine's.
    #[test]
    fn the_poll_floor_flag_is_refused_unless_the_github_url_is_loopback() {
        for url in [
            None,
            Some("https://api.github.com"),
            Some("http://10.0.0.5:8080"),
            Some("http://localhost.example.com:9"),
            Some("http://127.0.0.1.example.com:9"),
            // The host is what follows the `@`, and `::ffff:127.0.0.1` is not `::1`.
            Some("http://localhost@evil.example:9"),
            Some("http://127.0.0.1@evil.example:9"),
            Some("http://[::ffff:127.0.0.1]:9"),
        ] {
            let error = github_options(&options(true, url, Some(FLOOR))).unwrap_err();
            assert!(
                matches!(&error, ServeError::Usage(text) if text.contains("loopback --github-url")),
                "{url:?}: {error}"
            );
        }
    }

    /// `--dev` with a loopback fake takes the floor, whichever way the address is written.
    #[test]
    fn the_poll_floor_flag_lowers_min_poll_for_a_loopback_fake() {
        for url in [
            "http://127.0.0.1:9",
            "http://127.1.2.3:9",
            "http://localhost:9",
            "http://LOCALHOST:9",
            "http://[::1]:9",
        ] {
            let got = github_options(&options(true, Some(url), Some(FLOOR))).unwrap();
            assert_eq!(got.min_poll, FLOOR, "{url}");
        }
    }

    #[test]
    fn each_serve_error_has_its_exit_code() {
        for (error, code) in [
            (ServeError::Usage("x".to_owned()), 2),
            (
                ServeError::ProtocolMismatch {
                    engine: 1,
                    shell: 2,
                },
                3,
            ),
            (
                ServeError::Unreadable {
                    path: PathBuf::from("store.json"),
                    reason: "EOF".to_owned(),
                },
                4,
            ),
            (ServeError::Locked(PathBuf::from("engine.lock")), 5),
            (ServeError::Io(std::io::Error::other("disk")), 1),
        ] {
            assert_eq!(ExitCode::from(&error), ExitCode::from(code), "{error}");
        }
    }

    #[test]
    fn an_unreadable_store_names_its_path_and_the_reason() {
        let error = ServeError::from(StoreError::Unreadable {
            path: PathBuf::from("/d/store.json"),
            reason: "EOF while parsing".to_owned(),
        });
        assert!(
            matches!(&error, ServeError::Unreadable { path, .. } if path.ends_with("store.json"))
        );
        let line = error.to_string();
        assert!(line.contains("/d/store.json"), "{line}");
        assert!(line.contains("EOF while parsing"), "{line}");
    }

    /// Issue #15: a debug engine's default folder is the debug shell's, never the release app's.
    #[test]
    fn a_debug_engine_names_the_debug_apps_folder() {
        assert_eq!(super::app_folder_name(false), "hud");
        assert_eq!(super::app_folder_name(true), "hud.debug");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn default_data_dir_is_under_the_xdg_state_folder() {
        let dir = super::default_data_dir().unwrap();
        assert!(dir.ends_with("jarvis-app"), "{}", dir.display());
    }
}
