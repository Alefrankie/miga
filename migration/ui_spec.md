# Miga UI spec (from the legacy WPF version)

Behaviour to reproduce in GPUI. The legacy sources (`src/miga.ps1`, `src/window.xaml`,
`src/*.cs`) were removed after this spec was written; they remain in git history at
commit `69bd483`. Line references `:N` point into that `miga.ps1`.

## Global
- `fmt(n)`: B, KiB, MiB, GiB, TiB in steps of 1024. Format `0.##`, so trailing zeros are trimmed.
- State labels: `Safe` = `Seguro tras confirmar`, `Review` = `Revisar`, `Keep` = `Conservar`.
- Every animation is skipped when the OS client-area animation setting is off.
- Window title: `Miga · Explorador de espacio`. Size 1140×740, minimum 810×600, centered.
- Font: Segoe UI Variable Text 13. Display headings use Segoe UI Variable Display.
- Icons: Segoe MDL2 Assets / Segoe Fluent Icons.

## Theme (:35, :2287)

| Key | Light | Dark |
|---|---|---|
| Surface | FAF8F6 | 181514 |
| Panel | FFFFFF | 221E1C |
| Ink | 222222 | F4EFEA |
| Muted | 6A6A6A | B4AAA2 |
| Line | EBE7E2 | 3A3330 |
| OverlayEdge | 847971 | 95877D |
| Hover | F4F0EC | 2E2826 |
| Accent | D7333F | FF7A80 |
| OnAccent | FFFFFF | 2A0F11 |
| Soft | FBEDEC | 3B2427 |
| Selection | D7333F | FF7A80 |
| Danger | B42A35 | FFADB3 |
| Safe | 7CC49A | 2F6B4B |
| Review | F2C46D | 7A5A1E |
| Keep | E2DCD5 | 3A3431 |
| TileInk | 222222 | F8F5F2 |
| SafeSoft | E3F3EA | 1E3A2B |
| ReviewSoft | FCEFD3 | 3D2F14 |
| KeepSoft | F1EDE8 | 2E2826 |
| SafeInk | 1F5C3A | A6E3BF |
| ReviewInk | 6B4A0E | F5D28E |
| KeepInk | 4A4440 | D6CCC4 |

**Choosing the theme**
- Use `%LOCALAPPDATA%\Miga\theme.txt` (`dark` or `light`).
- When the file is absent or empty, follow `HKCU\...\Themes\Personalize\AppsUseLightTheme`: 0 means dark.

**Theme button**
- Glyph E706 when dark, E708 when light.
- Tooltip `Cambiar a tema claro` when dark, `Cambiar a tema oscuro` when light.
- Click writes theme.txt. If the write fails, the status reads `Tema aplicado durante esta sesión.`
- The native title bar follows the theme: Panel background, Ink text.

## Layout

### Header
Panel background, 1 px bottom Line border, padding 20,10. From left to right:
- Wordmark `miga`: Display 19 Bold, Accent.
- Breadcrumbs.
- `headerSize`: `"{fmt} · {n} elementos"`, Muted 12.
- Legend: Safe, Review and Keep swatches with their labels.
- `removeConfirmed` button (Primary). Default text `Mover confirmados a la Papelera`; with items, `Mover {n} confirmado[s] · {fmt}`.
- Theme button.

### Status bar
- Left: status text. Initial value `Listo para analizar`.
- Right: `Papelera de Windows`.

### Breadcrumbs
- First crumb `Inicio` returns to the welcome screen.
- Then the chain from the root to the current folder, separated by `›`. The root shows its full path; other crumbs show the name.
- The current crumb is Ink SemiBold.

### Welcome screen
- Heading `Hola. Vamos a hacer sitio.` (Display 34 Bold).
- Subtitle `Descubre qué ocupa espacio y revisa qué quieres mover a la Papelera.` (15 Muted).

