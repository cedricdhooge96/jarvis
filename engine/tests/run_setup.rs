//! A repository's Setup read (`work::setup`, user-flow P1 Task 3) through the real helper of a
//! `local` host, on a temp git repository whose files are in its index (`git ls-files` lists
//! them), against the fake `claude` (`testkit`'s `fake-claude`, the host's `claude` path): the
//! detection on what the helper read, the one setup call for the gaps (its argv, its schema),
//! what a refused value and a failed call come to, and a host that is down.
//!
//! The helper runs behind a wrapper script that pins `PATH`, `HOME` and the fake's
//! `FAKE_CLAUDE_*` variables, writes its pid to a file, and exits at once while the file `down`
//! is there, so a test can hold its host down. Every wait is bounded by [`WAIT`]. Unix only.
//!
//! Since user-flow P5 Task 5 it also runs the clone onto a tied machine (`work::clone`, D11) and
//! the trust entry at a connect (D12) against local bare repositories ([`CloneSite`]).
//!
//! Since user-flow P5 Task 6 it also runs Pick from GitHub (`github.repos`, C10) and the push
//! right read at connect (`RepoView.access`, D13) through the real `jarvis-engine serve` of
//! `common`, against the fake GitHub, with no batch started: the first launch's Repositories
//! screen connects before any batch exists. The one-account line (P5-C7) is read through
//! `work::repos` on two hosts signed in as two accounts.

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

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "common/github_client.rs"]
mod github_client;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_engine::domain::flow::RaterSettings;
use jarvis_engine::domain::repo_setup::RepoChoice;
use jarvis_engine::domain::repo_setup::{
    Command as SetupCommand, DevServer, MachineTie, Reviewers, SetupProposal, SetupRow, SetupSource,
};
use jarvis_engine::domain::routing::{C4_FROM, ModelClass, UsageReading};
use jarvis_engine::domain::{
    CliAgent, HostConfig, HostKind, HostName, HostSettings, RepoName, Timestamp, WorkOutcome,
};
use jarvis_engine::github::ReadError;
use jarvis_engine::host::{Hosts, HostsOptions};
use jarvis_engine::work::clone::{CloneOrder, clone_repo, trust_at_connect};
use jarvis_engine::work::setup::{SetupOrder, read_setup};
use serde_json::{Value, json};
use tempfile::TempDir;
use testkit::proc::{git, script};
use tokio::sync::mpsc;

/// The longest any one wait may take.
const WAIT: Duration = Duration::from_secs(30);

/// The repository every test reads.
const REPO: &str = "acme/demo";

/// A temp host: a home, the clone `repos/demo` of `acme/demo` (a git repository with an
/// `origin`), the fake's fixtures and log, and the wrapper around the real helper.
struct Site {
    dir: TempDir,
}

