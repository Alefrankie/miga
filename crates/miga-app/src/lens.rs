//! Ways of looking at the map: what can go, what has grown, how old things are, how to free
//! a given amount, what was moved, and the search. A bar above the map chooses, and each one
//! has its own strip below it.

use crate::{
    app::{Cx, Miga, icon, strong},
    format,
    history::{self, Before},
    need::{self, Candidate},
    search::{self, Found},
    store::{self, Moved},
    theme::Palette,
};
use gpui::{
    App, Bounds, ElementInputHandler, EntityInputHandler, FocusHandle, Hsla, IntoElement, KeyDownEvent, Pixels, ScrollStrategy, SharedString, Size, UTF16Selection,
    UniformListScrollHandle, Window, canvas, div, prelude::*, px, uniform_list,
};
use miga_model::{Map, NodeId};
use std::{cell::{Cell, RefCell}, collections::HashSet, ops::Range, rc::Rc, time::SystemTime};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lens {
    Verdict,
    Growth,
    Age,
    Need,
    Moved,
}

const LENSES: [(Lens, &str); 5] = [
    (Lens::Verdict, "Qué quitar"),
    (Lens::Growth, "Qué ha crecido"),
    (Lens::Age, "Antigüedad"),
    (Lens::Need, "Necesito espacio"),
    (Lens::Moved, "Lo que moviste"),
];

/// What identifies a state of the map, to know when something worked out from it is stale.
type Key = (usize, u64, usize);

fn key(map: &Map) -> Key {
    (map.nodes.as_ptr() as usize, map.root_id.map_or(0, |r| map.nodes[r].bytes), map.groups.len())
}

/// The state of the bar and its strips.
pub struct View {
    pub kind: Lens,
    pub query: String,
    /// Focus of the search field.
    pub focus: FocusHandle,
    found: Option<(Key, Found)>,
    /// How much space is wanted.
    target: u64,
    /// What to move to get it, and every folder on the way to it.
    plan: Option<(Key, Vec<Candidate>, HashSet<NodeId>)>,
    pub before: Option<Before>,
    /// Bytes unchanged for a year in a folder, once worked out.
    quiet: RefCell<Option<(Key, NodeId, u64)>>,
    pub moved: Vec<Moved>,
    /// How many of `moved` the last move took, while its notice is on screen.
    pub just_moved: usize,
    /// Which of `moved` are still in the Recycle Bin, once known.
    pub in_bin: Option<HashSet<(String, i64)>>,
    pub restoring: bool,
    /// The list of `moved`: its focus, the row the keyboard is on, and how far it is scrolled.
    list: FocusHandle,
    row: usize,
    scroll: UniformListScrollHandle,
    /// Size of the strip, measured during paint.
    pub strip: Rc<Cell<Size<Pixels>>>,
}

/// How a tile looks through a lens.
pub struct Look {
    pub fill: Hsla,
    pub ink: Hsla,
    /// What to say in place of its share, such as when it last changed.
    pub note: Option<String>,
}

const GIB: u64 = 1 << 30;
const YEAR: u16 = 365;

/// Upper limit in days of each age band but the last, and its name.
const BANDS: [(u16, &str); 4] = [(31, "Este mes"), (YEAR, "Este año"), (3 * YEAR, "Más de 1 año"), (u16::MAX, "Más de 3 años")];

fn band(days: u16) -> usize {
    BANDS.iter().position(|b| days < b.0).unwrap_or(BANDS.len() - 1)
}

/// How long ago the last change was.
fn ago(days: u16) -> String {
    let say = |n: u16, one, many| format!("hace {}", format::plural(n.into(), one, many));
    match days {
        0 => "hoy".into(),
        1..31 => say(days, "día", "días"),
        31..YEAR => say(days / 30, "mes", "meses"),
        _ => say(days / YEAR, "año", "años"),
    }
}

fn today() -> u16 {
    miga_scan::day(SystemTime::now())
}

/// `+1,2 GiB` or `−300 MiB`.
fn change(n: i64) -> String {
    format!("{}{}", if n < 0 { '−' } else { '+' }, format::size(n.unsigned_abs()))
}

