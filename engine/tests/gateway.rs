//! The gateway through the `jarvis-engine` binary (Remote Part B, Task 4): the static HUD, the
//! Origin rule, and the WebSocket's contract (`docs/hud-contract.md`), with the shell on stdin
//! and stdout as ever.
//!
//! Each test spawns the real binary on a temp data folder and a temp web root, turns the
//! gateway on at a free port with `gateway.set`, and talks to it over raw HTTP or a WebSocket
//! client. Stdout is read on a thread; every frame on it is checked to be the shell's.
//!
//! The first-message (10 s) and send (30 s) timeouts are tested in the lib on tokio's paused
//! clock (`gateway::ws`'s tests), not here: paused time and real sockets do not mix.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::{SinkExt as _, StreamExt as _};
use jarvis_engine::gateway::CSP;
use jarvis_engine::protocol::PROTOCOL_VERSION;
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::tailscale::{FakeTailnet, STATE_ENV, fake_tailscale};
use tokio::net::TcpStream as AsyncTcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// The longest wait for a frame that should come. Only a hang reaches it, so it is far above a
/// fast run: 16 test threads on a 4-core hosted runner once took over 5 s for one frame.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// For the 20 MiB asset: a debug build on a slow runner needs more than 5 s for it.
const LARGE_READ_TIMEOUT: Duration = Duration::from_secs(60);
const MIB: usize = 1024 * 1024;
const INDEX: &str = "<!doctype html><title>Jarvis</title>";
const SECRET: &str = "the secret beside the web root";

type Socket = WebSocketStream<MaybeTlsStream<AsyncTcpStream>>;

/// One running engine with its stdout read on a thread, and the folders it stands on.
struct Engine {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    data: PathBuf,
    /// The data folder when the engine made it.
    own_data: Option<TempDir>,
    _home: TempDir,
    _path: TempDir,
    /// The newest snapshot read on stdout.
    snapshot: Value,
    reqs: u32,
}

impl Engine {
    /// An engine on a data folder of its own with `web` as its web root, if any.
    fn spawn(web: Option<&Path>) -> Self {
        let data = TempDir::new().unwrap();
        let mut engine = Self::spawn_on(data.path(), web);
        engine.own_data = Some(data);
        engine
    }

    /// An engine on `data` with `web` as its web root, if any.
    fn spawn_on(data: &Path, web: Option<&Path>) -> Self {
        Self::spawn_in(data, web, TempDir::new().unwrap())
    }

    /// An engine on `data` with `web` as its web root, if any, and `home` as its home.
    fn spawn_in(data: &Path, web: Option<&Path>, home: TempDir) -> Self {
        Self::spawn_full(data, web, home, None)
    }

    /// An engine with a web root, greeted, on the fake Tailscale `tailnet` (D16): its program
    /// and its proxy's pid file (`--tailscale-peer-pid`, D1), its gateway's port set (off).
    #[cfg(unix)]
    fn on_tailnet(web: &WebRoot, tailnet: &FakeTailnet, port: u16) -> Self {
        let data = TempDir::new().unwrap();
        let mut engine = Self::spawn_full(
            data.path(),
            Some(&web.path()),
            TempDir::new().unwrap(),
            Some(tailnet),
        );
        engine.own_data = Some(data);
        engine.hello();
        let set = engine.call(json!({"type": "gateway.set", "enabled": false, "port": port}));
        assert_eq!(set["ok"], true, "{set}");
        engine
    }

    fn spawn_full(
        data: &Path,
        web: Option<&Path>,
        home: TempDir,
        tailnet: Option<&FakeTailnet>,
    ) -> Self {
        let path = TempDir::new().unwrap();
        // User-flow P6 (Task 9): with no fake, a `tailscale` that is not there, so no test runs
        // this machine's own (its search list names absolute paths, which an empty PATH does
        // not hide). The flag needs `--dev`, which these tests otherwise do not use.
        let program = match tailnet {
            Some(_) => fake_tailscale().unwrap(),
            None => path.path().join("tailscale"),
        };
        // A `wsl.exe` that is not there: no test boots this machine's WSL, whose distros, read
        // late, would publish a snapshot at any moment (Windows finds the real one in System32
        // whatever PATH says).
        let mut args = vec![
            "serve".to_owned(),
            "--data-dir".to_owned(),
            data.display().to_string(),
            "--wsl-program".to_owned(),
            path.path().join("wsl.exe").display().to_string(),
            "--dev".to_owned(),
            "--tailscale-program".to_owned(),
            program.display().to_string(),
        ];
        if let Some(tailnet) = tailnet {
            args.extend([
                "--tailscale-peer-pid".to_owned(),
                tailnet.peer_pid_file().display().to_string(),
            ]);
        }
        if let Some(web) = web {
            args.extend(["--web-root".to_owned(), web.display().to_string()]);
        }
        let mut command = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"));
        if let Some(tailnet) = tailnet {
            command.env(STATE_ENV, tailnet.state_path());
        }
        let mut child = command
            .args(&args)
            .env_remove("RUST_LOG")
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("PATH", path.path())
            // No shell to ask (issue #24): the helper's own `PATH`, this one, is the one searched.
            .env("SHELL", "/bin/false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn jarvis-engine");
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            stdin: child.stdin.take(),
            child,
            lines,
            data: data.to_owned(),
            own_data: None,
            _home: home,
            _path: path,
            snapshot: Value::Null,
            reqs: 0,
        }
    }

    /// An engine with a web root, greeted.
    fn start(web: &WebRoot) -> Self {
        let mut engine = Self::spawn(Some(&web.path()));
        engine.hello();
        engine
    }

    fn send(&mut self, frame: &Value) {
        let mut line = serde_json::to_vec(frame).unwrap();
        line.push(b'\n');
        let stdin = self.stdin.as_mut().expect("stdin is open");
        stdin.write_all(&line).unwrap();
        stdin.flush().unwrap();
    }

    /// The next stdout frame, which must be one of the shell's: a snapshot, a notify, or a
    /// reply to a request of stdin.
    fn next_within(&mut self, timeout: Duration) -> Value {
        let line = self
            .lines
            .recv_timeout(timeout)
            .unwrap_or_else(|_| panic!("a frame within {timeout:?}"));
        let frame: Value = serde_json::from_str(&line).expect("a JSON frame");
        match frame["type"].as_str() {
            Some("snapshot") => self.snapshot = frame.clone(),
            Some("reply") => {
                let req = frame["req"].as_str().unwrap_or_default();
                assert!(
                    req.starts_with('h') || req.starts_with('s'),
                    "stdout carries the shell's replies only: {frame}"
                );
            }
            Some("notify") => {}
            _ => panic!("not a frame of the shell's: {frame}"),
        }
        frame
    }

    /// Frames up to the reply to `req`.
    fn reply_within(&mut self, req: &str, timeout: Duration) -> Value {
        loop {
            let frame = self.next_within(timeout);
            if frame["type"] == "reply" && frame["req"] == req {
                return frame;
            }
        }
    }

    /// Sends `frame` under a new `s<n>` id and reads up to its reply.
    fn call(&mut self, frame: Value) -> Value {
        self.call_within(frame, READ_TIMEOUT)
    }

    fn call_within(&mut self, mut frame: Value, timeout: Duration) -> Value {
        self.reqs += 1;
        let req = format!("s{}", self.reqs);
        frame["req"] = json!(req);
        self.send(&frame);
        self.reply_within(&req, timeout)
    }

    fn hello(&mut self) {
        self.send(&json!({"type": "hello", "req": "h", "protocol": PROTOCOL_VERSION}));
        let reply = self.reply_within("h", READ_TIMEOUT);
        assert_eq!(reply["ok"], true, "{reply}");
    }

    /// Reads stdout until a snapshot passes `check`.
    fn snapshot_where(&mut self, check: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + READ_TIMEOUT;
        while !check(&self.snapshot) {
            assert!(
                Instant::now() < deadline,
                "gateway: {} hosts: {}",
                self.snapshot["gateway"],
                self.snapshot["hosts"]
            );
            self.next_within(READ_TIMEOUT);
        }
        self.snapshot.clone()
    }

    /// Turns the gateway on at `port` and waits until it listens.
    fn listen(&mut self, port: u16) {
        let reply = self.call(json!({"type": "gateway.set", "enabled": true, "port": port}));
        assert_eq!(reply["ok"], true, "{reply}");
        self.snapshot_where(|snapshot| {
            snapshot["gateway"]["listening"] == true && snapshot["gateway"]["port"] == port
        });
    }

    /// `gateway.pair`'s code.
    fn code(&mut self) -> String {
        let reply = self.call(json!({"type": "gateway.pair"}));
        assert_eq!(reply["ok"], true, "{reply}");
        reply["result"]["code"].as_str().unwrap().to_owned()
    }

    /// Presses PAIR (or DENY) on ask `ask`, at the desktop.
    fn answer(&mut self, ask: &Value, pair: bool) -> Value {
        self.call(json!({"type": "gateway.answer", "ask": ask, "pair": pair}))
    }

    fn store(&self) -> Value {
        let text = std::fs::read_to_string(self.data.join("store.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// Whether stdout is quiet for `wait`: nothing the gateway did reached the shell.
    fn quiet_for(&mut self, wait: Duration) -> Vec<Value> {
        let deadline = Instant::now() + wait;
        let mut frames = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.lines.recv_timeout(left) {
                Ok(line) => frames.push(serde_json::from_str(&line).unwrap()),
                Err(_) => break,
            }
        }
        frames
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A web root like `ui/dist`, with a secret beside it and a symlink out of it.
struct WebRoot {
    dir: TempDir,
}

impl WebRoot {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let web = dir.path().join("web");
        std::fs::create_dir_all(web.join("assets")).unwrap();
        std::fs::write(web.join("index.html"), INDEX).unwrap();
        std::fs::write(web.join("assets/index-Ab12.js"), "console.log(1)").unwrap();
        std::fs::write(web.join("clips.json"), "{}").unwrap();
        std::fs::write(dir.path().join("secret.txt"), SECRET).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), web.join("link-out.txt"))
            .unwrap();
        Self { dir }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("web")
    }
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// An HTTP answer read whole: its status, headers (names in lower case) and body.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Sends `head` (a request line and headers, no blank line) and reads the answer to the end.
fn http(port: u16, head: &str) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(READ_TIMEOUT)).unwrap();
    write!(stream, "{head}\r\nConnection: close\r\n\r\n").unwrap();
    let mut bytes = Vec::new();
    // An upgrade's answer keeps the connection open: read what came until it goes quiet.
    let _ = stream.read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("an HTTP answer: {text:?}"));
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    Answer {
        status,
        headers,
        body: body.to_owned(),
    }
}

