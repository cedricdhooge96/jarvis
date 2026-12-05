//! One `exec` call: what it may run and where, its process group, its output frames and its
//! end.
//!
//! The allow-list maps `argv[0]` to a probed tool, so a bug in the controller cannot run
//! another program; it is not a security boundary (`git -c core.sshCommand=…` runs anything).
//! Each call starts in its own process group (Unix) or job object (Windows). `cancel`, the
//! timeout and the helper's exit stop it (Ruling T3a): SIGTERM to the group, a grace for the
//! call to end, then SIGKILL to the group. The TERM matters: `claude` runs its tool shells in
//! sessions of their own, out of the group's reach, and kills them itself on SIGTERM. Once the
//! call ends, whatever it left in its group is killed: `exec` never leaves a process behind.
//!
//! A `detached` call (D13, for `claude --bg` until claim 1 passes on both OSes) is the one
//! exception: it starts in a session of its own (`setsid`), and every stop signals its own
//! process only, so what it leaves running outlives the call and the helper.
//!
//! The spawn in a group, the stop and the output reading are shared: `command` runs a
//! repository command through them, its output kept as one [`Tail`] instead of `out` frames (or,
//! a command reviewer's, its stdout from its start as a [`Head`] and its stderr's [`Tail`]), and
//! `serve` keeps its stderr's [`Tail`]. An `install` (user-flow P5) runs its recipe through
//! them too: in a session of its own with no stdin ([`spawn_in_session`]), its whole group
//! stopped as an `exec`'s is, its `out` frames whole lines with each line that holds a secret
//! dropped ([`Sink::Redacted`]). A `login` runs its sign-in the same way, with a stdin pipe
//! of its own when the sign-in reads the user's code ([`spawn_in_session_with`]).

use std::collections::HashMap;
use std::hash::BuildHasher;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use super::probe::ProbedTool;
use crate::host::protocol::{Exec, HelperErrorCode, HelperReply, Stream};

/// The bytes of output one `out` frame carries at most.
const CHUNK_BYTES: usize = 64 * 1024;

/// How long a detached call's output is read after it ended: a process it left running may
/// hold its pipes open for good, and nothing kills it to close them.
const DETACHED_DRAIN: Duration = Duration::from_secs(1);

/// A call the rules refused, as the `error` frame words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// The frame's code.
    pub code: HelperErrorCode,
    /// The reason.
    pub message: String,
}

impl Refusal {
    pub(super) fn new(code: HelperErrorCode, message: String) -> Self {
        Self { code, message }
    }
}

/// A call the rules allow: the program, the real folder it runs in, and its stdin bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Allowed {
    /// The probed path of the tool `argv[0]` names.
    pub program: PathBuf,
    /// The canonical `cwd`.
    pub cwd: PathBuf,
    /// The decoded stdin.
    pub stdin: Option<Vec<u8>>,
}

/// The tool `name` is, if it is one: `claude`, `gh` or `git`, exactly.
#[must_use]
fn tool_named(name: &str) -> Option<ProbedTool> {
    [ProbedTool::Claude, ProbedTool::Gh, ProbedTool::Git]
        .into_iter()
        .find(|tool| tool.name() == name)
}

/// Whether the real folder `cwd` is one of the real `clones` or inside one. Compared by path
/// components, so `/r/acme-demo2` is not inside `/r/acme-demo`.
#[must_use]
pub(crate) fn inside_a_clone(cwd: &Path, clones: &[PathBuf]) -> bool {
    clones.iter().any(|clone| cwd.starts_with(clone))
}

/// Where a program named by a path is: a relative one under `cwd`, an absolute one as it is;
/// none for a bare name, which is looked up on a `PATH`.
#[must_use]
pub(crate) fn as_path(program: &str, cwd: &Path) -> Option<PathBuf> {
    let named = Path::new(program);
    (named.components().count() > 1).then(|| cwd.join(named))
}

