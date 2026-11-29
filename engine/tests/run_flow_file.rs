//! The flow file on a clone (`work::flow_file`, user-flow P4 Task 11, D18, D19, Ruling R31):
//! the read of `.jarvis/flows.json` at `origin/<default branch>` and Save to the repository,
//! through the real helper of a `local` host, on a temp clone whose `origin` is a local bare
//! repository (its URL reads `git@github.com:acme/demo.git` for the scan and is rewritten to the
//! bare repository: no test reaches GitHub), the default branch and the PR on the fake GitHub.
//!
//! The helper runs behind a wrapper script that pins `PATH` and `HOME`. Every wait is bounded by
//! [`WAIT`]. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[path = "common/github_client.rs"]
#[expect(
    dead_code,
    reason = "the shared helper's fixture server is not used here"
)]
mod github_client;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jarvis_engine::domain::file_card::FileRead;
use jarvis_engine::domain::flow_file::EXPORT_ONLY;
use jarvis_engine::domain::{HostConfig, HostKind, HostName, HostSettings, RepoName, WorkOutcome};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::flow_file::{ReadOrder, SaveError, SaveOrder, read, save, save_refusal};
use serde_json::Value;
use tempfile::TempDir;
use testkit::github::FakeGithub;
use testkit::proc::{git, script};
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(60);

/// A flow file: Feature with its manual QA off.
const FILE: &str = "{\n  \"jarvis\": 1,\n  \"flows\": {\n    \"feature\": {\n      \"steps\": {\n        \"qa\": {\n          \"on\": false\n        }\n      }\n    }\n  }\n}\n";

/// A temp host: a home, the bare repository `origin.git` (`main`), the clone `repos/demo` of
/// `acme/demo` whose `origin` is rewritten to it, `origin/HEAD` unset (C2), and the fake GitHub
/// of the PR fixtures (default branch `main`).
struct Site {
    dir: TempDir,
    fake: FakeGithub,
}

impl Site {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeGithub::start().unwrap();
        fake.serve_dir(&testkit::github::prs_fixtures_dir())
            .unwrap();
        let site = Self { dir, fake };
        fs::create_dir_all(site.path("home")).unwrap();
        let bare = site.bare();
        fs::create_dir_all(&bare).unwrap();
        git(&bare, &["init", "-q", "--bare", "-b", "main"]);
        let clone = site.clone_dir();
        fs::create_dir_all(&clone).unwrap();
        git(&clone, &["init", "-q", "-b", "main"]);
        git(
            &clone,
            &["remote", "add", "origin", "git@github.com:acme/demo.git"],
        );
        let bare_path = bare.display().to_string();
        git(
            &clone,
            &[
                "config",
                &format!("url.{bare_path}.insteadOf"),
                "git@github.com:acme/demo.git",
            ],
        );
        fs::write(clone.join("README.md"), "demo\n").unwrap();
        git(&clone, &["add", "-A"]);
        git(&clone, &["commit", "-q", "-m", "first"]);
        git(&clone, &["push", "-q", "origin", "main"]);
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

    fn bare(&self) -> PathBuf {
        self.path("origin.git")
    }

    fn clone_dir(&self) -> PathBuf {
        self.path("repos/demo")
    }

    /// A second clone's commit of `text` as the flow file onto `origin`'s `main`: what a merged
    /// Save of another machine leaves there.
    fn file_on_origin(&self, text: &str) {
        let other = self.path("other");
        git(
            self.dir.path(),
            &["clone", "-q", &self.bare().display().to_string(), "other"],
        );
        fs::create_dir_all(other.join(".jarvis")).unwrap();
        fs::write(other.join(".jarvis/flows.json"), text).unwrap();
        git(&other, &["add", "-A"]);
        git(
            &other,
            &[
                "-c",
                "user.name=Other",
                "-c",
                "user.email=other@example.com",
                "commit",
                "-q",
                "-m",
                "the flows",
            ],
        );
        git(&other, &["push", "-q", "origin", "main"]);
    }

    /// The `local` host, its clone root `repos`, connected and scanned.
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

    /// The read of acme/demo's flow file with `known` and `after`.
    async fn read(&self, known: Option<&str>, after: Option<&str>) -> FileRead {
        let hosts = self.hosts().await;
        let order = ReadOrder {
            repo: RepoName::new("acme/demo").unwrap(),
            known: known.map(str::to_owned),
            after: after.map(str::to_owned),
        };
        let github = github_client::client(&self.fake);
        let outcome = tokio::time::timeout(WAIT, read(hosts.tokens(), github, order))
            .await
            .expect("the read ends");
        let WorkOutcome::FlowFileRead { read, .. } = outcome else {
            panic!("{outcome:?}");
        };
        read
    }

