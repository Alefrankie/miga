//! Parallel directory walk.

use crate::{Progress, Sink, is_link, workers};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// What a walk found.
#[derive(Debug, Default)]
pub struct Walk {
    /// Recognised Cargo build folders (`target` beside a `Cargo.toml`) and their size.
    pub builds: Vec<(PathBuf, u64)>,
    /// Non-empty files outside build folders, by size: the duplicate candidates.
    pub sizes: BTreeMap<u64, Vec<PathBuf>>,
    /// The five largest files, largest first.
    pub largest: Vec<(u64, PathBuf)>,
    /// Logical size of every file.
    pub total: u64,
    pub files: u64,
    /// Entries that could not be read.
    pub errors: u64,
    /// Links and reparse points skipped.
    pub links: u64,
    /// Running size of each first-level entry, so a caller can draw the map while walking.
    parts: HashMap<PathBuf, (bool, u64)>,
    dirty: Vec<PathBuf>,
}

struct Queue {
    pending: Vec<(PathBuf, Option<usize>)>,
    active: usize,
}

fn regular_file(path: PathBuf) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !is_link(&m))
}

fn is_recycle_bin(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("$Recycle.Bin"))
        && path.parent().is_some_and(|parent| parent.parent().is_none())
}

#[cfg(all(test, windows))]
#[test]
fn skips_only_drive_recycle_bin() {
    assert!(is_recycle_bin(Path::new(r"C:\$RECYCLE.BIN")));
    assert!(!is_recycle_bin(Path::new(r"C:\projects\$Recycle.Bin")));
    assert!(Path::new(r"C:\$Recycle.Bin\user").ancestors().any(is_recycle_bin));
}

/// True for `target` folders that Cargo produced: `Cargo.toml` beside and `.rustc_info.json` inside.
fn cargo_build(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == "target")
        && dir.parent().is_some_and(|p| regular_file(p.join("Cargo.toml")))
        && regular_file(dir.join(".rustc_info.json"))
}

/// Reads one directory: subdirectories to queue, files with their size, the day each one
/// changed, errors and links.
type Listing = (Vec<PathBuf>, Vec<(u64, PathBuf)>, Vec<u16>, u64, u64);

fn list(dir: &Path) -> Listing {
    let (mut subdirs, mut found, mut days, mut errors, mut links) = (vec![], vec![], vec![], 0, 0);
    match fs::read_dir(dir) {
        Err(_) => errors += 1,
        Ok(entries) => {
            for entry in entries {
                if entry.as_ref().is_ok_and(|entry| is_recycle_bin(&entry.path())) {
                    continue;
                }
                let Ok((p, m)) = entry.and_then(|e| Ok((e.path(), e.metadata()?))) else {
                    errors += 1;
                    continue;
                };
                if is_link(&m) {
                    links += 1;
                } else if m.is_dir() {
                    subdirs.push(p);
                } else if m.is_file() {
                    found.push((m.len(), p));
                    days.push(m.modified().map_or(0, day));
                }
            }
        }
    }
    (subdirs, found, days, errors, links)
}

/// Days from 1970 to `t`, which fits until 2149; 0 for anything earlier.
pub fn day(t: std::time::SystemTime) -> u16 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400).try_into().unwrap_or(u16::MAX))
}

impl Walk {
    fn add(&mut self, root: &Path, build: Option<usize>, found: Vec<(u64, PathBuf)>, live: bool) {
        for (len, p) in found {
            self.files += 1;
            self.total += len;
            if live
                && len > 0
                && let Some(first) = p.strip_prefix(root).ok().and_then(|r| r.components().next())
            {
                let top = root.join(first);
                let is_dir = top != p;
                self.parts.entry(top.clone()).or_insert((is_dir, 0)).1 += len;
                self.dirty.push(top);
            }
            // Ties compare by path too, so the list does not depend on thread arrival order
            // (the legacy scanner kept whichever equal-size file a worker reported first).
            if self.largest.len() < 5 || (len, &p) > (self.largest[4].0, &self.largest[4].1) {
                self.largest.push((len, p.clone()));
                self.largest.sort_unstable_by(|a, b| b.cmp(a));
                self.largest.truncate(5);
            }
            if let Some(i) = build {
                self.builds[i].1 += len;
            } else if len > 0 {
                self.sizes.entry(len).or_default().push(p);
            }
        }
    }

