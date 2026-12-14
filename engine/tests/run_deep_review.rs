//! The Review desk's deep review run (Task 17b, `work::deep_review`) through the real helper of
//! a `local` host, the fake `claude` and the fake command reviewer. The PR comes from a local
//! bare repository (`bare/acme/api.git`, its `refs/pull/482/head` the PR's head): the clone's
//! `origin` stays GitHub's URL, which the helper's test-only global git config rewrites to the
//! bare one, so no fetch reaches GitHub. The PR's head commits the install and check scripts,
//! which append a line to a log outside the clone: a line there means the head's code ran.
//!
//! The helper runs behind a wrapper script that pins `PATH`, `HOME` and `SHELL` (a shell whose
//! interactive `PATH` holds the site's `bin`, where the fake reviewer is linked as `codex`).
//! Every wait is bounded by [`WAIT`]. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::collections::BTreeSet;
use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_engine::domain::deep_review::{DeepChecks, DeepRun, reviewers};
use jarvis_engine::domain::prompt::{PromptStep, shipped};
use jarvis_engine::domain::repo_settings::RepoSettings;
use jarvis_engine::domain::repo_setup::{Command, MachineTie, Part, ResolvedSetup};
use jarvis_engine::domain::review::{CommandPreset, ReviewSetup, ReviewerSpec};
use jarvis_engine::domain::worker::WorkerName;
use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, ItemId, RepoName, WorkOutcome,
};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::deep_review::{DeepPlaces, DeepReviewOrder, run_deep_review};
use jarvis_engine::work::quick_read::{FetchLocks, StillWanted};
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::proc::{git, script};
use tokio::sync::{mpsc, watch};

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(90);

/// The PR every test reviews.
const PR: u32 = 482;

/// A site: a home, the helper's `claude` folder, a `bin` on the interactive `PATH`, the fakes'
/// fixtures and logs, the bare repository with `main` and the PR head, the clone `repos/api`,
/// and the helper's wrapper.
struct Site {
    dir: TempDir,
}

