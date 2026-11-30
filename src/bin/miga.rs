#![windows_subsystem = "windows"]
use std::os::windows::process::CommandExt;
use std::{
    io::{self, Write},
    process::{Command, Stdio},
};
fn main() -> io::Result<()> {
    let executable = std::env::current_exe()?;
    let scanner = executable.with_file_name("clonspacesniffer.exe");
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile","-STA","-Command","[Console]::InputEncoding=[Text.Encoding]::UTF8; . ([ScriptBlock]::Create([Console]::In.ReadToEnd()))"])
        .env("MIGA_SCANNER",scanner)
        .env("MIGA_EXECUTABLE",executable)
        .stdin(Stdio::piped()).creation_flags(0x08000000).spawn()?;
    let interface = include_str!("../miga.ps1")
        .trim_start_matches('\u{feff}')
        .replace("__MIGA_XAML__", include_str!("../window.xaml"))
        .replace("__MIGA_TASKBAR__", include_str!("../taskbar.cs"))
        .replace("__MIGA_RECYCLE__", include_str!("../recycle.cs"))
        .replace("__MIGA_MAPBUILDER__", include_str!("../mapbuilder.cs"))
        .replace("__MIGA_THUMBNAIL__", include_str!("../thumbnail.cs"));
    child
        .stdin
        .take()
        .unwrap()
        .write_all(interface.as_bytes())?;
    child.wait()?;
    Ok(())
}
