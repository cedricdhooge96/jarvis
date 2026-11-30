//! One WebSocket per browser at `/ws` (the socket's contract, `docs/hud-contract.md`).
//!
//! The upgrade passes the listener's state, the Origin rule and the socket limits. Then the
//! first message within [`FIRST_MESSAGE_WAIT`]: a token, a join or a pairing code; nothing more
//! until the shell's `hello` produced the first snapshot. User-flow P6 (Task 10): a join goes to
//! the actor as a `JoinTicket` (the way it came, whether its Unix socket peer is Tailscale's
//! process, and only on the Tailscale-only channel Tailscale's headers; [`Arrival`]) and pairs
//! by itself or closes `4403 not by itself`; a code goes to the actor and, when it is right,
//! makes a pairing ask: the socket says `asked`, leaves the unauthenticated count, and waits
//! for PAIR, DENY or its 10 minutes, telling the actor however the wait ends. Then the
//! snapshots and the socket's own
//! replies, written by the same [`Writer`] logic as stdout (its remote form: a snapshot without
//! the desktop's ssh aliases, P5-R16), each send cut once no byte of it
//! went out for [`SEND_WAIT`], and a ping every [`PING_EVERY`]: a socket from which no byte
//! came since the previous ping is closed (Ruling RB-23). A socket closes at once when its
//! device is revoked, when the listener goes, or when the router closed its queue, a send in
//! flight included.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{ConnectInfo, State};
use axum::http::header::USER_AGENT;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, MissedTickBehavior};

use super::traffic::{Peer, Traffic};
use super::{FIRST_MESSAGE_WAIT, Listening, PING_EVERY, SEND_WAIT, Slot, http};
use crate::domain::PAIRING_TTL_MS;
use crate::domain::tailnet::{Channel, peer_is_tailscale};
use crate::domain::{DeviceAuth, TokenHash};
use crate::protocol::{
    ErrorCode, Event, ProtocolError, Reply, Request, SEND_LIMIT, unread_request,
};
use crate::stdio::{
    Connection, FrameSink, GatewayPort, JoinTicket, Paired, Secret, Verdict, Writer,
};

/// How long a close frame may take before the socket is simply dropped.
const CLOSE_WAIT: Duration = Duration::from_secs(1);
/// The longest first message read: a token or a code and the protocol fit in far less. The
/// socket's own cap is [`SEND_LIMIT`], for an authenticated client's asset; nothing an
/// unauthenticated socket sends is parsed past this.
const FIRST_MESSAGE_LIMIT: usize = 4096;