/// Bytes in `folder` whose file has not changed since `limit`. A folder nothing in which has
/// changed counts whole, without looking inside.
fn quiet(map: &Map, folder: NodeId, limit: u16) -> u64 {
    let (mut bytes, mut stack) = (0, vec![folder]);
    while let Some(id) = stack.pop() {
        match &map.nodes[id] {
            n if n.modified == 0 => stack.extend(map.kids(id)),
            n if n.modified <= limit => bytes += n.bytes,
            _ => stack.extend(map.kids(id)),
        }
    }
    bytes
}

impl View {
    pub fn new(cx: &mut App) -> View {
        View {
            kind: Lens::Verdict,
            query: String::new(),
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
            found: None,
            target: 20 * GIB,
            plan: None,
            before: None,
            quiet: RefCell::default(),
            moved: store::moved(),
            just_moved: 0,
            in_bin: None,
            restoring: false,
            list: cx.focus_handle().tab_stop(true).tab_index(0),
            row: 0,
            scroll: UniformListScrollHandle::new(),
            strip: Rc::default(),
        }
    }

    /// Forgets what was worked out from a map that is going away.
    pub fn reset(&mut self) {
        self.stale();
        self.query.clear();
    }

    /// The same, when the map is replaced by a newer one of the same folder.
    pub fn stale(&mut self) {
        (self.found, self.plan, self.quiet) = (None, None, RefCell::default());
    }

    fn searching(&self) -> Option<&Found> {
        self.found.as_ref().map(|(_, f)| f)
    }

    /// How much of the bottom the strip takes from the map. A long list goes over it instead.
    pub fn below(&self) -> Pixels {
        let own = self.searching().is_some() || self.just_moved > 0 || self.kind != Lens::Verdict;
        px(if own { (f32::from(self.strip.get().height) + 28.).clamp(84., 160.) } else { 84. })
    }

    /// Whether the tiles keep the colors the header explains.
    pub fn verdict_colors(&self) -> bool {
        self.searching().is_some() || !matches!(self.kind, Lens::Growth | Lens::Age)
    }

    /// How `id` looks, when not as usual.
    pub fn look(&self, map: &Map, id: NodeId, c: Palette) -> Option<Look> {
        let aside = Look { fill: c.hover, ink: c.muted, note: None };
        if let Some(found) = self.searching() {
            return match found.hits(id) {
                None => Some(aside),
                Some(_) => None,
            };
        }
        match self.kind {
            Lens::Growth => {
                let change_ = self.before.as_ref()?.change(map, id);
                let note = (change_ != 0).then(|| change(change_));
                Some(if change_ > 0 { Look { fill: c.review, ink: c.tile_ink, note } } else { Look { note, ..aside } })
            }
            Lens::Age => {
                let modified = map.nodes[id].modified;
                if modified == 0 {
                    return Some(Look { note: Some("sin fecha".into()), ..aside });
                }
                let days = today().saturating_sub(modified);
                let (fill, ink) = c.age(band(days));
                Some(Look { fill, ink, note: Some(ago(days)) })
            }
            Lens::Need => {
                let (_, plan, way) = self.plan.as_ref()?;
                let inside = || std::iter::successors(Some(id), |&i| map.parent(i)).any(|i| plan.iter().any(|p| p.id == i));
                (!way.contains(&id) && !inside()).then_some(aside)
            }
            _ => None,
        }
    }
}

impl Miga {
    pub fn set_lens(&mut self, kind: Lens, cx: &mut Cx) {
        self.lens.kind = kind;
        self.lens.query.clear();
        self.lens.just_moved = 0;
        if kind == Lens::Moved {
            self.lens.in_bin = None;
            self.check_bin(cx);
        }
        cx.notify();
    }

