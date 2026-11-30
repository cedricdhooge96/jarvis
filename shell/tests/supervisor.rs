//! The restart policy, and the supervisor driving `stub-engine` (built by the `stub`
//! feature) as its engine child.
//!
//! Timing: the policy is tested on constructed `Instant`s, with no waiting. The supervisor
//! tests run real processes in real time, so they pass short `hello_timeout` and shutdown
//! durations; the one restart they wait for is the policy's real 1 s. `tokio::time::pause`
//! is not used: paused time jumps to the next timer whenever the runtime is idle, which it
//! is while it waits on a live child, so timeouts would fire at once.

mod policy {
    use std::time::{Duration, Instant};

    use jarvis_shell::engine::{Decision, RunRecord, StopReason, restart_decision};

    /// A run that started `at` seconds after `t0`, lasted `secs`, and exited with `code`.
    fn run(t0: Instant, at: u64, secs: u64, code: i32) -> RunRecord {
        let started = t0 + Duration::from_secs(at);
        RunRecord {
            started,
            exited: started + Duration::from_secs(secs),
            code: Some(code),
        }
    }

    fn decide(history: &[RunRecord]) -> Decision {
        let last = history.last().map(|record| record.exited);
        restart_decision(history, last.unwrap_or_else(Instant::now))
    }

    #[test]
    fn restarts_after_1_5_15_then_stops() {
        let t0 = Instant::now();
        let mut history = Vec::new();
        let mut decisions = Vec::new();
        for at in [0, 10, 20, 40] {
            history.push(run(t0, at, 2, 1));
            decisions.push(decide(&history));
        }
        assert_eq!(
            decisions,
            [
                Decision::RestartAfter(Duration::from_secs(1)),
                Decision::RestartAfter(Duration::from_secs(5)),
                Decision::RestartAfter(Duration::from_secs(15)),
                Decision::Stop(StopReason::TooManyExits),
            ]
        );
    }

    #[test]
    fn sixty_second_run_resets_count() {
        let t0 = Instant::now();
        let short = [run(t0, 0, 2, 1), run(t0, 10, 2, 1), run(t0, 20, 2, 1)];

        let mut history = short.to_vec();
        history.push(run(t0, 40, 60, 1));
        assert_eq!(
            decide(&history),
            Decision::RestartAfter(Duration::from_secs(1))
        );

        let mut history = short.to_vec();
        history.push(run(t0, 40, 59, 1));
        assert_eq!(decide(&history), Decision::Stop(StopReason::TooManyExits));
    }

    #[test]
    fn exit_3_stops_out_of_date() {
        let history = [run(Instant::now(), 0, 120, 3)];
        assert_eq!(decide(&history), Decision::Stop(StopReason::OutOfDate));
    }

    #[test]
    fn exit_4_stops_unreadable() {
        let history = [run(Instant::now(), 0, 120, 4)];
        assert_eq!(decide(&history), Decision::Stop(StopReason::Unreadable));
    }

    #[test]
    fn delay_counts_from_the_exit() {
        let history = [run(Instant::now(), 0, 2, 1)];
        let now = history[0].exited + Duration::from_millis(400);
        assert_eq!(
            restart_decision(&history, now),
            Decision::RestartAfter(Duration::from_millis(600))
        );
        let late = history[0].exited + Duration::from_secs(3);
        assert_eq!(
            restart_decision(&history, late),
            Decision::RestartAfter(Duration::ZERO)
        );
    }
}

mod supervisor {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use jarvis_engine::protocol::{
        EngineState, ErrorCode, Event, RelayFrame, RelayPayload, Reply, Request,
    };
    use jarvis_shell::engine::{
        EngineControl, FrameSink, LaunchSpec, SendError, SnapshotLine, Supervisor,
    };
    use serde_json::json;
    use tempfile::TempDir;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    /// How long a test waits for one frame before it fails.
    const PATIENCE: Duration = Duration::from_secs(10);

    struct Recorder(mpsc::UnboundedSender<RelayFrame>);

    impl FrameSink for Recorder {
        fn deliver(&self, frame: RelayFrame) {
            let _ = self.0.send(frame);
        }

