//! What the user can do on the map: confirm, confirm in bulk, open in Explorer.

use crate::{
    app::{Cx, Miga, Screen},
    state::{self, State, Toggled},
    store,
    treemap::Way,
};
use miga_model::{Map, NodeId};
use std::collections::HashMap;

impl Miga {
    /// Tab and Shift+Tab move between controls and Escape cancels the analysis. On the map,
    /// arrows select tiles, Space confirms the selected one, Delete asks to move it and Ctrl+F
    /// searches. F5 analyses the folder again.
    pub fn screen_key(&mut self, key: &gpui::Keystroke, window: &mut gpui::Window, cx: &mut Cx) {
        match (key.key.as_str(), self.screen) {
            ("tab", Screen::Welcome | Screen::Scanning) => {
                if key.modifiers.shift { window.focus_prev() } else { window.focus_next() }
                if self.screen == Screen::Welcome {
                    crate::welcome::reveal_focus(cx);
                }
            }
            ("f5", Screen::Map) => self.refresh(cx),
            ("escape", Screen::Scanning) => self.cancel_scan(cx),
            ("f", Screen::Map) if key.modifiers.control && self.dialog.is_none() && self.viewer.is_none() => window.focus(&self.lens.focus),
            ("tab", Screen::Map) if self.dialog.is_none() && self.viewer.is_none() => {
                if key.modifiers.shift { window.focus_prev() } else { window.focus_next() }
            }
            (key, Screen::Map) if self.dialog.is_none() && self.viewer.is_none() && self.map_keys(window) => self.map_key(key, window, cx),
            _ => {}
        }
    }

    /// Whether keys go to the map, and not to a control that has the focus.
    pub fn map_keys(&self, window: &gpui::Window) -> bool {
        self.focus.is_focused(window) || self.grip_focus.is_focused(window)
    }

    fn map_key(&mut self, key: &str, window: &mut gpui::Window, cx: &mut Cx) {
        match (key, self.selected) {
            ("left", _) => self.select_next(Way::Left, cx),
            ("right", _) => self.select_next(Way::Right, cx),
            ("up", _) => self.select_next(Way::Up, cx),
            ("down", _) => self.select_next(Way::Down, cx),
            ("space", Some(id)) if Some(id) != self.current => self.confirm(id, cx),
            ("delete", Some(id)) if Some(id) != self.current => self.request_recycle(id, window, cx),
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
        self.toggle(&[id]);
        self.after_confirm(cx);
    }

    /// Toggles each of `ids`, then saves: once, since the file holds every confirmation.
    fn toggle(&mut self, ids: &[NodeId]) {
        let changed = ids.iter().filter(|&&id| self.toggle_one(id)).count();
        if changed > 0 && !store::save_file_decisions(&self.file_decisions) {
            self.status = "La confirmación se conserva durante esta sesión.".into();
        }
    }

    /// True when a confirmation that is saved changed.
    fn toggle_one(&mut self, id: NodeId) -> bool {
        if !self.editable() {
            return false;
        }
        let Some(map) = &self.map else { return false };
        let bytes = map.nodes[id].bytes;
        let path = map.path(id);
        match state::toggle(map, id, &mut self.decisions, || store::file_stamp(&path, bytes)) {
            Err(message) => self.status = message.into(),
            Ok(Toggled::File { path, stamp }) => {
                match stamp {
                    Some(s) => self.file_decisions.insert(path, s),
                    None => self.file_decisions.remove(&path),
                };
                return true;
            }
            Ok(_) => {}
        }
        false
    }

    /// Saves the marks of this map beside those of other folders. Marks still waiting for the
    /// duplicates to be checked are saved too.
    pub fn save_marks(&mut self) {
        let Some(map) = &self.map else { return };
        let (_, mut all) = store::marks().split(&map.root);
        all.append(self.carried.clone());
        all.collect(map, &self.decisions);
        if !store::save_marks(&all) {
            self.status = "No se pudo guardar la selección: se conserva solo durante esta sesión.".into();
        }
    }

    fn after_confirm(&mut self, cx: &mut Cx) {
        self.save_marks();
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
        let d = &self.decisions;
        // Finding the copy a group keeps goes through all of it, so once per group: with
        // thousands of identical files, once per file made every redraw crawl.
        let mut keepers = HashMap::new();
        self.suggestions()
            .into_iter()
            .filter(|&id| state::map_state(map, id, d) != State::Safe)
            .filter(|&id| match map.nodes[id].group {
                Some(g) => state::can_recycle(map, id, d) && *keepers.entry(g).or_insert_with(|| state::keeper(map, g, d)) != Some(id),
                None => state::bulk_confirmable(map, id, d),
            })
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

    /// Confirms every pending suggestion.
    pub fn confirm_all(&mut self, cx: &mut Cx) {
        self.confirm_these(&self.pending(), cx);
    }

    /// Confirms `ids`, none of them confirmed yet. Duplicates keep their group's keeper first.
    pub fn confirm_these(&mut self, ids: &[NodeId], cx: &mut Cx) {
        for &id in ids {
            if let Some(map) = &self.map
                && let Some(group) = map.nodes[id].group
                && !self.decisions.keep.contains_key(&group)
                && let Some(k) = state::keeper(map, group, &self.decisions)
            {
                self.decisions.keep.insert(group, k);
            }
        }
        self.toggle(ids);
        self.after_confirm(cx);
    }

    pub fn clear_all(&mut self, cx: &mut Cx) {
        self.toggle(&self.confirmed_here());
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
