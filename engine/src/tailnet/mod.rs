//! The one seam to the desktop's Tailscale (D11): every `tailscale` call the engine makes goes
//! through [`Tailnet`], and only [`CliTailnet`] runs the program.
//!
//! [`CliTailnet`] finds the program at each call ([`CliTailnet::program`]): the debug engine's
//! `--tailscale-program` when given (a path that is not there is no Tailscale, never a search),
//! else the first of T1's search list that exists ([`search_list`]). Each call runs with stdin
//! closed and ends within [`CALL_TIMEOUT`], its child killed when it does not. A program whose
//! name ends in `.exe` (on Windows, or `tailscale.exe` from a Linux engine in WSL) gives the
//! loopback channel; any other the Unix socket (D17). The calls are the four of D11, and their
//! argvs are the domain's (`domain::tailnet`): this module builds none. What the calls mean is
//! the domain's and the actor's (`stdio`); this module only runs them.
//! [`NoTailnet`] is no Tailscale at all, for an in-process test engine.

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;

use crate::domain::tailnet::{
    CallFailure, Channel, ServeTarget, failure_of, serve_off_argv, serve_on_argv,
};

/// The longest one `tailscale` call may take (D11).
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// What a call printed on stdout, or why it gave nothing.
pub type CallResult = Result<String, CallError>;

/// One call in flight.
pub type Call<'a> = Pin<Box<dyn Future<Output = CallResult> + Send + 'a>>;

/// Why a `tailscale` call gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// No `tailscale` program was found (D12).
    Missing,
    /// It exited with an error: what it printed, as the section shows it (D14).
    Failed(CallFailure),
}

impl CallError {
    /// The failure as the section shows it.
    #[must_use]
    pub fn failure(&self) -> CallFailure {
        match self {
            Self::Missing => CallFailure::said("Tailscale is missing on this computer."),
            Self::Failed(failure) => failure.clone(),
        }
    }
}

/// The desktop's Tailscale, behind the four calls of D11.
pub trait Tailnet: Send + Sync {
    /// The channel the program found now gives (D17); none when no program is found. A look on
    /// disk only: no call runs.
    fn channel(&self) -> Option<Channel>;
    /// `tailscale status --json`.
    fn status(&self) -> Call<'_>;
    /// `tailscale serve status --json`.
    fn serve_status(&self) -> Call<'_>;
    /// Serves `target` at `/` of port 443 (`domain::tailnet::serve_on_argv`).
    fn serve_on(&self, target: &ServeTarget) -> Call<'_>;
    /// Removes the handler at `/` of port 443 only (`domain::tailnet::serve_off_argv`).
    fn serve_off(&self) -> Call<'_>;
}

/// No Tailscale at all: no channel, and every call [`CallError::Missing`]. The Tailnet of an
/// in-process test engine that must run no `tailscale`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTailnet;

impl Tailnet for NoTailnet {
    fn channel(&self) -> Option<Channel> {
        None
    }

    fn status(&self) -> Call<'_> {
        Box::pin(async { Err(CallError::Missing) })
    }

    fn serve_status(&self) -> Call<'_> {
        Box::pin(async { Err(CallError::Missing) })
    }

    fn serve_on(&self, _target: &ServeTarget) -> Call<'_> {
        Box::pin(async { Err(CallError::Missing) })
    }

    fn serve_off(&self) -> Call<'_> {
        Box::pin(async { Err(CallError::Missing) })
    }
}

/// The `tailscale` CLI.
#[derive(Debug, Clone, Default)]
pub struct CliTailnet {
    /// The debug engine's `--tailscale-program`: the one program, never a search.
    program: Option<PathBuf>,
}

impl CliTailnet {
    /// The CLI at `program` when given (a debug engine's), else the first of the search list.
    #[must_use]
    pub fn new(program: Option<PathBuf>) -> Self {
        Self { program }
    }

