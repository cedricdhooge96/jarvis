//! The gateway (Remote Part B, spec §5.2): only while the Remote HUD is on (the stored `enabled`,
//! set by `remote.on`/`remote.off` or `gateway.set`), a listener on `127.0.0.1` that serves the
//! built HUD ([`http`]) and one WebSocket per paired browser at `/ws` ([`ws`]), each socket
//! another client of the one actor.
//!
//! [`run`] is one task: it binds and unbinds as the settings change and reports each start
//! through [`GatewayPort::changed`], and, while a listener is up, which devices hold a socket on
//! it through [`GatewayPort::connected`] (spec S6), each time that set changes. It reaches the
//! actor only through the port (requests, pairing codes, sightings, reports) and reads it only
//! through `watch`es (settings, devices, snapshots) and its connections' queues, which the writer
//! fills by `try_send`: the actor never waits for the gateway, so no browser can stop the engine.
//!
//! User-flow P6 (Task 9, D1): while the start names a socket (on Mac and Linux, with the Remote
//! HUD on), a second listener serves the same router on that Unix socket, the Tailscale-only
//! channel `tailscale serve` proxies to. Its folder (`<data>/remote/`) is made owner-only
//! (`0700`), any old file at the path is removed before the bind, and the file is removed when
//! that listener goes (a new start without it, the gateway off, the engine's end). A change of
//! the socket alone keeps the loopback listener. Each listener's handlers know their
//! [`Channel`]. Task 10: the socket's listener knows the engine's own uid (its file's owner), so a
//! join there can tell Tailscale's process from another of the user's (D1), reads the
//! `--tailscale-peer-pid` file at each join, and its upgrade's Origin must be the desktop's
//! Tailscale address (T3).
//!
//! The socket's contract is `docs/hud-contract.md`'s.

mod http;
mod server;
mod traffic;
mod ws;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::middleware::map_response;
use axum::routing::get;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub use http::CSP;
use server::Limits;

use crate::domain::tailnet::Channel;
use crate::domain::{DeviceAuth, DeviceId, GatewaySettings, GatewayStatus};
use crate::stdio::{Connections, GatewayLink, GatewayPort, GatewayStart, Published};

/// The longest a socket may take to send its first message.
pub const FIRST_MESSAGE_WAIT: Duration = Duration::from_secs(10);
/// The longest a send to a socket may go without a byte written (Ruling RB-23): a socket that
/// does not read is closed, a slow one that takes a large frame bit by bit is not.
pub const SEND_WAIT: Duration = Duration::from_secs(30);
/// How often an authenticated socket is pinged (Ruling RB-23). A socket from which no byte came
/// since the previous ping, a pong or anything else, is closed: one dead without a FIN gives its
/// slot back within two pings.
pub const PING_EVERY: Duration = Duration::from_secs(25);
/// The most sockets that have not yet shown a token at once (Ruling RB-6).
pub const MAX_UNAUTHENTICATED: usize = 4;
/// The most sockets at once (Ruling RB-6).
pub const MAX_SOCKETS: usize = 16;
/// How long an unbind waits for the HTTP connections in flight before it lets them go.
const UNBIND_WAIT: Duration = Duration::from_secs(5);
/// The longest an HTTP connection may take to send a request head, its first or, kept alive,
/// its next (RB-26): the same 10 s a socket has for its first message.
pub const HEADER_WAIT: Duration = FIRST_MESSAGE_WAIT;
/// The most HTTP connections open at once, upgraded sockets included (RB-26). Above
/// [`MAX_SOCKETS`], so the sockets' own cap answers `503` before this one holds a page load
/// back; past it a connection waits in the kernel's backlog, holding no file descriptor of the
/// engine, until one closes.
pub const MAX_CONNECTIONS: usize = 64;
const _: () = assert!(MAX_CONNECTIONS >= 2 * MAX_SOCKETS);
/// The listener's bounds.
const LIMITS: Limits = Limits {
    header_wait: HEADER_WAIT,
    max_connections: MAX_CONNECTIONS,
    stall_wait: SEND_WAIT,
};
/// The wait before a bind that failed is tried again; each next wait doubles, up to
/// [`BIND_RETRY_MOST`] (RB-26).
pub const BIND_RETRY_FIRST: Duration = Duration::from_secs(2);
/// The longest wait between two tries to bind.
pub const BIND_RETRY_MOST: Duration = Duration::from_secs(60);

