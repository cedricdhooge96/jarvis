//! The fake Tailscale (D16): its CLI's answers from the state file, in the shapes of
//! `fixtures/tailscale/`, and its serve proxy, driven over raw HTTP/1.1 to a backend that
//! records each request's head.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::tailscale::{FakeTailnet, STATE_ENV, serve_not_enabled};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-tailscale");
const WAIT: Duration = Duration::from_secs(10);

/// Runs `tailscale args` against `tailnet`; fails the test when the call does not return within
/// 10 s (a proxy that kept the call's pipes would hold it).
fn tailscale(tailnet: &FakeTailnet, args: &[&str]) -> Output {
    let child = Command::new(FAKE)
        .args(args)
        .env(STATE_ENV, tailnet.state_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(child.wait_with_output()));
    receiver
        .recv_timeout(WAIT)
        .unwrap_or_else(|_| panic!("tailscale {args:?} did not return"))
        .unwrap()
}

fn json_of(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A value's shape: its keys at every level, each array by its first element, each scalar by
/// its type.
fn shape(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, child)| (key.clone(), shape(child)))
                .collect(),
        ),
        Value::Array(items) => json!(items.first().map(shape).into_iter().collect::<Vec<_>>()),
        Value::String(_) => json!("string"),
        Value::Number(_) => json!("number"),
        Value::Bool(_) => json!("bool"),
        Value::Null => json!("null"),
    }
}

fn sample(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/tailscale")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A backend on a loopback port that sends each request's head to the receiver and answers
/// `200 ok`, closing the connection.
fn http_backend() -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let head = read_head(&mut stream);
            sender.send(head).ok();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .ok();
        }
    });
    (port, receiver)
}

/// The bytes up to the blank line, read one at a time so nothing past the head is taken.
fn read_head(stream: &mut impl Read) -> String {
    let mut head = Vec::new();
    let mut byte = [0_u8];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).unwrap() == 0 {
            break;
        }
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

/// The values of header `name` in a request or response head, in order.
fn header(head: &str, name: &str) -> Vec<String> {
    head.lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.trim().eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim().to_owned())
        .collect()
}

/// `GET /` through the proxy on `port` with `extra` header lines; the response's status line.
fn get(port: u16, extra: &[&str]) -> String {
    get_as(port, "desk.tail-example.invalid", extra)
}

/// [`get`] with `host` as its `Host`.
fn get_as(port: u16, host: &str, extra: &[&str]) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut request = format!("GET / HTTP/1.1\r\nHost: {host}\r\n");
    for line in extra {
        request.push_str(line);
        request.push_str("\r\n");
    }
    request.push_str("Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap_or_default().to_owned()
}

