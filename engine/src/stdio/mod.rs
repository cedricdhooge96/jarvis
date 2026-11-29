//! The stdio server: three tasks between the shell's pipes and the [`Store`].
//!
//! - The [reader](reader) cuts stdin into lines of at most 32 MiB and parses each into an
//!   [`Inbound`]; it feeds the actor through a bounded queue, and says when stdin ended.
//! - The engine's own sources feed the same queue, as [`Inbound::Engine`]: the hosts'
//!   events, on Windows the WSL distros found at start, each Run's results and each
//!   `host.test`'s steps. One queue
//!   means one order: the actor applies every change, a request's, a fact's or a result's,
//!   one at a time.
//! - The [actor](actor) owns the store and the [`Hosts`], and is the store's one writer. It
//!   runs on a blocking thread, because a commit is synchronous file I/O. It publishes each
//!   new snapshot on a `watch` and then sends the reply (and any `notify`) on a queue.
//! - The [writer](writer) writes frames to stdout. The `watch` keeps only the newest
//!   snapshot, so a slow reader skips stale ones; before every reply it writes that newest
//!   snapshot when it has not been written yet, so a reply always follows the snapshot of its
//!   commit or a newer one.
//! - The gateway (Remote Part B, Task 4) reaches the actor through a [`GatewayPort`] on the same
//!   queue, and reads the settings (each change numbered, [`GatewayStart`]) and the paired
//!   devices from two `watch`es the actor republishes on each commit that changes them. Each of
//!   its sockets is a [`Connection`]: the writer routes a reply under a `web<conn>-` id to it
//!   (Ruling RB-5), and the socket writes the snapshots and its replies with the same
//!   [`Writer`] logic stdout has. [`run_with_gateway`] hands it all out.

mod actor;
mod reader;
mod tool_runs;
mod writer;

pub use writer::{Connection, Connections};
pub(crate) use writer::{FrameSink, Writer};

use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinError;

use tokio::sync::oneshot;

use crate::domain::{
    BatchId, DeviceAuth, DeviceId, DeviceName, GatewaySettings, GatewayStatus, GithubState,
    HostName, InboxDoc, PairRefusal, RepoName, TestStep, Token, Work, WorkResult,
};
use crate::host::{HostCandidate, HostEvent, Hosts, wsl};
use crate::protocol::gate::{Refusal, Source, admit};
use crate::protocol::{GatewayReqId, ProtocolError, Request, SnapshotFrame};
use crate::serve::ServeError;
use crate::store::Store;
use crate::work::Runner;

/// How many requests may wait for the actor before the reader stops reading stdin.
const REQUEST_QUEUE: usize = 64;
/// How many replies and notifies may wait for the writer before the actor waits.
const EVENT_QUEUE: usize = 64;

/// What the engine was started with that changes how it answers.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Whether `dev.apply` is accepted.
    pub dev: bool,
    /// The protocol `hello` must name.
    pub protocol: u32,
    /// `--write-guard`: the rules hold each Worker step as its "would …" line past the gate
    /// (U18), and the actor refuses the Worker's work the guard holds
    /// (`Work::held_by_the_guard`, Ruling 3B-P7).
    pub write_guard: bool,
}

/// What the actor takes from its queue: a line of stdin, read, or a fact of the engine's.
#[derive(Debug)]
enum Inbound {
    /// A request to answer; boxed, as an `inbox.add` is many times the size of an error.
    Request(Box<Request>),
    /// A remote client's request, admitted, stamped and renamed by the [`GatewayPort`], from
    /// device `device`: refused when the device is no longer stored, as a revoke may have
    /// committed while it waited on this queue.
    Remote {
        device: DeviceId,
        request: Box<Request>,
    },
    /// A line that is not a request; it is answered with this error, under `req` when the
    /// line named one.
    Unreadable {
        req: Option<String>,
        error: ProtocolError,
    },
    /// A fact from the engine's own sources.
    Engine(EngineMessage),
    /// What the gateway asks or tells, besides a client's requests.
    Gateway(GatewayMessage),
    /// Stdin ended or failed; the reader says which.
    InputEnded,
}

/// What the engine learned by itself. A live fact (a host's, GitHub's, the WSL distros)
/// raises `rev` and publishes a snapshot, but writes nothing: it is live, not stored. A Run's
/// result is a commit, decided against the live store when it arrives.
#[derive(Debug)]
enum EngineMessage {
    /// A host's state, tools, logins or clones changed; boxed, as a probe is many times the size
    /// of a fact.
    HostChanged(Box<HostEvent>),
    /// Whether the GitHub calls go through changed.
    GithubChanged(GithubState),
    /// The WSL distros to offer as hosts were listed.
    CandidatesFound(Vec<HostCandidate>),
    /// What a Run's I/O came to; boxed, as a board read is many times the size of a fact.
    WorkResult(Box<WorkResult>),
    /// The hosts Run `run` waits for now (`Live::awaited`): a live fact, sent whenever the
    /// set changes. A stale Run's set is dropped.
    HostsAwaited {
        /// The batch that waits.
        batch: BatchId,
        /// The hosts it waits for.
        hosts: BTreeSet<HostName>,
    },
    /// What Run `run` read of the dev servers before it settled (Task 15): the Worker ports
    /// that listen, and the repositories whose dev server listens. Engine memory only: it
    /// writes nothing and publishes nothing; a stale Run's read is dropped.
    PortsRead {
        /// The batch that read.
        batch: BatchId,
        /// The Worker ports that listen.
        listening: BTreeSet<u16>,
        /// The repositories whose dev server listens.
        up: Vec<RepoName>,
    },
    /// Clones and trust writes at connect a commit handed out (user-flow P5, D11, D12): the
    /// actor runs them itself (`Batches::route` hands them here, so no task drops them).
    ConnectWork(Vec<Work>),
    /// A repository's push right read at its connect (user-flow P5, D13): kept on its entry,
    /// one commit.
    AccessRead {
        /// The repository.
        repo: RepoName,
        /// The right, or why it was not read.
        read: Result<crate::domain::repo_setup::RepoAccess, crate::github::ReadError>,
    },
    /// A clone Jarvis made ended (user-flow P5, D11): the new folder, or why it was not made.
    /// A live fact: the repository's `clones` on the machine, then a scan of it.
    Cloned {
        /// The repository.
        repo: RepoName,
        /// The machine.
        host: HostName,
        /// The new clone's folder, or why not.
        outcome: Result<std::path::PathBuf, String>,
    },
    /// What a `host.test` came to, which answers request `req`: no state, no `rev`, no snapshot.
    HostTested {
        /// The request it answers.
        req: String,
        /// The steps, in order.
        steps: Vec<TestStep>,
    },
    /// What an `issues.list` or a `source.preview` read (D13), which answers request `req`: no
    /// state, no `rev`, no snapshot.
    Looked {
        /// The request it answers.
        req: String,
        /// What it read.
        looked: crate::work::Looked,
    },
    /// Where an install from Jarvis is (user-flow P5, D6): the action as its task last saw it,
    /// a live fact. One of run `no` alone counts: a cancelled run's late word is dropped.
    ToolActed {
        /// The machine.
        host: HostName,
        /// The run it is of.
        no: u64,
        /// The action.
        action: crate::domain::tools::ToolAction,
    },
    /// The workspace's executor ended while the engine serves (final review M3): a panic, or its
    /// loop's end, and why. The engine stops with an error (exit 1, which the shell restarts):
    /// with no executor no Item's work would run while the HUD looked alive.
    ExecutorEnded(String),
}

