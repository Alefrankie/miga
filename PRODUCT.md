# Product

<!-- impeccable:product-schema 1 -->

## Platform

windows

Native Windows desktop app: one executable, `miga.exe`, written in Rust with the GPUI interface library. Not a web surface: browser-based tooling such as live mode does not apply.

## Users

Anyone who needs to free disk space on their Windows PC, including people with no technical background. They open Miga when the disk is full or getting full, and the job is to find what takes the space and remove what can go without breaking anything. Developers are also served (Cargo builds, project folders), but the interface must work for someone who does not know what a `target` folder is.

## Product Purpose

Miga shows what fills a folder as a map of proportional tiles and tells the person, for each item, whether removing it is safe, worth reviewing, or should be kept. Success is a person freeing real space with confidence, without deleting anything they or Windows needed.

## Positioning

Miga knows what it can safely propose for removal. Other space analyzers (WizTree, SpaceSniffer, WinDirStat) show sizes and leave the judgement to the person. Miga makes that judgement explicit and conservative:

- Marks every item as marked for removal, review, or not marked, and explains why.
- Protects what Windows uses or has installed: system folders, installed programs (from the registry), files open in running processes, links and junctions.
- Finds duplicates verified byte by byte, not by name or size alone.
- Recognises project artefacts that can be regenerated, such as Cargo build folders.
- Only ever moves items to the Recycle Bin. It never deletes permanently.

## Operating Context

- The person picks a folder, Miga scans it, and the map assembles live while scanning.
- Duplicate verification continues in the background once the map is usable.
- The person explores folders on the map, selects tiles, reads the verdict and detail in the side panel, previews images, confirms items, and moves them to the Recycle Bin one at a time or in bulk.
- Removal is animated tile by tile as Windows moves each file, and the map recalculates in place without a rescan.
- Large folders are real: hundreds of thousands of files (for example `C:\dev`, about 340,000 entries).
- Interface language is Spanish. Light and dark themes.

## Capabilities and Constraints

- `crates/miga-scan`: parallel walk, live first-level totals, duplicate verification, fingerprint cache at `%LOCALAPPDATA%\Miga\huellas.tsv`.
- `crates/miga-model`: the folder tree, the protection rules and the tile layout.
- `crates/miga-app`: the interface (GPUI), decisions and the move to the Recycle Bin. `crates/miga-platform`: the Windows calls, the only crate with `unsafe`.
- A bar above the map changes how it is looked at: verdicts, growth since the last analysis (`historial`, sizes of what takes 1 MiB or more), age, "Necesito espacio" and what was moved (`movidos.json`), which can be put back. What was marked (`marcas.json`) is marked again the next time that folder is analysed, unless it changed. The search looks at every name in the analysis.
- `MIGA_DATA=<folder>` keeps settings, recent folders and fingerprints in that folder, for test runs.
- Protection rules are product truth and must not be weakened by design work: installed locations, managed system roots, files in use, symbolic links and junctions (OneDrive cloud folders are allowed).
- Terminology in the UI: "Marcado para eliminar", "Revisar", "No marcado para eliminar", "Mover a la Papelera".

## Brand Commitments

- Name: Miga.
- Must not look like a suspicious "PC cleaner": no alarms, no "your PC is in danger", no giant clean buttons.
- Must not look like a 2000s utility: no classic grey Windows chrome, no dense tables without hierarchy.
- Must not look like a generic SaaS dashboard: no rows of identical cards, gradients or template hero metrics.
- Must not look like a toy: it touches people's files, so it stays serious and trustworthy.
- Should feel alive and carefully made: live map assembly and deliberate removal animations are part of the identity.

## Evidence on Hand

No testimonials, user counts, benchmarks or press exist. Measured performance on the owner's machine is internal only (for example `C:\dev`: about 3 s from start to map). Do not present any of it as a public claim.

## Product Principles

1. Earn trust before asking for action: every proposal to remove something comes with the reason it is safe.
2. Conservative by default: when unsure, keep. Never weaken protection for convenience.
3. Space is the subject: the map and its proportions lead; chrome stays quiet.
4. Alive, never noisy: motion shows what is really happening (scanning, moving, recalculating), not decoration.
5. Plain language for anyone: no jargon without an explanation a non-technical person can follow.