impl Site {
    /// A site whose clone holds `files` (path and text), each added to the index.
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let site = Self { dir };
        fs::create_dir_all(site.path("home")).unwrap();
        fs::create_dir_all(site.path("fixtures/setup")).unwrap();
        let clone = site.clone_dir();
        fs::create_dir_all(&clone).unwrap();
        git(&clone, &["init", "-q"]);
        git(
            &clone,
            &["remote", "add", "origin", "git@github.com:acme/demo.git"],
        );
        for (path, text) in files {
            let file = clone.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        git(&clone, &["add", "-A"]);
        let wrapper = format!(
            "#!/bin/sh\n[ -e '{down}' ] && exit 1\necho $$ > '{pid}'\nPATH='/usr/bin:/bin' HOME='{home}' FAKE_CLAUDE_FIXTURES='{fixtures}' FAKE_CLAUDE_LOG='{log}' exec '{engine}' \"$@\"\n",
            down = site.path("down").display(),
            pid = site.path("helper.pid").display(),
            home = site.path("home").display(),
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
        self.path("repos/demo")
    }

    fn log(&self) -> PathBuf {
        self.path("claude.log")
    }

    /// The setup call's fixture for the fake.
    fn answer(&self, fixture: &Value) {
        fs::write(
            self.path("fixtures/setup/acme-demo.json"),
            fixture.to_string(),
        )
        .unwrap();
    }

    /// Every call the fake logged, as it started.
    fn calls(&self) -> Vec<Value> {
        testkit::claude::log_lines(&self.log())
            .into_iter()
            .filter(|line| line.get("argv").is_some())
            .collect()
    }

    /// The `local` host, its `claude` the fake, its clone root `repos`, connected and scanned.
    async fn hosts(&self) -> Hosts {
        self.hosts_with(Some(testkit::claude::fake_claude().unwrap()))
            .await
    }

    /// As [`Site::hosts`], with `claude` as the host's `claude` path: none finds no `claude`
    /// (the wrapper's `PATH` holds none).
    async fn hosts_with(&self, claude: Option<PathBuf>) -> Hosts {
        let config = HostConfig {
            name: HostName::new("this-pc").unwrap(),
            kind: HostKind::Local,
            settings: HostSettings {
                claude_path: claude,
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

    /// The pid of the host's helper, as its wrapper wrote it.
    fn helper_pid(&self) -> String {
        fs::read_to_string(self.path("helper.pid"))
            .unwrap()
            .trim()
            .to_owned()
    }
}

/// The read of `acme/demo` on `hosts`, on the default settings and no usage reading.
async fn read(hosts: &Hosts) -> (Result<SetupProposal, String>, Option<WorkOutcome>) {
    let order = SetupOrder {
        repo: RepoName::new(REPO).unwrap(),
        settings: RaterSettings::default(),
        reading: None,
        tie: MachineTie::All,
    };
    let (outcome, agent) = tokio::time::timeout(WAIT, read_setup(hosts.tokens(), order, |_| {}))
        .await
        .expect("the read ends");
    let WorkOutcome::SetupRead { repo, outcome } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(repo.as_str(), REPO);
    (outcome, agent)
}

fn command(text: &str) -> SetupCommand {
    SetupCommand::parse(text).unwrap()
}

fn found(file: &str) -> SetupSource {
    SetupSource::Found {
        file: file.to_owned(),
    }
}

/// A package with scripts, its lock file, CODEOWNERS and a PR template.
const NPM_CLONE: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{"name": "demo", "scripts": {"lint": "eslint .", "test": "vitest run", "dev": "vite"}}"#,
    ),
    ("package-lock.json", "{}"),
    (".github/CODEOWNERS", "* @reviewer-a\n"),
    (".github/pull_request_template.md", "## What\n"),
];

/// The `--json-schema` of a logged call, parsed.
fn schema_of(call: &Value) -> Value {
    let argv: Vec<&str> = call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    let at = argv.iter().position(|arg| *arg == "--json-schema").unwrap();
    serde_json::from_str(argv[at + 1]).unwrap()
}

/// The schema's required keys.
fn keys_of(schema: &Value) -> Vec<&str> {
    schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|key| key.as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_clone_with_a_lock_file_and_scripts_is_read() {
    let site = Site::new(NPM_CLONE);
    site.answer(&json!({"answer": {"devServer": {"command": "npm run dev", "port": 5173}}}));
    let hosts = site.hosts().await;

    let (outcome, agent) = read(&hosts).await;

    let proposal = outcome.unwrap();
    let setup = &proposal.setup;
    assert_eq!(setup.install, Some(command("npm ci")));
    assert_eq!(
        setup.checks,
        Some(vec![command("npm run lint"), command("npm run test")])
    );
    assert_eq!(setup.reviewers, Some(Reviewers::Codeowners));
    assert_eq!(
        setup.pr_template.as_deref(),
        Some(".github/pull_request_template.md")
    );
    assert_eq!(
        setup.dev_server,
        Some(DevServer {
            command: command("npm run dev"),
            port: 5173,
            worker_ports: 5183,
            start_timeout_secs: jarvis_engine::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS,
        })
    );
    assert!(!proposal.no_tests);
    assert_eq!(
        proposal.sources.get(&SetupRow::Install),
        Some(&found("package-lock.json"))
    );
    assert_eq!(
        proposal.sources.get(&SetupRow::Checks),
        Some(&found("package.json"))
    );
    assert_eq!(
        proposal.sources.get(&SetupRow::Reviewers),
        Some(&found(".github/CODEOWNERS"))
    );
    assert_eq!(
        proposal.sources.get(&SetupRow::DevServer),
        Some(&SetupSource::Proposed)
    );
    assert_eq!(setup.cleared, Vec::<SetupRow>::new());
    assert!(
        matches!(agent, Some(WorkOutcome::Agent { .. })),
        "the call's windows: {agent:?}"
    );
}

#[tokio::test]
async fn the_call_runs_only_for_gaps() {
    let site = Site::new(NPM_CLONE);
    let hosts = site.hosts().await;

    let (outcome, _) = read(&hosts).await;

    assert!(outcome.is_ok(), "{outcome:?}");
    let calls = site.calls();
    assert_eq!(calls.len(), 1, "one call: {calls:?}");
    let call = &calls[0];
    // The checks were found: the schema asks the dev server only.
    assert_eq!(keys_of(&schema_of(call)), ["devServer"]);
    let argv: Vec<&str> = call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    let flag = |name: &str| {
        let at = argv.iter().position(|arg| *arg == name).unwrap();
        argv[at + 1]
    };
    let settings = RaterSettings::default();
    assert_eq!(argv[1], "-p");
    assert_eq!(flag("--tools"), "Read,Grep,Glob");
    assert_eq!(flag("--permission-mode"), "dontAsk");
    assert_eq!(flag("--setting-sources"), "");
    assert_eq!(flag("--disallowedTools"), "Bash");
    assert!(argv.contains(&"--no-session-persistence"));
    let agent = CliAgent::Claude;
    assert_eq!(flag("--model"), agent.model_of(settings.class));
    let effort = settings.effort.effort();
    assert_eq!(flag("--effort"), agent.effort_of(settings.class, effort));
    let stdin = call["stdin"].as_str().unwrap();
    assert!(
        stdin.starts_with("Fill the gaps in the setup of the repository acme/demo:"),
        "{stdin}"
    );
    assert!(stdin.contains("- `devServer`"), "{stdin}");
    assert!(!stdin.contains("- `checks`"), "{stdin}");
    assert!(
        call["cwd"].as_str().unwrap().ends_with("/repos/demo"),
        "in the clone: {call}"
    );

    // No tests found: the checks are a gap too.
    let bare = Site::new(&[("README.md", "# demo\n")]);
    let hosts = bare.hosts().await;
    let (outcome, _) = read(&hosts).await;
    assert!(outcome.unwrap().no_tests);
    let calls = bare.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(keys_of(&schema_of(&calls[0])), ["checks", "devServer"]);
}

#[tokio::test]
async fn a_refused_command_from_the_call_leaves_the_row_empty() {
    let site = Site::new(&[("README.md", "# demo\n")]);
    site.answer(&json!({"answer": {
        "devServer": {"command": "npm run dev && rm -rf ~", "port": 3000},
        "checks": ["make test", "make lint | tee lint.log"]
    }}));
    let hosts = site.hosts().await;

    let (outcome, _) = read(&hosts).await;

    let proposal = outcome.unwrap();
    assert_eq!(proposal.setup.dev_server, None);
    assert_eq!(proposal.sources.get(&SetupRow::DevServer), None);
    assert_eq!(
        proposal.setup.checks,
        Some(Vec::new()),
        "set this or leave it"
    );
    assert!(proposal.no_tests);
    assert_eq!(site.calls().len(), 1, "no second call");
}

#[tokio::test]
async fn a_failed_call_still_gives_the_proposal() {
    let site = Site::new(NPM_CLONE);
    site.answer(&json!({"mode": "error"}));
    let hosts = site.hosts().await;

    let (outcome, _) = read(&hosts).await;

    let proposal = outcome.unwrap();
    assert_eq!(proposal.setup.install, Some(command("npm ci")));
    assert_eq!(proposal.setup.dev_server, None);
    assert_eq!(proposal.sources.get(&SetupRow::DevServer), None);
    assert_eq!(site.calls().len(), 1, "one call, no retry");
}

#[tokio::test]
async fn a_host_down_waits() {
    let site = Site::new(NPM_CLONE);
    site.answer(&json!({"answer": {"devServer": {"command": "npm run dev", "port": 5173}}}));
    let hosts = site.hosts().await;
    fs::write(site.path("down"), "").unwrap();
    let killed = Command::new("kill")
        .args(["-KILL", &site.helper_pid()])
        .status()
        .unwrap();
    assert!(killed.success());

    let order = SetupOrder {
        repo: RepoName::new(REPO).unwrap(),
        settings: RaterSettings::default(),
        reading: None,
        tie: MachineTie::All,
    };
    let said = Arc::new(Mutex::new(Vec::new()));
    let says = {
        let said = Arc::clone(&said);
        move |host: Option<HostName>| said.lock().unwrap().push(host.map(|host| host.to_string()))
    };
    let mut reading = tokio::spawn(read_setup(hosts.tokens(), order, says));
    let early = tokio::time::timeout(Duration::from_millis(1500), &mut reading).await;
    assert!(early.is_err(), "the read waits for its host: {early:?}");
    assert_eq!(
        site.calls(),
        Vec::<Value>::new(),
        "no call while the host is down"
    );
    assert_eq!(
        *said.lock().unwrap(),
        [Some("this-pc".to_owned())],
        "the read says the host it waits for, as a rating does"
    );

    fs::remove_file(site.path("down")).unwrap();
    let (outcome, _) = tokio::time::timeout(WAIT, reading)
        .await
        .expect("the read ends once the host is back")
        .unwrap();

    let WorkOutcome::SetupRead { outcome, .. } = outcome else {
        panic!("{outcome:?}");
    };
    let proposal = outcome.unwrap();
    assert_eq!(proposal.setup.install, Some(command("npm ci")));
    assert_eq!(proposal.setup.dev_server.unwrap().port, 5173);
    assert_eq!(site.calls().len(), 1);
    assert_eq!(
        *said.lock().unwrap(),
        [Some("this-pc".to_owned()), None],
        "and that it waits no more"
    );
}

#[tokio::test]
async fn a_repository_no_host_holds_is_no_proposal() {
    let site = Site::new(NPM_CLONE);
    let hosts = site.hosts().await;
    let order = SetupOrder {
        repo: RepoName::new("acme/other").unwrap(),
        settings: RaterSettings::default(),
        reading: None,
        tie: MachineTie::All,
    };

    let (outcome, _) = tokio::time::timeout(WAIT, read_setup(hosts.tokens(), order, |_| {}))
        .await
        .unwrap();

    let WorkOutcome::SetupRead { outcome, .. } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(outcome, Err("no host holds a clone".to_owned()));
    assert_eq!(site.calls(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_c4_raters_setup_call_runs_on_c3_from_60_percent_of_the_week() {
    let site = Site::new(NPM_CLONE);
    let hosts = site.hosts().await;
    let settings = RaterSettings {
        class: ModelClass::C4,
        ..RaterSettings::default()
    };
    let order = SetupOrder {
        repo: RepoName::new(REPO).unwrap(),
        settings,
        reading: Some(UsageReading {
            five_hour: None,
            seven_day: Some(C4_FROM),
            read_at: Timestamp::from_epoch_millis(0),
        }),
        tie: MachineTie::All,
    };

    let _ = tokio::time::timeout(WAIT, read_setup(hosts.tokens(), order, |_| {}))
        .await
        .unwrap();

    let calls = site.calls();
    let argv: Vec<&str> = calls[0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    let at = argv.iter().position(|arg| *arg == "--model").unwrap();
    assert_eq!(argv[at + 1], CliAgent::Claude.model_of(ModelClass::C3));
}

/// Fix round 1, Important 1: a host with no `claude` still reads the files (no call needs
/// `claude`): the detection lands, its gaps empty.
#[tokio::test]
async fn a_host_with_no_claude_gives_the_detection() {
    let site = Site::new(NPM_CLONE);
    let hosts = site.hosts_with(None).await;

    let (outcome, agent) = read(&hosts).await;

    let proposal = outcome.unwrap();
    assert_eq!(proposal.setup.install, Some(command("npm ci")));
    assert_eq!(
        proposal.sources.get(&SetupRow::Install),
        Some(&found("package-lock.json"))
    );
    assert_eq!(proposal.setup.dev_server, None);
    assert_eq!(agent, None);
    assert_eq!(site.calls(), Vec::<Value>::new());
}

/// Fix round 1, Minor 3: a host that goes during each of the three calls still gives the
/// detection, its gaps empty.
#[tokio::test]
async fn three_host_losses_during_the_call_still_give_the_proposal() {
    let site = Site::new(NPM_CLONE);
    site.answer(&json!({"delayMs": 60_000,
        "answer": {"devServer": {"command": "npm run dev", "port": 5173}}}));
    let hosts = site.hosts().await;
    let order = SetupOrder {
        repo: RepoName::new(REPO).unwrap(),
        settings: RaterSettings::default(),
        reading: None,
        tie: MachineTie::All,
    };
    let mut reading = tokio::spawn(read_setup(hosts.tokens(), order, |_| {}));

    for calls in 1..=3 {
        let deadline = tokio::time::Instant::now() + WAIT;
        while site.calls().len() < calls {
            assert!(
                tokio::time::Instant::now() < deadline,
                "call {calls} started"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // The helper stops its call as it goes: no paid call is left running.
        let stopped = Command::new("kill")
            .args(["-TERM", &site.helper_pid()])
            .status()
            .unwrap();
        assert!(stopped.success());
    }
    let (outcome, _) = tokio::time::timeout(WAIT, &mut reading)
        .await
        .expect("the read ends after the third loss")
        .unwrap();

    let WorkOutcome::SetupRead { outcome, .. } = outcome else {
        panic!("{outcome:?}");
    };
    let proposal = outcome.unwrap();
    assert_eq!(proposal.setup.install, Some(command("npm ci")));
    assert_eq!(proposal.setup.dev_server, None);
    assert_eq!(site.calls().len(), 3);
}

// User-flow P5 Task 5: the clone of a repository onto a tied machine that has none (D11), and
// the trust entry at a connect the user made (D12), through the real helper of a `local` host.
// Every clone comes from a local bare repository: the helper's git reads a test-only global
// config (`GIT_CONFIG_GLOBAL`) that rewrites `https://github.com/` to the site's `bare/`
// folder, so no clone reaches GitHub. The helper's `HOME` and `CLAUDE_CONFIG_DIR` are the
// site's.

/// A site for a clone: a home with no clone, `bare/acme/demo.git` (one commit on `main`)
/// unless `bare` is false, the git config that points GitHub at it, and the helper's wrapper.
struct CloneSite {
    dir: TempDir,
}

impl CloneSite {
    fn new(bare: bool) -> Self {
        let site = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(site.path("home")).unwrap();
        fs::create_dir_all(site.path("claude")).unwrap();
        if bare {
            site.make_bare();
        }
        fs::write(
            site.path("gitconfig"),
            format!(
                "[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n",
                site.path("bare").display()
            ),
        )
        .unwrap();
        let wrapper = format!(
            "#!/bin/sh\nPATH='/usr/bin:/bin' HOME='{home}' CLAUDE_CONFIG_DIR='{claude}' GIT_CONFIG_GLOBAL='{config}' GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file exec '{engine}' \"$@\"\n",
            home = site.path("home").display(),
            claude = site.path("claude").display(),
            config = site.path("gitconfig").display(),
            engine = env!("CARGO_BIN_EXE_jarvis-engine"),
        );
        script(&site.path("helper"), &wrapper);
        site
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    /// `bare/acme/demo.git`, its `HEAD` `main` with one commit.
    fn make_bare(&self) {
        let work = self.path("work");
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        fs::write(work.join("README.md"), "demo\n").unwrap();
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", "first"]);
        let bare = self.path("bare/acme/demo.git");
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        git(
            self.dir.path(),
            &[
                "clone",
                "-q",
                "--bare",
                work.to_str().unwrap(),
                bare.to_str().unwrap(),
            ],
        );
    }

    /// The `local` host `this-pc`, ticked (`agents`) or not, with `roots` as its clone folders.
    async fn hosts(&self, roots: Vec<PathBuf>, agents: bool) -> Hosts {
        let config = HostConfig {
            name: HostName::new("this-pc").unwrap(),
            kind: HostKind::Local,
            settings: HostSettings {
                clone_roots: roots,
                agents,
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

    /// The trust entry of `clone` in the helper's `.claude.json`, if any.
    fn trusted(&self, clone: &std::path::Path) -> bool {
        let text = fs::read_to_string(self.path("claude/.claude.json")).unwrap_or_default();
        let settings: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        settings["projects"][clone.display().to_string()]["hasTrustDialogAccepted"]
            == Value::Bool(true)
    }
}

fn this_pc() -> HostName {
    HostName::new("this-pc").unwrap()
}

/// `clone_repo` of acme/demo onto this-pc, bounded by [`WAIT`].
async fn clone_demo(hosts: &Hosts, trust: bool) -> Result<PathBuf, String> {
    let order = CloneOrder {
        repo: RepoName::new(REPO).unwrap(),
        host: this_pc(),
        trust,
    };
    tokio::time::timeout(WAIT, clone_repo(hosts.tokens(), order))
        .await
        .expect("the clone ends")
}

/// D11, P5-R12: a Tie to a machine without the clone clones it into the machine's first
/// clone folder (made when missing), from GitHub's address for the checked owner and name, and
/// writes nothing to `~/.gitconfig`. At a connect the user made, the new clone is trusted too.
#[tokio::test]
async fn a_tie_to_a_machine_without_the_clone_clones_it_into_its_first_clone_folder() {
    let site = CloneSite::new(true);
    let roots = vec![site.path("home/code"), site.path("home/other")];
    let hosts = site.hosts(roots, true).await;

    let path = clone_demo(&hosts, true).await.unwrap();

    let expected = site.path("home/code/demo").canonicalize().unwrap();
    assert_eq!(path, expected);
    assert!(path.join(".git").is_dir());
    assert!(
        path.join("README.md").is_file(),
        "the branch is checked out"
    );
    let origin = git(&path, &["remote", "get-url", "origin"]);
    assert_eq!(origin.trim(), "https://github.com/acme/demo.git");
    assert!(!site.path("home/.gitconfig").exists(), "no ~/.gitconfig");
    assert!(site.trusted(&path), "trusted at the user's connect");
    // A second clone into the same folder is refused, and changes nothing.
    let again = clone_demo(&hosts, false).await.unwrap_err();
    assert!(again.contains("exists"), "{again}");
}

/// D11: with no clone folder set, the clone goes to `~/Repositories`; with no `trust`, no
/// entry is written (its first start writes it).
#[tokio::test]
async fn a_clone_with_no_clone_folder_goes_to_home_repositories() {
    let site = CloneSite::new(true);
    let hosts = site.hosts(Vec::new(), true).await;

    let path = clone_demo(&hosts, false).await.unwrap();

    assert_eq!(
        path,
        site.path("home/Repositories/demo").canonicalize().unwrap()
    );
    assert!(!site.trusted(&path));
}

/// D11: a failed clone says why, in git's words, and leaves no folder; Try again (a new
/// `repo.clone`) clones again, once the repository is there.
#[tokio::test]
async fn a_failed_clone_says_why_and_try_again_clones_again() {
    let site = CloneSite::new(false);
    let hosts = site.hosts(vec![site.path("home/code")], true).await;

    let why = clone_demo(&hosts, false).await.unwrap_err();
    assert!(why.starts_with("fatal:"), "{why}");
    assert!(!site.path("home/code/demo").exists(), "no half clone");

    site.make_bare();
    let path = clone_demo(&hosts, false).await.unwrap();
    assert!(path.join("README.md").is_file());
}

/// Review Focus 1: nothing changes on a machine that is not ticked: no clone is made there.
#[tokio::test]
async fn no_clone_goes_to_an_unticked_machine() {
    let site = CloneSite::new(true);
    let hosts = site.hosts(vec![site.path("home/code")], false).await;

    let why = clone_demo(&hosts, true).await.unwrap_err();

    assert_eq!(why, "agents may not run on this-pc");
    assert!(!site.path("home/code").exists());
    let trust = trust_at_connect(hosts.tokens(), RepoName::new(REPO).unwrap(), this_pc()).await;
    assert_eq!(trust, Err("agents may not run on this-pc".to_owned()));
    assert!(!site.path("claude/.claude.json").exists());
}

/// D12, P5-R14: at a connect the user made, the trust entry of the clone a tied, ticked
/// machine holds is written at once.
#[tokio::test]
async fn a_connect_by_a_repo_setup_doc_writes_the_trust_entry_on_each_tied_ticked_machine() {
    let site = CloneSite::new(true);
    let code = site.path("home/code");
    fs::create_dir_all(&code).unwrap();
    git(
        &code,
        &[
            "clone",
            "-q",
            site.path("bare/acme/demo.git").to_str().unwrap(),
            "demo",
        ],
    );
    git(
        &code.join("demo"),
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/acme/demo.git",
        ],
    );
    let hosts = site.hosts(vec![code.clone()], true).await;

    let clone = tokio::time::timeout(
        WAIT,
        trust_at_connect(hosts.tokens(), RepoName::new(REPO).unwrap(), this_pc()),
    )
    .await
    .expect("the write ends")
    .unwrap();

    assert_eq!(clone, code.join("demo").canonicalize().unwrap());
    assert!(site.trusted(&clone));
}

// User-flow P5 Task 6: Pick from GitHub (`github.repos`, C10) and the push right read at a
// connect (`RepoView.access`, D13), through the real engine of `common` and the fake GitHub.

/// `common`'s engine with its local host scanned and signed in, and no repository connected:
/// the first launch's Repositories screen, before any batch.
fn unconnected(site: &common::Site, fake: &testkit::github::FakeGithub) -> common::Engine {
    common::Engine::spawn(site, fake).local_host_unconfirmed(site, common::CLONES.len(), |host| {
        host["auth"]["gh"]["login"] == common::ME
    })
}

/// One node of the viewer's repositories, as GitHub answers it.
fn listed(repo: &str, permission: Option<&str>, private: bool, archived: bool) -> Value {
    json!({"nameWithOwner": repo, "viewerPermission": permission,
        "isPrivate": private, "isArchived": archived})
}

/// The reply to `github.repos` with `query`.
fn github_repos(engine: &mut common::Engine, req: &str, query: Option<&str>) -> Value {
    engine.send(&json!({"type": "github.repos", "req": req, "query": query}));
    engine.reply_to(req)
}

/// `repo`'s view in `snapshot`'s `repos`.
fn repo_view<'a>(snapshot: &'a Value, repo: &str) -> Option<&'a Value> {
    snapshot["repos"]
        .as_array()?
        .iter()
        .find(|view| view["repo"] == repo)
}

/// The Repositories screen's pasted link (`acme/demo#17` parsed by the HUD): an empty
/// `repoSetup` doc of `repo`.
fn paste(engine: &mut common::Engine, repo: &str) {
    let doc = json!({"kind": "repoSetup", "repo": repo, "rows": {},
        "at": "2026-11-28T10:00:00.000Z", "doneAt": null, "note": null});
    engine.send(
        &json!({"type": "inbox.add", "req": "paste", "id": "1795860000000-repoSetup-p",
        "doc": doc}),
    );
}

/// C10: `github.repos` lists the viewer's repositories in GitHub's order (newest push first,
/// which the query asks for), each with whether the user may push (`ADMIN`, `MAINTAIN` or
/// `WRITE`) and whether it is private; a read-only one is listed with `push: false`. No commit.
#[test]
fn github_repos_lists_push_repositories_newest_first() {
    let site = common::Site::new();
    let fake = common::fake();
    fake.set_viewer_repositories(vec![
        listed("acme/new", Some("ADMIN"), true, false),
        listed("acme/site", Some("MAINTAIN"), false, false),
        listed("acme/api", Some("WRITE"), false, false),
        listed("acme/docs", Some("READ"), false, false),
        listed("acme/triage", Some("TRIAGE"), true, false),
    ])
    .unwrap();
    let mut engine = unconnected(&site, &fake);
    let before = engine.current();

    let reply = github_repos(&mut engine, "repos-1", None);

    assert_eq!(
        reply["result"],
        json!([
            {"repo": "acme/new", "push": true, "private": true},
            {"repo": "acme/site", "push": true, "private": false},
            {"repo": "acme/api", "push": true, "private": false},
            {"repo": "acme/docs", "push": false, "private": false},
            {"repo": "acme/triage", "push": false, "private": true},
        ]),
        "{reply}"
    );
    let asked = fake
        .requests()
        .into_iter()
        .filter_map(|request| request.body)
        .find(|body| body["operationName"] == "ViewerRepositories")
        .unwrap();
    let query = asked["query"].as_str().unwrap();
    assert!(
        query.contains("orderBy: {field: PUSHED_AT, direction: DESC}")
            && query.contains("first: 100"),
        "{query}"
    );
    assert_eq!(engine.current()["rev"], before["rev"], "no commit");
}

/// C10: a query keeps the repositories whose `owner/name` holds it, whatever its case.
#[test]
fn github_repos_filters_by_query() {
    let site = common::Site::new();
    let fake = common::fake();
    fake.set_viewer_repositories(vec![
        listed("acme/web-site", Some("ADMIN"), false, false),
        listed("acme/api", Some("WRITE"), false, false),
        listed("globex/Site-kit", Some("WRITE"), true, false),
    ])
    .unwrap();
    let mut engine = unconnected(&site, &fake);

    let reply = github_repos(&mut engine, "repos-q", Some("SITE"));

    let names: Vec<&str> = reply["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| choice["repo"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["acme/web-site", "globex/Site-kit"], "{reply}");
}

/// C10: an archived repository takes no PR: it is left out.
#[test]
fn an_archived_repository_is_left_out() {
    let site = common::Site::new();
    let fake = common::fake();
    fake.set_viewer_repositories(vec![
        listed("acme/old", Some("ADMIN"), false, true),
        listed("acme/demo", Some("ADMIN"), false, false),
    ])
    .unwrap();
    let mut engine = unconnected(&site, &fake);

    let reply = github_repos(&mut engine, "repos-a", None);

    assert_eq!(
        reply["result"],
        json!([{"repo": "acme/demo", "push": true, "private": false}]),
        "{reply}"
    );
}

/// Under GitHub's rate limit `github.repos` answers `io` with the limit's line (as
/// `issues.list` does), which the HUD shows as the engine's reason.
#[test]
fn github_repos_under_a_rate_limit_answers_the_limit_line() {
    let site = common::Site::new();
    let fake = common::fake();
    let mut engine = unconnected(&site, &fake);
    fake.set_remaining(testkit::github::Resource::Graphql, 0);

    let reply = github_repos(&mut engine, "repos-l", None);

    assert_eq!(reply["error"]["code"], "io", "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("GitHub is rate-limited until "),
        "{reply}"
    );
}

/// D12, D13: a link pasted on the Repositories screen (its ref parser sends an empty
/// `repoSetup` doc of the link's repository) connects it with no batch: the engine reads its
/// push right (`access: write`) and writes the trust entry of its clone at once, the connect
/// being the user's.
#[test]
fn a_pasted_issue_link_connects_its_repository() {
    let site = common::Site::new();
    site.untrust_clones();
    let fake = common::fake();
    let mut engine = unconnected(&site, &fake);
    let clone = site.clone_path("demo");
    assert!(!site.config.trusted(&clone), "not trusted before the paste");

    paste(&mut engine, "acme/demo");

    let read = engine
        .until(|frame| repo_view(frame, "acme/demo").is_some_and(|view| view["access"] == "write"));
    assert!(
        repo_view(&read, "acme/api").is_none(),
        "only the pasted one"
    );
    let deadline = std::time::Instant::now() + WAIT;
    while !site.config.trusted(&clone) {
        assert!(
            std::time::Instant::now() < deadline,
            "the trust entry at connect"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// P5-C10 (user-flow P5 Task 17): the first launch's connect has no batch, yet its doc reads
/// the Setup at once and asks the setup card; nothing waits for a batch's Board commit.
#[test]
fn a_connect_with_no_batch_reads_the_setup_and_asks_its_card() {
    let site = common::Site::new();
    // The host's `git` on the site's PATH: the read lists the clone's files.
    site.publishable();
    let fake = common::fake();
    let mut engine = unconnected(&site, &fake);

    paste(&mut engine, "acme/demo");

    let asked = engine.until(|frame| !frame["state"]["questions"]["setup-acme--demo"].is_null());
    assert_eq!(
        repo_view(&asked, "acme/demo").map(|view| view["state"].clone()),
        Some(json!("proposed")),
        "{asked}"
    );
}

/// D13: a repository the user may only read connects with `access: read`, the HUD's "read
/// only: Jarvis cannot open a PR here".
#[test]
fn a_read_only_repository_says_jarvis_cannot_open_a_pr() {
    let site = common::Site::new();
    let fake = common::fake();
    fake.set_permission("acme/demo", Some("READ")).unwrap();
    let mut engine = unconnected(&site, &fake);

    paste(&mut engine, "acme/demo");

    let read = engine
        .until(|frame| repo_view(frame, "acme/demo").is_some_and(|view| !view["access"].is_null()));
    assert_eq!(repo_view(&read, "acme/demo").unwrap()["access"], "read");
}

/// A stub `gh` at `<site>/<who>/gh`, signed in to GitHub as `login`.
fn signed_in_gh(site: &CloneSite, who: &str, login: &str) -> PathBuf {
    let gh = site.path(who).join("gh");
    fs::create_dir_all(site.path(who)).unwrap();
    script(
        &gh,
        &format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n  \"--version \"*) echo 'gh version 2.98.0 (2026-08-20)' ;;\n  \"auth status\") echo github.com; echo '  Logged in to github.com account {login} (keyring)' ;;\n  *) exit 64 ;;\nesac\n"
        ),
    );
    gh
}

/// Two ticked `local` hosts, `this-pc` and `build`, signed in to GitHub as `logins`; scanned
/// and their logins read.
async fn signed_in_hosts(site: &CloneSite, logins: (&str, &str)) -> Hosts {
    let host = |name: &str, login: &str| HostConfig {
        name: HostName::new(name).unwrap(),
        kind: HostKind::Local,
        settings: HostSettings {
            gh_path: Some(signed_in_gh(site, name, login)),
            ..HostSettings::default()
        },
    };
    let (tx, mut events) = mpsc::channel(64);
    tokio::spawn(async move { while events.recv().await.is_some() {} });
    let options = HostsOptions {
        local_helper: Some(site.path("helper")),
        retry: |_| Duration::from_millis(100),
        ..HostsOptions::default()
    };
    let hosts = Hosts::with_options(
        vec![host("this-pc", logins.0), host("build", logins.1)],
        tx,
        options,
    );
    assert!(hosts.tokens().scanned(WAIT).await, "the hosts scanned");
    assert!(
        tokio::time::timeout(WAIT, hosts.tokens().logged_in())
            .await
            .unwrap()
    );
    hosts
}

/// The one-account line (P5-C7) of the hosts [`signed_in_hosts`] signs in as two accounts.
const TWO_ACCOUNTS: &str =
    "Machines are signed in to GitHub as @reviewer-a and @reviewer-b: sign them in to one account";

/// P5-C7: while two ticked machines are signed in to GitHub as two accounts, no token is
/// given: `github.repos` sends nothing and fails with the line that names both logins.
#[tokio::test]
async fn github_repos_while_the_logins_disagree_answers_the_one_account_line() {
    let site = CloneSite::new(false);
    let hosts = signed_in_hosts(&site, ("reviewer-a", "reviewer-b")).await;
    let fake = testkit::github::FakeGithub::start().unwrap();
    let github = github_client::client(&fake);

    let listed: Result<Vec<RepoChoice>, ReadError> =
        jarvis_engine::work::repos::list(&hosts.tokens(), &github, None).await;

    assert_eq!(listed, Err(ReadError::Permanent(TWO_ACCOUNTS.to_owned())));
    assert!(fake.requests().is_empty(), "nothing is sent");
}

/// P5-C7 (review M2): the push right's read at a connect sends nothing either while the
/// logins disagree, and fails with the same line: the right stays unknown.
#[tokio::test]
async fn the_push_right_while_the_logins_disagree_answers_the_one_account_line() {
    let site = CloneSite::new(false);
    let hosts = signed_in_hosts(&site, ("reviewer-a", "reviewer-b")).await;
    let fake = common::fake();
    let github = github_client::client(&fake);

    let read = jarvis_engine::work::repos::read_access(
        &hosts.tokens(),
        &github,
        &RepoName::new(REPO).unwrap(),
    )
    .await;

    assert_eq!(read, Err(ReadError::Permanent(TWO_ACCOUNTS.to_owned())));
    assert!(fake.requests().is_empty(), "nothing is sent");
}

/// Review I2: a repository GitHub does not resolve for the token (`repository: null`: one it
/// cannot see, or an organisation's whose SAML sign-in the token lacks) has no known push
/// right: the read fails with why, and is never "read only".
#[tokio::test]
async fn an_unresolved_repository_has_no_known_push_right() {
    let site = CloneSite::new(false);
    let hosts = signed_in_hosts(&site, ("reviewer-a", "reviewer-a")).await;
    let fake = common::fake();
    let github = github_client::client(&fake);

    let hidden = RepoName::new("acme/secret").unwrap();
    let read = jarvis_engine::work::repos::read_access(&hosts.tokens(), &github, &hidden).await;

    assert_eq!(
        read,
        Err(ReadError::Permanent(
            "acme/secret is not visible to this token".to_owned()
        ))
    );
    let demo = RepoName::new(REPO).unwrap();
    let read = jarvis_engine::work::repos::read_access(&hosts.tokens(), &github, &demo).await;
    assert_eq!(
        read,
        Ok(jarvis_engine::domain::repo_setup::RepoAccess::Write)
    );
}

/// The `RepoCheck` requests `fake` was sent.
fn repo_checks(fake: &testkit::github::FakeGithub) -> usize {
    fake.requests()
        .into_iter()
        .filter_map(|request| request.body)
        .filter(|body| body["operationName"] == "RepoCheck")
        .count()
}

/// P5-C15 (review I1, M2): a push right read that failed at the connect (GitHub not
/// answering) leaves `access` null; the next engine's start reads it again, once.
#[test]
fn a_lost_read_at_connect_is_read_again_at_the_next_start() {
    let site = common::Site::new();
    let fake = common::fake();
    fake.fail_on("RepoCheck", 502, "Bad Gateway");
    let mut first = unconnected(&site, &fake);
    paste(&mut first, "acme/demo");
    let deadline = std::time::Instant::now() + WAIT;
    while repo_checks(&fake) == 0 {
        assert!(std::time::Instant::now() < deadline, "the read is sent");
        std::thread::sleep(Duration::from_millis(50));
    }
    let failed = first.current_once(|frame| repo_view(frame, "acme/demo").is_some());
    assert_eq!(
        repo_view(&failed, "acme/demo").unwrap()["access"],
        Value::Null
    );
    drop(first);

    fake.stop_failing_on("RepoCheck");
    let before = repo_checks(&fake);
    let mut second = common::Engine::spawn(&site, &fake);
    second.hello();
    second
        .until(|frame| repo_view(frame, "acme/demo").is_some_and(|view| view["access"] == "write"));
    assert_eq!(repo_checks(&fake) - before, 1, "one read");
}

/// P5-C15 (review I1): a push right read that a rate limit held back is read again, once,
/// when GitHub's state turns `ok` again (the limit's reset).
#[test]
fn a_rate_limits_end_reads_the_push_right_again() {
    let site = common::Site::new();
    let fake = common::fake();
    let mut engine = unconnected(&site, &fake);
    let reset = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3;
    fake.set_reset(testkit::github::Resource::Graphql, reset)
        .unwrap();
    fake.set_remaining(testkit::github::Resource::Graphql, 0);
    paste(&mut engine, "acme/demo");
    engine.until(|frame| frame["github"]["state"] == "limited");
    assert_eq!(
        repo_view(&engine.current(), "acme/demo").unwrap()["access"],
        Value::Null
    );
    fake.set_remaining(testkit::github::Resource::Graphql, 4000);

    engine
        .until(|frame| repo_view(frame, "acme/demo").is_some_and(|view| view["access"] == "write"));
    assert_eq!(repo_checks(&fake), 2, "the limited read and one read again");
}

/// Review desk Task 6c: a review item connects its repository only after Start, and its
/// clone comes before its Setup read. No machine holds acme/api: before Start there is no
/// repository entry and no setup card; Start clones acme/api on the local machine (from a bare
/// repository, through the home's `insteadOf`), and only then is its Setup read and its card
/// asked on a proposal (a read before the clone finds none and asks a failed card).
#[test]
fn a_review_item_connects_its_repository_only_after_start() {
    let site = common::Site::with_clones(&[]);
    site.publishable();
    let fake = common::fake();
    common::serve_reviews(&site, &fake);
    let home = site.path("home");
    let roots = home.join("Repositories");
    fs::create_dir_all(&roots).unwrap();
    let bare = site.path("bare/acme/api.git");
    let work = site.path("work-api");
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    fs::write(work.join("README.md"), "api\n").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "first"]);
    fs::create_dir_all(bare.parent().unwrap()).unwrap();
    git(
        &work,
        &[
            "clone",
            "-q",
            "--bare",
            work.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    fs::write(
        home.join(".gitconfig"),
        format!(
            "[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n",
            site.path("bare").display()
        ),
    )
    .unwrap();
    let mut engine = common::Engine::spawn(&site, &fake);
    let hello = engine.hello();
    let claude = testkit::claude::fake_claude().unwrap();
    engine.send(&json!({"type": "hosts.set", "req": "hosts", "hosts": [{
        "name": hello["hosts"][0]["name"], "kind": {"type": "local"},
        "settings": {"claudePath": claude, "ghPath": site.path("bin/gh"),
                     "cloneRoots": [&roots], "agentsAtOnce": 1}}]}));
    engine.until(|frame| {
        let host = &frame["hosts"][0];
        host["state"]["type"] == "ok" && host["auth"]["gh"]["login"] == common::ME
    });
    let doc = json!({
        "kind": "newBatch", "source": {"type": "reviews"}, "name": null, "newItems": "ask",
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null});
    engine.send(
        &json!({"type": "inbox.add", "req": "s", "id": "1793534400000-newBatch-r", "doc": doc}),
    );

    let carded = engine.until(|frame| {
        frame["state"]["questions"]
            .as_object()
            .is_some_and(|questions| {
                questions
                    .iter()
                    .any(|(id, asked)| common::batch_gate(id) && asked["kind"] == "start")
            })
    });
    assert!(
        repo_view(&carded, "acme/api").is_none(),
        "{}",
        carded["repos"]
    );
    assert!(
        carded["state"]["questions"]["setup-acme--api"].is_null(),
        "no setup card before Start"
    );
    assert!(!roots.join("api").exists(), "no clone before Start");

    engine.yes(&carded, "1793534400300-answer-start");

    let asked = engine.until(|frame| frame["state"]["questions"]["setup-acme--api"].is_object());
    assert!(
        roots.join("api/.git").exists(),
        "the clone landed on the machine before the card"
    );
    let view = repo_view(&asked, "acme/api").unwrap();
    assert_eq!(view["state"], "proposed", "{view}");
    assert!(view["failed"].is_null(), "a read on the clone: {view}");
}