/// Text a browser presented as a secret, a token or a pairing code, before it is checked. Its
/// `Debug` prints no text, as the domain's `Token` and `PairingCode` do, so a derived `Debug` of
/// whatever carries it logs no secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// The text as presented.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text, for the one check that reads it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// What the gateway asks or tells the actor, besides a client's requests ([`GatewayPort`]).
#[derive(Debug)]
pub(crate) enum GatewayMessage {
    /// A device typed `code` on its pair screen; the answer goes to `answer`.
    Pair {
        code: Secret,
        answer: oneshot::Sender<PairAnswer>,
    },
    /// Device `0` connected or sent a request.
    Seen(DeviceId),
    /// Device `0` paired, but its socket never got its token: it is forgotten (RB-26).
    Revoke(DeviceId),
    /// The gateway's try for start `start_no` came to `status`.
    Changed {
        start_no: u64,
        status: GatewayStatus,
    },
    /// Under start `start_no`, `devices` hold a socket on the gateway now.
    Connected {
        start_no: u64,
        devices: BTreeSet<DeviceId>,
    },
}

/// The answer to a pairing code: the new device's token, id and name, or why not. No answer
/// (the sender dropped) means the engine could not draw the token or commit the device.
pub type PairAnswer = Result<(Token, DeviceId, DeviceName), PairRefusal>;

/// Where the gateway sends what its clients ask: the actor's own queue, so a remote client's
/// request is ordered with every other request and fact, as a Run's result is.
#[derive(Debug, Clone)]
pub struct GatewayPort(mpsc::Sender<Inbound>);

impl GatewayPort {
    /// A port to no actor, for the gateway's own tests: a task takes and drops all it is sent.
    #[cfg(test)]
    pub(crate) fn detached() -> Self {
        let (sender, mut taken) = mpsc::channel(REQUEST_QUEUE);
        tokio::spawn(async move { while taken.recv().await.is_some() {} });
        Self(sender)
    }

    /// A port to no actor whose every gateway message, besides a client's requests, comes out
    /// of the receiver, for the gateway's own tests.
    #[cfg(test)]
    pub(crate) fn recording() -> (Self, mpsc::UnboundedReceiver<GatewayMessage>) {
        let (sender, mut taken) = mpsc::channel(REQUEST_QUEUE);
        let (told, heard) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(message) = taken.recv().await {
                if let Inbound::Gateway(message) = message {
                    let _ = told.send(message);
                }
            }
        });
        (Self(sender), heard)
    }

    /// Queues what connection `conn`, of device `device` called `name`, sent, as the gateway
    /// must have it (Ruling RB-16): admitted for [`Source::Remote`] first, then an approval,
    /// a plan answer or a `flows` doc (History's "by", P4 Task 11) stamped with the device's name (`via`), and its id renamed `web<conn>-<req>`, under
    /// which the writer routes the reply back to the connection. This is the one way a remote
    /// request reaches the actor, so no gateway path can skip the gate. The actor refuses it
    /// when the device is no longer stored by the time it takes it.
    ///
    /// # Errors
    /// The gate's [`Refusal`]; nothing is queued. `Ok(false)` once the actor is gone.
    pub async fn request(
        &self,
        conn: u64,
        device: &DeviceId,
        name: &DeviceName,
        mut request: Request,
    ) -> Result<bool, Refusal> {
        admit(&request, Source::Remote)?;
        if let Request::InboxAdd {
            doc:
                InboxDoc::Approval { via, .. }
                | InboxDoc::PlanAnswer { via, .. }
                | InboxDoc::Flows { via, .. }
                | InboxDoc::RepoSetup { via, .. },
            ..
        } = &mut request
        {
            *via = Some(name.clone());
        }
        let renamed = GatewayReqId {
            conn,
            req: request.req(),
        }
        .to_string();
        request.rename(renamed);
        let message = Inbound::Remote {
            device: device.clone(),
            request: Box::new(request),
        };
        Ok(self.0.send(message).await.is_ok())
    }

    /// Hands the actor a code a device typed; its answer comes on `answer`. `false` once the
    /// actor is gone.
    pub async fn pair(&self, code: Secret, answer: oneshot::Sender<PairAnswer>) -> bool {
        let message = Inbound::Gateway(GatewayMessage::Pair { code, answer });
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor device `id` was seen: its `lastSeenAt` is committed when the stored one
    /// is over a minute old. `false` once the actor is gone.
    pub async fn seen(&self, id: DeviceId) -> bool {
        self.0
            .send(Inbound::Gateway(GatewayMessage::Seen(id)))
            .await
            .is_ok()
    }

    /// Has the actor forget device `id`, whose `paired` message its socket never got: no
    /// device stays stored with a token nobody holds (RB-26). `false` once the actor is gone.
    pub async fn revoke(&self, id: DeviceId) -> bool {
        self.0
            .send(Inbound::Gateway(GatewayMessage::Revoke(id)))
            .await
            .is_ok()
    }

    /// Tells the actor what the gateway's try for start `start_no` ([`GatewayStart`]) came
    /// to; a report of a start older than the settings the actor holds is dropped. `false`
    /// once the actor is gone.
    pub async fn changed(&self, start_no: u64, status: GatewayStatus) -> bool {
        let message = Inbound::Gateway(GatewayMessage::Changed { start_no, status });
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor which devices hold a socket on the listener of start `start_no` now
    /// (spec S6), a live fact as the listener's report is: kept, never stored, and dropped when
    /// it is of an older start or the gateway is off. `false` once the actor is gone.
    pub async fn connected(&self, start_no: u64, devices: BTreeSet<DeviceId>) -> bool {
        let message = Inbound::Gateway(GatewayMessage::Connected { start_no, devices });
        self.0.send(message).await.is_ok()
    }
}

/// The gateway's settings as the actor hands them out: each change of the stored settings is
/// a new start, numbered by the actor, so a report of a listener of older settings, however
/// late it comes, is told from the new one's (`GatewayLive`), and settings that went A, B and
/// back to A still make a new start the gateway reports again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatewayStart {
    /// The start's number, one more for each change of the settings; the first is 1.
    pub start_no: u64,
    /// The settings to listen by.
    pub settings: GatewaySettings,
}

