//! A rating through the real helper, against the fake `claude` (`testkit`'s `fake-claude`,
//! the local host's `claude` path, as a user's setting would be): the argv, the stdin and
//! the environment it sees, what each kind of result comes to, the retry, the timeout, and a
//! helper that goes in the middle of a call. Also the engine's branch check, against a local
//! bare `origin`.
//!
//! The helper runs behind a wrapper script that pins `PATH`, `HOME`, the `gh` tokens and the
//! fake's `FAKE_CLAUDE_*` variables, and writes its pid to a file, so a test can stop it.
//! Every wait is bounded by [`WAIT`]. Unix only.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use jarvis_engine::domain::flow::RaterSettings;
use jarvis_engine::domain::prompt::{PromptStep, shipped};
use jarvis_engine::domain::repo_setup::ResolvedSetup;
use jarvis_engine::domain::routing::FenceId;
use jarvis_engine::domain::{BranchCheck, UsageWindow, WorkOutcome};
use jarvis_engine::domain::{
    CliAgent, HostTools, ItemNumber, RATER_TIMEOUT, RaterInput, RatingFacts, RatingRules, RepoName,
    rater_call, rater_prompt, rating_schema,
};
use jarvis_engine::helper::probe::ToolOverrides;
use jarvis_engine::host::protocol::Probe;
use jarvis_engine::host::{HostClient, Launcher};
use jarvis_engine::work::rate::{RateCall, Try, branch_on_origin, rate, rate_once};
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::proc::{git, gone, script};

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(30);

/// A `gh` that is only there to be found: its folder must stay off the rating's `PATH`.
const GH: &str = "#!/bin/sh\n[ \"$1\" = --version ] && echo 'gh version 2.98.0'\nexit 1\n";

/// The fixtures of `fixtures/claude/`: one file per mode.
fn shared_fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude")
}

/// A temp host: a `gh`, a home, the clone `repos/demo` of `acme/demo`, the fake's log, and
/// the wrapper around the real helper.
struct Site {
    dir: TempDir,
    fixtures: PathBuf,
}

impl Site {
    fn new() -> Self {
        Self::with_fixtures(shared_fixtures())
    }

    fn with_fixtures(fixtures: PathBuf) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self { dir, fixtures };
        fs::create_dir_all(site.path("gh-bin")).unwrap();
        fs::create_dir_all(site.path("home")).unwrap();
        script(&site.path("gh-bin/gh"), GH);
        let clone = site.clone_dir();
        fs::create_dir_all(clone.join(".git")).unwrap();
        fs::write(
            clone.join(".git/config"),
            "[remote \"origin\"]\n\turl = git@github.com:acme/demo.git\n",
        )
        .unwrap();
        let wrapper = format!(
            "#!/bin/sh\necho $$ > '{pid}'\nPATH='{gh}:/usr/bin:/bin' SHELL=/bin/false HOME='{home}' GH_TOKEN=gho_fake GITHUB_TOKEN=gho_fake CLAUDE_CODE_EFFORT_LEVEL=max FAKE_CLAUDE_FIXTURES='{fixtures}' FAKE_CLAUDE_LOG='{log}' exec '{engine}' \"$@\"\n",
            pid = site.path("helper.pid").display(),
            gh = site.path("gh-bin").display(),
            home = site.path("home").display(),
            fixtures = site.fixtures.display(),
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
        self.path("repos/demo")
    }

    fn log(&self) -> PathBuf {
        self.path("claude.log")
    }

    /// A helper probed with the fake `claude` as the `claude` path, and scanned.
    async fn connect(&self) -> (HostClient, Probe) {
        let client = HostClient::connect(&Launcher::local_at(self.path("helper")))
            .await
            .unwrap();
        let overrides = ToolOverrides {
            claude: Some(testkit::claude::fake_claude().unwrap()),
            gh: None,
        };
        let probe = client.probe(&overrides).await.unwrap();
        let scan = client.clones(&[self.path("repos")]).await.unwrap();
        assert_eq!(scan.clones.len(), 1, "{scan:?}");
        (client, probe)
    }

    /// Every call the fake logged, as it started (an answered call's `{pid, end}` line is
    /// left out).
    fn calls(&self) -> Vec<Value> {
        testkit::claude::log_lines(&self.log())
            .into_iter()
            .filter(|line| line.get("argv").is_some())
            .collect()
    }
}

