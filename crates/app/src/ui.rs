//! Small pieces of UI the tasks list, notes, settings and the remind popup share.

use crate::theme::Theme;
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

pub fn kbd(key: &str, theme: Theme) -> Div {
    div()
        .px(px(5.))
        .rounded(px(4.))
        .bg(theme.muted)
        .border_1()
        .border_color(theme.border)
        .text_color(theme.foreground)
        .font_family("Menlo")
        .text_size(px(10.))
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
        .px(px(22.))
        .py(px(12.))
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .text_color(theme.muted_foreground);
    match notice {
        Notice::Error(error) => {
            footer.child(div().text_color(theme.destructive).child(error.clone()))
        }
        Notice::Deleted(title) => footer.child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .min_w_0()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(format!("Deleted \"{title}\"")),
                )
                .child(div().flex_none().ml(px(11.)).child(kbd("⌘Z", theme)))
                .child(div().flex_none().child("undo")),
        ),
        Notice::Hints(hints) => footer.children(hints.into_iter().map(|(key, label)| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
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

/// A key and what it does, as in the snooze strip.
pub fn chip(key: &str, label: &str, theme: Theme) -> Div {
    div()
        .flex()
        .gap(px(4.))
        .px(px(9.))
        .py(px(4.))
        .rounded(px(6.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|el| el.bg(theme.accent))
        .child(
            div()
                .text_color(theme.muted_foreground)
                .font_weight(FontWeight::SEMIBOLD)
                .child(key.to_owned()),
        )
        .child(label.to_owned())
}

/// The blue pill showing when a typed time lands.
pub fn time_pill(label: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .px(px(8.))
        .py(px(2.))
        .rounded(px(6.))
        .font_weight(FontWeight::MEDIUM)
        .bg(theme.info_surface)
        .text_color(theme.info)
        .child(label.into())
}
