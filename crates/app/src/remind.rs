//! The remind popup: text selected in any app becomes a task with a
//! reminder. Opened by the global shortcut, or with Cmd+R on a note.

use crate::AppStore;
use crate::input::{InputEvent, TextInput};
use crate::system;
use crate::theme::Theme;
use crate::ui::{self, SNOOZE};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, DisplayId, Entity, Focusable, Global, KeyBinding,
    KeyDownEvent, LineFragment, SharedString, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, actions, div, font, point, prelude::*, px, relative, size,
};
use jiff::ZonedDateTime;
use nudge_core::{Author, NewTask, Title, describe, parse_when};
use std::sync::atomic::{AtomicBool, Ordering};

actions!(remind, [SwapTitle]);

pub fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("tab", SwapTitle, Some("Remind"))]
}

const WIDTH: f32 = 520.;
const QUOTE_SIZE: f32 = 13.;
const QUOTE_LINE: f32 = 19.;
const MAX_QUOTE_LINES: usize = 3;
/// Everything but the quote: its padding, the time box, the chips and the footer.
const CHROME_HEIGHT: f32 = 24. + 42. + 52. + 42.;
/// A task title cut from a long selection stops at a word before this many characters.
const MAX_TITLE: usize = 120;

/// The global shortcut: copies the selection in the app in front, then opens
/// the popup with it.
pub fn on_hotkey(cx: &mut App) {
    // Asked once per launch. macOS shows its own prompt only the first time anyway.
    static ASKED: AtomicBool = AtomicBool::new(false);
    let was_active = system::app_is_active();
    if !system::accessibility_allowed() && !ASKED.swap(true, Ordering::Relaxed) {
        system::ask_accessibility();
    }
    cx.spawn(async move |cx| {
        let selection = cx
            .background_spawn(async { system::grab_selection() })
            .await
            .unwrap_or_default();
        cx.update(|cx| open(&selection, !was_active, cx));
    })
    .detach();
}

/// The open popup, so a second press replaces it.
struct Open(AnyWindowHandle);

impl Global for Open {}

/// Opens the popup on the display under the pointer. With `hide_after`, Nudge
/// hides when it closes so focus goes back to the app the user was in.
pub fn open(selection: &str, hide_after: bool, cx: &mut App) {
    if let Some(Open(old)) = cx.try_global::<Open>().map(|open| Open(open.0)) {
        old.update(cx, |_, window, _| window.remove_window()).ok();
    }
    let selection = selection.trim().to_owned();
    let display = system::display_under_pointer()
        .map(|id| DisplayId::new(id.into()))
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display());
    let rows = if selection.is_empty() {
        1
    } else {
        quote_rows(&selection, cx)
    };
    let height = CHROME_HEIGHT + QUOTE_LINE * rows as f32;
    let area = display.as_ref().map(|d| d.bounds().size);
    let origin = area.map_or(point(px(0.), px(0.)), |area| {
        point((area.width - px(WIDTH)) / 2., area.height / 4.)
    });

    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                origin,
                size(px(WIDTH), px(height)),
            ))),
            titlebar: None,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: display.map(|d| d.id()),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        move |window, cx| cx.new(|cx| RemindPopup::new(selection, rows, hide_after, window, cx)),
    );
    cx.spawn(async move |cx| match opened.await {
        Ok(handle) => cx.update(|cx| {
            cx.set_global(Open(handle.into()));
            cx.activate(true);
        }),
        Err(e) => eprintln!("nudge: cannot open the remind popup: {e}"),
    })
    .detach();
}

/// How many lines the quote takes at the popup's width, at most three.
fn quote_rows(selection: &str, cx: &App) -> usize {
    let width = px(WIDTH - 32. - 12.);
    let mut wrapper = cx
        .text_system()
        .line_wrapper(font(".SystemUIFont"), px(QUOTE_SIZE));
    let mut rows = 0;
    for line in selection.lines() {
        let fragments = [LineFragment::text(line)];
        rows += 1 + wrapper
            .wrap_line(&fragments, width, gpui::IndentAdjustment::NoIndent)
            .count();
        if rows >= MAX_QUOTE_LINES {
            return MAX_QUOTE_LINES;
        }
    }
    rows.max(1)
}

/// The first line of a selection, cut at a word to at most [`MAX_TITLE`]
/// characters.
fn title_from_selection(selection: &str) -> String {
    let line = selection
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if line.chars().count() <= MAX_TITLE {
        return line.to_owned();
    }
    let limit = line
        .char_indices()
        .nth(MAX_TITLE)
        .map_or(line.len(), |(at, _)| at);
    let cut = &line[..limit];
    // Back to the last space, unless the first word alone is too long.
    let cut = cut
        .rfind(char::is_whitespace)
        .map_or(cut, |space| &cut[..space]);
    cut.trim_end().to_owned()
}

pub struct RemindPopup {
    selection: String,
    /// Lines the quote gets. The window is sized for them.
    quote_rows: usize,
    /// The title box is showing in place of the quote.
    editing_title: bool,
    title: Entity<TextInput>,
    when: Entity<TextInput>,
    preview: Option<ZonedDateTime>,
    error: Option<SharedString>,
    hide_after: bool,
}

impl RemindPopup {
    fn new(
        selection: String,
        quote_rows: usize,
        hide_after: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| TextInput::new("What to be reminded about", cx));
        let when = cx.new(|cx| TextInput::new("in 30m, 3pm, tomorrow 9am", cx));
        cx.subscribe_in(&title, window, Self::on_input_event)
            .detach();
        cx.subscribe_in(&when, window, Self::on_input_event)
            .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.close(window, cx);
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();