fn get(port: u16, path: &str) -> Answer {
    http(
        port,
        &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}"),
    )
}

/// The status of a WebSocket upgrade of `/ws` with `headers`, each a `Name: value` line.
fn upgrade_status(port: u16, headers: &[String]) -> u16 {
    let mut head = "GET /ws HTTP/1.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==".to_owned();
    for header in headers {
        head.push_str("\r\n");
        head.push_str(header);
    }
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(READ_TIMEOUT)).unwrap();
    write!(stream, "{head}\r\n\r\n").unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line.split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("a status line: {line:?}"))
}

/// A WebSocket to the gateway as the browser on this machine opens one.
async fn connect(port: u16) -> Result<Socket, tungstenite::Error> {
    connect_with(port, &[]).await
}

/// [`connect`], with more headers.
async fn connect_with(
    port: u16,
    headers: &[(&'static str, &str)],
) -> Result<Socket, tungstenite::Error> {
    let origin = format!("http://127.0.0.1:{port}");
    let mut all = vec![("origin", origin.as_str())];
    all.extend_from_slice(headers);
    connect_to(&format!("ws://127.0.0.1:{port}/ws"), &all).await
}

/// A WebSocket to `url` with `headers`.
async fn connect_to(
    url: &str,
    headers: &[(&'static str, &str)],
) -> Result<Socket, tungstenite::Error> {
    let mut request = url.into_client_request().unwrap();
    for (name, value) in headers {
        request
            .headers_mut()
            .append(*name, HeaderValue::from_str(value).unwrap());
    }
    tokio_tungstenite::connect_async(request)
        .await
        .map(|(socket, _)| socket)
}

/// A phone's browser: "Chrome on Android" (D6).
const PHONE: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";
/// A laptop's browser: "Firefox on Linux".
const LAPTOP: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0";
/// An iPhone's browser: "Safari on iPhone".
const IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

/// Sends `code` from a browser of `user_agent` on the loopback port: the socket, and what came
/// back first (`asked`, or the close).
async fn ask_with(port: u16, code: &str, user_agent: &str) -> (Socket, Received) {
    let mut socket = connect_with(port, &[("user-agent", user_agent)])
        .await
        .unwrap();
    send(
        &mut socket,
        &json!({"pair": code, "protocol": PROTOCOL_VERSION}),
    )
    .await;
    let first = receive(&mut socket).await;
    (socket, first)
}

async fn send(socket: &mut Socket, frame: &Value) {
    socket.send(Message::text(frame.to_string())).await.unwrap();
}

/// What the gateway sent next: a JSON frame, or its close code and reason.
#[derive(Debug, PartialEq)]
enum Received {
    Frame(Value),
    Closed(u16, String),
}

async fn receive(socket: &mut Socket) -> Received {
    receive_within(socket, READ_TIMEOUT).await
}

async fn receive_within(socket: &mut Socket, wait: Duration) -> Received {
    loop {
        let message = tokio::time::timeout(wait, socket.next())
            .await
            .unwrap_or_else(|_| panic!("a frame within {wait:?}"));
        match message {
            Some(Ok(Message::Text(text))) => {
                return Received::Frame(serde_json::from_str(&text).unwrap());
            }
            Some(Ok(Message::Close(frame))) => {
                return frame.map_or(Received::Closed(1005, String::new()), |frame| {
                    Received::Closed(frame.code.into(), frame.reason.to_string())
                });
            }
            Some(Ok(_)) => {}
            Some(Err(error)) => return Received::Closed(1006, error.to_string()),
            None => return Received::Closed(1006, "ended".to_owned()),
        }
    }
}

async fn frame(socket: &mut Socket) -> Value {
    match receive(socket).await {
        Received::Frame(frame) => frame,
        closed @ Received::Closed(..) => panic!("a frame, not {closed:?}"),
    }
}

/// Frames up to the reply to `req`, the snapshots before it kept.
async fn reply_to(socket: &mut Socket, req: &str) -> (Vec<Value>, Value) {
    let mut snapshots = Vec::new();
    loop {
        let frame = frame(socket).await;
        match frame["type"].as_str() {
            Some("snapshot") => snapshots.push(frame),
            Some("reply") if frame["req"] == req => return (snapshots, frame),
            _ => {}
        }
    }
}

/// Pairs a device of `user_agent` through the socket: its code makes an ask, and PAIR at the
/// desktop lets it in; returns the open socket and its token.
async fn pair(engine: &mut Engine, port: u16, user_agent: &str) -> (Socket, String) {
    let code = engine.code();
    let (mut socket, asked) = ask_with(port, &code, user_agent).await;
    let Received::Frame(asked) = asked else {
        panic!("asked, not {asked:?}")
    };
    assert_eq!(asked["type"], "asked", "{asked}");
    let pressed = engine.answer(&asked["ask"], true);
    assert_eq!(pressed["ok"], true, "{pressed}");
    let paired = frame(&mut socket).await;
    assert_eq!(paired["type"], "paired", "{paired}");
    let token = paired["token"].as_str().unwrap().to_owned();
    let snapshot = frame(&mut socket).await;
    assert_eq!(snapshot["type"], "snapshot", "{snapshot}");
    (socket, token)
}

/// A socket of the device with `token`, past its first snapshot.
async fn signed_in(port: u16, token: &str) -> Socket {
    let mut socket = connect(port).await.unwrap();
    send(
        &mut socket,
        &json!({"token": token, "protocol": PROTOCOL_VERSION}),
    )
    .await;
    let snapshot = frame(&mut socket).await;
    assert_eq!(snapshot["type"], "snapshot", "{snapshot}");
    socket
}

fn request_add(req: &str, id: &str) -> Value {
    json!({"type": "inbox.add", "req": req, "id": id, "doc": {
        "kind": "request", "type": "text", "repo": "acme/demo", "text": "Add a CSV export",
        "attachments": [], "at": "2026-10-30T10:00:00.000Z", "doneAt": null, "note": null}})
}

// --- Static files ---

#[test]
fn static_files_carry_the_csp_and_their_cache_headers() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);

    for path in ["/", "/index.html"] {
        let page = get(port, path);
        assert_eq!(page.status, 200, "{path}");
        assert_eq!(page.body, INDEX);
        assert_eq!(
            page.header("content-type"),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(page.header("cache-control"), Some("no-cache"), "{path}");
        assert_eq!(page.header("content-security-policy"), Some(CSP));
        assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    }
    let script = get(port, "/assets/index-Ab12.js");
    assert_eq!(script.status, 200);
    assert_eq!(
        script.header("cache-control"),
        Some("max-age=31536000, immutable")
    );
    assert_eq!(
        script.header("content-type"),
        Some("text/javascript; charset=utf-8")
    );
    for missing in ["/nothing.js", "/assets", "/assets/"] {
        let answer = get(port, missing);
        assert_eq!(answer.status, 404, "no listing, no such file: {missing}");
        assert_eq!(answer.header("content-security-policy"), Some(CSP));
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
    }
    let refused = [
        // A plain GET of the socket's path: axum's own refusal of the upgrade.
        get(port, "/ws"),
        // An upgrade the Origin rule refuses.
        http(
            port,
            &format!(
                "GET /ws HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=="
            ),
        ),
    ];
    for answer in refused {
        assert!(answer.status >= 400, "{}", answer.status);
        assert_eq!(answer.header("content-security-policy"), Some(CSP));
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
    }
}

#[test]
fn a_path_out_of_the_root_is_not_found() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);

    for path in [
        "/../secret.txt",
        "/assets/../../secret.txt",
        "/./../secret.txt",
        "/link-out.txt",
        "/%2e%2e/secret.txt",
    ] {
        let answer = get(port, path);
        assert_eq!(answer.status, 404, "{path}");
        assert!(!answer.body.contains(SECRET), "{path}");
    }
}

/// The routing log (spec §8.10) is desktop-only data: the gateway serves nothing from the data
/// folder, and no snapshot, the shell's or a device's, carries a line of it.
#[tokio::test]
async fn the_gateway_serves_nothing_from_the_data_folder() {
    const LINE: &str = r#"{"at":"2026-11-13T09:00:00.000Z","kind":"windowLowered","item":"routing-log-marker-7","from":"c4/high","to":"c3/high"}"#;
    const MARKER: &str = "routing-log-marker";
    let web = WebRoot::new();
    let data = TempDir::new().unwrap();
    std::fs::write(data.path().join("routing.jsonl"), format!("{LINE}\n")).unwrap();
    let mut engine = Engine::spawn_on(data.path(), Some(&web.path()));
    engine.hello();
    let port = free_port();
    engine.listen(port);

    let folder = data.path().file_name().unwrap().to_str().unwrap();
    for path in [
        "/routing.jsonl".to_owned(),
        "/store.json".to_owned(),
        "/../routing.jsonl".to_owned(),
        "/%2e%2e/routing.jsonl".to_owned(),
        format!("/../../{folder}/routing.jsonl"),
    ] {
        let answer = get(port, &path);
        assert_eq!(answer.status, 404, "{path}");
        assert!(!answer.body.contains(MARKER), "{path}");
    }
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    let add = engine.call(request_add("x", "1793353560000-doc-ab12"));
    assert_eq!(add["ok"], true, "{add}");
    let rev = add["rev"].as_u64().unwrap();
    loop {
        let snapshot = frame(&mut socket).await;
        assert!(!snapshot.to_string().contains(MARKER), "{snapshot}");
        if snapshot["rev"].as_u64() >= Some(rev) {
            break;
        }
    }
    assert!(!engine.snapshot.to_string().contains(MARKER));
    // The engine kept the log as it found it: it never reads or rewrites it.
    assert_eq!(
        std::fs::read_to_string(data.path().join("routing.jsonl")).unwrap(),
        format!("{LINE}\n")
    );
}

// --- The Origin rule, at the upgrade ---

#[test]
fn the_origin_rule_refuses_what_a_browser_on_another_site_or_name_sends() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let host = format!("Host: 127.0.0.1:{port}");

    let refused = [
        ("no Origin", vec![host.clone()]),
        (
            "a foreign Origin",
            vec![host.clone(), "Origin: https://evil.example".to_owned()],
        ),
        ("Origin null", vec![host.clone(), "Origin: null".to_owned()]),
        (
            "a rebinding Host",
            vec![
                format!("Host: evil.example:{port}"),
                format!("Origin: http://evil.example:{port}"),
            ],
        ),
        (
            "a loopback Host on another port",
            vec![
                format!("Host: 127.0.0.1:{}", port.wrapping_add(1)),
                format!("Origin: http://127.0.0.1:{}", port.wrapping_add(1)),
            ],
        ),
        (
            "two Origins",
            vec![
                host.clone(),
                format!("Origin: http://127.0.0.1:{port}"),
                "Origin: https://evil.example".to_owned(),
            ],
        ),
        (
            "a forwarded host the Origin is not",
            vec![
                host.clone(),
                "X-Forwarded-Host: pc.example.ts.net".to_owned(),
                format!("Origin: http://127.0.0.1:{port}"),
            ],
        ),
    ];
    for (case, headers) in refused {
        assert_eq!(upgrade_status(port, &headers), 403, "{case}");
    }

    let accepted = [
        (
            "this machine's browser",
            vec![host.clone(), format!("Origin: http://127.0.0.1:{port}")],
        ),
        (
            "localhost, in any case",
            vec![
                format!("Host: LOCALHOST:{port}"),
                format!("Origin: http://localhost:{port}"),
            ],
        ),
        (
            "behind tailscale serve",
            vec![
                host.clone(),
                "X-Forwarded-Host: pc.example.ts.net".to_owned(),
                "Origin: https://pc.example.ts.net".to_owned(),
            ],
        ),
        (
            "behind it, the default port written",
            vec![
                host,
                "X-Forwarded-Host: pc.example.ts.net".to_owned(),
                "Origin: https://pc.example.ts.net:443".to_owned(),
            ],
        ),
    ];
    for (case, headers) in accepted {
        assert_eq!(upgrade_status(port, &headers), 101, "{case}");
    }
}

