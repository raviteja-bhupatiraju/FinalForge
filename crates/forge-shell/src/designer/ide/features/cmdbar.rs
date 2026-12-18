//! The command bar: Ctrl+P (files) and Ctrl+Shift+P (commands) in one
//! overlay at the top of the window, like VS Code's and Visual Studio's.
//!
//! It is not a dialog: nothing waits for it, the IDE stays alive behind it
//! (the file list fills in as it is built, a text search streams its hits)
//! and any click away or Esc closes it, giving the focus (and the caret and
//! selection of the editor) back.  The box takes mode prefixes
//! ([`crate::discover::quickbar`]): none files, `>` commands, `@` symbols of
//! the file, `#` symbols of the project, `:` a line, `%` text in the files,
//! `!` recent projects, `~` settings, `?` the list of these.
//!
//! The rows come from the command catalog (`designer/ide/catalog.rs`, the
//! registry the menus and MCP's `list_commands` share) in command mode, from
//! the kept file index (`crate::perf::index`) in file mode, and from the code
//! model or the language server for symbols.  The overlay is CCL's
//! [`PaletteList`] on a borderless form, as CCL's `CommandPalette` makes it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::palette::PaletteFeature;
use super::*;
use crate::designer::workspace;
use crate::discover::quickbar::{self as qb, Hit, Mode};
use ccl::cmdpalette::{PaletteList, ROW_HEIGHT, Row};
use ccl::extra::TextPos;
use ccl::stdctrls::CheckBox;

/// Settings (`Tools > Options > Command Bar`).
pub const SET_EXCLUDE: &str = "bar.exclude";
pub const SET_PREVIEW: &str = "bar.preview";
pub const SET_RECENT_FIRST: &str = "bar.recent_first";
pub const SET_MAX: &str = "bar.max";
const DEFAULT_MAX: usize = 60;
/// Rows seen at once; more scroll.
pub const VISIBLE: i32 = 12;
const BAND: i32 = 50;
const FOOT: i32 = 24;

/// What a row does.
#[derive(Clone, Debug)]
pub(super) enum Go {
    Command(IdeCommand, String),
    Entry(CatalogAction),
    File(PathBuf, Option<(usize, usize)>),
    Symbol(PathBuf, TextPos),
    Location(lsp_types::Location),
    Line(usize, usize),
    Text(PathBuf, usize, usize),
    Setting(usize),
    Project(PathBuf),
    /// Puts the text in the box.
    Fill(String),
    Nothing,
}

/// A row to show.
#[derive(Clone, Debug)]
pub(super) struct BarRow {
    pub label: String,
    pub prefix_chars: usize,
    pub positions: Vec<u32>,
    pub detail: String,
    pub badge: String,
    pub icon: String,
    pub key: String,
    pub tint: Option<Color>,
    pub enabled: bool,
    pub go: Go,
    /// The path shown to the user for a file row, relative with the root's name in a
    /// multi-root workspace (what Tab completes; empty for other rows).
    pub full: String,
    /// The last row of the recent section.
    pub section_end: bool,
}

impl BarRow {
    fn new(label: impl Into<String>, go: Go) -> BarRow {
        BarRow {
            label: label.into(),
            prefix_chars: 0,
            positions: Vec::new(),
            detail: String::new(),
            badge: String::new(),
            icon: String::new(),
            key: String::new(),
            tint: None,
            enabled: true,
            go,
            full: String::new(),
            section_end: false,
        }
    }
    fn detail(mut self, d: impl Into<String>) -> BarRow {
        self.detail = d.into();
        self
    }
    fn icon(mut self, i: &str) -> BarRow {
        self.icon = i.to_string();
        self
    }
    fn to_row(&self) -> Row {
        Row {
            label: self.label.clone(),
            prefix_chars: self.prefix_chars,
            positions: self.positions.clone(),
            short_cut: self.key.clone(),
            icon: self.icon.clone(),
            enabled: self.enabled,
            hint: if self.enabled {
                self.detail.clone()
            } else {
                format!("{} ({})", self.label, self.detail)
            },
            recent_end: self.section_end,
            detail: self.detail.clone(),
            badge: self.badge.clone(),
            tint: self.tint,
            italic: false,
        }
    }
}

/// What to do once the bar is closed (it runs outside the feature).
#[derive(Clone, Debug)]
pub struct Run {
    go: Go,
    side: bool,
    alt: bool,
}

/// The open bar and what it keeps between keystrokes.
#[derive(Default)]
pub(super) struct CmdBar {
    pub(super) popup: Option<ComponentId>,
    edit: Option<ComponentId>,
    list: Option<ComponentId>,
    foot: Option<ComponentId>,
    return_focus: Option<ComponentId>,
    /// The tab that was in front, for a preview to go back to.
    origin: Option<PathBuf>,
    previewed: bool,
    syncing: bool,
    mode: Option<Mode>,
    query: String,
    rows: Vec<BarRow>,
    /// The files searched: the index (an `Arc` kept to see when it is replaced) and what else is open.
    root: Option<PathBuf>,
    index: Option<Arc<Vec<PathBuf>>>,
    /// A workspace (several roots): the indexes searched, one per root, and the roots they belong to.
    multi_idx: Vec<Option<Arc<Vec<PathBuf>>>>,
    multi_roots: Vec<PathBuf>,
    cands: Vec<PathBuf>,
    rels: Vec<String>,
    recent_rank: HashMap<usize, usize>,
    indexing: bool,
    entries: Vec<CatalogEntry>,
    themes: Option<Vec<crate::vsctheme::Entry>>,
    /// Bumped for each query: an answer that arrives late for an older one is dropped.
    epoch: u64,
    note: String,
    /// When the workspace symbols of this query's epoch were asked for: no answer for too long says so.
    asked: Option<(u64, Instant)>,
    status: Option<Handle<StatusBar>>,
    /// FEATB-13: a `%` or `#` query waits for a pause in the typing: when it is due and the
    /// box still holds this text, the work starts.
    due: Option<(Instant, String)>,
    /// Stops the running text search (the files are no longer read).
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// How many text searches and symbol requests were started (tests read it).
    pub searches_started: usize,
}

/// How long a workspace symbol request may run before the bar says the server has not answered.
const SYMBOL_PATIENCE: Duration = Duration::from_secs(20);

/// How long typing must pause before a `%` search or `#` request starts.
const PAUSE: Duration = Duration::from_millis(200);

/// A waiting query is due when its time passed and the box still holds its text.
fn debounce_ready(due: &(Instant, String), now: Instant, query: &str) -> bool {
    now >= due.0 && due.1 == query
}

impl CmdBar {
    pub(super) fn is_open(&self) -> bool {
        self.popup.is_some()
    }
}

pub fn setting_bool(ide: &Ide, key: &str, default: bool) -> bool {
    match ide.feature_setting(key) {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    }
}

