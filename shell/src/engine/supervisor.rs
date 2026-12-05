//! The supervisor: it runs one engine child at a time, relays its frames, and restarts it
//! by the policy (design sections 2, Restart, and 4, Engine supervision).
//!
//! Each child has a generation number. Every relayed frame is stamped with it, and a frame
//! read from a child whose generation has ended is dropped. A generation ends when its
//! child exits, or when the shell decides to stop it (restart, shutdown, a
//! `hello` timeout): the requests still waiting for a reply are then failed with
//! `engine_restarted`, stamped with the ending generation, and the number moves on. Every
//! status after that carries the new number, which the next child takes.
//!
//! A line is read first only up to its `type`: a snapshot, the one large frame, goes on as the
//! text the engine wrote ([`SnapshotLine`], finding P9), with no parse of its state; every other
//! frame is parsed whole, for its `req`.

use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use jarvis_engine::lines::{Line as ReadLine, LineReader};
use jarvis_engine::protocol::{
    EngineState, EngineStatus, ErrorCode, Event, MAX_LINE_BYTES, PROTOCOL_VERSION, ProtocolError,
    RelayFrame, RelayPayload, Reply, Request, SHELL_REQ_PREFIX,
};
use tokio::io::{AsyncRead, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command as ChildCommand};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};

use super::{Decision, LaunchSpec, RunRecord, StopReason, restart_decision};

/// The longest stdout line read: the engine's own cap, so a 20 MiB file in base64 fits.
const STDOUT_LINE_CAP: usize = MAX_LINE_BYTES;

/// The longest stderr line read; a longer one is skipped.
const STDERR_LINE_CAP: usize = 64 * 1024;

/// How many stderr lines the status keeps.
const STDERR_TAIL: usize = 20;

/// How long a restart waits for the old child to exit after its stdin closes.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// How long an exited child's output may take to be read to its end.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(1);

/// `CREATE_NO_WINDOW`: a console child gets no window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where relayed frames go: the UI's channel, or a test's recorder.
pub trait FrameSink: Send + Sync {
    /// Takes one frame. It is called with the supervisor's lock held, which keeps the frames
    /// in order, so it must not call back into the supervisor.
    fn deliver(&self, frame: RelayFrame);
    /// Takes one snapshot, as the engine wrote it; called as [`FrameSink::deliver`] is.
    fn deliver_snapshot(&self, snapshot: SnapshotLine);
}

/// A snapshot frame as the UI receives it, kept as text (P6 Task 2, finding P9): the engine's
/// line inside its [`RelayFrame`] envelope, so the shell relays it with no parse of its state,
/// no clone and no second encode. A clone shares the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotLine {
    generation: u32,
    /// The whole `RelayFrame` JSON: `{"generation":…,"frame":{"kind":"event","type":"snapshot",…}}`.
    text: Arc<str>,
}

impl SnapshotLine {
    /// `line`, the engine's `snapshot` frame (a JSON object), in `generation`'s envelope; `None`
    /// when it is no JSON object.
    #[must_use]
    pub fn of_engine_line(generation: u32, line: &str) -> Option<Self> {
        let members = line.trim().strip_prefix('{')?;
        let text =
            format!("{{\"generation\":{generation},\"frame\":{{\"kind\":\"event\",{members}}}");
        Some(Self {
            generation,
            text: text.into(),
        })
    }

    /// `frame` encoded, for a snapshot the shell itself holds typed (the debug tray's, a
    /// test's); `None` when it does not encode.
    #[must_use]
    pub fn of_frame(frame: &RelayFrame) -> Option<Self> {
        let text = serde_json::to_string(frame)
            .inspect_err(|error| log::error!("could not encode a snapshot: {error}"))
            .ok()?;
        Some(Self {
            generation: frame.generation,
            text: text.into(),
        })
    }

    /// The engine generation it came from.
    #[must_use]
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// The `RelayFrame` text the UI receives.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The frame, parsed on demand (the debug tray reads its state); `None` when the text does
    /// not read as one.
    #[must_use]
    pub fn frame(&self) -> Option<RelayFrame> {
        serde_json::from_str(&self.text)
            .inspect_err(|error| log::warn!("a kept snapshot does not read as a frame: {error}"))
            .ok()
    }
}

