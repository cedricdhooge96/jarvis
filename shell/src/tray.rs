//! The tray icon and its menu: Show HUD and Quit, and in a debug build "Simulate a
//! question" and "Play a sequence" (design section 4, "Window, tray and quit" and "Dev frame").

use tauri::AppHandle;
use tauri::image::Image;
use tauri::menu::{IsMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use crate::window::{quit, show_main_window};

const SHOW: &str = "show";
const QUIT: &str = "quit";
#[cfg(debug_assertions)]
const SIMULATE: &str = "simulate";
#[cfg(debug_assertions)]
const SEQUENCE: &str = "sequence";

#[cfg(debug_assertions)]
pub mod sequence;

/// The menu bar's template icon: the reactor ring in one colour, black on transparent, at
/// 44 px for a Retina bar (the bar sizes it down). macOS tints a template for a light or a dark
/// menu bar. Decoded at compile time, so loading it cannot fail.
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "macOS menu bar only")
)]
const TEMPLATE_ICON: Image<'static> = tauri::include_image!("icons/tray-template@2x.png");

/// Adds the tray icon to the app. Its menu opens on a right click; a left click shows the
/// window. On macOS the icon is the template the menu bar tints; elsewhere it is the window
/// icon, and without one the tray is skipped, and the app stays reachable through its window.
///
/// # Errors
///
/// [`tauri::Error`] when the menu or the tray icon cannot be created.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    let icon = TEMPLATE_ICON;
    #[cfg(not(target_os = "macos"))]
    let Some(icon) = app.default_window_icon().cloned() else {
        log::warn!("no window icon, so no tray icon");
        return Ok(());
    };
    let show = MenuItem::with_id(app, SHOW, "Show HUD", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    #[cfg(debug_assertions)]
    let simulate = MenuItem::with_id(app, SIMULATE, "Simulate a question", true, None::<&str>)?;
    #[cfg(debug_assertions)]
    let play = MenuItem::with_id(app, SEQUENCE, "Play a sequence", true, None::<&str>)?;

    let mut items: Vec<&dyn IsMenuItem<tauri::Wry>> = vec![&show];
    #[cfg(debug_assertions)]
    items.extend([&simulate as &dyn IsMenuItem<tauri::Wry>, &play]);
    items.push(&quit);
    let menu = Menu::with_items(app, &items)?;

    TrayIconBuilder::with_id("main")
        .icon(icon)
        // Only macOS has template icons; elsewhere the call does nothing.
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("Jarvis")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu_item(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            // `Up` only: a click raises a `Down` and an `Up`, and one click shows once.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn on_menu_item(app: &AppHandle, id: &str) {
    match id {
        SHOW => show_main_window(app),
        QUIT => quit(app),
        #[cfg(debug_assertions)]
        SIMULATE => simulate::send(app),
        #[cfg(debug_assertions)]
        SEQUENCE => sequence::play_from_tray(app),
        other => log::debug!("unknown tray menu item `{other}`"),
    }
}

/// "Simulate a question": a `dev.apply` that adds the first question of
/// `fixtures/working.json` under a new id, so the engine emits `notify`. Debug builds only;
/// a release engine runs without `--dev` and would refuse it.
#[cfg(debug_assertions)]
mod simulate {
    use std::sync::Arc;

    use jarvis_engine::domain::{HudState, IdError, QuestionId};
    use jarvis_engine::protocol::{Event, RelayPayload, Request};
    use serde_json::{Value, json};
    use tauri::{AppHandle, Manager};

    use crate::engine::{ChannelSink, EngineControl, SendError, SnapshotLine, Supervisor};

    /// The fixture, read at compile time: it is the one the engine and UI tests use, and
    /// the binary needs no repository at run time.
    const FIXTURE: &str = include_str!("../../fixtures/working.json");

    /// Why no question could be simulated.
    #[derive(Debug, thiserror::Error)]
    pub enum SimulateError {
        /// The fixture is not a state with a `hud`.
        #[error("the fixture is not readable: {0}")]
        Fixture(#[from] serde_json::Error),
        /// The fixture holds no question.
        #[error("the fixture holds no question")]
        NoQuestion,
        /// The new id is not a valid id.
        #[error("the new question id is invalid: {0}")]
        Id(#[from] IdError),
        /// The engine has sent no snapshot yet, so the ids in use are unknown.
        #[error("the engine has sent no snapshot yet")]
        NoSnapshot,
        /// The engine cannot take the request.
        #[error("{0}")]
        Send(#[from] SendError),
    }

    /// The new question's id and the `dev.apply` patch that adds it to a state holding
    /// `taken`. The question is the first of `fixture` (by id); its id is `<item>-<k>`, or
    /// `run-<k>` without an item, with `<k>` one above the highest `<k>` of that prefix among
    /// the questions of `taken`: a `<k>` is never reused. A gap is not filled.
    ///
    /// The snapshot holds the open questions only, so the id of a question that was deleted
    /// can still come back when it was the highest; the contract's "ever used" is not
    /// knowable here.
    ///
    /// # Errors
    ///
    /// [`SimulateError`] when the fixture cannot be read or holds no question.
    pub fn patch_for(
        fixture: &str,
        taken: &HudState,
    ) -> Result<(QuestionId, Value), SimulateError> {
        let hud: HudState =
            serde_json::from_value(serde_json::from_str::<Value>(fixture)?["hud"].take())?;
        let question = hud
            .questions
            .into_values()
            .next()
            .ok_or(SimulateError::NoQuestion)?;
        let prefix = question.item().map_or("run", |item| item.as_str());
        let highest = taken
            .questions
            .keys()
            .filter_map(|id| {
                id.as_str()
                    .strip_prefix(prefix)?
                    .strip_prefix('-')?
                    .parse::<u64>()
                    .ok()
            })
            .max()
            .unwrap_or(0);
        let id = QuestionId::new(format!("{prefix}-{}", highest + 1))?;
        let patch = json!({ "questions": { id.as_str(): question } });
        Ok((id, patch))
    }

    /// The state of the last snapshot the engine sent, parsed from its kept text on demand.
    pub(super) fn last_state(snapshot: Option<SnapshotLine>) -> Option<HudState> {
        match snapshot?.frame()?.frame {
            RelayPayload::Event(Event::Snapshot(snapshot)) => Some(snapshot.state),
            RelayPayload::Event(_) | RelayPayload::Engine(_) => None,
        }
    }

    /// Sends the simulated question to the engine; a failure is logged, not shown.
    pub fn send(app: &AppHandle) {
        let (Some(engine), Some(sink)) = (
            app.try_state::<Arc<Supervisor>>(),
            app.try_state::<Arc<ChannelSink>>(),
        ) else {
            log::warn!("cannot simulate a question: no engine");
            return;
        };
        let result = last_state(sink.last_snapshot())
            .ok_or(SimulateError::NoSnapshot)
            .and_then(|state| patch_for(FIXTURE, &state))
            .and_then(|(id, patch)| {
                let req = format!("dev-simulate-{id}");
                engine.send(Request::DevApply { req, patch })?;
                Ok(id)
            });
        match result {
            Ok(id) => log::info!("simulated the question {id}"),
            Err(error) => log::warn!("cannot simulate a question: {error}"),
        }
    }

    #[cfg(test)]
    mod tests {
        use jarvis_engine::domain::{HudState, merge};
        use serde_json::{Value, json};

        use super::{FIXTURE, SimulateError, patch_for};

        fn fixture_hud() -> HudState {
            serde_json::from_value(serde_json::from_str::<Value>(FIXTURE).unwrap()["hud"].take())
                .unwrap()
        }

        fn empty_hud() -> HudState {
            serde_json::from_value(json!({"run": null, "items": {}, "questions": {}})).unwrap()
        }

        #[test]
        fn simulated_question_is_the_first_of_the_fixture() {
            let (id, patch) = patch_for(FIXTURE, &empty_hud()).unwrap();
            assert_eq!(id.as_str(), "acme-demo-101-1");
            assert_eq!(patch["questions"]["acme-demo-101-1"]["kind"], "choice");
        }

        #[test]
        fn simulated_question_takes_the_next_unused_id() {
            let (id, _) = patch_for(FIXTURE, &fixture_hud()).unwrap();
            assert_eq!(id.as_str(), "acme-demo-101-6");
        }

        #[test]
        fn simulated_question_skips_gaps() {
            let mut hud: Value = serde_json::from_str::<Value>(FIXTURE).unwrap()["hud"].take();
            let first = hud["questions"]["acme-demo-101-1"].take();
            hud["questions"] = json!({
                "acme-demo-101-1": first.clone(),
                "acme-demo-101-3": first,
            });
            let open: HudState = serde_json::from_value(hud).unwrap();
            let (id, _) = patch_for(FIXTURE, &open).unwrap();
            assert_eq!(id.as_str(), "acme-demo-101-4");
        }

        #[test]
        fn simulated_question_without_an_item_is_numbered_run_k() {
            let fixture = r#"{"hud": {"run": null, "items": {}, "questions": {"x-1": {
                "kind": "text", "item": null, "repo": "", "question": "Which branch?",
                "recommended": null, "evidence": "", "options": [], "draft": null,
                "askedAt": "2026-10-30T10:00:00Z"}}}}"#;
            let (id, _) = patch_for(fixture, &empty_hud()).unwrap();
            assert_eq!(id.as_str(), "run-1");
        }

        #[test]
        fn simulated_patch_adds_exactly_one_question_to_the_state() {
            let before = fixture_hud();
            let (id, patch) = patch_for(FIXTURE, &before).unwrap();
            let mut merged = serde_json::to_value(&before).unwrap();
            merge(&mut merged, &patch);
            let after: HudState = serde_json::from_value(merged).unwrap();
            let added: Vec<_> = after
                .questions
                .keys()
                .filter(|key| !before.questions.contains_key(*key))
                .collect();
            assert_eq!(added, [&id]);
        }

        #[test]
        fn a_fixture_without_questions_is_refused() {
            let fixture = json!({"hud": {"run": null, "items": {}, "questions": {}}});
            let error = patch_for(&fixture.to_string(), &empty_hud()).unwrap_err();
            assert!(matches!(error, SimulateError::NoQuestion));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TEMPLATE_ICON;

    #[test]
    fn template_icon_decodes() {
        assert_eq!((TEMPLATE_ICON.width(), TEMPLATE_ICON.height()), (44, 44));
    }
}
