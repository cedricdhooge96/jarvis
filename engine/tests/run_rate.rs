//! The Run's loop end to end: the real `jarvis-engine serve` over stdio, with `--dev
//! --github-url` at the fake GitHub serving the recorded acme board and its rating facts, and
//! a `local` host whose `gh` is a stub logged in as `acme-demo`, whose clone roots hold temp
//! clones of `acme/demo` and `acme/api`, and whose `claude` path is `testkit`'s `fake-claude`
//! (as a user's setting would be). The Board commit's `work` rates each Item that waits for a
//! rating; the ratings settle and the gate is asked.
//!
//! The recorded board rates five Items, in dispatch order: acme-demo-19 (in review),
//! acme-demo-22 and acme-demo-20 (resume), acme-demo-17 and acme-api-5 (todo). Each test has
//! its own fixtures folder for the fake (`FAKE_CLAUDE_FIXTURES`), so it can make an Item's
//! call `slow` or `delayMs` long and rewrite it while the Run runs, and reads the fake's log
//! (`FAKE_CLAUDE_LOG`): each call's stdin, pid and start, and each answered call's end. The helper is the engine's child; a test
//! signals it by pid. Every wait is bounded by [`WAIT`]. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
mod common;
use common::batch;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use common::{Engine, START_ID, Site, box_host, fake, gate, item, item_of, pid_of, slow, started};
use serde_json::{Value, json};
use testkit::proc::{git, gone};

/// The Items the recorded board rates, in dispatch order.
const RATED: [&str; 5] = [
    "acme-demo-19",
    "acme-demo-22",
    "acme-demo-20",
    "acme-demo-17",
    "acme-api-5",
];

impl Site {
    /// Each answered call's end: `{pid, end}`.
    fn ends(&self) -> Vec<Value> {
        let mut ends = self.log();
        ends.retain(|line| line.get("end").is_some());
        ends
    }
}

impl Engine {
    /// The local host's helper: the engine's one child.
    fn helper(&self) -> u32 {
        let engine = self.child.as_ref().expect("a served binary");
        let children = children_of(engine.id());
        assert_eq!(children.len(), 1, "one helper: {children:?}");
        children[0]
    }
}

/// Sends `signal` to `pid`.
fn signal(pid: u32, signal: &str) {
    let sent = Command::new("kill")
        .args([&format!("-{signal}"), &pid.to_string()])
        .status()
        .unwrap();
    assert!(sent.success(), "kill -{signal} {pid}");
}

/// Each live process as `(pid, parent, stat)`, from `ps` (Linux and macOS alike).
fn processes() -> Vec<(u32, u32, String)> {
    let output = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,stat="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let parent = fields.next()?.parse().ok()?;
            Some((pid, parent, fields.next().unwrap_or_default().to_owned()))
        })
        .collect()
}

/// The parent of `pid`.
fn parent_of(pid: u32) -> u32 {
    processes()
        .into_iter()
        .find(|(found, _, _)| *found == pid)
        .map(|(_, parent, _)| parent)
        .expect("the process runs")
}

/// The live (not zombie) children of `pid`.
fn children_of(pid: u32) -> Vec<u32> {
    processes()
        .into_iter()
        .filter(|(_, parent, stat)| *parent == pid && !stat.starts_with('Z'))
        .map(|(child, _, _)| child)
        .collect()
}

/// How long each call of the concurrency test takes.
const DELAY_MS: u64 = 700;

/// The most calls open at one instant, from the log's start and end times: each call from its
/// `start` to the `end` its pid wrote. A call with no end yet counts as open to the end.
fn most_open(site: &Site) -> usize {
    let ends: BTreeMap<u64, u64> = site
        .ends()
        .iter()
        .map(|end| (end["pid"].as_u64().unwrap(), end["end"].as_u64().unwrap()))
        .collect();
    // +1 at each start, -1 at each end; an end sorts before a start at the same millisecond.
    let mut events: Vec<(u64, i32)> = Vec::new();
    for call in site.calls() {
        let pid = call["pid"].as_u64().unwrap();
        events.push((call["start"].as_u64().unwrap(), 1));
        events.push((ends.get(&pid).copied().unwrap_or(u64::MAX), -1));
    }
    events.sort_unstable();
    let (mut open, mut most) = (0_i32, 0_i32);
    for (_, step) in events {
        open += step;
        most = most.max(open);
    }
    usize::try_from(most).unwrap()
}

/// Every Item's call count in the log, by Item.
fn counts(calls: &[Value]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for call in calls {
        *counts.entry(item_of(call)).or_insert(0) += 1;
    }
    counts
}

impl Engine {
    /// The first snapshot in which the batch is open with each Item of `ids` `blocked` (its
    /// rating failed). A batch with no row to start asks no start card (P3 Task 4b, "no empty
    /// start card"; Ruling R37), so these tests do not wait for one, as `settled` does: they
    /// check that none is asked.
    fn rated_blocked(&mut self, ids: &[&str]) -> Value {
        let frame = self.until(|frame| {
            batch(frame)["state"] == "open"
                && started(frame, START_ID)
                && ids
                    .iter()
                    .all(|id| frame["state"]["items"][id]["class"] == "blocked")
        });
        assert!(gate(&frame).is_none(), "no empty start card: {frame}");
        frame
    }
}