/// What the shell reads of each stdout line before it decides to parse it: the frame's `type`.
#[derive(serde::Deserialize)]
struct Envelope<'a> {
    #[serde(rename = "type", borrow)]
    kind: std::borrow::Cow<'a, str>,
}

/// The `type` of the engine's `snapshot` frame (`Event::Snapshot`); a test pins it to the
/// engine's own encoding.
const SNAPSHOT_TYPE: &str = "snapshot";

/// Why a request was not forwarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// No engine runs and none is being started: it is stopped or out of date.
    #[error("the engine is not running")]
    NotRunning,
    /// The engine is between two children; the request may be sent again once the next
    /// one has its first snapshot.
    #[error("the engine is restarting")]
    Restarted,
}

/// What the rest of the shell may ask of the engine.
pub trait EngineControl: Send + Sync {
    /// Forwards one request to the engine's stdin.
    ///
    /// # Errors
    ///
    /// [`SendError`] when no engine child can take it.
    fn send(&self, request: Request) -> Result<(), SendError>;
    /// Stops the current child and starts the same spec again, with the exit count reset.
    fn restart(&self);
    /// Closes the engine's stdin, waits up to `timeout` for it to exit, then kills it. The
    /// engine then stays stopped until a restart.
    fn shutdown(&self, timeout: Duration) -> BoxFuture<'_, ()>;
}

/// Runs one engine child at a time. It keeps the last status, the last snapshot and the
/// last 20 stderr lines.
pub struct Supervisor {
    shared: Arc<Shared>,
    commands: mpsc::UnboundedSender<Command>,
}

impl Supervisor {
    /// Starts `spec` and relays to `sink`. The supervising task runs on Tauri's async
    /// runtime, so this may be called from any thread. The child is killed when the
    /// supervisor is dropped.
    #[must_use]
    pub fn start(spec: LaunchSpec, sink: Arc<dyn FrameSink>) -> Arc<Self> {
        let shared = Arc::new(Shared {
            sink,
            state: Mutex::new(State {
                generation: 1,
                status: EngineStatus {
                    state: EngineState::Starting,
                    message: None,
                    stderr_tail: Vec::new(),
                },
                snapshot: None,
                stderr: VecDeque::with_capacity(STDERR_TAIL),
                child: None,
                pending: Vec::new(),
            }),
        });
        let (commands, receiver) = mpsc::unbounded_channel();
        tauri::async_runtime::spawn(supervise(Arc::clone(&shared), spec, receiver));
        Arc::new(Self { shared, commands })
    }

    /// The last status, stamped with the current generation.
    #[must_use]
    pub fn status(&self) -> RelayFrame {
        let state = self.shared.lock();
        RelayFrame {
            generation: state.generation,
            frame: RelayPayload::Engine(state.status.clone()),
        }
    }

    /// The last snapshot, stamped with the generation it came from, which may have ended.
    #[must_use]
    pub fn snapshot(&self) -> Option<RelayFrame> {
        let kept = self.shared.lock().snapshot.clone();
        kept?.frame()
    }

    fn command(&self, command: Command) {
        if self.commands.send(command).is_err() {
            log::error!("the engine supervisor has stopped; command dropped");
        }
    }
}

impl EngineControl for Supervisor {
    fn send(&self, request: Request) -> Result<(), SendError> {
        let req = request.req().to_owned();
        let mut line = serde_json::to_string(&request).map_err(|error| {
            log::error!("could not encode request {req}: {error}");
            SendError::NotRunning
        })?;
        line.push('\n');
        let mut state = self.shared.lock();
        let Some(stdin) = &state.child else {
            return Err(if is_terminal(state.status.state) {
                SendError::NotRunning
            } else {
                SendError::Restarted
            });
        };
        stdin.send(line).map_err(|_| SendError::Restarted)?;
        state.pending.push(req);
        Ok(())
    }

    fn restart(&self) {
        self.command(Command::Restart);
    }

    fn shutdown(&self, timeout: Duration) -> BoxFuture<'_, ()> {
        let (done, finished) = oneshot::channel();
        self.command(Command::Shutdown { timeout, done });
        Box::pin(async move {
            // An error means the supervising task is gone, so nothing runs.
            let _ = finished.await;
        })
    }
}

