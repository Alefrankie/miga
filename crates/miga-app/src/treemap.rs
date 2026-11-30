//! The map: one level of the folder on screen, as proportional tiles.

use crate::{
    app::{Cx, Layout, Miga, icon},
    format,
    progress::measure,
    recycle,
    state::{self, State, items, map_state},
};
use gpui::{
    Animation, AnimationExt, ClickEvent, FontWeight, IntoElement, MouseButton, MouseDownEvent, Window, div, ease_out_quint, prelude::*,
    px,
};
use crate::anim::Rect;
use miga_model::layout::{Split, Tile};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

pub fn render(this: &mut Miga, window: &mut Window, cx: &mut Cx) -> gpui::AnyElement {
    let c = this.colors;
    let area = div().relative().size_full().child(measure(this.map_size.clone()));
    let (Some(map), Some(cur)) = (&this.map, this.current) else { return div().into_any_element() };
    let size = this.map_size.get();
    let (w, h) = (f32::from(size.width) as i32, f32::from(size.height) as i32);
    let folder_bytes = map.nodes[cur].bytes;
    if folder_bytes == 0 {
        return area.child(div().text_color(c.muted).child("Carpeta sin bytes visibles")).into_any_element();
    }
    // The split tree depends only on the folder, so resizing keeps the same arrangement.
    if this.layout.as_ref().is_none_or(|l| l.folder != cur) && w > 0 && h > 0 {
        let kids = items(map, cur);
        let sizes: Vec<u64> = kids.iter().map(|&k| map.nodes[k].bytes).collect();
        this.layout = Some(Layout { folder: cur, split: Split::build(&sizes, f64::from(w), f64::from(h)), items: kids });
    }
    let mut tiles: Vec<Tile> = vec![];
    if let Some(Layout { split: Some(split), .. }) = &this.layout {
        split.place(0, 0, w, h, &mut tiles);
    }
    // Where each tile is drawn: its place, or on its way there for 580 ms after a prune.
    let now = Instant::now();
    let pruning = this.prune_started.is_some_and(|t| now - t < Duration::from_millis(600));
    let mut placed: Vec<(Tile, Rect, f32)> = vec![];
    let mut seen = HashSet::new();
    let mut busy = false;
    if let Some(layout) = &this.layout {
        for t in tiles.into_iter().filter(|t| t.w >= 2 && t.h >= 2) {
            let id = layout.items[t.index];
            let target = Rect { x: t.x as f32, y: t.y as f32, w: (t.w - 3).max(1) as f32, h: (t.h - 3).max(1) as f32 };
            let (r, fade, moving) = this.map_tweens.step(&id, target, now);
            seen.insert(id);
            if pruning {
                busy |= moving;
                placed.push((t, r, 0.15 + 0.85 * fade));
            } else {
                placed.push((t, target, 1.0));
            }
        }
    }
    this.map_tweens.keep_only(&seen);
    if busy || this.recycle.is_some() {
        window.request_animation_frame();
    }
    let Some(layout) = &this.layout else { return area.into_any_element() };
    let map = this.map.as_ref().unwrap();
    let d = &this.decisions;
    let editable = this.editable();
    let job = this.recycle.clone();
    let blocks: Vec<_> = placed
        .into_iter()
        .map(|(t, r, opacity)| {
            let id = layout.items[t.index];
            let n = &map.nodes[id];
            let st = map_state(map, id, d);
            let fill = match st {
                State::Safe => c.safe,
                State::Review => c.review,
                State::Keep => c.keep,
            };
            let dir = n.dir;
            let moving = job.as_ref().and_then(|j| j.ids.iter().position(|&i| i == id).map(|index| (j, index)));
            let mut tile = div()
                .id(("tile", id))
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w))
                .h(px(r.h))
                .opacity(opacity)
                .rounded(px(2.))
                .bg(fill)
                .border_2()
                .border_color(if this.selected == Some(id) { c.selection } else { gpui::transparent_black() })
                .overflow_hidden()
                .cursor_pointer()
                .text_color(c.tile_ink)
                .tooltip(crate::tooltip::text(format!("{} | {}", n.name, st.label()), c))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.select(id, cx);
                    if e.click_count() == 2 && dir {
                        this.show_map(Some(id), cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.selected = Some(id);
                        this.menu = Some((id, e.position));
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            if t.w > 58 && t.h > 29 {
                let wide = t.w > 170;
                let big = t.w > 260 && t.h > 110;
                let mut label = div()
                    .flex_1()
                    .min_w_0()
                    .p(px(if wide { 15. } else { 5. }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(if big { 21. } else { 13. })).truncate().child(n.name.to_string()));
                if t.h > 63 {
                    let pct = (n.bytes as f64 / folder_bytes as f64 * 100.0).round();
                    label = label.child(div().whitespace_nowrap().child(format!("{}   ·   {pct} %", format::size(n.bytes))));
                }
                let mut row = div().flex().size_full().child(label);
                if state::quick_confirm(map, id, d) {
                    let inset = if wide { 12. } else { 2. };
                    let glyph = if st == State::Safe { '\u{E73E}' } else { '\u{E930}' };
                    let mut button = div()
                        .id(("quick", id))
                        .flex_none()
                        .size(px(23.))
                        .mt(px(inset))
                        .mr(px(inset))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .tooltip(crate::tooltip::text(state::quick_tip(map, id, d), c))
                        .child(icon(glyph, 12.));
                    if editable {
                        button = button.cursor_pointer().hover(|s| s.bg(c.tile_ink.opacity(0.14))).on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.confirm(id, cx);
                        }));
                    } else {
                        button = button.opacity(0.5);
                    }
                    row = row.child(button);
                }
                tile = tile.child(row);
            }
            if let Some((job, index)) = moving {
                let gone = job.state.lock().unwrap().gone.iter().any(|(g, _)| *g == id);
                let fraction = if gone { 1.0 } else { recycle::tile_fraction(job, index, now) };
                tile = tile.relative().child(blocks_overlay(id, r, fraction, fill, c.surface));
                if gone {
                    tile = tile.opacity(0.0);
                }
            }
            tile
        })
        .collect();
    // Entering a folder fades its tiles in (260 ms); a new id per folder restarts it.
    area.children(blocks)
        .with_animation(("enter", cur), Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()), |el, t| el.opacity(t))
        .into_any_element()
}

