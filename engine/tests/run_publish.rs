//! The publish's I/O (`work::publish`, user-flow P1 Task 10): the push of a Worker's branch
//! through the real helper of a `local` host, from a real git worktree of a temp clone to a
//! local bare repository (the clone's `origin` reads `git@github.com:acme/demo.git` for the
//! scan, its push URL is the bare repository: no test reaches GitHub), and the PR's open on the
//! fake GitHub.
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

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use jarvis_engine::domain::BranchDeletion;
use jarvis_engine::domain::PrKey;
use jarvis_engine::domain::publish::RemoteBranch;
use jarvis_engine::domain::publish::{PrOpening, PushOutcome, push_argv};
use jarvis_engine::domain::shots::ShotsOutcome;
use jarvis_engine::domain::worker::WorkerName;
use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, ItemId, RepoName, WorkOutcome,
};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::publish::{
    FetchOrder, OpenOrder, PushOrder, delete_head, edit, fetch_base, open_pr, place, push,
    read_branch, request,
};
use jarvis_engine::work::shots::{ShotsOrder, push_shots};
use serde_json::Value;
use tempfile::TempDir;
use testkit::github::FakeGithub;
use testkit::proc::{git, script};
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(60);

/// The Worker's branch in the worktree.
const BRANCH: &str = "gh-17-sort";

/// The Item's own branch the engine pushes onto (Ruling R41: `worktree-<Worker name>`, whatever
/// branch the worktree's `HEAD` names).
const OWN: &str = "worktree-gh-17";

/// A temp host: a home, the bare repository `origin.git`, the clone `repos/demo` of
/// `acme/demo` pushing to it, and the Worker `gh-17`'s worktree on [`BRANCH`], one commit on;
/// and the fake GitHub a push reads the repository's default branch from (`main`, Ruling R45).
struct Site {
    dir: TempDir,
    fake: FakeGithub,
    /// The Setup's PR template path each push reads (issue #88); none by default.
    template: Option<String>,
}

impl Site {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self {
            dir,
            fake: prs_fake(),
            template: None,
        };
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
        // Never GitHub: every push goes to the bare repository.
        let bare_path = bare.display().to_string();
        git(
            &clone,
            &["config", "remote.origin.pushurl", bare_path.as_str()],
        );
        fs::write(clone.join("README.md"), "demo\n").unwrap();
        fs::write(clone.join(".gitignore"), ".claude/\n").unwrap();
        git(&clone, &["add", "-A"]);
        git(&clone, &["commit", "-q", "-m", "first"]);
        git(&clone, &["push", "-q", "origin", "main"]);
        git(
            &clone,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                BRANCH,
                ".claude/worktrees/gh-17",
            ],
        );
        let worktree = site.worktree();
        fs::write(worktree.join("sort.txt"), "sorted\n").unwrap();
        git(&worktree, &["add", "-A"]);
        git(&worktree, &["commit", "-q", "-m", "the change"]);
        // A helper does not start while `down` is there; each one started notes its pid.
        let wrapper = format!(
            "#!/bin/sh\nif [ -f '{down}' ]; then exit 1; fi\necho $$ >> '{pids}'\nPATH='/usr/bin:/bin' HOME='{home}' exec '{engine}' \"$@\"\n",
            down = site.path("down").display(),
            pids = site.path("helper-pids").display(),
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

    fn worktree(&self) -> PathBuf {
        self.clone_dir().join(".claude/worktrees/gh-17")
    }

    /// The worktree's `HEAD`.
    fn head(&self) -> String {
        git(&self.worktree(), &["rev-parse", "HEAD"])
            .trim()
            .to_owned()
    }

    /// The bare repository's [`OWN`] branch, if it has one.
    fn pushed(&self) -> Option<String> {
        let refs = git(
            &self.bare(),
            &["for-each-ref", "--format=%(objectname) %(refname)"],
        );
        refs.lines()
            .find(|line| line.ends_with(&format!("refs/heads/{OWN}")))
            .and_then(|line| line.split(' ').next())
            .map(str::to_owned)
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

    /// The push of gh-17's branch on this site's host, its checks passed at the worktree's `HEAD`.
    async fn push(&self, write_guard: bool) -> PushOutcome {
        self.push_of(&self.head()[..12], write_guard).await
    }

    /// The push of gh-17's branch on this site's host, its checks passed at `sha`.
    async fn push_of(&self, sha: &str, write_guard: bool) -> PushOutcome {
        self.push_with(sha, None, write_guard).await
    }

    /// The push of gh-17's branch at `sha` with a lease on the remote head `expect`.
    async fn push_with(&self, sha: &str, expect: Option<&str>, write_guard: bool) -> PushOutcome {
        self.push_onto(sha, (expect, OWN), write_guard).await
    }

    /// The push of gh-17's worktree commit at `sha` onto `onto`, with a lease on `expect`.
    async fn push_onto(
        &self,
        sha: &str,
        (expect, onto): (Option<&str>, &str),
        write_guard: bool,
    ) -> PushOutcome {
        self.push_through(&self.fake, sha, (expect, onto), write_guard)
            .await
    }

    /// [`Site::push_onto`], its default branch read from `fake`.
    async fn push_through(
        &self,
        fake: &FakeGithub,
        sha: &str,
        (expect, onto): (Option<&str>, &str),
        write_guard: bool,
    ) -> PushOutcome {
        let hosts = self.hosts().await;
        let order = PushOrder {
            item: ItemId::new("acme-demo-17").unwrap(),
            host: None,
            repo: RepoName::new("acme/demo").unwrap(),
            name: WorkerName::new("gh-17").unwrap(),
            sha: sha.to_owned(),
            expect: expect.map(str::to_owned),
            onto: onto.to_owned(),
            write_guard,
            template: self.template.clone(),
        };
        let github = github_client::client(fake);
        let outcome = tokio::time::timeout(WAIT, push(hosts.tokens(), github, order))
            .await
            .expect("the push ends");
        let WorkOutcome::Pushed { outcome, .. } = outcome else {
            panic!("{outcome:?}");
        };
        outcome
    }
}

// --- One GitHub account (user-flow P5, P5-C7, re-review N1 and N2) ---

/// A stub `gh` at `<site>/<who>/gh` signed in as the login in `<site>/<who>/login`, read at
/// each `auth status`: a write to the file is a `gh auth switch`.
fn signed_in_gh(site: &Site, who: &str, login: &str) -> PathBuf {
    let folder = site.path(who);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("login"), login).unwrap();
    let gh = folder.join("gh");
    script(
        &gh,
        &format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n  \"--version \"*) echo 'gh version 2.98.0 (2026-08-20)' ;;\n  \"auth status\") if [ -f '{hang}' ]; then sleep 30; fi; echo github.com; echo \"  Logged in to github.com account $(cat '{login}') (keyring)\" ;;\n  *) exit 64 ;;\nesac\n",
            hang = folder.join("hang").display(),
            login = folder.join("login").display(),
        ),
    );
    gh
}