/// What the supervising task is asked to do.
enum Command {
    Restart,
    Shutdown {
        timeout: Duration,
        done: oneshot::Sender<()>,
    },
}

/// The state the supervising task, the readers and the callers share.
struct Shared {
    sink: Arc<dyn FrameSink>,
    state: Mutex<State>,
}

struct State {
    /// The current generation: the running child's, or the next child's when none runs.
    generation: u32,
    status: EngineStatus,
    snapshot: Option<SnapshotLine>,
    stderr: VecDeque<String>,
    /// The running child's stdin, through its writer task. Dropping it closes stdin.
    child: Option<mpsc::UnboundedSender<String>>,
    /// The `req` of each forwarded request still waiting for its reply.
    pending: Vec<String>,
}

/// What one stdout line turned out to be.
#[derive(PartialEq, Eq)]
enum Line {
    /// The reply to this generation's `hello`: the engine is ready.
    Greeted,
    Other,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock leaves plain data behind; keep relaying.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn deliver(&self, state: &State, frame: RelayPayload) {
        self.sink.deliver(RelayFrame {
            generation: state.generation,
            frame,
        });
    }

    fn set_status(&self, state: &mut State, engine: EngineState, message: Option<String>) {
        state.status = EngineStatus {
            state: engine,
            message,
            stderr_tail: state.stderr.iter().cloned().collect(),
        };
        self.deliver(state, RelayPayload::Engine(state.status.clone()));
    }

    /// Publishes a new child's stdin, with `hello` queued first so nothing precedes it.
    fn begin(&self, stdin: mpsc::UnboundedSender<String>) -> u32 {
        let mut state = self.lock();
        let hello = Request::Hello {
            req: hello_req(state.generation),
            protocol: PROTOCOL_VERSION,
        };
        match serde_json::to_string(&hello) {
            Ok(line) => {
                let _ = stdin.send(line + "\n");
            }
            Err(error) => log::error!("could not encode hello: {error}"),
        }
        state.stderr.clear();
        state.child = Some(stdin);
        self.set_status(&mut state, EngineState::Starting, None);
        state.generation
    }