/// How the gateway was started.
#[derive(Debug, Clone)]
pub struct GatewayOptions {
    /// The built HUD (`--web-root`); without one, turning the gateway on is the error
    /// "no web root" and nothing listens.
    pub web_root: Option<PathBuf>,
    /// The protocol a socket's first message must name: the shell's.
    pub protocol: u32,
    /// A debug engine's `--tailscale-peer-pid`: the file that names the one peer that counts
    /// as Tailscale's on the Tailscale-only channel (D1), read at each join.
    pub peer_pid_file: Option<PathBuf>,
}

/// Binds and unbinds as `link`'s settings change, until the actor is gone.
///
/// Each start the actor hands out is reported: `listening`, or why not, and once more for each
/// later try to bind that changes that (RB-26: a failed bind is tried again). New settings
/// close the old listener and every socket on it first; the same settings again (A, B, A
/// coalesced in the `watch`) keep the listener and report it under the new start.
pub async fn run(link: GatewayLink, options: GatewayOptions) {
    let GatewayLink {
        port,
        mut settings,
        devices,
        snapshots,
        connections,
        socket_handoff,
    } = link;
    let clients = Clients {
        port,
        devices,
        snapshots,
        connections,
        slots: Arc::new(Slots::default()),
        presence: Arc::new(Presence::default()),
        protocol: options.protocol,
        peer_pid_file: options.peer_pid_file.clone(),
    };
    let mut present = clients.presence.subscribe();
    let mut applied: Option<GatewaySettings> = None;
    let mut listener: Option<Listener> = None;
    let mut socket: Option<(PathBuf, Listener)> = None;
    let mut status: Option<GatewayStatus> = None;
    let mut retry = BIND_RETRY_FIRST;
    'run: loop {
        let start = settings.borrow_and_update().clone();
        bind_socket(&start, &options, &clients, &socket_handoff, &mut socket).await;
        // A listener kept under the same settings stays (RB-19); with none, a new start, the
        // same settings again included, is a new try at once.
        if listener.is_none() || applied != Some(start.settings) {
            if let Some(old) = listener.take() {
                old.unbind().await;
            }
            applied = Some(start.settings);
            retry = BIND_RETRY_FIRST;
            status = try_listen(start.settings, &options, &clients, &mut listener).await;
        }
        let mut reported = None;
        // RB-26: a bind that failed is tried again while the settings stay, each wait twice
        // the one before, up to `BIND_RETRY_MOST`; the error stands between the tries, and a
        // change of the settings ends the wait at once. Without a web root no try can heal.
        while listener.is_none() {
            if !report(
                &clients.port,
                start.start_no,
                status.as_ref(),
                &mut reported,
            )
            .await
            {
                break 'run;
            }
            let retries =
                options.web_root.is_some() && matches!(status, Some(GatewayStatus::Failed(_)));
            // Settings first: an off that comes as a try falls due ends the wait, not the try.
            tokio::select! {
                biased;
                changed = settings.changed() => {
                    if changed.is_err() {
                        break 'run;
                    }
                    continue 'run;
                }
                () = tokio::time::sleep(retry), if retries => {
                    retry = (retry * 2).min(BIND_RETRY_MOST);
                    status = try_listen(start.settings, &options, &clients, &mut listener).await;
                    // Settings that changed while the try ran: the loop's top unbinds, or keeps
                    // the listener under the same settings, before anything is reported.
                    if settings.has_changed().unwrap_or(true) {
                        continue 'run;
                    }
                }
            }
        }
        if !report(
            &clients.port,
            start.start_no,
            status.as_ref(),
            &mut reported,
        )
        .await
        {
            break;
        }
        // The devices on the listener, under this start: the actor cleared them when it made the
        // start, so a listener kept across settings that went A, B and back to A says them again.
        // One reporter, the newest set each time: two tabs' opens and closes never race.
        loop {
            let devices = present.borrow_and_update().keys().cloned().collect();
            if !clients.port.connected(start.start_no, devices).await {
                break 'run;
            }
            tokio::select! {
                changed = settings.changed() => {
                    if changed.is_err() {
                        break 'run;
                    }
                    break;
                }
                // The sender lives in `clients`, beside this receiver: it never closes first.
                _ = present.changed() => {}
            }
        }
    }
    if let Some(old) = listener {
        old.unbind().await;
    }
    if let Some((_, old)) = socket {
        old.unbind().await;
    }
}

