//! The helper server: requests on stdin, frames on stdout, until stdin ends.
//!
//! One loop owns the helper's state: the tools of the last probe, the real paths of the last
//! scan's clones, the command `PATH` (read once, from `hello` on, `command::command_env`, with whether an API key is set there; a
//! probe waits for it, as it looks for the tools and the command reviewers `codex` and
//! `gemini` there, issue #24: the `PATH` it searched is the one their versions, login checks,
//! token and sign-ins run with), in WSL the Windows drive of the distro's disk (read in the background from the first `room` on, until a read answers) and the running calls. It starts each `exec`, `serve` and `command` itself, so a `cancel` always
//! finds a call that was started (a `command` or `serve` that waits for the command `PATH` is
//! a pending request until then), each `install`'s recipe (`install`), each `login`'s sign-in (`login`, which takes the `input`s of its id) and each `clone`'s (`clone`, user-flow P5 D11). Slow work (a probe, a scan, a login check, a call) runs on
//! its own task and comes back to the loop, which updates the state before the reply is
//! queued: a reply the controller reads is always in force. One writer task writes the
//! frames. When stdin ends, every running call is stopped at once (TERM, [`GRACE`], KILL; see
//! `exec`) and the helper waits for them together, then exits 0. With `--owner` (Unix) each running
//! call's group is also written to a file (`pids`) and deleted at the call's end, and the groups the files
//! of a helper that was killed name are stopped in the background at the start.
//!
//! Stdout carries frames only, and nothing logs a frame's contents: the token and the
//! output of `claude auth status` (its email and organisation) never reach the log.

use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _};
use tokio::process::Command;
use tokio::sync::{OnceCell, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};

use super::clones::{self, CloneScan};
use super::command::{self, Begun};
use super::exec::{self, Group, KillOnDrop, Limits, Refusal, Sink};
#[cfg(unix)]
use super::pids;
use super::probe::{self, ProbedTool, ToolOverrides};
use super::transcript::Transcripts;
use super::{clone, install, login, ports, procs, read, room, serve, stage, trust};
use crate::domain::tools::{SignInCode, Tool};
use crate::host::protocol::{
    Auth, ClaudeAuth, CommandCall, Exec, GhAuth, HELPER_PROTOCOL, HelperErrorCode, HelperReply,
    HelperRequest, MAX_LINE_BYTES, PathFrom, Probe, StagedFile, ToolInfo,
};
use crate::lines::{Line, LineReader};
use crate::store::{Clock as _, SystemClock};

/// The file whose presence means the helper runs in WSL (Linux only).
const WSL_INTEROP: &str = "/proc/sys/fs/binfmt_misc/WSLInterop";

/// How long a probe, login check or token call may take before it is killed.
const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a command reviewer's `--version` may take before it is killed and the reviewer is
/// listed with no version: the probe, the logins and the scan share the controller's 60 s, and
/// the reviewers are read at the same time, so they hold the probe this long at most.
const REVIEWER_VERSION_TIMEOUT: Duration = Duration::from_secs(5);

/// Frames queued for the writer; a full queue holds the senders back.
const FRAME_QUEUE: usize = 64;

/// How long a stopped call has between SIGTERM and SIGKILL (Ruling T3a): `cancel`, the
/// timeout and the helper's exit all give it.
pub const GRACE: Duration = Duration::from_secs(5);

/// How much longer than the grace the helper's exit waits for the work in flight to be
/// answered (a stopped call's output to drain), and then at most for stdout to be written.
const DRAIN_MARGIN: Duration = Duration::from_secs(1);

/// Serves helper requests on `input`, writing frames to `output`, until `input` ends.
/// `grace` is how long a stopped call has between SIGTERM and SIGKILL; the binary passes
/// [`GRACE`].
///
/// Every request read before `input` ends is answered: the exit stops the running calls,
/// waits for the work in flight (up to the grace and [`DRAIN_MARGIN`]), and returns once the
/// writer has written every reply. A call the exit stopped is answered with an `error` of
/// code `exiting`, not its exit: it did not end by itself.
///
/// # Errors
/// An I/O error of `input` or `output`. Either way every running call is stopped first.
pub async fn run<R, W>(input: R, output: W, grace: Duration) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    run_until(input, output, grace, std::future::pending(), None).await
}

/// [`run`], which also exits as on the end of `input` once `stop` resolves: the binary's
/// SIGTERM (Ruling B-T3a). With an `owner` (`--owner`, Unix) it writes a file for each running
/// call and, at its start, stops the groups the files of a helper that died name (`pids`);
/// with none it does neither.
///
/// # Errors
/// As [`run`].
pub async fn run_until<R, W>(
    input: R,
    output: W,
    grace: Duration,
    stop: impl Future<Output = ()>,
    owner: Option<&str>,
) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let pids = owner.and_then(|owner| helper_state_dir().map(|state| (state, owner)));
    run_in(
        input,
        output,
        grace,
        stop,
        pids.as_ref().map(|(s, o)| (s.as_path(), *o)),
    )
    .await
}

/// [`run_until`] with the state folder it records calls in, and the owner.
async fn run_in<R, W>(
    input: R,
    output: W,
    grace: Duration,
    stop: impl Future<Output = ()>,
    pids: Option<(&Path, &str)>,
) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let mut stop = std::pin::pin!(stop);
    let (frames, queued) = mpsc::channel(FRAME_QUEUE);
    let mut writer = tokio::spawn(write_frames(output, queued));
    let (done_tx, mut done) = mpsc::unbounded_channel();
    let mut server = Server {
        frames,
        done: done_tx,
        grace,
        tools: HashMap::new(),
        tool_path: None,
        clones: Vec::new(),
        calls: HashMap::new(),
        pending: HashMap::new(),
        exiting: false,
        tasks: JoinSet::new(),
        transcripts: Arc::default(),
        command_path: Arc::default(),
        windows_drive: Arc::default(),
        #[cfg(unix)]
        pids: None,
    };
    #[cfg(unix)]
    if let Some((state, owner)) = pids {
        server.watch_pids(pids::dir_of(state, owner));
    }
    #[cfg(not(unix))]
    let _ = pids;
    let mut lines = LineReader::new(input, MAX_LINE_BYTES);
    let (result, writer) = loop {
        tokio::select! {
            line = lines.next() => match line {
                Ok(Some(line)) => server.line(line).await,
                Ok(None) => break (Ok(()), Some(writer)),
                Err(error) => break (Err(error), Some(writer)),
            },
            Some(finished) = done.recv() => server.finished(finished).await,
            () = &mut stop => {
                tracing::debug!("stopping: SIGTERM");
                break (Ok(()), Some(writer));
            }
            written = &mut writer => {
                let error = match written {
                    Ok(Ok(())) => io::Error::new(io::ErrorKind::BrokenPipe, "stdout closed"),
                    Ok(Err(error)) => error,
                    Err(error) => io::Error::other(error),
                };
                break (Err(error), None);
            }
        }
    };
    let written = server.shut_down(&mut done, writer).await;
    result.and(written)
}