    /// Relays one stdout line of `generation`'s child, unless that generation has ended.
    /// A snapshot is relayed as the engine wrote it, read only up to its `type` ([`SnapshotLine`]);
    /// every other frame is small and parsed whole, for its `req`.
    fn on_stdout(&self, generation: u32, line: &str) -> Line {
        let envelope: Envelope<'_> = match serde_json::from_str(line) {
            Ok(envelope) => envelope,
            Err(error) => {
                log::warn!("engine stdout line is not a frame ({error}): {line:.200}");
                return Line::Other;
            }
        };
        let event = if envelope.kind == SNAPSHOT_TYPE {
            None
        } else {
            match serde_json::from_str::<Event>(line) {
                Ok(event) => Some(event),
                Err(error) => {
                    log::warn!("engine stdout line is not a frame ({error}): {line:.200}");
                    return Line::Other;
                }
            }
        };
        let mut state = self.lock();
        if generation != state.generation {
            log::debug!("dropped a frame of ended engine generation {generation}");
            return Line::Other;
        }
        let Some(event) = event else {
            // The envelope read the line whole, so it is one JSON object.
            if let Some(snapshot) = SnapshotLine::of_engine_line(generation, line) {
                state.snapshot = Some(snapshot.clone());
                self.sink.deliver_snapshot(snapshot);
            }
            return Line::Other;
        };
        match event {
            Event::Reply(reply) if reply.req.as_deref() == Some(&hello_req(generation)) => {
                if reply.ok {
                    self.set_status(&mut state, EngineState::Ready, None);
                    return Line::Greeted;
                }
                log::warn!("the engine refused hello: {:?}", reply.error);
            }
            // A snapshot's `type` sent it the text way above; a typed one cannot get here.
            Event::Snapshot(_) => {}
            Event::Reply(reply) => {
                if let Some(req) = &reply.req
                    && let Some(at) = state.pending.iter().position(|pending| pending == req)
                {
                    state.pending.swap_remove(at);
                }
                self.deliver(&state, RelayPayload::Event(Event::Reply(reply)));
            }
            event @ Event::Notify { .. } => self.deliver(&state, RelayPayload::Event(event)),
        }
        Line::Other
    }

    /// Logs one stderr line, and keeps it while its generation is current.
    fn on_stderr(&self, generation: u32, line: String) {
        log::info!(target: "jarvis_engine", "{line}");
        let mut state = self.lock();
        if generation == state.generation {
            if state.stderr.len() == STDERR_TAIL {
                state.stderr.pop_front();
            }
            state.stderr.push_back(line);
        }
    }

    /// Ends the current generation: closes the child's stdin, fails the requests still
    /// waiting with `engine_restarted` stamped with it, and moves the number on.
    fn retire(&self, why: &str) {
        let mut state = self.lock();
        state.child = None;
        for req in std::mem::take(&mut state.pending) {
            let failed = Reply {
                req: Some(req),
                ok: false,
                rev: 0,
                result: None,
                error: Some(ProtocolError {
                    code: ErrorCode::EngineRestarted,
                    message: why.to_owned(),
                }),
            };
            self.deliver(&state, RelayPayload::Event(Event::Reply(failed)));
        }
        state.generation = state.generation.wrapping_add(1);
    }

    fn restarting(&self, record: &RunRecord) {
        let mut state = self.lock();
        let message = format!("{}; restarting", exit_text(record.code));
        self.set_status(&mut state, EngineState::Restarting, Some(message));
    }

    /// A restart has begun: the old child is stopping.
    fn switching(&self) {
        let mut state = self.lock();
        let message = Some("restarting the engine".to_owned());
        self.set_status(&mut state, EngineState::Restarting, message);
    }

    fn stopped(&self, reason: StopReason, code: Option<i32>) {
        let mut state = self.lock();
        let last_line = state.stderr.back().cloned();
        let (engine, message) = match reason {
            StopReason::OutOfDate => (EngineState::OutOfDate, last_line),
            StopReason::SpawnFailed(error) => (EngineState::Stopped, Some(error)),
            StopReason::Unreadable | StopReason::TooManyExits => (EngineState::Stopped, last_line),
        };
        let message = message.or_else(|| Some(exit_text(code)));
        self.set_status(&mut state, engine, message);
    }

    fn halt(&self, message: String) {
        let mut state = self.lock();
        self.set_status(&mut state, EngineState::Stopped, Some(message));
    }

    fn shut_down(&self) {
        let mut state = self.lock();
        if !is_terminal(state.status.state) {
            let message = Some("the engine was shut down".to_owned());
            self.set_status(&mut state, EngineState::Stopped, message);
        }
    }
}

/// How one child's life ended.
enum Ended {
    /// It exited by itself.
    Exited(RunRecord),
    /// It could not be started.
    SpawnFailed(String),
    /// It did not answer `hello` in time and was killed.
    HelloTimeout(Duration),
    /// A command stopped it; the command is still to be carried out.
    Command(Command),
    /// The supervisor was dropped.
    Closed,
}

/// The supervising task: one child after another, until the supervisor is dropped.
async fn supervise(
    shared: Arc<Shared>,
    spec: LaunchSpec,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut history: Vec<RunRecord> = Vec::new();
    loop {
        let mut wait = None;
        let next = match run_child(&shared, &spec, &mut commands).await {
            Ended::Exited(record) => {
                history.push(record);
                match restart_decision(&history, Instant::now()) {
                    Decision::RestartAfter(delay) => {
                        shared.restarting(&record);
                        wait = Some(delay);
                    }
                    Decision::Stop(reason) => shared.stopped(reason, record.code),
                }
                None
            }
            Ended::SpawnFailed(error) => {
                shared.stopped(StopReason::SpawnFailed(error), None);
                None
            }
            Ended::HelloTimeout(limit) => {
                shared.halt(format!(
                    "the engine did not answer hello within {} s",
                    limit.as_secs_f32()
                ));
                None
            }
            Ended::Command(command) => Some(command),
            Ended::Closed => return,
        };
        let mut command = match (next, wait) {
            (Some(command), _) => command,
            (None, Some(delay)) => tokio::select! {
                () = sleep(delay) => continue,
                command = commands.recv() => match command {
                    Some(command) => command,
                    None => return,
                },
            },
            (None, None) => match commands.recv().await {
                Some(command) => command,
                None => return,
            },
        };
        // Carry out commands until one starts a child.
        loop {
            match command {
                Command::Restart => break,
                Command::Shutdown { done, .. } => {
                    shared.shut_down();
                    let _ = done.send(());
                    command = match commands.recv().await {
                        Some(command) => command,
                        None => return,
                    };
                }
            }
        }
        // A restart is the user's: it resets the count.
        history.clear();
    }
}

