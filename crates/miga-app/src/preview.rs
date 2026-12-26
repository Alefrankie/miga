//! The inspector's "Vista previa" tab: images, the start of text files, or an icon.

use crate::{
    app::icon,
    photo::{self, Detail},
    theme::Palette,
};
use gpui::{AnyElement, IntoElement, ObjectFit, div, img, prelude::*, px};
use std::{cell::RefCell, fs::File, io::Read, path::PathBuf, time::SystemTime};

const IMAGES: [&str; 11] = [".jpg", ".jpeg", ".png", ".gif", ".bmp", ".tif", ".tiff", ".ico", ".webp", ".heic", ".jfif"];
const TEXTS: [&str; 30] = [
    ".txt", ".md", ".json", ".log", ".csv", ".xml", ".yml", ".yaml", ".ini", ".cfg", ".toml", ".ps1", ".js", ".ts", ".tsx", ".jsx", ".py",
    ".rs", ".cs", ".java", ".go", ".html", ".css", ".sql", ".sh", ".bat", ".cmd", ".env", ".gitignore", ".h",
];
const TEXT_NAMES: [&str; 4] = ["LICENSE", "README", "Dockerfile", "Makefile"];

fn is(ext: &str, list: &[&str]) -> bool {
    list.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

/// Images the preview shows and the viewer can zoom (HEIC is listed but not decoded).
pub fn is_image(name: &str) -> bool {
    let ext = miga_model::rules::extension(name);
    is(ext, &IMAGES) && !ext.eq_ignore_ascii_case(".heic")
}

/// First 30 lines of the first 16 KiB, read without locking the file for others.
fn head(path: &str) -> Option<String> {
    let mut buf = vec![];
    File::open(path).ok()?.take(16 * 1024).read_to_end(&mut buf).ok()?;
    // Longer lines do not fit anyway, and laying out one of 16 KiB is slow.
    let cut = |l: &str| l.chars().take(200).collect::<String>().replace('\t', "    ");
    Some(decode(&buf).lines().take(30).map(cut).collect::<Vec<_>>().join("\n"))
}

/// Text of a file's first bytes: UTF-8, UTF-16 when it says so, or Windows' Western encoding.
fn decode(bytes: &[u8]) -> String {
    let wide = |order: fn([u8; 2]) -> u16| {
        // Past the mark that says which.
        let units: Vec<u16> = bytes[2..].as_chunks().0.iter().map(|&b| order(b)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => return wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.into(),
        // The cut at 16 KiB can split the last character.
        Err(e) if e.error_len().is_none() => String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into(),
        Err(_) => bytes.iter().map(|&b| if (0x80..=0x9F).contains(&b) { WESTERN[usize::from(b - 0x80)] } else { b as char }).collect(),
    }
}

/// Where Windows-1252 differs from Latin-1: 0x80 to 0x9F.
const WESTERN: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—',
    '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

/// The last text shown, so redrawing the same one does not read the disk again.
type Kept = (String, Option<SystemTime>, u64, Option<String>);

/// [`head`], read again only when the file changes.
fn kept_head(path: &str, about: &std::fs::Metadata) -> Option<String> {
    thread_local!(static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) });
    let modified = about.modified().ok();
    KEPT.with_borrow_mut(|kept| match kept {
        Some((p, m, n, text)) if p == path && *m == modified && *n == about.len() => text.clone(),
        _ => {
            let text = head(path);
            *kept = Some((path.into(), modified, about.len(), text.clone()));
            text
        }
    })
}

/// A short note in place of a picture.
pub fn note(text: &'static str, color: gpui::Hsla) -> AnyElement {
    div().size_full().flex().items_center().justify_center().text_size(px(12.)).text_color(color).child(text).into_any_element()
}

/// Files shown as text: known extensions and names like README.
pub fn is_text(name: &str) -> bool {
    let ext = miga_model::rules::extension(name);
    let ext = if ext.is_empty() && name.starts_with('.') { name } else { ext };
    is(ext, &TEXTS) || TEXT_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// The preview; `thumb` is Windows' thumbnail for anything that is not an image or text.
pub fn render(path: &str, name: &str, dir: bool, thumb: Option<std::sync::Arc<gpui::RenderImage>>, c: Palette) -> AnyElement {
    // A name like ".gitignore" is its own extension.
    let ext = miga_model::rules::extension(name);
    let ext = if ext.is_empty() && name.starts_with('.') { name } else { ext };
    let image = !dir && is(ext, &IMAGES) && !ext.eq_ignore_ascii_case(".heic");
    let text = !dir && (is(ext, &TEXTS) || TEXT_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name)));
    let about = if image || text { std::fs::metadata(path).ok() } else { None };
    // Opening these would download them, filling the disk Miga is meant to free.
    if about.as_ref().is_some_and(miga_scan::only_online) {
        return div().h(px(96.)).child(note("Este archivo solo está en la nube. Ábrelo para descargarlo.", c.muted)).into_any_element();
    }
    if image {
        return div()
            .relative()
            // What the panel leaves free in a window of the usual size, so no scrolling.
            .h(px(144.))
            .child(
                // Out of the flow: otherwise GPUI grows it to the photo's proportions and crops it.
                img(photo::source(PathBuf::from(path), Detail::Preview))
                    .id("photo")
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .with_loading(move || note("Abriendo imagen…", c.muted))
                    .with_fallback(move || note("No se pudo abrir esta imagen. Puede estar dañada.", c.muted)),
            )
            .into_any_element();
    }
    if text && about.as_ref().is_some_and(|a| a.len() == 0) {
        return div().h(px(96.)).child(note("Este archivo está vacío.", c.muted)).into_any_element();
    }
    if text && let Some(text) = about.and_then(|a| kept_head(path, &a)) {
        return div()
            .p(px(10.))
            .rounded(px(8.))
            .bg(c.surface)
            .font_family("Cascadia Mono")
            .text_size(px(11.5))
            .whitespace_nowrap()
            .overflow_hidden()
            .children(text.lines().map(|l| div().child(l.to_string())).collect::<Vec<_>>())
            .into_any_element();
    }
    let note = if dir { "Carpeta" } else { "Sin vista previa para este tipo de archivo" };
    // Windows' thumbnail when it has one (300×220, or a 96 px icon for folders), else a glyph.
    let picture = match thumb {
        Some(t) if dir => img(t).size(px(96.)).object_fit(ObjectFit::Contain).into_any_element(),
        Some(t) => img(t).w(px(300.)).h(px(220.)).object_fit(ObjectFit::Contain).into_any_element(),
        None => icon(if dir { '\u{E8B7}' } else { '\u{E8A5}' }, 64.).into_any_element(),
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .py(px(16.))
        .text_color(c.muted)
        .child(picture)
        .child(div().text_size(px(12.)).child(note))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_read_in_the_encodings_windows_uses() {
        let wide: Vec<u8> = "\u{FEFF}ñandú".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&wide), "ñandú");
        assert_eq!(decode("\u{FEFF}año".as_bytes()), "año");
        assert_eq!(decode(b"a\xF1o \x80 \x93x\x94"), "año € “x”");
        assert_eq!(decode(&"año".as_bytes()[..2]), "a", "cut inside the ñ");
        assert_eq!(decode(b""), "");
    }
}
