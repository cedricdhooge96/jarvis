//! "Play a sequence" (debug builds only): about 22 s of `dev.apply` patches (nine steps), one every 2.5 s,
//! so the motion a seeded store never shows can be watched on a debug build: a Worker that
//! starts and lands, an Item from working to in review, a QA plan, a Question, a MERGE? ask and its merge.
//!
//! The steps are data, `fixtures/sequences/motion.json`, played by [`start`] and
//! [`Playing::finish`]. `dev.apply` commits to the real `store.json`, and the debug and release
//! builds share one data folder, so a store that holds a real Run (one with an id, live or
//! stopped) refuses the sequence (a line in the log, nothing applied), before the seed and
//! before each step (Ruling I-14); else the seed first writes the starting fixture in place of
//! the whole HUD state. It plays on an empty store, a seeded fixture state and its own end. The tray item and the
//! debug-only `dev_play_sequence` command (the e2e seam: `WebDriver` cannot click a tray) both
//! go through [`begin`]. A release engine runs without `--dev` and would refuse every patch.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use jarvis_engine::domain::{HudState, merge};
use jarvis_engine::protocol::{Request, SHELL_REQ_PREFIX};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Manager};

use super::simulate::last_state;
use crate::engine::{ChannelSink, EngineControl, SendError, Supervisor};

/// The sequence, read at compile time, so the binary needs no repository at run time.
const SEQUENCE: &str = include_str!("../../../fixtures/sequences/motion.json");

/// The state the seed starts from: the `starting` fixture, which the engine and UI tests use.
const SEED_STATE: &str = include_str!("../../../fixtures/starting.json");

/// The wait before each step: the tray's, so a step lasts long enough to be watched.
pub const STEP: Duration = Duration::from_millis(2500);

/// The variable a debug shell reads for a shorter step (milliseconds), so an e2e spec plays the
/// sequence in a few seconds. Only the command reads it; the tray keeps [`STEP`].
pub const STEP_ENV: &str = "JARVIS_SEQUENCE_STEP_MS";

/// The one player of the shell: one sequence plays at a time.
pub static PLAYER: Player = Player::new();

/// Numbers each play, so no two plays send the same `req`.
static PLAYS: AtomicU64 = AtomicU64::new(1);

/// Why the sequence did not play, or stopped.
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    /// The sequence or the starting fixture is not readable.
    #[error("the sequence is not readable: {0}")]
    Fixture(#[from] serde_json::Error),
    /// A sequence is playing already.
    #[error("a sequence is playing")]
    Playing,
    /// The engine has sent no snapshot yet, so the state to replace is unknown.
    #[error("the engine has sent no snapshot yet")]
    NoSnapshot,
    /// The store holds a Run the engine started (it has an id), live or stopped: the seed would
    /// delete its Items, ratings and stored Worker ids from the real store on disk, and a
    /// stopped Run's Workers still run (Ruling I-14).
    #[error(
        "this data folder holds a real Run; play the sequence on an empty or seeded data folder"
    )]
    RealRun,
    /// The engine cannot take the request.
    #[error("{0}")]
    Send(#[from] SendError),
    /// The engine restarted before it answered.
    #[error("the engine restarted before it answered")]
    Restarted,
    /// The engine refused the patch.
    #[error("the engine refused the patch: {0}")]
    Refused(String),
}

/// One step: what it shows, and its `dev.apply` patch.
#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    /// What the step shows, for the log.
    pub says: String,
    /// The patch, merged into the HUD state as `dev.apply` merges it.
    pub patch: Value,
}

/// The sequence: the seed's patch over the starting fixture, then the steps.
#[derive(Debug, Clone, Deserialize)]
pub struct Sequence {
    seed: Value,
    steps: Vec<Step>,
}

impl Sequence {
    /// The sequence of `fixtures/sequences/motion.json`.
    ///
    /// # Errors
    ///
    /// [`PlayError::Fixture`] when it is not a sequence.
    pub fn motion() -> Result<Self, PlayError> {
        Ok(serde_json::from_str(SEQUENCE)?)
    }