/// Runs one child from spawn to its end.
async fn run_child(
    shared: &Arc<Shared>,
    spec: &LaunchSpec,
    commands: &mut mpsc::UnboundedReceiver<Command>,
) -> Ended {
    let started = Instant::now();
    let mut child = match spawn(spec) {
        Ok(child) => child,
        Err(error) => {
            return Ended::SpawnFailed(format!(
                "could not start {}: {error}",
                spec.program.display()
            ));
        }
    };
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.kill().await;
        return Ended::SpawnFailed("the engine's pipes could not be opened".to_owned());
    };

    let (stdin_tx, stdin_rx) = mpsc::unbounded_channel();
    let (greeted_tx, mut greeted) = oneshot::channel();
    let generation = shared.begin(stdin_tx);
    let writer = tokio::spawn(write_lines(stdin, stdin_rx));
    let stdout = tokio::spawn({
        let shared = Arc::clone(shared);
        let mut greeted_tx = Some(greeted_tx);
        read_lines(stdout, STDOUT_LINE_CAP, "stdout", move |line| {
            // A frame is JSON, so UTF-8: any other line is skipped.
            let Ok(line) = line else {
                log::warn!("skipped an engine stdout line that is not UTF-8");
                return;
            };
            if shared.on_stdout(generation, &line) == Line::Greeted
                && let Some(greeted) = greeted_tx.take()
            {
                let _ = greeted.send(());
            }
        })
    });
    let stderr = tokio::spawn({
        let shared = Arc::clone(shared);
        read_lines(stderr, STDERR_LINE_CAP, "stderr", move |line| {
            // A log line is kept even when it is not UTF-8 (a localized tool's message).
            let line = line.unwrap_or_else(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            shared.on_stderr(generation, line);
        })
    });
    let readers = [stdout, stderr];

    let hello_deadline = sleep(spec.hello_timeout);
    tokio::pin!(hello_deadline);
    let mut answered = false;
    let mut waiting_for_hello = true;
    let ended = loop {
        tokio::select! {
            status = child.wait() => {
                let exited = Instant::now();
                let code = status.ok().and_then(|status| status.code());
                // Drain first: once the generation ends, its last reply and the stderr line
                // naming the cause (exit 4's `store.json`) would be dropped as stale.
                drain(readers).await;
                shared.retire("the engine exited");
                writer.abort();
                return Ended::Exited(RunRecord { started, exited, code });
            }
            result = &mut greeted, if waiting_for_hello => {
                waiting_for_hello = false;
                answered = result.is_ok();
            }
            () = &mut hello_deadline, if !answered => {
                shared.retire("the engine did not answer hello");
                let _ = child.kill().await;
                break Ended::HelloTimeout(spec.hello_timeout);
            }
            command = commands.recv() => {
                let grace = match &command {
                    Some(Command::Shutdown { timeout, .. }) => *timeout,
                    _ => STOP_GRACE,
                };
                // The generation ends before stdin closes, so whatever the child writes
                // from here on is dropped, and its exit is not counted.
                shared.retire("the engine was stopped");
                if matches!(command, Some(Command::Restart)) {
                    shared.switching();
                }
                if timeout(grace, child.wait()).await.is_err() {
                    log::warn!("the engine did not exit within {grace:?}; killing it");
                    let _ = child.kill().await;
                }
                break command.map_or(Ended::Closed, Ended::Command);
            }
        }
    };
    drain(readers).await;
    writer.abort();
    ended
}

