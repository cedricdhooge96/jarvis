//! `HostClient`: one helper, from the controller's side.
//!
//! The client starts the helper, locks the version with `hello`, and multiplexes calls over
//! its stdio by id. A writer task writes the requests; a reader task routes each frame to
//! the call whose id it carries: a reply ends its request, `out` frames feed an exec's (or an
//! install's, [`HostClient::install`]) stream until its `exit`. An `error` without an id (a line the helper could not read, or
//! a duplicate id it refused, Ruling T3c) ends no call: it is logged. A line that is no frame
//! (a shell startup file that prints, on an `ssh` host) is logged and skipped. When the helper's
//! stdout ends, the reader waits a moment for its exit and the rest of its stderr; then every
//! pending call fails with [`HostError::Gone`], which carries both, and [`HostClient::closed`]
//! resolves.
//!
//! The helper's stderr becomes the controller's log, line by line, and its tail is kept: on an
//! `ssh` host that is where ssh says why it failed.
//!
//! The helper's `room`, `stages`, `sizes` and `procs` run on its blocking pool, which a `cancel`
//! cannot stop (a hung `statvfs` or file walk keeps its thread). So such a call is never
//! cancelled, and a client sends one of each kind at a time ([`BlockingRead`], final review I4):
//! while the earlier one has not answered, a new one fails at once with [`HostError::Busy`] and
//! sends nothing. Its caller treats the machine as unknown meanwhile, never as absent.
//!
//! Dropping the last clone of a client closes the helper's stdin, so the helper stops its
//! calls (TERM, a grace, KILL) and exits. The child is not killed on drop: that would skip
//! the helper's own clean-up and leave its calls' process groups running. A throwaway connection
//! ([`HostClient::connect_throwaway`]) gives it a grace for that, then kills it.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncWrite, AsyncWriteExt as _};
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use super::launcher::Launcher;
use super::protocol::{
    Auth, CommandCall, Exec, HELPER_PROTOCOL, HelperErrorCode, HelperReply, HelperRequest,
    LOGIN_ENV_WARNING, MAX_LINE_BYTES, Probe, ProcInfo, StageInfo, StagedFile, Stream,
    TranscriptTail,
};
use super::wsl::WslError;
use crate::domain::room::Room;
use crate::domain::tools::{SignInCode, Tool};
use crate::helper::clones::CloneScan;
use crate::helper::probe::ToolOverrides;
use crate::lines::{Line, LineReader};

/// Why a host could not be reached, or a call to it failed.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    /// The helper did not start.
    #[error("the helper did not start: {0}")]
    Launch(#[source] io::Error),
    /// A `wsl.exe` step before the start failed.
    #[error(transparent)]
    Wsl(#[from] WslError),
    /// A step of an `ssh` host's install before the start failed: why, as the host row says it.
    #[error("{0}")]
    Install(String),
    /// An `ssh` host took this build's upload and it still does not answer (a `noexec` home, a
    /// killed darwin binary): the host's supervisor does not send it again until the user asks.
    #[error("this build did not run on this host; Rescan tries it again")]
    UploadDidNotAnswer,
    /// The helper did not answer `hello` in time.
    #[error("the helper did not answer within {} s", .0.as_secs())]
    Unanswered(Duration),
    /// The helper speaks another protocol, or is another build.
    #[error("the helper is out of date: {helper}")]
    OutOfDate {
        /// Its build version, and its protocol when that differs.
        helper: String,
    },
    /// The helper exited, or its stdout ended, or its exit stopped the call. On exit 255, ssh's
    /// own failure, it says ssh's reason from the stderr tail; any other end "the helper exited".
    #[error("{}", gone_reason(*.code, .stderr_tail.as_deref()))]
    Gone {
        /// Its exit code; none when a signal ended it, it did not exit in time, or the call
        /// stopped before its exit.
        code: Option<i32>,
        /// The last 4 KiB of its stderr; none when it wrote nothing.
        stderr_tail: Option<String>,
    },
    /// The helper's clock is too far from the controller's: a Worker's new rows there would be
    /// filtered out by the adoption rule (spec §4.6). It blames neither side: a controller in WSL2
    /// is as likely to be the one that drifted.
    #[error("this machine's clock and the host's differ by {seconds} s; fix the one that is wrong")]
    ClockOff {
        /// By how many whole seconds, either way ([`crate::domain::clock_off`]).
        seconds: i64,
    },
    /// The helper answered the call with an error frame.
    #[error("the helper refused the call ({code:?}): {message}")]
    Refused {
        /// What kind of failure.
        code: HelperErrorCode,
        /// The helper's reason.
        message: String,
    },
    /// The helper answered with a frame the call does not take.
    #[error("the helper answered with an unexpected {0} frame")]
    Unexpected(&'static str),
    /// The request's line would be over the helper's line cap ([`MAX_LINE_BYTES`]), which
    /// the helper would refuse without its id, so the call is refused before it is sent.
    #[error("the request is {bytes} bytes, over the 32 MiB line cap")]
    TooLarge {
        /// The line's length, without its newline.
        bytes: usize,
    },
    /// The request is not JSON text: a path in it is not UTF-8.
    #[error("the request could not be written: {0}")]
    Unwritable(#[source] serde_json::Error),
    /// An earlier read of this kind on the helper's blocking pool has not answered: nothing was
    /// sent ([`BlockingRead`], final review I4).
    #[error("an earlier {0} read of this machine has not answered")]
    Busy(&'static str),
}

impl HostError {
    /// [`HostError::Gone`] with nothing known of the end.
    #[must_use]
    pub(crate) fn gone() -> Self {
        Self::Gone {
            code: None,
            stderr_tail: None,
        }
    }
}

/// The exit code of `ssh` when `ssh` itself failed (spec §4.1); a remote program's own code
/// passes through as any other.
pub(super) const SSH_FAILED: i32 = 255;

/// Why a helper is gone, for the host row (spec §4.6): on [`SSH_FAILED`] the [`last_reason`] of
/// `stderr_tail`; else, and with no such line, "the helper exited". On any other end the tail is
/// the helper's own log, which names no cause.
fn gone_reason(code: Option<i32>, stderr_tail: Option<&str>) -> &str {
    stderr_tail
        .filter(|_| code == Some(SSH_FAILED))
        .and_then(last_reason)
        .unwrap_or("the helper exited")
}

/// The last line of an `ssh` call's stderr with anything on it, not led by `Warning:` (`accept-new`
/// writes one on a first connect) and not the helper's [`LOGIN_ENV_WARNING`], which its log line
/// holds after the log's own time, level and target.
pub(crate) fn last_reason(stderr_tail: &str) -> Option<&str> {
    stderr_tail.lines().map(str::trim).rfind(|line| {
        !line.is_empty() && !line.starts_with("Warning:") && !line.contains(LOGIN_ENV_WARNING)
    })
}

/// What the helper said about itself in `hello`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HelperInfo {
    /// Its build version.
    pub version: String,
    /// `std::env::consts::OS` of the helper.
    pub os: String,
    /// `std::env::consts::ARCH` of the helper.
    pub arch: String,
}

/// One event of a running call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecEvent {
    /// A chunk of its output.
    Out {
        /// Which stream.
        stream: Stream,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// Its end, after its last output.
    Exit {
        /// Its exit code; none when a signal ended it.
        code: Option<i32>,
        /// The signal that ended it (Unix only).
        signal: Option<i32>,
        /// Killed for running past its timeout.
        timed_out: bool,
    },
}

/// A file `read` found on the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    /// The path found: the one asked, with each `*` expanded.
    pub path: PathBuf,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The end of a `serve` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeExit {
    /// Its exit code; none when a signal ended it.
    pub code: Option<i32>,
    /// The signal that ended it (Unix only).
    pub signal: Option<i32>,
    /// The last 64 KiB of its stderr.
    pub stderr_tail: Option<String>,
    /// The last 16 KiB of its stdout and stderr, interleaved as read (issue #9); none from a
    /// helper older than engine 0.7.1.
    pub output: Option<String>,
}

/// The end of a `command` call ([`HostClient::command`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandExit {
    /// Its exit code; none when a signal ended it, or its program did not run.
    pub code: Option<i32>,
    /// The signal that ended it (Unix only).
    pub signal: Option<i32>,
    /// Killed for running past its timeout (its process group with it).
    pub timed_out: bool,
    /// Why its program did not run (`<program> not found on this machine's PATH`); none when
    /// it ran.
    pub not_run: Option<String>,
    /// The last 16 KiB of its stdout and stderr, interleaved as read; with a `whole` output,
    /// of its stderr alone.
    pub tail: String,
    /// With a `whole` output, its stdout from its start up to the call's `max_bytes`; none
    /// with a `tail` one.
    pub stdout: Option<String>,
    /// Its stdout went past the `max_bytes` of a `whole` output: `stdout` is its start only.
    pub truncated: bool,
}

/// A `command`'s `exit` frame as [`CommandExit`]: a program that did not run has no code, no
/// signal and its reason as its `stderr_tail` (`helper::command::not_found_exit`); one that ran
/// with a `whole` output has its stderr's tail there.
///
/// # Errors
/// [`HostError::Unexpected`] for any other frame.
fn command_exit(reply: HelperReply) -> Result<CommandExit, HostError> {
    let HelperReply::Exit {
        code,
        signal,
        timed_out,
        stderr_tail,
        tail,
        stdout,
        truncated,
        ..
    } = reply
    else {
        return Err(HostError::Unexpected(reply.kind()));
    };
    let ran = code.is_some() || signal.is_some() || timed_out;
    let (not_run, stderr) = if ran {
        (None, stderr_tail)
    } else {
        (stderr_tail, None)
    };
    Ok(CommandExit {
        code,
        signal,
        timed_out,
        not_run,
        tail: tail.or(stderr).unwrap_or_default(),
        stdout,
        truncated,
    })
}

/// How much longer than a command's own timeout its caller waits for the `exit`: the helper's
/// read of the interactive `PATH` a command waits for (at most 10 s, `helper::shell_path`),
/// the kill of its group and the frame's way back.
const COMMAND_SLACK: Duration = Duration::from_secs(30);

type ReplySender = oneshot::Sender<Result<HelperReply, HostError>>;
type ExecSender = mpsc::UnboundedSender<Result<ExecEvent, HostError>>;
type CallSender = mpsc::UnboundedSender<Result<HelperReply, HostError>>;

/// Where a frame with a call's id goes.
enum Route {
    Reply(ReplySender),
    Exec(ExecSender),
    /// A call answered by more than one frame (`serve`: `started`, then `exit`).
    Frames(CallSender),
}

/// How a helper ended, as far as the client saw.
#[derive(Debug, Clone)]
struct Ending {
    code: Option<i32>,
    stderr_tail: Option<String>,
}

impl Ending {
    fn error(&self) -> HostError {
        HostError::Gone {
            code: self.code,
            stderr_tail: self.stderr_tail.clone(),
        }
    }
}

/// The calls waiting for frames, by id; `ending` is set once the helper is gone. `blocking`
/// names each call of them that is a [`BlockingRead`], until its answer.
struct Routes {
    ending: Option<Ending>,
    calls: HashMap<String, Route>,
    blocking: HashMap<String, BlockingRead>,
}

/// A read the helper runs on its blocking pool, which a `cancel` cannot stop (final review I4):
/// a client sends one of each kind at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockingRead {
    Room,
    Stages,
    Sizes,
    Procs,
}

impl BlockingRead {
    /// Its frame's name.
    fn name(self) -> &'static str {
        match self {
            Self::Room => "room",
            Self::Stages => "stages",
            Self::Sizes => "sizes",
            Self::Procs => "procs",
        }
    }
}