impl Site {
    fn new() -> Self {
        let site = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["home", "claude", "bin", "fixtures/review", "repos"] {
            fs::create_dir_all(site.path(folder)).unwrap();
        }
        let work = site.path("work");
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        fs::write(work.join("README.md"), "api\n").unwrap();
        fs::write(work.join(".gitignore"), ".claude/\ninstalled\n").unwrap();
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", "first"]);
        let bare = site.path("bare/acme/api.git");
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        git(
            &work,
            &["clone", "-q", "--bare", ".", bare.to_str().unwrap()],
        );
        let clone = site.clone_dir();
        git(
            site.dir.path(),
            &[
                "clone",
                "-q",
                bare.to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        );
        git(
            &clone,
            &[
                "remote",
                "set-url",
                "origin",
                "https://github.com/acme/api.git",
            ],
        );
        fs::write(
            site.path("gitconfig"),
            format!(
                "[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n",
                site.path("bare").display()
            ),
        )
        .unwrap();
        script(
            &site.path("shell"),
            &format!(
                "#!/bin/sh\nPATH=\"{}:$PATH\"; export PATH\nexec /bin/sh -c \"$2\"\n",
                site.path("bin").display()
            ),
        );
        let wrapper = format!(
            "#!/bin/sh\nPATH='/usr/bin:/bin' HOME='{home}' SHELL='{shell}' CLAUDE_CONFIG_DIR='{claude}' GIT_CONFIG_GLOBAL='{config}' GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file FAKE_CLAUDE_FIXTURES='{fixtures}' FAKE_CLAUDE_LOG='{claude_log}' FAKE_REVIEWER_FIXTURES='{fixtures}' FAKE_REVIEWER_LOG='{reviewer_log}' exec '{engine}' \"$@\"\n",
            home = site.path("home").display(),
            shell = site.path("shell").display(),
            claude = site.path("claude").display(),
            config = site.path("gitconfig").display(),
            fixtures = site.path("fixtures").display(),
            claude_log = site.path("claude.log").display(),
            reviewer_log = site.path("reviewer.log").display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        );
        script(&site.path("helper"), &wrapper);
        site.answers(&json!({"answers": [{"findings": [
            {"severity": "minor", "path": "src/export.rs", "line": 1, "text": "say how often it tries"}
        ]}]}));
        site
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn clone_dir(&self) -> PathBuf {
        self.path("repos/api")
    }

    fn worktree(&self) -> PathBuf {
        self.path("repos/api/.claude/worktrees/gh-482-deep")
    }

    /// The fake `claude` reviewer's answers to #482's review, in order.
    fn answers(&self, fixture: &Value) {
        fs::write(
            self.path("fixtures/review/acme-api-482.json"),
            fixture.to_string(),
        )
        .unwrap();
    }

    /// The PR's head: a commit on `from` that writes `files` and the install and check scripts,
    /// pushed to the bare repository's `refs/pull/482/head`; its oid.
    fn push_head(&self, from: &str, files: &[(&str, &str)]) -> String {
        let work = self.path("work");
        git(&work, &["checkout", "-q", "-B", "pr", from]);
        let ran = self.path("ran.log");
        let scripts = [
            (
                "install.sh",
                format!("echo install >> '{}'\ntouch installed\n", ran.display()),
            ),
            (
                "check.sh",
                format!(
                    "test -f '{}' || exit 3\necho check >> '{}'\n",
                    self.path("build-place").display(),
                    ran.display()
                ),
            ),
        ];
        for (path, text) in scripts {
            fs::write(work.join(path), text).unwrap();
        }
        for (path, text) in files {
            let path = work.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", "the PR"]);
        let bare = self.path("bare/acme/api.git");
        git(
            &work,
            &[
                "push",
                "-q",
                "-f",
                bare.to_str().unwrap(),
                &format!("HEAD:refs/pull/{PR}/head"),
            ],
        );
        git(&work, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    /// The branch `name` in the bare repository, one commit past `main` that writes `file`:
    /// made after the clone, so the clone has no `origin/<name>` until a fetch.
    fn push_branch(&self, name: &str, file: &str) {
        let work = self.path("work");
        git(&work, &["checkout", "-q", "-B", name, "main"]);
        let path = work.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "only on the base\n").unwrap();
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", file]);
        let bare = self.path("bare/acme/api.git");
        git(
            &work,
            &[
                "push",
                "-q",
                "-f",
                bare.to_str().unwrap(),
                &format!("HEAD:refs/heads/{name}"),
            ],
        );
    }

    /// The fake reviewer linked into `bin` as `name`, answering as `fixture` says.
    fn reviewer(&self, name: &str, fixture: &Value) {
        let fake = testkit::reviewer::fake_reviewer().unwrap();
        std::os::unix::fs::symlink(fake, self.path(&format!("bin/{name}"))).unwrap();
        fs::write(
            self.path(&format!("fixtures/{name}.json")),
            fixture.to_string(),
        )
        .unwrap();
    }

    /// The `local` host `this-pc` with the fake `claude`, scanned.
    async fn hosts(&self) -> Hosts {
        let config = HostConfig {
            name: this_pc(),
            kind: HostKind::Local,
            settings: HostSettings {
                claude_path: Some(testkit::claude::fake_claude().unwrap()),
                gh_path: None,
                clone_roots: vec![self.path("repos")],
                ..HostSettings::default()
            },
        };
        let (tx, mut events) = mpsc::channel(64);
        tokio::spawn(async move { while events.recv().await.is_some() {} });
        let options = HostsOptions {
            local_helper: Some(self.path("helper")),
            retry: |_| Duration::from_millis(100),
            ..HostsOptions::default()
        };
        let hosts = Hosts::with_options(vec![config], tx, options);
        assert!(hosts.tokens().scanned(WAIT).await, "the host scanned");
        hosts
    }

    /// The calls the log at `rest` holds (an end's line has no `argv`).
    fn calls(&self, rest: &str) -> Vec<Value> {
        testkit::claude::log_lines(&self.path(rest))
            .into_iter()
            .filter(|line| line.get("argv").is_some())
            .collect()
    }

    /// What of the head's code ran: the install's and the check's lines.
    fn ran(&self) -> Vec<String> {
        fs::read_to_string(self.path("ran.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The deep review of `order` on this-pc with `places`, bounded by [`WAIT`], while the
    /// state wants it: its outcome.
    async fn run(
        &self,
        hosts: &Hosts,
        places: TestPlaces,
        order: DeepReviewOrder,
    ) -> Result<DeepRun, String> {
        let key = (order.item.clone(), order.head.clone());
        let (_wanting, wanted) = watch::channel(BTreeSet::from([key]));
        self.run_while(hosts, places, order, wanted).await
    }

    /// [`Site::run`] while `wanted` holds the review items and heads the state still wants.
    async fn run_while(
        &self,
        hosts: &Hosts,
        places: TestPlaces,
        order: DeepReviewOrder,
        wanted: watch::Receiver<BTreeSet<(ItemId, String)>>,
    ) -> Result<DeepRun, String> {
        let head = order.head.clone();
        let still = StillWanted::new(order.item.clone(), head.clone(), wanted);
        let (outcome, _) = tokio::time::timeout(
            WAIT,
            run_deep_review(
                hosts.tokens(),
                None,
                (FetchLocks::default(), places, still),
                (this_pc(), tokio::time::Instant::now() + WAIT),
                order,
            ),
        )
        .await
        .expect("the deep review ends");
        let WorkOutcome::DeepReviewed {
            item: reviewed,
            head: at,
            outcome,
        } = outcome
        else {
            panic!("no deep review outcome: {outcome:?}");
        };
        assert_eq!((reviewed, at), (item(), head));
        outcome
    }

    /// A filter driver in the clone's own config whose smudge leaves the file `marker`: a
    /// checkout that runs it shows.
    fn filter_driver(&self) {
        git(
            &self.clone_dir(),
            &[
                "config",
                "filter.marker.smudge",
                &format!("touch '{}'; cat", self.path("marker").display()),
            ],
        );
    }
}

/// The places a test hands the run: each build place it takes makes the file `build-place`
/// (which the PR's check script needs) until it is given back, and every take is noted.
#[derive(Clone, Default)]
struct TestPlaces {
    site: Option<PathBuf>,
    taken: Arc<Mutex<Vec<&'static str>>>,
}

impl TestPlaces {
    fn on(site: &Site) -> Self {
        Self {
            site: Some(site.path("build-place")),
            taken: Arc::default(),
        }
    }

    fn taken(&self) -> Vec<&'static str> {
        self.taken.lock().unwrap().clone()
    }
}

/// A build place a test holds: its file goes when it is given back.
struct Held(Option<PathBuf>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(file) = &self.0 {
            let _ = fs::remove_file(file);
        }
    }
}

impl DeepPlaces for TestPlaces {
    type Place = Held;

    fn model(&self, _host: &HostName) -> impl Future<Output = Held> + Send {
        self.taken.lock().unwrap().push("model");
        std::future::ready(Held(None))
    }

    fn build(&self, _host: &HostName) -> impl Future<Output = Held> + Send {
        self.taken.lock().unwrap().push("build");
        if let Some(file) = &self.site {
            fs::write(file, "held\n").unwrap();
        }
        std::future::ready(Held(self.site.clone()))
    }
}

fn this_pc() -> HostName {
    HostName::new("this-pc").unwrap()
}

fn item() -> ItemId {
    ItemId::new("acme-api-482").unwrap()
}

fn command(text: &str) -> Command {
    Command::parse(text).unwrap()
}

/// A Setup whose install and Check are the PR head's scripts.
fn scripts_setup() -> ResolvedSetup {
    let mut setup = ResolvedSetup::defaults();
    setup.install.value = Some(command("sh install.sh"));
    setup.checks.value = vec![command("sh check.sh")];
    setup
}

fn claude() -> ReviewerSpec {
    ReviewerSpec::Claude {
        class: None,
        effort: None,
    }
}

fn codex() -> ReviewerSpec {
    ReviewerSpec::Command {
        preset: CommandPreset::Codex,
        argv: Vec::new(),
    }
}

/// The deep review of #482 at `head` into `base` as the actor orders it: the reviewers the
/// domain decides of step 9's `review` for a head that `runs_code`, step 9 shipped, the
/// defaults' bounds, the head's scripts as the Setup.
fn order(head: &str, base: &str, review: &ReviewSetup, runs_code: bool) -> DeepReviewOrder {
    DeepReviewOrder {
        item: item(),
        repo: RepoName::new("acme/api").unwrap(),
        n: PR,
        head: head.to_owned(),
        base: base.to_owned(),
        worker: WorkerName::new("gh-482-deep").unwrap(),
        tie: MachineTie::All,
        reviewers: reviewers(review, runs_code),
        runs_code,
        title: "Try the export again".to_owned(),
        step: shipped(PromptStep::Review),
        bounds: RepoSettings::defaults().bounds(),
        setup: scripts_setup(),
    }
}

fn claude_only() -> ReviewSetup {
    ReviewSetup {
        reviewers: vec![claude()],
        ..ReviewSetup::default()
    }
}

fn argv_of(call: &Value) -> Vec<&str> {
    call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect()
}

/// A PR on `release` is diffed against `release`, fetched fresh at the run (the clone had no
/// `origin/release`): the reviewer reads the PR's file, never `release`'s own commit as if the
/// PR made it, and the default branch is not the base.
#[tokio::test]
async fn a_deep_review_diffs_against_the_prs_base() {
    let site = Site::new();
    site.push_branch("release", "release-notes.md");
    let head = site.push_head("release", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;

    let run = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&head, "release", &claude_only(), false),
        )
        .await
        .unwrap();

    assert_eq!(run.findings.len(), 1, "{run:?}");
    let calls = site.calls("claude.log");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let prompt = calls[0]["stdin"].as_str().unwrap();
    assert!(prompt.contains("+fn retry() {}"), "{prompt}");
    assert!(!prompt.contains("release-notes.md"), "{prompt}");
    assert!(
        prompt.contains("Review the change for pull request #482 in acme/api."),
        "{prompt}"
    );
}

/// A push between the press and the fetch: the fetched head is not the order's, so nothing is
/// reviewed and the run says the head moved.
#[tokio::test]
async fn a_deep_review_runs_at_the_head_oid_it_was_asked_for() {
    let site = Site::new();
    let asked = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    site.push_head("main", &[("src/export.rs", "fn retry_twice() {}\n")]);
    let hosts = site.hosts().await;

    let outcome = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&asked, "main", &claude_only(), true),
        )
        .await;

    let reason = outcome.unwrap_err();
    assert!(reason.contains("head moved"), "{reason}");
    assert_eq!(site.calls("claude.log").len(), 0);
    assert!(site.ran().is_empty(), "{:?}", site.ran());
}

/// The install and the checks run only while the run holds a build place on the machine: the
/// head's check fails without the place's file, and passes here. The reviewers held one model
/// place before it.
#[tokio::test]
async fn the_checks_hold_a_build_place() {
    let site = Site::new();
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let places = TestPlaces::on(&site);

    let run = site
        .run(
            &hosts,
            places.clone(),
            order(&head, "main", &claude_only(), true),
        )
        .await
        .unwrap();

    assert_eq!(run.checks, DeepChecks::Passed);
    assert_eq!(places.taken(), ["model", "build"]);
    assert!(
        !site.path("build-place").exists(),
        "the place is given back"
    );
}

/// A head in a fork runs no code: the Claude reviewer reads it, and neither the install nor a
/// Check reaches the helper.
#[tokio::test]
async fn a_fork_head_runs_no_install_and_no_checks() {
    let site = Site::new();
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let places = TestPlaces::on(&site);

    let run = site
        .run(
            &hosts,
            places.clone(),
            order(&head, "main", &claude_only(), false),
        )
        .await
        .unwrap();

    assert_eq!(run.checks, DeepChecks::HeadInFork);
    assert_eq!(run.findings.len(), 1, "{run:?}");
    assert_eq!(site.calls("claude.log").len(), 1);
    assert!(site.ran().is_empty(), "{:?}", site.ran());
    assert_eq!(places.taken(), ["model"]);
}

/// F13: on a fork head the domain's order names only the Claude reviewer of a step 9 that also
/// has codex, and the run runs exactly that: the fake codex is never called.
#[tokio::test]
async fn a_fork_head_runs_no_command_reviewer() {
    let site = Site::new();
    site.reviewer(
        "codex",
        &json!({"mode": "findings", "findings": "FINDING Important src/export.rs:1 — x\nEND FINDINGS\n"}),
    );
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let review = ReviewSetup {
        reviewers: vec![claude(), codex()],
        ..ReviewSetup::default()
    };

    let run = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&head, "main", &review, false),
        )
        .await
        .unwrap();