    /// Works out again what the map on screen made stale. Called before drawing it.
    pub fn refresh_lens(&mut self) {
        let Some(map) = &self.map else { return };
        let (now, lens) = (key(map), &mut self.lens);
        if lens.query.trim().is_empty() {
            lens.found = None;
        } else if lens.found.as_ref().is_none_or(|(k, _)| *k != now) {
            lens.found = search::find(map, &lens.query).map(|f| (now, f));
        }
        if lens.kind != Lens::Need {
            lens.plan = None;
        } else if lens.plan.as_ref().is_none_or(|p| p.0 != now) {
            let chosen = need::choose(need::options(map, &self.decisions), lens.target);
            let way = chosen.iter().flat_map(|p| std::iter::successors(Some(p.id), |&i| map.parent(i))).collect();
            lens.plan = Some((now, chosen, way));
        }
    }

    fn set_query(&mut self, query: String, cx: &mut Cx) {
        self.lens.query = query;
        self.lens.found = None;
        cx.notify();
    }

    fn search_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        let k = &e.keystroke;
        let mut query = self.lens.query.clone();
        match k.key.as_str() {
            "backspace" if k.modifiers.control => query.clear(),
            "backspace" => {
                query.pop();
            }
            "escape" => {
                query.clear();
                window.focus(&self.focus);
            }
            "enter" => {
                if let Some(id) = self.lens.searching().and_then(|f| f.ids.first().copied()) {
                    self.reveal(id, cx);
                    window.focus(&self.focus);
                }
            }
            "v" if k.modifiers.control => {
                let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                query.extend(text.chars().filter(|c| !c.is_control()).take(200));
            }
            _ => return,
        }
        cx.stop_propagation();
        if query != self.lens.query {
            self.set_query(query, cx);
        }
    }
}

/// Text typed in the search field. The caret is always at the end.
impl EntityInputHandler for Miga {
    fn text_for_range(&mut self, range: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Cx) -> Option<String> {
        let units: Vec<u16> = self.lens.query.encode_utf16().collect();
        units.get(range).map(String::from_utf16_lossy)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Cx) -> Option<UTF16Selection> {
        let end = self.lens.query.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Cx) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Cx) {}

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Cx) {
        let typed: String = text.chars().filter(|c| !c.is_control()).collect();
        if !typed.is_empty() {
            self.set_query(self.lens.query.clone() + &typed, cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, _: &str, _: Option<Range<usize>>, _: &mut Window, _: &mut Cx) {}

    fn bounds_for_range(&mut self, _: Range<usize>, field: Bounds<Pixels>, _: &mut Window, _: &mut Cx) -> Option<Bounds<Pixels>> {
        Some(field)
    }

    fn character_index_for_point(&mut self, _: gpui::Point<Pixels>, _: &mut Window, _: &mut Cx) -> Option<usize> {
        None
    }
}

/// The bar above the map.
pub fn bar(this: &Miga, window: &Window, cx: &mut Cx) -> gpui::AnyElement {
    let c = this.colors;
    let searching = !this.lens.query.is_empty();
    let lenses = LENSES.iter().enumerate().map(|(i, &(kind, label))| {
        let on = this.lens.kind == kind && !searching;
        div()
            .id(("lens", i))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .border_2()
            .border_color(gpui::transparent_black())
            .whitespace_nowrap()
            .cursor_pointer()
            .text_color(if on { c.ink } else { c.muted })
            .when(on, |d| d.bg(c.panel).border_color(c.line).font_weight(gpui::FontWeight::SEMIBOLD))
            .when(!on, |d| d.hover(|s| s.bg(c.hover)))
            .tab_index(0)
            .focus(|s| s.border_color(c.accent))
            .on_click(cx.listener(move |this, _, _, cx| this.set_lens(kind, cx)))
            .child(label)
    });
    let (focus, view) = (this.lens.focus.clone(), cx.entity());
    let typing = this.lens.focus.is_focused(window);
    let text = if searching { SharedString::from(this.lens.query.clone()) } else { "Buscar".into() };
    let caret = || div().w(px(1.5)).h(px(16.)).flex_none().when(typing, |d| d.bg(c.ink));
    let field = div()
        .id("search")
        .relative()
        .flex_1()
        .min_w(px(130.))
        .max_w(px(280.))
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(10.))
        .h(px(30.))
        .rounded(px(8.))
        .bg(c.panel)
        .border_2()
        .border_color(if typing { c.accent } else { c.line })
        .cursor_text()
        .track_focus(&this.lens.focus)
        .on_key_down(cx.listener(Miga::search_key))
        // Once inside, the hint would only cover what is being typed.
        .when(!typing, |d| d.tooltip(crate::tooltip::text("Buscar por nombre en todo el análisis (Ctrl+F)", c)))
        .child(icon('\u{E721}', 12.).text_color(c.muted))
        // A long query shows its end, where one types.
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .overflow_hidden()
                .when(!searching, |d| d.child(caret()))
                .child(div().whitespace_nowrap().text_color(if searching { c.ink } else { c.muted }).child(text))
                .when(searching, |d| d.child(caret())),
        )
        .when(searching, |d| {
            d.child(
                div()
                    .id("search-clear")
                    .size(px(20.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hover))
                    .tooltip(crate::tooltip::text("Borrar la búsqueda", c))
                    .on_click(cx.listener(|this, _, _, cx| this.set_query(String::new(), cx)))
                    .child(icon('\u{E711}', 9.)),
            )
        })
        .child(canvas(|_, _, _| {}, move |bounds, (), window, cx| window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx)).absolute().size_full());
    div().flex().items_center().gap(px(2.)).children(lenses).child(div().flex_1().min_w(px(8.))).child(field).into_any_element()
}

