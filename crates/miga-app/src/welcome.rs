//! Welcome screen: resume card, drives, user folders and recent analyses.

use crate::{
    app::{Cx, Miga, icon, strong},
    format,
    theme::{DISPLAY_FONT, Palette},
};
use gpui::{
    App, Bounds, ElementId, FocusHandle, FontWeight, Global, Hsla, IntoElement, PathBuilder, Pixels, ScrollHandle, Stateful, Window, canvas, div, point, prelude::*, px,
};
use std::{f32::consts::TAU, path::PathBuf};

/// The scroll of this screen, and whether Tab just moved the focus and it must be seen.
#[derive(Default)]
struct Scroll {
    handle: ScrollHandle,
    reveal: bool,
}

impl Global for Scroll {}

/// Asks the screen to scroll to the focused control, after Tab moved the focus.
pub fn reveal_focus(cx: &mut App) {
    cx.default_global::<Scroll>().reveal = true;
}

/// How far to scroll so that `top..bottom` is seen inside `from..to`, or `None` if it already is.
fn shift(top: f32, bottom: f32, from: f32, to: f32) -> Option<f32> {
    const AIR: f32 = 24.0;
    if top < from + AIR {
        Some(from + AIR - top)
    } else if bottom > to - AIR {
        // Of a control taller than the window, the top matters more.
        Some((to - AIR - bottom).max(from + AIR - top))
    } else {
        None
    }
}

/// A control Tab reaches, which scrolls into view when it does.
#[derive(IntoElement)]
struct Stop {
    key: ElementId,
    control: Stateful<gpui::Div>,
}

impl RenderOnce for Stop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus: FocusHandle = window.use_keyed_state(self.key, cx, |_, cx| cx.focus_handle().tab_stop(true).tab_index(0)).read(cx).clone();
        let mine = focus.clone();
        let reveal = canvas(
            move |bounds, window, cx| {
                if !cx.default_global::<Scroll>().reveal || !mine.is_focused(window) {
                    return;
                }
                let scroll = cx.default_global::<Scroll>();
                scroll.reveal = false;
                let (view, offset) = (scroll.handle.bounds(), scroll.handle.offset());
                if let Some(by) = shift(bounds.top().into(), bounds.bottom().into(), view.top().into(), view.bottom().into()) {
                    scroll.handle.set_offset(point(offset.x, offset.y + px(by)));
                    // This frame is already laid out.
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        );
        self.control.relative().track_focus(&focus).child(reveal.absolute().inset_0())
    }
}

fn stop(key: impl Into<ElementId>, control: Stateful<gpui::Div>) -> Stop {
    Stop { key: key.into(), control }
}