/// What the gateway stands on: its way to the actor, the settings and paired devices the
/// actor republishes on each commit that changes them, the snapshots, and the connections the
/// writer routes replies to.
#[derive(Debug)]
pub struct GatewayLink {
    /// Where its clients' requests and its own reports go.
    pub port: GatewayPort,
    /// Whether it listens, and on which port.
    pub settings: watch::Receiver<GatewayStart>,
    /// The paired devices it lets in.
    pub devices: watch::Receiver<Arc<[DeviceAuth]>>,
    /// The newest snapshot; `None` until the shell's `hello`.
    pub snapshots: watch::Receiver<Published>,
    /// Its sockets, each with the queue its replies are routed to.
    pub connections: Arc<Connections>,
}

/// Where a Run's task sends its results: the actor's own queue, so a result is ordered with
/// every request and fact.
#[derive(Debug, Clone)]
pub struct BatchResults(mpsc::Sender<Inbound>);

impl BatchResults {
    /// Tells the actor the executor ended, and why; `false` once the actor is gone.
    pub(crate) async fn executor_ended(&self, why: String) -> bool {
        let message = Inbound::Engine(EngineMessage::ExecutorEnded(why));
        self.0.send(message).await.is_ok()
    }

    /// Queues `result` for the actor; `false` once the actor is gone.
    pub async fn send(&self, result: WorkResult) -> bool {
        let message = Inbound::Engine(EngineMessage::WorkResult(Box::new(result)));
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor the hosts Run `run` waits for now; `false` once the actor is gone.
    pub(crate) async fn await_hosts(&self, batch: BatchId, hosts: BTreeSet<HostName>) -> bool {
        let message = Inbound::Engine(EngineMessage::HostsAwaited { batch, hosts });
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor what Run `run` read of the dev servers; `false` once the actor is
    /// gone.
    pub(crate) async fn ports_read(
        &self,
        batch: BatchId,
        listening: BTreeSet<u16>,
        up: Vec<RepoName>,
    ) -> bool {
        let message = Inbound::Engine(EngineMessage::PortsRead {
            batch,
            listening,
            up,
        });
        self.0.send(message).await.is_ok()
    }
}

/// The newest snapshot the actor published; `None` until the first `hello`.
pub type Published = Option<Arc<SnapshotFrame>>;

/// The engine's own sources: the hosts the actor runs, the channel their events come on, the
/// GitHub client's state, and what does each Run's I/O.
pub struct Sources {
    /// The hosts, started from the store's list.
    pub hosts: Hosts,
    /// Their events.
    pub host_events: mpsc::Receiver<HostEvent>,
    /// Whether the GitHub calls go through.
    pub github: watch::Receiver<GithubState>,
    /// What each Run is handed to: `serve`'s [`BoardRunner`](crate::work::BoardRunner).
    pub runner: Arc<dyn Runner>,
}

/// Serves `store` over `input` and `output` until `input` ends (`Ok`) or the engine must
/// stop (a protocol mismatch, an I/O error), with no gateway.
///
/// # Errors
/// [`ServeError::ProtocolMismatch`] after a `hello` of another protocol, once its reply is
/// written; [`ServeError::Io`] when stdin or stdout fail.
pub async fn run<R, W>(
    store: Store,
    sources: Sources,
    config: Config,
    input: R,
    output: W,
) -> Result<(), ServeError>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    run_with_gateway(store, sources, config, input, output, drop).await
}

/// [`run`], handing `gateway` its [`GatewayLink`] before the actor starts.
///
/// # Errors
/// As [`run`].
pub async fn run_with_gateway<R, W>(
    store: Store,
    sources: Sources,
    config: Config,
    input: R,
    output: W,
    gateway: impl FnOnce(GatewayLink),
) -> Result<(), ServeError>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (request_tx, request_rx) = mpsc::channel(REQUEST_QUEUE);
    let (settings_tx, settings) = watch::channel(GatewayStart {
        start_no: 1,
        settings: store.gateway().settings,
    });
    let (devices_tx, devices) = watch::channel(Arc::from(store.gateway().auths()));
    let (snapshot_tx, snapshot_rx) = watch::channel::<Published>(None);
    let connections = Arc::new(Connections::default());
    gateway(GatewayLink {
        port: GatewayPort(request_tx.clone()),
        settings,
        devices,
        snapshots: snapshot_rx.clone(),
        connections: Arc::clone(&connections),
    });
    let (event_tx, event_rx) = mpsc::channel(EVENT_QUEUE);

    // Stdin's end is a message: the engine's own sources hold senders too, so the queue
    // never closes by itself.
    tokio::spawn(forward_host_events(sources.host_events, request_tx.clone()));
    tokio::spawn(forward_github(sources.github, request_tx.clone()));
    if cfg!(windows) {
        let program = sources.hosts.wsl_program().to_path_buf();
        tokio::spawn(find_candidates(request_tx.clone(), program));
    }
    // The actor holds its own queue weakly: it closes once every source is gone.
    let batches_queue = request_tx.downgrade();
    let reader = tokio::spawn(async move {
        let read = reader::run(input, request_tx.clone()).await;
        let _ = request_tx.send(Inbound::InputEnded).await;
        read
    });
    let writer = tokio::spawn(writer::run(output, snapshot_rx, event_rx, connections));
    let actor = actor::Actor::new(
        store,
        sources.hosts,
        actor::Batches::new(sources.runner, batches_queue, config.write_guard),
        config,
        actor::Outputs {
            snapshots: snapshot_tx,
            events: event_tx,
            settings: settings_tx,
            devices: devices_tx,
        },
    );
    let actor = tokio::task::spawn_blocking(move || actor.run(request_rx));

    let ended = actor.await;
    // The actor has dropped its senders, so the writer drains what is queued and stops.
    let written = writer.await;
    // A failed stdout explains whatever the actor saw after it, so it comes first.
    written.map_err(join_error)??;
    match ended.map_err(join_error)? {
        // Stdin ended, or failed.
        actor::Ended::InputClosed => reader.await.map_err(join_error)??,
        // The actor stopped first; the reader may still wait on stdin, and nothing needs it.
        actor::Ended::Stopped(error) => {
            reader.abort();
            return Err(error);
        }
    }
    Ok(())
}

/// Hands each host event to the actor until either side is gone.
async fn forward_host_events(mut events: mpsc::Receiver<HostEvent>, actor: mpsc::Sender<Inbound>) {
    while let Some(event) = events.recv().await {
        let message = Inbound::Engine(EngineMessage::HostChanged(Box::new(event)));
        if actor.send(message).await.is_err() {
            return;
        }
    }
}