    assert_eq!(run.findings.len(), 1, "{run:?}");
    assert_eq!(site.calls("reviewer.log").len(), 0);
    assert_eq!(site.calls("claude.log").len(), 1);
}

/// The Claude reviewer on a fork head loads nothing the fork's folder holds: no MCP server of
/// `.mcp.json`, no settings file of `.claude/`, every hook off, and read-only tools with Bash
/// disallowed.
#[tokio::test]
async fn a_fork_heads_claude_reviewer_loads_nothing_of_the_fork() {
    let site = Site::new();
    let head = site.push_head(
        "main",
        &[
            ("src/export.rs", "fn retry() {}\n"),
            (".mcp.json", "{\"mcpServers\": {}}\n"),
        ],
    );
    let hosts = site.hosts().await;

    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&head, "main", &claude_only(), false),
    )
    .await
    .unwrap();

    let calls = site.calls("claude.log");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let argv = argv_of(&calls[0]);
    let after = |flag: &str| {
        argv.iter()
            .position(|word| *word == flag)
            .and_then(|at| argv.get(at + 1))
            .copied()
    };
    assert!(argv.contains(&"--strict-mcp-config"), "{argv:?}");
    assert_eq!(after("--setting-sources"), Some(""), "{argv:?}");
    assert_eq!(
        after("--settings"),
        Some(r#"{"disableAllHooks":true}"#),
        "{argv:?}"
    );
    assert_eq!(after("--tools"), Some("Read,Grep,Glob"), "{argv:?}");
    assert_eq!(after("--disallowedTools"), Some("Bash"), "{argv:?}");
    assert_eq!(
        PathBuf::from(calls[0]["cwd"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        site.worktree().canonicalize().unwrap()
    );
}

/// A head in the repository itself runs the install, then the Check, in the worktree at the
/// head, beside its reviewers.
#[tokio::test]
async fn a_same_repository_head_runs_the_install_and_the_checks() {
    let site = Site::new();
    site.reviewer(
        "codex",
        &json!({"mode": "findings", "findings": "END FINDINGS\n"}),
    );
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let review = ReviewSetup {
        reviewers: vec![claude(), codex()],
        ..ReviewSetup::default()
    };

    let run = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&head, "main", &review, true),
        )
        .await
        .unwrap();

    assert_eq!(run.checks, DeepChecks::Passed);
    assert_eq!(site.ran(), ["install", "check"]);
    assert_eq!(site.calls("reviewer.log").len(), 1);
}

