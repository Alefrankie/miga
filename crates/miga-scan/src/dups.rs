//! Duplicate verification: head hash, full hash, then byte-by-byte comparison.

use crate::{Progress, Sink, cache::{Cache, HEAD}, workers};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

/// Verified duplicate groups per file size, largest size first.
pub type Groups = Vec<(u64, Vec<Vec<PathBuf>>)>;

/// True when both files exist with the same size and byte-identical content.
pub fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (la, lb) = (std::fs::metadata(a)?.len(), std::fs::metadata(b)?.len());
    if la != lb {
        return Ok(false);
    }
    identical(a, b, la)
}

/// True when both files hold exactly `len` identical bytes and nothing more.
fn identical(a: &Path, b: &Path, len: u64) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut x, mut y) = ([0; 32768], [0; 32768]);
    let mut left = len;
    while left > 0 {
        let count = left.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..count])?;
        b.read_exact(&mut y[..count])?;
        if x[..count] != y[..count] {
            return Ok(false);
        }
        left -= count as u64;
    }
    Ok(a.read(&mut x[..1])? == 0 && b.read(&mut y[..1])? == 0)
}

/// Split same-size files into groups of identical content. Cheap passes first: a hash of
/// the first 16 KiB, then a full hash only for files that still collide, then a byte-by-byte
/// check against the group's first file so a hash collision can never merge two files.
fn duplicate_groups(n: u64, paths: Vec<PathBuf>, cache: &Cache, errors: &AtomicU64) -> Vec<Vec<PathBuf>> {
    let split = |paths: Vec<PathBuf>, full: bool| -> Vec<Vec<PathBuf>> {
        let mut by_key: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for path in paths {
            match cache.print(&path, n, full) {
                Ok(Some(k)) => by_key.entry(k).or_default().push(path),
                Ok(None) => (),
                Err(_) => {
                    errors.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        by_key.into_values().filter(|g| g.len() > 1).collect()
    };
    let mut candidates = split(paths, false);
    if n > HEAD {
        candidates = candidates.into_iter().flat_map(|g| split(g, true)).collect();
    }
    let mut out = vec![];
    for mut group in candidates {
        // Sorted so the same file leads the group every run and remembered twins still apply.
        group.sort_unstable();
        let mut confirmed: Vec<Vec<PathBuf>> = vec![];
        for path in group {
            let mut matched = None;
            for (i, g) in confirmed.iter().enumerate() {
                if cache.known_twin(&path, &g[0]) {
                    matched = Some(i);
                    break;
                }
                match identical(&path, &g[0], n) {
                    Ok(true) => {
                        cache.remember_twin(&path, &g[0]);
                        matched = Some(i);
                        break;
                    }
                    Ok(false) => (),
                    Err(_) => {
                        errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            match matched {
                Some(i) => confirmed[i].push(path),
                None => confirmed.push(vec![path]),
            }
        }
        out.extend(confirmed.into_iter().filter(|g| g.len() > 1));
    }
    out
}

/// Verifies every size class in parallel.
///
/// Returns the groups, largest size first, and the number of files that could not be read.
/// The cache is not saved here: [`Cache::save`] checks every remembered path and can take
/// a minute on a large cache, so callers save it after using the result.
pub fn verify(sizes: BTreeMap<u64, Vec<PathBuf>>, cache: &Cache, sink: Option<&dyn Sink>) -> (Groups, u64) {
    let buckets: Vec<(u64, Vec<PathBuf>)> = sizes.into_iter().rev().filter(|(_, p)| p.len() > 1).collect();
    let total: usize = buckets.iter().map(|(_, p)| p.len()).sum();
    let report = |done| {
        if let Some(s) = sink {
            s.progress(Progress::Verify { done, total });
        }
    };
    report(0);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let failed = AtomicU64::new(0);
    let results: Mutex<Vec<(usize, Vec<Vec<PathBuf>>)>> = Mutex::new(vec![]);
    let waiting = std::thread::current();
    let running = AtomicUsize::new(workers());
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers())
            .map(|_| {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((n, paths)) = buckets.get(i) else { break };
                        if sink.is_some_and(|s| s.cancelled()) {
                            break;
                        }
                        let groups = duplicate_groups(*n, paths.clone(), cache, &failed);
                        results.lock().unwrap().push((i, groups));
                        done.fetch_add(paths.len(), Ordering::Relaxed);
                    }
                    if running.fetch_sub(1, Ordering::Relaxed) == 1 {
                        waiting.unpark();
                    }
                })
            })
            .collect();
        if sink.is_some() {
            while handles.iter().any(|h| !h.is_finished()) {
                // The last worker wakes this thread, so a quick check does not wait a full turn.
                let turn = if running.load(Ordering::Relaxed) == 0 { 1 } else { 250 };
                std::thread::park_timeout(Duration::from_millis(turn));
                report(done.load(Ordering::Relaxed));
            }
        }
    });
    report(total);
    let mut results = results.into_inner().unwrap();
    results.sort_unstable_by_key(|(i, _)| *i);
    let groups = results.into_iter().map(|(i, g)| (buckets[i].0, g)).filter(|(_, g)| !g.is_empty()).collect();
    (groups, failed.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::fs;

    fn sizes(files: &[(PathBuf, u64)]) -> BTreeMap<u64, Vec<PathBuf>> {
        let mut map: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
        for (p, n) in files {
            map.entry(*n).or_default().push(p.clone());
        }
        map
    }

    #[test]
    fn same_head_different_tail_is_not_a_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = vec![1u8; 50_000];
        let b = a.clone();
        let c = a.clone();
        a[49_999] = 2;
        let files: Vec<_> = [("a", a), ("b", b), ("c", c)]
            .into_iter()
            .map(|(n, d)| {
                let p = dir.path().join(n);
                fs::write(&p, &d).unwrap();
                (p, d.len() as u64)
            })
            .collect();
        let (groups, failed) = verify(sizes(&files), &Cache::at(None), None);
        assert_eq!(failed, 0);
        assert_eq!(groups, vec![(50_000, vec![vec![dir.path().join("b"), dir.path().join("c")]])]);
    }

    #[cfg(windows)]
    #[test]
    fn files_only_in_the_cloud_are_not_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        // Windows only lets the sync provider set the newer marks; FILE_ATTRIBUTE_OFFLINE is
        // the one anybody can set.
        let files: Vec<_> = [("a", 0x1000), ("b", 0x1000), ("c", 0), ("d", 0)]
            .map(|(n, attributes)| {
                let p = dir.path().join(n);
                let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).attributes(attributes).open(&p).unwrap();
                io::Write::write_all(&mut f, &[7; 100]).unwrap();
                (p, 100)
            })
            .into();
        let (groups, failed) = verify(sizes(&files), &Cache::at(None), None);
        assert_eq!((groups, failed), (vec![(100, vec![vec![dir.path().join("c"), dir.path().join("d")]])], 0));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]
        /// Every reported group holds byte-identical files, and every identical pair is reported.
        #[test]
        fn groups_match_contents(contents in prop::collection::vec(prop::sample::select(vec![0u8, 1, 2]), 2..12), len in 1usize..20_000) {
            let dir = tempfile::tempdir().unwrap();
            let files: Vec<_> = contents.iter().enumerate().map(|(i, byte)| {
                let p = dir.path().join(format!("{i:02}"));
                fs::write(&p, vec![*byte; len]).unwrap();
                (p, len as u64)
            }).collect();
            let (groups, _) = verify(sizes(&files), &Cache::at(None), None);
            let mut expected: BTreeMap<u8, Vec<PathBuf>> = BTreeMap::new();
            for (i, byte) in contents.iter().enumerate() {
                expected.entry(*byte).or_default().push(files[i].0.clone());
            }
            let mut want: Vec<Vec<PathBuf>> = expected.into_values().filter(|g| g.len() > 1).collect();
            let mut got: Vec<Vec<PathBuf>> = groups.into_iter().flat_map(|(_, g)| g).collect();
            want.sort();
            got.sort();
            prop_assert_eq!(got, want);
        }
    }
}
