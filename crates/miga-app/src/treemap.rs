//! The map: one level of the folder on screen, as proportional tiles.

use crate::{
    app::{Cx, Layout, Miga, icon},
    format,
    progress::measure,
    state::{self, State, items, map_state},
};
use gpui::{
    Animation, AnimationExt, ClickEvent, FontWeight, IntoElement, MouseButton, MouseDownEvent, Window, div, ease_out_quint, prelude::*,
    px,
};
use miga_model::layout::{Split, Tile};
use std::time::Duration;

pub fn render(this: &mut Miga, _window: &mut Window, cx: &mut Cx) -> gpui::AnyElement {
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
    let Some(layout) = &this.layout else { return area.into_any_element() };
    let map = this.map.as_ref().unwrap();
    let d = &this.decisions;
    let editable = this.editable();
    let blocks: Vec<_> = tiles
        .into_iter()
        .filter(|t| t.w >= 2 && t.h >= 2)
        .map(|t| {
            let id = layout.items[t.index];
            let n = &map.nodes[id];
            let st = map_state(map, id, d);
            let fill = match st {
                State::Safe => c.safe,
                State::Review => c.review,
                State::Keep => c.keep,
            };
            let dir = n.dir;
            let mut tile = div()
                .id(("tile", id))
                .absolute()
                .left(px(t.x as f32))
                .top(px(t.y as f32))
                .w(px((t.w - 3).max(1) as f32))
                .h(px((t.h - 3).max(1) as f32))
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
            tile
        })
        .collect();
    // Entering a folder fades its tiles in (260 ms); a new id per folder restarts it.
    area.children(blocks)
        .with_animation(("enter", cur), Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()), |el, t| el.opacity(t))
        .into_any_element()
}
