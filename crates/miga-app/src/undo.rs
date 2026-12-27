//! What Miga moved to the Recycle Bin, and putting it back where it was.

use crate::{
    app::{Cx, Miga},
    format,
    recycle::JobState,
    store::{self, Moved},
};
use chrono::{Local, TimeDelta};
use miga_model::rules::same;
use std::{collections::HashSet, path::Path};
use trash::{TrashItem, os_limited};

/// How many are remembered.
const LIMIT: usize = 200;

/// `path` as Windows writes it, from its folder, since what it names has just left.
fn real(path: &str) -> String {
    let path = Path::new(path);
    let whole = path.parent().and_then(|p| p.canonicalize().ok()).zip(path.file_name()).map(|(p, name)| p.join(name));
    let text = whole.as_deref().unwrap_or(path).to_string_lossy().into_owned();
    text.strip_prefix(r"\\?\").map_or(text.clone(), String::from)
}

/// The item of the bin that is `moved`. The bin can hold several from the same path, and only
/// the one that arrived when Miga moved it will do.
fn pick<'a>(bin: &'a [TrashItem], moved: &Moved) -> Option<&'a TrashItem> {
    let apart = |i: &TrashItem| (i.time_deleted - moved.when.timestamp()).abs();
    bin.iter()
        .filter(|i| {
            let path = i.original_path();
            let path = path.to_string_lossy();
            (same(&path, &moved.path) || same(&path, &moved.real)) && apart(i) <= TimeDelta::minutes(2).num_seconds()
        })
        .min_by_key(|i| apart(i))
}

/// Tells one move from another of the same path.
pub fn ticket(m: &Moved) -> (String, i64) {
    (m.path.clone(), m.when.timestamp())
}

/// Puts `moved` back, or says why not. Never replaces what is there now.
fn put_back(bin: &[TrashItem], moved: &Moved) -> Result<(), String> {
    let Some(item) = pick(bin, moved) else { return Err("Ya no está en la Papelera.".into()) };
    let path = Path::new(&moved.path);
    if path.symlink_metadata().is_ok() {
        return Err("Ya hay algo con ese nombre en su sitio.".into());
    }
    std::fs::create_dir_all(&item.original_parent).map_err(|_| "No se pudo volver a crear su carpeta.".to_string())?;
    os_limited::restore_all([item.clone()]).map_err(|_| "Windows no pudo devolverlo a su sitio.".to_string())?;
    if path.symlink_metadata().is_err() {
        return Err("Windows no lo devolvió a su sitio.".into());
    }
    Ok(())
}

/// Runs `work` on a thread of its own: the shell needs COM initialised its own way, and
/// GPUI's pool threads already initialised it differently.
async fn alone<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::spawn(work).join().ok()
}

impl Miga {
    /// Notes what a move took to the bin, before the map forgets it.
    pub fn remember_moved(&mut self, job: &JobState) {
        let Some(map) = &self.map else { return };
        let now = Local::now();
        let moved = job.gone.iter().map(|&(id, at)| {
            let path = map.path(id);
            Moved { real: real(&path), path, bytes: map.nodes[id].bytes, when: now - TimeDelta::from_std(at.elapsed()).unwrap_or_default() }
        });
        let mut all: Vec<Moved> = moved.collect();
        self.lens.just_moved = all.len().min(LIMIT);
        all.extend(std::mem::take(&mut self.lens.moved));
        all.truncate(LIMIT);
        store::save_moved(&all);
        self.lens.moved = all;
    }

