//! `fake-tailscale`: the `tailscale` of the engine's tests and the gateway e2e (D16). No
//! network but loopback, no tailnet. One binary, two roles:
//!
//! - **The CLI**, from the state file named by `FAKE_TAILSCALE_STATE` (`testkit::tailscale`):
//!   `version`; `status --json`; `serve status --json`; `serve --bg --https=<port>
//!   [--set-path=<path>] <target>` (target `unix:<path>` or `http://127.0.0.1:<port>`);
//!   `serve --https=<port> --set-path=<path> off` (that path only) and `serve --https=<port>
//!   off` (the whole port). Each call appends its argv to `argv.log` beside the state file.
//!   With Serve not allowed, `serve --bg` prints T7's lines to stderr and exits 1, or (the
//!   state's `refusal`, as the real CLI does) prints them on stdout and exits 0, or prints them
//!   on stdout and waits.
//! - **The proxy** (`__proxy <port>`), which `serve --bg` starts detached for an HTTPS port that
//!   has none: a free loopback port, written to the state file with its pid (and the pid to
//!   `peer.pid`). It forwards HTTP/1 and WebSocket upgrades to the handler of the request's
//!   path. It drops every `Tailscale-*` and `X-Forwarded-*` header and the `X-Fake-Tailnet-*`
//!   headers the client sent; sets `X-Forwarded-Host` to the client's `Host` (the DNS name when
//!   it sent none), `X-Forwarded-Proto` to `https` (T3, assumed) and `X-Forwarded-For` to the request's source, or to
//!   `X-Fake-Tailnet-Source` when given; and adds `Tailscale-User-Login` from
//!   `X-Fake-Tailnet-Login` (absent: none, as from a tagged source). It ends when its port is
//!   off, or its state file is gone, within a second.

use std::convert::Infallible;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{Either, Empty};
use hyper::body::Incoming;
use hyper::header::{HeaderMap, HeaderName, HeaderValue};
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use testkit::tailscale::{
    ARGV_LOG, LOGIN_HEADER, PEER_PID, PROXY_FORM, Proxy, Refusal, SOURCE_HEADER, STATE_ENV, State,
    serve_not_enabled,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};

/// How long `serve --bg` waits for its proxy to write its port.
const PROXY_START: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let Some(state) = std::env::var_os(STATE_ENV).map(PathBuf::from) else {
        eprintln!("fake-tailscale: {STATE_ENV} is not set");
        return ExitCode::from(2);
    };
    let answer = if args.first().map(String::as_str) == Some(PROXY_FORM) {
        proxy(&state, &args[1..])
    } else {
        log_argv(&state, &args).and_then(|()| cli(&state, &args))
    };
    answer.unwrap_or_else(|message| {
        eprintln!("fake-tailscale: {message}");
        ExitCode::from(2)
    })
}

/// `<the state file's folder>/<name>`.
fn beside(state: &Path, name: &str) -> PathBuf {
    state.parent().unwrap_or(Path::new(".")).join(name)
}

fn log_argv(state: &Path, args: &[String]) -> Result<(), String> {
    let line = serde_json::to_string(args).map_err(|error| error.to_string())? + "\n";
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(beside(state, ARGV_LOG))
        .and_then(|mut log| log.write_all(line.as_bytes()))
        .map_err(|error| format!("{ARGV_LOG}: {error}"))
}

fn print_json(value: &serde_json::Value) -> Result<ExitCode, String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    println!("{text}");
    Ok(ExitCode::SUCCESS)
}

fn cli(state: &Path, args: &[String]) -> Result<ExitCode, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        // T1: the real first line is the version; the lines under it are invented.
        ["version"] => {
            println!("1.104.7-example\n  tailscale commit: example\n  go version: go-example");
            Ok(ExitCode::SUCCESS)
        }
        ["status", "--json"] => print_json(&read(state)?.status_json()),
        ["serve", rest @ ..] => serve(state, rest),
        _ => Err(format!("unknown command {words:?}")),
    }
}

fn read(state: &Path) -> Result<State, String> {
    State::read(state).map_err(|error| format!("the state file: {error}"))
}

fn update<T>(state: &Path, change: impl FnOnce(&mut State) -> T) -> Result<T, String> {
    State::update(state, change).map_err(|error| format!("the state file: {error}"))
}

/// `serve …`: its flags in any order, then `status`, `off` or one target.
fn serve(state: &Path, rest: &[&str]) -> Result<ExitCode, String> {
    let (mut background, mut json, mut https, mut path) = (false, false, None, None);
    let mut words = Vec::new();
    for arg in rest {
        if *arg == "--bg" {
            background = true;
        } else if *arg == "--json" {
            json = true;
        } else if let Some(port) = arg.strip_prefix("--https=") {
            https = Some(
                port.parse::<u16>()
                    .map_err(|_| format!("bad port {port}"))?,
            );
        } else if let Some(mount) = arg.strip_prefix("--set-path=") {
            path = Some(mount.to_owned());
        } else if arg.starts_with("--") {
            return Err(format!("unknown flag {arg}"));
        } else {
            words.push(*arg);
        }
    }
    match (words.as_slice(), https) {
        (["status"], None) if json => print_json(&read(state)?.serve_status_json()),
        (["off"], Some(https)) => serve_off(state, https, path.as_deref()),
        ([target], Some(https)) if background => {
            serve_on(state, https, path.as_deref().unwrap_or("/"), target)
        }
        _ => Err(format!("unknown serve command {rest:?}")),
    }
}

