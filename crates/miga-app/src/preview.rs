//! The inspector's "Vista previa" tab: images, the start of text files, or an icon.

use crate::{app::icon, theme::Palette};
use gpui::{AnyElement, IntoElement, ObjectFit, div, img, prelude::*, px};
use std::{fs::File, io::Read, path::PathBuf};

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
    let mut buf = vec![0u8; 16 * 1024];
    let mut f = File::open(path).ok()?;
    let n = f.read(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]);
    Some(text.lines().take(30).collect::<Vec<_>>().join("\n"))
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
    if !dir && is(ext, &IMAGES) && !ext.eq_ignore_ascii_case(".heic") {
        return div()
            .flex()
            .justify_center()
            .child(img(PathBuf::from(path)).h(px(200.)).w_full().object_fit(ObjectFit::Contain))
            .into_any_element();
    }
    if !dir && (is(ext, &TEXTS) || TEXT_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))) && let Some(text) = head(path) {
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
