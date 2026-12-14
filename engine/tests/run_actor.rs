//! Runs in the store's actor: a `start` doc begins a Run, a `stop` doc stops it, and each
//! result of a Run's I/O is applied against the live store, or dropped when its Run is not
//! the live one (spec §3, Start step 1 and "Ordering").
//!
//! Each test serves a store over in-memory pipes (`stdio::run`) with a scripted [`Runner`]:
//! it does no I/O, records each Run it is handed with the results channel, and the test
//! sends the results itself, so it decides when one lands and for which Run. A result sent
//! before a request is applied before it: both go through the actor's one queue, and the
//! result is queued once `send` returns.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_engine::domain::flow::RaterSettings;
use jarvis_engine::domain::repo_settings::{RaterAccess, RaterEffort};
use jarvis_engine::domain::routing::ModelClass;
use jarvis_engine::domain::{
    BatchId, BoardFields, BoardRead, Class, GithubState, IssueKey, ItemId, RatingSubject, RepoName,
    Row, Source, Timestamp, Work, WorkOutcome, WorkResult,
};
use jarvis_engine::host::Hosts;
use jarvis_engine::protocol::PROTOCOL_VERSION;
use jarvis_engine::serve::ServeError;
use jarvis_engine::stdio::{Config, Sources};
use jarvis_engine::store::{FixedClock, Fixture, Store};
use jarvis_engine::work::{
    BatchResults, BatchStart, BatchTask, ExecutorStart, RaterBook, RaterSetup, Runner, WorkCommand,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, Lines};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::task::JoinHandle;

const NOW: &str = "2026-11-01T12:00:00.000Z";
/// The longest wait for a frame that should come. Only a hang reaches it, so it is far above a
/// fast run: 16 test threads on a 4-core hosted runner once took over 5 s for one frame.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// The live batch of a snapshot `frame` (its workspace's newest batch); `null` without one.
fn batch(frame: &Value) -> &Value {
    frame["state"]["workspace"]["batches"]
        .as_object()
        .and_then(|batches| {
            batches
                .values()
                .max_by_key(|batch| batch["beganAt"].as_u64())
        })
        .unwrap_or(&Value::Null)
}

/// One Run the scripted runner was handed.
struct Handed {
    run: BatchId,
    scope: Source,
    results: BatchResults,
    /// The actor's answers to the Run's results; taken by the test that reads them.
    commands: Option<UnboundedReceiver<WorkCommand>>,
    /// Set when the Run's task is dropped: aborted, as a stop or a new start does.
    ended: Arc<AtomicBool>,
    /// The ratings' setup the Run began with.
    raters: RaterBook,
}

/// Sets its flag when dropped, so a test sees that a Run's task was aborted.
struct EndFlag(Arc<AtomicBool>);

impl Drop for EndFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A runner that does no I/O: each Run's task waits for ever, and the test sends results.
#[derive(Default)]
struct Scripted {
    handed: Mutex<Vec<Handed>>,
    /// The executor's results and commands, once the actor started it.
    executor: Mutex<Option<(BatchResults, UnboundedReceiver<WorkCommand>)>>,
    /// Set when the executor's task is dropped.
    executor_ended: Arc<AtomicBool>,
}

impl Runner for Scripted {
    fn start(
        &self,
        start: BatchStart,
        results: BatchResults,
        commands: UnboundedReceiver<WorkCommand>,
    ) -> BatchTask {
        let ended = Arc::new(AtomicBool::new(false));
        let flag = EndFlag(Arc::clone(&ended));
        self.handed.lock().unwrap().push(Handed {
            run: start.begin.batch,
            scope: start.begin.scope,
            results,
            commands: Some(commands),
            ended,
            raters: start.raters,
        });
        Box::pin(async move {
            let _flag = flag;
            std::future::pending::<()>().await;
        })
    }
    /// The executor's work is kept apart from the readers' (`handed`): its commands, for a
    /// test that reads them.
    fn executor(
        &self,
        _start: ExecutorStart,
        results: BatchResults,
        commands: UnboundedReceiver<WorkCommand>,
    ) -> BatchTask {
        *self.executor.lock().unwrap() = Some((results, commands));
        let flag = EndFlag(Arc::clone(&self.executor_ended));
        Box::pin(async move {
            let _flag = flag;
            std::future::pending::<()>().await;
        })
    }
}

