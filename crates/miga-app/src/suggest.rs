//! Suggestions strip at the bottom of the map (ui_spec.md, "Suggestions strip").

use crate::{
    app::{Cx, Miga, icon, strong},
    format,
    state::{self, State, map_state},
    theme::Palette,
};
use gpui::{IntoElement, div, prelude::*, px};
use miga_model::NodeId;

const PAGE: usize = 40;

/// `name` cut to 26 characters: the first 24 and an ellipsis.
fn short(name: &str) -> String {
    if name.chars().count() <= 26 { name.to_string() } else { format!("{}…", name.chars().take(24).collect::<String>()) }
}

pub fn render(this: &Miga, cx: &mut Cx) -> gpui::AnyElement {
    let c = this.colors;
    let (Some(map), Some(cur)) = (&this.map, this.current) else { return div().into_any_element() };
    let all = this.suggestions();
    let strip = div().occlude().flex().flex_col().gap(px(10.)).px(px(16.)).py(px(12.)).min_h(px(56.)).rounded(px(16.)).bg(c.panel).border_1().border_color(c.line).shadow_lg();
    if all.is_empty() {
        return strip
            .justify_center()
            .text_color(c.muted)
            .child("Nada que proponer aquí. Todo lo de esta carpeta es mejor conservarlo.")
            .into_any_element();
    }
    let total = |ids: &[NodeId]| ids.iter().map(|&i| map.nodes[i].bytes).sum::<u64>();
    let toggle = div()
        .id("suggest-toggle")
        .px(px(12.))
        .py(px(6.))
        .rounded(px(17.))
        .border_2()
        .border_color(if this.suggest_open { c.accent } else { c.line })
        .tab_index(0)
        .focus(|s| s.border_color(c.ink))
        .cursor_pointer()
        .hover(|s| s.bg(c.hover))
        .on_click(cx.listener(|this, _, _, cx| {
            this.suggest_open = !this.suggest_open;
            this.suggest_page = 0;
            cx.notify();
        }))
        .child(if this.suggest_open { "Cerrar ⌄".to_string() } else { format!("Ver todas ({}) ⌃", all.len()) });
    if !this.suggest_open {
        let top: Vec<NodeId> = all.iter().copied().take(3).collect();
        let chips = top.iter().map(|&id| {
            let n = &map.nodes[id];
            let (fill, _, _) = c.state(map_state(map, id, &this.decisions));
            div()
                .id(("chip", id))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(17.))
                .bg(c.surface)
                .border_2()
                .border_color(c.line)
                .tab_index(0)
                .focus(|s| s.border_color(c.accent))
                .cursor_pointer()
                .hover(|s| s.bg(c.hover))
                .tooltip(crate::tooltip::text(map.path(id), c))
                .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx)))
                .child(div().size(px(9.)).rounded(px(3.)).bg(fill))
                .child(div().whitespace_nowrap().child(format!("{} · {}", short(&n.name), format::size(n.bytes))))
                .when(state::can_recycle(map, id, &this.decisions), |d| d.child(confirm_button(this, id, cx)))
        }).collect::<Vec<_>>();
        return strip
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(strong(format!("Empieza por aquí · {}", format::size(total(&top))), 14.).whitespace_nowrap())
                    .child(div().flex().flex_1().min_w_0().gap(px(8.)).overflow_hidden().children(chips))
                    .child(toggle),
            )
            .into_any_element();
    }
    let pages = all.len().div_ceil(PAGE);
    let page = this.suggest_page.min(pages - 1);
    let pending = this.pending();
    let confirmed = this.confirmed_here();
    let bulk = if !pending.is_empty() {
        Some((format!("Marcar {} para eliminar · {}", pending.len(), format::size(total(&pending))), true))
    } else if !confirmed.is_empty() {
        Some((format!("Quitar {} de la selección", confirmed.len()), false))
    } else {
        None
    };
    let rows = all[page * PAGE..((page + 1) * PAGE).min(all.len())].iter().map(|&id| {
        let n = &map.nodes[id];
        let st = map_state(map, id, &this.decisions);
        let (fill, _, _) = c.state(st);
        div()
            .id(("row", id))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(10.))
            .border_2()
            .border_color(gpui::transparent_black())
            .tab_index(0)
            .focus(|s| s.border_color(c.accent))
            .cursor_pointer()
            .hover(|s| s.bg(c.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx)))
            .child(div().size(px(10.)).rounded(px(3.)).bg(fill))
            .child(div().flex_1().min_w_0().truncate().child(n.name.to_string()))
            .child(div().text_size(px(12.)).text_color(c.muted).child(st.label()))
            .child(strong(format::size(n.bytes), 13.).min_w(px(80.)).text_right())
            .child(if state::can_recycle(map, id, &this.decisions) { confirm_button(this, id, cx).into_any_element() } else { div().w(px(24.)).into_any_element() })
    }).collect::<Vec<_>>();
    let mut pager = div().flex().items_center().gap(px(8.));
    if pages > 1 {
        pager = pager
            .child(crate::inspector::button("prev", "Anterior", false, c).on_click(cx.listener(|this, _, _, cx| {
                this.suggest_page = this.suggest_page.saturating_sub(1);
                cx.notify();
            })))
            .child(div().text_color(c.muted).child(format!("Página {} de {pages}", page + 1)))
            .child(crate::inspector::button("next", "Siguiente", false, c).on_click(cx.listener(move |this, _, _, cx| {
                this.suggest_page = (this.suggest_page + 1).min(pages - 1);
                cx.notify();
            })));
    }
    let editable = this.editable();
    strip
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(strong(format!("Sugerencias en {} · {} · {}", map.nodes[cur].name, all.len(), format::size(total(&all))), 14.).flex_1())
                .when_some(bulk.filter(|_| editable), |d, (label, confirm)| {
                    d.child(
                        div()
                            .id("bulk")
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .border_2()
                            .border_color(c.accent)
                            .tab_index(0)
                            .focus(|s| s.border_color(c.ink))
                            .bg(c.accent)
                            .text_color(c.on_accent)
                            .cursor_pointer()
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| if confirm { this.confirm_all(cx) } else { this.clear_all(cx) })),
                    )
                })
                .child(toggle),
        )
        .child(div().text_size(px(12.)).text_color(c.muted).child(
            "Marcar no mueve nada todavía. Revisa la selección antes de moverla. En duplicados se conserva la copia con el nombre más corto.",
        ))
        .child(div().id("suggest-rows").max_h(px(320.)).overflow_y_scroll().flex().flex_col().children(rows))
        .child(pager)
        .into_any_element()
}

fn confirm_button(this: &Miga, id: NodeId, cx: &mut Cx) -> gpui::Stateful<gpui::Div> {
    let c: Palette = this.colors;
    let map = this.map.as_ref().unwrap();
    let safe = map_state(map, id, &this.decisions) == State::Safe;
    let tip = if safe { "Quitar de la selección para eliminar" } else { "Marcar para eliminar; no se mueve todavía" };
    div()
        .id(("confirm", id))
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_2()
        .border_color(gpui::transparent_black())
        .tab_index(0)
        .focus(|s| s.border_color(c.accent))
        .text_color(if safe { c.safe_ink } else { c.ink })
        .cursor_pointer()
        .hover(|s| s.bg(c.hover))
        .tooltip(crate::tooltip::text(tip, c))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.confirm(id, cx);
        }))
        .child(icon(if safe { '\u{E73E}' } else { '\u{E930}' }, 11.))
}