/// `GET /ws`: the upgrade, when the listener is open, the Origin rule passes and a socket
/// slot is free; else `503` or `403`, before any socket exists.
pub(super) async fn upgrade(
    State(state): State<Arc<Listening>>,
    ConnectInfo(traffic): ConnectInfo<Traffic>,
    ConnectInfo(peer): ConnectInfo<Option<Peer>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if state.closed() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let dns_name = state.dns_name();
    if let Err(reason) =
        http::upgrade_allowed(&headers, state.port, state.channel, dns_name.as_deref())
    {
        tracing::warn!(
            reason,
            origin = %http::seen_header(&headers, "origin"),
            host = %http::seen_header(&headers, "host"),
            forwarded_host = %http::seen_header(&headers, "x-forwarded-host"),
            "an upgrade is refused"
        );
        return (StatusCode::FORBIDDEN, reason).into_response();
    }
    let Some(slot) = state.clients.slots.take() else {
        tracing::info!("an upgrade is refused: the gateway has no socket free");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let arrival = Arrival::of(&headers, state.channel, peer);
    // The slot moves into the socket's task, so a failed upgrade frees it too.
    upgrade
        .max_message_size(SEND_LIMIT)
        .max_frame_size(SEND_LIMIT)
        .on_upgrade(move |socket| serve(socket, state, slot, traffic, arrival))
}

/// The longest `User-Agent` kept for a device's name: the fixed lists need far less.
const USER_AGENT_LIMIT: usize = 512;

/// What an upgrade brought beside its socket, for a join and an ask (D1, D3, D6): the peer of
/// the Tailscale-only channel's socket, and the headers Tailscale set there. On the loopback
/// port no `Tailscale-*` or `X-Forwarded-For` header is read at all: there it neither admits
/// nor refuses.
#[derive(Debug, Default)]
pub(super) struct Arrival {
    peer: Option<Peer>,
    /// Each `Tailscale-User-Login` value (the channel's only); a value that is not text counts
    /// as one that names no login.
    logins: Vec<String>,
    /// The one address `X-Forwarded-For` names (the channel's only).
    source: Option<IpAddr>,
    /// The `User-Agent`, for the name alone.
    user_agent: Option<String>,
}

impl Arrival {
    fn of(headers: &HeaderMap, channel: Channel, peer: Option<Peer>) -> Self {
        let user_agent = headers
            .get(USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(|text| text.chars().take(USER_AGENT_LIMIT).collect());
        if channel != Channel::Socket {
            return Self {
                user_agent,
                ..Self::default()
            };
        }
        let logins = headers
            .get_all("tailscale-user-login")
            .iter()
            .map(|value| value.to_str().unwrap_or_default().to_owned())
            .collect();
        let mut forwarded = headers.get_all("x-forwarded-for").iter();
        let source = match (forwarded.next(), forwarded.next()) {
            (Some(value), None) => value
                .to_str()
                .ok()
                .and_then(|text| text.trim().parse::<IpAddr>().ok()),
            _ => None,
        };
        Self {
            peer,
            logins,
            source,
            user_agent,
        }
    }
}

async fn serve(
    mut socket: WebSocket,
    state: Arc<Listening>,
    mut slot: Slot,
    traffic: Traffic,
    arrival: Arrival,
) {
    if let Some(close) = session(&mut socket, &state, &mut slot, traffic, arrival).await {
        tracing::debug!(code = close.code, reason = %close.reason, "a socket closes");
        let frame = CloseFrame {
            code: close.code,
            reason: close.reason.into(),
        };
        let _ = tokio::time::timeout(CLOSE_WAIT, socket.send(Message::Close(Some(frame)))).await;
    }
}

/// Why the gateway closes a socket: its close code and reason (the contract's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Close {
    code: u16,
    reason: String,
}

impl Close {
    fn new(code: u16, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }

    /// `4400`: the tab speaks another protocol, or did not say a first message the gateway
    /// reads; the tab shows "reload".
    fn reload() -> Self {
        Self::new(4400, "reload")
    }

    /// `4401`: a bad or revoked token; the tab forgets it and shows the pair screen.
    fn token(reason: &str) -> Self {
        Self::new(4401, reason)
    }

    /// `4403`: the pairing was refused, the reason its text.
    fn pairing(reason: impl Into<String>) -> Self {
        Self::new(4403, reason)
    }

    /// `4403 not by itself`: a join that does not pair by itself (D3), whatever the reason, so
    /// a client learns nothing of the desktop's Tailscale; the tab shows the QR path.
    fn not_by_itself() -> Self {
        Self::pairing("not by itself")
    }

    /// `4408`: no first message in time.
    fn no_first_message() -> Self {
        Self::new(4408, "no first message")
    }

    /// The listener goes: the gateway was turned off or moved.
    fn away() -> Self {
        Self::new(close_code::AWAY, "the gateway closed")
    }

    /// The engine is stopping.
    fn engine_gone() -> Self {
        Self::new(close_code::ERROR, "the engine stopped")
    }

    /// The socket did not keep up: its replies' queue filled, or a send went out no further
    /// for [`SEND_WAIT`].
    fn too_slow() -> Self {
        Self::new(close_code::AGAIN, "too slow")
    }

    /// Nothing came from the socket since the previous ping: the client is gone.
    fn no_answer() -> Self {
        Self::new(close_code::AWAY, "no answer to a ping")
    }
}

/// What a socket reads, as the connection needs it: the next message, none once it ended.
pub(super) trait Incoming {
    async fn next_message(&mut self) -> Option<Message>;
}

/// What a socket sends.
pub(super) trait Outgoing {
    async fn send_message(&mut self, message: Message) -> Result<(), axum::Error>;
}

impl Incoming for WebSocket {
    async fn next_message(&mut self) -> Option<Message> {
        self.recv().await.and_then(Result::ok)
    }
}

impl Outgoing for WebSocket {
    async fn send_message(&mut self, message: Message) -> Result<(), axum::Error> {
        self.send(message).await
    }
}

/// The socket's life after the upgrade; what to close it with, none when the client went.
async fn session<S: Incoming + Outgoing + Send>(
    socket: &mut S,
    state: &Listening,
    slot: &mut Slot,
    traffic: Traffic,
    arrival: Arrival,
) -> Option<Close> {
    let mut open = state.open.clone();
    let first = tokio::select! {
        biased;
        _ = open.changed() => return Some(Close::away()),
        first = first_message(socket, FIRST_MESSAGE_WAIT) => first,
    };
    let first = match first {
        Ok(Some(first)) => first,
        Ok(None) => return None,
        Err(close) => return Some(close),
    };
    // Nothing reaches the actor, and no snapshot goes out, before the shell's `hello` made
    // the first one: with the gateway stored as on, this listener is up before it.
    let mut snapshots = state.clients.snapshots.clone();
    let greeted = tokio::select! {
        biased;
        _ = open.changed() => return Some(Close::away()),
        greeted = async { snapshots.wait_for(Option::is_some).await.map(|_| ()) } => greeted,
    };
    if greeted.is_err() {
        return Some(Close::engine_gone());
    }
    let device = match read_first(&first, state.clients.protocol) {
        Err(close) => return Some(close),
        Ok(First::Token(token)) => {
            let hash = TokenHash::of_text(token.expose());
            let known = state
                .clients
                .devices
                .borrow()
                .iter()
                .find(|device| device.hash == hash)
                .cloned();
            match known {
                Some(device) => device,
                None => return Some(Close::token("token")),
            }
        }
        Ok(First::Join) => match join(socket, state, arrival, &mut open).await {
            Ok(device) => device,
            Err(close) => return close,
        },
        Ok(First::Pair(code)) => {
            match ask(socket, state, slot, code, arrival.user_agent, &mut open).await {
                Ok(device) => device,
                Err(close) => return close,
            }
        }
    };
    slot.authenticate();
    // Counted until this function returns, however the socket ends.
    let _present = state.clients.presence.enter(device.id.clone());
    let connection = state.clients.connections.open();
    let stop = Stop {
        open,
        devices: state.clients.devices.clone(),
        queue: connection.closed(),
        device,
    };
    Device {
        connection,
        stop,
        writer: Writer::remote(snapshots),
        traffic,
    }
    .serve(socket, state)
    .await
}

/// The first message within `wait`, as text; none when the client went first.
///
/// # Errors
/// [`Close::no_first_message`] past `wait`, [`Close::reload`] for a binary one or one over
/// [`FIRST_MESSAGE_LIMIT`].
pub(super) async fn first_message(
    socket: &mut impl Incoming,
    wait: Duration,
) -> Result<Option<String>, Close> {
    let deadline = Instant::now() + wait;
    loop {
        let message = tokio::time::timeout_at(deadline, socket.next_message())
            .await
            .map_err(|_| Close::no_first_message())?;
        match message {
            None | Some(Message::Close(_)) => return Ok(None),
            Some(Message::Text(text)) if text.len() <= FIRST_MESSAGE_LIMIT => {
                return Ok(Some(text.to_string()));
            }
            Some(Message::Text(_) | Message::Binary(_)) => return Err(Close::reload()),
            Some(Message::Ping(_) | Message::Pong(_)) => {}
        }
    }
}

/// What a first message asks; its `Debug` prints neither secret ([`Secret`]).
#[derive(Debug, PartialEq, Eq)]
enum First {
    /// `{token, protocol}`: a paired device connects.
    Token(Secret),
    /// `{join: true, protocol}`: a browser with no token tries to pair by itself (D3).
    Join,
    /// `{pair, protocol}`: a browser sends the code of its pair address, or one typed (D5).
    Pair(Secret),
}

/// The first message read: the engine's protocol first ([`Close::reload`] for any other, or
/// none), then a token, a join or a code ([`Close::token`] for none of them).
fn read_first(text: &str, protocol: u32) -> Result<First, Close> {
    let value: Value = serde_json::from_str(text).map_err(|_| Close::reload())?;
    if value.get("protocol").and_then(Value::as_u64) != Some(u64::from(protocol)) {
        return Err(Close::reload());
    }
    if let Some(token) = value.get("token").and_then(Value::as_str) {
        return Ok(First::Token(Secret::new(token)));
    }
    if value.get("join").and_then(Value::as_bool) == Some(true) {
        return Ok(First::Join);
    }
    if let Some(code) = value.get("pair").and_then(Value::as_str) {
        return Ok(First::Pair(Secret::new(code)));
    }
    Err(Close::token("token"))
}

/// The pid `--tailscale-peer-pid`'s file names now (D1, debug only): read at each join, as the
/// fake's proxy writes its own when `serve` starts it.
async fn named_pid(state: &Listening) -> Option<i32> {
    let file = state.clients.peer_pid_file.as_ref()?;
    let text = tokio::fs::read_to_string(file).await.ok()?;
    text.trim().parse().ok()
}

/// Hands the actor a join (D3); when it pairs by itself, sends `paired` and returns the new
/// device. Anything else is `4403 not by itself`. `Err(None)` when the client went.
async fn join<S: Outgoing>(
    socket: &mut S,
    state: &Listening,
    arrival: Arrival,
    open: &mut watch::Receiver<()>,
) -> Result<DeviceAuth, Option<Close>> {
    let peer_is_tailscale = match arrival.peer {
        Some(peer) if state.channel == Channel::Socket => {
            peer_is_tailscale(peer.uid, state.own_uid, peer.pid, named_pid(state).await)
        }
        _ => false,
    };
    let ticket = JoinTicket {
        channel: state.channel,
        peer_is_tailscale,
        logins: arrival.logins,
        source: arrival.source,
        user_agent: arrival.user_agent,
    };
    let (answer, mut answered) = oneshot::channel();
    if !state.clients.port.join(ticket, answer).await {
        return Err(Some(Close::engine_gone()));
    }
    let answer = tokio::select! {
        biased;
        _ = open.changed() => {
            // As a PAIR that comes as the listener goes: an answer handed over is read here,
            // and its device forgotten.
            answered.close();
            if let Ok(Ok((_, id, _))) = answered.try_recv() {
                let _ = state.clients.port.revoke(id).await;
            }
            return Err(Some(Close::away()));
        }
        answer = &mut answered => answer,
    };
    match answer {
        Ok(Ok(device)) => deliver(socket, state, device).await,
        Ok(Err(refusal)) => {
            tracing::info!(?refusal, "a join does not pair by itself");
            Err(Some(Close::not_by_itself()))
        }
        Err(_) => Err(Some(Close::pairing("failed"))),
    }
}

/// Hands the actor the code (D5). A right one makes a pairing ask: the socket says `asked`,
/// leaves the unauthenticated count (at most [`MAX_ASKS`](crate::domain::MAX_ASKS) asks bound it), and waits for PAIR
/// or DENY for the ask's 10 minutes; PAIR sends `paired` and returns the new device. Every way
/// the wait ends tells the actor, so no ask outlives its socket. `Err(None)` when the client
/// went.
async fn ask<S: Incoming + Outgoing>(
    socket: &mut S,
    state: &Listening,
    slot: &mut Slot,
    code: Secret,
    user_agent: Option<String>,
    open: &mut watch::Receiver<()>,
) -> Result<DeviceAuth, Option<Close>> {
    let port = &state.clients.port;
    let (asked, mut answered) = oneshot::channel();
    let (verdict, mut decided) = oneshot::channel();
    if !port.ask(code, user_agent, asked, verdict).await {
        return Err(Some(Close::engine_gone()));
    }
    let answer = tokio::select! {
        biased;
        _ = open.changed() => {
            answered.close();
            if let Ok(Ok((id, _))) = answered.try_recv() {
                forget_paired(port, &mut decided).await;
                let _ = port.ask_ended(id).await;
            }
            return Err(Some(Close::away()));
        }
        answer = &mut answered => answer,
    };
    let (id, name) = match answer {
        Ok(Ok(asked)) => asked,
        Ok(Err(refusal)) => return Err(Some(Close::pairing(refusal.to_string()))),
        Err(_) => return Err(Some(Close::pairing("failed"))),
    };
    slot.authenticate();
    let ended = |close: Option<Close>| {
        let id = id.clone();
        async move {
            let _ = port.ask_ended(id).await;
            Err::<DeviceAuth, _>(close)
        }
    };
    let message = json!({"type": "asked", "ask": id.as_str(), "name": name.as_str()}).to_string();
    match tokio::time::timeout(
        SEND_WAIT,
        socket.send_message(Message::Text(message.into())),
    )
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(_)) => return ended(None).await,
        Err(_) => return ended(Some(Close::too_slow())).await,
    }
    let deadline = Instant::now() + ASK_WAIT;
    loop {
        tokio::select! {
            biased;
            _ = open.changed() => {
                forget_paired(port, &mut decided).await;
                return ended(Some(Close::away())).await;
            }
            verdict = &mut decided => return match verdict {
                Ok(Verdict::Paired(device)) => deliver(socket, state, device).await,
                Ok(Verdict::Denied) => Err(Some(Close::pairing("denied"))),
                // The ask ended at the engine: a new start of the gateway, `remote.off`.
                Err(_) => Err(Some(Close::away())),
            },
            () = tokio::time::sleep_until(deadline) => {
                forget_paired(port, &mut decided).await;
                return ended(Some(Close::pairing("expired"))).await;
            }
            message = socket.next_message() => {
                if matches!(message, None | Some(Message::Close(_))) {
                    forget_paired(port, &mut decided).await;
                    return ended(None).await;
                }
            }
        }
    }
}

