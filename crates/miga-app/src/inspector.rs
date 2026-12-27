//! Floating inspector: verdict, tabs (Resumen, Vista previa, Detalles) and actions.

use crate::{
    app::{Cx, Miga, Tab, strong},
    format,
    state::{self, State, map_state},
    system,
    theme::Palette,
    verdict::verdict,
};
use gpui::{ClickEvent, FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, div, point, prelude::*, px, relative};

pub const WIDTH: f32 = 360.;
/// With less room than this, only the buttons that mark and move are always in view.
const LOW: f32 = 340.;

pub fn render(this: &Miga, cx: &mut Cx) -> gpui::AnyElement {
    if this.inspector_hidden {
        return div().into_any_element();
    }
    let c = this.colors;
    let (Some(map), Some(cur), Some(id)) = (&this.map, this.current, this.selected) else { return div().into_any_element() };
    let n = &map.nodes[id];
    let path = map.path(id);
    let v = verdict(map, id, &this.decisions, this.usage_owners.get(&id).map_or(&[][..], |v| v.as_slice()));
    let (fill, soft, ink) = c.state(v.state);
    let editable = this.editable();

    let card = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(soft)
        .text_color(ink)
        .child(div().flex().items_center().gap(px(8.)).child(div().size(px(9.)).rounded(px(3.)).bg(fill)).child(strong(v.title.clone(), 14.)))
        .child(div().text_size(px(12.)).child(v.reason()));

    let tabs = div().flex().gap(px(4.)).border_b_1().border_color(c.line).children(
        [(Tab::Summary, "Resumen"), (Tab::Preview, "Vista previa"), (Tab::Details, "Detalles")].map(|(tab, label)| {
            let on = this.tab == tab;
            div()
                .id(label)
                .px(px(8.))
                .py(px(10.))
                .border_b_2()
                .border_color(if on { c.accent } else { gpui::transparent_black() })
                .text_color(if on { c.ink } else { c.muted })
                .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                .cursor_pointer()
                .hover(|s| s.text_color(c.ink))
                .tab_index(0)
                .focus(|s| s.bg(c.soft).text_color(c.ink))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = tab;
                    cx.notify();
                }))
                .child(label)
        }),
    );

    let body = match this.tab {
        Tab::Summary => summary(this, id, cur, &path, cx),
        Tab::Preview => {
            let thumb = this.thumbs.get(&id).cloned().flatten();
            let preview = crate::preview::render(&path, &n.name, n.dir, thumb, c);
            if crate::preview::is_image(&n.name) && !n.dir {
                let (p, name) = (path.clone(), n.name.to_string());
                div()
                    .id("preview")
                    .border_2()
                    .border_color(gpui::transparent_black())
                    .rounded(px(8.))
                    .tab_index(0)
                    .focus(|s| s.border_color(c.accent))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_viewer(p.clone(), name.clone(), cx)))
                    .child(preview)
                    .into_any_element()
            } else {
                preview
            }
        }
        Tab::Details => div().text_size(px(13.)).line_height(px(20.)).child(v.detail.clone()).into_any_element(),
    };

    let safe = v.state == State::Safe;
    let movable = editable && state::can_recycle(map, id, &this.decisions);
    let mut footer = div().flex().flex_wrap().gap(px(8.));
    if let Some(label) = v.button() {
        let primary = !(safe && movable);
        let b = button(("action", id), label, primary, c).tooltip(crate::tooltip::text(v.action.unwrap_or_default(), c));
        footer = footer.child(if editable { b.on_click(cx.listener(move |this, _, _, cx| this.confirm(id, cx))) } else { b.opacity(0.48) });
    }
    if movable {
        // Primary once confirmed; before that it reads as a warning.
        let b = button(("recycle", id), "Mover a la Papelera", safe, c);
        let b = if safe { b } else { b.text_color(c.danger) };
        footer = footer.child(b.on_click(cx.listener(move |this, _, window, cx| this.request_recycle(id, window, cx))));
    }
    // In a low window only what decides stays pinned, so the verdict above keeps in view.
    let low = this.inspector_room() < px(LOW);
    let mut more = div().flex().flex_wrap().gap(px(8.));
    if n.dir && Some(id) != this.current {
        more = more.child(button("enter", "Abrir carpeta", false, c).on_click(cx.listener(move |this, _, _, cx| this.show_map(Some(id), cx))));
    }
    more = more.child(
        button("explorer", "Mostrar en el Explorador", false, c)
            .bg(gpui::transparent_black())
            .border_color(gpui::transparent_black())
            .text_color(c.muted)
            .on_click(cx.listener(move |this, _, _, cx| this.show_in_explorer(id, cx))),
    );
    let hint = v.hint().or_else(|| (v.action.is_none() && !n.dir).then(|| "Miga no propone quitar este elemento.".to_string()));

    let hint = hint.map(|h| div().text_size(px(12.)).text_color(c.muted).child(h));
    let (pinned, inside) = if low { ((None, None), (Some(more), hint)) } else { ((Some(more), hint), (None, None)) };
    let panel = div()
        .id("inspector")
        // Clicks on the panel must not reach the tiles underneath.
        .occlude()
        .relative()
        .child(crate::progress::measure(this.inspector_size.clone()))
        .w(px(WIDTH))
        .max_h(this.inspector_room().max(px(200.)))
        .flex()
        .flex_col()
        .rounded(px(16.))
        .bg(c.panel)
        .border_1()
        .border_color(c.line)
        .shadow_lg()
        .child(grip(this, c, cx))
        .child(
            // In a low window this part scrolls, and the actions below stay in view.
            div()
                .id("inspector-facts")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(10.))
                .px(px(18.))
                .child(div().flex().justify_between().gap(px(8.)).child(crate::tooltip::lines(strong(n.name.to_string(), 16.).flex_1().min_w_0(), 1)).child(div().text_color(c.muted).child(format::size(n.bytes))))
                .child(card)
                .child(tabs)
                .child(div().id("inspector-body").flex_none().when_some(body_height(this), |d, h| d.max_h(h).overflow_y_scroll()).child(body))
                .children(inside.0)
                .children(inside.1),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(10.))
                .px(px(18.))
                .pt(px(10.))
                .pb(px(16.))
                .child(footer.children(pinned.0))
                .children(pinned.1),
        );
    panel.into_any_element()
}