/// An engine served over in-memory pipes, as the shell would drive it.
struct Engine {
    dir: TempDir,
    runner: Arc<Scripted>,
    /// `None` once closed.
    input: Option<WriteHalf<DuplexStream>>,
    lines: Lines<BufReader<ReadHalf<DuplexStream>>>,
    served: Option<JoinHandle<Result<(), ServeError>>>,
    /// Kept so the GitHub state's channel stays open.
    _github: watch::Sender<GithubState>,
    snapshot: Value,
    reqs: u32,
}

impl Engine {
    async fn start() -> Self {
        Self::start_in(TempDir::new().unwrap()).await
    }

    /// [`Engine::start`] on the data folder `dir`, with what a test seeded there.
    async fn start_in(dir: TempDir) -> Self {
        let clock = Arc::new(FixedClock(Timestamp::new(NOW).unwrap()));
        let store = Store::open(dir.path(), clock).unwrap();
        let (host_tx, host_events) = tokio::sync::mpsc::channel(8);
        let (github_tx, github) = watch::channel(GithubState::Ok);
        let runner = Arc::new(Scripted::default());
        let sources = Sources {
            hosts: Hosts::new(Vec::new(), host_tx),
            host_events,
            github,
            runner: Arc::clone(&runner) as Arc<dyn Runner>,
            tailnet: Arc::new(jarvis_engine::tailnet::NoTailnet),
        };
        let config = Config {
            dev: false,
            protocol: PROTOCOL_VERSION,
            write_guard: false,
        };
        let (shell, engine) = tokio::io::duplex(1 << 20);
        let (engine_in, engine_out) = tokio::io::split(engine);
        let (shell_read, input) = tokio::io::split(shell);
        let served = tokio::spawn(jarvis_engine::stdio::run(
            store, sources, config, engine_in, engine_out,
        ));
        let mut engine = Self {
            dir,
            runner,
            input: Some(input),
            lines: BufReader::new(shell_read).lines(),
            served: Some(served),
            _github: github_tx,
            snapshot: Value::Null,
            reqs: 0,
        };
        engine.hello().await;
        engine
    }

    /// Sends `frame` with a new `req` and reads up to its reply, keeping the newest snapshot.
    async fn call(&mut self, mut frame: Value) -> Value {
        self.reqs += 1;
        let req = format!("r{}", self.reqs);
        frame["req"] = json!(req);
        self.input
            .as_mut()
            .unwrap()
            .write_all(format!("{frame}\n").as_bytes())
            .await
            .unwrap();
        loop {
            let line = tokio::time::timeout(READ_TIMEOUT, self.lines.next_line())
                .await
                .expect("a frame within the read timeout")
                .unwrap()
                .expect("the engine is still serving");
            let frame: Value = serde_json::from_str(&line).unwrap();
            match frame["type"].as_str() {
                Some("snapshot") => self.snapshot = frame,
                Some("reply") if frame["req"] == req => return frame,
                _ => {}
            }
        }
    }

    /// `hello` publishes the current snapshot: what every result sent before it made.
    async fn hello(&mut self) -> &Value {
        let reply = self
            .call(json!({"type": "hello", "protocol": PROTOCOL_VERSION}))
            .await;
        assert_eq!(reply["ok"], true, "{reply}");
        &self.snapshot
    }

    async fn add(&mut self, id: &str, doc: Value) {
        let reply = self
            .call(json!({"type": "inbox.add", "id": id, "doc": doc}))
            .await;
        assert_eq!(reply["ok"], true, "{reply}");
    }

    /// The Runs the runner was handed, in order.
    fn handed(&self) -> std::sync::MutexGuard<'_, Vec<Handed>> {
        self.runner.handed.lock().unwrap()
    }

    fn results_of(&self, index: usize) -> (BatchId, BatchResults) {
        let handed = self.handed();
        (handed[index].run.clone(), handed[index].results.clone())
    }

    /// The whole inbox as `store.json` holds it: the snapshot carries only its slice.
    fn stored_inbox(&self) -> Value {
        stored(self.dir.path())["inbox"].clone()
    }

    async fn close(mut self) {
        // The shell half stays open for reading; a shutdown is stdin's end for the engine.
        self.input.take().unwrap().shutdown().await.unwrap();
        let served = tokio::time::timeout(READ_TIMEOUT, self.served.take().unwrap())
            .await
            .expect("the engine stops within the read timeout on stdin's end");
        assert!(served.unwrap().is_ok());
    }
}