**Resume card**
- Shown when a valid map exists.
- Title `Seguir con {name}`.
- Subtitle `{fmt} · el mapa sigue abierto, sin volver a analizar`.

**Drive cards** (ready drives of type Fixed, Removable or Network with size > 0)
- 76 px donut: 9 px ring, Accent used arc starting at 12 o'clock.
- Label `"{VolumeLabel} (C:)"`. With no label: `Disco local (C:)` for Fixed, otherwise `Unidad X:`.
- Detail `Te quedan {free} libres de {total}`.
- Drives that are not Fixed add: `Puedes analizarla, pero la Papelera de Windows no funciona en esta unidad.`
- Button `Analizar el disco` (Fixed) or `Analizar la unidad` (other types).

**Places**
- Heading `¿Por dónde empezamos?`. Grid of 3 columns.

| Card | Folder | Subtitle |
|---|---|---|
| Descargas | Downloads | `Donde suelen acumularse instaladores` |
| Escritorio | Desktop | path relative to the profile |
| Documentos | Documents | path relative to the profile |
| Imágenes | Pictures | path relative to the profile |
| Vídeos | Videos | path relative to the profile |

- Skip any card whose folder does not exist.
- Last card `Otra carpeta…` opens the folder picker.

**Recents**
- Title `Recientes`. Up to 5 entries from `recientes.json`, each `{path, bytes, when}`.
- Date format: `Hoy, HH:mm`, `Ayer, HH:mm`, or `d MMM, HH:mm` (es-ES).
- Choosing the folder that is already mapped reopens the map without rescanning.

### Progress panel
- Live map on the left. On the right, a card with:
  - the folder path and a `Cancelar` button;
  - the phase text;
  - the remaining text;
  - a meter;
  - steps `Explorar` → `Preparar el mapa`.
- Below the card: the title `Lo que vamos encontrando` and the finding cards.

### Workspace
- The map fills the area (margins 20,16,20,84).
- When the folder has 0 bytes, show `Carpeta sin bytes visibles`.
- Floating inspector: 360 wide, top-right (margin 0,28,40,96), radius 16, shadow.
- Suggestions strip at the bottom.

## Treemap
- Layout: binary splits (see `miga-model::layout`). Only children with bytes > 0, largest first, one level deep.
- **Tiles**
  - Each tile is its rectangle minus 3 px, with radius 2.
  - Fill: color of `mapState`.
  - Border: 2 px, Selection color when the tile is selected.
- **Labels**
  - Shown when w > 58 and h > 29. Margin 15 when w > 170, otherwise 5.
  - Name in SemiBold, size 21 when w > 260 and h > 110, otherwise 13.
  - When h > 63, a second line: `"{fmt}   ·   {pct}%"` (share of the current folder).
- **Quick-confirm button**
  - 23 px, top-right. Glyph E73E when the item is Safe, otherwise E930.
  - Tooltips, first match wins:
    1. Safe → `Retirar mi confirmación`
    2. copyVerified → `Confirmo que puedo eliminar esta copia`
    3. group → `Confirmo que esta ruta no se usa`
    4. buildRoot → `Puedo recompilar y revisé el contenido`
    5. installer → `Confirmo que puedo recuperar el instalador`
    6. dir → `Confirmo que puedo eliminar toda la carpeta`
    7. otherwise → `Confirmo que puedo eliminarlo`
  - Eligible when the item is not protected, not hasManaged, not in use and not the root. Then:
    - keptOriginal → no.
    - copyPath → only if copyVerified.
    - group → only if a kept copy exists and it is another path.
    - otherwise → buildRoot or not cargo.
- **Mouse and keyboard**
  - Click: select.
  - Double-click or Enter on a folder: open it.
  - Backspace: go up a level.
  - Right-click menu: `Confirmar` / `Quitar confirmación`, and `Mover a la Papelera`.
