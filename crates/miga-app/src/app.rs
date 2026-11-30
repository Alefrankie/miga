//! The window's root view: screens, header, status bar and the scan flow.

use crate::{
    format,
    job::{self, Shared},
    state::Decisions,
    store,
    system::{self, Drive, Place},
    theme::{ICON_FONT, Palette, TEXT_FONT},
};
use gpui::{
    Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, PathPromptOptions, Pixels, Point, SharedString, Size, Window, div,
    prelude::*, px,
};
use miga_model::{Map, NodeId, layout::Split};
use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Scanning,
    Map,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Summary,
    Preview,
    Details,
}

/// Cached split tree of the folder on screen, so tiles stay put across redraws.
pub struct Layout {
    pub folder: NodeId,
    pub items: Vec<NodeId>,
    pub split: Option<Split>,
}

pub struct Miga {
    pub screen: Screen,
    pub dark: bool,
    pub colors: Palette,
    pub focus: FocusHandle,
    pub status: SharedString,
    pub drives: Vec<Drive>,
    pub places: Vec<Place>,
    pub recents: Vec<store::Recent>,
    /// Scan in progress (walk, build or duplicates).
    pub job: Option<Arc<Shared>>,
    pub scan_root: Option<PathBuf>,
    pub map: Option<Map>,
    pub decisions: Decisions,
    /// Confirmed files across scans: path → stamp (`installers.json`).
    pub file_decisions: HashMap<String, String>,
    pub current: Option<NodeId>,
    pub selected: Option<NodeId>,
    pub layout: Option<Layout>,
    /// Size of the map area, measured during paint.
    pub map_size: Rc<Cell<Size<Pixels>>>,
    pub live_size: Rc<Cell<Size<Pixels>>>,
    /// Bounds of the map screen in window coordinates.
    pub ws_bounds: Rc<Cell<gpui::Bounds<Pixels>>>,
    pub inspector_size: Rc<Cell<Size<Pixels>>>,
    pub live_tweens: crate::anim::Tweens<String>,
    pub tab: Tab,
    /// Inspector offset from its default corner, when the user moved it.
    pub inspector_at: Option<Point<Pixels>>,
    pub dragging: Option<Point<Pixels>>,
    pub suggest_open: bool,
    pub suggest_page: usize,
    /// Right-click menu: node and where it opened.
    pub menu: Option<(NodeId, Point<Pixels>)>,
    /// Recycle Bin confirmation on screen.
    pub dialog: Option<crate::moving::Dialog>,
    /// Move to the Recycle Bin in progress.
    pub recycle: Option<Arc<crate::recycle::Job>>,
    /// When the map was last pruned, so tiles glide into the freed space.
    pub prune_started: Option<std::time::Instant>,
    pub map_tweens: crate::anim::Tweens<NodeId>,
    /// Silent rescan after a move: folder to return to, the move's summary, and the paths
    /// of plain confirmations (folders, builds, caches) to carry over to the new map.
    pub rescanning: Option<(Option<String>, String, Vec<String>)>,
    /// Full-window image viewer.
    pub viewer: Option<crate::viewer::Viewer>,
    /// Focus of the inspector's grip, for moving it with the keyboard.
    pub grip_focus: FocusHandle,
    /// Processes using each node in use.
    pub usage_owners: HashMap<NodeId, Vec<String>>,
    /// Shell thumbnails by node: `None` while loading or when Windows has none.
    pub thumbs: HashMap<NodeId, Option<Arc<gpui::RenderImage>>>,
    pub taskbar: Option<miga_platform::Taskbar>,
    pub hwnd: Option<isize>,
    /// Status line after the map, without the duplicates part.
    base_status: String,
}