impl Drop for Engine {
    /// The runner is the actor's too: the results it holds must go with the test, or a
    /// failed test's actor waits on its own queue and the runtime never shuts down. The
    /// executor's results too: they hold the same queue, and a failed test left the job to hang
    /// until CI's 45-minute cut.
    fn drop(&mut self) {
        if let Ok(mut handed) = self.runner.handed.lock() {
            handed.clear();
        }
        if let Ok(mut executor) = self.runner.executor.lock() {
            executor.take();
        }
    }
}

/// The inbox doc `id` of a snapshot, whose inbox is a list of `{id, …doc}`; `null` when the
/// slice leaves it out.
fn listed<'a>(snapshot: &'a Value, id: &str) -> &'a Value {
    snapshot["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or(&Value::Null)
}

/// An old `start` doc's scope as a `newBatch` doc's source: a `project` is a view when it names
/// one, else an iteration; a `repo` is a label.
fn source_of(scope: &Value) -> Value {
    let mut source = scope.clone();
    match scope["type"].as_str() {
        Some("project") if scope.get("view").is_some() => source["type"] = json!("view"),
        Some("project") => source["type"] = json!("iteration"),
        Some("repo") => source["type"] = json!("label"),
        _ => {}
    }
    source
}

fn stored(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("store.json")).unwrap()).unwrap()
}

fn start_doc(scope: &Value) -> Value {
    json!({
        "kind": "newBatch",
        "source": source_of(scope),
        "name": null,
        // An older HUD's `agentsAtOnce` (issue #35: a batch has none of its own) and `toggles`
        // (R20: deleted): read and dropped.
        "agentsAtOnce": 2,
        "newItems": "ask",
        "toggles": {"copilot": false},
        "at": "2026-11-01T11:59:00Z",
        "doneAt": null,
        "note": null
    })
}

fn epic(reference: &str) -> Value {
    start_doc(&json!({"type": "epic", "ref": reference}))
}

fn settings_doc() -> Value {
    json!({
        "kind": "settings", "usageRules": {"askAbove": 70, "holdAbove": 90},
        "at": "2026-11-01T12:02:00Z", "doneAt": null, "note": null
    })
}

fn board(repo: &str, n: u32) -> WorkOutcome {
    let repo = RepoName::new(repo).unwrap();
    WorkOutcome::Board(BoardRead {
        rows: vec![Row {
            id: ItemId::of_issue(&repo, n),
            key: Some(IssueKey {
                repo: repo.clone(),
                number: n,
            }),
            n,
            class: Class::Todo,
            why: None,
            unblocks: None,
            fields: BoardFields::default(),
            pr: None,
            prs: Vec::new(),
            title: format!("Issue {n}"),
            updated_at: None,
            brief: String::new(),
            assignees: Vec::new(),
            others: Vec::new(),
            parent: None,
            blockers: Vec::new(),
            labels: Vec::new(),
            unfinished: None,
            review: None,
        }],
        iteration: None,
        repos: BTreeSet::new(),
        board: None,
        holds: Vec::new(),
        hashes: BTreeMap::new(),
        resumed: false,
        gone: BTreeMap::new(),
        adopted: BTreeMap::new(),
    })
}

fn board_unread(reason: &str) -> WorkOutcome {
    WorkOutcome::BoardUnread {
        reason: reason.to_owned(),
    }
}

async fn send(results: &BatchResults, run: &BatchId, outcome: WorkOutcome) {
    let result = WorkResult {
        batch: run.clone(),
        outcome,
    };
    assert!(results.send(result).await, "the actor still listens");
}

