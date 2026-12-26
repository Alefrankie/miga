//! Fingerprints remembered between runs in `%LOCALAPPDATA%\Miga\huellas.tsv`.

use crate::only_online;
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    hash::Hasher,
    io::{self, BufRead, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::UNIX_EPOCH,
};

/// Bytes hashed by the cheap first pass.
pub(crate) const HEAD: u64 = 16 * 1024;

/// Asked now and then while reading; true to give up.
pub(crate) type Stop<'a> = &'a dyn Fn() -> bool;

/// Fingerprints of one file, valid while its size and modification time are unchanged.
#[derive(Clone, Debug)]
struct Prints {
    size: u64,
    modified: u128,
    head: Option<u64>,
    full: Option<u64>,
    /// Group leader this file was found identical to byte by byte, with the leader's
    /// modification time then. Any change to either file drops the match.
    twin: Option<(u128, PathBuf)>,
    /// Checked in this run, so the file is known to exist.
    seen: bool,
}

/// Fingerprints from earlier runs, keyed by path. Lets a second analysis of the same
/// folder skip reading files that did not change.
pub struct Cache {
    file: Option<PathBuf>,
    entries: Mutex<HashMap<PathBuf, Prints>>,
    /// Something was learnt since the file was read, so it is worth writing again.
    changed: AtomicBool,
}

/// Hash of the first `limit` bytes, or of the whole file when `limit` is `None`. Fails once
/// `stop` says so: a large file can take minutes.
fn fingerprint(path: &Path, limit: Option<u64>, stop: Stop<'_>) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut left = limit.unwrap_or(u64::MAX);
    while left > 0 {
        if stop() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let want = left.min(buffer.len() as u64) as usize;
        let read = file.read(&mut buffer[..want])?;
        if read == 0 {
            break;
        }
        hasher.write(&buffer[..read]);
        left -= read as u64;
    }
    Ok(hasher.finish())
}