pub fn render(this: &Miga, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    // Side by side when both fit; in a narrow window the recent folders go below. Growing a
    // thousand times faster, this column takes the free space of a shared row.
    let mut left = grow(div().flex().flex_col().min_w_0().gap(px(12.)).flex_basis(px(600.)), 1000.);
    if let Some(map) = &this.map
        && this.screen != crate::app::Screen::Scanning
        && let Some(cur) = this.current
    {
        let n = &map.nodes[cur];
        left = left.child(stop(
            "resume",
            card("resume", c)
                .on_click(cx.listener(move |this, _, _, cx| this.show_map(Some(cur), cx)))
                .child(badge('\u{E8B7}', c))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::tooltip::lines(strong(format!("Seguir con {}", n.name), 15.), 1))
                        .child(muted(format!("{} · el mapa sigue abierto, sin volver a analizar", format::size(n.bytes)), c)),
                )
                .child(icon('\u{E72A}', 14.).text_color(c.accent)),
        ));
    }
    for (i, d) in this.drives.iter().enumerate() {
        let root = d.root.clone();
        let used = 1.0 - d.free as f32 / d.total as f32;
        let mut text = div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(4.))
            .child(strong(d.label.clone(), 18.))
            .child(div().text_color(c.muted).text_size(px(14.)).child(format!(
                "Te quedan {} libres de {}",
                format::size(d.free),
                format::size(d.total)
            )));
        if !d.fixed {
            text = text.child(muted("Puedes analizarla, pero la Papelera de Windows no funciona en esta unidad.", c));
        }
        let need = d.fixed.then(|| {
            let root = root.clone();
            let button = crate::inspector::button(("need", i), "Necesito espacio", false, c).focus(|s| s.border_color(c.accent));
            stop(
                ("need", i),
                button.tooltip(crate::tooltip::text("Dices cuánto te falta y Miga propone qué quitar", c)).on_click(cx.listener(move |this, _, _, cx| {
                    this.lens.kind = crate::lens::Lens::Need;
                    this.scan_from_welcome(root.clone(), cx);
                })),
            )
        });
        let label = if d.fixed { "Analizar el disco" } else { "Analizar la unidad" };
        left = left.child(
            div()
                .flex()
                .items_center()
                .gap(px(20.))
                .p(px(22.))
                .rounded(px(16.))
                .bg(c.panel)
                .border_1()
                .border_color(c.line)
                .shadow_sm()
                .child(donut(used, c))
                .child(text)
                .children(need)
                .child(stop(
                    ("drive", i),
                    primary(("drive", i), label, c).on_click(cx.listener(move |this, _, _, cx| this.scan_from_welcome(root.clone(), cx))),
                )),
        );
    }
    let mut grid = div().grid().grid_cols(3).gap(px(14.));
    for (i, p) in this.places.iter().enumerate() {
        let path = p.path.clone();
        grid = grid.child(stop(
            ("place", i),
            card(("place", i), c)
                .tooltip(crate::tooltip::text(p.path.display().to_string(), c))
                .on_click(cx.listener(move |this, _, _, cx| this.scan_from_welcome(path.clone(), cx)))
                .child(badge(p.glyph, c))
                .child(div().flex_1().min_w_0().child(strong(p.name, 15.).whitespace_nowrap()).child(crate::tooltip::lines(muted(p.subtitle.clone(), c), 2))),
        ));
    }
    grid = grid.child(stop(
        "other",
        card("other", c)
            .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx)))
            .child(badge('\u{E8B7}', c))
            .child(strong("Otra carpeta…", 15.)),
    ));
    left = left.child(
        div()
            .mt(px(14.))
            .font_family(DISPLAY_FONT)
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .child("¿Por dónde empezamos?"),
    );
    left = left.child(grid);
    let body = div().flex().flex_wrap().gap(px(24.)).items_start().child(left).children(recents(this, cx));
    let scroll = cx.default_global::<Scroll>().handle.clone();
    div().id("welcome").size_full().overflow_y_scroll().track_scroll(&scroll).child(
        div()
            .max_w(px(1240.))
            .mx_auto()
            .px(px(48.))
            .pt(px(40.))
            .pb(px(48.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().font_family(DISPLAY_FONT).text_size(px(34.)).font_weight(FontWeight::BOLD).child("Hola. Vamos a hacer sitio."))
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(c.muted)
                    .mb(px(18.))
                    .child("Descubre qué ocupa espacio y revisa qué quieres mover a la Papelera."),
            )
            .child(body),
    )
}

