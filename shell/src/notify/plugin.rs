//! Windows and Linux: notifications through `tauri-plugin-notification`.

use jarvis_engine::domain::QuestionId;
use tauri::AppHandle;
use tauri_plugin_notification::{ActionPerformed, NotificationExt};

use super::{Notice, on_click};

/// The action id a click on the notification itself arrives as (plugin 2.6 and later).
const TAP: &str = "tap";

/// The key of the notification's `extra` payload that carries its Question's id.
const QUESTION_KEY: &str = "question";

/// Registers the click handler once, which shows and focuses the main window and hands the
/// clicked notification's Question to the HUD, and returns what shows one notification. The
/// Question's id rides the notification's `extra` payload: the plugin serialises the whole
/// notification when it shows it and hands it back as the performed action's notification, on
/// Linux (`desktop.rs` `show_tracked`, `on_signal`) and on Windows (`wait`) alike. The plugin
/// shows it on a thread of its own and drops a failure there (`let _ = notification.show()`):
/// only a failure to hand it over is logged here.
///
/// A click is reported only as far as the notification server reports it (the plugin's words;
/// under `WSLg` it may never arrive), so the HUD half of a click is unproven there (Ruling I-3).
///
/// # Errors
///
/// The plugin's error when the click handler cannot be registered (never on desktop).
pub(super) fn start(
    app: &AppHandle,
) -> tauri_plugin_notification::Result<impl Fn(&Notice) + Send + Sync + 'static> {
    let clicked = app.clone();
    app.notification().on_action(move |action| {
        if action.action_id() == TAP {
            on_click(&clicked, question_of_action(action));
        }
    })?;

    let app = app.clone();
    Ok(move |notice: &Notice| {
        if let Err(error) = app
            .notification()
            .builder()
            .title(&notice.title)
            .extra(QUESTION_KEY, notice.question.as_str())
            .show()
        {
            log::warn!("could not show a notification: {error}");
        }
    })
}

/// The Question a click on a notification opens: a `tap` on a notification whose `extra` names
/// a Question id. Another action, or a notification the plugin could not read back, names none.
fn question_of_action(action: &ActionPerformed) -> Option<QuestionId> {
    if action.action_id() != TAP {
        return None;
    }
    let id = action.notification()?.extra().get(QUESTION_KEY)?.as_str()?;
    QuestionId::new(id).ok()
}

#[cfg(test)]
mod tests {
    use jarvis_engine::domain::QuestionId;
    use serde_json::{Value, json};
    use tauri_plugin_notification::{ActionPerformed, NotificationData};

    use super::question_of_action;

    /// The action the plugin reports for `notification`, built as its desktop backends build it:
    /// the shown `NotificationData` serialised whole, under `notification` (`desktop.rs`,
    /// `imp::performed`).
    fn performed(action_id: &str, notification: &Value) -> ActionPerformed {
        let data: NotificationData = serde_json::from_value(notification.clone()).unwrap();
        serde_json::from_value(json!({
            "actionId": action_id,
            "inputValue": null,
            "notification": serde_json::to_value(&data).unwrap(),
        }))
        .unwrap()
    }

    #[test]
    fn a_tap_on_a_notification_with_its_question_opens_that_question() {
        let action = performed(
            "tap",
            &json!({ "id": 7, "title": "Which one?", "extra": { "question": "acme-demo-101-1" } }),
        );

        assert_eq!(
            question_of_action(&action),
            Some(QuestionId::new("acme-demo-101-1").unwrap())
        );
    }

    #[test]
    fn a_tap_on_a_notification_without_a_question_opens_none() {
        let action = performed("tap", &json!({ "id": 7, "title": "Which one?" }));

        assert_eq!(question_of_action(&action), None);
    }

    #[test]
    fn another_action_opens_no_question() {
        let action = performed(
            "snooze",
            &json!({ "id": 7, "extra": { "question": "acme-demo-101-1" } }),
        );

        assert_eq!(question_of_action(&action), None);
    }

    #[test]
    fn a_question_that_is_no_id_opens_none() {
        let action = performed("tap", &json!({ "id": 7, "extra": { "question": "" } }));

        assert_eq!(question_of_action(&action), None);
    }
}
