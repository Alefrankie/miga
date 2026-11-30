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
    Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, PathPromptOptions, Pixels, SharedString, Size, Window,
    div, prelude::*, px,
};
use miga_model::{Map, NodeId, layout::Split};
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Scanning,
    Map,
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
    pub current: Option<NodeId>,
    pub selected: Option<NodeId>,
    pub layout: Option<Layout>,
    /// Size of the map area, measured during paint.
    pub map_size: Rc<Cell<Size<Pixels>>>,
    pub live_size: Rc<Cell<Size<Pixels>>>,
    pub live_tweens: crate::anim::Tweens<String>,
    /// Status line after the map, without the duplicates part.
    base_status: String,
}

impl Miga {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Miga {
        let dark = store::theme().unwrap_or_else(|| {
            matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark)
        });
        let focus = cx.focus_handle();
        window.focus(&focus);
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
            current: None,
            selected: None,
            layout: None,
            map_size: Rc::default(),
            live_size: Rc::default(),
            live_tweens: crate::anim::Tweens::new(Duration::from_millis(420), Duration::from_millis(300)),
            base_status: String::new(),
        }
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.dark = !self.dark;
        self.colors = Palette::new(self.dark);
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
            && self.job.is_none()
            && path.as_os_str().eq_ignore_ascii_case(root.as_os_str())
        {
            let root_id = map.get(&map.root);
            self.show_map(self.current.or(root_id), cx);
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
            old.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let shared = Shared::new();
        self.job = Some(shared.clone());
        self.scan_root = Some(root.clone());
        self.map = None;
        self.layout = None;
        self.selected = None;
        self.screen = Screen::Scanning;
        self.status = format!("  Analizando {}…", root.display()).into();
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
                let cancelled = shared.cancel.load(std::sync::atomic::Ordering::Relaxed);
                self.status = if cancelled { "Análisis cancelado".into() } else { format!("Error de análisis | {e}").into() };
                self.screen = if self.map.is_some() { Screen::Map } else { Screen::Welcome };
                cx.notify();
                return;
            }
        };
        let map = scanned.map;
        let root = map.get(&map.root);
        let bytes = root.map_or(0, |r| map.nodes[r].bytes);
        self.base_status = format!(
            "  Tamaño lógico · {}     |     {} errores de lectura     |     {} enlaces omitidos",
            format::size(bytes),
            map.warnings,
            map.links
        );
        self.status = self.base_status.clone().into();
        self.recents = store::remember(&map.root, bytes);
        self.map = Some(map);
        self.show_map(root, cx);
        self.find_duplicates(shared, scanned.candidates, cx);
    }

    /// Second step: verify duplicates while the map is already on screen.
    fn find_duplicates(&mut self, shared: Arc<Shared>, candidates: std::collections::BTreeMap<u64, Vec<PathBuf>>, cx: &mut Context<Self>) {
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
            let text = work.await;
            let _ = this.update(cx, |this, cx| {
                if !this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &shared)) {
                    return;
                }
                this.job = None;
                let (Some(text), Some(map)) = (text, this.map.as_mut()) else { return };
                let found = map.apply_duplicates(&text);
                let groups = map.copies.len();
                let dup = if found > 0 { format!("{groups} grupos de duplicados") } else { "Sin duplicados".into() };
                this.status = format!("{}     |     {dup}", this.base_status).into();
                if found > 0 {
                    map.propagate(&Default::default());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.status = "Análisis cancelado".into();
        self.screen = if self.map.is_some() { Screen::Map } else { Screen::Welcome };
        cx.notify();
    }

    /// Shows `folder` (or the root) on the map.
    pub fn show_map(&mut self, folder: Option<NodeId>, cx: &mut Context<Self>) {
        let Some(map) = &self.map else { return };
        let folder = folder.or_else(|| map.get(&map.root));
        if self.current != folder {
            self.layout = None;
            self.selected = folder;
        }
        self.current = folder;
        self.screen = Screen::Map;
        cx.notify();
    }

    /// Backspace: up one level, never above the scanned root.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let (Some(map), Some(current)) = (&self.map, self.current) else { return };
        if miga_model::rules::same(&map.nodes[current].path, &map.root) {
            return;
        }
        let parent = miga_model::rules::parent(&map.nodes[current].path).and_then(|p| map.get(p));
        if parent.is_some() {
            let child = self.current;
            self.show_map(parent, cx);
            self.selected = child;
        }
    }
}

impl Render for Miga {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let body = match self.screen {
            Screen::Welcome => crate::welcome::render(self, cx).into_any_element(),
            Screen::Scanning => crate::progress::render(self, window, cx).into_any_element(),
            Screen::Map => crate::treemap::render(self, window, cx).into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "backspace" && this.screen == Screen::Map {
                    this.go_up(cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(c.surface)
            .text_color(c.ink)
            .font_family(TEXT_FONT)
            .text_size(px(13.))
            .child(crate::header::render(self, cx))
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
