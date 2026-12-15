mod hotkeys;
mod input;
mod notes;
mod remind;
mod root;
mod settings;
mod system;
mod theme;
mod ui;
mod view;

use gpui::{
    App, Global, KeyBinding, Menu, MenuItem, SystemNotification, SystemNotificationAction, actions,
};
use gpui_platform::application;
use jiff::{Timestamp, ZonedDateTime};
use nudge_core::{Author, Edit, Hotkey, Store, Task, TaskId, parse_when};
use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use system::Capture;

actions!(nudge_app, [Quit]);

/// The app's own connection, for work done with no window open: reminders,
/// captures and shortcut settings.
pub struct AppStore(pub Rc<Store>);

impl Global for AppStore {}

const APP_ID: &str = "app.nudge.Nudge";
const TAG_PREFIX: &str = "task-";

fn main() {
    let app = application();
    // Clicking the Dock icon brings the window back after it was closed.
    app.on_reopen(root::show);
    app.run(|cx: &mut App| {
        cx.set_app_identity(APP_ID, "Nudge");
        theme::load_fonts(cx);
        cx.bind_keys(input::bindings());
        cx.bind_keys(view::bindings());
        cx.bind_keys(notes::bindings());
        cx.bind_keys(remind::bindings());
        cx.bind_keys(root::bindings());
        cx.bind_keys(settings::bindings());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &settings::OpenSettings, cx| settings::show(cx));
        cx.set_menus([Menu::new("Nudge").items([
            MenuItem::action("Settings…", settings::OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Close Window", root::CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Quit Nudge", Quit),
        ])]);

        let store = match Store::open_default() {
            Ok(store) => Rc::new(store),
            Err(e) => {
                eprintln!(
                    "nudge: cannot open {}: {e}",
                    Store::default_path().display()
                );
                cx.quit();
                return;
            }
        };
        // Deleted notes keep their files for undo until the next launch.
        if let Err(e) = store.sweep_shots() {
            eprintln!("nudge: clearing old screenshots failed: {e}");
        }
        cx.set_global(AppStore(store.clone()));
        hotkeys::start(&store, on_hotkey, cx);
        start_reminders(store, cx);
        root::show(cx);
    });
}

fn on_hotkey(hotkey: Hotkey, cx: &mut App) {
    match hotkey {
        Hotkey::CaptureArea => notes::capture(Capture::Area, cx),
        Hotkey::CaptureScreen => notes::capture(Capture::Screen, cx),
        Hotkey::RemindSelection => remind::on_hotkey(cx),
    }
}

/// Fires due reminders for as long as the app runs, window open or not.
fn start_reminders(store: Rc<Store>, cx: &mut App) {
    let firing = store.clone();
    let permission_answered = request_notification_permission();
    cx.spawn(async move |cx| {
        loop {
            if !permission_answered.load(Ordering::Relaxed) {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                continue;
            }
            match firing.take_due(Timestamp::now()) {
                Ok(due) if !due.is_empty() => cx.update(|cx| {
                    for task in &due {
                        cx.show_system_notification(notification(task));
                    }
                }),
                Ok(_) => {}
                Err(e) => eprintln!("nudge: checking reminders failed: {e}"),
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();

    cx.on_system_notification_response(move |response, cx| {
        let Some(id) = response
            .tag
            .strip_prefix(TAG_PREFIX)
            .and_then(|id| id.parse().ok())
            .map(TaskId)
        else {
            return;
        };
        let result = match response.action_id.as_deref() {
            Some("done") => store.set_done(id, true).map(drop),
            Some("snooze") => {
                let at = parse_when("in 15m", &ZonedDateTime::now()).map(|at| at.timestamp());
                store
                    .edit(
                        id,
                        Edit {
                            reminder: Some(at),
                            ..Edit::default()
                        },
                    )
                    .map(drop)
            }
            _ => {
                root::show(cx);
                Ok(())
            }
        };
        if let Err(e) = result {
            eprintln!("nudge: notification action failed: {e}");
        }
    });
}

/// GPUI asks for permission with the first banner, and macOS drops that banner
/// while the prompt is open. Asking at launch and holding reminders until the
/// user answers keeps the first reminder. Overdue tasks still show in the list.
fn request_notification_permission() -> Arc<AtomicBool> {
    use objc2_foundation::NSBundle;
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

    let answered = Arc::new(AtomicBool::new(false));
    // UserNotifications aborts outside an app bundle, where GPUI posts nothing anyway.
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        answered.store(true, Ordering::Relaxed);
        return answered;
    }
    let flag = answered.clone();
    // The call can wait on the notification service, so keep it off the UI thread.
    std::thread::spawn(move || {
        objc2::rc::autoreleasepool(|_| {
            let completion = block2::RcBlock::new(
                move |_granted: objc2::runtime::Bool, _error: *mut objc2_foundation::NSError| {
                    flag.store(true, Ordering::Relaxed);
                },
            );
            UNUserNotificationCenter::currentNotificationCenter()
                .requestAuthorizationWithOptions_completionHandler(
                    UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                    &completion,
                );
        });
    });
    answered
}

fn notification(task: &Task) -> SystemNotification {
    let body = match (&task.notes, &task.author) {
        (notes, _) if !notes.is_empty() => notes.clone(),
        (_, Author::Agent(name)) => format!("From {name}"),
        (_, Author::You) => "Reminder".to_owned(),
    };
    SystemNotification {
        tag: format!("{TAG_PREFIX}{}", task.id).into(),
        title: task.title.as_str().to_owned().into(),
        body: body.into(),
        actions: vec![
            SystemNotificationAction {
                id: "done".into(),
                label: "Done".into(),
            },
            SystemNotificationAction {
                id: "snooze".into(),
                label: "Snooze 15m".into(),
            },
        ],
    }
}