/// Up to 300 px, less when the window is too low for the whole panel above the
/// suggestions strip. 390 px is everything in the panel except the tab body. When not even
/// 120 px are left, `None`: the panel scrolls as a whole instead of a scroll inside another.
fn body_height(this: &Miga) -> Option<gpui::Pixels> {
    let free = this.ws_bounds.get().size.height - px(96. + 16. + 390.);
    (free >= px(120.)).then(|| free.min(px(300.)))
}

/// Drag handle; arrows move the inspector 16 px, Home or a double click put it back.
fn grip(this: &Miga, c: Palette, cx: &mut Cx) -> impl IntoElement {
    div()
        .id("grip")
        .track_focus(&this.grip_focus)
        .flex_none()
        .h(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_grab()
        .tooltip(crate::tooltip::text("Arrastra o usa las flechas para mover · Inicio para restablecer", c))
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            let step = px(16.);
            let at = this.inspector_origin();
            let next = match e.keystroke.key.as_str() {
                "left" => point(at.x - step, at.y),
                "right" => point(at.x + step, at.y),
                "up" => point(at.x, at.y - step),
                "down" => point(at.x, at.y + step),
                "home" => {
                    this.inspector_at = None;
                    crate::store::save_inspector(None);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                _ => return,
            };
            this.move_inspector(next);
            cx.stop_propagation();
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, window, cx| {
                window.focus(&this.grip_focus);
                let at = this.clamp_inspector(this.inspector_origin());
                this.dragging = Some(e.position - at);
                cx.notify();
            }),
        )
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
        .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
            if e.click_count() == 2 {
                this.inspector_at = None;
                crate::store::save_inspector(None);
                cx.notify();
            }
        }))
        .relative()
        .child(div().w(px(36.)).h(px(4.)).rounded(px(2.)).bg(c.line))
        .child(
            div()
                .id("close-inspector")
                .absolute()
                .right(px(8.))
                .top(px(2.))
                .px(px(6.))
                .py(px(1.))
                .rounded(px(4.))
                .text_size(px(13.))
                .text_color(c.muted)
                .cursor_pointer()
                .hover(|s| s.text_color(c.ink).bg(c.line))
                .tooltip(crate::tooltip::text("Ocultar panel", c))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.inspector_hidden = true;
                    this.dragging = None;
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child("×"),
        )
}

