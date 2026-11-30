//! The gateway's accept loop: each connection served by hyper's HTTP/1 with a header read
//! timeout, at most a fixed number open at once (RB-26).
//!
//! It accepts on the loopback port or on the Tailscale-only channel's Unix socket ([`Acceptor`],
//! user-flow P6 Task 9); a connection is the same either way, but that on the socket the kernel
//! names its peer (`peer_cred`, Task 10), which each request carries as `ConnectInfo<Option<Peer>>`.
//!
//! It replaces `axum::serve`, which sets no hyper timer (so hyper's header read timeout never
//! runs) and has no cap on open connections: a local process could open connections that never
//! send a request until the engine ran out of file descriptors. The router stays axum's.
//!
//! - **Header wait:** a connection must send a whole request head within the wait, its first
//!   and each next one (hyper starts the wait again when a keep-alive connection goes idle), or
//!   hyper closes it. An upgraded socket has left hyper and is never cut by it.
//! - **Cap:** each open connection holds a permit, in its I/O, so an upgraded socket holds its
//!   own until it closes. With every permit out the loop accepts nothing: a further connection
//!   waits in the kernel's backlog, which costs the engine no file descriptor, and is served
//!   once a permit comes back, at worst one header wait later.
//! - **Stall:** a connection the gateway wrote no byte to for the stall wait is closed, a
//!   response it does not read included, so a client that asks and never reads gives its
//!   permit back, whatever it sends meanwhile. Like a socket's send (Ruling RB-23) it stops a non-reader, not a slow reader:
//!   a phone that takes a large file a little at a time keeps its connection. An upgraded socket
//!   has left this watch too (its own sends and pings bound it).

use std::io;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tower::ServiceExt as _;

use super::traffic::{Counted, Peer, Stream, Traffic};

/// What a [`serve`] accepts on: the loopback port, or the Tailscale-only channel's Unix socket
/// (user-flow P6, D1). Dropping it frees the port; the socket's file is the gateway's to remove.
pub(super) enum Acceptor {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(tokio::net::UnixListener),
}

impl From<TcpListener> for Acceptor {
    fn from(listener: TcpListener) -> Self {
        Self::Tcp(listener)
    }
}

impl Acceptor {
    /// The next connection, and on the Unix socket its peer (D1): a peer the kernel does not
    /// name is none, which pairs nothing by itself.
    async fn accept(&self) -> io::Result<(Stream, Option<Peer>)> {
        match self {
            Self::Tcp(listener) => listener
                .accept()
                .await
                .map(|(stream, _)| (stream.into(), None)),
            #[cfg(unix)]
            Self::Unix(listener) => listener.accept().await.map(|(stream, _)| {
                let peer = stream.peer_cred().ok().map(|cred| Peer {
                    uid: cred.uid(),
                    pid: cred.pid(),
                });
                (stream.into(), peer)
            }),
        }
    }
}

/// How a [`serve`] bounds its connections.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    /// The longest a connection may take to send a request head.
    pub header_wait: Duration,
    /// The most connections open at once, upgraded sockets included.
    pub max_connections: usize,
    /// The longest the gateway may write no byte to a connection before it is closed.
    pub stall_wait: Duration,
}

/// Serves `app` on `tcp` until `shutdown` changes or its sender goes; then stops accepting,
/// drops `tcp` (the port is free at once), lets each connection finish the request in flight
/// and returns once all have ended. Each request carries its connection's [`Traffic`] as
/// `ConnectInfo<Traffic>`. Dropping the future (an aborted task) drops every connection.
pub(super) async fn serve(
    tcp: impl Into<Acceptor>,
    app: Router,
    limits: Limits,
    mut shutdown: watch::Receiver<()>,
) {
    let tcp: Acceptor = tcp.into();
    let permits = Arc::new(Semaphore::new(limits.max_connections));
    let mut connections = JoinSet::new();
    let (closing, closed) = watch::channel(());
    loop {
        while connections.try_join_next().is_some() {}
        let permit = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            permit = Arc::clone(&permits).acquire_owned() => match permit {
                Ok(permit) => permit,
                // The semaphore is never closed.
                Err(_) => break,
            },
        };
        let accepted = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            accepted = tcp.accept() => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(stream) => stream,
            Err(error) => {
                if accept_failed(&error, &mut shutdown).await {
                    continue;
                }
                break;
            }
        };
        let traffic = Traffic::default();
        let io = Counted::new(stream, traffic.clone(), permit);
        connections.spawn(connection(
            io,
            (traffic, peer),
            app.clone(),
            limits,
            closed.clone(),
        ));
    }
    drop(tcp);
    drop(closing);
    while connections.join_next().await.is_some() {}
}

