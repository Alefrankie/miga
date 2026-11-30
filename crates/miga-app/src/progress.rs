//! Scan progress: live map on the left, phase and findings on the right.

use crate::{
    anim::{Rect, Tweens},
    app::{Cx, Miga, icon, strong},
    format,
    theme::{DISPLAY_FONT, Palette},
};
use gpui::{Animation, AnimationExt, FontWeight, IntoElement, Pixels, Size, Window, canvas, div, prelude::*, px, relative};
use miga_model::layout::{Split, Tile};
use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

pub fn render(this: &mut Miga, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    let Some(job) = &this.job else { return div() };
    let live = job.live.lock().unwrap();
    let took = job.started.elapsed();
    let (phase, remaining, meter, step) = if live.building {
        ("Preparando el mapa…".to_string(), String::new(), None, 1)
    } else if live.files == 0 {
        ("Explorando la carpeta…".into(), "Descubriendo archivos. El total aún es desconocido.".into(), None, 0)
    } else {
        (
            "Mirando lo que hay…".into(),
            format!("{} archivos · {} · {}", format::count(live.files), format::size(live.total), format::elapsed(took)),
            None,
            0,
        )
    };
    let meter: Option<f32> = meter;
    let mut parts: Vec<(String, bool, u64)> = live.parts.iter().map(|(n, (d, b))| (n.clone(), *d, *b)).collect();
    parts.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let mut builds: Vec<(String, u64)> = live
        .builds
        .iter()
        .map(|(p, b)| {
            let root = this.scan_root.as_deref();
            let shown = root.and_then(|r| p.strip_prefix(r).ok()).map_or_else(|| p.display().to_string(), |r| r.display().to_string());
            (shown, *b)
        })
        .collect();
    builds.sort_by_key(|b| std::cmp::Reverse(b.1));
    drop(live);

    let folder = this.scan_root.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let steps = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(14.))
        .child(step_dot("Explorar", 0, step, c))
        .child(div().w(px(22.)).h(px(1.)).bg(c.line))
        .child(step_dot("Preparar el mapa", 1, step, c));
    // Unknown total: a 160 px glow slides across the track every 1.6 s.
    let bar = div().relative().h(px(6.)).rounded(px(3.)).bg(c.line).overflow_hidden().child(match meter {
        Some(f) => div().h_full().w(relative(f)).bg(c.accent).into_any_element(),
        None => div()
            .absolute()
            .top_0()
            .h_full()
            .w(px(160.))
            .bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(c.accent.opacity(0.), 0.),
                gpui::linear_color_stop(c.accent, 0.5),
            ))
            .with_animation("glow", Animation::new(Duration::from_millis(1600)).repeat().with_easing(gpui::ease_in_out), |el, t| {
                el.left(px(-160. + 492. * t))
            })
            .into_any_element(),
    });
    let card = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(20.))
        .rounded(px(16.))
        .bg(c.panel)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(c.muted).child(folder))
                .child(
                    div()
                        .id("cancel")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .border_2()
                        .border_color(c.line)
                        .cursor_pointer()
                        .hover(|s| s.bg(c.hover))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_scan(cx)))
                        .child("Cancelar"),
                ),
        )
        .child(div().font_family(DISPLAY_FONT).text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(phase))
        .child(div().text_color(c.muted).child(remaining))
        .child(bar)
        .child(steps);
    let mut findings = div().flex().flex_col().gap(px(10.));
    let ranks = ["Lo más grande por ahora", "Segundo en tamaño", "Tercero en tamaño"];
    for ((name, dir, bytes), rank) in parts.iter().take(3).zip(ranks) {
        let kind = if *dir { "Carpeta" } else { "Archivo" };
        findings = findings.child(finding(if *dir { '\u{E8B7}' } else { '\u{E8A5}' }, name.clone(), format!("{kind} · {rank}"), *bytes, c));
    }
    for (name, bytes) in builds.iter().take(4) {
        findings = findings.child(finding('\u{E895}', name.clone(), "Compilación que se puede regenerar".into(), *bytes, c));
    }
    let any = !parts.is_empty() || !builds.is_empty();
    let side = div()
        .id("progress-side")
        .w(px(372.))
        .flex_none()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .p(px(20.))
        .child(card)
        .when(any, |d| d.child(div().text_color(c.muted).mt(px(22.)).mb(px(10.)).child("Lo que vamos encontrando")))
        .child(findings);
    let live = live_map(&parts, this.live_size.clone(), &mut this.live_tweens, window, c);
    div().size_full().flex().child(live).child(side)
}

