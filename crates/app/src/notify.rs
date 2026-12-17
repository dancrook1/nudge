//! Posts reminder notifications with UNUserNotificationCenter.
//!
//! GPUI's notifications cannot play a sound, so Nudge posts its own. GPUI's
//! delegate, installed by `on_system_notification_response`, still reports
//! clicks and actions: it reads the request identifier as the tag and the
//! action identifier as the action id.

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationRequest, UNNotificationSound, UNUserNotificationCenter,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Sender, channel},
};

const CATEGORY: &str = "reminder";
pub const DONE: &str = "done";
pub const SNOOZE: &str = "snooze";

pub struct Reminder {
    /// The request identifier. A newer reminder with the same tag replaces the old one.
    pub tag: String,
    pub title: String,
    pub body: String,
}

pub struct Notifier {
    /// `None` outside an app bundle, where UserNotifications aborts.
    posts: Option<Sender<Reminder>>,
    answered: Arc<AtomicBool>,
}

impl Notifier {
    /// Asks for permission at launch. Asking with the first reminder would
    /// lose it: macOS drops that one while the prompt is open.
    pub fn start() -> Self {
        let answered = Arc::new(AtomicBool::new(false));
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            answered.store(true, Ordering::Relaxed);
            return Self {
                posts: None,
                answered,
            };
        }
        let (posts, pending) = channel::<Reminder>();
        let flag = answered.clone();
        // Center calls can wait on the notification service, so one thread
        // owns the center and the UI thread never blocks on it.
        std::thread::spawn(move || {
            let center = autoreleasepool(|_| {
                let center = UNUserNotificationCenter::currentNotificationCenter();
                let completion = RcBlock::new(move |_: Bool, _: *mut NSError| {
                    flag.store(true, Ordering::Relaxed);
                });
                center.requestAuthorizationWithOptions_completionHandler(
                    UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                    &completion,
                );
                center.setNotificationCategories(&NSSet::from_retained_slice(&[category()]));
                center
            });
            for reminder in pending {
                autoreleasepool(|_| post(&center, reminder));
            }
        });
        Self {
            posts: Some(posts),
            answered,
        }
    }

    /// The user has answered the permission prompt, or there is none.
    pub fn ready(&self) -> bool {
        self.answered.load(Ordering::Relaxed)
    }

    pub fn post(&self, reminder: Reminder) {
        if let Some(posts) = &self.posts {
            posts.send(reminder).ok();
        }
    }
}

fn category() -> objc2::rc::Retained<UNNotificationCategory> {
    let action = |id: &str, label: &str| {
        UNNotificationAction::actionWithIdentifier_title_options(
            &NSString::from_str(id),
            &NSString::from_str(label),
            UNNotificationActionOptions::empty(),
        )
    };
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(CATEGORY),
        &NSArray::from_retained_slice(&[action(DONE, "Done"), action(SNOOZE, "Snooze 15m")]),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    )
}

fn post(center: &UNUserNotificationCenter, reminder: Reminder) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&reminder.title));
    content.setBody(&NSString::from_str(&reminder.body));
    content.setCategoryIdentifier(&NSString::from_str(CATEGORY));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    // A nil trigger delivers at once.
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&reminder.tag),
        &content,
        None,
    );
    let completion = RcBlock::new(|error: *mut NSError| {
        // SAFETY: when non-null, `error` is a valid NSError for the call.
        if let Some(error) = unsafe { error.as_ref() } {
            eprintln!(
                "nudge: posting a reminder failed: {}",
                error.localizedDescription()
            );
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&completion));
}