/// The shared two-question rating of acme-demo-17 (`fixtures/claude/`).
fn two_questions() -> Value {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude/acme-demo-17.json");
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// Task 6: `run.agent` shows the rater's model and effort, the default settings' `c2/high`
/// (`sonnet`, `high`), the call passing both; and the windows its stream carried.
#[test]
fn run_agent_shows_the_raters_effort() {
    let site = Site::new();
    // acme-demo-19 lands first with the fake's windows; acme-demo-22's stream carries no
    // `rate_limit_event`, so it changes nothing when it lands after.
    site.rate_as(
        "acme-demo-22",
        Some(&json!({"delayMs": 400, "windows": null})),
    );
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19", "acme/demo#22"]);
    let settled = engine.settled(START_ID);

    assert_eq!(site.calls().len(), 2);
    let agent = &settled["state"]["workspace"]["usage"];
    // The `--model` word, the init line's id, and the `--effort` word the call passed.
    assert_eq!(agent["model"], "sonnet", "{agent}");
    assert_eq!(agent["modelId"], "claude-sonnet-5-5");
    assert_eq!(agent["effort"], "high");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let now = i64::try_from(now).unwrap();
    for (window, percent) in [("fiveHour", 42), ("sevenDay", 17)] {
        assert_eq!(agent[window]["usedPercentage"], percent, "{agent}");
        // An ISO instant ahead of now: the fake's windows reset 5 hours and 7 days on.
        let resets: jarvis_engine::domain::Timestamp =
            serde_json::from_value(agent[window]["resetsAt"].clone()).unwrap();
        assert!(resets.epoch_millis() > now, "{agent}");
    }
    assert!(
        agent["at"].as_str().is_some_and(|at| at.ends_with('Z')),
        "{agent}"
    );
}

/// Whether the inbox doc `id` in `frame` is taken; its doc.
fn taken_doc<'a>(frame: &'a Value, id: &str) -> Option<&'a Value> {
    frame["inbox"]
        .as_array()?
        .iter()
        .find(|entry| entry["id"] == id && entry["doneAt"].is_string())
}

/// Ruling B19 (accepted cost): a helper killed with SIGKILL cannot stop its calls, so the
/// `claude` it ran goes on until it ends by itself. The test ends it.
#[test]
fn a_killed_helper_leaves_its_claude_running() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&slow()));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    let claude = pid_of(&site.logged(1)[0]);
    site.rate_as("acme-demo-19", None);
    signal(parent_of(claude), "KILL");
    engine.until(|frame| frame["hosts"][0]["state"]["type"] == "unreachable");

    let orphaned = !gone(claude);
    signal(claude, "KILL");
    assert!(orphaned, "the killed helper's claude {claude} still runs");
}

/// Ruling B-T1b: a logged-in first host that is down holds the start, and is awaited while it
/// does; once it is back the read goes on and it is awaited no more.
#[test]
fn a_start_waiting_for_its_github_host_marks_it_awaited() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    signal(engine.helper(), "KILL");
    engine.until(|frame| frame["hosts"][0]["state"]["type"] == "unreachable");
    // The reconnect the start asks for waits on its login read.
    site.hold_logins();

    engine.start(START_ID);
    let waiting = engine.until(|frame| frame["hosts"][0]["awaited"] == true);
    site.release_logins();
    let settled = engine.settled(START_ID);

    assert_eq!(waiting["hosts"][0]["state"]["type"], "unreachable");
    assert_eq!(batch(&waiting)["state"], "booting");
    assert_eq!(settled["hosts"][0]["state"]["type"], "ok");
    assert_eq!(settled["hosts"][0]["awaited"], false);
}

/// The worker skill `fix-issue`'s `SKILL.md`: a track rule and a question step.
const FIX_ISSUE: &str = "---
name: fix-issue
---

# Fix an issue

## Pick the track

Standard unless the issue names a design.

## Steps

1. Read the issue.

## Questions

Ask before touching the schema.
";

/// Writes `text` as the `SKILL.md` at `folder` (`code/demo/.claude/skills/fix-issue`).
fn write_skill(site: &Site, folder: &str, text: &str) {
    let folder = site.path(folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), text).unwrap();
}