// --- The first message ---

#[tokio::test]
async fn a_bad_token_closes_4401() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let mut socket = connect(port).await.unwrap();

    send(
        &mut socket,
        &json!({"token": "0".repeat(64), "protocol": PROTOCOL_VERSION}),
    )
    .await;

    assert!(matches!(
        receive(&mut socket).await,
        Received::Closed(4401, _)
    ));
}

/// Review Focus 1: an old tab is told to reload, and the engine keeps serving the shell. The
/// tab speaks the protocol just before the engine's (Task 4a: a protocol 4 tab beside a 5
/// engine).
#[tokio::test]
async fn the_previous_protocol_closes_4400_and_the_engine_answers_stdin_afterwards() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (_paired, token) = pair(&mut engine, port, PHONE).await;
    let mut socket = connect(port).await.unwrap();

    send(
        &mut socket,
        &json!({"token": token, "protocol": PROTOCOL_VERSION - 1}),
    )
    .await;

    assert!(matches!(
        receive(&mut socket).await,
        Received::Closed(4400, _)
    ));
    let reply = engine.call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
}

#[tokio::test]
async fn a_pairing_over_the_socket_returns_a_token_that_then_connects() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);

    let (paired, token) = pair(&mut engine, port, PHONE).await;
    drop(paired);

    assert_eq!(token.len(), 64);
    let mut again = signed_in(port, &token).await;
    let (_, reply) = {
        send(
            &mut again,
            &json!({"type": "inbox.withdraw", "req": "r1", "id": "1793353560000-doc-ab12"}),
        )
        .await;
        reply_to(&mut again, "r1").await
    };
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    let devices = engine.snapshot_where(|snapshot| snapshot["gateway"]["devices"][0].is_object());
    assert_eq!(
        devices["gateway"]["devices"][0]["name"],
        "Chrome on Android"
    );
}

#[tokio::test]
async fn five_wrong_codes_then_the_right_one_is_refused() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let code = engine.code();

    for _ in 0..5 {
        let mut socket = connect(port).await.unwrap();
        send(
            &mut socket,
            &json!({"pair": "--------", "protocol": PROTOCOL_VERSION}),
        )
        .await;
        assert_eq!(
            receive(&mut socket).await,
            Received::Closed(4403, "wrong".to_owned())
        );
    }
    let mut socket = connect(port).await.unwrap();
    send(
        &mut socket,
        &json!({"pair": code, "protocol": PROTOCOL_VERSION}),
    )
    .await;

    assert_eq!(
        receive(&mut socket).await,
        Received::Closed(4403, "too many tries".to_owned())
    );
}

// --- Snapshots and replies ---

#[tokio::test]
async fn a_socket_gets_the_snapshot_on_connect_and_on_change() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;

    let add = engine.call(request_add("x", "1793353560000-doc-ab12"));
    assert_eq!(add["ok"], true, "{add}");

    let rev = add["rev"].as_u64().unwrap();
    loop {
        let snapshot = frame(&mut socket).await;
        if snapshot["rev"].as_u64() >= Some(rev) {
            assert_eq!(snapshot["inbox"][0]["id"], "1793353560000-doc-ab12");
            break;
        }
    }
}

/// Review Focus 2: two clients' identical ids each get their own reply, and stdout none.
#[tokio::test]
async fn two_clients_identical_withdraw_each_get_their_own_reply() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut phone, _) = pair(&mut engine, port, PHONE).await;
    let (mut laptop, _) = pair(&mut engine, port, LAPTOP).await;
    let add = engine.call(request_add("x", "1793353560000-doc-ab12"));
    assert_eq!(add["ok"], true, "{add}");
    let withdraw = json!({"type": "inbox.withdraw", "req": "withdraw-1793353560000-doc-ab12", "id": "1793353560000-doc-ab12"});

    send(&mut phone, &withdraw).await;
    send(&mut laptop, &withdraw).await;

    let (_, first) = reply_to(&mut phone, "withdraw-1793353560000-doc-ab12").await;
    let (_, second) = reply_to(&mut laptop, "withdraw-1793353560000-doc-ab12").await;
    let mut outcomes = [first["ok"].clone(), second["ok"].clone()];
    outcomes.sort_by_key(Value::to_string);
    assert_eq!(outcomes, [json!(false), json!(true)], "{first} {second}");
    // `next_within` refuses any reply on stdout that is not the shell's.
    engine.quiet_for(Duration::from_millis(300));
}

#[tokio::test]
async fn a_reply_follows_its_snapshot_on_each_connection() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;

    send(&mut socket, &request_add("add-1", "1793353560000-doc-ab12")).await;

    let (snapshots, reply) = reply_to(&mut socket, "add-1").await;
    assert_eq!(reply["ok"], true, "{reply}");
    let newest = snapshots.last().expect("a snapshot before the reply");
    assert!(newest["rev"].as_u64() >= reply["rev"].as_u64(), "{reply}");
}

