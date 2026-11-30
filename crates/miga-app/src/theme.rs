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
                selection: c(0xFF7A80),
                safe: c(0x2F6B4B),
                review: c(0x7A5A1E),
                keep: c(0x3A3431),
                tile_ink: c(0xF8F5F2),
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
                selection: c(0xD7333F),
                safe: c(0x7CC49A),
                review: c(0xF2C46D),
                keep: c(0xE2DCD5),
                tile_ink: c(0x222222),
            }
        }
    }
}

/// Text and display faces, with fallbacks handled by the font system.
pub const TEXT_FONT: &str = "Segoe UI Variable Text";
pub const DISPLAY_FONT: &str = "Segoe UI Variable Display";
pub const ICON_FONT: &str = "Segoe MDL2 Assets";
