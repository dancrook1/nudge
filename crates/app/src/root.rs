//! The main window: a transparent title bar with the Tasks and Notes tabs,
//! and the tab on show.

use crate::notes::NotesView;
use crate::theme::Theme;
use crate::view::NudgeView;
use gpui::{
    App, Bounds, ClickEvent, Context, Entity, Focusable, Global, KeyBinding, MouseButton, Task,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, actions, div, point,
    prelude::*, px, size,
};
use nudge_core::{NoteId, Store};

actions!(root, [ShowTasks, ShowNotes, CloseWindow]);

pub fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-1", ShowTasks, None),
        KeyBinding::new("cmd-2", ShowNotes, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Tasks,
    Notes,
}

pub struct Root {
    tab: Tab,
    tasks: Entity<NudgeView>,
    notes: Entity<NotesView>,
}

/// The one main window, so a capture can bring it back and land in it.
struct MainWindow(WindowHandle<Root>);

impl Global for MainWindow {}

/// Runs `f` on the main window, opening it first if it was closed.
pub fn with_main_window(
    cx: &mut App,
    f: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) + 'static,
) {
    if let Some(handle) = cx.try_global::<MainWindow>().map(|main| main.0)
        && cx
            .windows()
            .iter()
            .any(|w| w.window_id() == handle.window_id())
    {
        handle.update(cx, f).ok();
        return;
    }
    let Some(opening) = open(cx) else {
        return;
    };
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => cx.update(|cx| {
            cx.set_global(MainWindow(handle));
            handle.update(cx, f).ok();
        }),
        Err(e) => eprintln!("nudge: cannot open the window: {e}"),
    })
    .detach();
}

/// Brings the main window to the front, opening it if needed.
pub fn show(cx: &mut App) {
    with_main_window(cx, |_, window, _| window.activate_window());
    cx.activate(true);
}

/// Opens a note in the main window, on the Notes tab.
pub fn show_note(id: NoteId, select_title: bool, cx: &mut App) {
    with_main_window(cx, move |root, window, cx| {
        root.tab = Tab::Notes;
        root.notes.update(cx, |notes, cx| {
            notes.open_note(id, select_title, window, cx)
        });
        window.activate_window();
        cx.notify();
    });
    cx.activate(true);
}

fn open(cx: &mut App) -> Option<Task<gpui::Result<WindowHandle<Root>>>> {
    let stores = Store::open_default().and_then(|tasks| Ok((tasks, Store::open_default()?)));
    let (task_store, note_store) = match stores {
        Ok(stores) => stores,
        Err(e) => {
            eprintln!("nudge: {e}");
            return None;
        }
    };
    let bounds = Bounds::centered(None, size(px(600.), px(640.)), cx);
    Some(cx.open_window(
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
        |window, cx| {
            cx.new(|cx| {
                cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                    .detach();
                Root {
                    tab: Tab::Tasks,
                    tasks: cx.new(|cx| NudgeView::new(task_store, window, cx)),
                    notes: cx.new(|cx| NotesView::new(note_store, window, cx)),
                }
            })
        },
    ))
}

impl Root {
    fn select(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        let focus = match tab {
            Tab::Tasks => self.tasks.focus_handle(cx),
            Tab::Notes => self.notes.focus_handle(cx),
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn tab_button(
        &self,
        tab: Tab,
        label: &'static str,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.tab == tab;
        div()
            .id(label)
            .px(px(10.))
            .py(px(3.))
            .rounded(px(6.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .when(on, |el| el.bg(theme.muted).text_color(theme.foreground))
            .when(!on, |el| {
                el.text_color(theme.muted_foreground)
                    .hover(|el| el.text_color(theme.foreground))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(tab, window, cx);
            }))
            .child(label)
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let body = match self.tab {
            Tab::Tasks => self.tasks.clone().into_any_element(),
            Tab::Notes => self.notes.clone().into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(".SystemUIFont")
            .text_size(px(14.))
            .on_action(
                cx.listener(|this, _: &ShowTasks, window, cx| this.select(Tab::Tasks, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowNotes, window, cx| this.select(Tab::Notes, window, cx)),
            )
            // The app keeps running after this, so reminders still fire.
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .child(
                // Transparent title bar: drag the window from here.
                div()
                    .id("titlebar")
                    .h(px(38.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(px(14.))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(
                        div()
                            .flex()
                            .gap(px(2.))
                            .text_size(px(12.))
                            // Clicking a tab must not start a window drag.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(self.tab_button(Tab::Tasks, "Tasks", theme, cx))
                            .child(self.tab_button(Tab::Notes, "Notes", theme, cx)),
                    ),
            )
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
    }
}