/// D15, P5-R16: the desktop's ssh config aliases go to the desktop only: the shell's snapshot
/// carries them, a paired device's snapshot of the same engine leaves them out.
#[tokio::test]
async fn a_remote_device_gets_no_ssh_aliases() {
    let web = WebRoot::new();
    let home = TempDir::new().unwrap();
    std::fs::create_dir_all(home.path().join(".ssh")).unwrap();
    std::fs::write(home.path().join(".ssh/config"), "Host acme-box\n").unwrap();
    let data = TempDir::new().unwrap();
    let mut engine = Engine::spawn_in(data.path(), Some(&web.path()), home);
    engine.hello();
    assert_eq!(engine.snapshot["sshAliases"], json!(["acme-box"]));
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    let add = engine.call(request_add("x", "1793353560000-doc-ab12"));
    let rev = add["rev"].as_u64().unwrap();
    loop {
        let snapshot = frame(&mut socket).await;
        assert_eq!(snapshot["type"], "snapshot", "{snapshot}");
        assert_eq!(snapshot.get("sshAliases"), None, "{snapshot}");
        if snapshot["rev"].as_u64() >= Some(rev) {
            break;
        }
    }
    assert_eq!(engine.snapshot["sshAliases"], json!(["acme-box"]));
}

#[tokio::test]
async fn a_remote_hosts_set_is_refused_at_rev_0() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;

    send(
        &mut socket,
        &json!({"type": "hosts.set", "req": "hosts-1", "hosts": []}),
    )
    .await;

    let (_, reply) = reply_to(&mut socket, "hosts-1").await;
    assert_eq!(
        (&reply["ok"], &reply["rev"], &reply["error"]["code"]),
        (&json!(false), &json!(0), &json!("invalid")),
        "{reply}"
    );
}

/// A frame that is not a request is refused under its `req` when it names one, and the socket
/// goes on.
#[tokio::test]
async fn a_frame_that_is_not_a_request_is_refused_at_rev_0() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;

    send(&mut socket, &json!({"type": "nope", "req": "odd-1"})).await;
    let (_, odd) = reply_to(&mut socket, "odd-1").await;
    socket.send(Message::text("not json")).await.unwrap();
    let garbled = loop {
        let frame = frame(&mut socket).await;
        if frame["type"] == "reply" {
            break frame;
        }
    };

    for refused in [&odd, &garbled] {
        assert_eq!(
            (&refused["ok"], &refused["rev"], &refused["error"]["code"]),
            (&json!(false), &json!(0), &json!("protocol")),
            "{refused}"
        );
    }
    assert_eq!(garbled["req"], Value::Null);
}

fn approval(req: &str, id: &str, via: Option<&str>) -> Value {
    let mut doc: Value =
        serde_json::from_str(include_str!("../../fixtures/samples/inbox-approval.json")).unwrap();
    if let Some(via) = via {
        doc["via"] = json!(via);
    }
    json!({"type": "inbox.add", "req": req, "id": id, "doc": doc})
}

#[tokio::test]
async fn an_approval_is_stamped_with_the_device_and_a_clients_own_via_is_refused() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;

    send(
        &mut socket,
        &approval("forged", "1793353560000-doc-ab11", Some("Desk")),
    )
    .await;
    let (_, forged) = reply_to(&mut socket, "forged").await;
    send(
        &mut socket,
        &approval("allow", "1793353560000-doc-ab12", None),
    )
    .await;
    let (_, allowed) = reply_to(&mut socket, "allow").await;

    assert_eq!((&forged["ok"], &forged["rev"]), (&json!(false), &json!(0)));
    assert_eq!(allowed["ok"], true, "{allowed}");
    let store = engine.store();
    assert_eq!(
        store["inbox"]["1793353560000-doc-ab12"]["via"],
        "Chrome on Android"
    );
    assert!(store["inbox"]["1793353560000-doc-ab11"].is_null());
}

/// Whether every host has settled: connected with its logins read and its clones scanned (a
/// supervisor reports `ok` after the scan), or down.
fn hosts_settled(snapshot: &Value) -> bool {
    snapshot["hosts"].as_array().is_some_and(|hosts| {
        hosts
            .iter()
            .all(|host| match host["state"]["type"].as_str() {
                Some("ok") => !host["auth"].is_null(),
                Some("unreachable" | "out-of-date") => true,
                _ => false,
            })
    })
}

/// An `inbox.add` of a `repoSettings` doc of acme/demo with `values` set.
fn repo_settings(req: &str, id: &str, values: &Value) -> Value {
    let mut doc = json!({"kind": "repoSettings", "repo": "acme/demo",
        "at": "2026-11-12T10:00:00.000Z"});
    for (key, value) in values.as_object().unwrap() {
        doc[key] = value.clone();
    }
    json!({"type": "inbox.add", "req": req, "id": id, "doc": doc})
}

const RAISED: &str =
    "a remote tab may lower the floor, the ceiling and the rater's model, not raise them";

/// An `inbox.add` of a `flows` doc of acme/demo whose shared step 2 rates on `class` (at
/// `high`) with `access` and the trust tick `trusted`.
fn rater_flows(req: &str, id: &str, class: &str, access: &str, trusted: bool) -> Value {
    json!({"type": "inbox.add", "req": req, "id": id,
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": {"shared": {"options":
            {"kind": "rate", "model": {"class": class, "effort": "high"},
                "access": access, "trusted": trusted}}},
            "at": "2026-11-12T10:00:00.000Z", "doneAt": null, "note": null}})
}

/// Review Focus 6, call 30, kept in user-flow P4 (the rater is step 2's, D2): a paired tab
/// lowers the rater's class and keeps the desktop's access; a doc that raises the class, the
/// access or the trust tick is refused and never stored (D17).
#[tokio::test]
async fn a_paired_tab_lowers_rater_class_and_cannot_set_access() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let set = engine.call(rater_flows(
        "desk",
        "1793353500000-flows-a",
        "c3",
        "github",
        false,
    ));
    assert_eq!(set["ok"], true, "{set}");
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    // The device shows connected and the hosts have settled before the docs, so no live
    // fact's snapshot comes between (a loaded Windows machine scans the local host late).
    let shown = engine.snapshot_where(|snapshot| {
        snapshot["gateway"]["devices"][0]["connected"] == true && hosts_settled(snapshot)
    });

    let mut refusals = Vec::new();
    for (req, id, class, access, trusted) in [
        ("access", "1793353560000-flows-b", "c1", "full", false),
        ("trust", "1793353560000-flows-c", "c1", "github", true),
        ("raise", "1793353560000-flows-d", "c4", "github", false),
    ] {
        send(&mut socket, &rater_flows(req, id, class, access, trusted)).await;
        let (_, refused) = reply_to(&mut socket, req).await;
        refusals.push(refused);
    }
    // No refusal commits: no snapshot follows, and each `rev` is the one the desktop's doc
    // and the pairing left.
    let quiet = tokio::time::timeout(Duration::from_millis(300), frame(&mut socket)).await;
    assert!(quiet.is_err(), "no frame after the refusals: {quiet:?}");
    send(
        &mut socket,
        &rater_flows("lower", "1793353560000-flows-e", "c1", "github", false),
    )
    .await;
    let (_, lower) = reply_to(&mut socket, "lower").await;

    for refused in &refusals {
        assert_eq!(
            (
                &refused["ok"],
                &refused["rev"],
                &refused["error"]["code"],
                &refused["error"]["message"]
            ),
            (
                &json!(false),
                &shown["rev"],
                &json!("invalid"),
                &json!("changing the commands Jarvis runs is done at the desktop")
            ),
            "{refused}"
        );
    }
    assert_eq!(lower["ok"], true, "{lower}");
    let store = engine.store();
    let stored = &store["inbox"]["1793353560000-flows-e"]["layer"]["shared"]["options"];
    assert_eq!(
        (
            &stored["model"]["class"],
            &stored["access"],
            &stored["trusted"]
        ),
        (&json!("c1"), &json!("github"), &json!(false)),
        "{stored}"
    );
    for id in [
        "1793353560000-flows-b",
        "1793353560000-flows-c",
        "1793353560000-flows-d",
    ] {
        assert!(store["inbox"][id].is_null(), "{id} never stored");
    }
}

/// Call 30 and A4: a paired tab cannot raise the ceiling the desktop lowered, nor put it back
/// to the default by leaving it out of a doc of its own.
#[tokio::test]
async fn a_paired_tab_cannot_raise_the_ceiling() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let set = engine.call(repo_settings(
        "desk",
        "1793353500000-repo-settings-a",
        &json!({"workerFloor": "c2/medium", "workerCeiling": "c2/high"}),
    ));
    assert_eq!(set["ok"], true, "{set}");
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    // The device shows connected and the hosts have settled before the raise, so no live
    // fact's snapshot comes between (a loaded Windows machine scans the local host late).
    let shown = engine.snapshot_where(|snapshot| {
        snapshot["gateway"]["devices"][0]["connected"] == true && hosts_settled(snapshot)
    });

    send(
        &mut socket,
        &repo_settings(
            "raise",
            "1793353560000-repo-settings-b",
            &json!({"workerCeiling": "c3/high"}),
        ),
    )
    .await;
    let (_, raise) = reply_to(&mut socket, "raise").await;
    // The refusal commits nothing: no snapshot follows it.
    let quiet = tokio::time::timeout(Duration::from_millis(300), frame(&mut socket)).await;
    assert!(quiet.is_err(), "no frame after the refusal: {quiet:?}");
    send(
        &mut socket,
        &repo_settings(
            "floor",
            "1793353560000-repo-settings-c",
            &json!({"workerFloor": "c1/medium"}),
        ),
    )
    .await;
    let (_, floor) = reply_to(&mut socket, "floor").await;

    // Its `rev` is the one the desktop's doc and the pairing left.
    assert_eq!(raise["rev"], shown["rev"], "{raise}");

    assert_eq!(
        (
            &raise["ok"],
            &raise["error"]["code"],
            &raise["error"]["message"]
        ),
        (&json!(false), &json!("invalid"), &json!(RAISED)),
        "{raise}"
    );
    assert_eq!(floor["ok"], true, "{floor}");
    let store = engine.store();
    assert!(store["inbox"]["1793353560000-repo-settings-b"].is_null());
    let stored = &store["inbox"]["1793353560000-repo-settings-c"];
    assert_eq!(
        (&stored["workerFloor"], &stored["workerCeiling"]),
        (&json!("c1/medium"), &json!("c2/high")),
        "the desktop's ceiling kept: {stored}"
    );
}