impl Cache {
    /// Loads the cache from `%LOCALAPPDATA%\Miga\huellas.tsv`, or starts empty.
    pub fn load() -> Cache {
        Cache::at(env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Miga").join("huellas.tsv")))
    }

    /// Loads the cache from `file`; `None` keeps everything in memory only.
    pub fn at(file: Option<PathBuf>) -> Cache {
        let mut entries = HashMap::new();
        if let Some(f) = file.as_ref().and_then(|f| File::open(f).ok()) {
            for line in io::BufReader::new(f).lines().map_while(Result::ok) {
                if let Some((path, prints)) = parse(&line) {
                    entries.insert(path, prints);
                }
            }
        }
        Cache { file, entries: Mutex::new(entries), changed: AtomicBool::new(false) }
    }

    /// Head (`full == false`) or full fingerprint of `path`, which is `n` bytes long. `None`
    /// for a file that is only in the cloud, which reading would download.
    pub(crate) fn print(&self, path: &Path, n: u64, full: bool, stop: Stop<'_>) -> io::Result<Option<u64>> {
        let about = fs::metadata(path)?;
        if only_online(&about) {
            return Ok(None);
        }
        let modified = about.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let known = self.entries.lock().unwrap().get_mut(path).map(|e| {
            e.seen = true;
            e.clone()
        });
        let mut entry = match known {
            Some(e) if e.size == n && e.modified == modified => e,
            _ => Prints { size: n, modified, head: None, full: None, twin: None, seen: true },
        };
        // A file no longer than HEAD is hashed whole by the head pass.
        let full = full && n > HEAD;
        if let Some(v) = if full { entry.full } else { entry.head } {
            return Ok(Some(v));
        }
        let value = fingerprint(path, if full { None } else { Some(HEAD) }, stop)?;
        if full {
            entry.full = Some(value);
        } else {
            entry.head = Some(value);
        }
        self.entries.lock().unwrap().insert(path.to_path_buf(), entry);
        self.changed.store(true, Ordering::Relaxed);
        Ok(Some(value))
    }

    /// Whether the full fingerprint of `path` is remembered. As in [`Cache::known_twin`], the
    /// file was fingerprinted in this run, so its entry is current.
    pub(crate) fn knows_full(&self, path: &Path) -> bool {
        self.entries.lock().unwrap().get(path).is_some_and(|e| e.full.is_some())
    }

    /// True when an earlier run already compared `path` with `leader` byte by byte and
    /// neither file changed since. Both were fingerprinted in this run, so their entries
    /// are current: a changed file has had its entry, and its twin, reset.
    pub(crate) fn known_twin(&self, path: &Path, leader: &Path) -> bool {
        let entries = self.entries.lock().unwrap();
        let (Some(e), Some(l)) = (entries.get(path), entries.get(leader)) else { return false };
        matches!(&e.twin, Some((m, p)) if p == leader && *m == l.modified)
    }

    pub(crate) fn remember_twin(&self, path: &Path, leader: &Path) {
        let mut entries = self.entries.lock().unwrap();
        let Some(modified) = entries.get(leader).map(|l| l.modified) else { return };
        if let Some(e) = entries.get_mut(path) {
            e.twin = Some((modified, leader.to_path_buf()));
            self.changed.store(true, Ordering::Relaxed);
        }
    }

    /// Writes the cache back through a temporary file, when there is something new to keep.
    ///
    /// `verified` is the folder whose candidates were all checked in this run: what the cache
    /// remembers inside it but was not checked is gone from the disk or no longer shares its
    /// size with another file, so it is dropped. Asking the disk about every remembered path
    /// instead took over a minute on a large cache, and closing Miga meanwhile lost it all.
    pub fn save(&self, verified: Option<&Path>) {
        let Some(file) = &self.file else { return };
        let mut entries = self.entries.lock().unwrap();
        let before = entries.len();
        if let Some(root) = verified {
            entries.retain(|path, e| e.seen || !path.starts_with(root));
        }
        if entries.len() == before && !self.changed.load(Ordering::Relaxed) {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let temporary = file.with_extension("tmp");
        let written = (|| -> io::Result<()> {
            let mut out = BufWriter::new(File::create(&temporary)?);
            let hex = |v: Option<u64>| v.map_or("-".to_string(), |v| format!("{v:x}"));
            for (path, e) in entries.iter() {
                let (tm, tp) =
                    e.twin.as_ref().map_or(("-".to_string(), String::new()), |(m, p)| (m.to_string(), p.display().to_string()));
                writeln!(out, "{}\t{}\t{}\t{}\t{tm}\t{tp}\t{}", e.size, e.modified, hex(e.head), hex(e.full), path.display())?;
            }
            out.flush()
        })();
        if written.is_ok() && fs::rename(&temporary, file).is_ok() {
            self.changed.store(false, Ordering::Relaxed);
        }
    }
}

/// One cache line. Older files have 5 columns; the twin columns came later.
fn parse(line: &str) -> Option<(PathBuf, Prints)> {
    let f: Vec<&str> = line.splitn(7, '\t').collect();
    let (s, m, h, u, twin, p) = match f.as_slice() {
        [s, m, h, u, tm, tp, p] => (*s, *m, *h, *u, tm.parse().ok().map(|t| (t, PathBuf::from(tp))), *p),
        [s, m, h, u, p] => (*s, *m, *h, *u, None, *p),
        _ => return None,
    };
    let (Ok(size), Ok(modified)) = (s.parse(), m.parse()) else { return None };
    let hash = |v: &str| u64::from_str_radix(v, 16).ok();
    Some((PathBuf::from(p), Prints { size, modified, head: hash(h), full: hash(u), twin, seen: false }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_line_formats() {
        let (p, e) = parse("10\t5\tff\t-\tC:\\a").unwrap();
        assert_eq!((p, e.size, e.modified, e.head, e.full), (PathBuf::from("C:\\a"), 10, 5, Some(255), None));
        let (_, e) = parse("10\t5\t-\t1\t7\tC:\\lead\tC:\\a").unwrap();
        assert_eq!(e.twin, Some((7, PathBuf::from("C:\\lead"))));
        assert!(parse("bad").is_none());
        assert!(parse("x\t5\t-\t-\tC:\\a").is_none());
    }

    #[test]
    fn saved_cache_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("a.bin");
        fs::write(&data, vec![7u8; 40_000]).unwrap();
        let file = dir.path().join("c.tsv");
        let cache = Cache::at(Some(file.clone()));
        let head = cache.print(&data, 40_000, false, &|| false).unwrap();
        let full = cache.print(&data, 40_000, true, &|| false).unwrap();
        cache.save(None);
        let again = Cache::at(Some(file));
        assert_eq!(again.print(&data, 40_000, false, &|| false).unwrap(), head);
        assert_eq!(again.print(&data, 40_000, true, &|| false).unwrap(), full);
    }

    #[test]
    fn saving_forgets_only_what_the_verified_folder_lost() {
        let dir = tempfile::tempdir().unwrap();
        let (file, root) = (dir.path().join("c.tsv"), dir.path().join("root"));
        fs::create_dir(&root).unwrap();
        let kept = root.join("kept");
        fs::write(&kept, [1; 10]).unwrap();
        let (lost, other) = (root.join("lost"), dir.path().join("root2").join("elsewhere"));
        fs::write(&file, format!("10\t5\tff\t-\t{}\n10\t5\tff\t-\t{}\n", lost.display(), other.display())).unwrap();
        let cache = Cache::at(Some(file.clone()));
        cache.print(&kept, 10, false, &|| false).unwrap();
        // A cancelled run checked only part of the folder, so nothing is forgotten.
        cache.save(None);
        assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 3);
        cache.save(Some(&root));
        let again = Cache::at(Some(file.clone())).entries.into_inner().unwrap();
        assert!(again.contains_key(&kept) && again.contains_key(&other) && !again.contains_key(&lost));
        // Nothing new: the file is left alone.
        fs::remove_file(&file).unwrap();
        cache.save(Some(&root));
        assert!(!file.exists());
    }
}