/// The site's two ticked hosts: `this-pc`, with the clone, and `build`, with none, each signed
/// in to GitHub as `logins`; connected, scanned and their logins read.
async fn two_signed_in_hosts(site: &Site, logins: (&str, &str)) -> (Hosts, [HostConfig; 2]) {
    two_signed_in_hosts_with(site, logins, Duration::from_secs(20)).await
}

/// [`two_signed_in_hosts`] whose login reads time out after `auth_timeout`.
async fn two_signed_in_hosts_with(
    site: &Site,
    logins: (&str, &str),
    auth_timeout: Duration,
) -> (Hosts, [HostConfig; 2]) {
    let host = |name: &str, who: &str, login: &str, roots: Vec<PathBuf>| HostConfig {
        name: HostName::new(name).unwrap(),
        kind: HostKind::Local,
        settings: HostSettings {
            claude_path: Some(testkit::claude::fake_claude().unwrap()),
            gh_path: Some(signed_in_gh(site, who, login)),
            clone_roots: roots,
            ..HostSettings::default()
        },
    };
    let configs = [
        host("this-pc", "a", logins.0, vec![site.path("repos")]),
        host("build", "b", logins.1, Vec::new()),
    ];
    let (tx, mut events) = mpsc::channel(64);
    tokio::spawn(async move { while events.recv().await.is_some() {} });
    let options = HostsOptions {
        local_helper: Some(site.path("helper")),
        retry: |_| Duration::from_millis(100),
        auth_timeout,
        ..HostsOptions::default()
    };
    let hosts = Hosts::with_options(configs.to_vec(), tx, options);
    assert!(hosts.tokens().scanned(WAIT).await, "the hosts scanned");
    assert!(
        tokio::time::timeout(WAIT, hosts.tokens().logged_in())
            .await
            .unwrap()
    );
    (hosts, configs)
}

/// gh-17's push on `hosts`, its checks passed at the worktree's `HEAD`, as a task.
fn push_task(site: &Site, hosts: &Hosts) -> tokio::task::JoinHandle<WorkOutcome> {
    let order = PushOrder {
        item: ItemId::new("acme-demo-17").unwrap(),
        host: None,
        repo: RepoName::new("acme/demo").unwrap(),
        name: WorkerName::new("gh-17").unwrap(),
        sha: site.head()[..12].to_owned(),
        expect: None,
        onto: OWN.to_owned(),
        write_guard: false,
        template: None,
    };
    tokio::spawn(push(
        hosts.tokens(),
        github_client::client(&site.fake),
        order,
    ))
}

/// Whether `task` is still running after `wait`, with nothing pushed.
async fn holds_the_push(site: &Site, task: &tokio::task::JoinHandle<WorkOutcome>, wait: Duration) {
    tokio::time::sleep(wait).await;
    assert!(!task.is_finished(), "the push ended");
    assert_eq!(site.pushed(), None, "nothing is pushed");
}