/// Checks `exec` against the rules: `argv[0]` a tool of the last probe (`tools`), `cwd` in a
/// clone of the last scan (`clones`, canonical), `stdin` base64.
///
/// # Errors
/// A [`Refusal`]: `refused` for another program or a `cwd` outside the clones, `not_found`
/// for a tool the last probe did not find, `protocol` for stdin that is not base64.
pub(crate) fn check<S: BuildHasher>(
    exec: &Exec,
    tools: &HashMap<ProbedTool, PathBuf, S>,
    clones: &[PathBuf],
) -> Result<Allowed, Refusal> {
    let Some(name) = exec.argv.first() else {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            "argv is empty".to_owned(),
        ));
    };
    let Some(tool) = tool_named(name) else {
        return Err(Refusal::new(
            HelperErrorCode::Refused,
            format!("{name:?} is not claude, gh or git"),
        ));
    };
    let Some(program) = tools.get(&tool) else {
        return Err(Refusal::new(
            HelperErrorCode::NotFound,
            format!("{name} was not found by the last probe"),
        ));
    };
    let outside = || {
        Refusal::new(
            HelperErrorCode::Refused,
            format!("{} is not in a scanned clone", exec.cwd.display()),
        )
    };
    let cwd = exec.cwd.canonicalize().map_err(|_| outside())?;
    if !inside_a_clone(&cwd, clones) {
        return Err(outside());
    }
    let stdin = exec
        .stdin
        .as_deref()
        .map(|text| STANDARD.decode(text))
        .transpose()
        .map_err(|error| {
            Refusal::new(
                HelperErrorCode::Protocol,
                format!("stdin is not base64: {error}"),
            )
        })?;
    Ok(Allowed {
        program: program.clone(),
        cwd,
        stdin,
    })
}

/// A started call: its group, for `cancel` and the helper's exit, and the child to [`run`].
#[derive(Debug)]
pub(crate) struct Started {
    /// The call's process group.
    pub group: Arc<Group>,
    child: Child,
    stdin: Option<Vec<u8>>,
    detached: bool,
    /// How long its output is read past its end at most; none: until the pipes close.
    drain: Option<Duration>,
}

impl Started {
    /// The same call, whose output is read for at most `limit` past its end and its group's
    /// kill: a process that left the group (a build tool's daemon) may hold the pipes for good.
    #[must_use]
    pub(super) fn draining_at_most(self, limit: Duration) -> Self {
        Self {
            drain: Some(limit),
            ..self
        }
    }

    /// The child's stdin pipe, taken: [`run`] then leaves it open, for the caller to write
    /// (a sign-in's pasted code) and to close.
    #[cfg(unix)]
    pub(super) fn take_stdin(&mut self) -> Option<tokio::process::ChildStdin> {
        self.child.stdin.take()
    }
}

/// Starts `allowed` with `exec`'s arguments and environment, in its own process group, or
/// with `exec.detached` in a session of its own (Unix).
///
/// # Errors
/// The spawn failed, or (Windows) the job object could not take the child.
pub(crate) fn start(allowed: Allowed, exec: &Exec) -> io::Result<Started> {
    let mut command = Command::new(&allowed.program);
    command
        .args(exec.argv.iter().skip(1))
        .current_dir(&allowed.cwd);
    for name in &exec.env_remove {
        command.env_remove(name);
    }
    command.envs(&exec.env);
    spawn(command, allowed.stdin, exec.detached)
}

/// Spawns `command` with its stdout and stderr piped and `stdin` as its stdin (none: empty),
/// in its own process group, or `detached` in a session of its own (Unix).
///
/// # Errors
/// The spawn failed, or (Windows) the job object could not take the child.
pub(super) fn spawn(
    mut command: Command,
    stdin: Option<Vec<u8>>,
    detached: bool,
) -> io::Result<Started> {
    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A backstop: the group kill is what takes the grandchildren too.
        .kill_on_drop(true);
    #[cfg(unix)]
    if detached {
        new_session(&mut command);
    } else {
        command.process_group(0);
    }
    let child = command.spawn()?;
    let mut group = Group::of(&child)?;
    if detached {
        group = group.leader_only();
    }
    Ok(Started {
        group: Arc::new(group),
        child,
        stdin,
        detached,
        drain: detached.then_some(DETACHED_DRAIN),
    })
}