    /// The steps, in order.
    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The HUD state the seed writes: the starting fixture's with the sequence's `seed` merged.
    ///
    /// # Errors
    ///
    /// [`PlayError::Fixture`] when the starting fixture is not readable.
    pub fn seeded(&self) -> Result<Value, PlayError> {
        let mut hud = serde_json::from_str::<Value>(SEED_STATE)?["hud"].take();
        merge(&mut hud, &self.seed);
        Ok(hud)
    }

    /// The `dev.apply` patch that turns `current` into [`Self::seeded`] exactly.
    ///
    /// # Errors
    ///
    /// [`PlayError::Fixture`] when the starting fixture is not readable.
    pub fn seed_patch(&self, current: &HudState) -> Result<Value, PlayError> {
        Ok(replace_patch(
            &serde_json::to_value(current)?,
            &self.seeded()?,
        ))
    }
}

/// Whether `state` holds a real batch: one the engine made (`workspace.batchIds` counts each,
/// the batch a store of schema 7 held too), which no fixture has, whatever its state (Ruling
/// I-14).
#[must_use]
pub fn holds_a_real_run(state: &HudState) -> bool {
    state.workspace.batch_ids > 0
}

/// The patch that, merged into `current` as `dev.apply` merges, gives `wanted` exactly: an
/// object's key that `wanted` lacks is deleted (`__delete__`), a key both hold is replaced in
/// the same way, and anything else is `wanted`'s value.
#[must_use]
pub fn replace_patch(current: &Value, wanted: &Value) -> Value {
    let (Value::Object(current), Value::Object(wanted)) = (current, wanted) else {
        return wanted.clone();
    };
    let mut patch = Map::new();
    for key in current.keys().filter(|key| !wanted.contains_key(*key)) {
        patch.insert(key.clone(), json!({ "__delete__": true }));
    }
    for (key, value) in wanted {
        let part = current
            .get(key)
            .map_or_else(|| value.clone(), |was| replace_patch(was, value));
        patch.insert(key.clone(), part);
    }
    Value::Object(patch)
}

/// The step `ms` names (milliseconds), else [`STEP`].
#[must_use]
pub fn step_of(ms: Option<&str>) -> Duration {
    ms.and_then(|ms| ms.trim().parse().ok())
        .map_or(STEP, Duration::from_millis)
}

/// Holds the one sequence that plays.
#[derive(Debug)]
pub struct Player {
    playing: AtomicBool,
}

impl Player {
    /// A player with nothing playing.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            playing: AtomicBool::new(false),
        }
    }

    fn take(&'static self) -> Result<Turn, PlayError> {
        self.playing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Turn(self))
            .map_err(|_| PlayError::Playing)
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

/// The player's turn: the next sequence may play once it is dropped.
#[derive(Debug)]
struct Turn(&'static Player);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.playing.store(false, Ordering::Release);
    }
}

/// A sequence whose seed landed, with its steps still to play.
pub struct Playing {
    engine: Arc<dyn EngineControl>,
    sink: Arc<ChannelSink>,
    sequence: Sequence,
    step: Duration,
    play: u64,
    _turn: Turn,
}

/// Takes `player`'s turn and writes the seed: refused while a sequence plays, before the
/// engine's first snapshot and while the store holds a real Run.
///
/// # Errors
///
/// [`PlayError`] when it is refused, or the engine does not apply the seed.
pub async fn start(
    engine: Arc<dyn EngineControl>,
    sink: Arc<ChannelSink>,
    player: &'static Player,
    step: Duration,
) -> Result<Playing, PlayError> {
    let sequence = Sequence::motion()?;
    let turn = player.take()?;
    let patch = sequence.seed_patch(&no_real_run(&sink)?)?;
    let play = PLAYS.fetch_add(1, Ordering::Relaxed);
    apply(
        &*engine,
        &sink,
        format!("{SHELL_REQ_PREFIX}sequence-{play}-seed"),
        patch,
    )
    .await?;
    log::info!("the sequence is seeded");
    Ok(Playing {
        engine,
        sink,
        sequence,
        step,
        play,
        _turn: turn,
    })
}

