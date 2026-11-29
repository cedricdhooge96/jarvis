//! Whether the main window is in view, told to the HUD (Ruling R26, D8): the HUD's away clock
//! counts a break from the shell's word, beside the page's own visibility, which a webview may not
//! change when the window is hidden to the tray or minimised.
//!
//! The HUD subscribes with `window_view_subscribe` and gets the current word at once, then one
//! word per change: `true` shown, `false` hidden (to the tray) or minimised. The shell reads the
//! window's own state ([`in_view`]) at each window event that can change it, and after its own
//! hide, minimise and show. A screen lock while the machine stays awake and the window stays shown
//! has no portable signal: it counts only where the system hides or minimises the window.

use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::ipc::Channel;
use tauri::{Manager, Runtime, Window};

/// Whether a window is in view: shown and not minimised.
#[must_use]
pub const fn in_view(visible: bool, minimised: bool) -> bool {
    visible && !minimised
}

/// The HUD's channel for the window's word, and the last word sent. Managed in the app's state
/// from `setup`.
#[derive(Default)]
pub struct WindowView {
    inner: Mutex<View>,
}

#[derive(Default)]
struct View {
    /// The HUD's channel; `None` until it subscribes.
    channel: Option<Channel<bool>>,
    /// The last word the shell knows; `None` before the first.
    shown: Option<bool>,
}

impl WindowView {
    /// Makes `channel` the HUD's (a reload subscribes again) and sends it `shown`, the window's
    /// word now, so a new page starts from the truth.
    pub fn subscribe(&self, channel: Channel<bool>, shown: bool) {
        let mut inner = self.lock();
        inner.shown = Some(shown);
        send(&channel, shown);
        inner.channel = Some(channel);
    }

    /// The window is shown (`true`) or hidden or minimised (`false`): the HUD hears a change once.
    pub fn set(&self, shown: bool) {
        let mut inner = self.lock();
        if inner.shown == Some(shown) {
            return;
        }
        inner.shown = Some(shown);
        if let Some(channel) = inner.channel.as_ref() {
            send(channel, shown);
        }
    }

    fn lock(&self) -> MutexGuard<'_, View> {
        // A panic while holding the lock leaves plain data behind; keep going.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn send(channel: &Channel<bool>, shown: bool) {
    if let Err(error) = channel.send(shown) {
        log::warn!("could not tell the HUD whether the window is in view: {error}");
    }
}

/// Reads `window`'s state and tells the HUD: a window that cannot say counts as in view, so no
/// break is counted on a guess.
pub fn report<R: Runtime>(window: &Window<R>) {
    let shown = in_view(
        window.is_visible().unwrap_or(true),
        window.is_minimized().unwrap_or(false),
    );
    if let Some(view) = window.try_state::<WindowView>() {
        view.set(shown);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};

    use tauri::ipc::{Channel, InvokeResponseBody};

    use super::{WindowView, in_view};

    /// The words one HUD channel received, in order.
    #[derive(Clone, Default)]
    struct Heard(Arc<Mutex<Vec<bool>>>);

    impl Heard {
        fn channel(&self) -> Channel<bool> {
            let words = Arc::clone(&self.0);
            Channel::new(move |body: InvokeResponseBody| {
                let shown: bool = body.deserialize()?;
                words
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(shown);
                Ok(())
            })
        }

        fn words(&self) -> Vec<bool> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    #[test]
    fn a_window_is_in_view_only_shown_and_not_minimised() {
        assert!(in_view(true, false));
        assert!(!in_view(false, false));
        assert!(!in_view(true, true));
        assert!(!in_view(false, true));
    }

    #[test]
    fn the_hud_hears_the_word_at_its_subscribe_then_each_change_once() {
        let view = WindowView::default();
        let hud = Heard::default();
        view.subscribe(hud.channel(), true);
        view.set(true);
        view.set(false);
        view.set(false);
        view.set(true);
        assert_eq!(hud.words(), [true, false, true]);
    }

    #[test]
    fn a_change_before_the_hud_subscribed_is_not_replayed_but_the_word_now_is() {
        let view = WindowView::default();
        view.set(false);
        let hud = Heard::default();
        view.subscribe(hud.channel(), true);
        assert_eq!(hud.words(), [true]);
    }

    #[test]
    fn a_reload_takes_the_channel_over() {
        let view = WindowView::default();
        let old = Heard::default();
        let new = Heard::default();
        view.subscribe(old.channel(), true);
        view.subscribe(new.channel(), true);
        view.set(false);
        assert_eq!(old.words(), [true]);
        assert_eq!(new.words(), [true, false]);
    }
}