/// Listens on the start's socket while the gateway is on, and on no other: the old socket's
/// listener goes first (its file with it). A socket that cannot be made is a warning: the
/// loopback port serves all the same.
async fn bind_socket(
    start: &GatewayStart,
    options: &GatewayOptions,
    clients: &Clients,
    handoff: &SocketHandoff,
    socket: &mut Option<(PathBuf, Listener)>,
) {
    let wanted = start
        .socket
        .as_ref()
        .filter(|_| start.settings.enabled && options.web_root.is_some());
    if socket.as_ref().map(|(path, _)| path) == wanted {
        return;
    }
    if let Some((_, old)) = socket.take() {
        old.unbind().await;
    }
    // A socket the actor bound before `serve` (review I2); one not wanted is dropped, its file
    // with it.
    let prepared = handoff
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(path) = wanted else {
        return;
    };
    match listen_socket(path, prepared, start.settings.port(), options, clients).await {
        Ok(bound) => {
            tracing::info!(path = %path.display(), "the gateway listens on the Tailscale-only channel");
            *socket = Some((path.clone(), bound));
        }
        Err(reason) => tracing::warn!(%reason, "the Tailscale-only channel does not listen"),
    }
}

/// Binds by `settings` when they are on: the status to report, none when off; the listener goes
/// in `listener` when it binds.
async fn try_listen(
    settings: GatewaySettings,
    options: &GatewayOptions,
    clients: &Clients,
    listener: &mut Option<Listener>,
) -> Option<GatewayStatus> {
    if !settings.enabled {
        return None;
    }
    match listen(settings.port(), options, clients).await {
        Ok(bound) => {
            *listener = Some(bound);
            Some(GatewayStatus::Listening)
        }
        Err(reason) => Some(GatewayStatus::Failed(reason)),
    }
}

/// Tells the actor `status` under start `start_no` when it is not what `reported` already
/// told: a try that fails as the one before tells nothing new. `false` once the actor is gone.
async fn report(
    port: &GatewayPort,
    start_no: u64,
    status: Option<&GatewayStatus>,
    reported: &mut Option<GatewayStatus>,
) -> bool {
    let Some(status) = status else {
        return true;
    };
    if reported.as_ref() == Some(status) {
        return true;
    }
    match status {
        GatewayStatus::Listening => tracing::info!(start_no, "the gateway listens"),
        GatewayStatus::Failed(reason) => {
            tracing::warn!(start_no, %reason, "the gateway does not listen");
        }
    }
    *reported = Some(status.clone());
    port.changed(start_no, status.clone()).await
}

/// What every socket stands on, whatever listener took it.
#[derive(Debug, Clone)]
struct Clients {
    port: GatewayPort,
    devices: watch::Receiver<Arc<[DeviceAuth]>>,
    snapshots: watch::Receiver<Published>,
    connections: Arc<Connections>,
    slots: Arc<Slots>,
    /// The devices that hold a socket now.
    presence: Arc<Presence>,
    protocol: u32,
    /// A debug engine's `--tailscale-peer-pid` file, read at each join (D1).
    peer_pid_file: Option<PathBuf>,
}

