//! Moving to the Recycle Bin: what to move, the checks repeated just before moving,
//! and the background job (ui_spec.md, "Recycle").

use crate::state::{Decisions, State, can_recycle, map_state};
use miga_model::{Map, NodeId};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

/// One item to move, with what must still hold when it is moved.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: NodeId,
    pub path: PathBuf,
    pub dir: bool,
    pub bytes: u64,
    /// The copy that stays, which must still be byte-identical to this one.
    pub twin: Option<PathBuf>,
    /// Saved stamp of a confirmed file, which must still match the file.
    pub stamp: Option<String>,
}

/// The confirmed items, outermost only (an item inside a selected folder goes with it).
pub fn confirmed(map: &Map, d: &Decisions) -> Vec<NodeId> {
    let mut ids: Vec<(usize, NodeId)> = d
        .confirmed
        .keys()
        .chain(d.safe_files.iter())
        .copied()
        .filter(|&id| map.nodes[id].parent.is_some() || map.root_id == Some(id))
        .filter(|&id| can_recycle(map, id, d) && map_state(map, id, d) == State::Safe)
        .map(|id| (map.path(id).len(), id))
        .collect();
    ids.sort();
    ids.dedup();
    let mut chosen: HashSet<NodeId> = HashSet::new();
    let mut out = vec![];
    for (_, id) in ids {
        let mut up = map.parent(id);
        let mut inside = false;
        while let Some(a) = up {
            if chosen.contains(&a) {
                inside = true;
                break;
            }
            up = map.parent(a);
        }
        if !inside && chosen.insert(id) {
            out.push(id);
        }
    }
    out
}

/// Builds the items for `ids`; `files` are the saved file confirmations (path → stamp).
pub fn items(map: &Map, d: &Decisions, ids: &[NodeId], files: &HashMap<String, String>) -> Vec<Item> {
    ids.iter()
        .map(|&id| {
            let n = &map.nodes[id];
            let path = map.path(id);
            let twin = if n.copy_verified {
                n.copy_path.as_deref().map(PathBuf::from)
            } else {
                n.group.and_then(|g| d.keep.get(&g)).filter(|&&k| k != id).map(|&k| PathBuf::from(map.path(k)))
            };
            let stamp = d.safe_files.contains(&id).then(|| files.get(&path).cloned()).flatten();
            Item { id, path: PathBuf::from(path), dir: n.dir, bytes: n.bytes, twin, stamp }
        })
        .collect()
}

/// `validateRecyclePath` plus the per-item checks. `installed` maps install folders to apps.
pub fn check(item: &Item, installed: &HashMap<String, String>) -> Result<(), String> {
    if let Some(twin) = &item.twin
        && !miga_scan::same_content(&item.path, twin).unwrap_or(false)
    {
        return Err("La copia elegida ha cambiado.".into());
    }
    if let Some(saved) = &item.stamp
        && crate::store::file_stamp(&item.path.to_string_lossy(), item.bytes).as_ref() != Some(saved)
    {
        return Err("El archivo ha cambiado.".into());
    }
    let text = item.path.to_string_lossy();
    for (location, app) in installed {
        let owns = miga_model::rules::same(&text, location)
            || starts_within(&text, location)
            || (item.dir && starts_within(location, &text));
        if owns {
            return Err(format!("Windows registra una instalación de {app} en esta ruta."));
        }
    }
    if miga_platform::drive(&item.path) != miga_platform::Drive::Fixed {
        return Err("La Papelera de Miga requiere una unidad local fija.".into());
    }
    match std::fs::symlink_metadata(&item.path) {
        Ok(m) if m.is_dir() == item.dir => {}
        _ => return Err("El tipo de elemento cambió. Vuelve a analizar la carpeta.".into()),
    }
    let mut up: Option<&Path> = Some(&item.path);
    while let Some(p) = up {
        if let Some(tag) = miga_platform::reparse_tag(p)
            && !miga_platform::is_cloud_tag(tag)
        {
            return Err("La ruta contiene un enlace o punto de reanálisis.".into());
        }
        up = p.parent();
    }
    Ok(())
}

/// True when `path` is strictly inside folder `dir` (case-insensitive).
fn starts_within(path: &str, dir: &str) -> bool {
    let dir = dir.trim_end_matches('\\');
    path.len() > dir.len() + 1 && path.as_bytes()[dir.len()] == b'\\' && miga_model::rules::same(&path[..dir.len()], dir)
}

/// Shared state of a running move, read by the UI on a timer.
pub struct Job {
    pub started: Instant,
    pub total: usize,
    pub state: Mutex<JobState>,
    /// Item order, for the per-tile progress.
    pub ids: Vec<NodeId>,
}

#[derive(Default)]
pub struct JobState {
    pub done: usize,
    /// Items that left the disk, and when.
    pub gone: Vec<(NodeId, Instant)>,
    /// Items left in place, with the reason.
    pub failed: Vec<(NodeId, String)>,
    pub finished: bool,
}

/// Checks and moves every item, one at a time so progress can be shown.
pub fn run(job: &Job, items: Vec<Item>, installed: &HashMap<String, String>) {
    run_with(job, items, installed, |path| trash::delete(path).map_err(|e| e.to_string()));
}