#[tokio::test]
async fn a_bad_scope_takes_the_doc_with_its_note_and_starts_no_run() {
    let mut engine = Engine::start().await;

    engine
        .add(
            "1-start-a",
            start_doc(&json!({"type": "repo", "repo": "acme"})),
        )
        .await;
    let snapshot = engine.hello().await.clone();

    assert_eq!(*batch(&snapshot), Value::Null);
    let doc = listed(&snapshot, "1-start-a");
    assert_eq!(doc["doneAt"], NOW);
    assert_eq!(
        doc["note"],
        "bad scope: repo: owner/repo; a label, a milestone or a search"
    );
    assert!(
        engine.handed().is_empty(),
        "no Run was handed to the runner"
    );
    engine.close().await;
}

#[tokio::test]
async fn a_result_is_applied_against_the_live_state_not_the_state_at_send_time() {
    let mut engine = Engine::start().await;
    engine.add("1-start-a", epic("acme/demo#100")).await;
    let (run, results) = engine.results_of(0);
    // The read's result exists before the doc is added; it is applied after.
    let read = board("acme/demo", 7);

    engine.add("2-settings-x", settings_doc()).await;
    send(&results, &run, read).await;
    let snapshot = engine.hello().await.clone();

    assert!(snapshot["state"]["items"]["acme-demo-7"].is_object());
    assert_eq!(batch(&snapshot)["state"], "booting");
    assert_eq!(
        listed(&snapshot, "2-settings-x")["usageRules"],
        // Issue #96: a doc with no `holdNewAbove` reads its default, 80.
        json!({"askAbove": 70, "holdAbove": 90, "holdNewAbove": 80}),
        "the doc added between the read and its apply is still there"
    );
    assert!(
        listed(&snapshot, "2-settings-x")["doneAt"].is_string(),
        "a settings doc is taken (Ruling 2A-P10)"
    );
    let inbox: BTreeMap<String, Value> = serde_json::from_value(engine.stored_inbox()).unwrap();
    assert!(inbox.contains_key("1-start-a") && inbox.contains_key("2-settings-x"));
    engine.close().await;
}

/// The next answer the actor sent the Run's task, within the read timeout.
async fn answer(commands: &mut UnboundedReceiver<WorkCommand>) -> WorkCommand {
    tokio::time::timeout(READ_TIMEOUT, commands.recv())
        .await
        .expect("an answer within the read timeout")
        .expect("the actor still answers")
}

/// Task 6, in user-flow P4: a commit that took a `flows` doc tells the live Run the ratings'
/// setup with the repository's step 2, before that commit's work: its next rating runs on the
/// new class, effort, rung and prompt, within the repository's bounds (issue #108: `c4/low`
/// under the default `c1/medium` to `c3/high` is `c3/medium`). Another repository rates on
/// the defaults.
#[tokio::test]
async fn a_step_2_change_reaches_the_next_rating() {
    let mut engine = Engine::start().await;
    engine.add("1-start-a", epic("acme/demo#100")).await;
    let mut commands = engine.handed()[0].commands.take().unwrap();
    assert_eq!(engine.handed()[0].raters, RaterBook::default());

    engine
        .add(
            "2-flows-a",
            json!({"kind": "flows", "repo": "acme/demo", "layer": {"shared": {
                "prompt": "Rate it for acme.",
                "options": {"kind": "rate", "model": {"class": "c4", "effort": "low"},
                    "access": "full", "trusted": true}}},
                "at": "2026-11-01T12:03:00Z", "doneAt": null, "note": null}),
        )
        .await;

    let WorkCommand::Raters(book) = answer(&mut commands).await else {
        panic!("the book first");
    };
    let setup = book.setup(&RepoName::new("acme/demo").unwrap());
    assert_eq!(
        setup.settings,
        RaterSettings {
            class: ModelClass::C3,
            effort: RaterEffort::Medium,
            access: RaterAccess::Full,
            trusted: true,
        }
    );
    assert_eq!(setup.step.prompt.as_deref(), Some("Rate it for acme."));
    assert_eq!(
        book.setup(&RepoName::new("acme/api").unwrap()),
        RaterSetup::default(),
        "another repository rates on the defaults"
    );
    assert!(matches!(answer(&mut commands).await, WorkCommand::Work(_)));

    // R3: a second batch, begun beside the first, is handed the book with its start.
    engine.add("3-start-b", epic("acme/demo#100")).await;
    assert_eq!(engine.handed()[1].raters, book);
    engine.close().await;
}