impl PaletteFeature {
    /// Opens the bar in `mode` (or, when open, switches it).
    pub(super) fn open_bar(&mut self, ide: &mut Ide, app: &mut App, mode: Mode) {
        let text = mode.prefix().to_string();
        if let Some(e) = self.bar.edit.filter(|_| self.bar.popup.is_some()) {
            // (Focus first: a box selects its text when it gets the focus, and typing would replace the prefix.)
            app.set_focus(e);
            self.open_bar_text(app, &text);
            self.bar_changed(ide, app, &text);
            return;
        }
        let me = ide.me();
        self.stop_text_search();
        let b = &mut self.bar;
        *b = CmdBar::default();
        b.return_focus = app.screen.focused;
        b.origin = ide.active_path(app);
        b.status = ide.status;
        // A completion list, a hover or a signature tip of an editor closes first.
        for d in &ide.docs {
            if app.exists(d.editor.id()) {
                app[d.editor].hide_completions();
                app[d.editor].hide_hover();
                app[d.editor].hide_signature();
            }
        }
        // (The IDE is out of the registry while its feature runs: its place is in its own fields.)
        let ob = ide.form.ctl.bounds();
        let w = 660.min((ob.width() - 40).max(260));
        let at = Point::new(ob.left + (ob.width() - w) / 2, ob.top + 44);
        let f = app.create::<Form>(None);
        let fid = f.id();
        {
            let form = &mut app[f];
            form.form.ctl.base.set_name("CommandBar");
            form.form.set_border_style(FormBorderStyle::None);
            form.form.set_form_style(FormStyle::StayOnTop);
            form.form.set_position(Position::Designed);
            form.form.set_corners(ccl::forms::WindowCorners::Round);
            form.form.set_key_preview(true);
            // A 1px outline: the form shows through around the inset band, list and footer.
            form.form.ctl.color = ccl::visuals::border_color(ccl::visuals::mix(
                Color::WINDOW,
                Color::WINDOW_TEXT,
                0.35,
            ));
            form.form
                .ctl
                .set_bounds(at.x, at.y, w, BAND + ROW_HEIGHT * VISIBLE + 8 + FOOT);
            form.form.on_deactivate.set(move |app, _, _| {
                bar_dispatch(app, me, |f, ide, app| f.close_bar(ide, app, true))
            });
            form.form.ctl.on_key_down.set(move |app, sender, args| {
                let Some(key) = args.key else { return };
                let shift = args.shift;
                if !bar_key_is_ours(key, shift) {
                    return;
                }
                args.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    bar_dispatch(app, me, move |f, ide, app| f.bar_key(ide, app, key, shift))
                });
            });
        }
        let band = app.create_control::<ccl::extctrls::Panel>(Some(fid), fid);
        {
            let p = &mut app[band];
            p.set_bevel_outer(BevelKind::None);
            p.ctl.color = Color::WINDOW;
            p.ctl.parent_color = false;
            p.ctl.set_bounds(1, 1, w - 2, BAND - 3);
            p.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Top,
                AnchorKind::Right,
            ]));
        }
        let edit = app.create_control::<Edit>(Some(fid), fid);
        let eid = edit.id();
        {
            let e = &mut app[edit];
            e.ctl.base.set_name("CommandBarSearch");
            e.set_text_hint(mode.placeholder());
            e.ctl.set_bounds(11, 10, w - 22, 30);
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
                // The box is out of the registry while its own event runs: the rows follow once it is back.
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    bar_dispatch(app, me, move |f, ide, app| {
                        if !f.bar.syncing {
                            f.bar_changed(ide, app, &text);
                        }
                        None
                    })
                });
            });
        }
        if let Some(c) = app.get_dyn_mut(eid) {
            let _ = c.set_prop(
                "AccessibleName",
                ccl::reflect::Value::Str("Command bar".into()),
            );
        }
        let list = app.create_control::<PaletteList>(Some(fid), fid);
        let lid = list.id();
        {
            let l = &mut app[list];
            l.ctl.base.set_name("CommandBarList");
            l.ctl
                .set_bounds(1, BAND - 2, w - 2, ROW_HEIGHT * VISIBLE + 8);
            l.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Top,
                AnchorKind::Right,
                AnchorKind::Bottom,
            ]));
            l.access_name = "Command bar results".into();
            l.on_pick.set(move |app, _, a| {
                let row = a.index.max(0) as usize;
                bar_dispatch(app, me, move |f, ide, app| {
                    f.bar_accept_row(ide, app, row, false, false)
                });
            });
        }
        let foot_bg = app.create_control::<ccl::extctrls::Panel>(Some(fid), fid);
        {
            let p = &mut app[foot_bg];
            p.set_bevel_outer(BevelKind::None);
            p.ctl.color = ccl::visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.04);
            p.ctl.parent_color = false;
            p.ctl
                .set_bounds(1, BAND + ROW_HEIGHT * VISIBLE + 8, w - 2, FOOT - 1);
            p.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Bottom,
                AnchorKind::Right,
            ]));
        }
        let foot = app.create_control::<ccl::stdctrls::Label>(Some(fid), fid);
        let tid = foot.id();
        {
            let l = &mut app[foot];
            l.ctl.base.set_name("CommandBarStatus");
            l.ctl
                .set_bounds(1, BAND + ROW_HEIGHT * VISIBLE + 8, w - 2, FOOT - 1);

            l.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Bottom,
                AnchorKind::Right,
            ]));
        }
        self.bar.popup = Some(fid);
        self.bar.edit = Some(eid);
        self.bar.list = Some(lid);
        self.bar.foot = Some(tid);
        self.bar_changed(ide, app, &text);
        app.show_form(fid);
        // The window is made now, so that the focus reaches the box itself (a native window ignores a
        // focus given before it is on the screen).
        app.sync();
        if app.focused() == Some(eid) {
            app.screen.focused = None;
        }
        app.set_focus(eid);
        self.open_bar_text(app, &text);
    }

    /// Closes the bar; `restore`: the focus goes back (and a preview is undone).
    pub(super) fn close_bar(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        cancelled: bool,
    ) -> Option<Run> {
        let p = self.bar.popup.take()?;
        self.stop_text_search();
        self.bar.due = None;
        let (focus, origin, previewed) = (
            self.bar.return_focus.take(),
            self.bar.origin.take(),
            self.bar.previewed,
        );
        self.bar.edit = None;
        self.bar.list = None;
        self.bar.foot = None;
        if let Some(f) = app.form_mut(p) {
            f.ctl_mut().set_visible(false);
        }
        app.release(p);
        // A preview that was only looked at goes away with the bar: the tab that was in front returns.
        if cancelled
            && previewed
            && let Some(o) = origin
        {
            ide.open_file(app, &o, None);
        }
        if let Some(r) = focus.filter(|r| app.exists(*r) && app.is_showing(*r)) {
            app.set_focus(r);
        }
        // The big lists are not kept while closed.
        self.bar.cands = Vec::new();
        self.bar.rels = Vec::new();
        self.bar.recent_rank = HashMap::new();
        self.bar.rows = Vec::new();
        None
    }

    // ---- the query -------------------------------------------------------------------

    /// The box changed: the rows for the new text.
    pub(super) fn bar_changed(&mut self, ide: &mut Ide, app: &mut App, text: &str) {
        self.bar.query = text.to_string();
        self.bar.epoch += 1;
        self.bar.due = None;
        let (mode, q) = qb::parse_mode(text);
        let q = q.to_string();
        if self.bar.mode != Some(mode) {
            self.bar.mode = Some(mode);
            if let Some(e) = self.bar.edit {
                app[Handle::<Edit>::from_id(e)].set_text_hint(mode.placeholder());
                if let Some(c) = app.get_dyn_mut(e) {
                    let _ = c.set_prop(
                        "AccessibleName",
                        ccl::reflect::Value::Str(format!("Command bar, {}", mode.name())),
                    );
                }
            }
        }
        self.bar.note.clear();
        let rows = match mode {
            Mode::Files => self.file_rows(ide, app, &q),
            Mode::Commands => self.command_rows(ide, app, &q),
            Mode::FileSymbols => self.symbol_rows(ide, app, &q),
            Mode::WorkspaceSymbols => {
                self.bar.due = None;
                if q.trim().is_empty() {
                    self.workspace_symbols(ide, app, &q);
                } else {
                    self.bar.due = Some((Instant::now() + PAUSE, text.to_string()));
                    self.bar.note = "Asking...".into();
                }
                Vec::new()
            }
            Mode::Line => self.line_rows(ide, app, &q),
            Mode::Text => {
                self.bar.due = None;
                if ide.project_root.is_none() || q.trim().chars().count() < 2 {
                    // Only a note: nothing to wait for.
                    self.text_search(ide, app, &q);
                } else {
                    self.bar.due = Some((Instant::now() + PAUSE, text.to_string()));
                    self.bar.note = "Searching...".into();
                }
                Vec::new()
            }
            Mode::Help => self.help_rows(&q),
            Mode::Recent => self.recent_rows(ide, &q),
            Mode::Settings => self.setting_rows(&q),
        };
        self.show_rows(app, rows, true);
    }

    /// Puts `rows` in the list and sizes the bar to them.
    fn show_rows(&mut self, app: &mut App, rows: Vec<BarRow>, announce: bool) {
        let mode = self.bar.mode.unwrap_or(Mode::Files);
        self.bar.rows = rows;
        let n = self.bar.rows.len() as i32;
        let first = self.bar.rows.iter().position(|r| r.enabled);
        let shown: Vec<Row> = self.bar.rows.iter().map(BarRow::to_row).collect();
        let empty = match mode {
            Mode::WorkspaceSymbols if self.bar.query.trim_start_matches('#').trim().is_empty() => {
                "Type a symbol name".to_string()
            }
            Mode::Text if self.bar.query.trim_start_matches('%').trim().is_empty() => {
                "Type the text to find in the files".to_string()
            }
            Mode::Text if self.bar.note == "Searching..." => "Searching the files...".to_string(),
            Mode::WorkspaceSymbols if self.bar.note.starts_with("Asking") => {
                "Asking the language server...".to_string()
            }
            Mode::WorkspaceSymbols if self.bar.note.starts_with("The language server") => {
                self.bar.note.clone()
            }
            _ if self.bar.indexing => "Indexing the project's files...".to_string(),
            Mode::Files => "No matching files".to_string(),
            Mode::Commands => "No matching commands".to_string(),
            _ => "No matches".to_string(),
        };
        let rows_n = shown.len();
        if let Some(l) = self.bar.list.and_then(|l| app.get_mut::<PaletteList>(l)) {
            l.rows = shown;
            l.top = 0;
            l.hot = None;
            l.selected = first;
            l.empty_text = empty;
            l.ctl.invalidate();
        }
        // (The bar keeps its size: a native window does not follow a shrinking form.)
        let _ = n;
        let foot = format!(
            "{}{}   Enter opens, Ctrl+Enter to the side, ? lists the modes",
            if self.bar.indexing {
                "Indexing...  "
            } else {
                ""
            },
            if self.bar.note.is_empty() {
                format!(
                    "{} {}",
                    rows_n,
                    if rows_n == 1 { "result" } else { "results" }
                )
            } else {
                self.bar.note.clone()
            }
        );
        if let Some(t) = self
            .bar
            .foot
            .and_then(|t| app.get_mut::<ccl::stdctrls::Label>(t))
        {
            t.set_caption(format!("  {foot}"));
        }
        if announce {
            crate::a11y::announce(app, self.bar.status, &format!("{rows_n} results"));
        }
    }

    fn max_rows(&self, ide: &Ide) -> usize {
        ide.feature_setting(SET_MAX)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(DEFAULT_MAX)
            .clamp(12, 500)
    }

    fn recent_commands(&self, ide: &Ide) -> Vec<String> {
        ide.feature_setting(super::palette::RECENT_SETTING)
            .unwrap_or_default()
            .split('|')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    }

    // ---- files -----------------------------------------------------------------------

    /// Reads the index (without waiting for it) and what is open into the candidates.
    fn refresh_files(&mut self, ide: &mut Ide, app: &App) {
        let Some(root) = ide.project_root.clone() else {
            self.bar.cands.clear();
            self.bar.rels.clear();
            self.bar.recent_rank.clear();
            self.bar.root = None;
            return;
        };
        // A workspace searches the files of every root, each shown as `root name/relative path`.
        let multi = ide.workspace().is_multi();
        let roots: Vec<(PathBuf, String)> = if multi {
            ide.roots()
                .iter()
                .filter(|r| !r.is_missing())
                .map(|r| (r.path.clone(), r.display_name()))
                .collect()
        } else {
            Vec::new()
        };
        let peeks: Vec<Option<Arc<Vec<PathBuf>>>> = roots
            .iter()
            .map(|(r, _)| crate::perf::index::peek(r))
            .collect();
        for (r, _) in &roots {
            crate::perf::index::prewarm(r);
        }
        let peeked = crate::perf::index::peek(&root);
        self.bar.indexing = if multi {
            peeks.iter().any(Option::is_none)
        } else {
            peeked.is_none()
        };
        crate::perf::index::prewarm(&root);
        let same = if multi {
            self.bar.multi_roots.len() == roots.len()
                && self
                    .bar
                    .multi_roots
                    .iter()
                    .zip(&roots)
                    .all(|(a, (b, _))| a == b)
                && self
                    .bar
                    .multi_idx
                    .iter()
                    .zip(&peeks)
                    .all(|(a, b)| match (a, b) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    })
        } else {
            self.bar.multi_roots.is_empty()
                && self.bar.root.as_deref() == Some(root.as_path())
                && match (&self.bar.index, &peeked) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                }
        };
        let docs: Vec<PathBuf> = ide.docs.iter().rev().map(|d| d.path.clone()).collect();
        if !same || self.bar.cands.is_empty() {
            let files = if multi {
                Arc::new(Vec::new())
            } else {
                peeked.clone().unwrap_or_default()
            };
            let excl: Vec<String> = ide
                .feature_setting(SET_EXCLUDE)
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let mut cands: Vec<PathBuf> = Vec::with_capacity(files.len() + docs.len());
            let mut rels: Vec<String> = Vec::with_capacity(files.len() + docs.len());
            for f in files.iter() {
                let rel = workspace::relative(&root, f).replace('\\', "/");
                if !excl.is_empty() && qb::excluded(&excl, &rel) {
                    continue;
                }
                rels.push(rel);
                cands.push(f.clone());
            }
            if multi {
                for ((r, name), idx) in roots.iter().zip(&peeks) {
                    for f in idx.iter().flat_map(|i| i.iter()) {
                        let rel = workspace::relative(r, f).replace('\\', "/");
                        if !excl.is_empty() && qb::excluded(&excl, &rel) {
                            continue;
                        }
                        rels.push(format!("{name}/{rel}"));
                        cands.push(f.clone());
                    }
                }
            }
            self.bar.cands = cands;
            self.bar.rels = rels;
            self.bar.index = peeked;
            self.bar.multi_idx = peeks;
            self.bar.multi_roots = roots.iter().map(|(r, _)| r.clone()).collect();
            self.bar.root = Some(root.clone());
        }
        // What was looked at lately, by rank: the open tabs (the last used first), then where Back goes.
        let mut visited: Vec<PathBuf> = Vec::new();
        if let Some(a) = ide.active_path(app) {
            visited.push(a);
        }
        for p in docs.iter().chain(ide.nav_back.iter().rev().map(|(p, _)| p)) {
            if !visited.iter().any(|v| workspace::same_path(v, p)) {
                visited.push(p.clone());
            }
        }
        let lookup: HashMap<&Path, usize> = visited
            .iter()
            .enumerate()
            .map(|(r, p)| (p.as_path(), r))
            .collect();
        let mut rank = HashMap::new();
        let mut found = std::collections::HashSet::new();
        for (i, c) in self.bar.cands.iter().enumerate() {
            if let Some(r) = lookup.get(c.as_path()) {
                rank.insert(i, *r);
                found.insert(*r);
            }
        }
        // Files the user opened are always searchable, whatever the index or the excludes say.
        for (r, p) in visited.iter().enumerate() {
            if !found.contains(&r) && p.is_file() {
                self.bar.rels.push(
                    ide.root_qualified(p)
                        .unwrap_or_else(|| workspace::relative(&root, p).replace('\\', "/")),
                );
                self.bar.cands.push(p.clone());
                rank.insert(self.bar.cands.len() - 1, r);
            }
        }
        self.bar.recent_rank = rank;
    }

    fn file_rows(&mut self, ide: &mut Ide, app: &mut App, q: &str) -> Vec<BarRow> {
        let _s = crate::perf::span("bar.files");
        self.refresh_files(ide, app);
        if ide.project_root.is_none() {
            self.bar.note = "Open a project folder to search its files".into();
            return Vec::new();
        }
        let fq = qb::parse_file_query(q);
        let max = self.max_rows(ide);
        let recent_first = setting_bool(ide, SET_RECENT_FIRST, true);
        let rank = std::mem::take(&mut self.bar.recent_rank);
        let rr = &rank;
        let none_recent = |_: usize| None;
        let recent = |i: usize| rr.get(&i).copied();
        let hits: Vec<Hit> = if recent_first && fq.pattern.trim().is_empty() && fq.exts.is_empty() {
            // Empty box: what is open and was visited, then the rest.
            let mut lead: Vec<(usize, usize)> = rr.iter().map(|(i, r)| (*r, *i)).collect();
            lead.sort();
            let mut hits: Vec<Hit> = lead
                .iter()
                .map(|(_, i)| Hit {
                    index: *i,
                    score: 0,
                    positions: Vec::new(),
                })
                .collect();
            let lead_n = hits.len();
            hits.extend(
                qb::rank_files(&fq, &self.bar.rels, &none_recent, max + lead_n)
                    .into_iter()
                    .filter(|h| !rr.contains_key(&h.index))
                    .take(max.saturating_sub(lead_n)),
            );
            hits
        } else if recent_first {
            qb::rank_files(&fq, &self.bar.rels, &recent, max)
        } else {
            qb::rank_files(&fq, &self.bar.rels, &none_recent, max)
        };
        let lead_n = if fq.pattern.trim().is_empty() && fq.exts.is_empty() {
            rr.len().min(hits.len())
        } else {
            0
        };
        let mut rows: Vec<BarRow> = Vec::with_capacity(hits.len());
        for (k, h) in hits.iter().enumerate() {
            let rel = &self.bar.rels[h.index];
            let path = self.bar.cands[h.index].clone();
            let (dir, name) = match rel.rsplit_once('/') {
                Some((d, n)) => (d.to_string(), n.to_string()),
                None => (String::new(), rel.clone()),
            };
            let before = rel.chars().count() - name.chars().count();
            let mut row = BarRow::new(name, Go::File(path.clone(), fq.at));
            row.positions = h
                .positions
                .iter()
                .filter(|p| **p as usize >= before)
                .map(|p| p - before as u32)
                .collect();
            row.detail = dir;
            row.full = rel.clone();
            row.icon = ccl::filekind::path_kind(&path, false).reference();
            row.tint = ide.tree_decoration(&path).and_then(|d| d.color);
            if let Some((l, c)) = fq.at {
                row.badge = format!(
                    ":{l}{}",
                    if c > 1 {
                        format!(":{c}")
                    } else {
                        String::new()
                    }
                );
            }
            row.section_end = lead_n > 0 && k + 1 == lead_n && hits.len() > lead_n;
            rows.push(row);
        }
        self.bar.recent_rank = rank;
        let _ = app;
        if self.bar.indexing {
            self.bar.note = format!("{} files so far", rows.len());
        } else if self.bar.rels.len() > 5000 {
            self.bar.note = format!("{} of {} files", rows.len(), self.bar.rels.len());
        }
        rows
    }

    // ---- commands --------------------------------------------------------------------

    fn command_rows(&mut self, ide: &mut Ide, app: &mut App, q: &str) -> Vec<BarRow> {
        let _s = crate::perf::span("bar.commands");
        if self.bar.entries.is_empty() {
            if self.bar.themes.is_none() {
                let dir = super::theme::themes_dir_of(ide.settings_file.as_deref());
                // FEATB-11: never read the disk here; the theme feature fills the cache.
                self.bar.themes = Some(
                    crate::vsctheme::catalog_if_cached(dir.as_deref())
                        .map(|c| c.to_vec())
                        .unwrap_or_else(crate::vsctheme::bundled_entries),
                );
            }
            let mut all = ide.command_catalog(app);
            all.extend(ide.dynamic_catalog(self.bar.themes.as_deref().unwrap_or_default()));
            self.bar.entries = all;
        } else {
            // The state of the commands is read again for each query (a menu item may have been enabled).
            let fresh = ide.command_catalog(app);
            for e in &mut self.bar.entries {
                if let Some(f) = fresh.iter().find(|f| f.id == e.id) {
                    e.enabled = f.enabled;
                    e.checked = f.checked;
                    e.shortcut = f.shortcut;
                    e.reason = f.reason;
                }
            }
        }
        let recent = self.recent_commands(ide);
        let labels: Vec<String> = self.bar.entries.iter().map(|e| e.name.clone()).collect();
        let rank = |i: usize| recent.iter().position(|r| *r == self.bar.entries[i].id);
        let recent_first = setting_bool(ide, SET_RECENT_FIRST, true);
        let none = |_: usize| None;
        let hits = if recent_first {
            qb::rank_labels(q, &labels, &rank, self.max_rows(ide))
        } else {
            qb::rank_labels(q, &labels, &none, self.max_rows(ide))
        };
        let lead = if q.trim().is_empty() && recent_first {
            hits.iter().take_while(|h| rank(h.index).is_some()).count()
        } else {
            0
        };
        hits.iter()
            .enumerate()
            .map(|(k, h)| {
                let e = &self.bar.entries[h.index];
                let mut row = BarRow::new(
                    e.name.clone(),
                    match &e.action {
                        CatalogAction::Command(c) => Go::Command(*c, e.id.clone()),
                        a => Go::Entry(a.clone()),
                    },
                );
                row.positions = h.positions.clone();
                row.prefix_chars = e
                    .name
                    .rfind(": ")
                    .map_or(0, |i| e.name[..i + 2].chars().count());
                row.key = if e.shortcut.key.is_some() {
                    ccl::widgetset::display_shortcut(&e.shortcut.to_string())
                } else {
                    String::new()
                };
                row.enabled = e.enabled;
                row.detail = if e.enabled {
                    e.menu_path.clone()
                } else {
                    e.reason.to_string()
                };
                if let Some(on) = e.checked {
                    row.badge = if on { "on".into() } else { "off".into() };
                }
                row.icon = match e.action {
                    CatalogAction::Command(_) => "terminal",
                    CatalogAction::OpenRecent(_) => "folder-open",
                    CatalogAction::SwitchTo(_) => "file",
                    CatalogAction::Theme(_) => "palette",
                    CatalogAction::NewProject(_) => "folder-plus",
                    CatalogAction::BarMode(_) => "search",
                }
                .to_string();
                row.section_end = lead > 0 && k + 1 == lead && hits.len() > lead;
                row
            })
            .collect()
    }

    // ---- symbols, lines, text, settings ------------------------------------------------

    fn symbol_rows(&mut self, ide: &mut Ide, app: &mut App, q: &str) -> Vec<BarRow> {
        let Some(path) = ide.active_path(app) else {
            self.bar.note = "Symbols need a code tab".into();
            return Vec::new();
        };
        let syms = ide.outline_symbols(&path);
        if syms.is_empty() {
            // No language server answer: the definitions a line scan finds.
            let Some(e) = ide.active_editor(app) else {
                return Vec::new();
            };
            let found = qb::scan_symbols(&app[e].text());
            let labels: Vec<String> = found.iter().map(|s| s.name.clone()).collect();
            let none = |_: usize| None;
            return qb::rank_labels(q, &labels, &none, 200)
                .into_iter()
                .map(|h| {
                    let s = &found[h.index];
                    let detail = if s.container.is_empty() {
                        s.kind.clone()
                    } else {
                        format!("{}  in {}", s.kind, s.container)
                    };
                    let mut r = BarRow::new(
                        s.name.clone(),
                        Go::Symbol(path.clone(), TextPos::new(s.line, s.col)),
                    )
                    .detail(detail)
                    .icon("box");
                    r.positions = h.positions;
                    r
                })
                .collect();
        }
        let flat = crate::nav::flatten(&syms);
        let mut stack: Vec<(usize, String)> = Vec::new();
        let mut info: Vec<(String, String, TextPos)> = Vec::new();
        for (depth, s) in &flat {
            stack.truncate(*depth);
            let container = stack.last().map(|(_, n)| n.clone()).unwrap_or_default();
            info.push((
                s.name.clone(),
                if container.is_empty() {
                    s.kind.to_string()
                } else {
                    format!("{}  in {container}", s.kind)
                },
                s.at,
            ));
            stack.push((*depth, s.name.clone()));
        }
        let labels: Vec<String> = info.iter().map(|i| i.0.clone()).collect();
        let none = |_: usize| None;
        qb::rank_labels(q, &labels, &none, 200)
            .into_iter()
            .map(|h| {
                let (name, detail, at) = &info[h.index];
                let mut r = BarRow::new(name.clone(), Go::Symbol(path.clone(), *at))
                    .detail(detail.clone())
                    .icon("box");
                r.positions = h.positions;
                r
            })
            .collect()
    }

    fn line_rows(&mut self, ide: &mut Ide, app: &mut App, q: &str) -> Vec<BarRow> {
        let Some(e) = ide.active_editor(app) else {
            let mut r =
                BarRow::new("Go to Line works in a code tab", Go::Nothing).icon("text-cursor");
            r.enabled = false;
            return vec![r];
        };
        let count = app[e].line_count().max(1);
        match qb::parse_line(q) {
            Some((l, c)) => {
                let l = l.clamp(1, count);
                vec![
                    BarRow::new(
                        format!(
                            "Go to line {l}{}",
                            if c > 1 {
                                format!(", column {c}")
                            } else {
                                String::new()
                            }
                        ),
                        Go::Line(l, c),
                    )
                    .detail(format!("of {count}"))
                    .icon("text-cursor"),
                ]
            }
            None => {
                let mut r = BarRow::new(
                    format!("Type a line number between 1 and {count} (:42 or :42:7)"),
                    Go::Nothing,
                )
                .icon("text-cursor");
                r.enabled = false;
                vec![r]
            }
        }
    }

    fn help_rows(&self, q: &str) -> Vec<BarRow> {
        let labels: Vec<String> = qb::MODES.iter().map(|m| m.2.to_string()).collect();
        let none = |_: usize| None;
        qb::rank_labels(q, &labels, &none, 20)
            .into_iter()
            .map(|h| {
                let (chars, mode, what, _) = qb::MODES[h.index];
                let shown = if chars.is_empty() {
                    "(nothing)".to_string()
                } else {
                    chars
                        .chars()
                        .map(String::from)
                        .collect::<Vec<_>>()
                        .join(" or ")
                };
                let mut r = BarRow::new(what, Go::Fill(mode.prefix().to_string()))
                    .detail(shown)
                    .icon("info");
                r.positions = h.positions;
                r
            })
            .collect()
    }

    fn recent_rows(&self, ide: &Ide, q: &str) -> Vec<BarRow> {
        let projects = &ide.settings.recent_projects;
        let names: Vec<String> = projects
            .iter()
            .map(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.display().to_string())
            })
            .collect();
        let none = |_: usize| None;
        qb::rank_labels(q, &names, &none, 50)
            .into_iter()
            .map(|h| {
                let mut r = BarRow::new(
                    names[h.index].clone(),
                    Go::Project(projects[h.index].clone()),
                )
                .detail(projects[h.index].display().to_string())
                .icon("folder-open");
                r.positions = h.positions;
                r
            })
            .collect()
    }

    fn setting_rows(&self, q: &str) -> Vec<BarRow> {
        let names: Vec<String> = super::palette::SETTINGS
            .iter()
            .map(|s| s.0.to_string())
            .collect();
        let none = |_: usize| None;
        qb::rank_labels(q, &names, &none, 50)
            .into_iter()
            .map(|h| {
                let (_, page, place) = super::palette::SETTINGS[h.index];
                let mut r = BarRow::new(names[h.index].clone(), Go::Setting(h.index))
                    .detail(format!("Tools > Options > {page} > {place}"))
                    .icon("settings");
                r.positions = h.positions;
                r
            })
            .collect()
    }

    /// `%text`: Find in Files on a worker thread; the hits replace the rows when they come.
    fn text_search(&mut self, ide: &mut Ide, app: &mut App, q: &str) {
        let Some(root) = ide.project_root.clone() else {
            self.bar.note = "Open a project folder to search its files".into();
            return;
        };
        if q.trim().chars().count() < 2 {
            self.bar.note = "Type at least two characters".into();
            return;
        }
        let Ok(re) = workspace::search_regex(q.trim(), workspace::FindOptions::default()) else {
            return;
        };
        // The text of the tabs with unsaved changes is what is searched.
        let open: HashMap<PathBuf, String> = ide
            .docs
            .iter()
            .filter(|d| app[d.editor].modified())
            .map(|d| (d.path.clone(), app[d.editor].text()))
            .collect();
        let (me, epoch) = (ide.me(), self.bar.epoch);
        // A workspace: every root, each file shown as `root name/relative path`.
        let roots: Vec<(PathBuf, Option<String>)> = if ide.workspace().is_multi() {
            ide.roots()
                .iter()
                .filter(|r| !r.is_missing())
                .map(|r| (r.path.clone(), Some(r.display_name())))
                .collect()
        } else {
            vec![(root.clone(), None)]
        };
        self.bar.note = "Searching...".into();
        // The older search stops reading files; this one has its own flag.
        self.stop_text_search();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.bar.cancel = Some(cancel.clone());
        ccl::par::spawn_ui(
            app,
            "bar.text",
            move || {
                // A stopped search finds nothing in the files that are left: an empty text has
                // no hits and costs no read.
                let get = |p: &Path| {
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        Some(String::new())
                    } else {
                        open.get(p).cloned()
                    }
                };
                let mut all = Vec::new();
                for (root, name) in &roots {
                    let left = 200usize.saturating_sub(all.len());
                    if left == 0 {
                        break;
                    }
                    all.extend(
                        workspace::find_in_files(root, &re, left, &get)
                            .into_iter()
                            .map(|h| {
                                let rel = workspace::relative(root, &h.path);
                                (
                                    match name {
                                        Some(n) => format!("{n}/{}", rel.replace('\\', "/")),
                                        None => rel,
                                    },
                                    h,
                                )
                            }),
                    );
                }
                all
            },
            move |app, hits| {
                bar_dispatch(app, me, move |f, ide, app| {
                    if f.bar.epoch != epoch || f.bar.popup.is_none() {
                        return None;
                    }
                    let rows: Vec<BarRow> = hits
                        .into_iter()
                        .map(|(rel, h)| {
                            let mut r = BarRow::new(
                                h.line_text.trim().to_string(),
                                Go::Text(h.path.clone(), h.line, h.column),
                            )
                            .detail(format!("{}:{}", rel.replace('\\', "/"), h.line))
                            .icon("search");
                            r.tint = ide.tree_decoration(&h.path).and_then(|d| d.color);
                            r
                        })
                        .collect();
                    f.bar.note.clear();
                    f.show_rows(app, rows, true);
                    None
                });
            },
        );
    }

    /// `#name`: the language server's workspace symbols.
    fn workspace_symbols(&mut self, ide: &mut Ide, _app: &mut App, q: &str) {
        if q.trim().is_empty() {
            return;
        }
        let (me, epoch) = (ide.me(), self.bar.epoch);
        // The rows of every session's answer, as they come (a workspace asks one session per language and root).
        let shown: std::rc::Rc<std::cell::RefCell<Vec<BarRow>>> = Default::default();
        let mk = move || -> lsp::LspReply {
            let shown = shown.clone();
            Box::new(move |_ide: &mut Ide, app: &mut App, r| {
                // An error or an empty answer ends the wait as well.
                let answer = r.and_then(|v| {
                    crate::lsp::LspClient::parse::<lsp_types::request::WorkspaceSymbolRequest>(v)
                        .map_err(|e| e.to_string())
                });
                let resp = match answer {
                    Ok(Some(resp)) => resp,
                    other => {
                        let note = match other {
                            Err(e) => format!("The language server could not answer: {e}"),
                            _ => String::new(),
                        };
                        bar_dispatch(app, me, move |f, _ide, app| {
                            if f.bar.epoch == epoch
                                && f.bar.popup.is_some()
                                && f.bar.rows.is_empty()
                            {
                                f.bar.note = note;
                                f.show_rows(app, Vec::new(), true);
                            }
                            None
                        });
                        return;
                    }
                };
                let mut rows: Vec<BarRow> = Vec::new();
                let mut add = |name: String,
                               kind: lsp_types::SymbolKind,
                               container: Option<String>,
                               loc: lsp_types::Location| {
                    // FEATB-30: the file name, not the percent-encoded URI tail.
                    let file = crate::lsp::uri_to_path(&loc.uri)
                        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .unwrap_or_else(|| {
                            loc.uri
                                .path()
                                .as_str()
                                .rsplit('/')
                                .next()
                                .unwrap_or_default()
                                .to_string()
                        });
                    let detail = match container.filter(|c| !c.is_empty()) {
                        Some(c) => format!("{}  in {c}  ({file})", lsp::symbol_kind_name(kind)),
                        None => format!("{}  ({file})", lsp::symbol_kind_name(kind)),
                    };
                    rows.push(
                        BarRow::new(name, Go::Location(loc))
                            .detail(detail)
                            .icon("box"),
                    );
                };
                match resp {
                    lsp_types::WorkspaceSymbolResponse::Flat(f) => f
                        .into_iter()
                        .for_each(|s| add(s.name, s.kind, s.container_name, s.location)),
                    lsp_types::WorkspaceSymbolResponse::Nested(n) => {
                        for s in n {
                            if let lsp_types::OneOf::Left(loc) = s.location {
                                add(s.name, s.kind, s.container_name, loc);
                            }
                        }
                    }
                }
                let rows = {
                    let mut all = shown.borrow_mut();
                    all.extend(rows);
                    all.truncate(200);
                    all.clone()
                };
                bar_dispatch(app, me, move |f, _ide, app| {
                    if f.bar.epoch != epoch || f.bar.popup.is_none() {
                        return None;
                    }
                    f.bar.note.clear();
                    f.show_rows(app, rows, true);
                    None
                });
            })
        };
        let qq = q.to_string();
        let asked = if ide.workspace().is_multi() {
            let q2 = qq.clone();
            let mut mk = mk;
            ide.lsp_request_every_session(move |c| c.workspace_symbols(&q2), &mut mk) > 0
        } else {
            self.lsp_ask(ide, qq, mk())
        };
        if asked {
            self.bar.note = "Asking the language server...".into();
            self.bar.asked = Some((epoch, Instant::now()));
        } else {
            self.bar.note =
                "Project symbols need the project's language server (a Rust, Nim or Zig project)"
                    .into();
        }
    }

    fn lsp_ask(&mut self, ide: &mut Ide, q: String, reply: lsp::LspReply) -> bool {
        ide.lsp_request_project(move |c| c.workspace_symbols(&q), reply)
    }

    // ---- keys and accepting ------------------------------------------------------------

    /// A key the bar's form took before the box.
    pub(super) fn bar_key(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        key: VirtualKey,
        shift: ShiftState,
    ) -> Option<Run> {
        let (ctrl, shifted, alt) = (
            shift.contains(ShiftKey::Ctrl),
            shift.contains(ShiftKey::Shift),
            shift.contains(ShiftKey::Alt),
        );
        let n = self.bar.rows.len();
        let sel = self
            .bar
            .list
            .and_then(|l| app.get::<PaletteList>(l))
            .and_then(|l| l.selected);
        let page = (VISIBLE - 1).max(1) as usize;
        let to = match key {
            VirtualKey::ESCAPE => {
                self.close_bar(ide, app, true);
                return None;
            }
            VirtualKey::RETURN => {
                let row = sel?;
                return self.bar_accept_row(ide, app, row, ctrl, shifted || alt);
            }
            VirtualKey::TAB => {
                self.complete(app);
                return None;
            }
            VirtualKey::UP => sel.map_or(n.saturating_sub(1), |s| {
                if s == 0 { n.saturating_sub(1) } else { s - 1 }
            }),
            VirtualKey::DOWN => sel.map_or(0, |s| if s + 1 >= n { 0 } else { s + 1 }),
            VirtualKey::PRIOR => sel.unwrap_or(0).saturating_sub(page),
            VirtualKey::NEXT => (sel.unwrap_or(0) + page).min(n.saturating_sub(1)),
            VirtualKey::HOME => 0,
            VirtualKey::END => n.saturating_sub(1),
            k if ctrl && k == VirtualKey::from_char('P') => {
                self.open_bar(ide, app, if shifted { Mode::Commands } else { Mode::Files });
                return None;
            }
            _ => return None,
        };
        if n > 0
            && let Some(l) = self.bar.list.and_then(|l| app.get_mut::<PaletteList>(l))
        {
            l.select(to);
        }
        self.preview(ide, app);
        None
    }

    /// Tab: the box takes what all the rows start with.
    fn complete(&mut self, app: &mut App) {
        let Some(e) = self.bar.edit else { return };
        let (mode, _) = qb::parse_mode(&self.bar.query);
        let prefix = if mode == Mode::Files {
            ""
        } else {
            mode.prefix()
        };
        let labels: Vec<String> = self
            .bar
            .rows
            .iter()
            .map(|r| match &r.go {
                Go::File(p, _) if r.full.is_empty() => self
                    .bar
                    .root
                    .as_ref()
                    .map(|root| workspace::relative(root, p).replace('\\', "/"))
                    .unwrap_or_else(|| r.label.clone()),
                Go::File(..) => r.full.clone(),
                _ => r.label.clone(),
            })
            .collect();
        let common = qb::common_prefix(&labels.iter().map(String::as_str).collect::<Vec<_>>());
        let typed = qb::parse_mode(&self.bar.query).1.chars().count();
        if common.chars().count() > typed {
            let text = format!("{prefix}{common}");
            app[Handle::<Edit>::from_id(e)].set_text(&text);
            app[Handle::<Edit>::from_id(e)].set_sel_start(text.chars().count());
        }
    }

    /// With "preview on navigation" the selected file shows in the preview tab.
    fn preview(&mut self, ide: &mut Ide, app: &mut App) {
        if !setting_bool(ide, SET_PREVIEW, false) || self.bar.mode != Some(Mode::Files) {
            return;
        }
        let Some(sel) = self
            .bar
            .list
            .and_then(|l| app.get::<PaletteList>(l))
            .and_then(|l| l.selected)
        else {
            return;
        };
        let Some(Go::File(p, _)) = self.bar.rows.get(sel).map(|r| r.go.clone()) else {
            return;
        };
        if ide.open_file_preview(app, &p) {
            self.bar.previewed = true;
        }
        if let Some(e) = self.bar.edit {
            app.set_focus(e);
        }
    }

    /// Enter (or a click) on row `row`: what to run once the bar is gone.
    pub(super) fn bar_accept_row(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        row: usize,
        side: bool,
        alt: bool,
    ) -> Option<Run> {
        let r = self.bar.rows.get(row)?.clone();
        if !r.enabled {
            // A disabled command says why and stays.
            ide.set_status(app, format!("{} is {}.", r.label, r.detail));
            return None;
        }
        match &r.go {
            Go::Nothing => return None,
            Go::Fill(text) => {
                self.open_bar_text(app, text);
                self.bar_changed(ide, app, text);
                return None;
            }
            Go::Entry(CatalogAction::BarMode(m)) => {
                self.open_bar(ide, app, *m);
                return None;
            }
            _ => {}
        }
        // A preview the user went on from stays.
        self.bar.previewed = false;
        self.close_bar(ide, app, false);
        Some(Run {
            go: r.go,
            side,
            alt,
        })
    }

    fn open_bar_text(&mut self, app: &mut App, text: &str) {
        if let Some(e) = self.bar.edit {
            self.bar.syncing = true;
            app[Handle::<Edit>::from_id(e)].set_text(text);
            app[Handle::<Edit>::from_id(e)].set_sel_start(text.chars().count());
            app[Handle::<Edit>::from_id(e)].set_sel_length(0);
            self.bar.syncing = false;
        }
    }

    /// The bar's own idle: the index finished, or was replaced.
    /// Tells the running text search to stop reading files.
    fn stop_text_search(&mut self) {
        if let Some(c) = self.bar.cancel.take() {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub(super) fn bar_idle(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some((epoch, at)) = self.bar.asked
            && self.bar.popup.is_some()
            && epoch == self.bar.epoch
            && self.bar.note.starts_with("Asking")
            && at.elapsed() > SYMBOL_PATIENCE
        {
            self.bar.asked = None;
            self.bar.note = "The language server has not answered (it may still be loading the project): try again in a moment.".into();
            self.show_rows(app, Vec::new(), true);
        }
        if self.bar.popup.is_some()
            && let Some(due) = self.bar.due.take()
        {
            if debounce_ready(&due, Instant::now(), &self.bar.query) {
                let (mode, q) = qb::parse_mode(&due.1);
                let q = q.to_string();
                self.bar.searches_started += 1;
                match mode {
                    Mode::Text => self.text_search(ide, app, &q),
                    Mode::WorkspaceSymbols => self.workspace_symbols(ide, app, &q),
                    _ => {}
                }
            } else if due.1 == self.bar.query {
                self.bar.due = Some(due);
            }
        }
        if self.bar.popup.is_none() || self.bar.mode != Some(Mode::Files) {
            return;
        }
        let Some(root) = ide.project_root.clone() else {
            return;
        };
        // The folder watch said files came or went: the list is built again in the background.
        if !crate::perf::index::is_fresh(&root) {
            crate::perf::index::prewarm(&root);
        }
        let peeked = crate::perf::index::peek(&root);
        let mut changed = match (&self.bar.index, &peeked) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, Some(_)) => true,
            _ => false,
        };
        // The other roots of a workspace: the same, one by one.
        if ide.workspace().is_multi() {
            for (i, r) in ide.roots().iter().filter(|r| !r.is_missing()).enumerate() {
                if !crate::perf::index::is_fresh(&r.path) {
                    crate::perf::index::prewarm(&r.path);
                }
                changed |= match (self.bar.multi_idx.get(i), crate::perf::index::peek(&r.path)) {
                    (Some(Some(a)), Some(b)) => !Arc::ptr_eq(a, &b),
                    (Some(None), Some(_)) => true,
                    _ => false,
                };
            }
        }
        if changed {
            let q = self.bar.query.clone();
            self.bar_changed(ide, app, &q);
        }
    }
}