/// Task 17c: the run reads which lines of the PR's diff a draft's thread may name: those the
/// head adds, and no line of a file the PR leaves as it is.
#[tokio::test]
async fn the_run_reads_the_lines_a_thread_may_name() {
    let site = Site::new();
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let review = ReviewSetup {
        reviewers: vec![claude()],
        ..ReviewSetup::default()
    };

    let run = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&head, "main", &review, false),
        )
        .await
        .unwrap();

    let lines = run.lines.expect("the diff's lines read");
    assert!(lines.holds("src/export.rs", 1));
    assert!(!lines.holds("src/export.rs", 2));
    assert!(!lines.holds("README.md", 1));
}

/// "Deep review again": the second press names the same worktree while the first is there; the
/// run resets it and its branch to the new head, and its checks run there.
#[tokio::test]
async fn deep_review_again_resets_the_worktree_to_the_new_head() {
    let site = Site::new();
    site.answers(&json!({"answers": [{"findings": []}, {"findings": []}]}));
    let first = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&first, "main", &claude_only(), true),
    )
    .await
    .unwrap();
    fs::write(
        site.worktree().join("left-behind.txt"),
        "a check's output\n",
    )
    .unwrap();
    let second = site.push_head("pr", &[("src/size.rs", "fn size() {}\n")]);

    let run = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&second, "main", &claude_only(), true),
        )
        .await
        .unwrap();

    assert_eq!(run.checks, DeepChecks::Passed);
    let at = git(&site.worktree(), &["rev-parse", "HEAD"]);
    assert_eq!(at.trim(), second);
    let branch = git(
        &site.clone_dir(),
        &["rev-parse", "refs/heads/worktree-gh-482-deep"],
    );
    assert_eq!(branch.trim(), second);
    assert!(!site.worktree().join("left-behind.txt").exists());
}