/// Ruling B1: every result of the live Run gets one answer, with the work its commit asks
/// for: one that commits, one that commits nothing, and one whose commit failed (with none).
#[tokio::test]
async fn a_failed_commit_is_still_answered() {
    let mut engine = Engine::start().await;
    engine.add("1-start-a", epic("acme/demo#100")).await;
    let (run, results) = engine.results_of(0);
    let mut commands = engine.handed()[0].commands.take().unwrap();

    send(&results, &run, board("acme/demo", 1)).await;
    let repo = RepoName::new("acme/demo").unwrap();
    assert_eq!(
        answer(&mut commands).await,
        WorkCommand::Applied(vec![Work::Rate {
            item: ItemId::of_issue(&repo, 1),
            subject: RatingSubject::Issue(IssueKey {
                repo: repo.clone(),
                number: 1
            }),
        }]),
        "the Board commit asks its reader to rate its todo Item"
    );
    // Ruling R18: the Setup read is work of no Item, the executor's.
    let (_, mut executor) = engine.runner.executor.lock().unwrap().take().unwrap();
    assert_eq!(
        answer(&mut executor).await,
        WorkCommand::Work(vec![Work::ReadSetup { repo: repo.clone() }]),
        "the executor reads the repository's Setup"
    );
    let probed = WorkOutcome::Probed {
        at: Timestamp::new(NOW).unwrap(),
    };
    send(&results, &run, probed).await;
    assert_eq!(
        answer(&mut commands).await,
        WorkCommand::Applied(Vec::new()),
        "a probe with no change commits nothing and is answered"
    );
    // A folder where the store file goes: the next commit's rename fails, whoever runs it.
    let file = engine.dir.path().join("store.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    std::fs::write(file.join("in-the-way"), "").unwrap();
    send(&results, &run, board("acme/demo", 2)).await;

    assert_eq!(
        answer(&mut commands).await,
        WorkCommand::Applied(Vec::new()),
        "the failed commit is answered, with no work"
    );
    let snapshot = engine.hello().await.clone();
    assert!(
        snapshot["state"]["items"]["acme-demo-2"].is_null(),
        "nothing was committed"
    );
    engine.close().await;
}

/// User-flow P3 Task 1: a `newBatch` doc on an empty workspace commits batch `b1`, booting, of
/// the doc's source, takes the doc and hands the batch to a task of its own. An older HUD's
/// `toggles` on the doc are read and dropped (R20).
#[tokio::test]
async fn a_new_batch_doc_commits_a_booting_batch_and_takes_the_doc() {
    let mut engine = Engine::start().await;

    engine.add("1-start-a", epic("acme/demo#100")).await;
    let snapshot = engine.hello().await.clone();

    let batch = &snapshot["state"]["workspace"]["batches"]["b1"];
    assert_eq!(batch["state"], "booting", "{snapshot}");
    assert_eq!(
        batch["source"],
        json!({"type": "epic", "ref": "acme/demo#100"})
    );
    assert_eq!(batch.get("toggles"), None, "{batch}");
    assert_eq!(snapshot["state"]["workspace"]["usage"], Value::Null);
    assert_eq!(listed(&snapshot, "1-start-a")["doneAt"], NOW);
    assert_eq!(listed(&snapshot, "1-start-a")["note"], Value::Null);
    assert_eq!(
        stored(engine.dir.path())["hud"]["workspace"]["batches"]["b1"]["id"],
        "b1",
        "the batch is stored under its id"
    );
    {
        let handed = engine.handed();
        assert_eq!(handed.len(), 1);
        assert_eq!(handed[0].run.as_str(), "b1");
        assert_eq!(
            handed[0].scope,
            Source::Epic {
                reference: "acme/demo#100".to_owned()
            }
        );
    }
    engine.close().await;
}

/// 3B-U4: a board that fails for good does not stop the Run: its task lives on and reads the
/// board again, and the start doc keeps no note.
#[tokio::test]
async fn a_board_unread_keeps_the_run_and_its_task() {
    let mut engine = Engine::start().await;
    engine.add("1-start-a", epic("acme/demo#100")).await;
    let (run, results) = engine.results_of(0);
    let task_ended = Arc::clone(&engine.handed()[0].ended);

    send(&results, &run, board_unread("no such view")).await;
    let snapshot = engine.hello().await.clone();
    // An abort lands on the runtime's next turn.
    tokio::time::sleep(Duration::from_millis(50)).await;

    assert_eq!(batch(&snapshot)["state"], "booting");
    assert_eq!(batch(&snapshot)["boardError"], "no such view");
    assert_eq!(listed(&snapshot, "1-start-a")["note"], Value::Null);
    assert!(!task_ended.load(Ordering::SeqCst), "the Run's task goes on");
    engine.close().await;
}

/// A `newBatch` doc of the reviews source with its rule for new Items `new_items`.
fn reviews_doc(new_items: &str) -> Value {
    json!({"kind": "newBatch", "source": {"type": "reviews"}, "name": null,
        "newItems": new_items, "at": "2026-11-01T12:01:00Z", "doneAt": null, "note": null})
}

/// A data folder whose store holds an open Reviews batch `b1`, as a Reviews batch that began
/// before this engine.
fn with_an_open_reviews_batch() -> TempDir {
    let dir = TempDir::new().unwrap();
    let hud = serde_json::from_value(json!({"items": {}, "questions": {}, "workspace": {
        "batches": {"b1": {
            "id": "b1", "name": "Reviews", "mark": "R", "source": {"type": "reviews"},
            "iteration": null, "state": "open", "newItems": "ask", "repos": [],
            "beganAt": 1_793_534_400_000_u64
        }}
    }}))
    .unwrap();
    let fixture = Fixture {
        now: Timestamp::new(NOW).unwrap(),
        hud,
        inbox: Vec::new(),
    };
    drop(Store::seed(dir.path(), fixture).unwrap());
    dir
}

/// Review desk Task 3b: one Reviews batch at a time. With a Reviews batch open, a second
/// `newBatch` of the reviews source is refused `invalid` with the open batch's reason, and is not
/// stored.
#[tokio::test]
async fn a_second_reviews_batch_is_refused_invalid() {
    let mut engine = Engine::start_in(with_an_open_reviews_batch()).await;
    assert_eq!(batch(&engine.snapshot)["source"]["type"], "reviews");

    let reply = engine
        .call(json!({"type": "inbox.add", "id": "1-reviews-b", "doc": reviews_doc("ask")}))
        .await;

    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"], "a Reviews batch is open",
        "{reply}"
    );
    assert_eq!(engine.stored_inbox().get("1-reviews-b"), None, "not stored");
    engine.close().await;
}

