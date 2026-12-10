//! Neutral palette in the shadcn/ui and Vercel Geist style: greys do the work,
//! blue marks a parsed time, red marks overdue.

use gpui::{Hsla, WindowAppearance, rgb};

#[derive(Clone, Copy)]
pub struct Theme {
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub border: Hsla,
    /// Selected row and hover.
    pub accent: Hsla,
    /// Focused input border.
    pub ring: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub destructive: Hsla,
    pub info: Hsla,
    pub info_surface: Hsla,
}

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    fn light() -> Self {
        Self {
            background: rgb(0xFFFFFF).into(),
            foreground: rgb(0x0A0A0A).into(),
            card: rgb(0xFFFFFF).into(),
            muted: rgb(0xF5F5F5).into(),
            muted_foreground: rgb(0x737373).into(),
            border: rgb(0xE5E5E5).into(),
            accent: rgb(0xF5F5F5).into(),
            ring: rgb(0xA3A3A3).into(),
            primary: rgb(0x171717).into(),
            primary_foreground: rgb(0xFAFAFA).into(),
            destructive: rgb(0xDC2626).into(),
            info: rgb(0x0068D6).into(),
            info_surface: rgb(0xEBF5FF).into(),
        }
    }

    fn dark() -> Self {
        Self {
            background: rgb(0x0A0A0A).into(),
            foreground: rgb(0xFAFAFA).into(),
            card: rgb(0x111111).into(),
            muted: rgb(0x1C1C1C).into(),
            muted_foreground: rgb(0xA1A1A1).into(),
            border: rgb(0x262626).into(),
            accent: rgb(0x1C1C1C).into(),
            ring: rgb(0x525252).into(),
            primary: rgb(0xFAFAFA).into(),
            primary_foreground: rgb(0x0A0A0A).into(),
            destructive: rgb(0xFF6166).into(),
            info: rgb(0x52A8FF).into(),
            info_surface: rgb(0x0F2540).into(),
        }
    }
}
