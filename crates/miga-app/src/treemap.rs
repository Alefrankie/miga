//! The map: one level of the folder on screen, as proportional tiles.

use crate::{
    app::{Cx, Layout, Miga},
    format,
    progress::measure,
    state::{State, items, map_state},
};
use gpui::{Animation, AnimationExt, ClickEvent, FontWeight, IntoElement, Window, div, ease_out_quint, prelude::*, px};
use std::time::Duration;
use miga_model::layout::{Split, Tile};

pub fn render(this: &mut Miga, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let c = this.colors;
    let area = div().relative().size_full().child(measure(this.map_size.clone()));
    let (Some(map), Some(cur)) = (&this.map, this.current) else { return div().size_full() };
    let size = this.map_size.get();
    let (w, h) = (f32::from(size.width) as i32, f32::from(size.height) as i32);
    let folder = &map.nodes[cur];
    if folder.bytes == 0 {
        return div().size_full().p(px(20.)).child(area.child(div().text_color(c.muted).child("Carpeta sin bytes visibles")));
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
    let Some(layout) = &this.layout else { return div().size_full().px(px(20.)).pt(px(16.)).pb(px(20.)).child(area) };
    let map = this.map.as_ref().unwrap();
    let blocks: Vec<_> = tiles
        .into_iter()
        .filter(|t| t.w >= 2 && t.h >= 2)
        .map(|t| {
            let id = layout.items[t.index];
            let n = &map.nodes[id];
            let state = map_state(n, &this.decisions);
            let fill = match state {
                State::Safe => c.safe,
                State::Review => c.review,
                State::Keep => c.keep,
            };
            let selected = this.selected == Some(id);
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
                .border_color(if selected { c.selection } else { gpui::transparent_black() })
                .overflow_hidden()
                .cursor_pointer()
                .text_color(c.tile_ink)
                .tooltip(crate::tooltip::text(format!("{} | {}", n.name, state.label()), c))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.selected = Some(id);
                    if e.click_count() == 2 && dir {
                        this.show_map(Some(id), cx);
                    }
                    cx.notify();
                }));
            if t.w > 58 && t.h > 29 {
                let big = t.w > 260 && t.h > 110;
                let mut label = div()
                    .p(px(if t.w > 170 { 15. } else { 5. }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(if big { 21. } else { 13. })).truncate().child(n.name.clone()));
                if t.h > 63 {
                    let pct = (n.bytes as f64 / folder.bytes as f64 * 100.0).round();
                    label = label.child(div().whitespace_nowrap().child(format!("{}   ·   {pct} %", format::size(n.bytes))));
                }
                tile = tile.child(label);
            }
            tile
        })
        .collect();
    // Entering a folder fades its tiles in (260 ms); a new id per folder restarts it.
    let tiles = area.children(blocks).with_animation(("enter", cur), Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()), |el, t| {
        el.opacity(t)
    });
    div().size_full().px(px(20.)).pt(px(16.)).pb(px(20.)).child(tiles)
}