fn run_with(job: &Job, items: Vec<Item>, installed: &HashMap<String, String>, delete: impl Fn(&Path) -> Result<(), String> + std::panic::RefUnwindSafe) {
    // Copies that stay because an identical one already went.
    let mut kept: Vec<PathBuf> = vec![];
    // What Windows has loaded right now, not when the map was built.
    let loaded: Vec<String> =
        miga_platform::loaded_modules().processes.into_iter().flat_map(|p| p.modules).map(|m| m.to_string_lossy().into_owned()).collect();
    for item in items {
        let text = item.path.to_string_lossy();
        let in_use = loaded.iter().any(|m| miga_model::rules::same(m, &text) || starts_within(m, &text));
        // A panic inside the shell call must not leave the job unfinished.
        let holds_kept = kept.iter().map(|k| k.to_string_lossy()).any(|k| miga_model::rules::same(&k, &text) || starts_within(&k, &text));
        let ready = if in_use {
            Err("Elemento en uso o protegido.".to_string())
        } else if holds_kept {
            Err("Guarda la única copia que queda de algo que acabas de mover.".to_string())
        } else {
            check(&item, installed)
        };
        let outcome = ready.and_then(|()| {
            std::panic::catch_unwind(|| delete(&item.path)).unwrap_or_else(|_| Err("Windows no pudo mover el elemento.".to_string()))
        });
        let left = item.path.exists();
        let mut s = job.state.lock().unwrap();
        s.done += 1;
        match outcome {
            Ok(()) if !left => {
                s.gone.push((item.id, Instant::now()));
                kept.extend(item.twin);
            }
            Ok(()) => s.failed.push((item.id, "Windows no movió el elemento.".into())),
            Err(e) => s.failed.push((item.id, e)),
        }
    }
    job.state.lock().unwrap().finished = true;
}

/// Share of a tile's blocks already switched off. Every tile advances on the job's overall
/// progress, paced so a quick move still shows motion for about 1.5 s.
pub fn tile_fraction(job: &Job, index: usize, now: Instant) -> f32 {
    let s = job.state.lock().unwrap();
    let n = job.total.max(1) as f32;
    let paced = ((now - job.started).as_secs_f32() / 1.5).min(n - 0.1) / n;
    let f = (s.done as f32 / n).max(paced).min(0.99);
    (f * n - index as f32).clamp(0.0, 0.6)
}

/// A removal that touched duplicates, verified copies or items under review needs a fresh
/// scan; anything else can be pruned from the tree directly.
pub fn needs_rescan(map: &Map, d: &Decisions, ids: &[NodeId]) -> bool {
    ids.iter().any(|&id| {
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            let node = &map.nodes[n];
            if node.group.is_some() || node.copy_verified || node.kept_original || map_state(map, n, d) == State::Review {
                return true;
            }
            stack.extend(map.kids(n));
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_checks() {
        assert!(starts_within("C:\\Apps\\Tool\\x", "c:\\apps\\tool"));
        assert!(!starts_within("C:\\Apps\\Toolbox", "C:\\Apps\\Tool"));
        assert!(!starts_within("C:\\Apps\\Tool", "C:\\Apps\\Tool"));
    }

    /// Marking a copy and also the folder that holds the one to keep must not lose both.
    #[test]
    fn one_of_the_identical_copies_always_stays() {
        let dir = std::env::temp_dir().join(format!("miga-twin-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("carpeta")).unwrap();
        let (copy, keep) = (dir.join("a.txt"), dir.join("carpeta").join("a.txt"));
        std::fs::write(&copy, "hola").unwrap();
        std::fs::write(&keep, "hola").unwrap();
        let items = vec![
            Item { id: 1, path: copy.clone(), dir: false, bytes: 4, twin: Some(keep.clone()), stamp: None },
            Item { id: 2, path: dir.join("carpeta"), dir: true, bytes: 4, twin: None, stamp: None },
        ];
        let job = Job { started: Instant::now(), total: 2, state: Mutex::default(), ids: vec![1, 2] };
        run_with(&job, items, &HashMap::new(), |p| if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map_err(|e| e.to_string()));
        let s = job.state.lock().unwrap();
        assert!(!copy.exists() && keep.exists(), "{:?}", s.failed);
        assert_eq!((s.gone.len(), s.failed.len(), s.finished), (1, 1, true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn moved_file_must_match_its_stamp() {
        let dir = std::env::temp_dir().join(format!("miga-recycle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.txt");
        std::fs::write(&f, "hola").unwrap();
        let item = Item { id: 0, path: f.clone(), dir: false, bytes: 4, twin: None, stamp: Some("4:0:0".into()) };
        assert_eq!(check(&item, &HashMap::new()), Err("El archivo ha cambiado.".into()));
        let item = Item { dir: true, stamp: None, ..item };
        assert_eq!(check(&item, &HashMap::new()), Err("El tipo de elemento cambió. Vuelve a analizar la carpeta.".into()));
        let owner = HashMap::from([(dir.display().to_string(), "Tool".to_string())]);
        let item = Item { dir: false, ..item };
        assert_eq!(check(&item, &owner), Err("Windows registra una instalación de Tool en esta ruta.".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