    /// Save of `text` to acme/demo on branch `jarvis/flows-7`.
    async fn save(&self, text: &str, write_guard: bool) -> Result<Value, SaveError> {
        let hosts = self.hosts().await;
        let order = SaveOrder {
            repo: RepoName::new("acme/demo").unwrap(),
            text: text.to_owned(),
            write_guard,
        };
        let github = github_client::client(&self.fake);
        tokio::time::timeout(WAIT, save(hosts.tokens(), github, order))
            .await
            .expect("the save ends")
            .map(|saved| serde_json::to_value(saved).unwrap())
    }

    /// The bare repository's `branch` head, if it has one.
    fn pushed(&self, branch: &str) -> Option<String> {
        let refs = git(
            &self.bare(),
            &["for-each-ref", "--format=%(objectname) %(refname)"],
        );
        refs.lines()
            .find(|line| line.ends_with(&format!("refs/heads/{branch}")))
            .and_then(|line| line.split(' ').next())
            .map(str::to_owned)
    }
}

/// The fake's applied mutations named `operation`.
fn applied(fake: &FakeGithub, operation: &str) -> Vec<Value> {
    fake.mutations()
        .into_iter()
        .filter(|mutation| mutation["operationName"] == operation)
        .collect()
}

/// `git status --porcelain` and `git ls-files -s` of `clone`: its working tree and its index.
fn tree_and_index(clone: &Path) -> (String, String) {
    (
        git(clone, &["status", "--porcelain"]),
        git(clone, &["ls-files", "-s"]),
    )
}

#[tokio::test]
async fn the_read_fetches_the_default_branch_and_works_with_origin_head_unset() {
    let site = Site::new();
    site.file_on_origin(FILE);
    let _ = std::process::Command::new("git")
        .args(["remote", "set-head", "origin", "-d"])
        .current_dir(site.clone_dir())
        .output();

    let found = site.read(None, None).await;

    let FileRead::Found { blob, text } = found else {
        panic!("{found:?}");
    };
    assert_eq!(text, FILE);
    // The fetch is the publish's own (`publish::fetch_argv`): origin/main moved to the file's
    // commit.
    assert_eq!(
        git(
            &site.clone_dir(),
            &["rev-parse", "refs/remotes/origin/main:.jarvis/flows.json"]
        )
        .trim(),
        blob
    );
    assert!(
        !site.clone_dir().join(".jarvis").exists(),
        "the working tree is not touched"
    );
    assert_eq!(site.read(Some(&blob), None).await, FileRead::Unchanged);
    assert_eq!(
        site.read(None, Some("main")).await,
        FileRead::Found {
            blob,
            text: FILE.to_owned()
        }
    );
}

#[tokio::test]
async fn a_publish_onto_another_base_reads_no_file_and_no_file_is_no_error() {
    let site = Site::new();

    assert_eq!(site.read(None, Some("release")).await, FileRead::NotRead);
    assert_eq!(site.read(None, None).await, FileRead::Missing);
}

#[tokio::test]
async fn a_failed_fetch_is_a_reason_never_a_block() {
    let site = Site::new();
    let clone = site.clone_dir();
    git(
        &clone,
        &[
            "config",
            "--remove-section",
            &format!("url.{}", site.bare().display()),
        ],
    );
    git(
        &clone,
        &[
            "config",
            &format!("url.{}.insteadOf", site.path("nowhere.git").display()),
            "git@github.com:acme/demo.git",
        ],
    );

    let read = site.read(None, None).await;

    assert!(
        matches!(&read, FileRead::Failed(reason) if reason.contains("fetch")),
        "{read:?}"
    );
}

/// The clone's git identity, so `commit-tree` signs nothing with a guess.
fn with_identity(clone: &Path) {
    git(clone, &["config", "user.name", "Jarvis Test"]);
    git(clone, &["config", "user.email", "jarvis@example.com"]);
}

/// The files Jarvis left in `clone`'s git folder (a temporary index), if any.
fn left_in_git_dir(clone: &Path) -> Vec<String> {
    fs::read_dir(clone.join(".git"))
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("jarvis"))
        .collect()
}