/// P5-C7, N2: both hosts are ticked as @reviewer-a; the user runs `gh auth switch` to
/// @reviewer-b on the pushing host, already signed in, after the start. The push reads that
/// host's login again before it runs: the logins disagree, and nothing is pushed. Once one
/// account is left (the other host removed), the push runs.
#[tokio::test]
async fn no_push_while_the_logins_disagree_after_a_switch_on_a_signed_in_host() {
    let site = Site::new();
    let (mut hosts, [pushing, _]) = two_signed_in_hosts(&site, ("reviewer-a", "reviewer-a")).await;
    fs::write(site.path("a/login"), "reviewer-b").unwrap();
    let task = push_task(&site, &hosts);
    holds_the_push(&site, &task, Duration::from_secs(2)).await;

    hosts.set(vec![pushing]);
    let outcome = tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    assert!(
        matches!(
            &outcome,
            WorkOutcome::Pushed {
                outcome: PushOutcome::Pushed { .. },
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(site.pushed(), Some(site.head()));
}

/// P5-C7, N1: the pushing host is down when the push starts; the user signs it in as another
/// account, and it reconnects during `checks::ready` with the new login. The check runs after
/// that wait, directly before the push: nothing is pushed until one account is left.
#[tokio::test]
async fn a_host_that_reconnects_with_a_new_login_during_ready_pushes_nothing() {
    let site = Site::new();
    let (mut hosts, [pushing, _]) = two_signed_in_hosts(&site, ("reviewer-a", "reviewer-a")).await;
    fs::write(site.path("down"), "").unwrap();
    for pid in fs::read_to_string(site.path("helper-pids"))
        .unwrap()
        .lines()
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", pid])
            .status();
    }
    let task = push_task(&site, &hosts);
    tokio::time::sleep(Duration::from_millis(500)).await;
    fs::write(site.path("a/login"), "reviewer-b").unwrap();
    fs::remove_file(site.path("down")).unwrap();
    holds_the_push(&site, &task, Duration::from_secs(3)).await;

    hosts.set(vec![pushing]);
    let outcome = tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    assert!(
        matches!(
            &outcome,
            WorkOutcome::Pushed {
                outcome: PushOutcome::Pushed { .. },
                ..
            }
        ),
        "{outcome:?}"
    );
}

/// P5-C7 (re-review 2): the login read before a push does not answer (its `gh auth status`
/// hangs past the read's limit): the push fails closed and waits, never on the last login read;
/// it reads again, and once the read answers with one account the push runs.
#[tokio::test]
async fn a_login_that_does_not_read_before_the_push_holds_it() {
    let site = Site::new();
    let (hosts, _) =
        two_signed_in_hosts_with(&site, ("reviewer-a", "reviewer-a"), Duration::from_secs(1)).await;
    fs::write(site.path("a/hang"), "").unwrap();
    let task = push_task(&site, &hosts);
    holds_the_push(&site, &task, Duration::from_secs(4)).await;

    fs::remove_file(site.path("a/hang")).unwrap();
    let outcome = tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    assert!(
        matches!(
            &outcome,
            WorkOutcome::Pushed {
                outcome: PushOutcome::Pushed { .. },
                ..
            }
        ),
        "{outcome:?}"
    );
}

/// P5-C7: with one account on the ticked hosts, the push runs at once.
#[tokio::test]
async fn the_push_runs_while_the_ticked_hosts_agree() {
    let site = Site::new();
    let (hosts, _) = two_signed_in_hosts(&site, ("reviewer-a", "Reviewer-A")).await;
    let task = push_task(&site, &hosts);
    let outcome = tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    assert!(
        matches!(
            &outcome,
            WorkOutcome::Pushed {
                outcome: PushOutcome::Pushed { .. },
                ..
            }
        ),
        "{outcome:?}"
    );
}

/// The fake GitHub of the PR fixtures (`acme/demo` served, PRs #31 to #37).
fn prs_fake() -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    fake.serve_dir(&testkit::github::prs_fixtures_dir())
        .unwrap();
    fake
}

/// The fake's applied mutations named `operation`.
fn applied(fake: &FakeGithub, operation: &str) -> Vec<Value> {
    fake.mutations()
        .into_iter()
        .filter(|mutation| mutation["operationName"] == operation)
        .collect()
}

/// Issue #88: the push reads the Setup's PR template at the pushed commit, so the PR body can
/// follow it; a path the commit does not hold reads none.
#[tokio::test]
async fn the_push_reads_the_pr_template_at_its_commit() {
    let mut site = Site::new();
    let worktree = site.worktree();
    fs::create_dir_all(worktree.join(".github")).unwrap();
    let template = "## Summary\n\n## Test plan\n\n---\nMade with care.";
    fs::write(worktree.join(".github/pull_request_template.md"), template).unwrap();
    git(&worktree, &["add", "-A"]);
    git(&worktree, &["commit", "-q", "-m", "a template"]);

    site.template = Some(".github/pull_request_template.md".to_owned());
    let PushOutcome::Pushed { template: read, .. } = site.push(false).await else {
        panic!("pushed");
    };
    assert_eq!(read.as_deref(), Some(template));

    site.template = Some("docs/none.md".to_owned());
    let PushOutcome::Pushed { template: read, .. } = site.push(false).await else {
        panic!("pushed");
    };
    assert_eq!(read, None);
}

#[tokio::test]
async fn the_branch_is_pushed_and_the_pr_is_made() {
    let site = Site::new();

    let pushed = site.push(false).await;

    assert_eq!(
        pushed,
        PushOutcome::Pushed {
            branch: OWN.to_owned(),
            head: site.head(),
            // Issue #89: the worktree is on the branch the Worker made: the history names it.
            committed_on: Some("gh-17-sort".to_owned()),
            template: None,
        }
    );
    assert_eq!(site.pushed(), Some(site.head()));
    // The same commit again (a restart after the push): harmless.
    assert!(matches!(site.push(false).await, PushOutcome::Pushed { .. }));

    let fake = prs_fake();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();
    let order = OpenOrder {
        repo: &repo,
        branch: BRANCH,
        base: None,
        title: "Sort the list",
        body: "It sorts by name.\n\nCloses #17",
    };
    let mut ids = BTreeMap::new();
    let (opened, pr) = open_pr(&github, &mut ids, &order).await.unwrap();
    let PrOpening::Created { number, url } = opened else {
        panic!("{opened:?}");
    };
    let (asked, bot) = request(
        &github,
        pr.as_ref().unwrap(),
        &["reviewer-b".to_owned()],
        None,
    )
    .await;

    assert_eq!(url, format!("https://github.com/acme/demo/pull/{number}"));
    let creates = applied(&fake, "CreatePullRequest");
    assert_eq!(creates.len(), 1);
    let variables = &creates[0]["variables"];
    assert_eq!(variables["repositoryId"], "R_acme_demo");
    assert_eq!(variables["baseRefName"], "main");
    assert_eq!(variables["headRefName"], BRANCH);
    assert_eq!(variables["draft"], false);
    assert_eq!(asked, Some(Ok(jarvis_engine::domain::WriteOutcome::Sent)));
    assert_eq!(bot, None, "no AI reviewer asked");
    let asks = applied(&fake, "RequestReviewsByLogin");
    assert_eq!(asks.len(), 1);
    assert_eq!(
        asks[0]["variables"]["userLogins"],
        serde_json::json!(["reviewer-b"])
    );
    assert_eq!(asks[0]["variables"]["botLogins"], serde_json::json!([]));
}

/// Review Focus 2: a restart after the create takes the head's open PR, and a create GitHub
/// refuses because the head has one (a race) reads it too: never a second PR.
#[tokio::test]
async fn an_existing_pr_for_the_head_is_taken_not_made_again() {
    let fake = prs_fake();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();
    let order = OpenOrder {
        repo: &repo,
        branch: BRANCH,
        base: Some("release/12"),
        title: "Sort the list",
        body: "It sorts.",
    };
    let mut ids = BTreeMap::new();

    let (first, _) = open_pr(&github, &mut ids, &order).await.unwrap();
    let (again, pr) = open_pr(&github, &mut ids, &order).await.unwrap();

    let PrOpening::Created { number, .. } = first else {
        panic!("{first:?}");
    };
    assert_eq!(
        again,
        PrOpening::Found {
            number,
            url: format!("https://github.com/acme/demo/pull/{number}"),
        }
    );
    assert!(pr.is_some());
    let creates = applied(&fake, "CreatePullRequest");
    assert_eq!(creates.len(), 1);
    assert_eq!(creates[0]["variables"]["baseRefName"], "release/12");
    // The head's open PR is read before any create: one create was sent at all. The
    // repository's ids are read once per Run.
    assert_eq!(sent(&fake, "CreatePullRequest"), 1);
    assert_eq!(sent(&fake, "RepositoryId"), 1);
}

/// How many requests of `operation` the fake received, applied or not.
fn sent(fake: &FakeGithub, operation: &str) -> usize {
    fake.requests()
        .into_iter()
        .filter(|request| {
            request
                .body
                .as_ref()
                .is_some_and(|body| body["operationName"] == operation)
        })
        .count()
}

/// Under the write guard the branch is read and nothing is pushed; the create is held.
#[tokio::test]
async fn under_the_guard_nothing_is_pushed_or_opened() {
    let site = Site::new();

    let pushed = site.push(true).await;

    assert_eq!(
        pushed,
        PushOutcome::Guarded {
            branch: OWN.to_owned()
        }
    );
    assert_eq!(site.pushed(), None);
    let fake = prs_fake();
    let github = github_client::guarded(&fake);
    let repo = RepoName::new("acme/demo").unwrap();
    let order = OpenOrder {
        repo: &repo,
        branch: BRANCH,
        base: None,
        title: "Sort the list",
        body: "It sorts.",
    };
    let (opened, pr) = open_pr(&github, &mut BTreeMap::new(), &order)
        .await
        .unwrap();
    assert_eq!(opened, PrOpening::Guarded);
    assert_eq!(pr, None);
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// Git's refusal is read from its own words: a push of another commit over the branch is no
/// fast-forward.
#[tokio::test]
async fn a_refused_push_says_gits_reason() {
    let site = Site::new();
    assert!(matches!(site.push(false).await, PushOutcome::Pushed { .. }));
    git(
        &site.worktree(),
        &["commit", "-q", "--amend", "-m", "the change, rewritten"],
    );

    let refused = site.push(false).await;

    assert_eq!(
        refused,
        PushOutcome::Refused {
            branch: OWN.to_owned(),
            reason: "[rejected] (non-fast-forward)".to_owned(),
        }
    );
}

/// An `https` origin pushes with `gh` as its one credential helper (fact F3). An argv check:
/// no test pushes to an `https` remote.
#[test]
fn an_https_origin_uses_gh_as_credential_helper() {
    let gh = PathBuf::from("/home/me/.local/bin/gh");
    let hooks = PathBuf::from("/home/me/.local/share/jarvis-app/no-hooks");
    let head = "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567";

    let argv = push_argv((Some(&gh), true), &hooks, (head, BRANCH), None);

    assert_eq!(
        argv,
        [
            "git",
            "-c",
            "credential.helper=",
            "-c",
            "credential.helper=!/home/me/.local/bin/gh auth git-credential",
            "-c",
            "core.hooksPath=/home/me/.local/share/jarvis-app/no-hooks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "core.sshCommand=ssh",
            "push",
            "--porcelain",
            "--no-verify",
            "--no-recurse-submodules",
            "origin",
            "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567:refs/heads/gh-17-sort",
        ]
    );
}

/// Ruling R35: a worktree whose `HEAD` moved past the commit the checks passed on pushes
/// nothing.
#[tokio::test]
async fn a_head_moved_since_the_checks_pushes_nothing() {
    let site = Site::new();
    let checked = site.head();
    fs::write(site.worktree().join("later.txt"), "later\n").unwrap();
    git(&site.worktree(), &["add", "-A"]);
    git(&site.worktree(), &["commit", "-q", "-m", "a later change"]);

    let moved = site.push_of(&checked[..12], false).await;

    assert_eq!(
        moved,
        PushOutcome::Moved {
            head: site.head(),
            sha: checked[..12].to_owned(),
        }
    );
    assert_eq!(site.pushed(), None);
}

/// Issue #90: a worktree whose `HEAD` has no commit beyond `origin/main` (a Worker whose result
/// is not code) pushes nothing: no PR could open on it.
#[tokio::test]
async fn a_worktree_with_no_commit_pushes_nothing() {
    let site = Site::new();
    git(&site.worktree(), &["reset", "-q", "--hard", "main"]);

    let outcome = site.push(false).await;

    assert_eq!(
        outcome,
        PushOutcome::NoCommits {
            branch: OWN.to_owned()
        }
    );
    assert_eq!(site.pushed(), None);
}

/// Ruling R34: no hook from the worktree runs during the engine's push, whatever
/// `core.hooksPath` the clone sets (husky's `.husky/_`): git 2.53 runs a
/// `reference-transaction` hook there twice otherwise.
#[tokio::test]
async fn no_hook_of_the_clone_runs_during_the_push() {
    let site = Site::new();
    let hooks = site.worktree().join(".husky/_");
    fs::create_dir_all(&hooks).unwrap();
    let marker = site.path("hook-ran");
    for hook in ["reference-transaction", "pre-push", "post-checkout"] {
        script(
            &hooks.join(hook),
            &format!("#!/bin/sh\necho {hook} >> '{}'\n", marker.display()),
        );
    }
    git(&site.clone_dir(), &["config", "core.hooksPath", ".husky/_"]);

    let pushed = site.push(false).await;

    assert!(matches!(pushed, PushOutcome::Pushed { .. }), "{pushed:?}");
    assert!(!marker.exists(), "{:?}", fs::read_to_string(&marker));
}

/// P1 Task 11 (Ruling R42): before a conflict round the engine fetches the PR's base into the
/// clone's `origin/<base>` on the clone's host (never GitHub here: `origin` is rewritten to the
/// bare repository); a base `origin` does not have is the fetch's reason.
#[tokio::test]
async fn the_base_is_fetched_into_origin_base() {
    let site = Site::new();
    let bare = site.bare().display().to_string();
    git(
        &site.clone_dir(),
        &[
            "config",
            &format!("url.{bare}.insteadOf"),
            "git@github.com:acme/demo.git",
        ],
    );
    // `main` moves on `origin`: the worktree's commit lands there.
    git(
        &site.worktree(),
        &["push", "-q", &bare, "HEAD:refs/heads/main"],
    );
    let hosts = site.hosts().await;
    let order = |base: &str| FetchOrder {
        item: ItemId::new("acme-demo-17").unwrap(),
        host: None,
        repo: RepoName::new("acme/demo").unwrap(),
        base: base.to_owned(),
        head: "313131313131".to_owned(),
    };

    let fetched = tokio::time::timeout(WAIT, fetch_base(hosts.tokens(), order("main")))
        .await
        .unwrap();
    let missing = tokio::time::timeout(WAIT, fetch_base(hosts.tokens(), order("gone")))
        .await
        .unwrap();

    let WorkOutcome::BaseFetched { outcome, .. } = fetched else {
        panic!("{fetched:?}");
    };
    assert_eq!(outcome, Ok(()));
    assert_eq!(
        git(
            &site.clone_dir(),
            &["rev-parse", "refs/remotes/origin/main"]
        )
        .trim(),
        site.head()
    );
    let WorkOutcome::BaseFetched { outcome, .. } = missing else {
        panic!("{missing:?}");
    };
    assert!(
        outcome
            .as_ref()
            .is_err_and(|reason| reason.contains("gone")),
        "{outcome:?}"
    );
}

// P2 Task 9: the remote branch. A stale one asks; a merged one goes.

/// A commit an earlier try left on the bare repository's [`OWN`] branch, which the clone lacks:
/// its oid.
fn stale_branch(site: &Site) -> String {
    let bare = site.bare();
    let tree = git(&bare, &["rev-parse", "main^{tree}"]).trim().to_owned();
    let main = git(&bare, &["rev-parse", "main"]).trim().to_owned();
    let stale = git(
        &bare,
        &["commit-tree", &tree, "-p", &main, "-m", "an earlier try"],
    )
    .trim()
    .to_owned();
    git(&bare, &["update-ref", &format!("refs/heads/{OWN}"), &stale]);
    stale
}

/// Git's own words for a branch whose commit the clone lacks, then for a lease on a head the
/// branch no longer has; a lease on the old head's full oid replaces it (fact F3's lease, with
/// an oid the clone does not hold).
#[tokio::test]
async fn yes_pushes_with_a_lease_on_the_old_sha() {
    let site = Site::new();
    let stale = stale_branch(&site);
    let sha = site.head()[..12].to_owned();

    let refused = site.push_of(&sha, false).await;
    let moved = site.push_with(&sha, Some(&"0".repeat(40)), false).await;
    let replaced = site.push_with(&sha, Some(&stale), false).await;

    assert_eq!(
        refused,
        PushOutcome::Refused {
            branch: OWN.to_owned(),
            reason: "[rejected] (fetch first)".to_owned(),
        }
    );
    assert_eq!(
        moved,
        PushOutcome::Refused {
            branch: OWN.to_owned(),
            reason: "[rejected] (stale info)".to_owned(),
        }
    );
    assert_eq!(
        replaced,
        PushOutcome::Pushed {
            branch: OWN.to_owned(),
            head: site.head(),
            committed_on: Some("gh-17-sort".to_owned()),
            template: None,
        }
    );
    assert_eq!(site.pushed(), Some(site.head()));
}

/// The branch read names its head, when its commit was made, and its open PR.
#[tokio::test]
async fn a_stale_branch_with_no_pr_asks_to_replace() {
    let fake = prs_fake();
    let oid = "5".repeat(40);
    fake.set_branch("acme/demo", BRANCH, &oid, "2026-11-10T09:00:00Z")
        .unwrap();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();

    let stale = read_branch(&github, &repo, BRANCH).await.unwrap();
    let none = read_branch(&github, &repo, "gh-99-none").await.unwrap();

    assert_eq!(
        stale,
        Some(RemoteBranch {
            oid,
            committed_at: Some("2026-11-10T09:00:00Z".to_owned()),
            open_pr: None,
            default: false,
        })
    );
    assert_eq!(none, None);
    fake.set_branch("acme/demo", "main", &"7".repeat(40), "2026-11-10T09:00:00Z")
        .unwrap();
    let main = read_branch(&github, &repo, "main").await.unwrap().unwrap();
    assert!(main.default, "the default branch is told");
}

/// The read names the branch's open PR (Ruling R38: the rule then blocks).
#[tokio::test]
async fn a_branch_with_an_open_pr_blocks() {
    let fake = prs_fake();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();
    let order = OpenOrder {
        repo: &repo,
        branch: BRANCH,
        base: None,
        title: "Sort the list",
        body: "It sorts.",
    };
    let (PrOpening::Created { number, .. }, _) = open_pr(&github, &mut BTreeMap::new(), &order)
        .await
        .unwrap()
    else {
        panic!("created");
    };

    let read = read_branch(&github, &repo, BRANCH).await.unwrap().unwrap();

    assert_eq!(read.open_pr, Some(number));
}

/// A merged PR's head branch is deleted once; a second delete finds it gone.
#[tokio::test]
async fn after_the_merge_the_head_branch_is_deleted() {
    let fake = prs_fake();
    let oid = "6".repeat(40);
    fake.set_branch("acme/demo", BRANCH, &oid, "2026-11-10T09:00:00Z")
        .unwrap();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();

    let deleted = delete_head(&github, &repo, BRANCH, &oid).await;
    let again = delete_head(&github, &repo, BRANCH, &oid).await;

    assert_eq!(deleted, Ok(BranchDeletion::Deleted));
    assert_eq!(again, Ok(BranchDeletion::Gone));
    let writes = applied(&fake, "DeleteRef");
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0]["variables"]["refId"],
        format!("REF_acme_demo_{BRANCH}")
    );
}