/// The strip of the lens in use, or `None` when it is the suggestions' turn.
pub fn strip(this: &Miga, cx: &mut Cx) -> Option<gpui::AnyElement> {
    let (map, cur) = (this.map.as_ref()?, this.current?);
    let c = this.colors;
    let (title, rest) = if let Some(found) = this.lens.searching() {
        found_strip(this, map, found, cx)
    } else if this.lens.just_moved > 0 {
        notice(this, cx)
    } else {
        match this.lens.kind {
            Lens::Verdict => return None,
            Lens::Growth => growth(this, map, cur, cx),
            Lens::Age => age(this, map, cur),
            Lens::Need => plan(this, map, cx),
            Lens::Moved => moved(this, cx),
        }
    };
    let strip = div().relative().child(crate::progress::measure(this.lens.strip.clone())).occlude().flex().flex_col().gap(px(10.)).px(px(16.)).py(px(12.)).min_h(px(56.)).justify_center();
    Some(strip.rounded(px(16.)).bg(c.panel).border_1().border_color(c.line).shadow_lg().child(title).children(rest).into_any_element())
}

/// First row of a strip, and what goes below it.
type Rows = (gpui::Div, Option<gpui::AnyElement>);

fn row() -> gpui::Div {
    div().flex().items_center().gap(px(10.))
}

fn say(text: impl Into<SharedString>, c: Palette) -> gpui::Div {
    div().text_color(c.muted).child(text.into())
}

/// A button for one item, which shows it on the map.
fn chip(map: &Map, id: NodeId, text: String, c: Palette, cx: &mut Cx) -> gpui::Stateful<gpui::Div> {
    let name = &map.nodes[id].name;
    let short = if name.chars().count() <= 26 { name.to_string() } else { format!("{}…", name.chars().take(24).collect::<String>()) };
    div()
        .id(("found", id))
        .flex_none()
        .px(px(12.))
        .py(px(6.))
        .rounded(px(17.))
        .bg(c.surface)
        .border_2()
        .border_color(c.line)
        .cursor_pointer()
        .whitespace_nowrap()
        .hover(|s| s.bg(c.hover))
        .tab_index(0)
        .focus(|s| s.border_color(c.accent))
        .tooltip(crate::tooltip::text(map.path(id), c))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.reveal(id, cx);
            window.focus(&this.focus);
        }))
        .child(format!("{short} · {text}"))
}

/// Chips on as many lines as they need, up to a height.
fn chips(id: &'static str, list: Vec<gpui::Stateful<gpui::Div>>) -> Option<gpui::AnyElement> {
    (!list.is_empty()).then(|| div().id(id).flex().flex_wrap().gap(px(8.)).max_h(px(80.)).overflow_y_scroll().children(list).into_any_element())
}