impl Routes {
    /// Fails every pending call with `ending`'s [`HostError::Gone`]; later calls fail at once
    /// with the same.
    fn close(&mut self, ending: Ending) {
        for (_, route) in self.calls.drain() {
            let gone = ending.error();
            match route {
                Route::Reply(reply) => {
                    let _ = reply.send(Err(gone));
                }
                Route::Exec(events) => {
                    let _ = events.send(Err(gone));
                }
                Route::Frames(frames) => {
                    let _ = frames.send(Err(gone));
                }
            }
        }
        self.blocking.clear();
        self.ending = Some(ending);
    }
}

type SharedRoutes = Arc<Mutex<Routes>>;

fn lock(routes: &SharedRoutes) -> MutexGuard<'_, Routes> {
    // A panic while the map was held leaves it whole: each step is a single insert or remove.
    routes.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One connection of a [`HostClient`], held without holding it open: a weak reference, so the
/// helper still ends once its last client goes, and no later connection can take its address.
#[derive(Debug, Clone)]
pub(crate) struct Connection(std::sync::Weak<Inner>);

impl Connection {
    /// Whether `client` is on this connection.
    #[must_use]
    pub(crate) fn is(&self, client: &HostClient) -> bool {
        std::ptr::eq(self.0.as_ptr(), Arc::as_ptr(&client.inner))
    }
}

/// A connected helper. Clones share the one connection.
#[derive(Debug, Clone)]
pub struct HostClient {
    inner: Arc<Inner>,
}

struct Inner {
    /// Request lines, each within the cap and ended by its newline.
    requests: mpsc::UnboundedSender<Vec<u8>>,
    routes: SharedRoutes,
    next_id: AtomicU64,
    closed: watch::Receiver<bool>,
    /// Set once `hello` was answered.
    helper: OnceLock<HelperInfo>,
    /// A throwaway connection's ([`HostClient::connect_throwaway`]): what kills its helper.
    hang_up: OnceLock<oneshot::Sender<Duration>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(kill) = self.hang_up.take() {
            // An error means it exited already.
            let _ = kill.send(END_WAIT);
        }
    }
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("helper", &self.helper)
            .finish_non_exhaustive()
    }
}

impl HostClient {
    /// Starts the helper `launcher` names and locks the version: the helper must answer
    /// `hello` within the launcher's timeout, with [`HELPER_PROTOCOL`] and this build's
    /// version.
    ///
    /// # Errors
    /// [`HostError::Launch`] when the helper did not start, [`HostError::Unanswered`] when
    /// it did not answer in time (it is killed then), [`HostError::OutOfDate`] on another
    /// protocol or build, and [`HostError::Gone`] when it exited first.
    pub async fn connect(launcher: &Launcher) -> Result<Self, HostError> {
        Self::connect_as(launcher, false).await
    }

    /// [`HostClient::connect`] for one short use, a test connection's. A helper's stdin's end stops
    /// it, but not a shell hung before it nor a host that stopped answering, with an `ssh` left
    /// running for each test: when the last clone of this client goes, or the engine, the helper gets
    /// [`END_WAIT`] to stop and is killed then. The remote helper hears of that as its stdin's end.
    ///
    /// # Errors
    /// As [`HostClient::connect`].
    pub(crate) async fn connect_throwaway(launcher: &Launcher) -> Result<Self, HostError> {
        Self::connect_as(launcher, true).await
    }

