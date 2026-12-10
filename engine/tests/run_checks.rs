//! The run of a repository's checks (`work::checks`, user-flow P1 Task 9) through the real helper
//! of a `local` host, in a real git worktree of a temp clone (`<clone>/.claude/worktrees/gh-1`,
//! `origin/HEAD` set), with real `sh` scripts as the checks: a failing script's tail, a dirty
//! worktree, a program that is not there, and the session lock on a command's environment.
//!
//! The helper runs behind a wrapper script that pins `PATH` and `HOME`. Every wait is bounded by
//! [`WAIT`]. Unix only.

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
use jarvis_engine::domain::clean_up::IgnoredRead;
use jarvis_engine::domain::repo_setup::{Command, ResolvedSetup};
use jarvis_engine::domain::worker::WorkerName;
use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, ItemId, RepoName, WorkOutcome,
};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::checks::{ChecksOrder, run_checks};
use tempfile::TempDir;
use testkit::proc::{git, script};
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(60);

/// A temp host: a home, the clone `repos/demo` of `acme/demo` with `origin/HEAD` at its first
/// commit, and the Worker `gh-1`'s worktree on a branch one commit past it.
struct Site {
    dir: TempDir,
}

impl Site {
    /// A site whose worktree commit adds `files` (path and text).
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self { dir };
        fs::create_dir_all(site.path("home")).unwrap();
        let clone = site.clone_dir();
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
            let file = worktree.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        git(&worktree, &["add", "-A"]);
        git(&worktree, &["commit", "-q", "-m", "the change"]);
        let wrapper = format!(
            "#!/bin/sh\nPATH='/usr/bin:/bin' HOME='{home}' exec '{engine}' \"$@\"\n",
            home = site.path("home").display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        );
        script(&site.path("helper"), &wrapper);
        site
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn clone_dir(&self) -> PathBuf {
        self.path("repos/demo")
    }

    fn worktree(&self) -> PathBuf {
        self.clone_dir().join(".claude/worktrees/gh-1")
    }

    /// The worktree's `HEAD`, short.
    fn head(&self) -> String {
        git(&self.worktree(), &["rev-parse", "--short=12", "HEAD"])
            .trim()
            .to_owned()
    }

    /// The `local` host, its `claude` the fake (a session host), its clone root `repos`,
    /// connected and scanned.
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

    /// The checks of `setup` at `sha` on this site's host.
    async fn run(&self, setup: ResolvedSetup, sha: &str) -> ChecksResult {
        self.run_read(setup, sha).await.0
    }

    /// [`Site::run`] with the run's read of the worktree's ignored files (Ruling R46).
    async fn run_read(
        &self,
        setup: ResolvedSetup,
        sha: &str,
    ) -> (ChecksResult, Option<IgnoredRead>) {
        let hosts = self.hosts().await;
        let order = ChecksOrder {
            item: ItemId::new("acme-demo-1").unwrap(),
            host: None,
            repo: RepoName::new("acme/demo").unwrap(),
            name: WorkerName::new("gh-1").unwrap(),
            sha: sha.to_owned(),
            setup,
            base: None,
            until: None,
        };
        let outcome = tokio::time::timeout(WAIT, run_checks(hosts.tokens(), order))
            .await
            .expect("the checks end");
        let WorkOutcome::ChecksRan {
            result, ignored, ..
        } = outcome
        else {
            panic!("{outcome:?}");
        };
        (result, ignored)
    }
}

fn command(text: &str) -> Command {
    Command::parse(text).unwrap()
}

/// A Setup whose Checks are `checks`, and its install `install`.
fn setup(install: Option<&str>, checks: &[&str]) -> ResolvedSetup {
    let mut setup = ResolvedSetup::defaults();
    setup.install.value = install.map(command);
    setup.checks.value = checks.iter().map(|text| command(text)).collect();
    setup
}

/// A check that prints 300 lines and exits 3.
const FAILING: &str = "i=1\nwhile [ $i -le 300 ]; do echo \"line $i\"; i=$((i+1)); done\necho 'failing now' >&2\nexit 3\n";

