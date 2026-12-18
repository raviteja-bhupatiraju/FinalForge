//! `CommandPalette` (feature `command-palette`): VS Code's Ctrl+Shift+P
//! over a form.  Drop one on a form and its shortcut opens a search box
//! over everything the form can do: the actions of its action lists, the
//! leaf items of its main menu, and `Items` of the palette's own.
//!
//! Typing filters as you type, fuzzy matched and ranked by
//! `nucleo-matcher` (what the code editor's completion uses; [`rank`] is
//! the pure function), with the matched characters highlighted.  Keyboard
//! first: Up/Down, PgUp/PgDn, Ctrl+Home/Ctrl+End (Home/End too while the
//! query is empty) move the selection, Enter runs it, Esc closes; a click
//! runs a row, clicking away closes.  With an empty query the entries run
//! last come first (`RecentCount` of them; [`CommandPalette::recent`] and
//! [`CommandPalette::set_recent`] let a program keep them between runs).
//!
//! Running an entry closes the palette first, then executes the action
//! (after its `OnUpdate`: disabled actions show grayed and do not run),
//! clicks the menu item, or fires `OnExecute` for a custom item.
//!
//! The shortcut reaches the palette through a key hook of the
//! application ([`crate::appevents::add_short_cut_hook`]): after
//! `Application.OnShortCut` and the form's `OnShortCut`, before the
//! focused control.  Icons come by name from [`crate::iconhook`].

use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::actnlist::Action;
use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId, Operation};
use crate::controls::*;
use crate::event::Event;
use crate::forms::{Form, WindowCorners};
use crate::graphics::{Canvas, FillRule, round_rect_path};
use crate::messages::*;
use crate::stdctrls::Edit;
use crate::types::*;

// ---------------------------------------------------------------------------
// Ranking
// ---------------------------------------------------------------------------

/// One entry that matched a query: its index in the haystacks, the score
/// (higher is better; 0 for an empty query) and the matched character
/// positions (char indices, ascending).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    pub index: usize,
    pub score: u32,
    pub positions: Vec<u32>,
}

/// Ranks `haystacks` against `query`, best first: fuzzy (the characters
/// in order, not necessarily adjacent), case-insensitive, word starts and
/// prefixes preferred.  An empty query keeps every entry in order.  Ties
/// keep the haystacks' order.
pub fn rank(query: &str, haystacks: &[&str]) -> Vec<Ranked> {
    let query = query.trim();
    if query.is_empty() {
        return (0..haystacks.len())
            .map(|index| Ranked {
                index,
                score: 0,
                positions: Vec::new(),
            })
            .collect();
    }
    let mut cfg = Config::DEFAULT;
    cfg.prefer_prefix = true;
    cfg.ignore_case = true;
    let mut m = Matcher::new(cfg);
    let needle = query.to_lowercase();
    let (mut nbuf, mut hbuf) = (Vec::new(), Vec::new());
    let mut out: Vec<Ranked> = Vec::new();
    for (index, hay) in haystacks.iter().enumerate() {
        let mut positions = Vec::new();
        let Some(score) = m.fuzzy_indices(
            Utf32Str::new(hay, &mut hbuf),
            Utf32Str::new(&needle, &mut nbuf),
            &mut positions,
        ) else {
            continue;
        };
        positions.sort_unstable();
        positions.dedup();
        out.push(Ranked {
            index,
            score: u32::from(score),
            positions,
        });
    }
    out.sort_by(|a, b| b.score.cmp(&a.score).then(a.index.cmp(&b.index)));
    out
}

// ---------------------------------------------------------------------------
// Items and entries
// ---------------------------------------------------------------------------

/// One custom entry of a palette (`Items`).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandPaletteItem {
    pub caption: String,
    pub category: String,
    /// Shown right-aligned (`Ctrl+K Ctrl+T`); the palette does not bind it.
    pub short_cut_text: String,
    pub hint: String,
    pub icon_name: String,
    pub tag: i64,
    pub enabled: bool,
}

impl Default for CommandPaletteItem {
    fn default() -> Self {
        CommandPaletteItem {
            caption: String::new(),
            category: String::new(),
            short_cut_text: String::new(),
            hint: String::new(),
            icon_name: String::new(),
            tag: 0,
            enabled: true,
        }
    }
}

impl CollectionItem for CommandPaletteItem {
    fn display_name(&self) -> String {
        self.caption.clone()
    }
}

crate::published! {
    impl CommandPaletteItem {
        Caption: Str (caption);
        Category: Str (category);
        ShortCutText: Str (short_cut_text);
        Hint: Str (hint);
        IconName: Str (icon_name);
        Tag: Int (tag);
        Enabled: Bool (enabled);
    }
}

/// Where an entry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntrySource {
    Action(ComponentId),
    MenuItem(ComponentId),
    /// `Items[i]`.
    Item(usize),
}

/// One entry the palette offers.
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteEntry {
    pub source: EntrySource,
    /// What is shown and matched: `Category: Caption` for actions and
    /// items with a category, `File > Open` for menu items.
    pub label: String,
    /// The characters of `label` that are its category part (painted
    /// gray).
    pub prefix_chars: usize,
    pub short_cut: String,
    pub hint: String,
    pub icon_name: String,
    pub enabled: bool,
    /// What [`CommandPalette::recent`] remembers it by.
    pub key: String,
}