/// Spawns `command` with stdin empty and its stdout and stderr piped, in a session of its own
/// (`setsid`, so no controlling terminal: an installer that opens `/dev/tty` fails at once
/// instead of waiting). Unlike a detached call its stops reach its whole group, the session's,
/// and what it leaves in the group is killed at its end; its output is read for at most
/// [`DETACHED_DRAIN`] past that, as a process out of the group may hold the pipes.
///
/// # Errors
/// The spawn failed.
#[cfg(unix)]
pub(super) fn spawn_in_session(command: Command) -> io::Result<Started> {
    spawn_in_session_with(command, Stdio::null())
}

/// [`spawn_in_session`], with `stdin` as the child's stdin: a sign-in that reads the user's
/// code takes a pipe, which its caller takes with [`Started::take_stdin`] before [`run`].
///
/// # Errors
/// The spawn failed.
#[cfg(unix)]
pub(super) fn spawn_in_session_with(mut command: Command, stdin: Stdio) -> io::Result<Started> {
    command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    new_session(&mut command);
    let child = command.spawn()?;
    let group = Group::of(&child)?;
    Ok(Started {
        group: Arc::new(group),
        child,
        stdin: None,
        detached: false,
        drain: Some(DETACHED_DRAIN),
    })
}

/// Starts `command` in a session of its own (`setsid`), with no controlling terminal: a
/// session is a group too, whose id is the child's pid, so [`Group::of`] names it.
#[cfg(unix)]
pub(super) fn new_session(command: &mut Command) {
    // `setpgid` (`process_group`) would make the child a group leader, which `setsid`
    // refuses, so it is not set with this.
    // SAFETY: the closure runs in the forked child before `exec`; `setsid` is
    // async-signal-safe, allocates nothing and touches no state shared with the parent.
    unsafe {
        command.pre_exec(|| rustix::process::setsid().map(drop).map_err(io::Error::from));
    }
}

/// Where a call's output goes.
#[derive(Debug, Clone)]
pub(crate) enum Sink {
    /// Each chunk as an `out` frame (an `exec`).
    Frames(mpsc::Sender<HelperReply>),
    /// Whole lines as `out` frames, each line that holds a secret dropped
    /// (`domain::tools::redact`; an `install`): no token leaves the machine in a frame.
    Redacted(mpsc::Sender<HelperReply>),
    /// Each chunk into one tail, stdout and stderr interleaved as read (a `command`).
    Tail(Arc<Mutex<Tail>>),
    /// Each stream apart: stdout into a head, stderr into a tail (a `whole` `command`).
    Split {
        /// Where stdout goes.
        stdout: Arc<Mutex<Head>>,
        /// Where stderr goes.
        stderr: Arc<Mutex<Tail>>,
    },
}

/// The first bytes of a stream, at most a fixed count: past it the rest is dropped, and the
/// head says it was cut.
#[derive(Debug)]
pub(crate) struct Head {
    max: usize,
    bytes: Vec<u8>,
    truncated: bool,
}

impl Head {
    /// An empty head that keeps at most `max` bytes.
    #[must_use]
    pub(crate) fn new(max: usize) -> Self {
        Self {
            max,
            bytes: Vec::new(),
            truncated: false,
        }
    }

    /// Adds `more`, up to the most it keeps; the rest is dropped and marks it cut.
    pub(crate) fn push(&mut self, more: &[u8]) {
        let room = self.max.saturating_sub(self.bytes.len());
        if more.len() > room {
            self.truncated = true;
        }
        self.bytes.extend_from_slice(&more[..more.len().min(room)]);
    }

    /// Whether bytes past the most it keeps were dropped.
    #[must_use]
    pub(crate) fn truncated(&self) -> bool {
        self.truncated
    }