fn step_dot(label: &'static str, index: usize, current: usize, c: Palette) -> impl IntoElement {
    let dot = div().size(px(8.)).rounded_full().bg(if index <= current { c.accent } else { c.line });
    let text = div().child(label);
    let text = if index == current { text.font_weight(FontWeight::SEMIBOLD).text_color(c.ink) } else { text.text_color(c.muted) };
    div().flex().items_center().gap(px(6.)).opacity(if index < current { 0.55 } else { 1.0 }).child(dot).child(text)
}

fn finding(glyph: char, title: String, subtitle: String, bytes: u64, c: Palette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(14.))
        .border_1()
        .border_color(c.line)
        .bg(c.panel)
        .child(
            div().size(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(10.)).bg(c.soft).text_color(c.accent).child(icon(glyph, 14.)),
        )
        .child(div().flex_1().min_w_0().child(div().text_size(px(14.)).truncate().child(title)).child(div().text_size(px(12.)).text_color(c.muted).child(subtitle)))
        .child(strong(format::size(bytes), 14.))
}

/// First-level entries laid out with the map's splits while the walk runs. Blocks glide to
/// their new place (420 ms) and new ones fade in (300 ms).
fn live_map(
    parts: &[(String, bool, u64)],
    size: Rc<Cell<Size<Pixels>>>,
    tweens: &mut Tweens<String>,
    window: &mut Window,
    c: Palette,
) -> impl IntoElement {
    let top: Vec<&(String, bool, u64)> = parts.iter().filter(|p| p.2 > 0).take(160).collect();
    let area = size.get();
    let (w, h) = (f32::from(area.width) as i32, f32::from(area.height) as i32);
    let mut tiles: Vec<Tile> = vec![];
    if w > 0 && h > 0 {
        let sizes: Vec<u64> = top.iter().map(|p| p.2).collect();
        if let Some(split) = Split::build(&sizes, f64::from(w), f64::from(h)) {
            split.place(0, 0, w, h, &mut tiles);
        }
    }
    let now = Instant::now();
    let mut busy = false;
    let mut seen = HashSet::new();
    let blocks: Vec<_> = tiles.into_iter().filter(|t| t.w >= 3 && t.h >= 3).map(|t| {
        let (name, dir, bytes) = top[t.index];
        let target = Rect { x: t.x as f32, y: t.y as f32, w: (t.w - 3) as f32, h: (t.h - 3) as f32 };
        let (r, opacity, moving) = tweens.step(name, target, now);
        busy |= moving;
        seen.insert(name.clone());
        let mut block = div()
            .absolute()
            .left(px(r.x))
            .top(px(r.y))
            .w(px(r.w))
            .h(px(r.h))
            .opacity(opacity)
            .rounded(px(2.))
            .overflow_hidden()
            .bg(if *dir { c.keep } else { c.line });
        if t.w > 70 && t.h > 26 {
            let mut label = div().px(px(10.)).pt(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(12.)).truncate().child(name.clone()));
            if t.h > 44 {
                label = label.child(div().text_size(px(12.)).text_color(c.muted).child(format::size(*bytes)));
            }
            block = block.child(label);
        }
        block
    }).collect();
    tweens.keep_only(&seen);
    if busy {
        window.request_animation_frame();
    }
    div()
        .flex_1()
        .min_w_0()
        .m(px(20.))
        .mr(px(10.))
        .relative()
        .child(measure(size))
        .children(blocks)
}

/// Invisible element that records its own size and redraws when it changes.
pub fn measure(cell: Rc<Cell<Size<Pixels>>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if cell.get() != bounds.size {
                cell.set(bounds.size);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}
