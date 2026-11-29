//! One WebSocket per browser at `/ws` (the socket's contract, `docs/hud-contract.md`).
//!
//! The upgrade passes the listener's state, the Origin rule and the socket limits. Then the
//! first message, a token or a pairing code within [`FIRST_MESSAGE_WAIT`]; nothing more until
//! the shell's `hello` produced the first snapshot; then the snapshots and the socket's own
//! replies, written by the same [`Writer`] logic as stdout (its remote form: a snapshot without
//! the desktop's ssh aliases, P5-R16), each send cut once no byte of it
//! went out for [`SEND_WAIT`], and a ping every [`PING_EVERY`]: a socket from which no byte
//! came since the previous ping is closed (Ruling RB-23). A socket closes at once when its
//! device is revoked, when the listener goes, or when the router closed its queue, a send in
//! flight included.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, MissedTickBehavior};

use super::traffic::Traffic;
use super::{FIRST_MESSAGE_WAIT, Listening, PING_EVERY, SEND_WAIT, Slot, http};
use crate::domain::{DeviceAuth, DeviceId, DeviceName, Token, TokenHash};
use crate::protocol::{
    ErrorCode, Event, ProtocolError, Reply, Request, SEND_LIMIT, unread_request,
};
use crate::stdio::{Connection, FrameSink, PairAnswer, Secret, Writer};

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
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if state.closed() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if let Err(reason) = http::upgrade_allowed(&headers, state.port) {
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
    // The slot moves into the socket's task, so a failed upgrade frees it too.
    upgrade
        .max_message_size(SEND_LIMIT)
        .max_frame_size(SEND_LIMIT)
        .on_upgrade(move |socket| serve(socket, state, slot, traffic))
}