    /// The bytes it holds, as text (a character the cut split, or any byte that is not UTF-8,
    /// reads as U+FFFD).
    #[must_use]
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// The last bytes of a stream, at most a fixed count.
#[derive(Debug)]
pub(crate) struct Tail {
    max: usize,
    bytes: Vec<u8>,
}

impl Tail {
    /// An empty tail that keeps at most `max` bytes.
    #[must_use]
    pub(crate) fn new(max: usize) -> Self {
        Self {
            max,
            bytes: Vec::new(),
        }
    }

    /// Adds `more`, dropping the oldest bytes past the most it keeps.
    pub(crate) fn push(&mut self, more: &[u8]) {
        let more = &more[more.len().saturating_sub(self.max)..];
        self.bytes.extend_from_slice(more);
        let over = self.bytes.len().saturating_sub(self.max);
        self.bytes.drain(..over);
    }

    /// The bytes it holds.
    #[must_use]
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// The bytes it holds, as text (a character the cut split, or any byte that is not UTF-8,
    /// reads as U+FFFD).
    #[must_use]
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// Locks a tail or a head, whatever a panicking reader left in it.
pub(crate) fn lock<T>(kept: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How a call is ended early.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// How long the call may run before it is stopped and reports `timedOut`.
    pub timeout: Duration,
    /// How long a stopped call has between SIGTERM and SIGKILL.
    pub grace: Duration,
}

/// Runs a started call to its end: hands its output to `sink`, stops it (TERM,
/// `limits.grace`, KILL) on `limits.timeout` or when `stop` fires (or its sender is dropped),
/// kills what it left in its group once it ends, and returns its `exit` frame (or an `io`
/// error).
pub(crate) async fn run(
    id: String,
    started: Started,
    limits: Limits,
    stop: oneshot::Receiver<()>,
    sink: Sink,
) -> HelperReply {
    let Started {
        group,
        mut child,
        stdin,
        detached,
        drain,
    } = started;
    // A `JoinSet`, so dropping this future (the helper's exit) aborts the stdin writer and
    // the readers too, and with them their pipes and frame senders.
    let mut readers = JoinSet::new();
    let writer = match (child.stdin.take(), stdin) {
        // Its own task: a child that writes before it reads would block a write done inline.
        (Some(mut pipe), Some(bytes)) => Some(readers.spawn(async move {
            if let Err(error) = pipe.write_all(&bytes).await {
                // A child that exits without reading its stdin closes the pipe; not an error.
                tracing::debug!(%error, "stdin not fully written");
            }
        })),
        _ => None,
    };
    if let Some(pipe) = child.stdout.take() {
        readers.spawn(stream(id.clone(), Stream::Stdout, pipe, sink.clone()));
    }
    if let Some(pipe) = child.stderr.take() {
        readers.spawn(stream(id.clone(), Stream::Stderr, pipe, sink));
    }
    let mut timed_out = false;
    let ended = tokio::select! {
        status = child.wait() => Some(status),
        () = tokio::time::sleep(limits.timeout) => {
            timed_out = true;
            None
        }
        _ = stop => None,
    };
    let status = match ended {
        Some(status) => status,
        None => stop_call(&group, &mut child, limits.grace).await,
    };
    // What the call left running in its group goes with it, which also closes the pipes a
    // grandchild held, so the readers below reach their end. The rest of its stdin is
    // for no one: the writer stops, so a process out of the group (a tool shell in a
    // session of its own) that kept the pipe sees its end. A detached call's group is left
    // running, so its output is read for a bounded time only, as a command's is (a daemon
    // it started out of the group may hold the pipes).
    if !detached {
        group.kill();
    }
    if let Some(writer) = writer {
        writer.abort();
    }
    let drained = async {
        while let Some(read) = readers.join_next().await {
            if let Err(error) = read
                && !error.is_cancelled()
            {
                tracing::warn!(%error, "an output reader failed");
            }
        }
    };
    if let Some(limit) = drain {
        if tokio::time::timeout(limit, drained).await.is_err() {
            tracing::debug!("a call's pipes are still open past its end: its output is cut");
            readers.shutdown().await;
        }
    } else {
        drained.await;
    }
    match status {
        Ok(status) => exit_frame(id, status, timed_out, None),
        Err(error) => HelperReply::Error {
            id: Some(id),
            code: HelperErrorCode::Io,
            message: format!("waiting for the call failed: {error}"),
        },
    }
}

/// SIGTERM to the group, up to `grace` for the call to end, then SIGKILL to the group. The
/// grace waits for the leader only: once it ends on the TERM, the rest of its group may get
/// the KILL at once (Ruling T3b).
pub(super) async fn stop_call(
    group: &Group,
    child: &mut Child,
    grace: Duration,
) -> io::Result<ExitStatus> {
    group.terminate();
    if let Ok(status) = tokio::time::timeout(grace, child.wait()).await {
        return status;
    }
    tracing::debug!("the call outlived its grace");
    group.kill();
    child.wait().await
}

/// Hands `pipe`'s bytes to `sink` until it ends.
async fn stream(id: String, stream: Stream, mut pipe: impl AsyncRead + Unpin, sink: Sink) {
    let mut buffer = vec![0; CHUNK_BYTES];
    // A [`Sink::Redacted`] stream's lines.
    let mut lines = LineRedactor::default();
    loop {
        let read = match pipe.read(&mut buffer).await {
            Ok(0) => {
                if let Sink::Redacted(frames) = &sink {
                    send_out(frames, &id, stream, &lines.finish()).await;
                }
                return;
            }
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(%error, ?stream, "reading a call's output failed");
                return;
            }
        };
        match &sink {
            Sink::Frames(frames) => {
                if !send_out(frames, &id, stream, &buffer[..read]).await {
                    // The writer is gone: the helper is stopping.
                    return;
                }
            }
            Sink::Redacted(frames) => {
                if !send_out(frames, &id, stream, &lines.push(&buffer[..read])).await {
                    return;
                }
            }
            Sink::Tail(tail) => lock(tail).push(&buffer[..read]),
            Sink::Split { stdout, stderr } => match stream {
                Stream::Stdout => lock(stdout).push(&buffer[..read]),
                Stream::Stderr => lock(stderr).push(&buffer[..read]),
            },
        }
    }
}

/// Sends `bytes` as one `out` frame (none when empty); false once the writer is gone.
async fn send_out(
    frames: &mpsc::Sender<HelperReply>,
    id: &str,
    stream: Stream,
    bytes: &[u8],
) -> bool {
    if bytes.is_empty() {
        return true;
    }
    let frame = HelperReply::Out {
        id: id.to_owned(),
        stream,
        base64: STANDARD.encode(bytes),
    };
    frames.send(frame).await.is_ok()
}

/// The longest line a [`Sink::Redacted`] stream passes on: a longer one is left out whole
/// (with one line that says so), as it cannot be judged whole without holding it all.
const MAX_REDACTED_LINE: usize = CHUNK_BYTES;

/// The line that stands for a line left out for its length.
const LINE_LEFT_OUT: &[u8] = b"(a line over 64 KiB was left out)\n";

/// A stream's output as whole lines (each with its `\n` or `\r`), each line that holds a
/// secret dropped (`domain::tools::redact`). A line is judged only once it ends, so a token
/// split over two reads is judged whole; a line past [`MAX_REDACTED_LINE`] is left out whole,
/// up to its end, so no part of it (nor a token cut at a chunk's edge) goes out.
#[derive(Debug, Default)]
pub(crate) struct LineRedactor {
    /// The line not yet ended.
    partial: Vec<u8>,
    /// The line not yet ended is too long: its bytes are dropped until its end.
    dropping: bool,
}

impl LineRedactor {
    /// Takes `more`, and gives back the whole lines it ended, redacted.
    pub(crate) fn push(&mut self, more: &[u8]) -> Vec<u8> {
        let mut kept = Vec::new();
        for &byte in more {
            let ends = byte == b'\n' || byte == b'\r';
            if self.dropping {
                if ends {
                    self.dropping = false;
                }
                continue;
            }
            self.partial.push(byte);
            if ends {
                self.end_line(&mut kept);
            } else if self.partial.len() > MAX_REDACTED_LINE {
                self.partial.clear();
                self.dropping = true;
                kept.extend_from_slice(LINE_LEFT_OUT);
            }
        }
        kept
    }

