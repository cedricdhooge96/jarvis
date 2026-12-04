//! The `jarvis-engine` binary: `--version`; `serve`, the stdio protocol server; and `host`, a
//! host's helper (`host --owner <16 hex>`: the engine's data folder, whose dead helper's
//! calls a new helper stops).

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use jarvis_engine::github::Url;
use jarvis_engine::host::HelpersDir;
use jarvis_engine::serve::{ServeError, ServeOptions, default_data_dir, serve};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

const USAGE: &str = "usage: jarvis-engine --version\n       jarvis-engine serve [--data-dir <dir>] [--helpers-dir <dir>] [--web-root <dir>] [--seed <fixture>] [--dev] [--protocol <n>] [--github-url <url>] [--github-poll-floor <seconds>] [--write-guard] [--wsl-program <path>] [--install-base <url>] [--tailscale-program <path>] [--tailscale-peer-pid <file>]\n       jarvis-engine host [--login-env] [--owner <16 hex characters>]";

/// What the command line asks for.
enum Command {
    Version,
    /// Boxed: the options are most of the enum's size, more so on Windows, whose paths are larger.
    Serve(Box<ServeOptions>),
    Host {
        /// Take the login shell's environment first (`--login-env`: an `ssh` or a `wsl` host's
        /// launcher, issue #24; the local one has the session's own).
        login_env: bool,
        /// `--owner`: whose calls this helper records and whose leftovers it stops (the
        /// first 16 hex characters of the SHA-256 of the engine's data folder path); none
        /// (an old engine): it records and reaps nothing.
        owner: Option<String>,
    },
}

fn main() -> ExitCode {
    // Stdout carries frames only, so logs go to stderr, without colour codes: the shell keeps
    // the stderr lines to show them.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            EnvFilter::builder()
                .with_default_directive(LevelFilter::WARN.into())
                .from_env_lossy(),
        )
        .init();

    match parse(std::env::args_os().skip(1)) {
        Ok(Command::Version) => {
            println!("jarvis-engine {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Serve(opts)) => run(*opts),
        Ok(Command::Host { login_env, owner }) => {
            if login_env {
                apply_login_env();
            }
            host(owner.as_deref())
        }
        Err(error) => fail(&error),
    }
}

fn run(opts: ServeOptions) -> ExitCode {
    // Time drives the hosts' back-off, the controller's first timer.
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(&ServeError::Io(error)),
    };
    let served = runtime.block_on(serve(opts));
    // Tokio reads stdin on a blocking thread that a shutdown would wait for; when the engine
    // stops before stdin ends (exit 3), that wait would never end.
    runtime.shutdown_background();
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

/// Sets what the login shell exports over the environment the helper was started with, never
/// unsetting: the shell started from that one, so only what a profile unset stays behind. A shell
/// that fails or takes too long leaves it all as it was, logged (spec §4.2).
#[cfg(unix)]
fn apply_login_env() {
    use jarvis_engine::helper::login_env;
    let Some(vars) = login_env::read(&login_env::shell(), login_env::TIMEOUT) else {
        return;
    };
    for (key, value) in vars {
        // SAFETY: `set_var` races only another thread's read of the environment, and no other
        // thread exists here: `main` calls this before `host` builds its runtime, the log
        // subscriber starts no thread, and `read` runs on a current-thread runtime with no blocking
        // task, dropped before it returns (`tests/login_env.rs` counts the threads). It panics only
        // on a name that is empty or holds `=`, or a NUL, which `read` leaves out.
        unsafe { std::env::set_var(key, value) };
    }
}

/// An `ssh` host on Windows is phase 4, so no launcher passes the flag there.
#[cfg(not(unix))]
fn apply_login_env() {}

/// The helper: requests on stdin, frames on stdout, exit 0 on stdin EOF and 1 on an I/O error.
fn host(owner: Option<&str>) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(&ServeError::Io(error)),
    };
    // Ruling B-T3a: SIGTERM stops the calls as stdin's end does (TERM, the grace, KILL),
    // so a stopped helper leaves no `claude` running. A SIGKILL cannot be caught (B19).
    let served = runtime.block_on(async {
        #[cfg(unix)]
        let stop = terminated()?;
        // Windows has no SIGTERM, and a local host there is phase 4: only stdin's end stops it.
        #[cfg(not(unix))]
        let stop = std::future::pending::<()>();
        jarvis_engine::helper::server::run_until(
            tokio::io::stdin(),
            tokio::io::stdout(),
            jarvis_engine::helper::server::GRACE,
            stop,
            owner,
        )
        .await
    });
    // As in `run`: the blocking stdin read would hold a plain shutdown up.
    runtime.shutdown_background();
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&ServeError::Io(error)),
    }
}

/// Resolves on SIGTERM. The handler is installed before it returns, so a SIGTERM from then
/// on is caught.
#[cfg(unix)]
fn terminated() -> std::io::Result<impl Future<Output = ()>> {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    Ok(async move {
        term.recv().await;
    })
}