#[tokio::test]
async fn the_repositorys_own_delete_on_merge_skips_it() {
    let fake = prs_fake();
    let oid = "6".repeat(40);
    fake.set_branch("acme/demo", BRANCH, &oid, "2026-11-10T09:00:00Z")
        .unwrap();
    fake.set_delete_branch_on_merge("acme/demo", true).unwrap();
    let github = github_client::client(&fake);

    let skipped = delete_head(&github, &RepoName::new("acme/demo").unwrap(), BRANCH, &oid).await;

    assert_eq!(skipped, Ok(BranchDeletion::DeletesOnMerge));
    assert_eq!(sent(&fake, "DeleteRef"), 0);
}

/// Under the write guard the branch is read and nothing is deleted.
#[tokio::test]
async fn under_the_guard_both_are_would_lines() {
    let fake = prs_fake();
    let oid = "6".repeat(40);
    fake.set_branch("acme/demo", BRANCH, &oid, "2026-11-10T09:00:00Z")
        .unwrap();
    let github = github_client::guarded(&fake);

    let held = delete_head(&github, &RepoName::new("acme/demo").unwrap(), BRANCH, &oid).await;

    assert_eq!(held, Ok(BranchDeletion::Guarded));
    assert_eq!(fake.mutations(), Vec::<Value>::new());
}

