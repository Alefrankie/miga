//! Light and dark palettes (ui_spec.md, "Theme").

use gpui::{Hsla, rgb};

/// One color per role. Field names follow the legacy palette keys.
#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: Hsla,
    pub panel: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub soft: Hsla,
    pub selection: Hsla,
    pub safe: Hsla,
    pub review: Hsla,
    pub keep: Hsla,
    pub tile_ink: Hsla,
    pub overlay_edge: Hsla,
    pub danger: Hsla,
    pub safe_soft: Hsla,
    pub review_soft: Hsla,
    pub keep_soft: Hsla,
    pub safe_ink: Hsla,
    pub review_ink: Hsla,
    pub keep_ink: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

impl Palette {
    pub fn new(dark: bool) -> Palette {
        if dark {
            Palette {
                surface: c(0x181514),
                panel: c(0x221E1C),
                ink: c(0xF4EFEA),
                muted: c(0xB4AAA2),
                line: c(0x3A3330),
                hover: c(0x2E2826),
                accent: c(0xFF7A80),
                on_accent: c(0x2A0F11),
                soft: c(0x3B2427),
                selection: c(0xF8F5F2),
                safe: c(0x2F6B4B),
                review: c(0x7A5A1E),
                keep: c(0x5C534D),
                tile_ink: c(0xF8F5F2),
                overlay_edge: c(0x95877D),
                danger: c(0xFFADB3),
                safe_soft: c(0x1E3A2B),
                review_soft: c(0x3D2F14),
                keep_soft: c(0x2E2826),
                safe_ink: c(0xA6E3BF),
                review_ink: c(0xF5D28E),
                keep_ink: c(0xD6CCC4),
            }
        } else {
            Palette {
                surface: c(0xFAF8F6),
                panel: c(0xFFFFFF),
                ink: c(0x222222),
                muted: c(0x6A6A6A),
                line: c(0xEBE7E2),
                hover: c(0xF4F0EC),
                accent: c(0xD7333F),
                on_accent: c(0xFFFFFF),
                soft: c(0xFBEDEC),
                selection: c(0x222222),
                safe: c(0x7CC49A),
                review: c(0xF2C46D),
                keep: c(0xE2DCD5),
                tile_ink: c(0x222222),
                overlay_edge: c(0x847971),
                danger: c(0xB42A35),
                safe_soft: c(0xE3F3EA),
                review_soft: c(0xFCEFD3),
                keep_soft: c(0xF1EDE8),
                safe_ink: c(0x1F5C3A),
                review_ink: c(0x6B4A0E),
                keep_ink: c(0x4A4440),
            }
        }
    }
}

impl Palette {
    /// Fill and ink of an age band, from the most recent (0) to the oldest (3). Older stands
    /// out more from the background.
    pub fn age(&self, band: usize) -> (Hsla, Hsla) {
        let light = self.surface.l > 0.5;
        match (band, light) {
            (0, true) => (c(0xEFEAE4), c(0x222222)),
            (1, true) => (c(0xCFC5BB), c(0x222222)),
            (2, true) => (c(0x7A6F67), c(0xFFFFFF)),
            (_, true) => (c(0x443E3A), c(0xFFFFFF)),
            (0, false) => (c(0x2B2523), c(0xF4EFEA)),
            (1, false) => (c(0x4A413D), c(0xF4EFEA)),
            (2, false) => (c(0x75695F), c(0xFFFFFF)),
            (_, false) => (c(0xCFC5BB), c(0x181514)),
        }
    }

    /// Fill, soft background and ink of a map state.
    pub fn state(&self, s: crate::state::State) -> (Hsla, Hsla, Hsla) {
        match s {
            crate::state::State::Safe => (self.safe, self.safe_soft, self.safe_ink),
            crate::state::State::Review => (self.review, self.review_soft, self.review_ink),
            crate::state::State::Keep => (self.keep, self.keep_soft, self.keep_ink),
        }
    }
}

/// Title bar background (Panel) and text (Ink) as 0xRRGGBB.
pub fn caption(dark: bool) -> (u32, u32) {
    if dark { (0x221E1C, 0xF4EFEA) } else { (0xFFFFFF, 0x222222) }
}

/// Text and display faces, with fallbacks handled by the font system.
pub const TEXT_FONT: &str = "Segoe UI Variable Text";
pub const DISPLAY_FONT: &str = "Segoe UI Variable Display";
pub const ICON_FONT: &str = "Segoe MDL2 Assets";
