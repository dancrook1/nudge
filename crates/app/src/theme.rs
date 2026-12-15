//! The Nudge design system (`nd-` tokens in nudge-logo.pen): two greys of ink
//! on near-black, Inter for everything and Geist Mono for times, keys and ids.
//! Dark only. Colour is kept for the one state a glance must catch, a late task.

use gpui::{App, Background, Hsla, linear_color_stop, linear_gradient, rgb};
use std::borrow::Cow;

pub const SANS: &str = "Inter";
pub const MONO: &str = "Geist Mono";

/// Bundled so the app looks the same on a Mac without them installed.
pub fn load_fonts(cx: &App) {
    let fonts = [
        include_bytes!("../../../assets/fonts/Inter-Regular.ttf").as_slice(),
        include_bytes!("../../../assets/fonts/Inter-Medium.ttf").as_slice(),
        include_bytes!("../../../assets/fonts/GeistMono-Regular.ttf").as_slice(),
    ];
    if let Err(e) = cx
        .text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
    {
        eprintln!("nudge: loading fonts failed: {e}");
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    /// Every window.
    pub ground: Hsla,
    /// Cards, panels, lists.
    pub panel: Hsla,
    /// Selected row, chips, the tab track.
    pub raised: Hsla,
    /// Selected tab, the step under the cursor.
    pub selected: Hsla,
    /// Claims, the primary pill.
    pub ink: Hsla,
    /// Times and code.
    pub ink_code: Hsla,
    /// Body, follow-ups, meta.
    pub ink_soft: Hsla,
    /// Glyphs, placeholders, empty checkboxes.
    pub ink_faint: Hsla,
    /// 1px hairlines.
    pub line: Hsla,
    /// Ghost pills, chip edges, a focused input. Nothing is brighter.
    pub line_strong: Hsla,
    /// A panel with 3% white over it: the lit end of the 125° sheen.
    pub sheen: Hsla,
    /// Overdue times and errors.
    pub late: Hsla,
}

impl Theme {
    pub fn get() -> Self {
        Self {
            ground: rgb(0x090909).into(),
            panel: rgb(0x111111).into(),
            raised: rgb(0x181818).into(),
            selected: rgb(0x262626).into(),
            ink: rgb(0xFFFFFF).into(),
            ink_code: rgb(0xD8D8D8).into(),
            ink_soft: rgb(0x858585).into(),
            ink_faint: rgb(0x575757).into(),
            line: rgb(0x212121).into(),
            line_strong: rgb(0x2A2A2A).into(),
            sheen: rgb(0x181818).into(),
            late: rgb(0xFF6166).into(),
        }
    }

    /// Detail panels fade from lit at the top left into plain panel.
    pub fn panel_sheen(&self) -> Background {
        linear_gradient(
            125.,
            linear_color_stop(self.sheen, 0.),
            linear_color_stop(self.panel, 0.6),
        )
    }
}
