//! What the tests of the Run's loop share (`run_start.rs`, `run_rate.rs`, `run_answers.rs`): the
//! real `jarvis-engine serve` over stdio, with `--dev --github-url` at the fake GitHub serving the
//! recorded acme board and its rating facts, and a `local` host whose `gh` is a stub logged in
//! as `acme-demo`, whose clone roots hold temp clones of `acme/demo` and `acme/api`, and whose
//! `claude` path is `testkit`'s `fake-claude` (as a user's setting would be). Each test has its
//! own fixtures folder for the fake (`FAKE_CLAUDE_FIXTURES`) and reads its log
//! (`FAKE_CLAUDE_LOG`). Every wait is bounded by [`WAIT`]. Unix only. `run_poll.rs` serves the
//! same engine in process instead (`in_process.rs`, Ruling B-T10b), over [`Engine::connect`].

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use jarvis_engine::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS;
use jarvis_engine::domain::{AgentEnv, CliAgent, HostTools, TASK_LEAD, ToolPolicy};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::claude::FakeConfig;
use testkit::github::FakeGithub;
use testkit::proc::{gone, plain_shell, script};

/// The first commit of a publishable clone (a fixed author, date and message, as e2e-app's
/// `makeClone` makes it): the commit the fake Workers' `READY:` lines name, so the engine's push
/// finds `HEAD` at the commit the checks passed on (Ruling R35).
pub const FIRST_COMMIT: &str = "5f06c59ef44e3b62185c4edd8b18e7ae16f6492f";

/// The empty first commit of `clone`, always [`FIRST_COMMIT`].
fn first_commit(clone: &Path) {
    let date = "2026-11-01T12:00:00Z";
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=acme-demo",
            "-c",
            "user.email=acme-demo@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "first",
        ])
        .current_dir(clone)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let head = testkit::proc::git(clone, &["rev-parse", "HEAD"]);
    assert_eq!(head.trim(), FIRST_COMMIT, "a fixed first commit");
}

/// The longest a test waits for anything.
pub const WAIT: Duration = Duration::from_secs(60);
/// Who the stub `gh` is logged in as: "me" of the recorded board.
pub const ME: &str = "acme-demo";
pub const START_ID: &str = "1793534400000-start-a1";
/// The repositories the site holds a clone of.
pub const CLONES: [&str; 2] = ["acme/demo", "acme/api"];

/// The helper's grace for a cancelled call before it kills the call's group.
pub const GRACE: Duration = Duration::from_secs(5);