/// A tailnet that serves an HTTP backend on 443; the backend's heads and the proxy's port.
fn served() -> (TempDir, FakeTailnet, Receiver<String>, u16) {
    let dir = tempfile::tempdir().unwrap();
    let tailnet = FakeTailnet::new(dir.path());
    let (backend, heads) = http_backend();
    let target = format!("http://127.0.0.1:{backend}");
    let output = tailscale(&tailnet, &["serve", "--bg", "--https=443", &target]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let port = tailnet.proxy_port().unwrap();
    (dir, tailnet, heads, port)
}

/// The head the backend got for one `GET /` with `extra` header lines.
fn forwarded(extra: &[&str]) -> String {
    let (_dir, _tailnet, heads, port) = served();
    assert!(get(port, extra).contains(" 200 "));
    heads.recv_timeout(WAIT).unwrap()
}

fn gone_within(pid: u32, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if testkit::proc::gone(pid) {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn status_json_is_the_sample_shape() {
    let dir = tempfile::tempdir().unwrap();
    let tailnet = FakeTailnet::new(dir.path());
    tailnet.login("someone@example.invalid");
    let running = json_of(&tailscale(&tailnet, &["status", "--json"]));
    assert_eq!(shape(&running), shape(&sample("status-running.json")));
    assert_eq!(running["BackendState"], "Running");
    let user = running["Self"]["UserID"].to_string();
    assert_eq!(
        running["User"][user]["LoginName"],
        "someone@example.invalid"
    );
    assert!(running["Self"]["DNSName"].as_str().unwrap().ends_with('.'));
    assert_eq!(
        running["Self"]["TailscaleIPs"],
        json!(["100.64.0.1", "fd7a:115c:a1e0::1"])
    );

    tailnet.tagged(true);
    let tagged = json_of(&tailscale(&tailnet, &["status", "--json"]));
    assert_eq!(shape(&tagged), shape(&sample("status-tagged.json")));

    tailnet.tagged(false).stopped();
    let stopped = json_of(&tailscale(&tailnet, &["status", "--json"]));
    assert_eq!(shape(&stopped), shape(&sample("status-stopped.json")));
    assert_eq!(stopped["BackendState"], "Stopped");

    tailnet.logged_out();
    let logged_out = json_of(&tailscale(&tailnet, &["status", "--json"]));
    assert_eq!(
        shape(&logged_out),
        shape(&sample("status-needs-login.json"))
    );
    assert_eq!(logged_out["BackendState"], "NeedsLogin");

    assert_eq!(
        json_of(&tailscale(&tailnet, &["serve", "status", "--json"])),
        sample("serve-status-empty.json")
    );
    assert!(tailscale(&tailnet, &["version"]).status.success());
    assert_eq!(
        tailnet.argv_log()[..2],
        [
            vec!["status".to_owned(), "--json".to_owned()],
            vec!["status".to_owned(), "--json".to_owned()],
        ]
    );
}

#[test]
fn serve_bg_starts_a_proxy_and_lists_the_handler() {
    let (_dir, tailnet, heads, port) = served();
    let target = tailnet.state().handlers[&443]["/"].clone();
    assert_eq!(
        json_of(&tailscale(&tailnet, &["serve", "status", "--json"])),
        json!({
            "TCP": { "443": { "HTTPS": true } },
            "Web": { "desk.tail-example.invalid:443": { "Handlers": { "/": { "Proxy": target } } } }
        })
    );
    assert!(get(port, &[]).contains(" 200 "));
    assert!(
        heads
            .recv_timeout(WAIT)
            .unwrap()
            .starts_with("GET / HTTP/1.1")
    );

    let pid = tailnet.state().proxies[&443].pid;
    assert_eq!(
        std::fs::read_to_string(tailnet.peer_pid_file())
            .unwrap()
            .trim(),
        pid.to_string()
    );
    // A second serve on the port keeps its one proxy.
    let again = tailscale(&tailnet, &["serve", "--bg", "--https=443", &target]);
    assert!(again.status.success());
    assert_eq!(tailnet.state().proxies[&443].pid, pid);
    assert_eq!(
        tailnet.argv_log().last().unwrap(),
        &["serve", "--bg", "--https=443", target.as_str()]
    );

    drop(tailnet);
    assert!(gone_within(pid, WAIT), "the proxy outlived its tailnet");
}

#[test]
fn serve_off_removes_only_that_ports_handler() {
    let (_dir, tailnet, _heads, _port) = served();
    let other = "http://127.0.0.1:3001";
    for args in [
        ["serve", "--bg", "--https=443", "--set-path=/grafana", other],
        ["serve", "--bg", "--https=8443", "--set-path=/", other],
    ] {
        assert!(tailscale(&tailnet, &args).status.success());
    }
    let jarvis = tailnet.state().proxies[&443].pid;
    let second = tailnet.state().proxies[&8443].pid;

    assert!(
        tailscale(&tailnet, &["serve", "--https=443", "--set-path=/", "off"])
            .status
            .success()
    );
    let status = json_of(&tailscale(&tailnet, &["serve", "status", "--json"]));
    assert_eq!(
        status["Web"]["desk.tail-example.invalid:443"]["Handlers"],
        json!({ "/grafana": { "Proxy": other } })
    );
    assert_eq!(
        status["Web"]["desk.tail-example.invalid:8443"]["Handlers"],
        json!({ "/": { "Proxy": other } })
    );
    assert_eq!(tailnet.state().proxies[&443].pid, jarvis);

    assert!(
        tailscale(&tailnet, &["serve", "--https=8443", "off"])
            .status
            .success()
    );
    let status = json_of(&tailscale(&tailnet, &["serve", "status", "--json"]));
    assert_eq!(status["TCP"], json!({ "443": { "HTTPS": true } }));
    assert!(
        status["Web"]
            .get("desk.tail-example.invalid:8443")
            .is_none()
    );
    assert!(!tailnet.state().proxies.contains_key(&8443));
    assert!(gone_within(second, WAIT), "8443's proxy still runs");
    assert!(!testkit::proc::gone(jarvis));
}

#[test]
fn serve_with_serve_not_allowed_prints_t7s_line_and_exits_1() {
    let dir = tempfile::tempdir().unwrap();
    let tailnet = FakeTailnet::new(dir.path());
    tailnet.serve_allowed(false);
    let output = tailscale(
        &tailnet,
        &["serve", "--bg", "--https=443", "http://127.0.0.1:1"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "Serve is not enabled on your tailnet.\nTo enable, visit:\n\n         https://login.tailscale.com/f/serve?node=nExample1\n"
    );
    assert_eq!(
        serve_not_enabled("nExample1"),
        "Serve is not enabled on your tailnet.\nTo enable, visit:\n\n         https://login.tailscale.com/f/serve?node=nExample1\n"
    );
    assert_eq!(
        json_of(&tailscale(&tailnet, &["serve", "status", "--json"])),
        json!({})
    );
    assert_eq!(tailnet.proxy_port(), None);
}

#[test]
fn the_proxy_forwards_a_websocket_upgrade_to_a_unix_socket() {
    let dir = tempfile::tempdir().unwrap();
    let tailnet = FakeTailnet::new(dir.path());
    let socket = dir.path().join("gateway.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (sender, heads) = mpsc::channel();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        sender.send(read_head(&mut stream)).ok();
        stream
            .write_all(
                b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n",
            )
            .unwrap();
        let mut buffer = [0_u8; 64];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => stream.write_all(&buffer[..read]).unwrap(),
            }
        }
    });
    let target = format!("unix:{}", socket.display());
    assert!(
        tailscale(&tailnet, &["serve", "--bg", "--https=443", &target])
            .status
            .success()
    );

    let mut client = TcpStream::connect(("127.0.0.1", tailnet.proxy_port().unwrap())).unwrap();
    client.set_read_timeout(Some(WAIT)).unwrap();
    client
        .write_all(
            b"GET /ws HTTP/1.1\r\nHost: desk.tail-example.invalid\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nX-Fake-Tailnet-Login: user@example.invalid\r\nTailscale-User-Login: forged@example.invalid\r\n\r\n",
        )
        .unwrap();
    let response = read_head(&mut client);
    assert!(response.starts_with("HTTP/1.1 101"), "{response}");
    let head = heads.recv_timeout(WAIT).unwrap();
    assert!(head.starts_with("GET /ws HTTP/1.1"), "{head}");
    assert_eq!(header(&head, "upgrade"), ["websocket"]);
    assert_eq!(
        header(&head, "tailscale-user-login"),
        ["user@example.invalid"]
    );

    client.write_all(b"ping").unwrap();
    let mut echo = [0_u8; 4];
    client.read_exact(&mut echo).unwrap();
    assert_eq!(&echo, b"ping");
}

#[test]
fn the_proxy_drops_a_clients_own_tailscale_headers() {
    let head = forwarded(&[
        "Tailscale-User-Login: forged@example.invalid",
        "Tailscale-User-Name: Forged",
        "Tailscale-Anything: else",
    ]);
    let tailscale_headers: Vec<&str> = head
        .lines()
        .filter(|line| line.to_ascii_lowercase().starts_with("tailscale-"))
        .collect();
    assert!(tailscale_headers.is_empty(), "{head}");
}

#[test]
fn the_proxy_adds_the_login_of_x_fake_tailnet_login() {
    let head = forwarded(&[
        "Tailscale-User-Login: forged@example.invalid",
        "X-Fake-Tailnet-Login: user@example.invalid",
    ]);
    assert_eq!(
        header(&head, "tailscale-user-login"),
        ["user@example.invalid"]
    );
    assert!(header(&head, "x-fake-tailnet-login").is_empty(), "{head}");
}

#[test]
fn the_proxy_sets_x_forwarded_for_and_drops_a_clients_own() {
    let head = forwarded(&["X-Forwarded-For: 203.0.113.9"]);
    assert_eq!(header(&head, "x-forwarded-for"), ["127.0.0.1"]);

    let head = forwarded(&[
        "X-Forwarded-For: 203.0.113.9",
        "X-Fake-Tailnet-Source: 100.64.0.1",
    ]);
    assert_eq!(header(&head, "x-forwarded-for"), ["100.64.0.1"]);
    assert!(header(&head, "x-fake-tailnet-source").is_empty(), "{head}");
}

/// T3 (assumed, Ruling P6-R7): `serve` sends `X-Forwarded-Host: <dns name>` (the `Host` a
/// browser of the tailnet sends) and `X-Forwarded-Proto: https`, a client's own replaced.
#[test]
fn the_proxy_sets_the_forwarded_host_and_proto() {
    let head = forwarded(&["X-Forwarded-Host: evil.example", "X-Forwarded-Proto: http"]);
    assert_eq!(
        header(&head, "x-forwarded-host"),
        ["desk.tail-example.invalid"]
    );
    assert_eq!(header(&head, "x-forwarded-proto"), ["https"]);
}

/// T3 (assumed, not yet run against a real Tailscale): serve's reverse proxy forwards the
/// address the browser asked for as `X-Forwarded-Host`: the DNS name behind real serve, the
/// name and the fake proxy's port for the gateway e2e's browser, which reaches the proxy by
/// its loopback port.
#[test]
fn the_proxy_forwards_the_browsers_host_as_x_forwarded_host() {
    let (_dir, _tailnet, heads, port) = served();
    let host = format!("desk.tail-example.invalid:{port}");
    assert!(get_as(port, &host, &["X-Forwarded-Host: evil.example"]).contains(" 200 "));
    let head = heads.recv_timeout(WAIT).unwrap();
    assert_eq!(header(&head, "x-forwarded-host"), [host]);
}

#[test]
fn no_login_header_means_no_identity() {
    let head = forwarded(&[]);
    assert!(header(&head, "tailscale-user-login").is_empty(), "{head}");
    assert_eq!(header(&head, "host"), ["desk.tail-example.invalid"]);
}