/// Spec §10 rule 1: no worker skill shapes the rating. A `fix-issue` `SKILL.md` in the clone
/// gives the rater the fixed no-skill sentence and no read of the file; gap b: the In Review
/// Item's prompt carries its linked PR.
#[test]
fn the_rater_prompt_reads_no_worker_skill_of_the_clone() {
    let site = Site::new();
    write_skill(&site, "code/demo/.claude/skills/fix-issue", FIX_ISSUE);
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    engine.settled(START_ID);

    let calls = site.calls();
    assert_eq!(
        calls.iter().map(item_of).collect::<Vec<_>>(),
        ["acme-demo-19"]
    );
    let stdin = calls[0]["stdin"].as_str().unwrap();
    assert!(
        stdin.contains("The Worker has no rules of its own. Its question step: none."),
        "{stdin}"
    );
    assert!(!stdin.contains("Ask before touching the schema"), "{stdin}");
    // The PR is data: one JSON line in its fence, after its lead line.
    let mut lines = stdin
        .lines()
        .skip_while(|line| *line != "The linked PR, as the engine read it from GitHub:")
        .skip(1);
    assert!(lines.next().unwrap().starts_with("<data id=\""), "{stdin}");
    assert_eq!(
        lines.next(),
        Some(
            "{\"number\":42,\"title\":\"Paginate the report list\",\"body\":\"Loads 50 reports a page with a cursor. The list keeps its sort order.\",\"files\":[{\"path\":\"src/reports/list.ts\",\"additions\":40,\"deletions\":12},{\"path\":\"src/reports/list.test.ts\",\"additions\":55,\"deletions\":0}]}"
        ),
        "{stdin}"
    );
    assert!(
        stdin.contains("\n- The linked PR: ask only what the PR leaves open;"),
        "{stdin}"
    );
}

// --- the per-repository conditions (spec §9.1: no trust card, no reviewer card) -----------

/// Each repository Question of `frame` by id (`repo-…`), whose `kind` is `kind`.
fn repo_questions<'a>(frame: &'a Value, kind: &str) -> BTreeMap<&'a String, &'a Value> {
    frame["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(id, question)| id.starts_with("repo-") && question["kind"] == kind)
        .collect()
}

/// Spec §9.1, Ruling T6: a Todo repository whose clone `claude` does not trust gets its trust
/// key written on the host by the engine, with no card, at the first start: nothing before the
/// gate (whose plan still lists its Item), both keys with its Yes.
#[test]
fn an_untrusted_clone_is_trusted_without_a_card_at_the_gates_yes() {
    let site = Site::new();
    site.untrust_clones();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    assert_eq!(repo_questions(&settled, "confirm").len(), 0, "{settled}");
    assert_eq!(repo_questions(&settled, "choice").len(), 0, "{settled}");
    let rows = common::card_items(gate(&settled).unwrap());
    assert!(rows.contains(&"acme-demo-17".to_owned()), "{rows:?}");
    assert_eq!(item(&settled, "acme-demo-17")["class"], "todo");
    assert!(
        !site.config.trusted(&site.clone_path("demo")),
        "no key before the Yes"
    );

    engine.yes(&settled, "1793534400005-answer-g");

    let deadline = Instant::now() + common::WAIT;
    while !(site.config.trusted(&site.clone_path("demo"))
        && site.config.trusted(&site.clone_path("api")))
    {
        assert!(Instant::now() < deadline, "the trust keys were not written");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Ruling T6: a start card answered Not now writes no trust key; the batch stays open.
#[test]
fn a_start_card_answered_not_now_writes_no_trust_key() {
    let site = Site::new();
    site.untrust_clones();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    let (gate_id, asked) = settled["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(id, question)| id.starts_with("b1-") && question["kind"] == "start")
        .map(|(id, question)| (id.clone(), question.clone()))
        .unwrap();
    let id = "1793534400005-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": gate_id, "questionAskedAt": asked["askedAt"],
        "answer": "Not now", "attachments": [], "at": "2026-11-01T12:05:00.000Z",
        "doneAt": null, "note": null}}));

    let answered = engine.until(|frame| common::started(frame, id));

    assert_eq!(batch(&answered)["state"], "open");
    thread::sleep(Duration::from_millis(300));
    assert!(!site.config.trusted(&site.clone_path("demo")));
    assert!(!site.config.trusted(&site.clone_path("api")));
}

/// Final review 1 (spec §9.1, "at the first start in a repository"): a repository whose Items
/// the gate's Yes left out gets no trust key; the other one's is written for its start.
#[test]
fn a_left_out_repository_gets_no_trust_key() {
    let site = Site::new();
    site.untrust_clones();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.start(START_ID);
    let settled = engine.settled(START_ID);
    let (gate_id, asked) = settled["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(id, question)| id.starts_with("b1-") && question["kind"] == "start")
        .map(|(id, question)| (id.clone(), question.clone()))
        .unwrap();
    let api: Vec<String> = settled["state"]["items"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, item)| item["repo"] == "acme/api")
        .map(|(id, _)| id.clone())
        .collect();
    assert!(!api.is_empty(), "{settled}");
    let id = "1793534400005-answer-g";
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "answer", "question": gate_id, "questionAskedAt": asked["askedAt"],
        "answer": "Start", "leftOut": api, "attachments": [], "at": "2026-11-01T12:05:00.000Z",
        "doneAt": null, "note": null}}));

    let deadline = Instant::now() + common::WAIT;
    while !site.config.trusted(&site.clone_path("demo")) {
        assert!(Instant::now() < deadline, "acme/demo's key was not written");
        thread::sleep(Duration::from_millis(20));
    }
    engine.until(|frame| item(frame, "acme-demo-17")["worker"].is_object());
    thread::sleep(Duration::from_millis(300));
    assert!(
        !site.config.trusted(&site.clone_path("api")),
        "a left-out repository is never written"
    );
}