/// One listener's state, shared by its handlers.
#[derive(Debug)]
struct Listening {
    /// The gateway's port, which a direct upgrade's `Host` must name.
    port: u16,
    /// The way its connections came (D1): the loopback port, or the Tailscale-only channel. A
    /// join pairs by itself on the channel only, and only there are Tailscale's headers read.
    channel: Channel,
    /// The engine's own uid, as the owner of the channel's socket file (none on the loopback
    /// port): a peer of this uid is another program of the user's, never Tailscale's (D1).
    own_uid: Option<u32>,
    /// The web root, canonical.
    root: PathBuf,
    clients: Clients,
    /// Closed when the listener goes: every socket on it closes, and no upgrade is taken.
    open: watch::Receiver<()>,
}

impl Listening {
    fn closed(&self) -> bool {
        self.open.has_changed().is_err()
    }

    /// The desktop's DNS name on the tailnet, as the newest snapshot shows Tailscale (the
    /// Origin rule on the channel, T3): none before the first snapshot or while Tailscale
    /// gives none.
    fn dns_name(&self) -> Option<String> {
        self.clients
            .snapshots
            .borrow()
            .as_ref()
            .and_then(|frame| frame.gateway.tailscale.dns_name.clone())
    }
}

/// A bound listener: dropping `open` ends it and every socket on it.
struct Listener {
    open: watch::Sender<()>,
    serving: JoinHandle<()>,
}

impl Listener {
    /// Closes every socket, stops taking connections and frees the port, all at once (the accept
    /// loop drops its listener first); HTTP requests in flight get up to [`UNBIND_WAIT`], then
    /// are let go. It returns once they have, so the next bind waits for them.
    async fn unbind(self) {
        drop(self.open);
        let mut serving = self.serving;
        if tokio::time::timeout(UNBIND_WAIT, &mut serving)
            .await
            .is_err()
        {
            serving.abort();
            let _ = serving.await;
        }
    }
}

/// Binds `127.0.0.1:<port>` and serves the web root there; why not, as `gateway.error` shows it.
async fn listen(
    port: u16,
    options: &GatewayOptions,
    clients: &Clients,
) -> Result<Listener, String> {
    let root = options.web_root.as_ref().ok_or("no web root")?;
    let root = tokio::fs::canonicalize(root)
        .await
        .map_err(|error| format!("the web root {}: {error}", root.display()))?;
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|error| format!("cannot listen on 127.0.0.1:{port}: {error}"))?;
    Ok(serve_on(
        tcp,
        root,
        port,
        (Channel::Loopback, None),
        clients,
        None,
    ))
}

/// The Tailscale-only channel's socket, bound and not yet served: `remote.on` binds it before
/// `serve` names it (review I2), so a socket that cannot be made stops the turn-on before
/// Tailscale is touched; the gateway takes it from the [`SocketHandoff`] when the start names
/// its path. Dropped untaken, its file goes, unless a newer socket is bound there since.
#[derive(Debug)]
pub struct PreparedSocket {
    path: PathBuf,
    #[cfg(unix)]
    listener: Option<std::os::unix::net::UnixListener>,
    /// The socket's file, with the guard that removes it only while it is this socket's: a
    /// second turn-on's socket bound at the same path since stays (re-review 1, issue 1).
    #[cfg(unix)]
    file: Option<SocketFile>,
}

impl PreparedSocket {
    /// The socket's path.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

/// The Tailscale-only channel's folder in the data folder (D1): owner-only, made fresh by
/// [`prepare_socket`].
const SOCKET_FOLDER: &str = "remote";
/// The Tailscale-only channel's socket in [`SOCKET_FOLDER`].
const SOCKET_NAME: &str = "gateway.sock";

/// The Tailscale-only channel's socket in the data folder `data`: `<data>/remote/gateway.sock`
/// (D1). A path of the controller's own machine, so it is joined here, not in `stdio/`.
#[must_use]
pub fn socket_path(data: &std::path::Path) -> PathBuf {
    data.join(SOCKET_FOLDER).join(SOCKET_NAME)
}

/// Where the actor leaves a socket it bound for the gateway to serve.
pub type SocketHandoff = Arc<Mutex<Option<PreparedSocket>>>;

/// Binds the Tailscale-only channel's socket at `path`, fresh, in an owner-only folder (D1):
/// the folder made and set to `0700`, any old file at the path removed, then the bind.
///
/// # Errors
/// Why the socket cannot be made, with its path.
#[cfg(unix)]
pub fn prepare_socket(path: &std::path::Path) -> Result<PreparedSocket, String> {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = path.parent().ok_or("the socket has no folder")?;
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("cannot make {} owner-only: {error}", folder.display()))?;
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot remove the old {}: {error}", path.display())),
    }
    let listener = std::os::unix::net::UnixListener::bind(path)
        .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
        .map_err(|error| format!("cannot listen on {}: {error}", path.display()))?;
    Ok(PreparedSocket {
        path: path.to_owned(),
        listener: Some(listener),
        file: Some(SocketFile::new(path.to_owned())),
    })
}