/// How many chips at most.
const CHIPS: usize = 24;

fn found_strip(this: &Miga, map: &Map, found: &Found, cx: &mut Cx) -> Rows {
    let c = this.colors;
    if found.ids.is_empty() {
        return (row().child(say(format!("Nada se llama «{}» en este análisis.", this.lens.query.trim()), c)), None);
    }
    let count = format::plural(found.ids.len() as u64, "resultado", "resultados");
    let title = row()
        .child(strong(format!("{count} · {}", format::size(found.bytes)), 14.))
        .when(found.ids.len() > CHIPS, |d| d.child(say(format!("Los {CHIPS} más grandes:"), c)));
    let list = found.ids.iter().take(CHIPS).map(|&id| chip(map, id, format::size(map.nodes[id].bytes), c, cx)).collect();
    (title, chips("found-list", list))
}

fn growth(this: &Miga, map: &Map, cur: NodeId, cx: &mut Cx) -> Rows {
    let c = this.colors;
    let Some(before) = &this.lens.before else {
        return (row().child(say("Miga acaba de apuntar los tamaños de esta carpeta. Cuando la analices otra vez, aquí verás qué ha crecido.", c)), None);
    };
    let grown = before.grown(map, cur);
    let since = format::when(before.when, chrono::Local::now());
    let total = before.change(map, cur);
    let text = if total == 0 { format!("{} ocupa lo mismo", map.nodes[cur].name) } else { format!("{} en {}", change(total), map.nodes[cur].name) };
    let title = row()
        .child(strong(text, 14.))
        .child(say(format!("Desde: {since}"), c).flex_1())
        .child(
            crate::inspector::button("forget", "Olvidar tamaños", false, c)
                .tooltip(crate::tooltip::text("Borra de tu equipo los tamaños apuntados de todas las carpetas", c))
                .on_click(cx.listener(|this, _, _, cx| {
                    history::forget();
                    this.lens.before = None;
                    this.status = "Tamaños apuntados borrados".into();
                    cx.notify();
                })),
        );
    let list = grown.iter().take(CHIPS).map(|&(id, grew)| chip(map, id, change(grew as i64), c, cx)).collect();
    (title, chips("grown-list", list))
}

fn age(this: &Miga, map: &Map, cur: NodeId) -> Rows {
    let c = this.colors;
    let now = key(map);
    let known = this.lens.quiet.borrow().filter(|q| (q.0, q.1) == (now, cur)).map(|q| q.2);
    let bytes = known.unwrap_or_else(|| quiet(map, cur, today().saturating_sub(YEAR)));
    *this.lens.quiet.borrow_mut() = Some((now, cur, bytes));
    let text = if bytes == 0 { "Todo ha cambiado en el último año".into() } else { format!("{} sin cambios desde hace más de un año", format::size(bytes)) };
    let legend = BANDS.iter().enumerate().map(|(i, b)| {
        let swatch = div().size(px(12.)).rounded(px(3.)).border_1().border_color(c.overlay_edge).bg(c.age(i).0);
        div().flex().items_center().gap(px(6.)).whitespace_nowrap().child(swatch).child(say(b.1, c).text_size(px(12.)))
    });
    let title = row().child(strong(text, 14.).flex_1().min_w_0()).child(div().flex().gap(px(14.)).children(legend));
    (title, Some(say("Viejo no quiere decir inútil: mira qué es antes de quitarlo.", c).text_size(px(12.)).into_any_element()))
}