/// The error on stderr, as one line the shell can show, and its exit code.
fn fail(error: &ServeError) -> ExitCode {
    eprintln!("jarvis-engine: {error}");
    if matches!(error, ServeError::Usage(_)) {
        eprintln!("{USAGE}");
    }
    ExitCode::from(error)
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, ServeError> {
    let mut args = args.into_iter();
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--version") => match args.next() {
            None => Ok(Command::Version),
            Some(arg) => Err(unexpected(&arg)),
        },
        Some("serve") => parse_serve(args).map(|opts| Command::Serve(Box::new(opts))),
        Some("host") => parse_host(args),
        Some(other) => Err(usage(format!("unknown command {other:?}"))),
        None => Err(usage("a command is needed".to_owned())),
    }
}

fn parse_host(args: impl Iterator<Item = OsString>) -> Result<Command, ServeError> {
    let mut login_env = false;
    let mut owner = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--login-env") => login_env = true,
            Some("--owner") => {
                let text = value(&mut args, "--owner")?;
                match text
                    .to_str()
                    .filter(|text| jarvis_engine::host::is_owner(text))
                {
                    Some(text) => owner = Some(text.to_owned()),
                    None => return Err(usage("--owner is 16 lowercase hex characters".to_owned())),
                }
            }
            _ => return Err(unexpected(&arg)),
        }
    }
    Ok(Command::Host { login_env, owner })
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per flag, each a line or two"
)]
fn parse_serve(mut args: impl Iterator<Item = OsString>) -> Result<ServeOptions, ServeError> {
    let mut data_dir = None;
    let mut helpers_dir = HelpersDir::default();
    let mut web_root = None;
    let mut seed = None;
    let mut dev = false;
    let mut protocol_override = None;
    let mut github_url = None;
    let mut github_poll_floor = None;
    let mut wsl_program = None;
    let mut write_guard = false;
    let mut install_base = None;
    let mut tailscale_program = None;
    let mut tailscale_peer_pid = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--data-dir") => data_dir = Some(PathBuf::from(value(&mut args, "--data-dir")?)),
            Some("--helpers-dir") => {
                helpers_dir.path = PathBuf::from(value(&mut args, "--helpers-dir")?);
            }
            Some("--web-root") => {
                web_root = Some(PathBuf::from(value(&mut args, "--web-root")?));
            }
            Some("--seed") => seed = Some(PathBuf::from(value(&mut args, "--seed")?)),
            Some("--dev") => dev = true,
            Some("--protocol") => {
                let text = value(&mut args, "--protocol")?;
                let protocol = text
                    .to_str()
                    .and_then(|text| text.parse().ok())
                    .ok_or_else(|| {
                        usage(format!("--protocol takes a number, not {}", text.display()))
                    })?;
                protocol_override = Some(protocol);
            }
            Some("--github-url") => {
                let text = value(&mut args, "--github-url")?;
                let url = text
                    .to_str()
                    .and_then(|text| Url::parse(text).ok())
                    .ok_or_else(|| {
                        usage(format!("--github-url takes a URL, not {}", text.display()))
                    })?;
                github_url = Some(url);
            }
            Some("--github-poll-floor") => {
                let text = value(&mut args, "--github-poll-floor")?;
                let seconds = text
                    .to_str()
                    .and_then(|text| text.parse::<u64>().ok())
                    .filter(|seconds| (1..60).contains(seconds))
                    .ok_or_else(|| {
                        usage(format!(
                            "--github-poll-floor takes whole seconds from 1 to 59, not {}",
                            text.display()
                        ))
                    })?;
                github_poll_floor = Some(Duration::from_secs(seconds));
            }
            Some("--wsl-program") => {
                wsl_program = Some(PathBuf::from(value(&mut args, "--wsl-program")?));
            }
            Some("--write-guard") => write_guard = true,
            Some("--tailscale-program") => {
                tailscale_program = Some(PathBuf::from(value(&mut args, "--tailscale-program")?));
            }
            Some("--tailscale-peer-pid") => {
                tailscale_peer_pid = Some(PathBuf::from(value(&mut args, "--tailscale-peer-pid")?));
            }
            Some("--install-base") => {
                let text = value(&mut args, "--install-base")?;
                let url = text
                    .to_str()
                    .and_then(|text| Url::parse(text).ok())
                    .ok_or_else(|| {
                        usage(format!(
                            "--install-base takes a URL, not {}",
                            text.display()
                        ))
                    })?;
                install_base = Some(url);
            }
            _ => return Err(unexpected(&arg)),
        }
    }
    let data_dir = match data_dir {
        Some(dir) => dir,
        None => {
            default_data_dir().ok_or_else(|| usage("no home folder; pass --data-dir".to_owned()))?
        }
    };
    Ok(ServeOptions {
        data_dir,
        helpers_dir,
        web_root,
        seed,
        dev,
        protocol_override,
        wsl_program,
        github_url,
        github_poll_floor,
        write_guard,
        install_base,
        tailscale_program,
        tailscale_peer_pid,
    })
}

fn value(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<OsString, ServeError> {
    args.next()
        .ok_or_else(|| usage(format!("{flag} needs a value")))
}

fn unexpected(arg: &OsString) -> ServeError {
    usage(format!("unexpected argument {}", arg.display()))
}

fn usage(message: String) -> ServeError {
    ServeError::Usage(message)
}
