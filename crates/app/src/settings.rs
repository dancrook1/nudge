//! The settings window: the three shortcuts that work in any app, and the
//! two macOS permissions they need.

use crate::AppStore;
use crate::hotkeys::{self, Combo, Refusal};
use crate::root::CloseWindow;
use crate::system::{self, Pane};
use crate::theme::{MONO, SANS, Theme};
use crate::ui;
use gpui::{
    AnyWindowHandle, App, Bounds, BoxShadow, ClickEvent, Context, Div, FocusHandle, FontWeight,
    Global, KeyBinding, Keystroke, MouseButton, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, actions, div, point, prelude::*, px, size,
};
use nudge_core::{Hotkey, Store};
use std::{rc::Rc, time::Duration};

actions!(settings, [OpenSettings]);

pub fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("cmd-,", OpenSettings, None)]
}

const WIDTH: f32 = 460.;
const HEIGHT: f32 = 436.;

struct SettingsWindow(WindowHandle<SettingsView>);

impl Global for SettingsWindow {}

/// Brings the settings window forward, opening it if needed.
pub fn show(cx: &mut App) {
    cx.activate(true);
    if let Some(handle) = cx.try_global::<SettingsWindow>().map(|open| open.0)
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let Some(store) = cx.try_global::<AppStore>().map(|store| store.0.clone()) else {
        return;
    };
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Settings".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(13.))),
            }),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| SettingsView::new(store, window, cx)),
    );
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => cx.update(|cx| cx.set_global(SettingsWindow(handle))),
        Err(e) => eprintln!("nudge: cannot open settings: {e}"),
    })
    .detach();
}

/// What a shortcut's key box shows.
enum KeyBox {
    Recording,
    Keys(String),
    Off,
    /// Keys that can't be used, and why, in place of the description.
    Problem {
        keys: String,
        message: String,
    },
}

struct SettingsView {
    store: Rc<Store>,
    focus: FocusHandle,
    recording: Option<Hotkey>,
    /// The last combo refused while recording, shown until the next change.
    refused: Option<(Hotkey, Combo, Refusal)>,
    screen_recording: bool,
    accessibility: bool,
    _intercept: Subscription,
}

impl SettingsView {
    fn new(store: Rc<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.stop_recording(cx);
            }
        })
        .detach();
        // Closing the window mid-recording must turn the shortcuts back on.
        cx.on_release(|this, cx| {
            if this.recording.is_some() {
                hotkeys::sync(&this.store, cx);
            }
        })
        .detach();

        // Interceptors run before key bindings, so a recorded ⌘W or ⌘, is
        // taken as the new shortcut instead of closing or reopening this window.
        let this = cx.entity().downgrade();
        let settings_window: AnyWindowHandle = window.window_handle();
        let intercept = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != settings_window {
                return;
            }
            let used = this
                .update(cx, |this, cx| this.record(&event.keystroke, cx))
                .unwrap_or(false);
            if used {
                cx.stop_propagation();
            }
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this
                    .update(cx, |view, cx| view.check_permissions(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        Self {
            store,
            focus,
            recording: None,
            refused: None,
            screen_recording: system::screen_recording_allowed(),
            accessibility: system::accessibility_allowed(),
            _intercept: intercept,
        }
    }

    fn check_permissions(&mut self, cx: &mut Context<Self>) {
        let now = (
            system::screen_recording_allowed(),
            system::accessibility_allowed(),
        );
        if now != (self.screen_recording, self.accessibility) {
            (self.screen_recording, self.accessibility) = now;
            cx.notify();
        }
    }

    fn start_recording(&mut self, hotkey: Hotkey, cx: &mut Context<Self>) {
        // Paused so pressing a shortcut's current keys records them instead of firing it.
        hotkeys::pause(cx);
        self.recording = Some(hotkey);
        self.refused = None;
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            hotkeys::sync(&self.store, cx);
            cx.notify();
        }
    }

    /// Takes a keystroke while a key box is recording. Returns whether it was used.
    fn record(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(hotkey) = self.recording else {
            return false;
        };
        if keystroke.is_modifier_key() {
            return true;
        }
        let bare = !keystroke.modifiers.modified();
        match keystroke.key.as_str() {
            "escape" if bare => {}
            "backspace" if bare => self.set(hotkey, None),
            _ => {
                let combo = Combo::from_keystroke(keystroke);
                let others: Vec<(Hotkey, Combo)> = Hotkey::ALL
                    .into_iter()
                    .filter_map(|h| Some((h, hotkeys::current(&self.store, h)?)))
                    .collect();
                match hotkeys::check(&combo, hotkey, &others) {
                    Ok(()) => self.set(hotkey, Some(&combo.to_string())),
                    Err(refusal) => self.refused = Some((hotkey, combo, refusal)),
                }
            }
        }
        self.stop_recording(cx);
        true
    }

    fn set(&self, hotkey: Hotkey, keys: Option<&str>) {
        if let Err(e) = self.store.set_binding(hotkey, keys) {
            eprintln!("nudge: saving the {} shortcut failed: {e}", hotkey.as_str());
        }
    }

    fn clear(&mut self, hotkey: Hotkey, cx: &mut Context<Self>) {
        self.set(hotkey, None);
        self.refused = None;
        hotkeys::sync(&self.store, cx);
        cx.notify();
    }

    fn key_box(&self, hotkey: Hotkey, cx: &App) -> KeyBox {
        if self.recording == Some(hotkey) {
            return KeyBox::Recording;
        }
        if let Some((_, combo, refusal)) = self.refused.as_ref().filter(|(h, ..)| *h == hotkey) {
            return KeyBox::Problem {
                keys: combo.glyphs(),
                message: refusal.message(combo),
            };
        }
        match hotkeys::current(&self.store, hotkey) {
            None => KeyBox::Off,
            Some(combo) if hotkeys::failed(hotkey, cx) => KeyBox::Problem {
                keys: combo.glyphs(),
                message: format!("Another app uses {}", combo.glyphs()),
            },
            Some(combo) => KeyBox::Keys(combo.glyphs()),
        }
    }

    fn shortcut_row(&self, hotkey: Hotkey, theme: Theme, cx: &mut Context<Self>) -> Div {
        let info = hotkeys::info(hotkey);
        let state = self.key_box(hotkey, cx);
        let clearable = matches!(state, KeyBox::Keys(_) | KeyBox::Problem { .. })
            && hotkeys::current(&self.store, hotkey).is_some();
        let (description, description_color) = match &state {
            KeyBox::Problem { message, .. } => (message.clone(), theme.late),
            _ => (info.description.to_owned(), theme.ink_soft),
        };

        let key = div()
            .id(info.label)
            .min_w(px(96.))
            .px(px(10.))
            .py(px(5.))
            .flex()
            .justify_center()
            .rounded(px(8.))
            .border_1()
            .font_family(MONO)
            .text_size(px(12.))
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.start_recording(hotkey, cx)),
            );
        let key = match state {
            // The focus ring: 2px of white.
            KeyBox::Recording => key
                .bg(theme.raised)
                .border_color(theme.ink)
                .text_color(theme.ink)
                .font_family(SANS)
                .shadow(vec![BoxShadow {
                    color: theme.ink,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: false,
                }])
                .child("Press keys…"),
            KeyBox::Keys(keys) => key
                .bg(theme.raised)
                .border_color(theme.line_strong)
                .text_color(theme.ink_code)
                .child(keys),
            KeyBox::Off => key
                .border_color(theme.line_strong)
                .text_color(theme.ink_faint)
                .child("None"),
            KeyBox::Problem { keys, .. } => key
                .border_color(theme.late)
                .text_color(theme.late)
                .child(keys),
        };

        row()
            .child(text(info.label, description, description_color))
            .child(key)
            .child(
                div()
                    .id(hotkey.as_str())
                    .w(px(14.))
                    .text_size(px(13.))
                    .text_color(theme.ink_faint)
                    .when(clearable, |el| {
                        el.cursor_pointer()
                            .hover(|el| el.text_color(theme.ink))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.clear(hotkey, cx)
                            }))
                            .child("×")
                    }),
            )
    }
}

