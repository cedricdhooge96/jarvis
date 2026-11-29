//! macOS: notifications through `UNUserNotificationCenter` (Ruling 57).
//!
//! - Authorization (alert, sound) is asked once, at start-up, and its outcome logged.
//! - A delegate, set before the first notification, presents each one as banner, list and
//!   sound while Jarvis is the active app, and on a click shows the main window and hands the
//!   notification's Question to the HUD (`super::on_click`).
//! - Each notice is posted with `addNotificationRequest:withCompletionHandler:`, its Question's
//!   id in the content's `userInfo` under [`QUESTION_KEY`]; a failure is logged at warn.
//!
//! `UNUserNotificationCenter` aborts the process outside an app bundle (`cargo run`,
//! `tauri dev`, the e2e binary), so [`start`] checks first and turns notifications off there.

use std::path::Path;

use block2::{DynBlock, RcBlock};
use jarvis_engine::domain::QuestionId;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{
    NSBundle, NSDictionary, NSError, NSObject, NSObjectProtocol, NSString, NSUUID,
};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use tauri::{AppHandle, Manager};

use super::{Notice, is_app_bundle, on_click};

/// The `userInfo` key a notification carries its Question's id under.
const QUESTION_KEY: &str = "question";

/// Sets the delegate, asks for authorization and returns what posts one notification, or
/// `None` outside an app bundle, where notifications are off.
///
/// Called from `setup`, on the main thread, before the engine can ask a Question.
pub(super) fn start(app: &AppHandle) -> Option<impl Fn(&Notice) + Send + Sync + 'static> {
    if !runs_from_app_bundle() {
        log::info!("not running from an app bundle: notifications are off");
        return None;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let delegate = Delegate::new(app.clone());
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center holds its delegate weakly: the app's state keeps it alive until exit.
    // `start` runs once, from `setup`, so nothing is managed yet; were one already, the new
    // delegate would be dropped and the center's weak reference would go nil.
    if !app.manage(delegate) {
        log::warn!("a notification delegate was already kept: clicks may not show the window");
    }
    request_authorization(&center);
    Some(post)
}

/// Whether the process runs from an app bundle, where `UNUserNotificationCenter` works (see
/// [`super::is_app_bundle`]).
fn runs_from_app_bundle() -> bool {
    let bundle = NSBundle::mainBundle();
    let identifier = bundle
        .bundleIdentifier()
        .map(|identifier| identifier.to_string());
    is_app_bundle(
        identifier.as_deref(),
        Path::new(&bundle.bundlePath().to_string()),
    )
}

/// Asks for alert and sound once. The answer arrives on a background queue: granted is
/// logged at info, denied or an error at warn.
fn request_authorization(center: &UNUserNotificationCenter) {
    let handler = RcBlock::new(|granted: Bool, error: *mut NSError| {
        // SAFETY: the framework passes null or a valid `NSError` that lives for this call.
        match unsafe { error.as_ref() } {
            Some(error) => log::warn!(
                "could not ask to show notifications: {}",
                error.localizedDescription()
            ),
            None if granted.as_bool() => log::info!("notifications are allowed"),
            None => log::warn!(
                "notifications are not allowed: turn them on for Jarvis in System Settings"
            ),
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &handler,
    );
}

/// Posts one notification with the notice's title, its Question's id in `userInfo`, and the
/// default sound. Called from the notifier's task, off the main thread: the pool drains what
/// the calls autorelease.
fn post(notice: &Notice) {
    autoreleasepool(|_| {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notice.title));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let user_info = NSDictionary::<NSString, NSString>::from_slices(
            &[&*NSString::from_str(QUESTION_KEY)],
            &[&*NSString::from_str(notice.question.as_str())],
        );
        // SAFETY: `userInfo` takes a property-list dictionary; string keys and values are
        // property-list types, and the cast only widens the generics to the binding's own.
        unsafe { content.setUserInfo(user_info.cast_unchecked::<AnyObject, AnyObject>()) };
        // A fresh id each time: a request with an id already delivered replaces that one.
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSUUID::UUID().UUIDString(),
            &content,
            None,
        );
        let title = notice.title.clone();
        let handler = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: the framework passes null or a valid `NSError` that lives for this call.
            if let Some(error) = unsafe { error.as_ref() } {
                log::warn!(
                    "could not show a notification ({title}): {}",
                    error.localizedDescription()
                );
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&handler));
    });
}

define_class!(
    // SAFETY:
    // - NSObject has no subclassing requirements.
    // - `Delegate` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "JarvisNotificationDelegate"]
    #[ivars = AppHandle]
    struct Delegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: `UNUserNotificationCenterDelegate` has no safety requirements, and each
    // signature below is the binding's (objc2-user-notifications 0.3.2).
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// A notification while Jarvis is the active app: show it anyway, as a banner, in
        /// the list and with its sound.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion_handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            // `Banner` and `List` exist from macOS 11 (the deprecated `Alert` before);
            // `bundle.macOS.minimumSystemVersion` is "11.3", for WKWebView's download check.
            completion_handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        /// A click on the notification (the default action) shows and focuses the main
        /// window, as the plugin's `tap` does elsewhere, then hands the Question its
        /// `userInfo` names to the HUD (`super::on_click`). The window work runs on the main
        /// thread. The completion handler is always called.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion_handler: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: a constant of the UserNotifications framework, which the binding links,
            // so it is set before any code here runs.
            let default_action: &NSString = unsafe { UNNotificationDefaultActionIdentifier };
            if *response.actionIdentifier() == *default_action {
                let question = question_of(response);
                let app = self.ivars().clone();
                if let Err(error) = self
                    .ivars()
                    .run_on_main_thread(move || on_click(&app, question))
                {
                    log::warn!("could not show the window for a notification: {error}");
                }
            }
            completion_handler.call(());
        }
    }
);

/// The Question a clicked notification's `userInfo` names under [`QUESTION_KEY`], when it is a
/// string that is a Question id; a notification posted before this layer carried one names
/// none, and its click shows the window only.
fn question_of(response: &UNNotificationResponse) -> Option<QuestionId> {
    let user_info = response.notification().request().content().userInfo();
    let value = user_info.objectForKey(&NSString::from_str(QUESTION_KEY))?;
    let text = value.downcast::<NSString>().ok()?.to_string();
    QuestionId::new(text).ok()
}

impl Delegate {
    fn new(app: AppHandle) -> Retained<Self> {
        let this = Self::alloc().set_ivars(app);
        // SAFETY: `init` is NSObject's designated initializer, and the ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}