/// Ruling R39: an open PR based on the branch keeps it (a delete would close that PR); so does a
/// branch whose head moved past the merged one (a later push would be lost). Nothing is sent.
#[tokio::test]
async fn a_branch_in_use_after_the_merge_is_kept() {
    let fake = prs_fake();
    let oid = "6".repeat(40);
    fake.set_branch("acme/demo", BRANCH, &oid, "2026-11-10T09:00:00Z")
        .unwrap();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();

    let moved = delete_head(&github, &repo, BRANCH, &"7".repeat(40)).await;
    let order = OpenOrder {
        repo: &repo,
        branch: "gh-18-filter",
        base: Some(BRANCH),
        title: "Filter the list",
        body: "On top of the sort.",
    };
    let (PrOpening::Created { number, .. }, _) = open_pr(&github, &mut BTreeMap::new(), &order)
        .await
        .unwrap()
    else {
        panic!("created");
    };
    let based = delete_head(&github, &repo, BRANCH, &oid).await;

    assert_eq!(moved, Ok(BranchDeletion::Moved));
    assert_eq!(based, Ok(BranchDeletion::BasedOn { pr: number }));
    assert_eq!(sent(&fake, "DeleteRef"), 0);
}

/// Ruling R41: an agent whose worktree is on the default branch, with a commit that would
/// fast-forward it, gets its commit pushed onto the Item's own branch: `main` on the origin
/// never moves.
#[tokio::test]
async fn a_worktree_on_main_pushes_onto_the_items_own_branch() {
    let site = Site::new();
    let bare_main = || git(&site.bare(), &["rev-parse", "main"]).trim().to_owned();
    let before = bare_main();
    git(&site.clone_dir(), &["checkout", "-q", "--detach"]);
    git(&site.worktree(), &["checkout", "-q", "-B", "main"]);
    assert_eq!(
        git(&site.worktree(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );

    let pushed = site.push(false).await;

    assert_eq!(
        pushed,
        PushOutcome::Pushed {
            branch: OWN.to_owned(),
            head: site.head(),
            committed_on: Some("main".to_owned()),
            template: None,
        }
    );
    assert_eq!(site.pushed(), Some(site.head()));
    assert_eq!(bare_main(), before, "main on the origin did not move");
}

/// Ruling R45: whichever path sent it (a fix round on a PR whose head is the default branch, a
/// `retry`, a card's Yes), a push onto the repository's default branch does not run, under the
/// write guard too: GitHub names it (`main`), with no `origin/HEAD` in the clone and with one.
#[tokio::test]
async fn a_push_onto_the_default_branch_does_not_run() {
    let site = Site::new();
    let sha = site.head()[..12].to_owned();
    let bare_main = || git(&site.bare(), &["rev-parse", "main"]).trim().to_owned();
    let before = bare_main();

    let unknown = site.push_onto(&sha, (None, "main"), false).await;
    git(
        &site.clone_dir(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let known = site.push_onto(&sha, (None, "main"), false).await;
    let guarded = site.push_onto(&sha, (None, "main"), true).await;
    let leased = site
        .push_onto(&sha, (Some(&"0".repeat(40)), "main"), false)
        .await;

    for outcome in [unknown, known, guarded, leased] {
        assert_eq!(
            outcome,
            PushOutcome::NotRun("main is the default branch".to_owned())
        );
    }
    assert_eq!(bare_main(), before, "main on the origin did not move");
    assert!(matches!(site.push(false).await, PushOutcome::Pushed { .. }));
}

/// Rulings R45, R47b: the default branch is read from GitHub before a push, one `RefOf` read,
/// and a push onto another branch goes.
#[tokio::test]
async fn a_push_reads_the_default_branch_from_github_first() {
    let site = Site::new();

    let pushed = site.push(false).await;

    assert_eq!(
        pushed,
        PushOutcome::Pushed {
            branch: OWN.to_owned(),
            head: site.head(),
            committed_on: Some("gh-17-sort".to_owned()),
            template: None,
        }
    );
    let reads: Vec<Value> = site
        .fake
        .requests()
        .into_iter()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "RefOf")
        .collect();
    assert_eq!(reads.len(), 1, "{reads:?}");
    assert_eq!(reads[0]["variables"]["owner"], "acme");
    assert_eq!(reads[0]["variables"]["name"], "demo");
    assert_eq!(reads[0]["variables"]["branch"], OWN);
}

/// Rulings R45, R47b: git never moves a clone's `origin/HEAD` after the clone. An origin whose
/// default branch was renamed `master` to `main` leaves the clone naming `master`; GitHub names
/// `main`, and a push onto it does not run. The clone's own name stays refused too, with no
/// network.
#[tokio::test]
async fn a_stale_origin_head_still_refuses_the_real_default_branch() {
    let site = Site::new();
    let sha = site.head()[..12].to_owned();
    let bare_main = || git(&site.bare(), &["rev-parse", "main"]).trim().to_owned();
    let before = bare_main();
    // The clone as it was made while the default branch was `master`.
    git(
        &site.clone_dir(),
        &["update-ref", "refs/remotes/origin/master", "HEAD"],
    );
    git(
        &site.clone_dir(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/master",
        ],
    );

    let real = site.push_onto(&sha, (None, "main"), false).await;
    let stale = site.push_onto(&sha, (None, "master"), false).await;

    assert_eq!(
        real,
        PushOutcome::NotRun("main is the default branch".to_owned())
    );
    assert_eq!(bare_main(), before, "main on the origin did not move");
    assert_eq!(
        stale,
        PushOutcome::NotRun("master is the default branch".to_owned())
    );
    let heads = git(&site.bare(), &["for-each-ref", "--format=%(refname)"]);
    assert_eq!(heads.trim(), "refs/heads/main", "nothing was pushed");
}

/// Ruling R47b: a default branch GitHub does not tell (here: a repository the token cannot
/// read) blocks the push with the reason, under the write guard too: no push runs without it.
#[tokio::test]
async fn a_default_branch_that_does_not_read_blocks_the_push() {
    let site = Site::new();
    let sha = site.head()[..12].to_owned();
    let nothing_served = FakeGithub::start().unwrap();

    let pushed = site
        .push_through(&nothing_served, &sha, (None, OWN), false)
        .await;
    let guarded = site
        .push_through(&nothing_served, &sha, (None, OWN), true)
        .await;

    for outcome in [pushed, guarded] {
        assert_eq!(
            outcome,
            PushOutcome::NotRun(
                "the default branch did not read: Could not resolve to a Repository with the \
                 name 'acme/demo'."
                    .to_owned()
            )
        );
    }
    assert_eq!(site.pushed(), None, "nothing was pushed");
    assert_eq!(sent(&nothing_served, "RefOf"), 2);
}

/// Issue #32: the opened PR gets the user as assignee and joins its issue's project, and a red
/// check on its text is fixed by an edit of the PR (`UpdatePullRequest`), never a commit: the
/// PR reads the new title and body.
#[tokio::test]
async fn the_pr_is_placed_and_its_text_is_edited() {
    use jarvis_engine::domain::WriteOutcome;

    let fake = prs_fake();
    let github = github_client::client(&fake);
    let repo = RepoName::new("acme/demo").unwrap();
    let order = OpenOrder {
        repo: &repo,
        branch: BRANCH,
        base: None,
        title: "Sort the list",
        body: "It sorts.",
    };
    let (opened, pr) = open_pr(&github, &mut BTreeMap::new(), &order)
        .await
        .unwrap();
    let PrOpening::Created { number, .. } = opened else {
        panic!("{opened:?}");
    };
    let pr = pr.unwrap();

    let placed = place(&github, &pr, Some("U_reviewer-a"), Some("PVT_acme_7")).await;

    assert_eq!(
        placed,
        (Some(Ok(WriteOutcome::Sent)), Some(Ok(WriteOutcome::Sent)))
    );
    let assigns = applied(&fake, "AddAssignees");
    assert_eq!(assigns[0]["variables"]["assignableId"], pr.as_str());
    let adds = applied(&fake, "AddProjectItem");
    assert_eq!(adds[0]["variables"]["projectId"], "PVT_acme_7");
    assert_eq!(adds[0]["variables"]["contentId"], pr.as_str());

    let edited = edit(
        &github,
        &repo,
        (BRANCH, number),
        "feat: sort the list",
        "It sorts.\n\nCloses #17",
    )
    .await;

    assert_eq!(edited, Ok(WriteOutcome::Sent));
    let edits = applied(&fake, "UpdatePullRequest");
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0]["variables"]["pullRequestId"], pr.as_str());
    assert_eq!(edits[0]["variables"]["title"], "feat: sort the list");
    // Another number than the head's open PR is no edit.
    assert!(
        edit(&github, &repo, (BRANCH, number + 1), "t", "b")
            .await
            .is_err()
    );
    assert_eq!(applied(&fake, "UpdatePullRequest").len(), 1);
}

// Issue #131: a PR's screenshots go to the orphan branch `assets/pr-<n>`.

/// The push of the screenshots `body` names from gh-17's worktree, as PR #40's.
async fn push_shots_of(site: &Site, body: &str, write_guard: bool) -> ShotsOutcome {
    push_shots_with(site, body, Vec::new(), write_guard).await
}

/// [`push_shots_of`] with `qa`: screenshots of the QA run, as files and bytes the worktree
/// does not hold.
async fn push_shots_with(
    site: &Site,
    body: &str,
    qa: Vec<(String, Vec<u8>)>,
    write_guard: bool,
) -> ShotsOutcome {
    let hosts = site.hosts().await;
    let order = ShotsOrder {
        item: ItemId::new("acme-demo-17").unwrap(),
        repo: RepoName::new("acme/demo").unwrap(),
        name: WorkerName::new("gh-17").unwrap(),
        host: None,
        key: PrKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: 40,
            item: ItemId::new("acme-demo-17").unwrap(),
        },
        head: OWN.to_owned(),
        title: "Sort the list".to_owned(),
        body: body.to_owned(),
        qa,
        write_guard,
    };
    let outcome = tokio::time::timeout(WAIT, push_shots(hosts.tokens(), order))
        .await
        .expect("the push ends");
    let WorkOutcome::ShotsPushed { outcome, .. } = outcome else {
        panic!("{outcome:?}");
    };
    outcome
}

