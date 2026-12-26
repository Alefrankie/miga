//! Full-window image viewer: zoom 1–12× in ×1.2 steps (wheel or +/−), pan by dragging or
//! with the arrows (24 px), Esc or double click to close.

use crate::app::{Cx, Miga};
use gpui::{
    Animation, AnimationExt, ClickEvent, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, div, img, point, prelude::*, px, rgba,
};
use std::{path::PathBuf, time::Duration};

pub struct Viewer {
    pub path: PathBuf,
    pub name: String,
    /// Pixel size of the image, when its header could be read.
    pub size: Option<(usize, usize)>,
    pub zoom: f32,
    pub pan: Point<Pixels>,
    drag: Option<Point<Pixels>>,
}

impl Miga {
    pub fn open_viewer(&mut self, path: String, name: String, cx: &mut Cx) {
        let size = imagesize::size(&path).ok().map(|s| (s.width, s.height));
        self.viewer = Some(Viewer { path: PathBuf::from(path), name, size, zoom: 1.0, pan: point(px(0.), px(0.)), drag: None });
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32) {
        if let Some(v) = &mut self.viewer {
            v.zoom = (v.zoom * factor).clamp(1.0, 12.0);
            if v.zoom <= 1.0 {
                v.pan = point(px(0.), px(0.));
            }
        }
    }

    pub fn viewer_key(&mut self, key: &str, cx: &mut Cx) {
        let Some(v) = &mut self.viewer else { return };
        let step = px(24.);
        match key {
            "escape" => self.viewer = None,
            "+" | "=" => self.zoom_by(1.2),
            "-" => self.zoom_by(1.0 / 1.2),
            "left" => v.pan.x += step,
            "right" => v.pan.x -= step,
            "up" => v.pan.y += step,
            "down" => v.pan.y -= step,
            _ => return,
        }
        cx.notify();
    }
}

pub fn render(this: &Miga, cx: &mut Cx) -> Option<gpui::AnyElement> {
    let v = this.viewer.as_ref()?;
    let caption = match v.size {
        Some((w, h)) => format!(
            "{}   ·   {w} × {h}   ·   Rueda o +/− para acercar · Arrastra o usa las flechas para mover · Esc para cerrar",
            v.name
        ),
        None => format!("{}   ·   Rueda o +/− para acercar · Arrastra o usa las flechas para mover · Esc para cerrar", v.name),
    };
    let zoom = v.zoom;
    let picture = div()
        .absolute()
        .inset(px(48.))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            // The image keeps its proportions inside the area; zooming scales that area.
            div().relative().left(v.pan.x).top(v.pan.y).size(gpui::relative(zoom)).child(
                img(v.path.clone()).size_full().object_fit(ObjectFit::Contain),
            ),
        );
    Some(
        div()
            .id("viewer")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x0A0C10EB))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| {
                let turn = match e.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(l) => l.y,
                };
                // Scrolling sideways, as touchpads also do, is not a zoom.
                if turn != 0. {
                    this.zoom_by(if turn > 0. { 1.2 } else { 1.0 / 1.2 });
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    if let Some(v) = &mut this.viewer {
                        v.drag = Some(e.position - v.pan);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if let Some(v) = &mut this.viewer
                    && let Some(start) = v.drag
                {
                    if e.pressed_button == Some(MouseButton::Left) {
                        v.pan = e.position - start;
                    } else {
                        v.drag = None;
                    }
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    this.viewer = None;
                    cx.notify();
                }
            }))
            .child(picture)
            .child(div().absolute().bottom(px(14.)).left_0().right_0().flex().justify_center().text_size(px(12.)).text_color(rgba(0xDCDCDCFF)).child(caption))
            .with_animation("viewer-in", Animation::new(Duration::from_millis(170)), |el, t| el.opacity(0.25 + 0.75 * t))
            .into_any_element(),
    )
}
