# Records the Before/After spotlight and the narrative, then renders the infographic.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$t = 'migration_telemetry.json'
$legacy = @'
// mapbuilder.cs: the scanner printed every file as text, PowerShell piped it here,
// and the tree was rebuilt by parsing that text line by line.
foreach (string raw in text.Split('\n')) {
    string[] f = raw.TrimEnd('\r').Split(new[] { '\t' }, 3);
    if (f.Length != 3) continue;
    string path = f[2];
    switch (f[0]) {
        case "D": case "F": nodes[path] = new MigaNode { path = path, name = Name(path), ... };
'@
$rust = @'
// miga-scan hands each folder straight to the model: no text, no second process,
// and each node keeps only its name and its parent.
impl Sink for Shared {
    fn directory(&self, dir: &Path, build: bool, files: &[(u64, PathBuf)]) {
        self.listing.lock().unwrap().add(dir, build, files);
    }
}
let map = Map::from_listing(listing, &root.display().to_string(), &ctx, w.errors, w.links);
'@
python -I telemetry.py log-spotlight --telemetry $t --legacy-file 'src/mapbuilder.cs' --rust-file 'crates/miga-app/src/job.rs' `
    --legacy-code $legacy --rust-code $rust `
    --explanation 'El árbol ya no viaja como texto entre dos procesos: el escáner entrega cada carpeta al modelo en memoria y cada nodo guarda solo su nombre y su padre. En C:\dev el mapa llega unas 4 veces antes (7786 ms frente a 1863 ms, antes de añadir la lectura de procesos) y con 2,8 veces menos memoria (770 MB frente a 271 MB).'
python -I telemetry.py set-story --telemetry $t `
    --headline 'Miga pasa de PowerShell + WPF a un único ejecutable Rust con GPUI' `
    --intro 'Migré un analizador de espacio en disco para Windows hecho con PowerShell, WPF y cuatro archivos C# compilados en cada arranque, a un workspace Rust con interfaz GPUI. Mantuve las reglas de seguridad al pie de la letra y medí cada paso contra la versión anterior.' `
    --ch1-narrative 'Empecé midiendo la versión antigua y guardando el código en git. Escribí una comparación A/B: 22 de 22 casos del escáner y unos 51 000 nodos del modelo coincidieron exactamente con el original. En el camino encontré un fallo real: el top-5 de archivos más grandes cambiaba entre ejecuciones con archivos del mismo tamaño.' `
    --ch2-narrative 'Construí la interfaz en GPUI a partir de una especificación extraída de las 2300 líneas de PowerShell: bienvenida, progreso con mapa en vivo, mapa proporcional, inspector, confirmaciones y sugerencias. Después rediseñé el modelo para que cada nodo guarde solo su nombre y su padre, y verifiqué que el resultado era idéntico al anterior en cuatro carpetas reales.' `
    --ch3-narrative 'Mover a la Papelera se hace con la operación de Windows con deshacer y sin diálogos: lo que no cabe en la Papelera se omite, nunca se borra para siempre. Antes de cada elemento repito las comprobaciones: copia idéntica, archivo sin cambios, sin instalación registrada, unidad local fija, sin enlaces y sin procesos que lo usen. Un panic por inicialización de COM me obligó a mover esa operación a un hilo propio.' `
    --ch4-narrative 'El único código unsafe vive en miga-platform, con un comentario SAFETY por bloque: tipo de unidad, etiquetas de reanálisis, módulos cargados por cada proceso, miniaturas del shell, barra de tareas y barra de título. El resto del workspace está bajo forbid(unsafe_code) y clippy no da avisos.' `
    --ch5-narrative 'Terminé con PGO y LTO completo, entrenados con tres carpetas reales: el análisis de C:\dev bajó de 4120 a 2991 ms (un 27 %) sin cambiar la memoria. Omití la etapa SoA/SIMD de la skill porque recorrer el disco está limitado por la lectura, no por el cálculo.'
python -I telemetry.py end-bucket --telemetry $t --bucket pgo_bench
python -I telemetry.py render-infographic --telemetry $t --out 'migration_infographic.html' --template 'infographic_template.html' `
    --scope-summary 'Analizador de espacio en disco para Windows: PowerShell/WPF + C# + escáner Rust a un workspace Rust con GPUI'