/// acme/demo's Setup: the defaults (the hand-off rule went into Research in user-flow P4).
fn setup() -> ResolvedSetup {
    ResolvedSetup::defaults()
}

fn facts() -> RatingFacts {
    serde_json::from_value(json!({
        "title": "Export the run list", "body": "The run list needs an Export button.",
        "issueType": "Feature", "state": "OPEN", "comments": [], "parent": null,
        "blockedBy": [], "linkedPrs": [], "fields": {}
    }))
    .unwrap()
}

/// The rating's tools as the probe found them.
fn tools(probe: &Probe) -> HostTools {
    HostTools {
        claude: probe.claude.clone().unwrap().path,
        git: probe.git.clone().map(|git| git.path),
        gh: probe.gh.clone().map(|gh| gh.path),
        path: probe.path.clone(),
        home: probe.home.clone().unwrap(),
    }
}

/// The call of issue `n` in `acme/demo`, as the Run builds it, with `retry`'s reason.
fn call(site: &Site, probe: &Probe, n: u32, retry: Option<&str>) -> RateCall {
    let (n, repo, setup) = (
        ItemNumber::Int(n),
        RepoName::new("acme/demo").unwrap(),
        setup(),
    );
    let facts = facts();
    let clone = site.clone_dir();
    let prompt = rater_prompt(&RaterInput {
        n: &n,
        repo: &repo,
        clone: clone.to_str().unwrap(),
        setup: &setup,
        project: false,
        facts: Some(&facts),
        request: None,
        pr: None,
        retry,
        // One fence per call of this helper: a host lost during a try runs the same prompt.
        fence: &FenceId::from_bytes([7; 8]),
        step: &shipped(PromptStep::Rate),
    });
    RateCall {
        cwd: clone,
        call: rater_call(&RaterSettings::default(), false, rating_schema()),
        tools: tools(probe),
        prompt,
        rules: RatingRules::of_item(n),
        timeout: RATER_TIMEOUT,
        spent_on: None,
    }
}

/// The windows and the model id of a call's `run.agent`.
fn windows_of(agent: Option<WorkOutcome>) -> (Option<UsageWindow>, Option<UsageWindow>, String) {
    match agent.expect("the stream carries a rate_limit_event") {
        WorkOutcome::Agent {
            five_hour,
            seven_day,
            model_id,
            ..
        } => (five_hour, seven_day, model_id),
        other => panic!("no Agent: {other:?}"),
    }
}

/// One try of issue `n`, bounded by [`WAIT`].
async fn once(site: &Site, n: u32) -> Try {
    let (client, probe) = site.connect().await;
    tokio::time::timeout(WAIT, rate_once(&client, &call(site, &probe, n, None)))
        .await
        .expect("the try ended in time")
        .0
}

/// Both tries of issue `n` on one helper, bounded by [`WAIT`].
async fn both_tries(site: &Site, n: u32) -> Result<jarvis_engine::domain::Rating, String> {
    let (client, probe) = site.connect().await;
    let host = async || Some(client.clone());
    tokio::time::timeout(WAIT, rate(host, |retry| Ok(call(site, &probe, n, retry))))
        .await
        .expect("the rating ended in time")
        .0
}

#[tokio::test]
async fn a_rating_runs_claude_with_the_fixed_argv_and_the_prompt_on_stdin() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    let call = call(&site, &probe, 101, None);
    let (rated, _) = rate_once(&client, &call).await;
    assert!(matches!(rated, Try::Rated(_)), "{rated:?}");
    let calls = site.calls();
    assert_eq!(calls.len(), 1);
    // `claude` ran as the probed path, the host's `claude` setting; the rest is the argv.
    let mut argv = CliAgent::Claude.argv(&call.call);
    argv[0] = testkit::claude::fake_claude()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(calls[0]["argv"], json!(argv));
    assert_eq!(calls[0]["stdin"], json!(call.prompt));
    assert_eq!(
        Path::new(calls[0]["cwd"].as_str().unwrap()),
        site.clone_dir().canonicalize().unwrap()
    );
}

