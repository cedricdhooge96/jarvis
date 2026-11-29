//! OS notifications for new Questions (design section 4, "Notifications").
//!
//! The relay hands each `notify` frame's Question id and title to a channel as a [`Notice`]
//! (see `ChannelSink::with_notifier`), and [`start`] runs the task that reads it. The relay never
//! calls the notification API itself, because it delivers with its lock held.
//!
//! A click on a notification shows the window, then hands its Question's id to the HUD through
//! [`NotificationClicks`] (spec item 4): the HUD subscribes with `notification_clicks_subscribe`,
//! and a click before it subscribes waits for it.
//!
//! Two layers post them. Windows and Linux use `tauri-plugin-notification` (`plugin`). macOS
//! uses the shell's own `UNUserNotificationCenter` layer (`macos`): the plugin's macOS backend
//! posts through the deprecated `NSUserNotificationCenter`, which showed no banner while Jarvis
//! was the active app and did not bring the window back on a click (Ruling 57).

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jarvis_engine::domain::QuestionId;
use tauri::ipc::Channel;
use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{AppHandle, Manager, Webview};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::prefs::PrefsStore;
use crate::window::{MAIN_WINDOW, show_main_window};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod plugin;

/// A new Question to announce: the shell's half of the engine's `notify` frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The Question asked, which a click on the notification opens in the HUD.
    pub question: QuestionId,
    /// Its title, the notification's text.
    pub title: String,
}

/// The clicks on notifications, on their way to the HUD: the HUD's one `Channel`, and the last
/// click it has not received yet (a click can come before the webview subscribes). Managed in
/// the app's state from `setup`, before the first notification.
#[derive(Default)]
pub struct NotificationClicks {
    inner: Mutex<Clicks>,
}

#[derive(Default)]
struct Clicks {
    /// The HUD's channel; `None` until it subscribes.
    channel: Option<Channel<String>>,
    /// The last click no channel took. Only the last: a click means "open this Question now".
    pending: Option<QuestionId>,
}

impl NotificationClicks {
    /// Makes `channel` the HUD's (a reload subscribes again) and sends it the click that waited,
    /// once: the waiting click is taken, so a later subscribe never replays it.
    pub fn subscribe(&self, channel: Channel<String>) {
        let mut inner = self.lock();
        if let Some(question) = inner.pending.take()
            && !send(&channel, &question)
        {
            inner.pending = Some(question);
        }
        inner.channel = Some(channel);
    }

    /// The page is loading (a reload, or its first load): its channel went with the page before
    /// this load, so a click from now on waits for the new page's subscribe. A send to the
    /// earlier page's channel would not fail (it evaluates a script in the webview), so the click would be lost.
    pub fn page_loading(&self) {
        self.lock().channel = None;
    }