/// Review desk Task 6a: a Reviews batch begins, and a resend of its accepted `newBatch` (the
/// same id, the same submission) is the same doc, answered `ok` as any resend, not refused as a
/// second Reviews batch.
#[tokio::test]
async fn a_resent_reviews_batch_is_answered_ok() {
    let mut engine = Engine::start().await;
    let first = engine
        .call(json!({"type": "inbox.add", "id": "1-reviews-a", "doc": reviews_doc("ask")}))
        .await;
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(
        batch(&engine.hello().await.clone())["source"]["type"],
        "reviews"
    );

    let again = engine
        .call(json!({"type": "inbox.add", "id": "1-reviews-a", "doc": reviews_doc("ask")}))
        .await;
    assert_eq!(again["ok"], true, "{again}");
    engine.close().await;
}

/// The `batchSettings` doc that closes batch `batch`.
fn close_doc(batch: &str) -> Value {
    json!({"kind": "batchSettings", "batch": batch, "newItems": null,
        "close": true, "at": "2026-11-01T12:07:00Z", "doneAt": null, "note": null})
}

/// Ruling R18: work of no Item is the executor's, which a close does not stop. The Board
/// commit's Setup read goes to the executor; the batch closes while it runs (its reader stops,
/// the executor goes on); the read's result, and a trust write's, land after the close.
#[tokio::test]
async fn trust_and_setup_work_survive_a_close() {
    let mut engine = Engine::start().await;
    engine.add("1-start-a", epic("acme/demo#100")).await;
    let (run, results) = engine.results_of(0);
    let mut commands = engine.handed()[0].commands.take().unwrap();
    send(&results, &run, board("acme/demo", 1)).await;
    let _rate = answer(&mut commands).await;
    let (done, mut executor) = engine.runner.executor.lock().unwrap().take().unwrap();
    let repo = RepoName::new("acme/demo").unwrap();
    assert_eq!(
        answer(&mut executor).await,
        WorkCommand::Work(vec![Work::ReadSetup { repo: repo.clone() }])
    );

    engine.add("2-batch-settings-a", close_doc("b1")).await;
    let closed = engine.hello().await.clone();
    assert_eq!(
        closed["state"]["workspace"]["batches"]["b1"]["state"],
        "closed"
    );
    // Ruling R21: the boarded reader is told to close, and finishes its writes before it ends.
    assert_eq!(
        answer(&mut commands).await,
        WorkCommand::Close,
        "the closed batch's reader is told to close"
    );
    assert!(
        !engine.runner.executor_ended.load(Ordering::SeqCst),
        "the executor goes on"
    );
    assert_eq!(closed["state"]["repos"]["acme/demo"]["state"], "reading");

    let workspace = BatchId::new("workspace").unwrap();
    send(
        &done,
        &workspace,
        WorkOutcome::SetupRead {
            repo: repo.clone(),
            outcome: Err("no host holds a clone".to_owned()),
        },
    )
    .await;
    let _answered = answer(&mut executor).await;
    send(
        &done,
        &workspace,
        WorkOutcome::Trusted {
            repo: repo.clone(),
            place: None,
            written: Ok(()),
        },
    )
    .await;
    let _answered = answer(&mut executor).await;
    let landed = engine.hello().await.clone();
    assert_ne!(
        landed["state"]["repos"]["acme/demo"]["state"], "reading",
        "the Setup read landed: {}",
        landed["state"]["repos"]
    );
    assert_eq!(
        landed["state"]["workspace"]["trusted"],
        json!(["acme/demo"]),
        "the trust write landed"
    );
    engine.close().await;
}

