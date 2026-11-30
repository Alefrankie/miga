# A/B parity for the tree model: legacy mapbuilder.cs (compiled with Add-Type, as Miga
# does) against miga-model-dump, on the same scanner output. Both dumps use the same line
# format; any difference is printed and the script exits 1.
#
# Usage: powershell -File model_parity.ps1 <scanner.exe> <tree> [<tree> ...]
param([Parameter(Mandatory)][string]$Scanner, [Parameter(Mandatory, ValueFromRemainingArguments)][string[]]$Trees)
# Native stderr (scanner progress) must not become terminating errors in Windows PowerShell.
$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$dump = Join-Path $here '..\target\release\miga-model-dump.exe'
Add-Type -TypeDefinition (Get-Content (Join-Path $here '..\src\mapbuilder.cs') -Raw)
$work = Join-Path ([IO.Path]::GetTempPath()) ("miga-model-" + [guid]::NewGuid())
New-Item -ItemType Directory $work | Out-Null
$failed = 0
function Flag($b) { if ($b) { '1' } else { '0' } }
try {
    foreach ($tree in $Trees) {
        $tree = (Resolve-Path $tree).Path.TrimEnd('\')
        $cand = Join-Path $work 'cand.tsv'
        $mapText = & $Scanner --map $tree --candidates $cand 2>$null | Out-String
        $dupsText = & $Scanner --dups $cand 2>$null | Out-String
        [IO.File]::WriteAllText("$work\map.tsv", $mapText)
        [IO.File]::WriteAllText("$work\dups.tsv", $dupsText)
        # Pretend the first child folder is an installed app and the second a managed
        # root, so the ownership rules are exercised on real data.
        $kids = @(Get-ChildItem -LiteralPath $tree -Directory -Force -ErrorAction SilentlyContinue | Select-Object -First 2)
        $installed = @{}
        if ($kids.Count -gt 0) { $installed[$kids[0].FullName] = 'App' }
        $managed = [string[]]@(if ($kids.Count -gt 1) { $kids[1].FullName })
        [IO.File]::WriteAllLines("$work\installed.tsv", [string[]]@($installed.GetEnumerator() | ForEach-Object { "$($_.Key)`t$($_.Value)" }))
        [IO.File]::WriteAllLines("$work\managed.txt", $managed)

        $result = [MigaMap]::Build($mapText, $tree, $installed, $managed)
        [void][MigaMap]::ApplyDuplicates($result.Nodes, $result.Copies, $dupsText)
        [MigaMap]::Propagate($result.Nodes, $tree, [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase))
        $legacy = foreach ($n in $result.Nodes.Values) {
            $kids = ''
            if ($n.children) {
                # Ordinal sort, as Rust sorts strings; Sort-Object would use culture rules.
                $k = [string[]]@($n.children | ForEach-Object { $_.path.ToUpperInvariant() })
                [Array]::Sort($k, [StringComparer]::Ordinal)
                $kids = $k -join '|'
            }
            (@($n.path, (Flag $n.dir), $n.bytes, (Flag $n.cargo), (Flag $n.buildRoot), $n.installer, (Flag $n.protected), (Flag $n.managed),
              $n.installation, (Flag $n.library), (Flag $n.hasManaged), (Flag $n.hasProtected), (Flag $n.hasReview), $n.copyPath,
              (Flag $n.copyVerified), (Flag $n.keptOriginal), $n.group, (Flag $n.appCache), [MigaMap]::CountFiles($n), $kids)) -join "`t"
        }
        $legacy = [string[]]@($legacy) | Sort-Object -CaseSensitive
        $legacy += "S`t$($result.Warnings)`t$($result.Links)"
        $out = @(& $dump "$work\map.tsv" $tree "$work\installed.tsv" "$work\managed.txt" "$work\dups.tsv")
        $new = [string[]]@($out | Where-Object { $_ -notmatch '^S\t' }) | Sort-Object -CaseSensitive
        $new += @($out | Where-Object { $_ -match '^S\t' })
        $names = 'path dir bytes cargo buildRoot installer protected managed installation library hasManaged hasProtected hasReview copyPath copyVerified keptOriginal group appCache files children' -split ' '
        $byPath = @{}
        foreach ($l in $new) { $byPath[($l -split "`t")[0]] = $l }
        $bad = @{}
        $missing = 0
        foreach ($l in $legacy) {
            $key = ($l -split "`t")[0]
            if (!$byPath.ContainsKey($key)) { $missing++; continue }
            if ($byPath[$key] -ceq $l) { continue }
            $a = $l -split "`t"; $b = $byPath[$key] -split "`t"
            for ($i = 0; $i -lt $a.Count; $i++) {
                if ($a[$i] -cne $b[$i]) { $bad[$names[$i]] = "$key : legacy='$($a[$i].Substring(0, [Math]::Min(80, $a[$i].Length)))' new='$($b[$i].Substring(0, [Math]::Min(80, $b[$i].Length)))'" }
            }
        }
        if ($bad.Count -or $missing -or $legacy.Count -ne $new.Count) {
            $failed++
            "{0}: {1} vs {2} lines, {3} missing" -f $tree, $legacy.Count, $new.Count, $missing
            $bad.GetEnumerator() | ForEach-Object { "  field $($_.Key): $($_.Value)" }
        } else {
            "{0}: {1} nodes match" -f $tree, ($legacy.Count - 1)
        }
    }
} finally { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
exit [int]($failed -gt 0)