/// How long a socket waits for PAIR on its ask: as long as the ask lives (D15).
const ASK_WAIT: Duration = Duration::from_millis(PAIRING_TTL_MS.unsigned_abs());

/// Closes the verdict's way, so the actor sees nobody take a PAIR from now on and forgets the
/// device itself; a PAIR already handed over is read here and its device forgotten (RB-26).
async fn forget_paired(port: &GatewayPort, decided: &mut oneshot::Receiver<Verdict>) {
    decided.close();
    if let Ok(Verdict::Paired((_, id, _))) = decided.try_recv() {
        let _ = port.revoke(id).await;
    }
}

/// Sends a device that just paired its token, `{"type": "paired", "token", "name"}`, and
/// returns it; a token that did not reach the socket has the actor forget the device (RB-26).
async fn deliver<S: Outgoing>(
    socket: &mut S,
    state: &Listening,
    (token, id, name): Paired,
) -> Result<DeviceAuth, Option<Close>> {
    let message =
        json!({"type": "paired", "token": token.as_str(), "name": name.as_str()}).to_string();
    let unsent = match tokio::time::timeout(
        SEND_WAIT,
        socket.send_message(Message::Text(message.into())),
    )
    .await
    {
        Ok(Ok(())) => None,
        Ok(Err(_)) => Some(None),
        Err(_) => Some(Some(Close::too_slow())),
    };
    if let Some(ended) = unsent {
        // The token did not reach the socket, so nobody holds it: the device it would sign in
        // is forgotten, through the actor as every change is (RB-26). A gone actor forgets
        // nothing more anyway.
        tracing::info!(device = %id, "a device's token did not reach its socket");
        let _ = state.clients.port.revoke(id).await;
        return Err(ended);
    }
    tracing::info!(device = %id, "a device paired over the gateway");
    Ok(DeviceAuth {
        hash: token.hash(),
        id,
        name,
    })
}

/// What closes a device's socket at once, whatever it is doing.
pub(super) struct Stop {
    /// The listener's; closed when it goes.
    open: watch::Receiver<()>,
    devices: watch::Receiver<Arc<[DeviceAuth]>>,
    /// The connection's reply queue's; closed when the router closed it (Ruling RB-5).
    queue: watch::Receiver<()>,
    device: DeviceAuth,
}

impl Stop {
    /// Resolves when the socket must close: the listener went, the router closed its queue
    /// (it filled), or the device left the devices `watch` (revoked).
    async fn signalled(&mut self) -> Close {
        loop {
            if !self.present() {
                return Close::token("revoked");
            }
            tokio::select! {
                biased;
                _ = self.open.changed() => return Close::away(),
                _ = self.queue.changed() => return Close::too_slow(),
                changed = self.devices.changed() => {
                    if changed.is_err() {
                        return Close::engine_gone();
                    }
                }
            }
        }
    }

    fn present(&mut self) -> bool {
        self.devices.borrow_and_update().contains(&self.device)
    }
}

/// A device's socket, past its first message.
struct Device {
    connection: Connection,
    stop: Stop,
    writer: Writer,
    /// Its connection's bytes: a send's progress, and a ping's answer.
    traffic: Traffic,
}