/// A data folder whose store holds an open Reviews batch `b1` with a teammate's PR #482 of
/// acme/api and its Review card `review-acme-api-482-3f1c9a526f1e`, asked and open.
fn with_an_open_review_card() -> TempDir {
    let dir = TempDir::new().unwrap();
    let mut item: Value = serde_json::from_str(include_str!(
        "../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item["batch"] = json!("b1");
    item["requestedReview"]["author"] = json!("teammate-a");
    item["requestedReview"]["authorIsBot"] = json!(false);
    item["requestedReview"]["changes"]["botCommitsOnly"] = json!(false);
    let mut card: Value =
        serde_json::from_str(include_str!("../../fixtures/samples/question-review.json")).unwrap();
    card["author"] = json!("teammate-a");
    card["answers"] = json!(["approve", "requestChanges", "comment"]);
    let hud = serde_json::from_value(json!({
        "items": {"acme-api-482": item},
        "questions": {"review-acme-api-482-3f1c9a526f1e": card},
        "workspace": {"batches": {"b1": {
            "id": "b1", "name": "Reviews", "mark": "R", "source": {"type": "reviews"},
            "iteration": null, "state": "open", "newItems": "ask", "repos": [],
            "beganAt": 1_793_534_400_000_u64
        }}}
    }))
    .unwrap();
    let fixture = Fixture {
        now: Timestamp::new(NOW).unwrap(),
        hud,
        inbox: Vec::new(),
    };
    drop(Store::seed(dir.path(), fixture).unwrap());
    dir
}

/// A `reviewAnswer` doc `answer` with `body` to the open card of [`with_an_open_review_card`].
fn review_answer(answer: &str, body: Option<&str>) -> Value {
    json!({"kind": "reviewAnswer", "question": "review-acme-api-482-3f1c9a526f1e",
        "questionAskedAt": "2026-12-07T09:31:00.000Z", "answer": answer, "body": body,
        "threads": [], "at": "2026-12-07T09:40:00.000Z", "doneAt": null, "note": null})
}

/// Review desk Task 11 (design §5.6): the engine, not only the HUD, refuses a take over of a
/// teammate's PR; nothing is stored and the card stays open.
#[tokio::test]
async fn the_engine_refuses_take_over_on_a_teammates_pr() {
    let mut engine = Engine::start_in(with_an_open_review_card()).await;

    let reply = engine
        .call(json!({"type": "inbox.add", "id": "1-reviewAnswer-a",
            "doc": review_answer("takeOver", None)}))
        .await;

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"],
        "take over is only for a trusted bot's PR: Jarvis never pushes to a teammate's PR",
        "{reply}"
    );
    assert_eq!(engine.stored_inbox().get("1-reviewAnswer-a"), None);
    engine.close().await;
}

/// Review desk Task 11: a change request with no text is refused.
#[tokio::test]
async fn request_changes_needs_text() {
    let mut engine = Engine::start_in(with_an_open_review_card()).await;

    for body in [None, Some("  ")] {
        let reply = engine
            .call(json!({"type": "inbox.add", "id": "1-reviewAnswer-a",
                "doc": review_answer("requestChanges", body)}))
            .await;

        assert_eq!(reply["error"]["code"], "invalid", "{reply}");
        assert_eq!(
            reply["error"]["message"], "a change request or a comment needs its text",
            "{reply}"
        );
    }
    engine.close().await;
}

/// Review desk Task 11: a second answer to a Review card is refused and sends nothing; a resend
/// of the first is the same doc, answered `ok`.
#[tokio::test]
async fn a_second_answer_to_a_review_card_sends_nothing() {
    let mut engine = Engine::start_in(with_an_open_review_card()).await;
    let first = engine
        .call(json!({"type": "inbox.add", "id": "1-reviewAnswer-a",
            "doc": review_answer("approve", None)}))
        .await;
    assert_eq!(first["ok"], true, "{first}");

    let second = engine
        .call(json!({"type": "inbox.add", "id": "2-reviewAnswer-b",
            "doc": review_answer("comment", Some("Looks right."))}))
        .await;
    let resent = engine
        .call(json!({"type": "inbox.add", "id": "1-reviewAnswer-a",
            "doc": review_answer("approve", None)}))
        .await;

    assert_eq!(second["error"]["code"], "invalid", "{second}");
    assert_eq!(
        second["error"]["message"], "this Review card is answered already",
        "{second}"
    );
    assert_eq!(engine.stored_inbox().get("2-reviewAnswer-b"), None);
    assert_eq!(resent["ok"], true, "{resent}");
    // The seeded batch has no reader to hand work to; the stored send is what would go out.
    let send = &stored(engine.dir.path())["hud"]["items"]["acme-api-482"]["requestedReview"]["pendingSend"];
    assert_eq!(
        send["event"], "approve",
        "the first answer's send alone: {send}"
    );
    engine.close().await;
}

/// Review desk Task 17d: QA on a deep review of a head in a fork is refused before it is
/// stored: no QA server, author or run ever touches a fork's code.
#[tokio::test]
async fn run_qa_on_a_fork_head_is_refused() {
    let dir = with_an_open_review_card();
    let mut store = stored(dir.path());
    store["hud"]["items"]["acme-api-482"]["requestedReview"]["headInFork"] = json!(true);
    std::fs::write(dir.path().join("store.json"), store.to_string()).unwrap();
    let mut engine = Engine::start_in(dir).await;

    let reply = engine
        .call(json!({"type": "inbox.add", "id": "1-command-q",
            "doc": {"kind": "command", "type": "deepReviewQa", "item": "acme-api-482",
                "at": "2026-12-07T10:05:00.000Z", "doneAt": null, "note": null}}))
        .await;

    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        reply["error"]["message"], "the head is in a fork: no QA runs on it",
        "{reply}"
    );
    assert_eq!(engine.stored_inbox().get("1-command-q"), None);
    engine.close().await;
}

/// Review desk Task 18c, fix round 1: `take-over-` names a taken-over PR's issue draft card, so a
/// request doc of such an id is refused `invalid` and not stored.
#[tokio::test]
async fn a_request_named_as_a_take_overs_draft_is_refused_invalid() {
    let mut engine = Engine::start_in(with_an_open_reviews_batch()).await;
    let doc = json!({"kind": "request", "type": "text", "repo": "acme/demo",
        "text": "Add a CSV export", "attachments": [], "at": "2026-11-01T12:00:00Z",
        "doneAt": null, "note": null});

    let reply = engine
        .call(json!({"type": "inbox.add", "id": "take-over-acme-api-482", "doc": doc}))
        .await;

    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "invalid", "{reply}");
    assert_eq!(
        engine.stored_inbox().get("take-over-acme-api-482"),
        None,
        "not stored"
    );
    engine.close().await;
}
