//! Review desk Task 9: the change facts read and the quick read of a review item, through the
//! real helper of a `local` host, the fake `claude` and the fake GitHub. The PR comes from a
//! local bare repository (`bare/acme/api.git`, its `refs/pull/482/head` the PR's head): the
//! clone's `origin` stays GitHub's URL, which the helper's test-only global git config rewrites
//! to the bare one, so no fetch reaches GitHub. The fake GitHub serves `fixtures/github-reviews/`
//! with #482's `headRefOid` set to the commit the bare repository holds. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use jarvis_engine::domain::change_facts::PrFiles;
use jarvis_engine::domain::prompt::{PromptStep, shipped};
use jarvis_engine::domain::quick_read::{QuickRead, ReadRisk};
use jarvis_engine::domain::review_write::ReviewEvent;
use jarvis_engine::domain::routing::{Bounds, LadderStep};
use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, ItemId, RepoName, WorkOutcome,
};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::quick_read::{
    COST_CAP_STOP, ChangesOrder, FetchLocks, HEAD_MOVED, QuickReadOrder, StillWanted, drop_pr_ref,
    quick_read, read_changes,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::github::FakeGithub;
use testkit::proc::{git, script};
use tokio::sync::{mpsc, watch};

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/github_client.rs"]
mod github_client;

/// How long a step may take before the test fails.
const WAIT: Duration = Duration::from_secs(60);

/// The PR every test reads.
const PR: u32 = 482;

/// A site: a home, the helper's `claude` folder, the fake `claude`'s fixtures and log, the bare
/// repository with `main` and the PR head, the clone `repos/api`, and the helper's wrapper.
struct Site {
    dir: TempDir,
}

impl Site {
    fn new() -> Self {
        let site = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["home", "claude", "fixtures/quick-read", "repos"] {
            fs::create_dir_all(site.path(folder)).unwrap();
        }
        fs::copy(
            shared_fixtures().join("quick-read/acme-api-482.json"),
            site.path("fixtures/quick-read/acme-api-482.json"),
        )
        .unwrap();
        let work = site.path("work");
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        fs::write(work.join("README.md"), "api\n").unwrap();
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
        let wrapper = format!(
            "#!/bin/sh\necho $$ > '{pid}'\nPATH='/usr/bin:/bin' HOME='{home}' CLAUDE_CONFIG_DIR='{claude}' GIT_CONFIG_GLOBAL='{config}' GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file FAKE_CLAUDE_FIXTURES='{fixtures}' FAKE_CLAUDE_LOG='{log}' exec '{engine}' \"$@\"\n",
            pid = site.path("helper.pid").display(),
            home = site.path("home").display(),
            claude = site.path("claude").display(),
            config = site.path("gitconfig").display(),
            fixtures = site.path("fixtures").display(),
            log = site.log().display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        );
        script(&site.path("helper"), &wrapper);
        site
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn clone_dir(&self) -> PathBuf {
        self.path("repos/api")
    }

    fn log(&self) -> PathBuf {
        self.path("claude.log")
    }

    /// The PR's head: a commit on `main` that writes `files`, pushed to the bare repository's
    /// `refs/pull/482/head`; its oid.
    fn push_pr_head(&self, files: &[(&str, &str)]) -> String {
        self.push_head_of(PR, files)
    }

    /// [`Site::push_pr_head`] of PR #`n`.
    fn push_head_of(&self, n: u32, files: &[(&str, &str)]) -> String {
        let work = self.path("work");
        git(&work, &["checkout", "-q", "-B", &format!("pr-{n}"), "main"]);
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
                &format!("HEAD:refs/pull/{n}/head"),
            ],
        );
        git(&work, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    /// The fake's own fixture of the quick read of #482.
    fn quick_read_as(&self, fixture: &Value) {
        fs::write(
            self.path("fixtures/quick-read/acme-api-482.json"),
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

    /// Every call the fake logged, as it started.
    fn calls(&self) -> Vec<Value> {
        testkit::claude::log_lines(&self.log())
            .into_iter()
            .filter(|line| line.get("argv").is_some())
            .collect()
    }

    /// The fake GitHub serving the review PRs, #482's head `head`.
    fn github(&self, head: &str) -> FakeGithub {
        self.github_with(&[(PR, head)])
    }

    /// The fake GitHub serving the review PRs, each acme/api PR of `heads` at its head.
    fn github_with(&self, heads: &[(u32, &str)]) -> FakeGithub {
        let fake = FakeGithub::start().unwrap();
        for name in [
            "pulls-acme-api.graphql.json",
            "pulls-acme-web-app.graphql.json",
        ] {
            let mut served: Value = serde_json::from_str(
                &fs::read_to_string(testkit::github::reviews_fixtures_dir().join(name)).unwrap(),
            )
            .unwrap();
            for response in served["responses"].as_array_mut().unwrap() {
                let number = response["variables"]["number"].clone();
                let head = heads.iter().find(|(n, _)| number == *n);
                if let Some((_, head)) = head.filter(|_| name.contains("acme-api")) {
                    response["body"]["data"]["repository"]["pullRequest"]["headRefOid"] =
                        json!(head);
                }
            }
            let copy = self.path(name);
            fs::write(&copy, served.to_string()).unwrap();
            fake.serve_file(&copy).unwrap();
        }
        fake
    }
}

fn shared_fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude-reviews")
}

fn this_pc() -> HostName {
    HostName::new("this-pc").unwrap()
}

fn item() -> ItemId {
    ItemId::new("acme-api-482").unwrap()
}

fn repo() -> RepoName {
    RepoName::new("acme/api").unwrap()
}

/// The quick read of #482 at `head` on this-pc, as the actor orders it (step V1 shipped, the
/// widest bounds).
fn order(head: &str) -> QuickReadOrder {
    QuickReadOrder::new(
        item(),
        repo(),
        PR,
        head.to_owned(),
        "main".to_owned(),
        this_pc(),
        shipped(PromptStep::QuickRead),
        &Bounds::capped(LadderStep::C1Medium, LadderStep::C4High),
    )
}

/// The quick read of `head`, bounded by [`WAIT`]: its outcome's read, and the outcomes before.
async fn read(
    site: &Site,
    hosts: &Hosts,
    head: &str,
) -> (Result<QuickRead, String>, Vec<WorkOutcome>) {
    let fake = site.github(head);
    read_with(hosts, &fake, order(head)).await
}

async fn read_with(
    hosts: &Hosts,
    fake: &FakeGithub,
    order: QuickReadOrder,
) -> (Result<QuickRead, String>, Vec<WorkOutcome>) {
    let (_wanting, wanted) = wanted(&order);
    let (outcome, before) = read_while(hosts, fake, &FetchLocks::default(), order, wanted).await;
    (
        outcome.expect("a read still wanted sends its outcome"),
        before,
    )
}

/// A wanted set that holds `order`'s item and head, and the read's view of it.
fn wanted(order: &QuickReadOrder) -> (watch::Sender<BTreeSet<(ItemId, String)>>, StillWanted) {
    let key = (order.item.clone(), order.head.clone());
    let (tell, wanted) = watch::channel(BTreeSet::from([key]));
    (
        tell,
        StillWanted::new(order.item.clone(), order.head.clone(), wanted),
    )
}

/// The quick read of `order` while `wanted` holds it, bounded by [`WAIT`]: none when it ended
/// with nothing sent.
async fn read_while(
    hosts: &Hosts,
    fake: &FakeGithub,
    fetches: &FetchLocks,
    order: QuickReadOrder,
    wanted: StillWanted,
) -> (Option<Result<QuickRead, String>>, Vec<WorkOutcome>) {
    let (n, head) = (order.n, order.head.clone());
    let (outcome, before) = tokio::time::timeout(
        WAIT,
        quick_read(
            hosts.tokens(),
            github_client::client(fake),
            None,
            (fetches.clone(), wanted),
            order,
        ),
    )
    .await
    .expect("the quick read ends");
    let Some(outcome) = outcome else {
        return (None, before);
    };
    let WorkOutcome::QuickRead {
        item: read_item,
        head: read_head,
        outcome,
    } = outcome
    else {
        panic!("no quick read: {outcome:?}");
    };
    assert_eq!(
        (read_item, read_head),
        (ItemId::new(format!("acme-api-{n}")).unwrap(), head)
    );
    (Some(outcome), before)
}

/// Where the data fence of `prompt` opens and closes: the data sentence before it names the
/// fence's lines too, so the opening line is found by the closing line's id.
fn fence_of(prompt: &str) -> (usize, usize) {
    let close = prompt.rfind("</data id=\"").expect("the fence closes");
    let id = &prompt[close + "</data id=\"".len()..];
    let id = &id[..id.find('"').unwrap()];
    let open = prompt
        .find(&format!("<data id=\"{id}\">"))
        .expect("the fence opens");
    (open, close)
}

fn stdin(call: &Value) -> &str {
    call["stdin"].as_str().unwrap()
}

/// The diff goes to the model fenced as data, with the PR's title and files; the call is
/// read-only with the answer's schema, and the answer is stored as the read of the head.
#[tokio::test]
async fn a_quick_read_sends_the_diff_fenced_and_parses_the_answer() {
    let site = Site::new();
    let head = site.push_pr_head(&[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;

    let (outcome, _) = read(&site, &hosts, &head).await;

    let read = outcome.unwrap();
    assert_eq!(read.head, head);
    assert_eq!(
        read.summary,
        "The export job tries again after a failed upload. A new test covers the retry."
    );
    assert_eq!(read.risk, ReadRisk::Medium);
    assert_eq!(read.proposed, Some(ReviewEvent::Comment));
    assert_eq!(
        read.draft.as_deref(),
        Some("Say how many times the job tries again.")
    );
    assert!(!read.by_rule && !read.over_cap && read.error.is_none());
    let calls = site.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let argv: Vec<&str> = calls[0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    assert!(argv.contains(&"--json-schema"), "{argv:?}");
    assert!(argv.contains(&"-p"), "{argv:?}");
    let prompt = stdin(&calls[0]);
    assert_eq!(
        prompt.lines().next().unwrap(),
        "Read this pull request for a reviewer: acme/api#482. Read only: change no file, run no command that writes, and write to no other place. You send nothing to GitHub: the user reads your answer and decides what Jarvis sends."
    );
    let (open, close) = fence_of(prompt);
    let diff = prompt.find("+fn retry() {}").expect("the diff is sent");
    assert!(open < diff && diff < close, "the diff is inside the fence");
    assert!(prompt.contains("Title: Add retry to the export job"));
    assert!(prompt.contains("- src/export.rs (+12 -2, Modified)"));
    assert_eq!(
        calls[0]["cwd"].as_str().map(PathBuf::from),
        Some(site.clone_dir().canonicalize().unwrap())
    );
}

/// A stop at the cost cap ends the read at once: a second try would pay again.
#[tokio::test]
async fn a_cost_cap_stop_ends_at_once() {
    let site = Site::new();
    site.quick_read_as(&json!({"mode": "budget"}));
    let head = site.push_pr_head(&[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;

    let (outcome, _) = read(&site, &hosts, &head).await;

    assert_eq!(outcome, Err(COST_CAP_STOP.to_owned()));
    assert_eq!(site.calls().len(), 1, "one call, no second try");
}

/// A helper that goes during a call is no answer: the read runs again on the host that came
/// back, but it pays for at most two calls in all, the reruns included.
#[tokio::test]
async fn a_lost_host_is_tried_again_within_two_paid_calls() {
    let site = Site::new();
    site.quick_read_as(&json!({"delayMs": 30_000}));
    let head = site.push_pr_head(&[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let stop_each = async {
        for call in 1..=2 {
            logged(&site, call).await;
            let pid = fs::read_to_string(site.path("helper.pid")).unwrap();
            assert!(
                Command::new("kill")
                    .args(["-TERM", pid.trim()])
                    .status()
                    .unwrap()
                    .success()
            );
        }
    };

    let ((outcome, _), ()) = tokio::join!(read(&site, &hosts, &head), stop_each);

    assert_eq!(
        outcome,
        Err("the host went during the quick read's call".to_owned())
    );
    assert_eq!(site.calls().len(), 2, "two paid calls in all");
}

/// Waits until the fake logged `count` calls.
async fn logged(site: &Site, count: usize) {
    tokio::time::timeout(WAIT, async {
        while site.calls().len() < count {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the call was logged");
}

/// A diff over the cap is read cut at a line end before the cap: the prompt holds at most the
/// cap of it and says that it is cut, and the read says so.
#[tokio::test]
async fn an_over_cap_diff_is_read_cut_at_the_cap() {
    let site = Site::new();
    let big = (0..20_000).fold(String::new(), |mut big, line| {
        let _ = writeln!(big, "line {line}");
        big
    });
    let head = site.push_pr_head(&[("data/big.txt", &big)]);
    let hosts = site.hosts().await;

    let (outcome, _) = read(&site, &hosts, &head).await;

    assert!(outcome.unwrap().over_cap);
    let calls = site.calls();
    let prompt = stdin(&calls[0]);
    assert!(prompt.contains(
        "The diff is cut at the size cap (120000 bytes): judge only what you read, and say that the rest was not read."
    ));
    let (_, close) = fence_of(prompt);
    let diff = &prompt[prompt.find("The diff:\n").unwrap()..close];
    assert!(
        diff.len() <= 120_000 + "The diff:\n".len(),
        "{}",
        diff.len()
    );
    assert!(diff.contains("+line 0\n"));
    assert!(!diff.contains("+line 19999"));
}

/// A head that moved after the rules sent the read reads nothing and calls no model: GitHub
/// lists another head, or the fetched head is not the one GitHub listed.
#[tokio::test]
async fn a_head_that_moved_before_the_fetch_reads_nothing() {
    let site = Site::new();
    let pushed = site.push_pr_head(&[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let listed = "4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a";

    // GitHub lists `pushed`; the read was ordered for `listed`.
    let fake = site.github(&pushed);
    let (moved_on_github, _) = read_with(&hosts, &fake, order(listed)).await;
    // GitHub lists `listed` as the order does, but the PR's ref holds `pushed`.
    let (moved_in_git, _) = read(&site, &hosts, listed).await;

    assert_eq!(moved_on_github, Err(HEAD_MOVED.to_owned()));
    assert_eq!(moved_in_git, Err(HEAD_MOVED.to_owned()));
    assert!(site.calls().is_empty(), "{:?}", site.calls());
}

/// The change facts read of Dependabot's bump is a GitHub read alone: the fake `claude` logs
/// nothing, and each of its commits is signed by GitHub for the bot. That the rules then store a
/// read by rule and send no quick read is `rules::tests::quick_read::a_read_by_rule_sends_no_call`.
#[tokio::test]
async fn the_change_facts_read_calls_no_claude() {
    let site = Site::new();
    let fake = site.github(&"4a".repeat(20));

    let outcome = tokio::time::timeout(
        WAIT,
        read_changes(
            github_client::client(&fake),
            ChangesOrder {
                item: ItemId::new("acme-api-480").unwrap(),
                repo: repo(),
                n: 480,
                head: "48".repeat(20),
            },
        ),
    )
    .await
    .unwrap();

    let WorkOutcome::ChangesRead { outcome, .. } = outcome else {
        panic!("no change facts: {outcome:?}");
    };
    let files = outcome.unwrap();
    assert!(
        files
            .commits
            .iter()
            .all(|commit| { commit.signed_by_github_for.as_deref() == Some("dependabot[bot]") })
    );
    assert!(!fs::exists(site.log()).unwrap(), "no claude call");
}

/// The change facts read lists the files with their kind, and each commit's author; a commit
/// GitHub signed (web-flow) is signed for its author, one the person signed with their own key
/// is not.
#[tokio::test]
async fn the_change_facts_read_lists_files_and_signed_commits() {
    let site = Site::new();
    let head = "4a".repeat(20);
    let fake = site.github(&head);

    let outcome = tokio::time::timeout(
        WAIT,
        read_changes(
            github_client::client(&fake),
            ChangesOrder {
                item: item(),
                repo: repo(),
                n: PR,
                head: head.clone(),
            },
        ),
    )
    .await
    .unwrap();

    let WorkOutcome::ChangesRead {
        item: read_item,
        outcome,
    } = outcome
    else {
        panic!("no change facts: {outcome:?}");
    };
    assert_eq!(read_item, item());
    let files: PrFiles = outcome.unwrap();
    assert_eq!(files.head, head);
    let listed: Vec<(&str, u32, u32, Value)> = files
        .files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.additions,
                file.deletions,
                serde_json::to_value(file.change_type).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("src/export.rs", 12, 2, json!("MODIFIED")),
            ("tests/export.rs", 30, 0, json!("ADDED")),
        ]
    );
    let signed: Vec<(Option<&str>, Option<&str>)> = files
        .commits
        .iter()
        .map(|commit| {
            (
                commit.author_login.as_deref(),
                commit.signed_by_github_for.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        signed,
        [
            (Some("teammate-a"), None),
            (Some("teammate-a"), Some("teammate-a")),
        ]
    );
    assert!(files.commits_complete);
    assert_eq!(files.labels, ["export"]);
}

/// The ref the read fetched the PR's head into pins the PR's objects from git's gc: the end of
/// the review item's clean up deletes it from the clone, and a second delete changes nothing.
#[tokio::test]
async fn an_ended_items_clean_up_removes_its_pr_ref() {
    let site = Site::new();
    let head = site.push_pr_head(&[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    let (outcome, _) = read(&site, &hosts, &head).await;
    assert!(outcome.is_ok(), "{outcome:?}");
    let refs = || git(&site.clone_dir(), &["for-each-ref", "refs/jarvis/"]);
    assert!(refs().contains("refs/jarvis/pr/482"), "{}", refs());

    for _ in 0..2 {
        tokio::time::timeout(
            WAIT,
            drop_pr_ref(hosts.tokens(), FetchLocks::default(), repo(), PR),
        )
        .await
        .expect("the delete ends");
    }

    assert_eq!(refs(), "");
}

/// Task 9 fix round 1: a read waits for its machine with no limit, so the state may stop
/// wanting it meanwhile (a Skip, an end, a Pause): it then ends with nothing sent, and claude is
/// never called.
#[tokio::test]
async fn a_read_no_longer_wanted_while_its_machine_is_down_calls_no_claude() {
    let site = Site::new();
    let head = site.push_pr_head(&[("src/export.rs", "fn retry() {}\n")]);
    let hosts = site.hosts().await;
    // The machine goes and does not come back: its helper no longer starts.
    script(&site.path("helper"), "#!/bin/sh\nexit 1\n");
    let pid = fs::read_to_string(site.path("helper.pid")).unwrap();
    assert!(
        Command::new("kill")
            .args(["-TERM", pid.trim()])
            .status()
            .unwrap()
            .success()
    );
    let fake = site.github(&head);
    let order = order(&head);
    let (tell, wanted) = wanted(&order);
    let ended = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        tell.send_replace(BTreeSet::new());
    };

    let fetches = FetchLocks::default();
    let ((outcome, _), ()) =
        tokio::join!(read_while(&hosts, &fake, &fetches, order, wanted), ended);

    assert_eq!(outcome, None, "nothing sent");
    assert!(site.calls().is_empty(), "{:?}", site.calls());
}

/// Task 9 fix round 1: two reads in one clone fetch `refs/remotes/origin/main` both; git's ref
/// lock would fail one, so the fetches of one clone run one at a time (here after a third
/// holder of the clone's lock), and both reads land.
#[tokio::test]
async fn two_reads_of_one_repository_both_land() {
    let site = Site::new();
    let first = site.push_head_of(482, &[("src/export.rs", "fn retry() {}\n")]);
    let second = site.push_head_of(483, &[("src/size.rs", "fn size() {}\n")]);
    let hosts = site.hosts().await;
    let fake = site.github_with(&[(482, &first), (483, &second)]);
    let fetches = FetchLocks::default();
    let order_of = |n: u32, head: &str| {
        QuickReadOrder::new(
            ItemId::new(format!("acme-api-{n}")).unwrap(),
            repo(),
            n,
            head.to_owned(),
            "main".to_owned(),
            this_pc(),
            shipped(PromptStep::QuickRead),
            &Bounds::capped(LadderStep::C1Medium, LadderStep::C4High),
        )
    };
    let (one, two) = (order_of(482, &first), order_of(483, &second));
    let ((_keep_one, wanted_one), (_keep_two, wanted_two)) = (wanted(&one), wanted(&two));
    // Another fetch of the clone holds its lock: no read fetches, so none reaches claude, until
    // it ends.
    let held = fetches
        .lock(&this_pc(), &site.clone_dir().canonicalize().unwrap())
        .await;
    let release = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(site.calls().is_empty(), "a read fetched past the lock");
        drop(held);
    };

    let ((a, _), (b, _), ()) = tokio::join!(
        read_while(&hosts, &fake, &fetches, one, wanted_one),
        read_while(&hosts, &fake, &fetches, two, wanted_two),
        release
    );

    assert!(a.unwrap().is_ok());
    assert!(b.unwrap().is_ok());
    assert_eq!(site.calls().len(), 2);
}
