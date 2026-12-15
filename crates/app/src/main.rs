mod hotkeys;
mod input;
mod system;
mod theme;
mod view;

use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, SystemNotification, SystemNotificationAction,
    TitlebarOptions, WindowBounds, WindowOptions, actions, point, prelude::*, px, size,
};
use gpui_platform::application;
use jiff::{Timestamp, ZonedDateTime};
use nudge_core::{Author, Edit, Store, Task, TaskId, parse_when};
use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use view::NudgeView;

actions!(nudge_app, [Quit]);

const APP_ID: &str = "app.nudge.Nudge";
const TAG_PREFIX: &str = "task-";

fn main() {
    let app = application();
    // Clicking the Dock icon brings the window back after it was closed.
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_window(cx);
        }
    });
    app.run(|cx: &mut App| {
        cx.set_app_identity(APP_ID, "Nudge");
        cx.bind_keys(input::bindings());
        cx.bind_keys(view::bindings());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", view::CloseWindow, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.set_menus([Menu::new("Nudge").items([
            MenuItem::action("Close Window", view::CloseWindow),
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
        start_reminders(store, cx);
        open_window(cx);
        cx.activate(true);
    });
}

fn open_window(cx: &mut App) {
    let store = match Store::open_default() {
        Ok(store) => store,
        Err(e) => {
            eprintln!("nudge: {e}");
            return;
        }
    };
    let bounds = Bounds::centered(None, size(px(600.), px(640.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Nudge".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(13.))),
            }),
            window_min_size: Some(size(px(380.), px(320.))),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| NudgeView::new(store, window, cx)),
    )
    .detach_and_log_err(cx);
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
                if cx.windows().is_empty() {
                    open_window(cx);
                }
                cx.activate(true);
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
