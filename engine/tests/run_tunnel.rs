//! The QA tunnel through the whole engine (spec §4.8): the actor's `watch` of what the state wants,
//! the Run's task, and the stub `ssh`. An `ssh` host and a Worker on it go in through `hosts.set` and
//! `dev.apply`, so no helper or fake Worker is in the way: what a helper does on a host is
//! `host.rs`', and the rule's cases are `domain::qa`'s.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;

use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use common::{Engine, START_ID, Site, fake, item};
use serde_json::{Value, json};
use testkit::github::FakeGithub;
use testkit::proc::script;
use testkit::ssh::stub_ssh;

const ITEM: &str = "acme-demo-17";
const QUESTION: &str = "acme-demo-17-qa";
const ASKED: &str = "2026-11-01T12:05:00.000Z";
const WAIT: Duration = Duration::from_secs(20);

/// A port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn listens(port: u16) -> bool {
    TcpStream::connect(("127.0.0.1", port)).is_ok()
}

fn is_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Waits for `what` to hold.
fn until(what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !holds() {
        assert!(Instant::now() < deadline, "never: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn tunnels_started(site: &Site) -> Vec<String> {
    std::fs::read_to_string(site.path("ssh.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The host list of `frame` plus `ssh` host `box` behind alias `acme-box`, with `address`.
fn with_box(frame: &Value, address: Option<&str>) -> Value {
    let mut hosts: Vec<Value> = frame["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|host| host["kind"]["type"] == "local")
        .map(
            |host| json!({"name": host["name"], "kind": host["kind"], "settings": host["settings"]}),
        )
        .collect();
    hosts.push(json!({
        "name": "box",
        "kind": {"type": "ssh", "alias": "acme-box"},
        "settings": {"claudePath": null, "ghPath": null, "cloneRoots": [], "qaAddress": address},
    }));
    json!(hosts)
}

/// An engine whose Run waits at its gate, `box` in its hosts: the site's `ssh`, on the engine's
/// `PATH`, is the stub, which logs each tunnel's argv.
fn at_the_gate(site: &Site, fake: &FakeGithub, flags: &[&str]) -> (Engine, Value) {
    script(
        &site.path("path/ssh"),
        &format!(
            "#!/bin/sh\nPATH=/usr/bin:/bin STUB_SSH_LOG='{log}' exec '{stub}' \"$@\"\n",
            log = site.path("ssh.log").display(),
            stub = stub_ssh().unwrap().display(),
        ),
    );
    let mut engine = Engine::serve_with(site, fake, flags);
    engine.start(START_ID);
    let frame = engine.settled(START_ID);
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": with_box(&frame, None)}));
    (engine, frame)
}

/// Item acme-demo-17's Worker on `box` waits at its `qa` Question, at `url`.
fn asks_qa(engine: &mut Engine, url: &str) {
    engine.send(&json!({"type": "dev.apply", "req": "ask", "patch": {
        "items": {ITEM: {"worker": {"state": "blocked", "port": null, "host": "box"}}},
        "questions": {QUESTION: {
            "kind": "qa", "item": ITEM, "repo": null, "question": "Test it: 1 test",
            "recommended": null, "evidence": "The diff.", "options": [], "draft": null,
            "env": {"url": url, "sha": "5f06c59", "login": ""}, "round": 1, "tests": [],
            "askedAt": ASKED,
        }},
    }}));
}

#[test]
fn a_qa_question_holds_its_tunnel_with_the_verbatim_argv_until_it_goes() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, _) = at_the_gate(&site, &fake, &[]);
    let port = free_port();

    asks_qa(&mut engine, &format!("http://localhost:{port}/audit"));

    until("the tunnel listens", || listens(port));
    assert_eq!(
        tunnels_started(&site),
        [format!(
            "-T -o BatchMode=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
             -o ConnectTimeout=20 -o StrictHostKeyChecking=accept-new \
             -o ControlPath=none -o ExitOnForwardFailure=yes -L {port}:127.0.0.1:{port} -- acme-box cat"
        )]
    );

    engine.send(&json!({"type": "dev.apply", "req": "gone", "patch": {
        "questions": {QUESTION: {"__delete__": true}},
    }}));
    until("the port is free", || is_free(port));
    assert_eq!(tunnels_started(&site).len(), 1);
}

#[test]
fn a_qa_address_set_meanwhile_ends_the_tunnel() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, frame) = at_the_gate(&site, &fake, &[]);
    let port = free_port();
    asks_qa(&mut engine, &format!("http://localhost:{port}"));
    until("the tunnel listens", || listens(port));

    engine.send(
        &json!({"type": "hosts.set", "req": "address", "hosts": with_box(&frame, Some("acme-box.tail"))}),
    );

    until("the port is free", || is_free(port));
}

#[test]
fn a_taken_port_is_one_line_and_the_question_stays_to_be_answered() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, _) = at_the_gate(&site, &fake, &[]);
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();

    asks_qa(&mut engine, &format!("http://localhost:{port}/audit"));

    let line = format!(
        "QA tunnel for port {port} failed: bind [127.0.0.1]:{port}: Address already in use"
    );
    let frame = engine.until(|frame| {
        item(frame, ITEM)["history"]
            .as_object()
            .is_some_and(|history| history.values().any(|written| written == &json!(line)))
    });
    assert_eq!(frame["state"]["questions"][QUESTION]["kind"], "qa");

    engine.send(
        &json!({"type": "inbox.add", "req": "answer", "id": "1793534400009-answer-q", "doc": {
        "kind": "answer", "question": QUESTION, "questionAskedAt": ASKED,
        "answer": "QA1 PASS", "attachments": [], "at": "2026-11-01T12:09:00.000Z",
        "doneAt": null, "note": null}}),
    );
    let now = engine.current();
    let answer = now["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .find(|doc| doc["id"] == "1793534400009-answer-q")
        .unwrap();
    assert_eq!(answer["note"], Value::Null, "{answer}");
}

#[test]
fn the_tunnel_ends_with_the_engine() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, _) = at_the_gate(&site, &fake, &[]);
    let port = free_port();
    asks_qa(&mut engine, &format!("http://localhost:{port}"));
    until("the tunnel listens", || listens(port));

    engine.close_stdin();

    until("the port is free", || is_free(port));
}

/// A killed engine runs no clean-up: its end of the tunnel's stdin closes, and that is what frees
/// the port.
#[test]
fn the_tunnel_ends_with_a_killed_engine() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, _) = at_the_gate(&site, &fake, &[]);
    let port = free_port();
    asks_qa(&mut engine, &format!("http://localhost:{port}"));
    until("the tunnel listens", || listens(port));

    engine.kill();

    until("the port is free", || is_free(port));
}

#[test]
fn under_the_write_guard_no_tunnel_runs() {
    let site = Site::new();
    let fake = fake();
    let (mut engine, _) = at_the_gate(&site, &fake, &["--write-guard"]);
    let port = free_port();

    asks_qa(&mut engine, &format!("http://localhost:{port}"));
    engine.until(|frame| frame["state"]["questions"][QUESTION]["kind"] == "qa");
    thread::sleep(Duration::from_secs(1));

    assert_eq!(tunnels_started(&site), Vec::<String>::new());
    assert!(!listens(port));
}