/// Issue #96: a rating call's result `usage` comes back for its Item's step 2, on the same
/// Agent outcome as its windows, and a call with no Item says none.
#[tokio::test]
async fn a_ratings_tokens_come_back_for_its_items_step() {
    use jarvis_engine::domain::ItemId;
    use jarvis_engine::domain::flow_step::BuiltInStep;
    let site = Site::new();
    let (client, probe) = site.connect().await;
    let item = ItemId::new("acme-demo-101").unwrap();
    let counted = RateCall {
        spent_on: Some((item.clone(), BuiltInStep::Rate)),
        ..call(&site, &probe, 101, None)
    };
    let (rated, agent) = rate_once(&client, &counted).await;
    assert!(matches!(rated, Try::Rated(_)), "{rated:?}");
    let Some(WorkOutcome::Agent {
        spent: Some(spent), ..
    }) = agent
    else {
        panic!("no tokens: {agent:?}");
    };
    // The fake's result says 10 input and 5 output tokens.
    assert_eq!(
        (spent.item, spent.step, spent.tokens),
        (item, BuiltInStep::Rate, 15)
    );

    let (_, agent) = rate_once(&client, &call(&site, &probe, 101, None)).await;
    assert!(
        matches!(agent, Some(WorkOutcome::Agent { spent: None, .. })),
        "{agent:?}"
    );
}

#[tokio::test]
async fn a_rating_sees_no_gh_credentials_and_finds_claude_and_git_first_on_path() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    rate_once(&client, &call(&site, &probe, 101, None)).await;
    let env = &site.calls()[0]["env"];
    assert_eq!(
        env["GH_CONFIG_DIR"],
        json!(site.path("home/.local/share/jarvis-app/no-gh-config"))
    );
    assert!(!site.path("home/.local/share/jarvis-app").exists());
    assert_eq!(
        (&env["ghToken"], &env["githubToken"]),
        (&json!(false), &json!(false))
    );
    let path: Vec<&str> = env["PATH"].as_str().unwrap().split(':').collect();
    let claude = testkit::claude::fake_claude().unwrap();
    let git = probe.git.clone().unwrap().path;
    assert_eq!(
        path[..2],
        [
            claude.parent().unwrap().to_str().unwrap(),
            git.parent().unwrap().to_str().unwrap()
        ]
    );
    assert!(
        !path.contains(&site.path("gh-bin").to_str().unwrap()),
        "{path:?}"
    );
}

/// U13 and fact 8: the helper's environment carries `CLAUDE_CODE_EFFORT_LEVEL` (the wrapper
/// sets it, as a user's shell might), and the rating call reaches `claude` without it and with
/// the advisor off.
#[tokio::test]
async fn a_rating_call_unsets_the_effort_variable_and_turns_the_advisor_off() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    rate_once(&client, &call(&site, &probe, 101, None)).await;
    let env = &site.calls()[0]["env"];
    assert_eq!(
        (
            &env["effortLevelSet"],
            &env["CLAUDE_CODE_DISABLE_ADVISOR_TOOL"]
        ),
        (&json!(false), &json!("1"))
    );
}

/// A6: a call its cost cap ended fails the rating at once with [`COST_CAP_STOP`]'s words: no
/// second try (it was paid).
#[tokio::test]
async fn a_budget_stop_ends_the_rating_with_no_second_try() {
    let site = Site::new();
    assert_eq!(
        once(&site, 909).await,
        Try::Stopped("rating stopped at its cost cap".to_owned())
    );
    assert_eq!(
        both_tries(&site, 909).await,
        Err("rating stopped at its cost cap".to_owned())
    );
    assert_eq!(site.calls().len(), 2, "one call per rating");
}

#[tokio::test]
async fn the_fakes_stream_form_keeps_the_rating_path() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    let first = call(&site, &probe, 101, None);
    let argv = CliAgent::Claude.argv(&first.call);
    let at = argv
        .iter()
        .position(|arg| arg == "--output-format")
        .unwrap();
    assert_eq!(argv[at + 1..at + 3], ["stream-json", "--verbose"]);
    let (rated, agent) = rate_once(&client, &first).await;
    assert!(matches!(rated, Try::Rated(_)), "{rated:?}");
    let (five_hour, seven_day, _) = windows_of(agent);
    let percent = |window: Option<UsageWindow>| window.unwrap().used_percentage;
    assert_eq!(percent(five_hour), 42.into());
    assert_eq!(percent(seven_day), 17.into());
    // Both tries of a rating: the windows of its last call.
    let (rating, windows) = {
        let host = async || Some(client.clone());
        tokio::time::timeout(
            WAIT,
            rate(host, |retry| Ok(call(&site, &probe, 903, retry))),
        )
        .await
        .unwrap()
    };
    assert!(rating.is_ok(), "{rating:?}");
    assert!(windows.is_some());
}

