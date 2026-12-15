//! Small pieces of UI the tasks list, notes, settings and the remind popup share.

use crate::theme::{MONO, SANS, Theme};
use gpui::{Div, FontWeight, SharedString, div, prelude::*, px};

/// List footers show this many keys until "?" asks for the rest.
pub const HINTS_SHOWN: usize = 4;

/// Key, label, phrase handed to the time parser.
pub const SNOOZE: [(&str, &str, &str); 4] = [
    ("1", "15m", "in 15m"),
    ("2", "1h", "in 1h"),
    ("3", "3h", "in 3h"),
    ("4", "Tomorrow", "tomorrow"),
];

/// The root of every window: ground, Inter, white ink.
pub fn window_root(theme: Theme) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.ground)
        .text_color(theme.ink)
        .font_family(SANS)
        .text_size(px(14.))
}

/// A key, in mono on a raised chip.
pub fn kbd(key: &str, theme: Theme) -> Div {
    div()
        .px(px(5.))
        .rounded(px(4.))
        .bg(theme.raised)
        .text_color(theme.ink_code)
        .font_family(MONO)
        .text_size(px(11.))
        .child(key.to_owned())
}

/// What the footer says: an error, the undo offer after a delete, or keys.
pub enum Notice<'a> {
    Error(&'a SharedString),
    Deleted(&'a str),
    Hints(Vec<(&'a str, &'a str)>),
}

pub fn footer(notice: Notice<'_>, theme: Theme) -> Div {
    let footer = div()
        .flex()
        .flex_wrap()
        .gap(px(14.))
        .px(px(20.))
        .py(px(12.))
        .text_size(px(12.))
        .text_color(theme.ink_soft);
    match notice {
        Notice::Error(error) => footer.child(div().text_color(theme.late).child(error.clone())),
        Notice::Deleted(title) => footer.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(format!("Deleted \"{title}\"")),
                )
                .child(div().flex_none().ml(px(10.)).child(kbd("⌘Z", theme)))
                .child(div().flex_none().child("undo")),
        ),
        Notice::Hints(hints) => footer.children(hints.into_iter().map(|(key, label)| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(kbd(key, theme))
                .child(label.to_owned())
        })),
    }
}

/// `hints` cut to [`HINTS_SHOWN`] with "? more" or "? less" added when long.
pub fn fold_hints<'a>(hints: &'a [(&'a str, &'a str)], all: bool) -> Vec<(&'a str, &'a str)> {
    let toggle = match (hints.len() > HINTS_SHOWN, all) {
        (false, _) => None,
        (true, false) => Some(("?", "more")),
        (true, true) => Some(("?", "less")),
    };
    let shown = if all { hints.len() } else { HINTS_SHOWN };
    hints.iter().copied().take(shown).chain(toggle).collect()
}

/// A section label inside a list panel, such as "Today".
pub fn section_label(label: &'static str, theme: Theme) -> Div {
    div()
        .flex_none()
        .px(px(20.))
        .pt(px(14.))
        .pb(px(4.))
        .text_size(px(12.))
        .text_color(theme.ink_soft)
        .child(label)
}

/// The secondary action: an outlined pill that lifts to raised on hover.
pub fn ghost_pill(theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .py(px(4.))
        .rounded_full()
        .border_1()
        .border_color(theme.line_strong)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|el| el.bg(theme.raised))
}

/// A key and what it does, as in the snooze strip.
pub fn chip(key: &str, label: &str, theme: Theme) -> Div {
    ghost_pill(theme)
        .child(
            div()
                .font_family(MONO)
                .font_weight(FontWeight::NORMAL)
                .text_size(px(11.))
                .text_color(theme.ink_faint)
                .child(key.to_owned()),
        )
        .child(label.to_owned())
}

/// When a typed time lands: mono on raised with a line-strong edge.
pub fn time_chip(label: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(8.))
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line_strong)
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(theme.ink_code)
        .child(label.into())
}

/// Cards, panels and lists sit on this.
pub fn panel(theme: Theme) -> Div {
    div()
        .rounded(px(12.))
        .bg(theme.panel)
        .border_1()
        .border_color(theme.line)
        .overflow_hidden()
}