// --- Closing ---

/// Review Focus 4: a revoked device's open socket closes at once, and its token no longer
/// connects.
#[tokio::test]
async fn a_revoke_closes_the_devices_socket_at_once() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, token) = pair(&mut engine, port, PHONE).await;
    let device =
        engine.snapshot_where(|snapshot| snapshot["gateway"]["devices"][0].is_object())["gateway"]
            ["devices"][0]["id"]
            .clone();

    let reply = engine.call(json!({"type": "gateway.revoke", "device": device}));
    assert_eq!(reply["ok"], true, "{reply}");

    loop {
        match receive(&mut socket).await {
            Received::Frame(_) => {}
            closed @ Received::Closed(..) => {
                assert!(matches!(closed, Received::Closed(4401, _)), "{closed:?}");
                break;
            }
        }
    }
    let mut again = connect(port).await.unwrap();
    send(
        &mut again,
        &json!({"token": token, "protocol": PROTOCOL_VERSION}),
    )
    .await;
    assert!(matches!(
        receive(&mut again).await,
        Received::Closed(4401, _)
    ));
}

/// The device's entry in the newest snapshot: whether it reads `connected`.
fn connected(snapshot: &Value) -> &Value {
    &snapshot["gateway"]["devices"][0]["connected"]
}

/// Closes `socket` as a browser tab does, and waits for the gateway's end of it.
async fn close(mut socket: Socket) {
    socket.close(None).await.unwrap();
    while let Ok(Some(_)) = tokio::time::timeout(READ_TIMEOUT, socket.next()).await {}
}

/// Spec S6: a device reads `connected` from its first socket's open to its last one's close;
/// two tabs are one device, so closing one of them leaves it connected.
#[tokio::test]
async fn a_device_is_connected_while_any_of_its_sockets_is_open() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (first, token) = pair(&mut engine, port, PHONE).await;
    engine.snapshot_where(|snapshot| connected(snapshot) == true);
    let second = signed_in(port, &token).await;

    close(first).await;

    let frames = engine.quiet_for(Duration::from_millis(500));
    for frame in frames.iter().filter(|frame| frame["type"] == "snapshot") {
        assert_eq!(connected(frame), true, "one tab is still open: {frame}");
    }
    close(second).await;
    engine.snapshot_where(|snapshot| connected(snapshot) == false);
}

/// Turning the gateway off ends what its sockets showed; on again, a new socket shows it again.
#[tokio::test]
async fn turning_the_gateway_off_ends_a_devices_connected() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (_socket, token) = pair(&mut engine, port, PHONE).await;
    engine.snapshot_where(|snapshot| connected(snapshot) == true);

    let reply = engine.call(json!({"type": "gateway.set", "enabled": false, "port": port}));
    assert_eq!(reply["ok"], true, "{reply}");

    assert_eq!(connected(&engine.snapshot), false, "{}", engine.snapshot);
    engine.listen(port);
    let _again = signed_in(port, &token).await;
    engine.snapshot_where(|snapshot| connected(snapshot) == true);
}

#[tokio::test]
async fn turning_the_gateway_off_closes_every_socket_at_once() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut paired, _) = pair(&mut engine, port, PHONE).await;
    let mut waiting = connect(port).await.unwrap();

    let reply = engine.call(json!({"type": "gateway.set", "enabled": false, "port": port}));
    assert_eq!(reply["ok"], true, "{reply}");

    for socket in [&mut paired, &mut waiting] {
        loop {
            match receive(socket).await {
                Received::Frame(_) => {}
                Received::Closed(code, _) => {
                    assert_ne!(code, 4401, "off is no revoke");
                    break;
                }
            }
        }
    }
    let deadline = Instant::now() + READ_TIMEOUT;
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(Instant::now() < deadline, "the port is still open");
        thread::sleep(Duration::from_millis(20));
    }
}

// --- Limits ---

#[tokio::test]
async fn a_20_mib_asset_in_one_frame_is_stored() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    let bytes: Vec<u8> = (0..=250_u8).cycle().take(20 * MIB).collect();

    send(
        &mut socket,
        &json!({"type": "asset.put", "req": "put-1",
            "asset": {"id": "big", "name": "big.bin", "contentType": "application/octet-stream"},
            "base64": STANDARD.encode(&bytes)}),
    )
    .await;

    let reply = loop {
        match receive_within(&mut socket, LARGE_READ_TIMEOUT).await {
            Received::Frame(frame) if frame["req"] == "put-1" => break frame,
            Received::Frame(_) => {}
            closed @ Received::Closed(..) => panic!("{closed:?}"),
        }
    };
    assert_eq!(reply["result"]["sizeBytes"], 20 * MIB, "{}", reply["error"]);
}

#[tokio::test]
async fn the_fifth_unauthenticated_socket_gets_503() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);

    let mut waiting = Vec::new();
    for _ in 0..4 {
        waiting.push(connect(port).await.unwrap());
    }
    let fifth = connect(port).await;

    match fifth {
        Err(tungstenite::Error::Http(response)) => assert_eq!(response.status(), 503),
        other => panic!("a 503, not {:?}", other.map(|_| "a socket")),
    }
    drop(waiting.pop());
    let deadline = Instant::now() + READ_TIMEOUT;
    while connect(port).await.is_err() {
        assert!(
            Instant::now() < deadline,
            "a slot is free again once one closes"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A phone that stops reading never holds up the shell (spec §2's anti-goal, Ruling RB-5):
/// replies routed to it fill its queue, the router closes it without waiting, and stdin is
/// answered through 100 commits meanwhile.
#[tokio::test]
async fn a_client_that_stops_reading_leaves_stdin_answered_through_100_commits() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut stalled, _) = pair(&mut engine, port, PHONE).await;
    let bytes: Vec<u8> = (0..=250_u8).cycle().take(2 * MIB).collect();
    let put = engine.call_within(
        json!({"type": "asset.put", "asset": {"id": "big", "name": "big.bin",
            "contentType": "application/octet-stream"}, "base64": STANDARD.encode(&bytes)}),
        LARGE_READ_TIMEOUT,
    );
    assert_eq!(put["ok"], true, "{put}");
    // Its reply carries the 2 MiB: 24 of them are far more than the socket's buffers hold, so
    // its sends stall and its replies queue past 8.
    send(
        &mut stalled,
        &json!({"type": "asset.get", "req": "get-0", "id": "big"}),
    )
    .await;
    let (_, got) = reply_to(&mut stalled, "get-0").await;
    assert_eq!(
        got["result"]["base64"].as_str().map(str::len),
        Some(STANDARD.encode(&bytes).len())
    );

    for k in 1..=24 {
        send(
            &mut stalled,
            &json!({"type": "asset.get", "req": format!("get-{k}"), "id": "big"}),
        )
        .await;
    }
    for k in 0..100 {
        let id = format!("1793353560000-doc-{k:04x}");
        // Under the socket's 30 s send wait, so a router that waited on the socket fails here;
        // above 5 s, as a commit fsyncs the store and a loaded runner can be slow.
        let add = engine.call_within(request_add("x", &id), Duration::from_secs(20));
        assert_eq!(add["ok"], true, "{add}");
    }

    // The router closed the socket at once: it ends with the frames the socket's buffers held
    // and the one in flight, never the replies left in its queue.
    let mut replies = 0;
    while let Received::Frame(frame) = receive_within(&mut stalled, Duration::from_secs(10)).await {
        replies += usize::from(frame["type"] == "reply");
    }
    // Here 2 with the close, 10 to 12 without (the 8 queued, the one in flight, those before).
    assert!(
        replies < 9,
        "{replies} replies: the queued ones were sent too"
    );
}

// --- The listener ---

#[test]
fn a_bind_failure_shows_in_gateway_error_and_the_engine_runs_on() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();

    let reply = engine.call(json!({"type": "gateway.set", "enabled": true, "port": port}));

    assert_eq!(reply["ok"], true, "{reply}");
    let snapshot = engine.snapshot_where(|snapshot| snapshot["gateway"]["error"].is_string());
    assert_eq!(snapshot["gateway"]["listening"], false);
    let next = engine.call(json!({"type": "inbox.withdraw", "id": "1793353560000-doc-ab12"}));
    assert_eq!(next["error"]["code"], "not_found", "{next}");
}

