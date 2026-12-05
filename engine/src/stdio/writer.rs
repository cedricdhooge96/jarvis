//! The writer: frames to stdout, one JSON object per line, snapshots before replies, and the
//! router that sends a remote client's reply to its connection instead (Ruling RB-5).
//!
//! Each frame goes to a [`FrameSink`]: stdout here, a WebSocket in the gateway. The
//! [`Writer`] logic is the same for both: the newest snapshot not yet written goes before
//! each reply. A paired device's writer ([`Writer::remote`]) leaves the desktop's ssh aliases
//! out of each snapshot (user-flow P5, P5-R16), and each install's and sign-in's code, address
//! and tail (P5-R34), each Worker's pending work, which can hold the text of a resume, and the
//! desktop's Tailscale login (user-flow P6, D9).

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::io::{AsyncWrite, AsyncWriteExt as _};
use tokio::sync::mpsc::{self, error::TrySendError};
use tokio::sync::watch;

use super::Published;
use crate::domain::tailnet::TailnetState;
use crate::protocol::{Event, GatewayReqId, ServeView, SnapshotFrame};

/// How many replies may wait for one connection; one more drops it and closes the connection
/// (Ruling RB-5): the router never waits for a socket.
pub(super) const CONNECTION_QUEUE: usize = 8;

/// Writes the published snapshots and the queued events to `output` until the actor has
/// dropped both senders and every event is written.
///
/// The newest unwritten snapshot goes out as soon as it is published, and in any case before
/// the next event. The actor publishes a commit's snapshot before it queues the reply, so by
/// the time a reply is taken from the queue the `watch` holds that snapshot or a newer one:
/// either it is written already, or it is written now, first.
///
/// A reply under a `web<conn>-` id is not stdout's: [`Connections::route`] hands it to its
/// connection, and stdout writes nothing for it.
///
/// # Errors
/// An I/O error of `output`.
pub(super) async fn run<W: AsyncWrite + Unpin>(
    output: W,
    snapshots: watch::Receiver<Published>,
    mut events: mpsc::Receiver<Event>,
    connections: Arc<Connections>,
) -> io::Result<()> {
    let mut sink = Stdout(output);
    let mut writer = Writer::new(snapshots);
    let mut publishing = true;
    loop {
        tokio::select! {
            biased;
            changed = writer.snapshots.changed(), if publishing => {
                // An error means the actor is gone; its last snapshot may still be unwritten.
                publishing = changed.is_ok();
                writer.write_newest_snapshot(&mut sink).await?;
            }
            event = events.recv() => {
                let Some(event) = event else {
                    writer.write_newest_snapshot(&mut sink).await?;
                    return Ok(());
                };
                let Some(event) = connections.route(event) else { continue };
                writer.write_newest_snapshot(&mut sink).await?;
                writer.write(&mut sink, &event).await?;
            }
        }
    }
}

/// Where a [`Writer`] puts each frame: one JSON object, whole.
pub(crate) trait FrameSink {
    /// Sends `frame`, a JSON object's text, as one frame.
    async fn send_frame(&mut self, frame: String) -> io::Result<()>;
}

/// Stdout's sink: a frame per line.
struct Stdout<W>(W);

impl<W: AsyncWrite + Unpin> FrameSink for Stdout<W> {
    async fn send_frame(&mut self, frame: String) -> io::Result<()> {
        let mut line = frame.into_bytes();
        line.push(b'\n');
        self.0.write_all(&line).await?;
        self.0.flush().await?;
        tracing::trace!(bytes = line.len(), "frame written");
        Ok(())
    }
}

/// What every client is written by: the newest snapshot, each one once, before any reply.
pub(crate) struct Writer {
    /// The snapshots the actor publishes.
    pub(crate) snapshots: watch::Receiver<Published>,
    /// The last snapshot written. Compared by identity: a `hello` publishes the same `rev`
    /// again and must still be written.
    written: Option<Arc<SnapshotFrame>>,
    /// Whether it writes to a paired device's socket (the gateway): such a snapshot leaves out
    /// what is the desktop's only, the ssh config aliases (user-flow P5, D15, P5-R16).
    remote: bool,
}

impl Writer {
    /// The shell's writer: every snapshot whole.
    pub(crate) fn new(snapshots: watch::Receiver<Published>) -> Self {
        Self {
            snapshots,
            written: None,
            remote: false,
        }
    }

    /// A paired device's writer: each snapshot as [`for_remote`] leaves it.
    pub(crate) fn remote(snapshots: watch::Receiver<Published>) -> Self {
        Self {
            remote: true,
            ..Self::new(snapshots)
        }
    }

