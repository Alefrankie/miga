//! Background scan: walk, build the model, then verify duplicates.
//!
//! The scanner runs on a background thread and writes live progress into [`Live`], which
//! the UI reads on a timer. Results come back through the task's return value.

use miga_model::{Context, Listing, Map, NodeId};
use miga_scan::{Cache, Groups, Progress, Sink, verify, walk};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// What the progress panel shows while scanning.
#[derive(Default)]
pub struct Live {
    /// Running size of each first-level entry: name → (is folder, bytes).
    pub parts: HashMap<String, (bool, u64)>,
    /// Cargo build folders found so far.
    pub builds: HashMap<PathBuf, u64>,
    pub files: u64,
    pub total: u64,
    /// Walk finished; the model is being built.
    pub building: bool,
    /// Duplicate candidates checked and in total.
    pub verify: Option<(usize, usize)>,
}

/// Shared between the UI and the scanner threads.
pub struct Shared {
    pub live: Mutex<Live>,
    pub cancel: AtomicBool,
    pub started: Instant,
    listing: Mutex<Listing>,
}

impl Shared {
    pub fn new() -> Arc<Shared> {
        Arc::new(Shared { live: Mutex::default(), cancel: AtomicBool::new(false), started: Instant::now(), listing: Mutex::default() })
    }
}

impl Sink for Shared {
    fn directory(&self, dir: &Path, build: bool, files: &[(u64, PathBuf)]) {
        self.listing.lock().unwrap().add(dir, build, files);
    }

    fn progress(&self, p: Progress<'_>) {
        let mut live = self.live.lock().unwrap();
        match p {
            Progress::Walk { files, total } => (live.files, live.total) = (files, total),
            Progress::Part { is_dir, bytes, name } => {
                live.parts.insert(name.to_string_lossy().into_owned(), (is_dir, bytes));
            }
            Progress::Build { bytes, path } => {
                live.builds.insert(path.to_path_buf(), bytes);
            }
            Progress::Verify { done, total } => live.verify = Some((done, total)),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// A finished walk: the model plus the duplicate candidates still to verify.
pub struct Scanned {
    pub map: Map,
    pub candidates: BTreeMap<u64, Vec<PathBuf>>,
    /// Nodes Windows has in use, with the processes using them.
    pub usage: HashMap<NodeId, Vec<String>>,
    /// How many running programs were checked, for the status line.
    pub usage_summary: String,
}

/// `readWindowsUsage`: every loaded executable or DLL marks its file and each folder above
/// it that is on the map with `"{process} (PID {id})"`.
pub fn usage(map: &Map) -> (HashMap<NodeId, Vec<String>>, String) {
    let found = miga_platform::loaded_modules();
    let mut owners: HashMap<NodeId, Vec<String>> = HashMap::new();
    for p in &found.processes {
        let owner = format!("{} (PID {})", p.name, p.pid);
        for module in &p.modules {
            let text = module.to_string_lossy();
            let mut path = Some(text.as_ref());
            let mut deepest = None;
            while let Some(candidate) = path {
                if let Some(id) = map.get(candidate) {
                    deepest = Some(id);
                    break;
                }
                path = miga_model::rules::parent(candidate);
            }
            let mut up = deepest;
            while let Some(id) = up {
                let list = owners.entry(id).or_default();
                if list.last() != Some(&owner) && !list.contains(&owner) {
                    list.push(owner.clone());
                }
                up = map.parent(id);
            }
        }
    }
    let mut summary = crate::format::plural(found.readable as u64, "programa abierto comprobado", "programas abiertos comprobados");
    if found.unavailable > 0 {
        summary += &format!(" ({} sin acceso)", crate::format::count(found.unavailable as u64));
    }
    (owners, summary)
}

/// Why a folder could not be read, in words the user can act on.
fn reason(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "Windows no te da permiso para leerla. Prueba con una carpeta de dentro o con otra.".into(),
        std::io::ErrorKind::NotFound => "Ya no está en su sitio. Puede que la hayas movido o borrado.".into(),
        _ => e.to_string(),
    }
}

/// Walks `root` and builds the model. Runs on a background thread.
pub fn scan(root: &Path, shared: &Shared, installed: &HashMap<String, String>, managed: &[String]) -> Result<Scanned, String> {
    let w = walk(root, Some(shared)).map_err(|e| reason(&e))?;
    if shared.cancelled() {
        return Err("Análisis cancelado".into());
    }
    shared.live.lock().unwrap().building = true;
    let listing = std::mem::take(&mut *shared.listing.lock().unwrap());
    let ctx = Context { installed, managed };
    let mut map = Map::from_listing(listing, &root.display().to_string(), &ctx, w.errors, w.links);
    map.propagate(&Default::default());
    let candidates = w.sizes.into_iter().filter(|(_, p)| p.len() > 1).collect();
    let (usage, usage_summary) = usage(&map);
    Ok(Scanned { map, candidates, usage, usage_summary })
}

/// Verifies duplicate candidates, for [`Map::apply_duplicates`].
/// `root` is the folder they were found in.
pub fn duplicates(root: PathBuf, candidates: BTreeMap<u64, Vec<PathBuf>>, shared: &Shared) -> Option<Groups> {
    let cache = Cache::at(crate::store::dir().map(|d| d.join("huellas.tsv")));
    let (groups, _failed) = verify(candidates, &cache, Some(shared));
    let cancelled = shared.cancelled();
    // Saving writes a large file; do it off the result's path.
    std::thread::spawn(move || cache.save((!cancelled).then_some(root.as_path())));
    if cancelled {
        return None;
    }
    Some(groups)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_missing_folder_is_explained_without_codes() {
        let e = miga_scan::walk(std::path::Path::new("C:\\miga no existe"), None).unwrap_err();
        let text = super::reason(&e);
        assert!(text.starts_with("Ya no está") && !text.contains("os error"), "{text}");
    }
}