#[test]
fn with_no_web_root_turning_the_gateway_on_shows_no_web_root() {
    let mut engine = Engine::spawn(None);
    engine.hello();
    // Held, not listening, for the whole test: a port `free_port` hands back can be bound by
    // another test's engine before the connect below, which then reaches that engine. Bound
    // here, no one else can listen on it, and an engine that tried would say "cannot listen".
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let port = held.local_addr().unwrap().port();

    engine.call(json!({"type": "gateway.set", "enabled": true, "port": port}));

    let snapshot = engine.snapshot_where(|snapshot| snapshot["gateway"]["error"].is_string());
    assert_eq!(snapshot["gateway"]["error"], "no web root");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    drop(held);
}

/// Before the shell's `hello` a socket gets no snapshot and its requests do not reach the
/// actor; `hello` lets it in.
#[tokio::test]
async fn before_hello_no_socket_is_served() {
    let web = WebRoot::new();
    let port = free_port();
    let data = TempDir::new().unwrap();
    let token = {
        let mut engine = Engine::spawn_on(data.path(), Some(&web.path()));
        engine.hello();
        engine.listen(port);
        let (_, token) = pair(&mut engine, port, PHONE).await;
        token
    };
    // The first engine is gone; the next opens the same store, the gateway on.
    let mut engine = Engine::spawn_on(data.path(), Some(&web.path()));
    let deadline = Instant::now() + READ_TIMEOUT;
    let mut socket = loop {
        if let Ok(socket) = connect(port).await {
            break socket;
        }
        assert!(
            Instant::now() < deadline,
            "the stored gateway listens before hello"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    send(
        &mut socket,
        &json!({"token": token, "protocol": PROTOCOL_VERSION}),
    )
    .await;
    send(&mut socket, &request_add("add-1", "1793353560000-doc-ab12")).await;

    assert!(
        tokio::time::timeout(Duration::from_millis(500), socket.next())
            .await
            .is_err(),
        "no snapshot before hello"
    );
    assert_eq!(
        engine.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new()
    );
    assert!(engine.store()["inbox"]["1793353560000-doc-ab12"].is_null());
    engine.hello();
    let (snapshots, reply) = reply_to(&mut socket, "add-1").await;
    assert_ne!(
        snapshots,
        Vec::<Value>::new(),
        "a snapshot before the reply"
    );
    assert_eq!(reply["ok"], true, "{reply}");
}

/// An `inbox.add` of a `repoSetup` doc of acme/demo with `rows`.
fn repo_setup(req: &str, id: &str, rows: &Value) -> Value {
    json!({"type": "inbox.add", "req": req, "id": id, "doc": {"kind": "repoSetup",
        "repo": "acme/demo", "rows": rows, "at": "2026-11-12T10:00:00.000Z"}})
}

/// Ruling R16: a paired tab cannot reset the commands the desktop set by leaving them out of
/// a doc of its own; a doc that keeps the same command rows (none) is applied.
#[tokio::test]
async fn a_paired_tab_cannot_reset_the_desktops_commands() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    engine.snapshot_where(|snapshot| {
        snapshot["gateway"]["devices"][0]["connected"] == true && hosts_settled(snapshot)
    });
    send(
        &mut socket,
        &repo_setup(
            "same",
            "1793353560000-repoSetup-b",
            &json!({"prTemplate": "docs/pr.md"}),
        ),
    )
    .await;
    let (_, same) = reply_to(&mut socket, "same").await;
    assert_eq!(same["ok"], true, "{same}");
    let set = engine.call(repo_setup(
        "desk",
        "1793353570000-repoSetup-a",
        &json!({"checks": ["npm test"]}),
    ));
    assert_eq!(set["ok"], true, "{set}");

    send(
        &mut socket,
        &repo_setup(
            "reset",
            "1793353580000-repoSetup-c",
            &json!({"prTemplate": "docs/other.md"}),
        ),
    )
    .await;
    let (_, reset) = reply_to(&mut socket, "reset").await;

    assert_eq!(
        (
            &reset["ok"],
            &reset["error"]["code"],
            &reset["error"]["message"]
        ),
        (
            &json!(false),
            &json!("invalid"),
            &json!("changing the commands Jarvis runs is done at the desktop")
        ),
        "{reset}"
    );
    let store = engine.store();
    assert!(
        store["inbox"]["1793353580000-repoSetup-c"].is_null(),
        "never stored"
    );
    assert_eq!(
        store["inbox"]["1793353570000-repoSetup-a"]["rows"]["checks"],
        json!(["npm test"]),
        "the desktop's checks stay the newest"
    );
}

/// Ruling R17: a paired tab repeats the desktop's command rows unchanged and changes another
/// row: applied. One that changes a command row is refused by the actor (R16).
#[tokio::test]
async fn a_paired_tab_keeps_the_desktops_commands_and_changes_another_row() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let set = engine.call(repo_setup(
        "desk",
        "1793353500000-repoSetup-a",
        &json!({"checks": ["npm test"], "install": "npm ci"}),
    ));
    assert_eq!(set["ok"], true, "{set}");
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    engine.snapshot_where(|snapshot| {
        snapshot["gateway"]["devices"][0]["connected"] == true && hosts_settled(snapshot)
    });

    send(
        &mut socket,
        &repo_setup(
            "keep",
            "1793353560000-repoSetup-b",
            &json!({"checks": ["npm test"], "install": "npm ci", "prTemplate": "docs/pr.md"}),
        ),
    )
    .await;
    let (_, keep) = reply_to(&mut socket, "keep").await;
    send(
        &mut socket,
        &repo_setup(
            "change",
            "1793353570000-repoSetup-c",
            &json!({"checks": ["npm test", "npm run lint"], "install": "npm ci"}),
        ),
    )
    .await;
    let (_, change) = reply_to(&mut socket, "change").await;

    assert_eq!(keep["ok"], true, "{keep}");
    assert_eq!(
        (&change["ok"], &change["error"]["message"]),
        (
            &json!(false),
            &json!("changing the commands Jarvis runs is done at the desktop")
        ),
        "{change}"
    );
    let store = engine.store();
    assert_eq!(
        store["inbox"]["1793353560000-repoSetup-b"]["rows"]["prTemplate"],
        json!("docs/pr.md")
    );
    assert!(store["inbox"]["1793353570000-repoSetup-c"].is_null());
}

/// An `inbox.add` of a `flows` doc of acme/demo with `layer` and, when given, a `restores` mark.
fn flows_doc(req: &str, id: &str, layer: &Value, restores: Option<&str>) -> Value {
    let mut doc = json!({"kind": "flows", "repo": "acme/demo", "layer": layer,
        "at": "2026-11-12T10:00:00.000Z", "doneAt": null, "note": null});
    if let Some(version) = restores {
        doc["restores"] = json!(version);
    }
    json!({"type": "inbox.add", "req": req, "id": id, "doc": doc})
}

/// P4 Task 11 (D17, Ruling R9): a paired tab's Restore is judged on the layer the engine takes
/// (the version's whole): one that brings back a command or a prompt is refused and never
/// stored; one that brings back only a switch is taken, and names the device.
#[tokio::test]
async fn a_remote_restore_that_brings_back_a_command_or_a_prompt_is_refused() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let own = json!([{
        "id": "o1", "point": "afterImplement",
        "kind": {"kind": "command", "command": "npm run lint"},
        "name": "Lint",
        "settings": {"on": true, "decides": "automatic", "runWhen": {"kind": "always"},
            "ifFails": "stop", "options": {"kind": "none"}}
    }]);
    for (req, id, layer) in [
        (
            "v1",
            "1793353500000-flows-a",
            json!({"flows": {"feature": {"own": own}}}),
        ),
        (
            "v2",
            "1793353510000-flows-b",
            json!({"flows": {"feature": {"steps": {"implement": {"prompt": "Mine."}}}}}),
        ),
        (
            "v3",
            "1793353520000-flows-c",
            json!({"flows": {"feature": {"steps": {"qa": {"on": false}}}}}),
        ),
        ("v4", "1793353530000-flows-d", json!({})),
    ] {
        let set = engine.call(flows_doc(req, id, &layer, None));
        assert_eq!(set["ok"], true, "{set}");
    }
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    engine.snapshot_where(|snapshot| {
        snapshot["gateway"]["devices"][0]["connected"] == true && hosts_settled(snapshot)
    });

    let mut refused = Vec::new();
    for (req, id, version) in [
        ("command", "1793353560000-flows-e", "1793353500000-flows-a"),
        ("prompt", "1793353560000-flows-f", "1793353510000-flows-b"),
    ] {
        send(&mut socket, &flows_doc(req, id, &json!({}), Some(version))).await;
        let (_, reply) = reply_to(&mut socket, req).await;
        refused.push(reply);
    }
    send(
        &mut socket,
        &flows_doc(
            "switch",
            "1793353560000-flows-g",
            &json!({}),
            Some("1793353520000-flows-c"),
        ),
    )
    .await;
    let (_, switch) = reply_to(&mut socket, "switch").await;

    for reply in &refused {
        assert_eq!(
            (&reply["error"]["code"], &reply["error"]["message"]),
            (
                &json!("invalid"),
                &json!("changing the commands Jarvis runs is done at the desktop")
            ),
            "{reply}"
        );
    }
    assert_eq!(switch["ok"], true, "{switch}");
    let store = engine.store();
    assert!(store["inbox"]["1793353560000-flows-e"].is_null());
    assert!(store["inbox"]["1793353560000-flows-f"].is_null());
    let taken = &store["inbox"]["1793353560000-flows-g"];
    assert_eq!(
        taken["layer"]["flows"]["feature"]["steps"]["qa"]["on"], false,
        "{taken}"
    );
    assert_eq!(taken["via"], "Chrome on Android", "{taken}");
}