    /// The line not yet ended at the stream's end, redacted.
    pub(crate) fn finish(&mut self) -> Vec<u8> {
        let mut kept = Vec::new();
        if !self.dropping {
            self.end_line(&mut kept);
        }
        kept
    }

    fn end_line(&mut self, kept: &mut Vec<u8>) {
        let line = std::mem::take(&mut self.partial);
        if crate::domain::tools::redact(&String::from_utf8_lossy(&line)).is_some() {
            kept.extend_from_slice(&line);
        }
    }
}

/// The `exit` frame of a call or a served program (`stderr_tail` is a `serve`'s alone; a
/// `command` adds its `tail`).
pub(super) fn exit_frame(
    id: String,
    status: ExitStatus,
    timed_out: bool,
    stderr_tail: Option<String>,
) -> HelperReply {
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    let signal = None;
    HelperReply::Exit {
        id,
        code: status.code(),
        signal,
        timed_out,
        stderr_tail,
        tail: None,
        stdout: None,
        truncated: false,
        path: None,
    }
}

/// Kills a process group when dropped, unless [`KillOnDrop::release`]d: a run dropped midway
/// (the helper's exit drops its task) takes its group with it.
#[derive(Debug)]
pub(crate) struct KillOnDrop(Option<Group>);

impl KillOnDrop {
    /// A guard over `group`.
    #[must_use]
    pub(crate) fn new(group: Group) -> Self {
        Self(Some(group))
    }

