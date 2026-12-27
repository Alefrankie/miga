//! Recycle Bin flow on the UI side: confirmation dialog, progress, then prune or rescan.

use crate::{
    app::{Cx, Miga},
    format,
    recycle::{self, Job, JobState},
    state::can_recycle,
    store, system,
    tooltip::lines,
    verdict::verdict,
};
use gpui::{FocusHandle, ScrollStrategy, UniformListScrollHandle, Window, uniform_list};
use miga_model::{Map, NodeId};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The confirmation dialog's content.
pub struct Dialog {
    pub ids: Vec<NodeId>,
    pub heading: String,
    pub summary: String,
    /// Where each item was when the dialog opened: what the person reads and agrees to.
    pub paths: Vec<String>,
    pub bytes: Vec<u64>,
    pub selected: Vec<bool>,
    /// Row of the list the keyboard is on.
    row: usize,
    scroll: UniformListScrollHandle,
    list: FocusHandle,
    cancel: FocusHandle,
    accept: FocusHandle,
    /// What had the focus, to give it back.
    back: Option<FocusHandle>,
}

impl Dialog {
    fn chosen(&self) -> usize {
        self.selected.iter().filter(|&&s| s).count()
    }
}

/// The items of `ids` left ticked, as long as they are still what the dialog showed: a node
/// number means something else, or nothing, on another map.
fn agreed(map: &Map, ids: &[NodeId], paths: &[String], selected: &[bool]) -> Vec<NodeId> {
    let shown = ids.iter().zip(paths).zip(selected);
    shown.filter(|((id, path), ticked)| **ticked && map.get(path) == Some(**id)).map(|((&id, _), _)| id).collect()
}

/// Height of a row of the list, and how many are seen without scrolling.
const ROW: f32 = 30.;
const ROWS: usize = 6;

/// The confirmation dialog, centred over a dimmed workspace.
pub fn render_dialog(this: &Miga, cx: &mut Cx) -> Option<gpui::AnyElement> {
    use crate::app::icon;
    use gpui::{FontWeight, div, prelude::*, px};
    let d = this.dialog.as_ref()?;
    let c = this.colors;
    let header = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(icon('\u{E74D}', 18.).text_color(c.danger))
        .child(div().flex_1().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(d.heading.clone()))
        .child(
            div()
                .id("dialog-close")
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c.hover))
                .tooltip(crate::tooltip::text("Cerrar", c))
                .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)))
                .child(icon('\u{E711}', 12.)),
        );
    // Only the rows in view are built: a selection can hold thousands.
    let rows = uniform_list("dialog-paths", d.ids.len(), cx.processor(|this: &mut Miga, range: std::ops::Range<usize>, window, cx| {
        let c = this.colors;
        let Some(d) = &this.dialog else { return vec![] };
        let typing = d.list.is_focused(window);
        range
            .map(|index| {
                let (path, ticked) = (&d.paths[index], d.selected[index]);
                let name = miga_model::rules::name(path);
                let place = path[..path.len() - name.len()].trim_end_matches('\\').to_string();
                div()
                    .id(("dialog-item", index))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(ROW))
                    .w_full()
                    .px(px(8.))
                    .rounded(px(6.))
                    .border_2()
                    .border_color(if typing && d.row == index { c.accent } else { gpui::transparent_black() })
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hover))
                    .tooltip(crate::tooltip::text(path.clone(), c))
                    .on_click(cx.listener(move |this, _, _, cx| this.tick(index, cx)))
                    .child(icon(if ticked { '\u{E73A}' } else { '\u{E739}' }, 14.).flex_none().text_color(if ticked { c.accent } else { c.muted }))
                    .child(lines(div().flex_none().max_w(px(230.)).when(!ticked, |d| d.text_color(c.muted)), 1).child(name.to_string()))
                    .child(lines(div().flex_1().min_w_0().text_size(px(12.)).text_color(c.muted), 1).child(place))
                    .child(div().flex_none().text_size(px(12.)).text_color(c.muted).child(format::size(d.bytes[index])))
            })
            .collect()
    }))
    .track_scroll(d.scroll.clone())
    .h(px(ROW * d.ids.len().min(ROWS) as f32));
    let count = d.chosen();
    let total: u64 = d.bytes.iter().zip(&d.selected).filter(|(_, s)| **s).map(|(b, _)| b).sum();
    let cancel = crate::inspector::button("dialog-cancel", "Cancelar", false, c)
        .min_w(px(90.))
        .track_focus(&d.cancel)
        .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)));
    let accept = crate::inspector::button("dialog-accept", "Mover a la Papelera", false, c)
        .text_color(c.danger)
        .track_focus(&d.accept)
        .when(count == 0, |b| b.opacity(0.48))
        .on_click(cx.listener(|this, _, window, cx| this.accept_dialog(window, cx)));
    let card = div()
        .id("dialog")
        .w(px(560.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(20.))
        .rounded(px(12.))
        .bg(c.surface)
        .border_2()
        .border_color(c.overlay_edge)
        .shadow_lg()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(header)
        .child(div().text_color(c.muted).children(d.summary.lines().map(|l| div().child(l.to_string()))))
        .child(crate::app::strong(format!("Seleccionados para mover: {count} de {} · {}", d.ids.len(), format::size(total)), 13.))
        .child(div().id("dialog-list").track_focus(&d.list).p(px(6.)).rounded(px(8.)).bg(c.panel).child(rows))
        .child(div().flex().justify_end().gap(px(10.)).child(cancel).child(accept));
    Some(
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.35))
            .child(card)
            .into_any_element(),
    )
}

