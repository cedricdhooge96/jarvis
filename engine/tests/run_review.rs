//! The run of the Review step (`work::review`, user-flow P2 Task 7) through the real helper of a
//! `local` host, in a real git worktree of a temp clone (`<clone>/.claude/worktrees/gh-1`,
//! `origin/HEAD` set): the codex preset's argv and stdin on the fake command reviewer, a
//! finding that comes back, a reviewer that fails twice, and the Claude reviewer's read-only
//! `-p` under the session lock on the fake `claude`.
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

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use jarvis_engine::domain::dispute::Waiver;
use jarvis_engine::domain::prompt::{PromptStep, shipped};
use jarvis_engine::domain::repo_settings::RepoSettings;
use jarvis_engine::domain::review::{
    CommandPreset, Finding, ReviewResult, ReviewSubject, ReviewerRun, ReviewerSpec, Severity,
};
use jarvis_engine::domain::review_decisions::{Decision, Source};
use jarvis_engine::domain::worker::WorkerName;
use jarvis_engine::domain::{
    HostConfig, HostKind, HostName, HostSettings, ItemId, RepoName, WorkOutcome,
};
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::review::{ReviewOrder, run_review};
use serde_json::Value;
use tempfile::TempDir;
use testkit::proc::{git, script};
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(90);

/// A temp host: a home, a `bin` on the interactive `PATH`, the clone `repos/demo` of
/// `acme/demo` with `origin/HEAD` at its first commit, and the Worker `gh-1`'s worktree on a
/// branch one commit past it.
struct Site {
    dir: TempDir,
}

