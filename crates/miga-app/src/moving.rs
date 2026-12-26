//! Recycle Bin flow on the UI side: confirmation dialog, progress, then prune or rescan.

use crate::{
    app::{Cx, Miga},
    format,
    recycle::{self, Job, JobState},
    state::can_recycle,
    store, system,
    verdict::verdict,
};
use miga_model::NodeId;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The confirmation dialog's content.
pub struct Dialog {
    pub ids: Vec<NodeId>,
    pub heading: String,
    pub summary: String,
    pub paths: Vec<String>,
    pub selected: Vec<bool>,
}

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
                .on_click(cx.listener(|this, _, _, cx| this.close_dialog(cx)))
                .child(icon('\u{E711}', 12.)),
        );
    let paths = div()
        .id("dialog-paths")
        .max_h(px(180.))
        .overflow_y_scroll()
        .p(px(10.))
        .rounded(px(8.))
        .bg(c.panel)
        .font_family("Consolas")
        .text_size(px(12.))
        .children(d.paths.iter().enumerate().map(|(index, p)| {
            let selected = d.selected[index];
            div().id(("dialog-item", index)).flex().items_center().gap(px(8.))
                .cursor_pointer().py(px(4.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(dialog) = &mut this.dialog {
                        dialog.selected[index] = !dialog.selected[index];
                        cx.notify();
                    }
                }))
                .child(if selected { "☑" } else { "☐" }).child(p.clone())
        }));
    let cancel = crate::inspector::button("dialog-cancel", "Cancelar", false, c)
        .min_w(px(90.))
        .border_color(c.accent)
        .on_click(cx.listener(|this, _, _, cx| this.close_dialog(cx)));
    let count = d.selected.iter().filter(|&&selected| selected).count();
    let accept = crate::inspector::button("dialog-accept", "Mover seleccionados a la Papelera", false, c)
        .text_color(c.danger)
        .border_color(c.danger)
        .on_click(cx.listener(|this, _, _, cx| this.accept_dialog(cx)));
    let card = div()
        .id("dialog")
        .w(px(510.))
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
        .child(format!("Seleccionados para mover: {count} de {}", d.ids.len()))
        .child(paths)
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
    pub fn request_recycle(&mut self, id: NodeId, cx: &mut Cx) {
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
        self.dialog = Some(Dialog { ids: vec![id], heading: "Mover a la Papelera".into(), summary, paths: vec![map.path(id)], selected: vec![true] });
        cx.notify();
    }

    /// `requestBulkRecycle`: asks before moving every confirmed item.
    pub fn request_bulk(&mut self, cx: &mut Cx) {
        let (ids, _) = self.bulk_selection();
        let Some(map) = &self.map else { return };
        if ids.is_empty() || !self.editable() {
            return;
        }
        let paths = ids.iter().map(|&i| map.path(i)).collect();
        self.dialog = Some(Dialog {
            heading: "Revisar elementos para mover".into(),
            summary: "Desmarca los elementos que quieras conservar. Solo se moverán los marcados.".into(),
            selected: vec![true; ids.len()],
            ids,
            paths,
        });
        cx.notify();
    }

    pub fn close_dialog(&mut self, cx: &mut Cx) {
        self.dialog = None;
        cx.notify();
    }

    /// `beginRecycle`: moves the dialog's items in the background.
    pub fn accept_dialog(&mut self, cx: &mut Cx) {
        let (Some(dialog), Some(map)) = (self.dialog.take(), &self.map) else { return };
        let ids: Vec<_> = dialog.ids.into_iter().zip(dialog.selected).filter_map(|(id, selected)| selected.then_some(id)).collect();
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
            self.status = format!("No se movieron elementos | {first_error}").into();
            cx.notify();
            return;
        }
        let summary = if moved.len() == 1 && skipped == 0 {
            "Movido a la Papelera".to_string()
        } else {
            format!("Movidos a la Papelera: {} | Omitidos: {skipped}", moved.len())
        };
        let Some(map) = &mut self.map else { return };
        for &id in &moved {
            self.file_decisions.remove(&map.path(id));
        }
        store::save_file_decisions(&self.file_decisions);
        if recycle::needs_rescan(map, &self.decisions, &moved) {
            let folder = self.current.map(|c| map.path(c));
            let root = std::path::PathBuf::from(&map.root);
            self.rescan(root, folder, summary, cx);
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
        self.prune_started = Some(Instant::now());
        let bytes = map.root_id.map_or(0, |r| map.nodes[r].bytes);
        self.status = format!("{summary} | Tamaño lógico · {}", format::size(bytes)).into();
        cx.notify();
    }
}