/// A settings row: title and meta on the left, the control on the right.
/// Rows after the first in a group get a hairline above.
fn row() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(10.))
        .min_h(px(52.))
}

fn text(label: &'static str, description: String, color: gpui::Hsla) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(color)
                .child(description),
        )
}

/// A labelled panel of rows split by hairlines.
fn group(label: &'static str, rows: impl IntoIterator<Item = Div>, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .px(px(16.))
        .child(
            div()
                .px(px(4.))
                .pt(px(12.))
                .pb(px(8.))
                .text_size(px(12.))
                .text_color(theme.ink_soft)
                .child(label),
        )
        .child(
            div()
                .rounded(px(12.))
                .bg(theme.panel)
                .border_1()
                .border_color(theme.line)
                .children(rows.into_iter().enumerate().map(|(ix, row)| {
                    row.when(ix > 0, |el| el.border_t_1().border_color(theme.line))
                })),
        )
}

fn permission_row(
    label: &'static str,
    description: &'static str,
    allowed: bool,
    pane: Pane,
    theme: Theme,
) -> Div {
    let status = if allowed {
        div()
            .text_size(px(13.))
            .text_color(theme.ink_soft)
            .child("Allowed")
            .into_any_element()
    } else {
        ui::ghost_pill(theme)
            .id(label)
            .on_click(move |_, _, _| system::open_privacy_pane(pane))
            .child("Open System Settings")
            .into_any_element()
    };
    row()
        .child(text(label, description.to_owned(), theme.ink_soft))
        .child(status)
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get();
        let accessibility = if self.accessibility {
            "To copy your selection."
        } else {
            "Without it, the clipboard is used instead."
        };
        let shortcuts: Vec<Div> = Hotkey::ALL
            .into_iter()
            .map(|hotkey| self.shortcut_row(hotkey, theme, cx))
            .collect();
        ui::window_root(theme)
            .track_focus(&self.focus)
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            // A click anywhere else ends recording. A key box click starts it again on mouse up.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.stop_recording(cx)),
            )
            .child(
                div()
                    .h(px(38.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child("Settings"),
            )
            .child(group("Shortcuts, work in any app", shortcuts, theme))
            .child(group(
                "Permissions",
                [
                    permission_row(
                        "Screen Recording",
                        "For screenshots.",
                        self.screen_recording,
                        Pane::ScreenRecording,
                        theme,
                    ),
                    permission_row(
                        "Accessibility",
                        accessibility,
                        self.accessibility,
                        Pane::Accessibility,
                        theme,
                    ),
                ],
                theme,
            ))
    }
}