/// `&Open` -> `Open`, `&&` -> `&`.
fn strip_amp(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            if it.peek() == Some(&'&') {
                out.push('&');
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn with_category(category: &str, caption: &str) -> (String, usize) {
    if category.is_empty() {
        (caption.to_string(), 0)
    } else {
        let prefix = format!("{category}: ");
        let n = prefix.chars().count();
        (prefix + caption, n)
    }
}

/// `OnExecute` of a [`CommandPalette`]: the custom item run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaletteExecuteArgs {
    /// Its index in `Items`.
    pub index: i32,
    pub tag: i64,
    pub caption: String,
}

// ---------------------------------------------------------------------------
// The component
// ---------------------------------------------------------------------------

/// `CommandPalette`.
#[derive(Debug)]
pub struct CommandPalette {
    pub(crate) base: ComponentBase,
    short_cut: ShortCut,
    pub(crate) placeholder: String,
    pub(crate) include_actions: bool,
    pub(crate) include_menu: bool,
    items: Collection<CommandPaletteItem>,
    pub(crate) max_results: i32,
    pub(crate) recent_count: i32,
    pub(crate) width: i32,
    /// Keys of the entries run, most recent first.
    recent: Vec<String>,
    /// The entries of the open palette, and the ones matching the query
    /// (indices into `entries`, with positions).
    entries: Vec<PaletteEntry>,
    results: Vec<Ranked>,
    /// How many of `results` lead as recent entries.
    recent_shown: usize,
    query: String,
    popup: Option<ComponentId>,
    edit: Option<ComponentId>,
    list: Option<ComponentId>,
    /// Focused before the palette opened (gets it back).
    return_focus: Option<ComponentId>,
    pub on_execute: Event<PaletteExecuteArgs>,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for CommandPalette {
    fn default() -> Self {
        crate::appevents::add_short_cut_hook(short_cut_hook);
        CommandPalette {
            base: ComponentBase::default(),
            short_cut: ShortCut::new(
                VirtualKey::from_char('P'),
                ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
            ),
            placeholder: "Type a command...".into(),
            include_actions: true,
            include_menu: true,
            items: Collection::new(),
            max_results: 50,
            recent_count: 5,
            width: 520,
            recent: Vec::new(),
            entries: Vec::new(),
            results: Vec::new(),
            recent_shown: 0,
            query: String::new(),
            popup: None,
            edit: None,
            list: None,
            return_focus: None,
            on_execute: Event::new(),
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

/// The application's key hook: the palette of the active form whose
/// shortcut it is opens (or closes, pressed again over the palette).
fn short_cut_hook(
    app: &mut App,
    form: Option<ComponentId>,
    key: VirtualKey,
    shift: ShiftState,
) -> bool {
    let Some(form) = form else { return false };
    let palettes: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| {
            c.downcast_ref::<CommandPalette>()
                .is_some_and(|p| p.short_cut.matches(key, shift))
        })
        .map(|(id, _)| id)
        .collect();
    for p in palettes {
        let open_here = app
            .get::<CommandPalette>(p)
            .is_some_and(|x| x.popup == Some(form));
        if open_here {
            app.with_taken_as::<CommandPalette, _>(p, |app, x| x.close(app));
            return true;
        }
        if app.owning_form(p) == Some(form)
            && !app.get_dyn(p).is_some_and(|c| c.base().is_designing())
        {
            app.with_taken_as::<CommandPalette, _>(p, |app, x| x.show(app));
            return true;
        }
    }
    false
}

/// Rows the palette shows at most without scrolling.
pub const VISIBLE_ROWS: i32 = 10;
/// A result row's height (logical pixels).
pub const ROW_HEIGHT: i32 = 30;
/// The search box band at the top of the popup.
const SEARCH_BAND: i32 = 48;

impl CommandPalette {
    crate::property! {
        /// `Placeholder`: the gray prompt of the empty search box.
        placeholder, set_placeholder: String;
        /// `IncludeActions`: offer the actions of the form's action lists.
        include_actions, set_include_actions: bool;
        /// `IncludeMenu`: offer the leaf items of the form's main menu.
        include_menu, set_include_menu: bool;
        /// `MaxResults`: the most rows a query lists.
        max_results, set_max_results: i32;
        /// `RecentCount`: the entries run last that lead an empty query.
        recent_count, set_recent_count: i32;
        /// `Width`: the popup's width.
        width, set_width: i32;
    }
    /// `ShortCut` (Ctrl+Shift+P).
    pub fn short_cut(&self) -> ShortCut {
        self.short_cut
    }
    pub fn set_short_cut(&mut self, s: ShortCut) {
        self.short_cut = s;
    }
    /// `Items`: the palette's own entries.
    pub fn items(&self) -> &Collection<CommandPaletteItem> {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut Collection<CommandPaletteItem> {
        &mut self.items
    }
    /// Adds a custom entry; its index.
    pub fn add_item(&mut self, caption: &str, category: &str, tag: i64) -> usize {
        self.items.push(CommandPaletteItem {
            caption: caption.into(),
            category: category.into(),
            tag,
            ..Default::default()
        })
    }
    /// The keys of the entries run last, most recent first
    /// ([`PaletteEntry::key`]).
    pub fn recent(&self) -> &[String] {
        &self.recent
    }
    /// Restores the recent entries (a program's saved list).
    pub fn set_recent(&mut self, keys: Vec<String>) {
        self.recent = keys;
        self.recent.truncate(self.recent_count.max(0) as usize);
    }
    fn note_recent(&mut self, key: &str) {
        self.recent.retain(|k| k != key);
        self.recent.insert(0, key.to_string());
        self.recent.truncate(self.recent_count.max(0) as usize);
    }
    /// Whether the palette is open.
    pub fn is_open(&self) -> bool {
        self.popup.is_some()
    }
    /// The popup form, its search edit and its result list, while open.
    pub fn popup(&self) -> Option<ComponentId> {
        self.popup
    }
    pub fn edit(&self) -> Option<ComponentId> {
        self.edit
    }
    pub fn list(&self) -> Option<ComponentId> {
        self.list
    }
    /// The entries of the open palette (or of the last [`Self::collect`]).
    pub fn entries(&self) -> &[PaletteEntry] {
        &self.entries
    }
    /// The query typed.
    pub fn query(&self) -> &str {
        &self.query
    }
    /// The entries listed, in order (indices into [`Self::entries`]).
    pub fn results(&self) -> Vec<usize> {
        self.results.iter().map(|r| r.index).collect()
    }
    /// The labels listed, in order.
    pub fn result_labels(&self) -> Vec<String> {
        self.results
            .iter()
            .map(|r| self.entries[r.index].label.clone())
            .collect()
    }
    /// The row selected (an index into [`Self::results`]).
    pub fn selected(&self, app: &App) -> Option<usize> {
        self.list
            .and_then(|l| app.get::<PaletteList>(l))
            .and_then(|l| l.selected)
    }

    /// The form the palette is on (asked while the palette is taken out
    /// of the registry: through its owner).
    fn owner_form(&self, app: &App) -> Option<ComponentId> {
        app.owning_form(self.base.owner()?)
    }
    /// Gathers the entries: the form's actions (each updated first), its
    /// main menu's leaf items (those without an action, when actions are
    /// offered), then `Items`.
    pub fn collect(&mut self, app: &mut App) {
        let me = self.base.id();
        let _ = me;
        let form = self.owner_form(app);
        let mut out = Vec::new();
        if self.include_actions
            && let Some(form) = form
        {
            let actions: Vec<ComponentId> = app
                .registry
                .iter()
                .filter(|(_, c)| c.downcast_ref::<Action>().is_some())
                .map(|(id, _)| id)
                .filter(|id| app.owning_form(*id) == Some(form))
                .collect();
            for a in actions {
                app.with_taken_as::<Action, _>(a, |app, act| act.update(app));
                let Some(act) = app.get::<Action>(a) else {
                    continue;
                };
                let caption = strip_amp(act.caption());
                if !act.visible() || caption.is_empty() {
                    continue;
                }
                let (label, prefix_chars) = with_category(&act.category, &caption);
                let name = act.tail.base.name().to_string();
                out.push(PaletteEntry {
                    source: EntrySource::Action(a),
                    key: format!(
                        "action:{}",
                        if name.is_empty() { label.clone() } else { name }
                    ),
                    label,
                    prefix_chars,
                    short_cut: act.shortcut().to_string(),
                    hint: act.hint().to_string(),
                    icon_name: String::new(),
                    enabled: act.enabled(),
                });
            }
        }
        if self.include_menu
            && let Some(menu) = form.and_then(|f| app.form(f)).and_then(|f| f.form().menu())
        {
            let mut path: Vec<String> = Vec::new();
            for e in app.menu_entries(menu) {
                path.truncate(e.depth);
                path.push(e.caption.clone());
                if e.separator || e.has_children || e.caption.is_empty() {
                    continue;
                }
                let has_action = app
                    .get::<crate::menus::MenuItem>(e.id)
                    .and_then(|m| m.action())
                    .is_some();
                if has_action && self.include_actions {
                    continue;
                }
                let label = path.join(" > ");
                let prefix_chars = if path.len() > 1 {
                    label.chars().count() - e.caption.chars().count()
                } else {
                    0
                };
                out.push(PaletteEntry {
                    source: EntrySource::MenuItem(e.id),
                    key: format!("menu:{label}"),
                    label,
                    prefix_chars,
                    short_cut: e.shortcut.clone(),
                    hint: app
                        .get::<crate::menus::MenuItem>(e.id)
                        .map(|m| m.hint.clone())
                        .unwrap_or_default(),
                    icon_name: String::new(),
                    enabled: e.enabled,
                });
            }
        }
        for (i, it) in self.items.iter().enumerate() {
            if it.caption.is_empty() {
                continue;
            }
            let (label, prefix_chars) = with_category(&it.category, &it.caption);
            out.push(PaletteEntry {
                source: EntrySource::Item(i),
                key: format!("item:{label}"),
                label,
                prefix_chars,
                short_cut: it.short_cut_text.clone(),
                hint: it.hint.clone(),
                icon_name: it.icon_name.clone(),
                enabled: it.enabled,
            });
        }
        self.entries = out;
    }

    /// Lists the entries matching `query` (recent ones first when it is
    /// empty) and selects the first.
    pub fn set_query(&mut self, app: &mut App, query: &str) {
        self.query = query.to_string();
        let labels: Vec<&str> = self.entries.iter().map(|e| e.label.as_str()).collect();
        let mut results = rank(query, &labels);
        self.recent_shown = 0;
        if query.trim().is_empty() {
            let mut lead = Vec::new();
            for k in &self.recent {
                if let Some(pos) = results.iter().position(|r| self.entries[r.index].key == *k) {
                    lead.push(results.remove(pos));
                }
            }
            self.recent_shown = lead.len();
            lead.extend(results);
            results = lead;
        }
        results.truncate(self.max_results.max(1) as usize);
        self.results = results;
        self.refresh_list(app, Some(0));
    }

    /// Hands the rows to the list and fits the popup's height to them.
    fn refresh_list(&mut self, app: &mut App, select: Option<usize>) {
        let rows: Vec<Row> = self
            .results
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let e = &self.entries[r.index];
                Row {
                    label: e.label.clone(),
                    prefix_chars: e.prefix_chars,
                    positions: r.positions.clone(),
                    short_cut: e.short_cut.clone(),
                    icon: e.icon_name.clone(),
                    enabled: e.enabled,
                    hint: e.hint.clone(),
                    recent_end: self.recent_shown > 0
                        && i + 1 == self.recent_shown
                        && self.results.len() > self.recent_shown,
                    ..Default::default()
                }
            })
            .collect();
        let n = rows.len() as i32;
        if let Some(l) = self.list.and_then(|l| app.get_mut::<PaletteList>(l)) {
            l.rows = rows;
            l.top = 0;
            l.hot = None;
            l.selected = select.filter(|_| n > 0);
            l.ctl.invalidate();
        }
        if let Some(f) = self.popup.and_then(|p| app.form_mut(p)) {
            let h = SEARCH_BAND + n.clamp(1, VISIBLE_ROWS) * ROW_HEIGHT + 8;
            let b = f.ctl().bounds();
            f.ctl_mut().set_bounds(b.left, b.top, b.width(), h);
        }
    }

    /// Opens the palette over its form, the query empty.
    pub fn show(&mut self, app: &mut App) {
        // A popup that a modal dialog hid or destroyed without a deactivation is not open: open a new one.
        if self
            .popup
            .is_some_and(|p| !app.exists(p) || !app.is_showing(p))
        {
            self.close(app);
        }
        if let Some(e) = self.edit.filter(|_| self.popup.is_some()) {
            app.set_focus(e);
            return;
        }
        let me = self.base.id();
        let Some(owner) = self.owner_form(app) else {
            return;
        };
        self.return_focus = app.screen.focused;
        self.collect(app);
        let ob = app
            .control(owner)
            .map(|c| c.ctl().bounds())
            .unwrap_or_default();
        let w = self.width.max(200).min(ob.width().max(200));
        let at = Point::new(ob.left + (ob.width() - w) / 2, ob.top + 56);
        let f = app.create::<Form>(None);
        let fid = f.id();
        {
            let form = &mut app[f];
            form.form.ctl.base.set_name("CommandPalettePopup");
            form.form.set_border_style(FormBorderStyle::None);
            form.form.set_form_style(FormStyle::StayOnTop);
            form.form.set_position(Position::Designed);
            form.form.set_corners(WindowCorners::Round);
            form.form.set_key_preview(true);
            form.form.ctl.color = popup_back();
            form.form
                .ctl
                .set_bounds(at.x, at.y, w, SEARCH_BAND + ROW_HEIGHT + 8);
            form.form.on_deactivate.set(move |app, _, _| {
                app.with_taken_as::<CommandPalette, _>(me, |app, p| p.close(app));
            });
            form.form.ctl.on_key_down.set(move |app, _, args| {
                let Some(key) = args.key else { return };
                if app
                    .with_taken_as::<CommandPalette, _>(me, |app, p| p.key(app, key, args.shift))
                    .unwrap_or(false)
                {
                    args.key = None;
                }
            });
        }
        let edit = app.create_control::<Edit>(Some(fid), fid);
        let eid = edit.id();
        {
            let e = &mut app[edit];
            e.ctl.base.set_name("CommandPaletteSearch");
            e.text_hint = self.placeholder.clone();
            e.ctl.set_bounds(10, 10, w - 20, 28);
            e.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Top,
                AnchorKind::Right,
            ]));
            e.on_change.set(move |app, sender, _| {
                let text = sender
                    .downcast_ref::<Edit>()
                    .map(|e| e.text().to_string())
                    .unwrap_or_default();
                app.with_taken_as::<CommandPalette, _>(me, |app, p| p.set_query(app, &text));
            });
        }
        // Screen readers name the search box by its prompt.
        if let Some(c) = app.get_dyn_mut(eid) {
            let _ = c.set_prop(
                "AccessibleName",
                crate::reflect::Value::Str(self.placeholder.trim_end_matches('.').to_string()),
            );
        }
        let list = app.create_control::<PaletteList>(Some(fid), fid);
        let lid = list.id();
        {
            let l = &mut app[list];
            l.palette = Some(me);
            l.ctl
                .set_bounds(0, SEARCH_BAND - 2, w, ROW_HEIGHT * VISIBLE_ROWS + 8);
            l.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Top,
                AnchorKind::Right,
                AnchorKind::Bottom,
            ]));
        }
        self.popup = Some(fid);
        self.edit = Some(eid);
        self.list = Some(lid);
        self.set_query(app, "");
        app.show_form(fid);
        app.set_focus(eid);
        crate::fire!(self.on_show, app, self, &mut ());
    }

    /// Closes the palette (nothing runs).
    pub fn close(&mut self, app: &mut App) {
        let Some(p) = self.popup.take() else { return };
        self.edit = None;
        self.list = None;
        if let Some(f) = app.form_mut(p) {
            f.ctl_mut().set_visible(false);
        }
        app.release(p);
        if let Some(r) = self
            .return_focus
            .take()
            .filter(|r| app.exists(*r) && app.is_showing(*r))
        {
            app.set_focus(r);
        }
        crate::fire!(self.on_close, app, self, &mut ());
    }

    /// A key in the open palette: whether it was the palette's.
    pub fn key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        let ctrl = shift.contains(ShiftKey::Ctrl);
        let empty = self.query.is_empty();
        let n = self.results.len();
        let sel = self.selected(app);
        let page = (VISIBLE_ROWS - 1).max(1) as usize;
        let to = match key {
            VirtualKey::ESCAPE => {
                self.close(app);
                return true;
            }
            VirtualKey::RETURN => {
                if let Some(s) = sel {
                    self.execute(app, s);
                }
                return true;
            }
            VirtualKey::UP => sel.map_or(n.saturating_sub(1), |s| {
                if s == 0 { n.saturating_sub(1) } else { s - 1 }
            }),
            VirtualKey::DOWN => sel.map_or(0, |s| if s + 1 >= n { 0 } else { s + 1 }),
            VirtualKey::PRIOR => sel.unwrap_or(0).saturating_sub(page),
            VirtualKey::NEXT => (sel.unwrap_or(0) + page).min(n.saturating_sub(1)),
            VirtualKey::HOME if ctrl || empty => 0,
            VirtualKey::END if ctrl || empty => n.saturating_sub(1),
            _ => return false,
        };
        if n > 0
            && let Some(l) = self.list.and_then(|l| app.get_mut::<PaletteList>(l))
        {
            l.select(to);
        }
        true
    }

    /// Runs row `row` of the results (closing the palette first);
    /// whether it ran (not a disabled entry).
    pub fn execute(&mut self, app: &mut App, row: usize) -> bool {
        let Some(e) = self.results.get(row).map(|r| self.entries[r.index].clone()) else {
            return false;
        };
        self.run(app, &e)
    }

    /// Runs `e` (closing the palette first): whether it ran.
    pub fn run(&mut self, app: &mut App, e: &PaletteEntry) -> bool {
        // Disabled when collected, or by an update since.
        let enabled = match e.source {
            EntrySource::Action(a) => {
                app.with_taken_as::<Action, _>(a, |app, act| act.update(app));
                app.get::<Action>(a).is_some_and(|x| x.enabled())
            }
            _ => e.enabled,
        };
        if !enabled {
            return false;
        }
        self.close(app);
        self.note_recent(&e.key);
        match e.source {
            EntrySource::Action(a) => app.execute_action(a),
            EntrySource::MenuItem(m) => app.menu_click(m),
            EntrySource::Item(i) => {
                let Some(it) = self.items.get(i) else {
                    return false;
                };
                let mut args = PaletteExecuteArgs {
                    index: i as i32,
                    tag: it.tag,
                    caption: it.caption.clone(),
                };
                crate::fire!(self.on_execute, app, self, &mut args);
                true
            }
        }
    }

    /// Runs the entry with `key` (as [`Self::recent`] names it) without
    /// opening the palette.
    pub fn execute_key(&mut self, app: &mut App, key: &str) -> bool {
        if self.popup.is_none() {
            self.collect(app);
        }
        let Some(e) = self.entries.iter().find(|e| e.key == key).cloned() else {
            return false;
        };
        self.run(app, &e)
    }
}

