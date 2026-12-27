//! Header: wordmark, breadcrumbs, folder size, legend and theme switch.

use crate::{
    app::{Cx, Miga, Screen, icon},
    format,
    state::State,
    theme::DISPLAY_FONT,
};
use gpui::{FontWeight, IntoElement, div, prelude::*, px};
use miga_model::{Map, NodeId};

/// What everything in the header but the route takes, with the legend and without it.
const REST: f32 = 1031.;
const LEGEND: f32 = 370.;

/// About how wide the route is, from its names.
fn route_width<'a>(names: impl Iterator<Item = &'a str>) -> f32 {
    names.map(|n| n.chars().count() as f32 * 7.2 + 26.).sum::<f32>() - 26.
}

/// From the analysed folder to the one on screen.
fn chain(map: &Map, cur: NodeId) -> Vec<NodeId> {
    let mut chain: Vec<NodeId> = std::iter::successors(Some(cur), |&id| map.parent(id)).collect();
    chain.reverse();
    chain
}

pub fn render(this: &Miga, window: &gpui::Window, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    let room = f32::from(window.viewport_size().width);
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
        .child(crumbs(this, room, cx));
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
    // The legend leaves its place to the way back and the buttons.
    let route = match (&this.map, this.current, this.screen) {
        (Some(map), Some(cur), Screen::Map) => {
            let chain = chain(map, cur);
            route_width(std::iter::once(whole(map)).chain(chain[1..].iter().map(|&id| &*map.nodes[id].name)))
        }
        _ => 0.,
    };
    let roomy = room >= REST + route;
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

/// The analysed folder with its route, when that is short.
fn whole(map: &Map) -> &str {
    if map.root.chars().count() <= 28 { &map.root } else { map.root_id.map_or("", |r| &map.nodes[r].name) }
}

fn crumbs(this: &Miga, room: f32, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    let mut row = div().flex().flex_1().min_w_0().items_center().gap(px(2.)).overflow_hidden();
    row = row.child(crumb("crumb-home", "Inicio", false, c, cx.listener(|this, _, _, cx| this.go_home(cx))).flex_none());
    let (Some(map), Some(cur), Screen::Map) = (&this.map, this.current, this.screen) else { return row };
    let chain = chain(map, cur);
    let short = room < REST - LEGEND + route_width(std::iter::once(whole(map)));
    // Of a long route, its start and its end are what tells folders apart.
    let skipped = if chain.len() > 5 { chain.len() - 3 } else { 1 };
    for (i, id) in chain.iter().copied().enumerate() {
        if i > 0 && i + 1 < skipped {
            continue;
        }
        let text = match i {
            0 if !short => whole(map).to_string(),
            i if i > 0 && i < skipped => "…".into(),
            _ => map.nodes[id].name.to_string(),
        };
        row = row.child(div().flex_none().text_color(c.muted).mx(px(2.)).child("›"));
        let last = id == cur;
        let step = crumb(("crumb", id), text, last, c, cx.listener(move |this, _, _, cx| this.show_map(Some(id), cx)));
        // The others give way first; where one is comes last.
        let step = if last { step.flex_shrink_0().max_w(px(240.)) } else { step.min_w(px(30.)) };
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
    let label = crate::tooltip::lines(div(), 1).id(id).px(px(6.)).py(px(4.)).rounded(px(6.)).border_2().border_color(gpui::transparent_black()).tab_index(0).focus(|s| s.border_color(c.accent)).cursor_pointer().hover(|s| s.bg(c.hover));
    let label = if current { label.text_color(c.ink).font_weight(FontWeight::SEMIBOLD) } else { label.text_color(c.muted) };
    label.on_click(on_click).child(text.into())
}