#[tokio::test]
async fn a_failing_script_returns_its_tail() {
    let site = Site::new(&[("pass.sh", "exit 0\n"), ("fail.sh", FAILING)]);

    let result = site
        .run(setup(None, &["sh pass.sh", "sh fail.sh"]), &site.head())
        .await;

    let ChecksResult::Failed {
        command,
        code,
        tail,
    } = result
    else {
        panic!("{result:?}");
    };
    assert_eq!(command, "sh fail.sh");
    assert_eq!(code, Some(3));
    assert!(tail.contains("line 300\n"), "{tail}");
    assert!(tail.trim_end().ends_with("failing now"), "{tail}");
}

#[tokio::test]
async fn a_dirty_worktree_is_a_fix_round() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);
    fs::write(site.worktree().join("pass.sh"), "exit 1\n").unwrap();
    let head = site.head();

    let result = site.run(setup(None, &["sh pass.sh"]), &head).await;

    assert_eq!(
        result,
        ChecksResult::Uncommitted {
            head,
            dirty: vec!["pass.sh".to_owned()]
        }
    );
}

#[tokio::test]
async fn another_commit_is_a_fix_round() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);

    let result = site.run(setup(None, &["sh pass.sh"]), "0123456789ab").await;

    assert_eq!(
        result,
        ChecksResult::Uncommitted {
            head: site.head(),
            dirty: Vec::new()
        }
    );
}

/// The install runs first; then the checks, under the agent's session lock (Ruling R23).
#[tokio::test]
async fn the_install_then_the_checks_pass_under_the_lock() {
    let lock_check = "[ -n \"$GIT_CONFIG_COUNT\" ] || exit 7\n[ -z \"$GH_TOKEN\" ] || exit 8\n[ -e installed ] || exit 9\n";
    let site = Site::new(&[
        ("install.sh", "touch installed\n"),
        ("check.sh", lock_check),
    ]);

    let result = site
        .run(setup(Some("sh install.sh"), &["sh check.sh"]), &site.head())
        .await;

    assert_eq!(result, ChecksResult::Passed);
}

/// A program that is not on the host's `PATH`: not run, at once (Review Focus 3).
#[tokio::test]
async fn a_program_not_found_is_not_run() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);

    let result = site
        .run(setup(None, &["jarvis-no-such-tool test"]), &site.head())
        .await;

    let ChecksResult::NotRun(reason) = result else {
        panic!("{result:?}");
    };
    assert!(
        reason.starts_with("jarvis-no-such-tool not found on this machine's PATH"),
        "{reason}"
    );
    assert!(reason.contains("this-pc"), "{reason}");
}

/// A worktree that is gone: not run, with where it was.
#[tokio::test]
async fn a_worktree_gone_is_not_run() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);
    git(
        &site.clone_dir(),
        &["worktree", "remove", "--force", ".claude/worktrees/gh-1"],
    );

    let result = site.run(setup(None, &["sh pass.sh"]), "0123456789ab").await;

    let ChecksResult::NotRun(reason) = result else {
        panic!("{result:?}");
    };
    assert!(reason.contains("worktrees/gh-1 is gone"), "{reason}");
}

/// What a run leaves behind and the repository ignores (an install's output) is no change of
/// the agent's: a second run in the same worktree runs again (Ruling R26).
#[tokio::test]
async fn a_second_run_ignores_what_the_first_left() {
    let site = Site::new(&[("install.sh", "touch installed\n"), ("pass.sh", "exit 0\n")]);
    let checks = || setup(Some("sh install.sh"), &["sh pass.sh"]);
    assert_eq!(site.run(checks(), &site.head()).await, ChecksResult::Passed);

    assert_eq!(site.run(checks(), &site.head()).await, ChecksResult::Passed);
}

/// A changed path git would quote (not ASCII) still names its Part: its check runs.
#[tokio::test]
async fn a_quoted_path_names_its_part() {
    let site = Site::new(&[("apps/caf\u{e9}/main.ts", "x\n"), ("fail.sh", "exit 4\n")]);
    let mut checks = setup(None, &[]);
    checks.parts.value = vec![jarvis_engine::domain::repo_setup::Part {
        path: "apps/caf\u{e9}".to_owned(),
        checks: vec![command("sh fail.sh")],
        dev_server: None,
    }];

    let result = site.run(checks, &site.head()).await;

    assert!(
        matches!(&result, ChecksResult::Failed { code: Some(4), .. }),
        "{result:?}"
    );
}