/// No Unix socket on this system (D2).
///
/// # Errors
/// Always.
#[cfg(not(unix))]
pub fn prepare_socket(_path: &std::path::Path) -> Result<PreparedSocket, String> {
    Err("no Unix socket on this system".to_owned())
}

/// Serves the Tailscale-only channel's socket at `path`: the one `prepared` (the actor's,
/// bound before `serve`) when it is for that path, else one bound now.
#[cfg(unix)]
async fn listen_socket(
    path: &std::path::Path,
    prepared: Option<PreparedSocket>,
    port: u16,
    options: &GatewayOptions,
    clients: &Clients,
) -> Result<Listener, String> {
    let root = options.web_root.as_ref().ok_or("no web root")?;
    let root = tokio::fs::canonicalize(root)
        .await
        .map_err(|error| format!("the web root {}: {error}", root.display()))?;
    let mut prepared = match prepared.filter(|prepared| prepared.path == path) {
        Some(prepared) => prepared,
        None => prepare_socket(path)?,
    };
    let listener = prepared.listener.take().ok_or("the socket was taken")?;
    let file = prepared.file.take();
    // The socket's file is the engine's own, made by its bind: its owner is the engine's uid.
    let own_uid = {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::symlink_metadata(path).ok().map(|meta| meta.uid())
    };
    let unix = tokio::net::UnixListener::from_std(listener)
        .map_err(|error| format!("cannot listen on {}: {error}", path.display()))?;
    Ok(serve_on(
        server::Acceptor::Unix(unix),
        root,
        port,
        (Channel::Socket, own_uid),
        clients,
        file,
    ))
}

/// No Unix socket on this system (D2): the loopback port only.
#[cfg(not(unix))]
#[expect(
    clippy::unused_async,
    reason = "the Unix one awaits, and the start awaits either one"
)]
async fn listen_socket(
    _path: &std::path::Path,
    _prepared: Option<PreparedSocket>,
    _port: u16,
    _options: &GatewayOptions,
    _clients: &Clients,
) -> Result<Listener, String> {
    Err("no Unix socket on this system".to_owned())
}

/// The socket's file, removed when the socket that made it goes, however it goes: only while
/// the file at the path is still this listener's (a socket bound there since by a new turn-on
/// stays).
#[derive(Debug)]
struct SocketFile(PathBuf, Option<(u64, u64)>);

impl SocketFile {
    #[cfg(unix)]
    fn new(path: PathBuf) -> Self {
        let id = file_id(&path);
        Self(path, id)
    }
}