    /// Hands the clicked notification's Question to the HUD, or keeps it for the next subscribe
    /// when no channel takes it.
    pub fn clicked(&self, question: QuestionId) {
        let mut inner = self.lock();
        let sent = inner
            .channel
            .as_ref()
            .is_some_and(|channel| send(channel, &question));
        if !sent {
            inner.pending = Some(question);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Clicks> {
        // A panic while holding the lock leaves plain data behind; keep going.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether the HUD's channel took `question`.
fn send(channel: &Channel<String>, question: &QuestionId) -> bool {
    channel
        .send(question.as_str().to_owned())
        .inspect_err(|error| log::warn!("could not hand a notification click to the HUD: {error}"))
        .is_ok()
}

/// The app's page-load hook (`Builder::on_page_load`, run for every webview): the main window's
/// page starting to load drops its notification-click channel ([`NotificationClicks::page_loading`]).
///
/// A known limit on Windows: there `PageLoadEvent::Started` is `WebView2`'s `NavigationStarting`,
/// which can fire for a navigation that is then cancelled or stays in the document. The channel
/// is then dropped under a live page that never subscribes again, and clicks wait for the next
/// reload. Linux and macOS start a page load only for a real load. Phase 4 (Windows) must check
/// this on a real `WebView2` before it relies on a click.
pub fn on_page_load(webview: &Webview, payload: &PageLoadPayload<'_>) {
    if matches!(payload.event(), PageLoadEvent::Started)
        && webview.label() == MAIN_WINDOW
        && let Some(clicks) = webview.try_state::<NotificationClicks>()
    {
        clicks.page_loading();
    }
}

/// A click on a notification, from either layer: the main window is shown and focused, as
/// before, then the notification's Question, when the layer could name it, goes to the HUD. A
/// click that names none shows the window only.
pub(crate) fn on_click(app: &AppHandle, question: Option<QuestionId>) {
    show_main_window(app);
    let Some(question) = question else {
        log::debug!("a notification click named no Question: the window only");
        return;
    };
    match app.try_state::<NotificationClicks>() {
        Some(clicks) => clicks.clicked(question),
        None => log::warn!("no notification clicks are kept: the click opens nothing"),
    }
}

/// Whether a new Question deserves an OS notification: while the user's notifications choice is
/// on (`enabled`, the shell's `prefs.json`, Ruling I-2), unless the window is both visible and
/// focused, where the user is looking at the HUD already.
#[must_use]
pub fn should_notify(visible: bool, focused: bool, enabled: bool) -> bool {
    enabled && !(visible && focused)
}

/// Whether a main bundle with `identifier` at `bundle_path` is an app bundle, where macOS
/// `UNUserNotificationCenter` works; it aborts the process anywhere else.
///
/// Both are needed. A bare binary (`cargo run`, `tauri dev`, the e2e binary) has its folder as
/// its bundle path, and no identifier today: the Info.plist Tauri embeds in a dev binary sets
/// none (`tauri-codegen` `context.rs`, and `shell/` has no `Info.plist`). The path check keeps
/// a future `Info.plist` with an identifier from letting a bare binary through. The extension
/// is compared without case, as macOS file systems are case-insensitive by default, so
/// `Jarvis.APP` is the same bundle as `Jarvis.app`.
///
/// Pure, so it is tested on every platform; only macOS calls it.
#[must_use]
pub fn is_app_bundle(identifier: Option<&str>, bundle_path: &Path) -> bool {
    identifier.is_some()
        && bundle_path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
}

/// Shows a notification for each notice that arrives, while `enabled` says the user wants them
/// and `window_in_view` says the user is not already looking at the HUD. Both are asked for each
/// notice, so a toggle acts at once. Ends when every sender is gone.
///
/// `window_in_view` returns `(visible, focused)`.
pub async fn forward(
    mut notices: UnboundedReceiver<Notice>,
    enabled: impl Fn() -> bool,
    window_in_view: impl Fn() -> (bool, bool),
    mut show: impl FnMut(&Notice),
) {
    while let Some(notice) = notices.recv().await {
        let (visible, focused) = window_in_view();
        if should_notify(visible, focused, enabled()) {
            show(&notice);
        }
    }
}

/// Starts the notifier: a click on a notification shows and focuses the main window and hands
/// its Question to the HUD ([`on_click`]), and each notice from `notices` is shown as a
/// notification when the window is hidden or not focused, while the user's choice in the managed
/// [`crate::prefs::PrefsStore`] is on (none managed counts as on).
///
/// The click handler is registered here, before the task can show anything: a notification
/// shown before the first handler exists reports no click. On macOS outside an app bundle
/// (`cargo run`, `tauri dev`, the e2e binary) notifications are off; the notices are still
/// read, so the relay never finds the notifier gone.
///
/// # Errors
///
/// Windows and Linux: the plugin's error when the click handler cannot be registered (never
/// on desktop). macOS: none.
pub fn start(
    app: &AppHandle,
    notices: UnboundedReceiver<Notice>,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    let post = macos::start(app);
    #[cfg(not(target_os = "macos"))]
    let post = Some(plugin::start(app)?);

    let window = app.clone();
    let prefs = app.clone();
    tauri::async_runtime::spawn(async move {
        forward(
            notices,
            move || {
                prefs
                    .try_state::<PrefsStore>()
                    .is_none_or(|prefs| prefs.notifications())
            },
            move || window_in_view(&window),
            |notice| match &post {
                Some(post) => {
                    log::info!("notifying: {}", notice.title);
                    post(notice);
                }
                None => log::debug!("notifications are off, not shown: {}", notice.title),
            },
        )
        .await;
    });
    Ok(())
}

/// `(visible, focused)` for the main window. A missing window, or one that cannot say, counts
/// as out of view, so the user is told.
fn window_in_view(app: &AppHandle) -> (bool, bool) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return (false, false);
    };
    (
        window.is_visible().unwrap_or(false),
        window.is_focused().unwrap_or(false),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;
    use std::sync::{Arc, Mutex, PoisonError};

    use jarvis_engine::domain::QuestionId;
    use tauri::ipc::{Channel, InvokeResponseBody};
    use tokio::sync::mpsc;

    use super::{Notice, NotificationClicks, forward, is_app_bundle, should_notify};

    fn notice(title: &str) -> Notice {
        Notice {
            question: QuestionId::new("acme-demo-101-1").unwrap(),
            title: title.to_owned(),
        }
    }

    /// The Question ids one HUD channel received, in order.
    #[derive(Clone, Default)]
    struct Received(Arc<Mutex<Vec<String>>>);

    impl Received {
        fn channel(&self) -> Channel<String> {
            let ids = Arc::clone(&self.0);
            Channel::new(move |body: InvokeResponseBody| {
                let id: String = body.deserialize()?;
                ids.lock().unwrap_or_else(PoisonError::into_inner).push(id);
                Ok(())
            })
        }

        fn ids(&self) -> Vec<String> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    fn question(id: &str) -> QuestionId {
        QuestionId::new(id).unwrap()
    }

    #[test]
    fn a_click_after_the_hud_subscribed_reaches_it_once() {
        let clicks = NotificationClicks::default();
        let hud = Received::default();
        clicks.subscribe(hud.channel());

        clicks.clicked(question("acme-demo-101-1"));

        assert_eq!(hud.ids(), ["acme-demo-101-1"]);
    }

    #[test]
    fn a_click_before_the_hud_subscribed_waits_for_its_subscribe() {
        let clicks = NotificationClicks::default();
        clicks.clicked(question("acme-demo-101-1"));

        let hud = Received::default();
        clicks.subscribe(hud.channel());

        assert_eq!(hud.ids(), ["acme-demo-101-1"]);
    }

    #[test]
    fn a_click_that_waited_is_never_replayed_to_a_later_subscribe() {
        let clicks = NotificationClicks::default();
        clicks.clicked(question("acme-demo-101-1"));
        let first = Received::default();
        clicks.subscribe(first.channel());

        let reloaded = Received::default();
        clicks.subscribe(reloaded.channel());

        assert_eq!(reloaded.ids(), Vec::<String>::new());
    }

    #[test]
    fn only_the_last_click_waits_for_the_hud() {
        let clicks = NotificationClicks::default();
        clicks.clicked(question("acme-demo-101-1"));
        clicks.clicked(question("acme-demo-102-1"));

        let hud = Received::default();
        clicks.subscribe(hud.channel());

        assert_eq!(hud.ids(), ["acme-demo-102-1"]);
    }

    #[test]
    fn a_click_while_the_page_reloads_waits_for_the_new_page() {
        let clicks = NotificationClicks::default();
        let old = Received::default();
        clicks.subscribe(old.channel());

        clicks.page_loading();
        clicks.clicked(question("acme-demo-101-1"));
        let reloaded = Received::default();
        clicks.subscribe(reloaded.channel());

        assert_eq!(old.ids(), Vec::<String>::new());
        assert_eq!(reloaded.ids(), ["acme-demo-101-1"]);
    }

    #[test]
    fn a_click_goes_to_the_newest_channel_only() {
        let clicks = NotificationClicks::default();
        let old = Received::default();
        clicks.subscribe(old.channel());
        let reloaded = Received::default();
        clicks.subscribe(reloaded.channel());

        clicks.clicked(question("acme-demo-101-1"));

        assert_eq!(old.ids(), Vec::<String>::new());
        assert_eq!(reloaded.ids(), ["acme-demo-101-1"]);
    }

    #[test]
    fn a_bare_binary_is_not_an_app_bundle_even_with_an_identifier() {
        assert!(!is_app_bundle(
            Some("dev.jarvis.hud"),
            Path::new("/Users/me/jarvis-hud/target/debug"),
        ));
    }

    #[test]
    fn an_app_without_an_identifier_is_not_an_app_bundle() {
        assert!(!is_app_bundle(None, Path::new("/Applications/Jarvis.app")));
    }

    #[test]
    fn an_installed_app_with_an_identifier_is_an_app_bundle() {
        assert!(is_app_bundle(
            Some("dev.jarvis.hud"),
            Path::new("/Applications/Jarvis.app"),
        ));
    }

    #[test]
    fn the_app_extension_is_matched_without_case() {
        assert!(is_app_bundle(
            Some("dev.jarvis.hud"),
            Path::new("/Applications/Jarvis.APP"),
        ));
    }

    #[test]
    fn a_visible_focused_window_needs_no_notification() {
        assert!(!should_notify(true, true, true));
    }

    #[test]
    fn a_hidden_window_gets_a_notification() {
        assert!(should_notify(false, false, true));
    }

    #[test]
    fn a_visible_window_without_focus_gets_a_notification() {
        assert!(should_notify(true, false, true));
    }

    #[test]
    fn a_hidden_window_that_reports_focus_still_gets_a_notification() {
        assert!(should_notify(false, true, true));
    }

    #[test]
    fn notifications_turned_off_notify_nothing_even_with_the_window_hidden() {
        assert!(!should_notify(false, false, false));
    }

    #[test]
    fn notifications_turned_off_notify_nothing_with_the_window_out_of_focus() {
        assert!(!should_notify(true, false, false));
    }

    #[tokio::test]
    async fn nothing_is_shown_while_notifications_are_off() {
        let (sender, notices) = mpsc::unbounded_channel();
        sender.send(notice("Which one?")).unwrap();
        drop(sender);

        let shown = RefCell::new(Vec::new());
        forward(
            notices,
            || false,
            || (false, false),
            |notice| shown.borrow_mut().push(notice.title.clone()),
        )
        .await;
        assert_eq!(*shown.borrow(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn the_choice_is_read_for_each_title_so_a_toggle_acts_at_once() {
        let (sender, notices) = mpsc::unbounded_channel();
        sender.send(notice("One?")).unwrap();
        sender.send(notice("Two?")).unwrap();
        drop(sender);

        // Off for the first title, turned on by the second.
        let asked = RefCell::new(0);
        let shown = RefCell::new(Vec::new());
        forward(
            notices,
            || {
                *asked.borrow_mut() += 1;
                *asked.borrow() == 2
            },
            || (false, false),
            |notice| shown.borrow_mut().push(notice.title.clone()),
        )
        .await;
        assert_eq!(*shown.borrow(), ["Two?"]);
    }

    #[tokio::test]
    async fn titles_are_shown_in_order_while_the_window_is_out_of_view() {
        let (sender, notices) = mpsc::unbounded_channel();
        sender.send(notice("First?")).unwrap();
        sender.send(notice("Second?")).unwrap();
        drop(sender);

        let shown = RefCell::new(Vec::new());
        forward(
            notices,
            || true,
            || (true, false),
            |notice| shown.borrow_mut().push(notice.title.clone()),
        )
        .await;
        assert_eq!(*shown.borrow(), ["First?", "Second?"]);
    }

    #[tokio::test]
    async fn nothing_is_shown_while_the_user_is_looking_at_the_window() {
        let (sender, notices) = mpsc::unbounded_channel();
        sender.send(notice("Which one?")).unwrap();
        drop(sender);

        let shown = RefCell::new(Vec::new());
        forward(
            notices,
            || true,
            || (true, true),
            |notice| shown.borrow_mut().push(notice.title.clone()),
        )
        .await;
        assert!(shown.borrow().is_empty());
    }

    #[tokio::test]
    async fn the_window_is_asked_for_each_title() {
        let (sender, notices) = mpsc::unbounded_channel();
        sender.send(notice("One?")).unwrap();
        sender.send(notice("Two?")).unwrap();
        drop(sender);

        // In view for the first title, hidden by the second.
        let asked = RefCell::new(0);
        let shown = RefCell::new(Vec::new());
        forward(
            notices,
            || true,
            || {
                *asked.borrow_mut() += 1;
                (*asked.borrow() == 1, *asked.borrow() == 1)
            },
            |notice| shown.borrow_mut().push(notice.title.clone()),
        )
        .await;
        assert_eq!(*shown.borrow(), ["Two?"]);
    }
}