fn serve_on(state: &Path, https: u16, path: &str, target: &str) -> Result<ExitCode, String> {
    if !(target.starts_with("unix:") || target.starts_with("http://")) {
        return Err(format!("the fake serves no target {target}"));
    }
    let set = update(state, |current| {
        if !current.serve_allowed {
            return Err((current.node_id.clone(), current.refusal));
        }
        current
            .handlers
            .entry(https)
            .or_default()
            .insert(path.to_owned(), target.to_owned());
        Ok(current.proxies.get(&https).copied())
    })?;
    let running = match set {
        Ok(running) => running,
        Err((node_id, refusal)) => {
            let text = serve_not_enabled(&node_id);
            return Ok(match refusal {
                Refusal::Stderr => {
                    eprint!("{text}");
                    ExitCode::FAILURE
                }
                Refusal::StdoutExit0 => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Refusal::StdoutHang => {
                    print!("{text}");
                    let _ = std::io::stdout().flush();
                    std::thread::sleep(Duration::from_secs(600));
                    ExitCode::SUCCESS
                }
            });
        }
    };
    if !running.is_some_and(|proxy| testkit::tailscale::is_proxy(proxy.pid)) {
        start_proxy(state, https)?;
    }
    let host = read(state)?.host().to_owned();
    // T3: the real CLI's lines, as near as the fake needs them.
    let port = if https == 443 {
        String::new()
    } else {
        format!(":{https}")
    };
    println!(
        "Available within your tailnet:\n\nhttps://{host}{port}{path}\n|-- proxy {target}\n\nServe started and running in the background.\nTo disable the proxy, run: tailscale serve --https={https} off"
    );
    Ok(ExitCode::SUCCESS)
}

/// Starts the proxy of HTTPS port `https`, detached (its own session, no stdio shared with this
/// call, its stderr to `proxy-<port>.log`), and waits until it wrote its port.
fn start_proxy(state: &Path, https: u16) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(beside(state, &format!("proxy-{https}.log")))
        .map_err(|error| format!("the proxy's log: {error}"))?;
    let mut command = Command::new(exe);
    command
        .arg(PROXY_FORM)
        .arg(https.to_string())
        .env(STATE_ENV, state)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: the closure runs in the forked child before `exec`; `setsid` is
        // async-signal-safe, allocates nothing and touches no state shared with the parent.
        unsafe {
            command.pre_exec(|| {
                rustix::process::setsid()
                    .map(drop)
                    .map_err(std::io::Error::from)
            });
        }
    }
    let child = command
        .spawn()
        .map_err(|error| format!("the proxy did not start: {error}"))?;
    let start = Instant::now();
    while start.elapsed() < PROXY_START {
        if read(state)?.proxies.get(&https).map(|proxy| proxy.pid) == Some(child.id()) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(format!("the proxy of port {https} wrote no port"))
}

fn serve_off(state: &Path, https: u16, path: Option<&str>) -> Result<ExitCode, String> {
    let ended = update(state, |current| {
        match path {
            Some(path) => {
                if let Some(paths) = current.handlers.get_mut(&https) {
                    paths.remove(path);
                }
            }
            None => {
                current.handlers.remove(&https);
            }
        }
        if current
            .handlers
            .get(&https)
            .is_some_and(|paths| !paths.is_empty())
        {
            None
        } else {
            current.handlers.remove(&https);
            current.proxies.remove(&https)
        }
    })?;
    if let Some(proxy) = ended {
        testkit::tailscale::stop_proxy(proxy.pid);
    }
    Ok(ExitCode::SUCCESS)
}

/// The proxy role: `__proxy <https port>`.
fn proxy(state: &Path, args: &[String]) -> Result<ExitCode, String> {
    let https = match args {
        [port] => port
            .parse::<u16>()
            .map_err(|_| format!("bad port {port}"))?,
        _ => return Err(format!("{PROXY_FORM} takes one port")),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("tokio: {error}"))?
        .block_on(run_proxy(Arc::new(state.to_owned()), https))?;
    Ok(ExitCode::SUCCESS)
}

async fn run_proxy(state: Arc<PathBuf>, https: u16) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| format!("bind: {error}"))?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let pid = std::process::id();
    fs::write(beside(&state, PEER_PID), format!("{pid}\n"))
        .map_err(|error| format!("{PEER_PID}: {error}"))?;
    update(&state, |current| {
        current.proxies.insert(https, Proxy { port, pid });
    })?;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else { continue };
                tokio::spawn(connection(stream, peer, Arc::clone(&state), https));
            }
            _ = tick.tick() => {
                if !still_mine(&state, https, pid) {
                    return Ok(());
                }
            }
        }
    }
}