async fn serve(mut socket: WebSocket, state: Arc<Listening>, mut slot: Slot, traffic: Traffic) {
    if let Some(close) = session(&mut socket, &state, &mut slot, traffic).await {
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
        Ok(First::Pair(code)) => match pair(socket, state, code, &mut open).await {
            Ok(device) => device,
            Err(close) => return close,
        },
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
    /// `{pair, protocol}`: a browser pairs with the code shown at home.
    Pair(Secret),
}

/// The first message read: the engine's protocol first ([`Close::reload`] for any other, or
/// none), then a token or a code ([`Close::token`] for neither).
fn read_first(text: &str, protocol: u32) -> Result<First, Close> {
    let value: Value = serde_json::from_str(text).map_err(|_| Close::reload())?;
    if value.get("protocol").and_then(Value::as_u64) != Some(u64::from(protocol)) {
        return Err(Close::reload());
    }
    if let Some(token) = value.get("token").and_then(Value::as_str) {
        return Ok(First::Token(Secret::new(token)));
    }
    if let Some(code) = value.get("pair").and_then(Value::as_str) {
        return Ok(First::Pair(Secret::new(code)));
    }
    Err(Close::token("token"))
}

/// Hands the actor the code; on a good one sends `{"type": "paired", "token"}` and returns
/// the new device. `Err(None)` when the client went.
async fn pair<S: Outgoing>(
    socket: &mut S,
    state: &Listening,
    code: Secret,
    open: &mut watch::Receiver<()>,
) -> Result<DeviceAuth, Option<Close>> {
    let (answer, mut answered) = oneshot::channel();
    if !state.clients.port.pair(code, answer).await {
        return Err(Some(Close::engine_gone()));
    }
    let answer = tokio::select! {
        biased;
        _ = open.changed() => {
            // Closed now, so the actor either sees no one take its answer and forgets the
            // device itself, or already handed it over: then it is read here and forgotten.
            answered.close();
            if let Ok(Ok((_, id, _))) = answered.try_recv() {
                let _ = state.clients.port.revoke(id).await;
            }
            return Err(Some(Close::away()));
        }
        answer = &mut answered => answer,
    };
    let (token, id, name) = paired(answer).map_err(Some)?;
    let message = json!({"type": "paired", "token": token.as_str()}).to_string();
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

/// The actor's answer to a code: the device, or the refusal's text as `4403`'s reason. An
/// answer dropped unsent (the token could not be drawn, or the device not committed) is
/// `4403` "failed".
fn paired(
    answer: Result<PairAnswer, oneshot::error::RecvError>,
) -> Result<(Token, DeviceId, DeviceName), Close> {
    match answer {
        Ok(Ok(device)) => Ok(device),
        Ok(Err(refusal)) => Err(Close::pairing(refusal.to_string())),
        Err(_) => Err(Close::pairing("failed")),
    }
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
    use tokio::sync::{oneshot, watch};

    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{
        Close, Device, First, FrameSink as _, Incoming, Outgoing, SocketSink, Stop, first_message,
        pair, paired, read_first,
    };
    use crate::domain::{DeviceAuth, DeviceId, DeviceName, PairRefusal, Token, TokenHash};
    use crate::gateway::traffic::Traffic;
    use crate::gateway::{Clients, FIRST_MESSAGE_WAIT, Listening, PING_EVERY, SEND_WAIT, Slots};
    use crate::protocol::PROTOCOL_VERSION;
    use crate::stdio::{Connections, GatewayMessage, GatewayPort, Published, Secret, Writer};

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
            root: PathBuf::new(),
            clients: Clients {
                port,
                devices: held.devices.subscribe(),
                snapshots: snapshots_rx.clone(),
                connections: Arc::clone(&connections),
                slots: Arc::new(Slots::default()),
                presence: Arc::default(),
                protocol: PROTOCOL_VERSION,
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

    /// Pairs over `socket` with an actor that takes the code, and returns what the gateway
    /// told the actor after the pairing, and the pairing's outcome.
    async fn pair_over(socket: &mut impl Outgoing) -> (Option<GatewayMessage>, bool) {
        pair_over_closing(socket, false).await
    }

    /// [`pair_over`]; with `close_listener`, the listener closes as the answer comes, before
    /// the socket's task reads it.
    async fn pair_over_closing(
        socket: &mut impl Outgoing,
        close_listener: bool,
    ) -> (Option<GatewayMessage>, bool) {
        let (port, mut heard) = GatewayPort::recording();
        let (state, _device, (held, _snapshots)) =
            device_on_a_listener_to(port, Traffic::default());
        let Held {
            open: listener,
            devices: _devices,
            queue: _queue,
        } = held;
        let actor = tokio::spawn(async move {
            let Some(GatewayMessage::Pair { answer, .. }) = heard.recv().await else {
                panic!("no pairing reached the actor");
            };
            let device = (
                Token::from_bytes([7; 32]),
                DeviceId::from_bytes([2; 8]),
                DeviceName::new("Pixel 9").unwrap(),
            );
            answer.send(Ok(device)).unwrap();
            let _listener = (!close_listener).then_some(listener);
            tokio::time::timeout(2 * SEND_WAIT, heard.recv())
                .await
                .ok()
                .flatten()
        });
        let mut open = state.open.clone();

        let paired = pair(socket, &state, Secret::new("ABCD2345"), &mut open).await;

        (actor.await.unwrap(), paired.is_ok())
    }

    /// RB-26: a socket gone before its token is written leaves no device with a token nobody
    /// holds: the gateway has the actor forget it.
    #[tokio::test(start_paused = true)]
    async fn a_device_whose_token_could_not_be_sent_is_revoked() {
        let (told, paired) = pair_over(&mut Gone).await;

        assert!(!paired);
        assert!(
            matches!(&told, Some(GatewayMessage::Revoke(id)) if *id == DeviceId::from_bytes([2; 8])),
            "{told:?}"
        );
    }

    /// The same for a socket that took no byte of its token in `SEND_WAIT`.
    #[tokio::test(start_paused = true)]
    async fn a_device_whose_token_was_not_taken_in_time_is_revoked() {
        let (told, paired) = pair_over(&mut Silent).await;

        assert!(!paired);
        assert!(
            matches!(&told, Some(GatewayMessage::Revoke(id)) if *id == DeviceId::from_bytes([2; 8])),
            "{told:?}"
        );
    }

    /// The listener closing as the answer comes: the socket's task takes the close first, and
    /// the answer the actor did hand over is not dropped unread; its device is revoked.
    #[tokio::test(start_paused = true)]
    async fn a_device_answered_as_the_listener_closes_is_revoked() {
        let mut phone = Phone {
            traffic: Traffic::default(),
            answers: true,
            pings: Arc::default(),
        };

        let (told, paired) = pair_over_closing(&mut phone, true).await;

        assert!(!paired);
        assert!(
            matches!(&told, Some(GatewayMessage::Revoke(id)) if *id == DeviceId::from_bytes([2; 8])),
            "{told:?}"
        );
    }

    /// A token that went out keeps its device: nothing is revoked.
    #[tokio::test(start_paused = true)]
    async fn a_device_whose_token_was_sent_is_kept() {
        let mut phone = Phone {
            traffic: Traffic::default(),
            answers: true,
            pings: Arc::default(),
        };

        let (told, paired) = pair_over(&mut phone).await;

        assert!(paired);
        assert!(told.is_none(), "{told:?}");
    }

    #[test]
    fn a_refused_code_closes_4403_with_its_reason() {
        let refused = paired(Ok(Err(PairRefusal::TooManyTries))).unwrap_err();
        assert_eq!(refused, Close::pairing("too many tries"));
    }

    /// Carried from Task 3's review: an answer the actor dropped unsent fails the pairing.
    #[tokio::test]
    async fn a_pairing_the_actor_dropped_unanswered_closes_4403_failed() {
        let (answer, answered) = oneshot::channel();
        drop(answer);

        assert_eq!(
            paired(answered.await).unwrap_err(),
            Close::pairing("failed")
        );
    }
}
