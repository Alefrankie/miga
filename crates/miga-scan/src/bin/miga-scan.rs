//! Command-line front end with the same protocol as the legacy `clonspacesniffer.exe`,
//! used for A/B parity checks against it.

use miga_scan::{Cache, Groups, Progress, Sink, human_size, verify, walk};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{self, BufRead, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Mutex,
};

/// Writes `D`/`F` lines to stdout and progress lines to stderr.
struct Protocol {
    out: Mutex<BufWriter<io::Stdout>>,
}

impl Sink for Protocol {
    fn directory(&self, dir: &Path, build: bool, files: &[(u64, PathBuf)], _: &[u16]) {
        let mut lines = format!("D\t{}\t{}\n", u8::from(build), dir.display());
        for (len, p) in files {
            lines.push_str(&format!("F\t{len}\t{}\n", p.display()));
        }
        let _ = self.out.lock().unwrap().write_all(lines.as_bytes());
    }

    fn progress(&self, p: Progress<'_>) {
        match p {
            Progress::Walk { files, total } => eprintln!("walk\t{files}\t{total}"),
            Progress::Part { is_dir, bytes, name } => eprintln!("part\t{}\t{bytes}\t{}", u8::from(is_dir), name.to_string_lossy()),
            Progress::Build { bytes, path } => eprintln!("build\t{bytes}\t{}", path.display()),
            Progress::Verify { done, total } => eprintln!("verify\t{done}\t{total}"),
        }
    }
}

impl Protocol {
    fn new() -> Self {
        Protocol { out: Mutex::new(BufWriter::with_capacity(1 << 20, io::stdout())) }
    }

    fn line(&self, text: std::fmt::Arguments<'_>) -> io::Result<()> {
        let mut out = self.out.lock().unwrap();
        out.write_fmt(text)?;
        out.write_all(b"\n")
    }

    fn groups(&self, groups: &Groups) -> io::Result<()> {
        for (n, groups) in groups {
            for (id, group) in groups.iter().enumerate() {
                for path in group {
                    self.line(format_args!("C\t{n}-{id}\t{}", path.display()))?;
                }
            }
        }
        Ok(())
    }

    fn flush(&self) -> io::Result<()> {
        self.out.lock().unwrap().flush()
    }
}

/// `--map <dir> [--candidates <file>]`.
fn map(root: PathBuf, candidates: Option<PathBuf>) -> io::Result<()> {
    let p = Protocol::new();
    let w = walk(&root, Some(&p))?;
    if let Some(file) = candidates {
        let mut list = BufWriter::new(File::create(file)?);
        for (n, paths) in w.sizes.iter().filter(|(_, p)| p.len() > 1) {
            for path in paths {
                writeln!(list, "{n}\t{}", path.display())?;
            }
        }
        list.flush()?;
        p.line(format_args!("S\t{}\t{}", w.errors, w.links))?;
    } else {
        let cache = Cache::load();
        let (groups, failed) = verify(w.sizes, &cache, Some(&p));
        p.groups(&groups)?;
        p.line(format_args!("S\t{}\t{}", w.errors + failed, w.links))?;
        p.flush()?;
        cache.save(Some(&root));
    }
    p.flush()
}

/// `--dups <file>`: verifies the candidates written by `--map` and deletes the file.
fn dups(file: PathBuf) -> io::Result<()> {
    let mut sizes: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for line in io::BufReader::new(File::open(&file)?).lines() {
        let line = line?;
        if let Some((n, path)) = line.split_once('\t')
            && let Ok(n) = n.parse()
        {
            sizes.entry(n).or_default().push(PathBuf::from(path));
        }
    }
    let _ = fs::remove_file(&file);
    let p = Protocol::new();
    let cache = Cache::load();
    let (groups, failed) = verify(sizes, &cache, Some(&p));
    p.groups(&groups)?;
    p.line(format_args!("E\t{failed}"))?;
    p.flush()?;
    cache.save(None);
    Ok(())
}

/// Plain text report.
fn report(root: PathBuf) -> io::Result<()> {
    let w = walk(&root, None)?;
    println!("{}\n{} archivos · {} de tamaño lógico ({} bytes)", root.display(), w.files, human_size(w.total), w.total);
    println!("\nArchivos más grandes:");
    for (n, p) in &w.largest {
        println!("  {}  {}", human_size(*n), p.display());
    }
    println!("\nCompilaciones Cargo reconocidas: {}", w.builds.len());
    for (p, n) in &w.builds {
        println!(
            "  {}  {}\n    Cargo.toml y .rustc_info.json indican resultados de compilación. Con el código, las herramientas y las dependencias puedes recompilar. Revisa si guardaste ejecutables únicos aquí.",
            human_size(*n),
            p.display()
        );
    }
    println!("\nDuplicados fuera de esas compilaciones (comparación byte a byte):");
    let cache = Cache::load();
    let (groups, failed) = verify(w.sizes, &cache, None);
    cache.save(Some(&root));
    for (n, groups) in &groups {
        for group in groups {
            println!(
                "  {} por archivo. Contenido idéntico. Conserva una copia y revisa si alguna aplicación necesita una ruta concreta.",
                human_size(*n)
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
        if p == "." { env::current_dir().unwrap_or_else(|_| PathBuf::from(".")) } else { PathBuf::from(p) }
    };
    let result = match args.iter().map(|a| a.to_str().unwrap_or("")).collect::<Vec<_>>().as_slice() {
        ["--map", _] => map(here(&args[1]), None),
        ["--map", _, "--candidates", _] => map(here(&args[1]), Some(PathBuf::from(&args[3]))),
        ["--dups", _] => dups(PathBuf::from(&args[1])),
        [_] => report(PathBuf::from(&args[0])),
        _ => {
            eprintln!("Uso: miga-scan <carpeta>");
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