/// One connection: HTTP/1 with upgrades, closed when no request head comes within the header
/// wait or the gateway writes it no byte for the stall wait, and shut down gracefully once `closing`'s sender
/// goes. Hyper's connection future ends at an upgrade, which hands the socket on: the stall
/// watch ends with it. Each request carries the connection's [`Traffic`] and its [`Peer`] (none
/// on TCP) as `ConnectInfo`.
async fn connection(
    io: Counted,
    (traffic, peer): (Traffic, Option<Peer>),
    app: Router,
    limits: Limits,
    mut closing: watch::Receiver<()>,
) {
    let watched = traffic.clone();
    let service = service_fn(move |mut request: hyper::Request<Incoming>| {
        let extensions = request.extensions_mut();
        extensions.insert(ConnectInfo(traffic.clone()));
        extensions.insert(ConnectInfo(peer));
        app.clone().oneshot(request)
    });
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(limits.header_wait);
    let mut served = pin!(
        builder
            .serve_connection(TokioIo::new(io), service)
            .with_upgrades()
    );
    let mut stall = pin!(stalled(&watched, limits.stall_wait));
    let ended = tokio::select! {
        ended = served.as_mut() => ended,
        () = stall.as_mut() => {
            tracing::debug!("a gateway connection that took no byte is closed");
            return;
        }
        _ = closing.changed() => {
            served.as_mut().graceful_shutdown();
            tokio::select! {
                ended = served.as_mut() => ended,
                () = stall => return,
            }
        }
    };
    if let Err(error) = ended {
        tracing::debug!(%error, "a gateway connection ended");
    }
}

/// Resolves once the gateway wrote no byte to `traffic` for a whole `wait`. It looks once per
/// `wait`, so it resolves between one and two waits after the last byte written. Bytes read do
/// not count: a client that trickles bytes in while it takes nothing must not keep its place
/// (hyper reads none while its write waits, but the watch does not lean on that), and a quiet
/// keep-alive connection is closed by the header wait long before.
async fn stalled(traffic: &Traffic, wait: Duration) {
    let mut written = traffic.written();
    loop {
        tokio::time::sleep(wait).await;
        let now = traffic.written();
        if now == written {
            return;
        }
        written = now;
    }
}

/// How long the loop waits after an accept that failed for want of a resource.
const ACCEPT_RETRY: Duration = Duration::from_secs(1);