    fn report(&mut self, sink: &dyn Sink) {
        sink.progress(Progress::Walk { files: self.files, total: self.total });
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.sort_unstable();
        dirty.dedup();
        for top in dirty {
            if let (Some((is_dir, bytes)), Some(name)) = (self.parts.get(&top), top.file_name()) {
                sink.progress(Progress::Part { is_dir: *is_dir, bytes: *bytes, name });
            }
        }
        for (path, bytes) in &self.builds {
            sink.progress(Progress::Build { bytes: *bytes, path });
        }
    }
}

/// Walks `root` on several threads. Each thread reads whole directories and merges what it
/// found under one lock, so the shared state is touched once per directory.
///
/// Links and reparse points are counted and skipped, never followed. With a `sink`, every
/// directory is reported as it is read and progress about every 250 ms.
pub fn walk(root: &Path, sink: Option<&dyn Sink>) -> io::Result<Walk> {
    if root.ancestors().any(is_recycle_bin) {
        return Err(io::Error::other("La Papelera de reciclaje está excluida del análisis."));
    }
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() || is_link(&meta) {
        return Err(io::Error::other("Elige una carpeta normal, sin enlaces."));
    }
    fs::read_dir(root)?;
    let state = Mutex::new(Walk::default());
    let queue = Mutex::new(Queue { pending: vec![(root.to_path_buf(), None)], active: 0 });
    let wake = Condvar::new();
    let finished = AtomicBool::new(false);
    if let Some(s) = sink {
        s.progress(Progress::Walk { files: 0, total: 0 });
    }
    std::thread::scope(|scope| {
        for _ in 0..workers() {
            scope.spawn(|| {
                loop {
                    let (dir, mut build) = {
                        let mut q = queue.lock().unwrap();
                        if sink.is_some_and(|s| s.cancelled()) {
                            q.pending.clear();
                        }
                        loop {
                            if let Some(item) = q.pending.pop() {
                                q.active += 1;
                                break item;
                            }
                            if q.active == 0 {
                                wake.notify_all();
                                return;
                            }
                            q = wake.wait(q).unwrap();
                        }
                    };
                    if build.is_none() && cargo_build(&dir) {
                        let mut s = state.lock().unwrap();
                        build = Some(s.builds.len());
                        s.builds.push((dir.clone(), 0));
                    }
                    let (subdirs, found, days, errors, links) = list(&dir);
                    if let Some(s) = sink {
                        s.directory(&dir, build.is_some(), &found, &days);
                    }
                    {
                        let mut s = state.lock().unwrap();
                        s.errors += errors;
                        s.links += links;
                        s.add(root, build, found, sink.is_some());
                    }
                    let mut q = queue.lock().unwrap();
                    q.pending.extend(subdirs.into_iter().map(|p| (p, build)));
                    q.active -= 1;
                    wake.notify_all();
                }
            });
        }
        if let Some(sink) = sink {
            let (state, finished) = (&state, &finished);
            scope.spawn(move || {
                while !finished.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    state.lock().unwrap().report(sink);
                }
            });
        }
        // Scoped workers end once the queue is empty; then stop the reporter.
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let q = queue.lock().unwrap();
            if q.pending.is_empty() && q.active == 0 {
                finished.store(true, Ordering::Relaxed);
                break;
            }
        }
    });
    let mut w = state.into_inner().unwrap();
    if let Some(s) = sink {
        w.report(s);
    }
    Ok(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_cargo_builds_and_candidates() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        fs::write(r.join("Cargo.toml"), "x").unwrap();
        fs::create_dir_all(r.join("target/debug")).unwrap();
        fs::write(r.join("target/.rustc_info.json"), "{}").unwrap();
        fs::write(r.join("target/debug/a.exe"), [1; 100]).unwrap();
        fs::write(r.join("one.txt"), [2; 100]).unwrap();
        fs::write(r.join("empty"), []).unwrap();
        let w = walk(r, None).unwrap();
        assert_eq!(w.files, 5);
        assert_eq!(w.total, 1 + 2 + 100 + 100);
        assert_eq!(w.builds, vec![(r.join("target"), 102)]);
        assert_eq!(w.sizes.get(&100), Some(&vec![r.join("one.txt")]));
        assert!(!w.sizes.contains_key(&0));
    }

    #[test]
    fn rejects_files_as_root() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("f");
        fs::write(&f, "x").unwrap();
        assert!(walk(&f, None).is_err());
    }
}
