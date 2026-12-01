# Profile-guided, fat-LTO build of miga.exe (migrate-to-rust Stage 2.5).
#
# 1. Build an instrumented binary in target\pgo-gen.
# 2. Train it on real folders: each run scans, finds duplicates and exits by itself
#    (MIGA_EXIT_AFTER_SCAN), so the profile is written on a normal exit.
# 3. Merge the profiles and build target\pgo-use\release\miga.exe with them and fat LTO.
#
# Usage: powershell -File migration\pgo.ps1 [-Folders C:\dev,C:\proyectos]
param([string[]]$Folders = @('C:\dev'))
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$data = Join-Path $root 'target\pgo-data'
$profdata = Get-ChildItem "$env:USERPROFILE\.rustup\toolchains\*\lib\rustlib\*\bin\llvm-profdata.exe" | Select-Object -First 1
if (-not $profdata) { throw 'llvm-profdata not found: run "rustup component add llvm-tools"' }
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
New-Item -ItemType Directory $data | Out-Null
Push-Location $root
try {
    $env:CARGO_PROFILE_RELEASE_LTO = 'fat'
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'
    $env:RUSTFLAGS = "-Cprofile-generate=$data"
    cargo build --release -p miga --target-dir target\pgo-gen
    if ($LASTEXITCODE) { throw 'instrumented build failed' }
    $env:MIGA_EXIT_AFTER_SCAN = '1'
    foreach ($f in $Folders) {
        $sw = [Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process target\pgo-gen\release\miga.exe -ArgumentList $f -PassThru
        if (-not $p.WaitForExit(600000)) { $p.Kill(); throw "training on $f did not finish" }
        "trained on $f in $($sw.ElapsedMilliseconds) ms (exit $($p.ExitCode))"
    }
    Remove-Item Env:\MIGA_EXIT_AFTER_SCAN
    & $profdata.FullName merge -o "$data\merged.profdata" (Get-ChildItem "$data\*.profraw").FullName
    if ($LASTEXITCODE) { throw 'merge failed' }
    "profiles: $((Get-ChildItem "$data\*.profraw").Count) -> merged.profdata"
    $env:RUSTFLAGS = "-Cprofile-use=$data\merged.profdata -Cllvm-args=-pgo-warn-missing-function=false"
    cargo build --release -p miga --target-dir target\pgo-use
    if ($LASTEXITCODE) { throw 'optimised build failed' }
    Get-Item target\pgo-use\release\miga.exe | Select-Object FullName, Length
} finally {
    Remove-Item Env:\RUSTFLAGS, Env:\CARGO_PROFILE_RELEASE_LTO, Env:\CARGO_PROFILE_RELEASE_CODEGEN_UNITS -ErrorAction SilentlyContinue
    Pop-Location
}
