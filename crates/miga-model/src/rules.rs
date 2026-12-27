//! Name rules: path parts, copy suffixes, installers and app cache folders.
//!
//! These follow the .NET behaviour the C# `mapbuilder.cs` relied on, so the A/B parity
//! check can compare both trees node for node.

use regex::Regex;
use std::sync::LazyLock;

/// ` - Copy`, ` Copy (2)`, `- Copy - Copy`… at the end of a file stem, and ` - copia (2)`
/// from Windows in Spanish. "copia" needs the dash: it is also an ordinary last word.
static COPY_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:(?:(?:\s+-\s+|\s+)Copy|\s+-\s+copia)(?:\s*\(\d+\))?)+$").unwrap());

/// Chromium and Electron cache folders that apps rebuild on their own.
const CACHE_NAMES: [&str; 18] = [
    "Cache", "Cache_Data", "CachedData", "CachedExtensionVSIXs", "CachedProfilesData", "Code Cache", "GPUCache",
    "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "GrShaderCache", "GraphiteDawnCache", "ShaderCache",
    "CacheStorage", "ScriptCache", "Crashpad", "logs", "Service Worker",
];

const PACKAGES: [&str; 5] = [".msi", ".msix", ".msixbundle", ".appx", ".appxbundle"];

/// Case-insensitive key, like .NET `StringComparer.OrdinalIgnoreCase`.
///
/// ```
/// assert_eq!(miga_model::rules::fold("C:\\Dev"), miga_model::rules::fold("c:\\DEV"));
/// ```
pub fn fold(s: &str) -> String {
    s.to_uppercase()
}

/// Paths equal ignoring case, like the Windows file system.
pub fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || fold(a) == fold(b)
}

/// True when `path` is strictly inside the folder `dir` (case-insensitive).
pub fn within(path: &str, dir: &str) -> bool {
    let dir = dir.trim_end_matches('\\');
    path.len() > dir.len() + 1 && path.as_bytes()[dir.len()] == b'\\' && same(&path[..dir.len()], dir)
}

/// Parent folder of a full, normalised Windows path; `None` for a drive root.
///
/// ```
/// use miga_model::rules::parent;
/// assert_eq!(parent("C:\\dev\\miga"), Some("C:\\dev"));
/// assert_eq!(parent("C:\\dev"), Some("C:\\"));
/// assert_eq!(parent("C:\\"), None);
/// ```
pub fn parent(path: &str) -> Option<&str> {
    if path.len() <= 3 {
        return None;
    }
    let cut = path.rfind('\\')?;
    if cut == 2 && path.as_bytes()[1] == b':' {
        return Some(&path[..3]);
    }
    Some(&path[..cut])
}

/// Last path component.
pub fn name(path: &str) -> &str {
    path.rfind('\\').map_or(path, |cut| &path[cut + 1..])
}

/// Extension with its dot, empty when there is none or the name ends with a dot.
///
/// ```
/// use miga_model::rules::extension;
/// assert_eq!(extension("a.TXT"), ".TXT");
/// assert_eq!(extension("a."), "");
/// assert_eq!(extension("a"), "");
/// ```
pub fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i + 1 < name.len() => &name[i..],
        _ => "",
    }
}

fn ext_is(name: &str, wanted: &[&str]) -> bool {
    let e = extension(name);
    wanted.iter().any(|w| e.eq_ignore_ascii_case(w))
}

pub(crate) fn is_library(name: &str) -> bool {
    ext_is(name, &[".dll", ".ocx"])
}

pub(crate) fn is_driver(name: &str) -> bool {
    ext_is(name, &[".sys", ".drv"])
}

pub(crate) fn is_package(name: &str) -> bool {
    ext_is(name, &PACKAGES)
}

/// `setup`, `installer` or `instalador` followed by `.`, `_`, space, `-` or a digit.
///
/// ```
/// use miga_model::rules::installer_name;
/// assert!(installer_name("VSCodeSetup-x64.exe"));
/// assert!(installer_name("instalador2.exe"));
/// assert!(!installer_name("setup"));
/// assert!(!installer_name("setupper.exe"));
/// ```
pub fn installer_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["setup", "installer", "instalador"].iter().any(|word| {
        lower.match_indices(word).any(|(i, _)| {
            lower[i + word.len()..].chars().next().is_some_and(|c| matches!(c, '.' | '_' | ' ' | '-') || c.is_ascii_digit())
        })
    })
}

pub(crate) fn is_cache_name(name: &str) -> bool {
    CACHE_NAMES.iter().any(|c| same(c, name))
}

/// Whether `name` can be a copy's at all, checked before building its path and matching.
pub(crate) fn maybe_copy(name: &str) -> bool {
    name.contains(' ') && name.as_bytes().windows(3).any(|w| w.eq_ignore_ascii_case(b"cop"))
}

/// The path the original would have when `path` is named like a Windows copy
/// (`a - Copy.txt` gives `a.txt`), or `None`.
///
/// ```
/// use miga_model::rules::original_copy_path;
/// assert_eq!(original_copy_path("C:\\x\\a - Copy (2).txt").as_deref(), Some("C:\\x\\a.txt"));
/// assert_eq!(original_copy_path("C:\\x\\a - copia (2).txt").as_deref(), Some("C:\\x\\a.txt"));
/// assert_eq!(original_copy_path("C:\\x\\mi copia.txt"), None);
/// assert_eq!(original_copy_path("C:\\x\\a.txt"), None);
/// ```
pub fn original_copy_path(path: &str) -> Option<String> {
    let file = name(path);
    // .NET GetFileNameWithoutExtension cuts at the last dot even when the name ends with
    // one, while GetExtension then returns nothing: "a - Copy." maps to "a".
    let stem = file.rfind('.').map_or(file, |i| &file[..i]);
    let trimmed = COPY_SUFFIX.replace(stem, "");
    if trimmed.is_empty() || trimmed == stem {
        return None;
    }
    let cut = path.rfind('\\')?;
    let dir = if cut == 2 && path.as_bytes()[1] == b':' { &path[..3] } else { &path[..cut] };
    let separator = if dir.ends_with('\\') { "" } else { "\\" };
    Some(format!("{dir}{separator}{trimmed}{}", extension(file)))
}