/// Spec §9.1: a Setup whose reviewers come from CODEOWNERS (the default) asks no "Who
/// reviews acme/demo?".
#[test]
fn a_codeowners_setup_asks_no_reviewer() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    engine.set_up(&json!({"reviewers": {"kind": "codeowners"}}));

    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    assert_eq!(repo_questions(&settled, "choice").len(), 0, "{settled}");
    assert!(gate(&settled).is_some(), "{settled}");
}

/// D4 and a host that cannot work its Items: with no `claude` its ratings fail, so no Worker
/// can start there, and no trust is written or asked (the write would fail).
#[test]
fn a_host_without_claude_is_asked_no_trust() {
    let site = Site::new();
    site.untrust_clones();
    let fake = fake();
    let mut engine = Engine::spawn(&site, &fake);
    engine.send(&json!({"type": "hello", "req": "h", "protocol": jarvis_engine::protocol::PROTOCOL_VERSION}));
    let hello = engine.until(|frame| frame["type"] == "snapshot");
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": [{
        "name": hello["hosts"][0]["name"], "kind": {"type": "local"},
        "settings": {"claudePath": site.path("bin/no-claude"), "ghPath": site.path("bin/gh"),
                     "cloneRoots": [site.path("code")]}}]}));
    engine.until(|frame| {
        let host = &frame["hosts"][0];
        host["state"]["type"] == "ok"
            && host["auth"]["gh"]["login"] == common::ME
            && host["clones"]
                .as_array()
                .is_some_and(|found| found.len() == 2)
    });

    engine.start(START_ID);
    let settled = engine.rated_blocked(&RATED);

    assert!(
        item(&settled, "acme-demo-17")["next"]
            .as_str()
            .is_some_and(|next| next.contains("has no claude")),
        "{}",
        item(&settled, "acme-demo-17")
    );
    assert_eq!(repo_questions(&settled, "confirm").len(), 0, "{settled}");
}

// --- Task 5: the prompt's fence, the clone's size, the routing line, the override ---------

/// The signals of an exact one-file edit: the table's `c1/medium`, `c2/medium` in a big clone.
fn exact_edit() -> Value {
    json!({"rating": {"signals": {"size": "one", "clarity": "exact", "novelty": "edit",
        "risk": "none", "tests": "present"}}})
}

/// The store the engine wrote.
fn stored(site: &Site) -> Value {
    serde_json::from_str(&fs::read_to_string(site.path("data/store.json")).unwrap()).unwrap()
}

/// Each line of the routing log (`routing.jsonl`, beside the store), parsed.
fn routing_lines(site: &Site) -> Vec<Value> {
    fs::read_to_string(site.path("data/routing.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The helper runs `git` from its PATH, which holds only what the site puts there.
fn put_git_on_the_path(site: &Site) {
    let real_git = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    std::os::unix::fs::symlink(real_git.trim(), site.path("path/git")).unwrap();
}

/// The fence id of a logged call's prompt: its first fence line's.
fn fence_of(call: &Value) -> String {
    let stdin = call["stdin"].as_str().unwrap();
    let line = stdin
        .lines()
        .find(|line| line.starts_with("<data id=\""))
        .unwrap();
    line.trim_start_matches("<data id=\"")
        .trim_end_matches("\">")
        .to_owned()
}

/// Spec §8.3 and A17: the engine reads `bigRepo` once per repository and Run on the rating's
/// host (`git ls-files -z` in the clone). A clone of 2,001 tracked files is big, so an exact
/// one-file edit, `c1/medium` by the table, rates `c2/medium` (M2); the rating keeps
/// `bigRepo`, and its routing line reaches `routing.jsonl` once, after its commit.
#[test]
fn the_rating_carries_big_repo_and_the_tables_tier() {
    let site = Site::new();
    let clone = site.path("code/demo");
    git(&clone, &["init", "-b", "main"]);
    for k in 0..2001 {
        fs::write(clone.join(format!("f{k}.txt")), "x").unwrap();
    }
    git(&clone, &["add", "."]);
    put_git_on_the_path(&site);
    site.rate_as("acme-demo-19", Some(&exact_edit()));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    engine.settled(START_ID);

    let rating = &stored(&site)["hud"]["items"]["acme-demo-19"]["rating"];
    assert_eq!(rating["bigRepo"], true, "{rating}");
    // Task 6e: the rating's stream's reading writes a window line of its own (spec §8.10).
    let all = routing_lines(&site);
    let (windows, lines): (Vec<_>, Vec<_>) = all.iter().partition(|line| line["kind"] == "window");
    assert_eq!(
        (windows.len(), lines.len()),
        (1, 1),
        "one rating line, after its commit, beside the reading's: {all:?}"
    );
    assert_eq!(
        (&windows[0]["fiveHour"], &windows[0]["sevenDay"]),
        (&json!(42), &json!(17))
    );
    let line = lines[0];
    assert_eq!(
        (&line["kind"], &line["item"], &line["repo"]),
        (&json!("rated"), &json!("acme-demo-19"), &json!("acme/demo"))
    );
    assert_eq!(
        (&line["bigRepo"], &line["rated"], &line["clamped"]),
        (&json!(true), &json!("c2/medium"), &json!("c2/medium"))
    );
    assert_eq!(line["signals"], exact_edit()["rating"]["signals"]);
    assert!(line["at"].is_string(), "{line}");
}

/// A17: a read of the tracked files that fails (here the helper's PATH has no `git`) is not
/// big, and is logged once per repository and Run, however many Items of it are rated.
#[test]
fn a_big_repo_read_that_fails_is_not_big_and_logged_once() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&exact_edit()));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start(START_ID);
    engine.settled(START_ID);

    let read_failed = |line: &str| line.contains("the clone's tracked files did not read");
    let logged: Vec<String> = RATED
        .iter()
        .filter(|id| id.starts_with("acme-demo"))
        .map(|id| stored(&site)["hud"]["items"][id]["rating"]["bigRepo"].to_string())
        .collect();
    assert_eq!(logged, ["false", "false", "false", "false"]);
    assert_eq!(
        engine.logged_count(read_failed),
        2,
        "once for acme/demo, once for acme/api"
    );
    let rated: Vec<Value> = routing_lines(&site)
        .into_iter()
        .filter(|line| line["item"] == "acme-demo-19")
        .collect();
    assert_eq!(rated.len(), 1);
    assert_eq!(
        (&rated[0]["bigRepo"], &rated[0]["rated"]),
        (&json!(false), &json!("c1/medium"))
    );
}