fn spawn(spec: &LaunchSpec) -> std::io::Result<Child> {
    let mut command = ChildCommand::new(&spec.program);
    command
        .args(&spec.args)
        .envs(spec.env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(cwd) = &spec.cwd {
        command.current_dir(cwd);
    }
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command.spawn()
}

/// Writes each queued line to the child's stdin; stdin closes when the queue's sender is
/// dropped.
async fn write_lines(mut stdin: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = lines.recv().await {
        if let Err(error) = stdin.write_all(line.as_bytes()).await {
            log::warn!("could not write to the engine: {error}");
            return;
        }
        if let Err(error) = stdin.flush().await {
            log::warn!("could not write to the engine: {error}");
            return;
        }
    }
}

/// Reads the engine's `stream` line by line until EOF and hands each line within `cap` to
/// `on_line`: its text, or the bytes of a line that is not UTF-8, for `on_line` to skip or keep.
/// A line over `cap` bytes is skipped and logged, and reading goes on with the next line; only a
/// read error ends it early.
async fn read_lines(
    reader: impl AsyncRead + Unpin,
    cap: usize,
    stream: &str,
    mut on_line: impl FnMut(Result<String, Vec<u8>>),
) {
    let mut lines = LineReader::new(reader, cap);
    loop {
        match lines.next().await {
            Ok(Some(ReadLine::Text(line))) => on_line(Ok(line)),
            Ok(Some(ReadLine::NotUtf8(bytes))) => on_line(Err(bytes)),
            Ok(Some(ReadLine::TooLong)) => {
                log::warn!("skipped an engine {stream} line over {cap} bytes");
            }
            Ok(None) => return,
            Err(error) => {
                log::warn!("could not read the engine's {stream}: {error}");
                return;
            }
        }
    }
}

/// Waits for the readers to reach EOF. A process that inherited the pipes can hold them
/// open after the child exits, so the wait is bounded.
async fn drain(readers: [tokio::task::JoinHandle<()>; 2]) {
    for reader in readers {
        let abort = reader.abort_handle();
        if timeout(DRAIN_TIMEOUT, reader).await.is_err() {
            log::warn!("the engine's output stayed open after it ended");
            abort.abort();
        }
    }
}

fn hello_req(generation: u32) -> String {
    format!("{SHELL_REQ_PREFIX}hello-{generation}")
}

fn is_terminal(state: EngineState) -> bool {
    matches!(state, EngineState::Stopped | EngineState::OutOfDate)
}

fn exit_text(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("the engine exited with code {code}"),
        None => "the engine was ended by a signal".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex, PoisonError};

    use jarvis_engine::protocol::{
        EngineState, EngineStatus, Event, RelayFrame, RelayPayload, Reply,
    };
    use serde_json::{Value, json};

    use super::{FrameSink, Shared, SnapshotLine, State};

    /// What the sink was handed, in order.
    #[derive(Default)]
    struct Recorder {
        frames: Mutex<Vec<RelayFrame>>,
        snapshots: Mutex<Vec<SnapshotLine>>,
    }

    impl FrameSink for Recorder {
        fn deliver(&self, frame: RelayFrame) {
            self.frames
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(frame);
        }

        fn deliver_snapshot(&self, snapshot: SnapshotLine) {
            self.snapshots
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(snapshot);
        }
    }

    fn shared(recorder: &Arc<Recorder>, pending: &[&str]) -> Shared {
        Shared {
            sink: Arc::clone(recorder) as Arc<dyn FrameSink>,
            state: Mutex::new(State {
                generation: 1,
                status: EngineStatus {
                    state: EngineState::Ready,
                    message: None,
                    stderr_tail: Vec::new(),
                },
                snapshot: None,
                stderr: VecDeque::new(),
                child: None,
                pending: pending.iter().map(|&req| req.to_owned()).collect(),
            }),
        }
    }

    /// An engine `snapshot` line whose `state` is no `HudState`, so a typed parse of it fails.
    /// Its `type` is the engine's own encoding: it pins `SNAPSHOT_TYPE`.
    fn snapshot_line_with_no_state() -> String {
        let mut line = serde_json::to_value(super::tests_support::empty_snapshot(7)).unwrap();
        line["state"] = json!("NOT A STATE");
        line.to_string()
    }

    #[test]
    fn the_shell_relays_a_snapshot_without_parsing_its_state() {
        let recorder = Arc::new(Recorder::default());
        let shared = shared(&recorder, &[]);
        let line = snapshot_line_with_no_state();
        assert!(serde_json::from_str::<Event>(&line).is_err());

        shared.on_stdout(1, &line);

        let snapshots = recorder.snapshots.lock().unwrap().clone();
        assert_eq!(snapshots.len(), 1, "one snapshot relayed");
        let relayed: Value = serde_json::from_str(snapshots[0].text()).unwrap();
        let mut sent: Value = serde_json::from_str(&line).unwrap();
        sent["kind"] = json!("event");
        assert_eq!(relayed, json!({"generation": 1, "frame": sent}));
        assert_eq!(
            shared.lock().snapshot.as_ref(),
            Some(&snapshots[0]),
            "kept for a late subscriber"
        );
        assert!(recorder.frames.lock().unwrap().is_empty());
    }

    #[test]
    fn a_reply_is_still_matched_to_its_pending_request() {
        let recorder = Arc::new(Recorder::default());
        let shared = shared(&recorder, &["r-1", "r-2"]);
        let reply = Reply {
            req: Some("r-1".to_owned()),
            ok: true,
            rev: 3,
            result: None,
            error: None,
        };
        let line = serde_json::to_string(&Event::Reply(reply.clone())).unwrap();

        shared.on_stdout(1, &line);

        assert_eq!(shared.lock().pending, ["r-2"]);
        assert_eq!(
            *recorder.frames.lock().unwrap(),
            [RelayFrame {
                generation: 1,
                frame: RelayPayload::Event(Event::Reply(reply)),
            }]
        );
    }

    #[test]
    fn a_snapshot_of_an_ended_generation_is_dropped() {
        let recorder = Arc::new(Recorder::default());
        let shared = shared(&recorder, &[]);
        let line = serde_json::to_string(&super::tests_support::empty_snapshot(7)).unwrap();
        shared.on_stdout(0, &line);
        assert!(recorder.snapshots.lock().unwrap().is_empty());
        assert!(shared.lock().snapshot.is_none());
    }

    #[test]
    fn the_kept_text_reads_as_the_typed_frame() {
        let event = super::tests_support::empty_snapshot(7);
        let line = serde_json::to_string(&event).unwrap();
        let kept = SnapshotLine::of_engine_line(4, &line).unwrap();
        let typed = RelayFrame {
            generation: 4,
            frame: RelayPayload::Event(event),
        };
        assert_eq!(
            serde_json::from_str::<Value>(kept.text()).unwrap(),
            serde_json::to_value(&typed).unwrap()
        );
        assert_eq!(kept.frame(), Some(typed.clone()));
        assert_eq!(
            SnapshotLine::of_frame(&typed).and_then(|s| s.frame()),
            Some(typed)
        );
    }
}

