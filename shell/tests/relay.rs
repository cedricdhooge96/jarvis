//! The relay to the UI (`ChannelSink`) and the commands' logic, driven without a running
//! Tauri app: a `Channel` made with `Channel::new` records what the UI would receive, and a
//! fake `EngineControl` records what would reach the engine.

use std::sync::{Arc, Mutex, PoisonError};

use jarvis_engine::protocol::{RelayFrame, RelayPayload};
use tauri::ipc::{Channel, InvokeResponseBody};

/// The texts one channel received, in order, as the UI would read them.
#[derive(Clone, Default)]
struct Received(Arc<Mutex<Vec<String>>>);

impl Received {
    fn channel(&self) -> Channel {
        let texts = Arc::clone(&self.0);
        Channel::new(move |body: InvokeResponseBody| {
            let InvokeResponseBody::Json(text) = body else {
                panic!("the relay sends JSON text only");
            };
            texts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(text);
            Ok(())
        })
    }

    fn texts(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The frames, each text parsed as the UI parses it.
    #[expect(
        clippy::expect_used,
        reason = "a test helper; allow-expect-in-tests covers only #[test] fns"
    )]
    fn frames(&self) -> Vec<RelayFrame> {
        self.texts()
            .iter()
            .map(|text| serde_json::from_str(text).expect("each text is a RelayFrame"))
            .collect()
    }
}

fn is_snapshot(frame: &RelayFrame) -> bool {
    matches!(
        frame.frame,
        RelayPayload::Event(jarvis_engine::protocol::Event::Snapshot(_))
    )
}

mod relay {
    use std::path::Path;
    use std::sync::{Arc, Mutex, OnceLock, PoisonError};
    use std::time::Duration;

    use jarvis_engine::domain::{GithubState, HudState, QuestionId};
    use jarvis_engine::protocol::{
        EngineState, EngineStatus, Event, GatewayView, RelayFrame, RelayPayload, Reply, Request,
        SnapshotFrame,
    };
    use jarvis_shell::engine::{
        ChannelSink, EngineControl, FrameSink, LaunchSpec, SnapshotLine, Supervisor,
    };
    use jarvis_shell::notify::Notice;
    use serde_json::json;
    use tokio::time::{Instant, sleep};

    use super::{Received, is_snapshot};