/// The stub `gh`: `auth status` waits (bounded) for the site's `logins-go` file, so a test can
/// hold the login read back ([`Site::hold_logins`]), and is logged in as [`ME`] unless the
/// site's `logged-out` file is there ([`Site::log_out`]). `PATH` is an empty folder, so the wait
/// calls `sleep` by its full path.
pub const GH: &str = r#"#!/bin/sh
site=${0%/*}/..
case "$1 $2" in
  "--version "*) echo "gh version 2.98.0 (2026-08-20)" ;;
  "auth status")
    n=0
    while [ ! -e "$site/logins-go" ] && [ $n -lt 300 ]; do /bin/sleep 0.1; n=$((n + 1)); done
    if [ -e "$site/logged-out" ]; then
      echo "You are not logged into any GitHub hosts. To log in, run: gh auth login" >&2; exit 1
    fi
    echo "github.com"; echo "  ✓ Logged in to github.com account acme-demo (keyring)" ;;
  "auth token") echo "gho_acme_fake_token" ;;
  *) exit 1 ;;
esac
"#;

/// A temp machine: the stub `gh`, a home, clone roots with the acme clones, a data folder,
/// the fake `claude`'s fixtures folder and its log, and the `claude` config folder
/// (`CLAUDE_CONFIG_DIR`, a [`FakeConfig`] trusting no folder yet: the fake's agents list and
/// transcripts live there, and its `Drop` kills every fake Worker it lists, Ruling 2A-P16).
pub struct Site {
    /// Declared first, so it is dropped (and its Workers killed) before the folder goes.
    pub config: FakeConfig,
    dir: TempDir,
}

impl Site {
    /// The site, its `claude` config trusting both clones (D4), so a Run asks no trust
    /// `confirm` unless a test un-trusts them ([`Site::untrust_clones`]).
    pub fn new() -> Self {
        Self::with_clones(&CLONES)
    }

    /// As [`Site::new`], with clones of `repos` alone, its `claude` config trusting those.
    pub fn with_clones(repos: &[&str]) -> Self {
        let dir = TempDir::new().unwrap();
        // The keys the helper's scan finds: the clones' canonical paths.
        let root = fs::canonicalize(dir.path()).unwrap();
        let clones: Vec<PathBuf> = repos
            .iter()
            .map(|repo| root.join("code").join(repo.split_once('/').unwrap().1))
            .collect();
        let trusted: Vec<&Path> = clones.iter().map(PathBuf::as_path).collect();
        let config = FakeConfig::at(dir.path().join("config"), &trusted).unwrap();
        let site = Self { config, dir };
        for folder in ["bin", "home", "data", "path", "code", "claude", "state"] {
            fs::create_dir_all(site.path(folder)).unwrap();
        }
        script(&site.path("bin/gh"), GH);
        plain_shell(&site.path("plain-shell"));
        site.release_logins();
        for repo in repos {
            let (_, name) = repo.split_once('/').unwrap();
            let git = site.path("code").join(name).join(".git");
            fs::create_dir_all(&git).unwrap();
            fs::write(
                git.join("config"),
                format!("[remote \"origin\"]\n\turl = git@github.com:{repo}.git\n"),
            )
            .unwrap();
        }
        site
    }

    /// Every engine served on the site from now on sets its repositories up on `rows` (a
    /// `repoSetup` doc's rows, as [`Engine::set_up`] takes them).
    pub fn set_up_on_every_serve(&self, rows: &Value) {
        fs::write(self.path(SETUP_ON_SERVE), rows.to_string()).unwrap();
    }

    /// Makes the site's clones publishable (P1 Task 10: the engine pushes a Worker's branch and
    /// opens its PR): the host's `git` on the site's `PATH`, and each clone a git repository with
    /// one empty commit on `main` whose push URL is the bare repository `origins/<name>.git`
    /// (its `origin` stays `git@github.com:<repo>.git`, what the scan reads, and a fetch of it is
    /// rewritten to the bare repository, whose `main` is that commit), so neither a push nor a
    /// fetch reaches GitHub; the fake's `--worktree` then makes a git worktree in it.
    pub fn publishable(&self) {
        let git = self.path("path/git");
        if !git.exists() {
            // P5-R38: the engine may clone a repository no machine holds; a clone is local only
            // here (file transport: the bare origins), never one of GitHub's.
            script(
                &git,
                &format!(
                    "#!/bin/sh\nGIT_ALLOW_PROTOCOL=file exec '{}' \"$@\"\n",
                    which("git").display()
                ),
            );
        }
        let clones = fs::read_dir(self.path("code")).unwrap();
        for clone in clones.map(|entry| entry.unwrap().path()) {
            if clone.join(".git/HEAD").exists() {
                continue;
            }
            let name = clone.file_name().unwrap().to_string_lossy().into_owned();
            let bare = self.origin_of(&name);
            fs::create_dir_all(&bare).unwrap();
            testkit::proc::git(&bare, &["init", "-q", "--bare", "-b", "main"]);
            // Keeps the `.git/config` the site wrote: its `origin`.
            testkit::proc::git(&clone, &["init", "-q", "-b", "main"]);
            let push = bare.to_string_lossy().into_owned();
            testkit::proc::git(&clone, &["config", "remote.origin.pushurl", &push]);
            // A fetch of `origin` (the base before a conflict round, P1 Task 11) reads the bare
            // repository too: no test reaches GitHub. Its `main` is the first commit.
            let origin = testkit::proc::git(&clone, &["config", "--get", "remote.origin.url"]);
            testkit::proc::git(
                &clone,
                &["config", &format!("url.{push}.insteadOf"), origin.trim()],
            );
            first_commit(&clone);
            testkit::proc::git(&clone, &["push", "-q", &push, "main"]);
        }
    }

    /// The bare repository the clone `name`'s pushes go to ([`Site::publishable`]).
    pub fn origin_of(&self, name: &str) -> PathBuf {
        self.path("origins").join(format!("{name}.git"))
    }

    /// The clone `name`'s (`demo`, `api`) `origin` names `repo` from now on, as `git remote
    /// set-url` would write it: the host's next scan reads it.
    pub fn set_origin(&self, name: &str, repo: &str) {
        fs::write(
            self.path("code").join(name).join(".git/config"),
            format!("[remote \"origin\"]\n\turl = git@github.com:{repo}.git\n"),
        )
        .unwrap();
    }

    /// The clone of `name` (`demo`, `api`) as the helper's scan finds it: canonical.
    pub fn clone_path(&self, name: &str) -> PathBuf {
        fs::canonicalize(self.path("code").join(name)).unwrap()
    }

    /// The `claude` config trusts no folder from now on: a Run asks each Todo repository's
    /// trust `confirm`.
    pub fn untrust_clones(&self) {
        fs::write(self.claude_config().join(".claude.json"), "{}").unwrap();
    }

    /// `gh auth logout` on the host.
    pub fn log_out(&self) {
        fs::write(self.path("logged-out"), "").unwrap();
    }

    /// `gh auth login` on the host.
    pub fn log_in(&self) {
        fs::remove_file(self.path("logged-out")).unwrap();
    }

    pub fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    /// The site's own `CLAUDE_CONFIG_DIR`, asserted to be its [`FakeConfig`]'s folder inside
    /// the site: the engine, its helper and the fake inherit it, and a developer's real config
    /// is never what they see (Ruling 2A-P16).
    pub fn claude_config(&self) -> &Path {
        let config = self.config.dir();
        assert!(
            config.starts_with(self.dir.path()) && config.join(".claude.json").is_file(),
            "CLAUDE_CONFIG_DIR is the site's FakeConfig: {}",
            config.display()
        );
        config
    }

    /// `gh auth status` waits from now on, until [`Site::release_logins`].
    pub fn hold_logins(&self) {
        fs::remove_file(self.path("logins-go")).unwrap();
    }

    pub fn release_logins(&self) {
        fs::write(self.path("logins-go"), "").unwrap();
    }

    /// The fake's fixture of Item `item` (`acme-demo-17`): `fixture`, or none (the default
    /// rating) when `None`.
    pub fn rate_as(&self, item: &str, fixture: Option<&Value>) {
        let file = self.path("claude").join(format!("{item}.json"));
        match fixture {
            Some(fixture) => fs::write(file, fixture.to_string()).unwrap(),
            None => {
                let _ = fs::remove_file(file);
            }
        }
    }

    /// The fake Worker named `name` (`gh-17`) plays `fixture` (`{mode?, turns}`); with none
    /// it plays the default turn.
    pub fn worker_as(&self, name: &str, fixture: Option<&Value>) {
        let folder = self.path("claude/workers");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{name}.json"));
        match fixture {
            Some(fixture) => fs::write(file, fixture.to_string()).unwrap(),
            None => {
                let _ = fs::remove_file(file);
            }
        }
    }

    /// The fake QA author's fixture of Item `item` (`acme-demo-17`): `fixture`, or none (the
    /// default plan of two tests) when `None`.
    pub fn qa_as(&self, item: &str, fixture: Option<&Value>) {
        let folder = self.path("claude/qa");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{item}.json"));
        match fixture {
            Some(fixture) => fs::write(file, fixture.to_string()).unwrap(),
            None => {
                let _ = fs::remove_file(file);
            }
        }
    }

    /// Every QA author call the fake logged: the `-p` calls whose prompt's first line is the
    /// QA author's.
    /// The automated QA runs the fake logged (issue #67): the `-p` calls whose prompt is the run's.
    pub fn qa_run_calls(&self) -> Vec<Value> {
        let mut calls = self.calls();
        calls.retain(|call| {
            call["stdin"]
                .as_str()
                .is_some_and(|stdin| stdin.starts_with("Run the automated QA"))
        });
        calls
    }

    /// Writes the fake's automated QA fixture of Item `item` (`claude/qa-run/<item>.json`).
    pub fn qa_run_as(&self, item: &str, fixture: &Value) {
        let folder = self.path("claude/qa-run");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{item}.json")), fixture.to_string()).unwrap();
    }

    pub fn qa_calls(&self) -> Vec<Value> {
        let mut calls = self.calls();
        calls.retain(|call| {
            call["stdin"]
                .as_str()
                .is_some_and(|stdin| stdin.starts_with("Write the manual QA plan"))
        });
        calls
    }

    /// Every `--bg` call the fake logged (starts and resumes).
    pub fn bg_calls(&self) -> Vec<Value> {
        let mut calls = self.calls();
        calls.retain(|call| {
            call["argv"]
                .as_array()
                .is_some_and(|argv| argv.iter().any(|arg| arg == "--bg"))
        });
        calls
    }

    /// Every complete line of the fake's log ([`testkit::claude::log_lines`]).
    pub fn log(&self) -> Vec<Value> {
        testkit::claude::log_lines(&self.path("claude.log"))
    }

    /// Every call the fake logged, as it started, but the `claude agents` lists: a new Run's
    /// board step reads one (I12) and the agents poll reads them, so a count of the ratings
    /// and starts leaves them out ([`Site::all_calls`] has them).
    pub fn calls(&self) -> Vec<Value> {
        let mut calls = self.all_calls();
        calls.retain(|call| {
            call["argv"]
                .as_array()
                .is_none_or(|argv| argv.get(1).is_none_or(|arg| arg != "agents"))
                && !is_draft_call(call)
        });
        calls
    }

    /// The issue drafts' calls (user-flow P3 Task 8, D12), which [`Site::calls`] leaves out.
    pub fn draft_calls(&self) -> Vec<Value> {
        let mut calls = self.all_calls();
        calls.retain(is_draft_call);
        calls
    }

    /// Every call the fake logged, as it started, the `claude agents` lists too.
    pub fn all_calls(&self) -> Vec<Value> {
        let mut calls = self.log();
        calls.retain(|line| line.get("argv").is_some());
        calls
    }

    /// Waits until the fake logged `count` calls ([`Site::calls`]'); returns them.
    pub fn logged(&self, count: usize) -> Vec<Value> {
        let deadline = Instant::now() + WAIT;
        loop {
            let calls = self.calls();
            if calls.len() >= count {
                return calls;
            }
            assert!(
                Instant::now() < deadline,
                "{count} calls not logged in time: {}",
                calls.len()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Whether a logged call is a rating: its prompt has a task line ([`TASK_LEAD`]).
pub fn is_rating(call: &Value) -> bool {
    call["stdin"]
        .as_str()
        .is_some_and(|stdin| stdin.lines().any(|line| line.starts_with(TASK_LEAD)))
}

/// The Item a logged call rates, from its prompt's task line: the last line led by
/// "Rate GitHub issue #", `Rate GitHub issue #<n> in <repo>.`.
/// Whether `call` is an issue draft's call: its prompt's first line drafts an issue.
pub fn is_draft_call(call: &Value) -> bool {
    call["stdin"]
        .as_str()
        .is_some_and(|stdin| stdin.starts_with("Draft a GitHub issue for the repository "))
}

/// The id of the `issueDraft` doc [`answer_draft`] sends for the `request` doc `request`: its
/// own, `-request-` read as `-issueDraft-`.
pub fn draft_doc_of(request: &str) -> String {
    request.replacen("-request-", "-issueDraft-", 1)
}

/// Waits for the issue draft of the `request` doc `request` (D12, board 4.2), then sends the
/// user's answer with the card's words as asked: Create (`create`), or Continue without an
/// issue. Returns the frame that showed the card.
pub fn answer_draft(engine: &mut Engine, request: &str, create: bool) -> Value {
    let draft = format!("{request}-draft");
    // The card may be asked before the test reads a frame: read the current state (fix round 1,
    // I1), never only the frames to come.
    let asked = engine.current_once(|frame| frame["state"]["questions"][&draft].is_object());
    let card = &asked["state"]["questions"][&draft];
    assert_eq!(card["kind"], "draft", "{card}");
    let id = draft_doc_of(request);
    engine.send(
        &serde_json::json!({"type": "inbox.add", "req": id, "id": id,
        "doc": {"kind": "issueDraft", "request": request, "title": card["title"],
            "body": card["body"], "doneWhen": card["doneWhen"], "create": create,
            "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}),
    );
    asked
}

pub fn item_of(call: &Value) -> String {
    let line = call["stdin"]
        .as_str()
        .unwrap()
        .lines()
        .rfind(|line| line.starts_with(TASK_LEAD))
        .unwrap();
    let rest = line.strip_prefix(TASK_LEAD).unwrap();
    let (n, rest) = rest.split_once(" in ").unwrap();
    let repo = rest.trim_end_matches('.');
    format!("{}-{n}", repo.replace('/', "-"))
}

pub fn pid_of(call: &Value) -> u32 {
    u32::try_from(call["pid"].as_u64().unwrap()).unwrap()
}

/// The review search's PRs (the Review desk, `fixtures/github-reviews/`), served from copies in
/// `site` so a test can change them ([`change_reviews`]).
pub fn serve_reviews(site: &Site, fake: &FakeGithub) {
    for name in REVIEW_FILES {
        let copy = site.path(name);
        fs::copy(testkit::github::reviews_fixtures_dir().join(name), &copy).unwrap();
        fake.serve_file(&copy).unwrap();
    }
}

/// The served review PR files [`serve_reviews`] copies.
const REVIEW_FILES: [&str; 2] = [
    "pulls-acme-api.graphql.json",
    "pulls-acme-web-app.graphql.json",
];

/// Changes the served acme/api review PR `number`'s node with `change`, as GitHub would change.
pub fn change_review(site: &Site, fake: &FakeGithub, number: u64, change: impl FnOnce(&mut Value)) {
    let path = site.path(REVIEW_FILES[0]);
    let mut served: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let node = served["responses"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|response| response["variables"]["number"] == number)
        .map(|response| &mut response["body"]["data"]["repository"]["pullRequest"])
        .unwrap();
    change(node);
    fs::write(&path, served.to_string()).unwrap();
    fake.serve_file(&path).unwrap();
}

/// The store's open batch `b1` made the Reviews batch, with no Item and no Question: served
/// again, the engine resumes it and its read is the review search. A test makes it so because
/// every reviews `newBatch` is refused until the Reviews start card lands (Task 6a; F10).
pub fn make_b1_the_reviews_batch(site: &Site) {
    let path = site.path("data/store.json");
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let hud = &mut stored["hud"];
    let batch = &mut hud["workspace"]["batches"]["b1"];
    batch["source"] = json!({"type": "reviews"});
    batch["newItems"] = json!("ask");
    hud["items"] = json!({});
    hud["questions"] = json!({});
    fs::write(&path, stored.to_string()).unwrap();
}

/// Whether `request` is a GraphQL call `operation` whose variables name `number`.
pub fn asks_for(request: &testkit::github::RecordedRequest, operation: &str, number: u64) -> bool {
    request.body.as_ref().is_some_and(|body| {
        body["operationName"] == operation && names_number(&body["variables"], number)
    })
}

fn names_number(value: &Value, number: u64) -> bool {
    match value {
        Value::Number(found) => found.as_u64() == Some(number),
        Value::Array(list) => list.iter().any(|value| names_number(value, number)),
        Value::Object(map) => map.values().any(|value| names_number(value, number)),
        _ => false,
    }
}

/// A fake GitHub serving the recorded acme board, its issues and their rating facts.
pub fn fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    for name in FIXTURES {
        fake.serve_fixture(name).unwrap();
    }
    fake
}

/// A fake GitHub serving every fixture of the folder `dir`, such as Plan 2C's board
/// (`testkit::github::agents_fixtures_dir()`, `fixtures/github-agents/`); [`fake`] is the
/// shared `fixtures/github/` board's.
pub fn fake_of(dir: &Path) -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    let skipped = fake.serve_dir(dir).unwrap();
    assert!(skipped.is_empty(), "not served: {skipped:?}");
    fake
}

/// The files of `fixtures/github/` [`fake`] serves.
pub const FIXTURES: [&str; 6] = [
    "project-acme-7-items.graphql.json",
    "project-acme-7-view-2.graphql.json",
    "issues-acme-demo.graphql.json",
    "issues-acme-api.graphql.json",
    "rating-facts-acme-demo.graphql.json",
    "rating-facts-acme-api.graphql.json",
];

/// The frame fields [`Engine::until_ordered`] reads in order.
#[derive(Deserialize)]
struct OrderedFrame {
    state: OrderedState,
}

#[derive(Deserialize)]
struct OrderedState {
    items: IndexMap<String, Value>,
}

/// A snapshot as read: its value, and its Items in the order of the line. A
/// `serde_json::Value` sorts an object's keys, and the Items' order is dispatch order.
pub struct Snapshot {
    pub value: Value,
    pub items: Vec<(String, Value)>,
}

/// One served engine: the `jarvis-engine serve` binary, or `stdio::run` in this process
/// (`run_poll.rs`'s `in_process`, Ruling B-T10b).
pub struct Engine {
    /// The engine's process; none in process.
    pub child: Option<Child>,
    stdin: Option<Box<dyn Write + Send>>,
    lines: Receiver<String>,
    stderr: Option<thread::JoinHandle<String>>,
    /// What a spawned engine logged so far ([`Engine::logged_line`]); empty in process.
    logged: Arc<Mutex<String>>,
    /// The `notify` frames read so far.
    pub notified: Vec<Value>,
    /// The fake GitHub's requests, read while it runs ([`Engine::probes`]).
    recorder: Option<testkit::github::Recorder>,
    /// The probes the fake served before this engine was spawned (one in process: before its
    /// [`Engine::reading`]), [`Engine::after_its_probes`]'s base.
    probes_before: usize,
    /// How many `flows` docs [`Engine::set_flows`] sent: each call's ids are new.
    flows_docs: u32,
}

impl Engine {
    /// Serves `site`'s data folder against `fake`, and connects the local host to the stub
    /// `gh`, the clone roots and the fake `claude`; returns once that host is `ok`, logged
    /// in, with both clones scanned.
    pub fn serve(site: &Site, fake: &FakeGithub) -> Self {
        Self::spawn(site, fake).local_host(site)
    }

    /// [`Engine::serve`] with the engine flags `extra` after the dev seams (`--write-guard`).
    pub fn serve_with(site: &Site, fake: &FakeGithub, extra: &[&str]) -> Self {
        Self::spawn_with(site, fake, extra).local_host(site)
    }

    /// Serves `site`'s data folder against `fake`, with the hosts its store holds and no
    /// handshake yet: for a second engine whose host must not be waited for (its login read
    /// held back, say).
    pub fn spawn(site: &Site, fake: &FakeGithub) -> Self {
        Self::spawn_with(site, fake, &[])
    }

    /// [`Engine::spawn`] with the engine flags `extra` after the dev seams.
    pub fn spawn_with(site: &Site, fake: &FakeGithub, extra: &[&str]) -> Self {
        // Counted before the process exists: a resumed batch may probe before `hello`.
        let probes_before = probes_of(&fake.recorder());
        let mut command = Command::new(env!("CARGO_BIN_EXE_jarvis-engine"));
        command
            .args(["serve", "--data-dir", site.path("data").to_str().unwrap()])
            .args(["--dev", "--github-url", fake.url()])
            .args(extra)
            // Warnings (the actor's refusals under the write guard among them,
            // `run_workers.rs`), the fill's `fill:` line, the actor's and the client's held
            // mutations under the guard (`run_poll.rs`).
            .env(
                "RUST_LOG",
                "warn,jarvis_engine::work::workers=info,jarvis_engine::stdio::actor=info,\
                 jarvis_engine::github::client=info",
            )
            .env("HOME", site.path("home"))
            // A clone the engine starts (P5-R38) takes only local files, never GitHub's.
            .env("GIT_ALLOW_PROTOCOL", "file")
            // The helper's `claude` config folder (its probe's `config`), never the
            // developer's: the fake's Workers keep their state there (Ruling 2A-P16).
            .env("CLAUDE_CONFIG_DIR", site.claude_config())
            .env("PATH", site.path("path"))
            // A shell that reads no profile: the probe looks for the tools on its `PATH`
            // (issue #24), which a machine's profile would change.
            .env("SHELL", site.path("plain-shell"))
            .env("FAKE_CLAUDE_FIXTURES", site.path("claude"))
            .env("FAKE_CLAUDE_LOG", site.path("claude.log"))
            // The helper's `<state dir>`, where `stage` writes the attachments: the site's,
            // never the developer's.
            .env("XDG_STATE_HOME", site.path("state"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("spawn jarvis-engine");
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
        let stderr = child.stderr.take().unwrap();
        let logged = Arc::new(Mutex::new(String::new()));
        let tee = Arc::clone(&logged);
        let stderr = thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                let mut text = tee.lock().unwrap_or_else(PoisonError::into_inner);
                text.push_str(&line);
                text.push('\n');
            }
            tee.lock().unwrap_or_else(PoisonError::into_inner).clone()
        });
        let stdin: ChildStdin = child.stdin.take().unwrap();
        let mut engine = Self::connect(Box::new(stdin), lines, stderr, Some(child)).reading(fake);
        engine.logged = logged;
        engine.probes_before = probes_before;
        engine
    }

    /// How many lines the engine logged so far that `matches` (a spawned engine's stderr).
    pub fn logged_count(&self, matches: impl Fn(&str) -> bool) -> usize {
        self.logged
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lines()
            .filter(|line| matches(line))
            .count()
    }

    /// Waits until the engine logged a line that `matches`; returns it.
    pub fn logged_line(&self, matches: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            let found = self
                .logged
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .lines()
                .find(|line| matches(line))
                .map(str::to_owned);
            if let Some(line) = found {
                return line;
            }
            assert!(
                Instant::now() < deadline,
                "no such line logged within {WAIT:?}:\n{}",
                self.logged.lock().unwrap_or_else(PoisonError::into_inner)
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// An engine served over `stdin` and the frame `lines`; `stderr` gives what it logged
    /// once it ended.
    pub fn connect(
        stdin: Box<dyn Write + Send>,
        lines: Receiver<String>,
        stderr: thread::JoinHandle<String>,
        child: Option<Child>,
    ) -> Self {
        Self {
            child,
            stdin: Some(stdin),
            lines,
            stderr: Some(stderr),
            logged: Arc::default(),
            notified: Vec::new(),
            recorder: None,
            probes_before: 0,
            flows_docs: 0,
        }
    }

    /// The engine reading `fake`'s requests ([`Engine::probes`]).
    #[must_use]
    pub fn reading(mut self, fake: &FakeGithub) -> Self {
        let recorder = fake.recorder();
        self.probes_before = probes_of(&recorder);
        self.recorder = Some(recorder);
        self
    }

    /// The probes the fake GitHub served so far: each probe query (`ProbeProject`,
    /// `ProbeIssues`) and each REST read of a repository's issues. User-flow P3 dropped the
    /// stored wakes, so a probe that sees no change commits nothing: a test counts them here.
    #[must_use]
    pub fn probes(&self) -> usize {
        self.recorder.as_ref().map_or(0, probes_of)
    }

    /// The current snapshot once `count` more probes than now were served: the result of all
    /// but the last landed before the last went out.
    pub fn after_probes(&mut self, count: usize) -> Value {
        let target = self.probes() + count;
        self.until_probes(target, count)
    }

    /// The current snapshot once this engine served `count` probes since it was spawned: the
    /// result of all but the last landed before the last went out.
    ///
    /// For a second engine on a store whose batch is open: it resumes that batch at once, and
    /// its first probes can go out while [`Engine::serve`] still waits for the host and the
    /// Setup. [`Engine::after_probes`], which counts from its own call, would then wait for the
    /// next poll, a minute later (`MIN_POLL`), as long as [`WAIT`].
    pub fn after_its_probes(&mut self, count: usize) -> Value {
        let target = self.probes_before + count;
        self.until_probes(target, count)
    }

    /// The current snapshot once the fake served `target` probes in all.
    fn until_probes(&mut self, target: usize, count: usize) -> Value {
        let deadline = Instant::now() + WAIT;
        while self.probes() < target {
            if Instant::now() >= deadline {
                let logged = self
                    .logged
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                panic!("{count} probes not in time; stderr:\n{logged}");
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.current()
    }

    /// The handshake, then the local host set to the stub `gh`, the clone roots and the fake
    /// `claude`; returns once that host is `ok`, logged in, with both clones scanned.
    pub fn local_host(self, site: &Site) -> Self {
        // A site whose Workers' QA runs on a dev server ([`DevServer::on_every_serve`]).
        let rows = fs::read_to_string(site.path(SETUP_ON_SERVE)).map_or_else(
            |_| test_setup(),
            |text| serde_json::from_str(&text).unwrap(),
        );
        self.local_host_with(site, &rows)
    }

    /// As [`Engine::local_host`], the site's repositories set up on `rows` ([`Engine::set_up`]):
    /// a second engine on a store that holds [`board_setup`] keeps it, so its resumed Run reads
    /// the same Setup.
    pub fn local_host_with(self, site: &Site, rows: &Value) -> Self {
        self.local_host_until(site, rows, |host| host["auth"]["gh"]["login"] == ME)
    }

    /// As [`Engine::local_host_with`], returning once the host's `gh` is as `gh` says.
    ///
    /// The repositories are set up on `rows` in one step, never on the defaults first: an engine
    /// served again on a data folder whose Run is live resumes that Run at once, and a resumed
    /// Board commit that lands while the Setup is the defaults' (no board) sends no card move
    /// it owes (CI run 44388208581, `run_poll` `a_restart_after_the_merge_follows_up_once`).
    pub fn local_host_until(self, site: &Site, rows: &Value, gh: impl Fn(&Value) -> bool) -> Self {
        let mut engine = self.local_host_unconfirmed(site, CLONES.len(), gh);
        engine.set_up(rows);
        engine
    }

    /// `hello`, as the shell says it at launch; the first snapshot.
    pub fn hello(&mut self) -> Value {
        self.send(&json!({"type": "hello", "req": "h", "protocol": jarvis_engine::protocol::PROTOCOL_VERSION}));
        self.until(|frame| frame["type"] == "snapshot")
    }

    /// The handshake, then the local host set to the stub `gh`, the clone roots and the fake
    /// `claude`; returns once that host is `ok`, its `gh` as `gh` says, with `clones` clones
    /// scanned, the site's repositories confirmed on the Setup's defaults.
    pub fn local_host_on_defaults(
        self,
        site: &Site,
        clones: usize,
        gh: impl Fn(&Value) -> bool,
    ) -> Self {
        let mut engine = self.local_host_unconfirmed(site, clones, gh);
        engine.confirm_setups();
        engine
    }

    /// [`Engine::local_host_on_defaults`] with no repository connected: a Run's first Item
    /// connects its repository and asks its setup card (user-flow P1 Task 4).
    pub fn local_host_unconfirmed(
        mut self,
        site: &Site,
        clones: usize,
        gh: impl Fn(&Value) -> bool,
    ) -> Self {
        let hello = self.hello();
        let claude = testkit::claude::fake_claude().unwrap();
        // The agents at once the store holds stays (issue #35: the machine's is the one limit,
        // so a second engine on the same store keeps what the first one ran under).
        self.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": [{
            "name": hello["hosts"][0]["name"], "kind": {"type": "local"},
            "settings": {"claudePath": claude, "ghPath": site.path("bin/gh"),
                         "cloneRoots": [site.path("code")],
                         "agentsAtOnce": hello["hosts"][0]["settings"]["agentsAtOnce"]}}]}));
        self.until(|frame| {
            let host = &frame["hosts"][0];
            host["state"]["type"] == "ok"
                && gh(host)
                && host["probe"]["claude"]["path"] == json!(claude)
                && host["clones"]
                    .as_array()
                    .is_some_and(|found| found.len() == clones)
        });
        self
    }

    /// The site's repositories ([`CLONES`]) connected with their Setup confirmed, on the
    /// defaults, as a user's Looks right leaves them (user-flow P1 Task 4): their Items start
    /// with no setup card. A test of the card itself uses [`Engine::spawn`] and `hello` alone.
    /// Their Review step has no reviewer ([`without_reviewers`]): the Review step's own run is
    /// `run_review.rs`'s.
    pub fn confirm_setups(&mut self) {
        let repos: serde_json::Map<String, Value> = CLONES
            .iter()
            .map(|repo| {
                let entry = json!({"state": "confirmed",
                    "proposal": {"setup": without_reviewers(&json!({})), "sources": {},
                        "noTests": false},
                    "connectedAt": "2026-11-01T09:00:00.000Z", "access": "write"});
                ((*repo).to_owned(), entry)
            })
            .collect();
        self.send(&json!({"type": "dev.apply", "req": "setups", "patch": {"repos": repos}}));
        self.until(|frame| {
            CLONES.iter().all(|repo| {
                frame["repos"].as_array().is_some_and(|listed| {
                    listed
                        .iter()
                        .any(|view| view["repo"] == *repo && view["state"] == "confirmed")
                })
            })
        });
    }

    /// Sets the site's repositories up on [`board_setup`]: their cards move, the hold word
    /// "On Hold", the reviewers [`test_setup`]'s.
    pub fn set_up_board(&mut self) {
        self.set_up(&board_setup());
    }

    /// Confirms each site repository's ([`CLONES`]) Setup on `rows` (a `repoSetup` doc's rows,
    /// in their wire form) as a proposal the user confirmed, and reads up to the snapshot whose
    /// `repos` shows each row: what a Run's rules and its I/O read of the repository.
    /// A `review` row `rows` does not name is one with no reviewer ([`without_reviewers`]).
    pub fn set_up(&mut self, rows: &Value) {
        // User-flow P4: the step-shaped rows and the moved settings are the flows' now: they go
        // in as a `flows` doc of each repository, the rest as the confirmed proposal.
        let (setup_rows, moved) = split_moved(&without_reviewers(rows));
        let proposed = setup_rows.clone();
        let repos: serde_json::Map<String, Value> = CLONES
            .iter()
            .map(|repo| {
                let entry = json!({"state": "confirmed",
                    "proposal": {"setup": proposed, "sources": {}, "noTests": false},
                    "connectedAt": "2026-11-01T09:00:00.000Z", "access": "write"});
                ((*repo).to_owned(), entry)
            })
            .collect();
        self.send(&json!({"type": "dev.apply", "req": "set-up", "patch": {"repos": repos}}));
        if !moved.as_object().is_some_and(serde_json::Map::is_empty) {
            self.set_flows(&moved);
        }
        let rows = with_start_timeouts(&setup_rows)
            .as_object()
            .cloned()
            .unwrap_or_default();
        self.until(|frame| {
            CLONES.iter().all(|repo| {
                frame["repos"].as_array().is_some_and(|listed| {
                    listed.iter().any(|view| {
                        view["repo"] == *repo
                            && view["state"] == "confirmed"
                            && rows
                                .iter()
                                .all(|(row, value)| view["setup"][row]["value"] == *value)
                    })
                })
            })
        });
    }

    /// Sets each site repository's ([`CLONES`]) flows on `moved` (the moved Setup rows and
    /// repository settings by their wire names, `flow::moved`): one `flows` doc per repository,
    /// taken before the next snapshot.
    pub fn set_flows(&mut self, moved: &Value) {
        self.flows_docs += 1;
        let k = self.flows_docs;
        for (index, repo) in CLONES.iter().enumerate() {
            let id = format!("17933000{k:02}{index:03}-flows-set-up");
            self.send(&flows_add(&id, repo, moved, "2026-11-01T09:00:00.000Z"));
        }
    }

    pub fn send(&mut self, frame: &Value) {
        let mut line = serde_json::to_vec(frame).unwrap();
        line.push(b'\n');
        let stdin = self.stdin.as_mut().expect("stdin is open");
        stdin.write_all(&line).unwrap();
        stdin.flush().unwrap();
    }

    /// Reads frames until a snapshot `matches`; returns it.
    pub fn until(&mut self, matches: impl Fn(&Value) -> bool) -> Value {
        self.until_line(matches).0
    }

    /// As [`Engine::until`], with the Items in the snapshot's order.
    pub fn until_ordered(&mut self, matches: impl Fn(&Value) -> bool) -> Snapshot {
        let (value, line) = self.until_line(matches);
        let ordered: OrderedFrame = serde_json::from_str(&line).unwrap();
        Snapshot {
            value,
            items: ordered.state.items.into_iter().collect(),
        }
    }

    /// The first snapshot that `matches`, and its line as read.
    fn until_line(&mut self, matches: impl Fn(&Value) -> bool) -> (Value, String) {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(line) = self.lines.recv_timeout(left) else {
                self.stdin = None;
                if let Some(child) = self.child.as_mut() {
                    let _ = child.kill();
                }
                let stderr = self.stderr.take().unwrap().join().unwrap();
                panic!("no such snapshot within {WAIT:?}; stderr:\n{stderr}");
            };
            let value: Value = serde_json::from_str(&line).expect("a JSON frame");
            match value["type"].as_str() {
                Some("snapshot") if matches(&value) => return (value, line),
                Some("notify") => self.notified.push(value),
                _ => {}
            }
        }
    }

    /// The reply to the request `req`, read on from now (snapshots and notifies on the way are
    /// read as [`Engine::until`] reads them).
    pub fn reply_to(&mut self, req: &str) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self.lines.recv_timeout(left).expect("the reply in time");
            let frame: Value = serde_json::from_str(&line).expect("a JSON frame");
            match frame["type"].as_str() {
                Some("notify") => self.notified.push(frame),
                Some("reply") if frame["req"] == req => return frame,
                _ => {}
            }
        }
    }

    /// The engine's snapshot as of now: `hello` publishes it before its reply, so the last
    /// snapshot before that reply is at least as new as the request.
    pub fn current(&mut self) -> Value {
        self.send(&json!({"type": "hello", "req": "now", "protocol": jarvis_engine::protocol::PROTOCOL_VERSION}));
        let deadline = Instant::now() + WAIT;
        let mut newest = Value::Null;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .expect("the hello reply in time");
            let frame: Value = serde_json::from_str(&line).expect("a JSON frame");
            match frame["type"].as_str() {
                Some("snapshot") => newest = frame,
                Some("notify") => self.notified.push(frame),
                Some("reply") if frame["req"] == "now" => return newest,
                _ => {}
            }
        }
    }

    /// The engine's snapshot once `matches` holds of it: `hello` again until it does. A state
    /// can land before the test reads a frame (a resumed Run's, say), so this reads the
    /// current snapshot rather than wait for a next one.
    pub fn current_once(&mut self, matches: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let now = self.current();
            if matches(&now) {
                return now;
            }
            assert!(Instant::now() < deadline, "not in time: {now}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Reads frames until the `notify` of `question` has come; returns it. The engine raises a
    /// `notify` after the snapshot that shows its Question, and the two travel apart, so a
    /// test that saw the snapshot has not yet seen the `notify`.
    pub fn notice(&mut self, question: &str) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(found) = self.notified.iter().find(|n| n["question"] == question) {
                return found.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no notify of {question} within {WAIT:?}"));
            let frame: Value = serde_json::from_str(&line).expect("a JSON frame");
            if frame["type"] == "notify" {
                self.notified.push(frame);
            }
        }
    }

    /// Reads frames until a `notify` comes; returns the oldest not yet taken. A commit's
    /// `notify` follows its snapshot.
    pub fn next_notify(&mut self) -> Value {
        let deadline = Instant::now() + WAIT;
        while self.notified.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self.lines.recv_timeout(left).expect("a notify in time");
            let value: Value = serde_json::from_str(&line).expect("a JSON frame");
            if value["type"] == "notify" {
                self.notified.push(value);
            }
        }
        self.notified.remove(0)
    }

    /// Sends the `newBatch` doc `id` over project acme/7's iteration: batch `b1` of an empty
    /// store, on the local machine's two agents at once (its default).
    pub fn start(&mut self, id: &str) {
        self.start_with(id, 2);
    }

    /// [`Engine::start`] with every machine running at most `agents_at_once` agents at once
    /// (issue #35: the machine's is the one limit; a batch has none of its own, and its limit
    /// bound below the machine's before): a test that bounded its flow with Max starts 1 (gone
    /// in user-flow P3) runs one agent at a time.
    pub fn start_with(&mut self, id: &str, agents_at_once: u8) {
        // A new store's machines run two (`HostSettings`' default): no `hosts.set` is needed.
        if agents_at_once < 2 {
            self.cap_agents(agents_at_once, "agents-at-once");
        }
        let doc = json!({
            "kind": "newBatch", "source": {"type": "iteration", "project": "acme/7"},
            "name": null, "newItems": "start",
            "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null});
        self.send(&json!({"type": "inbox.add", "req": "s", "id": id, "doc": doc}));
    }

    /// Sends the `newBatch` doc `id` over the issues `refs` alone (a `list` source): a test
    /// that bounded its ratings with Max ratings (gone in user-flow P3) rates only these.
    pub fn start_list(&mut self, id: &str, refs: &[&str]) {
        let doc = json!({
            "kind": "newBatch", "source": {"type": "list", "refs": refs},
            "name": null, "newItems": "start",
            "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null});
        self.send(&json!({"type": "inbox.add", "req": "s", "id": id, "doc": doc}));
    }

    /// Caps every host's agents at once at `agents` (`hosts.set` of the whole list, as the
    /// snapshot shows it, the request `req`): a host that runs fewer keeps its number.
    pub fn cap_agents(&mut self, agents: u8, req: &str) {
        let hosts: Vec<Value> = self.current()["hosts"]
            .as_array()
            .expect("the snapshot's hosts")
            .iter()
            .map(|host| {
                let mut settings = host["settings"].clone();
                let now = settings["agentsAtOnce"].as_u64().unwrap_or(2);
                settings["agentsAtOnce"] = json!(now.min(u64::from(agents)));
                json!({"name": host["name"], "kind": host["kind"], "settings": settings})
            })
            .collect();
        self.send(&json!({"type": "hosts.set", "req": req, "hosts": hosts}));
        assert_eq!(self.reply_to(req)["ok"], true);
    }

    /// Sets the local host's agents at once to `agents` (`hosts.set`, P3 Task 7: a machine's
    /// limit binds beside the batch's), as the request `req`.
    pub fn set_local_agents(&mut self, agents: u8, req: &str) {
        let mut local = self.current()["hosts"][0].clone();
        local["settings"]["agentsAtOnce"] = json!(agents);
        let hosts =
            json!([{"name": local["name"], "kind": local["kind"], "settings": local["settings"]}]);
        self.send(&json!({"type": "hosts.set", "req": req, "hosts": hosts}));
        assert_eq!(self.reply_to(req)["ok"], true);
    }

    /// Answers the start card `frame` asked last Start with the answer doc `id` (an old gate
    /// Yes).
    /// As [`Engine::yes`], with each row's flow chip set to `flow` (user-flow P4 Task 6: the
    /// user's pick over the proposal, as a test that needs a step the proposed flow switches off,
    /// such as Feature's manual QA, sends it).
    pub fn yes_as(&mut self, frame: &Value, id: &str, flow: &str) {
        let (gate, asked) = frame["state"]["questions"]
            .as_object()
            .and_then(|questions| {
                questions
                    .iter()
                    .filter(|(id, question)| batch_gate(id) && question["kind"] == "start")
                    .max_by_key(|(_, question)| question["askedAt"].as_str().map(str::to_owned))
            })
            .expect("a start card");
        let rows: Vec<Value> = asked["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| json!({"item": row["item"], "tier": null, "host": null, "flow": flow}))
            .collect();
        self.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
            "kind": "answer", "question": gate, "questionAskedAt": asked["askedAt"],
            "answer": "Start", "attachments": [], "rows": rows,
            "at": "2026-11-01T12:06:00.000Z", "doneAt": null, "note": null}}));
    }

    pub fn yes(&mut self, frame: &Value, id: &str) {
        let (gate, asked) = frame["state"]["questions"]
            .as_object()
            .and_then(|questions| {
                questions
                    .iter()
                    .filter(|(id, question)| {
                        batch_gate(id)
                            && (question["kind"] == "start" || question["kind"] == "confirm")
                    })
                    .max_by_key(|(_, question)| question["askedAt"].as_str().map(str::to_owned))
            })
            .expect("a start card");
        let answer = if asked["kind"] == "start" {
            "Start"
        } else {
            "Yes"
        };
        self.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
            "kind": "answer", "question": gate, "questionAskedAt": asked["askedAt"],
            "answer": answer, "attachments": [], "at": "2026-11-01T12:06:00.000Z",
            "doneAt": null, "note": null}}));
    }

    /// Spec §5.6: waits for MERGE? on `item` at `head12` (`merge-<item>-<head12>`) and answers
    /// it "Merge now" as the inbox doc `id`; returns the snapshot that asked it.
    pub fn merge_now(&mut self, item: &str, head12: &str, id: &str) -> Value {
        let ask = format!("merge-{item}-{head12}");
        let frame = self.until(|frame| frame["state"]["questions"][&ask].is_object());
        let asked = &frame["state"]["questions"][&ask];
        assert_eq!(
            asked["question"]
                .as_str()
                .map(|text| text.starts_with("Merge #")),
            Some(true),
            "{asked}"
        );
        self.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
            "kind": "answer", "question": ask, "questionAskedAt": asked["askedAt"],
            "answer": "Merge now", "attachments": [], "at": "2026-11-01T12:09:00.000Z",
            "doneAt": null, "note": null}}));
        frame
    }

    /// Ends the engine's stdin, as a shell that quits does.
    pub fn close_stdin(&mut self) {
        self.stdin = None;
    }

    /// Kills the engine's process, which runs no clean-up, as a SIGKILL does.
    pub fn kill(&mut self) {
        let child = self.child.as_mut().expect("a served process");
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// Reads up to the snapshot where the batch the doc `id` made waits at its start card.
    pub fn settled(&mut self, id: &str) -> Value {
        self.until(|frame| {
            batch(frame)["state"] == "open" && gate(frame).is_some() && started(frame, id)
        })
    }
}

/// A dropped engine has ended, so a test that serves the site again restarts it: never two
/// engines on one data folder. A process is killed and reaped. One in process ends on its
/// stdin's EOF, and is waited for (at most [`WAIT`]): its actor still commits what it had
/// queued, and a commit whose rename lands after a test's own edit of `store.json` (the
/// file's `sync_all` is slow on a real disk, a no-op on a tmpfs) put back the state the
/// edit took away.
impl Drop for Engine {
    fn drop(&mut self) {
        self.stdin = None;
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        let Some(served) = self.stderr.take() else {
            return;
        };
        let deadline = Instant::now() + WAIT;
        while !served.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        if served.is_finished() {
            let _ = served.join();
        } else {
            eprintln!("the in-process engine did not end within {WAIT:?} of its stdin's end");
        }
    }
}

/// Sends the `changeFlow` command that puts Item `item` on the flow `flow` (before its first
/// start, user-flow P4) and reads up to the snapshot whose start card shows it (and, for
/// Research, past the read of the issue's comments): that snapshot.
pub fn change_flow(engine: &mut Engine, item: &str, flow: &str) -> Value {
    let id = format!("1793534400004-command-flow-{item}");
    engine.send(&json!({"type": "inbox.add", "req": id, "id": id, "doc": {
        "kind": "command", "type": "changeFlow", "item": item, "flow": flow,
        "at": "2026-11-01T12:05:30.000Z", "doneAt": null, "note": null}}));
    // A change to Research reads the issue's comments first: up to that read's end.
    engine.until(|frame| {
        let changed = &frame["state"]["items"][item];
        changed["flow"] == flow
            && changed["next"] != "research: reading the issue's comments"
            && card_row(frame, item).is_some_and(|row| row["flow"] == flow)
    })
}

/// An `inbox.add` (its `req` the id) of the `flows` doc `id` of `repo` at `at` whose layer sets
/// `moved` (the moved Setup rows and repository settings by their wire names, as a schema 8
/// store held them: `flow::moved`): each value in its step of every built-in code flow, the
/// rater's in the shared step 2 (user-flow P4, D2).
pub fn flows_add(id: &str, repo: &str, moved: &Value, at: &str) -> Value {
    use jarvis_engine::domain::flow::moved::{Moved, layer_of};
    let layer = layer_of(&Moved::read(
        &|name| moved.get(name).cloned(),
        &|name| moved.get(name).cloned(),
        &|_| None,
    ));
    json!({"type": "inbox.add", "req": id, "id": id,
        "doc": {"kind": "flows", "repo": repo, "layer": layer,
            "at": at, "doneAt": null, "note": null}})
}

/// The probes `recorder`'s fake served so far ([`Engine::probes`]): each probe query
/// (`ProbeProject`, `ProbeIssues`) and each REST read of a repository's issues.
fn probes_of(recorder: &testkit::github::Recorder) -> usize {
    recorder
        .requests()
        .iter()
        .filter(|request| {
            let operation = request
                .body
                .as_ref()
                .and_then(|body| body["operationName"].as_str());
            matches!(operation, Some("ProbeProject" | "ProbeIssues"))
                || (request.method == "GET" && request.path.ends_with("/issues"))
        })
        .count()
}

/// The rows of [`test_setup`] with the board's words named: the Run moves cards, its hold word
/// "On Hold" ([`Engine::set_up_board`]).
pub fn board_setup() -> Value {
    let mut rows = test_setup();
    rows["board"] = json!({"words": {"done": "Done", "progress": "In Progress",
        "review": "In Review", "hold": "On Hold"}, "fields": []});
    rows
}

/// The agents Setup's rows (the old acme-agents profile's): `reviewer-a`
/// reviews, a hand-off rule (Research's R1 Your instructions since P4), the design check on
/// `acme-ui`, and the
/// board's words named (its cards move).
pub fn agents_setup() -> Value {
    json!({
        "reviewers": {"kind": "logins", "logins": ["reviewer-a"]},
        "handOff": "Hand the issue to the payments team with the cause, its file and line, and the probe that proves it.",
        "design": {"check": true, "system": "acme-ui"},
        "board": {"words": {"done": "Done", "progress": "In Progress", "review": "In Review",
            "hold": "On Hold"}, "fields": []}
    })
}

/// The Setup rows every served engine's repositories are confirmed on: the defaults with a
/// reviewer list, so a Worker's prompt names `reviewer-a` (review 1, I3).
pub fn test_setup() -> Value {
    json!({"reviewers": {"kind": "logins", "logins": ["reviewer-a"]}})
}

/// Whether the start doc `id` is taken in `frame`'s inbox slice.
pub fn started(frame: &Value, id: &str) -> bool {
    frame["inbox"].as_array().is_some_and(|inbox| {
        inbox
            .iter()
            .any(|entry| entry["id"] == id && entry["doneAt"].is_string())
    })
}

/// The open start card of `frame`: a batch's `<batch>-<k>` `start` Question (or a store of
/// schema 7's `confirm` gate).
pub fn gate(frame: &Value) -> Option<&Value> {
    frame["state"]["questions"]
        .as_object()?
        .iter()
        .find(|(id, question)| {
            batch_gate(id) && (question["kind"] == "start" || question["kind"] == "confirm")
        })
        .map(|(_, question)| question)
}

/// The row of Item `item` on the open start card of `frame`, if it lists it.
#[must_use]
pub fn card_row<'a>(frame: &'a Value, item: &str) -> Option<&'a Value> {
    gate(frame)?["rows"]
        .as_array()?
        .iter()
        .find(|row| row["item"] == item)
}

/// The Items the start card `card` decides, in its order (a row in another batch is listed, not
/// decided); an old gate's `items`.
#[must_use]
pub fn card_items(card: &Value) -> Vec<String> {
    let listed = card["rows"].as_array().map_or_else(
        || card["items"].as_array().cloned().unwrap_or_default(),
        |rows| {
            rows.iter()
                .filter(|row| row["inBatch"].is_null())
                .map(|row| row["item"].clone())
                .collect()
        },
    );
    listed
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

pub fn item<'a>(frame: &'a Value, id: &str) -> &'a Value {
    &frame["state"]["items"][id]
}

pub fn slow() -> Value {
    json!({"mode": "slow"})
}

/// A dev server's test set-up (Plan 2A Task 15, D19): `node` on the site's `PATH`,
/// `fixtures/dev-server/server.mjs` in both clones, and ports of its own (the server's, then
/// the 16 Worker ports above it), so tests that run at once never share one. Its `Drop` ends
/// every server that started by its pid (`served.pids` in each clone).
pub struct DevServer<'a> {
    site: &'a Site,
    /// The server's port.
    pub port: u16,
    /// The first Worker port.
    pub worker_ports: u16,
}

impl<'a> DevServer<'a> {
    pub fn new(site: &'a Site) -> Self {
        let node = std::env::var_os("PATH")
            .and_then(|path| {
                std::env::split_paths(&path)
                    .map(|folder| folder.join("node"))
                    .find(|node| node.is_file())
            })
            .expect("node is on PATH");
        std::os::unix::fs::symlink(node, site.path("path/node")).unwrap();
        let server =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/dev-server/server.mjs");
        for repo in CLONES {
            let (_, name) = repo.split_once('/').unwrap();
            fs::copy(&server, site.path("code").join(name).join("server.mjs")).unwrap();
        }
        let port = free_ports(17);
        Self {
            site,
            port,
            worker_ports: port + 1,
        }
    }

    /// [`test_setup`]'s rows with a dev server on this set-up's ports, its command
    /// `node <script> <port>` (`script`, `server.mjs` or one that is not there), the script by
    /// its path in acme/demo's clone: the engine's QA server (bounded resources Task 11) runs
    /// the command in an Item's worktree, which holds no copy.
    pub fn setup(&self, script: &str) -> Value {
        let mut rows = test_setup();
        rows["devServer"] = json!({"command": format!("node {} {}", self.script(script), self.port),
            "port": self.port, "workerPorts": self.worker_ports});
        rows
    }

    /// The path of the script `name` in acme/demo's clone, as a dev server's command names it
    /// (bounded resources Task 11: the engine's QA server runs it from an Item's worktree).
    pub fn script(&self, name: &str) -> String {
        self.site
            .path("code")
            .join("demo")
            .join(name)
            .display()
            .to_string()
    }

    /// The pid of every server that started, in both clones.
    pub fn pids(&self) -> Vec<u32> {
        CLONES
            .iter()
            .flat_map(|repo| {
                let (_, name) = repo.split_once('/').unwrap();
                fs::read_to_string(self.site.path("code").join(name).join("served.pids"))
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|line| line.trim().parse().ok())
                    .collect::<Vec<u32>>()
            })
            .collect()
    }

    /// Waits until `count` servers started; their pids.
    pub fn started(&self, count: usize) -> Vec<u32> {
        let deadline = Instant::now() + WAIT;
        loop {
            let pids = self.pids();
            if pids.len() >= count {
                return pids;
            }
            assert!(
                Instant::now() < deadline,
                "{count} servers did not start: {pids:?}"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Whether something listens on the server's port.
    pub fn listens(&self) -> bool {
        std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok()
    }

    /// Ends server `pid` and waits until it is gone.
    pub fn kill(pid: u32) {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        let deadline = Instant::now() + WAIT;
        while !gone(pid) {
            assert!(Instant::now() < deadline, "server {pid} did not end");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// `rows` as the snapshot shows them: a dev server that names no start timeout, the whole
/// repository's or a Part's, shows the default 30 s (issue #9).
pub fn with_start_timeouts(rows: &Value) -> Value {
    let mut rows = rows.clone();
    let timed = |server: &mut Value| {
        if let Some(server) = server.as_object_mut() {
            server
                .entry("startTimeoutSecs")
                .or_insert(json!(START_TIMEOUT_DEFAULT_SECS));
        }
    };
    if let Some(server) = rows.get_mut("devServer") {
        timed(server);
    }
    if let Some(parts) = rows.get_mut("parts").and_then(Value::as_array_mut) {
        for part in parts {
            if let Some(server) = part.get_mut("devServer") {
                timed(server);
            }
        }
    }
    rows
}

/// The file of a site whose engines set its repositories up on these rows as they serve.
const SETUP_ON_SERVE: &str = "setup-on-serve.json";

/// The Setup rows and repository settings that moved into the flows in user-flow P4.
const MOVED: [&str; 16] = [
    "mergeMethod",
    "mergeAsk",
    "planWhen",
    "cherryPick",
    "design",
    "handOff",
    "instructions",
    "review",
    "conflict",
    "otherPRs",
    "missingApprovals",
    "cherryPickMerge",
    "raterClass",
    "raterEffort",
    "raterAccess",
    "raterAccessTrusted",
];

/// `rows` split into the Setup's own rows and the values that moved into the flows.
pub fn split_moved(rows: &Value) -> (Value, Value) {
    let mut setup = serde_json::Map::new();
    let mut moved = serde_json::Map::new();
    for (key, value) in rows.as_object().cloned().unwrap_or_default() {
        if MOVED.contains(&key.as_str()) {
            moved.insert(key, value);
        } else {
            setup.insert(key, value);
        }
    }
    (Value::Object(setup), Value::Object(moved))
}

/// `rows` (a `repoSetup` doc's rows) with a Review step of no reviewer when they name none
/// (user-flow P2 Task 7): the Run's tests on the fakes keep their flow from the checks to the
/// QA or the publish; the default Claude reviewer would run on a diff the sites cannot read.
pub fn without_reviewers(rows: &Value) -> Value {
    let mut rows = rows.clone();
    if let Some(object) = rows.as_object_mut() {
        object.entry("review").or_insert_with(
            || json!({"reviewers": [], "blocksOn": ["critical", "important"], "fixRounds": 2}),
        );
    }
    rows
}

impl DevServer<'_> {
    /// Every engine served on the site from now on sets its repositories up with this dev
    /// server ([`DevServer::setup`] of `server.mjs`): a Worker's QA runs only with a dev server
    /// (user-flow P1 Ruling R28: the checks pass, then the engine's QA server, bounded
    /// resources Task 11).
    pub fn on_every_serve(&self) {
        self.site.set_up_on_every_serve(&self.setup("server.mjs"));
    }
}

impl Drop for DevServer<'_> {
    fn drop(&mut self) {
        for pid in self.pids() {
            if !gone(pid) {
                let _ = Command::new("kill")
                    .args(["-KILL", &pid.to_string()])
                    .status();
            }
        }
        release_ports(self.port);
    }
}

/// The first of `count` ports in a row that nothing listens on now, claimed for this test
/// by a file of the system's temp folder (`jarvis-dev-ports/<first>`, made with
/// `create_new`), so tests that run at once, in one process or in several, never pick
/// blocks that overlap. [`DevServer`]'s `Drop` gives the claim back; a test that was killed
/// leaves its block claimed, which the next one skips.
pub fn free_ports(count: u16) -> u16 {
    let claims = std::env::temp_dir().join("jarvis-dev-ports");
    fs::create_dir_all(&claims).unwrap();
    let step = count.next_multiple_of(10);
    let mut base: u16 = 30_000;
    while base < 60_000 {
        let claimed = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(claims.join(base.to_string()))
            .is_ok();
        if claimed
            && (base..base + count)
                .all(|port| std::net::TcpListener::bind(("127.0.0.1", port)).is_ok())
        {
            return base;
        }
        base += step;
    }
    panic!("no free block of {count} ports: clear {}", claims.display());
}

/// Gives back the claim [`free_ports`] made of the block at `base`.
pub fn release_ports(base: u16) {
    let _ = fs::remove_file(
        std::env::temp_dir()
            .join("jarvis-dev-ports")
            .join(base.to_string()),
    );
}

/// The first `tool` on this process's `PATH`.
pub fn which(tool: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(tool))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("no {tool} on PATH"))
}

/// A scratch clone of `acme/demo` (a git repository whose `origin` is never fetched), and a
/// `bin` of `git` and `gh` wrappers that log their calls: the rater's real tests
/// (`rater_real.rs`) and the test set's cases (`rater_cases`).
pub struct Scratch {
    pub dir: TempDir,
}

impl Scratch {
    /// The clone with a README, `src/` and `docs/`.
    pub fn new() -> Self {
        let scratch = Self::bare();
        let clone = scratch.clone_dir();
        fs::create_dir_all(clone.join("src")).unwrap();
        fs::create_dir_all(clone.join("docs")).unwrap();
        fs::write(clone.join("README.md"), "# demo\n\nThe run list.\n").unwrap();
        scratch
    }

    /// The clone with no file yet: `git init` and its `origin` only.
    pub fn bare() -> Self {
        let scratch = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        let (clone, bin) = (scratch.clone_dir(), scratch.path("bin"));
        fs::create_dir_all(&clone).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let real_git = which("git");
        script(
            &bin.join("git"),
            &format!(
                "#!/bin/sh\nprintf 'git %s\\n' \"$*\" >> '{log}'\nexec '{git}' \"$@\"\n",
                log = scratch.calls_log().display(),
                git = real_git.display()
            ),
        );
        script(
            &bin.join("gh"),
            &format!(
                "#!/bin/sh\nprintf 'gh %s\\n' \"$*\" >> '{log}'\nexit 1\n",
                log = scratch.calls_log().display()
            ),
        );
        scratch.git(&["init", "-q"]);
        scratch.git(&["remote", "add", "origin", "git@github.com:acme/demo.git"]);
        scratch
    }

    pub fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    pub fn clone_dir(&self) -> PathBuf {
        self.path("demo")
    }

    pub fn calls_log(&self) -> PathBuf {
        self.path("calls.log")
    }

    /// The test's own `git`, the real one, in the clone, with a fixed identity.
    pub fn git(&self, args: &[&str]) -> String {
        testkit::proc::git(&self.clone_dir(), args)
    }

    pub fn commit_all(&self) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "first"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// The calls the wrappers logged.
    pub fn calls(&self) -> String {
        fs::read_to_string(self.calls_log()).unwrap_or_default()
    }

    /// The wrappers as this host's `git` and `gh`, `claude` the one on `PATH`.
    pub fn tools(&self) -> HostTools {
        let path = std::env::var_os("PATH").unwrap_or_default();
        HostTools {
            claude: which("claude"),
            git: Some(self.path("bin/git")),
            gh: Some(self.path("bin/gh")),
            path: std::env::split_paths(&path).collect(),
            home: std::env::home_dir().unwrap(),
        }
    }

    /// The rating's environment with the wrappers as this host's `git` and `gh`.
    pub fn env(&self) -> AgentEnv {
        CliAgent::Claude.env(&ToolPolicy::read_only(), &self.tools())
    }
}

/// The live batch of a snapshot `frame` (its workspace's newest batch); `null` without one.
#[must_use]
pub fn batch(frame: &Value) -> &Value {
    frame["state"]["workspace"]["batches"]
        .as_object()
        .and_then(|batches| {
            batches
                .values()
                .max_by_key(|batch| batch["beganAt"].as_u64())
        })
        .unwrap_or(&Value::Null)
}

/// Whether the Question id `id` is a batch's start card's: `<batch id>-<k>` (`run-<k>`, `b1-<k>`).
#[must_use]
pub fn batch_gate(id: &str) -> bool {
    id.rsplit_once('-').is_some_and(|(prefix, k)| {
        (prefix == "run"
            || prefix.strip_prefix('b').is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            }))
            && !k.is_empty()
            && k.bytes().all(|b| b.is_ascii_digit())
    })
}

/// The `ssh` host `box` behind the stub `ssh`, its helper this engine (a wrapper that notes its
/// pid in `box-helper.pid`), its clone root `box-code`. While `box-down` exists the stub refuses
/// every connection, as a real `ssh` that reaches no host does.
pub fn box_host(site: &Site) -> Value {
    let helper = site.path("ssh-homes/box/.local/share/jarvis-app/bin/jarvis-engine");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    script(
        &helper,
        &format!(
            "#!/bin/sh\nif [ \"$1\" = host ]; then echo $$ > '{pid}'; fi\nexec '{engine}' \"$@\"\n",
            pid = site.path("box-helper.pid").display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        ),
    );
    script(
        &site.path("path/ssh"),
        &format!(
            "#!/bin/sh\nif [ -f '{down}' ]; then echo 'ssh: connect to host box port 22: Connection refused' >&2; exit 255; fi\nPATH='{path}:/usr/bin:/bin' SHELL=/bin/false STUB_SSH_HOME='{homes}' exec '{stub}' \"$@\"\n",
            down = site.path("box-down").display(),
            path = site.path("path").display(),
            homes = site.path("ssh-homes").display(),
            stub = testkit::ssh::stub_ssh().unwrap().display(),
        ),
    );
    json!({
        "name": "box",
        "kind": {"type": "ssh", "alias": "box"},
        "settings": {"claudePath": testkit::claude::fake_claude().unwrap(),
                     "ghPath": site.path("bin/gh"),
                     "cloneRoots": [site.path("box-code")], "qaAddress": null},
    })
}

/// `site`'s served engine with the `ssh` host `box` after the local one, `box` holding a clone
/// of acme/demo too (not trusted yet), up and scanned, against `fake`; and that clone's path.
pub fn with_box(site: &Site, fake: &testkit::github::FakeGithub) -> (Engine, std::path::PathBuf) {
    let git = site.path("box-code/demo/.git");
    fs::create_dir_all(&git).unwrap();
    fs::copy(site.path("code/demo/.git/config"), git.join("config")).unwrap();
    let box_clone = fs::canonicalize(site.path("box-code/demo")).unwrap();
    let mut engine = Engine::serve(site, fake);
    let local = engine.current()["hosts"][0].clone();
    let hosts = json!([
        {"name": local["name"], "kind": local["kind"], "settings": local["settings"]},
        box_host(site),
    ]);
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": hosts}));
    engine.until(|frame| {
        let remote = &frame["hosts"][1];
        remote["state"]["type"] == "ok"
            && remote["clones"].as_array().is_some_and(|c| !c.is_empty())
    });
    (engine, box_clone)
}

/// Trusts `clone` in the site's `claude` config, as the user's own trust prompt would.
pub fn trust(site: &Site, clone: &std::path::Path) {
    let path = site.claude_config().join(".claude.json");
    let mut config: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    config["projects"][clone.to_str().unwrap()] = json!({"hasTrustDialogAccepted": true});
    fs::write(&path, config.to_string()).unwrap();
}
