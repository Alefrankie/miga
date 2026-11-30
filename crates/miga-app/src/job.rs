//! Background scan: walk, build the model, then verify duplicates.
//!
//! The scanner runs on a background thread and writes live progress into [`Live`], which
//! the UI reads on a timer. Results come back through the task's return value.

use miga_model::{Context, Listing, Map};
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
}

/// Walks `root` and builds the model. Runs on a background thread.
pub fn scan(root: &Path, shared: &Shared, installed: &HashMap<String, String>, managed: &[String]) -> Result<Scanned, String> {
    let w = walk(root, Some(shared)).map_err(|e| e.to_string())?;
    if shared.cancelled() {
        return Err("Análisis cancelado".into());
    }
    shared.live.lock().unwrap().building = true;
    let listing = std::mem::take(&mut *shared.listing.lock().unwrap());
    let ctx = Context { installed, managed };
    let mut map = Map::from_listing(listing, &root.display().to_string(), &ctx, w.errors, w.links);
    map.propagate(&Default::default());
    let candidates = w.sizes.into_iter().filter(|(_, p)| p.len() > 1).collect();
    Ok(Scanned { map, candidates })
}

/// Verifies duplicate candidates, for [`Map::apply_duplicates`].
pub fn duplicates(candidates: BTreeMap<u64, Vec<PathBuf>>, shared: &Shared) -> Option<Groups> {
    let cache = Cache::load();
    let (groups, _failed) = verify(candidates, &cache, Some(shared));
    // Saving checks every remembered path; do it off the result's path.
    std::thread::spawn(move || cache.save());
    if shared.cancelled() {
        return None;
    }
    Some(groups)
}
