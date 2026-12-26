//! Full-window image viewer: zoom 1–12× in ×1.2 steps (wheel or +/−), pan by dragging or
//! with the arrows (24 px), Esc or double click to close.

use crate::{
    app::{Cx, Miga, icon},
    photo::{self, Detail},
    preview,
    tooltip::lines,
};
use gpui::{
    Animation, AnimationExt, ClickEvent, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, Size, canvas, div, img, point, prelude::*, px, rgba,
};
use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

/// Space around the picture.
const MARGIN: f32 = 48.;

pub struct Viewer {
    pub path: PathBuf,
    pub name: String,
    /// Pixel size of the image, when its header could be read.
    pub size: Option<(usize, usize)>,
    pub zoom: f32,
    pub pan: Point<Pixels>,
    drag: Option<Point<Pixels>>,
    /// Size of the area the picture fits in, known once drawn.
    area: Rc<Cell<Size<Pixels>>>,
}

/// The closest pan to `pan` that keeps the picture on screen: it moves only while it is larger
/// than the area, and never past its edges.
fn held(pan: Point<Pixels>, area: Size<Pixels>, picture: Option<(usize, usize)>, zoom: f32) -> Point<Pixels> {
    let (w, h) = (f32::from(area.width), f32::from(area.height));
    let (pw, ph) = picture.map_or((w, h), |(pw, ph)| (pw as f32, ph as f32));
    let fit = (w / pw).min(h / ph) * zoom;
    let hold = |v: Pixels, shown: f32, room: f32| {
        let most = ((shown - room) / 2.).max(0.);
        px(f32::from(v).clamp(-most, most))
    };
    point(hold(pan.x, pw * fit, w), hold(pan.y, ph * fit, h))
}

impl Viewer {
    fn pan_to(&mut self, pan: Point<Pixels>) {
        self.pan = held(pan, self.area.get(), self.size, self.zoom);
    }

    /// Zooms keeping still what is at `at`, measured from the centre of the area.
    fn zoom_by(&mut self, factor: f32, at: Point<Pixels>) {
        let before = self.zoom;
        self.zoom = (before * factor).clamp(1.0, 12.0);
        let by = self.zoom / before;
        self.pan_to(point(at.x - (at.x - self.pan.x) * by, at.y - (at.y - self.pan.y) * by));
    }
}

impl Miga {
    pub fn open_viewer(&mut self, path: String, name: String, cx: &mut Cx) {
        let path = PathBuf::from(path);
        // The preview already says it is only in the cloud.
        if std::fs::metadata(&path).is_ok_and(|m| miga_scan::only_online(&m)) {
            return;
        }
        let size = photo::size(&path);
        self.viewer = Some(Viewer { path, name, size, zoom: 1.0, pan: Point::default(), drag: None, area: Rc::default() });
        cx.notify();
    }

    fn close_viewer(&mut self, cx: &mut Cx) {
        self.viewer = None;
        photo::close(cx);
        cx.notify();
    }

    pub fn viewer_key(&mut self, key: &str, cx: &mut Cx) {
        let Some(v) = &mut self.viewer else { return };
        let step = px(24.);
        match key {
            "escape" => return self.close_viewer(cx),
            "+" | "=" => v.zoom_by(1.2, Point::default()),
            "-" => v.zoom_by(1.0 / 1.2, Point::default()),
            "left" => v.pan_to(v.pan + point(step, px(0.))),
            "right" => v.pan_to(v.pan - point(step, px(0.))),
            "up" => v.pan_to(v.pan + point(px(0.), step)),
            "down" => v.pan_to(v.pan - point(px(0.), step)),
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
    let (zoom, ink) = (v.zoom, rgba(0xDCDCDCFF).into());
    let picture = div()
        .absolute()
        .inset(px(MARGIN))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            // The image keeps its proportions inside the area; zooming scales that area.
            div().flex_none().relative().left(v.pan.x).top(v.pan.y).size(gpui::relative(zoom))
                // The preview's small copy is there at once, until the large one covers it.
                .child(img(photo::source(v.path.clone(), Detail::Preview)).absolute().size_full().object_fit(ObjectFit::Contain))
                .child(
                img(photo::source(v.path.clone(), Detail::Viewer))
                    .id("photo")
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .with_fallback(move || preview::note("No se pudo abrir esta imagen. Puede estar dañada.", ink)),
            ),
        )
        .child({
            let area = v.area.clone();
            canvas(move |bounds, _, _| area.set(bounds.size), |_, _, _, _| {}).absolute().size_full()
        });
    Some(
        div()
            .id("viewer")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x0A0C10EB))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, window, cx| {
                let turn = match e.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(l) => l.y,
                };
                // Scrolling sideways, as touchpads also do, is not a zoom.
                if turn != 0.
                    && let Some(v) = &mut this.viewer
                {
                    let all = window.viewport_size();
                    let at = e.position - point(all.width / 2., all.height / 2.);
                    v.zoom_by(if turn > 0. { 1.2 } else { 1.0 / 1.2 }, at);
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
                        v.pan_to(e.position - start);
                    } else {
                        v.drag = None;
                    }
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    this.close_viewer(cx);
                    cx.notify();
                }
            }))
            .child(picture)
            .child(
                div().absolute().bottom(px(14.)).left(px(MARGIN)).right(px(MARGIN)).text_center().text_size(px(12.)).text_color(ink).child(lines(div(), 1).child(caption)),
            )
            .child(
                div()
                    .id("close-viewer")
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .text_color(ink)
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFFFF1F)))
                    .tooltip(crate::tooltip::text("Cerrar", this.colors))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_viewer(cx);
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(icon('\u{E8BB}', 14.)),
            )
            .with_animation("viewer-in", Animation::new(Duration::from_millis(170)), |el, t| el.opacity(0.25 + 0.75 * t))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn viewer(zoom: f32) -> Viewer {
        let area = Rc::new(Cell::new(size(px(400.), px(400.))));
        // Twice as wide as tall: shown at 400×200 with no zoom.
        Viewer { path: PathBuf::new(), name: String::new(), size: Some((2000, 1000)), zoom, pan: Point::default(), drag: None, area }
    }

    #[test]
    fn the_picture_never_leaves_the_screen() {
        let mut v = viewer(1.);
        v.pan_to(point(px(90.), px(90.)));
        assert_eq!(v.pan, Point::default(), "it fits, so it stays centred");
        v.zoom = 3.;
        v.pan_to(point(px(-9999.), px(9999.)));
        assert_eq!(v.pan, point(px(-400.), px(100.)), "1200×600 in 400×400");
        v.zoom_by(1. / 12., Point::default());
        assert_eq!((v.zoom, v.pan), (1., Point::default()));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_mouse() {
        let mut v = viewer(3.);
        v.zoom_by(2., point(px(50.), px(-20.)));
        assert_eq!(v.pan, point(px(-50.), px(20.)));
    }
}
