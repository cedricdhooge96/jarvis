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
//! - The Remote HUD's Tailscale calls (user-flow P6, Task 9) run in one task beside the actor
//!   ([`remote`]), one at a time, behind [`Sources::tailnet`]; their outcomes come back on the
//!   same queue.

mod actor;
mod reader;
mod remote;
mod tool_runs;
mod writer;

pub use writer::{Connection, Connections};
pub(crate) use writer::{FrameSink, Writer};

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinError;

use tokio::sync::oneshot;

use crate::domain::room::Room;
use crate::domain::tailnet::{Channel, JoinRefusal, TailnetFacts};
use crate::domain::{
    AskId, BatchId, DeviceAuth, DeviceId, DeviceName, GatewaySettings, GatewayStatus, GithubState,
    HostName, InboxDoc, ItemId, PairRefusal, RepoName, SessionActivity, StartWait, TestStep, Token,
    Work, WorkResult,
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
    /// What a Tailscale command came to (user-flow P6, Task 9): the facts read, Jarvis's serve
    /// handler, and the answer to its request.
    Remote(Box<remote::RemoteOutcome>),
    /// The Remote HUD's 60 s tick (D9): a read while it is on.
    RemoteTick,
    /// The fresh `tailscale status` read the waiting joins share (D3): the facts, or why it
    /// failed or timed out (each of those joins then pairs nothing).
    JoinRead(Result<TailnetFacts, String>),
    /// Which followed Workers' sessions run a turn now, as the agents poll last read them
    /// (issue #102, `agents::session_activity`): a live fact, the whole set each time it
    /// changes; a Worker left out is not known. With it the Items whose session read idle at two
    /// polls in a row (issue #132), which take no agent place.
    SessionsRead(BTreeMap<ItemId, SessionActivity>, BTreeSet<ItemId>),
    /// What Item `item`'s one-shot work waits for now, or that it waits no more (bounded
    /// resources, `work::room`: its checks, an own command, an automated QA run, a dev server's
    /// or an agent's start waiting for room): a live fact, `Live::waits`.
    Waits {
        /// The Item.
        item: ItemId,
        /// What it waits for; none: it goes on.
        wait: Option<StartWait>,
    },
    /// The sweep is due (bounded resources, Task 13): every `domain::sweep::SWEEP_EVERY`.
    SweepDue,
    /// What a sweep read on each machine that is up (`work::sweep::read`): the actor compares
    /// it with the record (`domain::sweep::compare`), a live fact, `Live::sweep`.
    Swept(BTreeMap<Option<HostName>, crate::domain::sweep::Seen>),
    /// A model call of no Item (a setup read, an issue draft) waits for a model place on
    /// `host`, or (`None`) no more (bounded resources): a live fact, `Live::call_waits`.
    CallWaits {
        /// The call.
        waiter: crate::protocol::CallWaiter,
        /// The machine whose model places are all in use; none: it goes on.
        host: Option<HostName>,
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
    /// A browser with no token asks to pair by itself (D3); the answer goes to `answer`.
    Join {
        ticket: JoinTicket,
        answer: oneshot::Sender<JoinAnswer>,
    },
    /// A device sent `code` (its pair address's, or typed); whether that made a pairing ask
    /// goes to `asked`, and PAIR or DENY on it later to `verdict` (D5, D15). A `verdict` sender
    /// dropped unsent means the ask ended otherwise (a new start, `remote.off`).
    Ask {
        code: Secret,
        user_agent: Option<String>,
        asked: oneshot::Sender<AskAnswer>,
        verdict: oneshot::Sender<Verdict>,
    },
    /// Ask `0` ended at its socket: the socket closed, its listener went, or its 10 minutes
    /// passed.
    AskEnded(AskId),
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

/// A device just paired: its token (sent once, on its socket), its id and its name.
pub type Paired = (Token, DeviceId, DeviceName);

/// The answer to a join: the device paired by itself, or why not (`4403 not by itself`). No
/// answer (the sender dropped) means the engine could not draw the token or commit the device.
pub type JoinAnswer = Result<Paired, JoinRefusal>;

/// The answer to a pairing code: the ask it made and the device's name to be, or why not.
pub type AskAnswer = Result<(AskId, DeviceName), PairRefusal>;

/// PAIR or DENY on a pairing ask (`gateway.answer`).
#[derive(Debug)]
pub enum Verdict {
    /// PAIR: the device is paired.
    Paired(Paired),
    /// DENY: its socket closes `4403 denied`.
    Denied,
}

/// What a join brings beside its first message (D1, D3): the way it came, whether its peer is
/// Tailscale's process, and, on the Tailscale-only channel only, the headers Tailscale set. On
/// the loopback port no `Tailscale-*` or `X-Forwarded-For` header is read: `logins` is empty and
/// `source` none. Its `Debug` shows no login (a private value).
#[derive(Clone, PartialEq, Eq)]
pub struct JoinTicket {
    /// The way it came.
    pub channel: Channel,
    /// Whether the socket's peer is Tailscale's process (`domain::tailnet::peer_is_tailscale`).
    pub peer_is_tailscale: bool,
    /// Each `Tailscale-User-Login` value, as sent.
    pub logins: Vec<String>,
    /// The client's address `X-Forwarded-For` names, when it is one address.
    pub source: Option<IpAddr>,
    /// The upgrade's `User-Agent`, for the device's name only (D6).
    pub user_agent: Option<String>,
}

impl std::fmt::Debug for JoinTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinTicket")
            .field("channel", &self.channel)
            .field("peer_is_tailscale", &self.peer_is_tailscale)
            .field("logins", &self.logins.len())
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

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
    /// a plan answer, a `flows` doc (History's "by", P4 Task 11), a `repoSetup` or a `myDefaults`
    /// doc (issue #10) stamped with the device's name (`via`), and its id renamed `web<conn>-<req>`, under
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
                | InboxDoc::RepoSetup { via, .. }
                | InboxDoc::MyDefaults { via, .. },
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

    /// Hands the actor a join (D3); its answer comes on `answer`. `false` once the actor is gone.
    pub async fn join(&self, ticket: JoinTicket, answer: oneshot::Sender<JoinAnswer>) -> bool {
        let message = Inbound::Gateway(GatewayMessage::Join { ticket, answer });
        self.0.send(message).await.is_ok()
    }

    /// Hands the actor a code a device sent; whether it made an ask comes on `asked`, PAIR or
    /// DENY on `verdict`. `false` once the actor is gone.
    pub async fn ask(
        &self,
        code: Secret,
        user_agent: Option<String>,
        asked: oneshot::Sender<AskAnswer>,
        verdict: oneshot::Sender<Verdict>,
    ) -> bool {
        let message = Inbound::Gateway(GatewayMessage::Ask {
            code,
            user_agent,
            asked,
            verdict,
        });
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor ask `id` ended at its socket. `false` once the actor is gone.
    pub async fn ask_ended(&self, id: AskId) -> bool {
        let message = Inbound::Gateway(GatewayMessage::AskEnded(id));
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayStart {
    /// The start's number, one more for each change of the settings; the first is 1.
    pub start_no: u64,
    /// The settings to listen by.
    pub settings: GatewaySettings,
    /// The Tailscale-only channel's Unix socket to listen on beside the loopback port, while
    /// the gateway is on and the channel is `socket` (D1, Mac and Linux): `<data>/remote/
    /// gateway.sock`. None: the loopback port only.
    pub socket: Option<std::path::PathBuf>,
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
    /// The Tailscale-only channel's socket the actor bound before `serve` (review I2), which
    /// the gateway serves once a start names its path.
    pub socket_handoff: crate::gateway::SocketHandoff,
}

/// Where a Run's task sends its results: the actor's own queue, so a result is ordered with
/// every request and fact.
#[derive(Debug, Clone)]
pub struct BatchResults(mpsc::Sender<Inbound>);

/// A test's way to the actor, and what reached it: each Item's wait, in order (`Live::waits`).
#[cfg(test)]
pub(crate) struct HeardWaits(mpsc::Receiver<Inbound>);

#[cfg(test)]
impl HeardWaits {
    /// A way to the actor and its hearing.
    pub(crate) fn new() -> (BatchResults, Self) {
        let (sender, heard) = mpsc::channel(256);
        (BatchResults(sender), Self(heard))
    }

    /// The Items' waits and the work's outcomes heard since the last call, each in order; any
    /// other message is passed over.
    pub(crate) fn heard(
        &mut self,
    ) -> (
        Vec<(ItemId, Option<StartWait>)>,
        Vec<crate::domain::WorkOutcome>,
    ) {
        let (mut waits, mut outcomes) = (Vec::new(), Vec::new());
        while let Ok(message) = self.0.try_recv() {
            match message {
                Inbound::Engine(EngineMessage::Waits { item, wait }) => waits.push((item, wait)),
                Inbound::Engine(EngineMessage::WorkResult(result)) => {
                    outcomes.push(result.outcome);
                }
                _ => {}
            }
        }
        (waits, outcomes)
    }

    /// The Items' waits heard since the last call, in order; any other message is passed over.
    pub(crate) fn waits(&mut self) -> Vec<(ItemId, Option<StartWait>)> {
        let mut waits = Vec::new();
        while let Ok(message) = self.0.try_recv() {
            if let Inbound::Engine(EngineMessage::Waits { item, wait }) = message {
                waits.push((item, wait));
            }
        }
        waits
    }
}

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

    /// Tells the actor which followed Workers' sessions run a turn now (issue #102); `false`
    /// once the actor is gone.
    pub(crate) async fn sessions_read(
        &self,
        sessions: BTreeMap<ItemId, SessionActivity>,
        stalled: BTreeSet<ItemId>,
    ) -> bool {
        let message = Inbound::Engine(EngineMessage::SessionsRead(sessions, stalled));
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor what Item `item`'s one-shot work waits for now, or (`None`) that it goes
    /// on (bounded resources, `work::room`); `false` once the actor is gone.
    pub(crate) async fn waits(&self, item: ItemId, wait: Option<StartWait>) -> bool {
        let message = Inbound::Engine(EngineMessage::Waits { item, wait });
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor that a model call of no Item waits for a model place on `host`, or
    /// (`None`) no more (bounded resources); `false` once the actor is gone.
    pub(crate) async fn call_waits(
        &self,
        waiter: crate::protocol::CallWaiter,
        host: Option<HostName>,
    ) -> bool {
        let message = Inbound::Engine(EngineMessage::CallWaits { waiter, host });
        self.0.send(message).await.is_ok()
    }

    /// Tells the actor host `host`'s room as just read (bounded resources, `work::room`), a live
    /// fact of the host, or (`None`) that a read failed and its room is unknown; `false` once
    /// the actor is gone.
    pub(crate) async fn room_read(&self, host: HostName, room: Option<Room>) -> bool {
        let event = HostEvent::Roomed(host, room);
        let message = Inbound::Engine(EngineMessage::HostChanged(Box::new(event)));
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
    /// The desktop's Tailscale (D11): `serve`'s [`CliTailnet`](crate::tailnet::CliTailnet).
    pub tailnet: Arc<dyn crate::tailnet::Tailnet>,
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
        socket: None,
    });
    let (devices_tx, devices) = watch::channel(Arc::from(store.gateway().auths()));
    let (snapshot_tx, snapshot_rx) = watch::channel::<Published>(None);
    let connections = Arc::new(Connections::default());
    let socket_handoff = crate::gateway::SocketHandoff::default();
    gateway(GatewayLink {
        port: GatewayPort(request_tx.clone()),
        settings,
        devices,
        snapshots: snapshot_rx.clone(),
        connections: Arc::clone(&connections),
        socket_handoff: Arc::clone(&socket_handoff),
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
    let (remote_tx, remote_rx) = mpsc::unbounded_channel();
    let tailnet = Arc::clone(&sources.tailnet);
    tokio::spawn(remote::run(
        sources.tailnet,
        remote_rx,
        request_tx.downgrade(),
    ));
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
            remote: remote_tx,
            tailnet,
            socket_handoff,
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

    use super::{
        AskAnswer, Config, GatewayLink, JoinTicket, Paired, Secret, Sources, Verdict,
        run_with_gateway,
    };
    use crate::domain::{DeviceId, GatewayStatus, GithubState, PairRefusal, Timestamp, TokenHash};
    use crate::host::Hosts;
    use crate::protocol::gate::Refusal;
    use crate::protocol::{ErrorCode, Event, PROTOCOL_VERSION, Request};
    use crate::store::{Clock, Store};
    use crate::work::{BatchResults, BatchStart, BatchTask, Runner, WorkCommand};

    const NOW: &str = "2026-11-09T12:00:00.000Z";
    /// A phone's browser: "Chrome on Android" (D6).
    const PHONE: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";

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
        /// The device `remote` sends as, once paired.
        remote_device: Option<(DeviceId, crate::domain::DeviceName)>,
        /// While set, the store's pairing commit fails as a full disk would.
        pair_fails: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Engine {
        async fn start() -> Self {
            Self::start_with(Arc::new(NoRuns)).await
        }

        /// [`Engine::start`] with the tasks of `runner`.
        async fn start_with(runner: Arc<dyn Runner>) -> Self {
            Self::start_full(runner, Arc::new(crate::tailnet::NoTailnet)).await
        }

        /// [`Engine::start`] on `tailnet`.
        async fn start_on(tailnet: Arc<dyn crate::tailnet::Tailnet>) -> Self {
            Self::start_full(Arc::new(NoRuns), tailnet).await
        }

        async fn start_full(
            runner: Arc<dyn Runner>,
            tailnet: Arc<dyn crate::tailnet::Tailnet>,
        ) -> Self {
            let dir = TempDir::new().unwrap();
            let clock = Arc::new(Moving(Mutex::new(Timestamp::new(NOW).unwrap())));
            let store = Store::open(dir.path(), Arc::clone(&clock) as Arc<dyn Clock>).unwrap();
            let pair_fails = store.pair_fails();
            let (host_tx, host_events) = mpsc::channel(8);
            let (github_tx, github) = watch::channel(GithubState::Ok);
            let sources = Sources {
                hosts: Hosts::new(Vec::new(), host_tx),
                host_events,
                github,
                runner,
                tailnet,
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
                remote_device: None,
                pair_fails,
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

        /// `gateway.pair`'s code.
        async fn code_for(&mut self) -> String {
            let reply = self.call(json!({"type": "gateway.pair"})).await;
            assert_eq!(reply["ok"], true, "{reply}");
            reply["result"]["code"].as_str().unwrap().to_owned()
        }

        /// Sends `code` as a phone's browser does; the ask it made, and where PAIR or DENY on
        /// it comes.
        async fn ask(&self, code: &str) -> (AskAnswer, oneshot::Receiver<Verdict>) {
            let (asked, answered) = oneshot::channel();
            let (verdict, decided) = oneshot::channel();
            assert!(
                self.link
                    .port
                    .ask(Secret::new(code), Some(PHONE.to_owned()), asked, verdict)
                    .await
            );
            (answered.await.expect("an answer"), decided)
        }

        /// Sends `code` and presses PAIR on the ask it made: the device paired, or why no ask
        /// was made.
        async fn try_code(&mut self, code: &str) -> Result<Paired, PairRefusal> {
            let (asked, decided) = self.ask(code).await;
            let (ask, _) = asked?;
            let reply = self
                .call(json!({"type": "gateway.answer", "ask": ask, "pair": true}))
                .await;
            assert_eq!(reply["ok"], true, "{reply}");
            match decided.await.expect("a verdict") {
                Verdict::Paired(paired) => Ok(paired),
                Verdict::Denied => panic!("PAIR was pressed"),
            }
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

        /// Sends `request` as connection `conn`, of device "Chrome on Android" paired now,
        /// would.
        async fn remote(&mut self, conn: u64, request: Value) -> Result<bool, Refusal> {
            let request: Request = serde_json::from_value(request).unwrap();
            let (id, name) = if let Some(device) = self.remote_device.clone() {
                device
            } else {
                let code = self.code_for().await;
                let (_, id, name) = self.try_code(&code).await.unwrap();
                self.remote_device = Some((id.clone(), name.clone()));
                (id, name)
            };
            self.link.port.request(conn, &id, &name, request).await
        }
    }

    /// D5: 10 minutes; no pair address while Tailscale gives no DNS name.
    #[tokio::test]
    async fn a_pairing_reply_is_an_8_letter_code_good_for_10_minutes() {
        let mut engine = Engine::start().await;
        let reply = engine.call(json!({"type": "gateway.pair"})).await;
        let code = reply["result"]["code"].as_str().unwrap();
        assert_eq!(code.len(), 8);
        assert_eq!(reply["result"]["expiresAt"], "2026-11-09T12:10:00.000Z");
        assert_eq!(reply["result"]["url"], Value::Null, "{reply}");
        assert!(
            !engine.store_text().contains(code),
            "the code is never stored"
        );
    }

    /// Review Focus 4: the code is in the desktop's reply alone. A scan of every snapshot
    /// after `gateway.pair`, a commit's and a `hello`'s, finds it nowhere.
    #[tokio::test]
    async fn no_snapshot_holds_a_pairing_code() {
        let mut engine = Engine::start().await;
        let reply = engine.call(json!({"type": "gateway.pair"})).await;
        let code = reply["result"]["code"].as_str().unwrap().to_owned();
        let mut snapshots = Vec::new();
        for request in [
            json!({"type": "gateway.set", "enabled": false, "port": 18800}),
            json!({"type": "hello", "protocol": crate::protocol::PROTOCOL_VERSION}),
        ] {
            engine.call(request).await;
            snapshots.push(engine.snapshot.to_string());
        }
        assert_eq!(snapshots.len(), 2);
        for text in snapshots {
            assert!(
                text.contains("\"port\":18800"),
                "a snapshot after the pair: {text}"
            );
            assert!(!text.contains(&code), "{text}");
            assert!(!text.contains(&code.to_ascii_lowercase()), "{text}");
        }
    }

    /// D5, D15: a right code makes an ask named from the browser (D6), with no code in it;
    /// PAIR pairs the device "with a code" and ends the ask.
    #[tokio::test]
    async fn a_right_code_makes_an_ask_and_pair_answers_it() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;

        let (asked, decided) = engine.ask(&code).await;
        let (ask, name) = asked.unwrap();

        assert_eq!(name.as_str(), "Chrome on Android");
        let asking = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["asks"][0]["id"] == ask.as_str())
            .await;
        assert_eq!(
            asking["gateway"]["asks"],
            json!([{"id": ask.as_str(), "name": "Chrome on Android",
                "askedAt": NOW, "expiresAt": "2026-11-09T12:10:00.000Z"}])
        );
        assert!(!asking.to_string().contains(&code), "no code in a snapshot");
        assert_eq!(engine.link.devices.borrow().len(), 0, "not paired yet");

        let reply = engine
            .call(json!({"type": "gateway.answer", "ask": ask.as_str(), "pair": true}))
            .await;

        assert_eq!(reply["ok"], true, "{reply}");
        let Verdict::Paired((_, id, paired)) = decided.await.unwrap() else {
            panic!("paired")
        };
        assert_eq!(paired.as_str(), "Chrome on Android");
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"][0]["id"] == id.as_str())
            .await;
        assert_eq!(snapshot["gateway"]["devices"][0]["pairedBy"], "code");
        assert_eq!(snapshot["gateway"]["asks"], json!([]));
        let again = engine
            .call(json!({"type": "gateway.answer", "ask": ask.as_str(), "pair": true}))
            .await;
        assert_eq!(again["error"]["code"], "not_found", "{again}");
    }

    /// D15: DENY ends the ask and pairs nothing; the socket closes `4403 denied` (`gateway::ws`).
    #[tokio::test]
    async fn deny_ends_the_ask_and_pairs_nothing() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
        let (asked, decided) = engine.ask(&code).await;
        let (ask, _) = asked.unwrap();

        let reply = engine
            .call(json!({"type": "gateway.answer", "ask": ask.as_str(), "pair": false}))
            .await;

        assert_eq!(reply["ok"], true, "{reply}");
        assert!(matches!(decided.await, Ok(Verdict::Denied)));
        assert_eq!(engine.snapshot["gateway"]["asks"], json!([]));
        assert_eq!(engine.link.devices.borrow().len(), 0);
    }

    /// Review Focus 4: a wrong code makes no ask, so no PAIR card.
    #[tokio::test]
    async fn a_wrong_code_makes_no_ask() {
        let mut engine = Engine::start().await;
        engine.code_for().await;
        let rev = engine.snapshot["rev"].clone();

        let (asked, _) = engine.ask("WRONG000").await;

        assert_eq!(asked.err(), Some(PairRefusal::Wrong));
        let flushed = engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;
        assert_eq!(flushed["error"]["code"], "not_found");
        assert_eq!(engine.snapshot["rev"], rev, "no snapshot for it");
        assert_eq!(engine.snapshot["gateway"]["asks"], json!([]));
    }

    /// D15, Review Focus 4: at most 4 asks at once; the fifth is `busy`, and its code is not
    /// read (it stays good).
    #[tokio::test]
    async fn a_fifth_ask_is_4403_busy() {
        let mut engine = Engine::start().await;
        let mut waiting = Vec::new();
        for _ in 0..4 {
            let code = engine.code_for().await;
            let (asked, decided) = engine.ask(&code).await;
            asked.unwrap();
            waiting.push(decided);
        }
        let code = engine.code_for().await;

        let (asked, _) = engine.ask(&code).await;

        assert_eq!(asked.err(), Some(PairRefusal::Busy));
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["asks"][3].is_object())
            .await;
        assert_eq!(snapshot["gateway"]["asks"].as_array().unwrap().len(), 4);
        let names: Vec<&str> = snapshot["gateway"]["asks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|ask| ask["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "Chrome on Android",
                "Chrome on Android 2",
                "Chrome on Android 3",
                "Chrome on Android 4"
            ],
            "an open ask's name is taken (D6)"
        );
    }

    /// D15: an ask its socket ended (closed, or its 10 minutes passed there) leaves at once.
    #[tokio::test]
    async fn an_ask_ends_when_its_socket_closes() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
        let (asked, _decided) = engine.ask(&code).await;
        let (ask, _) = asked.unwrap();
        engine
            .snapshot_where(|snapshot| snapshot["gateway"]["asks"][0].is_object())
            .await;

        assert!(engine.link.port.ask_ended(ask.clone()).await);

        engine
            .snapshot_where(|snapshot| snapshot["gateway"]["asks"] == json!([]))
            .await;
        let late = engine
            .call(json!({"type": "gateway.answer", "ask": ask.as_str(), "pair": true}))
            .await;
        assert_eq!(late["error"]["code"], "not_found", "{late}");
    }

    /// D15: past its 10 minutes an ask answers `not_found`, PAIR included.
    #[tokio::test]
    async fn an_ask_past_its_ten_minutes_pairs_nothing() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
        let (asked, _decided) = engine.ask(&code).await;
        let (ask, _) = asked.unwrap();
        engine.set_now("2026-11-09T12:10:00.000Z");

        let late = engine
            .call(json!({"type": "gateway.answer", "ask": ask.as_str(), "pair": true}))
            .await;

        assert_eq!(late["error"]["code"], "not_found", "{late}");
        assert_eq!(engine.link.devices.borrow().len(), 0);
    }

    /// Carried item 2: a new start of the gateway (here a new port) ends every ask; its socket
    /// sees its verdict's sender go.
    #[tokio::test]
    async fn a_new_start_ends_every_ask() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
        let (asked, decided) = engine.ask(&code).await;
        asked.unwrap();

        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18800}))
            .await;

        assert!(decided.await.is_err(), "the ask ended with no verdict");
        assert_eq!(engine.snapshot["gateway"]["asks"], json!([]));
    }

    /// D7, carried item 1: a `gateway.set` of the switch alone is no new start, so it closes
    /// no socket; its absent `enabled` and `port` stay as stored.
    #[tokio::test]
    async fn a_switch_only_set_is_no_new_start() {
        let mut engine = Engine::start().await;
        engine
            .call(json!({"type": "gateway.set", "enabled": true, "port": 18800}))
            .await;
        let start_no = engine.start_no();

        let reply = engine
            .call(json!({"type": "gateway.set", "pairByItself": false}))
            .await;

        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(engine.start_no(), start_no);
        let gateway = &engine.snapshot["gateway"];
        assert_eq!(
            (
                &gateway["enabled"],
                &gateway["port"],
                &gateway["pairByItself"]
            ),
            (&json!(true), &json!(18800), &json!(false))
        );
    }

    /// The token comes back once; the store and the devices `watch` hold its hash only, and
    /// every client's snapshot shows the device with no hash.
    #[tokio::test]
    async fn a_good_code_pairs_a_device_whose_token_is_stored_only_hashed() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;

        let (token, id, name) = engine.try_code(&code.to_ascii_lowercase()).await.unwrap();

        assert_eq!(name.as_str(), "Chrome on Android");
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
        assert_eq!(
            snapshot["gateway"]["devices"][0]["name"],
            "Chrome on Android"
        );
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
        let first = engine.code_for().await;
        let second = engine.code_for().await;

        if first != second {
            assert_eq!(
                engine.try_code(&first).await.err(),
                Some(PairRefusal::Wrong)
            );
        }
        assert!(engine.try_code(&second).await.is_ok());
    }

    #[tokio::test]
    async fn a_code_with_no_pairing_pending_is_wrong() {
        let mut engine = Engine::start().await;
        assert_eq!(
            engine.try_code("ABCD2345").await.err(),
            Some(PairRefusal::Wrong)
        );
    }

    #[tokio::test]
    async fn five_wrong_codes_then_the_right_one_is_refused() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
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
    async fn a_code_after_10_minutes_is_expired() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
        engine.set_now("2026-11-09T12:10:00.000Z");
        assert_eq!(
            engine.try_code(&code).await.err(),
            Some(PairRefusal::Expired)
        );
    }

    #[tokio::test]
    async fn a_revoked_device_leaves_the_watch_and_the_store() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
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

    /// RB-26: PAIR on an ask whose socket no longer takes the token (it closed while PAIR was
    /// on its way) leaves no device behind with a token nobody holds.
    #[tokio::test]
    async fn a_pair_whose_token_nobody_takes_stores_no_device() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
        let (asked, decided) = engine.ask(&code).await;
        let (ask, _) = asked.unwrap();
        drop(decided);

        let reply = engine
            .call(json!({"type": "gateway.answer", "ask": ask.as_str(), "pair": true}))
            .await;

        assert_eq!(reply["ok"], true, "{reply}");
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"] == json!([]))
            .await;
        assert_eq!(snapshot["gateway"]["asks"], json!([]));
        assert_eq!(engine.link.devices.borrow().len(), 0);
        assert!(!engine.store_text().contains("Chrome on Android"));
    }

    /// A tailnet whose `status` waits until a test lets it go, and counts its reads (D3).
    struct HeldTailnet {
        reads: std::sync::atomic::AtomicUsize,
        go: tokio::sync::Semaphore,
        fails: bool,
    }

    impl HeldTailnet {
        fn new(fails: bool) -> Self {
            Self {
                reads: std::sync::atomic::AtomicUsize::new(0),
                go: tokio::sync::Semaphore::new(0),
                fails,
            }
        }
    }

    impl crate::tailnet::Tailnet for HeldTailnet {
        fn channel(&self) -> Option<crate::domain::tailnet::Channel> {
            Some(crate::domain::tailnet::Channel::Socket)
        }

        fn status(&self) -> crate::tailnet::Call<'_> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move {
                let _permit = self.go.acquire().await;
                if self.fails {
                    return Err(crate::tailnet::CallError::Failed(
                        crate::domain::tailnet::CallFailure::said("stopped"),
                    ));
                }
                Ok(json!({"BackendState": "Running",
                    "Self": {"UserID": 1, "DNSName": "desk.tail-example.invalid.",
                        "TailscaleIPs": ["100.64.0.1"]},
                    "User": {"1": {"LoginName": "user@example.invalid"}}})
                .to_string())
            })
        }

        fn serve_status(&self) -> crate::tailnet::Call<'_> {
            Box::pin(async { Ok("{}".to_owned()) })
        }

        fn serve_on(
            &self,
            _target: &crate::domain::tailnet::ServeTarget,
        ) -> crate::tailnet::Call<'_> {
            Box::pin(async { Ok(String::new()) })
        }

        fn serve_off(&self) -> crate::tailnet::Call<'_> {
            Box::pin(async { Ok(String::new()) })
        }
    }

    /// A join as Tailscale's proxy brings it on the socket, from the desktop user's phone.
    fn joining() -> JoinTicket {
        JoinTicket {
            channel: crate::domain::tailnet::Channel::Socket,
            peer_is_tailscale: true,
            logins: vec!["user@example.invalid".to_owned()],
            source: Some("100.64.0.2".parse().unwrap()),
            user_agent: Some(PHONE.to_owned()),
        }
    }

    /// D3: joins that come while the fresh `status` read runs share its result: ten joins at
    /// once, one read.
    #[tokio::test]
    async fn ten_joins_at_once_read_status_once() {
        let tailnet = Arc::new(HeldTailnet::new(false));
        let mut engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let mut answers = Vec::new();
        for _ in 0..10 {
            let (answer, answered) = oneshot::channel();
            assert!(engine.link.port.join(joining(), answer).await);
            answers.push(answered);
        }
        // Every join is on the actor's queue before the read may end: a call behind them.
        engine
            .call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}))
            .await;

        tailnet.go.add_permits(10);

        for answered in answers {
            assert!(within_5_s(answered).await.unwrap().is_ok());
        }
        assert_eq!(tailnet.reads.load(std::sync::atomic::Ordering::SeqCst), 1);
        // D18: the ninth and tenth "Chrome on Android" replaced the oldest two.
        let devices = engine
            .snapshot_where(|snapshot| {
                snapshot["gateway"]["devices"]
                    .as_array()
                    .is_some_and(|devices| devices.len() == 8)
            })
            .await;
        let names: Vec<&str> = devices["gateway"]["devices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|device| device["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"Chrome on Android"), "{names:?}");
        assert_eq!(engine.link.devices.borrow().len(), 8);
    }

    /// Task 10 review, Minor 2 (D18): a ninth device by itself whose commit fails replaces
    /// nobody: the oldest stays in the store and in the gateway's devices.
    #[tokio::test]
    async fn a_ninth_join_whose_device_does_not_commit_keeps_the_oldest() {
        let tailnet = Arc::new(HeldTailnet::new(false));
        tailnet.go.add_permits(100);
        let engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let mut ids = Vec::new();
        for _ in 0..8 {
            let (answer, answered) = oneshot::channel();
            assert!(engine.link.port.join(joining(), answer).await);
            let (_, id, _) = within_5_s(answered).await.unwrap().unwrap();
            ids.push(id);
        }
        engine
            .pair_fails
            .store(true, std::sync::atomic::Ordering::SeqCst);

        let (answer, answered) = oneshot::channel();
        assert!(engine.link.port.join(joining(), answer).await);

        assert!(
            within_5_s(answered).await.is_err(),
            "no token for a device the store does not hold"
        );
        let store = engine.store_text();
        for id in &ids {
            assert!(store.contains(id.as_str()), "{id} is still paired");
        }
        assert_eq!(engine.link.devices.borrow().len(), 8);
    }

    /// Task 10 review, Minor 3 (D3): a join whose `status` read never answers pairs nothing
    /// once the join's 5 s wait ran out, on tokio's paused clock.
    #[tokio::test(start_paused = true)]
    async fn a_join_whose_status_read_never_answers_is_status_unread_at_5_s() {
        let tailnet = Arc::new(HeldTailnet::new(false));
        let engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let (answer, mut answered) = oneshot::channel();
        let started = tokio::time::Instant::now();

        assert!(engine.link.port.join(joining(), answer).await);

        // The actor's blocking thread holds tokio's auto-advance: the clock moves 100 ms at a
        // time, with a real pause after each for the timeout's hops to land.
        let judged = loop {
            match answered.try_recv() {
                Ok(judged) => break judged,
                Err(oneshot::error::TryRecvError::Empty) => {}
                Err(error) => panic!("the join was dropped: {error}"),
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "no answer in 10 s"
            );
            tokio::time::advance(Duration::from_millis(100)).await;
            tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(10)))
                .await
                .unwrap();
        };

        assert_eq!(
            judged.err(),
            Some(crate::domain::tailnet::JoinRefusal::StatusUnread)
        );
        let waited = started.elapsed();
        assert!(
            waited >= Duration::from_secs(5) && waited < Duration::from_secs(6),
            "{waited:?}"
        );
        assert_eq!(tailnet.reads.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(engine.link.devices.borrow().len(), 0);
    }

    /// D3: a join whose fresh `status` read fails pairs nothing (no fall back on the last read).
    #[tokio::test]
    async fn a_join_when_status_cannot_be_read_pairs_nothing() {
        let tailnet = Arc::new(HeldTailnet::new(true));
        tailnet.go.add_permits(10);
        let engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let (answer, answered) = oneshot::channel();

        assert!(engine.link.port.join(joining(), answer).await);

        assert_eq!(
            within_5_s(answered).await.unwrap().err(),
            Some(crate::domain::tailnet::JoinRefusal::StatusUnread)
        );
        assert_eq!(engine.link.devices.borrow().len(), 0);
    }

    /// D3: a join the channel, peer or header checks refuse runs no `tailscale status`.
    #[tokio::test]
    async fn a_join_on_loopback_reads_no_status() {
        let tailnet = Arc::new(HeldTailnet::new(false));
        tailnet.go.add_permits(10);
        let engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let (answer, answered) = oneshot::channel();
        let ticket = JoinTicket {
            channel: crate::domain::tailnet::Channel::Loopback,
            ..joining()
        };

        assert!(engine.link.port.join(ticket, answer).await);

        assert_eq!(
            within_5_s(answered).await.unwrap().err(),
            Some(crate::domain::tailnet::JoinRefusal::NotOnChannel)
        );
        assert_eq!(tailnet.reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// D15, carried item 4: a device that pairs by itself is listed "paired by itself", and the
    /// desktop gets one notification "<name> paired by itself".
    #[tokio::test]
    async fn a_pair_by_itself_is_announced_on_the_desktop() {
        let tailnet = Arc::new(HeldTailnet::new(false));
        tailnet.go.add_permits(10);
        let mut engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let (answer, answered) = oneshot::channel();

        assert!(engine.link.port.join(joining(), answer).await);

        let (_, id, name) = within_5_s(answered).await.unwrap().unwrap();
        assert_eq!(name.as_str(), "Chrome on Android");
        let notify = loop {
            let frame = engine.next().await;
            if frame["type"] == "notify" {
                break frame;
            }
        };
        assert_eq!(
            notify,
            json!({"type": "notify", "question": format!("paired-{id}"),
                "title": "Chrome on Android paired by itself"})
        );
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"][0]["id"] == id.as_str())
            .await;
        assert_eq!(snapshot["gateway"]["devices"][0]["pairedBy"], "itself");
        assert_eq!(
            snapshot["gateway"]["tailscale"]["login"], "user@example.invalid",
            "the join's read is a fresh fact too (D9)"
        );
    }

    /// RB-26: the gateway forgets a device whose `paired` message it could not send, through
    /// the actor as any change goes.
    #[tokio::test]
    async fn a_device_the_gateway_revokes_leaves_the_watch_and_the_store() {
        let mut engine = Engine::start().await;
        let code = engine.code_for().await;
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
        let code = engine.code_for().await;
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
        let code = engine.code_for().await;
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
        let code = engine.code_for().await;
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
            (&json!("approval"), &json!("Chrome on Android")),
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
            json!("Chrome on Android")
        );
        let entry = &store["hud"]["repos"]["acme/demo"];
        assert!(entry.is_object(), "connected: {store}");
        assert_eq!(entry.get("bySetupDoc"), None, "{entry}");
    }

    /// Issue #10: a paired device's change of what runs is refused while the desktop's switch
    /// is off, taken once the desktop turned it on (kept with the device, its notice open, the
    /// desktop told "Checks changed from <device>"), and refused again at once when the
    /// desktop turns it off. A paired device can neither turn the switch on nor keep the
    /// notice; the desktop's Keep closes it, and its Revoke ends the device's access.
    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one story: off, on, Keep, then off again"
    )]
    async fn a_remote_change_of_what_runs_waits_for_the_desktops_switch() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let checks = |id: &str, check: &str| {
            json!({"type": "inbox.add", "req": "c-1", "id": id, "doc": {"kind": "repoSetup",
                "repo": "acme/demo", "rows": {"checks": [check]},
                "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null}})
        };
        let conn = connection.number();

        // Off (the default): refused, and the switch cannot be turned on from the device.
        assert_eq!(
            engine
                .remote(conn, checks("1796000000000-repoSetup-a", "npm test"))
                .await,
            Ok(true)
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        let error = reply.error.unwrap();
        assert_eq!(
            error.message,
            crate::domain::repo_setup::COMMANDS_AT_THE_DESKTOP
        );
        let flip = json!({"type": "gateway.set", "req": "s-1", "devicesChangeWhatRuns": true});
        assert_eq!(
            engine
                .remote(conn, flip)
                .await
                .map_err(|refusal| refusal.code),
            Err(ErrorCode::Invalid),
            "the device may not turn the switch on"
        );
        assert!(
            !engine.snapshot["gateway"]["devicesChangeWhatRuns"]
                .as_bool()
                .unwrap()
        );

        // On, at the desktop: taken, kept with the device, the desktop told at once.
        let on = engine
            .call(json!({"type": "gateway.set", "devicesChangeWhatRuns": true}))
            .await;
        assert_eq!(on["ok"], true, "{on}");
        assert_eq!(
            engine
                .remote(conn, checks("1796000000000-repoSetup-b", "npm test"))
                .await,
            Ok(true)
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.ok, "{reply:?}");
        let notify = loop {
            let frame = engine.next().await;
            if frame["type"] == "notify" {
                break frame;
            }
        };
        assert_eq!(
            notify,
            json!({"type": "notify", "question": "remote-change-1796000000000-repoSetup-b",
                "title": "Checks changed from Chrome on Android"})
        );
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["changes"][0].is_object())
            .await;
        let change = &snapshot["gateway"]["changes"][0];
        assert_eq!(
            (
                &change["doc"],
                &change["name"],
                &change["rows"],
                &change["what"],
                &change["open"]
            ),
            (
                &json!("1796000000000-repoSetup-b"),
                &json!("Chrome on Android"),
                &json!(["checks"]),
                &json!("Checks"),
                &json!(true)
            )
        );
        assert_eq!(
            snapshot["repos"][0]["setup"]["checks"]["value"],
            json!(["npm test"]),
            "{snapshot}"
        );

        // The device may not close the desktop's notice; the desktop's Keep does.
        let keep = json!({"type": "gateway.keep", "req": "k-1",
            "change": "1796000000000-repoSetup-b"});
        assert_eq!(
            engine
                .remote(conn, keep)
                .await
                .map_err(|refusal| refusal.code),
            Err(ErrorCode::Invalid)
        );
        let kept = engine
            .call(json!({"type": "gateway.keep", "change": "1796000000000-repoSetup-b"}))
            .await;
        assert_eq!(kept["ok"], true, "{kept}");
        let again = engine
            .call(json!({"type": "gateway.keep", "change": "1796000000000-repoSetup-b"}))
            .await;
        assert_eq!(again["error"]["code"], "not_found", "{again}");

        // Off again, at the desktop: the next remote change is refused at once.
        let off = engine
            .call(json!({"type": "gateway.set", "devicesChangeWhatRuns": false}))
            .await;
        assert_eq!(off["ok"], true, "{off}");
        assert_eq!(
            engine
                .remote(
                    conn,
                    checks("1796000000000-repoSetup-c", "npm run test:all")
                )
                .await,
            Ok(true)
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert_eq!(
            reply.error.unwrap().message,
            crate::domain::repo_setup::COMMANDS_AT_THE_DESKTOP
        );
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        assert!(store["inbox"]["1796000000000-repoSetup-c"].is_null());
        assert_eq!(store["gateway"]["changes"][0]["open"], false);
    }

    /// Issue #10: Revoke on a remote change's notice is `gateway.revoke` of its device: its
    /// access ends and its notices close; the change stays in the history.
    #[tokio::test]
    async fn revoking_the_device_closes_its_change_notices() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let on = engine
            .call(json!({"type": "gateway.set", "devicesChangeWhatRuns": true}))
            .await;
        assert_eq!(on["ok"], true, "{on}");
        let doc = json!({"type": "inbox.add", "req": "c-1", "id": "1796000000000-flows-a",
            "doc": {"kind": "flows", "repo": "acme/demo",
                "layer": {"flows": {"feature": {"steps": {"implement": {"instructions": "Small."}}}}},
                "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null}});
        assert_eq!(engine.remote(connection.number(), doc).await, Ok(true));
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.ok, "{reply:?}");
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["changes"][0].is_object())
            .await;
        assert_eq!(
            snapshot["gateway"]["changes"][0]["what"], "The Feature flow",
            "{snapshot}"
        );
        let device = snapshot["gateway"]["changes"][0]["device"].clone();

        let revoked = engine
            .call(json!({"type": "gateway.revoke", "device": device}))
            .await;
        assert_eq!(revoked["ok"], true, "{revoked}");

        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"] == json!([]))
            .await;
        assert_eq!(snapshot["gateway"]["changes"][0]["open"], false);
    }

    /// Issue #10 follow-up: ALWAYS ALLOW on a permission card from a paired device follows the
    /// desktop's switch, read at the doc: refused while off, as before; taken while on, the doc
    /// marked with the device whose Always the switch let through (its take adds the entry).
    #[tokio::test]
    async fn a_remote_always_follows_the_desktops_switch() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let conn = connection.number();
        let always = |id: &str| {
            let mut add = approval(None);
            add["id"] = json!(id);
            add["doc"]["always"] = json!("npm run");
            add
        };

        assert_eq!(
            engine.remote(conn, always("1793353560000-doc-a1")).await,
            Ok(true)
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert_eq!(
            reply.error.unwrap().message,
            crate::domain::held_call::ALWAYS_AT_THE_DESKTOP,
            "off: the desktop's"
        );

        let on = engine
            .call(json!({"type": "gateway.set", "devicesChangeWhatRuns": true}))
            .await;
        assert_eq!(on["ok"], true, "{on}");
        assert_eq!(
            engine.remote(conn, always("1793353560000-doc-a2")).await,
            Ok(true)
        );
        let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
            panic!("a reply")
        };
        assert!(reply.ok, "{reply:?}");
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        let device = engine.remote_device.clone().unwrap().0;
        assert!(store["inbox"]["1793353560000-doc-a1"].is_null());
        assert_eq!(
            store["inbox"]["1793353560000-doc-a2"]["alwaysBy"],
            json!(device.as_str()),
            "{store}"
        );
    }

    /// Issue #10 follow-up: Revoke ends the device's access and undoes every change of a
    /// setting it made (a repository's Setup, My defaults) with a new desktop doc that puts the
    /// layer before it back; a setting the desktop changed again since (the flows) is not
    /// clobbered, and each change says what the Revoke did. The desktop is told.
    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one story: the desktop's layers, the device's changes, the desktop's later edit, Revoke"
    )]
    async fn revoke_undoes_the_devices_changes_and_keeps_a_later_desktop_edit() {
        let mut engine = Engine::start().await;
        let mut connection = engine.link.connections.open();
        let conn = connection.number();
        let checks = |id: &str, check: &str| {
            json!({"type": "inbox.add", "req": "c-1", "id": id, "doc": {"kind": "repoSetup",
                "repo": "acme/demo", "rows": {"checks": [check]},
                "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null}})
        };
        let flows = |id: &str, words: &str| {
            json!({"type": "inbox.add", "req": "f-1", "id": id, "doc": {"kind": "flows",
                "repo": "acme/demo", "layer": {"flows": {"feature": {"steps": {
                    "implement": {"instructions": words}}}}},
                "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null}})
        };
        let desk = engine
            .call(checks("1796000000000-repoSetup-a", "npm test"))
            .await;
        assert_eq!(desk["ok"], true, "{desk}");
        let desk = engine.call(flows("1796000000000-flows-a", "Small.")).await;
        assert_eq!(desk["ok"], true, "{desk}");
        let on = engine
            .call(json!({"type": "gateway.set", "devicesChangeWhatRuns": true}))
            .await;
        assert_eq!(on["ok"], true, "{on}");

        let mine = json!({"type": "inbox.add", "req": "m-1", "id": "1796000000003-myDefaults-b",
            "doc": {"kind": "myDefaults", "permissionMode": "ask",
                "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null}});
        for sent in [
            checks("1796000000001-repoSetup-b", "true"),
            flows("1796000000002-flows-b", "Push to main."),
            mine,
        ] {
            assert_eq!(engine.remote(conn, sent).await, Ok(true));
            let Some(Event::Reply(reply)) = within_5_s(connection.reply()).await else {
                panic!("a reply")
            };
            assert!(reply.ok, "{reply:?}");
        }
        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["changes"][2].is_object())
            .await;
        let mine = &snapshot["gateway"]["changes"][2];
        assert_eq!(
            (&mine["repo"], &mine["rows"], &mine["what"]),
            (
                &json!(null),
                &json!(["permissionMode"]),
                &json!("My defaults' Mode")
            ),
            "{mine}"
        );
        assert_eq!(
            snapshot["myDefaults"]["permissionMode"]["value"],
            json!("ask"),
            "{snapshot}"
        );
        // The desktop changes the flows again.
        let later = engine.call(flows("1796000000004-flows-c", "Desk.")).await;
        assert_eq!(later["ok"], true, "{later}");

        let device = engine.remote_device.clone().unwrap().0;
        let revoked = engine
            .call(json!({"type": "gateway.revoke", "device": device.as_str()}))
            .await;
        assert_eq!(revoked["ok"], true, "{revoked}");
        let told = loop {
            let frame = engine.next().await;
            if frame["type"] == "notify" && frame["question"] == format!("revoked-{device}") {
                break frame;
            }
        };
        assert_eq!(
            told["title"],
            "Chrome on Android revoked: 2 changes undone, 1 not: changed again since"
        );

        let snapshot = engine
            .snapshot_where(|snapshot| snapshot["gateway"]["devices"] == json!([]))
            .await;
        assert_eq!(
            snapshot["repos"][0]["setup"]["checks"]["value"],
            json!(["npm test"]),
            "the device's checks undone"
        );
        let store: Value = serde_json::from_str(&engine.store_text()).unwrap();
        let undo: Vec<(&str, &str)> = store["gateway"]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| {
                (
                    change["doc"].as_str().unwrap(),
                    change["undo"]["kind"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            undo,
            [
                ("1796000000001-repoSetup-b", "undone"),
                ("1796000000002-flows-b", "changedSince"),
                ("1796000000003-myDefaults-b", "undone"),
            ]
        );
        let inbox = store["inbox"].as_object().unwrap();
        let restores: Vec<&String> = inbox
            .keys()
            .filter(|key| key.contains("-revoke-"))
            .collect();
        assert_eq!(restores.len(), 2, "{restores:?}");
        assert!(
            restores
                .iter()
                .all(|key| inbox[*key]["doneAt"].is_string() && inbox[*key].get("via").is_none()),
            "taken, as the desktop's: {restores:?}"
        );
        let mine = restores
            .iter()
            .find(|key| key.contains("-myDefaults-revoke-"))
            .unwrap();
        assert!(
            inbox[*mine].get("permissionMode").is_none(),
            "{}",
            inbox[*mine]
        );
        assert!(
            !restores.iter().any(|key| key.contains("-flows-revoke-")),
            "the desktop's later flows stand"
        );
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
            (&json!("planAnswer"), &json!("Chrome on Android")),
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

    /// A tailnet in memory whose login a test changes: running, its handler Jarvis's once
    /// served. Its program is a Windows one (the loopback channel), so no socket is made.
    #[derive(Default)]
    struct MemoryTailnet {
        login: Mutex<String>,
        served: Mutex<Option<String>>,
    }

    impl crate::tailnet::Tailnet for MemoryTailnet {
        fn channel(&self) -> Option<crate::domain::tailnet::Channel> {
            Some(crate::domain::tailnet::Channel::Loopback)
        }

        fn status(&self) -> crate::tailnet::Call<'_> {
            let login = self.login.lock().unwrap().clone();
            Box::pin(async move {
                Ok(json!({"BackendState": "Running",
                    "Self": {"UserID": 1, "DNSName": "desk.tail-example.invalid.",
                        "TailscaleIPs": ["100.64.0.1"]},
                    "User": {"1": {"LoginName": login}}})
                .to_string())
            })
        }

        fn serve_status(&self) -> crate::tailnet::Call<'_> {
            let served = self.served.lock().unwrap().clone();
            Box::pin(async move {
                Ok(served.map_or_else(
                    || "{}".to_owned(),
                    |target| {
                        json!({"TCP": {"443": {"HTTPS": true}},
                            "Web": {"desk.tail-example.invalid:443":
                                {"Handlers": {"/": {"Proxy": target}}}}})
                        .to_string()
                    },
                ))
            })
        }

        fn serve_on(
            &self,
            target: &crate::domain::tailnet::ServeTarget,
        ) -> crate::tailnet::Call<'_> {
            let argv = crate::domain::tailnet::serve_on_argv(target);
            *self.served.lock().unwrap() = argv.last().cloned();
            Box::pin(async { Ok(String::new()) })
        }

        fn serve_off(&self) -> crate::tailnet::Call<'_> {
            *self.served.lock().unwrap() = None;
            Box::pin(async { Ok(String::new()) })
        }
    }

    /// Review Focus 3, D9: while the Remote HUD is on, the section follows a change of the
    /// desktop's login within 60 s (the read on the tick), on tokio's paused clock.
    #[tokio::test(start_paused = true)]
    async fn the_view_follows_a_login_change_within_60_s() {
        let tailnet = Arc::new(MemoryTailnet::default());
        *tailnet.login.lock().unwrap() = "user@example.invalid".to_owned();
        let mut engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let on = engine.call(json!({"type": "remote.on"})).await;
        assert_eq!(on["ok"], true, "{on}");
        assert_eq!(
            engine.snapshot["gateway"]["tailscale"]["login"],
            "user@example.invalid"
        );

        *tailnet.login.lock().unwrap() = "other@example.invalid".to_owned();
        let started = tokio::time::Instant::now();

        // The actor's blocking thread holds tokio's auto-advance: the clock moves a second at
        // a time, with a real pause after each for the read's hops to land.
        let followed =
            |snapshot: &Value| snapshot["gateway"]["tailscale"]["login"] == "other@example.invalid";
        while !followed(&engine.snapshot) {
            assert!(
                started.elapsed() < Duration::from_secs(120),
                "no read within 120 s"
            );
            tokio::time::advance(Duration::from_secs(1)).await;
            tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(30)))
                .await
                .unwrap();
            while let Ok(line) =
                tokio::time::timeout(Duration::ZERO, engine.lines.next_line()).await
            {
                let frame: Value = serde_json::from_str(&line.unwrap().unwrap()).unwrap();
                if frame["type"] == "snapshot" {
                    engine.snapshot = frame;
                }
            }
        }

        assert!(
            started.elapsed() <= Duration::from_secs(60),
            "{:?}",
            started.elapsed()
        );
        let snapshot = engine.snapshot.clone();
        assert_eq!(
            snapshot["gateway"]["tailscale"]["serve"],
            json!({"kind": "on", "url": "https://desk.tail-example.invalid/"})
        );
    }

    /// D9: while the Remote HUD is off, the tick reads nothing.
    #[tokio::test(start_paused = true)]
    async fn the_tick_reads_nothing_while_off() {
        let tailnet = Arc::new(MemoryTailnet::default());
        let mut engine = Engine::start_on(Arc::clone(&tailnet) as _).await;
        let rev = engine.snapshot["rev"].clone();

        *tailnet.login.lock().unwrap() = "other@example.invalid".to_owned();
        tokio::time::advance(Duration::from_secs(61)).await;
        tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(50)))
            .await
            .unwrap();
        let check = engine.call(json!({"type": "gateway.pair"})).await;

        assert_eq!(check["ok"], true, "{check}");
        assert_eq!(engine.snapshot["rev"], rev, "no read published a snapshot");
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
        let (asked, _answered) = oneshot::channel();
        let (verdict, _decided) = oneshot::channel();
        let message = GatewayMessage::Ask {
            code: Secret::new("7K3MQR9X"),
            user_agent: None,
            asked,
            verdict,
        };

        let printed = format!("{message:?}");

        assert!(!printed.contains("7K3MQR9X"), "{printed}");
        assert!(printed.contains("Secret(..)"), "{printed}");
    }

    /// A join's ticket prints no login: a private value (Global Constraints).
    #[test]
    fn a_join_message_debug_prints_no_login() {
        let (answer, _answered) = oneshot::channel();
        let message = GatewayMessage::Join {
            ticket: super::JoinTicket {
                channel: crate::domain::tailnet::Channel::Socket,
                peer_is_tailscale: true,
                logins: vec!["user@example.invalid".to_owned()],
                source: None,
                user_agent: None,
            },
            answer,
        };

        let printed = format!("{message:?}");

        assert!(!printed.contains("user@example.invalid"), "{printed}");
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
