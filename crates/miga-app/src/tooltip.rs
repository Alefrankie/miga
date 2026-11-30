//! Plain text tooltips.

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

/// Builder for `.tooltip(...)`.
pub fn text(text: impl Into<SharedString>, colors: Palette) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip { text: text.clone(), colors }).into()
}