impl Miga {
    /// Items confirmed for the header's bulk button, and their total size.
    pub fn bulk_selection(&self) -> (Vec<NodeId>, u64) {
        let Some(map) = &self.map else { return (vec![], 0) };
        let ids = recycle::confirmed(map, &self.decisions);
        let bytes = ids.iter().map(|&i| map.nodes[i].bytes).sum();
        (ids, bytes)
    }

    /// `requestRecycle`: asks before moving one item.
    pub fn request_recycle(&mut self, id: NodeId, window: &mut Window, cx: &mut Cx) {
        let Some(map) = &self.map else { return };
        if !self.editable() || !can_recycle(map, id, &self.decisions) {
            return;
        }
        let n = &map.nodes[id];
        let mut summary = format!("{} | {}", format::size(n.bytes), verdict(map, id, &self.decisions, self.usage_owners.get(&id).map_or(&[][..], |v| v.as_slice())).title);
        if n.dir {
            summary.push_str("\nSe moverá la carpeta completa con todo su contenido.");
        }
        self.selected = Some(id);
        self.menu = None;
        self.open_dialog(vec![id], "Mover a la Papelera", summary, window, cx);
    }

    /// `requestBulkRecycle`: asks before moving every confirmed item.
    pub fn request_bulk(&mut self, window: &mut Window, cx: &mut Cx) {
        let (ids, _) = self.bulk_selection();
        if ids.is_empty() || !self.editable() {
            return;
        }
        let summary = "Desmarca los elementos que quieras conservar. Solo se moverán los marcados.".into();
        self.open_dialog(ids, "Revisar elementos para mover", summary, window, cx);
    }

    /// Asks about `ids`, with the keyboard on the way back.
    fn open_dialog(&mut self, ids: Vec<NodeId>, heading: &str, summary: String, window: &mut Window, cx: &mut Cx) {
        let Some(map) = &self.map else { return };
        let dialog = Dialog {
            heading: heading.into(),
            summary,
            paths: ids.iter().map(|&i| map.path(i)).collect(),
            bytes: ids.iter().map(|&i| map.nodes[i].bytes).collect(),
            selected: vec![true; ids.len()],
            ids,
            row: 0,
            scroll: UniformListScrollHandle::new(),
            list: cx.focus_handle(),
            cancel: cx.focus_handle(),
            accept: cx.focus_handle(),
            back: window.focused(cx),
        };
        window.focus(&dialog.cancel);
        self.dialog = Some(dialog);
        cx.notify();
    }

    fn tick(&mut self, index: usize, cx: &mut Cx) {
        if let Some(d) = &mut self.dialog {
            d.selected[index] = !d.selected[index];
            d.row = index;
            cx.notify();
        }
    }