/// The Task 11 review: a stream that ends with no result line keeps the windows that
/// arrived before it ended, an exit with no result and a timeout alike (the reading at a
/// limit is the one that matters most).
#[tokio::test]
async fn a_call_cut_short_keeps_the_windows_its_stream_carried() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    let percent = |window: Option<UsageWindow>| window.unwrap().used_percentage;

    let (exited, agent) =
        tokio::time::timeout(WAIT, rate_once(&client, &call(&site, &probe, 906, None)))
            .await
            .unwrap();
    assert!(matches!(exited, Try::Refused(_)), "{exited:?}");
    let (five_hour, _, model_id) = windows_of(agent);
    assert_eq!(percent(five_hour), 42.into());
    assert_eq!(model_id, "claude-sonnet-5-5");

    let slow = RateCall {
        timeout: Duration::from_secs(2),
        ..call(&site, &probe, 907, None)
    };
    let (timed_out, agent) = tokio::time::timeout(WAIT, rate_once(&client, &slow))
        .await
        .unwrap();
    assert_eq!(
        timed_out,
        Try::Refused("the rating ran past its 2 s timeout".to_owned())
    );
    assert_eq!(percent(windows_of(agent).1), 17.into());
}

#[tokio::test]
async fn a_valid_result_is_the_rating() {
    let site = Site::new();
    let Try::Rated(default) = once(&site, 101).await else {
        panic!("not rated");
    };
    assert_eq!(default.tier.to_string(), "c2/medium");
    assert_eq!(
        default.tldr,
        "The fake rater rated acme/demo#101. Done when the fake's check passes."
    );
    assert_eq!(default.questions, []);
    // The fixture's fields over the default: an Opus Tier and one Question.
    let Try::Rated(fixture) = once(&site, 901).await else {
        panic!("not rated");
    };
    assert_eq!(fixture.tier.to_string(), "c3/medium");
    assert_eq!(fixture.questions.len(), 1);
}

#[tokio::test]
async fn a_bad_result_is_retried_once_with_its_reason() {
    let site = Site::new();
    let rating = both_tries(&site, 903).await.unwrap();
    assert_eq!(rating.plan_reason, "");
    let calls = site.calls();
    assert_eq!(calls.len(), 2);
    let retry = calls[1]["stdin"].as_str().unwrap();
    assert!(
        retry.ends_with(
            "\nYour last result was refused: plan needed has no reason. Return a corrected object.\nRate GitHub issue #903 in acme/demo.\n"
        ),
        "{retry}"
    );
    assert!(!calls[0]["stdin"].as_str().unwrap().contains("was refused"));
}

#[tokio::test]
async fn two_bad_results_fail_with_the_reason() {
    let site = Site::new();
    let failed = both_tries(&site, 902).await;
    assert_eq!(failed, Err("plan needed has no reason".to_owned()));
    assert_eq!(site.calls().len(), 2);
}

/// The real parity run's failure: claude 2.1.319 under a desktop session's
/// `CLAUDE_CODE_ENTRYPOINT` ends its stream on a `task_summary` line, after the result, at exit 0.
#[tokio::test]
async fn a_line_after_the_result_line_is_no_failed_try() {
    let site = Site::new();
    let try_ = once(&site, 908).await;
    assert!(matches!(try_, Try::Rated(_)), "{try_:?}");
}

#[tokio::test]
async fn is_error_non_json_and_a_bare_exit_are_failed_tries() {
    let site = Site::new();
    assert_eq!(
        once(&site, 904).await,
        Try::Refused("claude reported an error: the fake rater failed".to_owned())
    );
    let Try::Refused(not_json) = once(&site, 905).await else {
        panic!("not refused");
    };
    assert!(
        not_json.starts_with("the result is not JSON:"),
        "{not_json}"
    );
    assert_eq!(
        once(&site, 906).await,
        Try::Refused("claude exited 1: fake-claude: the call failed".to_owned())
    );
}

#[tokio::test]
async fn a_rating_past_its_timeout_is_a_failed_try() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    let call = RateCall {
        timeout: Duration::from_secs(2),
        ..call(&site, &probe, 907, None)
    };
    let (try_, _) = tokio::time::timeout(WAIT, rate_once(&client, &call))
        .await
        .unwrap();
    assert_eq!(
        try_,
        Try::Refused("the rating ran past its 2 s timeout".to_owned())
    );
    let pid = site.calls()[0]["pid"].to_string();
    assert!(gone(&pid), "the timed-out claude {pid} still runs");
}

