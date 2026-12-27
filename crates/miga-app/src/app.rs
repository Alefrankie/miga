//! The window's root view: screens, header, status bar and the scan flow.

use crate::{
    job::Shared,
    state::Decisions,
    store,
    system::{self, Drive, Place},
    theme::{ICON_FONT, Palette, TEXT_FONT},
};
use gpui::{
    Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, Pixels, Point, SharedString, Size, Window, div,
    prelude::*, px,
};
use miga_model::{Map, NodeId, layout::Split};
use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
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
    pub inspector_hidden: bool,
    pub dragging: Option<Point<Pixels>>,
    pub suggest_open: bool,
    pub suggest_page: usize,
    /// How the map is being looked at.
    pub lens: crate::lens::View,
    /// Right-click menu: node and where it opened.
    pub menu: Option<(NodeId, Point<Pixels>)>,
    /// Recycle Bin confirmation on screen.
    pub dialog: Option<crate::moving::Dialog>,
    /// Move to the Recycle Bin in progress.
    pub recycle: Option<Arc<crate::recycle::Job>>,
    /// When the map was last pruned, so tiles glide into the freed space.
    pub prune_started: Option<std::time::Instant>,
    pub map_tweens: crate::anim::Tweens<NodeId>,
    /// Silent rescan: folder to return to, and what to say before the status.
    pub rescanning: Option<(Option<String>, String)>,
    /// The rescan follows something Miga did, not the user asking for a fresh look.
    pub after_move: bool,
    /// When the map on screen was made.
    pub analysed: chrono::DateTime<chrono::Local>,
    /// Marks of the map before a rescan, waiting for what they need to hold on the new one.
    pub carried: crate::state::Carried,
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
    /// Inspector facts of the current selection (see `inspector::Facts`).
    pub facts: std::cell::RefCell<Option<crate::inspector::Facts>>,
    /// Status line after the map, without the duplicates part.
    pub(crate) base_status: String,
}

impl Miga {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Miga {
        let dark = store::theme()
            .unwrap_or_else(|| matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark));
        let focus = cx.focus_handle();
        window.focus(&focus);
        // A focused control that goes away, such as the button of something just moved, gives the
        // keyboard back to the map.
        cx.on_focus_lost(window, |this, window, _| window.focus(&this.focus)).detach();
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
            inspector_hidden: false,
            dragging: None,
            suggest_open: false,
            suggest_page: 0,
            lens: crate::lens::View::new(cx),
            menu: None,
            dialog: None,
            recycle: None,
            prune_started: None,
            map_tweens: crate::anim::Tweens::new(Duration::from_millis(580), Duration::from_millis(460)),
            rescanning: None,
            after_move: false,
            analysed: chrono::Local::now(),
            carried: Default::default(),
            viewer: None,
            grip_focus: cx.focus_handle(),
            usage_owners: HashMap::new(),
            thumbs: HashMap::new(),
            taskbar: hwnd.and_then(miga_platform::Taskbar::new),
            hwnd,
            facts: Default::default(),
            base_status: String::new(),
        }
    }

    /// A map is on screen and no walk is running, so confirmations are allowed.
    pub fn editable(&self) -> bool {
        self.map.is_some() && self.screen == Screen::Map && self.recycle.is_none() && self.rescanning.is_none() && self.dialog.is_none() && !self.lens.restoring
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
        self.dialog = None;
        self.screen = Screen::Welcome;
        self.drives = system::drives();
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
        self.dialog = None;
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
        let header = crate::header::render(self, window, cx).into_any_element();
        let viewer = crate::viewer::render(self, cx);
        div()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let key = e.keystroke.key.as_str();
                if this.screen != Screen::Map {
                    return;
                }
                if this.viewer.is_some() {
                    this.viewer_key(key, cx);
                    return;
                }
                if this.dialog.is_some() {
                    this.dialog_key(&e.keystroke, window, cx);
                    return;
                }
                // Keys of a focused control are its own.
                if !this.map_keys(window) {
                    if key == "escape" {
                        window.focus(&this.focus);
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
            // The mouse goes on to the map: a click leaves the keyboard there and not on the
            // button it pressed. What the click opens takes the focus afterwards.
            .capture_any_mouse_up(cx.listener(|this, _, window, _| {
                let own = this.lens.focus.is_focused(window) || this.grip_focus.is_focused(window);
                if this.screen == Screen::Map && this.dialog.is_none() && !own {
                    window.focus(&this.focus);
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
                    .gap(px(16.))
                    .px(px(16.))
                    .py(px(5.))
                    .bg(c.panel)
                    .border_t_1()
                    .border_color(c.line)
                    .text_color(c.muted)
                    .text_size(px(12.))
                    .child(crate::tooltip::lines(div().flex_1().min_w_0(), 1).child(self.status.clone()))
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