/// The keys the bar's form takes before the box does.
pub fn bar_key_is_ours(key: VirtualKey, shift: ShiftState) -> bool {
    let ctrl = shift.contains(ShiftKey::Ctrl);
    matches!(
        key,
        VirtualKey::ESCAPE
            | VirtualKey::RETURN
            | VirtualKey::UP
            | VirtualKey::DOWN
            | VirtualKey::PRIOR
            | VirtualKey::NEXT
            | VirtualKey::TAB
    ) || (ctrl && matches!(key, VirtualKey::HOME | VirtualKey::END))
        || (ctrl && key == VirtualKey::from_char('P'))
}

/// Runs `f` on the palette feature, then what it asks to run, outside the feature.
pub fn bar_dispatch(
    app: &mut App,
    ide: ComponentId,
    f: impl FnOnce(&mut PaletteFeature, &mut Ide, &mut App) -> Option<Run>,
) {
    let run = super::with_feature::<PaletteFeature, _>(app, ide, f).flatten();
    if let Some(run) = run {
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.bar_run(app, run));
    }
}

impl Ide {
    /// Does what a bar row stands for (the bar is closed).
    pub fn bar_run(&mut self, app: &mut App, run: Run) {
        let Run { go, side, alt } = run;
        match go {
            Go::Command(cmd, id) => {
                if alt {
                    // Shift+Enter: where its key is set.
                    self.show_options(app, "Key Mappings");
                    return;
                }
                let mut recent: Vec<String> = self
                    .feature_setting(super::palette::RECENT_SETTING)
                    .unwrap_or_default()
                    .split('|')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                crate::discover::search::note_recent(&mut recent, &id, super::palette::MAX_RECENT);
                self.settings
                    .features
                    .set(super::palette::RECENT_SETTING, recent.join("|"));
                if self.settings_file.is_some() {
                    self.save_settings(app);
                }
                self.execute(app, cmd);
            }
            Go::Entry(CatalogAction::OpenRecent(p)) | Go::Project(p) => self.reopen(app, &p),
            Go::Entry(CatalogAction::SwitchTo(p)) => {
                self.open_file(app, &p, None);
            }
            Go::Entry(CatalogAction::Theme(id)) => {
                self.with_feature::<super::theme::ThemeFeature, _>(app, |f, ide, app| {
                    f.select(ide, app, super::theme::ThemeChoice::Custom(id))
                });
            }
            Go::Entry(CatalogAction::NewProject(key)) => self.start_from_template(app, key),
            Go::Entry(_) | Go::Fill(_) | Go::Nothing => {}
            Go::File(p, at) => {
                let from = self.current_location(app);
                let pos = at.map(|(l, c)| TextPos::new(l.saturating_sub(1), c.saturating_sub(1)));
                if self.open_file(app, &p, pos) {
                    if side && let Some(i) = self.doc_index(&p) {
                        self.split_editor(app, i, false);
                    }
                    if let Some(f) = from {
                        self.push_location(f);
                    }
                }
            }
            Go::Symbol(p, pos) => {
                let from = self.current_location(app);
                self.open_file(app, &p, Some(pos));
                if let Some(f) = from {
                    self.push_location(f);
                }
            }
            Go::Text(p, line, col) => {
                let from = self.current_location(app);
                self.open_file(
                    app,
                    &p,
                    Some(TextPos::new(line.saturating_sub(1), col.saturating_sub(1))),
                );
                if side && let Some(i) = self.doc_index(&p) {
                    self.split_editor(app, i, false);
                }
                if let Some(f) = from {
                    self.push_location(f);
                }
            }
            Go::Location(loc) => {
                if let Some((path, pos)) = self.locations(vec![loc]).first().cloned() {
                    let from = self.current_location(app);
                    self.open_file(app, &path, Some(pos));
                    if let Some(f) = from {
                        self.push_location(f);
                    }
                }
            }
            Go::Line(l, c) => {
                if let Some(e) = self.active_editor(app) {
                    let from = self.current_location(app);
                    let count = app[e].line_count().max(1);
                    app[e].goto(TextPos::new(l.clamp(1, count) - 1, c.saturating_sub(1)));
                    app.set_focus(e.id());
                    if let Some(f) = from {
                        self.push_location(f);
                    }
                }
            }
            Go::Setting(i) => {
                let (name, page, place) = super::palette::SETTINGS[i];
                self.set_status(
                    app,
                    format!("{name}: Tools > Options, the {page} page ({place})."),
                );
                self.show_options(app, page);
            }
        }
    }