    /// Lets the group go on: its run ended, and what it left running is not killed.
    #[cfg(unix)]
    pub(crate) fn release(mut self) {
        self.0 = None;
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(group) = &self.0 {
            group.kill();
        }
    }
}

/// A call's process group (Unix) or job object (Windows): killing it kills every process
/// the call started that stayed in it.
#[derive(Debug)]
pub(crate) struct Group {
    #[cfg(unix)]
    leader: rustix::process::Pid,
    /// Every signal goes to the leader alone: a detached call's group is not the helper's.
    #[cfg(unix)]
    leader_only: bool,
    #[cfg(windows)]
    job: job::Job,
}

impl Group {
    /// The group of a child spawned with `process_group(0)`: the one its pid names.
    #[cfg(unix)]
    pub(super) fn of(child: &Child) -> io::Result<Self> {
        child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            // A group named 1 would be every process the helper may signal.
            .filter(|&pid| pid > 1)
            .and_then(rustix::process::Pid::from_raw)
            .map(|leader| Self {
                leader,
                leader_only: false,
            })
            .ok_or_else(|| io::Error::other("the child has no pid"))
    }

    /// A job object holding the child; closing it kills what is left in it.
    #[cfg(windows)]
    pub(super) fn of(child: &Child) -> io::Result<Self> {
        let process = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("the child has no handle"))?;
        Ok(Self {
            job: job::Job::holding(process)?,
        })
    }

    /// The same group, whose signals reach its leader only (a detached call).
    #[cfg(unix)]
    #[must_use]
    pub(super) fn leader_only(self) -> Self {
        Self {
            leader_only: true,
            ..self
        }
    }

    /// The same job: Windows has no detached call yet, and the job still holds the call (a
    /// Windows host is phase 4).
    #[cfg(windows)]
    #[must_use]
    pub(super) fn leader_only(self) -> Self {
        self
    }

    /// The leader's pid when a new helper must stop this group if its helper died: the group
    /// of a call that is not detached (`pids`). A detached call outlives its helper by design.
    #[cfg(unix)]
    pub(crate) fn recorded_pid(&self) -> Option<u32> {
        if self.leader_only {
            return None;
        }
        u32::try_from(self.leader.as_raw_pid()).ok()
    }