/// The worktree's shots folder with `after.png`, ignored as the Worker frame asks: its bytes.
fn saved_shot(site: &Site) -> Vec<u8> {
    let folder = site.worktree().join(".jarvis/shots");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(".gitignore"), "*\n").unwrap();
    let png = b"\x89PNG\r\n\x1a\nnot really".to_vec();
    fs::write(folder.join("after.png"), &png).unwrap();
    png
}

/// The bare repository's branches under `assets/`.
fn assets_branches(site: &Site) -> String {
    git(&site.bare(), &["for-each-ref", "refs/heads/assets"])
        .trim()
        .to_owned()
}

#[tokio::test]
async fn the_named_screenshots_go_to_an_orphan_assets_branch() {
    let site = Site::new();
    let png = saved_shot(&site);
    let head = site.head();

    let outcome = push_shots_of(
        &site,
        "![After](shot:after.png) ![Before](shot:before.png)",
        false,
    )
    .await;

    let ShotsOutcome::Pushed { files, version } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        files,
        vec!["after.png".to_owned()],
        "before.png is not there"
    );
    let tree = git(&site.bare(), &["rev-parse", "assets/pr-40^{tree}"]);
    assert_eq!(version, tree.trim()[..12]);
    assert_eq!(
        git(
            &site.bare(),
            &["ls-tree", "-r", "--name-only", "assets/pr-40"]
        )
        .trim(),
        "pr-40/after.png"
    );
    let parents = git(&site.bare(), &["log", "--format=%P", "assets/pr-40"]);
    assert_eq!(parents.trim(), "", "a root commit");
    let shown = std::process::Command::new("git")
        .args(["cat-file", "blob", "assets/pr-40:pr-40/after.png"])
        .current_dir(site.bare())
        .output()
        .unwrap()
        .stdout;
    assert_eq!(shown, png);
    // The worktree is as it was: no commit, nothing staged or untracked to commit.
    assert_eq!(site.head(), head);
    assert_eq!(git(&site.worktree(), &["status", "--porcelain"]).trim(), "");

    // A second upload replaces the branch: a new version.
    fs::write(site.worktree().join(".jarvis/shots/after.png"), b"new").unwrap();
    let again = push_shots_of(&site, "![After](shot:after.png)", false).await;
    let ShotsOutcome::Pushed { version: next, .. } = again else {
        panic!("{again:?}");
    };
    assert_ne!(next, version);
}