    /// The program to run now: the given one when it is there, else (none given) the first of
    /// [`search_list`] that is a file.
    #[must_use]
    pub fn program(&self) -> Option<PathBuf> {
        match &self.program {
            Some(program) => program.is_file().then(|| program.clone()),
            None => search_list(std::env::var_os("PATH"))
                .into_iter()
                .find(|path| path.is_file()),
        }
    }

    fn call(&self, args: Vec<String>) -> Call<'_> {
        Box::pin(async move {
            let program = self.program().ok_or(CallError::Missing)?;
            run(&program, &args, CALL_TIMEOUT).await
        })
    }
}

impl Tailnet for CliTailnet {
    fn channel(&self) -> Option<Channel> {
        self.program().map(|program| channel_of(&program))
    }

    fn status(&self) -> Call<'_> {
        self.call(vec!["status".to_owned(), "--json".to_owned()])
    }

    fn serve_status(&self) -> Call<'_> {
        self.call(vec![
            "serve".to_owned(),
            "status".to_owned(),
            "--json".to_owned(),
        ])
    }

    fn serve_on(&self, target: &ServeTarget) -> Call<'_> {
        self.call(serve_on_argv(target))
    }

    fn serve_off(&self) -> Call<'_> {
        self.call(serve_off_argv())
    }
}

/// The channel a program gives (D17): a Windows `.exe` proxies to the loopback port, as does
/// any program on Windows; any other serves the Unix socket.
#[must_use]
pub fn channel_of(program: &Path) -> Channel {
    let exe = program
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    if exe || cfg!(windows) {
        Channel::Loopback
    } else {
        Channel::Socket
    }
}

/// T1's search list (assumed): `tailscale` in each folder of `path` (`PATH`), then the
/// system's fixed places, then, from Linux, the Windows install under `/mnt/c` (WSL, D17).
#[must_use]
pub fn search_list(path: Option<OsString>) -> Vec<PathBuf> {
    let name = if cfg!(windows) {
        "tailscale.exe"
    } else {
        "tailscale"
    };
    let mut list: Vec<PathBuf> = path
        .map(|path| {
            std::env::split_paths(&path)
                .filter(|folder| folder.is_absolute())
                .map(|folder| folder.join(name))
                .collect()
        })
        .unwrap_or_default();
    let fixed: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
            "/usr/local/bin/tailscale",
            "/opt/homebrew/bin/tailscale",
        ]
    } else if cfg!(windows) {
        &[r"C:\Program Files\Tailscale\tailscale.exe"]
    } else {
        &[
            "/usr/bin/tailscale",
            "/usr/sbin/tailscale",
            "/mnt/c/Program Files/Tailscale/tailscale.exe",
        ]
    };
    list.extend(fixed.iter().map(PathBuf::from));
    list
}

/// Runs `program` with `args`, stdin closed, for at most `timeout`: its stdout when it exits
/// with success, else what it printed (stderr, then stdout) as a [`CallFailure`].
///
/// What it prints is read as it comes, so a call cut at the timeout still gives what it said
/// up to then: a `serve` that waits for the user to enable Serve prints its link on stdout
/// first (review I1). The child is killed at the timeout.
async fn run(program: &Path, args: &[String], timeout: Duration) -> CallResult {
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Through `host::spawn`, off the runtime's thread, as every start of the controller.
    let mut child = crate::host::spawn(command).await.map_err(|error| {
        CallError::Failed(CallFailure::said(format!(
            "tailscale did not start: {error}"
        )))
    })?;
    let stdout = Printed::default();
    let stderr = Printed::default();
    let readers = [
        child.stdout.take().map(|pipe| stdout.collect(pipe)),
        child.stderr.take().map(|pipe| stderr.collect(pipe)),
    ];
    let waited = tokio::time::timeout(timeout, child.wait()).await;
    let status = match waited {
        Ok(Ok(status)) => {
            // The pipes end with the program; a child of its own that kept them open is not
            // waited for long.
            for reader in readers.into_iter().flatten() {
                let _ = tokio::time::timeout(PIPE_WAIT, reader).await;
            }
            status
        }
        Ok(Err(error)) => {
            return Err(CallError::Failed(CallFailure::said(format!(
                "tailscale failed: {error}"
            ))));
        }
        Err(_) => {
            let _ = child.kill().await;
            tracing::warn!(?args, "a tailscale call timed out");
            let printed = format!("{}\n{}", stderr.text(), stdout.text());
            let failure = failure_of(&printed);
            return Err(CallError::Failed(if failure.link.is_some() {
                failure
            } else {
                CallFailure::said(format!(
                    "Tailscale did not answer within {} s.",
                    timeout.as_secs()
                ))
            }));
        }
    };
    if status.success() {
        Ok(stdout.text())
    } else {
        let failure = failure_of(&format!("{}\n{}", stderr.text(), stdout.text()));
        tracing::info!(?args, reason = %failure.reason, "a tailscale call failed");
        Err(CallError::Failed(failure))
    }
}