/// Whether the state still names this proxy for its port (a state file that is gone does not).
fn still_mine(state: &Path, https: u16, pid: u32) -> bool {
    if !state.exists() {
        return false;
    }
    // A state that cannot be read now is a writer's moment, not an end.
    State::read(state).map_or(true, |current| {
        current.proxies.get(&https).map(|proxy| proxy.pid) == Some(pid)
    })
}

async fn connection(stream: TcpStream, peer: SocketAddr, state: Arc<PathBuf>, https: u16) {
    let service = service_fn(move |request| forward(request, peer.ip(), Arc::clone(&state), https));
    let served = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
    if let Err(error) = served {
        eprintln!("fake-tailscale proxy: {error}");
    }
}

type Body = Either<Incoming, Empty<Bytes>>;

fn bad_gateway() -> Response<Body> {
    let mut response = Response::new(Either::Right(Empty::new()));
    *response.status_mut() = StatusCode::BAD_GATEWAY;
    response
}

async fn forward(
    mut request: Request<Incoming>,
    source: IpAddr,
    state: Arc<PathBuf>,
    https: u16,
) -> Result<Response<Body>, Infallible> {
    let target = State::read(&state).ok().and_then(|current| {
        current
            .handler_for(https, request.uri().path())
            .map(str::to_owned)
    });
    let (Some(target), Ok(current)) = (target, State::read(&state)) else {
        return Ok(bad_gateway());
    };
    as_tailscale_sends(request.headers_mut(), source, current.host());
    let client_side = hyper::upgrade::on(&mut request);
    let mut response = match send(&target, request).await {
        Ok(response) => response,
        Err(error) => {
            eprintln!("fake-tailscale proxy: {target}: {error}");
            return Ok(bad_gateway());
        }
    };
    if response.status() == StatusCode::SWITCHING_PROTOCOLS {
        let target_side = hyper::upgrade::on(&mut response);
        tokio::spawn(async move {
            if let (Ok(client), Ok(target)) = (client_side.await, target_side.await) {
                let (mut client, mut target) = (TokioIo::new(client), TokioIo::new(target));
                tokio::io::copy_bidirectional(&mut client, &mut target)
                    .await
                    .ok();
            }
        });
    }
    Ok(response.map(Either::Left))
}

/// The headers as Tailscale's serve sends them (D16, T3 as assumed by Ruling P6-R7): no
/// `Tailscale-*`, `X-Forwarded-*` or `X-Fake-Tailnet-*` header of the client's;
/// `X-Forwarded-For` the source (or the test's `X-Fake-Tailnet-Source`), `X-Forwarded-Host`
/// the address the browser asked for (its `Host`; assumed from serve's reverse proxy, which
/// forwards its request's host: the DNS name behind real serve, the name and this proxy's
/// port for the gateway e2e's browser) or the desktop's DNS name (`host`) when it sent none,
/// `X-Forwarded-Proto` `https`; `Tailscale-User-Login` only from `X-Fake-Tailnet-Login`.
fn as_tailscale_sends(headers: &mut HeaderMap, source: IpAddr, host: &str) {
    let asked_for = headers
        .get(hyper::header::HOST)
        .cloned()
        .or_else(|| HeaderValue::from_str(host).ok());
    let login = headers.get(LOGIN_HEADER).cloned();
    let forwarded_for = headers
        .get(SOURCE_HEADER)
        .cloned()
        .or_else(|| HeaderValue::from_str(&source.to_string()).ok());
    let dropped: Vec<HeaderName> = headers
        .keys()
        .filter(|name| {
            let name = name.as_str();
            name.starts_with("tailscale-")
                || name.starts_with("x-fake-tailnet-")
                || name.starts_with("x-forwarded-")
        })
        .cloned()
        .collect();
    for name in dropped {
        headers.remove(name);
    }
    if let Some(value) = forwarded_for {
        headers.insert("x-forwarded-for", value);
    }
    if let Some(value) = asked_for {
        headers.insert("x-forwarded-host", value);
    }
    headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
    if let Some(login) = login {
        headers.insert("tailscale-user-login", login);
    }
}

async fn send(target: &str, request: Request<Incoming>) -> Result<Response<Incoming>, String> {
    if let Some(path) = target.strip_prefix("unix:") {
        #[cfg(unix)]
        {
            let stream = tokio::net::UnixStream::connect(path)
                .await
                .map_err(|error| error.to_string())?;
            return exchange(stream, request).await;
        }
        #[cfg(not(unix))]
        return Err(format!("no Unix socket on this OS: {path}"));
    }
    let address = target
        .strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .ok_or_else(|| format!("no target {target}"))?;
    let stream = TcpStream::connect(address)
        .await
        .map_err(|error| error.to_string())?;
    exchange(stream, request).await
}

/// One request on a fresh connection to the target, its upgrade kept.
async fn exchange<S>(stream: S, request: Request<Incoming>) -> Result<Response<Incoming>, String>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, link) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|error| error.to_string())?;
    tokio::spawn(async move {
        link.with_upgrades().await.ok();
    });
    sender
        .send_request(request)
        .await
        .map_err(|error| error.to_string())
}