#[tokio::test]
async fn no_screenshot_in_the_folder_pushes_nothing_and_says_why() {
    let site = Site::new();

    let outcome = push_shots_of(&site, "![After](shot:after.png)", false).await;

    assert_eq!(
        outcome,
        ShotsOutcome::NotRun("none of them is in .jarvis/shots".to_owned())
    );
    assert_eq!(assets_branches(&site), "");
}

#[tokio::test]
async fn under_the_guard_no_screenshot_is_pushed() {
    let site = Site::new();
    saved_shot(&site);

    let outcome = push_shots_of(&site, "![After](shot:after.png)", true).await;

    assert_eq!(outcome, ShotsOutcome::Guarded);
    assert_eq!(assets_branches(&site), "");
}

/// Issue #131: a QA run's screenshot comes as bytes (the HUD's asset store), not as a file of the
/// worktree; it goes up beside the Worker's own, whatever the bytes hold.
#[tokio::test]
async fn a_qa_screenshot_goes_up_from_its_bytes_beside_the_workers_file() {
    let site = Site::new();
    saved_shot(&site);
    let qa_png = b"\x89PNG\r\n\x1a\nfrom the QA run\r\n\0".to_vec();

    let outcome = push_shots_with(
        &site,
        "![After](shot:qa-QA1.png) ![Before](shot:after.png)",
        vec![("qa-QA1.png".to_owned(), qa_png.clone())],
        false,
    )
    .await;

    let ShotsOutcome::Pushed { files, .. } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(files, vec!["qa-QA1.png".to_owned(), "after.png".to_owned()]);
    let shown = std::process::Command::new("git")
        .args(["cat-file", "blob", "assets/pr-40:pr-40/qa-QA1.png"])
        .current_dir(site.bare())
        .output()
        .unwrap()
        .stdout;
    assert_eq!(shown, qa_png);
    assert_eq!(git(&site.worktree(), &["status", "--porcelain"]).trim(), "");
}

/// A QA screenshot alone (the worktree has no shots folder) is enough for a push.
#[tokio::test]
async fn a_qa_screenshot_alone_is_pushed_from_a_worktree_with_no_shots_folder() {
    let site = Site::new();

    let outcome = push_shots_with(
        &site,
        "![After](shot:qa-QA1.png)",
        vec![("qa-QA1.png".to_owned(), b"png".to_vec())],
        false,
    )
    .await;

    assert!(
        matches!(outcome, ShotsOutcome::Pushed { .. }),
        "{outcome:?}"
    );
}