    /// Keys while the dialog is open. Tab goes round its controls and never leaves it; on the
    /// list, arrows choose a row and Space ticks it. Enter and Space press the focused button.
    pub fn dialog_key(&mut self, key: &gpui::Keystroke, window: &mut Window, cx: &mut Cx) {
        let Some(d) = &mut self.dialog else { return };
        let last = d.ids.len() - 1;
        let row = match key.key.as_str() {
            "escape" => return self.close_dialog(window, cx),
            "tab" => {
                let stops = [&d.list, &d.cancel, &d.accept];
                let at = stops.iter().position(|s| s.is_focused(window)).unwrap_or(0);
                window.focus(stops[(at + if key.modifiers.shift { 2 } else { 1 }) % 3]);
                return cx.notify();
            }
            _ if !d.list.is_focused(window) => return,
            "space" => {
                let row = d.row;
                return self.tick(row, cx);
            }
            "up" => d.row.saturating_sub(1),
            "down" => (d.row + 1).min(last),
            "pageup" => d.row.saturating_sub(ROWS),
            "pagedown" => (d.row + ROWS).min(last),
            "home" => 0,
            "end" => last,
            _ => return,
        };
        d.row = row;
        d.scroll.scroll_to_item(row, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        if let Some(d) = self.dialog.take() {
            window.focus(d.back.as_ref().unwrap_or(&self.focus));
        }
        cx.notify();
    }

    /// `beginRecycle`: moves the dialog's items in the background.
    pub fn accept_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        // With nothing ticked there is nothing to accept: the dialog stays.
        if self.dialog.as_ref().is_none_or(|d| d.chosen() == 0) {
            return;
        }
        let (Some(dialog), Some(map)) = (self.dialog.take(), &self.map) else { return };
        // The button that opened it is about to go.
        window.focus(&self.focus);
        let ids = agreed(map, &dialog.ids, &dialog.paths, &dialog.selected);
        if ids.is_empty() {
            cx.notify();
            return;
        }
        let items = recycle::items(map, &self.decisions, &ids, &self.file_decisions);
        let job = Arc::new(Job { started: Instant::now(), total: items.len(), state: Mutex::new(JobState::default()), ids });
        self.recycle = Some(job.clone());
        self.status = format!("Papelera | 0 de {}", job.total).into();
        // A thread of its own: the shell's file operation needs COM initialised its own way,
        // and GPUI's pool threads already initialised it differently.
        std::thread::spawn({
            let job = job.clone();
            move || recycle::run(&job, items, &system::installed())
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let finished = job.state.lock().unwrap().finished;
                let _ = this.update(cx, |this, cx| {
                    let s = job.state.lock().unwrap();
                    this.progress(miga_platform::Progress::Value(s.done as u64, job.total as u64));
                    this.status = format!("Papelera | {} de {}", s.done, job.total).into();
                    cx.notify();
                });
                if finished {
                    // Let the last blocks switch off before the map changes.
                    cx.background_executor().timer(Duration::from_millis(380)).await;
                    let _ = this.update(cx, |this, cx| this.recycle_finished(cx));
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn recycle_finished(&mut self, cx: &mut Cx) {
        let Some(job) = self.recycle.take() else { return };
        self.progress(miga_platform::Progress::None);
        let s = job.state.lock().unwrap();
        let moved: Vec<NodeId> = s.gone.iter().map(|(id, _)| *id).collect();
        let first_error = s.failed.first().map(|(_, e)| e.clone()).unwrap_or_default();
        let skipped = s.failed.len();
        self.remember_moved(&s);
        drop(s);
        if moved.is_empty() {
            self.status = format!("No se movió nada. {first_error}").into();
            cx.notify();
            return;
        }
        let summary = if moved.len() == 1 && skipped == 0 {
            "Movido a la Papelera".to_string()
        } else {
            let why = if skipped > 0 { format!(". {first_error}") } else { String::new() };
            format!("Movidos a la Papelera: {} · Omitidos: {skipped}{why}", moved.len())
        };
        let Some(map) = &mut self.map else { return };
        for &id in &moved {
            self.file_decisions.remove(&map.path(id));
        }
        store::save_file_decisions(&self.file_decisions);
        if recycle::needs_rescan(map, &self.decisions, &moved) {
            let folder = self.current.map(|c| map.path(c));
            let root = std::path::PathBuf::from(&map.root);
            self.rescan(root, folder, summary, true, cx);
            return;
        }
        // Prune: keep the tile splits so the remaining tiles glide into the space.
        let mut gone = std::collections::HashSet::new();
        for &id in &moved {
            gone.extend(map.remove(id));
        }
        self.decisions.confirmed.retain(|id, _| !gone.contains(id));
        self.decisions.safe_files.retain(|id| !gone.contains(id));
        self.decisions.keep.retain(|_, id| !gone.contains(id));
        map.propagate(&self.decisions.safe_files);
        if let Some(layout) = &mut self.layout {
            let kept: Vec<NodeId> = layout.items.iter().copied().filter(|i| !gone.contains(i)).collect();
            let index: std::collections::HashMap<NodeId, usize> = kept.iter().enumerate().map(|(i, &id)| (id, i)).collect();
            let old = layout.items.clone();
            layout.split = layout.split.as_ref().and_then(|s| {
                s.retain(&|i| index.get(&old[i]).map(|&new| (new, map.nodes[old[i]].bytes)))
            });
            layout.items = kept;
        }
        if self.current.is_some_and(|c| gone.contains(&c)) {
            self.current = map.root_id;
            self.layout = None;
        }
        if self.selected.is_some_and(|s| gone.contains(&s)) {
            self.selected = self.current;
        }
        self.save_marks();
        let Some(map) = &self.map else { return };
        self.prune_started = Some(Instant::now());
        let bytes = map.root_id.map_or(0, |r| map.nodes[r].bytes);
        self.status = format!("{summary} · Quedan {}", format::size(bytes)).into();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miga_model::{Context, Listing};

    fn map(root: &str, files: &[&str]) -> Map {
        let mut l = Listing::default();
        l.add_text(root, false, files.iter().map(|f| (1, (*f).into())).collect());
        Map::from_listing(l, root, &Context::default(), 0, 0)
    }

    #[test]
    fn only_what_the_dialog_showed_is_moved() {
        let old = map("C:\\uno", &["a", "b", "c"]);
        let paths: Vec<String> = ["C:\\uno\\a", "C:\\uno\\c"].map(String::from).into();
        let ids: Vec<NodeId> = paths.iter().map(|p| old.get(p).unwrap()).collect();
        assert_eq!(agreed(&old, &ids, &paths, &[true, true]), ids);
        assert_eq!(agreed(&old, &ids, &paths, &[false, true]), ids[1..], "only what is ticked");
        assert!(agreed(&map("C:\\dos", &["x", "y", "z"]), &ids, &paths, &[true, true]).is_empty(), "the same numbers are other files there");
        assert!(agreed(&map("C:\\uno", &[]), &ids, &paths, &[true, true]).is_empty(), "and may not even exist");
    }
}