    /// Whether the command bar is open (tests).
    pub fn command_bar_open(&self) -> bool {
        self.feature::<PaletteFeature>()
            .is_some_and(|f| f.bar.is_open())
    }
}

/// A row of the open bar, for tests and screen-reader checks.
#[derive(Clone, Debug, PartialEq)]
pub struct BarRowInfo {
    pub label: String,
    pub detail: String,
    pub badge: String,
    pub key: String,
    pub enabled: bool,
}

impl Ide {
    /// The rows of the open bar (empty when closed).
    pub fn command_bar_rows(&self) -> Vec<BarRowInfo> {
        self.feature::<PaletteFeature>()
            .map(|f| {
                f.bar
                    .rows
                    .iter()
                    .map(|r| BarRowInfo {
                        label: r.label.clone(),
                        detail: r.detail.clone(),
                        badge: r.badge.clone(),
                        key: r.key.clone(),
                        enabled: r.enabled,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The row selected in the open bar.
    pub fn command_bar_selected(&self, app: &App) -> Option<usize> {
        self.feature::<PaletteFeature>()
            .and_then(|f| f.bar.list)
            .and_then(|l| app.get::<PaletteList>(l))
            .and_then(|l| l.selected)
    }

    /// The text in the open bar's box.
    pub fn command_bar_text(&self, app: &App) -> String {
        self.feature::<PaletteFeature>()
            .and_then(|f| f.bar.edit)
            .and_then(|e| app.get::<Edit>(e))
            .map(|e| e.text().to_string())
            .unwrap_or_default()
    }

    /// The bar's footer line ("12 results", "Indexing...").
    pub fn command_bar_status(&self, app: &App) -> String {
        self.feature::<PaletteFeature>()
            .and_then(|f| f.bar.foot)
            .and_then(|e| app.get::<ccl::stdctrls::Label>(e))
            .map(|e| e.caption().to_string())
            .unwrap_or_default()
    }
}

impl Ide {
    /// Types `text` into the open bar's box (tests).
    pub fn command_bar_set_text(&mut self, app: &mut App, text: &str) {
        self.with_feature::<PaletteFeature, _>(app, |f, ide, app| {
            f.open_bar_text(app, text);
            f.bar_changed(ide, app, text);
        });
    }
}

/// Tools > Options > Command Bar.
#[derive(Default)]
pub(super) struct BarOptions {
    preview: Option<Handle<CheckBox>>,
    recent: Option<Handle<CheckBox>>,
    exclude: Option<Handle<Edit>>,
    max: Option<Handle<Edit>>,
}

impl OptionsPage for BarOptions {
    fn caption(&self) -> &str {
        "Command Bar"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Ctrl+P and Ctrl+Shift+P");
        self.recent = Some(page.check(
            app,
            "Show recent files and commands first",
            values.get(SET_RECENT_FIRST).is_none_or(|v| v == "true"),
        ));
        self.preview = Some(page.check(
            app,
            "Preview a file in the preview tab as the arrow keys move over it",
            values.get(SET_PREVIEW) == Some("true"),
        ));
        self.exclude = Some(page.edit(
            app,
            "Also leave out (globs, comma separated)",
            values.get(SET_EXCLUDE).unwrap_or_default(),
            Width::Fill,
        ));
        self.max = Some(page.edit(
            app,
            "Most results listed",
            values.get(SET_MAX).unwrap_or("60"),
            Width::Fixed(80),
        ));
        page.note(app, "Files the project's .gitignore lists, build output and version control folders are never searched; a file you have open always is. Examples: *.min.js, vendor, docs/generated.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.recent {
            values.set(
                SET_RECENT_FIRST,
                if app[c].checked() { "true" } else { "false" },
            );
        }
        if let Some(c) = self.preview {
            values.set(SET_PREVIEW, if app[c].checked() { "true" } else { "false" });
        }
        if let Some(e) = self.exclude {
            values.set(SET_EXCLUDE, app[e].text().trim().to_string());
        }
        if let Some(e) = self.max {
            let n = app[e]
                .text()
                .trim()
                .parse::<usize>()
                .unwrap_or(DEFAULT_MAX)
                .clamp(12, 500);
            values.set(SET_MAX, n.to_string());
        }
    }
}

impl Ide {
    /// The open bar's box (tests).
    pub fn command_bar_edit(&self) -> Option<ComponentId> {
        self.feature::<PaletteFeature>().and_then(|f| f.bar.edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ticket id of the original fix: featb 13
    #[test]
    fn a_query_starts_after_a_pause() {
        let t0 = Instant::now();
        let due = (t0 + PAUSE, "%abc".to_string());
        assert!(!debounce_ready(&due, t0, "%abc"), "not before the pause");
        assert!(debounce_ready(&due, t0 + PAUSE, "%abc"));
        assert!(
            !debounce_ready(&due, t0 + PAUSE, "%abcd"),
            "the text moved on"
        );
    }
}