/// What a task hands back to the loop.
enum Finished {
    /// A probe: the reply, the tools it found for `exec`, and the `PATH` they run with.
    Probed {
        id: String,
        probe: Probe,
        tools: HashMap<ProbedTool, PathBuf>,
        tool_path: OsString,
    },
    /// A scan: the clones and roots, and the clones' real paths for `exec`'s `cwd` check.
    Scanned {
        id: String,
        scan: CloneScan,
        real: Vec<PathBuf>,
    },
    /// A call ended; its `exit` frame (or error).
    Ended { id: String, reply: HelperReply },
    /// The command `PATH` was read for a request that waited for it, which starts now.
    PathRead {
        id: String,
        waiting: Waiting,
        path: OsString,
    },
    /// The reply to request `id`, which changes no state.
    Reply { id: String, reply: HelperReply },
}

/// A request that runs a program on the command `PATH`, so waits for its read.
enum Waiting {
    /// A `command`.
    Command(CommandCall),
    /// A `serve`.
    Serve {
        argv: Vec<String>,
        cwd: PathBuf,
        env: BTreeMap<String, String>,
    },
}

/// A running call, as the loop holds it.
struct Call {
    group: Arc<Group>,
    /// Fired by `cancel` or the helper's exit; taken, so a second `cancel` does nothing.
    stop: Option<oneshot::Sender<()>>,
    /// Where an `input` goes: a sign-in that reads the user's code; none for any other call.
    input: Option<mpsc::UnboundedSender<String>>,
}

impl Call {
    fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            // An error means the call ended already; its `exit` is on its way.
            let _ = stop.send(());
        }
    }
}

struct Server {
    frames: mpsc::Sender<HelperReply>,
    done: mpsc::UnboundedSender<Finished>,
    grace: Duration,
    /// The last probe's tools.
    tools: HashMap<ProbedTool, PathBuf>,
    /// The `PATH` the last probe searched, which its tools' login checks and sign-ins run with
    /// (issue #24); none before the first probe, when no tool is known either.
    tool_path: Option<OsString>,
    /// The real paths of the last scan's clones.
    clones: Vec<PathBuf>,
    /// The running calls, by id.
    calls: HashMap<String, Call>,
    /// The other requests in flight (probe, auth, clones, token, a command or serve that waits
    /// for the command `PATH`), by id, with the task a
    /// `cancel` aborts; none for the scan, blocking work that runs to its end. A result
    /// whose id is no longer here was cancelled: it changes nothing and is not sent.
    pending: HashMap<String, Option<AbortHandle>>,
    /// Set once the helper's exit stopped the running calls: each one's end is then answered
    /// `exiting`.
    exiting: bool,
    /// The async tasks (calls and tool runs); the exit aborts what is left of them.
    tasks: JoinSet<()>,
    /// Each session's transcript as far as it was read (in memory only).
    transcripts: Arc<Mutex<Transcripts>>,
    /// The command `PATH`, read once: from `hello` on, or at the first `command`.
    command_path: Arc<OnceCell<command::CommandEnv>>,
    /// In WSL, the Windows drive of the distro's disk, read in the background from the first
    /// `room` on, until a read answers.
    windows_drive: Arc<Mutex<room::WindowsDrive>>,
    /// Where each running call's group is recorded (`pids`), for a new helper to stop if this
    /// one dies; none without `--owner`.
    #[cfg(unix)]
    pids: Option<PathBuf>,
}

impl Server {
    async fn send(&self, reply: HelperReply) {
        // A send fails only once the writer stopped, which ends the loop.
        let _ = self.frames.send(reply).await;
    }

    async fn line(&mut self, line: Line) {
        let request = match line {
            Line::Text(text) => match parse(&text) {
                Ok(request) => request,
                Err((id, message)) => {
                    return self
                        .send(error(id, HelperErrorCode::Protocol, &message))
                        .await;
                }
            },
            Line::TooLong => {
                return self
                    .send(error(
                        None,
                        HelperErrorCode::Protocol,
                        "the line is over 32 MiB",
                    ))
                    .await;
            }
            Line::NotUtf8(_) => {
                return self
                    .send(error(None, HelperErrorCode::Protocol, "not UTF-8"))
                    .await;
            }
        };
        self.request(request).await;
    }

    async fn request(&mut self, request: HelperRequest) {
        // Ruling T3c: an id in flight is refused without an id, so a client that routes
        // replies by id never ends the running request with it. `cancel` names one on purpose.
        if let Some(id) = request.reply_id()
            && self.in_flight(id)
        {
            let message = format!("id {id:?} is already in flight");
            tracing::debug!(id, "refused: a duplicate id");
            return self
                .send(error(None, HelperErrorCode::Protocol, &message))
                .await;
        }
        match request {
            HelperRequest::Hello { id, protocol } => {
                tracing::debug!(id, protocol, "hello");
                self.read_command_path();
                self.send(HelperReply::Hello {
                    id,
                    protocol: HELPER_PROTOCOL,
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                    os: std::env::consts::OS.to_owned(),
                    arch: std::env::consts::ARCH.to_owned(),
                })
                .await;
            }
            HelperRequest::Probe { id, overrides } => {
                tracing::debug!(id, "probe");
                let command_path = Arc::clone(&self.command_path);
                self.spawn_pending(id.clone(), async move {
                    let (probe, tools, tool_path) = run_probe(&overrides, &command_path).await;
                    Finished::Probed {
                        id,
                        probe,
                        tools,
                        tool_path,
                    }
                });
            }
            HelperRequest::Auth { id } => self.auth(id),
            HelperRequest::Clones { id, roots } => {
                tracing::debug!(id, roots = roots.len(), "clones");
                self.pending.insert(id.clone(), None);
                // Blocking file I/O, so not in `tasks`: the exit cannot abort it, only stop
                // waiting for it.
                let done = self.done.clone();
                tokio::task::spawn_blocking(move || {
                    let scan = clones::scan_roots(&roots, std::env::home_dir().as_deref());
                    let real = scan
                        .clones
                        .iter()
                        .filter_map(|clone| clone.path.canonicalize().ok())
                        .collect();
                    let _ = done.send(Finished::Scanned { id, scan, real });
                });
            }
            HelperRequest::Exec { id, exec } => self.exec(id, &exec).await,
            HelperRequest::Cancel { id } => self.cancel(id).await,
            HelperRequest::Trust { id, path, set } => self.trust(id, path, set),
            HelperRequest::Read {
                id,
                path,
                max_bytes,
            } => self.read(id, path, max_bytes),
            HelperRequest::Ports { id, ports } => self.ports(id, ports),
            HelperRequest::Stage { id, folder, files } => self.stage(id, folder, files),
            HelperRequest::Room { id, folders } => self.room(id, folders),
            HelperRequest::Stages { id } => self.stages(id),
            HelperRequest::Unstage { id, folder } => self.unstage(id, folder),
            HelperRequest::Sizes { id, paths } => self.sizes(id, paths),
            HelperRequest::Procs { id, roots } => self.procs(id, roots),
            HelperRequest::Transcript {
                id,
                session_id,
                cwd,
                since,
            } => self.transcript(id, session_id, cwd, since),
            HelperRequest::Purge {
                id,
                session_id,
                cwd,
            } => self.purge(id, session_id, cwd),
            HelperRequest::Serve { id, argv, cwd, env } => {
                self.on_command_path(id, Waiting::Serve { argv, cwd, env })
                    .await;
            }
            HelperRequest::Command { id, command } => {
                self.on_command_path(id, Waiting::Command(command)).await;
            }
            HelperRequest::Token { id } => self.token(id),
            HelperRequest::Install { id, tool, base } => {
                self.install(id, tool, base.as_deref()).await;
            }
            clone @ HelperRequest::Clone { .. } => self.clone_repo(clone).await,
            HelperRequest::Login { id, tool } => self.login(id, tool).await,
            HelperRequest::Input { id, text } => self.input(&id, &text).await,
        }
    }

