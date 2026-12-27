//! Small files in `%LOCALAPPDATA%\Miga`: theme and recent folders.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

/// `%LOCALAPPDATA%\Miga`, or the folder in `MIGA_DATA` so a test run never touches the
/// user's own files.
pub fn dir() -> Option<PathBuf> {
    match std::env::var_os("MIGA_DATA") {
        Some(d) => Some(PathBuf::from(d)),
        None => dirs::data_local_dir().map(|d| d.join("Miga")),
    }
}

fn write(name: &str, text: &str) -> bool {
    dir().is_some_and(|d| replace(&d, name, text).is_ok())
}

/// Writes `name` through a temporary file, so a crash or a full disk halfway leaves the
/// previous version in place instead of a truncated one.
pub(crate) fn replace(dir: &std::path::Path, name: &str, text: &str) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{name}.tmp"));
    fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, dir.join(name))).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

fn read(name: &str) -> Option<String> {
    fs::read_to_string(dir()?.join(name)).ok()
}

/// Appends to `errores.log` with a timestamp.
pub fn log_error(text: &str) {
    let Some(dir) = dir() else { return };
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("errores.log")) {
        use std::io::Write;
        let _ = writeln!(f, "[{}] {text}", Local::now().to_rfc3339());
    }
}

/// Saved theme: `Some(true)` for dark, `None` when the user never chose.
pub fn theme() -> Option<bool> {
    match read("theme.txt")?.trim() {
        "dark" => Some(true),
        "light" => Some(false),
        _ => None,
    }
}

/// Saves the theme; false when the file could not be written.
pub fn save_theme(dark: bool) -> bool {
    write("theme.txt", if dark { "dark" } else { "light" })
}

/// Files the user confirmed: path → stamp (`installers.json`).
pub fn file_decisions() -> std::collections::HashMap<String, String> {
    read("installers.json").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Saves the confirmed files; false when the file could not be written.
pub fn save_file_decisions(all: &std::collections::HashMap<String, String>) -> bool {
    serde_json::to_string(all).is_ok_and(|t| write("installers.json", &t))
}

/// `"{len}:{creation ticks}:{write ticks}"` in .NET UTC ticks, the legacy stamp format, or
/// `None` when `path` is not a file of `bytes` bytes any more.
pub fn file_stamp(path: &str, bytes: u64) -> Option<String> {
    let m = fs::symlink_metadata(path).ok().filter(|m| m.is_file() && m.len() == bytes)?;
    // 100 ns ticks between 0001-01-01 and 1970-01-01.
    const EPOCH: i128 = 621_355_968_000_000_000;
    let ticks = |t: std::io::Result<std::time::SystemTime>| -> Option<i128> {
        let t = t.ok()?;
        Some(match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => EPOCH + (d.as_nanos() / 100) as i128,
            Err(e) => EPOCH - (e.duration().as_nanos() / 100) as i128,
        })
    };
    Some(format!("{}:{}:{}", m.len(), ticks(m.created())?, ticks(m.modified())?))
}

/// Marks of folders and copies left for another day (`marcas.json`).
pub fn marks() -> crate::state::Carried {
    read("marcas.json").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Saves the marks; false when the file could not be written.
pub fn save_marks(all: &crate::state::Carried) -> bool {
    serde_json::to_string(all).is_ok_and(|t| write("marcas.json", &t))
}

/// Saved inspector position, `"left,top"`.
pub fn inspector() -> Option<(f32, f32)> {
    let t = read("inspector.txt")?;
    let (l, t) = t.trim().split_once(',')?;
    Some((l.parse().ok()?, t.parse().ok()?))
}

pub fn save_inspector(pos: Option<(f32, f32)>) {
    match (pos, dir()) {
        (Some((l, t)), _) => {
            write("inspector.txt", &format!("{},{}", l.round(), t.round()));
        }
        (None, Some(d)) => {
            let _ = fs::remove_file(d.join("inspector.txt"));
        }
        _ => {}
    }
}

/// One recently analysed folder.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recent {
    pub path: String,
    pub bytes: u64,
    pub when: DateTime<Local>,
}

pub fn recents() -> Vec<Recent> {
    read("recientes.json").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// One thing Miga moved to the Recycle Bin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Moved {
    pub path: String,
    /// The same place as Windows writes it, which is how the bin remembers it: without short
    /// names (`RUNNER~1`) or drives that stand for a folder.
    #[serde(default)]
    pub real: String,
    pub bytes: u64,
    pub when: DateTime<Local>,
}

/// What was moved, latest first (`movidos.json`).
pub fn moved() -> Vec<Moved> {
    read("movidos.json").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Saves what was moved; false when the file could not be written.
pub fn save_moved(all: &[Moved]) -> bool {
    serde_json::to_string(all).is_ok_and(|t| write("movidos.json", &t))
}

/// Puts `path` first and keeps up to four other folders.
pub fn remember(path: &str, bytes: u64) -> Vec<Recent> {
    let mut list = vec![Recent { path: path.into(), bytes, when: Local::now() }];
    list.extend(recents().into_iter().filter(|r| !r.path.eq_ignore_ascii_case(path)).take(4));
    if let Ok(text) = serde_json::to_string(&list) {
        write("recientes.json", &text);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_keeps_the_previous_file() {
        let dir = std::env::temp_dir().join(format!("miga-store-{}", std::process::id()));
        replace(&dir, "a.json", "antes").unwrap();
        // A folder where the temporary file goes makes the write fail halfway.
        fs::create_dir_all(dir.join("a.json.tmp")).unwrap();
        assert!(replace(&dir, "a.json", "después").is_err());
        assert_eq!(fs::read_to_string(dir.join("a.json")).unwrap(), "antes");
        fs::remove_dir(dir.join("a.json.tmp")).unwrap();
        replace(&dir, "a.json", "después").unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.json")).unwrap(), "después");
        let _ = fs::remove_dir_all(&dir);
    }
}