/// A reviewer that does not run fails the deep review with its reason: a draft without it
/// would read as a review it never made.
#[tokio::test]
async fn a_reviewer_that_does_not_run_fails_the_deep_review() {
    let site = Site::new();
    site.reviewer("codex", &json!({"mode": "fail"}));
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let review = ReviewSetup {
        reviewers: vec![codex()],
        ..ReviewSetup::default()
    };

    let outcome = site
        .run(
            &hosts,
            TestPlaces::on(&site),
            order(&head, "main", &review, true),
        )
        .await;

    let reason = outcome.unwrap_err();
    assert!(reason.contains("codex"), "{reason}");
    assert!(site.ran().is_empty(), "{:?}", site.ran());
}

/// The Checks' Parts are read against the PR's base too: a Part only `release` touches is no
/// part of a PR on `release`, so its Check does not run.
#[tokio::test]
async fn a_part_only_the_base_touches_runs_no_check() {
    let site = Site::new();
    site.push_branch("release", "docs/notes.md");
    let head = site.push_head(
        "release",
        &[
            ("src/export.rs", "fn retry() {}\n"),
            (
                "docs-check.sh",
                &format!("echo docs >> '{}'\n", site.path("ran.log").display()),
            ),
        ],
    );
    let hosts = site.hosts().await;
    let mut order = order(&head, "release", &claude_only(), true);
    order.setup.parts.value = vec![Part {
        path: "docs".to_owned(),
        checks: vec![command("sh docs-check.sh")],
        dev_server: None,
    }];

    let run = site
        .run(&hosts, TestPlaces::on(&site), order)
        .await
        .unwrap();

    assert_eq!(run.checks, DeepChecks::Passed);
    assert_eq!(site.ran(), ["install", "check"]);
}

