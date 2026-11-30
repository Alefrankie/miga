//! Embeds the Miga icon with the Windows resource compiler.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let assets = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../assets");
    println!("cargo:rerun-if-changed={}", assets.join("miga.ico").display());
    println!("cargo:rerun-if-changed={}", assets.join("miga.rc").display());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default()).join("Windows Kits/10/bin");
    let compiler = fs::read_dir(sdk)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("x64/rc.exe"))
        .filter(|path| path.is_file())
        .max()
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let resource = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("miga.res");
    let status = Command::new(compiler)
        // miga.rc names its icon relative to the repository root.
        .current_dir(assets.join(".."))
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg("assets/miga.rc")
        .status()
        .expect("Windows resource compiler (rc.exe)");
    assert!(status.success(), "Could not compile the Miga icon");
    println!("cargo:rustc-link-arg-bins={}", resource.display());
}