crate::impl_component!(CommandPalette, class = "CommandPalette", base = base);

impl Component for CommandPalette {
    fn before_destruction(&mut self, app: &mut App) {
        self.close(app);
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.popup == Some(component) {
            self.popup = None;
            self.edit = None;
            self.list = None;
        }
    }
}

crate::published! {
    impl CommandPalette {
        @base base;
        ShortCut: ShortCut { get(s) s.short_cut; set(s, v) s.set_short_cut(v); }
        Placeholder: Str (placeholder, set_placeholder);
        IncludeActions: Bool (include_actions, set_include_actions);
        IncludeMenu: Bool (include_menu, set_include_menu);
        Items: Collection (items);
        MaxResults: Int (max_results, set_max_results);
        RecentCount: Int (recent_count, set_recent_count);
        Width: Int (width, set_width);
        OnExecute: Event (on_execute);
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}

// ---------------------------------------------------------------------------
// The result list
// ---------------------------------------------------------------------------

/// The popup's background.
fn popup_back() -> Color {
    Color::WINDOW
}

/// A row of the result list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub label: String,
    pub prefix_chars: usize,
    pub positions: Vec<u32>,
    pub short_cut: String,
    pub icon: String,
    pub enabled: bool,
    pub hint: String,
    /// The last of the recent rows (a line follows it).
    pub recent_end: bool,
    /// Dimmer text after the label (a folder, a menu path, a container).
    pub detail: String,
    /// A small pill before the shortcut (`on`, `off`, a count).
    pub badge: String,
    /// The label's color when it is not the text color (a source-control status).
    pub tint: Option<Color>,
    /// Painted in italics (a preview).
    pub italic: bool,
}