// --- Pairing by itself, the QR code and PAIR (user-flow P6, Task 10) ---

/// The fake's DNS name, without its last dot (D16).
#[cfg(unix)]
const DNS_NAME: &str = "desk.tail-example.invalid";
/// The desktop's own login on the fake.
#[cfg(unix)]
const LOGIN: &str = "user@example.invalid";
/// A phone of the desktop's own Tailscale user: another node's address.
#[cfg(unix)]
const PHONE_IP: &str = "100.64.0.2";

/// A remote HUD on the fake Tailscale: an engine whose `remote.on` made the fake serve its
/// socket through the fake's proxy (whose pid is the one `--tailscale-peer-pid` names).
#[cfg(unix)]
struct Tailnet {
    engine: Engine,
    fake: FakeTailnet,
    port: u16,
    _web: WebRoot,
    _fake_dir: TempDir,
}

#[cfg(unix)]
impl Tailnet {
    fn on() -> Self {
        let web = WebRoot::new();
        let fake_dir = TempDir::new().unwrap();
        let fake = FakeTailnet::new(fake_dir.path());
        let port = free_port();
        let mut engine = Engine::on_tailnet(&web, &fake, port);
        let on = engine.call(json!({"type": "remote.on"}));
        assert_eq!(on["ok"], true, "{on}");
        engine.snapshot_where(|snapshot| snapshot["gateway"]["listening"] == true);
        Self {
            engine,
            fake,
            port,
            _web: web,
            _fake_dir: fake_dir,
        }
    }

    /// The `status` calls the fake logged so far.
    fn status_reads(&self) -> usize {
        self.fake
            .argv_log()
            .iter()
            .filter(|argv| argv.first().map(String::as_str) == Some("status"))
            .count()
    }

    /// A socket through the fake proxy, as Tailscale's serve brings a browser of the tailnet:
    /// `login` the tailnet user the proxy names (none: a tagged source), from `source`.
    async fn through_proxy(&self, login: Option<&str>, source: &str) -> Socket {
        let proxy = self.fake.proxy_port().expect("the fake serves a proxy");
        let origin = format!("https://{DNS_NAME}");
        let mut headers = vec![
            ("origin", origin.as_str()),
            ("user-agent", IPHONE),
            ("x-fake-tailnet-source", source),
        ];
        if let Some(login) = login {
            headers.push(("x-fake-tailnet-login", login));
        }
        connect_to(&format!("ws://127.0.0.1:{proxy}/ws"), &headers)
            .await
            .unwrap()
    }

    /// A join through the fake proxy: what came back first.
    async fn join(&self, login: Option<&str>, source: &str) -> (Socket, Received) {
        let mut socket = self.through_proxy(login, source).await;
        send(
            &mut socket,
            &json!({"join": true, "protocol": PROTOCOL_VERSION}),
        )
        .await;
        let first = receive(&mut socket).await;
        (socket, first)
    }
}

#[cfg(unix)]
fn not_by_itself() -> Received {
    Received::Closed(4403, "not by itself".to_owned())
}

/// D3, §9.7: the desktop's own Tailscale user, on the Tailscale-only channel through
/// Tailscale's process, opens the HUD with no code.
#[cfg(unix)]
#[tokio::test]
async fn the_desktops_own_user_on_the_channel_pairs_by_itself() {
    let tailnet = Tailnet::on();

    let (mut socket, first) = tailnet.join(Some(LOGIN), PHONE_IP).await;

    let Received::Frame(paired) = first else {
        panic!("paired, not {first:?}")
    };
    assert_eq!(paired["type"], "paired", "{paired}");
    assert_eq!(paired["name"], "Safari on iPhone");
    assert_eq!(paired["token"].as_str().unwrap().len(), 64);
    let snapshot = frame(&mut socket).await;
    assert_eq!(snapshot["type"], "snapshot", "{snapshot}");
    assert_eq!(
        snapshot["gateway"]["tailscale"]["login"],
        Value::Null,
        "a remote snapshot has no login (D9)"
    );
}

/// D15, D18: a device that paired by itself is listed so, and the desktop is told once.
#[cfg(unix)]
#[tokio::test]
async fn a_device_paired_by_itself_is_listed_paired_by_itself() {
    let mut tailnet = Tailnet::on();

    let (_socket, first) = tailnet.join(Some(LOGIN), PHONE_IP).await;

    assert!(matches!(first, Received::Frame(_)), "{first:?}");
    let mut notified = Vec::new();
    while !tailnet.engine.snapshot["gateway"]["devices"][0].is_object() || notified.is_empty() {
        let frame = tailnet.engine.next_within(READ_TIMEOUT);
        if frame["type"] == "notify" {
            notified.push(frame);
        }
    }
    let device = &tailnet.engine.snapshot["gateway"]["devices"][0];
    assert_eq!(
        (&device["name"], &device["pairedBy"]),
        (&json!("Safari on iPhone"), &json!("itself"))
    );
    assert_eq!(
        notified[0]["title"], "Safari on iPhone paired by itself",
        "{notified:?}"
    );
    let later = tailnet.engine.quiet_for(Duration::from_millis(300));
    assert!(
        later.iter().all(|frame| frame["type"] != "notify"),
        "one notification: {later:?}"
    );
}

/// Review Focus 1: on the loopback port a forged login is not even read: the join pairs
/// nothing, and no `tailscale status` runs for it.
#[cfg(unix)]
#[tokio::test]
async fn a_header_on_the_tcp_listener_pairs_nothing() {
    let tailnet = Tailnet::on();
    let reads = tailnet.status_reads();
    let mut socket = connect_with(
        tailnet.port,
        &[
            ("tailscale-user-login", LOGIN),
            ("x-forwarded-for", PHONE_IP),
            ("user-agent", IPHONE),
        ],
    )
    .await
    .unwrap();

    send(
        &mut socket,
        &json!({"join": true, "protocol": PROTOCOL_VERSION}),
    )
    .await;

    assert_eq!(receive(&mut socket).await, not_by_itself());
    assert_eq!(tailnet.status_reads(), reads, "no status read for it");
    assert_eq!(tailnet.engine.store()["gateway"]["devices"], json!([]));
}

/// Review Focus 1, D1: a program of the user's own uid (not Tailscale's process) on the
/// socket, with everything Tailscale would send, pairs nothing.
#[cfg(unix)]
#[tokio::test]
async fn a_same_uid_peer_on_the_socket_pairs_nothing() {
    let tailnet = Tailnet::on();
    let path = tailnet.engine.data.join("remote").join("gateway.sock");
    let stream = tokio::net::UnixStream::connect(&path).await.unwrap();
    let mut request = format!("ws://{DNS_NAME}/ws").into_client_request().unwrap();
    for (name, value) in [
        ("origin", format!("https://{DNS_NAME}")),
        ("tailscale-user-login", LOGIN.to_owned()),
        ("x-forwarded-for", PHONE_IP.to_owned()),
        ("x-forwarded-host", DNS_NAME.to_owned()),
        ("user-agent", IPHONE.to_owned()),
    ] {
        request
            .headers_mut()
            .insert(name, HeaderValue::from_str(&value).unwrap());
    }
    let (mut socket, _) = tokio_tungstenite::client_async(request, stream)
        .await
        .unwrap();

    socket
        .send(Message::text(
            json!({"join": true, "protocol": PROTOCOL_VERSION}).to_string(),
        ))
        .await
        .unwrap();

    let closed = loop {
        match tokio::time::timeout(READ_TIMEOUT, socket.next())
            .await
            .unwrap()
        {
            Some(Ok(Message::Close(frame))) => {
                break frame.map(|frame| (u16::from(frame.code), frame.reason.to_string()));
            }
            Some(Ok(Message::Text(text))) => panic!("no frame: {text}"),
            Some(Ok(_)) => {}
            other => panic!("a close, not {other:?}"),
        }
    };
    assert_eq!(closed, Some((4403, "not by itself".to_owned())));
    assert_eq!(tailnet.engine.store()["gateway"]["devices"], json!([]));
}

/// D3: another Tailscale user of the tailnet gets the QR path.
#[cfg(unix)]
#[tokio::test]
async fn another_tailscale_user_gets_4403_not_by_itself() {
    let tailnet = Tailnet::on();

    let (_socket, first) = tailnet.join(Some("other@example.invalid"), PHONE_IP).await;

    assert_eq!(first, not_by_itself());
}

/// D3: a tagged source (no login header) gets the QR path.
#[cfg(unix)]
#[tokio::test]
async fn a_join_with_no_login_pairs_nothing() {
    let tailnet = Tailnet::on();

    let (_socket, first) = tailnet.join(None, PHONE_IP).await;

    assert_eq!(first, not_by_itself());
}

/// Review Focus 3: the desktop's login changed since the last read; the join reads status
/// fresh, so the old login pairs nothing.
#[cfg(unix)]
#[tokio::test]
async fn a_join_after_the_login_changed_pairs_nothing() {
    let tailnet = Tailnet::on();
    tailnet.fake.login("new@example.invalid");

    let (_socket, first) = tailnet.join(Some(LOGIN), PHONE_IP).await;

    assert_eq!(first, not_by_itself());
}