    /// Finds out which of the moved things are still in the bin.
    pub fn check_bin(&mut self, cx: &mut Cx) {
        let moved = self.lens.moved.clone();
        let work = cx.background_executor().spawn(alone(move || {
            let bin = os_limited::list().ok()?;
            Some(moved.iter().filter(|m| pick(&bin, m).is_some()).map(ticket).collect::<HashSet<_>>())
        }));
        cx.spawn(async move |this, cx| {
            let found = work.await.flatten();
            let _ = this.update(cx, |this, cx| {
                this.lens.in_bin = found;
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts back the first `count` moved things.
    pub fn undo_last(&mut self, count: usize, cx: &mut Cx) {
        self.put_back(self.lens.moved.iter().take(count).cloned().collect(), cx);
    }

    /// Puts `wanted` back in place, then analyses the folder on screen again if it changed.
    pub fn put_back(&mut self, wanted: Vec<Moved>, cx: &mut Cx) {
        if wanted.is_empty() || self.lens.restoring || !self.editable() {
            return;
        }
        self.lens.restoring = true;
        self.status = "Devolviendo a su sitio…".into();
        let work = cx.background_executor().spawn(alone(move || {
            let bin = os_limited::list().unwrap_or_default();
            // Latest first: a folder moved after something inside it has to be there again.
            wanted.into_iter().map(|m| (put_back(&bin, &m), m)).collect::<Vec<_>>()
        }));
        cx.spawn(async move |this, cx| {
            let done = work.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| this.put_back_finished(done, cx));
        })
        .detach();
        cx.notify();
    }

    fn put_back_finished(&mut self, done: Vec<(Result<(), String>, Moved)>, cx: &mut Cx) {
        self.lens.restoring = false;
        self.lens.just_moved = 0;
        let back: Vec<&Moved> = done.iter().filter(|(r, _)| r.is_ok()).map(|(_, m)| m).collect();
        let why = done.iter().find_map(|(r, _)| r.as_ref().err());
        let summary = match (back.len(), why) {
            (0, why) => format!("No se devolvió nada. {}", why.map_or("Windows no respondió.", |w| w)),
            (n, None) => format!("{} a su sitio", format::plural(n as u64, "elemento devuelto", "elementos devueltos")),
            (n, Some(why)) => format!("{} a su sitio, {} no. {why}", format::plural(n as u64, "elemento devuelto", "elementos devueltos"), done.len() - n),
        };
        self.lens.moved.retain(|m| !back.iter().any(|b| b.path == m.path && b.when == m.when));
        store::save_moved(&self.lens.moved);
        self.check_bin(cx);
        let root = self.map.as_ref().map(|m| m.root.clone()).filter(|root| {
            let inside = format!("{}\\", root.trim_end_matches('\\'));
            back.iter().any(|m| m.path.get(..inside.len()).is_some_and(|p| same(p, &inside)))
        });
        if let Some(root) = root {
            let folder = self.current.and_then(|c| self.map.as_ref().map(|m| m.path(c)));
            self.rescan(root.into(), folder, summary, true, cx);
            return;
        }
        self.status = summary.into();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, at: i64) -> TrashItem {
        TrashItem { id: id.into(), name: "a.txt".into(), original_parent: "C:\\r".into(), time_deleted: at }
    }

    #[test]
    fn only_what_miga_moved_comes_back() {
        let moved = Moved { path: "C:\\R\\A.txt".into(), real: String::new(), bytes: 1, when: Local::now() };
        let at = moved.when.timestamp();
        let bin = [item("de otro día", at - 90_000), item("suyo", at - 1), item("de después", at + 600)];
        assert_eq!(pick(&bin, &moved).unwrap().id, "suyo");
        assert!(pick(&bin[..1], &moved).is_none());
    }

    /// Uses the real Recycle Bin, which it leaves as it was.
    #[test]
    #[cfg(windows)]
    fn a_moved_file_goes_back_without_replacing_anything() {
        let dir = std::env::temp_dir().join(format!("miga-undo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("vuelve.txt");
        std::fs::write(&file, "hola").unwrap();
        if trash::delete(&file).is_err() {
            return; // No Recycle Bin on this machine, such as some test servers.
        }
        let path = file.to_string_lossy().into_owned();
        let moved = Moved { real: real(&path), path, bytes: 4, when: Local::now() };
        let bin = os_limited::list().unwrap();
        std::fs::write(&file, "otro").unwrap();
        assert_eq!(put_back(&bin, &moved), Err("Ya hay algo con ese nombre en su sitio.".into()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "otro");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(put_back(&bin, &moved), Ok(()), "also when its folder is gone");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hola");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