/// The palette's result list (inside its popup).
#[derive(Debug)]
pub struct PaletteList {
    pub ctl: ControlBase,
    pub(crate) palette: Option<ComponentId>,
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
    pub top: usize,
    pub hot: Option<usize>,
    /// What the empty list says.
    pub empty_text: String,
    /// The list's name for screen readers.
    pub access_name: String,
    /// A row was clicked (`index`), for lists whose owner is not a [`CommandPalette`].
    pub on_pick: Event<PaletteExecuteArgs>,
}

impl Default for PaletteList {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, ROW_HEIGHT * VISIBLE_ROWS);
        ctl.color = popup_back();
        ctl.parent_color = false;
        PaletteList {
            ctl,
            palette: None,
            rows: Vec::new(),
            selected: None,
            top: 0,
            hot: None,
            empty_text: "No matching commands".into(),
            access_name: "Commands".into(),
            on_pick: Event::new(),
        }
    }
}

impl PaletteList {
    /// Rows that fit.
    pub fn page(&self) -> usize {
        ((self.ctl.height() - 4) / ROW_HEIGHT).max(1) as usize
    }
    /// The rectangle of row `i` (client coordinates).
    pub fn row_rect(&self, i: usize) -> Rect {
        let y = 4 + (i as i32 - self.top as i32) * ROW_HEIGHT;
        Rect::new(6, y, self.ctl.width() - 6, y + ROW_HEIGHT)
    }
    /// The row at `p`.
    pub fn row_at(&self, p: Point) -> Option<usize> {
        if p.y < 4 || p.x < 0 || p.x >= self.ctl.width() {
            return None;
        }
        let i = self.top + ((p.y - 4) / ROW_HEIGHT) as usize;
        (i < self.rows.len()).then_some(i)
    }
    /// Selects row `i`, scrolling it into view.
    pub fn select(&mut self, i: usize) {
        if self.rows.is_empty() {
            return;
        }
        let i = i.min(self.rows.len() - 1);
        self.selected = Some(i);
        let page = self.page();
        if i < self.top {
            self.top = i;
        } else if i >= self.top + page {
            self.top = i + 1 - page;
        }
        self.ctl.invalidate();
    }
}