/// How long the pipes of a call that exited may stay open.
const PIPE_WAIT: Duration = Duration::from_secs(1);

/// What one pipe of a call printed so far.
#[derive(Debug, Clone, Default)]
struct Printed(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl Printed {
    /// Reads `pipe` to its end into this, chunk by chunk.
    fn collect(
        &self,
        mut pipe: impl tokio::io::AsyncRead + Unpin + Send + 'static,
    ) -> tokio::task::JoinHandle<()> {
        use tokio::io::AsyncReadExt as _;
        let into = self.clone();
        tokio::spawn(async move {
            let mut chunk = [0; 4096];
            while let Ok(read) = pipe.read(&mut chunk).await {
                if read == 0 {
                    break;
                }
                into.0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend_from_slice(&chunk[..read]);
            }
        })
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(
            &self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
        .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{CallError, CliTailnet, Tailnet as _, channel_of};
    use crate::domain::tailnet::Channel;

    /// D17: a Windows `.exe` gives the loopback channel; a Unix program the socket.
    #[test]
    fn a_windows_exe_program_gives_the_loopback_channel() {
        assert_eq!(
            channel_of(Path::new("/mnt/c/Program Files/Tailscale/tailscale.exe")),
            Channel::Loopback
        );
        assert_eq!(
            channel_of(Path::new("C:/x/Tailscale.EXE")),
            Channel::Loopback
        );
        if cfg!(unix) {
            assert_eq!(channel_of(Path::new("/usr/bin/tailscale")), Channel::Socket);
        }
    }

    /// T1: `PATH` first, then the fixed places; WSL's Windows install last on Linux.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_search_list_reads_path_first_and_the_windows_install_last() {
        use super::search_list;

        let list = search_list(Some("/opt/a:relative:/opt/b".into()));
        assert_eq!(list[0], PathBuf::from("/opt/a/tailscale"));
        assert_eq!(list[1], PathBuf::from("/opt/b/tailscale"));
        assert_eq!(
            list.last(),
            Some(&PathBuf::from(
                "/mnt/c/Program Files/Tailscale/tailscale.exe"
            ))
        );
    }

    /// A given program that is not there is no Tailscale: no search, no call.
    #[tokio::test]
    async fn a_given_program_that_is_not_there_is_missing() {
        let tailnet = CliTailnet::new(Some(PathBuf::from("/nowhere/tailscale")));
        assert_eq!(tailnet.channel(), None);
        assert_eq!(tailnet.status().await, Err(CallError::Missing));
    }

    /// D11: a call that hangs ends at 10 s, its child killed.
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_tailscale_that_hangs_times_out_in_10_s() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::TempDir::new().unwrap();
        let program = dir.path().join("tailscale");
        std::fs::write(&program, "#!/bin/sh\nexec /bin/sleep 600\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let tailnet = CliTailnet::new(Some(program));
        let started = tokio::time::Instant::now();

        let failed = tailnet.status().await.unwrap_err();

        assert_eq!(started.elapsed(), super::CALL_TIMEOUT);
        assert!(failed.failure().reason.contains("10 s"), "{failed:?}");
    }
}
