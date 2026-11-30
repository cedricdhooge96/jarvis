//! The relay to the UI: the frames the supervisor delivers go to the UI's one `Channel`, and
//! the replies to the shell's own requests go back to the command waiting on them.
//!
//! The sink keeps the last status and the last snapshot itself, rather than asking the
//! supervisor: the supervisor delivers with its own lock held, so reading it from here while
//! holding the sink's lock would take the two locks in the opposite order. With its own copy,
//! a subscribe swaps the channel and replays under the one lock that delivery takes, so no
//! frame can slip to the old channel between the two.
//!
//! A snapshot is kept and sent as the text the engine wrote ([`SnapshotLine`], finding P9): a
//! subscribe replays that same text, and only the debug tray parses it, on demand.
//!
//! A `notify` frame also hands its Question and title to the notifier, after the sink's lock is
//! released: the OS notification API is never called with the lock held.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jarvis_engine::protocol::{Event, RelayFrame, RelayPayload, Reply};
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::{mpsc, oneshot};

use super::{FrameSink, SnapshotLine};
use crate::notify::Notice;

/// Holds the UI's current `Channel` and relays every frame to it in order.
#[derive(Default)]
pub struct ChannelSink {
    inner: Mutex<Inner>,
    /// Where the Question and title of each `notify` frame go, to be shown by the notifier;
    /// `None` when nothing shows notifications.
    notifier: Option<mpsc::UnboundedSender<Notice>>,
}

#[derive(Default)]
struct Inner {
    /// The UI's channel; `None` until the first subscribe. It takes JSON text, so a snapshot
    /// goes as the engine wrote it.
    channel: Option<Channel>,
    /// The last status, which carries the current generation.
    status: Option<RelayFrame>,
    /// The last snapshot, stamped with the generation it came from.
    snapshot: Option<SnapshotLine>,
    /// The shell's own requests waiting for their reply, by `req`.
    waiters: HashMap<String, oneshot::Sender<Reply>>,
}

impl ChannelSink {
    /// A sink that also sends the Question and title of every `notify` frame to `notices`. The
    /// send does not block, so it is safe from the supervisor's delivery.
    #[must_use]
    pub fn with_notifier(notices: mpsc::UnboundedSender<Notice>) -> Self {
        Self {
            inner: Mutex::default(),
            notifier: Some(notices),
        }
    }

    /// Makes `channel` the one the UI listens on (a webview reload subscribes again), then
    /// sends it the current status, and the last snapshot when it belongs to the current
    /// generation. During a restart the snapshot is the ended generation's, so only the
    /// status goes.
    pub fn replace(&self, channel: Channel) {
        let mut inner = self.lock();
        if let Some(status) = &inner.status {
            send(&channel, status);
            if let Some(snapshot) = inner
                .snapshot
                .as_ref()
                .filter(|snapshot| snapshot.generation() == status.generation)
            {
                send_text(&channel, snapshot.text());
            }
        }
        inner.channel = Some(channel);
    }

    /// The last snapshot relayed, stamped with the generation it came from, which may have
    /// ended.
    #[must_use]
    pub fn last_snapshot(&self) -> Option<SnapshotLine> {
        self.lock().snapshot.clone()
    }

    /// Takes the reply to the shell's own request `req` off the relay: it goes to the
    /// receiver instead of the UI. Call it before sending the request, so the reply cannot
    /// come first.
    pub fn await_reply(&self, req: String) -> oneshot::Receiver<Reply> {
        let (sender, receiver) = oneshot::channel();
        self.lock().waiters.insert(req, sender);
        receiver
    }

    /// Drops the waiter for `req`, whose request was never sent.
    pub fn forget(&self, req: &str) {
        self.lock().waiters.remove(req);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves plain data behind; keep relaying.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FrameSink for ChannelSink {
    fn deliver(&self, frame: RelayFrame) {
        let notice = match &frame.frame {
            RelayPayload::Event(Event::Notify { question, title }) => Some(Notice {
                question: question.clone(),
                title: title.clone(),
            }),
            _ => None,
        };
        // The lock is released when `relay` returns, before the notifier hears of it.
        self.relay(&frame);
        if let (Some(notifier), Some(notice)) = (&self.notifier, notice)
            && notifier.send(notice).is_err()
        {
            log::warn!("no notifier is listening: a question was not announced");
        }
    }

    fn deliver_snapshot(&self, snapshot: SnapshotLine) {
        let mut inner = self.lock();
        if let Some(channel) = &inner.channel {
            send_text(channel, snapshot.text());
        }
        inner.snapshot = Some(snapshot);
    }
}

impl ChannelSink {
    /// Records `frame` and relays it to the UI, under the lock. A typed snapshot (the debug
    /// tray's, a test's) is encoded once and kept as text, as the engine's are.
    fn relay(&self, frame: &RelayFrame) {
        if matches!(frame.frame, RelayPayload::Event(Event::Snapshot(_))) {
            if let Some(snapshot) = SnapshotLine::of_frame(frame) {
                self.deliver_snapshot(snapshot);
            }
            return;
        }
        let mut inner = self.lock();
        match &frame.frame {
            RelayPayload::Engine(_) => inner.status = Some(frame.clone()),
            RelayPayload::Event(Event::Reply(reply)) => {
                if let Some(waiter) = reply.req.as_ref().and_then(|req| inner.waiters.remove(req)) {
                    // The command may have given up waiting; then the reply has no reader.
                    let _ = waiter.send(reply.clone());
                    return;
                }
            }
            RelayPayload::Event(Event::Snapshot(_) | Event::Notify { .. }) => {}
        }
        if let Some(channel) = &inner.channel {
            send(channel, frame);
        }
    }
}

fn send(channel: &Channel, frame: &RelayFrame) {
    match serde_json::to_string(frame) {
        Ok(text) => send_body(channel, text),
        Err(error) => log::error!("could not encode a frame for the UI: {error}"),
    }
}

fn send_text(channel: &Channel, text: &str) {
    send_body(channel, text.to_owned());
}

fn send_body(channel: &Channel, text: String) {
    if let Err(error) = channel.send(InvokeResponseBody::Json(text)) {
        log::warn!("could not relay a frame to the UI: {error}");
    }
}