crate::impl_component!(PaletteList, class = "CommandPaletteList", control = ctl);
crate::published! {
    impl PaletteList {
        @base ctl;
    }
}
impl Component for PaletteList {}

impl Control for PaletteList {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        let hot = self.row_at(Point::new(args.x, args.y));
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        let max_top = self.rows.len().saturating_sub(self.page());
        let t = if args.delta > 0 {
            self.top.saturating_sub(3)
        } else {
            (self.top + 3).min(max_top)
        };
        if t != self.top {
            self.top = t;
            self.ctl.invalidate();
        }
        args.handled = true;
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let Some(row) = self.row_at(Point::new(args.x, args.y)) else {
            return;
        };
        self.select(row);
        if let Some(p) = self.palette {
            app.with_taken_as::<CommandPalette, _>(p, |app, x| x.execute(app, row));
        } else {
            let mut a = PaletteExecuteArgs {
                index: row as i32,
                tag: 0,
                caption: self.rows[row].label.clone(),
            };
            crate::fire!(self.on_pick, app, self, &mut a);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let back = info.color;
        c.fill_rect(r, back);
        let hc = crate::visuals::hc();
        let text = Color::WINDOW_TEXT;
        let dim = if hc {
            Color::WINDOW_TEXT
        } else {
            crate::visuals::mix(Color::WINDOW_TEXT, back, 0.42)
        };
        let accent = if hc {
            Color::System(SystemColor::HotLight)
        } else {
            crate::visuals::focus_ring_color()
        };
        let font = info.font.clone();
        let mut bold = font.clone();
        bold.style.include(FontStyle::Bold);
        // The line under the search box.
        c.fill_rect(
            Rect::new(0, 0, r.right, 1),
            crate::visuals::border_color(crate::visuals::mix(back, Color::WINDOW_TEXT, 0.12)),
        );
        if let Some(cell) = c.character_cell() {
            let with_cell_icons = self
                .rows
                .iter()
                .any(|x| crate::comctrls::cell_icons::glyph(&x.icon).is_some());
            for (i, row) in self
                .rows
                .iter()
                .enumerate()
                .skip(self.top)
                .take((r.height() / cell.cy.max(1)) as usize)
            {
                let y = (i - self.top) as i32 * cell.cy;
                let sel = self.selected == Some(i);
                if sel {
                    // The chosen row is a band in the accent's tint.
                    c.fill_rect(
                        Rect::new(0, y, r.right, y + cell.cy),
                        crate::visuals::mix(back, accent, 0.30),
                    );
                }
                let icon = match crate::comctrls::cell_icons::glyph(&row.icon) {
                    Some(g) => format!("{g} "),
                    None if with_cell_icons => "  ".into(),
                    None => String::new(),
                };
                let s = format!("{}{icon}{}", if sel { "> " } else { "  " }, row.label);
                c.text_out(
                    Point::new(0, y),
                    &s,
                    &font,
                    if row.enabled { text } else { Color::GRAY_TEXT },
                );
                if !row.short_cut.is_empty() {
                    let w = c.text_width(&row.short_cut, &font);
                    c.text_out(
                        Point::new(r.right - w - cell.cx, y),
                        &row.short_cut,
                        &font,
                        if sel { text } else { dim },
                    );
                }
            }
            return;
        }
        if self.rows.is_empty() {
            c.text_rect(
                Rect::new(0, 4, r.right, 4 + ROW_HEIGHT),
                &self.empty_text,
                &font,
                dim,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let with_icons = self.rows.iter().any(|x| !x.icon.is_empty());
        let old = c.set_antialias(true);
        let page = self.page();
        for i in self.top..(self.top + page + 1).min(self.rows.len()) {
            let row = &self.rows[i];
            let rr = self.row_rect(i);
            if rr.top >= r.bottom {
                break;
            }
            let sel = self.selected == Some(i);
            let hot = self.hot == Some(i) && !sel;
            let (l, t, rt, b) = (
                f64::from(rr.left),
                f64::from(rr.top + 1),
                f64::from(rr.right),
                f64::from(rr.bottom - 1),
            );
            let row_fill = if sel && !hc {
                crate::visuals::mix(
                    back,
                    Color::ACCENT,
                    if crate::styles::is_dark() { 0.32 } else { 0.14 },
                )
            } else if hot && !hc {
                crate::visuals::mix(back, Color::WINDOW_TEXT, 0.06)
            } else {
                back
            };
            let (fg, fg_dim, fg_hi) = if sel && hc {
                c.fill_path(
                    &[round_rect_path(l, t, rt, b, 4.0, 4.0)],
                    Color::HIGHLIGHT,
                    FillRule::NonZero,
                );
                (
                    Color::HIGHLIGHT_TEXT,
                    Color::HIGHLIGHT_TEXT,
                    Color::HIGHLIGHT_TEXT,
                )
            } else if sel {
                let fill = crate::visuals::mix(
                    back,
                    Color::ACCENT,
                    if crate::styles::is_dark() { 0.32 } else { 0.14 },
                );
                c.fill_path(
                    &[round_rect_path(l, t, rt, b, 4.0, 4.0)],
                    fill,
                    FillRule::NonZero,
                );
                // An accent bar at the selected row's start.
                c.fill_path(
                    &[round_rect_path(l, t + 7.0, l + 3.0, b - 7.0, 1.5, 1.5)],
                    accent,
                    FillRule::NonZero,
                );
                (text, dim, accent)
            } else {
                if hot {
                    let fill = if hc {
                        back
                    } else {
                        crate::visuals::mix(back, Color::WINDOW_TEXT, 0.06)
                    };
                    c.fill_path(
                        &[round_rect_path(l, t, rt, b, 4.0, 4.0)],
                        fill,
                        FillRule::NonZero,
                    );
                    if hc {
                        c.frame_rect(rr, Color::HIGHLIGHT);
                    }
                }
                (text, dim, accent)
            };
            let (fg, fg_dim) = if row.enabled {
                (fg, fg_dim)
            } else {
                (Color::GRAY_TEXT, Color::GRAY_TEXT)
            };
            let fg = match row.tint {
                Some(t) if row.enabled && !sel => t,
                _ => fg,
            };
            let mut font = font.clone();
            if row.italic {
                font.style.include(FontStyle::Italic);
            }
            let font = &font;
            let fg_hi = if row.enabled { fg_hi } else { Color::GRAY_TEXT };
            let mut x = rr.left + 12;
            if with_icons {
                if !row.icon.is_empty() {
                    crate::iconhook::draw_icon(
                        c,
                        &row.icon,
                        Rect::bounds(x, rr.top + (ROW_HEIGHT - 16) / 2, 16, 16),
                        fg_dim,
                    );
                }
                x += 24;
            }
            // The shortcut, right-aligned in a key cap.
            let mut right = rr.right - 10;
            if !row.badge.is_empty() {
                let w = c.text_width(&row.badge, font);
                let pill = Rect::new(right - w - 14, rr.top + 7, right, rr.bottom - 7);
                if !hc {
                    let fill = crate::visuals::mix(row_fill, accent, 0.22);
                    c.fill_path(
                        &[round_rect_path(
                            f64::from(pill.left),
                            f64::from(pill.top),
                            f64::from(pill.right),
                            f64::from(pill.bottom),
                            7.0,
                            7.0,
                        )],
                        fill,
                        FillRule::NonZero,
                    );
                }
                c.text_rect(
                    pill,
                    &row.badge,
                    font,
                    fg_dim,
                    Alignment::Center,
                    TextLayout::Center,
                );
                right = pill.left - 8;
            }
            if !row.short_cut.is_empty() {
                let w = c.text_width(&row.short_cut, font);
                let cap = Rect::new(right - w - 12, rr.top + 6, right, rr.bottom - 6);
                if !hc {
                    let fill = crate::visuals::mix(
                        row_fill,
                        Color::WINDOW_TEXT,
                        if crate::styles::is_dark() { 0.1 } else { 0.07 },
                    );
                    c.fill_path(
                        &[round_rect_path(
                            f64::from(cap.left),
                            f64::from(cap.top),
                            f64::from(cap.right),
                            f64::from(cap.bottom),
                            3.0,
                            3.0,
                        )],
                        fill,
                        FillRule::NonZero,
                    );
                }
                c.text_rect(
                    cap,
                    &row.short_cut,
                    font,
                    fg_dim,
                    Alignment::Center,
                    TextLayout::Center,
                );
                right = cap.left - 10;
            }
            // The label, a run at a time: category part dim, matched
            // characters bold in the accent.
            let th = c.text_height(font);
            let ty = rr.top + (ROW_HEIGHT - th) / 2;
            let chars: Vec<char> = row.label.chars().collect();
            let mut k = 0;
            while k < chars.len() && x < right {
                let matched = row.positions.binary_search(&(k as u32)).is_ok();
                let in_prefix = k < row.prefix_chars;
                let mut e = k + 1;
                while e < chars.len()
                    && row.positions.binary_search(&(e as u32)).is_ok() == matched
                    && (e < row.prefix_chars) == in_prefix
                {
                    e += 1;
                }
                let run: String = chars[k..e].iter().collect();
                let (f, col) = if matched {
                    (&bold, fg_hi)
                } else if in_prefix {
                    (font, fg_dim)
                } else {
                    (font, fg)
                };
                let w = c.text_width(&run, f);
                if x + w > right {
                    let fitted = crate::graphics::fit_text(&*c, &run, right - x, f);
                    c.text_out(Point::new(x, ty), &fitted, f, col);
                    break;
                }
                c.text_out(Point::new(x, ty), &run, f, col);
                x += w;
                k = e;
            }
            if !row.detail.is_empty() && x + 40 < right {
                let fitted = crate::graphics::fit_text(&*c, &row.detail, right - x - 14, font);
                c.text_out(Point::new(x + 14, ty), &fitted, font, fg_dim);
            }
            if row.recent_end {
                let y = rr.bottom;
                c.fill_rect(
                    Rect::new(rr.left + 8, y, rr.right - 8, y + 1),
                    crate::visuals::border_color(crate::visuals::mix(
                        back,
                        Color::WINDOW_TEXT,
                        0.12,
                    )),
                );
            }
        }
        c.set_antialias(old);
        // A thin scroll thumb when not everything fits.
        if self.rows.len() > page {
            let track = r.height() - 8;
            let h = (track * page as i32 / self.rows.len() as i32).max(16);
            let y = 4 + (track - h) * self.top as i32 / (self.rows.len() - page).max(1) as i32;
            let thumb = if hc {
                Color::WINDOW_TEXT
            } else {
                crate::visuals::mix(back, Color::WINDOW_TEXT, 0.3)
            };
            c.fill_rect(Rect::new(r.right - 4, y, r.right - 2, y + h), thumb);
        }
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    crate::appevents::add_short_cut_hook(short_cut_hook);
    crate::event::register_args_type::<PaletteExecuteArgs>("ccl::cmdpalette::PaletteExecuteArgs");
    classes.register::<CommandPalette>();
}

/// The result list's rows as list items, the selected one selected.
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<PaletteList>(|l, _app, info| {
        info.role = R::List;
        if info.name.is_empty() {
            info.name = l.access_name.clone();
        }
        info.value = Some(format!("{} results", l.rows.len()));
    });
    set_class_accessible_items::<PaletteList>(|l, _app, out| {
        for (i, row) in l.rows.iter().enumerate() {
            let mut name = row.label.clone();
            if !row.short_cut.is_empty() {
                name = format!("{name}, {}", row.short_cut);
            }
            let sel = l.selected == Some(i);
            let mut it = AccessibleItem::new(i as u32, R::ListItem, name)
                .with_actions(AccessActions::CLICK)
                .selected(sel);
            it.description = row.hint.clone();
            it.states.unavailable = !row.enabled;
            it.states.focused = sel;
            let visible = i >= l.top && i < l.top + l.page();
            it.states.invisible = !visible;
            if visible {
                it = it.with_bounds(l.row_rect(i));
            }
            out.push(it);
        }
    });
    set_class_accessible_action::<PaletteList>(|l, app, item, a| {
        let i = item? as usize;
        match a {
            AccessAction::Click => {
                let p = l.palette?;
                l.select(i);
                app.with_taken_as::<CommandPalette, _>(p, |app, x| x.execute(app, i))
            }
            AccessAction::Focus | AccessAction::ScrollIntoView => {
                l.select(i);
                Some(true)
            }
            _ => Some(false),
        }
    });
}