    /// Kills every process in the group. A group already empty is not an error.
    pub(crate) fn kill(&self) {
        #[cfg(unix)]
        self.signal(rustix::process::Signal::KILL);
        #[cfg(windows)]
        self.terminate_job();
    }

    /// Asks every process in the group to end (SIGTERM). Windows has no such request, so
    /// there it kills the job.
    fn terminate(&self) {
        #[cfg(unix)]
        self.signal(rustix::process::Signal::TERM);
        #[cfg(windows)]
        self.terminate_job();
    }

    #[cfg(unix)]
    fn signal(&self, signal: rustix::process::Signal) {
        let sent = if self.leader_only {
            rustix::process::kill_process(self.leader, signal)
        } else {
            rustix::process::kill_process_group(self.leader, signal)
        };
        if let Err(error) = sent {
            tracing::trace!(%error, "the group is already gone");
        }
    }

    #[cfg(windows)]
    fn terminate_job(&self) {
        if let Err(error) = self.job.terminate() {
            tracing::trace!(%error, "the job is already gone");
        }
    }
}

#[cfg(windows)]
mod job {
    //! A Windows job object that kills its processes when terminated or closed.

    use std::io;
    use std::os::windows::io::RawHandle;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    /// An owned job handle.
    #[derive(Debug)]
    pub(super) struct Job(HANDLE);

    // SAFETY: a job handle is a kernel handle; any thread may use or close it.
    unsafe impl Send for Job {}
    // SAFETY: as above; `TerminateJobObject` may be called from several threads.
    unsafe impl Sync for Job {}