/// A snapshot frame for the tests, with every list empty.
#[cfg(test)]
mod tests_support {
    use jarvis_engine::domain::{GithubState, HudState};
    use jarvis_engine::protocol::{ClassLabels, Event, GatewayView, SnapshotFrame};

    pub(super) fn empty_snapshot(rev: u64) -> Event {
        Event::Snapshot(Box::new(SnapshotFrame {
            rev,
            engine_version: jarvis_engine::protocol::ENGINE_VERSION.to_owned(),
            state: HudState::default(),
            inbox: Vec::new(),
            hosts: Vec::new(),
            first_launch: jarvis_engine::protocol::FirstLaunchView::default(),
            host_candidates: Vec::new(),
            ssh_aliases: Vec::new(),
            github: GithubState::Ok,
            gateway: GatewayView::default(),
            classes: ClassLabels::default(),
            flows: std::collections::BTreeMap::new(),
            my_defaults: jarvis_engine::domain::flow::my_defaults_view(
                &std::collections::BTreeMap::new(),
            ),
            repos: Vec::new(),
            strips: std::collections::BTreeMap::new(),
            item_views: std::collections::BTreeMap::new(),
            batch_views: std::collections::BTreeMap::new(),
            reports: std::collections::BTreeMap::new(),
            holds: Vec::new(),
            call_holds: Vec::new(),
            resources: Vec::new(),
        }))
    }
}