    /// `cancel`: stops a running call (its `exit` follows), or ends a pending request with a
    /// `cancelled` error.
    async fn cancel(&mut self, id: String) {
        if let Some(call) = self.calls.get_mut(&id) {
            tracing::debug!(id, "cancel");
            call.stop();
        } else if let Some(task) = self.pending.remove(&id) {
            // Aborting the task drops its tool run, whose guard kills its group.
            tracing::debug!(id, "cancel of a pending request");
            if let Some(task) = task {
                task.abort();
            }
            self.send(error(
                Some(id),
                HelperErrorCode::Cancelled,
                "cancelled by the controller",
            ))
            .await;
        } else {
            // Its `exit` may be on its way already.
            tracing::debug!(id, "cancel of a call that is not running");
        }
    }

    /// `auth`: the last probe's tools' login checks, on the `PATH` it searched, on a task a
    /// `cancel` can abort.
    fn auth(&mut self, id: String) {
        tracing::debug!(id, "auth");
        let claude = self.tools.get(&ProbedTool::Claude).cloned();
        let gh = self.tools.get(&ProbedTool::Gh).cloned();
        let path = self.tool_path.clone();
        self.spawn_pending(id.clone(), async move {
            let path = path.as_deref();
            let auth = Auth {
                claude: claude_auth(claude.as_deref(), path).await,
                gh: gh_auth(gh.as_deref(), path).await,
            };
            let reply = HelperReply::Auth {
                id: id.clone(),
                auth,
            };
            Finished::Reply { id, reply }
        });
    }

    /// `token`: `gh auth token` on a task a `cancel` can abort.
    fn token(&mut self, id: String) {
        // The value is never logged: only that a token was asked for.
        tracing::debug!(id, "token");
        let gh = self.tools.get(&ProbedTool::Gh).cloned();
        let path = self.tool_path.clone();
        self.spawn_pending(id.clone(), async move {
            let reply = token(id.clone(), gh.as_deref(), path.as_deref()).await;
            Finished::Reply { id, reply }
        });
    }