    impl Job {
        /// A new job with kill-on-close, holding `process`. A process the child started before
        /// it was assigned is not in the job.
        pub(super) fn holding(process: RawHandle) -> io::Result<Self> {
            // SAFETY: null attributes and name are allowed; the result is checked.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                .map_err(io::Error::other)?;
            // SAFETY: `info` is the struct this information class takes, `size` its size.
            let set = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size,
                )
            };
            if set == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: both handles are open: the job's is ours, the process's the child's.
            if unsafe { AssignProcessToJobObject(job.0, process.cast()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        /// Kills every process in the job.
        pub(super) fn terminate(&self) -> io::Result<()> {
            // SAFETY: the handle is open until `drop`.
            if unsafe { TerminateJobObject(self.0, 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is open and closed only here.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{
        Allowed, Head, LINE_LEFT_OUT, LineRedactor, MAX_REDACTED_LINE, Tail, as_path, check,
        inside_a_clone, tool_named,
    };
    use crate::helper::probe::ProbedTool;
    use crate::host::protocol::{Exec, HelperErrorCode};

    /// Global Constraints, review M2: an install's `out` frames are whole lines with each line
    /// that holds a secret dropped: a token split over two reads is judged whole, `\r` ends a
    /// line, and a line too long to judge whole is left out whole, so no part of it goes out.
    #[test]
    fn an_install_frame_never_carries_a_token() {
        let token = "gho_0123456789abcdefghijABCD";
        let mut lines = LineRedactor::default();
        let mut out = lines.push(b"step one\nthe token gho_0123456789");
        out.extend(lines.push(b"abcdefghijABCD here\nprogress 10%\rprogress"));
        out.extend(lines.finish());
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "step one\nprogress 10%\rprogress"
        );

        let mut long = LineRedactor::default();
        let mut out = Vec::new();
        let filler = vec![b'x'; MAX_REDACTED_LINE - 10];
        out.extend(long.push(&filler));
        // The token straddles the most a line may hold.
        out.extend(long.push(token.as_bytes()));
        out.extend(long.push(b" and more\nnext line\n"));
        out.extend(long.finish());
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("gho_"), "a part of the token went out");
        assert!(!text.contains("xxxx"), "a part of the long line went out");
        assert_eq!(
            text,
            format!("{}next line\n", String::from_utf8_lossy(LINE_LEFT_OUT))
        );
    }

    fn exec(argv: &[&str], cwd: &Path) -> Exec {
        Exec {
            argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
            cwd: cwd.to_path_buf(),
            env: BTreeMap::new(),
            env_remove: Vec::new(),
            stdin: None,
            timeout_ms: 1000,
            detached: false,
        }
    }

    #[test]
    fn only_claude_gh_and_git_are_tools_and_by_exact_name() {
        assert_eq!(tool_named("claude"), Some(ProbedTool::Claude));
        assert_eq!(tool_named("gh"), Some(ProbedTool::Gh));
        assert_eq!(tool_named("git"), Some(ProbedTool::Git));
        for name in ["sh", "Git", "/usr/bin/git", "git.exe", "", "git "] {
            assert_eq!(tool_named(name), None, "{name:?}");
        }
    }

    #[test]
    fn a_tail_keeps_the_last_bytes_of_every_push() {
        let mut tail = Tail::new(4);
        tail.push(b"ab");
        tail.push(b"cd");
        tail.push(b"e");
        assert_eq!(tail.text(), "bcde");
        tail.push(b"0123456789");
        assert_eq!(tail.into_bytes(), b"6789");
    }

    #[test]
    fn a_head_keeps_the_first_bytes_and_says_when_it_was_cut() {
        let mut head = Head::new(4);
        head.push(b"ab");
        head.push(b"cd");
        assert_eq!((head.text().as_str(), head.truncated()), ("abcd", false));
        head.push(b"e");
        head.push(b"");
        assert_eq!((head.text().as_str(), head.truncated()), ("abcd", true));
        let mut head = Head::new(3);
        head.push(b"0123");
        assert_eq!((head.text().as_str(), head.truncated()), ("012", true));
    }

    #[test]
    fn a_relative_path_is_the_worktrees_and_a_bare_name_none() {
        let cwd = Path::new("/r/acme-demo");
        assert_eq!(
            as_path("./gradlew", cwd),
            Some(PathBuf::from("/r/acme-demo/./gradlew"))
        );
        assert_eq!(as_path("/opt/x", cwd), Some(PathBuf::from("/opt/x")));
        assert_eq!(as_path("npm", cwd), None);
    }

    #[test]
    fn a_folder_whose_name_extends_a_clone_is_not_inside_it() {
        let clones = [PathBuf::from("/r/acme-demo")];
        assert!(inside_a_clone(Path::new("/r/acme-demo"), &clones));
        assert!(inside_a_clone(Path::new("/r/acme-demo/src/lib"), &clones));
        assert!(!inside_a_clone(Path::new("/r/acme-demo2"), &clones));
        assert!(!inside_a_clone(Path::new("/r"), &clones));
        assert!(!inside_a_clone(Path::new("/r/acme-demo"), &[]));
    }

    #[test]
    fn check_maps_the_tool_resolves_the_cwd_and_decodes_stdin() {
        let temp = tempfile::tempdir().unwrap();
        let clone = temp.path().join("acme-demo");
        fs::create_dir_all(clone.join("src")).unwrap();
        let real = clone.canonicalize().unwrap();
        let tools = HashMap::from([(ProbedTool::Git, PathBuf::from("/opt/git/bin/git"))]);
        let mut call = exec(&["git", "status"], &clone.join("src").join(".."));
        call.stdin = Some("aGk=".to_owned());

        assert_eq!(
            check(&call, &tools, std::slice::from_ref(&real)),
            Ok(Allowed {
                program: PathBuf::from("/opt/git/bin/git"),
                cwd: real.clone(),
                stdin: Some(b"hi".to_vec()),
            })
        );

        let code = |call: &Exec| {
            check(call, &tools, std::slice::from_ref(&real))
                .unwrap_err()
                .code
        };
        assert_eq!(
            code(&exec(&["gh", "api"], &clone)),
            HelperErrorCode::NotFound
        );
        assert_eq!(code(&exec(&["sh"], &clone)), HelperErrorCode::Refused);
        assert_eq!(code(&exec(&["git"], temp.path())), HelperErrorCode::Refused);
        call.stdin = Some("not base64!".to_owned());
        assert_eq!(code(&call), HelperErrorCode::Protocol);
    }
}