/// The file's device and inode, on Unix.
fn file_id(path: &std::path::Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::symlink_metadata(path)
            .ok()
            .map(|meta| (meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

impl Drop for SocketFile {
    fn drop(&mut self) {
        if self.1.is_some() && file_id(&self.0) == self.1 {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

/// Serves the web root and `/ws` on `acceptor`, its handlers told `channel` and, on the
/// channel's socket, the engine's own uid.
fn serve_on(
    acceptor: impl Into<server::Acceptor>,
    root: PathBuf,
    port: u16,
    (channel, own_uid): (Channel, Option<u32>),
    clients: &Clients,
    file: Option<SocketFile>,
) -> Listener {
    let (open, closed) = watch::channel(());
    let shutdown = closed.clone();
    let state = Arc::new(Listening {
        port,
        channel,
        own_uid,
        root,
        clients: clients.clone(),
        open: closed,
    });
    let app = Router::new()
        .route("/ws", get(ws::upgrade))
        .fallback(http::static_file)
        .layer(map_response(http::security_headers))
        .with_state(state);
    let acceptor = acceptor.into();
    let serving = tokio::spawn(async move {
        // The file goes with the task: at an unbind, and when the runtime drops it.
        let _file = file;
        server::serve(acceptor, app, LIMITS, shutdown).await;
    });
    Listener { open, serving }
}

/// The sockets open now, as counted against [`MAX_UNAUTHENTICATED`] and [`MAX_SOCKETS`].
#[derive(Debug, Default)]
struct Slots {
    counts: Mutex<Counts>,
}

#[derive(Debug, Default)]
struct Counts {
    unauthenticated: usize,
    total: usize,
}

impl Slots {
    /// A slot for a new socket that has shown no token yet; none when the gateway is full.
    fn take(self: &Arc<Self>) -> Option<Slot> {
        let mut counts = self.counts();
        if counts.unauthenticated >= MAX_UNAUTHENTICATED || counts.total >= MAX_SOCKETS {
            return None;
        }
        counts.unauthenticated += 1;
        counts.total += 1;
        Some(Slot {
            slots: Arc::clone(self),
            authenticated: false,
        })
    }

    fn counts(&self) -> std::sync::MutexGuard<'_, Counts> {
        // Nothing panics while holding the lock; the counts stay consistent.
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One socket's place in [`Slots`], given back when it is dropped.
#[derive(Debug)]
struct Slot {
    slots: Arc<Slots>,
    authenticated: bool,
}

impl Slot {
    /// The socket showed a good token or paired: it no longer counts as unauthenticated.
    fn authenticate(&mut self) {
        if !self.authenticated {
            self.authenticated = true;
            self.slots.counts().unauthenticated -= 1;
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut counts = self.slots.counts();
        counts.total -= 1;
        if !self.authenticated {
            counts.unauthenticated -= 1;
        }
    }
}

/// The devices that hold a socket now, each with its number of sockets (two tabs are one
/// device): the `watch` changes only when a device's first socket opens or its last one closes.
#[derive(Debug)]
struct Presence(watch::Sender<BTreeMap<DeviceId, usize>>);

impl Default for Presence {
    fn default() -> Self {
        Self(watch::Sender::new(BTreeMap::new()))
    }
}

impl Presence {
    /// Counts a socket of device `id` until the [`Present`] is dropped, which every way a socket
    /// ends does: the client went, a revoke, the listener's close.
    fn enter(self: &Arc<Self>, id: DeviceId) -> Present {
        self.0.send_if_modified(|counts| {
            let count = counts.entry(id.clone()).or_default();
            *count += 1;
            *count == 1
        });
        Present {
            presence: Arc::clone(self),
            id,
        }
    }

    fn subscribe(&self) -> watch::Receiver<BTreeMap<DeviceId, usize>> {
        self.0.subscribe()
    }

    /// The devices that hold a socket now.
    #[cfg(test)]
    fn devices(&self) -> std::collections::BTreeSet<DeviceId> {
        self.0.borrow().keys().cloned().collect()
    }
}

/// One socket of a device, counted in [`Presence`] while it lives.
#[derive(Debug)]
struct Present {
    presence: Arc<Presence>,
    id: DeviceId,
}

impl Drop for Present {
    fn drop(&mut self) {
        self.presence.0.send_if_modified(|counts| {
            let Some(count) = counts.get_mut(&self.id) else {
                return false;
            };
            *count -= 1;
            if *count > 0 {
                return false;
            }
            counts.remove(&self.id);
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::time::Duration;

    use tempfile::TempDir;
    use tokio::sync::{mpsc, watch};
    use tokio::time::Instant;

    use super::{
        BIND_RETRY_FIRST, BIND_RETRY_MOST, GatewayOptions, MAX_SOCKETS, MAX_UNAUTHENTICATED,
        Presence, Slots, run,
    };
    use crate::domain::{DeviceAuth, DeviceId, GatewaySettings, GatewayStatus};
    use crate::protocol::PROTOCOL_VERSION;
    use crate::stdio::{GatewayLink, GatewayMessage, GatewayPort, GatewayStart, Published};

    /// A gateway's task over no actor: its settings, and what it told the actor.
    struct Running {
        settings: watch::Sender<GatewayStart>,
        heard: mpsc::UnboundedReceiver<GatewayMessage>,
        _devices: watch::Sender<Arc<[DeviceAuth]>>,
        _snapshots: watch::Sender<Published>,
        _web: TempDir,
    }

    impl Running {
        /// The gateway's task, on with `port`, serving an empty web root.
        fn on(port: u16) -> Self {
            let web = TempDir::new().unwrap();
            let (gateway_port, heard) = GatewayPort::recording();
            let (settings, settings_rx) = watch::channel(GatewayStart {
                start_no: 1,
                settings: GatewaySettings::new(true, port).unwrap(),
                socket: None,
            });
            let (devices, devices_rx) = watch::channel(Arc::from(Vec::new()));
            let (snapshots, snapshots_rx) = watch::channel(None);
            let link = GatewayLink {
                port: gateway_port,
                settings: settings_rx,
                devices: devices_rx,
                snapshots: snapshots_rx,
                connections: Arc::default(),
                socket_handoff: super::SocketHandoff::default(),
            };
            let options = GatewayOptions {
                web_root: Some(web.path().to_owned()),
                protocol: PROTOCOL_VERSION,
                peer_pid_file: None,
            };
            tokio::spawn(run(link, options));
            Self {
                settings,
                heard,
                _devices: devices,
                _snapshots: snapshots,
                _web: web,
            }
        }

        /// The next listener report: its start and status, within 10 minutes of the paused
        /// clock.
        async fn report(&mut self) -> (u64, GatewayStatus) {
            let next = async {
                loop {
                    if let GatewayMessage::Changed { start_no, status } =
                        self.heard.recv().await.expect("the gateway runs")
                    {
                        return (start_no, status);
                    }
                }
            };
            tokio::time::timeout(Duration::from_secs(600), next)
                .await
                .expect("a report within 10 minutes")
        }

        /// New settings, a new start, as the actor hands them out.
        fn set(&self, enabled: bool, port: u16) {
            self.settings.send_modify(|start| {
                start.start_no += 1;
                start.settings = GatewaySettings::new(enabled, port).unwrap();
            });
        }

        /// The listener reports told so far, none waited for.
        fn reports_so_far(&mut self) -> Vec<GatewayStatus> {
            let mut reports = Vec::new();
            while let Ok(message) = self.heard.try_recv() {
                if let GatewayMessage::Changed { status, .. } = message {
                    reports.push(status);
                }
            }
            reports
        }
    }

    /// A port another listener holds, until the listener is dropped.
    fn taken_port() -> (std::net::TcpListener, u16) {
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        (taken, port)
    }

    /// RB-26: a gateway stored as on whose port is busy listens once the port is free, with
    /// no toggle: tried again 2 s after the failure, then 4 s after that, the error shown
    /// between the tries.
    #[tokio::test(start_paused = true)]
    async fn a_busy_port_is_tried_again_until_it_is_free() {
        let (taken, port) = taken_port();
        let mut gateway = Running::on(port);
        let (start_no, failed) = gateway.report().await;
        assert!(
            matches!(&failed, GatewayStatus::Failed(reason) if reason.contains("cannot listen")),
            "{failed:?}"
        );
        let started = Instant::now();

        tokio::time::sleep(BIND_RETRY_FIRST + Duration::from_secs(1)).await;
        assert_eq!(
            gateway.reports_so_far(),
            [],
            "the same error is not told again"
        );
        drop(taken);

        assert_eq!(gateway.report().await, (start_no, GatewayStatus::Listening));
        assert_eq!(
            started.elapsed(),
            BIND_RETRY_FIRST * 3,
            "2 s, then 4 s more"
        );
    }

    /// Turning the gateway off ends the tries: the freed port stays free.
    #[tokio::test(start_paused = true)]
    async fn turning_the_gateway_off_stops_the_tries() {
        let (taken, port) = taken_port();
        let mut gateway = Running::on(port);
        gateway.report().await;

        gateway.set(false, port);
        tokio::time::sleep(Duration::from_secs(1)).await;
        drop(taken);
        tokio::time::sleep(BIND_RETRY_MOST * 3).await;

        assert_eq!(gateway.reports_so_far(), []);
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
    }

    /// New settings end the wait at once: the new port is tried then, not at the next try.
    #[tokio::test(start_paused = true)]
    async fn new_settings_end_the_wait_at_once() {
        let (_taken, port) = taken_port();
        let (free, other) = taken_port();
        drop(free);
        let mut gateway = Running::on(port);
        gateway.report().await;
        let started = Instant::now();

        gateway.set(true, other);

        assert_eq!(gateway.report().await, (2, GatewayStatus::Listening));
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    /// Spec S6: two tabs are one device; it is present from its first socket's open to its last
    /// one's close, and only those two moments change the `watch`.
    #[test]
    fn a_device_is_present_from_its_first_socket_to_its_last() {
        let presence = Arc::new(Presence::default());
        let mut seen = presence.subscribe();
        let id = DeviceId::from_bytes([0xa1; 8]);

        let first = presence.enter(id.clone());
        assert!(seen.has_changed().unwrap());
        seen.mark_unchanged();
        let second = presence.enter(id.clone());
        assert!(!seen.has_changed().unwrap(), "a second tab changes nothing");

        drop(first);
        assert!(!seen.has_changed().unwrap(), "one tab is still open");
        assert_eq!(presence.devices(), BTreeSet::from([id]));

        drop(second);
        assert!(seen.has_changed().unwrap());
        assert_eq!(presence.devices(), BTreeSet::new());
    }

    #[test]
    fn at_most_4_sockets_wait_for_their_first_message() {
        let slots = Arc::new(Slots::default());
        let mut waiting: Vec<_> = (0..MAX_UNAUTHENTICATED)
            .map(|_| slots.take().unwrap())
            .collect();
        assert!(slots.take().is_none());

        waiting[0].authenticate();

        assert!(
            slots.take().is_some(),
            "an authenticated socket frees its waiting place"
        );
    }

    /// Re-review 1, issue 1: a prepared socket dropped after a second one was bound at its path
    /// leaves the second one's file.
    #[cfg(unix)]
    #[test]
    fn a_dropped_prepared_socket_leaves_a_newer_one() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("remote").join("gateway.sock");
        let first = super::prepare_socket(&path).unwrap();
        let second = super::prepare_socket(&path).unwrap();

        drop(first);

        assert!(path.exists(), "the second socket's file stays");
        drop(second);
        assert!(
            !path.exists(),
            "a socket dropped untaken takes its own file"
        );
    }

    /// Re-review 1, issue 3: the socket file's guard removes the file only while it is still
    /// the one it was made for.
    #[cfg(unix)]
    #[test]
    fn a_socket_file_leaves_a_socket_bound_after_it() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("gateway.sock");
        let old = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let file = super::SocketFile::new(path.clone());
        std::fs::remove_file(&path).unwrap();
        let _new = std::os::unix::net::UnixListener::bind(&path).unwrap();

        drop(file);
        drop(old);

        assert!(path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_file_of_a_listener_goes_with_it() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("gateway.sock");
        let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();

        drop(super::SocketFile::new(path.clone()));

        assert!(!path.exists());
    }

    #[test]
    fn at_most_16_sockets_at_once_and_a_closed_one_frees_its_slot() {
        let slots = Arc::new(Slots::default());
        let mut open = Vec::new();
        for _ in 0..MAX_SOCKETS {
            let mut slot = slots.take().unwrap();
            slot.authenticate();
            open.push(slot);
        }
        assert!(slots.take().is_none());

        drop(open.pop());

        assert!(slots.take().is_some());
    }
}