        #[expect(
            clippy::expect_used,
            reason = "a test fake; allow-expect-in-tests covers only #[test] fns"
        )]
        fn deliver_snapshot(&self, snapshot: SnapshotLine) {
            let frame = snapshot.frame().expect("a snapshot reads as a frame");
            let _ = self.0.send(frame);
        }
    }

    /// The frames the supervisor delivered, in order.
    struct Frames {
        rx: mpsc::UnboundedReceiver<RelayFrame>,
        seen: Vec<RelayFrame>,
    }

    impl Frames {
        /// Waits for the first frame `matches` accepts, recording every frame on the way.
        async fn until(&mut self, what: &str, matches: impl Fn(&RelayFrame) -> bool) -> RelayFrame {
            let wait = async {
                while let Some(frame) = self.rx.recv().await {
                    self.seen.push(frame.clone());
                    if matches(&frame) {
                        return frame;
                    }
                }
                panic!("the sink closed before {what}; saw {:#?}", self.seen);
            };
            match timeout(PATIENCE, wait).await {
                Ok(frame) => frame,
                Err(elapsed) => panic!("no {what}: {elapsed}; saw {:#?}", self.seen),
            }
        }

        /// Records what has been delivered so far without waiting.
        fn drain(&mut self) -> &[RelayFrame] {
            while let Ok(frame) = self.rx.try_recv() {
                self.seen.push(frame);
            }
            &self.seen
        }

        async fn status(&mut self, generation: u32, state: EngineState) -> RelayFrame {
            self.until(&format!("{state:?} of generation {generation}"), |frame| {
                frame.generation == generation && state_of(frame) == Some(state)
            })
            .await
        }
    }

    fn state_of(frame: &RelayFrame) -> Option<EngineState> {
        match &frame.frame {
            RelayPayload::Engine(status) => Some(status.state),
            RelayPayload::Event(_) => None,
        }
    }

    fn start(spec: LaunchSpec) -> (Arc<Supervisor>, Frames) {
        let (tx, rx) = mpsc::unbounded_channel();
        let supervisor = Supervisor::start(spec, Arc::new(Recorder(tx)));
        let frames = Frames {
            rx,
            seen: Vec::new(),
        };
        (supervisor, frames)
    }

    fn stub(args: &[&str]) -> LaunchSpec {
        launch(Path::new(env!("CARGO_BIN_EXE_stub-engine")), args)
    }

    fn launch(program: &Path, args: &[&str]) -> LaunchSpec {
        LaunchSpec {
            program: program.to_path_buf(),
            args: args.iter().map(|&arg| arg.to_owned()).collect(),
            env: Vec::new(),
            cwd: None,
            hello_timeout: PATIENCE,
        }
    }

    fn dev_apply(req: &str) -> Request {
        Request::DevApply {
            req: req.to_owned(),
            patch: json!({}),
        }
    }

    fn marker(dir: &TempDir) -> (PathBuf, String) {
        let path = dir.path().join("eof");
        let text = path.to_string_lossy().into_owned();
        (path, text)
    }

    fn restarting_seen(frames: &[RelayFrame]) -> bool {
        frames
            .iter()
            .any(|frame| state_of(frame) == Some(EngineState::Restarting))
    }

    #[tokio::test]
    async fn pending_requests_fail_with_engine_restarted() {
        let (supervisor, mut frames) = start(stub(&["--exit-on-request", "1"]));
        frames.status(1, EngineState::Ready).await;

        supervisor.send(dev_apply("r-1")).unwrap();
        let failed = frames
            .until("the reply to r-1", |frame| {
                matches!(&frame.frame, RelayPayload::Event(Event::Reply(reply))
                    if reply.req.as_deref() == Some("r-1"))
            })
            .await;
        let RelayPayload::Event(Event::Reply(Reply { ok, error, .. })) = &failed.frame else {
            unreachable!()
        };
        assert_eq!(
            failed.generation, 1,
            "stamped with the generation that failed it"
        );
        assert!(!ok);
        assert_eq!(
            error.as_ref().map(|e| e.code),
            Some(ErrorCode::EngineRestarted)
        );

        frames.status(2, EngineState::Restarting).await;
        assert_eq!(supervisor.send(dev_apply("r-2")), Err(SendError::Restarted));

        frames.status(2, EngineState::Starting).await;
        frames.status(2, EngineState::Ready).await;
        let first_new = frames.seen.iter().position(|f| f.generation == 2).unwrap();
        let reply_at = frames.seen.iter().position(|f| f == &failed).unwrap();
        assert!(
            reply_at < first_new,
            "the failed reply precedes generation 2"
        );
    }

    #[tokio::test]
    async fn frames_from_old_generation_are_dropped() {
        let dir = TempDir::new().unwrap();
        let (eof, eof_arg) = marker(&dir);
        let (supervisor, mut frames) = start(stub(&["--frame-on-eof", "--eof-marker", &eof_arg]));
        frames.status(1, EngineState::Ready).await;

        supervisor.restart();
        frames.status(2, EngineState::Ready).await;

        assert!(
            eof.exists(),
            "the old child saw EOF and wrote its last frame"
        );
        let notified = frames
            .drain()
            .iter()
            .any(|frame| matches!(frame.frame, RelayPayload::Event(Event::Notify { .. })));
        assert!(
            !notified,
            "the old child's frame after the switch was relayed"
        );
    }

    #[tokio::test]
    async fn deliberate_restart_reports_restarting_before_the_new_ready() {
        let (supervisor, mut frames) = start(stub(&[]));
        frames.status(1, EngineState::Ready).await;

        supervisor.restart();
        frames.status(2, EngineState::Ready).await;
        supervisor.restart();
        frames.status(3, EngineState::Ready).await;

        let states: Vec<(u32, EngineState)> = frames
            .seen
            .iter()
            .filter_map(|frame| state_of(frame).map(|state| (frame.generation, state)))
            .collect();
        assert_eq!(
            states,
            [
                (1, EngineState::Starting),
                (1, EngineState::Ready),
                (2, EngineState::Restarting),
                (2, EngineState::Starting),
                (2, EngineState::Ready),
                (3, EngineState::Restarting),
                (3, EngineState::Starting),
                (3, EngineState::Ready),
            ]
        );
    }

    #[tokio::test]
    async fn stdout_frame_after_a_bad_line_is_relayed() {
        for kind in ["overlong", "utf8"] {
            let (supervisor, mut frames) = start(stub(&["--bad-stdout", kind]));
            frames.status(1, EngineState::Ready).await;
            assert!(
                supervisor.snapshot().is_some(),
                "{kind}: the snapshot was relayed"
            );
        }
    }

    #[tokio::test]
    async fn a_stderr_line_that_is_not_utf8_is_kept_lossily_in_the_tail() {
        // The stub writes `\xff\xfe is not UTF-8`, as a localized tool's message may be.
        let (_supervisor, mut frames) = start(stub(&[
            "--bad-stderr",
            "utf8",
            "--stderr",
            "1",
            "--exit",
            "4",
        ]));
        let stopped = frames
            .until("stopped", |f| state_of(f) == Some(EngineState::Stopped))
            .await;
        let RelayPayload::Engine(status) = &stopped.frame else {
            unreachable!()
        };
        assert_eq!(
            status.stderr_tail,
            ["\u{fffd}\u{fffd} is not UTF-8", "stderr line 1"]
        );
    }

    #[tokio::test]
    async fn stderr_line_after_a_bad_line_is_kept() {
        for kind in ["overlong", "utf8"] {
            let (_supervisor, mut frames) = start(stub(&[
                "--bad-stderr",
                kind,
                "--stderr",
                "2",
                "--exit",
                "4",
            ]));
            let stopped = frames
                .until("stopped", |f| state_of(f) == Some(EngineState::Stopped))
                .await;
            let RelayPayload::Engine(status) = &stopped.frame else {
                unreachable!()
            };
            assert_eq!(status.message.as_deref(), Some("stderr line 2"), "{kind}");
            assert!(
                status
                    .stderr_tail
                    .ends_with(&["stderr line 1".to_owned(), "stderr line 2".to_owned()]),
                "{kind}: {:?}",
                status.stderr_tail
            );
        }
    }

    #[tokio::test]
    async fn missing_program_ends_stopped_with_os_error() {
        let dir = TempDir::new().unwrap();
        let (supervisor, mut frames) = start(launch(&dir.path().join("no-engine"), &[]));

        let stopped = frames
            .until("stopped", |f| state_of(f) == Some(EngineState::Stopped))
            .await;
        let RelayPayload::Engine(status) = &stopped.frame else {
            unreachable!()
        };
        let message = status.message.as_deref().unwrap_or_default();
        assert!(message.contains("os error"), "{message}");
        assert!(message.contains("no-engine"), "{message}");
        assert!(
            !restarting_seen(&frames.seen),
            "a missing program is not retried"
        );
        assert_eq!(supervisor.status(), stopped);
        assert_eq!(
            supervisor.send(dev_apply("r-1")),
            Err(SendError::NotRunning)
        );
    }

    #[tokio::test]
    async fn shutdown_closes_stdin_then_kills_after_timeout() {
        // An engine that exits on stdin EOF is waited for, not killed.
        let dir = TempDir::new().unwrap();
        let (eof, eof_arg) = marker(&dir);
        let (supervisor, mut frames) = start(stub(&["--eof-marker", &eof_arg]));
        frames.status(1, EngineState::Ready).await;
        let began = Instant::now();
        timeout(PATIENCE, supervisor.shutdown(Duration::from_secs(5)))
            .await
            .unwrap();
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(
            eof.exists(),
            "stdin was closed and the engine exited by itself"
        );
        assert!(
            !restarting_seen(frames.drain()),
            "a shutdown is not a crash"
        );
        assert_eq!(state_of(&supervisor.status()), Some(EngineState::Stopped));
        assert_eq!(
            supervisor.send(dev_apply("r-1")),
            Err(SendError::NotRunning)
        );

        // An engine that ignores EOF is killed once the timeout passes.
        let (supervisor, mut frames) = start(stub(&["--hang"]));
        frames.status(1, EngineState::Starting).await;
        let began = Instant::now();
        timeout(PATIENCE, supervisor.shutdown(Duration::from_millis(300)))
            .await
            .unwrap();
        assert!(began.elapsed() >= Duration::from_millis(300));
        assert!(
            !restarting_seen(frames.drain()),
            "a killed engine is not restarted"
        );
        assert_eq!(state_of(&supervisor.status()), Some(EngineState::Stopped));
    }

    #[tokio::test]
    async fn stderr_tail_keeps_last_20_lines() {
        let (supervisor, mut frames) = start(stub(&["--stderr", "25", "--exit", "4"]));

        let stopped = frames
            .until("stopped", |f| state_of(f) == Some(EngineState::Stopped))
            .await;
        let RelayPayload::Engine(status) = &stopped.frame else {
            unreachable!()
        };
        let expected: Vec<String> = (6..=25).map(|n| format!("stderr line {n}")).collect();
        assert_eq!(status.stderr_tail, expected);
        assert_eq!(status.message.as_deref(), Some("stderr line 25"));
        assert!(!restarting_seen(&frames.seen), "exit 4 is never restarted");
        assert_eq!(supervisor.status(), stopped);
    }

    #[tokio::test]
    async fn restart_starts_a_new_generation_of_the_same_spec() {
        let (supervisor, mut frames) = start(stub(&["--name", "a", "--garbage"]));
        frames.status(1, EngineState::Ready).await;

        supervisor.restart();

        frames.status(2, EngineState::Starting).await;
        frames.status(2, EngineState::Ready).await;
        let snapshot = supervisor.snapshot().unwrap();
        assert_eq!(snapshot.generation, 2);
        let RelayPayload::Event(Event::Snapshot(body)) = &snapshot.frame else {
            panic!("not a snapshot: {snapshot:?}")
        };
        assert_eq!(body.engine_version, "a");
        assert!(frames.seen.contains(&snapshot), "the snapshot was relayed");
        supervisor.send(dev_apply("r-1")).unwrap();
    }

    #[tokio::test]
    async fn hello_timeout_ends_stopped() {
        let mut spec = stub(&["--hang"]);
        spec.hello_timeout = Duration::from_millis(300);
        let (supervisor, mut frames) = start(spec);

        frames.status(1, EngineState::Starting).await;
        let stopped = frames
            .until("stopped", |f| state_of(f) == Some(EngineState::Stopped))
            .await;
        let RelayPayload::Engine(status) = &stopped.frame else {
            unreachable!()
        };
        let message = status.message.as_deref().unwrap_or_default();
        assert!(message.contains("hello"), "{message}");
        assert!(
            !restarting_seen(&frames.seen),
            "a hello timeout is not retried"
        );
        assert_eq!(
            supervisor.send(dev_apply("r-1")),
            Err(SendError::NotRunning)
        );
    }

    #[tokio::test]
    async fn restart_after_stopped_starts_the_next_child() {
        // Exit 4 stops the engine for good, and only on a request, so the restarted child of
        // the same spec stays up.
        let (supervisor, mut frames) = start(stub(&["--exit-on-request", "4"]));
        frames.status(1, EngineState::Ready).await;
        supervisor.send(dev_apply("r-1")).unwrap();
        let stopped = frames
            .until("stopped", |f| state_of(f) == Some(EngineState::Stopped))
            .await;

        // The exited child's generation retired with it; the status that followed already
        // carries the next number, and the next child takes it.
        assert_eq!(stopped.generation, 2);
        supervisor.restart();
        frames.status(2, EngineState::Ready).await;
    }
}
