//! The own steps' I/O (user-flow P4 Task 5, D13) through the real helper of a `local` host, in a
//! real git worktree of a temp clone (`<clone>/.claude/worktrees/gh-1`, `origin/HEAD` set): an
//! own command runs as a Check with the one command (`work::checks::run_own_command`: the
//! install first, under the agent's session lock, the repository's own Checks left out), and a
//! fresh agent is one read-only `-p` on the fake `claude` whose last line is `PASS` or
//! `FAIL: <reason>` (`work::review::ask_fresh_agent`).
//!
//! The helper runs behind a wrapper script that pins `PATH` and `HOME` and names the fake's
//! fixtures and log. Every wait is bounded by [`WAIT`]. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use jarvis_engine::domain::checks::ChecksResult;
use jarvis_engine::domain::own_step::FreshVerdict;
use jarvis_engine::domain::repo_setup::{Command, ResolvedSetup};
use jarvis_engine::domain::routing::{Effort, ModelClass, Tier};
use jarvis_engine::domain::worker::WorkerName;
use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, ItemId, OwnStepId, RepoName, WorkOutcome,
};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::checks::{
    ChecksOrder, OwnCommandOrder, own_command_setup, run_own_command,
};
use jarvis_engine::work::review::{FreshOrder, ask_fresh_agent};
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::proc::{git, script};
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(90);

/// A temp host: a home, the clone `repos/demo` of `acme/demo` with `origin/HEAD` at its first
/// commit, and the Worker `gh-1`'s worktree on a branch one commit past it, which adds `files`.
struct Site {
    dir: TempDir,
}