/// A tile being moved: blocks in the tile's color over the surface, switching off in a
/// shuffled order as `fraction` grows, like a defragmenter clearing blocks. The blocks
/// still waiting blink.
fn blocks_overlay(id: usize, r: Rect, fraction: f32, fill: gpui::Hsla, base: gpui::Hsla) -> impl IntoElement {
    let (w, h) = (r.w + 4.0, r.h + 4.0);
    let pitch = (w * h / 100.0).sqrt().max(9.0);
    let cols = (w / pitch).floor().max(1.0) as usize;
    let rows = (h / pitch).floor().max(1.0) as usize;
    let count = cols * rows;
    // Deterministic shuffle per tile, so blocks do not jump between frames.
    let mut order: Vec<usize> = (0..count).collect();
    let mut seed = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    for i in (1..count).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        order.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    let off: HashSet<usize> = order.into_iter().take((fraction * count as f32).floor() as usize).collect();
    let cells = (0..count).filter(|i| !off.contains(i)).map(|i| {
        let (row, col) = (i / cols, i % cols);
        let x0 = (col as f32 * w / cols as f32).round();
        let x1 = ((col + 1) as f32 * w / cols as f32).round();
        let y0 = (row as f32 * h / rows as f32).round();
        let y1 = ((row + 1) as f32 * h / rows as f32).round();
        div().absolute().left(px(x0 + 1.)).top(px(y0 + 1.)).w(px((x1 - x0 - 2.).max(1.))).h(px((y1 - y0 - 2.).max(1.))).rounded(px(2.)).bg(fill)
    });
    div()
        .absolute()
        .left(px(-2.))
        .top(px(-2.))
        .w(px(w))
        .h(px(h))
        .bg(base)
        .overflow_hidden()
        .children(cells.collect::<Vec<_>>())
        .with_animation(("blink", id), Animation::new(Duration::from_millis(840)).repeat().with_easing(gpui::pulsating_between(0.35, 1.0)), |el, t| {
            el.opacity(t)
        })
}
