//! Plain text tooltips, and text cut with an ellipsis.

use crate::theme::Palette;
use gpui::{AnyView, App, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

struct Tip {
    text: SharedString,
    colors: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        div()
            // Long file names wrap instead of crossing the whole window.
            .max_w(px(360.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(6.))
            .bg(c.panel)
            .border_1()
            .border_color(c.line)
            .text_color(c.ink)
            .text_size(px(12.))
            .shadow_md()
            .child(self.text.clone())
    }
}

/// Text of at most `n` lines, cut with an ellipsis. GPUI's `truncate` measures a line that does
/// not wrap only once, before its width is known, and then cuts it without the ellipsis.
pub fn lines(d: gpui::Div, n: usize) -> gpui::Div {
    d.overflow_hidden().text_ellipsis().line_clamp(n)
}

/// Builder for `.tooltip(...)`.
pub fn text(text: impl Into<SharedString>, colors: Palette) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip { text: text.clone(), colors }).into()
}
