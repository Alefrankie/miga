//! The map screen: map, floating inspector, suggestions strip and right-click menu.

use crate::{
    app::{Cx, Miga, icon},
    inspector::WIDTH,
    state,
    verdict::verdict,
};
use gpui::{Bounds, DispatchPhase, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div, point, prelude::*, px};
use std::{cell::Cell, rc::Rc};

/// Where the map starts, below the bar.
const TOP: Pixels = px(52.);

impl Miga {
    /// Top-left of the inspector inside the workspace.
    pub fn inspector_origin(&self) -> Point<Pixels> {
        self.inspector_at.unwrap_or_else(|| point(self.ws_bounds.get().size.width - px(WIDTH + 40.), TOP + px(12.)))
    }

    /// Stops dragging the inspector and remembers where it was left.
    pub fn end_drag(&mut self, cx: &mut crate::app::Cx) {
        if self.dragging.take().is_some() {
            crate::store::save_inspector(self.inspector_at.map(|p| (f32::from(p.x), f32::from(p.y))));
            cx.notify();
        }
    }

    /// Moves the inspector, kept inside the workspace, and remembers the place.
    pub fn move_inspector(&mut self, at: Point<Pixels>) {
        self.inspector_at = Some(self.clamp_inspector(at));
        crate::store::save_inspector(self.inspector_at.map(|p| (f32::from(p.x), f32::from(p.y))));
    }

    /// The room between the bar and the strip.
    pub(crate) fn inspector_room(&self) -> Pixels {
        self.ws_bounds.get().size.height - TOP - self.lens.below() - px(12.)
    }

    /// Keeps the inspector inside the workspace, 8 px from the edges and clear of the
    /// bar and the strip below the map.
    pub(crate) fn clamp_inspector(&self, at: Point<Pixels>) -> Point<Pixels> {
        let ws = self.ws_bounds.get().size;
        let panel = self.inspector_size.get();
        let max_x = (ws.width - px(WIDTH + 8.)).max(px(8.));
        let max_y = (ws.height - panel.height - self.lens.below() - px(12.)).max(TOP);
        point(at.x.clamp(px(8.), max_x), at.y.clamp(TOP, max_y))
    }
}

pub fn render(this: &mut Miga, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    this.refresh_lens();
    let map = crate::treemap::render(this, window, cx);
    // Start loading the shell thumbnail when the preview tab shows something without one.
    if this.tab == crate::app::Tab::Preview
        && let (Some(map), Some(id)) = (&this.map, this.selected)
    {
        let n = &map.nodes[id];
        if !crate::preview::is_image(&n.name) && !(crate::preview::is_text(&n.name) && !n.dir) {
            let (path, dir) = (map.path(id), n.dir);
            this.thumbnail(id, path, dir, cx);
        }
    }
    let at = this.clamp_inspector(this.inspector_origin());
    let inspector = crate::inspector::render(this, cx);
    let bar = crate::lens::bar(this, window, cx);
    let suggest = crate::lens::strip(this, cx).unwrap_or_else(|| crate::suggest::render(this, cx));
    let menu = menu(this, cx);
    let dialog = crate::moving::render_dialog(this, cx);
    let drag = this.dragging.is_some().then(|| drag_listener(cx.entity()));
    let show_inspector = this.inspector_hidden.then(|| {
        crate::inspector::button("show-inspector", "Mostrar panel", false, this.colors)
            .on_click(cx.listener(|this, _, _, cx| {
                this.inspector_hidden = false;
                cx.notify();
            }))
    });
    div()
        .relative()
        .size_full()
        .child(measure_bounds(this.ws_bounds.clone()))
        .children(drag)
        .child(div().absolute().left(px(20.)).right(px(20.)).top(TOP).bottom(this.lens.below()).child(map))
        .child(div().absolute().left(px(20.)).right(px(20.)).top(px(12.)).child(bar))
        .child(div().absolute().left(at.x).top(at.y).child(inspector))
        .child(div().absolute().right(px(28.)).top(TOP + px(8.)).children(show_inspector))
        .child(div().absolute().left(px(20.)).right(px(20.)).bottom(px(16.)).child(suggest))
        .children(menu)
        .children(dialog)
}

/// While the inspector is dragged, follows the mouse at window level. Element listeners
/// only fire for the element under the cursor, and during a drag the cursor is on the
/// panel, which blocks the mouse from the map: most moves never arrived and the panel
/// jumped. The capture phase sees every move and release, wherever the cursor is.
fn drag_listener(view: gpui::Entity<Miga>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let moves = view.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                moves.update(cx, |this, cx| {
                    let Some(offset) = this.dragging else { return };
                    // A move without the button means it was released outside the window.
                    if e.pressed_button != Some(MouseButton::Left) {
                        this.end_drag(cx);
                        return;
                    }
                    this.inspector_at = Some(this.clamp_inspector(e.position - offset));
                    cx.notify();
                });
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    view.update(cx, |this, cx| this.end_drag(cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Records the workspace's bounds (origin included) and redraws when they change.
fn measure_bounds(cell: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if cell.get() != bounds {
                cell.set(bounds);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// Right-click menu on a tile: confirm or remove the confirmation, and move to the bin.
fn menu(this: &Miga, cx: &mut Cx) -> Option<gpui::AnyElement> {
    let c = this.colors;
    let (id, pos) = this.menu?;
    let map = this.map.as_ref()?;
    let v = verdict(map, id, &this.decisions, this.usage_owners.get(&id).map_or(&[][..], |v| v.as_slice()));
    let editable = this.editable();
    let item = |key: &'static str, glyph: char, label: &'static str, enabled: bool| {
        div()
            .id(key)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(4.))
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(c.hover)))
            .when(!enabled, |d| d.opacity(0.5))
            .child(icon(glyph, 14.))
            .child(label)
    };
    // The click position is in window coordinates; the menu lives in the workspace.
    let origin = this.ws_bounds.get().origin;
    let mut list = div()
        .id("menu")
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .absolute()
        .left(pos.x - origin.x)
        .top(pos.y - origin.y)
        .min_w(px(210.)).p(px(5.)).rounded(px(8.)).bg(c.panel).border_2().border_color(c.overlay_edge).shadow_lg();
    if let Some(label) = v.button() {
        list = list.child(item("menu-confirm", '\u{E73E}', label, editable).on_click(cx.listener(move |this, _, _, cx| this.confirm(id, cx))));
    }
    let can = editable && state::can_recycle(map, id, &this.decisions);
    let recycle = item("menu-recycle", '\u{E74D}', "Mover a la Papelera", can);
    list = list.child(if can { recycle.on_click(cx.listener(move |this, _, window, cx| this.request_recycle(id, window, cx))) } else { recycle });
    // A full-size layer behind the menu closes it on any click outside.
    Some(
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }),
            )
            .child(list)
            .into_any_element(),
    )
}