#[tokio::test]
async fn save_to_the_repository_opens_a_pr_and_leaves_the_working_tree() {
    let site = Site::new();
    let clone = site.clone_dir();
    with_identity(&clone);
    // A dirty working tree and a staged change: neither is touched.
    fs::write(clone.join("README.md"), "demo, edited\n").unwrap();
    fs::write(clone.join("staged.txt"), "staged\n").unwrap();
    git(&clone, &["add", "staged.txt"]);
    let before = tree_and_index(&clone);
    let head = git(&clone, &["rev-parse", "HEAD"]);

    let saved = site.save(FILE, false).await.unwrap();

    // Ruling R35: the branch names its commit.
    let branch = saved["branch"].as_str().unwrap().to_owned();
    let pushed = site.pushed(&branch).expect("the branch is pushed");
    assert_eq!(branch, format!("jarvis/flows-{}", &pushed[..12]));
    assert!(saved["number"].is_number(), "{saved}");
    assert_eq!(
        git(
            &site.bare(),
            &["show", &format!("{pushed}:.jarvis/flows.json")]
        )
        .trim(),
        FILE.trim()
    );
    assert_eq!(
        git(&site.bare(), &["rev-parse", &format!("{pushed}^")]).trim(),
        git(&site.bare(), &["rev-parse", "main"]).trim(),
        "on top of the default branch"
    );
    assert_eq!(
        git(&site.bare(), &["diff", "--name-only", "main", &pushed]).trim(),
        ".jarvis/flows.json",
        "the file and nothing else"
    );
    assert_eq!(
        tree_and_index(&clone),
        before,
        "the working tree and the index stay"
    );
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        left_in_git_dir(&clone),
        Vec::<String>::new(),
        "no index left"
    );
    let created = applied(&site.fake, "CreatePullRequest");
    assert_eq!(created.len(), 1, "{created:?}");
    assert_eq!(
        created[0]["variables"]["headRefName"], branch,
        "{created:?}"
    );
    assert_eq!(
        created[0]["variables"]["baseRefName"], "main",
        "{created:?}"
    );
}

#[tokio::test]
async fn a_save_of_the_file_the_repository_has_is_refused() {
    let site = Site::new();
    with_identity(&site.clone_dir());
    site.file_on_origin(FILE);

    let refused = site.save(FILE, false).await.unwrap_err();

    assert_eq!(refused, SaveError::AlreadySaved);
    assert_eq!(
        save_refusal(&refused),
        "the repository already has this flow file"
    );
    assert_eq!(
        applied(&site.fake, "CreatePullRequest"),
        Vec::<Value>::new()
    );
}

#[tokio::test]
async fn save_under_the_write_guard_writes_nothing() {
    let site = Site::new();
    with_identity(&site.clone_dir());
    let objects = git(&site.clone_dir(), &["count-objects", "-v"]);

    let saved = site.save(FILE, true).await.unwrap();

    assert!(saved["number"].is_null(), "{saved}");
    // The guard's "would …" lines, as the publish writes them (`guard::holds`).
    assert_eq!(
        saved["held"],
        serde_json::json!([
            "would push jarvis/flows-<commit>",
            "would open a PR for jarvis/flows-<commit>"
        ]),
        "{saved}"
    );
    let refs = git(&site.bare(), &["for-each-ref", "refs/heads/jarvis"]);
    assert_eq!(refs.trim(), "", "nothing pushed");
    assert_eq!(git(&site.clone_dir(), &["count-objects", "-v"]), objects);
    assert_eq!(
        applied(&site.fake, "CreatePullRequest"),
        Vec::<Value>::new()
    );
}

#[tokio::test]
async fn a_clone_with_no_git_identity_gets_that_reason() {
    let site = Site::new();
    git(&site.clone_dir(), &["config", "user.useConfigOnly", "true"]);

    let refused = site.save(FILE, false).await.unwrap_err();

    assert_eq!(refused, SaveError::NoIdentity);
    assert_eq!(
        save_refusal(&refused),
        "the clone has no git user name or email"
    );
}

#[tokio::test]
async fn a_clone_where_the_plumbing_fails_offers_export_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let site = Site::new();
    let clone = site.clone_dir();
    with_identity(&clone);
    // The object store takes no new object: the plumbing fails, as on a kind of clone where C3
    // fails.
    let objects = clone.join(".git/objects");
    let mut dirs = vec![objects.clone()];
    dirs.extend(
        fs::read_dir(&objects)
            .unwrap()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.is_dir()),
    );
    for dir in &dirs {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
    }

    let refused = site.save(FILE, false).await;

    for dir in &dirs {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let refused = refused.unwrap_err();
    assert!(matches!(refused, SaveError::ExportOnly(_)), "{refused:?}");
    assert_eq!(save_refusal(&refused), EXPORT_ONLY);
    let refs = git(&site.bare(), &["for-each-ref", "refs/heads/jarvis"]);
    assert_eq!(refs.trim(), "", "nothing is pushed");
    assert_eq!(
        left_in_git_dir(&clone),
        Vec::<String>::new(),
        "no index left"
    );
}