impl Device {
    async fn serve<S: Incoming + Outgoing + Send>(
        mut self,
        socket: &mut S,
        state: &Listening,
    ) -> Option<Close> {
        let id = self.stop.device.id.clone();
        if !state.clients.port.seen(id.clone()).await {
            return Some(Close::engine_gone());
        }
        if let Err(ended) = self.write(socket, None).await {
            return ended;
        }
        // The first ping one interval in, and no burst after a long send: a tick missed while
        // a send ran comes once, late.
        let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut read_at_ping: Option<u64> = None;
        loop {
            tokio::select! {
                biased;
                close = self.stop.signalled() => return Some(close),
                reply = self.connection.reply() => {
                    // The `Stop` tells the router's close first; this is a backstop.
                    let Some(reply) = reply else {
                        return Some(Close::too_slow());
                    };
                    if let Err(ended) = self.write(socket, Some(&reply)).await {
                        return ended;
                    }
                }
                changed = self.writer.snapshots.changed() => {
                    if changed.is_err() {
                        return Some(Close::engine_gone());
                    }
                    if let Err(ended) = self.write(socket, None).await {
                        return ended;
                    }
                }
                message = socket.next_message() => {
                    let refused = match message {
                        None | Some(Message::Close(_)) => return None,
                        Some(Message::Text(text)) => match self.forward(state, &text).await {
                            Ok(refused) => refused,
                            Err(close) => return Some(close),
                        },
                        Some(Message::Binary(_)) => {
                            Some(refusal(None, ErrorCode::Protocol, "a frame is JSON text"))
                        }
                        Some(Message::Ping(_) | Message::Pong(_)) => None,
                    };
                    if let Some(refused) = refused
                        && let Err(ended) = self.write(socket, Some(&refused)).await
                    {
                        return ended;
                    }
                }
                // Last: whatever the socket said meanwhile is read first, a pong held back by a
                // long send included. The tick asks the bytes, not the frames, so a large upload
                // that is still coming counts as an answer.
                _ = ping.tick() => {
                    let read = self.traffic.read();
                    if read_at_ping == Some(read) {
                        return Some(Close::no_answer());
                    }
                    read_at_ping = Some(read);
                    let pinged = send_within(
                        socket,
                        &mut self.stop,
                        &self.traffic,
                        SEND_WAIT,
                        Message::Ping(Bytes::new()),
                    )
                    .await;
                    if let Err(ended) = pinged {
                        return ended;
                    }
                }
            }
        }
    }

    /// Hands a client's request to the port, which admits, stamps and renames it; the reply
    /// the gateway sends itself when the request is not read or refused (`ok: false`,
    /// `rev: 0`). `Err` when the engine is gone.
    async fn forward(&mut self, state: &Listening, text: &str) -> Result<Option<Event>, Close> {
        // One parse for a request, the common case; a second only to recover `req` for the
        // refusal of one that is not.
        let request = match serde_json::from_str::<Request>(text) {
            Ok(request) => request,
            Err(error) => return Ok(Some(not_a_request(text, &error))),
        };
        let req = Some(request.req().to_owned());
        let port = &state.clients.port;
        let device = &self.stop.device;
        match port
            .request(self.connection.number(), &device.id, &device.name, request)
            .await
        {
            Err(refused) => Ok(Some(refusal(req, refused.code, &refused.message))),
            Ok(true) => {
                if port.seen(device.id.clone()).await {
                    Ok(None)
                } else {
                    Err(Close::engine_gone())
                }
            }
            Ok(false) => Err(Close::engine_gone()),
        }
    }

    /// Writes the newest snapshot not yet written, then `event`; `Err` with what ends the
    /// socket when a frame could not go.
    async fn write<S: Outgoing + Send>(
        &mut self,
        socket: &mut S,
        event: Option<&Event>,
    ) -> Result<(), Option<Close>> {
        let mut sink = SocketSink {
            socket,
            stop: &mut self.stop,
            traffic: &self.traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        let written = match event {
            None => self.writer.write_newest_snapshot(&mut sink).await,
            Some(event) => {
                let snapshot = self.writer.write_newest_snapshot(&mut sink).await;
                match snapshot {
                    Ok(()) => self.writer.write(&mut sink, event).await,
                    Err(error) => Err(error),
                }
            }
        };
        written.map_err(|_| sink.ended)
    }
}

/// The refusal of a frame that is not a request: under its `req` when it is a JSON object
/// that names one; `invalid` for a request of a known type whose fields do not read
/// ([`unread_request`]).
fn not_a_request(text: &str, error: &serde_json::Error) -> Event {
    match serde_json::from_str::<Value>(text) {
        Ok(value) => {
            let req = value.get("req").and_then(Value::as_str).map(str::to_owned);
            let unread = unread_request(&value, error);
            refusal(req, unread.code, &unread.message)
        }
        Err(error) => refusal(None, ErrorCode::Protocol, &format!("not JSON: {error}")),
    }
}

/// A reply the gateway makes itself: `ok: false` at `rev: 0`.
fn refusal(req: Option<String>, code: ErrorCode, message: &str) -> Event {
    Event::Reply(Reply {
        req,
        ok: false,
        rev: 0,
        result: None,
        error: Some(ProtocolError {
            code,
            message: message.to_owned(),
        }),
    })
}

/// A socket as a [`FrameSink`]: each frame a text message sent by [`send_within`].
pub(super) struct SocketSink<'a, S> {
    socket: &'a mut S,
    stop: &'a mut Stop,
    traffic: &'a Traffic,
    wait: Duration,
    /// What ends the socket once a frame did not go; none when the client went.
    ended: Option<Close>,
}

impl<S: Outgoing + Send> FrameSink for SocketSink<'_, S> {
    async fn send_frame(&mut self, frame: String) -> io::Result<()> {
        let message = Message::Text(frame.into());
        match send_within(self.socket, self.stop, self.traffic, self.wait, message).await {
            Ok(()) => Ok(()),
            Err(ended) => {
                self.ended = ended;
                Err(io::Error::other("the socket stopped"))
            }
        }
    }
}

