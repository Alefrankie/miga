//! Disk walker and byte-verified duplicate finder behind Miga.
//!
//! The walk reads whole directories on several threads and reports each one through a
//! [`Sink`], so a caller can draw the map while the walk is still running. Same-size files
//! outside Cargo build folders become duplicate candidates, which [`verify`] confirms with a
//! head hash, a full hash and finally a byte-by-byte comparison.
#![forbid(unsafe_code)]

mod cache;
mod dups;
mod walk;

pub use cache::Cache;
pub use dups::{Groups, same_content, verify};
pub use walk::{Walk, day, walk};

use std::{
    ffi::OsStr,
    fs::Metadata,
    path::{Path, PathBuf},
};

/// Live progress while walking or verifying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress<'a> {
    /// Files seen and their logical size so far.
    Walk { files: u64, total: u64 },
    /// Running size of one first-level entry of the root.
    Part { is_dir: bool, bytes: u64, name: &'a OsStr },
    /// Running size of a recognised Cargo build folder.
    Build { bytes: u64, path: &'a Path },
    /// Duplicate candidates checked so far.
    Verify { done: usize, total: usize },
}

/// Receives what the scanner finds. Every method has an empty default.
///
/// Methods are called from worker threads, so implementations must be `Sync`.
pub trait Sink: Sync {
    /// One directory was read. `files` holds `(size, path)` in directory order and
    /// `days` the [`day`] each one last changed; `build` is true inside a recognised Cargo
    /// build folder. Called even when reading failed.
    fn directory(&self, _dir: &Path, _build: bool, _files: &[(u64, PathBuf)], _days: &[u16]) {}
    /// Periodic progress, about every 250 ms.
    fn progress(&self, _progress: Progress<'_>) {}
    /// Return true to stop early. The walk then drops queued folders and the verify pass
    /// skips the remaining size classes; results are partial and should be discarded.
    fn cancelled(&self) -> bool {
        false
    }
}

/// True for files whose content is only in the cloud (OneDrive and similar). Reading them
/// downloads them, so nothing here does.
#[cfg(windows)]
pub fn only_online(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_OFFLINE, _RECALL_ON_OPEN and _RECALL_ON_DATA_ACCESS.
    m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

#[cfg(not(windows))]
pub fn only_online(_: &Metadata) -> bool {
    false
}

/// True for symbolic links, junctions and other reparse points, which the walk skips.
#[cfg(windows)]
pub fn is_link(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}

/// True for symbolic links, which the walk skips.
#[cfg(not(windows))]
pub fn is_link(m: &Metadata) -> bool {
    m.is_symlink()
}

/// Human size with binary units, as Miga shows it.
///
/// ```
/// assert_eq!(miga_scan::human_size(512), "512 B");
/// assert_eq!(miga_scan::human_size(1536), "1.50 KiB");
/// ```
pub fn human_size(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    for unit in ["KiB", "MiB", "GiB"] {
        value /= 1024.0;
        if value < 1024.0 {
            return format!("{value:.2} {unit}");
        }
    }
    format!("{:.2} TiB", value / 1024.0)
}

pub(crate) fn workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8)
}