/// An untracked file `.gitignore` does not ignore is a change not committed (Ruling R26): a new
/// file the agent did not add.
#[tokio::test]
async fn an_untracked_file_not_ignored_is_a_fix_round() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);
    fs::write(site.worktree().join("notes.txt"), "not added\n").unwrap();
    let head = site.head();

    let result = site.run(setup(None, &["sh pass.sh"]), &head).await;

    assert_eq!(
        result,
        ChecksResult::Uncommitted {
            head,
            dirty: vec!["notes.txt".to_owned()]
        }
    );
}

/// The engine's own reads in the worktree run no `core.fsmonitor` the agent set.
#[tokio::test]
async fn an_fsmonitor_the_agent_set_does_not_run() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);
    let marker = site.path("fsmonitor-ran");
    let hook = site.path("fsmonitor.sh");
    script(&hook, &format!("#!/bin/sh\ntouch '{}'\n", marker.display()));
    git(
        &site.worktree(),
        &["config", "core.fsmonitor", hook.to_str().unwrap()],
    );

    let result = site.run(setup(None, &["sh pass.sh"]), &site.head()).await;

    assert_eq!(result, ChecksResult::Passed);
    assert!(!marker.exists(), "the fsmonitor hook ran");
}

/// The files to copy (a `.env`) are put in on purpose and never committed: not a change.
#[tokio::test]
async fn a_file_to_copy_is_no_change() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);
    fs::write(site.worktree().join(".env"), "TOKEN=x\n").unwrap();
    let mut checks = setup(None, &["sh pass.sh"]);
    checks.files_to_copy.value = vec![".env".to_owned()];

    assert_eq!(site.run(checks, &site.head()).await, ChecksResult::Passed);
}

/// An agent's `status.showUntrackedFiles=no` does not hide a new file from the check.
#[tokio::test]
async fn an_untracked_file_is_seen_whatever_the_config_says() {
    let site = Site::new(&[("pass.sh", "exit 0\n")]);
    git(
        &site.worktree(),
        &["config", "status.showUntrackedFiles", "no"],
    );
    fs::write(site.worktree().join("notes.txt"), "not added\n").unwrap();
    let head = site.head();

    let result = site.run(setup(None, &["sh pass.sh"]), &head).await;

    assert_eq!(
        result,
        ChecksResult::Uncommitted {
            head,
            dirty: vec!["notes.txt".to_owned()]
        }
    );
}

/// Ruling R46 (review I2): the run reads the worktree's ignored files before its first command
/// (the agent's: a `.env.local` it wrote) and after its last (what the checks wrote too: a
/// lint's `.eslintcache`), each path as the clean up reads it, an ignored folder never.
#[tokio::test]
async fn the_ignored_files_are_read_before_and_after_the_commands() {
    let site = Site::new(&[
        (
            ".gitignore",
            ".claude/\ninstalled\n.eslintcache\n.env.local\ncache/\n",
        ),
        ("install.sh", "mkdir -p cache && touch cache/a installed\n"),
        ("lint.sh", "touch .eslintcache\n"),
    ]);
    fs::write(site.worktree().join(".env.local"), "TOKEN=agent\n").unwrap();

    let (result, ignored) = site
        .run_read(setup(Some("sh install.sh"), &["sh lint.sh"]), &site.head())
        .await;

    assert_eq!(result, ChecksResult::Passed);
    assert_eq!(
        ignored,
        Some(IgnoredRead {
            before: vec![".env.local".to_owned()],
            after: Some(vec![
                ".env.local".to_owned(),
                ".eslintcache".to_owned(),
                "installed".to_owned(),
            ]),
        })
    );

    // A worktree with a change not committed runs nothing: no read after.
    fs::write(site.worktree().join("lint.sh"), "exit 0\n").unwrap();
    let (result, ignored) = site
        .run_read(setup(None, &["sh lint.sh"]), &site.head())
        .await;
    assert!(
        matches!(result, ChecksResult::Uncommitted { .. }),
        "{result:?}"
    );
    assert_eq!(ignored.unwrap().after, None);
}