impl Miga {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Miga {
        let dark = store::theme()
            .unwrap_or_else(|| matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark));
        let focus = cx.focus_handle();
        window.focus(&focus);
        let hwnd = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            HasWindowHandle::window_handle(window).ok().and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
        };
        if let Some(h) = hwnd {
            miga_platform::use_exe_icon(h);
            let (bg, ink) = crate::theme::caption(dark);
            miga_platform::caption(h, dark, bg, ink);
        }
        Miga {
            screen: Screen::Welcome,
            dark,
            colors: Palette::new(dark),
            focus,
            status: "Listo para analizar".into(),
            drives: system::drives(),
            places: system::places(),
            recents: store::recents(),
            job: None,
            scan_root: None,
            map: None,
            decisions: Decisions::default(),
            file_decisions: store::file_decisions(),
            current: None,
            selected: None,
            layout: None,
            map_size: Rc::default(),
            live_size: Rc::default(),
            ws_bounds: Rc::default(),
            inspector_size: Rc::default(),
            live_tweens: crate::anim::Tweens::new(Duration::from_millis(420), Duration::from_millis(300)),
            tab: Tab::Summary,
            inspector_at: store::inspector().map(|(l, t)| gpui::point(px(l), px(t))),
            dragging: None,
            suggest_open: false,
            suggest_page: 0,
            menu: None,
            dialog: None,
            recycle: None,
            prune_started: None,
            map_tweens: crate::anim::Tweens::new(Duration::from_millis(580), Duration::from_millis(460)),
            rescanning: None,
            viewer: None,
            grip_focus: cx.focus_handle(),
            usage_owners: HashMap::new(),
            thumbs: HashMap::new(),
            taskbar: hwnd.and_then(miga_platform::Taskbar::new),
            hwnd,
            base_status: String::new(),
        }
    }

    /// A map is on screen and no walk is running, so confirmations are allowed.
    pub fn editable(&self) -> bool {
        self.map.is_some() && self.screen == Screen::Map && self.recycle.is_none() && self.rescanning.is_none() && self.dialog.is_none()
    }

    /// Rescans `root` without leaving the map, then returns to `folder` (or its nearest
    /// surviving ancestor) with `summary` in front of the status.
    pub fn rescan(&mut self, root: PathBuf, folder: Option<String>, summary: String, cx: &mut Context<Self>) {
        let carry = match &self.map {
            Some(map) => self
                .decisions
                .confirmed
                .iter()
                .filter(|(_, c)| **c == crate::state::Confirm::Plain)
                .map(|(&id, _)| map.path(id))
                .collect(),
            None => vec![],
        };
        self.rescanning = Some((folder, summary, carry));
        self.start_scan(root, cx);
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.dark = !self.dark;
        self.colors = Palette::new(self.dark);
        if let Some(h) = self.hwnd {
            let (bg, ink) = crate::theme::caption(self.dark);
            miga_platform::caption(h, self.dark, bg, ink);
        }
        if !store::save_theme(self.dark) {
            self.status = "Tema aplicado durante esta sesión.".into();
        }
        cx.notify();
    }

    pub fn go_home(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Welcome;
        self.drives = system::drives();
        cx.notify();
    }

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.scan_from_welcome(path, cx));
            }
        })
        .detach();
    }

    /// `scanFolderFromWelcome`: reopen the map when the folder is already analysed.
    pub fn scan_from_welcome(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let (Some(map), Some(root)) = (&self.map, &self.scan_root)
            && self.screen != Screen::Scanning
            && path.as_os_str().eq_ignore_ascii_case(root.as_os_str())
        {
            let folder = self.current.or(map.root_id);
            self.show_map(folder, cx);
            return;
        }
        if !path.is_dir() {
            self.status = format!("No se encuentra la carpeta: {}", path.display()).into();
            cx.notify();
            return;
        }
        self.start_scan(path, cx);
    }

    pub fn start_scan(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if let Some(old) = self.job.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        let shared = Shared::new();
        self.job = Some(shared.clone());
        self.scan_root = Some(root.clone());
        self.menu = None;
        if self.rescanning.is_none() {
            self.map = None;
            self.decisions = Decisions::default();
            self.layout = None;
            self.selected = None;
            self.current = None;
            self.screen = Screen::Scanning;
            self.status = format!("  Analizando {}…", root.display()).into();
        }
        self.progress(miga_platform::Progress::Indeterminate);
        let work = cx.background_executor().spawn({
            let (shared, root) = (shared.clone(), root.clone());
            async move { job::scan(&root, &shared, &system::installed(), &system::managed_roots()) }
        });
        let watched = shared.clone();
        cx.spawn(async move |this, cx| {
            // Redraw the progress panel until this scan is no longer the current one.
            loop {
                cx.background_executor().timer(Duration::from_millis(180)).await;
                let running = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.screen == Screen::Scanning && this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &watched))
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| this.scan_finished(shared, result, cx));
        })
        .detach();
        cx.notify();
    }

    fn scan_finished(&mut self, shared: Arc<Shared>, result: Result<job::Scanned, String>, cx: &mut Context<Self>) {
        if !self.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &shared)) {
            return; // A newer scan replaced this one.
        }
        let scanned = match result {
            Ok(s) => s,
            Err(e) => {
                self.job = None;
                self.progress(miga_platform::Progress::None);
                if let Some((_, summary, _)) = self.rescanning.take() {
                    self.status = format!("{summary} | No se pudo actualizar el mapa: {e}").into();
                    self.map = None;
                    self.screen = Screen::Welcome;
                    cx.notify();
                    return;
                }
                let cancelled = shared.cancel.load(Ordering::Relaxed);
                self.status = if cancelled { "Análisis cancelado".into() } else { format!("Error de análisis | {e}").into() };
                self.screen = if self.map.is_some() { Screen::Map } else { Screen::Welcome };
                cx.notify();
                return;
            }
        };
        let map = scanned.map;
        let bytes = map.root_id.map_or(0, |r| map.nodes[r].bytes);
        self.base_status = format!(
            "  Tamaño lógico · {}     |     {} errores de lectura     |     {} enlaces omitidos     |     {}",
            format::size(bytes),
            map.warnings,
            map.links,
            scanned.usage_summary
        );
        self.status = self.base_status.clone().into();
        let mut root = map.root_id;
        if let Some((folder, summary, carry)) = self.rescanning.take() {
            // After a move: keep the confirmations that still apply and return to the folder.
            self.status = format!("{summary} | {}", self.base_status.trim()).into();
            if let Some(path) = folder {
                let mut p = Some(path.as_str());
                while let Some(candidate) = p {
                    if let Some(id) = map.get(candidate) {
                        root = Some(id);
                        break;
                    }
                    p = miga_model::rules::parent(candidate);
                }
            }
            self.decisions = Decisions::default();
            for path in carry {
                if let Some(id) = map.get(&path) {
                    self.decisions.confirmed.insert(id, crate::state::Confirm::Plain);
                }
            }
            self.current = None;
            self.layout = None;
            self.prune_started = Some(std::time::Instant::now());
        } else {
            self.recents = store::remember(&map.root, bytes);
        }
        // `MIGA_BENCH=<file>`: record how long the walk and model took, for benchmarks.
        if let Some(file) = std::env::var_os("MIGA_BENCH") {
            let line = format!("map_ms={} nodes={}\n", shared.started.elapsed().as_millis(), map.nodes.len());
            let _ = std::fs::write(file, line);
        }
        self.map = Some(map);
        self.decisions.usage = scanned.usage.keys().copied().collect();
        self.usage_owners = scanned.usage;
        self.thumbs.clear();
        self.restore_file_decisions();
        self.show_map(root, cx);
        self.screen = Screen::Map;
        self.progress(miga_platform::Progress::None);
        self.find_duplicates(shared, scanned.candidates, cx);
    }

    /// Shows `p` on the taskbar button.
    pub fn progress(&self, p: miga_platform::Progress) {
        if let Some(t) = &self.taskbar {
            t.set(p);
        }
    }

    /// Re-applies saved file confirmations whose file is unchanged, then propagates review flags.
    pub fn restore_file_decisions(&mut self) {
        let Some(map) = &mut self.map else { return };
        self.decisions.safe_files.clear();
        for (path, saved) in &self.file_decisions {
            if let Some(id) = map.get(path)
                && !map.nodes[id].dir
                && store::file_stamp(path, map.nodes[id].bytes).as_ref() == Some(saved)
            {
                self.decisions.safe_files.insert(id);
            }
        }
        map.propagate(&self.decisions.safe_files);
    }

    /// Second step: verify duplicates while the map is already on screen.
    fn find_duplicates(&mut self, shared: Arc<Shared>, candidates: BTreeMap<u64, Vec<PathBuf>>, cx: &mut Context<Self>) {
        if candidates.is_empty() {
            self.job = None;
            return;
        }
        let work = cx.background_executor().spawn({
            let shared = shared.clone();
            async move { job::duplicates(candidates, &shared) }
        });
        let watched = shared.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let running = this
                    .update(cx, |this, cx| {
                        let mine = this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &watched));
                        if mine && let Some((a, b)) = watched.live.lock().unwrap().verify {
                            this.progress(miga_platform::Progress::Value(a as u64, b as u64));
                            this.status = format!("{}     |     Buscando duplicados · {a} de {b}", this.base_status).into();
                            cx.notify();
                        }
                        mine
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let groups = work.await;
            let _ = this.update(cx, |this, cx| {
                if !this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &shared)) {
                    return;
                }
                this.job = None;
                this.progress(miga_platform::Progress::None);
                let (Some(groups), Some(map)) = (groups, this.map.as_mut()) else { return };
                let found = map.apply_duplicates(&groups);
                let dup = if found > 0 { format!("{} grupos de duplicados", map.groups.len()) } else { "Sin duplicados".into() };
                this.status = format!("{}     |     {dup}", this.base_status).into();
                if found > 0 {
                    map.propagate(&this.decisions.safe_files);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.status = "Análisis cancelado".into();
        self.screen = if self.map.is_some() { Screen::Map } else { Screen::Welcome };
        self.progress(miga_platform::Progress::None);
        cx.notify();
    }

    /// Shows `folder` (or the root) on the map.
    pub fn show_map(&mut self, folder: Option<NodeId>, cx: &mut Context<Self>) {
        let Some(map) = &self.map else { return };
        let folder = folder.or(map.root_id);
        if self.current != folder {
            self.layout = None;
            self.selected = folder;
            self.suggest_page = 0;
        }
        self.current = folder;
        self.menu = None;
        self.screen = Screen::Map;
        cx.notify();
    }

    /// Backspace: up one level, never above the scanned root.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let (Some(map), Some(current)) = (&self.map, self.current) else { return };
        if let Some(parent) = map.parent(current) {
            self.show_map(Some(parent), cx);
            self.selected = Some(current);
        }
    }

    /// Opens the parent of `id` and selects it (from "Lo más grande dentro").
    pub fn reveal(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let parent = self.map.as_ref().and_then(|m| m.parent(id));
        self.show_map(parent, cx);
        self.selected = Some(id);
    }
}

