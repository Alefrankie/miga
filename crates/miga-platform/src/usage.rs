//! Executables and DLLs each running process has loaded (`readWindowsUsage`).

use std::path::PathBuf;

/// One process and the files it has loaded.
pub struct Process {
    pub name: String,
    pub pid: u32,
    pub modules: Vec<PathBuf>,
}

/// Every process Windows let us inspect, and how many it refused.
pub struct Usage {
    pub processes: Vec<Process>,
    pub readable: usize,
    pub unavailable: usize,
}

#[cfg(windows)]
pub fn loaded_modules() -> Usage {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
        },
    };
    fn text(w: &[u16]) -> String {
        let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
        String::from_utf16_lossy(&w[..end])
    }
    let mut usage = Usage { processes: vec![], readable: 0, unavailable: 0 };
    // SAFETY: plain snapshot call; the handle is closed below.
    let Ok(procs) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return usage };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W for the snapshot walk.
    let mut more = unsafe { Process32FirstW(procs, &mut entry) }.is_ok();
    while more {
        let (pid, name) = (entry.th32ProcessID, text(&entry.szExeFile));
        let mut modules = vec![];
        if pid != 0 {
            // SAFETY: per-process module snapshot; closed after the walk.
            if let Ok(snap) = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) } {
                let mut m = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
                // SAFETY: `m` is a valid, sized MODULEENTRY32W for the snapshot walk.
                let mut next = unsafe { Module32FirstW(snap, &mut m) }.is_ok();
                while next {
                    modules.push(PathBuf::from(text(&m.szExePath)));
                    // SAFETY: as above.
                    next = unsafe { Module32NextW(snap, &mut m) }.is_ok();
                }
                // SAFETY: `snap` came from a successful snapshot call and is closed once.
                let _ = unsafe { CloseHandle(snap) };
            }
        }
        if modules.is_empty() {
            usage.unavailable += 1;
        } else {
            usage.readable += 1;
            usage.processes.push(Process { name: name.trim_end_matches(".exe").to_string(), pid, modules });
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(procs, &mut entry) }.is_ok();
    }
    // SAFETY: `procs` came from a successful snapshot call and is closed once.
    let _ = unsafe { CloseHandle(procs) };
    usage
}

#[cfg(not(windows))]
pub fn loaded_modules() -> Usage {
    Usage { processes: vec![], readable: 0, unavailable: 0 }
}