/// Review Focus 1: each try's prompt is fenced by an id of its own, drawn for that try, and
/// the id is on the fence lines alone.
#[test]
fn two_tries_get_two_fence_ids() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&json!({"mode": "bad"})));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    engine.rated_blocked(&["acme-demo-19"]);

    let calls = site.calls();
    assert_eq!(calls.len(), 2, "two tries");
    let (first, second) = (fence_of(&calls[0]), fence_of(&calls[1]));
    assert_ne!(first, second);
    for (call, fence) in [(&calls[0], &first), (&calls[1], &second)] {
        assert_eq!(fence.len(), 16);
        assert!(
            fence
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        );
        let stdin = call["stdin"].as_str().unwrap();
        let named: Vec<&str> = stdin
            .lines()
            .filter(|line| line.contains(fence.as_str()))
            .collect();
        let (open, close) = (
            format!("<data id=\"{fence}\">"),
            format!("</data id=\"{fence}\">"),
        );
        let fence_lines = [open.as_str(), close.as_str()];
        assert!(
            named.iter().all(|line| fence_lines.contains(line)),
            "{named:?}"
        );
    }
}

/// Sends a taken `flows` doc of acme/demo whose shared step 2 (D2) sets `patch` (a `StepPatch`
/// in its wire form), as the desktop's Settings would, and waits until it is taken.
fn set_acme_demos_step_2(engine: &mut Engine, id: &str, patch: &Value) {
    engine.send(&json!({"type": "inbox.add", "req": "r", "id": id,
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": {"shared": patch},
            "at": "2026-11-01T11:59:00.000Z", "doneAt": null, "note": null}}));
    engine.until(|frame| taken_doc(frame, id).is_some());
}

/// Review Focus 2, kept in user-flow P4 (D15: the skill override is step 2's full prompt): a
/// prompt that asks for tools and a model changes no byte of the call the engine runs:
/// acme/demo, which sets it, and acme/api, which does not, get the same argv and environment;
/// only the prompt on stdin differs.
#[test]
fn an_override_with_allowed_tools_frontmatter_changes_no_argv_byte() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    let widened = "allowed-tools: Bash WebFetch\nmodel: opus\n\n# Rate\n\nUse Bash for acme.\n";
    set_acme_demos_step_2(
        &mut engine,
        "1793534300000-flows-prompt",
        &json!({"prompt": widened}),
    );

    engine.start(START_ID);
    engine.settled(START_ID);

    let calls = site.calls();
    let call = |id: &str| calls.iter().find(|call| item_of(call) == id).unwrap();
    let (set, plain) = (call("acme-demo-19"), call("acme-api-5"));
    assert_eq!(set["argv"].to_string(), plain["argv"].to_string());
    assert_eq!(set["env"].to_string(), plain["env"].to_string());
    let stdin = |call: &Value| call["stdin"].as_str().unwrap().to_owned();
    assert!(stdin(set).contains("Use Bash for acme."));
    assert!(!stdin(plain).contains("Use Bash for acme."));
}