- **Animations**
  - Navigate: scale 1.03 → 1 over 320 ms, with an opacity fade.
  - After a removal: tiles move to their new places over 580 ms; new tiles fade in.
- **Live map during a scan**
  - Data: `Progress::Part` events.
  - Top 160 entries, redrawn at most every 400 ms.
  - Folders use the Keep color, files use the Line color.
  - Labels shown when w > 70 and h > 26; the size line when h > 44.
  - Blocks move to their new places over 420 ms.

## Scan
**Phase texts**
- `Explorando la carpeta…`, then `Mirando lo que hay…` with `{files} archivos · {fmt} · {m:ss}`.
- Verify: `Verificando posibles duplicados · {done} de {all} archivos` and `Quedan {n} por verificar`.
  - After 2 s, append ` · aprox. {s} s al ritmo actual`.
- When the walk ends: `Preparando el mapa…`.

**Building the model**
- Installed apps: the Uninstall keys in HKLM, HKLM\WOW6432Node and HKCU.
  - Both DisplayName and InstallLocation must be set.
  - Expand environment variables, the path must start with `X:\`, then normalise it.
  - Keep it only when it is longer than 3 characters, is not USERPROFILE, and exists.
- Managed roots: windir, ProgramFiles, ProgramFiles(x86), ProgramData, APPDATA, LOCALAPPDATA.
- Windows usage: walk every process's loaded modules. The module path and each ancestor gets the owner `"{name} (PID {id})"`.
  - Summary: `Uso de Windows: {r} procesos consultados, {u} no accesibles`.

**Status after the map is ready**
- `Tamaño lógico · {fmt}     |     {w} errores de lectura     |     {l} enlaces omitidos     |     {usage}`.

**Duplicates** run after the map is shown.
- While running: `Buscando duplicados · {a} de {b}`.
- When finished: `{N} grupos de duplicados` or `Sin duplicados`.

**Cancel and errors**
- Cancel: status `Análisis cancelado`.
- Scan error: status `Error de análisis | {msg}`.

**Persistence** in `%LOCALAPPDATA%\Miga\`:
- `installers.json`: `{path: stamp}` for confirmed files. A stamp is `"{len}:{creationTicks}:{writeTicks}"` (UTC ticks).
- `recientes.json`, `theme.txt`, and `inspector.txt` (`"left,top"`).
- `errores.log`.

## mapState (first match)
1. protected, hasManaged or in use → Keep
2. keptOriginal → Keep
3. copyPath set:
   - not verified → Keep
   - confirmed equals copyPath → Safe
   - otherwise → Review
4. group set, with `kept = keep[group]`:
   - kept is this path → Keep
   - kept exists and confirmed equals kept → Safe
   - otherwise → Review
5. Valid file stamp confirmed → Safe
6. Confirmed → Safe
7. buildRoot, appCache, installer or library → Review
8. hasReview → Review
9. Otherwise → Keep

## Inspector
- **Tabs:** `Resumen`, `Vista previa`, `Detalles`.
- **Resumen**
  - Share bar.
  - Size line: `"{fmt} · {pct} % de {current}"`, or `"{fmt} · Carpeta|Archivo"` for the current folder itself.
  - Facts:
    - `Tipo`: the registry file-type name `"{label} ({ext})"`, or `Archivo EXT` when there is none.
    - `Modificado` and `Creado`: `d MMM yyyy, HH:mm`.
    - `Archivos`.
  - `Lo más grande dentro`: top 3 entries.
  - Path.
- **Verdict card:** `{state}Soft` background, `{state}Ink` text. The reason is the first sentence of the detail text.
- **Detail branches** (first match):

| # | Case | Action | Text |
|---|---|---|---|
| 1 | In use | — | Verdict `Conservar: uso detectado por Windows`. Detail lists the processes. |
| 2 | Installation | — | Verdict `Conservar: aplicación registrada`. `Windows registra esta ruta como parte de {app}. Usa la desinstalación de Windows si quieres retirar el programa.` |
| 3 | appCache | `Cerré la aplicación y puede volver a crear esta caché` | `Caché de {app}. La aplicación la vuelve a crear sola cuando la necesita; quitarla no borra tu configuración. Cierra {app} antes de moverla, porque podría estar usando estos archivos.` |
| 4 | Protected or hasManaged | — | `Componente de una aplicación o ubicación administrada. Quitar este elemento puede impedir que un programa funcione.` |
| 5 | keptOriginal | — | `Conserva este original. Miga verificó que hay copias con el mismo contenido en esta carpeta.` |
| 6 | Verified copy | `Confirmo que puedo eliminar esta copia` | `Miga verificó que esta copia es idéntica al original. Confirma solo si ninguna aplicación necesita la ruta de esta copia.\n\nOriginal: {p}` |
| 6 | Unverified copy | — | `Miga no pudo verificar un original idéntico en esta carpeta. Conserva la copia.\n\nOriginal esperado: {p}` |
| 7 | Group | `Cambiar la copia elegida`, `Conservar esta copia` or `Confirmo que esta ruta no se usa` | `Contenido idéntico verificado. Confirma que tus programas no usan la ruta que quieres retirar.\n\nCopia elegida: {kept or 'elige la copia que quieres conservar'}\n\n{copies}` |
| 8 | buildRoot | `Puedo recompilar y revisé el contenido` | `Compilación de Cargo. Confirma que puedes regenerarla y que no guardaste archivos únicos dentro.` |
| 8 | Installer | `Confirmo que puedo recuperar el instalador` | `Confirma que es un instalador que ya usaste y que puedes volver a descargar esta versión o tienes otra copia.` |
| 9 | Folder | `Confirmo que puedo eliminar toda la carpeta` | `Confirma solo si revisaste todo el contenido y sabes que ninguna aplicación lo necesita. La carpeta se moverá completa.` With hasProtected, add `\n\nContiene DLL u otros componentes que podrían pertenecer a un programa.` |
| 10 | hasReview | — | `Esta carpeta contiene elementos para revisar. Ábrela para ver los bloques individuales.` |
| 11 | File, Safe | `Retirar mi confirmación` | `Confirmaste que puedes prescindir de este archivo.` |
| 11 | File, library | `Confirmo que puedo eliminarlo` | `Windows no muestra esta biblioteca cargada ni dentro de una instalación registrada. Confirma solo si sabes que ninguna aplicación la necesita.` |
| 11 | File, other | `Confirmo que puedo eliminarlo` | `Miga no reconoce este archivo. Confirma solo si sabes para qué sirve y puedes prescindir de él.` |
| 12 | Anything else | — | `Conserva este elemento hasta saber para qué sirve y si alguna aplicación lo necesita.` |

  - When the item is Safe, every action becomes `Retirar mi confirmación`.
- **Button labels**
  - `Retirar mi confirmación` is shown as `Quitar confirmación`.
  - `Conservar esta copia` and `Cambiar la copia elegida` stay as they are.
  - Every other action is shown as `Confirmar`, with the hint `Confirmar significa: «{long}».`
- **Buttons:** `Mover a la Papelera`, `Abrir carpeta`, `Mostrar en el Explorador` (runs `explorer /select,`).
- **Hint:** when there is no action and the item cannot be moved, show `Miga no propone quitar este elemento.`
- **Vista previa**
  - Images (jpg png gif bmp tif ico webp heic jfif): 640 px. Clicking opens a zoomable viewer (1–12×, Esc closes).
  - Text files: the first 30 lines of the first 16 KiB, in Cascadia Mono 11.5.
  - Anything else: the shell thumbnail at 256 px, or an icon. Note `Sin vista previa para este tipo de archivo` (`Carpeta` for folders).
- **Moving the inspector:** drag it by the grip, or use the arrow keys (16 px). Home resets it.

## Confirmation
- **Guards:** a valid scan, nothing busy, not the root, not protected or managed or in use, not keptOriginal.
- **Copy:** toggles `confirmed = copyPath`.
- **Group**
  - When this path is the kept copy, un-keep it and clear the group's confirmations.
  - When there is no kept copy, keep this one.
  - Otherwise toggle `confirmed = kept`.
- **Build root or folder:** toggles a boolean.
- **File:** a stamp is required, otherwise status `El archivo cambió. Vuelve a analizar la carpeta.`. Toggles `fileDecisions` and saves `installers.json`.
- **canRecycle:** the guards plus copyVerified for copies, and `!hasProtected || (dir && Safe)`.

## Suggestions strip
- Contents: children that are not Keep, largest first.
- **Empty:** `Nada que proponer aquí. Todo lo de esta carpeta es mejor conservarlo.`
- **Closed**
  - Title `Empieza por aquí · {fmt top3}`.
  - Three chips: `"{name ≤26} · {fmt}"`.
  - Toggle `Ver todas ({n}) ⌃`.
- **Open**
  - Title `Sugerencias en {name} · {n} · {fmt}`.
  - Note `Confirmar no mueve nada todavía: revisa la lista y usa "Mover confirmados" arriba. En duplicados se conserva la copia con el nombre más corto.`
  - Bulk button: `Confirmar {n} · {fmt}`, or `Quitar las {n} confirmaciones`.
  - Pages of 40 rows: `Página X de Y`, `Anterior`, `Siguiente`.
  - Toggle `Cerrar ⌄`.
- The keeper of a group is the copy with the shortest name; ties are broken by path.

## Recycle
**Single item**
- Dialog `Mover a la Papelera`. Summary `"{fmt} | {verdict}"`; folders add `Se moverá la carpeta completa con todo su contenido.`

**Bulk**
- The items are the confirmed, recyclable Safe items. An item is skipped when an ancestor is already selected.
- Dialog `Mover {n} elementos confirmados`, with the text `Puedes restaurar estos elementos desde la Papelera de Windows.`

**Dialog**
- 510 px wide. Shows the path list.
- Buttons: `Cancelar` (default) and `Mover a la Papelera` (danger).

**Checks before moving**, re-run in the background
- Usage is read again.
- canRecycle must still hold, else `Elemento en uso o protegido.`
- The kept copy must still match its hash, else `La copia elegida ha cambiado.`
- The file stamp must be unchanged, else `El archivo ha cambiado.`
- Installation owner, the path or a folder inside it → `Windows registra una instalación de {owner} en esta ruta.`
- The drive must be a local fixed drive (no UNC), else `La Papelera de Miga requiere una unidad local fija.`
- The item must not have changed between file and folder, else `El tipo de elemento cambió. Vuelve a analizar la carpeta.`
- No reparse point on the path, except cloud placeholders (`(tag>>16)==0x9000 && (tag&0xFFF)==0x1A`). Else `La ruta contiene un enlace o punto de reanálisis.`

**Moving**
- `IFileOperation` with progress.
- Status `Papelera | {c} de {n}`, with ` | {pct} % estimado por Windows` when Windows reports a percentage.
- Tiles break into blocks: a grid of cells (pitch `max(9, √(wh/100))`) switches off in a shuffled order.

**Result**
- `Movido a la Papelera`, or `Movidos a la Papelera: {m} | Omitidos: {s}`.
- When nothing was moved: `No se movieron elementos | {error}`.
- Otherwise prune the tree, keeping the tile splits. Rescan silently when a removed item was in a duplicate group, a verified copy, a kept original, or under review.

## Closing and errors
- Closing is blocked while a move to the Recycle Bin is running.
- Errors go to `errores.log` and the status reads `Algo falló, pero Miga sigue abierta: {msg} (detalle en {log})`.
