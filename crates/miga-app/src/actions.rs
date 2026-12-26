//! What the user can do on the map: confirm, confirm in bulk, open in Explorer.

use crate::{
    app::{Cx, Miga, Screen},
    state::{self, State, Toggled},
    store,
    treemap::Way,
};
use miga_model::{Map, NodeId};

impl Miga {
    /// Tab and Shift+Tab move between controls and Escape cancels the analysis. On the map,
    /// arrows select tiles, Space confirms the selected one and Delete asks to move it.
    pub fn screen_key(&mut self, key: &gpui::Keystroke, window: &mut gpui::Window, cx: &mut Cx) {
        match (key.key.as_str(), self.screen) {
            ("tab", Screen::Welcome | Screen::Scanning) if key.modifiers.shift => window.focus_prev(),
            ("tab", Screen::Welcome | Screen::Scanning) => window.focus_next(),
            ("escape", Screen::Scanning) => self.cancel_scan(cx),
            (key, Screen::Map) if self.dialog.is_none() && self.viewer.is_none() => self.map_key(key, cx),
            _ => {}
        }
    }

    fn map_key(&mut self, key: &str, cx: &mut Cx) {
        match (key, self.selected) {
            ("left", _) => self.select_next(Way::Left, cx),
            ("right", _) => self.select_next(Way::Right, cx),
            ("up", _) => self.select_next(Way::Up, cx),
            ("down", _) => self.select_next(Way::Down, cx),
            ("space", Some(id)) if Some(id) != self.current => self.confirm(id, cx),
            ("delete", Some(id)) if Some(id) != self.current => self.request_recycle(id, cx),
            _ => {}
        }
    }

    pub fn select(&mut self, id: NodeId, cx: &mut Cx) {
        self.selected = Some(id);
        self.menu = None;
        cx.notify();
    }

    /// `setConfirmation`: toggles the confirmation of `id`.
    pub fn confirm(&mut self, id: NodeId, cx: &mut Cx) {
        self.toggle_one(id);
        self.after_confirm(cx);
    }

    fn toggle_one(&mut self, id: NodeId) {
        if !self.editable() {
            return;
        }
        let Some(map) = &self.map else { return };
        let bytes = map.nodes[id].bytes;
        let path = map.path(id);
        match state::toggle(map, id, &mut self.decisions, || store::file_stamp(&path, bytes)) {
            Err(message) => self.status = message.into(),
            Ok(Toggled::File { path, stamp }) => {
                match stamp {
                    Some(s) => self.file_decisions.insert(path, s),
                    None => self.file_decisions.remove(&path),
                };
                if !store::save_file_decisions(&self.file_decisions) {
                    self.status = "La confirmación se conserva durante esta sesión.".into();
                }
            }
            Ok(_) => {}
        }
    }

    fn after_confirm(&mut self, cx: &mut Cx) {
        if let Some(map) = &mut self.map {
            map.propagate(&self.decisions.safe_files);
        }
        self.menu = None;
        cx.notify();
    }

    /// Suggestions of the folder on screen: children that are not Keep, largest first.
    pub fn suggestions(&self) -> Vec<NodeId> {
        let (Some(map), Some(cur)) = (&self.map, self.current) else { return vec![] };
        // The map already sorted these children; sorting thousands again on every redraw shows.
        let sorted = self.layout.as_ref().filter(|l| l.folder == cur && largest_first(map, &l.items));
        let kids = sorted.map_or_else(|| state::items(map, cur), |l| l.items.clone());
        kids.into_iter().filter(|&id| state::map_state(map, id, &self.decisions) != State::Keep).collect()
    }

    /// Items "Confirmar n" would confirm: confirmable in bulk and not yet Safe.
    pub fn pending(&self) -> Vec<NodeId> {
        let Some(map) = &self.map else { return vec![] };
        self.suggestions()
            .into_iter()
            .filter(|&id| state::bulk_confirmable(map, id, &self.decisions) && state::map_state(map, id, &self.decisions) != State::Safe)
            .collect()
    }

    /// Items "Quitar las n confirmaciones" would clear.
    pub fn confirmed_here(&self) -> Vec<NodeId> {
        let Some(map) = &self.map else { return vec![] };
        self.suggestions()
            .into_iter()
            .filter(|&id| state::map_state(map, id, &self.decisions) == State::Safe && state::can_recycle(map, id, &self.decisions))
            .collect()
    }

    /// Confirms every pending suggestion. Duplicates keep their group's keeper first.
    pub fn confirm_all(&mut self, cx: &mut Cx) {
        for id in self.pending() {
            if let Some(map) = &self.map
                && let Some(group) = map.nodes[id].group
                && !self.decisions.keep.contains_key(&group)
                && let Some(k) = state::keeper(map, group, &self.decisions)
            {
                self.decisions.keep.insert(group, k);
            }
            self.toggle_one(id);
        }
        self.after_confirm(cx);
    }

    pub fn clear_all(&mut self, cx: &mut Cx) {
        for id in self.confirmed_here() {
            self.toggle_one(id);
        }
        self.after_confirm(cx);
    }

    /// `explorer /select,"path"`.
    pub fn show_in_explorer(&mut self, id: NodeId, cx: &mut Cx) {
        let Some(map) = &self.map else { return };
        let path = map.path(id);
        let mut cmd = std::process::Command::new("explorer.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.raw_arg(format!("/select,\"{path}\""));
        }
        if let Err(e) = cmd.spawn() {
            self.status = format!("No se pudo abrir el Explorador: {e}").into();
            cx.notify();
        }
    }
}

/// Whether `ids` is still in the map's order, which moving something inside a folder changes.
fn largest_first(map: &Map, ids: &[NodeId]) -> bool {
    ids.is_sorted_by_key(|&i| std::cmp::Reverse(map.nodes[i].bytes)) && ids.last().is_none_or(|&i| map.nodes[i].bytes > 0)
}
