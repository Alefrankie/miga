//! The few Windows calls Miga needs that have no safe Rust API, behind safe functions.
//!
//! This is the only crate in the workspace that uses `unsafe`; see the `SAFETY` comments.

mod shell;
mod usage;

pub use shell::{Progress, Taskbar, Thumbnail, caption, thumbnail, use_exe_icon};
pub use usage::{Process, Usage, loaded_modules};

use std::path::Path;

/// Kind of drive a path lives on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    Fixed,
    Other,
}

/// Whether `path` is on a local fixed drive (`X:\...`, not UNC), where the Recycle Bin works.
#[cfg(windows)]
pub fn drive(path: &Path) -> Drive {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    /// `DRIVE_FIXED` from WinBase.h.
    const DRIVE_FIXED: u32 = 3;
    let text = path.to_string_lossy();
    let b = text.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return Drive::Other;
    }
    let root: Vec<u16> = std::ffi::OsStr::new(&text[..3]).encode_wide().chain([0]).collect();
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if kind == DRIVE_FIXED { Drive::Fixed } else { Drive::Other }
}

#[cfg(not(windows))]
pub fn drive(_: &Path) -> Drive {
    Drive::Other
}

/// Reparse tag of `path`, or `None` when it is not a reparse point (or cannot be read).
#[cfg(windows)]
pub fn reparse_tag(path: &Path) -> Option<u32> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FindClose, FindFirstFileW, WIN32_FIND_DATAW},
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: an all-zero WIN32_FIND_DATAW is a valid value (plain integers and arrays).
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    // SAFETY: `wide` is NUL-terminated and `data` is a valid out pointer for the call.
    let handle = unsafe { FindFirstFileW(wide.as_ptr(), &mut data) };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: `handle` came from a successful FindFirstFileW and is closed once.
    unsafe { FindClose(handle) };
    (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0).then_some(data.dwReserved0)
}

#[cfg(not(windows))]
pub fn reparse_tag(_: &Path) -> Option<u32> {
    None
}

/// Cloud files placeholders (OneDrive and other sync providers), which can be recycled.
pub fn is_cloud_tag(tag: u32) -> bool {
    (tag >> 16) == 0x9000 && (tag & 0xFFF) == 0x1A
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_tags() {
        assert!(is_cloud_tag(0x9000_001A));
        assert!(is_cloud_tag(0x9000_101A));
        assert!(!is_cloud_tag(0xA000_0003), "mount point");
        assert!(!is_cloud_tag(0xA000_000C), "symlink");
    }

    #[cfg(windows)]
    #[test]
    fn this_process_has_modules_and_a_thumbnail_exists() {
        let usage = loaded_modules();
        let me = usage.processes.iter().find(|p| p.pid == std::process::id()).expect("own process readable");
        assert!(me.modules.iter().any(|m| m.to_string_lossy().to_lowercase().ends_with("kernel32.dll")));
        let t = std::thread::spawn(|| thumbnail(&std::env::temp_dir(), 64, true)).join().unwrap().expect("folder icon");
        assert!(t.width > 0 && t.bgra.len() == (t.width * t.height * 4) as usize);
    }

    #[cfg(windows)]
    #[test]
    fn plain_folder_and_drive() {
        let dir = std::env::temp_dir();
        assert_eq!(reparse_tag(&dir), None);
        assert_eq!(drive(Path::new("\\\\server\\share\\x")), Drive::Other);
    }
}
