//! What Windows knows: drives, user folders, installed applications.

use std::{collections::HashMap, env, path::PathBuf};

/// A drive shown on the welcome screen.
pub struct Drive {
    pub label: String,
    pub root: PathBuf,
    pub total: u64,
    pub free: u64,
    pub fixed: bool,
}

pub fn drives() -> Vec<Drive> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let mut out: Vec<Drive> = disks
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| {
            let root = d.mount_point().to_path_buf();
            let letter = root.to_string_lossy().trim_end_matches('\\').to_string();
            let fixed = !d.is_removable();
            let name = d.name().to_string_lossy().to_string();
            let label = match (name.is_empty(), fixed) {
                (false, _) => format!("{name} ({letter})"),
                (true, true) => format!("Disco local ({letter})"),
                (true, false) => format!("Unidad {letter}"),
            };
            Drive { label, root, total: d.total_space(), free: d.available_space(), fixed }
        })
        .collect();
    out.sort_by(|a, b| a.root.cmp(&b.root));
    out
}

/// A user folder card: name, folder, icon glyph and subtitle.
pub struct Place {
    pub name: &'static str,
    pub path: PathBuf,
    pub glyph: char,
    pub subtitle: String,
}

pub fn places() -> Vec<Place> {
    let home = dirs::home_dir().unwrap_or_default();
    let relative = |p: &PathBuf| p.strip_prefix(&home).map_or_else(|_| p.display().to_string(), |r| r.display().to_string());
    [
        ("Descargas", dirs::download_dir(), '\u{E896}', Some("Donde suelen acumularse instaladores")),
        ("Escritorio", dirs::desktop_dir(), '\u{E7F4}', None),
        ("Documentos", dirs::document_dir(), '\u{E8A5}', None),
        ("Imágenes", dirs::picture_dir(), '\u{E91B}', None),
        ("Vídeos", dirs::video_dir(), '\u{E714}', None),
    ]
    .into_iter()
    .filter_map(|(name, path, glyph, subtitle)| {
        let path = path.filter(|p| p.is_dir())?;
        let subtitle = subtitle.map_or_else(|| relative(&path), String::from);
        Some(Place { name, path, glyph, subtitle })
    })
    .collect()
}

/// Folders Windows or installers own (ui_spec.md, "Building the model").
pub fn managed_roots() -> Vec<String> {
    ["windir", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"]
        .iter()
        .filter_map(|v| env::var(v).ok())
        .collect()
}

/// Replaces `%NAME%` with the environment variable's value.
fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Install folder of each registered application, from the Uninstall keys.
#[cfg(windows)]
pub fn installed() -> HashMap<String, String> {
    use winreg::{RegKey, enums::*};
    let profile = env::var("USERPROFILE").unwrap_or_default();
    let keys = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    let mut out = HashMap::new();
    for (hive, path) in keys {
        let Ok(root) = RegKey::predef(hive).open_subkey(path) else { continue };
        for name in root.enum_keys().flatten() {
            let Ok(app) = root.open_subkey(&name) else { continue };
            let (Ok(display), Ok(location)) = (app.get_value::<String, _>("DisplayName"), app.get_value::<String, _>("InstallLocation")) else {
                continue;
            };
            if display.is_empty() {
                continue;
            }
            let reported = expand(location.trim().trim_matches('"'));
            let b = reported.as_bytes();
            if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
                continue;
            }
            let Ok(full) = std::path::absolute(&reported) else { continue };
            let full = full.display().to_string().trim_end_matches('\\').to_string();
            if full.len() > 3 && !full.eq_ignore_ascii_case(&profile) && std::path::Path::new(&full).is_dir() {
                out.insert(full, display);
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn installed() -> HashMap<String, String> {
    HashMap::new()
}

/// `friendlyType`: the file type Windows shows, like `"Documento de texto (.txt)"`.
pub fn friendly_type(name: &str, dir: bool) -> String {
    if dir {
        return "Carpeta".into();
    }
    let ext = miga_model::rules::extension(name);
    if ext.is_empty() {
        return "Archivo".into();
    }
    #[cfg(windows)]
    {
        use winreg::{RegKey, enums::HKEY_CLASSES_ROOT};
        let root = RegKey::predef(HKEY_CLASSES_ROOT);
        let label = root
            .open_subkey(ext)
            .and_then(|k| k.get_value::<String, _>(""))
            .and_then(|prog| root.open_subkey(prog))
            .and_then(|k| k.get_value::<String, _>(""))
            .ok()
            .filter(|l| !l.is_empty());
        if let Some(label) = label {
            return format!("{label} ({ext})");
        }
    }
    format!("Archivo {}", ext.trim_start_matches('.').to_uppercase())
}

#[cfg(test)]
mod tests {
    #[test]
    fn expands_known_variables_only() {
        // set_var is unsafe in edition 2024 and the crate forbids unsafe, so use PATH.
        let path = std::env::var("PATH").unwrap();
        assert_eq!(super::expand("%PATH%\\x"), format!("{path}\\x"));
        assert_eq!(super::expand("%NOPE_MIGA%\\x"), "%NOPE_MIGA%\\x");
        assert_eq!(super::expand("50%"), "50%");
    }
}
