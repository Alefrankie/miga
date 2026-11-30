use std::{
    collections::{BTreeMap, HashMap},
    env,
    fs::{self, File, Metadata},
    io::{self, BufRead, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    sync::{Condvar, Mutex},
    time::{Duration, UNIX_EPOCH},
};

#[cfg(windows)]
fn link(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn link(m: &Metadata) -> bool {
    m.is_symlink()
}

fn size(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB"] {
        value /= 1024.0;
        if value < 1024.0 || unit == "TiB" {
            return format!("{value:.2} {unit}");
        }
    }
    unreachable!()
}

fn workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8)
}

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

/// Hash of the first `limit` bytes (or the whole file when `limit` is None).
fn fingerprint(path: &Path, limit: Option<u64>) -> io::Result<u64> {
    use std::hash::Hasher;
    let mut file = File::open(path)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut left = limit.unwrap_or(u64::MAX);
    while left > 0 {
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

const HEAD: u64 = 16 * 1024;

/// Fingerprints from earlier runs, keyed by path and valid while size and modification
/// time are unchanged. Lets a second analysis of the same folder skip reading files.
#[derive(Clone)]
struct Prints {
    size: u64,
    modified: u128,
    head: Option<u64>,
    full: Option<u64>,
    /// Group leader this file was found identical to byte by byte, with the leader's
    /// modification time then. Any change to either file drops the match.
    twin: Option<(u128, PathBuf)>,
}

struct Cache {
    file: Option<PathBuf>,
    entries: Mutex<HashMap<PathBuf, Prints>>,
}

impl Cache {
    fn load() -> Cache {
        let file = env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Miga").join("huellas.tsv"));
        let mut entries = HashMap::new();
        if let Some(f) = file.as_ref().and_then(|f| File::open(f).ok()) {
            for line in io::BufReader::new(f).lines().map_while(Result::ok) {
                let f: Vec<&str> = line.splitn(7, '\t').collect();
                // Older files have 5 columns; the twin columns came later.
                let (s, m, h, u, twin, p) = match f.as_slice() {
                    [s, m, h, u, tm, tp, p] => (*s, *m, *h, *u, tm.parse().ok().map(|t| (t, PathBuf::from(tp))), *p),
                    [s, m, h, u, p] => (*s, *m, *h, *u, None, *p),
                    _ => continue,
                };
                let (Ok(size), Ok(modified)) = (s.parse(), m.parse()) else { continue };
                let hash = |v: &str| u64::from_str_radix(v, 16).ok();
                entries.insert(PathBuf::from(p), Prints { size, modified, head: hash(h), full: hash(u), twin });
            }
        }
        Cache { file, entries: Mutex::new(entries) }
    }

    fn print(&self, path: &Path, n: u64, full: bool) -> io::Result<u64> {
        let modified = fs::metadata(path)?
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let known = self.entries.lock().unwrap().get(path).cloned();
        let mut entry = match known {
            Some(e) if e.size == n && e.modified == modified => e,
            _ => Prints { size: n, modified, head: None, full: None, twin: None },
        };
        // A file no longer than HEAD is hashed whole by the head pass.
        let full = full && n > HEAD;
        if let Some(v) = if full { entry.full } else { entry.head } {
            return Ok(v);
        }
        let value = fingerprint(path, if full { None } else { Some(HEAD) })?;
        if full {
            entry.full = Some(value);
        } else {
            entry.head = Some(value);
        }
        self.entries.lock().unwrap().insert(path.to_path_buf(), entry);
        Ok(value)
    }

    /// True when an earlier run already compared `path` with `leader` byte by byte and
    /// neither file changed since. Both were fingerprinted in this run, so their entries
    /// are current: a changed file has had its entry, and its twin, reset.
    fn known_twin(&self, path: &Path, leader: &Path) -> bool {
        let entries = self.entries.lock().unwrap();
        let (Some(e), Some(l)) = (entries.get(path), entries.get(leader)) else { return false };
        matches!(&e.twin, Some((m, p)) if p == leader && *m == l.modified)
    }

    fn remember_twin(&self, path: &Path, leader: &Path) {
        let mut entries = self.entries.lock().unwrap();
        let Some(modified) = entries.get(leader).map(|l| l.modified) else { return };
        if let Some(e) = entries.get_mut(path) {
            e.twin = Some((modified, leader.to_path_buf()));
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let _ = fs::create_dir_all(file.parent().unwrap());
        let temporary = file.with_extension("tmp");
        let written = (|| -> io::Result<()> {
            let mut out = BufWriter::new(File::create(&temporary)?);
            let hex = |v: Option<u64>| v.map_or("-".to_string(), |v| format!("{v:x}"));
            for (path, e) in self.entries.lock().unwrap().iter() {
                if path.exists() {
                    let (tm, tp) = e.twin.as_ref().map_or(("-".to_string(), String::new()), |(m, p)| (m.to_string(), p.display().to_string()));
                    writeln!(out, "{}\t{}\t{}\t{}\t{tm}\t{tp}\t{}", e.size, e.modified, hex(e.head), hex(e.full), path.display())?;
                }
            }
            out.flush()
        })();
        if written.is_ok() {
            let _ = fs::rename(&temporary, file);
        }
    }
}

/// Split same-size files into groups of identical content. Cheap passes first: a hash of
/// the first 16 KiB, then a full hash only for files that still collide, then a byte-by-byte
/// check against the group's first file so a hash collision can never merge two files.
fn duplicate_groups(n: u64, paths: Vec<PathBuf>, cache: &Cache, errors: &AtomicU64) -> Vec<Vec<PathBuf>> {
    let split = |paths: Vec<PathBuf>, full: bool| -> Vec<Vec<PathBuf>> {
        let mut by_key: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for path in paths {
            match cache.print(&path, n, full) {
                Ok(k) => by_key.entry(k).or_default().push(path),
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

/// Verify every size class in parallel. Returns the groups largest size first.
fn verify(sizes: BTreeMap<u64, Vec<PathBuf>>, ui: bool) -> (Vec<(u64, Vec<Vec<PathBuf>>)>, u64) {
    let cache = Cache::load();
    let buckets: Vec<(u64, Vec<PathBuf>)> = sizes.into_iter().rev().filter(|(_, p)| p.len() > 1).collect();
    let candidates: usize = buckets.iter().map(|(_, p)| p.len()).sum();
    if ui {
        eprintln!("verify\t0\t{candidates}");
    }
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let failed = AtomicU64::new(0);
    let results: Mutex<Vec<(usize, Vec<Vec<PathBuf>>)>> = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        let mut handles = vec![];
        for _ in 0..workers() {
            handles.push(scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((n, paths)) = buckets.get(i) else { break };
                let groups = duplicate_groups(*n, paths.clone(), &cache, &failed);
                results.lock().unwrap().push((i, groups));
                done.fetch_add(paths.len(), Ordering::Relaxed);
            }));
        }
        if ui {
            while handles.iter().any(|h| !h.is_finished()) {
                std::thread::sleep(Duration::from_millis(250));
                eprintln!("verify\t{}\t{candidates}", done.load(Ordering::Relaxed));
            }
        }
    });
    cache.save();
    if ui {
        eprintln!("verify\t{candidates}\t{candidates}");
    }
    let mut results = results.into_inner().unwrap();
    results.sort_unstable_by_key(|(i, _)| *i);
    let groups = results.into_iter().map(|(i, g)| (buckets[i].0, g)).filter(|(_, g)| !g.is_empty()).collect();
    (groups, failed.load(Ordering::Relaxed))
}

fn regular_file(path: PathBuf) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !link(&m))
}

struct Walk {
    builds: Vec<(PathBuf, u64)>,
    sizes: BTreeMap<u64, Vec<PathBuf>>,
    largest: Vec<(u64, PathBuf)>,
    total: u64,
    files: u64,
    errors: u64,
    links: u64,
    /// Running size of each first-level entry, so the UI can draw the map while walking.
    parts: HashMap<PathBuf, (bool, u64)>,
    dirty: Vec<PathBuf>,
}

struct Queue {
    pending: Vec<(PathBuf, Option<usize>)>,
    active: usize,
}

/// Walk the tree on several threads. Each thread reads whole directories and merges what
/// it found under one lock, so the shared state is touched once per directory.
fn walk(root: &Path, ui: bool) -> io::Result<Walk> {
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() || link(&meta) {
        return Err(io::Error::other("Elige una carpeta normal, sin enlaces."));
    }
    fs::read_dir(root)?;
    let state = Mutex::new(Walk {
        builds: vec![],
        sizes: BTreeMap::new(),
        largest: vec![],
        total: 0,
        files: 0,
        errors: 0,
        links: 0,
        parts: HashMap::new(),
        dirty: vec![],
    });
    let queue = Mutex::new(Queue { pending: vec![(root.to_path_buf(), None)], active: 0 });
    let wake = Condvar::new();
    let finished = AtomicBool::new(false);
    let stdout = Mutex::new(BufWriter::with_capacity(1 << 20, io::stdout()));
    if ui {
        eprintln!("walk\t0\t0");
    }
    std::thread::scope(|scope| {
        for _ in 0..workers() {
            scope.spawn(|| loop {
                let (dir, mut build) = {
                    let mut q = queue.lock().unwrap();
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
                if build.is_none()
                    && dir.file_name().is_some_and(|n| n == "target")
                    && dir.parent().is_some_and(|p| regular_file(p.join("Cargo.toml")))
                    && regular_file(dir.join(".rustc_info.json"))
                {
                    let mut s = state.lock().unwrap();
                    build = Some(s.builds.len());
                    s.builds.push((dir.clone(), 0));
                }
                let mut lines = String::new();
                if ui {
                    lines.push_str(&format!("D\t{}\t{}\n", u8::from(build.is_some()), dir.display()));
                }
                let (mut subdirs, mut found, mut errors, mut links) = (vec![], vec![], 0u64, 0u64);
                match fs::read_dir(&dir) {
                    Err(_) => errors += 1,
                    Ok(entries) => {
                        for entry in entries {
                            let Ok((p, m)) = entry.and_then(|e| Ok((e.path(), e.metadata()?))) else {
                                errors += 1;
                                continue;
                            };
                            if link(&m) {
                                links += 1;
                            } else if m.is_dir() {
                                subdirs.push((p, build));
                            } else if m.is_file() {
                                if ui {
                                    lines.push_str(&format!("F\t{}\t{}\n", m.len(), p.display()));
                                }
                                found.push((m.len(), p));
                            }
                        }
                    }
                }
                if !lines.is_empty() {
                    let _ = stdout.lock().unwrap().write_all(lines.as_bytes());
                }
                {
                    let mut s = state.lock().unwrap();
                    s.errors += errors;
                    s.links += links;
                    for (len, p) in found {
                        s.files += 1;
                        s.total += len;
                        if ui && len > 0 {
                            if let Some(first) = p.strip_prefix(root).ok().and_then(|r| r.components().next()) {
                                let top = root.join(first);
                                let is_dir = top != p;
                                s.parts.entry(top.clone()).or_insert((is_dir, 0)).1 += len;
                                s.dirty.push(top);
                            }
                        }
                        if s.largest.len() < 5 || len > s.largest[s.largest.len() - 1].0 {
                            s.largest.push((len, p.clone()));
                            s.largest.sort_unstable_by(|a, b| b.cmp(a));
                            s.largest.truncate(5);
                        }
                        if let Some(i) = build {
                            s.builds[i].1 += len;
                        } else if len > 0 {
                            s.sizes.entry(len).or_default().push(p);
                        }
                    }
                }
                let mut q = queue.lock().unwrap();
                q.pending.extend(subdirs);
                q.active -= 1;
                wake.notify_all();
            });
        }
        if ui {
            scope.spawn(|| {
                while !finished.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    report(&state);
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
    let _ = stdout.lock().unwrap().flush();
    if ui {
        report(&state);
    }
    Ok(state.into_inner().unwrap())
}

fn report(state: &Mutex<Walk>) {
    let mut s = state.lock().unwrap();
    eprintln!("walk\t{}\t{}", s.files, s.total);
    let mut dirty = std::mem::take(&mut s.dirty);
    dirty.sort_unstable();
    dirty.dedup();
    for top in dirty {
        if let (Some((is_dir, bytes)), Some(name)) = (s.parts.get(&top), top.file_name()) {
            eprintln!("part\t{}\t{bytes}\t{}", u8::from(*is_dir), name.to_string_lossy());
        }
    }
    // Regenerable build folders found so far, for the live findings column.
    for (path, bytes) in &s.builds {
        eprintln!("build\t{bytes}\t{}", path.display());
    }
}

/// `--map <dir> [--candidates <file>]`: walk only. Same-size files outside Cargo builds go
/// to the candidates file so `--dups` can verify them after the map is already on screen.
fn map(root: PathBuf, candidates: Option<PathBuf>) -> io::Result<()> {
    let w = walk(&root, true)?;
    let mut out = io::stdout().lock();
    if let Some(file) = candidates {
        let mut list = BufWriter::new(File::create(file)?);
        for (n, paths) in w.sizes.iter().filter(|(_, p)| p.len() > 1) {
            for p in paths {
                writeln!(list, "{n}\t{}", p.display())?;
            }
        }
        list.flush()?;
    } else {
        let (groups, failed) = verify(w.sizes, true);
        print_groups(&mut out, &groups)?;
        writeln!(out, "S\t{}\t{}", w.errors + failed, w.links)?;
        return Ok(());
    }
    writeln!(out, "S\t{}\t{}", w.errors, w.links)
}

fn print_groups(out: &mut impl Write, groups: &[(u64, Vec<Vec<PathBuf>>)]) -> io::Result<()> {
    for (n, groups) in groups {
        for (id, group) in groups.iter().enumerate() {
            for path in group {
                writeln!(out, "C\t{n}-{id}\t{}", path.display())?;
            }
        }
    }
    Ok(())
}

/// `--dups <file>`: verify the candidates written by `--map`, print `C` lines and `E` errors.
fn dups(file: PathBuf) -> io::Result<()> {
    let mut sizes: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for line in io::BufReader::new(File::open(&file)?).lines() {
        let line = line?;
        if let Some((n, p)) = line.split_once('\t') {
            if let Ok(n) = n.parse() {
                sizes.entry(n).or_default().push(PathBuf::from(p));
            }
        }
    }
    let _ = fs::remove_file(&file);
    let (groups, failed) = verify(sizes, true);
    let mut out = io::stdout().lock();
    print_groups(&mut out, &groups)?;
    writeln!(out, "E\t{failed}")
}

/// Plain text report for the command line.
fn report_text(root: PathBuf) -> io::Result<()> {
    let w = walk(&root, false)?;
    let (files, total) = (w.files, w.total);
    println!("{}\n{files} archivos · {} de tamaño lógico ({total} bytes)", root.display(), size(total));
    println!("\nArchivos más grandes:");
    for (n, p) in &w.largest {
        println!("  {}  {}", size(*n), p.display());
    }
    println!("\nCompilaciones Cargo reconocidas: {}", w.builds.len());
    for (p, n) in &w.builds {
        println!(
            "  {}  {}\n    Cargo.toml y .rustc_info.json indican resultados de compilación. Con el código, las herramientas y las dependencias puedes recompilar. Revisa si guardaste ejecutables únicos aquí.",
            size(*n),
            p.display()
        );
    }
    println!("\nDuplicados fuera de esas compilaciones (comparación byte a byte):");
    let (groups, failed) = verify(w.sizes, false);
    for (n, groups) in &groups {
        for group in groups {
            println!(
                "  {} por archivo. Contenido idéntico. Conserva una copia y revisa si alguna aplicación necesita una ruta concreta.",
                size(*n)
            );
            for path in group {
                println!("    {}", path.display());
            }
        }
    }
    if groups.is_empty() {
        println!("  Ningún grupo verificado.");
    }
    println!(
        "\n{} enlaces o puntos de reanálisis omitidos · {} errores de lectura. El tamaño lógico puede diferir del espacio recuperable.",
        w.links,
        w.errors + failed
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let here = |p: &std::ffi::OsStr| {
        if p == "." {
            env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        } else {
            PathBuf::from(p)
        }
    };
    let result = match args.iter().map(|a| a.to_str().unwrap_or("")).collect::<Vec<_>>().as_slice() {
        ["--map", _] => map(here(&args[1]), None),
        ["--map", _, "--candidates", _] => map(here(&args[1]), Some(PathBuf::from(&args[3]))),
        ["--dups", _] => dups(PathBuf::from(&args[1])),
        [_] => report_text(PathBuf::from(&args[0])),
        _ => {
            eprintln!("Uso: clonspacesniffer.exe <carpeta>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("No se pudo analizar la carpeta: {e}");
            ExitCode::FAILURE
        }
    }
}
