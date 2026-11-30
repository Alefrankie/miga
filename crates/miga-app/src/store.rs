//! Small files in `%LOCALAPPDATA%\Miga`: theme and recent folders.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

fn dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Miga"))
}

fn write(name: &str, text: &str) -> bool {
    let Some(dir) = dir() else { return false };
    fs::create_dir_all(&dir).is_ok() && fs::write(dir.join(name), text).is_ok()
}

fn read(name: &str) -> Option<String> {
    fs::read_to_string(dir()?.join(name)).ok()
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

/// Puts `path` first and keeps up to four other folders.
pub fn remember(path: &str, bytes: u64) -> Vec<Recent> {
    let mut list = vec![Recent { path: path.into(), bytes, when: Local::now() }];
    list.extend(recents().into_iter().filter(|r| !r.path.eq_ignore_ascii_case(path)).take(4));
    if let Ok(text) = serde_json::to_string(&list) {
        write("recientes.json", &text);
    }
    list
}