impl Site {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self { dir };
        fs::create_dir_all(site.path("home")).unwrap();
        fs::create_dir_all(site.path("bin")).unwrap();
        fs::create_dir_all(site.path("fixtures/review")).unwrap();
        let clone = site.path("repos/demo");
        fs::create_dir_all(&clone).unwrap();
        git(&clone, &["init", "-q", "-b", "main"]);
        git(
            &clone,
            &["remote", "add", "origin", "git@github.com:acme/demo.git"],
        );
        fs::write(clone.join("README.md"), "demo\n").unwrap();
        fs::write(clone.join(".gitignore"), ".claude/\n").unwrap();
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
        fs::write(worktree.join("sort.ts"), "export const sorted = 1;\n").unwrap();
        git(&worktree, &["add", "-A"]);
        git(&worktree, &["commit", "-q", "-m", "the change"]);
        script(
            &site.path("shell"),
            &format!(
                "#!/bin/sh\nPATH=\"{}:$PATH\"; export PATH\nexec /bin/sh -c \"$2\"\n",
                site.path("bin").display()
            ),
        );
        let wrapper = format!(
            "#!/bin/sh\nPATH='/usr/bin:/bin' HOME='{home}' SHELL='{shell}' \
             FAKE_REVIEWER_FIXTURES='{fixtures}' FAKE_REVIEWER_LOG='{log}' \
             FAKE_CLAUDE_FIXTURES='{fixtures}' FAKE_CLAUDE_LOG='{claude_log}' \
             exec '{engine}' \"$@\"\n",
            home = site.path("home").display(),
            shell = site.path("shell").display(),
            fixtures = site.path("fixtures").display(),
            log = site.path("reviewer.log").display(),
            claude_log = site.path("claude.log").display(),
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

    /// The JSON lines of the log at `rest`, the calls' only (an end's line has no `argv`).
    fn calls(&self, rest: &str) -> Vec<Value> {
        testkit::claude::log_lines(&self.path(rest))
            .into_iter()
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

    /// The review of this site's head by `reviewers`: what came of it.
    async fn review(&self, reviewers: Vec<ReviewerSpec>) -> ReviewResult {
        self.review_with(reviewers, Vec::new()).await.0
    }

    /// The review of this site's head by `reviewers` with the findings the user dropped,
    /// `waivers`: what came of it, and the waivers that hold at the head.
    async fn review_with(
        &self,
        reviewers: Vec<ReviewerSpec>,
        waivers: Vec<Waiver>,
    ) -> (ReviewResult, Option<Vec<Waiver>>) {
        self.review_deciding(reviewers, waivers, Vec::new()).await
    }

    /// The review of this site's head by `reviewers` with the findings the user dropped,
    /// `waivers`, and the user's other `decisions`: what came of it, and the waivers.
    async fn review_deciding(
        &self,
        reviewers: Vec<ReviewerSpec>,
        waivers: Vec<Waiver>,
        decisions: Vec<Decision>,
    ) -> (ReviewResult, Option<Vec<Waiver>>) {
        let hosts = self.hosts().await;
        let order = ReviewOrder {
            item: ItemId::new("acme-demo-1").unwrap(),
            host: None,
            repo: RepoName::new("acme/demo").unwrap(),
            name: WorkerName::new("gh-1").unwrap(),
            sha: self.head(),
            reviewers,
            bounds: RepoSettings::defaults().bounds(),
            n: "1".to_owned(),
            title: "Sort the list".to_owned(),
            done_when: Some("Done when the list sorts.".to_owned()),
            plan: None,
            step: shipped(PromptStep::Review),
            known: None,
            waivers,
            decisions,
            base: None,
            subject: ReviewSubject::Issue,
            until: None,
        };
        let (outcome, _) = tokio::time::timeout(WAIT, run_review(hosts.tokens(), None, order))
            .await
            .expect("the review ends");
        let WorkOutcome::Reviewed {
            result, waivers, ..
        } = outcome
        else {
            panic!("{outcome:?}");
        };
        (result, waivers)
    }

    /// A commit on the worktree's branch that writes `text` to `file`.
    fn commit(&self, file: &str, text: &str) {
        let worktree = self.worktree();
        fs::write(worktree.join(file), text).unwrap();
        git(&worktree, &["add", "-A"]);
        git(&worktree, &["commit", "-q", "-m", file]);
    }
}

fn codex() -> ReviewerSpec {
    ReviewerSpec::Command {
        preset: CommandPreset::Codex,
        argv: Vec::new(),
    }
}

/// Fact F3: the codex preset runs `codex exec` read-only with no session files, its prompt on
/// stdin, in the worktree, under the session lock; its header is skipped.
#[tokio::test]
async fn the_codex_preset_argv_and_stdin() {
    let site = Site::new();
    site.reviewer(
        "codex",
        &serde_json::json!({"mode": "findings", "findings":
            "model: gpt-6.2-sol\nsandbox: read-only\nFINDING Important sort.ts:1 — the name says nothing\nEND FINDINGS\n"}),
    );

    let result = site.review(vec![codex()]).await;

    assert_eq!(
        result.reviewers,
        [ReviewerRun::Ran {
            name: "codex".to_owned(),
            findings: vec![Finding::new(
                Severity::Important,
                "sort.ts",
                1,
                "the name says nothing"
            )],
        }]
    );
    let calls = site.calls("reviewer.log");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let call = &calls[0];
    assert_eq!(
        call["argv"],
        serde_json::json!([
            "exec",
            "-s",
            "read-only",
            "--ephemeral",
            "--skip-git-repo-check",
            "-"
        ])
    );
    assert_eq!(
        PathBuf::from(call["cwd"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        site.worktree().canonicalize().unwrap()
    );
    let stdin = call["stdin"].as_str().unwrap();
    // Fix round 1 of P4 Task 10 (M2): the editable text ends the prompt, the task line before it.
    assert!(
        stdin.contains("Review the change for GitHub issue #1 in acme/demo.\n\n"),
        "{stdin}"
    );
    assert!(stdin.ends_with("do not report a point twice."), "{stdin}");
    assert!(
        stdin.contains("+export const sorted = 1;"),
        "the diff: {stdin}"
    );
    assert!(
        stdin.contains("Done when: Done when the list sorts."),
        "{stdin}"
    );
    // The session lock: no push reaches GitHub, `gh` is signed out.
    assert!(call["env"]["GIT_CONFIG_COUNT"].is_string(), "{call}");
    assert!(call["env"]["GH_CONFIG_DIR"].is_string(), "{call}");
    assert_eq!(call["env"]["ghToken"], false);
}

/// A change that touches `Cargo.lock` and a source file: the lock's hunk is not in the diff the
/// reviewer reads, one line with its counts is, and the source file's hunk still is. A `go.sum`
/// in a folder with a non-ASCII name is named as it is, not quoted and escaped.
#[tokio::test]
async fn a_lock_file_is_left_out_of_the_diff_with_its_counts() {
    let site = Site::new();
    site.reviewer(
        "codex",
        &serde_json::json!({"mode": "findings", "findings": "END FINDINGS\n"}),
    );
    let worktree = site.worktree();
    fs::write(
        worktree.join("Cargo.lock"),
        "# lock\n[[package]]\nname = \"serde\"\nversion = \"9.9.9\"\n",
    )
    .unwrap();
    fs::create_dir_all(worktree.join("web")).unwrap();
    fs::write(worktree.join("web/package-lock.json"), "{\"lock\": 1}\n").unwrap();
    fs::create_dir_all(worktree.join("données")).unwrap();
    fs::write(worktree.join("données/go.sum"), "example.com/m v1 h1:x\n").unwrap();
    git(&worktree, &["add", "-A"]);
    git(&worktree, &["commit", "-q", "-m", "bump"]);

    site.review(vec![codex()]).await;

    let calls = site.calls("reviewer.log");
    let stdin = calls[0]["stdin"].as_str().unwrap();
    assert!(stdin.contains("+export const sorted = 1;"), "{stdin}");
    assert!(
        stdin.contains("- données/go.sum: 1 added, 0 deleted"),
        "{stdin}"
    );
    assert!(
        !stdin.contains("9.9.9"),
        "the lock hunk is in the diff: {stdin}"
    );
    assert!(
        !stdin.contains("diff --git a/Cargo.lock"),
        "the lock hunk is in the diff: {stdin}"
    );
    assert!(
        stdin.contains("- Cargo.lock: 4 added, 0 deleted"),
        "{stdin}"
    );
    assert!(
        stdin.contains("- web/package-lock.json: 1 added, 0 deleted"),
        "{stdin}"
    );
}

/// A typed command's findings come back by its program's name; one that fails is tried once
/// more, then does not run, with its reason.
#[tokio::test]
async fn a_fake_reviewer_finding_comes_back() {
    let site = Site::new();
    site.reviewer(
        "my-review",
        &serde_json::json!({"mode": "findings", "findings":
            "FINDING Critical sort.ts:1 — the export breaks the build\nEND FINDINGS\n"}),
    );
    site.reviewer("broken-review", &serde_json::json!({"mode": "fail"}));
    site.reviewer("quiet-review", &serde_json::json!({"mode": "silent"}));
    let typed = |program: &str| ReviewerSpec::Command {
        preset: CommandPreset::Custom,
        argv: vec![program.to_owned(), "--strict".to_owned()],
    };

    let result = site
        .review(vec![
            typed("my-review"),
            typed("broken-review"),
            typed("quiet-review"),
            typed("no-such-review"),
        ])
        .await;

    let [mine, broken, quiet, missing] = result.reviewers.as_slice() else {
        panic!("{result:?}");
    };
    assert_eq!(
        *mine,
        ReviewerRun::Ran {
            name: "my-review".to_owned(),
            findings: vec![Finding::new(
                Severity::Critical,
                "sort.ts",
                1,
                "the export breaks the build"
            )],
        }
    );
    let reason = |run: &ReviewerRun| match run {
        ReviewerRun::NotRun(not_run) => not_run.reason.clone(),
        ran @ ReviewerRun::Ran { .. } => panic!("{ran:?}"),
    };
    assert!(
        reason(broken).contains("exited 1: broken-review: the review failed"),
        "{broken:?}"
    );
    assert!(
        reason(quiet).contains("printed no END FINDINGS line"),
        "{quiet:?}"
    );
    assert!(
        reason(missing).contains("no-such-review not found on this machine's PATH"),
        "{missing:?}"
    );
    // One retry each, then the reviewer did not run.
    let calls = site.calls("reviewer.log");
    let tries = |name: &str| calls.iter().filter(|call| call["name"] == name).count();
    assert_eq!(
        (
            tries("my-review"),
            tries("broken-review"),
            tries("quiet-review")
        ),
        (1, 2, 2)
    );
}

/// The Claude reviewer: one `claude -p` with no class or effort set, so on the ceiling's
/// (issue #107: the defaults' `c3/high`), read-only (`--tools Read,Grep,Glob`), its answer in the schema, its
/// budget, in the worktree, under the session lock.
#[tokio::test]
async fn the_claude_reviewer_runs_read_only_with_the_lock() {
    let site = Site::new();
    fs::write(
        site.path("fixtures/review/acme-demo-1.json"),
        serde_json::json!({"answers": [{"findings": [
            {"severity": "minor", "path": "sort.ts", "line": 1, "text": "a short name"}
        ]}]})
        .to_string(),
    )
    .unwrap();

    let result = site
        .review(vec![ReviewerSpec::Claude {
            class: None,
            effort: None,
        }])
        .await;

    assert_eq!(
        result.reviewers,
        [ReviewerRun::Ran {
            name: "claude".to_owned(),
            findings: vec![Finding::new(Severity::Minor, "sort.ts", 1, "a short name")],
        }]
    );
    let calls = site.calls("claude.log");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let call = &calls[0];
    let argv: Vec<&str> = call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect();
    let after = |flag: &str| {
        argv.iter()
            .position(|word| *word == flag)
            .and_then(|at| argv.get(at + 1))
            .copied()
    };
    assert_eq!(after("--model"), Some("opus"), "{argv:?}");
    assert_eq!(after("--effort"), Some("high"), "{argv:?}");
    assert_eq!(after("--tools"), Some("Read,Grep,Glob"), "{argv:?}");
    assert!(after("--json-schema").is_some(), "{argv:?}");
    assert!(after("--max-budget-usd").is_some(), "{argv:?}");
    assert_eq!(
        PathBuf::from(call["cwd"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        site.worktree().canonicalize().unwrap()
    );
    assert!(
        call["stdin"]
            .as_str()
            .unwrap()
            .contains("Review the change for GitHub issue #1 in acme/demo.\n\n")
    );
    // The session lock over the read-only call's own environment.
    assert!(call["env"]["GIT_CONFIG_COUNT"].is_string(), "{call}");
    assert!(call["env"]["GH_CONFIG_DIR"].is_string(), "{call}");
    assert_eq!(call["env"]["ghToken"], false);
}

/// Issue #31: a finding the user dropped holds through a change elsewhere (its line moved by
/// the lines added above it, the reviewer told of it); issue #80: a change at its place keeps
/// it, marked changed, and the reviewer reads so.
#[tokio::test]
async fn a_dropped_finding_holds_and_a_change_at_its_place_marks_it() {
    let site = Site::new();
    site.reviewer(
        "codex",
        &serde_json::json!({"mode": "findings", "findings": "END FINDINGS\n"}),
    );
    let body = "export const sorted = 1;\n\n\n\n\nexport const kept = 2;\n";
    site.commit("sort.ts", body);
    let dropped_at = site.head();
    let waiver = Waiver {
        finding: Finding::new(Severity::Important, "sort.ts", 6, "the name says nothing"),
        reason: "the name is the issue's own word".to_owned(),
        sha: dropped_at,
        skipped: false,
        changed: false,
    };
    // Two lines above it, in the same file, far enough from its place: it holds, moved.
    site.commit("sort.ts", &format!("// one\n// two\n{body}"));
    let (_, held) = site.review_with(vec![codex()], vec![waiver.clone()]).await;
    let held = held.expect("the run read the waivers");
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].finding.line, 8);
    assert_eq!(held[0].sha, site.head());
    let stdin = site.calls("reviewer.log")[0]["stdin"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        stdin.contains(
            "- [W1] The user dropped the finding: Important sort.ts:8 the name says nothing"
        ),
        "{stdin}"
    );

    // The line at its place changes: it stays, marked changed, and the reviewer reads so.
    site.commit(
        "sort.ts",
        &format!("// one\n// two\n{}", body.replace("kept = 2", "kept = 3")),
    );
    let (_, changed) = site.review_with(vec![codex()], vec![waiver.clone()]).await;
    assert_eq!(changed, Some(vec![waiver.changed()]));
    let stdin = site.calls("reviewer.log")[1]["stdin"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        stdin.contains("The code at its place changed since the ruling."),
        "{stdin}"
    );
}

/// Issue #80: the reviewer reads the user's decisions as data, each with its key, and the
/// frame's rule for a decided point.
#[tokio::test]
async fn the_reviewer_reads_the_users_decisions() {
    let site = Site::new();
    site.reviewer(
        "codex",
        &serde_json::json!({"mode": "findings", "findings": "END FINDINGS\n"}),
    );
    let decisions = vec![
        Decision {
            source: Source::PlanApproval,
            question: String::new(),
            answer: String::new(),
        },
        Decision {
            source: Source::PlanPoint,
            question: "Who confirms the production value?".to_owned(),
            answer: "A person, before the merge".to_owned(),
        },
    ];

    site.review_deciding(vec![codex()], Vec::new(), decisions)
        .await;

    let stdin = site.calls("reviewer.log")[0]["stdin"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        stdin.contains(
            "- [D2] A point of the plan: Who confirms the production value? The user picked: A \
             person, before the merge"
        ),
        "{stdin}"
    );
    assert!(
        stdin.contains("A point that a decision settles is no finding, after any commit"),
        "{stdin}"
    );
}
