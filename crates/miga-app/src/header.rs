//! Header: wordmark, breadcrumbs, folder size, legend and theme switch.

use crate::{
    app::{Cx, Miga, Screen, icon},
    format,
    state::State,
    theme::DISPLAY_FONT,
};
use gpui::{FontWeight, IntoElement, div, prelude::*, px};

/// Narrower than this, the legend leaves its place to the way back and the buttons.
const ROOMY: f32 = 1060.;

pub fn render(this: &Miga, window: &gpui::Window, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    let mut bar = div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(20.))
        .py(px(8.))
        .bg(c.panel)
        .border_b_1()
        .border_color(c.line)
        .child(div().font_family(DISPLAY_FONT).text_size(px(19.)).font_weight(FontWeight::BOLD).text_color(c.accent).child("miga"))
        .child(crumbs(this, cx));
    if this.screen == Screen::Map
        && let (Some(map), Some(cur)) = (&this.map, this.current)
    {
        let n = &map.nodes[cur];
        bar = bar.child(
            div().text_color(c.muted).text_size(px(12.)).child(format!("{} · {}", format::size(n.bytes), format::plural(n.children.len() as u64, "elemento", "elementos"))),
        );
        let ready = this.editable();
        let when = format::when(this.analysed, chrono::Local::now());
        let again = tool("refresh", '\u{E72C}', format!("Volver a analizar (F5) · Analizado: {when}"), c).on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        bar = bar.child(if ready { again } else { again.opacity(0.45) });
    }
    let legend = [State::Safe, State::Review, State::Keep].map(|s| {
        let color = match s {
            State::Safe => c.safe,
            State::Review => c.review,
            State::Keep => c.keep,
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().size(px(10.)).rounded(px(3.)).bg(color))
            .child(div().text_color(c.muted).text_size(px(12.)).child(s.label()))
    });
    let (glyph, tip) = if this.dark { ('\u{E706}', "Cambiar a tema claro") } else { ('\u{E708}', "Cambiar a tema oscuro") };
    let (ids, bytes) = this.bulk_selection();
    let enabled = this.editable() && !ids.is_empty();
    let label = match ids.len() {
        0 => "Mover seleccionados a la Papelera".to_string(),
        1 => format!("Revisar 1 seleccionado · {}", format::size(bytes)),
        n => format!("Revisar {} seleccionados · {}", format::count(n as u64), format::size(bytes)),
    };
    let bulk = div()
        .id("bulk-recycle")
        .px(px(16.))
        .py(px(8.))
        .rounded(px(10.))
        .border_2()
        .border_color(gpui::transparent_black())
        .bg(c.accent)
        .text_color(c.on_accent)
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(label);
    let bulk = if enabled {
        bulk.cursor_pointer().hover(|s| s.opacity(0.9)).tab_index(0).focus(|s| s.border_color(c.ink)).on_click(cx.listener(|this, _, window, cx| this.request_bulk(window, cx)))
    } else {
        bulk.opacity(0.45)
    };
    let roomy = window.viewport_size().width >= px(ROOMY);
    bar.child(div().flex().gap(px(14.)).when(roomy && (this.screen != Screen::Map || this.lens.verdict_colors()), |d| d.children(legend)))
        .child(bulk)
        .child(tool("theme", glyph, tip, c).on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))))
}

/// An icon button of the header.
fn tool(id: &'static str, glyph: char, tip: impl Into<gpui::SharedString>, c: crate::theme::Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(34.))
        .h(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_2()
        .border_color(gpui::transparent_black())
        .tab_index(0)
        .focus(|s| s.border_color(c.accent))
        .cursor_pointer()
        .hover(|s| s.bg(c.hover))
        .tooltip(crate::tooltip::text(tip, c))
        .child(icon(glyph, 16.))
}

fn crumbs(this: &Miga, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    let mut row = div().flex().flex_1().min_w_0().items_center().gap(px(2.)).overflow_hidden();
    row = row.child(crumb("crumb-home", "Inicio", false, c, cx.listener(|this, _, _, cx| this.go_home(cx))));
    let (Some(map), Some(cur), Screen::Map) = (&this.map, this.current, this.screen) else { return row };
    let mut chain = vec![cur];
    while let Some(p) = chain.last().and_then(|&id| map.parent(id)) {
        chain.push(p);
    }
    chain.reverse();
    for (i, id) in chain.iter().copied().enumerate() {
        // A long route would be cut before its end, the part that tells folders apart.
        let text = if i == 0 && map.root.chars().count() <= 28 { map.root.clone() } else { map.nodes[id].name.to_string() };
        row = row.child(div().text_color(c.muted).mx(px(2.)).child("›"));
        let last = id == cur;
        let step = crumb(("crumb", id), text, last, c, cx.listener(move |this, _, _, cx| this.show_map(Some(id), cx)));
        row = row.child(step.tooltip(crate::tooltip::text(map.path(id), c)));
    }
    row
}

fn crumb(
    id: impl Into<gpui::ElementId>,
    text: impl Into<gpui::SharedString>,
    current: bool,
    c: crate::theme::Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let label = div().id(id).px(px(6.)).py(px(4.)).rounded(px(6.)).border_2().border_color(gpui::transparent_black()).tab_index(0).focus(|s| s.border_color(c.accent)).cursor_pointer().hover(|s| s.bg(c.hover)).whitespace_nowrap();
    let label = if current { label.text_color(c.ink).font_weight(FontWeight::SEMIBOLD) } else { label.text_color(c.muted) };
    label.on_click(on_click).child(text.into())
}