    /// How long a test waits for the frames it expects.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn status(generation: u32, state: EngineState) -> RelayFrame {
        RelayFrame {
            generation,
            frame: RelayPayload::Engine(EngineStatus {
                state,
                message: None,
                stderr_tail: Vec::new(),
            }),
        }
    }

    fn snapshot(generation: u32, rev: u64) -> RelayFrame {
        RelayFrame {
            generation,
            frame: RelayPayload::Event(Event::Snapshot(Box::new(SnapshotFrame {
                rev,
                engine_version: jarvis_engine::protocol::ENGINE_VERSION.to_owned(),
                state: HudState::default(),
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
        }
    }

    fn stub(args: &[&str]) -> LaunchSpec {
        LaunchSpec {
            program: Path::new(env!("CARGO_BIN_EXE_stub-engine")).to_path_buf(),
            args: args.iter().map(|&arg| arg.to_owned()).collect(),
            env: Vec::new(),
            cwd: None,
            hello_timeout: PATIENCE,
        }
    }

    fn state_of(frame: &RelayFrame) -> Option<EngineState> {
        match &frame.frame {
            RelayPayload::Engine(status) => Some(status.state),
            RelayPayload::Event(_) => None,
        }
    }

    fn reply_to<'a>(frame: &'a RelayFrame, req: &str) -> Option<&'a Reply> {
        match &frame.frame {
            RelayPayload::Event(Event::Reply(reply)) if reply.req.as_deref() == Some(req) => {
                Some(reply)
            }
            _ => None,
        }
    }

    /// Waits until `received` holds a frame `matches` accepts.
    async fn until(received: &Received, what: &str, matches: impl Fn(&RelayFrame) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !received.frames().iter().any(&matches) {
            assert!(
                Instant::now() < deadline,
                "no {what}; saw {:#?}",
                received.frames()
            );
            sleep(Duration::from_millis(10)).await;
        }
    }

    fn ready(frame: &RelayFrame) -> bool {
        state_of(frame) == Some(EngineState::Ready)
    }

    #[tokio::test]
    async fn second_subscribe_replaces_first_and_gets_status_and_snapshot() {
        let sink = Arc::new(ChannelSink::default());
        let first = Received::default();
        sink.replace(first.channel());
        let supervisor = Supervisor::start(stub(&[]), sink.clone());
        until(&first, "ready", ready).await;

        // A webview reload: the new page subscribes again.
        let second = Received::default();
        sink.replace(second.channel());
        let replayed = second.frames();
        assert_eq!(replayed.len(), 2, "status, then snapshot: {replayed:#?}");
        assert_eq!(replayed[0], status(1, EngineState::Ready));
        assert!(is_snapshot(&replayed[1]), "{:#?}", replayed[1]);
        assert_eq!(replayed[1].generation, 1);

        let before = first.frames().len();
        supervisor
            .send(Request::DevApply {
                req: "r-1".to_owned(),
                patch: json!({}),
            })
            .unwrap();
        until(&second, "the reply to r-1", |frame| {
            reply_to(frame, "r-1").is_some()
        })
        .await;
        assert_eq!(
            first.frames().len(),
            before,
            "the first channel was replaced"
        );
    }

    #[test]
    fn replay_during_restart_sends_status_without_the_old_snapshot() {
        let sink = ChannelSink::default();
        sink.deliver(status(1, EngineState::Ready));
        sink.deliver(snapshot(1, 7));
        sink.deliver(status(2, EngineState::Restarting));

        let received = Received::default();
        sink.replace(received.channel());
        assert_eq!(received.frames(), [status(2, EngineState::Restarting)]);
    }

    /// A subscribe after the snapshot gets the very text the engine wrote, in its envelope: the
    /// shell never parsed it (its `state` here is no `HudState`), so nothing changed it.
    #[test]
    fn a_late_subscriber_gets_the_last_snapshot_unchanged() {
        let sink = ChannelSink::default();
        let line = r#"{"type":"snapshot","rev":3,"state":"NOT A STATE","note":"é \u00e9 \" kept"}"#;
        let kept = SnapshotLine::of_engine_line(1, line).unwrap();
        let first = Received::default();
        sink.replace(first.channel());
        sink.deliver(status(1, EngineState::Ready));
        sink.deliver_snapshot(kept.clone());

        let late = Received::default();
        sink.replace(late.channel());
        let texts = late.texts();
        assert_eq!(texts.len(), 2, "status, then snapshot: {texts:#?}");
        assert_eq!(texts[1], kept.text());
        assert_eq!(
            texts[1],
            r#"{"generation":1,"frame":{"kind":"event","type":"snapshot","rev":3,"state":"NOT A STATE","note":"é \u00e9 \" kept"}}"#
        );
        assert_eq!(first.texts()[1], texts[1], "the live send is the same text");
        assert_eq!(sink.last_snapshot(), Some(kept));
    }

    #[test]
    fn replay_before_any_frame_sends_nothing() {
        let sink = ChannelSink::default();
        let received = Received::default();
        sink.replace(received.channel());
        assert_eq!(received.frames(), []);
    }

    #[expect(
        clippy::unwrap_used,
        reason = "a test helper with a literal id; allow-unwrap-in-tests covers only #[test] fns"
    )]
    fn notify(generation: u32, title: &str) -> RelayFrame {
        RelayFrame {
            generation,
            frame: RelayPayload::Event(Event::Notify {
                question: QuestionId::new("acme-demo-101-1").unwrap(),
                title: title.to_owned(),
            }),
        }
    }

    #[test]
    fn a_notify_frame_hands_its_question_and_title_to_the_notifier_and_still_reaches_the_ui() {
        let (notices, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let sink = ChannelSink::with_notifier(notices);
        let received = Received::default();
        sink.replace(received.channel());

        sink.deliver(status(1, EngineState::Ready));
        sink.deliver(snapshot(1, 1));
        assert!(asked.try_recv().is_err(), "only a notify frame notifies");

        sink.deliver(notify(1, "Which one?"));
        assert_eq!(
            asked.try_recv(),
            Ok(Notice {
                question: QuestionId::new("acme-demo-101-1").unwrap(),
                title: "Which one?".to_owned(),
            }),
            "the Question's id rides with its title, so a click can open it"
        );
        assert!(asked.try_recv().is_err(), "one notice per notify frame");
        assert!(received.frames().contains(&notify(1, "Which one?")));
    }

    #[test]
    fn a_notify_frame_without_a_notifier_only_reaches_the_ui() {
        let sink = ChannelSink::default();
        let received = Received::default();
        sink.replace(received.channel());
        sink.deliver(notify(1, "Which one?"));
        assert_eq!(received.frames(), [notify(1, "Which one?")]);
    }

    #[tokio::test]
    async fn keeps_snapshot_before_reply_order() {
        let sink = Arc::new(ChannelSink::default());
        let received = Received::default();
        sink.replace(received.channel());
        let supervisor = Supervisor::start(stub(&["--commit"]), sink.clone());
        until(&received, "ready", ready).await;

        for req in ["r-1", "r-2", "r-3"] {
            supervisor
                .send(Request::DevApply {
                    req: req.to_owned(),
                    patch: json!({}),
                })
                .unwrap();
        }
        until(&received, "the reply to r-3", |frame| {
            reply_to(frame, "r-3").is_some()
        })
        .await;

        let frames = received.frames();
        for req in ["r-1", "r-2", "r-3"] {
            let at = frames
                .iter()
                .position(|f| reply_to(f, req).is_some())
                .unwrap();
            let rev = reply_to(&frames[at], req).unwrap().rev;
            let snapshot_at = frames
                .iter()
                .position(|frame| match &frame.frame {
                    RelayPayload::Event(Event::Snapshot(snapshot)) => snapshot.rev == rev,
                    _ => false,
                })
                .unwrap_or_else(|| panic!("no snapshot at rev {rev}: {frames:#?}"));
            assert!(
                snapshot_at < at,
                "{req}: its commit's snapshot comes first: {frames:#?}"
            );
        }
    }

    /// Every log record the test binary makes, to read what the supervisor logged.
    struct LogRecorder(Mutex<Vec<(log::Level, String)>>);

    impl log::Log for LogRecorder {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((record.level(), record.args().to_string()));
        }

        fn flush(&self) {}
    }

    fn log_records() -> &'static LogRecorder {
        static RECORDER: OnceLock<&'static LogRecorder> = OnceLock::new();
        RECORDER.get_or_init(|| {
            let recorder: &'static LogRecorder =
                Box::leak(Box::new(LogRecorder(Mutex::new(Vec::new()))));
            if let Err(error) = log::set_logger(recorder) {
                panic!("another logger is set: {error}");
            }
            log::set_max_level(log::LevelFilter::Trace);
            recorder
        })
    }

    #[tokio::test]
    async fn non_json_stdout_line_is_logged_not_relayed() {
        let logs = log_records();
        let sink = Arc::new(ChannelSink::default());
        let received = Received::default();
        sink.replace(received.channel());
        let _supervisor = Supervisor::start(stub(&["--garbage"]), sink.clone());
        until(&received, "ready", ready).await;

        let frames = received.frames();
        assert_eq!(frames.len(), 3, "starting, snapshot, ready: {frames:#?}");
        assert_eq!(state_of(&frames[0]), Some(EngineState::Starting));
        assert!(is_snapshot(&frames[1]), "{:#?}", frames[1]);
        assert_eq!(state_of(&frames[2]), Some(EngineState::Ready));

        let logged = logs.0.lock().unwrap().iter().any(|(level, text)| {
            *level == log::Level::Warn && text.contains("this line is not JSON")
        });
        assert!(logged, "the line was logged as a warning");
    }
}

