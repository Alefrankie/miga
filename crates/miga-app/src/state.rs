//! What the map says about each node (keep, review, safe after confirmation) and the
//! user's confirmations (ui_spec.md, "mapState" and "Confirmation").

use miga_model::{Map, NodeId};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Safe,
    Review,
    Keep,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Safe => "Marcado para eliminar",
            State::Review => "Revisar",
            State::Keep => "No marcado para eliminar",
        }
    }
}

/// What a confirmation depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// A folder, build or cache the user can do without.
    Plain,
    /// A verified copy whose original stays.
    Copy,
    /// A duplicate that can go because this other copy is kept.
    Keeps(NodeId),
}

/// The user's decisions for the map on screen, and what Windows has in use.
#[derive(Default)]
pub struct Decisions {
    pub confirmed: HashMap<NodeId, Confirm>,
    /// Duplicate group → copy the user keeps.
    pub keep: HashMap<u32, NodeId>,
    /// Files whose saved confirmation still matches the file on disk.
    pub safe_files: HashSet<NodeId>,
    /// Nodes Windows has in use (filled by the Windows usage phase).
    pub usage: HashSet<NodeId>,
}

/// `mapState`, first match wins.
pub fn map_state(map: &Map, id: NodeId, d: &Decisions) -> State {
    let n = &map.nodes[id];
    if n.protected || n.has_managed || d.usage.contains(&id) || n.kept_original {
        return State::Keep;
    }
    if n.copy_path.is_some() {
        if !n.copy_verified {
            return State::Keep;
        }
        return if d.confirmed.get(&id) == Some(&Confirm::Copy) { State::Safe } else { State::Review };
    }
    if let Some(group) = n.group {
        return match d.keep.get(&group) {
            Some(&k) if k == id => State::Keep,
            Some(&k) if d.confirmed.get(&id) == Some(&Confirm::Keeps(k)) => State::Safe,
            _ => State::Review,
        };
    }
    if d.safe_files.contains(&id) || d.confirmed.contains_key(&id) {
        return State::Safe;
    }
    if n.build_root || n.app_cache || n.installer.is_some() || n.library || n.has_review {
        return State::Review;
    }
    State::Keep
}

/// Nothing protected, managed, in use or the root itself.
fn open_to_change(map: &Map, id: NodeId, d: &Decisions) -> bool {
    let n = &map.nodes[id];
    !(n.protected || n.has_managed || d.usage.contains(&id) || map.root_id == Some(id))
}

/// Whether the tile shows its quick-confirm button.
pub fn quick_confirm(map: &Map, id: NodeId, d: &Decisions) -> bool {
    let n = &map.nodes[id];
    if !open_to_change(map, id, d) || n.kept_original {
        return false;
    }
    if n.copy_path.is_some() {
        return n.copy_verified;
    }
    if let Some(group) = n.group {
        return d.keep.get(&group).is_some_and(|&k| k != id);
    }
    n.build_root || !n.cargo
}

/// Tooltip of the quick-confirm button, first match wins.
pub fn quick_tip(map: &Map, id: NodeId, d: &Decisions) -> &'static str {
    let n = &map.nodes[id];
    match () {
        _ if map_state(map, id, d) == State::Safe => "Retirar mi confirmación",
        _ if n.copy_verified => "Confirmo que puedo eliminar esta copia",
        _ if n.group.is_some() => "Confirmo que esta ruta no se usa",
        _ if n.build_root => "Puedo recompilar y revisé el contenido",
        _ if n.installer.is_some() => "Confirmo que puedo recuperar el instalador",
        _ if n.dir => "Confirmo que puedo eliminar toda la carpeta",
        _ => "Confirmo que puedo eliminarlo",
    }
}

/// `canRecycle`: whether Miga offers to move this item to the Recycle Bin.
pub fn can_recycle(map: &Map, id: NodeId, d: &Decisions) -> bool {
    let n = &map.nodes[id];
    if !open_to_change(map, id, d) || n.kept_original || (n.copy_path.is_some() && !n.copy_verified) {
        return false;
    }
    !n.has_protected || (n.dir && map_state(map, id, d) == State::Safe)
}

/// The copy kept from a duplicate group: the user's choice, otherwise the shortest name
/// (ties broken by path).
pub fn keeper(map: &Map, group: u32, d: &Decisions) -> Option<NodeId> {
    if let Some(&k) = d.keep.get(&group) {
        return Some(k);
    }
    let members = map.groups.get(group as usize)?;
    members.iter().copied().min_by(|&a, &b| {
        let (na, nb) = (&map.nodes[a].name, &map.nodes[b].name);
        na.chars().count().cmp(&nb.chars().count()).then_with(|| map.path(a).cmp(&map.path(b)))
    })
}

/// Can be confirmed in bulk from the suggestions list.
pub fn bulk_confirmable(map: &Map, id: NodeId, d: &Decisions) -> bool {
    can_recycle(map, id, d) && map.nodes[id].group.is_none_or(|g| keeper(map, g, d) != Some(id))
}