#[tokio::test]
async fn a_prompt_over_the_line_cap_is_a_failed_try() {
    let site = Site::new();
    let (client, probe) = site.connect().await;
    let call = RateCall {
        prompt: "p".repeat(25 * 1024 * 1024),
        ..call(&site, &probe, 101, None)
    };
    assert_eq!(
        rate_once(&client, &call).await,
        (
            Try::Refused("the prompt is over the 32 MiB line cap".to_owned()),
            None
        )
    );
    assert_eq!(site.calls(), Vec::<Value>::new());
}

/// A try that cannot be made (no fence id: the random source failed) ends the rating with its
/// reason at once: no call runs, and it never becomes a retry's "Your last result was refused".
#[tokio::test]
async fn a_try_that_cannot_be_made_ends_the_rating_with_its_reason() {
    let site = Site::new();
    let (client, _) = site.connect().await;
    let made = std::sync::atomic::AtomicUsize::new(0);
    let host = async || Some(client.clone());
    let failed = rate(host, |_| {
        made.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err("the system's random source failed: no entropy".to_owned())
    })
    .await;
    assert_eq!(
        failed,
        (
            Err("the system's random source failed: no entropy".to_owned()),
            None
        )
    );
    assert_eq!(made.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(site.calls(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_rating_with_no_host_holding_the_clone_fails_with_no_local_clone() {
    let site = Site::new();
    let (_, probe) = site.connect().await;
    let failed = rate(async || None, |retry| Ok(call(&site, &probe, 101, retry))).await;
    assert_eq!(failed, (Err("no local clone".to_owned()), None));
    assert_eq!(site.calls(), Vec::<Value>::new());
}

/// Waits until the fake has logged `count` calls.
async fn logged(site: &Site, count: usize) {
    tokio::time::timeout(WAIT, async {
        while site.calls().len() < count {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the calls in time");
}

/// Review Focus 3, from the call's side: the helper stopped (SIGTERM) while `claude -p`
/// runs is no failed try; the same try runs again on the next client.
#[tokio::test]
async fn a_stopped_helper_is_not_a_failed_try_and_the_rating_runs_again() {
    let fixtures = tempfile::tempdir().unwrap();
    let fixture = fixtures.path().join("acme-demo-101.json");
    fs::write(&fixture, r#"{"mode": "slow"}"#).unwrap();
    let site = Site::with_fixtures(fixtures.path().to_path_buf());
    let (first, probe) = site.connect().await;
    let mut first = Some(first);
    let host = async || match first.take() {
        Some(client) => Some(client),
        None => Some(site.connect().await.0),
    };
    let stop = async {
        logged(&site, 1).await;
        // The call runs: the next one answers, and this helper stops.
        fs::write(&fixture, r#"{"mode": "ok"}"#).unwrap();
        let pid = fs::read_to_string(site.path("helper.pid")).unwrap();
        let killed = Command::new("kill")
            .args(["-TERM", pid.trim()])
            .status()
            .unwrap();
        assert!(killed.success());
    };
    let (rated, ()) = tokio::time::timeout(WAIT, async {
        tokio::join!(
            rate(host, |retry| Ok(call(&site, &probe, 101, retry))),
            stop
        )
    })
    .await
    .expect("the rating ended in time");
    assert_eq!(rated.0.unwrap().n, ItemNumber::Int(101));
    let calls = site.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    // The same try again: no refusal line.
    assert_eq!(calls[1]["stdin"], calls[0]["stdin"]);
    // Ruling B-T3a: the stopped helper TERMed the first `claude`'s group before it exited.
    let first = calls[0]["pid"].to_string();
    tokio::time::timeout(WAIT, async {
        while !gone(&first) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        let _ = Command::new("kill").args(["-KILL", &first]).status();
        panic!("the stopped helper left its claude {first} running");
    });
}

/// Ruling B-T3f: a helper that goes during every call cannot re-run a paid call forever:
/// three losses end the try as a failed one, and the second try ends the same way.
#[tokio::test]
async fn three_host_losses_in_one_try_are_a_failed_try() {
    let fixtures = tempfile::tempdir().unwrap();
    fs::write(
        fixtures.path().join("acme-demo-101.json"),
        r#"{"mode": "slow"}"#,
    )
    .unwrap();
    let site = Site::with_fixtures(fixtures.path().to_path_buf());
    let (_, probe) = site.connect().await;
    let host = async || Some(site.connect().await.0);
    // Each call, once the fake logged it, loses its helper (SIGTERM, so it is answered
    // `exiting` and its `claude` goes too).
    let stop_each = async {
        for call in 1..=6 {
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
    let (failed, ()) = tokio::time::timeout(WAIT, async {
        tokio::join!(
            rate(host, |retry| Ok(call(&site, &probe, 101, retry))),
            stop_each
        )
    })
    .await
    .expect("the rating ended in time");
    assert_eq!(
        failed.0,
        Err("the host was lost 3 times during this rating".to_owned())
    );
    let calls = site.calls();
    assert_eq!(calls.len(), 6, "three calls per try, two tries");
    let stdin = |k: usize| calls[k]["stdin"].as_str().unwrap();
    assert!(!stdin(2).contains("was refused"), "{}", stdin(2));
    assert!(
        stdin(3).ends_with(
            "Your last result was refused: the host was lost 3 times during this rating. Return a corrected object.\nRate GitHub issue #101 in acme/demo.\n"
        ),
        "{}",
        stdin(3)
    );
}

/// Ruling B-T2f: the engine's branch check counts a branch only when `origin` lists its
/// exact ref, not one that merely ends with it.
#[tokio::test]
async fn a_branch_counts_only_when_origin_lists_its_exact_ref() {
    let site = Site::new();
    let origin = site.path("origin.git");
    let work = site.path("work");
    fs::create_dir_all(&work).unwrap();
    git(
        site.dir.path(),
        &["init", "-q", "--bare", origin.to_str().unwrap()],
    );
    git(&work, &["init", "-q"]);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(
        &work,
        &[
            "push",
            "-q",
            origin.to_str().unwrap(),
            "HEAD:refs/heads/release/12",
            "HEAD:refs/heads/x/refs/heads/release/13",
        ],
    );
    // The clone's `origin` stays the GitHub URL the scan reads; git fetches it from the bare
    // one.
    git(&site.clone_dir(), &["init", "-q"]);
    let config = site.clone_dir().join(".git/config");
    let mut text = fs::read_to_string(&config).unwrap();
    let _ = writeln!(
        text,
        "[url \"{}\"]
	insteadOf = git@github.com:acme/demo.git",
        origin.display()
    );
    fs::write(&config, text).unwrap();
    let (client, _) = site.connect().await;
    let mut found = BTreeMap::new();
    for branch in ["release/12", "release/13", "release/14"] {
        let check =
            tokio::time::timeout(WAIT, branch_on_origin(&client, &site.clone_dir(), branch))
                .await
                .unwrap();
        found.insert(branch, check);
    }
    assert_eq!(
        found,
        BTreeMap::from([
            ("release/12", BranchCheck::Listed),
            ("release/13", BranchCheck::NotListed),
            ("release/14", BranchCheck::NotListed)
        ])
    );
}

/// Ruling B-T3e: a check that could not ask `origin` (`ls-remote` failed, or the host is
/// gone) is no "not found": it is not checked, with its reason for the Item's history.
#[tokio::test]
async fn a_branch_check_that_cannot_reach_origin_is_not_checked_with_its_reason() {
    let site = Site::new();
    git(&site.clone_dir(), &["init", "-q"]);
    let config = site.clone_dir().join(".git/config");
    let mut text = fs::read_to_string(&config).unwrap();
    let _ = writeln!(
        text,
        "[url \"{}\"]\n\tinsteadOf = git@github.com:acme/demo.git",
        site.path("no-such-origin.git").display()
    );
    fs::write(&config, text).unwrap();
    let (client, _) = site.connect().await;
    let check = tokio::time::timeout(
        WAIT,
        branch_on_origin(&client, &site.clone_dir(), "release/12"),
    )
    .await
    .unwrap();
    let BranchCheck::NotChecked(reason) = &check else {
        panic!("checked: {check:?}");
    };
    assert!(reason.starts_with("git ls-remote exited 128: "), "{reason}");
    assert_eq!(
        check.cherry_pick_line(),
        Some(format!("cherry-pick branch not checked: {reason}"))
    );

    let pid = fs::read_to_string(site.path("helper.pid")).unwrap();
    assert!(
        Command::new("kill")
            .args(["-KILL", pid.trim()])
            .status()
            .unwrap()
            .success()
    );
    tokio::time::timeout(WAIT, client.closed()).await.unwrap();
    assert_eq!(
        branch_on_origin(&client, &site.clone_dir(), "release/12").await,
        BranchCheck::NotChecked("the host is unreachable".to_owned())
    );
}