        let editing_title = selection.is_empty();
        let focus = if editing_title { &title } else { &when };
        window.focus(&focus.focus_handle(cx), cx);
        Self {
            selection,
            quote_rows,
            editing_title,
            title,
            when,
            preview: None,
            error: None,
            hide_after,
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.remove_window();
        if self.hide_after {
            cx.hide();
        }
    }

    fn swap_title(&mut self, _: &SwapTitle, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        self.editing_title = !self.editing_title;
        if self.editing_title {
            if self.title.read(cx).text().is_empty() {
                let text = title_from_selection(&self.selection);
                self.title
                    .update(cx, |input, cx| input.set_text(text, window, cx));
            }
            window.focus(&self.title.focus_handle(cx), cx);
        } else {
            window.focus(&self.when.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed if *input == self.when => {
                let text = input.read(cx).text().to_owned();
                self.preview = parse_when(&text, &ZonedDateTime::now());
                let color = Theme::for_appearance(window.appearance()).info;
                let highlight = self.preview.is_some().then_some((0..text.len(), color));
                input.update(cx, |input, cx| input.set_highlight(highlight, cx));
                self.error = None;
                cx.notify();
            }
            InputEvent::Changed => {}
            InputEvent::Submit | InputEvent::SubmitOpen => {
                let phrase = self.when.read(cx).text().trim().to_owned();
                self.save(&phrase, window, cx);
            }
            InputEvent::Cancel => self.close(window, cx),
        }
    }

    /// With the time box empty, 1 to 4 pick a preset and save at once.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.when.read(cx).text().is_empty()
            || !self.when.focus_handle(cx).is_focused(window)
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if let Some((_, _, phrase)) = SNOOZE.iter().find(|(k, _, _)| *k == key) {
            cx.stop_propagation();
            self.save(phrase, window, cx);
        }
    }

    fn save(&mut self, phrase: &str, window: &mut Window, cx: &mut Context<Self>) {
        if phrase.is_empty() {
            self.error = Some("Type a time, or press 1 to 4".into());
            cx.notify();
            return;
        }
        let Some(at) = parse_when(phrase, &ZonedDateTime::now()) else {
            self.error = Some(format!("Couldn't read \"{phrase}\" as a time").into());
            cx.notify();
            return;
        };
        let raw = if self.editing_title {
            self.title.read(cx).text().to_owned()
        } else {
            title_from_selection(&self.selection)
        };
        let Ok(title) = Title::parse(&raw) else {
            self.error = Some("Add what to be reminded about".into());
            cx.notify();
            return;
        };
        let notes = if self.selection != title.as_str() {
            self.selection.clone()
        } else {
            String::new()
        };
        let task = NewTask {
            title,
            notes,
            remind_at: Some(at.timestamp()),
            author: Author::You,
            steps: Vec::new(),
        };
        match cx.global::<AppStore>().0.add(task) {
            Ok(_) => self.close(window, cx),
            Err(e) => {
                self.error = Some(e.to_string().into());
                cx.notify();
            }
        }
    }
}

impl Render for RemindPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let now = ZonedDateTime::now();
        let block_height = px(QUOTE_LINE * self.quote_rows as f32);
        let top = if self.editing_title {
            div()
                .h(block_height)
                .px(px(2.))
                .overflow_hidden()
                .child(self.title.clone())
                .into_any_element()
        } else {
            div()
                .h(block_height)
                .pl(px(10.))
                .border_l_2()
                .border_color(theme.border)
                .text_size(px(QUOTE_SIZE))
                .line_height(px(QUOTE_LINE))
                .text_color(theme.muted_foreground)
                .overflow_hidden()
                .text_ellipsis()
                .line_clamp(self.quote_rows)
                .child(self.selection.clone())
                .into_any_element()
        };

        let chips = SNOOZE.iter().map(|&(key, label, phrase)| {
            ui::chip(key, label, theme)
                .id(SharedString::from(format!("preset-{key}")))
                .on_click(cx.listener(move |this, _, window, cx| this.save(phrase, window, cx)))
        });
        let hints = [("⏎", "remind me"), ("⇥", "edit title"), ("esc", "cancel")];
        let footer = match &self.error {
            Some(error) => ui::footer(ui::Notice::Error(error), theme),
            None => ui::footer(ui::Notice::Hints(hints.to_vec()), theme),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .key_context("Remind")
            .on_action(cx.listener(Self::swap_title))
            .capture_key_down(cx.listener(Self::on_key_down))
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(".SystemUIFont")
            .text_size(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .child(top),
            )
            .child(
                div()
                    .flex_none()
                    .mx(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if self.editing_title {
                        theme.border
                    } else {
                        theme.ring
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(theme.muted_foreground)
                            .child("Remind me"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .line_height(relative(1.3))
                            .child(self.when.clone()),
                    )
                    .when_some(self.preview.as_ref(), |el, at| {
                        el.child(ui::time_pill(describe(at.timestamp(), &now), theme))
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(6.))
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(12.))
                    .children(chips),
            )
            .child(div().flex_1())
            .child(footer.py(px(10.)).px(px(16.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_first_line_is_the_title() {
        assert_eq!(
            title_from_selection("\n  Send the NDA  \nWe need it for legal."),
            "Send the NDA"
        );
    }

    #[test]
    fn a_long_line_is_cut_at_a_word() {
        let long = "word ".repeat(40);
        let title = title_from_selection(&long);
        assert!(title.chars().count() <= MAX_TITLE);
        assert!(title.ends_with("word"));
        assert_eq!(title, "word ".repeat(24).trim_end());
    }

    #[test]
    fn one_huge_word_is_cut_hard() {
        let title = title_from_selection(&"é".repeat(300));
        assert_eq!(title.chars().count(), MAX_TITLE);
    }
}