/// Outcome of a confirmation toggle on a file, which needs saving.
pub enum Toggled {
    Nothing,
    Changed,
    /// The file's saved confirmation changed: persist `stamp` for `path`, or remove it.
    File { path: String, stamp: Option<String> },
}

/// `setConfirmation`: toggles the user's confirmation of `id`.
/// `stamp` gives the file's current stamp, or `None` when the file changed or vanished.
pub fn toggle(map: &Map, id: NodeId, d: &mut Decisions, stamp: impl FnOnce() -> Option<String>) -> Result<Toggled, &'static str> {
    if !open_to_change(map, id, d) || map.nodes[id].kept_original {
        return Ok(Toggled::Nothing);
    }
    let n = &map.nodes[id];
    let safe = map_state(map, id, d) == State::Safe;
    if n.copy_path.is_some() {
        if !n.copy_verified {
            return Ok(Toggled::Nothing);
        }
        if d.confirmed.remove(&id).is_none() {
            d.confirmed.insert(id, Confirm::Copy);
        }
        return Ok(Toggled::Changed);
    }
    if let Some(group) = n.group {
        match d.keep.get(&group).copied() {
            Some(k) if k == id => {
                d.keep.remove(&group);
                for m in &map.groups[group as usize] {
                    d.confirmed.remove(m);
                }
            }
            None => {
                d.keep.insert(group, id);
            }
            Some(_) if safe => {
                d.confirmed.remove(&id);
            }
            Some(k) => {
                d.confirmed.insert(id, Confirm::Keeps(k));
            }
        }
        return Ok(Toggled::Changed);
    }
    if n.build_root || (n.dir && !n.cargo) {
        if d.confirmed.remove(&id).is_none() {
            d.confirmed.insert(id, Confirm::Plain);
        }
        return Ok(Toggled::Changed);
    }
    if !n.dir && !n.cargo {
        let stamp = stamp().ok_or("El archivo cambió. Vuelve a analizar la carpeta.")?;
        let path = map.path(id);
        return Ok(if d.safe_files.remove(&id) {
            Toggled::File { path, stamp: None }
        } else {
            d.safe_files.insert(id);
            Toggled::File { path, stamp: Some(stamp) }
        });
    }
    Ok(Toggled::Nothing)
}

/// Marks by path, to put them on the map of a new analysis of the same folder.
#[derive(Default)]
pub struct Carried {
    /// Folders, builds and caches.
    plain: Vec<String>,
    /// Verified copies.
    copies: Vec<String>,
    /// Copies the user keeps, and those that can go because of them.
    kept: Vec<(String, Vec<String>)>,
}

impl Carried {
    /// Adds the marks of `map`. Those still waiting from an earlier analysis stay.
    pub fn collect(&mut self, map: &Map, d: &Decisions) {
        for (&id, why) in &d.confirmed {
            match why {
                Confirm::Plain => self.plain.push(map.path(id)),
                Confirm::Copy => self.copies.push(map.path(id)),
                Confirm::Keeps(_) => {}
            }
        }
        for (&group, &keep) in &d.keep {
            let going = map.groups[group as usize].iter().filter(|m| d.confirmed.get(m) == Some(&Confirm::Keeps(keep)));
            self.kept.push((map.path(keep), going.map(|&m| map.path(m)).collect()));
        }
    }

    /// Marks again what needs no checking.
    pub fn apply_plain(&mut self, map: &Map, d: &mut Decisions) {
        d.confirmed.extend(self.plain.drain(..).filter_map(|p| Some((map.get(&p)?, Confirm::Plain))));
    }

    /// Marks again the copies that turned out to be identical this time too.
    pub fn apply_copies(&mut self, map: &Map, d: &mut Decisions) {
        let verified = self.copies.drain(..).filter_map(|p| map.get(&p)).filter(|&id| map.nodes[id].copy_verified);
        d.confirmed.extend(verified.map(|id| (id, Confirm::Copy)));
        for (keep, going) in self.kept.drain(..) {
            let Some(keep) = map.get(&keep) else { continue };
            let Some(group) = map.nodes[keep].group else { continue };
            d.keep.insert(group, keep);
            let same = going.iter().filter_map(|p| map.get(p)).filter(|&id| map.nodes[id].group == Some(group));
            d.confirmed.extend(same.map(|id| (id, Confirm::Keeps(keep))));
        }
    }
}

/// Children of `id` with bytes, largest first.
pub fn items(map: &Map, id: NodeId) -> Vec<NodeId> {
    let mut kids: Vec<NodeId> = map.kids(id).filter(|&c| map.nodes[c].bytes > 0).collect();
    kids.sort_by(|&a, &b| map.nodes[b].bytes.cmp(&map.nodes[a].bytes).then_with(|| map.nodes[a].name.cmp(&map.nodes[b].name)));
    kids
}

#[cfg(test)]
mod tests;