    async fn connect_as(launcher: &Launcher, throwaway: bool) -> Result<Self, HostError> {
        let mut command = launcher.command();
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(throwaway);
        let mut child = super::spawn(command).await.map_err(HostError::Launch)?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(HostError::Launch(io::Error::other("no stdio pipes")));
        };
        let tail = Arc::new(Mutex::new(String::new()));
        let stderr = tokio::spawn(log_stderr("helper", stderr, child.id(), Arc::clone(&tail)));
        let (kill, killed) = oneshot::channel();
        let exit = tokio::spawn(wait_for_exit(child, killed));
        let routes = Arc::new(Mutex::new(Routes {
            ending: None,
            calls: HashMap::new(),
            blocking: HashMap::new(),
        }));
        let (requests, queued) = mpsc::unbounded_channel();
        let (closed_tx, closed) = watch::channel(false);
        tokio::spawn(write_requests(stdin, queued));
        let end = HelperEnd { exit, stderr, tail };
        tokio::spawn(read_frames(stdout, Arc::clone(&routes), closed_tx, end));
        let client = Self {
            inner: Arc::new(Inner {
                requests,
                routes,
                next_id: AtomicU64::new(0),
                closed,
                helper: OnceLock::new(),
                hang_up: OnceLock::new(),
            }),
        };
        let timeout = launcher.hello_timeout();
        let hello = tokio::time::timeout(
            timeout,
            client.call(|id| HelperRequest::Hello {
                id,
                protocol: HELPER_PROTOCOL,
            }),
        )
        .await;
        let info = match hello {
            Ok(Ok(HelperReply::Hello {
                protocol,
                version,
                os,
                arch,
                ..
            })) => check_version(protocol, version, os, arch),
            Ok(Ok(other)) => Err(HostError::Unexpected(other.kind())),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(HostError::Unanswered(timeout)),
        };
        match info {
            Ok(info) => {
                let _ = client.inner.helper.set(info);
                if throwaway {
                    let _ = client.inner.hang_up.set(kill);
                }
                Ok(client)
            }
            Err(error) => {
                if matches!(error, HostError::Unanswered(_)) {
                    // A helper that never answered has no calls to clean up.
                    let _ = kill.send(Duration::ZERO);
                }
                Err(error)
            }
        }
    }

    /// Where `claude`, `gh` and `git` are, with `overrides` winning over `PATH`.
    ///
    /// # Errors
    /// [`HostError::Gone`] when the helper exits first; another [`HostError`] when it
    /// answers with an error or the wrong frame.
    pub async fn probe(&self, overrides: &ToolOverrides) -> Result<Probe, HostError> {
        let overrides = overrides.clone();
        match self
            .call(|id| HelperRequest::Probe { id, overrides })
            .await?
        {
            HelperReply::Probe { probe, .. } => Ok(probe),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Whether `claude` and `gh` are logged in.
    ///
    /// # Errors
    /// As [`HostClient::probe`].
    pub async fn auth(&self) -> Result<Auth, HostError> {
        match self.call(|id| HelperRequest::Auth { id }).await? {
            HelperReply::Auth { auth, .. } => Ok(auth),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// The clones under `roots`, in scan order, and each root with whether it is a folder.
    /// `exec` runs only in a clone of the last scan.
    ///
    /// # Errors
    /// As [`HostClient::probe`].
    pub async fn clones(&self, roots: &[PathBuf]) -> Result<CloneScan, HostError> {
        let roots = roots.to_vec();
        match self.call(|id| HelperRequest::Clones { id, roots }).await? {
            HelperReply::Clones { scan, .. } => Ok(scan),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// `gh auth token` on the host. The caller keeps it in memory only and never logs it.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; [`HostError::Refused`] when `gh` gave no token.
    pub async fn token(&self) -> Result<String, HostError> {
        match self.call(|id| HelperRequest::Token { id }).await? {
            HelperReply::Token { token, .. } => Ok(token),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// The tail of session `session_id`'s transcript, whose folder is `cwd`, as the host
    /// parses it.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; `refused` for a sessionId that is no `claude` id; a helper
    /// without the handler (before Plan 2A's Task 12)
    /// refuses it with code `protocol`.
    pub async fn transcript(
        &self,
        session_id: &str,
        cwd: &Path,
    ) -> Result<TranscriptTail, HostError> {
        self.transcript_since(session_id, cwd, None).await
    }

    /// [`HostClient::transcript`], its tokens counted after `since` (issue #96).
    ///
    /// # Errors
    /// As [`HostClient::transcript`].
    pub async fn transcript_since(
        &self,
        session_id: &str,
        cwd: &Path,
        since: Option<&str>,
    ) -> Result<TranscriptTail, HostError> {
        let (session_id, cwd) = (session_id.to_owned(), cwd.to_path_buf());
        let since = since.map(str::to_owned);
        match self
            .call(|id| HelperRequest::Transcript {
                id,
                session_id,
                cwd,
                since,
            })
            .await?
        {
            HelperReply::Transcript { tail, .. } => Ok(tail),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Deletes session `session_id`'s transcript, whose folder is `cwd` (its file and own
    /// folder in the slug folder of `cwd`, then that folder when it is left empty): what the
    /// host deleted, none when nothing was there.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; `refused` for a sessionId that is no `claude` id or a `cwd`
    /// that is not absolute, `io` when a delete failed.
    pub async fn purge(&self, session_id: &str, cwd: &Path) -> Result<Vec<PathBuf>, HostError> {
        let (session_id, cwd) = (session_id.to_owned(), cwd.to_path_buf());
        match self
            .call(|id| HelperRequest::Purge {
                id,
                session_id,
                cwd,
            })
            .await?
        {
            HelperReply::Purged { removed, .. } => Ok(removed),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Whether the clone at `path` is trusted in the host's `.claude.json`, after writing
    /// its key when `set`.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused when `path` is not a scanned clone.
    pub async fn trust(&self, path: &Path, set: bool) -> Result<bool, HostError> {
        let path = path.to_path_buf();
        match self
            .call(|id| HelperRequest::Trust { id, path, set })
            .await?
        {
            HelperReply::Trust { trusted, .. } => Ok(trusted),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// One file of at most `max_bytes` (256 KiB at most) under a scanned clone,
    /// `<config>/skills`, `<config>/plugins` or the helper's stage folder (issue #67: an
    /// automated QA run's screenshots), a `*` component expanded under `<config>/plugins`; none
    /// when it is absent or larger.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused for a path outside those folders.
    pub async fn read(&self, path: &Path, max_bytes: u64) -> Result<Option<ReadFile>, HostError> {
        let path = path.to_path_buf();
        match self
            .call(|id| HelperRequest::Read {
                id,
                path,
                max_bytes,
            })
            .await?
        {
            HelperReply::Read {
                found: true,
                path: Some(path),
                base64: Some(base64),
                ..
            } => STANDARD
                .decode(base64)
                .map(|bytes| Some(ReadFile { path, bytes }))
                .map_err(|_| HostError::Unexpected("read (not base64)")),
            HelperReply::Read { .. } => Ok(None),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// The ports of `ports` that accept a TCP connect on the host's `127.0.0.1`.
    ///
    /// # Errors
    /// As [`HostClient::probe`].
    pub async fn ports(&self, ports: &[u16]) -> Result<Vec<u16>, HostError> {
        let ports = ports.to_vec();
        match self.call(|id| HelperRequest::Ports { id, ports }).await? {
            HelperReply::Ports { listening, .. } => Ok(listening),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Writes `files` (name and bytes) under the host's `<state dir>/attachments/<folder>/`;
    /// their absolute paths there, in order.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused for a folder or name outside `[A-Za-z0-9._-]`.
    pub async fn stage(
        &self,
        folder: &str,
        files: &[(&str, &[u8])],
    ) -> Result<Vec<PathBuf>, HostError> {
        let folder = folder.to_owned();
        let files = files
            .iter()
            .map(|(name, bytes)| StagedFile {
                name: (*name).to_owned(),
                base64: STANDARD.encode(bytes),
            })
            .collect();
        match self
            .call(|id| HelperRequest::Stage { id, folder, files })
            .await?
        {
            HelperReply::Stage { paths, .. } => Ok(paths),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// What the host has free: the disk of each folder of `folders` (one left out when it
    /// cannot be read; in WSL also the Windows drive of the distro's disk) and its memory.
    ///
    /// # Errors
    /// As [`HostClient::probe`].
    pub async fn room(&self, folders: &[PathBuf]) -> Result<Room, HostError> {
        let folders = folders.to_vec();
        match self
            .blocking_call(BlockingRead::Room, |id| HelperRequest::Room { id, folders })
            .await?
        {
            HelperReply::Room { room, .. } => Ok(room),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Each folder of the host's `<state dir>/attachments/`, with its bytes and newest change.
    ///
    /// # Errors
    /// As [`HostClient::probe`].
    pub async fn stages(&self) -> Result<Vec<StageInfo>, HostError> {
        match self
            .blocking_call(BlockingRead::Stages, |id| HelperRequest::Stages { id })
            .await?
        {
            HelperReply::Stages { stages, .. } => Ok(stages),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Deletes the host's `<state dir>/attachments/<folder>/` and all in it; a folder that is
    /// not there is no error.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused for a folder outside `[A-Za-z0-9._-]` or a link.
    pub async fn unstage(&self, folder: &str) -> Result<(), HostError> {
        let folder = folder.to_owned();
        match self
            .call(|id| HelperRequest::Unstage { id, folder })
            .await?
        {
            HelperReply::Purged { .. } => Ok(()),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// The bytes under each path of `paths`, in order, links never followed: none for a path
    /// that is not there or whose walk ran past the request's 10 s.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused when a path is not in a scanned clone.
    pub async fn sizes(&self, paths: &[PathBuf]) -> Result<Vec<Option<u64>>, HostError> {
        let paths = paths.to_vec();
        match self
            .blocking_call(BlockingRead::Sizes, |id| HelperRequest::Sizes { id, paths })
            .await?
        {
            HelperReply::Sizes { bytes, .. } => Ok(bytes),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// The processes whose working folder is in one of `roots`, and whether the host could
    /// look (a Windows host cannot: unknown, never none).
    ///
    /// # Errors
    /// As [`HostClient::probe`].
    pub async fn procs(&self, roots: &[PathBuf]) -> Result<(Vec<ProcInfo>, bool), HostError> {
        let roots = roots.to_vec();
        match self
            .blocking_call(BlockingRead::Procs, |id| HelperRequest::Procs { id, roots })
            .await?
        {
            HelperReply::Procs {
                procs, supported, ..
            } => Ok((procs, supported)),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Starts a dev server: `argv` in `cwd`, a scanned clone or a folder inside one. Dropping
    /// the call before its exit stops the server, as an [`ExecStream`]'s drop does.
    #[must_use]
    pub fn serve(&self, argv: Vec<String>, cwd: PathBuf) -> ServeCall {
        self.serve_with(argv, cwd, BTreeMap::new())
    }

    /// [`HostClient::serve`] with `env` set in the program's environment (bounded resources,
    /// Task 11: the engine's QA server).
    #[must_use]
    pub fn serve_with(
        &self,
        argv: Vec<String>,
        cwd: PathBuf,
        env: BTreeMap<String, String>,
    ) -> ServeCall {
        let (frames, received) = mpsc::unbounded_channel();
        let id = self.next_id();
        let sent = line_of(&HelperRequest::Serve {
            id: id.clone(),
            argv,
            cwd,
            env,
        })
        .and_then(|line| {
            self.register(&id, Route::Frames(frames.clone()))?;
            self.send_line(line);
            Ok(())
        });
        if let Err(error) = sent {
            let _ = frames.send(Err(error));
        }
        ServeCall {
            client: self.clone(),
            id,
            frames: received,
        }
    }

    /// Runs one repository command (a check, an install: `call`) and waits for its end, at
    /// most its own timeout and [`COMMAND_SLACK`]: past that the call is cancelled (the helper
    /// kills its process group) and it is [`HostError::Unanswered`]. Dropping the future
    /// cancels it too.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused for a `cwd` outside a scanned clone.
    pub(crate) async fn command(&self, call: CommandCall) -> Result<CommandExit, HostError> {
        let within = Duration::from_millis(call.timeout_ms).saturating_add(COMMAND_SLACK);
        let reply = tokio::time::timeout(
            within,
            self.call(|id| HelperRequest::Command { id, command: call }),
        )
        .await
        .map_err(|_| HostError::Unanswered(within))??;
        command_exit(reply)
    }

    /// Clones `owner/name` from GitHub into `<root>/<name>` (user-flow P5, D11; the helper
    /// builds the address and runs its own recipe) and waits for its end, at most
    /// `helper::clone`'s timeout and [`COMMAND_SLACK`]. Its exit's code and tail, and the new
    /// folder's path once it ended `0`.
    ///
    /// # Errors
    /// As [`HostClient::probe`]; refused for a name that is no GitHub name, a `root` outside
    /// the machine's home or a folder that exists.
    pub async fn clone_repo(
        &self,
        (owner, name): (&str, &str),
        root: &Path,
    ) -> Result<(CommandExit, Option<PathBuf>), HostError> {
        let within = crate::helper::clone::CLONE_TIMEOUT.saturating_add(COMMAND_SLACK);
        let (owner, name, root) = (owner.to_owned(), name.to_owned(), root.to_path_buf());
        let reply = tokio::time::timeout(
            within,
            self.call(|id| HelperRequest::Clone {
                id,
                owner,
                name,
                root,
            }),
        )
        .await
        .map_err(|_| HostError::Unanswered(within))??;
        let path = match &reply {
            HelperReply::Exit { path, .. } => path.clone(),
            _ => None,
        };
        Ok((command_exit(reply)?, path))
    }

    /// Runs one call: its output, then its exit. Dropping the stream before the exit
    /// cancels the call. A call whose request line would be over the cap ends at once with
    /// [`HostError::TooLarge`], and nothing is sent.
    #[must_use]
    pub fn exec(&self, exec: Exec) -> ExecStream {
        let (events, received) = mpsc::unbounded_channel();
        let id = self.next_id();
        let sent = line_of(&HelperRequest::Exec {
            id: id.clone(),
            exec,
        })
        .and_then(|line| {
            self.register(&id, Route::Exec(events.clone()))?;
            self.send_line(line);
            Ok(())
        });
        if let Err(error) = sent {
            let _ = events.send(Err(error));
        }
        ExecStream {
            client: self.clone(),
            id,
            events: received,
            finished: false,
        }
    }

    /// The helper's system, as its `hello` named it (`std::env::consts::OS`).
    #[must_use]
    pub(crate) fn os(&self) -> Option<&str> {
        self.inner.helper.get().map(|info| info.os.as_str())
    }

    /// Installs `tool` with the helper's own recipe (user-flow P5, D6), from `base` in place of
    /// the official addresses (the fakes'; a release helper refuses it): its `out` frames (whole
    /// lines, each with a secret dropped by the helper), then its exit. Dropping the stream
    /// before the exit cancels the install, and the helper kills its process group.
    #[must_use]
    pub fn install(&self, tool: Tool, base: Option<String>) -> ExecStream {
        let (events, received) = mpsc::unbounded_channel();
        let id = self.next_id();
        let sent = line_of(&HelperRequest::Install {
            id: id.clone(),
            tool,
            base,
        })
        .and_then(|line| {
            self.register(&id, Route::Exec(events.clone()))?;
            self.send_line(line);
            Ok(())
        });
        if let Err(error) = sent {
            let _ = events.send(Err(error));
        }
        ExecStream {
            client: self.clone(),
            id,
            events: received,
            finished: false,
        }
    }

    /// Signs `tool` in with the helper's own sign-in (user-flow P5, D7): its `out` frames
    /// (whole lines, redacted by the helper), its `prompt` frames (the address and the one-time
    /// code), then its exit. Dropping the stream before the exit cancels the sign-in, and the
    /// helper kills its process group.
    #[must_use]
    pub fn sign_in(&self, tool: Tool) -> SignInStream {
        let (frames, received) = mpsc::unbounded_channel();
        let id = self.next_id();
        let sent = line_of(&HelperRequest::Login {
            id: id.clone(),
            tool,
        })
        .and_then(|line| {
            // A `prompt` is no end only on this route (helper 7, fix round 1).
            self.register(&id, Route::Frames(frames.clone()))?;
            self.send_line(line);
            Ok(())
        });
        if let Err(error) = sent {
            let _ = frames.send(Err(error));
        }
        SignInStream {
            client: self.clone(),
            id,
            frames: received,
            finished: false,
        }
    }

    /// Resolves once the helper is gone or going: its first `exiting` answer (it stops its
    /// calls to exit), or the end of its stdout, which fails every pending call.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut closed = self.inner.closed.clone();
        async move {
            // An error means the reader ended, which it does only once the helper is gone.
            let _ = closed.wait_for(|closed| *closed).await;
        }
    }

    /// Whether the helper is gone or going already, as [`HostClient::closed`] tells it: it
    /// answered a call `exiting`, or its stdout ended.
    #[must_use]
    pub(crate) fn is_closed(&self) -> bool {
        *self.inner.closed.borrow()
    }

    /// This connection to its helper, as a mark that keeps nothing open: a host that went and
    /// came back has a new one ([`Connection::is`]).
    #[must_use]
    pub(crate) fn connection(&self) -> Connection {
        Connection(Arc::downgrade(&self.inner))
    }

    /// Why the helper is gone, once [`HostClient::closed`] resolved: nothing known yet of a
    /// helper that is only going (it answered a call `exiting`).
    pub(crate) fn why_gone(&self) -> HostError {
        lock(&self.inner.routes)
            .ending
            .as_ref()
            .map_or_else(HostError::gone, Ending::error)
    }

    fn next_id(&self) -> String {
        format!("c{}", self.inner.next_id.fetch_add(1, Ordering::Relaxed))
    }

    /// Adds a route for `id`; an error once the helper is gone.
    fn register(&self, id: &str, route: Route) -> Result<(), HostError> {
        let mut routes = lock(&self.inner.routes);
        if let Some(ending) = &routes.ending {
            return Err(ending.error());
        }
        routes.calls.insert(id.to_owned(), route);
        Ok(())
    }

    fn send_line(&self, line: Vec<u8>) {
        // An error means the writer stopped: the helper's stdin is gone, and its stdout will
        // end, which fails the call.
        let _ = self.inner.requests.send(line);
    }

    /// Sends `cancel` for `id` when it is still routed, removing the route first so no frame
    /// of it is routed after the `cancel`.
    fn cancel(&self, id: &str) {
        let routed = lock(&self.inner.routes).calls.remove(id).is_some();
        if routed && let Ok(line) = line_of(&HelperRequest::Cancel { id: id.to_owned() }) {
            self.send_line(line);
        }
    }

    /// Sends the request `make` builds with a fresh id and waits for its reply. A caller
    /// that stops waiting (a timeout over the call) cancels the request, so the helper kills
    /// its tool runs (Ruling B-T1c).
    async fn call(
        &self,
        make: impl FnOnce(String) -> HelperRequest,
    ) -> Result<HelperReply, HostError> {
        let (reply, answer) = oneshot::channel();
        let id = self.next_id();
        let line = line_of(&make(id.clone()))?;
        self.register(&id, Route::Reply(reply))?;
        // Dropped with this future: once the reply came the route is gone, and it does nothing.
        let _unanswered = CancelOnDrop {
            client: self,
            id: &id,
        };
        self.send_line(line);
        // A dropped sender means the routes were dropped with the reader: the helper is gone.
        answer.await.unwrap_or_else(|_| Err(HostError::gone()))
    }
}

impl HostClient {
    /// Sends the [`BlockingRead`] `kind` that `make` builds and waits for its reply, unless an
    /// earlier one of that kind has not answered: then [`HostError::Busy`] at once, nothing
    /// sent. A caller that stops waiting sends no `cancel`: the helper's thread runs on anyway,
    /// and the route stays until its answer, so no second read of the kind goes meanwhile.
    async fn blocking_call(
        &self,
        kind: BlockingRead,
        make: impl FnOnce(String) -> HelperRequest,
    ) -> Result<HelperReply, HostError> {
        let (reply, answer) = oneshot::channel();
        let id = self.next_id();
        let line = line_of(&make(id.clone()))?;
        {
            let mut routes = lock(&self.inner.routes);
            if let Some(ending) = &routes.ending {
                return Err(ending.error());
            }
            if routes.blocking.values().any(|running| *running == kind) {
                return Err(HostError::Busy(kind.name()));
            }
            routes.calls.insert(id.clone(), Route::Reply(reply));
            routes.blocking.insert(id, kind);
        }
        self.send_line(line);
        // A dropped sender means the routes were dropped with the reader: the helper is gone.
        answer.await.unwrap_or_else(|_| Err(HostError::gone()))
    }
}

/// Cancels a request whose caller stopped waiting before its reply.
struct CancelOnDrop<'a> {
    client: &'a HostClient,
    id: &'a str,
}

impl Drop for CancelOnDrop<'_> {
    fn drop(&mut self) {
        self.client.cancel(self.id);
    }
}

/// `request` as one line, with its newline.
///
/// # Errors
/// [`HostError::TooLarge`] when the line without its newline is over [`MAX_LINE_BYTES`], the
/// helper's cap; [`HostError::Unwritable`] when it is not JSON text.
fn line_of(request: &HelperRequest) -> Result<Vec<u8>, HostError> {
    let mut line = serde_json::to_vec(request).map_err(HostError::Unwritable)?;
    if line.len() > MAX_LINE_BYTES {
        return Err(HostError::TooLarge { bytes: line.len() });
    }
    line.push(b'\n');
    Ok(line)
}

/// The `hello` answer as this build takes it.
fn check_version(
    protocol: u32,
    version: String,
    os: String,
    arch: String,
) -> Result<HelperInfo, HostError> {
    if protocol != HELPER_PROTOCOL {
        return Err(HostError::OutOfDate {
            helper: format!("{version} (protocol {protocol})"),
        });
    }
    if version != env!("CARGO_PKG_VERSION") {
        return Err(HostError::OutOfDate { helper: version });
    }
    Ok(HelperInfo { version, os, arch })
}

/// A running call's events: [`ExecEvent::Out`] chunks, then one [`ExecEvent::Exit`], or an
/// error (the helper refused the call, or exited). Nothing follows the exit or an error.
#[derive(Debug)]
pub struct ExecStream {
    client: HostClient,
    id: String,
    events: mpsc::UnboundedReceiver<Result<ExecEvent, HostError>>,
    finished: bool,
}

impl ExecStream {
    /// The next event, or `None` after the last one.
    ///
    /// Cancel-safe: an event not yet taken stays queued.
    pub async fn next(&mut self) -> Option<Result<ExecEvent, HostError>> {
        if self.finished {
            return None;
        }
        // The route holds a sender until the exit or an error is sent, so the channel never
        // ends before one of them.
        let event = self.events.recv().await?;
        if matches!(event, Ok(ExecEvent::Exit { .. }) | Err(_)) {
            self.finished = true;
        }
        Some(event)
    }
}

impl ExecStream {
    /// Stops the call and keeps reading it: a `cancel` that leaves the call routed, so its
    /// `exit` still comes (the helper sends it once the call's group is gone). Nothing is sent
    /// once the call ended.
    pub(crate) fn stop(&self) {
        let routed = lock(&self.client.inner.routes).calls.contains_key(&self.id);
        if routed
            && let Ok(line) = line_of(&HelperRequest::Cancel {
                id: self.id.clone(),
            })
        {
            self.client.send_line(line);
        }
    }
}

impl Drop for ExecStream {
    /// Cancels the call while it is still routed: before its exit, and also after an event
    /// that ended the stream but not the call (an `out` frame that is not base64). Removing
    /// the route first means no frame of the call is routed after the `cancel`.
    fn drop(&mut self) {
        self.client.cancel(&self.id);
    }
}

/// What a running sign-in says: its output, what it asks the user, then its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInEvent {
    /// A chunk of its output (whole lines, each with a secret dropped).
    Out {
        /// Which stream.
        stream: Stream,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// The address to open and the one-time code, as far as its output named them.
    Prompt {
        /// The sign-in's address.
        url: Option<String>,
        /// The one-time code to type there.
        code: Option<String>,
    },
    /// Its end, after its last output.
    Exit {
        /// Its exit code; none when a signal ended it.
        code: Option<i32>,
        /// The signal that ended it (Unix only).
        signal: Option<i32>,
        /// Killed for running past its timeout.
        timed_out: bool,
    },
}

/// A running sign-in's events ([`HostClient::sign_in`]): [`SignInEvent`]s up to one
/// [`SignInEvent::Exit`], or an error. Nothing follows the exit or an error.
#[derive(Debug)]
pub struct SignInStream {
    client: HostClient,
    id: String,
    frames: mpsc::UnboundedReceiver<Result<HelperReply, HostError>>,
    finished: bool,
}

impl SignInStream {
    /// The next event, or `None` after the last one.
    ///
    /// Cancel-safe: an event not yet taken stays queued.
    pub async fn next(&mut self) -> Option<Result<SignInEvent, HostError>> {
        if self.finished {
            return None;
        }
        let event = match self.frames.recv().await? {
            Ok(HelperReply::Out { stream, base64, .. }) => STANDARD
                .decode(base64)
                .map(|bytes| SignInEvent::Out { stream, bytes })
                .map_err(|_| HostError::Unexpected("out (not base64)")),
            Ok(HelperReply::Prompt { url, code, .. }) => Ok(SignInEvent::Prompt { url, code }),
            Ok(HelperReply::Exit {
                code,
                signal,
                timed_out,
                ..
            }) => Ok(SignInEvent::Exit {
                code,
                signal,
                timed_out,
            }),
            Ok(other) => Err(HostError::Unexpected(other.kind())),
            Err(error) => Err(error),
        };
        if !matches!(
            event,
            Ok(SignInEvent::Out { .. } | SignInEvent::Prompt { .. })
        ) {
            self.finished = true;
        }
        Some(event)
    }

    /// Stops the sign-in and keeps reading it, as [`ExecStream::stop`]: its `exit` still comes.
    pub(crate) fn stop(&self) {
        let routed = lock(&self.client.inner.routes).calls.contains_key(&self.id);
        if routed
            && let Ok(line) = line_of(&HelperRequest::Cancel {
                id: self.id.clone(),
            })
        {
            self.client.send_line(line);
        }
    }

    /// Where the user's code for this sign-in goes, apart from the stream.
    #[must_use]
    pub fn input(&self) -> SignInInput {
        SignInInput {
            client: self.client.clone(),
            id: self.id.clone(),
        }
    }
}

impl Drop for SignInStream {
    /// Cancels the sign-in while it is still routed, as an [`ExecStream`]'s drop does.
    fn drop(&mut self) {
        self.client.cancel(&self.id);
    }
}

/// Sends the user's code to one running sign-in (`input`; no reply: a refusal is an `error`
/// with no id, which ends no call).
#[derive(Debug, Clone)]
pub struct SignInInput {
    client: HostClient,
    id: String,
}

impl SignInInput {
    /// Writes `code` to the sign-in's stdin, while the sign-in is routed (nothing once it
    /// ended). The code is never logged.
    pub fn send(&self, code: &SignInCode) {
        let routed = lock(&self.client.inner.routes).calls.contains_key(&self.id);
        if routed
            && let Ok(line) = line_of(&HelperRequest::Input {
                id: self.id.clone(),
                text: code.clone(),
            })
        {
            self.client.send_line(line);
        }
    }
}

/// A running `serve` call: [`ServeCall::started`], then [`ServeCall::exit`].
#[derive(Debug)]
pub struct ServeCall {
    client: HostClient,
    id: String,
    frames: mpsc::UnboundedReceiver<Result<HelperReply, HostError>>,
}

impl ServeCall {
    /// The server's pid, once it runs.
    ///
    /// # Errors
    /// The helper refused the call or is gone, or the call ended before it ran
    /// ([`HostError::Unexpected`] `exit`).
    pub async fn started(&mut self) -> Result<u32, HostError> {
        match self.next().await? {
            HelperReply::Started { pid, .. } => Ok(pid),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// The server's end, after [`ServeCall::started`].
    ///
    /// # Errors
    /// The helper is gone, or answered another frame.
    pub async fn exit(&mut self) -> Result<ServeExit, HostError> {
        match self.next().await? {
            HelperReply::Exit {
                code,
                signal,
                stderr_tail,
                tail,
                ..
            } => Ok(ServeExit {
                code,
                signal,
                stderr_tail,
                output: tail,
            }),
            other => Err(HostError::Unexpected(other.kind())),
        }
    }

    /// Stops the server and waits up to `within` for its end, so its port is free before
    /// another server takes it: a `cancel` that keeps the call routed, then its `exit`, which
    /// it gives back (none when it did not come in time, or the helper is gone). Dropping the
    /// call afterwards sends nothing more.
    pub(crate) async fn stop(&mut self, within: Duration) -> Option<ServeExit> {
        if let Ok(line) = line_of(&HelperRequest::Cancel {
            id: self.id.clone(),
        }) {
            self.client.send_line(line);
        }
        let Ok(exit) = tokio::time::timeout(within, self.exit()).await else {
            tracing::debug!(id = self.id, "the stopped server did not end in time");
            return None;
        };
        exit.ok()
    }

    async fn next(&mut self) -> Result<HelperReply, HostError> {
        // The route holds a sender until its last frame or an error is sent.
        self.frames
            .recv()
            .await
            .unwrap_or_else(|| Err(HostError::gone()))
    }
}

impl Drop for ServeCall {
    /// Cancels the call while it is still routed: a server not yet ended is stopped.
    fn drop(&mut self) {
        self.client.cancel(&self.id);
    }
}

/// Writes each request line until every sender is gone, then closes stdin.
async fn write_requests<W: AsyncWrite + Unpin>(
    mut stdin: W,
    mut requests: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    while let Some(line) = requests.recv().await {
        let written = match stdin.write_all(&line).await {
            Ok(()) => stdin.flush().await,
            Err(error) => Err(error),
        };
        if let Err(error) = written {
            // The helper's stdout ends with it, which fails the pending calls.
            tracing::debug!(%error, "the helper's stdin is closed");
            return;
        }
    }
}

/// The longest helper stderr line kept; a longer one is dropped.
const MAX_STDERR_LINE: usize = 64 * 1024;

/// How much of the helper's stderr [`HostError::Gone`] carries.
const STDERR_TAIL_BYTES: usize = 4 * 1024;

/// How long a helper whose stdout ended may take to exit and to end its stderr. Bounded because
/// neither has to come: a helper can close its stdout and go on, and an ssh connection master
/// (`ControlPersist` in the user's config) keeps ssh's stderr open after ssh exits.
pub(super) const END_WAIT: Duration = Duration::from_secs(2);

/// Logs each line of a child's stderr (a helper's own log, at its own level, `wsl.exe`'s and `ssh`'s
/// messages) as the controller's, led by `who`, and keeps its tail, until it ends.
pub(crate) async fn log_stderr(
    who: &'static str,
    stderr: ChildStderr,
    pid: Option<u32>,
    tail: Arc<Mutex<String>>,
) {
    let mut lines = LineReader::new(stderr, MAX_STDERR_LINE);
    while let Ok(Some(line)) = lines.next().await {
        let text = match line {
            Line::Text(text) => text,
            Line::NotUtf8(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Line::TooLong => {
                tracing::warn!(pid, "{who}: a stderr line over 64 KiB");
                continue;
            }
        };
        tracing::warn!(pid, "{who}: {text}");
        keep_tail(
            &mut tail.lock().unwrap_or_else(PoisonError::into_inner),
            &text,
        );
    }
}

/// Adds `line` to `tail`, keeping the last [`STDERR_TAIL_BYTES`] whole characters.
fn keep_tail(tail: &mut String, line: &str) {
    tail.push_str(line);
    tail.push('\n');
    if tail.len() > STDERR_TAIL_BYTES {
        tail.drain(..tail.ceil_char_boundary(tail.len() - STDERR_TAIL_BYTES));
    }
}

/// Waits for the helper's exit and says its code; none when a signal ended it. `kill` kills it,
/// after the grace it names; its sender dropped (a `connect` that went well) kills nothing: a helper
/// stopped by its stdin's end runs its own clean-up. This task reaps it.
async fn wait_for_exit(mut child: Child, kill: oneshot::Receiver<Duration>) -> Option<i32> {
    let status = tokio::select! {
        status = child.wait() => status,
        killed = kill => {
            if let Ok(grace) = killed {
                if !grace.is_zero() {
                    let _ = tokio::time::timeout(grace, child.wait()).await;
                }
                // Of one that has exited, an error that says so.
                let _ = child.start_kill();
            }
            child.wait().await
        }
    };
    status.ok()?.code()
}

/// What tells how a helper ended, once its stdout has.
struct HelperEnd {
    exit: JoinHandle<Option<i32>>,
    stderr: JoinHandle<()>,
    tail: Arc<Mutex<String>>,
}

impl HelperEnd {
    /// Its exit code and stderr tail, waiting for each at most [`END_WAIT`]: what came by then.
    async fn ending(self) -> Ending {
        let (code, _) = tokio::join!(
            tokio::time::timeout(END_WAIT, self.exit),
            tokio::time::timeout(END_WAIT, self.stderr),
        );
        let tail = self.tail.lock().unwrap_or_else(PoisonError::into_inner);
        Ending {
            code: code.ok().and_then(Result::ok).flatten(),
            stderr_tail: (!tail.trim().is_empty()).then(|| tail.clone()),
        }
    }
}

/// Routes each frame from the helper by id until its stdout ends; then, with how it ended, fails
/// every pending call and marks the client closed (at its first `exiting` call already).
async fn read_frames(
    stdout: ChildStdout,
    routes: SharedRoutes,
    closed: watch::Sender<bool>,
    end: HelperEnd,
) {
    let mut lines = LineReader::new(stdout, MAX_LINE_BYTES);
    loop {
        match lines.next().await {
            Ok(Some(Line::Text(text))) => match serde_json::from_str::<HelperReply>(&text) {
                Ok(frame) => {
                    // A helper that stops its calls as `exiting` is going: the client counts as
                    // closed before the stopped call hears of it, so whoever runs the call again
                    // waits for a new helper rather than handing it to this one.
                    if matches!(
                        frame,
                        HelperReply::Error {
                            code: HelperErrorCode::Exiting,
                            ..
                        }
                    ) {
                        closed.send_replace(true);
                    }
                    route(&routes, frame);
                }
                Err(error) => tracing::warn!(%error, "the helper wrote a line that is not a frame"),
            },
            Ok(Some(Line::TooLong)) => tracing::warn!("the helper wrote a line over 32 MiB"),
            Ok(Some(Line::NotUtf8(_))) => tracing::warn!("the helper wrote a line not in UTF-8"),
            Ok(None) => break,
            Err(error) => {
                tracing::debug!(%error, "reading the helper failed");
                break;
            }
        }
    }
    let ending = end.ending().await;
    tracing::info!(code = ?ending.code, "the helper ended");
    lock(&routes).close(ending);
    closed.send_replace(true);
}

/// Hands `frame` to the call whose id it carries.
fn route(routes: &SharedRoutes, frame: HelperReply) {
    let Some(id) = frame.call_id().map(str::to_owned) else {
        if let HelperReply::Error { code, message, .. } = &frame {
            // Ruling T3c: an unreadable line or a refused duplicate id; no call ends with it.
            tracing::warn!(?code, message, "the helper refused a request line");
        }
        return;
    };
    let mut routes = lock(routes);
    // An exec's or an install's `out`, a serve's `started` and a sign-in's `prompt` are followed
    // by more of the call's frames.
    let ends = !matches!(
        frame,
        HelperReply::Out { .. } | HelperReply::Started { .. } | HelperReply::Prompt { .. }
    );
    if ends {
        // A blocking read answered: the next of its kind may go.
        routes.blocking.remove(&id);
    }
    let route = if ends {
        routes.calls.remove(&id)
    } else {
        match routes.calls.get(&id) {
            Some(Route::Exec(events)) => Some(Route::Exec(events.clone())),
            Some(Route::Frames(frames)) => Some(Route::Frames(frames.clone())),
            _ => None,
        }
    };
    match (route, frame) {
        (Some(Route::Exec(events)), frame) => {
            let _ = events.send(exec_event(frame));
        }
        (Some(Route::Frames(frames)), HelperReply::Error { code, message, .. }) => {
            let _ = frames.send(Err(refusal(code, message)));
        }
        (Some(Route::Frames(frames)), frame) => {
            let _ = frames.send(Ok(frame));
        }
        (Some(Route::Reply(reply)), HelperReply::Error { code, message, .. }) => {
            let _ = reply.send(Err(refusal(code, message)));
        }
        (Some(Route::Reply(reply)), frame) => {
            let _ = reply.send(Ok(frame));
        }
        (None, frame) => {
            // A reply to a call whose caller stopped waiting, or a cancelled exec.
            tracing::debug!(id, kind = frame.kind(), "a frame for no pending call");
        }
    }
}

/// An exec's frame as its stream's event.
fn exec_event(frame: HelperReply) -> Result<ExecEvent, HostError> {
    match frame {
        HelperReply::Out { stream, base64, .. } => STANDARD
            .decode(base64)
            .map(|bytes| ExecEvent::Out { stream, bytes })
            .map_err(|_| HostError::Unexpected("out (not base64)")),
        HelperReply::Exit {
            code,
            signal,
            timed_out,
            ..
        } => Ok(ExecEvent::Exit {
            code,
            signal,
            timed_out,
        }),
        HelperReply::Error { code, message, .. } => Err(refusal(code, message)),
        other => Err(HostError::Unexpected(other.kind())),
    }
}

/// An `error` frame as the call's error: [`HostError::Gone`] when the helper's exit stopped
/// the call (code `exiting`), else [`HostError::Refused`].
fn refusal(code: HelperErrorCode, message: String) -> HostError {
    match code {
        HelperErrorCode::Exiting => HostError::gone(),
        code => HostError::Refused { code, message },
    }
}

/// A fake helper for the tests of the blocking reads (final review I4): a `sh` script that
/// answers `hello` as this build, writes each later request line to `<dir>/requests`, and
/// answers a `room` (empty) after `room_after` seconds, or nothing at all. Unix only.
#[cfg(test)]
#[cfg(unix)]
pub(crate) mod quiet_helper {
    use std::path::Path;

    use super::HostClient;
    use crate::host::Launcher;
    use crate::host::protocol::HELPER_PROTOCOL;

    /// A client of the fake helper in `dir`.
    pub(crate) async fn connect(dir: &Path, room_after: Option<&str>) -> HostClient {
        use std::os::unix::fs::PermissionsExt as _;

        let log = dir.join("requests");
        let fake = dir.join("quiet-helper");
        let id_of = r#"id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')"#;
        let room = room_after.map_or_else(String::new, |after| {
            format!(
                r#"case "$line" in *'"type":"room"'*) (sleep {after}; printf '{{"type":"room","id":"%s","room":{{"disks":[],"memory":null}}}}\n' "$id") & ;; esac"#
            )
        });
        let script = format!(
            r#"#!/bin/sh
read -r line
{id_of}
printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id"
while read -r line; do
  {id_of}
  printf '%s\n' "$line" >> '{log}'
  {room}
done
"#,
            version = env!("CARGO_PKG_VERSION"),
            log = log.display(),
        );
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        HostClient::connect(&Launcher::local_at(&fake))
            .await
            .unwrap()
    }

    /// The `type` of each request the fake helper in `dir` got after `hello`, in order.
    pub(crate) fn sent(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("requests"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let frame: serde_json::Value = serde_json::from_str(line).unwrap();
                frame["type"].as_str().unwrap().to_owned()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CommandExit, HostError, LOGIN_ENV_WARNING, STDERR_TAIL_BYTES, command_exit, keep_tail,
    };

    /// Final review I4: a blocking read the helper never answers is not cancelled, and no
    /// second read of its kind goes while it has not answered; a read of another kind still
    /// goes. The sent requests are read once the helper had time to log them.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_blocking_read_that_never_answers_sends_no_second() {
        use std::time::Duration;

        use super::quiet_helper;

        let dir = tempfile::tempdir().unwrap();
        let client = quiet_helper::connect(dir.path(), None).await;
        let short = Duration::from_millis(300);
        for _ in 0..3 {
            let read = tokio::time::timeout(short, client.room(&[])).await;
            assert!(
                matches!(read, Err(_) | Ok(Err(HostError::Busy("room")))),
                "{read:?}"
            );
        }
        assert!(matches!(
            tokio::time::timeout(short, client.room(&[])).await,
            Ok(Err(HostError::Busy("room")))
        ));
        for _ in 0..2 {
            let read = tokio::time::timeout(short, client.stages()).await;
            assert!(
                matches!(read, Err(_) | Ok(Err(HostError::Busy("stages")))),
                "{read:?}"
            );
        }
        tokio::time::sleep(short).await;
        assert_eq!(quiet_helper::sent(dir.path()), ["room", "stages"]);
    }
    use crate::host::protocol::HelperReply;

    fn exit(code: Option<i32>, stderr_tail: Option<&str>, tail: Option<&str>) -> HelperReply {
        HelperReply::Exit {
            id: "k".to_owned(),
            code,
            signal: None,
            timed_out: false,
            stderr_tail: stderr_tail.map(str::to_owned),
            tail: tail.map(str::to_owned),
            stdout: None,
            truncated: false,
            path: None,
        }
    }

    /// A check's end: its tail; a program that did not run: its reason as `not_run`.
    #[test]
    fn a_tail_commands_exit_carries_its_tail_or_why_it_did_not_run() {
        let ran = command_exit(exit(Some(1), None, Some("1 failed"))).unwrap();
        assert_eq!((ran.not_run, ran.tail.as_str()), (None, "1 failed"));
        let missing = "pnpm not found on this machine's PATH";
        let not_run = command_exit(exit(None, Some(missing), Some(""))).unwrap();
        assert_eq!(
            (not_run.not_run.as_deref(), not_run.tail.as_str()),
            (Some(missing), "")
        );
    }

    /// A reviewer's end: its whole stdout, `truncated`, and its stderr's tail as `tail`, never
    /// as `not_run`.
    #[test]
    fn a_whole_commands_exit_carries_its_stdout_and_its_stderr_tail() {
        let HelperReply::Exit {
            id,
            code,
            signal,
            timed_out,
            ..
        } = exit(Some(0), None, None)
        else {
            unreachable!()
        };
        let reply = HelperReply::Exit {
            id,
            code,
            signal,
            timed_out,
            stderr_tail: Some("a warning".to_owned()),
            tail: None,
            stdout: Some("END FINDINGS".to_owned()),
            truncated: true,
            path: None,
        };
        assert_eq!(
            command_exit(reply).unwrap(),
            CommandExit {
                code: Some(0),
                signal: None,
                timed_out: false,
                not_run: None,
                tail: "a warning".to_owned(),
                stdout: Some("END FINDINGS".to_owned()),
                truncated: true,
            }
        );
    }

    fn gone_of(code: Option<i32>, stderr_tail: Option<&str>) -> String {
        HostError::Gone {
            code,
            stderr_tail: stderr_tail.map(str::to_owned),
        }
        .to_string()
    }

    fn gone(stderr_tail: Option<&str>) -> String {
        gone_of(Some(255), stderr_tail)
    }

    #[test]
    fn only_exit_255_makes_the_tail_the_reason() {
        for code in [None, Some(0), Some(1), Some(127)] {
            assert_eq!(
                gone_of(code, Some("a line\n")),
                "the helper exited",
                "{code:?}"
            );
        }
    }

    #[test]
    fn a_warning_is_no_reason() {
        let warning = "Warning: Permanently added 'acme-box' to the list of known hosts.\n";
        assert_eq!(gone(Some(warning)), "the helper exited");
        assert_eq!(gone(Some(&format!("refused\n{warning}"))), "refused");
        assert_eq!(gone(Some(&format!("{warning}refused\n"))), "refused");
    }

    #[test]
    fn the_login_env_warning_is_no_reason() {
        let warning = format!("2026-11-09T14:34:01Z  WARN helper: {LOGIN_ENV_WARNING} shell=x\n");
        assert_eq!(gone(Some(&warning)), "the helper exited");
        assert_eq!(gone(Some(&format!("refused\n{warning}"))), "refused");
    }

    #[test]
    fn gone_says_the_last_line_with_anything_on_it() {
        assert_eq!(gone(None), "the helper exited");
        assert_eq!(gone(Some(" \n\n")), "the helper exited");
        assert_eq!(
            gone(Some("Warning\nPermission denied\n")),
            "Permission denied"
        );
        assert_eq!(
            gone(Some("Permission denied (publickey).\n  \n")),
            "Permission denied (publickey)."
        );
    }

    #[test]
    fn the_tail_keeps_the_last_4_kib_in_whole_characters() {
        let mut tail = String::new();
        keep_tail(&mut tail, "first");
        keep_tail(&mut tail, "second");
        assert_eq!(tail, "first\nsecond\n");

        keep_tail(&mut tail, &"é".repeat(STDERR_TAIL_BYTES));
        keep_tail(&mut tail, "last");
        assert!(tail.len() <= STDERR_TAIL_BYTES, "{}", tail.len());
        assert!(tail.len() >= STDERR_TAIL_BYTES - 1, "{}", tail.len());
        assert!(tail.ends_with("éé\nlast\n"), "{tail}");
    }

    /// A `hello` that never came: the helper is killed, not left to its 30 s.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_kill_ends_a_helper_and_no_code_comes_of_a_signal() {
        use std::time::Duration;

        use tokio::sync::oneshot;

        use super::wait_for_exit;

        let (kill, killed) = oneshot::channel();
        // `sleep` itself, no shell: the kill reaches the one process. A `sh -c` that forks its
        // command rather than exec it would leave `sleep` running its 30 s past the test.
        let child = tokio::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let exit = tokio::spawn(wait_for_exit(child, killed));
        kill.send(Duration::ZERO).unwrap();
        let code = tokio::time::timeout(Duration::from_secs(5), exit)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(code, None);
    }

    /// A `connect` that went well drops its `kill`: the helper runs on, and its code still comes.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_dropped_kill_kills_nothing() {
        use std::time::Duration;

        use tokio::sync::oneshot;

        use super::wait_for_exit;

        let child = tokio::process::Command::new("sh")
            .args(["-c", "sleep 0.3; exit 9"])
            .spawn()
            .unwrap();
        let (kill, killed) = oneshot::channel::<Duration>();
        drop(kill);
        let code = tokio::time::timeout(Duration::from_secs(5), wait_for_exit(child, killed))
            .await
            .unwrap();
        assert_eq!(code, Some(9));
    }

    /// Helper 7 (fix round 1, I1): during a sign-in, a refused `input` (an `error` with no id)
    /// ends no call, and the sign-in's `prompt` frames are no end either: its later `prompt`
    /// and its `exit` still reach the call.
    #[test]
    fn a_refused_input_during_a_sign_in_leaves_its_later_frames_read() {
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        use super::{Route, Routes, route};
        use crate::host::protocol::HelperErrorCode;

        let (frames, mut read) = tokio::sync::mpsc::unbounded_channel();
        let routes = Arc::new(Mutex::new(Routes {
            ending: None,
            calls: HashMap::from([("l".to_owned(), Route::Frames(frames))]),
            blocking: HashMap::new(),
        }));
        let prompt = |code: &str| HelperReply::Prompt {
            id: "l".to_owned(),
            url: Some("https://github.com/login/device".to_owned()),
            code: Some(code.to_owned()),
        };
        route(&routes, prompt("ABCD-1234"));
        route(
            &routes,
            HelperReply::Error {
                id: None,
                code: HelperErrorCode::Refused,
                message: "no running call of this id reads stdin".to_owned(),
            },
        );
        route(&routes, prompt("EFGH-5678"));
        let HelperReply::Exit {
            code,
            signal,
            timed_out,
            stderr_tail,
            tail,
            stdout,
            truncated,
            path,
            ..
        } = exit(Some(0), None, None)
        else {
            panic!("not an exit");
        };
        route(
            &routes,
            HelperReply::Exit {
                id: "l".to_owned(),
                code,
                signal,
                timed_out,
                stderr_tail,
                tail,
                stdout,
                truncated,
                path,
            },
        );
        let mut kinds = Vec::new();
        while let Ok(frame) = read.try_recv() {
            kinds.push(frame.unwrap().kind());
        }
        assert_eq!(kinds, ["prompt", "prompt", "exit"]);
    }
}