/// The last folders analysed, or nothing on the first run, when the rest takes all the width.
fn recents(this: &Miga, cx: &mut Cx) -> Option<impl IntoElement> {
    if this.recents.is_empty() {
        return None;
    }
    let c = this.colors;
    let now = chrono::Local::now();
    let mut list = grow(div().flex_basis(px(270.)), 1.).flex().flex_col().gap(px(2.)).p(px(14.)).rounded(px(16.)).bg(c.panel);
    list = list.child(strong("Recientes", 14.).px(px(10.)).pb(px(6.)));
    for (i, r) in this.recents.iter().take(5).enumerate() {
        let path = PathBuf::from(&r.path);
        let open = this.map.as_ref().is_some_and(|m| m.root.eq_ignore_ascii_case(&r.path));
        let name = if r.path.chars().count() > 28 {
            path.file_name().map_or(r.path.clone(), |n| n.to_string_lossy().into_owned())
        } else {
            r.path.clone()
        };
        list = list.child(stop(
            ("recent", i),
            div()
                .id(("recent", i))
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(10.))
                .border_2()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .hover(|s| s.bg(c.hover))
                .focus(|s| s.border_color(c.accent))
                .tooltip(crate::tooltip::text(format!("{} {}", if open { "Seguir con" } else { "Volver a analizar" }, r.path), c))
                .on_click(cx.listener(move |this, _, _, cx| this.scan_from_welcome(path.clone(), cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::tooltip::lines(div().text_size(px(14.)), 1).child(name))
                        .child(muted(format::when(r.when, now), c)),
                )
                .child(div().text_color(c.muted).child(format::size(r.bytes))),
        ));
    }
    Some(list)
}

fn grow(mut d: gpui::Div, share: f32) -> gpui::Div {
    d.style().flex_grow = Some(share);
    d
}

fn card(id: impl Into<gpui::ElementId>, c: Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(14.))
        .p(px(18.))
        .rounded(px(14.))
        .bg(c.panel)
        .border_2()
        .border_color(c.line)
        .cursor_pointer()
        .hover(|s| s.border_color(c.muted).shadow_md())
        .focus(|s| s.border_color(c.accent))
}

fn primary(id: impl Into<gpui::ElementId>, text: &'static str, c: Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(18.))
        .py(px(9.))
        .rounded(px(10.))
        .border_2()
        .border_color(c.accent)
        .bg(c.accent)
        .text_color(c.on_accent)
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .focus(|s| s.border_color(c.ink))
        .child(text)
}

fn badge(glyph: char, c: Palette) -> impl IntoElement {
    div().size(px(36.)).flex_none().flex().items_center().justify_center().rounded(px(10.)).bg(c.soft).text_color(c.accent).child(icon(glyph, 16.))
}

fn muted(text: impl Into<gpui::SharedString>, c: Palette) -> gpui::Div {
    div().text_size(px(12.)).text_color(c.muted).child(text.into())
}

/// 76 px ring: Line track and Accent arc for the used share, from 12 o'clock clockwise.
fn donut(used: f32, c: Palette) -> impl IntoElement {
    let used = used.clamp(0.0001, 0.9999);
    let (track, arc): (Hsla, Hsla) = (c.line, c.accent);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let center = bounds.center();
            let radius = 38.0 - 4.5;
            let ring = |from: f32, to: f32| {
                let mut b = PathBuilder::stroke(px(9.));
                let steps = ((to - from) * 96.0).ceil().max(2.0) as usize;
                for s in 0..=steps {
                    let a = (from + (to - from) * s as f32 / steps as f32) * TAU - TAU / 4.0;
                    let p = point(center.x + px(radius * a.cos()), center.y + px(radius * a.sin()));
                    if s == 0 { b.move_to(p) } else { b.line_to(p) }
                }
                b.build().ok()
            };
            if let Some(p) = ring(0.0, 1.0) {
                window.paint_path(p, track);
            }
            if let Some(p) = ring(0.0, used) {
                window.paint_path(p, arc);
            }
        },
    )
    .size(px(76.))
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::shift;

    #[test]
    fn the_focused_control_ends_up_in_view() {
        assert_eq!(shift(200., 260., 100., 500.), None);
        assert_eq!(shift(480., 560., 100., 500.), Some(-84.), "below");
        assert_eq!(shift(20., 80., 100., 500.), Some(104.), "above");
        assert_eq!(shift(480., 1200., 100., 500.), Some(-356.), "taller than the window: its top");
    }
}