impl Render for Miga {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let body = match self.screen {
            Screen::Welcome => crate::welcome::render(self, cx).into_any_element(),
            Screen::Scanning => crate::progress::render(self, window, cx).into_any_element(),
            Screen::Map => crate::workspace::render(self, window, cx).into_any_element(),
        };
        let header = crate::header::render(self, cx).into_any_element();
        let viewer = crate::viewer::render(self, cx);
        div()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let key = e.keystroke.key.as_str();
                if this.screen != Screen::Map {
                    return;
                }
                if this.viewer.is_some() {
                    this.viewer_key(key, cx);
                    return;
                }
                if this.dialog.is_some() {
                    // Cancelar is the default button, so Enter cancels too.
                    if matches!(key, "escape" | "enter") {
                        this.close_dialog(cx);
                    }
                    return;
                }
                match key {
                    "backspace" => this.go_up(cx),
                    "escape" => {
                        this.menu = None;
                        cx.notify();
                    }
                    "enter" => {
                        if let (Some(map), Some(sel)) = (&this.map, this.selected)
                            && map.nodes[sel].dir
                            && Some(sel) != this.current
                        {
                            this.show_map(Some(sel), cx);
                        }
                    }
                    _ => {}
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(c.surface)
            .text_color(c.ink)
            .font_family(TEXT_FONT)
            .text_size(px(13.))
            .child(header)
            .child(div().flex_1().min_h_0().child(body))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .px(px(16.))
                    .py(px(5.))
                    .bg(c.panel)
                    .border_t_1()
                    .border_color(c.line)
                    .text_color(c.muted)
                    .text_size(px(12.))
                    .child(div().flex_1().min_w_0().truncate().child(self.status.clone()))
                    .child("Papelera de Windows"),
            )
            .children(viewer)
    }
}

/// A Segoe MDL2 glyph.
pub fn icon(glyph: char, size: f32) -> gpui::Div {
    div().font_family(ICON_FONT).text_size(px(size)).child(glyph.to_string())
}

/// Bold label helper.
pub fn strong(text: impl Into<SharedString>, size: f32) -> gpui::Div {
    div().font_weight(FontWeight::SEMIBOLD).text_size(px(size)).child(text.into())
}

/// Context of the root view, as every screen's render function takes it.
pub type Cx<'a> = Context<'a, Miga>;
