//! What a socket's connection carried, in bytes: what tells a slow socket from a dead one.
//!
//! axum's WebSocket shows a frame only once it is whole, and its `send` only once all of it is
//! written. So each accepted connection counts its bytes as the kernel moves them ([`Counted`]),
//! and the accept loop (`server`) hands the count to the socket's handler through
//! `ConnectInfo` ([`Traffic`]): a send is cut when no byte went out for a whole wait, not when
//! a large frame takes long (Ruling RB-23), and a ping is unanswered when no byte came in.
//! A connection is a TCP or a Unix stream ([`Stream`], user-flow P6 Task 9).

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::OwnedSemaphorePermit;

/// One connection's bytes read and written so far.
#[derive(Debug, Clone, Default)]
pub(super) struct Traffic(Arc<Counts>);

#[derive(Debug, Default)]
struct Counts {
    read: AtomicU64,
    written: AtomicU64,
}

impl Traffic {
    /// The bytes read from the client so far.
    pub(super) fn read(&self) -> u64 {
        self.0.read.load(Ordering::Relaxed)
    }

    /// The bytes written to the client so far.
    pub(super) fn written(&self) -> u64 {
        self.0.written.load(Ordering::Relaxed)
    }

    /// Counts `bytes` more read.
    pub(super) fn add_read(&self, bytes: usize) {
        self.0.read.fetch_add(as_u64(bytes), Ordering::Relaxed);
    }

    /// Counts `bytes` more written.
    pub(super) fn add_written(&self, bytes: usize) {
        self.0.written.fetch_add(as_u64(bytes), Ordering::Relaxed);
    }
}

fn as_u64(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// The process at the other end of a Unix socket connection, as the kernel says at accept
/// (`peer_cred`, T10): what tells Tailscale's process from another of the user's (D1). A TCP
/// connection has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Peer {
    /// Its user id.
    pub uid: u32,
    /// Its process id, where the system gives one.
    pub pid: Option<i32>,
}

/// An accepted connection: on the loopback port, or on the Tailscale-only channel's Unix
/// socket (user-flow P6, D1).
pub(super) enum Stream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
}

impl From<TcpStream> for Stream {
    fn from(stream: TcpStream) -> Self {
        Self::Tcp(stream)
    }
}

#[cfg(unix)]
impl From<tokio::net::UnixStream> for Stream {
    fn from(stream: tokio::net::UnixStream) -> Self {
        Self::Unix(stream)
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Tcp(io) => Pin::new(io).poll_read(cx, buf),
            #[cfg(unix)]
            Self::Unix(io) => Pin::new(io).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Tcp(io) => Pin::new(io).poll_write(cx, buf),
            #[cfg(unix)]
            Self::Unix(io) => Pin::new(io).poll_write(cx, buf),
        }
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Tcp(io) => Pin::new(io).poll_write_vectored(cx, bufs),
            #[cfg(unix)]
            Self::Unix(io) => Pin::new(io).poll_write_vectored(cx, bufs),
        }
    }

    fn is_write_vectored(&self) -> bool {
        match self {
            Self::Tcp(io) => io.is_write_vectored(),
            #[cfg(unix)]
            Self::Unix(io) => io.is_write_vectored(),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Tcp(io) => Pin::new(io).poll_flush(cx),
            #[cfg(unix)]
            Self::Unix(io) => Pin::new(io).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Tcp(io) => Pin::new(io).poll_shutdown(cx),
            #[cfg(unix)]
            Self::Unix(io) => Pin::new(io).poll_shutdown(cx),
        }
    }
}

/// An accepted connection that counts what it reads and writes, holding its place under the
/// gateway's cap on open connections until it is dropped: an upgraded socket keeps it too.
pub(super) struct Counted {
    io: Stream,
    traffic: Traffic,
    _permit: OwnedSemaphorePermit,
}

impl Counted {
    /// `io`, counted in `traffic`, open under `permit`.
    pub(super) fn new(
        io: impl Into<Stream>,
        traffic: Traffic,
        permit: OwnedSemaphorePermit,
    ) -> Self {
        Self {
            io: io.into(),
            traffic,
            _permit: permit,
        }
    }
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.io).poll_read(cx, buf))?;
        self.traffic.add_read(buf.filled().len() - before);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.io).poll_write(cx, buf))?;
        self.traffic.add_written(written);
        Poll::Ready(Ok(written))
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.io).poll_write_vectored(cx, bufs))?;
        self.traffic.add_written(written);
        Poll::Ready(Ok(written))
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::Semaphore;

    use super::{Counted, Traffic};

    /// The count is the connection's own bytes, each way, as they move.
    #[tokio::test]
    async fn an_accepted_connection_counts_its_bytes_each_way() {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = tcp.local_addr().unwrap();
        let mut client = TcpStream::connect(address).await.unwrap();
        let (stream, _) = tcp.accept().await.unwrap();
        let traffic = Traffic::default();
        let permit = Arc::new(Semaphore::new(1)).acquire_owned().await.unwrap();
        let mut accepted = Counted::new(stream, traffic.clone(), permit);

        client.write_all(b"hello").await.unwrap();
        let mut read = [0; 5];
        accepted.read_exact(&mut read).await.unwrap();
        accepted.write_all(b"pong!!!").await.unwrap();

        assert_eq!((traffic.read(), traffic.written()), (5, 7));
    }

    /// A connection holds its place under the cap until it is dropped.
    #[tokio::test]
    async fn a_connection_gives_its_place_back_when_dropped() {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _client = TcpStream::connect(tcp.local_addr().unwrap()).await.unwrap();
        let (stream, _) = tcp.accept().await.unwrap();
        let places = Arc::new(Semaphore::new(1));
        let permit = Arc::clone(&places).acquire_owned().await.unwrap();

        let accepted = Counted::new(stream, Traffic::default(), permit);
        assert_eq!(places.available_permits(), 0);
        drop(accepted);

        assert_eq!(places.available_permits(), 1);
    }
}