/// What the Resumen tab shows about one node, worked out once per selection: it reads the
/// disk and the registry, counts every file inside and sorts the children, which is far
/// too slow to repeat on each frame while the panel is dragged or the map animates.
pub struct Facts {
    key: (usize, u64, usize, usize),
    rows: Vec<(&'static str, String)>,
    top: Vec<usize>,
}

fn cached<'a>(this: &'a Miga, id: usize, path: &str) -> std::cell::RefMut<'a, Facts> {
    let map = this.map.as_ref().unwrap();
    let n = &map.nodes[id];
    // Node, size, children and arena size change whenever the map or the node does.
    let key = (id, n.bytes, n.children.len(), map.nodes.len());
    let mut slot = this.facts.borrow_mut();
    if slot.as_ref().is_none_or(|f| f.key != key) {
        let mut rows = vec![("Tipo", system::friendly_type(&n.name, n.dir))];
        if let Ok(m) = std::fs::metadata(path) {
            if let Ok(t) = m.modified() {
                rows.push(("Modificado", format::date(t)));
            }
            if let Ok(t) = m.created() {
                rows.push(("Creado", format::date(t)));
            }
        }
        if n.dir {
            rows.push(("Archivos", format::count(map.count_files(id))));
        }
        let top = if n.dir { state::items(map, id).into_iter().take(3).collect() } else { vec![] };
        *slot = Some(Facts { key, rows, top });
    }
    std::cell::RefMut::map(slot, |s| s.as_mut().unwrap())
}

fn facts(this: &Miga, id: usize, path: &str) -> Vec<(&'static str, String)> {
    cached(this, id, path).rows.clone()
}

fn facts_top(this: &Miga, id: usize) -> Vec<usize> {
    let path = this.map.as_ref().map(|m| m.path(id)).unwrap_or_default();
    cached(this, id, &path).top.clone()
}

fn summary(this: &Miga, id: usize, cur: usize, path: &str, cx: &mut Cx) -> gpui::AnyElement {
    let c = this.colors;
    let map = this.map.as_ref().unwrap();
    let n = &map.nodes[id];
    let share = if id == cur { 1.0 } else { n.bytes as f32 / map.nodes[cur].bytes.max(1) as f32 };
    let amount = if id == cur {
        format!("{} · {}", format::size(n.bytes), if n.dir { "Carpeta" } else { "Archivo" })
    } else {
        format!("{} · {} % de {}", format::size(n.bytes), (share * 100.0).round(), map.nodes[cur].name)
    };
    let facts = facts(this, id, path);
    let mut out = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().h(px(5.)).rounded(px(3.)).bg(c.line).child(div().h_full().rounded(px(3.)).bg(c.ink).w(relative(share.max(0.006)))))
        .child(div().text_size(px(13.)).child(amount))
        .child(div().flex().flex_col().gap(px(4.)).children(facts.into_iter().map(|(k, v)| {
            div().flex().gap(px(10.)).text_size(px(12.)).child(div().w(px(80.)).text_color(c.muted).child(k)).child(div().flex_1().child(v))
        })));
    if n.dir && id != cur {
        let top = facts_top(this, id);
        if !top.is_empty() {
            out = out.child(strong("Lo más grande dentro", 13.)).children(top.into_iter().map(|k| {
                let (fill, _, _) = c.state(map_state(map, k, &this.decisions));
                div()
                    .id(("inside", k))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_2()
                    .border_color(gpui::transparent_black())
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hover))
                    .tab_index(0)
                    .focus(|s| s.border_color(c.accent))
                    .on_click(cx.listener(move |this, _, _, cx| this.reveal(k, cx)))
                    .child(div().size(px(9.)).rounded(px(3.)).bg(fill))
                    .child(div().flex_1().min_w_0().truncate().child(map.nodes[k].name.to_string()))
                    .child(div().text_size(px(12.)).text_color(c.muted).child(format::size(map.nodes[k].bytes)))
            }));
        }
    }
    out.child(div().text_size(px(12.)).text_color(c.muted).child(path.to_string())).into_any_element()
}

/// The shared button, which Tab reaches.
pub fn button(id: impl Into<gpui::ElementId>, text: &'static str, primary: bool, c: Palette) -> gpui::Stateful<gpui::Div> {
    let b = div().id(id).px(px(14.)).py(px(8.)).rounded(px(8.)).border_2().cursor_pointer().whitespace_nowrap().tab_index(0).child(text);
    if primary {
        b.bg(c.accent).border_color(c.accent).text_color(c.on_accent).font_weight(FontWeight::SEMIBOLD).hover(|s| s.opacity(0.9)).focus(|s| s.border_color(c.ink))
    } else {
        b.bg(c.panel).border_color(c.line).hover(|s| s.bg(c.hover)).focus(|s| s.border_color(c.accent))
    }
}