impl Playing {
    /// Plays each step after its wait, each refused once the store holds a real Run.
    ///
    /// # Errors
    ///
    /// [`PlayError`] at the first step that is refused or not applied; the later ones are not
    /// sent.
    pub async fn finish(self) -> Result<(), PlayError> {
        for (index, step) in self.sequence.steps().iter().enumerate() {
            tokio::time::sleep(self.step).await;
            no_real_run(&self.sink)?;
            let req = format!("{SHELL_REQ_PREFIX}sequence-{}-{index}", self.play);
            apply(&*self.engine, &self.sink, req, step.patch.clone()).await?;
            log::info!("sequence step {}: {}", index + 1, step.says);
        }
        Ok(())
    }
}

/// Starts the sequence and plays its steps in the background; returns once the seed landed.
///
/// # Errors
///
/// [`PlayError`] when [`start`] refuses it.
pub async fn begin(
    engine: Arc<dyn EngineControl>,
    sink: Arc<ChannelSink>,
    step: Duration,
) -> Result<(), PlayError> {
    let playing = start(engine, sink, &PLAYER, step).await?;
    tauri::async_runtime::spawn(async move {
        match playing.finish().await {
            Ok(()) => log::info!("the sequence played"),
            Err(error) => log::warn!("the sequence stopped: {error}"),
        }
    });
    Ok(())
}

/// The tray's "Play a sequence", at [`STEP`]; a refusal is logged, not shown.
pub fn play_from_tray(app: &AppHandle) {
    let (Some(engine), Some(sink)) = (
        app.try_state::<Arc<Supervisor>>(),
        app.try_state::<Arc<ChannelSink>>(),
    ) else {
        log::warn!("cannot play the sequence: no engine");
        return;
    };
    let engine = Arc::clone(&*engine) as Arc<dyn EngineControl>;
    let sink = Arc::clone(&*sink);
    tauri::async_runtime::spawn(async move {
        if let Err(error) = begin(engine, sink, STEP).await {
            log::warn!("cannot play the sequence: {error}");
        }
    });
}

/// The last snapshot's state, unless it holds a real Run.
fn no_real_run(sink: &ChannelSink) -> Result<HudState, PlayError> {
    let state = last_state(sink.last_snapshot()).ok_or(PlayError::NoSnapshot)?;
    if holds_a_real_run(&state) {
        return Err(PlayError::RealRun);
    }
    Ok(state)
}