fn plan(this: &Miga, map: &Map, cx: &mut Cx) -> Rows {
    let c = this.colors;
    let amounts = [5, 10, 20, 50, 100].map(|n: u64| {
        let on = this.lens.target == n * GIB;
        div()
            .id(("amount", n as usize))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(17.))
            .border_2()
            .border_color(if on { c.accent } else { c.line })
            .when(on, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .cursor_pointer()
            .hover(|s| s.bg(c.hover))
            .tab_index(0)
            .focus(|s| s.border_color(c.ink))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.lens.target = n * GIB;
                this.lens.plan = None;
                cx.notify();
            }))
            .child(format!("{n} GiB"))
    });
    let empty = vec![];
    let list = this.lens.plan.as_ref().map_or(&empty, |p| &p.1);
    let total: u64 = list.iter().map(|p| p.bytes).sum();
    let things = format::plural(list.len() as u64, "elemento", "elementos");
    let text = match total {
        0 => "No encuentro nada que puedas quitar con tranquilidad.".to_string(),
        n if n >= this.lens.target => format!("Con {things} liberas {}", format::size(n)),
        n => format!("Solo encuentro {} que puedas quitar con tranquilidad", format::size(n)),
    };
    let waiting: Vec<NodeId> =
        list.iter().map(|p| p.id).filter(|&id| crate::state::map_state(map, id, &this.decisions) != crate::state::State::Safe).collect();
    let title = row()
        .child(strong("Necesito", 14.))
        .child(div().flex().gap(px(6.)).children(amounts))
        .child(say(text, c).flex_1().min_w_0())
        .when(!waiting.is_empty() && this.editable(), |d| {
            let label = if waiting.len() == 1 { "Marcarlo" } else { "Marcarlos" };
            d.child(crate::inspector::button("confirm-plan", label, true, c).on_click(cx.listener(move |this, _, _, cx| this.confirm_these(&waiting, cx))))
        });
    let rows = list.iter().take(CHIPS).map(|p| chip(map, p.id, format!("{} · {}", format::size(p.bytes), p.reason.text()), c, cx)).collect();
    let more = list.len().saturating_sub(CHIPS);
    let hint = format!(
        "{}Marcar no mueve nada todavía. El espacio se libera cuando vacías la Papelera de Windows.",
        if more > 0 { format!("Y {} más. ", format::count(more as u64)) } else { String::new() }
    );
    let below = (total > 0).then(|| div().flex().flex_col().gap(px(8.)).children(chips("plan-list", rows)).child(say(hint, c).text_size(px(12.))).into_any_element());
    (title, below)
}

/// Right after a move.
fn notice(this: &Miga, cx: &mut Cx) -> Rows {
    let c = this.colors;
    let count = this.lens.just_moved;
    let bytes: u64 = this.lens.moved.iter().take(count).map(|m| m.bytes).sum();
    let what = match this.lens.moved.first() {
        Some(m) if count == 1 => miga_model::rules::name(&m.path).to_string(),
        _ => format::plural(count as u64, "elemento", "elementos"),
    };
    let ready = this.editable() && !this.lens.restoring;
    let title = row()
        .child(strong(format!("Movido a la Papelera · {}", format::size(bytes)), 14.).whitespace_nowrap())
        .child(crate::tooltip::lines(say(what, c).flex_1().min_w_0(), 1))
        .child(
            crate::inspector::button("undo", "Deshacer", false, c)
                .when(!ready, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| this.undo_last(count, cx))),
        )
        .child(
            div()
                .id("notice-close")
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .border_2()
                .border_color(gpui::transparent_black())
                .tab_index(0)
                .focus(|s| s.border_color(c.accent))
                .cursor_pointer()
                .hover(|s| s.bg(c.hover))
                .tooltip(crate::tooltip::text("Cerrar el aviso", c))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lens.just_moved = 0;
                    cx.notify();
                }))
                .child(icon('\u{E711}', 10.)),
        );
    (title, None)
}

fn moved(this: &Miga, cx: &mut Cx) -> Rows {
    let c = this.colors;
    if this.lens.moved.is_empty() {
        return (row().child(say("Aquí verás lo que muevas a la Papelera, y podrás devolverlo a su sitio.", c)), None);
    }
    // Only the rows in view are built: one move can take thousands.
    let count = this.lens.moved.len();
    let rows = uniform_list("moved-rows", count, cx.processor(|this: &mut Miga, range: Range<usize>, window, cx| {
        let on = this.lens.list.is_focused(window).then_some(this.lens.row);
        range.map(|i| moved_row(this, i, on == Some(i), cx)).collect()
    }))
    .track_scroll(this.lens.scroll.clone())
    .h(px(ROW * count.min(5) as f32));
    let list = div().id("moved-list").track_focus(&this.lens.list).on_key_down(cx.listener(Miga::moved_key)).child(rows);
    let title = row().child(strong("Lo que moviste a la Papelera", 14.)).child(say("Mientras siga allí, puedes devolverlo a su sitio.", c));
    (title, Some(list.into_any_element()))
}

