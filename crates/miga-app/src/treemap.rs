//! The map: one level of the folder on screen, as proportional tiles.

use crate::{
    app::{Cx, Layout, Miga, icon},
    format,
    progress::measure,
    recycle,
    state::{self, State, items, map_state},
    theme::Palette,
    tooltip::lines,
};
use gpui::{
    Animation, AnimationExt, BorderStyle, Bounds, ClickEvent, FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, Window, canvas, div, ease_out_quint, point, prelude::*, px, quad, size,
};
use crate::anim::Rect;
use miga_model::{
    Map, NodeId,
    layout::{Split, Tile},
};
use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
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
        return area.child(empty(map.nodes[cur].children.is_empty(), c)).into_any_element();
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
        // Before a prune the tracks only need to know where each tile is: once per layout.
        let track = this.map_tweens.changed((cur, w, h, layout.items.len(), folder_bytes)) || pruning;
        for t in tiles.into_iter().filter(|t| t.w >= 2 && t.h >= 2) {
            let id = layout.items[t.index];
            // 3 px between tiles, or 1 px around tiny ones, which would be more gap than tile.
            let gap = if t.w.min(t.h) < 14 { 1 } else { 3 };
            let target = Rect { x: t.x as f32, y: t.y as f32, w: (t.w - gap) as f32, h: (t.h - gap) as f32 };
            if !track {
                placed.push((t, target, 1.0));
                continue;
            }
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
    if !seen.is_empty() {
        this.map_tweens.keep_only(&seen);
    }
    if busy || this.recycle.is_some() {
        window.request_animation_frame();
    }
    let Some(layout) = &this.layout else { return area.into_any_element() };
    let map = this.map.as_ref().unwrap();
    let d = &this.decisions;
    let editable = this.editable();
    let job = this.recycle.clone();
    // Tiles too small for a label are painted as plain rectangles: a folder can have
    // thousands, and an element each made every redraw several times slower.
    let moves = |id| job.as_ref().is_some_and(|j| j.ids.contains(&id));
    let (large, small): (Vec<_>, Vec<_>) = placed.into_iter().partition(|(t, _, _)| labelled(t) || moves(layout.items[t.index]));
    let small: Vec<Small> = small
        .into_iter()
        .map(|(t, rect, opacity)| {
            let id = layout.items[t.index];
            let (fill, note) = this.lens.look(map, id, c).map_or_else(|| (fill(map_state(map, id, d), c), None), |l| (l.fill, l.note));
            Small { id, rect, fill: fill.opacity(opacity), selected: this.selected == Some(id), note }
        })
        .collect();
    let specks = (!small.is_empty()).then(|| specks(small, map, d, c, window, cx));
    let blocks: Vec<_> = large
        .into_iter()
        .map(|(t, r, opacity)| {
            let id = layout.items[t.index];
            let n = &map.nodes[id];
            let st = map_state(map, id, d);
            let look = this.lens.look(map, id, c);
            let (fill, ink) = look.as_ref().map_or_else(|| (fill(st, c), c.tile_ink), |l| (l.fill, l.ink));
            let note = look.and_then(|l| l.note);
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
                .text_color(ink)
                .tooltip(crate::tooltip::text(about(&n.name, n.bytes, st, note.as_deref()), c))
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
            if labelled(&t) {
                let wide = t.w > 170;
                let big = t.w > 260 && t.h > 110;
                let mut label = div()
                    .flex_1()
                    .min_w_0()
                    .p(px(if wide { 15. } else { 5. }))
                    .child(lines(div().font_weight(FontWeight::SEMIBOLD).text_size(px(if big { 21. } else { 13. })), 1).child(n.name.to_string()));
                if t.h > 63 {
                    let pct = (n.bytes as f64 / folder_bytes as f64 * 100.0).round();
                    let share = note.unwrap_or_else(|| format!("{pct} %"));
                    label = label.child(lines(div(), 1).child(format!("{}   ·   {share}", format::size(n.bytes))));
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
                        button = button.cursor_pointer().hover(|s| s.bg(ink.opacity(0.14))).on_click(cx.listener(move |this, _, _, cx| {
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
    area.children(specks)
        .children(blocks)
        .with_animation(("enter", cur), Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()), |el, t| el.opacity(t))
        .into_any_element()
}

/// What the map shows for a folder without anything to draw.
fn empty(nothing: bool, c: Palette) -> impl IntoElement {
    let text = if nothing { "Esta carpeta está vacía" } else { "Lo que hay aquí no ocupa espacio" };
    div().size_full().flex().flex_col().items_center().justify_center().gap(px(10.)).text_color(c.muted).child(icon('\u{E8B7}', 40.)).child(div().text_size(px(14.)).child(text))
}

/// Tooltip of a tile: its whole name, and below its size, its state and what the lens says.
fn about(name: &str, bytes: u64, state: State, note: Option<&str>) -> String {
    let note = note.map_or_else(String::new, |n| format!(" · {n}"));
    format!("{name}\n{} · {}{note}", format::size(bytes), state.label())
}

/// Whether a tile has room for its name.
fn labelled(t: &Tile) -> bool {
    t.w > 58 && t.h > 29
}

fn fill(state: State, c: Palette) -> Hsla {
    match state {
        State::Safe => c.safe,
        State::Review => c.review,
        State::Keep => c.keep,
    }
}

/// A tile without a label.
struct Small {
    id: NodeId,
    rect: Rect,
    fill: Hsla,
    selected: bool,
    note: Option<String>,
}

/// Every small tile in one layer, which works out the tile under the mouse by itself. Only
/// that one becomes an element, to have a tooltip.
fn specks(small: Vec<Small>, map: &Map, d: &state::Decisions, c: Palette, window: &mut Window, cx: &mut Cx) -> gpui::AnyElement {
    let hovered = window.use_keyed_state("hovered-speck", cx, |_, _| None::<NodeId>);
    let tip = hovered.read(cx).and_then(|id| small.iter().find(|s| s.id == id)).map(|s| {
        let (r, n) = (s.rect, &map.nodes[s.id]);
        div()
            .id(("speck", s.id))
            .absolute()
            .left(px(r.x))
            .top(px(r.y))
            .w(px(r.w))
            .h(px(r.h))
            .cursor_pointer()
            .tooltip(crate::tooltip::text(about(&n.name, n.bytes, map_state(map, s.id, d), s.note.as_deref()), c))
    });
    let small = Rc::new(small);
    let origin = Rc::new(Cell::new(Point::<Pixels>::default()));
    let under = {
        let (small, origin) = (small.clone(), origin.clone());
        Rc::new(move |at: Point<Pixels>| {
            let (x, y) = (f32::from(at.x - origin.get().x), f32::from(at.y - origin.get().y));
            small.iter().find(|s| x >= s.rect.x && y >= s.rect.y && x < s.rect.x + s.rect.w && y < s.rect.y + s.rect.h).map(|s| s.id)
        })
    };
    let (over, pressed) = (under.clone(), under.clone());
    let paint = canvas(
        move |bounds, _, _| origin.set(bounds.origin),
        move |bounds, (), window, _| {
            // They never overlap, so one layer spares GPUI from working out their order.
            window.paint_layer(bounds, |window| {
                for s in small.iter() {
                    let at = Bounds::new(bounds.origin + point(px(s.rect.x), px(s.rect.y)), size(px(s.rect.w), px(s.rect.h)));
                    let edge = if s.selected { px(2.) } else { px(0.) };
                    let corner = px(s.rect.w.min(s.rect.h).min(8.) / 4.);
                    window.paint_quad(quad(at, corner, s.fill, edge, c.selection, BorderStyle::default()));
                }
            });
        },
    );
    div()
        .id("specks")
        .absolute()
        .size_full()
        .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
            let now = over(e.position);
            if *hovered.read(cx) != now {
                hovered.update(cx, |h, cx| {
                    *h = now;
                    cx.notify();
                });
            }
        }))
        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
            let Some(id) = under(e.position()) else { return };
            this.select(id, cx);
            if e.click_count() == 2 && this.map.as_ref().is_some_and(|m| m.nodes[id].dir) {
                this.show_map(Some(id), cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                let Some(id) = pressed(e.position) else { return };
                this.selected = Some(id);
                this.menu = Some((id, e.position));
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(paint.absolute().size_full())
        .children(tip)
        .into_any_element()
}

/// Direction of an arrow key.
#[derive(Clone, Copy)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// The tile next to `from` in the direction `way`: the closest one past that edge, and among
/// those touching it, the one best aligned.
fn next_tile(tiles: &[Tile], from: usize, way: Way) -> Option<usize> {
    let a = tiles.iter().find(|t| t.index == from)?;
    // Along the direction, and across it: gap between the tiles, then distance of centres.
    let gap = |a0: i32, a1: i32, b0: i32, b1: i32| (b0 - a1).max(a0 - b1).max(0);
    tiles
        .iter()
        .filter(|b| match way {
            Way::Left => b.x + b.w <= a.x,
            Way::Right => b.x >= a.x + a.w,
            Way::Up => b.y + b.h <= a.y,
            Way::Down => b.y >= a.y + a.h,
        })
        .min_by_key(|b| {
            let (across, along) = (gap(a.x, a.x + a.w, b.x, b.x + b.w), gap(a.y, a.y + a.h, b.y, b.y + b.h));
            let (dx, dy) = ((2 * a.x + a.w - 2 * b.x - b.w).abs(), (2 * a.y + a.h - 2 * b.y - b.h).abs());
            match way {
                Way::Left | Way::Right => (across + 2 * along, dy),
                Way::Up | Way::Down => (along + 2 * across, dx),
            }
        })
        .map(|t| t.index)
}

impl Miga {
    /// Selects the neighbour of the selected tile, or the largest tile when none is.
    pub fn select_next(&mut self, way: Way, cx: &mut Cx) {
        let Some(layout) = &self.layout else { return };
        let mut tiles = vec![];
        if let Some(split) = &layout.split {
            let size = self.map_size.get();
            split.place(0, 0, f32::from(size.width) as i32, f32::from(size.height) as i32, &mut tiles);
        }
        tiles.retain(|t| t.w >= 2 && t.h >= 2);
        let next = match layout.items.iter().position(|&i| Some(i) == self.selected) {
            Some(from) => next_tile(&tiles, from, way),
            None => tiles.iter().map(|t| t.index).min(),
        };
        if let Some(id) = next.map(|i| layout.items[i]) {
            self.select(id, cx);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_reach_the_neighbour_on_that_side() {
        // 0 fills the left half; 1 and 2 share the right one, with 3 beside 2.
        let t = |index, x, y, w, h| Tile { index, x, y, w, h };
        let tiles = [t(0, 0, 0, 50, 100), t(1, 50, 0, 50, 40), t(2, 50, 40, 25, 60), t(3, 75, 40, 25, 60)];
        let go = |from, way| next_tile(&tiles, from, way);
        assert_eq!(go(0, Way::Right), Some(2), "best aligned of the two that touch");
        assert_eq!(go(2, Way::Right), Some(3));
        assert_eq!(go(3, Way::Left), Some(2));
        assert_eq!((go(3, Way::Up), go(2, Way::Up)), (Some(1), Some(1)));
        assert_eq!((go(0, Way::Left), go(0, Way::Up), go(3, Way::Down)), (None, None, None));
    }
}