/// Review Focus 1, D3: a request from the desktop to its own serve address needs to forge
/// nothing, and pairs nothing.
#[cfg(unix)]
#[tokio::test]
async fn a_join_from_the_desktops_own_address_pairs_nothing() {
    let tailnet = Tailnet::on();

    let (_socket, first) = tailnet.join(Some(LOGIN), "100.64.0.1").await;

    assert_eq!(first, not_by_itself());
}

/// D7: with "pair by itself" off, the desktop's own user gets the QR path too.
#[cfg(unix)]
#[tokio::test]
async fn a_join_with_the_switch_off_pairs_nothing() {
    let mut tailnet = Tailnet::on();
    let set = tailnet
        .engine
        .call(json!({"type": "gateway.set", "pairByItself": false}));
    assert_eq!(set["ok"], true, "{set}");

    let (_socket, first) = tailnet.join(Some(LOGIN), PHONE_IP).await;

    assert_eq!(first, not_by_itself());
}

/// D5: the pair address holds the code in its fragment, which a browser never sends.
#[cfg(unix)]
#[tokio::test]
async fn the_pair_url_holds_the_code_in_the_fragment() {
    let mut tailnet = Tailnet::on();

    let reply = tailnet.engine.call(json!({"type": "gateway.pair"}));

    let code = reply["result"]["code"].as_str().unwrap();
    assert_eq!(
        reply["result"]["url"],
        format!("https://{DNS_NAME}/#pair={code}")
    );
}

/// D5, D15: a right code makes an ask, named by the fixed lists, with no code in any
/// snapshot; PAIR at the desktop lets the device in "with a code".
#[tokio::test]
async fn a_right_code_makes_an_ask_and_pair_answers_it() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let code = engine.code();

    let (mut socket, asked) = ask_with(port, &code, IPHONE).await;

    let Received::Frame(asked) = asked else {
        panic!("asked, not {asked:?}")
    };
    assert_eq!(
        (&asked["type"], &asked["name"]),
        (&json!("asked"), &json!("Safari on iPhone"))
    );
    let asking = engine.snapshot_where(|snapshot| snapshot["gateway"]["asks"][0].is_object());
    assert_eq!(asking["gateway"]["asks"][0]["id"], asked["ask"]);
    assert!(!asking.to_string().contains(&code), "no code in a snapshot");
    let pressed = engine.answer(&asked["ask"], true);
    assert_eq!(pressed["ok"], true, "{pressed}");
    let paired = frame(&mut socket).await;
    assert_eq!(
        (&paired["type"], &paired["name"]),
        (&json!("paired"), &json!("Safari on iPhone"))
    );
    let listed = engine.snapshot_where(|snapshot| snapshot["gateway"]["devices"][0].is_object());
    assert_eq!(listed["gateway"]["devices"][0]["pairedBy"], "code");
    assert_eq!(listed["gateway"]["asks"], json!([]));
}

/// D15: DENY closes the asking socket `4403 denied`, and pairs nothing.
#[tokio::test]
async fn deny_closes_the_asking_socket_4403_denied() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let code = engine.code();
    let (mut socket, asked) = ask_with(port, &code, IPHONE).await;
    let Received::Frame(asked) = asked else {
        panic!("asked, not {asked:?}")
    };

    let pressed = engine.answer(&asked["ask"], false);

    assert_eq!(pressed["ok"], true, "{pressed}");
    assert_eq!(
        receive(&mut socket).await,
        Received::Closed(4403, "denied".to_owned())
    );
    assert_eq!(engine.store()["gateway"]["devices"], json!([]));
}

/// D4: a paired device may press PAIR on another device's ask.
#[tokio::test]
async fn a_paired_device_may_press_pair() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut phone, _) = pair(&mut engine, port, PHONE).await;
    let code = engine.code();
    let (mut laptop, asked) = ask_with(port, &code, LAPTOP).await;
    let Received::Frame(asked) = asked else {
        panic!("asked, not {asked:?}")
    };

    send(
        &mut phone,
        &json!({"type": "gateway.answer", "req": "p1", "ask": asked["ask"], "pair": true}),
    )
    .await;

    let (_, reply) = reply_to(&mut phone, "p1").await;
    assert_eq!(reply["ok"], true, "{reply}");
    let paired = frame(&mut laptop).await;
    assert_eq!(
        (&paired["type"], &paired["name"]),
        (&json!("paired"), &json!("Firefox on Linux"))
    );
}

/// Review Focus 4: a wrong code makes no ask, so no PAIR card.
#[tokio::test]
async fn a_wrong_code_makes_no_ask() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    engine.code();

    let (_socket, first) = ask_with(port, "WRONG000", IPHONE).await;

    assert_eq!(first, Received::Closed(4403, "wrong".to_owned()));
    assert_eq!(engine.snapshot["gateway"]["asks"], json!([]));
}

/// D15, Review Focus 4: at most 4 asks at once; an asking socket leaves the unauthenticated
/// count, so a fifth reaches the actor and is `busy`, not `503`.
#[tokio::test]
async fn a_fifth_ask_is_4403_busy() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let mut asking = Vec::new();
    for _ in 0..4 {
        let code = engine.code();
        let (socket, asked) = ask_with(port, &code, IPHONE).await;
        assert!(matches!(asked, Received::Frame(_)), "{asked:?}");
        asking.push(socket);
    }
    let code = engine.code();

    let (_socket, fifth) = ask_with(port, &code, IPHONE).await;

    assert_eq!(fifth, Received::Closed(4403, "busy".to_owned()));
}

/// D15: an ask ends when its socket closes: its PAIR card goes.
#[tokio::test]
async fn an_ask_ends_when_its_socket_closes() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let code = engine.code();
    let (socket, _) = ask_with(port, &code, IPHONE).await;
    engine.snapshot_where(|snapshot| snapshot["gateway"]["asks"][0].is_object());

    close(socket).await;

    engine.snapshot_where(|snapshot| snapshot["gateway"]["asks"] == json!([]));
}

/// D15: `remote.off` ends every ask.
#[cfg(unix)]
#[tokio::test]
async fn remote_off_ends_every_ask() {
    let mut tailnet = Tailnet::on();
    let code = tailnet.engine.code();
    let (mut socket, asked) = ask_with(tailnet.port, &code, IPHONE).await;
    assert!(matches!(asked, Received::Frame(_)), "{asked:?}");
    tailnet
        .engine
        .snapshot_where(|snapshot| snapshot["gateway"]["asks"][0].is_object());

    let off = tailnet.engine.call(json!({"type": "remote.off"}));

    assert_eq!(off["ok"], true, "{off}");
    assert!(
        matches!(receive(&mut socket).await, Received::Closed(1001, _)),
        "the asking socket closes"
    );
    assert_eq!(tailnet.engine.snapshot["gateway"]["asks"], json!([]));
}

/// D6: no text a client chose names a device: a `User-Agent` with markup is "A browser on a
/// device".
#[tokio::test]
async fn the_ask_name_comes_from_the_fixed_lists() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let code = engine.code();

    let (_socket, asked) = ask_with(port, &code, "<img src=x onerror=alert(1)> on <b>me</b>").await;

    let Received::Frame(asked) = asked else {
        panic!("asked, not {asked:?}")
    };
    assert_eq!(asked["name"], "A browser on a device");
}

/// D6: a second Safari on iPhone is "Safari on iPhone 2".
#[tokio::test]
async fn a_second_safari_on_iphone_is_named_2() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    pair(&mut engine, port, IPHONE).await;
    let code = engine.code();

    let (_socket, asked) = ask_with(port, &code, IPHONE).await;

    let Received::Frame(asked) = asked else {
        panic!("asked, not {asked:?}")
    };
    assert_eq!(asked["name"], "Safari on iPhone 2");
}

/// D4, Review Focus 4: a paired device may not ask for a code, and nothing it is sent holds
/// one.
#[tokio::test]
async fn no_reply_to_a_remote_device_holds_a_code() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;
    let code = engine.code();

    send(&mut socket, &json!({"type": "gateway.pair", "req": "c1"})).await;

    let (snapshots, reply) = reply_to(&mut socket, "c1").await;
    assert_eq!(reply["ok"], false, "{reply}");
    for frame in snapshots.iter().chain([&reply]) {
        assert!(!frame.to_string().contains(&code), "{frame}");
    }
}

/// D7, carried item 1: a change of "pair by itself" alone closes no socket.
#[tokio::test]
async fn a_switch_only_set_closes_no_socket() {
    let web = WebRoot::new();
    let mut engine = Engine::start(&web);
    let port = free_port();
    engine.listen(port);
    let (mut socket, _) = pair(&mut engine, port, PHONE).await;

    let set = engine.call(json!({"type": "gateway.set", "pairByItself": false}));

    assert_eq!(set["ok"], true, "{set}");
    send(
        &mut socket,
        &json!({"type": "inbox.withdraw", "req": "w1", "id": "1793353560000-doc-ab12"}),
    )
    .await;
    let (_, reply) = reply_to(&mut socket, "w1").await;
    assert_eq!(
        reply["error"]["code"], "not_found",
        "the socket still answers"
    );
}