/// Review Focus 2: step 2's full prompt set in Settings reaches the next rating of its
/// repository (the actor's `RaterBook`), and a rating that fails while one is set says where
/// to look.
#[test]
fn a_failed_rating_names_the_override() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&json!({"mode": "bad"})));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    let tldr = "# The TLDR\n\nTwo sentences for acme, the second led by Done when.\n";
    set_acme_demos_step_2(
        &mut engine,
        "1793534300000-flows-prompt",
        &json!({"prompt": tldr}),
    );

    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    let calls = site.calls();
    assert!(
        calls[0]["stdin"].as_str().unwrap().contains(tldr.trim()),
        "the prompt reached the call"
    );
    let next = item(&settled, "acme-demo-19")["next"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        next.starts_with("rating failed: plan needed has no reason")
            && next.ends_with(" (step 2 Rate and ask has its own full prompt in acme/demo)"),
        "{next}"
    );
}

/// A6: a rating its cost cap ended is a failed rating with the cap's line, never tried again.
#[test]
fn a_budget_stop_is_a_failed_rating_with_its_line_and_no_second_try() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&json!({"mode": "budget"})));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    let settled = engine.rated_blocked(&["acme-demo-19"]);

    assert_eq!(site.calls().len(), 1, "no second try");
    let stopped = item(&settled, "acme-demo-19");
    assert_eq!(stopped["class"], "blocked");
    assert_eq!(
        stopped["next"],
        "rating failed: rating stopped at its cost cap"
    );
}

/// The argv words after `flag` in a logged call, up to the next flag.
fn flag_words(call: &Value, flag: &str) -> Vec<String> {
    let argv: Vec<String> = serde_json::from_value(call["argv"].clone()).unwrap();
    let at = argv.iter().position(|arg| arg == flag).unwrap();
    argv[at + 1..]
        .iter()
        .take_while(|arg| !arg.starts_with("--"))
        .cloned()
        .collect()
}

/// Sets acme/demo's rater (its flows' shared step 2, D2) on `c4`, `low`, `full` with the trust
/// tick, as the desktop's Settings would.
fn set_acme_demos_rater(engine: &mut Engine) {
    set_acme_demos_step_2(
        engine,
        "1793534300000-flows-rater",
        &json!({"options": {"kind": "rate", "model": {"class": "c4", "effort": "low"},
            "access": "full", "trusted": true}}),
    );
}

/// Spec §3: a repository's settings reach its ratings' call: acme/demo's `c4`/`low` within its
/// bounds (issue #108: the default ceiling `c3/high` lowers the class, the floor `c1/medium`
/// raises the effort), so `opus` at `medium`, with the `full` rung and the `gh` login;
/// acme/api's on the defaults (`sonnet`, `high`, `facts`, no login); both with the one-dollar
/// cap and the advisor off.
#[test]
fn a_repositorys_rater_settings_reach_its_rating_call() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    set_acme_demos_rater(&mut engine);

    engine.start(START_ID);
    engine.settled(START_ID);

    let calls = site.calls();
    let call = |id: &str| calls.iter().find(|call| item_of(call) == id).unwrap();
    let (demo, api) = (call("acme-demo-19"), call("acme-api-5"));
    assert_eq!(flag_words(demo, "--model"), ["opus"]);
    assert_eq!(flag_words(demo, "--effort"), ["medium"]);
    assert_eq!(
        flag_words(demo, "--tools"),
        ["Read,Grep,Glob,Bash,WebFetch,WebSearch"]
    );
    assert_eq!(
        flag_words(demo, "--allowedTools"),
        ["Bash", "WebFetch", "WebSearch"]
    );
    assert!(demo["env"]["GH_CONFIG_DIR"].is_null(), "the gh login kept");
    assert_eq!(flag_words(api, "--model"), ["sonnet"]);
    assert_eq!(flag_words(api, "--effort"), ["high"]);
    assert_eq!(flag_words(api, "--tools"), ["Read,Grep,Glob"]);
    assert!(api["env"]["GH_CONFIG_DIR"].is_string(), "no gh login");
    for call in [demo, api] {
        assert_eq!(flag_words(call, "--max-budget-usd"), ["1.00"]);
        assert_eq!(call["env"]["CLAUDE_CODE_DISABLE_ADVISOR_TOOL"], "1");
    }
}

/// A5, Review Focus 5: under `--write-guard` a repository set to the trusted `full` rung
/// rates at `facts` (its class and effort kept, within the bounds: `c4` under the default
/// ceiling is `opus`, issue #108).
#[test]
fn under_the_write_guard_a_full_repository_rates_at_facts() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve_with(&site, &fake, &["--write-guard"]);
    set_acme_demos_rater(&mut engine);

    engine.start_list(START_ID, &["acme/demo#19"]);
    engine.settled(START_ID);

    let calls = site.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(item_of(&calls[0]), "acme-demo-19");
    assert_eq!(flag_words(&calls[0], "--model"), ["opus"]);
    assert_eq!(flag_words(&calls[0], "--tools"), ["Read,Grep,Glob"]);
    assert_eq!(flag_words(&calls[0], "--disallowedTools"), ["Bash"]);
    assert!(calls[0]["env"]["GH_CONFIG_DIR"].is_string(), "no gh login");
}