mod commands {
    use std::sync::{Arc, Mutex, PoisonError};

    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use futures_util::future::BoxFuture;
    use jarvis_engine::domain::AssetId;
    use jarvis_engine::protocol::{
        ErrorCode, Event, ProtocolError, RelayFrame, RelayPayload, Reply, Request,
    };
    use jarvis_engine::store::AssetMeta;
    use jarvis_shell::commands::{asset_put_request, get_asset, send_request};
    use jarvis_shell::engine::{ChannelSink, EngineControl, FrameSink, SendError};
    use serde_json::json;
    use tauri::http::{HeaderMap, HeaderValue};
    use tauri::ipc::InvokeBody;

    const MIB: usize = 1024 * 1024;

    /// An engine that records each request and answers as the test says.
    struct FakeEngine {
        sent: Mutex<Vec<Request>>,
        refuse: Option<SendError>,
        /// Delivers an answer to each request it takes, as the supervisor would relay it.
        answer: Option<(Arc<ChannelSink>, Answer)>,
    }

    type Answer = Box<dyn Fn(&Request) -> Reply + Send + Sync>;

    impl FakeEngine {
        fn new() -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                refuse: None,
                answer: None,
            }
        }

        fn sent(&self) -> Vec<Request> {
            self.sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    impl EngineControl for FakeEngine {
        fn send(&self, request: Request) -> Result<(), SendError> {
            if let Some(error) = self.refuse {
                return Err(error);
            }
            if let Some((sink, answer)) = &self.answer {
                sink.deliver(RelayFrame {
                    generation: 1,
                    frame: RelayPayload::Event(Event::Reply(answer(&request))),
                });
            }
            self.sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request);
            Ok(())
        }

        fn restart(&self) {}

        fn shutdown(&self, _: std::time::Duration) -> BoxFuture<'_, ()> {
            Box::pin(async {})
        }
    }

    fn headers(
        req: &'static str,
        id: &'static str,
        name: &'static str,
        asset_type: &'static str,
    ) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-req", HeaderValue::from_static(req));
        headers.insert("x-asset-id", HeaderValue::from_static(id));
        headers.insert("x-asset-name", HeaderValue::from_static(name));
        headers.insert("x-asset-type", HeaderValue::from_static(asset_type));
        // Tauri's IPC script sets this itself, over whatever the UI passed; it is how Rust
        // gets a raw body (`ipc-protocol.js`).
        headers.insert(
            "content-type",
            HeaderValue::from_static("application/octet-stream"),
        );
        headers
    }

    fn png_headers() -> HeaderMap {
        // `encodeURIComponent("é 🎉.png")`, as the UI sends it.
        headers("r-1", "a-1", "%C3%A9%20%F0%9F%8E%89.png", "image/png")
    }

    fn put(engine: &FakeEngine, body: Vec<u8>, headers: &HeaderMap) -> Result<(), String> {
        let request = asset_put_request(&InvokeBody::Raw(body), headers)?;
        send_request(engine, request)
    }

    #[test]
    fn asset_put_over_20_mib_is_refused_before_engine() {
        let engine = FakeEngine::new();
        let result = put(&engine, vec![0; 20 * MIB + 1], &png_headers());
        assert_eq!(result, Err("too_large".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn asset_put_forwards_a_file_just_under_20_mib_with_its_unicode_name() {
        let engine = FakeEngine::new();
        let body: Vec<u8> = (0..=250).cycle().take(20 * MIB - MIB / 10).collect();
        put(&engine, body.clone(), &png_headers()).unwrap();

        let sent = engine.sent();
        let [Request::AssetPut { req, asset, base64 }] = sent.as_slice() else {
            panic!("one asset.put: {sent:#?}");
        };
        assert_eq!(req, "r-1");
        assert_eq!(
            asset,
            &AssetMeta {
                id: AssetId::new("a-1").unwrap(),
                name: "é 🎉.png".to_owned(),
                content_type: "image/png".to_owned(),
            }
        );
        assert_eq!(STANDARD.decode(base64).unwrap(), body);
    }

    #[test]
    fn asset_put_under_a_shell_or_gateway_req_is_invalid_and_not_forwarded() {
        for req in ["shell-asset-get-1", "shell-hello-1", "web1-r-1"] {
            let engine = FakeEngine::new();
            let headers = headers(req, "a-1", "a.png", "image/png");
            let result = put(&engine, vec![1, 2, 3], &headers);
            assert_eq!(result, Err("invalid".to_owned()), "{req}");
            assert!(
                engine.sent().is_empty(),
                "nothing reached the engine: {req}"
            );
        }
    }

    #[test]
    fn asset_put_without_a_header_is_invalid() {
        for missing in ["x-req", "x-asset-id", "x-asset-name"] {
            let mut headers = png_headers();
            headers.remove(missing);
            let result = asset_put_request(&InvokeBody::Raw(vec![1, 2, 3]), &headers);
            assert_eq!(result.err().as_deref(), Some("invalid"), "{missing}");
        }
    }

    fn asset_type(headers: &HeaderMap) -> String {
        match asset_put_request(&InvokeBody::Raw(vec![1]), headers) {
            Ok(Request::AssetPut { asset, .. }) => asset.content_type,
            other => panic!("not an asset.put: {other:?}"),
        }
    }

    #[test]
    fn asset_put_stores_x_asset_type_not_tauris_content_type() {
        assert_eq!(asset_type(&png_headers()), "image/png");
    }

    #[test]
    fn asset_put_without_x_asset_type_is_octet_stream() {
        let mut headers = png_headers();
        headers.remove("x-asset-type");
        assert_eq!(asset_type(&headers), "application/octet-stream");
    }

    #[test]
    fn asset_put_with_a_name_that_is_not_utf8_is_invalid() {
        let headers = headers("r-1", "a-1", "%FF.png", "image/png");
        let result = asset_put_request(&InvokeBody::Raw(vec![1]), &headers);
        assert_eq!(result.err().as_deref(), Some("invalid"));
    }

    #[test]
    fn asset_put_with_a_json_body_is_invalid() {
        let result = asset_put_request(&InvokeBody::Json(json!([1, 2])), &png_headers());
        assert_eq!(result.err().as_deref(), Some("invalid"));
    }

    #[test]
    fn send_while_restarting_or_stopped_is_the_bare_engine_restarted_code() {
        for refusal in [SendError::Restarted, SendError::NotRunning] {
            let mut engine = FakeEngine::new();
            engine.refuse = Some(refusal);
            let request = Request::DevApply {
                req: "r-1".to_owned(),
                patch: json!({}),
            };
            assert_eq!(
                send_request(&engine, request),
                Err("engine_restarted".to_owned()),
                "{refusal:?}"
            );
        }
    }

    #[test]
    fn engine_send_with_a_malformed_request_is_invalid() {
        let engine = FakeEngine::new();
        let result = jarvis_shell::commands::send_json(&engine, json!({"type": "nope"}));
        assert_eq!(result, Err("invalid".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn engine_send_of_hello_is_invalid_and_not_forwarded() {
        let engine = FakeEngine::new();
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "hello", "req": "r-1", "protocol": 1}),
        );
        assert_eq!(result, Err("invalid".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn engine_send_with_a_shell_req_is_invalid_and_not_forwarded() {
        let engine = FakeEngine::new();
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "asset.get", "req": "shell-asset-get-1", "id": "a-1"}),
        );
        assert_eq!(result, Err("invalid".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn engine_send_with_a_gateway_req_is_invalid_and_not_forwarded() {
        let engine = FakeEngine::new();
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "asset.get", "req": "web1-r-1", "id": "a-1"}),
        );
        assert_eq!(result, Err("invalid".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn engine_send_of_an_approval_naming_a_device_is_invalid_and_not_forwarded() {
        let engine = FakeEngine::new();
        let doc: serde_json::Value = serde_json::from_str(include_str!(
            "../../fixtures/samples/inbox-approval-remote.json"
        ))
        .unwrap();
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "inbox.add", "req": "r-1", "id": "1793353560000-approval-ab12", "doc": doc}),
        );
        assert_eq!(result, Err("invalid".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn engine_send_of_a_ui_request_is_forwarded() {
        let engine = FakeEngine::new();
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "inbox.withdraw", "req": "r-1", "id": "1793353560000-settings-ab12"}),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(engine.sent().len(), 1);
    }

    #[test]
    fn engine_send_forwards_prompt_get() {
        let engine = FakeEngine::new();
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "prompt.get", "req": "r-1", "repo": "acme/demo", "flow": "feature",
                "step": "rate", "which": "main"}),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(engine.sent().len(), 1);
        assert_eq!(engine.sent()[0].kind(), "prompt.get");
    }

    #[test]
    fn engine_send_over_the_line_cap_is_too_large_and_not_forwarded() {
        let engine = FakeEngine::new();
        let text = "x".repeat(32 * MIB);
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "dev.apply", "req": "r-1", "patch": {"text": text}}),
        );
        assert_eq!(result, Err("too_large".to_owned()));
        assert!(engine.sent().is_empty(), "nothing reached the engine");
    }

    #[test]
    fn engine_send_just_under_the_line_cap_is_forwarded() {
        let engine = FakeEngine::new();
        let text = "x".repeat(31 * MIB);
        let result = jarvis_shell::commands::send_json(
            &engine,
            json!({"type": "dev.apply", "req": "r-1", "patch": {"text": text}}),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(engine.sent().len(), 1);
    }

    fn answering(answer: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> FakeEngine {
        let mut engine = FakeEngine::new();
        engine.answer = Some((Arc::new(ChannelSink::default()), Box::new(answer)));
        engine
    }

    fn sink_of(engine: &FakeEngine) -> Arc<ChannelSink> {
        let Some((sink, _)) = &engine.answer else {
            panic!("the engine answers nothing");
        };
        Arc::clone(sink)
    }

    fn reply(request: &Request, ok: bool) -> Reply {
        let Request::AssetGet { req, .. } = request else {
            panic!("not an asset.get: {request:?}");
        };
        Reply {
            req: Some(req.clone()),
            ok,
            rev: 1,
            result: ok.then(|| json!({"contentType": "image/png", "base64": "AAEC/w=="})),
            error: (!ok).then(|| ProtocolError {
                code: ErrorCode::NotFound,
                message: "no such asset".to_owned(),
            }),
        }
    }

    #[tokio::test]
    async fn asset_get_returns_the_decoded_bytes_and_keeps_the_reply_from_the_ui() {
        let engine = answering(|request| reply(request, true));
        let sink = sink_of(&engine);
        let ui = super::Received::default();
        sink.replace(ui.channel());

        let bytes = get_asset(&engine, &sink, "a-1".to_owned()).await;
        assert_eq!(bytes, Ok(vec![0, 1, 2, 255]));
        assert_eq!(ui.frames(), [], "the shell's own reply is not relayed");
    }

    #[tokio::test]
    async fn asset_get_refused_by_the_engine_is_its_error_code() {
        let engine = answering(|request| reply(request, false));
        let sink = sink_of(&engine);
        let result = get_asset(&engine, &sink, "a-1".to_owned()).await;
        assert_eq!(result, Err("not_found".to_owned()));
    }

    #[tokio::test]
    async fn asset_get_while_restarting_is_engine_restarted() {
        let mut engine = FakeEngine::new();
        engine.refuse = Some(SendError::Restarted);
        let sink = ChannelSink::default();
        let result = get_asset(&engine, &sink, "a-1".to_owned()).await;
        assert_eq!(result, Err("engine_restarted".to_owned()));
    }
}