/// Height of a row of what was moved.
const ROW: f32 = 46.;

fn moved_row(this: &Miga, i: usize, on: bool, cx: &mut Cx) -> gpui::AnyElement {
    let c = this.colors;
    let m = &this.lens.moved[i];
    let there = this.lens.in_bin.as_ref().map(|b| b.contains(&crate::undo::ticket(m)));
    let ready = this.editable() && !this.lens.restoring;
    let end = match there {
        Some(true) => {
            let one = m.clone();
            // The keyboard reaches it through the list.
            crate::inspector::button(("back", i), "Devolver", false, c)
                .tab_stop(false)
                .when(!ready, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| this.put_back(vec![one.clone()], cx)))
                .into_any_element()
        }
        Some(false) => say("Ya no está en la Papelera", c).into_any_element(),
        None => say("Comprobando…", c).into_any_element(),
    };
    div()
        .id(("moved", i))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(6.))
        .h(px(ROW))
        .w_full()
        .rounded(px(8.))
        .border_2()
        .border_color(if on { c.accent } else { gpui::transparent_black() })
        .tooltip(crate::tooltip::text(m.path.clone(), c))
        .child(crate::tooltip::lines(div().flex_1().min_w_0(), 1).child(miga_model::rules::name(&m.path).to_string()))
        .child(say(format::when(m.when, chrono::Local::now()), c).text_size(px(12.)))
        .child(strong(format::size(m.bytes), 13.).min_w(px(80.)).text_right())
        .child(div().min_w(px(160.)).flex().justify_end().child(end))
        .into_any_element()
}

impl Miga {
    /// Up and Down choose a row of what was moved, and Enter or Space put it back.
    fn moved_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Cx) {
        let last = self.lens.moved.len().saturating_sub(1);
        let row = self.lens.row.min(last);
        self.lens.row = match e.keystroke.key.as_str() {
            "up" => row.saturating_sub(1),
            "down" => (row + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                let one = self.lens.moved.get(row).filter(|m| self.lens.in_bin.as_ref().is_some_and(|b| b.contains(&crate::undo::ticket(m)))).cloned();
                self.put_back(one.into_iter().collect(), cx);
                row
            }
            _ => return,
        };
        self.lens.scroll.scroll_to_item(self.lens.row, ScrollStrategy::Center);
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miga_model::{Context, Listing};

    #[test]
    fn ages_in_words_and_bands() {
        assert_eq!(ago(0), "hoy");
        assert_eq!(ago(1), "hace 1 día");
        assert_eq!(ago(364), "hace 12 meses");
        assert_eq!(ago(800), "hace 2 años");
        assert_eq!([0, 31, 365, 1094, 1095, 9999].map(band), [0, 1, 2, 2, 3, 3]);
    }

    #[test]
    fn what_nobody_touched_adds_up() {
        let mut l = Listing::default();
        let files = |list: &[(u64, &str)]| list.iter().map(|&(n, p)| (n, p.into())).collect::<Vec<_>>();
        l.add(std::path::Path::new("C:\\r"), false, &files(&[(1, "C:\\r\\nuevo"), (2, "C:\\r\\viejo"), (4, "C:\\r\\sin fecha")]), &[900, 100, 0]);
        l.add(std::path::Path::new("C:\\r\\d"), false, &files(&[(8, "C:\\r\\d\\a"), (16, "C:\\r\\d\\b")]), &[90, 80]);
        let map = Map::from_listing(l, "C:\\r", &Context::default(), 0, 0);
        assert_eq!(map.nodes[map.get("C:\\r\\d").unwrap()].modified, 90, "a folder is as recent as its latest file");
        assert_eq!(quiet(&map, map.root_id.unwrap(), 100), 2 + 8 + 16);
    }
}