/// A deep review the state no longer wants (its item ended, or its press is gone) ends with
/// nothing reviewed: no paid call once its model place is granted.
#[tokio::test]
async fn a_deep_review_no_longer_wanted_makes_no_call() {
    let site = Site::new();
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let (_wanting, wanted) = watch::channel(BTreeSet::new());

    let outcome = site
        .run_while(
            &hosts,
            TestPlaces::on(&site),
            order(&head, "main", &claude_only(), true),
            wanted,
        )
        .await;

    assert_eq!(outcome, Err("the deep review stopped".to_owned()));
    assert_eq!(site.calls("claude.log").len(), 0);
    assert!(site.ran().is_empty(), "{:?}", site.ran());
}

/// A fork's `.gitattributes` names a filter driver of the user's config: its checkout runs
/// none, so no program of the user's runs on the fork's files with the user's credentials.
#[tokio::test]
async fn a_fork_heads_checkout_runs_no_filter_driver() {
    let site = Site::new();
    site.filter_driver();
    let head = site.push_head(
        "main",
        &[
            (".gitattributes", "*.txt filter=marker\n"),
            ("notes.txt", "a note\n"),
        ],
    );
    let hosts = site.hosts().await;

    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&head, "main", &claude_only(), false),
    )
    .await
    .unwrap();

    assert!(!site.path("marker").exists(), "a filter driver ran");
    assert_eq!(
        fs::read_to_string(site.worktree().join("notes.txt")).unwrap(),
        "a note\n"
    );
}