    /// Writes the newest snapshot to `sink` unless it is the one written last; nothing
    /// before the first.
    pub(crate) async fn write_newest_snapshot(
        &mut self,
        sink: &mut impl FrameSink,
    ) -> io::Result<()> {
        // Cloned out of the guard, so the actor is never held up by a write.
        let newest = self.snapshots.borrow_and_update().clone();
        let Some(newest) = newest else { return Ok(()) };
        if self
            .written
            .as_ref()
            .is_some_and(|written| Arc::ptr_eq(written, &newest))
        {
            return Ok(());
        }
        let mut frame = SnapshotFrame::clone(&newest);
        if self.remote {
            for_remote(&mut frame);
        }
        self.write(sink, &Event::Snapshot(Box::new(frame))).await?;
        self.written = Some(newest);
        Ok(())
    }

    /// Writes `event` to `sink` as it is.
    pub(crate) async fn write(
        &mut self,
        sink: &mut impl FrameSink,
        event: &Event,
    ) -> io::Result<()> {
        sink.send_frame(serde_json::to_string(event)?).await
    }
}

/// `frame` as a paired device sees it: no value it may not use travels there (P5-R16,
/// P5-R34). The desktop's ssh aliases go; each machine's installs and sign-ins keep their tool,
/// kind, state and start, and lose their one-time code, their address and their output's tail
/// (a remote device may not start, answer or cancel them, and the tool prints the code and the
/// address in its output). A Worker's `pending` work goes too: a pending resume holds the text
/// that goes on the Worker's stdin, and the desktop's frame keeps it for the engine's tests only.
/// The desktop's Tailscale login goes (D9), and a failed serve's link (it names the node, M3).
fn for_remote(frame: &mut SnapshotFrame) {
    frame.ssh_aliases = Vec::new();
    frame.gateway.tailscale.login = None;
    // P5-R34: a sign-in address is the desktop's to open.
    if let TailnetState::NeedsLogin { url } = &mut frame.gateway.tailscale.state {
        *url = None;
    }
    // A failed serve's link names the desktop's node, and is the desktop's to open (M3).
    if let ServeView::Failed { link, .. } = &mut frame.gateway.tailscale.serve {
        *link = None;
    }
    for worker in frame
        .state
        .items
        .values_mut()
        .filter_map(|item| item.worker.as_mut())
    {
        worker.pending = None;
    }
    for action in frame
        .hosts
        .iter_mut()
        .flat_map(|host| host.actions.iter_mut())
    {
        action.code = None;
        action.url = None;
        action.tail = Vec::new();
    }
}

/// The gateway's open connections, each with the queue its replies are routed to. A
/// connection's number is never used again, so a late reply of a closed one is dropped and
/// never reaches a newer one.
#[derive(Debug, Default)]
pub struct Connections {
    /// The last number given; the first connection is 1.
    last: AtomicU64,
    /// The open connections' queues.
    queues: Mutex<HashMap<u64, Queue>>,
}

/// One connection's way in: its replies, and a `watch` whose sender drops with the queue, so
/// the connection learns of its close at once, replies still queued or not.
#[derive(Debug)]
struct Queue {
    replies: mpsc::Sender<Event>,
    _open: watch::Sender<()>,
}

