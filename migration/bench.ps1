# Times builds of miga.exe on one folder: launch to window, scan start to map (from the
# app's MIGA_BENCH record), and memory of the process once the map is shown.
# Usage: powershell -File migration\bench.ps1 -Exe a.exe,b.exe [-Folder C:\dev] [-Runs 3]
param([string[]]$Exe, [string]$Folder = 'C:\dev', [int]$Runs = 3)
$ErrorActionPreference = 'Continue'
# `powershell -File` passes "a.exe,b.exe" as one string; accept both forms.
$Exe = @($Exe | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
foreach ($e in $Exe) { if (-not (Test-Path $e)) { throw "No existe: $e" } }
$results = @()
for ($run = 1; $run -le $Runs; $run++) {
    foreach ($e in $Exe) {
        Get-Process miga -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 800
        $bench = "$env:TEMP\miga-bench.txt"
        Remove-Item $bench -ErrorAction SilentlyContinue
        $env:MIGA_BENCH = $bench
        $sw = [Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process $e -ArgumentList $Folder -PassThru
        Remove-Item Env:\MIGA_BENCH
        while ($sw.ElapsedMilliseconds -lt 60000) { $p.Refresh(); if ($p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 10 }
        $startup = $sw.ElapsedMilliseconds
        $peak = 0
        while ($sw.ElapsedMilliseconds -lt 600000 -and -not (Test-Path $bench)) {
            $p.Refresh(); $peak = [Math]::Max($peak, $p.WorkingSet64); Start-Sleep -Milliseconds 50
        }
        $mapMs = [int]((Get-Content $bench) -replace '.*map_ms=(\d+).*', '$1')
        Start-Sleep -Milliseconds 1500
        $p.Refresh()
        $peak = [Math]::Max($peak, $p.PeakWorkingSet64)
        $results += [pscustomobject]@{ Run = $run; Exe = $e; StartupMs = $startup; MapMs = $mapMs; PeakMB = [Math]::Round($peak / 1MB); MapMB = [Math]::Round($p.WorkingSet64 / 1MB) }
        Stop-Process $p -Force
    }
}
$results | Format-Table -AutoSize | Out-String
foreach ($g in $results | Group-Object Exe) {
    $m = { param($v) ($v | Sort-Object)[[Math]::Floor(($v.Count - 1) / 2)] }
    '{0}: startup {1} ms, map {2} ms, peak {3} MB, with map {4} MB (median of {5})' -f $g.Name,
        (& $m $g.Group.StartupMs), (& $m $g.Group.MapMs), (& $m $g.Group.PeakMB), (& $m $g.Group.MapMB), $g.Count
}