/// An accept that failed: a connection reset before it was taken is skipped at once; any
/// other error (the process is out of file descriptors) waits [`ACCEPT_RETRY`] before the next
/// try, so the loop does not spin, unless `shutdown` comes first. Whether to go on accepting.
async fn accept_failed(error: &io::Error, shutdown: &mut watch::Receiver<()>) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
    ) {
        return true;
    }
    tracing::warn!(%error, "the gateway could not accept a connection");
    tokio::select! {
        biased;
        _ = shutdown.changed() => false,
        () = tokio::time::sleep(ACCEPT_RETRY) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use axum::Router;
    use axum::extract::ConnectInfo;
    use axum::extract::ws::{Message, WebSocketUpgrade};
    use axum::response::Response;
    use axum::routing::get;
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpSocket, TcpStream};
    use tokio::sync::watch;
    use tokio::task::JoinHandle;
    use tokio_tungstenite::tungstenite;

    use super::{ACCEPT_RETRY, Limits, accept_failed, serve};
    use crate::gateway::traffic::Traffic;

    /// Short enough for a test on the real clock; the paused one would jump while a test
    /// waits on the kernel.
    const WAIT: Duration = Duration::from_millis(300);
    /// How long a test waits for what must happen.
    const LONG: Duration = Duration::from_secs(10);
    /// A body far larger than what a non-reader's buffers and the server's send buffer hold.
    const BIG: usize = 16 * 1024 * 1024;

    /// `/` answers "ok"; `/ws` echoes each text with the bytes its connection read before and
    /// after it, through `ConnectInfo<Traffic>`.
    fn app() -> Router {
        async fn echo(
            ConnectInfo(traffic): ConnectInfo<Traffic>,
            upgrade: WebSocketUpgrade,
        ) -> Response {
            upgrade.on_upgrade(move |mut socket| async move {
                let mut before = traffic.read();
                while let Some(Ok(Message::Text(text))) = socket.recv().await {
                    let after = traffic.read();
                    let answer = format!("{text} {before} {after}");
                    if socket.send(Message::Text(answer.into())).await.is_err() {
                        return;
                    }
                    before = after;
                }
            })
        }
        Router::new()
            .route("/", get(|| async { "ok" }))
            .route("/big", get(|| async { vec![b'x'; BIG] }))
            .route("/ws", get(echo))
    }

    /// A server on a free port with `max_connections`, and what stops it.
    struct Server {
        port: u16,
        stop: watch::Sender<()>,
        serving: JoinHandle<()>,
    }

    async fn server(max_connections: usize) -> Server {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let (stop, stopped) = watch::channel(());
        let limits = Limits {
            header_wait: WAIT,
            max_connections,
            stall_wait: WAIT,
        };
        let serving = tokio::spawn(serve(tcp, app(), limits, stopped));
        Server {
            port,
            stop,
            serving,
        }
    }

    /// Reads until the server closes the connection; what came before the close.
    async fn read_to_close(stream: &mut TcpStream) -> String {
        let mut read = Vec::new();
        tokio::time::timeout(LONG, stream.read_to_end(&mut read))
            .await
            .expect("closed within 10 s")
            .expect("a clean close");
        String::from_utf8_lossy(&read).into_owned()
    }

    /// RB-26: a connection that sends nothing is closed once the header wait is over (hyper
    /// may write a `408` first).
    #[tokio::test]
    async fn a_connection_that_sends_nothing_is_closed_after_the_header_wait() {
        let server = server(4).await;
        let mut idle = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();
        let started = Instant::now();

        let said = read_to_close(&mut idle).await;

        assert!(started.elapsed() >= WAIT, "{:?}", started.elapsed());
        assert!(
            said.is_empty() || said.starts_with("HTTP/1.1 408"),
            "{said}"
        );
    }

    /// RB-26: with every connection taken by idle ones, the next waits in the backlog and is
    /// served once the idle ones time out.
    #[tokio::test]
    async fn a_request_over_the_cap_is_served_once_idle_connections_time_out() {
        let server = server(2).await;
        // Before the idle connections: the first one's header wait may start at its connect.
        let started = Instant::now();
        let mut idle = Vec::new();
        for _ in 0..2 {
            idle.push(
                TcpStream::connect(("127.0.0.1", server.port))
                    .await
                    .unwrap(),
            );
        }
        let mut request = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();

        request
            .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let answer = read_to_close(&mut request).await;

        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.ends_with("ok"), "{answer}");
        assert!(started.elapsed() >= WAIT, "it waited for a permit");
        for mut stream in idle {
            read_to_close(&mut stream).await;
        }
    }

    /// An upgraded socket has left hyper: neither the header wait nor the stall watch (both
    /// `WAIT` here) cuts it while it is quiet past them, and its connection's bytes count
    /// through `ConnectInfo<Traffic>` as they move (the pings read them).
    #[tokio::test]
    async fn an_established_websocket_outlives_the_header_wait_and_counts_its_bytes() {
        let server = server(4).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/ws", server.port))
                .await
                .unwrap();

        tokio::time::sleep(WAIT * 3).await;
        socket
            .send(tungstenite::Message::Text("a pong's worth".into()))
            .await
            .unwrap();
        let answer = tokio::time::timeout(LONG, socket.next())
            .await
            .expect("an answer within 10 s")
            .expect("the socket is open")
            .unwrap();

        let words: Vec<&str> = answer.to_text().unwrap().rsplitn(3, ' ').collect();
        let (after, before): (u64, u64) = (words[0].parse().unwrap(), words[1].parse().unwrap());
        assert!(after > before, "{answer}");
    }

    /// RB-26, the final review: clients that ask for a large body and never read it give
    /// their places back once the gateway wrote them no byte for the stall wait, so the next
    /// request is served.
    #[tokio::test]
    async fn a_client_that_never_reads_its_answer_gives_its_place_back() {
        let server = server(2).await;
        let started = Instant::now();
        let mut stuck = Vec::new();
        for _ in 0..2 {
            let socket = TcpSocket::new_v4().unwrap();
            socket.set_recv_buffer_size(4096).unwrap();
            let mut stream = socket
                .connect(([127, 0, 0, 1], server.port).into())
                .await
                .unwrap();
            stream
                .write_all(b"GET /big HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                .await
                .unwrap();
            stuck.push(stream);
        }
        let mut request = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();

        request
            .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let answer = read_to_close(&mut request).await;

        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(started.elapsed() >= WAIT, "it waited for a place");
        drop(stuck);
    }

    /// The re-review: a client that never reads its answer and trickles bytes after its
    /// request moves bytes in, but the gateway can write nothing to it, so it gives its place
    /// back like any other stalled one. (A trickled body alone holds nothing: hyper closes a
    /// connection whose request body the handler did not read.)
    #[tokio::test]
    async fn a_client_that_never_reads_and_trickles_bytes_gives_its_place_back() {
        let server = server(1).await;
        let socket = TcpSocket::new_v4().unwrap();
        socket.set_recv_buffer_size(4096).unwrap();
        let mut trickler = socket
            .connect(([127, 0, 0, 1], server.port).into())
            .await
            .unwrap();
        trickler
            .write_all(b"GET /big HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let trickle = tokio::spawn(async move {
            while trickler.write_all(b"x").await.is_ok() {
                tokio::time::sleep(WAIT / 3).await;
            }
        });
        let mut request = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();
        request
            .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();

        let answer = tokio::time::timeout(WAIT * 8, read_to_close(&mut request)).await;

        trickle.abort();
        let answer = answer.expect("served once the trickler's place came back");
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    }

    /// An upgraded socket holds its place under the cap until it closes: with the one place
    /// taken by a socket a request waits, and is served once the socket closes.
    #[tokio::test]
    async fn an_open_websocket_holds_its_place_under_the_cap() {
        let server = server(1).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/ws", server.port))
                .await
                .unwrap();
        let mut request = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();
        request
            .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();

        let mut early = [0; 1];
        let waited = tokio::time::timeout(WAIT * 2, request.read(&mut early)).await;
        assert!(waited.is_err(), "answered while the socket held the place");
        socket.close(None).await.unwrap();
        while socket.next().await.is_some() {}
        let answer = read_to_close(&mut request).await;

        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    }

    /// An accept that failed for want of a resource waits before the next try, but a shutdown
    /// ends that wait at once.
    #[tokio::test(start_paused = true)]
    async fn an_accept_error_waits_unless_the_gateway_stops() {
        let out_of_files = std::io::Error::other("too many open files");
        let (stop, mut stopped) = watch::channel(());
        let started = tokio::time::Instant::now();

        assert!(accept_failed(&out_of_files, &mut stopped).await);
        assert_eq!(started.elapsed(), ACCEPT_RETRY);

        drop(stop);
        assert!(!accept_failed(&out_of_files, &mut stopped).await);
        assert_eq!(started.elapsed(), ACCEPT_RETRY, "no second wait");
    }

    /// Shutdown frees the port at once and ends an idle connection: the serve returns.
    #[tokio::test]
    async fn a_shutdown_frees_the_port_and_ends_the_connections() {
        let server = server(4).await;
        let mut idle = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();
        // One request answered, so the connection is accepted and kept alive: one still in
        // the backlog would be reset, not closed, when the listener goes.
        idle.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"ok") {
            let mut chunk = [0; 256];
            let read = idle.read(&mut chunk).await.unwrap();
            assert!(read > 0, "{}", String::from_utf8_lossy(&answer));
            answer.extend_from_slice(&chunk[..read]);
        }

        drop(server.stop);
        tokio::time::timeout(LONG, server.serving)
            .await
            .expect("the serve ended within 10 s")
            .unwrap();

        read_to_close(&mut idle).await;
        assert!(TcpListener::bind(("127.0.0.1", server.port)).await.is_ok());
    }
}