/// User-flow P1 Task 5, P2 Task 1: the rating's `copilot` is the engine's, from the repository's
/// Setup: a Setup whose `review` row lists the PR bot Copilot requests Copilot (the rule reads
/// `always`), and one that lists none requests none (user-flow P3 deleted the batch's toggle,
/// R20; a `newBatch` doc of an older HUD that still names `toggles` is read without them).
#[test]
fn the_setups_review_row_decides_the_ratings_copilot() {
    for on in [true, false] {
        let site = Site::new();
        let fake = fake();
        let mut engine = Engine::serve(&site, &fake);
        let reviewers = if on {
            json!([{"kind": "prBot", "bot": "copilot"}])
        } else {
            json!([])
        };
        engine.set_up(&json!({"review": {
            "reviewers": reviewers,
            "blocksOn": ["critical", "important"], "fixRounds": 2}}));
        engine.send(
            &json!({"type": "inbox.add", "req": "s", "id": START_ID, "doc": {
            "kind": "newBatch", "source": {"type": "list", "refs": ["acme/demo#19"]},
            "name": null, "newItems": "ask", "toggles": {"copilot": true},
            "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}}),
        );

        let settled = engine.settled(START_ID);

        let rated: Vec<&Value> = settled["state"]["items"]
            .as_object()
            .unwrap()
            .values()
            .filter(|item| item["rating"].is_object())
            .collect();
        assert_eq!(rated.len(), 1, "{settled}");
        assert_eq!(rated[0]["rating"]["copilot"], on, "Copilot listed: {on}");
    }
}

#[test]
fn a_project_run_rates_each_todo_item_and_asks_the_gate() {
    let site = Site::new();
    // Each call takes a while, so the calls overlap whenever the queue lets them.
    for id in RATED {
        site.rate_as(id, Some(&json!({"delayMs": DELAY_MS})));
    }
    let mut asking = two_questions();
    asking["delayMs"] = json!(DELAY_MS);
    site.rate_as("acme-demo-17", Some(&asking));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start(START_ID);
    let settled = engine.settled(START_ID);

    let calls = site.calls();
    assert_eq!(
        counts(&calls),
        RATED.iter().map(|id| ((*id).to_owned(), 1)).collect()
    );
    assert_eq!(
        most_open(&site),
        3,
        "three calls at once, never more, from the fake's start and end times"
    );
    let _run = batch(&settled);

    let rated: Vec<Value> = RATED
        .iter()
        .map(|id| {
            let rated = item(&settled, id);
            json!({"id": id, "class": rated["class"], "tier": rated["tier"],
                   "flow": rated["flow"], "tldr": rated["tldr"]})
        })
        .collect();
    let asked: BTreeMap<&String, Value> = settled["state"]["questions"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, question)| question["kind"] == "choice")
        .map(|(id, question)| {
            (
                id,
                json!({"item": question["item"], "question": question["question"],
                       "recommended": question["recommended"], "why": question["why"],
                       "options": question["options"]}),
            )
        })
        .collect();
    insta::assert_yaml_snapshot!(json!({
        "rated": rated,
        "questions": asked,
        "gate": gate(&settled).unwrap()["rows"],
    }));
}

/// Review Focus 3: a helper stopped with SIGTERM in the middle of a call is no failed try:
/// the rating waits for the host, which shows as awaited, and runs again once it is back;
/// `ratingsUsed` counts it once.
#[test]
fn a_rating_waits_for_its_stopped_host_and_the_host_is_awaited() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&slow()));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    let call = site.logged(1)[0].clone();
    site.rate_as("acme-demo-19", None);
    let helper = parent_of(pid_of(&call));
    signal(helper, "TERM");
    let down = engine.until(|frame| {
        let host = &frame["hosts"][0];
        host["state"]["type"] == "unreachable" && host["awaited"] == true
    });
    let settled = engine.settled(START_ID);

    assert!(down["state"]["items"]["acme-demo-19"]["tier"].is_null());
    assert!(gone(pid_of(&call)), "the helper stopped its call");
    let calls = site.calls();
    assert_eq!(
        calls.iter().map(item_of).collect::<Vec<_>>(),
        ["acme-demo-19", "acme-demo-19"],
        "the call ran again"
    );
    assert!(
        !calls[1]["stdin"].as_str().unwrap().contains("was refused"),
        "the same try, not a retry"
    );
    assert_eq!(item(&settled, "acme-demo-19")["tier"], "c2/medium");
    assert_eq!(settled["hosts"][0]["awaited"], false);
}