impl Site {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self { dir };
        fs::create_dir_all(site.path("home")).unwrap();
        fs::create_dir_all(site.path("fixtures/fresh")).unwrap();
        let clone = site.path("repos/demo");
        fs::create_dir_all(&clone).unwrap();
        git(&clone, &["init", "-q", "-b", "main"]);
        git(
            &clone,
            &["remote", "add", "origin", "git@github.com:acme/demo.git"],
        );
        fs::write(clone.join("README.md"), "demo\n").unwrap();
        fs::write(clone.join(".gitignore"), ".claude/\ninstalled\n").unwrap();
        git(&clone, &["add", "-A"]);
        git(&clone, &["commit", "-q", "-m", "first"]);
        git(&clone, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(
            &clone,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        git(
            &clone,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "worktree-gh-1",
                ".claude/worktrees/gh-1",
            ],
        );
        let worktree = site.worktree();
        for (path, text) in files {
            fs::write(worktree.join(path), text).unwrap();
        }
        git(&worktree, &["add", "-A"]);
        git(&worktree, &["commit", "-q", "-m", "the change"]);
        let wrapper = format!(
            "#!/bin/sh\nPATH='/usr/bin:/bin' HOME='{home}' \
             FAKE_CLAUDE_FIXTURES='{fixtures}' FAKE_CLAUDE_LOG='{log}' \
             exec '{engine}' \"$@\"\n",
            home = site.path("home").display(),
            fixtures = site.path("fixtures").display(),
            log = site.path("claude.log").display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        );
        script(&site.path("helper"), &wrapper);
        site
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn worktree(&self) -> PathBuf {
        self.path("repos/demo/.claude/worktrees/gh-1")
    }

    /// The worktree's `HEAD`, short.
    fn head(&self) -> String {
        git(&self.worktree(), &["rev-parse", "--short=12", "HEAD"])
            .trim()
            .to_owned()
    }

    /// The fake's calls (an end's line has no `argv`).
    fn calls(&self) -> Vec<Value> {
        fs::read_to_string(self.path("claude.log"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|line| line.get("argv").is_some())
            .collect()
    }

    /// The `local` host, its `claude` the fake, its clone root `repos`, connected and scanned.
    async fn hosts(&self) -> Hosts {
        let config = HostConfig {
            name: HostName::new("this-pc").unwrap(),
            kind: HostKind::Local,
            settings: HostSettings {
                claude_path: Some(testkit::claude::fake_claude().unwrap()),
                gh_path: None,
                clone_roots: vec![self.path("repos")],
                qa_address: None,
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

    /// The own command `command` run at this site's head, the repository's Setup `setup`.
    async fn own_command(&self, setup: ResolvedSetup, command: &str) -> ChecksResult {
        let hosts = self.hosts().await;
        let order = OwnCommandOrder {
            step: OwnStepId::new("o1").unwrap(),
            checks: ChecksOrder {
                item: ItemId::new("acme-demo-1").unwrap(),
                host: None,
                repo: RepoName::new("acme/demo").unwrap(),
                name: WorkerName::new("gh-1").unwrap(),
                sha: self.head(),
                setup: own_command_setup(setup, Command::parse(command).unwrap()),
            },
        };
        let outcome = tokio::time::timeout(WAIT, run_own_command(hosts.tokens(), order))
            .await
            .expect("the command ends");
        let WorkOutcome::OwnCommandRan { result, step, .. } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(step.as_str(), "o1");
        result
    }

    /// The fresh agent of acme/demo#1's own step `o2`, answering as `fixture` says.
    async fn fresh(&self, fixture: Option<&Value>) -> Result<FreshVerdict, String> {
        if let Some(fixture) = fixture {
            fs::write(
                self.path("fixtures/fresh/acme-demo-1.json"),
                fixture.to_string(),
            )
            .unwrap();
        }
        let hosts = self.hosts().await;
        let order = FreshOrder {
            item: ItemId::new("acme-demo-1").unwrap(),
            step: OwnStepId::new("o2").unwrap(),
            repo: RepoName::new("acme/demo").unwrap(),
            name: Some(WorkerName::new("gh-1").unwrap()),
            sha: Some(self.head()),
            n: "1".to_owned(),
            step_name: "Docs check".to_owned(),
            text: "Check the README names every flag.".to_owned(),
            instructions: None,
            plan: None,
            tier: Tier::new(ModelClass::C2, Effort::Medium),
            host: None,
        };
        let (outcome, _) = tokio::time::timeout(WAIT, ask_fresh_agent(hosts.tokens(), None, order))
            .await
            .expect("the agent ends");
        let WorkOutcome::FreshAgentAnswered { outcome, step, .. } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(step.as_str(), "o2");
        outcome
    }
}

/// A Setup with the Check `checks` and the install `install`.
fn setup(install: Option<&str>, checks: &[&str]) -> ResolvedSetup {
    let mut setup = ResolvedSetup::defaults();
    setup.install.value = install.map(|text| Command::parse(text).unwrap());
    setup.checks.value = checks
        .iter()
        .map(|text| Command::parse(text).unwrap())
        .collect();
    setup
}

/// Spec §9.5 Done when: an own command that fails is a Check's fail (its command and tail),
/// which the rules turn into a fix round and, past it, a block of the PR. The repository's own
/// Checks do not run in the step (theirs is step 8).
#[tokio::test]
async fn an_own_command_that_fails_is_a_checks_fail() {
    let site = Site::new(&[
        ("repo-check.sh", "exit 5\n"),
        ("lint.sh", "echo 'lint: 2 errors' >&2\nexit 2\n"),
    ]);

    let result = site
        .own_command(setup(None, &["sh repo-check.sh"]), "sh lint.sh")
        .await;

    let ChecksResult::Failed {
        command,
        code,
        tail,
    } = result
    else {
        panic!("{result:?}");
    };
    assert_eq!((command.as_str(), code), ("sh lint.sh", Some(2)));
    assert!(tail.contains("lint: 2 errors"), "{tail}");
}

/// The install runs first, then the command, under the agent's session lock (as a Check).
#[tokio::test]
async fn an_own_command_runs_after_the_install_under_the_lock() {
    let lock_check = "[ -n \"$GIT_CONFIG_COUNT\" ] || exit 7\n[ -z \"$GH_TOKEN\" ] || exit 8\n[ -e installed ] || exit 9\n";
    let site = Site::new(&[("install.sh", "touch installed\n"), ("lint.sh", lock_check)]);

    let result = site
        .own_command(setup(Some("sh install.sh"), &[]), "sh lint.sh")
        .await;

    assert_eq!(result, ChecksResult::Passed);
}

/// A fresh agent's last line: `PASS` (the fake's default), or `FAIL: <reason>`; a read-only
/// `-p` in the Worker's worktree, the step named on its first line.
#[tokio::test]
async fn a_fresh_agent_answers_pass_or_fail() {
    let site = Site::new(&[("README.md", "demo --dry-run\n")]);

    assert_eq!(site.fresh(None).await, Ok(FreshVerdict::Pass));
    let failed = site
        .fresh(Some(
            &json!({"answers": ["The README misses --force.\nFAIL: README misses --force"]}),
        ))
        .await;

    assert_eq!(
        failed,
        Ok(FreshVerdict::Fail("README misses --force".to_owned()))
    );
    let calls = site.calls();
    let call = calls.last().unwrap();
    assert!(
        call["stdin"]
            .as_str()
            .unwrap()
            .starts_with("Check one step for GitHub issue #1 in acme/demo: Docs check."),
        "{call}"
    );
    assert!(
        call["cwd"]
            .as_str()
            .unwrap()
            .ends_with(".claude/worktrees/gh-1"),
        "{call}"
    );
    let argv: Vec<&str> = call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        argv.windows(2)
            .any(|pair| pair == ["--tools", "Read,Grep,Glob"]),
        "read-only: {argv:?}"
    );
}

/// A last line that is neither `PASS` nor `FAIL:` is a call that failed (tried twice), never a
/// FAIL: the rules give it no fix round.
#[tokio::test]
async fn a_fresh_agent_with_no_verdict_is_a_call_that_failed() {
    let site = Site::new(&[("NOTES.md", "notes\n")]);

    let outcome = site
        .fresh(Some(&json!({"answers": ["I think it is fine."]})))
        .await;

    assert_eq!(
        outcome,
        Err("its last line is neither PASS nor FAIL: <reason>".to_owned())
    );
    assert_eq!(site.calls().len(), 2, "tried twice");
}