/// Sends `message`, raced against the [`Stop`], so a stalled send never holds a revoke or an
/// unbind up, and cut once no byte went out for a whole `wait` (Ruling RB-23: an idle bound, not
/// a whole frame's, so a 20 MiB asset on a slow link goes through). A send is checked once per
/// `wait`, so one that stalls ends between one and two `wait`s after its last byte.
///
/// # Errors
/// What ends the socket: the [`Stop`]'s close, [`Close::too_slow`], or none when the client went.
async fn send_within<S: Outgoing>(
    socket: &mut S,
    stop: &mut Stop,
    traffic: &Traffic,
    wait: Duration,
    message: Message,
) -> Result<(), Option<Close>> {
    let mut sending = std::pin::pin!(socket.send_message(message));
    let mut written = traffic.written();
    loop {
        tokio::select! {
            biased;
            close = stop.signalled() => return Err(Some(close)),
            sent = &mut sending => return sent.map_err(|_| None),
            () = tokio::time::sleep(wait) => {
                let now = traffic.written();
                if now == written {
                    return Err(Some(Close::too_slow()));
                }
                written = now;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use axum::extract::ws::Message;
    use tokio::sync::watch;

    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{
        Arrival, Close, Device, First, FrameSink as _, Incoming, Outgoing, SocketSink, Stop, ask,
        deliver, first_message, join, read_first,
    };
    use crate::domain::tailnet::{Channel, JoinRefusal};
    use crate::domain::{AskId, DeviceAuth, DeviceId, DeviceName, PairRefusal, Token, TokenHash};
    use crate::gateway::traffic::{Peer, Traffic};
    use crate::gateway::{Clients, FIRST_MESSAGE_WAIT, Listening, PING_EVERY, SEND_WAIT, Slots};
    use crate::protocol::PROTOCOL_VERSION;
    use crate::stdio::{
        Connections, GatewayMessage, GatewayPort, Published, Secret, Verdict, Writer,
    };

    /// A socket that never says or takes anything.
    struct Silent;

    impl Incoming for Silent {
        async fn next_message(&mut self) -> Option<Message> {
            std::future::pending().await
        }
    }

    impl Outgoing for Silent {
        async fn send_message(&mut self, _message: Message) -> Result<(), axum::Error> {
            std::future::pending().await
        }
    }

    fn device() -> DeviceAuth {
        DeviceAuth {
            id: DeviceId::from_bytes([1; 8]),
            name: DeviceName::new("Pixel 9").unwrap(),
            hash: TokenHash::of_text("token"),
        }
    }

    /// What a test holds of a [`Stop`]: the listener, the devices and the reply queue.
    struct Held {
        open: watch::Sender<()>,
        devices: watch::Sender<Arc<[DeviceAuth]>>,
        queue: watch::Sender<()>,
    }

    fn stop() -> (Stop, Held) {
        let (open, open_rx) = watch::channel(());
        let (devices, devices_rx) = watch::channel(Arc::from(vec![device()]));
        let (queue, queue_rx) = watch::channel(());
        let stop = Stop {
            open: open_rx,
            devices: devices_rx,
            queue: queue_rx,
            device: device(),
        };
        (
            stop,
            Held {
                open,
                devices,
                queue,
            },
        )
    }

    /// Tokio's paused clock: the 10 s pass without a real wait.
    #[tokio::test(start_paused = true)]
    async fn no_first_message_in_10_s_closes_4408() {
        let started = tokio::time::Instant::now();

        let first = first_message(&mut Silent, FIRST_MESSAGE_WAIT).await;

        assert_eq!(first.unwrap_err().code, 4408);
        assert_eq!(started.elapsed(), Duration::from_secs(10));
    }

    /// Tokio's paused clock: a socket that takes no byte of a frame for 30 s is too slow. This
    /// is what keeps a socket that never reads from holding its slot (the router's queue of 8
    /// already keeps it from holding the engine, Ruling RB-5).
    #[tokio::test(start_paused = true)]
    async fn a_frame_not_taken_in_30_s_ends_the_socket() {
        let (mut stop, _held) = stop();
        let mut socket = Silent;
        let traffic = Traffic::default();
        let mut sink = SocketSink {
            socket: &mut socket,
            stop: &mut stop,
            traffic: &traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        let started = tokio::time::Instant::now();

        assert!(sink.send_frame("{}".to_owned()).await.is_err());

        assert_eq!(sink.ended, Some(Close::too_slow()));
        assert_eq!(started.elapsed(), Duration::from_secs(30));
    }

    /// A socket whose send takes a byte every 10 s, as a slow phone takes a 20 MiB asset.
    struct Trickle {
        traffic: Traffic,
        /// How long the bytes keep going out; the send ends then.
        for_how_long: Duration,
        /// Whether the send then ends, or stalls with no byte more.
        ends: bool,
    }

    impl Outgoing for Trickle {
        async fn send_message(&mut self, _message: Message) -> Result<(), axum::Error> {
            let until = tokio::time::Instant::now() + self.for_how_long;
            while tokio::time::Instant::now() < until {
                tokio::time::sleep(Duration::from_secs(10)).await;
                self.traffic.add_written(1024);
            }
            if !self.ends {
                std::future::pending::<()>().await;
            }
            Ok(())
        }
    }

    /// Ruling RB-23: the send's deadline is idle time. A frame that keeps going out for five
    /// minutes is sent whole, where a whole-frame deadline closed the socket at 30 s.
    #[tokio::test(start_paused = true)]
    async fn a_large_frame_that_keeps_going_out_is_sent_whole() {
        let (mut stop, _held) = stop();
        let traffic = Traffic::default();
        let mut socket = Trickle {
            traffic: traffic.clone(),
            for_how_long: Duration::from_secs(300),
            ends: true,
        };
        let mut sink = SocketSink {
            socket: &mut socket,
            stop: &mut stop,
            traffic: &traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        let started = tokio::time::Instant::now();

        assert!(sink.send_frame("{}".to_owned()).await.is_ok());

        assert_eq!(started.elapsed(), Duration::from_secs(300));
    }

    /// A send that stops going out is cut between one and two waits after its last byte.
    #[tokio::test(start_paused = true)]
    async fn a_send_that_stops_going_out_ends_the_socket() {
        let (mut stop, _held) = stop();
        let traffic = Traffic::default();
        let mut socket = Trickle {
            traffic: traffic.clone(),
            for_how_long: Duration::from_secs(45),
            ends: false,
        };
        let mut sink = SocketSink {
            socket: &mut socket,
            stop: &mut stop,
            traffic: &traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        let started = tokio::time::Instant::now();

        assert!(sink.send_frame("{}".to_owned()).await.is_err());

        assert_eq!(sink.ended, Some(Close::too_slow()));
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_secs(50) + SEND_WAIT
                && elapsed <= Duration::from_secs(50) + 2 * SEND_WAIT,
            "{elapsed:?}"
        );
    }

    /// A phone past its first message: it says nothing on its own and takes every frame; each
    /// ping it is sent is counted, and answered with a pong's bytes when it `answers`.
    struct Phone {
        traffic: Traffic,
        answers: bool,
        pings: Arc<AtomicUsize>,
    }

    impl Incoming for Phone {
        async fn next_message(&mut self) -> Option<Message> {
            std::future::pending().await
        }
    }

    impl Outgoing for Phone {
        fn send_message(
            &mut self,
            message: Message,
        ) -> impl Future<Output = Result<(), axum::Error>> {
            if matches!(message, Message::Ping(_)) {
                self.pings.fetch_add(1, Ordering::SeqCst);
                if self.answers {
                    self.traffic.add_read(2);
                }
            }
            std::future::ready(Ok(()))
        }
    }

    /// A listener's state over no actor, and a device's socket on it; the snapshots' sender
    /// beside the [`Held`] ones, kept for the socket's life.
    fn device_on_a_listener(
        traffic: Traffic,
    ) -> (Listening, Device, (Held, watch::Sender<Published>)) {
        device_on_a_listener_to(GatewayPort::detached(), traffic)
    }

    /// [`device_on_a_listener`], the listener's clients on `port`.
    fn device_on_a_listener_to(
        port: GatewayPort,
        traffic: Traffic,
    ) -> (Listening, Device, (Held, watch::Sender<Published>)) {
        let (stop, held) = stop();
        let (snapshots, snapshots_rx) = watch::channel(None);
        let connections = Arc::new(Connections::default());
        let state = Listening {
            port: 18765,
            channel: crate::domain::tailnet::Channel::Loopback,
            own_uid: None,
            root: PathBuf::new(),
            clients: Clients {
                port,
                devices: held.devices.subscribe(),
                snapshots: snapshots_rx.clone(),
                connections: Arc::clone(&connections),
                slots: Arc::new(Slots::default()),
                presence: Arc::default(),
                protocol: PROTOCOL_VERSION,
                peer_pid_file: None,
            },
            open: held.open.subscribe(),
        };
        let device = Device {
            connection: connections.open(),
            stop,
            writer: Writer::remote(snapshots_rx),
            traffic,
        };
        (state, device, (held, snapshots))
    }

    /// Ruling RB-23: a phone gone without a FIN answers no ping; its socket closes at the
    /// second ping's time, 50 s in, and gives its slot back.
    #[tokio::test(start_paused = true)]
    async fn a_socket_that_answers_no_ping_is_closed_at_the_next_one() {
        let traffic = Traffic::default();
        let pings = Arc::new(AtomicUsize::new(0));
        let mut phone = Phone {
            traffic: traffic.clone(),
            answers: false,
            pings: Arc::clone(&pings),
        };
        let (state, device, _held) = device_on_a_listener(traffic);
        let started = tokio::time::Instant::now();

        let closed = device.serve(&mut phone, &state).await;

        assert_eq!(closed, Some(Close::no_answer()));
        assert_eq!(started.elapsed(), 2 * PING_EVERY);
        assert_eq!(pings.load(Ordering::SeqCst), 1);
    }

    /// A phone that answers each ping keeps its socket, ten minutes and on.
    #[tokio::test(start_paused = true)]
    async fn a_socket_that_answers_each_ping_stays_open() {
        let traffic = Traffic::default();
        let pings = Arc::new(AtomicUsize::new(0));
        let mut phone = Phone {
            traffic: traffic.clone(),
            answers: true,
            pings: Arc::clone(&pings),
        };
        let (state, device, _held) = device_on_a_listener(traffic);

        let served =
            tokio::time::timeout(Duration::from_secs(601), device.serve(&mut phone, &state)).await;

        assert!(served.is_err(), "the socket closed: {served:?}");
        assert_eq!(pings.load(Ordering::SeqCst), 24);
    }

    /// A revoke closes the socket at once, a stalled send or not.
    #[tokio::test(start_paused = true)]
    async fn a_revoke_ends_a_stalled_send_at_once() {
        let (mut stop, held) = stop();
        let mut socket = Silent;
        let traffic = Traffic::default();
        let mut sink = SocketSink {
            socket: &mut socket,
            stop: &mut stop,
            traffic: &traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        let started = tokio::time::Instant::now();
        held.devices.send_replace(Arc::from(Vec::new()));

        assert!(sink.send_frame("{}".to_owned()).await.is_err());

        assert_eq!(sink.ended.map(|close| close.code), Some(4401));
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    /// Turning the gateway off closes the socket at once, a stalled send or not.
    #[tokio::test(start_paused = true)]
    async fn an_unbind_ends_a_stalled_send_at_once() {
        let (mut stop, held) = stop();
        let mut socket = Silent;
        let traffic = Traffic::default();
        let mut sink = SocketSink {
            socket: &mut socket,
            stop: &mut stop,
            traffic: &traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        drop(held.open);

        assert!(sink.send_frame("{}".to_owned()).await.is_err());

        assert_eq!(sink.ended, Some(Close::away()));
    }

    /// Ruling RB-5: the router closed the queue (it filled): the socket closes at once, a
    /// stalled send or not, rather than after the 30 s send wait.
    #[tokio::test(start_paused = true)]
    async fn a_full_queue_ends_a_stalled_send_at_once() {
        let (mut stop, held) = stop();
        let mut socket = Silent;
        let traffic = Traffic::default();
        let mut sink = SocketSink {
            socket: &mut socket,
            stop: &mut stop,
            traffic: &traffic,
            wait: SEND_WAIT,
            ended: None,
        };
        let started = tokio::time::Instant::now();
        drop(held.queue);

        assert!(sink.send_frame("{}".to_owned()).await.is_err());

        assert_eq!(sink.ended, Some(Close::too_slow()));
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    /// A socket that says one message, then nothing.
    struct Says(Option<Message>);

    impl Incoming for Says {
        async fn next_message(&mut self) -> Option<Message> {
            match self.0.take() {
                Some(message) => Some(message),
                None => std::future::pending().await,
            }
        }
    }

    /// An unauthenticated socket's first message is never parsed past a few KiB, though the
    /// socket's cap is `SEND_LIMIT` (for an authenticated client's 20 MiB asset).
    #[tokio::test]
    async fn a_first_message_over_4_kib_closes_4400_unread() {
        let long = format!(
            r#"{{"token": "{}", "protocol": {PROTOCOL_VERSION}}}"#,
            "a".repeat(4096)
        );
        let mut socket = Says(Some(Message::Text(long.into())));

        let first = first_message(&mut socket, FIRST_MESSAGE_WAIT).await;

        assert_eq!(first.unwrap_err().code, 4400);
    }

    #[test]
    fn a_first_message_names_the_protocol_then_a_token_or_a_code() {
        let v = PROTOCOL_VERSION;
        assert_eq!(
            read_first(&format!(r#"{{"token": "ab", "protocol": {v}}}"#), v),
            Ok(First::Token(Secret::new("ab")))
        );
        assert_eq!(
            read_first(&format!(r#"{{"pair": "ABCD2345", "protocol": {v}}}"#), v),
            Ok(First::Pair(Secret::new("ABCD2345")))
        );
        assert_eq!(
            read_first(&format!(r#"{{"join": true, "protocol": {v}}}"#), v),
            Ok(First::Join)
        );
        assert_eq!(
            read_first(&format!(r#"{{"join": false, "protocol": {v}}}"#), v)
                .unwrap_err()
                .code,
            4401
        );
        for reload in [
            format!(r#"{{"token": "ab", "protocol": {}}}"#, v - 1),
            r#"{"token": "ab"}"#.to_owned(),
            format!(r#"{{"token": "ab", "protocol": "{v}"}}"#),
            "not json".to_owned(),
        ] {
            assert_eq!(read_first(&reload, v).unwrap_err().code, 4400, "{reload}");
        }
        assert_eq!(
            read_first(&format!(r#"{{"protocol": {v}}}"#), v)
                .unwrap_err()
                .code,
            4401
        );
    }

    /// Review Focus 5: a P5 tab (protocol 11) that comes back to a P6 engine, with its token,
    /// its code or a join, gets `4400` and reloads into the new HUD, its token kept.
    #[test]
    fn a_protocol_11_first_message_closes_4400() {
        for first in [
            r#"{"token": "ab", "protocol": 11}"#,
            r#"{"pair": "ABCD2345", "protocol": 11}"#,
            r#"{"join": true, "protocol": 11}"#,
        ] {
            let close = read_first(first, PROTOCOL_VERSION).unwrap_err();
            assert_eq!(
                (close.code, close.reason.as_str()),
                (4400, "reload"),
                "{first}"
            );
        }
    }

    /// A token or a code read from a first message never shows in a log line.
    #[test]
    fn a_first_message_debug_prints_no_token_nor_code() {
        let v = PROTOCOL_VERSION;
        let token = "f".repeat(64);
        let first = read_first(&format!(r#"{{"token": "{token}", "protocol": {v}}}"#), v);
        let code = read_first(&format!(r#"{{"pair": "7K3MQR9X", "protocol": {v}}}"#), v);

        let printed = format!("{first:?} {code:?}");

        assert!(!printed.contains(&token), "{printed}");
        assert!(!printed.contains("7K3MQR9X"), "{printed}");
    }

    /// A socket that is gone: every send fails.
    struct Gone;

    impl Outgoing for Gone {
        fn send_message(
            &mut self,
            _message: Message,
        ) -> impl Future<Output = Result<(), axum::Error>> {
            std::future::ready(Err(axum::Error::new(std::io::Error::other(
                "the socket is gone",
            ))))
        }
    }

    impl Incoming for Gone {
        fn next_message(&mut self) -> impl Future<Output = Option<Message>> {
            std::future::ready(None)
        }
    }

    /// A phone that takes every frame and keeps its text frames, and says nothing, or ends at
    /// once after its first frame went out when it `leaves`.
    #[derive(Default)]
    struct Recorder {
        sent: Vec<String>,
        leaves: bool,
    }

    impl Incoming for Recorder {
        async fn next_message(&mut self) -> Option<Message> {
            if self.leaves && !self.sent.is_empty() {
                return None;
            }
            std::future::pending().await
        }
    }

    impl Outgoing for Recorder {
        fn send_message(
            &mut self,
            message: Message,
        ) -> impl Future<Output = Result<(), axum::Error>> {
            if let Message::Text(text) = message {
                self.sent.push(text.to_string());
            }
            std::future::ready(Ok(()))
        }
    }

    /// What the actor does with an ask in these tests, once it said `asked`.
    #[derive(Debug, Clone, Copy)]
    enum Then {
        /// PAIR.
        Pair,
        /// DENY.
        Deny,
        /// Nothing: the ask waits.
        Wait,
        /// The ask ends at the engine (a new start, `remote.off`): its verdict's sender goes.
        End,
        /// PAIR, as the listener goes.
        PairAsTheListenerGoes,
    }

    fn the_ask() -> AskId {
        AskId::from_bytes([3; 8])
    }

    fn safari() -> DeviceName {
        DeviceName::new("Safari on iPhone").unwrap()
    }

    fn just_paired() -> (Token, DeviceId, DeviceName) {
        (
            Token::from_bytes([7; 32]),
            DeviceId::from_bytes([2; 8]),
            safari(),
        )
    }

    /// Sends a code over `socket` to an actor that refuses it with `refusal`, or makes an ask
    /// and does `then`; what the gateway told the actor after the code, and how the ask ended.
    async fn ask_over<S: Incoming + Outgoing>(
        socket: &mut S,
        refusal: Option<PairRefusal>,
        then: Then,
    ) -> (Vec<GatewayMessage>, Result<DeviceAuth, Option<Close>>) {
        let (port, mut heard) = GatewayPort::recording();
        let (state, _device, (held, _snapshots)) =
            device_on_a_listener_to(port, Traffic::default());
        let Held {
            open: listener,
            devices: _devices,
            queue: _queue,
        } = held;
        let actor = tokio::spawn(async move {
            let Some(GatewayMessage::Ask { asked, verdict, .. }) = heard.recv().await else {
                panic!("no code reached the actor");
            };
            let mut listener = Some(listener);
            let mut waiting = None;
            if let Some(refusal) = refusal {
                asked.send(Err(refusal)).unwrap();
            } else {
                asked.send(Ok((the_ask(), safari()))).unwrap();
                match then {
                    Then::Pair => verdict.send(Verdict::Paired(just_paired())).unwrap(),
                    Then::Deny => verdict.send(Verdict::Denied).unwrap(),
                    Then::Wait => waiting = Some(verdict),
                    Then::End => drop(verdict),
                    Then::PairAsTheListenerGoes => {
                        verdict.send(Verdict::Paired(just_paired())).unwrap();
                        listener = None;
                    }
                }
            }
            let mut told = Vec::new();
            while let Some(message) = heard.recv().await {
                told.push(message);
            }
            drop((listener, waiting));
            told
        });
        let mut slot = state.clients.slots.take().unwrap();
        let mut open = state.open.clone();

        let asked = ask(
            socket,
            &state,
            &mut slot,
            Secret::new("ABCD2345"),
            None,
            &mut open,
        )
        .await;

        drop(state);
        (actor.await.unwrap(), asked)
    }

    /// D5, D15: a right code says `asked` with the ask and the name; PAIR sends the token and
    /// the name, and the socket goes on as the new device's.
    #[tokio::test(start_paused = true)]
    async fn a_right_code_says_asked_and_pair_sends_the_token() {
        let mut phone = Recorder::default();

        let (told, asked) = ask_over(&mut phone, None, Then::Pair).await;

        assert_eq!(asked.unwrap().id, DeviceId::from_bytes([2; 8]));
        let sent: Vec<serde_json::Value> = phone
            .sent
            .iter()
            .map(|text| serde_json::from_str(text).unwrap())
            .collect();
        assert_eq!(
            sent,
            [
                serde_json::json!({"type": "asked", "ask": the_ask().as_str(),
                    "name": "Safari on iPhone"}),
                serde_json::json!({"type": "paired", "token": "07".repeat(32),
                    "name": "Safari on iPhone"}),
            ]
        );
        assert!(told.is_empty(), "{told:?}");
    }

    /// D15: DENY closes the asking socket `4403 denied`.
    #[tokio::test(start_paused = true)]
    async fn deny_closes_the_asking_socket_4403_denied() {
        let (told, asked) = ask_over(&mut Recorder::default(), None, Then::Deny).await;

        assert_eq!(asked.unwrap_err(), Some(Close::pairing("denied")));
        assert!(told.is_empty(), "{told:?}");
    }

    /// D15: an ask waits its 10 minutes for PAIR, then the socket closes `4403 expired` and the
    /// actor hears of it.
    #[tokio::test(start_paused = true)]
    async fn an_ask_ends_after_ten_minutes() {
        let started = tokio::time::Instant::now();

        let (told, asked) = ask_over(&mut Recorder::default(), None, Then::Wait).await;

        assert_eq!(asked.unwrap_err(), Some(Close::pairing("expired")));
        assert_eq!(started.elapsed(), Duration::from_secs(600));
        assert!(
            matches!(told.as_slice(), [GatewayMessage::AskEnded(id)] if *id == the_ask()),
            "{told:?}"
        );
    }

    /// D15: a socket that goes while its ask waits ends the ask.
    #[tokio::test(start_paused = true)]
    async fn an_ask_ends_when_its_socket_closes() {
        let mut leaves = Recorder {
            leaves: true,
            ..Recorder::default()
        };

        let (told, asked) = ask_over(&mut leaves, None, Then::Wait).await;

        assert_eq!(asked.unwrap_err(), None);
        assert!(
            matches!(told.as_slice(), [GatewayMessage::AskEnded(id)] if *id == the_ask()),
            "{told:?}"
        );
    }

    /// An ask the engine ended (a new start, `remote.off`) closes its socket as the gateway's.
    #[tokio::test(start_paused = true)]
    async fn an_ask_the_engine_ended_closes_its_socket() {
        let (_, asked) = ask_over(&mut Recorder::default(), None, Then::End).await;

        assert_eq!(asked.unwrap_err(), Some(Close::away()));
    }

    /// A code the actor refuses closes `4403` with the refusal's word, `busy` included.
    #[tokio::test(start_paused = true)]
    async fn a_refused_code_closes_4403_with_its_reason() {
        for (refusal, word) in [
            (PairRefusal::TooManyTries, "too many tries"),
            (PairRefusal::Busy, "busy"),
            (PairRefusal::Wrong, "wrong"),
        ] {
            let mut phone = Recorder::default();
            let (told, asked) = ask_over(&mut phone, Some(refusal), Then::Wait).await;

            assert_eq!(asked.unwrap_err(), Some(Close::pairing(word)));
            assert!(phone.sent.is_empty(), "no `asked`: {:?}", phone.sent);
            assert!(told.is_empty(), "{told:?}");
        }
    }

    /// RB-26: PAIR handed over as the listener goes is read, and its device forgotten; the ask
    /// ends.
    #[tokio::test(start_paused = true)]
    async fn a_device_paired_as_the_listener_goes_is_revoked() {
        let (told, asked) =
            ask_over(&mut Recorder::default(), None, Then::PairAsTheListenerGoes).await;

        assert_eq!(asked.unwrap_err(), Some(Close::away()));
        assert!(
            matches!(
                told.as_slice(),
                [GatewayMessage::Revoke(id), GatewayMessage::AskEnded(_)]
                    if *id == DeviceId::from_bytes([2; 8])
            ),
            "{told:?}"
        );
    }

    /// Sends a device that just paired its token over `socket`; what the gateway told the actor,
    /// and whether the device stands.
    async fn deliver_over(socket: &mut impl Outgoing) -> (Option<GatewayMessage>, bool) {
        let (port, mut heard) = GatewayPort::recording();
        let (state, _device, _held) = device_on_a_listener_to(port, Traffic::default());

        let delivered = deliver(socket, &state, just_paired()).await;

        drop(state);
        (heard.recv().await, delivered.is_ok())
    }

    /// RB-26: a socket gone before its token is written leaves no device with a token nobody
    /// holds: the gateway has the actor forget it.
    #[tokio::test(start_paused = true)]
    async fn a_device_whose_token_could_not_be_sent_is_revoked() {
        let (told, paired) = deliver_over(&mut Gone).await;

        assert!(!paired);
        assert!(
            matches!(&told, Some(GatewayMessage::Revoke(id)) if *id == DeviceId::from_bytes([2; 8])),
            "{told:?}"
        );
    }

    /// The same for a socket that took no byte of its token in `SEND_WAIT`.
    #[tokio::test(start_paused = true)]
    async fn a_device_whose_token_was_not_taken_in_time_is_revoked() {
        let (told, paired) = deliver_over(&mut Silent).await;

        assert!(!paired);
        assert!(
            matches!(&told, Some(GatewayMessage::Revoke(id)) if *id == DeviceId::from_bytes([2; 8])),
            "{told:?}"
        );
    }

    /// A token that went out keeps its device: nothing is revoked.
    #[tokio::test(start_paused = true)]
    async fn a_device_whose_token_was_sent_is_kept() {
        let (told, paired) = deliver_over(&mut Recorder::default()).await;

        assert!(paired);
        assert!(told.is_none(), "{told:?}");
    }

    fn header_map(pairs: &[(&'static str, &str)]) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, value.parse().unwrap());
        }
        headers
    }

    /// D3, Review Focus 1: on the loopback port no `Tailscale-*` or `X-Forwarded-For` header is
    /// read, so a forged login there reaches nothing; on the channel each is read as sent.
    #[test]
    fn a_header_on_the_tcp_listener_is_not_read() {
        let headers = header_map(&[
            ("tailscale-user-login", "user@example.invalid"),
            ("x-forwarded-for", "100.64.0.2"),
            ("user-agent", "Mozilla/5.0 (iPhone) Safari/604.1"),
        ]);
        let peer = Some(Peer {
            uid: 0,
            pid: Some(7),
        });

        let tcp = Arrival::of(&headers, Channel::Loopback, peer);
        let socket = Arrival::of(&headers, Channel::Socket, peer);

        assert_eq!(
            (tcp.logins.len(), tcp.source, tcp.peer),
            (0, None, None),
            "{tcp:?}"
        );
        assert_eq!(
            tcp.user_agent.as_deref(),
            Some("Mozilla/5.0 (iPhone) Safari/604.1")
        );
        assert_eq!(socket.logins, ["user@example.invalid"]);
        assert_eq!(socket.source, Some("100.64.0.2".parse().unwrap()));
        assert_eq!(socket.peer, peer);
    }

    /// D3: an `X-Forwarded-For` that is not one address names no source.
    #[test]
    fn a_forwarded_list_names_no_source() {
        for pairs in [
            vec![("x-forwarded-for", "100.64.0.2, 100.64.0.3")],
            vec![
                ("x-forwarded-for", "100.64.0.2"),
                ("x-forwarded-for", "100.64.0.3"),
            ],
            vec![("x-forwarded-for", "desk")],
        ] {
            let arrival = Arrival::of(&header_map(&pairs), Channel::Socket, None);
            assert_eq!(arrival.source, None, "{pairs:?}");
        }
    }

    /// D3: a join the actor refuses, for any reason, closes `4403 not by itself`; one it drops
    /// unanswered closes `4403 failed`.
    #[tokio::test(start_paused = true)]
    async fn a_refused_join_closes_4403_not_by_itself() {
        for answer in [Some(JoinRefusal::OtherLogin), None] {
            let (port, mut heard) = GatewayPort::recording();
            let (state, _device, _held) = device_on_a_listener_to(port, Traffic::default());
            let actor = tokio::spawn(async move {
                let Some(GatewayMessage::Join { ticket, answer: to }) = heard.recv().await else {
                    panic!("no join reached the actor");
                };
                if let Some(refusal) = answer {
                    to.send(Err(refusal)).unwrap();
                }
                ticket
            });
            let mut open = state.open.clone();

            let joined = join(
                &mut Recorder::default(),
                &state,
                Arrival::default(),
                &mut open,
            )
            .await;

            let ticket = actor.await.unwrap();
            assert_eq!(ticket.channel, Channel::Loopback);
            assert!(!ticket.peer_is_tailscale, "no peer on the loopback port");
            let expected = if answer.is_some() {
                Close::not_by_itself()
            } else {
                Close::pairing("failed")
            };
            assert_eq!(joined.unwrap_err(), Some(expected));
        }
    }
}
