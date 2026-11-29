//! Sign in from Jarvis (user-flow P5 Task 4, D6, D7, P5-R12): the engine's `tool.signIn`,
//! `tool.code` and `tool.cancel` on a `local` machine, against the fake `claude`
//! (`testkit`'s `fake-claude`, whose `auth login` prints C1's lines and reads the pasted code)
//! and a stub `gh` (below, its sign-in lines C2's, as `e2e-app/support.mjs`'s `ghLoginLines`),
//! never a real sign-in.
//!
//! Each engine runs with the site's temp `HOME`, `CLAUDE_CONFIG_DIR` and a `PATH` of an empty
//! folder. Every wait is bounded. Unix only: the stub is an `sh` script.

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

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use testkit::proc::script;

/// The one-time code the stub `gh` shows (C2's shape).
const GH_CODE: &str = "1A2B-3C4D";

/// The device address gh names (C2).
const GH_DEVICE_URL: &str = "https://github.com/login/device";

/// Who the stub `gh` signs in as.
const GH_LOGIN: &str = "tester";

/// The account the fake `claude` signs in as (`fake-claude`'s default).
const CLAUDE_EMAIL: &str = "tester@example.com";

/// The stub `gh` of this file: signed out until its sign-in ends; `auth login` prints C2's
/// two lines on stderr and polls (bounded) until the site's `gh-approved` file is there, as
/// the user's browser would approve it, then "✓ Logged in as tester", exit 0; past the bound
/// it fails as an expired code does. Each call's argv goes to `gh-calls.log`. It writes
/// nothing outside the site's own files (no `.gitconfig`).
const GH: &str = r#"#!/bin/sh
site=${0%/*}/..
printf '%s\n' "$*" >> "$site/gh-calls.log"
case "$1 $2" in
  "--version "*) echo "gh version 2.98.0 (2026-08-20)" ;;
  "auth status")
    if [ -e "$site/gh-signed-in" ]; then
      echo "github.com"; echo "  ✓ Logged in to github.com account tester (keyring)"
    else
      echo "You are not logged into any GitHub hosts. To log in, run: gh auth login" >&2; exit 1
    fi ;;
  "auth token")
    if [ -e "$site/gh-signed-in" ]; then echo "gho_acme_fake_token"; else exit 1; fi ;;
  "auth login")
    echo "! First copy your one-time code: 1A2B-3C4D" >&2
    echo "Open this URL to continue in your web browser: https://github.com/login/device" >&2
    n=0
    while [ ! -e "$site/gh-approved" ]; do
      if [ $n -ge 600 ]; then
        echo "failed to authenticate via web browser: context deadline exceeded" >&2; exit 1
      fi
      n=$((n + 1)); /bin/sleep 0.1
    done
    : > "$site/gh-signed-in"
    echo "✓ Configured git protocol" >&2
    echo "✓ Logged in as tester" >&2 ;;
  *) exit 1 ;;
esac
"#;

/// The site's engine with its local machine set to the fake `claude` (signed out) and the
/// stub `gh` (signed out), `agents` as given, once the machine is `ok` and probed; and the
/// machine's name.
fn engine(
    site: &common::Site,
    agents: bool,
) -> (common::Engine, testkit::github::FakeGithub, Value) {
    script(&site.path("bin/gh"), GH);
    fs::write(site.claude_config().join("fake-signed-out"), "").unwrap();
    let github = common::fake();
    let mut engine = common::Engine::spawn(site, &github);
    let hello = engine.hello();
    let name = hello["hosts"][0]["name"].clone();
    let claude = testkit::claude::fake_claude().unwrap();
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": [{
        "name": name, "kind": {"type": "local"},
        "settings": {"claudePath": claude, "ghPath": site.path("bin/gh"),
                     "cloneRoots": [site.path("code")], "agents": agents}}]}));
    assert_eq!(engine.reply_to("hosts")["ok"], true);
    engine.current_once(|frame| {
        let host = &frame["hosts"][0];
        host["state"]["type"] == "ok"
            && host["probe"]["claude"]["path"] == json!(claude)
            && host["auth"]["claude"]["loggedIn"] == false
    });
    (engine, github, name)
}

/// The machine's action on `tool` in `frame`, or null.
fn action<'a>(frame: &'a Value, tool: &str) -> &'a Value {
    frame["hosts"][0]["actions"]
        .as_array()
        .and_then(|actions| actions.iter().find(|action| action["tool"] == tool))
        .unwrap_or(&Value::Null)
}

fn state_of(frame: &Value, tool: &str) -> String {
    action(frame, tool)["state"]["kind"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn sign_in(engine: &mut common::Engine, host: &Value, tool: &str, req: &str) -> Value {
    engine.send(&json!({"type": "tool.signIn", "req": req, "host": host, "tool": tool}));
    engine.reply_to(req)
}

/// The fake `claude`'s sign-in, once it waits for the code: the action and its address.
fn claude_waiting(engine: &mut common::Engine, host: &Value) -> (Value, String) {
    assert_eq!(sign_in(engine, host, "claude", "s")["ok"], true);
    let frame = engine.current_once(|frame| state_of(frame, "claude") == "waitsForCode");
    let action = action(&frame, "claude").clone();
    let url = action["url"].as_str().unwrap().to_owned();
    (action, url)
}

/// The `state` of a Claude sign-in address's query.
fn state_in(url: &str) -> String {
    url.split(['?', '&'])
        .find_map(|part| part.strip_prefix("state="))
        .unwrap()
        .to_owned()
}

/// The pid the fake `claude`'s sign-in wrote, once it did.
fn login_pid(site: &common::Site) -> u32 {
    let file = site.claude_config().join("fake-login.pid");
    let deadline = Instant::now() + common::WAIT;
    loop {
        if let Ok(text) = fs::read_to_string(&file)
            && let Ok(pid) = text.trim().parse()
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "the sign-in never started");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Whether process `pid` runs (a zombie does not).
fn runs(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
    })
}

/// D7, C2: gh's sign-in relays its one-time code and the device address at once, and runs
/// on (no paste: the user types the code in the browser).
#[test]
fn gh_sign_in_relays_its_one_time_code_and_url() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);

    assert_eq!(sign_in(&mut engine, &host, "gh", "s")["ok"], true);

    let frame = engine.current_once(|frame| {
        action(frame, "gh")["code"] == GH_CODE && action(frame, "gh")["url"] == GH_DEVICE_URL
    });
    let gh = action(&frame, "gh");
    assert_eq!(gh["kind"], "signIn");
    assert_eq!(gh["state"]["kind"], "running", "{gh}");
}

/// D7, C1: Claude's sign-in relays its address (`https://claude.ai/oauth/authorize?…`, with
/// no terminal escapes) and then waits for the code the page shows.
#[test]
fn claude_sign_in_relays_its_url() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);

    let (action, url) = claude_waiting(&mut engine, &host);

    assert!(
        url.starts_with("https://claude.ai/oauth/authorize?"),
        "{url}"
    );
    assert!(!url.contains('\u{1b}') && !url.contains('\u{7}'), "{url:?}");
    assert_eq!(action["kind"], "signIn");
    assert_eq!(action["code"], Value::Null);
    let tail = action["tail"].to_string();
    assert!(!tail.contains("\\u001b"), "no escapes in the tail: {tail}");
    // Final review C1: the HUD reads this same fact (`toolRows.test.ts`): the state
    // `waitsForCode` carries the address, so the row shows the Open button with the field.
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../fixtures/samples/tool-action-claude-waits.json"
    ))
    .unwrap();
    for key in ["url", "tail", "startedAt"] {
        sample[key] = action[key].clone();
    }
    assert_eq!(action, sample);
}

/// C1: the pasted `<code>#<state>` line reaches the sign-in's stdin, which ends it well.
#[test]
fn a_pasted_code_reaches_the_sign_in() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);
    let (_action, url) = claude_waiting(&mut engine, &host);

    let code = format!("pasted-code#{}", state_in(&url));
    engine.send(
        &json!({"type": "tool.code", "req": "c", "host": host, "tool": "claude",
                        "code": format!("  {code}\n")}),
    );

    assert_eq!(engine.reply_to("c")["ok"], true);
    let done = engine.current_once(|frame| state_of(frame, "claude") == "done");
    assert!(
        site.claude_config().join("fake-signed-in").is_file(),
        "{done}"
    );
    // A second paste has no sign-in to go to.
    engine.send(
        &json!({"type": "tool.code", "req": "c2", "host": host, "tool": "claude",
                        "code": code}),
    );
    assert_eq!(engine.reply_to("c2")["error"]["code"], "not_found");
    assert!(
        !engine.logged_line(|_| true).contains("pasted-code"),
        "the code is never logged"
    );
}

/// D6: a sign-in that ends `done` probes the machine again, so the row names the account at
/// once (C1: `claude auth status --json`'s `email`; C2: gh's login).
#[test]
fn a_done_sign_in_reads_the_account() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);
    let (_action, url) = claude_waiting(&mut engine, &host);
    engine.send(
        &json!({"type": "tool.code", "req": "c", "host": host, "tool": "claude",
                        "code": format!("pasted-code#{}", state_in(&url))}),
    );
    assert_eq!(engine.reply_to("c")["ok"], true);

    let frame = engine.current_once(|frame| {
        state_of(frame, "claude") == "done"
            && frame["hosts"][0]["auth"]["claude"]["account"] == CLAUDE_EMAIL
    });
    assert_eq!(frame["hosts"][0]["auth"]["claude"]["loggedIn"], true);

    assert_eq!(sign_in(&mut engine, &host, "gh", "g")["ok"], true);
    engine.current_once(|frame| action(frame, "gh")["code"] == GH_CODE);
    fs::write(site.path("gh-approved"), "").unwrap();
    engine.current_once(|frame| {
        state_of(frame, "gh") == "done" && frame["hosts"][0]["auth"]["gh"]["login"] == GH_LOGIN
    });
}

/// P5-R12: gh's sign-in is its own `auth login` with D7's flags, never `auth setup-git`, and
/// the machine's home has no `.gitconfig` after it ended `done`.
#[test]
fn a_gh_sign_in_runs_no_setup_git_and_writes_no_gitconfig() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);

    assert_eq!(sign_in(&mut engine, &host, "gh", "s")["ok"], true);
    engine.current_once(|frame| action(frame, "gh")["code"] == GH_CODE);
    fs::write(site.path("gh-approved"), "").unwrap();
    engine.current_once(|frame| state_of(frame, "gh") == "done");

    let calls = fs::read_to_string(site.path("gh-calls.log")).unwrap();
    assert!(
        calls.lines().any(|line| line
            == "auth login --hostname github.com --web --git-protocol https --skip-ssh-key \
                --scopes project"),
        "{calls}"
    );
    assert!(!calls.contains("setup-git"), "{calls}");
    assert!(!site.path("home/.gitconfig").exists());
}

/// Review Focus 3: an engine that goes while a sign-in waits for its code leaves no sign-in
/// process behind.
#[test]
fn an_engine_restart_leaves_no_sign_in_process() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);
    claude_waiting(&mut engine, &host);
    let pid = login_pid(&site);
    assert!(runs(pid));

    engine.close_stdin();

    let deadline = Instant::now() + common::WAIT;
    while runs(pid) {
        assert!(
            Instant::now() < deadline,
            "the sign-in {pid} outlived the engine"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

/// D6, Review Focus 3: a second Sign in of the same tool while one runs is `invalid`; the
/// other tool may sign in beside it.
#[test]
fn a_second_sign_in_while_one_runs_is_invalid() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);
    claude_waiting(&mut engine, &host);

    let again = sign_in(&mut engine, &host, "claude", "again");
    assert_eq!(again["ok"], false, "{again}");
    assert_eq!(again["error"]["code"], "invalid", "{again}");
    let install = {
        engine.send(&json!({"type": "tool.install", "req": "i", "host": host, "tool": "claude"}));
        engine.reply_to("i")
    };
    assert_eq!(install["error"]["code"], "invalid", "{install}");
    assert_eq!(sign_in(&mut engine, &host, "gh", "gh")["ok"], true);
}

/// Review Focus 1: a machine that is not ticked is signed in to nothing: the reply is
/// `invalid` and neither tool's sign-in ran.
#[test]
fn sign_in_on_an_unticked_machine_is_invalid() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, false);

    for tool in ["claude", "gh"] {
        let reply = sign_in(&mut engine, &host, tool, tool);
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    }
    thread::sleep(Duration::from_millis(300));
    let calls = fs::read_to_string(site.path("gh-calls.log")).unwrap_or_default();
    assert!(!calls.contains("auth login"), "{calls}");
    assert!(!site.claude_config().join("fake-login.pid").exists());
}

/// D7: `tool.code` with no sign-in waiting for a code is `not_found` (gh's waits for none),
/// and a code that is not one line of text is `invalid`.
#[test]
fn tool_code_is_not_found_with_no_code_wait() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);
    engine.send(
        &json!({"type": "tool.code", "req": "none", "host": host, "tool": "claude",
                        "code": "x#y"}),
    );
    assert_eq!(engine.reply_to("none")["error"]["code"], "not_found");

    assert_eq!(sign_in(&mut engine, &host, "gh", "s")["ok"], true);
    engine.current_once(|frame| action(frame, "gh")["code"] == GH_CODE);
    engine.send(
        &json!({"type": "tool.code", "req": "gh", "host": host, "tool": "gh",
                        "code": "x#y"}),
    );
    assert_eq!(engine.reply_to("gh")["error"]["code"], "not_found");

    claude_waiting(&mut engine, &host);
    engine.send(
        &json!({"type": "tool.code", "req": "two", "host": host, "tool": "claude",
                        "code": "x#y\nz"}),
    );
    let two = engine.reply_to("two");
    assert_eq!(two["error"]["code"], "invalid", "{two}");
    assert!(!two.to_string().contains("x#y"), "{two}");
}

/// Task 3's carry: `tool.cancel` stops a sign-in too: it reads `failed`, "cancelled", once its
/// process is gone, and a new one may start after that.
#[test]
fn tool_cancel_stops_a_sign_in() {
    let site = common::Site::new();
    let (mut engine, _github, host) = engine(&site, true);
    claude_waiting(&mut engine, &host);
    let pid = login_pid(&site);

    engine.send(&json!({"type": "tool.cancel", "req": "c", "host": host, "tool": "claude"}));

    assert_eq!(engine.reply_to("c")["ok"], true);
    let cancelled = engine.current_once(|frame| state_of(frame, "claude") == "failed");
    assert_eq!(action(&cancelled, "claude")["state"]["reason"], "cancelled");
    assert!(!runs(pid), "the sign-in {pid} still runs");
    assert!(!Path::new(&site.claude_config().join("fake-signed-in")).exists());
    assert_eq!(sign_in(&mut engine, &host, "claude", "again")["ok"], true);
}