    /// `trust`: on the blocking pool, against the last scan's clones and the settings file
    /// of this helper's config.
    fn trust(&mut self, id: String, path: PathBuf, set: bool) {
        tracing::debug!(id, set, "trust");
        let clones = self.clones.clone();
        let settings = std::env::home_dir()
            .map(|home| trust::settings_path(probe::config_dir_var().as_deref(), &home));
        self.spawn_blocking_reply(id, move |id| {
            let Some(settings) = settings else {
                return error(
                    Some(id),
                    HelperErrorCode::Io,
                    "the helper has no home folder",
                );
            };
            match trust::trust(&path, set, &clones, &settings) {
                Ok(trusted) => HelperReply::Trust { id, trusted },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `read`: on the blocking pool, under the last scan's clones, this helper's config and its
    /// stage folder (issue #67).
    fn read(&mut self, id: String, path: PathBuf, max_bytes: u64) {
        tracing::debug!(id, max_bytes, "read");
        let clones = self.clones.clone();
        let config = probe::config_dir(
            probe::config_dir_var().as_deref(),
            std::env::home_dir().as_deref(),
        );
        let staged = stage::state_dir(
            std::env::var_os("XDG_STATE_HOME").as_deref(),
            std::env::home_dir().as_deref(),
        )
        .map(|state| state.join("attachments"));
        self.spawn_blocking_reply(id, move |id| {
            match read::read(
                &path,
                max_bytes,
                &clones,
                config.as_deref(),
                staged.as_deref(),
            ) {
                Ok(Some(found)) => HelperReply::Read {
                    id,
                    found: true,
                    path: Some(found.path),
                    base64: Some(STANDARD.encode(found.bytes)),
                },
                Ok(None) => HelperReply::Read {
                    id,
                    found: false,
                    path: None,
                    base64: None,
                },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `transcript`: on the blocking pool, under this helper's config, from the offset the
    /// last read of the session reached.
    fn transcript(&mut self, id: String, session_id: String, cwd: PathBuf, since: Option<String>) {
        tracing::debug!(id, "transcript");
        let config = probe::config_dir(
            probe::config_dir_var().as_deref(),
            std::env::home_dir().as_deref(),
        );
        let transcripts = Arc::clone(&self.transcripts);
        self.spawn_blocking_reply(id, move |id| {
            let mut transcripts = transcripts.lock().unwrap_or_else(PoisonError::into_inner);
            match transcripts.tail(config.as_deref(), &session_id, &cwd, since.as_deref()) {
                Ok(tail) => HelperReply::Transcript { id, tail },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `purge`: on the blocking pool, under this helper's config (`CLAUDE_CONFIG_DIR`, else
    /// `~/.claude`), by the `transcript` frame's path rule.
    fn purge(&mut self, id: String, session_id: String, cwd: PathBuf) {
        tracing::debug!(id, "purge");
        let config = probe::config_dir(
            probe::config_dir_var().as_deref(),
            std::env::home_dir().as_deref(),
        );
        let transcripts = Arc::clone(&self.transcripts);
        self.spawn_blocking_reply(id, move |id| {
            let mut transcripts = transcripts.lock().unwrap_or_else(PoisonError::into_inner);
            match transcripts.purge(config.as_deref(), &session_id, &cwd) {
                Ok(removed) => HelperReply::Purged { id, removed },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `ports`: every connect at once, on a task a `cancel` can abort.
    fn ports(&mut self, id: String, ports: Vec<u16>) {
        tracing::debug!(id, ports = ports.len(), "ports");
        self.spawn_pending(id.clone(), async move {
            let listening = ports::listening(&ports).await;
            let reply = HelperReply::Ports {
                id: id.clone(),
                listening,
            };
            Finished::Reply { id, reply }
        });
    }

    /// `stage`: on the blocking pool, under this helper's state folder.
    fn stage(&mut self, id: String, folder: String, files: Vec<StagedFile>) {
        tracing::debug!(id, files = files.len(), "stage");
        let state = helper_state_dir();
        self.spawn_blocking_reply(id, move |id| {
            let Some(state) = state.filter(|state| state.to_str().is_some()) else {
                // A reply carries paths as text.
                return error(
                    Some(id),
                    HelperErrorCode::Io,
                    "the helper has no state folder in UTF-8",
                );
            };
            match stage::stage(&state, &folder, &files) {
                Ok(paths) => HelperReply::Stage { id, paths },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `room`: on the blocking pool. In WSL the Windows drive of the distro's disk is read in
    /// the background (`room::WindowsDrive`): the reply never waits for it, and leaves that
    /// drive out until it is known.
    fn room(&mut self, id: String, folders: Vec<PathBuf>) {
        tracing::debug!(id, folders = folders.len(), "room");
        let drive = if in_wsl_at(Path::new(WSL_INTEROP)) {
            let (drive, start) = exec::lock(&self.windows_drive).for_room();
            if start {
                let known = Arc::clone(&self.windows_drive);
                // In `tasks`: the exit aborts it, and its PowerShell goes with it.
                self.tasks.spawn(async move {
                    let read = room::wsl_windows_drive().await;
                    exec::lock(&known).read_ended(read);
                });
            }
            drive
        } else {
            None
        };
        self.spawn_blocking_reply(id, move |id| HelperReply::Room {
            id,
            room: room::room(&folders, drive.as_deref()),
        });
    }

    /// `stages`: on the blocking pool, under this helper's state folder.
    fn stages(&mut self, id: String) {
        tracing::debug!(id, "stages");
        let state = helper_state_dir();
        self.spawn_blocking_reply(id, move |id| {
            let stages = state.as_deref().map(stage::stages).unwrap_or_default();
            HelperReply::Stages { id, stages }
        });
    }

    /// `unstage`: on the blocking pool, under this helper's state folder; answered `purged`.
    fn unstage(&mut self, id: String, folder: String) {
        tracing::debug!(id, "unstage");
        let state = helper_state_dir();
        self.spawn_blocking_reply(id, move |id| {
            let Some(state) = state.filter(|state| state.to_str().is_some()) else {
                return error(
                    Some(id),
                    HelperErrorCode::Io,
                    "the helper has no state folder in UTF-8",
                );
            };
            match stage::unstage(&state, &folder) {
                Ok(removed) => HelperReply::Purged { id, removed },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `sizes`: on the blocking pool, inside the last scan's clones, the walks sharing
    /// [`room::SIZES_LIMIT`].
    fn sizes(&mut self, id: String, paths: Vec<PathBuf>) {
        tracing::debug!(id, paths = paths.len(), "sizes");
        let clones = self.clones.clone();
        self.spawn_blocking_reply(id, move |id| {
            match room::sizes(&paths, &clones, room::SIZES_LIMIT) {
                Ok(bytes) => HelperReply::Sizes { id, bytes },
                Err(refusal) => refused(id, &refusal),
            }
        });
    }

    /// `procs`: on the blocking pool.
    fn procs(&mut self, id: String, roots: Vec<PathBuf>) {
        tracing::debug!(id, roots = roots.len(), "procs");
        self.spawn_blocking_reply(id, move |id| {
            let (procs, supported) = procs::procs(&roots);
            HelperReply::Procs {
                id,
                procs,
                supported,
            }
        });
    }

    /// `serve` (D19): the program started in its own group, answered `started` at once and
    /// `exit` when it ends; held as a running call, so `cancel` and the exit stop it.
    async fn serve(
        &mut self,
        id: String,
        (argv, env): (&[String], &BTreeMap<String, String>),
        cwd: &Path,
        path: &OsString,
    ) {
        let in_wsl = in_wsl_at(Path::new(WSL_INTEROP));
        let served = match serve::start((argv, env), cwd, &self.clones, path, in_wsl) {
            Ok(served) => served,
            Err(refusal) => {
                tracing::debug!(id, message = refusal.message, "serve refused");
                return self
                    .send(error(Some(id), refusal.code, &refusal.message))
                    .await;
            }
        };
        tracing::debug!(
            id,
            pid = served.pid,
            args = argv.len().saturating_sub(1),
            "serve"
        );
        // Queued before the task can end: `started` always comes before the `exit`.
        self.send(HelperReply::Started {
            id: id.clone(),
            pid: served.pid,
        })
        .await;
        let (stop, stopped) = oneshot::channel();
        self.hold(&id, &served.group, stop, None);
        let grace = self.grace;
        self.spawn(async move {
            let reply = serve::run(id.clone(), served, grace, stopped).await;
            Finished::Ended { id, reply }
        });
    }

    /// Starts reading the command `PATH` on a task of its own, so `hello` is answered at once
    /// (an interactive shell may take its whole 10 s; the local host's `hello` has 10 s too).
    /// A second `hello` reads nothing more.
    fn read_command_path(&mut self) {
        if self.command_path.initialized() {
            return;
        }
        let cell = Arc::clone(&self.command_path);
        self.tasks.spawn(async move {
            cell.get_or_init(command::command_env).await;
        });
    }

    /// A `command` or a `serve`: started at once when the command `PATH` is read; else a
    /// pending request (which a `cancel` ends) until it is, then started from the loop.
    async fn on_command_path(&mut self, id: String, waiting: Waiting) {
        if let Some(env) = self.command_path.get() {
            let path = env.path.clone();
            return self.start_waiting(id, waiting, &path).await;
        }
        tracing::debug!(id, "waits for the command PATH");
        let read = Arc::clone(&self.command_path);
        self.spawn_pending(id.clone(), async move {
            let path = read.get_or_init(command::command_env).await.path.clone();
            Finished::PathRead { id, waiting, path }
        });
    }

    async fn start_waiting(&mut self, id: String, waiting: Waiting, path: &OsString) {
        match waiting {
            Waiting::Command(call) => self.start_command(id, &call, path).await,
            Waiting::Serve { argv, cwd, env } => self.serve(id, (&argv, &env), &cwd, path).await,
        }
    }

    async fn start_command(&mut self, id: String, call: &CommandCall, path: &OsString) {
        let in_wsl = in_wsl_at(Path::new(WSL_INTEROP));
        let started = match command::start(call, &self.clones, path, in_wsl) {
            Ok(Begun::Started(started)) => *started,
            Ok(Begun::NotFound(reason)) => {
                tracing::debug!(id, reason, "command: no program");
                return self
                    .send(command::not_found_exit(id, reason, call.output))
                    .await;
            }
            Err(refusal) => {
                tracing::debug!(id, message = refusal.message, "command refused");
                return self
                    .send(error(Some(id), refusal.code, &refusal.message))
                    .await;
            }
        };
        tracing::debug!(id, args = call.argv.len().saturating_sub(1), "command");
        let (stop, stopped) = oneshot::channel();
        self.hold(&id, &started.group, stop, None);
        let limits = Limits {
            timeout: Duration::from_millis(call.timeout_ms),
            grace: self.grace,
        };
        let output = call.output;
        self.spawn(async move {
            let reply = command::run(id.clone(), started, limits, stopped, output).await;
            Finished::Ended { id, reply }
        });
    }

    /// `install` (user-flow P5, D6): the tool's recipe (`install`), held as a running call, so
    /// `cancel`, its timeout and the exit stop its whole group; `out` frames, then `exit`.
    async fn install(&mut self, id: String, tool: Tool, base: Option<&str>) {
        let recipe = match install::recipe(
            tool,
            base,
            cfg!(debug_assertions),
            std::env::consts::OS,
            std::env::consts::ARCH,
        ) {
            Ok(recipe) => recipe,
            Err(refusal) => return self.send(refused(id, &refusal)).await,
        };
        tracing::debug!(id, ?tool, from_base = base.is_some(), "install");
        let started = match install::start(&recipe) {
            Ok(started) => started,
            Err(failure) => {
                let message = format!("the installer did not start: {failure}");
                return self
                    .send(error(Some(id), HelperErrorCode::Io, &message))
                    .await;
            }
        };
        let (stop, stopped) = oneshot::channel();
        self.hold(&id, &started.group, stop, None);
        let (frames, grace) = (self.frames.clone(), self.grace);
        self.spawn(async move {
            let reply = install::run(id.clone(), started, grace, stopped, frames).await;
            Finished::Ended { id, reply }
        });
    }

    /// `login` (user-flow P5, D7): the tool's own sign-in (`login`) with the last probe's
    /// program, held as a running call, so `cancel`, its timeout and the exit stop its whole
    /// group; `out` and `prompt` frames, then `exit`. A sign-in that reads the user's code
    /// takes each `input` of its id.
    async fn login(&mut self, id: String, tool: Tool) {
        let recipe = match login::recipe(tool, &self.tools) {
            Ok(recipe) => recipe.on_path(self.tool_path.clone()),
            Err(refusal) => return self.send(refused(id, &refusal)).await,
        };
        tracing::debug!(id, ?tool, "login");
        let (started, stdin) = match login::start(&recipe) {
            Ok(started) => started,
            Err(failure) => {
                let message = format!("the sign-in did not start: {failure}");
                return self
                    .send(error(Some(id), HelperErrorCode::Io, &message))
                    .await;
            }
        };
        let (stop, stopped) = oneshot::channel();
        let (input, codes) = mpsc::unbounded_channel();
        self.hold(&id, &started.group, stop, stdin.is_some().then_some(input));
        let (frames, grace) = (self.frames.clone(), self.grace);
        self.spawn(async move {
            let run = login::Run {
                id: id.clone(),
                tool,
                grace,
            };
            let reply = login::run(run, (started, stdin), codes, stopped, frames).await;
            Finished::Ended { id, reply }
        });
    }

    /// `input`: the user's code to the running sign-in `id` that reads one, as one line. Its
    /// refusal (no such call, or not one line of text) names no call, so a call goes on.
    /// The code is never logged.
    async fn input(&mut self, id: &str, text: &SignInCode) {
        let sink = self.calls.get(id).and_then(|call| call.input.as_ref());
        let refusal = match (sink, text.checked()) {
            (Some(sink), Ok(code)) => {
                if sink.send(code).is_ok() {
                    tracing::debug!(id, "input");
                    return;
                }
                // The sign-in's writer ended: it reads no more.
                login::input_refusal()
            }
            (Some(_), Err(why)) => Refusal::new(HelperErrorCode::Refused, why),
            (None, _) => login::input_refusal(),
        };
        self.send(input_refused(id, &refusal)).await;
    }

    /// `clone` (user-flow P5, D11): the recipe of `clone::plan` with the probed `git` and `gh`,
    /// held as a running call, so `cancel`, its timeout and the exit stop its whole group; one
    /// `exit` with its tail and, once it ended `0`, the new folder's `path`.
    async fn clone_repo(&mut self, request: HelperRequest) {
        let HelperRequest::Clone {
            id,
            owner,
            name,
            root,
        } = request
        else {
            return;
        };
        let home = std::env::home_dir();
        let tools = (
            self.tools.get(&ProbedTool::Git).map(PathBuf::as_path),
            self.tools.get(&ProbedTool::Gh).map(PathBuf::as_path),
        );
        let planned = match clone::plan((&owner, &name), &root, home.as_deref(), tools) {
            Ok(planned) => planned,
            Err(refusal) => return self.send(refused(id, &refusal)).await,
        };
        tracing::debug!(id, "clone");
        let started = match clone::start(&planned) {
            Ok(started) => started,
            Err(failure) => {
                let message = format!("the clone did not start: {failure}");
                return self
                    .send(error(Some(id), HelperErrorCode::Io, &message))
                    .await;
            }
        };
        let (stop, stopped) = oneshot::channel();
        self.hold(&id, &started.group, stop, None);
        let grace = self.grace;
        self.spawn(async move {
            let reply = clone::run(id.clone(), started, planned, grace, stopped).await;
            Finished::Ended { id, reply }
        });
    }

    async fn exec(&mut self, id: String, call: &Exec) {
        let allowed = match exec::check(call, &self.tools, &self.clones) {
            Ok(allowed) => allowed,
            Err(refusal) => {
                tracing::debug!(id, message = refusal.message, "exec refused");
                return self
                    .send(error(Some(id), refusal.code, &refusal.message))
                    .await;
            }
        };
        tracing::debug!(id, program = %allowed.program.display(), args = call.argv.len().saturating_sub(1), "exec");
        let started = match exec::start(allowed, call) {
            Ok(started) => started,
            Err(failure) => {
                let message = format!("the call did not start: {failure}");
                return self
                    .send(error(Some(id), HelperErrorCode::Io, &message))
                    .await;
            }
        };
        let (stop, stopped) = oneshot::channel();
        self.hold(&id, &started.group, stop, None);
        let limits = Limits {
            timeout: Duration::from_millis(call.timeout_ms),
            grace: self.grace,
        };
        let frames = self.frames.clone();
        self.spawn(async move {
            let reply = exec::run(id.clone(), started, limits, stopped, Sink::Frames(frames)).await;
            Finished::Ended { id, reply }
        });
    }

    /// Holds the running call `id`, so `cancel` and the exit find it, and records its group
    /// where a new helper finds it if this one dies (`pids`).
    fn hold(
        &mut self,
        id: &str,
        group: &Arc<Group>,
        stop: oneshot::Sender<()>,
        input: Option<mpsc::UnboundedSender<String>>,
    ) {
        #[cfg(unix)]
        if let (Some(dir), Some(pid)) = (&self.pids, group.recorded_pid())
            && let Err(failure) = pids::record(dir, id, pid)
        {
            // The call runs; only the safety net for a dead helper is missing.
            tracing::debug!(id, %failure, "the call's group is not recorded");
        }
        self.calls.insert(
            id.to_owned(),
            Call {
                group: Arc::clone(group),
                stop: Some(stop),
                input,
            },
        );
    }

    /// Deletes the record of the call `id` that ended.
    #[cfg_attr(
        not(unix),
        expect(
            clippy::unused_self,
            reason = "only a Unix helper records its calls' groups"
        )
    )]
    fn forget(&self, id: &str) {
        #[cfg(unix)]
        if let Some(dir) = &self.pids {
            pids::forget(dir, id);
        }
        #[cfg(not(unix))]
        let _ = id;
    }

    /// Records the calls in `dir` from now on, and, on a task of its own, stops the groups
    /// the files in it name (a helper of this owner that died left them). The files are read
    /// now, before any request: a call this helper starts is never among them.
    #[cfg(unix)]
    fn watch_pids(&mut self, dir: PathBuf) {
        let found = pids::leftovers(&dir);
        self.pids = Some(dir);
        if found.is_empty() {
            return;
        }
        self.tasks.spawn(async move {
            for line in pids::reap(found, GRACE).await {
                tracing::info!("{line}");
            }
        });
    }

    async fn finished(&mut self, finished: Finished) {
        // Ended tasks' results are not needed; reaping them keeps the set small.
        while self.tasks.try_join_next().is_some() {}
        let reply = match finished {
            Finished::Ended { id, reply } => {
                self.calls.remove(&id);
                self.forget(&id);
                if self.exiting {
                    // The controller takes it as the helper's going, not as the call's end:
                    // a call cut short is run again, not counted as a failed one.
                    error(
                        Some(id),
                        HelperErrorCode::Exiting,
                        "the helper is exiting: the call was stopped",
                    )
                } else {
                    reply
                }
            }
            Finished::Probed { id, .. }
            | Finished::Scanned { id, .. }
            | Finished::Reply { id, .. }
            | Finished::PathRead { id, .. }
                if self.pending.remove(&id).is_none() =>
            {
                tracing::debug!(id, "a cancelled request's result, dropped");
                return;
            }
            Finished::Probed {
                id,
                probe,
                tools,
                tool_path,
            } => {
                self.tools = tools;
                self.tool_path = Some(tool_path);
                HelperReply::Probe { id, probe }
            }
            Finished::Scanned { id, scan, real } => {
                self.clones = real;
                HelperReply::Clones { id, scan }
            }
            Finished::Reply { reply, .. } => reply,
            Finished::PathRead { id, .. } if self.exiting => error(
                Some(id),
                HelperErrorCode::Exiting,
                "the helper is exiting: the program did not start",
            ),
            Finished::PathRead { id, waiting, path } => {
                return self.start_waiting(id, waiting, &path).await;
            }
        };
        self.send(reply).await;
    }

    /// Whether a request with `id` is running or waits for its reply.
    fn in_flight(&self, id: &str) -> bool {
        self.calls.contains_key(id) || self.pending.contains_key(id)
    }

    /// Runs `work` on its own task and hands its result to the loop.
    fn spawn(&mut self, work: impl Future<Output = Finished> + Send + 'static) -> AbortHandle {
        let done = self.done.clone();
        self.tasks.spawn(async move {
            let _ = done.send(work.await);
        })
    }

    /// Runs blocking file work for request `id` on the blocking pool and hands its reply to
    /// the loop. As the scan's, it is not in `tasks`: a `cancel` or the exit cannot abort it,
    /// only drop its reply.
    fn spawn_blocking_reply(
        &mut self,
        id: String,
        work: impl FnOnce(String) -> HelperReply + Send + 'static,
    ) {
        self.pending.insert(id.clone(), None);
        let done = self.done.clone();
        tokio::task::spawn_blocking(move || {
            let reply = work(id.clone());
            let _ = done.send(Finished::Reply { id, reply });
        });
    }

    /// Runs the work of pending request `id` as [`Server::spawn`] does, where a `cancel`
    /// can abort it.
    fn spawn_pending(&mut self, id: String, work: impl Future<Output = Finished> + Send + 'static) {
        let task = self.spawn(work);
        self.pending.insert(id, Some(task));
    }

    /// The helper's exit. It stops every running call at once and answers the work in
    /// flight as it ends, all together, up to the grace and [`DRAIN_MARGIN`]. Then it kills
    /// the groups of calls still running, drops the tasks still going (a tool run's guard
    /// kills its group), and waits up to [`DRAIN_MARGIN`] for `writer` to write every reply.
    async fn shut_down(
        mut self,
        done: &mut mpsc::UnboundedReceiver<Finished>,
        writer: Option<JoinHandle<io::Result<()>>>,
    ) -> io::Result<()> {
        self.exiting = true;
        for (id, call) in &mut self.calls {
            tracing::debug!(id, "stopped: the helper is exiting");
            call.stop();
        }
        let deadline = tokio::time::Instant::now() + self.grace + DRAIN_MARGIN;
        let answered = tokio::time::timeout_at(deadline, async {
            while !self.calls.is_empty() || !self.pending.is_empty() {
                let Some(finished) = done.recv().await else {
                    break;
                };
                self.finished(finished).await;
            }
        })
        .await;
        if answered.is_err() {
            tracing::debug!(
                calls = self.calls.len(),
                pending = self.pending.len(),
                "exiting with work in flight"
            );
        }
        let unfinished: Vec<_> = self.calls.drain().collect();
        for (id, call) in unfinished {
            tracing::debug!(id, "killed: it did not end in time");
            call.group.kill();
            self.forget(&id);
        }
        self.tasks.shutdown().await;
        #[cfg(unix)]
        if let Some(dir) = &self.pids {
            // The owner's folder goes with its last file; one that is not empty stays.
            let _ = std::fs::remove_dir(dir);
        }
        // The last frame senders go with the server, so the writer sees the queue end.
        drop(self);
        let Some(writer) = writer else {
            return Ok(());
        };
        match tokio::time::timeout(DRAIN_MARGIN, writer).await {
            Ok(Ok(written)) => written,
            Ok(Err(error)) => Err(io::Error::other(error)),
            Err(_) => {
                tracing::warn!("exiting before every frame was written: stdout is not read");
                Ok(())
            }
        }
    }
}

/// This helper's state folder (`stage::state_dir` of its environment).
fn helper_state_dir() -> Option<PathBuf> {
    stage::state_dir(
        std::env::var_os("XDG_STATE_HOME").as_deref(),
        std::env::home_dir().as_deref(),
    )
}

/// A line as a request, or why it is none, with the line's `id` when it has one: the
/// `protocol` error that answers it.
fn parse(text: &str) -> Result<HelperRequest, (Option<String>, String)> {
    let value: Value =
        serde_json::from_str(text).map_err(|failure| (None, format!("not JSON: {failure}")))?;
    let id = value.get("id").and_then(Value::as_str).map(str::to_owned);
    serde_json::from_value(value).map_err(|failure| (id, format!("not a request: {failure}")))
}

/// The answer to a refused `input` for call `id`: an `error` with no id, so the call it named
/// goes on (only a frame with a call's id may end that call).
fn input_refused(id: &str, refusal: &Refusal) -> HelperReply {
    tracing::debug!(id, message = refusal.message, "an input refused");
    error(None, refusal.code, &refusal.message)
}

/// A handler's refusal as the `error` frame that answers request `id`.
fn refused(id: String, refusal: &Refusal) -> HelperReply {
    tracing::debug!(id, message = refusal.message, "refused");
    error(Some(id), refusal.code, &refusal.message)
}

fn error(id: Option<String>, code: HelperErrorCode, message: &str) -> HelperReply {
    HelperReply::Error {
        id,
        code,
        message: message.to_owned(),
    }
}

/// Writes each frame as one JSON line, until every sender is gone.
async fn write_frames<W: AsyncWrite + Unpin>(
    mut output: W,
    mut frames: mpsc::Receiver<HelperReply>,
) -> io::Result<()> {
    while let Some(frame) = frames.recv().await {
        let mut line = match serde_json::to_vec(&frame) {
            Ok(line) => line,
            Err(failure) => {
                // A path that is not UTF-8 cannot be JSON text. The frame is answered `io`
                // and the helper writes on: one bad reply must not end every call.
                tracing::warn!(kind = frame.kind(), %failure, "a frame is not JSON text");
                let id = frame.call_id().map(str::to_owned);
                let answer = error(
                    id,
                    HelperErrorCode::Io,
                    &format!("the reply is not JSON text: {failure}"),
                );
                serde_json::to_vec(&answer).map_err(io::Error::other)?
            }
        };
        line.push(b'\n');
        output.write_all(&line).await?;
        output.flush().await?;
        // The kind and size only: a frame can hold the token.
        tracing::trace!(kind = frame.kind(), bytes = line.len(), "frame written");
    }
    Ok(())
}

/// Whether `marker` (WSL's interop file) says the helper runs in WSL. Only Linux is WSL.
fn in_wsl_at(marker: &Path) -> bool {
    cfg!(target_os = "linux") && marker.exists()
}

/// The command reviewers the probe looks for on the command `PATH` (D10: the presets).
const REVIEWERS: [&str; 2] = ["codex", "gemini"];

/// What a probe hands back to the loop: its reply, the tools it found, and the `PATH` they
/// run with (the folders it searched), which `auth` and `login` use too.
type Probed = (Probe, HashMap<ProbedTool, PathBuf>, OsString);

/// Finds the tools (at their overrides, else on the command `PATH`, read first if no `hello`
/// started it, issue #24: a Dock start's own `PATH` is launchd's) and the command reviewers,
/// and reads their versions on that `PATH` (an npm install of `claude` is an `env node`
/// script that finds nvm's `node` there).
async fn run_probe(
    overrides: &ToolOverrides,
    command_path: &OnceCell<command::CommandEnv>,
) -> Probed {
    let home = std::env::home_dir();
    let command_env = command_path.get_or_init(command::command_env).await;
    let command_path = &command_env.path;
    // C4: `~/.local/bin`, where an install from Jarvis puts a tool, even while `PATH` lacks it.
    let path_var = probe::with_local_bin(command_path, home.as_deref());
    let in_wsl = in_wsl_at(Path::new(WSL_INTEROP));
    let tool_path = command::child_path(&path_var, in_wsl);
    let mut tools = HashMap::new();
    let mut info = |tool: ProbedTool| {
        let found = probe::find_tool(tool, &path_var, overrides, in_wsl)?;
        if found.to_str().is_none() {
            // A reply carries paths as text.
            tracing::warn!(tool = tool.name(), path = %found.display(), "tool skipped: its path is not UTF-8");
            return None;
        }
        tools.insert(tool, found.clone());
        Some(found)
    };
    let (claude, gh, git) = (
        info(ProbedTool::Claude),
        info(ProbedTool::Gh),
        info(ProbedTool::Git),
    );
    let probe = Probe {
        claude: tool_info(claude, &tool_path).await,
        gh: tool_info(gh, &tool_path).await,
        git: tool_info(git, &tool_path).await,
        reviewers: reviewers(command_path, in_wsl).await,
        // D16: set in the helper's own environment or in the interactive shell's; never its value.
        api_key: probe::api_key_set(|name| std::env::var_os(name)) || command_env.api_key,
        // A reply carries paths as text.
        config: probe::config_dir(probe::config_dir_var().as_deref(), home.as_deref())
            .filter(|config| config.to_str().is_some()),
        home: home.filter(|home| home.to_str().is_some()),
        // A reply carries paths as text.
        path: probe::searched_folders(&path_var, in_wsl)
            .into_iter()
            .filter(|folder| folder.to_str().is_some())
            .collect(),
        path_from: Some(if command_env.from_shell {
            PathFrom::Shell
        } else {
            PathFrom::Own
        }),
        started_without_shell_path: probe::started_without_shell_path(
            &std::env::var_os("PATH").unwrap_or_default(),
        ),
        // Read last, past the tools' `--version` runs, so the reply carries the clock as it is
        // now: the fields are evaluated in this order.
        now: Some(SystemClock.now()),
    };
    (probe, tools, tool_path)
}

/// Each of [`REVIEWERS`] found on `command_path`, with its version read on that `PATH` (an npm
/// shim is an `env node` script that finds `node` there): both at once, each within
/// [`REVIEWER_VERSION_TIMEOUT`], past which it is listed with no version.
async fn reviewers(command_path: &OsString, in_wsl: bool) -> BTreeMap<String, ToolInfo> {
    let child_path = command::child_path(command_path, in_wsl);
    let reviewer = |name: &'static str| {
        // A reply carries paths as text.
        let path =
            command::on_path(name, command_path, in_wsl).filter(|path| path.to_str().is_some());
        let child_path = &child_path;
        async move {
            let path = path?;
            let version = version_of(&path, Some(child_path), REVIEWER_VERSION_TIMEOUT).await;
            Some((name.to_owned(), ToolInfo { path, version }))
        }
    };
    let [first, second] = REVIEWERS;
    let (first, second) = tokio::join!(reviewer(first), reviewer(second));
    first.into_iter().chain(second).collect()
}

/// A tool the probe found, with its version read with `tool_path` as its `PATH`.
async fn tool_info(path: Option<PathBuf>, tool_path: &OsStr) -> Option<ToolInfo> {
    let path = path?;
    let version = version_of(&path, Some(tool_path), TOOL_TIMEOUT).await;
    Some(ToolInfo { path, version })
}

/// The first line of `program --version` when it exits 0 within `limit`, run with `path_var`
/// as its `PATH` when given.
async fn version_of(program: &Path, path_var: Option<&OsStr>, limit: Duration) -> Option<String> {
    output_with(program, &["--version"], path_var, limit)
        .await
        .filter(|out| out.status.success())
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|line| line.trim().to_owned())
        })
        .filter(|line| !line.is_empty())
}

/// The field of `claude auth status --json` that names the account (user-flow P5). C1, the
/// check of the real tool, has not run yet: the field is this one constant, to change once it
/// has. A status without it reads no account.
const CLAUDE_ACCOUNT_FIELD: &str = "email";

/// `claude auth status --json`: logged in when it exits 0 and says `loggedIn: true`, with the
/// account its [`CLAUDE_ACCOUNT_FIELD`] names, when it names one.
async fn claude_auth(claude: Option<&Path>, path_var: Option<&OsStr>) -> ClaudeAuth {
    let Some(claude) = claude else {
        return ClaudeAuth::default();
    };
    let status = output(claude, &["auth", "status", "--json"], path_var)
        .await
        .filter(|out| out.status.success())
        .and_then(|out| serde_json::from_slice::<serde_json::Value>(&out.stdout).ok());
    let logged_in = status
        .as_ref()
        .and_then(|status| status.get("loggedIn"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let account = status
        .as_ref()
        .filter(|_| logged_in)
        .and_then(|status| status.get(CLAUDE_ACCOUNT_FIELD))
        .and_then(serde_json::Value::as_str)
        .filter(|account| !account.trim().is_empty())
        .map(str::to_owned);
    ClaudeAuth { logged_in, account }
}

/// `gh auth status` for github.com: logged in when it exits 0, with the account its output
/// names. Its `--json` form always exits 0, so the text form is read. `--active` first (a
/// broken second account must not read as logged out); a `gh` before 2.40 has no such flag
/// and exits 1 on it, so a failure asks again without it.
async fn gh_auth(gh: Option<&Path>, path_var: Option<&OsStr>) -> GhAuth {
    const STATUS: [&str; 4] = ["auth", "status", "--hostname", "github.com"];
    let Some(gh) = gh else {
        return GhAuth::default();
    };
    let active = [STATUS.as_slice(), &["--active"]].concat();
    let mut out = output(gh, &active, path_var).await;
    if !out.as_ref().is_some_and(|out| out.status.success()) {
        out = output(gh, &STATUS, path_var).await;
    }
    let Some(out) = out.filter(|out| out.status.success()) else {
        return GhAuth::default();
    };
    let text = [out.stdout, out.stderr].concat();
    GhAuth {
        logged_in: true,
        login: gh_login(&String::from_utf8_lossy(&text)),
    }
}

/// The account in `gh auth status`'s "Logged in to github.com account <login> (…)" line
/// ("… as <login> (…)" before `gh` 2.40).
fn gh_login(text: &str) -> Option<String> {
    const MARKERS: [&str; 2] = [
        "Logged in to github.com account ",
        "Logged in to github.com as ",
    ];
    let rest = MARKERS
        .iter()
        .find_map(|marker| Some(&text[text.find(marker)? + marker.len()..]))?;
    let login: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    (!login.is_empty()).then_some(login)
}

/// `gh auth token`, as the `token` reply. Neither the token nor `gh`'s output is logged or
/// put in an error.
async fn token(id: String, gh: Option<&Path>, path_var: Option<&OsStr>) -> HelperReply {
    let Some(gh) = gh else {
        return error(
            Some(id),
            HelperErrorCode::NotFound,
            "gh was not found by the last probe",
        );
    };
    let Some(out) = output(gh, &["auth", "token", "--hostname", "github.com"], path_var).await
    else {
        return error(Some(id), HelperErrorCode::Io, "gh auth token did not run");
    };
    let token = String::from_utf8(out.stdout)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|token| out.status.success() && !token.is_empty());
    if let Some(token) = token {
        HelperReply::Token { id, token }
    } else {
        let message = format!("gh auth token gave no token ({})", out.status);
        error(Some(id), HelperErrorCode::Io, &message)
    }
}

/// Runs `program args` with no stdin and its output captured, in a process group of its own
/// that is killed after [`TOOL_TIMEOUT`] (and once it ends, for what it left behind), with
/// `path_var` as its `PATH` when given (the last probe's); none when it could not run or ran
/// out of time. Its output is never logged.
async fn output(program: &Path, args: &[&str], path_var: Option<&OsStr>) -> Option<Output> {
    output_with(program, args, path_var, TOOL_TIMEOUT).await
}

/// [`output`], with `path_var` as the program's `PATH` when given, and `limit` for
/// [`TOOL_TIMEOUT`].
async fn output_with(
    program: &Path,
    args: &[&str],
    path_var: Option<&OsStr>,
    limit: Duration,
) -> Option<Output> {
    let mut command = Command::new(program);
    if let Some(path_var) = path_var {
        command.env("PATH", path_var);
    }
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let started = command
        .spawn()
        .and_then(|child| Ok((Group::of(&child)?, child)));
    let (group, child) = match started {
        Ok(started) => started,
        Err(failure) => {
            tracing::debug!(program = %program.display(), %failure, "did not run");
            return None;
        }
    };
    // Dropped at the end, on the timeout, or with this future when the helper's exit drops
    // the run: its group goes with it each time.
    let _group = KillOnDrop::new(group);
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(Ok(out)) => Some(out),
        Ok(Err(failure)) => {
            tracing::debug!(program = %program.display(), %failure, "did not run");
            None
        }
        Err(_) => {
            tracing::warn!(program = %program.display(), "killed: it ran past the time limit");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{gh_login, in_wsl_at};

    /// Helper 7 (fix round 1, I1): an `input` names a running call, so its refusal names none:
    /// the call it would have written to goes on and its frames are still read.
    #[test]
    fn an_input_refusal_names_no_call() {
        use crate::host::protocol::HelperReply;

        let reply = super::input_refused("l", &super::login::input_refusal());
        assert!(
            matches!(reply, HelperReply::Error { id: None, .. }),
            "{reply:?}"
        );
        assert_eq!(reply.call_id(), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_frame_that_cannot_be_written_as_json_is_answered_io_and_writing_goes_on() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;
        use std::path::PathBuf;

        use tokio::sync::mpsc;

        use super::write_frames;
        use crate::host::protocol::HelperReply;

        let (frames, queued) = mpsc::channel(4);
        let bad = PathBuf::from(OsStr::from_bytes(b"/s/\xff"));
        frames
            .send(HelperReply::Stage {
                id: "s".to_owned(),
                paths: vec![bad],
            })
            .await
            .unwrap();
        frames
            .send(HelperReply::Trust {
                id: "t".to_owned(),
                trusted: true,
            })
            .await
            .unwrap();
        drop(frames);
        let mut output = Vec::new();
        write_frames(&mut output, queued).await.unwrap();
        let lines: Vec<serde_json::Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(
            (&lines[0]["type"], &lines[0]["id"], &lines[0]["code"]),
            (&"error".into(), &"s".into(), &"io".into())
        );
        assert_eq!(lines[1]["type"], "trust");
    }

    #[test]
    fn in_wsl_when_the_interop_file_exists_on_linux() {
        let temp = tempfile::tempdir().unwrap();
        let marker = temp.path().join("WSLInterop");
        assert!(!in_wsl_at(&marker));
        std::fs::write(&marker, "enabled\n").unwrap();
        assert_eq!(in_wsl_at(&marker), cfg!(target_os = "linux"));
    }

    #[test]
    fn gh_login_reads_the_account_of_the_logged_in_line() {
        let text = "github.com\n  \u{2713} Logged in to github.com account reviewer-a (keyring)\n  - Active account: true\n";
        assert_eq!(gh_login(text), Some("reviewer-a".to_owned()));
        assert_eq!(gh_login("You are not logged into any GitHub hosts."), None);
        assert_eq!(gh_login("Logged in to github.com account (keyring)"), None);
    }
}