/// Hands each new GitHub state to the actor until either side is gone. The client's `watch`
/// changes only on a real change, so the same state twice is one message. A client that
/// starts in another state than the actor's `ok` (it cannot start) sends that one first.
async fn forward_github(mut github: watch::Receiver<GithubState>, actor: mpsc::Sender<Inbound>) {
    let first = github.borrow_and_update().clone();
    if first != GithubState::default() {
        let message = Inbound::Engine(EngineMessage::GithubChanged(first));
        if actor.send(message).await.is_err() {
            return;
        }
    }
    while github.changed().await.is_ok() {
        let state = github.borrow_and_update().clone();
        let message = Inbound::Engine(EngineMessage::GithubChanged(state));
        if actor.send(message).await.is_err() {
            return;
        }
    }
}

/// Lists the WSL distros to offer as hosts, once, and hands them to the actor.
async fn find_candidates(actor: mpsc::Sender<Inbound>, program: std::path::PathBuf) {
    let candidates = wsl::candidates(&program).await;
    let _ = actor
        .send(Inbound::Engine(EngineMessage::CandidatesFound(candidates)))
        .await;
}

fn join_error(error: JoinError) -> ServeError {
    ServeError::Io(io::Error::other(error))
}

#[cfg(test)]
mod gateway_tests {
    //! The gateway's seam into the actor (Task 3): `gateway.*` requests on stdin, and the
    //! [`GatewayPort`] with the two `watch`es, through `run_with_gateway` over in-memory pipes.

    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use serde_json::{Value, json};
    use tempfile::TempDir;
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, Lines};
    use tokio::io::{ReadHalf, WriteHalf};
    use tokio::sync::{mpsc, oneshot, watch};

    use super::{Config, GatewayLink, PairAnswer, Secret, Sources, run_with_gateway};
    use crate::domain::{DeviceId, GatewayStatus, GithubState, PairRefusal, Timestamp, TokenHash};
    use crate::host::Hosts;
    use crate::protocol::gate::Refusal;
    use crate::protocol::{ErrorCode, Event, PROTOCOL_VERSION, Request};
    use crate::store::{Clock, Store};
    use crate::work::{BatchResults, BatchStart, BatchTask, Runner, WorkCommand};

    const NOW: &str = "2026-11-09T12:00:00.000Z";

    /// A clock the test moves.
    struct Moving(Mutex<Timestamp>);

    impl Clock for Moving {
        fn now(&self) -> Timestamp {
            self.0.lock().unwrap().clone()
        }
    }

    /// No Run starts in these tests.
    struct NoRuns;

    impl Runner for NoRuns {
        fn start(
            &self,
            _start: BatchStart,
            _results: BatchResults,
            _commands: mpsc::UnboundedReceiver<WorkCommand>,
        ) -> BatchTask {
            Box::pin(std::future::pending())
        }

        fn executor(
            &self,
            _start: crate::work::ExecutorStart,
            _results: BatchResults,
            _commands: mpsc::UnboundedReceiver<WorkCommand>,
        ) -> BatchTask {
            Box::pin(std::future::pending())
        }
    }

    /// Readers that wait forever and an executor that panics at once (final review M3).
    struct PanickingExecutor;

    impl Runner for PanickingExecutor {
        fn start(
            &self,
            _start: BatchStart,
            _results: BatchResults,
            _commands: mpsc::UnboundedReceiver<WorkCommand>,
        ) -> BatchTask {
            Box::pin(std::future::pending())
        }

        fn executor(
            &self,
            _start: crate::work::ExecutorStart,
            _results: BatchResults,
            _commands: mpsc::UnboundedReceiver<WorkCommand>,
        ) -> BatchTask {
            Box::pin(async { panic!("the executor's loop broke") })
        }
    }

    /// Final review M3: the executor's end is watched. Its panic ends the engine with an error
    /// that names it (exit 1, which the shell restarts), not a live-looking engine whose Item
    /// work goes into a closed channel.
    #[tokio::test]
    async fn a_panic_of_the_executor_ends_the_engine_loudly() {
        let mut engine = Engine::start_with(Arc::new(PanickingExecutor)).await;
        let doc = json!({"kind": "newBatch", "source": {"type": "list", "refs": ["acme/demo#1"]},
            "name": null, "agentsAtOnce": 2, "newItems": "start",
            "at": NOW, "doneAt": null, "note": null});
        engine
            .input
            .write_all(
                format!(
                    "{}\n",
                    json!({"type": "inbox.add", "req": "b", "id": "1793353500000-start-b1",
                        "doc": doc})
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let served = engine.served.take().unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .expect("the engine ends within 5 s")
            .unwrap();
        let error = ended.expect_err("an error, not a clean end").to_string();
        assert!(error.contains("executor"), "{error}");
        assert!(error.contains("the executor's loop broke"), "{error}");
    }

    struct Engine {
        dir: TempDir,
        clock: Arc<Moving>,
        input: WriteHalf<DuplexStream>,
        lines: Lines<BufReader<ReadHalf<DuplexStream>>>,
        link: GatewayLink,
        snapshot: Value,
        reqs: u32,
        _github: watch::Sender<GithubState>,
        /// The served engine, until a test awaits its end.
        served: Option<tokio::task::JoinHandle<Result<(), crate::serve::ServeError>>>,
    }

    impl Engine {
        async fn start() -> Self {
            Self::start_with(Arc::new(NoRuns)).await
        }

        /// [`Engine::start`] with the tasks of `runner`.
        async fn start_with(runner: Arc<dyn Runner>) -> Self {
            let dir = TempDir::new().unwrap();
            let clock = Arc::new(Moving(Mutex::new(Timestamp::new(NOW).unwrap())));
            let store = Store::open(dir.path(), Arc::clone(&clock) as Arc<dyn Clock>).unwrap();
            let (host_tx, host_events) = mpsc::channel(8);
            let (github_tx, github) = watch::channel(GithubState::Ok);
            let sources = Sources {
                hosts: Hosts::new(Vec::new(), host_tx),
                host_events,
                github,
                runner,
            };
            let config = Config {
                dev: false,
                protocol: PROTOCOL_VERSION,
                write_guard: false,
            };
            let (shell, engine) = tokio::io::duplex(1 << 20);
            let (engine_in, engine_out) = tokio::io::split(engine);
            let (shell_read, input) = tokio::io::split(shell);
            let (handed, link) = oneshot::channel();
            let served = tokio::spawn(run_with_gateway(
                store,
                sources,
                config,
                engine_in,
                engine_out,
                move |link| {
                    let _ = handed.send(link);
                },
            ));
            let mut engine = Self {
                dir,
                clock,
                input,
                lines: BufReader::new(shell_read).lines(),
                link: link.await.unwrap(),
                snapshot: Value::Null,
                reqs: 0,
                _github: github_tx,
                served: Some(served),
            };
            let hello = engine
                .call(json!({"type": "hello", "protocol": PROTOCOL_VERSION}))
                .await;
            assert_eq!(hello["ok"], true, "{hello}");
            engine
        }

        /// The next stdout frame, keeping the newest snapshot.
        async fn next(&mut self) -> Value {
            let line = tokio::time::timeout(Duration::from_secs(5), self.lines.next_line())
                .await
                .expect("a frame within 5 s")
                .unwrap()
                .expect("the engine is still serving");
            let frame: Value = serde_json::from_str(&line).unwrap();
            if frame["type"] == "snapshot" {
                self.snapshot = frame.clone();
            }
            frame
        }

        /// Reads up to the reply to `req`.
        async fn reply_to(&mut self, req: &str) -> Value {
            loop {
                let frame = self.next().await;
                if frame["type"] == "reply" && frame["req"] == req {
                    return frame;
                }
            }
        }

        async fn call(&mut self, mut frame: Value) -> Value {
            self.reqs += 1;
            let req = format!("r{}", self.reqs);
            frame["req"] = json!(req);
            self.input
                .write_all(format!("{frame}\n").as_bytes())
                .await
                .unwrap();
            self.reply_to(&req).await
        }

        /// `gateway.pair`'s code for a device to be called `name`.
        async fn code_for(&mut self, name: &str) -> String {
            let reply = self
                .call(json!({"type": "gateway.pair", "name": name}))
                .await;
            assert_eq!(reply["ok"], true, "{reply}");
            reply["result"]["code"].as_str().unwrap().to_owned()
        }

        async fn try_code(&self, code: &str) -> PairAnswer {
            let (answer, answered) = oneshot::channel();
            assert!(self.link.port.pair(Secret::new(code), answer).await);
            answered.await.expect("an answer")
        }

        /// Waits until a snapshot passes `check`.
        async fn snapshot_where(&mut self, check: impl Fn(&Value) -> bool) -> Value {
            while !check(&self.snapshot) {
                self.next().await;
            }
            self.snapshot.clone()
        }

        fn store_text(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("store.json")).unwrap_or_default()
        }

        fn set_now(&self, now: &str) {
            *self.clock.0.lock().unwrap() = Timestamp::new(now).unwrap();
        }

        /// The start the gateway's settings are at now.
        fn start_no(&self) -> u64 {
            self.link.settings.borrow().start_no
        }

        /// Sends `request` as connection `conn`, of device "Pixel 9" paired now, would.
        async fn remote(&mut self, conn: u64, request: Value) -> Result<bool, Refusal> {
            let request: Request = serde_json::from_value(request).unwrap();
            let code = self.code_for("Pixel 9").await;
            let (_, id, name) = self.try_code(&code).await.unwrap();
            self.link.port.request(conn, &id, &name, request).await
        }
    }

    #[tokio::test]
    async fn a_pairing_reply_is_an_8_letter_code_good_for_5_minutes() {
        let mut engine = Engine::start().await;
        let reply = engine
            .call(json!({"type": "gateway.pair", "name": "Pixel 9"}))
            .await;
        let code = reply["result"]["code"].as_str().unwrap();
        assert_eq!(code.len(), 8);
        assert_eq!(reply["result"]["expiresAt"], "2026-11-09T12:05:00.000Z");
        assert!(
            !engine.store_text().contains(code),
            "the code is never stored"
        );
    }

    #[tokio::test]
    async fn a_pairing_name_the_rule_refuses_is_invalid() {
        let mut engine = Engine::start().await;
        let reply = engine
            .call(json!({"type": "gateway.pair", "name": "a\nb"}))
            .await;
        assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    }

    /// The token comes back once; the store and the devices `watch` hold its hash only, and
    /// every client's snapshot shows the device with no hash.
    #[tokio::test]
    async fn a_good_code_pairs_a_device_whose_token_is_stored_only_hashed() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;

        let (token, id, name) = engine.try_code(&code.to_ascii_lowercase()).await.unwrap();

        assert_eq!(name.as_str(), "Pixel 9");
        assert_eq!(token.as_str().len(), 64);
        let devices = engine.link.devices.borrow().clone();
        assert_eq!(devices.len(), 1);
        assert_eq!(
            (&devices[0].id, &devices[0].hash),
            (&id, &TokenHash::of_text(token.as_str()))
        );
        let text = engine.store_text();
        assert!(!text.contains(token.as_str()));
        assert!(text.contains(token.hash().as_str()));
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"][0]["id"] == id.as_str())
            .await;
        assert_eq!(snapshot["gateway"]["devices"][0]["name"], "Pixel 9");
        assert!(!snapshot.to_string().contains(token.hash().as_str()));
        assert_eq!(
            engine.try_code(&code).await.err(),
            Some(PairRefusal::Spent),
            "single use"
        );
    }

    #[tokio::test]
    async fn a_new_pairing_replaces_the_pending_one() {
        let mut engine = Engine::start().await;
        let first = engine.code_for("Pixel 9").await;
        let second = engine.code_for("Tablet").await;

        if first != second {
            assert_eq!(
                engine.try_code(&first).await.err(),
                Some(PairRefusal::Wrong)
            );
        }
        let (_, _, name) = engine.try_code(&second).await.unwrap();
        assert_eq!(name.as_str(), "Tablet");
    }

    #[tokio::test]
    async fn a_code_with_no_pairing_pending_is_wrong() {
        let engine = Engine::start().await;
        assert_eq!(
            engine.try_code("ABCD2345").await.err(),
            Some(PairRefusal::Wrong)
        );
    }

    #[tokio::test]
    async fn five_wrong_codes_then_the_right_one_is_refused() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        for _ in 0..5 {
            assert_eq!(
                engine.try_code("--------").await.err(),
                Some(PairRefusal::Wrong)
            );
        }
        assert_eq!(
            engine.try_code(&code).await.err(),
            Some(PairRefusal::TooManyTries)
        );
    }

    #[tokio::test]
    async fn a_code_after_5_minutes_is_expired() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        engine.set_now("2026-11-09T12:05:00.000Z");
        assert_eq!(
            engine.try_code(&code).await.err(),
            Some(PairRefusal::Expired)
        );
    }

    #[tokio::test]
    async fn a_revoked_device_leaves_the_watch_and_the_store() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        let (token, id, _) = engine.try_code(&code).await.unwrap();
        assert_eq!(engine.link.devices.borrow().len(), 1);

        let reply = engine
            .call(json!({"type": "gateway.revoke", "device": id.as_str()}))
            .await;

        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(engine.link.devices.borrow().len(), 0);
        assert!(!engine.store_text().contains(token.hash().as_str()));
        assert_eq!(engine.snapshot["gateway"]["devices"], json!([]));
        let again = engine
            .call(json!({"type": "gateway.revoke", "device": id.as_str()}))
            .await;
        assert_eq!(again["error"]["code"], "not_found", "{again}");
    }

    /// RB-26: a pairing whose answer no socket takes (the listener closed while it waited)
    /// leaves no device behind with a token nobody holds.
    #[tokio::test]
    async fn a_pairing_whose_answer_nobody_takes_stores_no_device() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        let (answer, answered) = oneshot::channel();
        drop(answered);

        assert!(engine.link.port.pair(Secret::new(code), answer).await);
        let revoke = engine
            .call(json!({"type": "gateway.revoke", "device": "00000000000000a1"}))
            .await;

        assert_eq!(revoke["error"]["code"], "not_found", "{revoke}");
        assert_eq!(engine.link.devices.borrow().len(), 0);
        assert!(!engine.store_text().contains("Pixel 9"));
        assert_eq!(engine.snapshot["gateway"]["devices"], json!([]));
    }

    /// RB-26: the gateway forgets a device whose `paired` message it could not send, through
    /// the actor as any change goes.
    #[tokio::test]
    async fn a_device_the_gateway_revokes_leaves_the_watch_and_the_store() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        let (token, id, _) = engine.try_code(&code).await.unwrap();
        engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"][0]["id"] == id.as_str())
            .await;

        assert!(engine.link.port.revoke(id.clone()).await);

        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"] == json!([]))
            .await;
        assert_eq!(snapshot["gateway"]["devices"], json!([]));
        assert_eq!(engine.link.devices.borrow().len(), 0);
        assert!(!engine.store_text().contains(token.hash().as_str()));
    }

    #[tokio::test]
    async fn gateway_set_reaches_the_settings_watch_and_a_low_port_is_invalid() {
        let mut engine = Engine::start().await;
        let low = engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 80}))
            .await;
        assert_eq!(low["error"]["code"], "invalid", "{low}");
        assert!(!engine.link.settings.borrow().settings.enabled);

        let reply = engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18800}))
            .await;

        assert_eq!(reply["ok"], true, "{reply}");
        let settings = engine.link.settings.borrow().settings;
        assert_eq!((settings.enabled, settings.port()), (true, 18800));
        assert_eq!(
            (
                &engine.snapshot["gateway"]["enabled"],
                &engine.snapshot["gateway"]["port"]
            ),
            (&json!(true), &json!(18800))
        );
    }

    /// Ruling RB-4: a sight commits only when the stored `lastSeenAt` is over 60 s old.
    #[tokio::test]
    async fn a_device_seen_within_a_minute_commits_nothing() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        let (_, id, _) = engine.try_code(&code).await.unwrap();
        let paired = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"][0].is_object())
            .await;

        engine.set_now("2026-11-09T12:01:00.000Z");
        assert!(engine.link.port.seen(id.clone()).await);
        engine.set_now("2026-11-09T12:01:00.001Z");
        assert!(engine.link.port.seen(id).await);

        let seen = engine
            .snapshot_where(|snapshot| {
                snapshot["gateway"]["devices"][0]["lastSeenAt"] == "2026-11-09T12:01:00.001Z"
            })
            .await;
        assert_eq!(
            seen["rev"].as_u64(),
            paired["rev"].as_u64().map(|rev| rev + 1),
            "the sight within a minute committed nothing"
        );
    }

    /// A report queued behind turning the gateway off does not show an off gateway listening.
    #[tokio::test]
    async fn a_report_while_the_gateway_is_off_is_dropped() {
        let mut engine = Engine::start().await;
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        engine
            .call(json!({"type": "gateway.set", "enabled": false, "port": 18765}))
            .await;

        assert!(engine.link.port.changed(1, GatewayStatus::Listening).await);
        let flushed = engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;

        assert_eq!(flushed["error"]["code"], "not_found");
        assert_eq!(
            (
                &engine.snapshot["gateway"]["listening"],
                &engine.snapshot["gateway"]["error"]
            ),
            (&json!(false), &Value::Null)
        );
    }

    #[tokio::test]
    async fn the_listeners_report_shows_and_an_older_starts_is_dropped() {
        let mut engine = Engine::start().await;
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        assert!(
            engine
                .link
                .port
                .changed(2, GatewayStatus::Failed("port 18765 is taken".to_owned()))
                .await
        );
        assert!(engine.link.port.changed(1, GatewayStatus::Listening).await);
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["error"].is_string())
            .await;
        assert_eq!(snapshot["gateway"]["error"], "port 18765 is taken");
        // The older start's report changed nothing: the next frame is this call's reply.
        let reply = engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;
        assert_eq!(reply["error"]["code"], "not_found");
        assert_eq!(engine.snapshot["gateway"]["listening"], false);
    }

    /// RB-26: a bind tried again reports a second time under the same start; the error it
    /// showed gives way to listening.
    #[tokio::test]
    async fn a_start_that_failed_then_binds_shows_listening() {
        let mut engine = Engine::start().await;
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        let failed = GatewayStatus::Failed("port 18765 is taken".to_owned());
        assert!(engine.link.port.changed(2, failed).await);
        engine
            .snapshot_where(|snapshot| snapshot["gateway"]["error"].is_string())
            .await;

        assert!(engine.link.port.changed(2, GatewayStatus::Listening).await);

        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true)
            .await;
        assert_eq!(snapshot["gateway"]["error"], Value::Null);
    }

    /// New settings end what the old listener showed until the new one's first report.
    #[tokio::test]
    async fn new_settings_show_not_listening_until_the_next_report() {
        let mut engine = Engine::start().await;
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        let start_no = engine.start_no();
        assert!(
            engine
                .link
                .port
                .changed(start_no, GatewayStatus::Listening)
                .await
        );
        engine
            .snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true)
            .await;

        let same = engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        assert_eq!(same["ok"], true);
        assert_eq!(
            engine.snapshot["gateway"]["listening"], true,
            "the same settings"
        );
        engine
            .call(json!({"type": "gateway.set", "enabled": false, "port": 18765}))
            .await;

        assert_eq!(engine.snapshot["gateway"]["listening"], false);
    }

    /// Spec S6: the gateway's report of the devices holding a socket shows as each one's
    /// `connected`, a live fact: it raises `rev` and writes nothing. An older start's report, and
    /// one queued behind turning the gateway off, are dropped; off ends what it showed.
    #[tokio::test]
    async fn a_connected_report_shows_and_an_older_starts_or_an_off_gateways_is_dropped() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        let (_, id, _) = engine.try_code(&code).await.unwrap();
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        let start_no = engine.start_no();
        let stored = engine.store_text();

        assert!(
            engine
                .link
                .port
                .connected(start_no, BTreeSet::from([id.clone()]))
                .await
        );

        engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"][0]["connected"] == true)
            .await;
        assert_eq!(engine.store_text(), stored, "nothing stored");
        assert!(
            engine
                .link
                .port
                .connected(start_no - 1, BTreeSet::new())
                .await
        );
        engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;
        assert_eq!(
            engine.snapshot["gateway"]["devices"][0]["connected"], true,
            "an older start's report"
        );

        engine
            .call(json!({"type": "gateway.set", "enabled": false, "port": 18765}))
            .await;
        assert_eq!(engine.snapshot["gateway"]["devices"][0]["connected"], false);
        let off = engine.start_no();
        assert!(engine.link.port.connected(off, BTreeSet::from([id])).await);
        engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;
        assert_eq!(
            engine.snapshot["gateway"]["devices"][0]["connected"], false,
            "a report while off"
        );
    }

    /// Ruling RB-16: the port renames the id `web<conn>-<req>`, and the writer routes the
    /// reply to that connection as `<req>`, not to stdout.
    #[tokio::test]
    async fn a_remote_request_is_answered_on_its_connection_under_its_own_id() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let request =
            json!({"type": "inbox.withdraw", "req": "withdraw-a", "id": "1793353560000-doc-ab12"});

        let sent = engine.remote(connection.number(), request).await;

        assert_eq!(sent, Ok(true));
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert_eq!(reply.req.as_deref(), Some("withdraw-a"));
        let next = engine
            .call(json!({"type": "gateway.set", "enabled": false, "port": 18765}))
            .await;
        assert_eq!(
            next["ok"], true,
            "stdout had nothing of the remote reply before it"
        );
    }

    /// A remote request queued before its device's revoke committed is refused when the actor
    /// takes it: an Allow sent just before a revoke never lands marked with the revoked device.
    #[tokio::test]
    async fn a_request_of_a_device_revoked_meanwhile_is_refused_and_writes_nothing() {
        let mut engine = Engine::start().await;
        let code = engine.code_for("Pixel 9").await;
        let (_, id, name) = engine.try_code(&code).await.unwrap();
        let mut connection = engine.link.connections.open();
        let revoked = engine
            .call(json!({"type": "gateway.revoke", "device": id.as_str()}))
            .await;
        assert_eq!(revoked["ok"], true, "{revoked}");

        let request: Request = serde_json::from_value(approval(None)).unwrap();
        let sent = engine
            .link
            .port
            .request(connection.number(), &id, &name, request)
            .await;

        assert_eq!(
            sent,
            Ok(true),
            "the gate passes it: the device is the actor's to check"
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        let error = reply.error.unwrap();
        assert_eq!(
            (error.code, error.message.as_str()),
            (ErrorCode::Invalid, "this device is no longer paired")
        );
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        assert!(
            store["inbox"]["1793353560000-doc-ab12"].is_null(),
            "no doc written"
        );
    }

    /// Task 4b's ruling (Review Focus 6), kept in user-flow P4: what a rating may reach is
    /// step 2's now; a paired tab may lower the rater's class there, and a `flows` doc that
    /// raises its access or its trust tick is refused by the actor and never stored (D17).
    #[tokio::test]
    async fn a_remote_flows_doc_lowers_the_rater_and_never_raises_its_access() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let doc = |id: &str, model: &str, access: &str, trusted: bool| {
            json!({"type": "inbox.add", "req": "set-1", "id": id,
                "doc": {"kind": "flows", "repo": "acme/demo", "layer": {"shared": {"options":
                    {"kind": "rate", "model": {"class": model, "effort": "high"},
                        "access": access, "trusted": trusted}}},
                    "at": "2026-11-09T12:00:00Z", "doneAt": null, "note": null}})
        };

        let raised = engine
            .remote(
                connection.number(),
                doc("1793353560000-flows-c", "c2", "full", true),
            )
            .await;
        assert_eq!(raised, Ok(true), "the gate passes it: the actor judges it");
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        let error = reply.error.unwrap();
        assert_eq!(
            (error.code, error.message.as_str()),
            (
                ErrorCode::Invalid,
                crate::domain::repo_setup::COMMANDS_AT_THE_DESKTOP
            )
        );
        let lowered = engine
            .remote(
                connection.number(),
                doc("1793353560000-flows-b", "c1", "facts", false),
            )
            .await;
        assert_eq!(lowered, Ok(true));
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.error.is_none(), "{reply:?}");
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        assert!(store["inbox"]["1793353560000-flows-c"].is_null());
        assert_eq!(
            store["inbox"]["1793353560000-flows-b"]["layer"]["shared"]["options"]["model"]["class"],
            "c1"
        );
    }

    /// The port runs the gate itself: what a remote client may not send never reaches the actor.
    #[tokio::test]
    async fn the_port_refuses_what_a_remote_client_may_not_send() {
        let mut engine = Engine::start().await;
        for refused in [
            json!({"type": "hosts.set", "req": "r1", "hosts": []}),
            json!({"type": "gateway.set", "req": "r1", "enabled": true, "port": 18765}),
            json!({"type": "hello", "req": "r1", "protocol": PROTOCOL_VERSION}),
            json!({"type": "inbox.withdraw", "req": "web3-r1", "id": "1793353560000-doc-ab12"}),
        ] {
            let refusal = engine.remote(1, refused.clone()).await.unwrap_err();
            assert_eq!(refusal.code, ErrorCode::Invalid, "{refused}");
        }
    }

    async fn within_5_s<T>(future: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(5), future)
            .await
            .expect("within 5 s")
    }

    fn approval(via: Option<&str>) -> Value {
        let mut doc: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-approval.json"
        ))
        .unwrap();
        if let Some(via) = via {
            doc["via"] = json!(via);
        }
        json!({"type": "inbox.add", "req": "allow-1", "id": "1793353560000-doc-ab12", "doc": doc})
    }

    /// The port stamps an approval with the device; a client's own `via` is refused.
    #[tokio::test]
    async fn the_port_stamps_an_approval_with_the_device_and_refuses_a_clients_own() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        assert_eq!(
            engine
                .remote(connection.number(), approval(Some("Desk")))
                .await
                .map_err(|refusal| refusal.code),
            Err(ErrorCode::Invalid)
        );

        assert_eq!(
            engine.remote(connection.number(), approval(None)).await,
            Ok(true)
        );

        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.ok, "{reply:?}");
        // Superseded (no such Question), so out of the snapshot's slice: the store holds it.
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        let doc = &store["inbox"]["1793353560000-doc-ab12"];
        assert_eq!(
            (&doc["kind"], &doc["via"]),
            (&json!("approval"), &json!("Pixel 9")),
            "{doc}"
        );
    }

    /// P5-C13: the port stamps a remote `repoSetup` doc with the device (a client's own `via`
    /// is refused), and a connect it makes is no trust consent: the repository is not
    /// `bySetupDoc`, so its card says the sentence and its first start writes the entry.
    #[tokio::test]
    async fn a_remote_connect_is_stamped_and_is_no_trust_consent() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let connect = |via: Option<&str>| {
            let mut doc = json!({"kind": "repoSetup", "repo": "acme/demo", "rows": {},
                "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
            if let Some(via) = via {
                doc["via"] = json!(via);
            }
            json!({"type": "inbox.add", "req": "c-1", "id": "1795860000000-repoSetup-r", "doc": doc})
        };
        assert_eq!(
            engine
                .remote(connection.number(), connect(Some("Desk")))
                .await
                .map_err(|refusal| refusal.code),
            Err(ErrorCode::Invalid)
        );
        assert_eq!(
            engine.remote(connection.number(), connect(None)).await,
            Ok(true)
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.ok, "{reply:?}");
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        assert_eq!(
            store["inbox"]["1795860000000-repoSetup-r"]["via"],
            json!("Pixel 9")
        );
        let entry = &store["hud"]["repos"]["acme/demo"];
        assert!(entry.is_object(), "connected: {store}");
        assert_eq!(entry.get("bySetupDoc"), None, "{entry}");
    }

    /// User-flow P2 fix round 1: the port stamps a plan answer with the device too; a client's
    /// own `via` is refused.
    #[tokio::test]
    async fn the_port_stamps_a_plan_answer_with_the_device_and_refuses_a_clients_own() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let plan_answer = |via: Option<&str>| {
            let mut doc: Value = serde_json::from_str(include_str!(
                "../../../fixtures/samples/inbox-plan-answer.json"
            ))
            .unwrap();
            if let Some(via) = via {
                doc["via"] = json!(via);
            }
            json!({"type": "inbox.add", "req": "plan-1", "id": "1793353560000-doc-ab12", "doc": doc})
        };
        assert_eq!(
            engine
                .remote(connection.number(), plan_answer(Some("Desk")))
                .await
                .map_err(|refusal| refusal.code),
            Err(ErrorCode::Invalid)
        );

        assert_eq!(
            engine.remote(connection.number(), plan_answer(None)).await,
            Ok(true)
        );

        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.ok, "{reply:?}");
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        let doc = &store["inbox"]["1793353560000-doc-ab12"];
        assert_eq!(
            (&doc["kind"], &doc["via"]),
            (&json!("planAnswer"), &json!("Pixel 9")),
            "{doc}"
        );
    }

    /// A report of the listener of older settings, however late, is dropped once the settings
    /// changed: the actor numbers each change.
    #[tokio::test]
    async fn a_late_report_of_the_old_port_is_dropped() {
        let mut engine = Engine::start().await;
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18765}))
            .await;
        let old = engine.start_no();
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18766}))
            .await;
        assert!(engine.start_no() > old);

        assert!(
            engine
                .link
                .port
                .changed(old, GatewayStatus::Listening)
                .await
        );
        let flushed = engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;

        assert_eq!(flushed["error"]["code"], "not_found");
        assert_eq!(engine.snapshot["gateway"]["listening"], false);
    }

    /// Settings that go A, B and back to A are a new start, which the gateway reports again.
    #[tokio::test]
    async fn settings_back_to_the_first_are_a_new_start() {
        let mut engine = Engine::start().await;
        for port in [18765, 18766, 18765] {
            engine
                .call(json!({"type": "gateway.set", "enabled": true, "port": port}))
                .await;
        }
        let start_no = engine.start_no();
        assert_eq!(
            start_no, 4,
            "the first start is 1, and each change is one more"
        );

        assert!(
            engine
                .link
                .port
                .changed(start_no, GatewayStatus::Listening)
                .await
        );

        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true)
            .await;
        assert_eq!(snapshot["gateway"]["port"], 18765);
    }

    #[test]
    fn a_device_id_on_the_wire_is_its_text() {
        let id = DeviceId::from_bytes([1; 8]);
        assert_eq!(
            serde_json::to_value(&id).unwrap(),
            json!("0101010101010101")
        );
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::{mpsc, watch};

    use tokio::sync::oneshot;

    use super::{EngineMessage, GatewayMessage, Inbound, Secret, forward_github};
    use crate::domain::{GithubState, Timestamp};

    /// A pairing code a device typed never shows in a log line, however the message is printed.
    #[test]
    fn a_pair_message_debug_prints_no_code() {
        let (answer, _answered) = oneshot::channel();
        let message = GatewayMessage::Pair {
            code: Secret::new("7K3MQR9X"),
            answer,
        };

        let printed = format!("{message:?}");

        assert!(!printed.contains("7K3MQR9X"), "{printed}");
        assert!(printed.contains("Secret(..)"), "{printed}");
    }

    #[tokio::test]
    async fn a_github_that_starts_unreachable_reaches_the_actor_first() {
        let down = GithubState::Unreachable {
            since: Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            reason: "the GitHub client cannot start: no TLS roots".to_owned(),
        };
        let (state, github) = watch::channel(down.clone());
        let (actor, mut inbound) = mpsc::channel(8);
        let forwarding = tokio::spawn(forward_github(github, actor));

        let first = tokio::time::timeout(std::time::Duration::from_secs(5), inbound.recv())
            .await
            .expect("the first state within 5 s");
        drop(state);
        forwarding.await.unwrap();

        assert!(
            matches!(&first, Some(Inbound::Engine(EngineMessage::GithubChanged(shown))) if *shown == down),
            "{first:?}"
        );
        assert!(inbound.recv().await.is_none());
    }

    #[tokio::test]
    async fn each_github_state_change_reaches_the_actor_once() {
        let (state, github) = watch::channel(GithubState::Ok);
        let (actor, mut inbound) = mpsc::channel(8);
        let forwarding = tokio::spawn(forward_github(github, actor));
        let down = GithubState::Unreachable {
            since: Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            reason: "GitHub answered 502".to_owned(),
        };

        state.send_replace(down.clone());
        let first = inbound.recv().await;
        state.send_replace(GithubState::Ok);
        let second = inbound.recv().await;
        drop(state);
        forwarding.await.unwrap();

        let states: Vec<_> = [first, second]
            .into_iter()
            .map(|message| match message {
                Some(Inbound::Engine(EngineMessage::GithubChanged(state))) => state,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(states, [down, GithubState::Ok]);
        assert!(
            inbound.recv().await.is_none(),
            "nothing more once the client is gone"
        );
    }
}