/// The test's own filter driver runs on a checkout that keeps the drivers: a head in the
/// repository itself, whose checks build with the repository's own setup.
#[tokio::test]
async fn a_same_repository_heads_checkout_keeps_the_filter_drivers() {
    let site = Site::new();
    site.filter_driver();
    let head = site.push_head(
        "main",
        &[
            (".gitattributes", "*.txt filter=marker\n"),
            ("notes.txt", "a note\n"),
        ],
    );
    let hosts = site.hosts().await;

    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&head, "main", &claude_only(), true),
    )
    .await
    .unwrap();

    assert!(site.path("marker").exists(), "the filter driver ran");
}

/// A fork's symlink is checked out as a small file that names its target: the reviewer's Read
/// cannot follow it to a file of the user's (a key, a credential) and put it in the draft.
#[tokio::test]
async fn a_fork_heads_symlink_is_a_file_that_names_its_target() {
    let site = Site::new();
    let work = site.path("work");
    git(&work, &["checkout", "-q", "main"]);
    std::os::unix::fs::symlink("/etc/hostname", work.join("secret")).unwrap();
    let head = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;

    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&head, "main", &claude_only(), false),
    )
    .await
    .unwrap();

    let secret = site.worktree().join("secret");
    assert!(fs::symlink_metadata(&secret).unwrap().file_type().is_file());
    assert_eq!(fs::read_to_string(&secret).unwrap(), "/etc/hostname");
}

/// A fork's deep review after one of the repository's own head, on the same worktree, at a head
/// that keeps the same symlink: a checkout over the earlier tree would leave the unchanged link
/// a symlink, so the fork's goes into a worktree made afresh, where it is a plain file.
#[tokio::test]
async fn a_fork_review_after_a_same_repository_one_makes_its_worktree_afresh() {
    let site = Site::new();
    site.answers(&json!({"answers": [{"findings": []}, {"findings": []}]}));
    let work = site.path("work");
    git(&work, &["checkout", "-q", "main"]);
    std::os::unix::fs::symlink("/etc/hostname", work.join("secret")).unwrap();
    let first = site.push_head("main", &[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&first, "main", &claude_only(), true),
    )
    .await
    .unwrap();
    let secret = site.worktree().join("secret");
    assert!(
        fs::symlink_metadata(&secret)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let second = site.push_head("pr", &[("src/size.rs", "fn size() {}\n")]);

    site.run(
        &hosts,
        TestPlaces::on(&site),
        order(&second, "main", &claude_only(), false),
    )
    .await
    .unwrap();

    assert!(fs::symlink_metadata(&secret).unwrap().file_type().is_file());
    let at = git(&site.worktree(), &["rev-parse", "HEAD"]);
    assert_eq!(at.trim(), second);
}