/// Sends one `dev.apply` and waits for its reply.
async fn apply(
    engine: &dyn EngineControl,
    sink: &ChannelSink,
    req: String,
    patch: Value,
) -> Result<(), PlayError> {
    let reply = sink.await_reply(req.clone());
    if let Err(error) = engine.send(Request::DevApply {
        req: req.clone(),
        patch,
    }) {
        sink.forget(&req);
        return Err(error.into());
    }
    // The supervisor answers every forwarded request, with `engine_restarted` at worst.
    let reply = reply.await.map_err(|_| PlayError::Restarted)?;
    if reply.ok {
        Ok(())
    } else {
        Err(PlayError::Refused(reply.error.map_or_else(
            || "no reason".to_owned(),
            |error| error.message,
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use jarvis_engine::domain::{GithubState, HudState, merge};
    use jarvis_engine::protocol::{
        ErrorCode, Event, GatewayView, ProtocolError, RelayFrame, RelayPayload, Reply, Request,
        SnapshotFrame,
    };
    use serde_json::{Value, json};

    use super::{
        PlayError, Player, Sequence, Step, holds_a_real_run, replace_patch, start, step_of,
    };
    use crate::engine::{ChannelSink, EngineControl, FrameSink, SendError};

    fn hud(value: Value) -> HudState {
        serde_json::from_value(value).unwrap()
    }

    fn empty() -> Value {
        json!({"workspace": {"batches": {}, "looseBeganAt": null, "paused": null}, "items": {}, "questions": {}})
    }

    /// A seeded fixture state (no `run.id`) that moved on: a stopped Run, an Item and a
    /// Question the fixture does not hold, and a fixture Item with keys it lacks.
    fn moved_fixture_state() -> Value {
        let mut state = Sequence::motion().unwrap().seeded().unwrap();
        state["workspace"]["batches"]["run"]["state"] = json!("closed");
        state["items"]["acme-demo-102"]["worker"] =
            json!({"state": "done", "port": 3102, "host": "This machine"});
        state["items"]["acme-demo-102"]["history"]["1793350000000"] = json!("merged");
        state["items"]["acme-demo-199"] = state["items"]["acme-demo-111"].clone();
        state["items"]["acme-demo-199"]["n"] = json!(199);
        state["questions"]["acme-demo-199-1"] = state["questions"]["acme-demo-101-3"].clone();
        state["questions"]["acme-demo-199-1"]["item"] = json!("acme-demo-199");
        state
    }

    /// A Run the engine started and the user stopped: an id and engine-only keys.
    fn stopped_real_run() -> Value {
        let mut state = moved_fixture_state();
        state["workspace"]["batchIds"] = json!(1);
        state
    }

    /// `patch` merged into `state` as `Store::apply_patch` merges it, and read as a state: a
    /// key the types do not know (a typo) fails, as the round trip drops it.
    fn applied(state: &Value, patch: &Value) -> Value {
        let mut merged = state.clone();
        merge(&mut merged, patch);
        let typed = serde_json::to_value(hud(merged.clone())).unwrap();
        assert_eq!(typed, merged, "the patch holds a key no type reads");
        merged
    }

    /// The states after the seed and after each step, from `current`.
    fn walk(current: &Value) -> Vec<Value> {
        let sequence = Sequence::motion().unwrap();
        let mut state = applied(
            current,
            &sequence.seed_patch(&hud(current.clone())).unwrap(),
        );
        let mut states = vec![state.clone()];
        for Step { patch, .. } in sequence.steps() {
            state = applied(&state, patch);
            states.push(state.clone());
        }
        states
    }

    #[test]
    fn a_real_run_has_an_id_live_or_stopped() {
        let seeded = Sequence::motion().unwrap().seeded().unwrap();
        assert!(
            !holds_a_real_run(&hud(seeded.clone())),
            "the fixture's Run has no id"
        );
        assert!(!holds_a_real_run(&hud(empty())));
        assert!(!holds_a_real_run(&hud(moved_fixture_state())));
        let mut working = seeded;
        working["workspace"]["batchIds"] = json!(1);
        assert!(holds_a_real_run(&hud(working.clone())));
        working["workspace"]["batches"]["run"]["state"] = json!("closed");
        assert!(holds_a_real_run(&hud(working)));
    }

    #[test]
    fn the_seed_writes_the_starting_state_whatever_was_there() {
        let seeded = Sequence::motion().unwrap().seeded().unwrap();
        let end = walk(&empty()).pop().unwrap();
        for current in [empty(), end, moved_fixture_state()] {
            assert_eq!(walk(&current)[0], seeded);
        }
        assert!(
            seeded["workspace"].get("batchIds").is_none(),
            "no Run the engine resumes"
        );
    }

    #[test]
    fn replace_patch_deletes_what_the_wanted_value_lacks() {
        let current = json!({"a": {"x": 1, "y": 2}, "b": 3, "c": [1]});
        let wanted = json!({"a": {"x": 5}, "c": [2], "d": {"z": null}});
        let mut merged = current.clone();
        merge(&mut merged, &replace_patch(&current, &wanted));
        assert_eq!(merged, wanted);
    }

    /// What the HUD reads of `id` in `state`: its Class, its Worker's state and whether its start
    /// landed (a job id: until then the engine's `startInFlight` holds and the cell says
    /// STARTING, P3 Task 7a), and the kinds of its open Questions.
    fn cell(state: &Value, id: &str) -> (String, Option<String>, bool, Vec<String>) {
        let item = &state["items"][id];
        let kinds = state["questions"]
            .as_object()
            .unwrap()
            .values()
            .filter(|question| question["item"] == id)
            .map(|question| question["kind"].as_str().unwrap().to_owned())
            .collect();
        (
            item["class"].as_str().unwrap().to_owned(),
            item["worker"]["state"].as_str().map(str::to_owned),
            item["worker"]["id"].is_string(),
            kinds,
        )
    }

    #[test]
    fn every_step_applies_and_tells_the_story_of_acme_demo_102() {
        let states = walk(&empty());
        let story: Vec<_> = states
            .iter()
            .map(|state| cell(state, "acme-demo-102"))
            .collect();
        let none = Vec::<String>::new;
        let qa = || vec!["qa".to_owned()];
        let merge = || vec!["choice".to_owned()];
        let worker = |state: &str| Some(state.to_owned());
        assert_eq!(
            story,
            [
                ("todo".to_owned(), None, false, none()),
                ("todo".to_owned(), worker("working"), false, none()),
                ("todo".to_owned(), worker("working"), true, none()),
                ("todo".to_owned(), worker("working"), true, none()),
                ("in-review".to_owned(), worker("done"), true, none()),
                ("in-review".to_owned(), worker("blocked"), true, qa()),
                ("in-review".to_owned(), worker("done"), true, none()),
                ("in-review".to_owned(), worker("done"), true, merge()),
                ("done".to_owned(), None, false, none()),
                ("done".to_owned(), None, false, none()),
            ]
        );
        let asked: Vec<_> = states
            .iter()
            .map(|state| cell(state, "acme-demo-107").3)
            .collect();
        assert_eq!(asked[2], none());
        assert_eq!(asked[3], vec!["text".to_owned()], "a Question arrives");
        assert_eq!(asked[9], none());
        let merged = &states[8]["items"]["acme-demo-102"]["history"];
        assert!(
            merged
                .as_object()
                .unwrap()
                .values()
                .any(|line| line == "merged")
        );
        assert!(
            states
                .iter()
                .all(|state| !holds_a_real_run(&hud(state.clone())))
        );
    }

    #[test]
    fn a_step_is_2_5_s_unless_the_variable_names_another() {
        assert_eq!(step_of(None), Duration::from_millis(2500));
        assert_eq!(step_of(Some("300")), Duration::from_millis(300));
        assert_eq!(step_of(Some("soon")), Duration::from_millis(2500));
    }

    /// An engine that merges each `dev.apply` into its state, publishes the snapshot, then
    /// replies, as the engine does; it refuses the `refuse`-th patch (0 is the seed).
    struct FakeEngine {
        sink: Arc<ChannelSink>,
        state: Mutex<Value>,
        sent: Mutex<Vec<String>>,
        refuse: Option<usize>,
    }

    impl FakeEngine {
        fn new(state: Value, refuse: Option<usize>) -> Arc<Self> {
            let engine = Arc::new(Self {
                sink: Arc::new(ChannelSink::default()),
                state: Mutex::new(state.clone()),
                sent: Mutex::default(),
                refuse,
            });
            engine.publish(state);
            engine
        }

        fn publish(&self, state: Value) {
            self.sink.deliver(RelayFrame {
                generation: 1,
                frame: RelayPayload::Event(Event::Snapshot(Box::new(SnapshotFrame {
                    rev: 1,
                    engine_version: jarvis_engine::protocol::ENGINE_VERSION.to_owned(),
                    state: hud(state),
                    inbox: Vec::new(),
                    hosts: Vec::new(),
                    first_launch: jarvis_engine::protocol::FirstLaunchView::default(),
                    host_candidates: Vec::new(),
                    ssh_aliases: Vec::new(),
                    github: GithubState::Ok,
                    gateway: GatewayView::default(),
                    classes: jarvis_engine::protocol::ClassLabels::default(),
                    flows: std::collections::BTreeMap::new(),
                    my_defaults: jarvis_engine::domain::flow::my_defaults_view(
                        &std::collections::BTreeMap::new(),
                    ),
                    repos: Vec::new(),
                    strips: std::collections::BTreeMap::new(),
                    item_views: std::collections::BTreeMap::new(),
                    batch_views: std::collections::BTreeMap::new(),
                    reports: std::collections::BTreeMap::new(),
                    holds: Vec::new(),
                    call_holds: Vec::new(),
                    resources: Vec::new(),
                }))),
            });
        }

        fn reply(&self, req: String, ok: bool) {
            let error = (!ok).then(|| ProtocolError {
                code: ErrorCode::Protocol,
                message: "dev.apply needs --dev".to_owned(),
            });
            self.sink.deliver(RelayFrame {
                generation: 1,
                frame: RelayPayload::Event(Event::Reply(Reply {
                    req: Some(req),
                    ok,
                    rev: 1,
                    result: None,
                    error,
                })),
            });
        }
    }

    impl EngineControl for FakeEngine {
        fn send(&self, request: Request) -> Result<(), SendError> {
            let Request::DevApply { req, patch } = request else {
                panic!("the sequence sends dev.apply only");
            };
            let index = {
                let mut sent = self.sent.lock().unwrap();
                sent.push(req.clone());
                sent.len() - 1
            };
            if self.refuse == Some(index) {
                self.reply(req, false);
                return Ok(());
            }
            let state = {
                let mut state = self.state.lock().unwrap();
                merge(&mut state, &patch);
                state.clone()
            };
            self.publish(state);
            self.reply(req, true);
            Ok(())
        }

        fn restart(&self) {}

        fn shutdown(&self, _timeout: Duration) -> futures_util::future::BoxFuture<'_, ()> {
            Box::pin(async {})
        }
    }

    fn player() -> &'static Player {
        Box::leak(Box::new(Player::new()))
    }

    #[tokio::test]
    async fn the_player_seeds_then_plays_every_step() {
        let engine = FakeEngine::new(moved_fixture_state(), None);
        let playing = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player(),
            Duration::ZERO,
        )
        .await
        .unwrap();
        playing.finish().await.unwrap();
        assert_eq!(*engine.state.lock().unwrap(), walk(&empty()).pop().unwrap());
        assert_eq!(engine.sent.lock().unwrap().len(), 10);
    }

    #[tokio::test]
    async fn a_live_run_is_refused_and_nothing_is_sent() {
        let mut live = Sequence::motion().unwrap().seeded().unwrap();
        live["workspace"]["batchIds"] = json!(1);
        let engine = FakeEngine::new(live, None);
        let refused = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player(),
            Duration::ZERO,
        )
        .await;
        assert!(matches!(refused, Err(PlayError::RealRun)));
        assert!(engine.sent.lock().unwrap().is_empty());
    }

    /// Ruling I-14: the seed would write the fixture over a real store on disk, deleting a
    /// stopped Run's Items, ratings and stored Worker ids (a Stop leaves its Workers running).
    #[tokio::test]
    async fn a_stopped_real_run_is_refused_and_nothing_is_sent() {
        let engine = FakeEngine::new(stopped_real_run(), None);
        let refused = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player(),
            Duration::ZERO,
        )
        .await;
        assert!(matches!(refused, Err(PlayError::RealRun)));
        assert!(engine.sent.lock().unwrap().is_empty());
        assert_eq!(*engine.state.lock().unwrap(), stopped_real_run());
    }

    #[tokio::test]
    async fn a_run_that_goes_live_stops_the_steps() {
        let engine = FakeEngine::new(empty(), None);
        let playing = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player(),
            Duration::ZERO,
        )
        .await
        .unwrap();
        let mut live = engine.state.lock().unwrap().clone();
        live["workspace"]["batchIds"] = json!(1);
        engine.publish(live);
        assert!(matches!(playing.finish().await, Err(PlayError::RealRun)));
        assert_eq!(engine.sent.lock().unwrap().len(), 1, "the seed only");
    }

    #[tokio::test]
    async fn a_refused_patch_stops_the_sequence() {
        let engine = FakeEngine::new(empty(), Some(3));
        let playing = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player(),
            Duration::ZERO,
        )
        .await
        .unwrap();
        let stopped = playing.finish().await;
        assert!(
            matches!(stopped, Err(PlayError::Refused(reason)) if reason == "dev.apply needs --dev")
        );
        assert_eq!(engine.sent.lock().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn one_sequence_plays_at_a_time() {
        let player = player();
        let engine = FakeEngine::new(empty(), None);
        let playing = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player,
            Duration::ZERO,
        )
        .await
        .unwrap();
        let second = start(
            engine.clone(),
            Arc::clone(&engine.sink),
            player,
            Duration::ZERO,
        )
        .await;
        assert!(matches!(second, Err(PlayError::Playing)));
        playing.finish().await.unwrap();
        assert!(
            start(
                engine.clone(),
                Arc::clone(&engine.sink),
                player,
                Duration::ZERO
            )
            .await
            .is_ok(),
            "the next may play once one ended"
        );
    }
}