#[test]
fn a_rating_with_two_failed_tries_blocks_its_item() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&json!({"mode": "bad"})));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    let settled = engine.rated_blocked(&["acme-demo-19"]);

    assert_eq!(site.calls().len(), 2, "two tries");
    let blocked = item(&settled, "acme-demo-19");
    assert_eq!(blocked["class"], "blocked");
    assert!(
        blocked["next"]
            .as_str()
            .unwrap()
            .starts_with("rating failed: plan needed has no reason"),
        "{}",
        blocked["next"]
    );
}

/// Gap c (D21): a TLDR without its "Done when" sentence is refused, which costs the one
/// retry, whose prompt ends with the reason.
#[test]
fn a_tldr_without_done_when_costs_the_one_retry() {
    let site = Site::new();
    site.rate_as("acme-demo-19", Some(&json!({"mode": "no-done-when-once"})));
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list(START_ID, &["acme/demo#19"]);
    let settled = engine.settled(START_ID);

    let calls = site.calls();
    assert_eq!(calls.len(), 2, "the first try and the retry");
    assert!(
        calls[1]["stdin"].as_str().unwrap().ends_with(
            "Your last result was refused: the tldr has no sentence that starts with \"Done when\". Return a corrected object.\nRate GitHub issue #19 in acme/demo.\n"
        ),
        "{}",
        calls[1]["stdin"]
    );
    assert_eq!(
        item(&settled, "acme-demo-19")["tldr"],
        "The fake rater rated acme/demo#19. Done when the fake's check passes."
    );
}

/// Review I1 of slice (b): a rating takes one of the machine's three places only once its host
/// is up. Batch b1's three Items are in acme/demo, whose clone only the `ssh` host `box` holds,
/// and `box` is down: their ratings wait for it. Batch b2's Item is in acme/api, on the live
/// local host: it is rated while b1 waits.
#[test]
fn a_down_host_holds_no_rating_place_of_another_batch() {
    let site = Site::new();
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);
    // acme/demo's clone moves to `box`'s root: the local host keeps acme/api alone.
    fs::create_dir_all(site.path("box-code")).unwrap();
    fs::rename(site.path("code/demo"), site.path("box-code/demo")).unwrap();
    let frame = engine.current();
    let local = frame["hosts"][0].clone();
    let hosts = json!([
        {"name": local["name"], "kind": local["kind"], "settings": local["settings"]},
        box_host(&site),
    ]);
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": hosts}));
    let clones = |host: &Value| host["clones"].as_array().map_or(0, Vec::len);
    engine.send(&json!({"type": "host.rescan", "req": "rescan", "name": local["name"]}));
    engine.until(|frame| {
        let (local, remote) = (&frame["hosts"][0], &frame["hosts"][1]);
        clones(local) == 1 && remote["state"]["type"] == "ok" && clones(remote) == 1
    });
    fs::write(site.path("box-down"), "").unwrap();
    let pid: u32 = fs::read_to_string(site.path("box-helper.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    signal(pid, "KILL");
    engine.until(|frame| frame["hosts"][1]["state"]["type"] == "unreachable");

    engine.start_list(
        "1793534400010-start-b1",
        &["acme/demo#19", "acme/demo#20", "acme/demo#22"],
    );
    engine.until(|frame| frame["hosts"][1]["awaited"] == true);
    engine.start_list("1793534400011-start-b2", &["acme/api#5"]);
    let rated = engine.until(|frame| item(frame, "acme-api-5")["tier"].is_string());

    for id in ["acme-demo-19", "acme-demo-20", "acme-demo-22"] {
        assert!(item(&rated, id)["tier"].is_null(), "{id} waits for box");
    }
    assert_eq!(rated["hosts"][1]["awaited"], true);
    assert_eq!(rated["hosts"][1]["state"]["type"], "unreachable");
}

/// Ruling R18 (§10 rule 9): the ratings' limit of three is one count for the machine, not
/// three per batch. Three batches begun at once, five Items between them, each call slow: at
/// most three calls run at one instant, from the fake's start and end times, and each Item is
/// rated once.
#[test]
fn three_batches_rate_at_most_three_at_once() {
    let site = Site::new();
    for id in RATED {
        site.rate_as(id, Some(&json!({"delayMs": DELAY_MS})));
    }
    let fake = fake();
    let mut engine = Engine::serve(&site, &fake);

    engine.start_list("1793534400010-start-b1", &["acme/demo#19", "acme/demo#22"]);
    engine.start_list("1793534400011-start-b2", &["acme/demo#20", "acme/demo#17"]);
    engine.start_list("1793534400012-start-b3", &["acme/api#5"]);
    let rated = engine.until(|frame| {
        RATED
            .iter()
            .all(|id| item(frame, id)["tier"].is_string() || item(frame, id)["rating"].is_object())
    });

    assert_eq!(
        counts(&site.calls()),
        RATED.iter().map(|id| ((*id).to_owned(), 1)).collect(),
        "{rated}"
    );
    assert!(
        most_open(&site) <= 3,
        "never more than three calls at once: {}",
        most_open(&site)
    );
}