impl Connections {
    /// Opens a new connection: its number and its queue of [`CONNECTION_QUEUE`] replies.
    /// Dropping it closes it.
    pub fn open(self: &Arc<Self>) -> Connection {
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, replies) = mpsc::channel(CONNECTION_QUEUE);
        let (open, closed) = watch::channel(());
        self.queues().insert(
            number,
            Queue {
                replies: sender,
                _open: open,
            },
        );
        Connection {
            number,
            replies,
            closed,
            connections: Arc::clone(self),
        }
    }

    /// The router's step: a reply whose `req` is `web<conn>-<req>` goes to connection `conn`
    /// as `<req>`, by `try_send`, never waiting; an unknown connection drops it, and a full
    /// queue drops it and closes that connection, whose socket then closes (the tab reconnects
    /// and resends). Every other event is handed back, for stdout.
    pub(super) fn route(&self, event: Event) -> Option<Event> {
        let Event::Reply(mut reply) = event else {
            return Some(event);
        };
        let Some(GatewayReqId { conn, req }) = reply.req.as_deref().and_then(GatewayReqId::parse)
        else {
            return Some(Event::Reply(reply));
        };
        reply.req = Some(req.to_owned());
        let mut queues = self.queues();
        let Some(queue) = queues.get(&conn) else {
            tracing::debug!(conn, "a reply for a closed connection is dropped");
            return None;
        };
        match queue.replies.try_send(Event::Reply(reply)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                tracing::info!(conn, "a connection that does not keep up is closed");
                queues.remove(&conn);
            }
            Err(TrySendError::Closed(_)) => {
                queues.remove(&conn);
            }
        }
        None
    }

    fn queues(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Queue>> {
        // Nothing panics while holding the lock; a poisoned map is still a consistent one.
        self.queues.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One open connection of the gateway: its number and the replies routed to it.
#[derive(Debug)]
pub struct Connection {
    number: u64,
    replies: mpsc::Receiver<Event>,
    closed: watch::Receiver<()>,
    connections: Arc<Connections>,
}

impl Connection {
    /// Its number, the `<conn>` of the `web<conn>-` ids of its requests.
    #[must_use]
    pub fn number(&self) -> u64 {
        self.number
    }

    /// The next reply routed to it; `None` once the router closed it and the replies queued
    /// before were taken.
    pub async fn reply(&mut self) -> Option<Event> {
        self.replies.recv().await
    }

    /// A `watch` whose `changed` fails as soon as the router closed this connection, even
    /// with replies still queued.
    #[must_use]
    pub fn closed(&self) -> watch::Receiver<()> {
        self.closed.clone()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.connections.queues().remove(&self.number);
    }
}

#[cfg(test)]
#[path = "snapshot_cost.rs"]
mod snapshot_cost;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::Value;
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    use tokio::sync::{mpsc, watch};

    use super::{CONNECTION_QUEUE, Connections, run};
    use crate::domain::{GithubState, HudState};
    use crate::protocol::{ClassLabels, Event, GatewayView, Reply, SnapshotFrame};
    use crate::stdio::Published;

    fn frame(rev: u64) -> Arc<SnapshotFrame> {
        Arc::new(SnapshotFrame {
            rev,
            engine_version: String::new(),
            state: HudState::default(),
            inbox: Vec::new(),
            hosts: Vec::new(),
            first_launch: crate::protocol::FirstLaunchView::default(),
            host_candidates: Vec::new(),
            ssh_aliases: Vec::new(),
            github: GithubState::Ok,
            gateway: GatewayView::default(),
            classes: ClassLabels::default(),
            flows: std::collections::BTreeMap::new(),
            my_defaults: crate::domain::flow::my_defaults_view(&std::collections::BTreeMap::new()),
            repos: Vec::new(),
            strips: std::collections::BTreeMap::new(),
            item_views: std::collections::BTreeMap::new(),
            batch_views: std::collections::BTreeMap::new(),
            reports: std::collections::BTreeMap::new(),
            holds: Vec::new(),
            call_holds: Vec::new(),
            resources: Vec::new(),
        })
    }

    fn reply(rev: u64) -> Event {
        reply_to(&format!("r-{rev}"), rev)
    }

    fn reply_to(req: &str, rev: u64) -> Event {
        Event::Reply(Reply {
            req: Some(req.to_owned()),
            ok: true,
            rev,
            result: None,
            error: None,
        })
    }

    fn req_of(event: &Event) -> Option<&str> {
        match event {
            Event::Reply(reply) => reply.req.as_deref(),
            _ => None,
        }
    }

    /// Each written line as `(type, rev)`.
    fn frames(output: &[u8]) -> Vec<(String, u64)> {
        String::from_utf8(output.to_vec())
            .unwrap()
            .lines()
            .map(|line| {
                let value: Value = serde_json::from_str(line).unwrap();
                (
                    value["type"].as_str().unwrap().to_owned(),
                    value["rev"].as_u64().unwrap(),
                )
            })
            .collect()
    }

    /// P5-R34 (A10): a paired device's snapshot keeps each install's and sign-in's tool, kind,
    /// state and start, and drops its one-time code, its address and its output's tail (the
    /// tool prints the code and the address there); the desktop's ssh aliases go too.
    #[test]
    fn a_remote_snapshot_holds_no_code_no_url_and_no_tail_of_an_action() {
        let mut host: crate::protocol::HostView = serde_json::from_str(include_str!(
            "../../../fixtures/samples/host-view-actions.json"
        ))
        .unwrap();
        host.actions[0].code = Some("ABCD-1234".to_owned());
        host.actions[0].url = Some("https://github.com/login/device".to_owned());
        let kept = host.actions[0].clone();
        let mut remote = SnapshotFrame::clone(&frame(1));
        remote.hosts = vec![host];
        remote.ssh_aliases = vec!["acme-box".to_owned()];

        super::for_remote(&mut remote);

        let action = &remote.hosts[0].actions[0];
        assert_eq!(
            (
                action.code.as_deref(),
                action.url.as_deref(),
                action.tail.len()
            ),
            (None, None, 0)
        );
        assert_eq!(
            (action.tool, action.kind, &action.state, &action.started_at),
            (kept.tool, kept.kind, &kept.state, &kept.started_at)
        );
        assert_eq!(remote.ssh_aliases, Vec::<String>::new());
    }

    /// A pending resume holds the text that goes on the Worker's stdin: a paired device's
    /// snapshot has no `pending` on any Worker, and the desktop's keeps it.
    #[test]
    fn a_remote_snapshot_holds_no_pending_work_of_a_worker() {
        let fixture: crate::store::Fixture =
            serde_json::from_str(include_str!("../../../fixtures/working.json")).unwrap();
        let mut desktop = SnapshotFrame::clone(&frame(1));
        desktop.state = fixture.hud;
        let worker = desktop
            .state
            .items
            .values_mut()
            .find_map(|item| item.worker.as_mut())
            .unwrap();
        worker.pending = Some(
            serde_json::from_value(serde_json::json!({
                "type": "resume", "sessionId": "s-1", "text": "THE USER'S WORDS"
            }))
            .unwrap(),
        );
        let mut remote = desktop.clone();

        super::for_remote(&mut remote);

        let pending = |frame: &SnapshotFrame| {
            frame
                .state
                .items
                .values()
                .filter_map(|item| item.worker.as_ref())
                .filter(|worker| worker.pending.is_some())
                .count()
        };
        assert_eq!((pending(&desktop), pending(&remote)), (1, 0));
    }

    /// User-flow P6 (D9, as P5-R16): a paired device's snapshot has no Tailscale login; the
    /// desktop's keeps it, and both keep the rest of the view.
    #[test]
    fn the_remote_snapshot_has_no_tailscale_login() {
        let mut desktop = SnapshotFrame::clone(&frame(1));
        desktop.gateway.tailscale.login = Some("user@example.invalid".to_owned());
        desktop.gateway.tailscale.dns_name = Some("desk.tail-example.invalid".to_owned());
        let mut remote = desktop.clone();

        super::for_remote(&mut remote);

        assert_eq!(remote.gateway.tailscale.login, None);
        assert_eq!(
            remote.gateway.tailscale.dns_name.as_deref(),
            Some("desk.tail-example.invalid")
        );
        let text = serde_json::to_string(&remote).unwrap();
        assert!(!text.contains("user@example.invalid"), "{text}");
        assert_eq!(
            desktop.gateway.tailscale.login.as_deref(),
            Some("user@example.invalid")
        );
    }

    /// P5-R34 (Task 9): a paired device's snapshot has no Tailscale sign-in address; the
    /// desktop's keeps it.
    #[test]
    fn the_remote_snapshot_has_no_tailscale_sign_in_address() {
        let mut desktop = SnapshotFrame::clone(&frame(1));
        desktop.gateway.tailscale.state = crate::domain::tailnet::TailnetState::NeedsLogin {
            url: Some("https://login.tailscale.com/a/example".to_owned()),
        };
        let mut remote = desktop.clone();

        super::for_remote(&mut remote);

        assert_eq!(
            remote.gateway.tailscale.state,
            crate::domain::tailnet::TailnetState::NeedsLogin { url: None }
        );
        assert!(matches!(
            &desktop.gateway.tailscale.state,
            crate::domain::tailnet::TailnetState::NeedsLogin { url: Some(_) }
        ));
    }

    /// Final review M3: a failed serve's link holds the desktop's node id; a paired device's
    /// snapshot has none, and keeps the reason.
    #[test]
    fn the_remote_snapshot_has_no_serve_failure_link() {
        let mut desktop = SnapshotFrame::clone(&frame(1));
        desktop.gateway.tailscale.serve = crate::protocol::ServeView::Failed {
            reason: "Serve is not enabled on your tailnet.".to_owned(),
            link: Some("https://login.tailscale.com/f/serve?node=nExample1".to_owned()),
            command: None,
        };
        let mut remote = desktop.clone();

        super::for_remote(&mut remote);

        assert_eq!(
            remote.gateway.tailscale.serve,
            crate::protocol::ServeView::Failed {
                reason: "Serve is not enabled on your tailnet.".to_owned(),
                link: None,
                command: None,
            }
        );
        assert!(matches!(
            &desktop.gateway.tailscale.serve,
            crate::protocol::ServeView::Failed { link: Some(_), .. }
        ));
    }

    /// Two commits published and queued before the writer runs: the snapshots coalesce, and
    /// the newest one still precedes both replies.
    #[tokio::test]
    async fn a_coalesced_snapshot_precedes_every_reply_it_covers() {
        let (snapshot_tx, snapshot_rx) = watch::channel::<Published>(Some(frame(3)));
        let (event_tx, event_rx) = mpsc::channel(8);
        snapshot_tx.send_replace(Some(frame(4)));
        event_tx.send(reply(4)).await.unwrap();
        snapshot_tx.send_replace(Some(frame(5)));
        event_tx.send(reply(5)).await.unwrap();
        drop((snapshot_tx, event_tx));

        let mut output = Vec::new();
        run(&mut output, snapshot_rx, event_rx, Arc::default())
            .await
            .unwrap();
        assert_eq!(
            frames(&output),
            [
                ("snapshot".to_owned(), 5),
                ("reply".to_owned(), 4),
                ("reply".to_owned(), 5)
            ]
        );
    }

    /// A `hello` publishes the current state again at the same `rev`; it is written again.
    #[tokio::test]
    async fn a_snapshot_published_again_at_the_same_rev_is_written_again() {
        let (snapshot_tx, snapshot_rx) = watch::channel::<Published>(None);
        let (event_tx, event_rx) = mpsc::channel(8);
        let (output, input) = tokio::io::duplex(1 << 16);
        let writer = tokio::spawn(run(output, snapshot_rx, event_rx, Arc::default()));
        let mut lines = BufReader::new(input).lines();
        let mut types = Vec::new();
        for _ in 0..2 {
            snapshot_tx.send_replace(Some(frame(2)));
            event_tx.send(reply(2)).await.unwrap();
            for _ in 0..2 {
                let line = lines.next_line().await.unwrap().unwrap();
                types.push(frames(line.as_bytes())[0].0.clone());
            }
        }
        drop((snapshot_tx, event_tx));
        writer.await.unwrap().unwrap();
        assert_eq!(types, ["snapshot", "reply", "snapshot", "reply"]);
    }

    /// Ruling RB-5: a reply under a connection's id goes to that connection, its prefix
    /// stripped, and nothing of it to stdout; every other reply goes to stdout.
    #[tokio::test]
    async fn a_web_reply_goes_to_its_connection_and_the_rest_to_stdout() {
        let connections = Arc::new(Connections::default());
        let mut first = connections.open();
        let second = connections.open();
        let (snapshot_tx, snapshot_rx) = watch::channel::<Published>(Some(frame(1)));
        let (event_tx, event_rx) = mpsc::channel(8);
        let conn = first.number();
        event_tx
            .send(reply_to(&format!("web{conn}-withdraw-a"), 1))
            .await
            .unwrap();
        event_tx.send(reply_to("webhook-1", 1)).await.unwrap();
        event_tx
            .send(reply_to(&format!("web{}-r", second.number() + 7), 1))
            .await
            .unwrap();
        drop((snapshot_tx, event_tx));

        let mut output = Vec::new();
        run(&mut output, snapshot_rx, event_rx, Arc::clone(&connections))
            .await
            .unwrap();

        let routed = tokio::time::timeout(std::time::Duration::from_secs(5), first.reply())
            .await
            .expect("routed within 5 s")
            .unwrap();
        assert_eq!(req_of(&routed), Some("withdraw-a"));
        let stdout: Vec<_> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["req"].clone())
            .collect();
        assert_eq!(stdout, [Value::Null, Value::from("webhook-1")]);
    }

    /// A connection whose queue is full loses the reply and is closed; the router never waits.
    #[tokio::test]
    async fn a_full_connection_is_closed_and_the_router_goes_on() {
        let connections = Arc::new(Connections::default());
        let mut slow = connections.open();
        let mut closed = slow.closed();
        let conn = slow.number();
        for k in 0..=CONNECTION_QUEUE {
            assert!(
                connections
                    .route(reply_to(&format!("web{conn}-r{k}"), 1))
                    .is_none()
            );
        }
        assert!(closed.changed().await.is_err(), "the close is told at once");
        let mut routed = Vec::new();
        while let Some(event) = slow.reply().await {
            routed.push(req_of(&event).unwrap().to_owned());
        }
        assert_eq!(routed.len(), CONNECTION_QUEUE, "{routed:?}");
        assert!(
            connections
                .route(reply_to(&format!("web{conn}-later"), 1))
                .is_none(),
            "a closed connection's reply is dropped"
        );
    }

    #[tokio::test]
    async fn a_connections_number_is_never_used_again() {
        let connections = Arc::new(Connections::default());
        let first = connections.open().number();
        let second = connections.open().number();
        assert!(second > first);
        assert!(
            connections
                .route(reply_to(&format!("web{first}-r"), 1))
                .is_none()
        );
    }
}
