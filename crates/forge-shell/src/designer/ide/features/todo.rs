//! The TODO window: every `TODO`, `FIXME`, `HACK`... comment of the project in one list.
//!
//! * **Scanning** (`crate::todo`): the comments of the project's files, found on the worker
//!   threads (a progress count in the window, rows as they come), kept in a small on-disk index
//!   so the second open of a project is instant, rescanned per file when the file watcher or a
//!   save says a file changed, and, for the files open in editors, scanned from the editor's text
//!   a moment after typing stops (unsaved changes show up).
//! * **Window**: a virtualized table (Tag, Message, File, Line) that stays smooth with thousands of
//!   rows; scope (current file, open files, project, workspace), grouping, sorting, a filter box
//!   (`tag:fixme file:src/ author:ann`), a toggle per tag with its count, a context menu (open, copy,
//!   mark done, ignore) and the count on the tab and in the status bar.
//! * **Editor**: the tag words are painted as chips inside comments (`CodeEdit::set_tag_chips`),
//!   optionally with a gutter dot; `TODO: Insert TODO Comment` writes `TODO(user): ` in the
//!   language's comment syntax.
//! * Next and previous TODO, export to Markdown, the `list_todos` MCP tool.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::*;
use crate::designer::ide::iconbar::{self, IconBar, tool};
use crate::designer::workspace;
use crate::todo::model::{self, Group, Query, Row, Sort};
use crate::todo::parse::{self, Matcher};
use crate::todo::scan::{self, FileResult, Shared};
use crate::todo::{Config, Item, TagDef, Todo};
use ccl::comctrls::ListView;
use ccl::controls::ControlAccess;
use ccl::extra::{TextPos, TextRange};
use ccl::graphics::Canvas;
use ccl::ownerdraw::DrawItemArgs;
use ccl::stdctrls::{CheckBox, Label, Memo};
use ccl::styles::tokens::{self, DesignTokens};

pub const PAGE: &str = "todo";
pub const SHOW: &str = "Todo.Show";
pub const NEXT: &str = "Todo.Next";
pub const PREVIOUS: &str = "Todo.Previous";
pub const INSERT: &str = "Todo.Insert";
pub const EXPORT: &str = "Todo.Export";
pub const SCAN_SETTINGS: &str = "Todo.ScanSettings";
pub const RESCAN: &str = "Todo.Rescan";
const STATUS: &str = "todo";

const SET_TAGS: &str = "todo.tags";
const SET_CASE: &str = "todo.case_sensitive";
const SET_REGEX: &str = "todo.regex";
const SET_TASKS: &str = "todo.markdown_tasks";
const SET_HIGHLIGHT: &str = "todo.highlight";
const SET_GUTTER: &str = "todo.gutter";
const SET_STATUS: &str = "todo.status";
const SET_HIDE_ZERO: &str = "todo.status_hide_zero";
const SET_SCOPE: &str = "todo.scope";
const SET_GROUP: &str = "todo.group";
const SET_SORT: &str = "todo.sort";
const SET_OFF: &str = "todo.hidden_tags";
/// The options page's caption.
pub const OPTIONS_PAGE: &str = "TODO Tags";
const LAYER: &str = "todo";

/// How long after the last change a file's rescan waits (the watcher's bursts, repeated saves).
const RESCAN_DELAY: Duration = Duration::from_millis(250);
/// How long after typing stops an open editor's text is scanned.
const TYPING_DELAY: Duration = Duration::from_millis(350);
/// A scan starts this long after it was asked for.
const START_DELAY: Duration = Duration::from_millis(350);
/// The list is rebuilt at most this often while results stream in.
const REBUILD_EVERY: Duration = Duration::from_millis(120);

/// What the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    CurrentFile,
    OpenFiles,
    #[default]
    Project,
    Workspace,
}

impl Scope {
    pub const ALL: [Scope; 4] = [
        Scope::CurrentFile,
        Scope::OpenFiles,
        Scope::Project,
        Scope::Workspace,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Scope::CurrentFile => "Current File",
            Scope::OpenFiles => "Open Files",
            Scope::Project => "Project",
            Scope::Workspace => "Workspace",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Scope::CurrentFile => "file",
            Scope::OpenFiles => "open",
            Scope::Project => "project",
            Scope::Workspace => "workspace",
        }
    }
    pub fn parse(s: &str) -> Scope {
        let s = s.to_lowercase().replace([' ', '_', '-'], "");
        match s.as_str() {
            "file" | "currentfile" | "current" => Scope::CurrentFile,
            "open" | "openfiles" => Scope::OpenFiles,
            "workspace" => Scope::Workspace,
            _ => Scope::Project,
        }
    }
}

/// How a tag is drawn.
#[derive(Clone, Debug)]
struct Style {
    icon: String,
    /// The icon and the chip.
    color: Color,
    /// The word as text.
    text: Color,
}

/// What the table's draw handlers read.
#[derive(Default)]
pub struct View {
    todos: Vec<Todo>,
    rels: Vec<String>,
    authors: Vec<String>,
    rows: Vec<Row>,
    styles: HashMap<String, Style>,
    collapsed: HashSet<String>,
    group: Group,
}

/// The TODOs of an open editor, scanned from its text.
struct Buffer {
    items: Vec<Item>,
    /// The editor version `items` are of.
    scanned: u64,
    /// The version a scan was asked for, and the one last seen.
    asked: u64,
    seen: u64,
    changed_at: Instant,
}

struct RunningScan {
    shared: Arc<Shared>,
    cancel: crate::par::CancelToken,
    started: Instant,
}

struct Ui {
    scope: Handle<ComboBox>,
    group: Handle<ComboBox>,
    sort: Handle<ComboBox>,
    filter: Handle<ccl::searchbox::SearchBox>,
    row1: Handle<Panel>,
    row2: Handle<Panel>,
    tag_bar: Handle<Panel>,
    tag_checks: Vec<(String, Handle<CheckBox>)>,
    list: Handle<ListView>,
    empty: Handle<ccl::emptystate::EmptyState>,
    status: Handle<Label>,
    tools: IconBar,
}

pub struct TodoFeature {
    cfg: Config,
    matcher: Option<Arc<Matcher>>,
    /// The regular expression is bad: the message.
    cfg_error: Option<String>,
    /// What the scan found, by file.
    store: HashMap<PathBuf, Vec<Item>>,
    /// Open editors' TODOs, which win over the store.
    buffers: HashMap<PathBuf, Buffer>,
    rev: u64,
    built_rev: u64,
    built_key: String,
    last_build: Instant,
    view: Rc<RefCell<View>>,
    ui: Option<Ui>,
    scan: Option<RunningScan>,
    scanned_files: usize,
    last_scan: Option<(usize, Duration)>,
    last_read: usize,
    /// The roots the running or last scan covers.
    scanned_roots: Vec<PathBuf>,
    pending: Vec<PathBuf>,
    pending_since: Option<Instant>,
    scope: Scope,
    group: Group,
    sort: Sort,
    off: HashSet<String>,
    ignored: HashSet<String>,
    ignore_root: Option<PathBuf>,
    /// Who last changed each line (git blame), by file.
    blame: HashMap<PathBuf, Vec<String>>,
    blame_asked: HashSet<PathBuf>,
    last_idle: Instant,
    token_gen: u64,
    /// Where the index lives (tests set it; else beside the settings file).
    pub cache_dir: Option<PathBuf>,
    user: Option<String>,
    user_asked: bool,
    /// Totals shown on the tab and the status bar.
    pub project_count: usize,
    chips_applied: Option<(Vec<TagDef>, bool, bool)>,
    chips_on: bool,
    gutter_on: bool,
    status_on: bool,
    hide_zero: bool,
    status_text: String,
    /// Counts of the rebuilds (tests).
    pub rebuilds: usize,
}

impl Default for TodoFeature {
    fn default() -> Self {
        TodoFeature {
            cfg: Config::default(),
            matcher: None,
            cfg_error: None,
            store: HashMap::new(),
            buffers: HashMap::new(),
            rev: 1,
            built_rev: 0,
            built_key: String::new(),
            last_build: Instant::now(),
            view: Rc::new(RefCell::new(View::default())),
            ui: None,
            scan: None,
            scanned_files: 0,
            last_scan: None,
            last_read: 0,
            scanned_roots: Vec::new(),
            pending: Vec::new(),
            pending_since: None,
            scope: Scope::Project,
            group: Group::File,
            sort: Sort::Tag,
            off: HashSet::new(),
            ignored: HashSet::new(),
            ignore_root: None,
            blame: HashMap::new(),
            blame_asked: HashSet::new(),
            last_idle: Instant::now(),
            token_gen: 0,
            cache_dir: None,
            user: None,
            user_asked: false,
            project_count: 0,
            chips_applied: None,
            chips_on: true,
            gutter_on: false,
            status_on: true,
            hide_zero: true,
            status_text: String::new(),
            rebuilds: 0,
        }
    }
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The colors of the color setting `token` (a severity name, `accent` or `#RRGGBB`): the icon and chip color, the text color.
pub fn tone_colors(token: &str, t: &DesignTokens) -> (Color, Color) {
    let tone = |x: &ccl::styles::tokens::Tone| (x.icon, x.text);
    match token.to_ascii_lowercase().as_str() {
        "accent" => (t.accent, t.accent_text),
        "error" => tone(&t.severity.error),
        "warning" => tone(&t.severity.warning),
        "info" => tone(&t.severity.info),
        "success" => tone(&t.severity.success),
        "hint" => tone(&t.severity.hint),
        other => match ccl::icons::parse_color(other) {
            Some(c) => (c, ccl::styles::design::ensure_contrast(c, t.surface, 4.5)),
            None => (t.accent, t.accent_text),
        },
    }
}

impl IdeFeature for TodoFeature {
    fn id(&self) -> &'static str {
        "todo"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            // Palette-only: the pane is in View > Tool Windows already (the layout lists every pane).
            CommandSpec::new(SHOW, "TODO: Show TODO Window").key("Shift+Alt+K"),
            CommandSpec::new(NEXT, "TODO: Next TODO").key("Alt+F6"),
            CommandSpec::new(PREVIOUS, "TODO: Previous TODO").key("Shift+Alt+F6"),
            CommandSpec::new(INSERT, "TODO: Insert TODO Comment"),
            CommandSpec::new(EXPORT, "TODO: Export to Markdown"),
            CommandSpec::new(SCAN_SETTINGS, "TODO: Scan Settings..."),
            CommandSpec::new(RESCAN, "TODO: Rescan the Project"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "TODO Tracker",
            place: PagePlace::Bottom,
        }]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 64,
        }]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(TodoOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.read_settings(ide);
        self.build_ui(ide, app);
        self.apply_editor_settings(ide, app);
        if ide.project_root.is_some() {
            self.load_ignored(ide);
            self.start_scan(ide, app);
        }
        self.rebuild(ide, app, true);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                if let Some(u) = &self.ui {
                    app.set_focus(u.list.id());
                }
            }
            NEXT | PREVIOUS => self.step(ide, app, cmd == NEXT),
            INSERT => self.insert_comment(ide, app),
            EXPORT => self.export(ide, app),
            // After this feature is back in its slot: the dialog builds the features' pages.
            SCAN_SETTINGS => {
                let me = ide.component_id();
                app.sender().queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.show_options(app, OPTIONS_PAGE));
                });
            }
            RESCAN => {
                self.start_scan(ide, app);
                self.rebuild(ide, app, true);
            }
            _ => {}
        }
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.execute(ide, app, SHOW);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.last_idle.elapsed() < Duration::from_millis(60) {
            return;
        }
        self.last_idle = Instant::now();
        self.poll(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) => {
                self.store.clear();
                self.blame.clear();
                self.blame_asked.clear();
                self.rev += 1;
                self.load_ignored(ide);
                self.start_scan(ide, app);
                self.rebuild(ide, app, true);
            }
            // Every root is scanned already; only what is shown of them changes.
            IdeEvent::ActiveRootChanged(_) => {
                self.rev += 1;
                self.load_ignored(ide);
                self.rebuild(ide, app, true);
            }
            IdeEvent::ProjectClosed(_) => self.reset(ide, app),
            IdeEvent::FileOpened { path, editor } => {
                self.chips_for(app, *editor);
                self.track(ide, app, path);
                self.decorate(ide, app, path);
            }
            IdeEvent::FileSaved(path) => {
                self.queue_path(path);
            }
            IdeEvent::FileClosed(path) => {
                // The disk's version stays in the store.
                if self.buffers.remove(*path).is_some() {
                    self.rev += 1;
                    self.queue_path(path);
                }
            }
            IdeEvent::ActiveFileChanged(_) if self.scope == Scope::CurrentFile => self.rev += 1,
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached => {
                let before = (self.cfg.clone(), self.cfg_error.clone());
                self.read_settings(ide);
                self.build_tag_bar(ide, app);
                self.apply_editor_settings(ide, app);
                if before.0 != self.cfg {
                    // The open editors' texts are read again with the new tags.
                    for b in self.buffers.values_mut() {
                        b.asked = u64::MAX;
                    }
                    self.start_scan(ide, app);
                }
                self.rev += 1;
                self.rebuild(ide, app, true);
            }
            IdeEvent::Shutdown => {
                if let Some(s) = &self.scan {
                    s.cancel.cancel();
                }
            }
            _ => {}
        }
    }

    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Switched {
            self.reset(ide, app);
        }
    }
}

// ---- settings --------------------------------------------------------------------------------

impl TodoFeature {
    fn read_settings(&mut self, ide: &Ide) {
        let get = |k: &str| ide.feature_setting(k).map(str::to_string);
        let mut cfg = Config::default();
        if let Some(t) = get(SET_TAGS) {
            let tags = Config::parse_tags(&t);
            if !tags.is_empty() {
                cfg.tags = tags;
            }
        }
        cfg.case_sensitive = ide.settings.features.get_bool(SET_CASE, true);
        cfg.regex = get(SET_REGEX).unwrap_or_default();
        cfg.markdown_tasks = ide.settings.features.get_bool(SET_TASKS, false);
        self.cfg_error = None;
        self.matcher = match Matcher::new(&cfg) {
            Ok(m) => Some(Arc::new(m)),
            Err(e) => {
                self.cfg_error = Some(e);
                // The words still work while the expression is being fixed.
                let plain = Config {
                    regex: String::new(),
                    ..cfg.clone()
                };
                Matcher::new(&plain).ok().map(Arc::new)
            }
        };
        if self.cfg_error.is_some() {
            cfg.regex = String::new();
        }
        self.cfg = cfg;
        self.chips_on = Self::highlight_on(ide);
        self.gutter_on = ide.settings.features.get_bool(SET_GUTTER, false);
        self.status_on = ide.settings.features.get_bool(SET_STATUS, true);
        self.hide_zero = ide.settings.features.get_bool(SET_HIDE_ZERO, true);
        self.scope = get(SET_SCOPE).map(|s| Scope::parse(&s)).unwrap_or_default();
        self.group = get(SET_GROUP).map(|s| Group::parse(&s)).unwrap_or_default();
        self.sort = get(SET_SORT).map(|s| Sort::parse(&s)).unwrap_or_default();
        self.off = get(SET_OFF)
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
    }

    fn highlight_on(ide: &Ide) -> bool {
        ide.settings.features.get_bool(SET_HIGHLIGHT, true)
    }

    /// The roots to scan: every root of the workspace (the project folder alone for a single project).
    pub fn scan_roots(&self, ide: &Ide) -> Vec<PathBuf> {
        let roots: Vec<PathBuf> = ide.roots().iter().map(|r| r.path.clone()).collect();
        if roots.is_empty() {
            ide.project_root.iter().cloned().collect()
        } else {
            roots
        }
    }

    /// Whether `p` belongs to the project (the active root); every file without one.
    fn in_project(ide: &Ide, p: &Path) -> bool {
        ide.project_root.as_deref().is_none_or(|r| p.starts_with(r))
    }

    fn cache_folder(&self, ide: &Ide) -> Option<PathBuf> {
        self.cache_dir.clone().or_else(|| {
            ide.settings_file
                .as_ref()
                .and_then(|f| f.parent())
                .map(|d| d.join("todo-cache"))
        })
    }

    /// Chips in every editor, the gutter dots on the open files.
    fn apply_editor_settings(&mut self, ide: &mut Ide, app: &mut App) {
        let on = Self::highlight_on(ide);
        let key = (self.cfg.tags.clone(), self.cfg.case_sensitive, on);
        let tokens_changed = self.token_gen != tokens::generation();
        if self.chips_applied.as_ref() != Some(&key) || tokens_changed {
            self.token_gen = tokens::generation();
            self.chips_applied = Some(key);
            let editors: Vec<Handle<CodeEdit>> = ide.docs.iter().map(|d| d.editor).collect();
            for e in editors {
                self.chips_for(app, e);
            }
        }
        let paths: Vec<PathBuf> = ide.docs.iter().map(|d| d.path.clone()).collect();
        for p in paths {
            self.decorate(ide, app, &p);
        }
        self.refresh_styles();
    }

    fn chips_for(&self, app: &mut App, editor: Handle<CodeEdit>) {
        let t = tokens::current();
        let chips: Vec<ccl::extra::codeedit::TagChip> = if self.chips_on {
            self.cfg
                .tags
                .iter()
                .map(|d| ccl::extra::codeedit::TagChip {
                    word: d.name.clone(),
                    color: tone_colors(&d.color, &t).0,
                })
                .collect()
        } else {
            Vec::new()
        };
        app[editor].set_tag_chips(chips, self.cfg.case_sensitive);
    }
}

// ---- the window --------------------------------------------------------------------------------

pub fn ctl(app: &mut App, id: ComponentId) -> &mut ccl::controls::ControlBase {
    app.control_mut(id).expect("a control").ctl_mut()
}

/// A defer-and-call helper for the controls' handlers.
pub fn queue(
    app: &mut App,
    me: ComponentId,
    sid: ComponentId,
    f: fn(&mut TodoFeature, &mut Ide, &mut App),
) {
    app.defer_until_back(sid, move |app| {
        with_feature::<TodoFeature, _>(app, me, f);
    });
}

impl TodoFeature {
    fn build_ui(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet) = ide.page(PAGE) else { return };
        let panel = |app: &mut App, parent: ComponentId, h: i32| -> Handle<Panel> {
            let p = app.create_control::<Panel>(Some(me), parent);
            app[p].ctl.set_align(Align::Top);
            app[p].ctl.set_height(h);
            app[p].bevel_outer = BevelKind::None;
            p
        };
        let row1 = panel(app, sheet.id(), 26);
        let row2 = panel(app, sheet.id(), 24);
        // Row 1: the scope, the filter, the tool buttons.
        let tools = iconbar::icon_bar(
            app,
            me,
            row1.id(),
            "Todo",
            vec![
                tool(
                    "rescan",
                    "refresh-cw",
                    "Rescan",
                    "",
                    "scan the project's files again",
                )
                .cmd(RESCAN),
                tool(
                    "settings",
                    "settings-2",
                    "Scan Settings",
                    "",
                    "choose the tags, their colors, regular expressions and what to highlight",
                )
                .cmd(SCAN_SETTINGS),
                tool(
                    "export",
                    "file-down",
                    "Export to Markdown",
                    "",
                    "write the list to TODO.md in the project folder",
                )
                .cmd(EXPORT),
                iconbar::SEP,
                tool(
                    "expand",
                    "chevrons-up-down",
                    "Expand All",
                    "",
                    "open every group",
                ),
                tool(
                    "collapse",
                    "chevrons-down-up",
                    "Collapse All",
                    "",
                    "close every group",
                ),
            ],
        );
        {
            let t = &mut app[tools.bar.typed::<ccl::comctrls::ToolBar>()];
            t.ctl.set_align(Align::Right);
            t.ctl.set_width(tools.width);
        }
        let scope = app.create_control::<ComboBox>(Some(me), row1.id());
        {
            let c = &mut app[scope];
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut()
                .set_from_vec(Scope::ALL.iter().map(|s| s.name().to_string()).collect());
            c.set_item_index(
                Scope::ALL
                    .iter()
                    .position(|s| *s == self.scope)
                    .unwrap_or(2) as i32,
            );
            c.ctl.set_align(Align::Left);
            c.ctl.set_width(112);
            c.ctl.set_hint("Which files the list covers: the current file, the open files, the project, or the whole workspace");
            c.ctl.set_show_hint(true);
        }
        let filter = crate::designer::filterbox::filter_box(
            app,
            me,
            row1.id(),
            "Filter: text, tag:fixme, file:src/, author:ann, prio:high",
        );
        app[filter].ctl.set_align(Align::Client);
        // Row 2: the group and sort boxes at the right, a toggle per tag from the left.
        let sort = app.create_control::<ComboBox>(Some(me), row2.id());
        {
            let c = &mut app[sort];
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut()
                .set_from_vec(Sort::ALL.iter().map(|s| s.name().to_string()).collect());
            c.set_item_index(Sort::ALL.iter().position(|s| *s == self.sort).unwrap_or(0) as i32);
            c.ctl.set_align(Align::Right);
            c.ctl.set_width(116);
            c.ctl.set_hint("How the rows are ordered");
            c.ctl.set_show_hint(true);
        }
        let group = app.create_control::<ComboBox>(Some(me), row2.id());
        {
            let c = &mut app[group];
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut()
                .set_from_vec(Group::ALL.iter().map(|s| s.name().to_string()).collect());
            c.set_item_index(
                Group::ALL
                    .iter()
                    .position(|s| *s == self.group)
                    .unwrap_or(1) as i32,
            );
            c.ctl.set_align(Align::Right);
            c.ctl.set_width(110);
            c.ctl
                .set_hint("Group the rows by file, tag, folder or author (from git blame)");
            c.ctl.set_show_hint(true);
        }
        // A narrow pane: the sort box goes first, then the group box (the tag toggles hide themselves).
        let (sort_id, group_id) = (sort.id(), group.id());
        app[row2].ctl.on_resize.set(move |app, sender, _| {
            let w = sender.downcast_ref::<Panel>().map_or(0, |p| p.ctl.width());
            if let Some(c) = app.control_mut(sort_id) {
                c.ctl_mut().set_visible(w >= crate::a11y::scale::px(560));
            }
            if let Some(c) = app.control_mut(group_id) {
                c.ctl_mut().set_visible(w >= crate::a11y::scale::px(420));
            }
        });
        let tag_bar = app.create_control::<Panel>(Some(me), row2.id());
        app[tag_bar].ctl.set_align(Align::Client);
        app[tag_bar].bevel_outer = BevelKind::None;
        // The bottom line: the scan's progress, then the totals.
        let status = app.create_control::<Label>(Some(me), sheet.id());
        app[status].set_align(Align::Bottom);
        app[status].set_caption("");
        let list = app.create_control::<ListView>(Some(me), sheet.id());
        {
            let l = &mut app[list];
            l.set_align(Align::Client);
            l.set_owner_data(true);
            l.set_row_select(true);
            l.set_border_style(BorderStyle::None);
            l.set_auto_sort(false);
            l.add_column("Tag", 112);
            l.add_column("Message", 360);
            l.add_column("File", 220);
            l.add_column("Line", 48);
            if let Some(c) = l.columns_mut().get_mut(1) {
                c.auto_size = true;
                c.min_width = 120;
            }
            if let Some(c) = l.columns_mut().get_mut(3) {
                c.alignment = Alignment::RightJustify;
            }
        }
        // The file column takes a quarter of the width (the message gets the rest).
        app[list].on_resize.set(move |app, sender, _| {
            let w = sender
                .downcast_ref::<ListView>()
                .map_or(0, |l| l.ctl().width());
            let file = (w / 4).clamp(crate::a11y::scale::px(90), crate::a11y::scale::px(320));
            if let Some(l) = app.get_mut::<ListView>(sender.base().id())
                && let Some(c) = l.columns_mut().get_mut(2)
            {
                c.width = file;
            }
        });
        let empty = empty_state::empty_state(
            app,
            me,
            sheet.id(),
            "list-todo",
            "No TODO comments found",
            Some(("Add tags...", IdeCommand::Ext(ExtCommand(SCAN_SETTINGS)))),
        );
        app[empty].ctl.set_visible(false);
        // The rows come from the view; the table draws them itself.
        let view = self.view.clone();
        app[list].on_data.set({
            let view = view.clone();
            move |_app, _s, _c, a| {
                let v = view.borrow();
                match v.rows.get(a.index) {
                    Some(Row::Header { label, count, .. }) => {
                        a.item.caption = label.clone();
                        a.item.sub_items = vec![format!("{count} items")];
                    }
                    Some(Row::Item(i)) => {
                        let t = &v.todos[*i];
                        a.item.caption = t.item.tag.clone();
                        a.item.sub_items = vec![
                            t.item.message.clone(),
                            v.rels[*i].clone(),
                            t.item.line.to_string(),
                        ];
                    }
                    None => {}
                }
            }
        });
        app[list].on_custom_draw_item.set({
            let view = view.clone();
            move |_app, sender, c, a| {
                let Some(l) = sender.downcast_ref::<ListView>() else {
                    return;
                };
                draw_row(&view.borrow(), c, l, a);
            }
        });
        app[list].on_info_tip.set({
            let view = view.clone();
            move |_app, _s, a| {
                let v = view.borrow();
                if let Some(Row::Item(i)) = v.rows.get(a.index) {
                    let t = &v.todos[*i];
                    let who = v
                        .authors
                        .get(*i)
                        .filter(|w| !w.is_empty())
                        .map(|w| format!("\n{w}"))
                        .unwrap_or_default();
                    a.tip = format!(
                        "{}: {}\n{}:{}{who}",
                        t.item.tag, t.item.message, v.rels[*i], t.item.line
                    );
                }
            }
        });
        app[list].on_dbl_click.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.open_selected(ide, app, false)
            })
        });
        app[list].on_click.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.clicked(ide, app)
            })
        });
        app[list].on_key_down.set(move |app, sender, a| {
            let act: Option<fn(&mut TodoFeature, &mut Ide, &mut App)> =
                match (a.key, a.shift.contains(ShiftKey::Ctrl)) {
                    (Some(VirtualKey::RETURN), true) => {
                        Some(|s, ide, app| s.open_selected(ide, app, true))
                    }
                    (Some(VirtualKey::RETURN), false) => {
                        Some(|s, ide, app| s.open_selected(ide, app, false))
                    }
                    (Some(VirtualKey::RIGHT), _) => {
                        Some(|s, ide, app| s.collapse_selected(ide, app, false))
                    }
                    (Some(VirtualKey::LEFT), _) => {
                        Some(|s, ide, app| s.collapse_selected(ide, app, true))
                    }
                    (Some(VirtualKey::DELETE), _) => {
                        Some(|s, ide, app| s.menu(ide, app, MENU_IGNORE))
                    }
                    _ => None,
                };
            if let Some(f) = act {
                a.key = None;
                queue(app, me, sender.base().id(), f);
            }
        });
        app[scope].on_change.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.options_changed(ide, app)
            })
        });
        app[group].on_change.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.options_changed(ide, app)
            })
        });
        app[sort].on_change.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.options_changed(ide, app)
            })
        });
        app[filter].on_change.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.rebuild(ide, app, true)
            })
        });
        for (name, expand) in [("expand", true), ("collapse", false)] {
            let Some(bid) = tools.button(app, name) else {
                continue;
            };
            tools.on(app, name, move |app| {
                app.defer_until_back(bid, move |app| {
                    with_feature::<TodoFeature, _>(app, me, |s, ide, app| {
                        s.collapse_all(ide, app, !expand)
                    });
                });
            });
        }
        // The context menu.
        let popup = app.create::<PopupMenu>(Some(me));
        for (caption, what) in [
            ("&Open\tEnter", MENU_OPEN),
            ("Open to the &Side\tCtrl+Enter", MENU_SIDE),
            ("-", usize::MAX),
            ("&Copy", MENU_COPY),
            ("Copy as &Markdown", MENU_MARKDOWN),
            ("-", usize::MAX),
            ("Mark as &Done", MENU_DONE),
            ("&Ignore This One\tDelete", MENU_IGNORE),
            ("&Restore Ignored TODOs", MENU_UNIGNORE),
            ("-", usize::MAX),
            ("Create &Task from This TODO", MENU_TASK),
        ] {
            let mi = app.create_menu_item(Some(me), popup.id(), caption);
            if what != usize::MAX {
                app[mi].on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.with_feature::<TodoFeature, _>(app, |f, ide, app| {
                            f.menu(ide, app, what)
                        });
                    });
                });
            }
        }
        app[list].popup_menu = Some(popup.id());
        self.ui = Some(Ui {
            scope,
            group,
            sort,
            filter,
            row1,
            row2,
            tag_bar,
            tag_checks: Vec::new(),
            list,
            empty,
            status,
            tools,
        });
        self.apply_row_height(app);
        self.build_tag_bar(ide, app);
    }

    /// The table's row height follows the density (20 px Compact).
    fn apply_row_height(&mut self, app: &mut App) {
        let Some(u) = &self.ui else { return };
        let m = tokens::current().metrics;
        app[u.list].set_item_height(crate::a11y::scale::px(m.row_height));
        // The two strips above the table follow the density as well.
        app[u.row1]
            .ctl
            .set_height(crate::a11y::scale::px(m.control_height + 6));
        app[u.row2]
            .ctl
            .set_height(crate::a11y::scale::px(m.control_height + 2));
        // The tool bar's buttons are bigger in Comfortable density: its width follows.
        let w = u.tools.width * m.toolbar_button.max(iconbar::BUTTON) / iconbar::BUTTON + 8;
        let bar = u.tools.bar.typed::<ccl::comctrls::ToolBar>();
        app[bar].ctl.set_width(crate::a11y::scale::px(w));
    }

    /// A check box per tag with its count; rebuilt when the tags change.
    fn build_tag_bar(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(u) = &mut self.ui else { return };
        let same = u.tag_checks.len() == self.cfg.tags.len()
            && u.tag_checks
                .iter()
                .zip(&self.cfg.tags)
                .all(|((n, _), t)| *n == t.name);
        if same {
            return;
        }
        for (_, c) in u.tag_checks.drain(..) {
            app.destroy(c.id());
        }
        let bar = u.tag_bar;
        let mut checks = Vec::new();
        for t in &self.cfg.tags {
            let c = app.create_control::<CheckBox>(Some(me), bar.id());
            app[c].set_caption(t.name.clone());
            app[c].set_checked(!self.off.contains(&t.name));
            app[c].ctl.set_hint(format!("Show the {} comments", t.name));
            app[c].ctl.set_show_hint(true);
            app[c].ctl.on_click.set(move |app, sender, _| {
                queue(app, me, sender.base().id(), |s, ide, app| {
                    s.tags_toggled(ide, app)
                })
            });
            checks.push((t.name.clone(), c));
        }
        // A narrow pane: the toggles that do not fit go (the filter in the row above stays).
        let bar_id = bar.id();
        app[bar]
            .ctl
            .on_resize
            .set(move |app, _, _| queue(app, me, bar_id, |s, _ide, app| s.fit_tag_bar(app)));
        u.tag_checks = checks;
        self.fit_tag_bar(app);
    }

    /// Places the tag toggles left to right, each as wide as its caption (`TODO 2,858`), and hides the
    /// ones that do not fit.
    fn fit_tag_bar(&mut self, app: &mut App) {
        let Some(u) = &self.ui else { return };
        let room = app[u.tag_bar].ctl.width();
        let mut x = crate::a11y::scale::px(6);
        for (_, c) in &u.tag_checks {
            let w = crate::a11y::scale::px(26 + 8 * app[*c].caption().chars().count() as i32);
            let h = crate::a11y::scale::px(18);
            app[*c].ctl.set_bounds(x, crate::a11y::scale::px(3), w, h);
            app[*c]
                .ctl
                .set_visible(x + w + crate::a11y::scale::px(6) <= room);
            x += w + crate::a11y::scale::px(4);
        }
    }

    fn tags_toggled(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(u) = &self.ui {
            self.off = u
                .tag_checks
                .iter()
                .filter(|(_, c)| !app[*c].checked())
                .map(|(n, _)| n.clone())
                .collect();
        }
        let mut off: Vec<&String> = self.off.iter().collect();
        off.sort();
        let v = off.into_iter().cloned().collect::<Vec<_>>().join(",");
        ide.settings.features.set(SET_OFF, v);
        ide.save_settings(app);
        self.rebuild(ide, app, true);
    }

    fn options_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(u) = &self.ui else { return };
        let pick = |i: i32, n: usize| (i.max(0) as usize).min(n - 1);
        self.scope = Scope::ALL[pick(app[u.scope].item_index(), Scope::ALL.len())];
        self.group = Group::ALL[pick(app[u.group].item_index(), Group::ALL.len())];
        self.sort = Sort::ALL[pick(app[u.sort].item_index(), Sort::ALL.len())];
        ide.settings.features.set(SET_SCOPE, self.scope.id());
        ide.settings.features.set(SET_GROUP, self.group.id());
        ide.settings.features.set(SET_SORT, self.sort.id());
        ide.save_settings(app);
        self.rebuild(ide, app, true);
    }

    /// Sets scope, grouping and sorting from code (tests and the MCP tool).
    pub fn set_view(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        scope: Scope,
        group: Group,
        sort: Sort,
    ) {
        self.scope = scope;
        self.group = group;
        self.sort = sort;
        if let Some(u) = &self.ui {
            app[u.scope]
                .set_item_index(Scope::ALL.iter().position(|s| *s == scope).unwrap_or(2) as i32);
            app[u.group]
                .set_item_index(Group::ALL.iter().position(|s| *s == group).unwrap_or(1) as i32);
            app[u.sort]
                .set_item_index(Sort::ALL.iter().position(|s| *s == sort).unwrap_or(0) as i32);
        }
        self.rebuild(ide, app, true);
    }

    /// Types `text` in the filter box.
    pub fn set_filter(&mut self, ide: &mut Ide, app: &mut App, text: &str) {
        if let Some(u) = &self.ui {
            app[u.filter].set_text(text);
        }
        self.rebuild(ide, app, true);
    }

    fn reset(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(s) = &self.scan {
            s.cancel.cancel();
        }
        self.scan = None;
        self.store.clear();
        self.buffers.clear();
        self.pending.clear();
        self.blame.clear();
        self.blame_asked.clear();
        self.ignored.clear();
        self.ignore_root = None;
        self.rev += 1;
        for p in ide.decorated_files(app, LAYER) {
            ide.set_decorations(app, &p, LAYER, Decorations::default());
        }
        self.rebuild(ide, app, true);
    }
}

const MENU_OPEN: usize = 0;
const MENU_SIDE: usize = 1;
const MENU_COPY: usize = 2;
const MENU_MARKDOWN: usize = 3;
const MENU_DONE: usize = 4;
const MENU_IGNORE: usize = 5;
const MENU_UNIGNORE: usize = 6;
const MENU_TASK: usize = 7;

// ---- drawing -----------------------------------------------------------------------------------

/// `text` cut to `max` pixels with an ellipsis.
pub fn fit(c: &mut dyn Canvas, text: &str, max: i32, font: &Font) -> String {
    if max <= 0 {
        return String::new();
    }
    if c.text_width(text, font) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if c.text_width(&t, font) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "\u{2026}"
}

pub fn draw_row(v: &View, c: &mut dyn Canvas, list: &ListView, a: &mut DrawItemArgs) {
    let Some(row) = v.rows.get(a.index as usize) else {
        return;
    };
    let t = tokens::current();
    let r = a.rect;
    let sel = a.state.selected;
    let focused = a.state.focused || a.state.selected && list.ctl().focused();
    let (bg, fg, dim) = if sel {
        if focused {
            (t.accent, t.on_accent, t.on_accent)
        } else {
            (t.accent_subtle, t.text, t.text_muted)
        }
    } else {
        (t.surface, t.text, t.text_muted)
    };
    c.fill_rect(r, bg);
    let font = Font::default();
    let mut bold = font.clone();
    bold.style.include(FontStyle::Bold);
    let th = c.text_height(&font);
    let ty = r.top + (r.height() - th) / 2;
    let widths = list.column_widths();
    let mut lefts = vec![0];
    for w in &widths {
        lefts.push(lefts.last().copied().unwrap_or(0) + w);
    }
    let pad = 6;
    let icon = (r.height() - 4).clamp(12, 18);
    match row {
        Row::Header { label, count, key } => {
            if !sel {
                c.fill_rect(r, t.face);
            }
            let collapsed = v.collapsed.contains(key);
            let chev = Rect::bounds(r.left + 4, r.top + (r.height() - icon) / 2, icon, icon);
            ccl::icons::draw_named(
                c,
                chev,
                if collapsed {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                dim,
                true,
            );
            let x = chev.right + 4;
            let text = label.to_string();
            c.text_out(
                Point::new(x, ty),
                &text,
                &bold,
                if sel && focused { fg } else { t.text },
            );
            let w = c.text_width(&text, &bold);
            c.text_out(Point::new(x + w + 8, ty), &format!("{count}"), &font, dim);
        }
        Row::Item(i) => {
            let todo = &v.todos[*i];
            let it = &todo.item;
            let st = v.styles.get(&it.tag);
            let (icon_color, word_color) = match st {
                Some(s) if !(sel && focused) => (s.color, s.text),
                _ => (fg, fg),
            };
            // Tag: the colored icon and word.
            let ic = Rect::bounds(
                r.left + lefts[0] + pad,
                r.top + (r.height() - icon) / 2,
                icon,
                icon,
            );
            if let Some(s) = st {
                ccl::icons::draw_named(c, ic, &s.icon, icon_color, true);
            }
            let word = fit(c, &it.tag, widths[0] - icon - pad * 2 - 4, &bold);
            c.text_out(Point::new(ic.right + 4, ty), &word, &bold, word_color);
            // Message: priority marks, author, text.
            let mut x = r.left + lefts[1] + pad;
            let right = r.left + lefts[2] - pad;
            if it.priority > 0 {
                let bang = "!".repeat(it.priority as usize);
                c.text_out(
                    Point::new(x, ty),
                    &bang,
                    &bold,
                    if sel && focused {
                        fg
                    } else {
                        t.severity.error.text
                    },
                );
                x += c.text_width(&bang, &bold) + 4;
            }
            let who = v.authors.get(*i).filter(|a| !a.is_empty());
            if let Some(w) = who {
                let label = format!("{w}:");
                let label = fit(c, &label, (right - x) / 3, &font);
                c.text_out(Point::new(x, ty), &label, &font, dim);
                x += c.text_width(&label, &font) + 6;
            }
            let msg = if it.message.is_empty() {
                "(no message)"
            } else {
                it.message.as_str()
            };
            let msg = fit(c, msg, right - x, &font);
            c.text_out(
                Point::new(x, ty),
                &msg,
                &font,
                if it.message.is_empty() { dim } else { fg },
            );
            // File: the folder dimmed, the name normal.
            let rel = &v.rels[*i];
            let (dir, name) = match rel.rsplit_once('/') {
                Some((d, n)) => (format!("{d}/"), n.to_string()),
                None => (String::new(), rel.clone()),
            };
            let fx = r.left + lefts[2] + pad;
            let fr = r.left + lefts[3] - pad;
            let name_w = c.text_width(&name, &font);
            if name_w >= fr - fx {
                let n = fit(c, &name, fr - fx, &font);
                c.text_out(Point::new(fx, ty), &n, &font, fg);
            } else {
                let d = fit(c, &dir, fr - fx - name_w, &font);
                let dw = c.text_width(&d, &font);
                c.text_out(Point::new(fx, ty), &d, &font, dim);
                c.text_out(Point::new(fx + dw, ty), &name, &font, fg);
            }
            // Line: right aligned.
            let ln = it.line.to_string();
            let lw = c.text_width(&ln, &font);
            c.text_out(
                Point::new(r.left + lefts[4.min(lefts.len() - 1)] - pad - lw, ty),
                &ln,
                &font,
                dim,
            );
        }
    }
    a.handled = true;
}

// ---- scanning ----------------------------------------------------------------------------------

impl TodoFeature {
    /// Scans the project again on the worker threads (rows appear as they come).
    pub fn start_scan(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(s) = &self.scan {
            s.cancel.cancel();
        }
        self.scan = None;
        let roots = self.scan_roots(ide);
        self.scanned_roots = roots.clone();
        if roots.is_empty() || self.matcher.is_none() {
            self.store.clear();
            self.rev += 1;
            return;
        }
        let cancel = crate::par::CancelToken::new();
        let shared = Arc::new(Shared::default());
        let (cfg, cache) = (self.cfg.clone(), self.cache_folder(ide));
        let (c2, s2) = (cancel.clone(), shared.clone());
        let (sender, me) = (app.sender(), ide.component_id());
        let spawned = std::thread::Builder::new()
            .name("todo-scan".into())
            .spawn(move || {
                crate::par::bulk_priority();
                // The first paint, Quick Open's index and the language server go first.
                let until = Instant::now() + START_DELAY;
                while Instant::now() < until && !c2.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                scan::run(&roots, &cfg, cache.as_deref(), &c2, &s2);
                sender.queue(move |app| {
                    with_feature::<TodoFeature, _>(app, me, |f, ide, app| f.poll(ide, app));
                });
            });
        if spawned.is_ok() {
            self.scan = Some(RunningScan {
                shared,
                cancel,
                started: Instant::now(),
            });
        }
        self.scanned_files = 0;
    }

    /// Whether a project scan is running.
    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    /// The last finished scan: files looked at and how long it took.
    pub fn last_scan(&self) -> Option<(usize, Duration)> {
        self.last_scan
    }

    fn apply_results(&mut self, results: Vec<FileResult>) {
        if results.is_empty() {
            return;
        }
        for r in results {
            if r.items.is_empty() {
                self.store.remove(&r.path);
            } else {
                self.store.insert(r.path, r.items);
            }
        }
        self.rev += 1;
    }

    /// Everything that happens between idle ticks: results, open editors, changed files, the table.
    pub fn poll(&mut self, ide: &mut Ide, app: &mut App) {
        let mut finished = false;
        if let Some(s) = &self.scan {
            let results = s.shared.drain();
            self.scanned_files = s.shared.done.load(Ordering::Relaxed);
            if s.shared.finished.load(Ordering::SeqCst) {
                // What was queued between the drain and the flag.
                let rest = s.shared.drain();
                self.last_scan =
                    Some((s.shared.total.load(Ordering::Relaxed), s.started.elapsed()));
                self.last_read = s.shared.read.load(Ordering::Relaxed);
                finished = true;
                self.apply_results(results);
                self.apply_results(rest);
            } else {
                self.apply_results(results);
            }
        }
        if finished {
            self.scan = None;
        }
        // Folders added to or removed from the workspace.
        if self.scan.is_none() && self.scan_roots(ide) != self.scanned_roots {
            let now = self.scan_roots(ide);
            self.store
                .retain(|p, _| now.iter().any(|r| p.starts_with(r)));
            self.start_scan(ide, app);
        }
        self.service_buffers(ide, app);
        self.service_pending(ide, app);
        if self.token_gen != tokens::generation() {
            self.apply_editor_settings(ide, app);
            self.apply_row_height(app);
            self.rev += 1;
        }
        let due = self.last_build.elapsed() >= REBUILD_EVERY;
        if finished || due {
            self.rebuild(ide, app, finished);
        } else {
            self.progress_text(ide, app);
        }
    }

    // ---- open editors ------------------------------------------------------------------------

    /// Starts following the editor of `path` (its text is scanned, not the disk's).
    fn track(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        if !parse::is_scannable(path) {
            return;
        }
        let Some(e) = ide.editor_of(path) else { return };
        let ver = app[e].version();
        self.buffers
            .entry(path.to_path_buf())
            .or_insert_with(|| Buffer {
                items: self.store.get(path).cloned().unwrap_or_default(),
                scanned: u64::MAX,
                asked: u64::MAX,
                seen: ver,
                changed_at: Instant::now()
                    .checked_sub(TYPING_DELAY)
                    .unwrap_or_else(Instant::now),
            });
    }

    fn service_buffers(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(m) = self.matcher.clone() else {
            return;
        };
        let docs: Vec<(PathBuf, Handle<CodeEdit>)> = ide
            .docs
            .iter()
            .map(|d| (d.path.clone(), d.editor))
            .collect();
        // A tab closed without the event (a project switch).
        let open: HashSet<&PathBuf> = docs.iter().map(|(p, _)| p).collect();
        let before = self.buffers.len();
        self.buffers.retain(|p, _| open.contains(p));
        if self.buffers.len() != before {
            self.rev += 1;
        }
        for (path, editor) in docs {
            if !parse::is_scannable(&path) || super::largefile::is_large(&path) {
                continue;
            }
            self.track(ide, app, &path);
            let ver = app[editor].version();
            let Some(b) = self.buffers.get_mut(&path) else {
                continue;
            };
            if b.seen != ver {
                b.seen = ver;
                b.changed_at = Instant::now();
            }
            if b.asked == ver || (b.asked != u64::MAX && b.changed_at.elapsed() < TYPING_DELAY) {
                continue;
            }
            b.asked = ver;
            let text = app[editor].text();
            let (me, p2, m2) = (ide.component_id(), path.clone(), m.clone());
            crate::par::spawn_ui(
                app,
                "todo-buffer",
                move || parse::scan_text(&p2, &text, &m2),
                move |app, items| {
                    with_feature::<TodoFeature, _>(app, me, |f, ide, app| {
                        f.buffer_scanned(ide, app, &path, ver, items)
                    });
                },
            );
        }
    }

    fn buffer_scanned(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        ver: u64,
        items: Vec<Item>,
    ) {
        let Some(b) = self.buffers.get_mut(path) else {
            return;
        };
        if b.asked != ver {
            return;
        }
        b.scanned = ver;
        if b.items != items {
            b.items = items;
            self.rev += 1;
        }
        let p = path.to_path_buf();
        self.decorate(ide, app, &p);
    }

    // ---- changed files -----------------------------------------------------------------------

    fn queue_path(&mut self, path: &Path) {
        if !parse::is_scannable(path) {
            return;
        }
        if !self.pending.iter().any(|p| p == path) {
            self.pending.push(path.to_path_buf());
        }
        self.pending_since.get_or_insert_with(Instant::now);
    }

    /// A burst of changes the file watcher saw (called by the IDE's disk watch).
    pub fn disk_changed(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        batch: &crate::workflow::watch::Batch,
    ) {
        use crate::workflow::watch::Change;
        let roots = self.scan_roots(ide);
        if roots.is_empty() {
            return;
        }
        if batch.rescan {
            self.start_scan(ide, app);
            return;
        }
        for (p, c) in &batch.changes {
            if !roots.iter().any(|r| p.starts_with(r)) {
                continue;
            }
            match c {
                Change::Removed => {
                    // A removed folder takes its files.
                    let before = self.store.len();
                    self.store.retain(|k, _| !k.starts_with(p));
                    if self.store.len() != before {
                        self.rev += 1;
                    }
                }
                _ => self.queue_path(p),
            }
        }
    }

    fn service_pending(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(since) = self.pending_since else {
            return;
        };
        if since.elapsed() < RESCAN_DELAY
            || self.scan.is_some()
                && self.pending.len() < 64
                && since.elapsed() < Duration::from_secs(2)
        {
            return;
        }
        let Some(m) = self.matcher.clone() else {
            return;
        };
        let paths = std::mem::take(&mut self.pending);
        self.pending_since = None;
        let me = ide.component_id();
        crate::par::spawn_ui(
            app,
            "todo-rescan",
            move || scan::scan_paths(&paths, &m),
            move |app, results| {
                with_feature::<TodoFeature, _>(app, me, |f, _ide, _app| f.apply_results(results));
            },
        );
    }

    /// Blame, in the background: who wrote the lines of `files` (for grouping and filtering by author).
    fn ask_blame(&mut self, ide: &mut Ide, app: &mut App, files: Vec<PathBuf>) {
        let Some(root) = ide.project_root.clone() else {
            return;
        };
        // `git blame` runs the repository's own textconv drivers: not in Restricted Mode (FEATA-01).
        if !ide.path_trusted(&root) {
            return;
        }
        let todo: Vec<PathBuf> = files
            .into_iter()
            .filter(|p| !self.blame_asked.contains(p) && p.starts_with(&root))
            .take(400)
            .collect();
        if todo.is_empty() {
            return;
        }
        self.blame_asked.extend(todo.iter().cloned());
        let me = ide.component_id();
        crate::par::spawn_ui(
            app,
            "todo-blame",
            move || {
                let Some(git) = crate::vcs::git::Git::find() else {
                    return Vec::new();
                };
                if git.repo_root(&root).is_none() {
                    return Vec::new();
                }
                crate::par::par_map(&todo, |p| {
                    let rel = p
                        .strip_prefix(&root)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let authors: Vec<String> = git
                        .blame(&root, &rel, None)
                        .map(|l| {
                            l.into_iter()
                                .map(|b| {
                                    if b.uncommitted() {
                                        String::new()
                                    } else {
                                        b.author
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (p.clone(), authors)
                })
            },
            move |app, found| {
                with_feature::<TodoFeature, _>(app, me, |f, ide, app| {
                    for (p, a) in found {
                        f.blame.insert(p, a);
                    }
                    f.rev += 1;
                    f.rebuild(ide, app, true);
                });
            },
        );
    }

    // ---- the ignore list ------------------------------------------------------------------------

    fn ignore_file(root: &Path) -> PathBuf {
        root.join(".rust-studio").join("todo-ignore.txt")
    }

    fn load_ignored(&mut self, ide: &Ide) {
        self.ignored.clear();
        self.ignore_root = ide.project_root.clone();
        if let Some(r) = &self.ignore_root
            && let Ok(t) = std::fs::read_to_string(Self::ignore_file(r))
        {
            self.ignored = t
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(str::to_string)
                .collect();
        }
    }

    fn save_ignored(&self) {
        let Some(r) = &self.ignore_root else { return };
        let f = Self::ignore_file(r);
        if self.ignored.is_empty() {
            let _ = std::fs::remove_file(&f);
            return;
        }
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut v: Vec<&String> = self.ignored.iter().collect();
        v.sort();
        let text: String = v.into_iter().map(|s| format!("{s}\n")).collect();
        if let Err(e) = ccl::fsutil::write_atomic(&f, text.as_bytes()) {
            crate::workflow::report_problem(
                "TODO",
                format!("Could not save the ignore list {}: {e}", f.display()),
            );
        }
    }

    /// What identifies a TODO across edits that move it: its file, tag and message.
    fn ignore_key(rel: &str, item: &Item) -> String {
        format!(
            "{rel}|{}|{}",
            item.tag,
            item.message.replace(['\n', '\r'], " ")
        )
    }
}

// ---- the list ----------------------------------------------------------------------------------

impl TodoFeature {
    fn refresh_styles(&mut self) {
        let t = tokens::current();
        let mut styles = HashMap::new();
        for d in &self.cfg.tags {
            let (color, text) = tone_colors(&d.color, &t);
            styles.insert(
                d.name.clone(),
                Style {
                    icon: d.icon.clone(),
                    color,
                    text,
                },
            );
        }
        self.view.borrow_mut().styles = styles;
    }

    /// Every TODO as the editors and the disk say (the open editors' text wins), with the paths of
    /// the scan roots first.
    pub fn all_todos(&self) -> Vec<Todo> {
        let mut out = Vec::new();
        for (p, items) in &self.store {
            if self.buffers.contains_key(p) {
                continue;
            }
            out.extend(items.iter().map(|i| Todo {
                path: p.clone(),
                item: i.clone(),
            }));
        }
        for (p, b) in &self.buffers {
            out.extend(b.items.iter().map(|i| Todo {
                path: p.clone(),
                item: i.clone(),
            }));
        }
        out
    }

    fn progress_text(&mut self, ide: &Ide, app: &mut App) {
        let Some(u) = &self.ui else { return };
        let text = if let Some(s) = &self.scan {
            let total = s.shared.total.load(Ordering::Relaxed);
            if s.shared.walking.load(Ordering::Relaxed) && total == 0 {
                "  Looking for files...".to_string()
            } else {
                format!(
                    "  Scanning {} files...  ({} read)",
                    thousands(total),
                    thousands(s.shared.read.load(Ordering::Relaxed))
                )
            }
        } else if let Some(e) = &self.cfg_error {
            format!("  {e}")
        } else if ide.project_root.is_none() {
            "  Open a folder to find its TODO comments.".to_string()
        } else {
            let v = self.view.borrow();
            let files: HashSet<&PathBuf> = v.todos.iter().map(|t| &t.path).collect();
            let scanned = self
                .last_scan
                .map(|(n, d)| {
                    format!(
                        "  -  {} files scanned in {:.1} s",
                        thousands(n),
                        d.as_secs_f64()
                    )
                })
                .unwrap_or_default();
            format!(
                "  {} TODO{} in {} file{}{}",
                thousands(v.todos.len()),
                if v.todos.len() == 1 { "" } else { "s" },
                thousands(files.len()),
                if files.len() == 1 { "" } else { "s" },
                scanned
            )
        };
        if app[u.status].caption() != text {
            app[u.status].set_caption(text);
        }
    }

    /// Rebuilds the table from the store (`force`: even when nothing it depends on changed).
    pub fn rebuild(&mut self, ide: &mut Ide, app: &mut App, force: bool) {
        let Some(u) = &self.ui else { return };
        let (list, empty, filter_box, tag_checks) =
            (u.list, u.empty, u.filter, u.tag_checks.clone());
        let query_text = app[filter_box].text().to_string();
        let active = ide.active_path(app);
        let key = format!(
            "{:?}|{:?}|{:?}|{query_text}|{}",
            self.scope,
            self.group,
            self.sort,
            if self.scope == Scope::CurrentFile {
                active
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            }
        );
        if !force && self.built_rev == self.rev && self.built_key == key {
            self.progress_text(ide, app);
            return;
        }
        self.built_rev = self.rev;
        self.built_key = key;
        self.last_build = Instant::now();
        self.rebuilds += 1;
        let roots = self.scan_roots(ide);
        let open: HashSet<PathBuf> = ide.docs.iter().map(|d| d.path.clone()).collect();
        let query = Query::parse(&query_text);
        let rel_of = |p: &Path| model::relative_to(&roots, p);
        // Scope, ignore list, counts.
        let in_project = |p: &Path| Self::in_project(ide, p);
        let mut project_count = 0;
        let mut todos: Vec<Todo> = Vec::new();
        let mut rels: Vec<String> = Vec::new();
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut blame_wanted: HashSet<PathBuf> = HashSet::new();
        let need_blame = self.group == Group::Author || !query.authors.is_empty();
        let author_of = |f: &TodoFeature, t: &Todo| -> String {
            t.item
                .author
                .clone()
                .or_else(|| {
                    f.blame
                        .get(&t.path)
                        .and_then(|b| b.get(t.item.line as usize - 1))
                        .filter(|a| !a.is_empty())
                        .cloned()
                })
                .unwrap_or_default()
        };
        let mut shown_authors: Vec<String> = Vec::new();
        let all = self.all_todos();
        for t in all {
            let rel = rel_of(&t.path);
            if self.ignored.contains(&Self::ignore_key(&rel, &t.item)) {
                continue;
            }
            if in_project(&t.path) {
                project_count += 1;
            }
            let in_scope = match self.scope {
                Scope::CurrentFile => active
                    .as_deref()
                    .is_some_and(|a| workspace::same_path(a, &t.path)),
                Scope::OpenFiles => open.contains(&t.path),
                Scope::Project => in_project(&t.path),
                Scope::Workspace => true,
            };
            if !in_scope {
                continue;
            }
            if need_blame && t.item.author.is_none() && !self.blame.contains_key(&t.path) {
                blame_wanted.insert(t.path.clone());
            }
            let author = author_of(self, &t);
            if !query.matches(&t, &rel, Some(&author)) {
                continue;
            }
            *counts.entry(t.item.tag.clone()).or_default() += 1;
            if self.off.contains(&t.item.tag) {
                continue;
            }
            todos.push(t);
            rels.push(rel);
            shown_authors.push(author);
        }
        self.project_count = project_count;
        // Rows.
        let shown: Vec<usize> = (0..todos.len()).collect();
        let collapsed = self.view.borrow().collapsed.clone();
        let authors_ref = &shown_authors;
        let rows = model::arrange(
            &shown,
            &todos,
            &rels,
            &self.cfg,
            (self.group, self.sort),
            &|k| collapsed.contains(k),
            &|i| {
                if authors_ref[i].is_empty() {
                    "(unknown)".to_string()
                } else {
                    authors_ref[i].clone()
                }
            },
        );
        // Keep the picked row.
        let pick = self.picked_key(app, list);
        {
            let mut v = self.view.borrow_mut();
            v.todos = todos;
            v.rels = rels;
            v.authors = shown_authors;
            v.rows = rows;
            v.group = self.group;
        }
        let n = self.view.borrow().rows.len();
        app[list].set_items_count(n);
        if let Some((p, line, tag)) = pick {
            let v = self.view.borrow();
            if let Some(at) = v.rows.iter().position(|r| matches!(r, Row::Item(i) if v.todos[*i].path == p && v.todos[*i].item.line == line && v.todos[*i].item.tag == tag)) {
                drop(v);
                app[list].set_selected(Some(at));
            }
        }
        ctl(app, list.id()).invalidate();
        // The tag toggles with their counts.
        for (name, c) in &tag_checks {
            let n = counts.get(name).copied().unwrap_or(0);
            let cap = format!("{name} {n}");
            if app[*c].caption() != cap {
                app[*c].set_caption(cap);
            }
        }
        self.fit_tag_bar(app);
        // The tab and the status bar.
        let tab = if project_count == 0 {
            "TODO".to_string()
        } else {
            format!("TODO {project_count}")
        };
        if let Some(sheet) = ide.page(PAGE)
            && app[sheet].caption() != tab
        {
            app[sheet].set_caption(tab);
        }
        let status = if !self.status_on || (project_count == 0 && self.hide_zero) {
            String::new()
        } else {
            format!("TODO {project_count}")
        };
        if status != self.status_text {
            self.status_text = status.clone();
            ide.set_status_item(app, STATUS, status);
        }
        // The empty state: nothing in scope (or nothing the filters leave).
        let in_scope_total: usize = counts.values().sum();
        let none = n == 0 && self.scan.is_none();
        let text = if in_scope_total == 0 && query.is_empty() {
            match self.scope {
                Scope::CurrentFile => "No TODO comments in this file",
                Scope::OpenFiles => "No TODO comments in the open files",
                _ => "No TODO comments found",
            }
        } else {
            "No TODO matches the filter"
        };
        if let Some(e) = Some(empty) {
            if none {
                empty_state::set_empty_state(
                    app,
                    e,
                    text,
                    if in_scope_total == 0 && query.is_empty() {
                        Some("Add tags...")
                    } else {
                        None
                    },
                );
            }
            if app[e].ctl.visible() != none {
                app[e].ctl.set_visible(none);
                ctl(app, list.id()).set_visible(!none);
            }
        }
        self.progress_text(ide, app);
        if !blame_wanted.is_empty() {
            self.ask_blame(ide, app, blame_wanted.into_iter().collect());
        }
        self.decorate_all(ide, app);
    }

    fn picked_key(&self, app: &App, list: Handle<ListView>) -> Option<(PathBuf, u32, String)> {
        let at = app[list].selected()?;
        let v = self.view.borrow();
        match v.rows.get(at)? {
            Row::Item(i) => Some((
                v.todos[*i].path.clone(),
                v.todos[*i].item.line,
                v.todos[*i].item.tag.clone(),
            )),
            _ => None,
        }
    }

    /// Gutter dots on the lines with a TODO of every open file (a setting, off by default).
    fn decorate_all(&mut self, ide: &mut Ide, app: &mut App) {
        let paths: Vec<PathBuf> = ide.docs.iter().map(|d| d.path.clone()).collect();
        for p in paths {
            self.decorate(ide, app, &p);
        }
    }

    fn decorate(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let have = ide
            .editor_of(path)
            .is_some_and(|e| app[e].decorations(LAYER).is_some());
        if !self.gutter_on {
            if have {
                ide.set_decorations(app, path, LAYER, Decorations::default());
            }
            return;
        }
        let items: Vec<Item> = match self.buffers.get(path) {
            Some(b) => b.items.clone(),
            None => self.store.get(path).cloned().unwrap_or_default(),
        };
        let t = tokens::current();
        let mut d = Decorations::default();
        let mut lines: HashSet<u32> = HashSet::new();
        for it in &items {
            if !lines.insert(it.line) {
                continue;
            }
            let color = self
                .cfg
                .tag_index(&it.tag)
                .map(|i| tone_colors(&self.cfg.tags[i].color, &t).0)
                .unwrap_or(t.accent);
            d.gutter.push(
                GutterMark::new(it.line as usize - 1, GutterGlyph::Dot, color)
                    .with_tooltip(format!("{}: {}", it.tag, it.message)),
            );
        }
        if d.gutter.is_empty() && !have {
            return;
        }
        ide.set_decorations(app, path, LAYER, d);
    }
}

// ---- actions -----------------------------------------------------------------------------------

impl TodoFeature {
    fn selected_row(&self, app: &App) -> Option<Row> {
        let u = self.ui.as_ref()?;
        let at = app[u.list].selected()?;
        self.view.borrow().rows.get(at).cloned()
    }

    /// The selected TODO as `(file, line, column (both 0-based), message)`, for Tasks.
    pub fn selected_todo_info(&self, app: &App) -> Option<(PathBuf, usize, usize, String)> {
        let (t, _) = self.selected_todo(app)?;
        Some((
            t.path.clone(),
            (t.item.line as usize).saturating_sub(1),
            (t.item.col as usize).saturating_sub(1),
            t.item.message.clone(),
        ))
    }

    fn selected_todo(&self, app: &App) -> Option<(Todo, String)> {
        match self.selected_row(app)? {
            Row::Item(i) => {
                let v = self.view.borrow();
                Some((v.todos[i].clone(), v.rels[i].clone()))
            }
            Row::Header { .. } => None,
        }
    }

    /// The row under a click: a group header folds or unfolds.
    fn clicked(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(Row::Header { key, .. }) = self.selected_row(app) {
            self.toggle_group(ide, app, &key);
        }
    }

    fn toggle_group(&mut self, ide: &mut Ide, app: &mut App, key: &str) {
        {
            let mut v = self.view.borrow_mut();
            if !v.collapsed.remove(key) {
                v.collapsed.insert(key.to_string());
            }
        }
        let at = self.ui.as_ref().and_then(|u| app[u.list].selected());
        self.rebuild(ide, app, true);
        if let (Some(at), Some(u)) = (at, &self.ui) {
            app[u.list].set_selected(Some(at));
        }
    }

    fn collapse_selected(&mut self, ide: &mut Ide, app: &mut App, collapse: bool) {
        if let Some(Row::Header { key, .. }) = self.selected_row(app) {
            let is = self.view.borrow().collapsed.contains(&key);
            if is == collapse {
                return;
            }
            self.toggle_group(ide, app, &key);
        }
    }

    /// Opens or closes every group.
    pub fn collapse_all(&mut self, ide: &mut Ide, app: &mut App, collapse: bool) {
        {
            let mut v = self.view.borrow_mut();
            v.collapsed.clear();
            if collapse {
                let keys: Vec<String> = v
                    .rows
                    .iter()
                    .filter_map(|r| {
                        if let Row::Header { key, .. } = r {
                            Some(key.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                v.collapsed.extend(keys);
            }
        }
        self.rebuild(ide, app, true);
    }

    /// Enter and double click: a TODO opens its file at the line, a group folds.
    pub fn open_selected(&mut self, ide: &mut Ide, app: &mut App, side: bool) {
        match self.selected_row(app) {
            Some(Row::Header { key, .. }) => self.toggle_group(ide, app, &key),
            Some(Row::Item(_)) => {
                if let Some((t, _)) = self.selected_todo(app) {
                    self.open_todo(ide, app, &t, side);
                }
            }
            None => {}
        }
    }

    pub fn open_todo(&mut self, ide: &mut Ide, app: &mut App, t: &Todo, side: bool) {
        let from = ide.current_location(app);
        let at = TextPos::new(
            (t.item.line as usize).saturating_sub(1),
            (t.item.col as usize).saturating_sub(1),
        );
        if !ide.open_file(app, &t.path, Some(at)) {
            ide.set_status(app, format!("Could not open {}", t.path.display()));
            return;
        }
        if side && let Some(i) = ide.doc_index(&t.path) {
            ide.split_editor(app, i, false);
        }
        if let Some(f) = from {
            ide.push_location(f);
        }
    }

    fn menu(&mut self, ide: &mut Ide, app: &mut App, what: usize) {
        if what == MENU_UNIGNORE {
            let n = self.ignored.len();
            self.ignored.clear();
            self.save_ignored();
            self.rev += 1;
            self.rebuild(ide, app, true);
            ide.set_status(
                app,
                if n == 0 {
                    "No TODO is ignored.".to_string()
                } else {
                    format!(
                        "{n} ignored TODO{} came back.",
                        if n == 1 { "" } else { "s" }
                    )
                },
            );
            return;
        }
        let Some((t, rel)) = self.selected_todo(app) else {
            if what == MENU_OPEN || what == MENU_SIDE {
                self.open_selected(ide, app, what == MENU_SIDE);
            } else {
                ide.set_status(app, "Select a TODO first.");
            }
            return;
        };
        match what {
            MENU_OPEN | MENU_SIDE => self.open_todo(ide, app, &t, what == MENU_SIDE),
            MENU_COPY => app.set_clipboard_text(&format!(
                "{}:{}: {}{}",
                t.path.display(),
                t.item.line,
                t.item.tag,
                if t.item.message.is_empty() {
                    String::new()
                } else {
                    format!(": {}", t.item.message)
                }
            )),
            MENU_MARKDOWN => app.set_clipboard_text(&format!(
                "- [ ] **{}** {} ({}:{})",
                t.item.tag, t.item.message, rel, t.item.line
            )),
            MENU_DONE => self.mark_done(ide, app, &t),
            MENU_TASK => {
                let (line, col) = (
                    (t.item.line as usize).saturating_sub(1),
                    (t.item.col as usize).saturating_sub(1),
                );
                ide.with_feature::<super::tasks::TasksFeature, _>(app, |f, ide, app| {
                    f.create_from_todo(ide, app, &t.item.message, &t.path, line, col)
                });
            }
            MENU_IGNORE => {
                self.ignored.insert(Self::ignore_key(&rel, &t.item));
                self.save_ignored();
                self.rev += 1;
                self.rebuild(ide, app, true);
                ide.set_status(
                    app,
                    "Ignored. The context menu's Restore Ignored TODOs brings it back.",
                );
            }
            _ => {}
        }
    }

    /// Ignores the selected TODO (the context menu's item).
    pub fn ignore_selected(&mut self, ide: &mut Ide, app: &mut App) {
        self.menu(ide, app, MENU_IGNORE);
    }

    /// Changes the tag word of `t` to `DONE` in its comment, as one undoable edit in the editor.
    pub fn mark_done(&mut self, ide: &mut Ide, app: &mut App, t: &Todo) {
        let line = (t.item.line as usize).saturating_sub(1);
        let col = (t.item.col as usize).saturating_sub(1);
        if !ide.open_file(app, &t.path, Some(TextPos::new(line, col))) {
            ide.set_status(app, format!("Could not open {}", t.path.display()));
            return;
        }
        let Some(e) = ide.editor_of(&t.path) else {
            return;
        };
        let len = t.item.tag.chars().count();
        let current: String = app[e].line_text(line).chars().skip(col).take(len).collect();
        if !current.eq_ignore_ascii_case(&t.item.tag) {
            ide.set_status(
                app,
                "The comment changed since the scan: the list updates, try again.",
            );
            self.rev += 1;
            return;
        }
        let word = if current.chars().all(|c| c.is_lowercase()) {
            "done"
        } else {
            "DONE"
        };
        let edits = [(TextRange::on_line(line, col, col + len), word.to_string())];
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.apply_edits(app, &edits));
        ide.set_status(
            app,
            format!("{} marked as done (Ctrl+Z undoes it).", t.item.tag),
        );
    }

    /// Alt+F6 / Shift+Alt+F6: the next or previous TODO after the caret, in the file and then the project.
    fn step(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        let roots = self.scan_roots(ide);
        let mut all: Vec<(String, Todo)> = self
            .all_todos()
            .into_iter()
            .map(|t| (model::relative_to(&roots, &t.path), t))
            .filter(|(rel, t)| {
                !self.ignored.contains(&Self::ignore_key(rel, &t.item))
                    && !self.off.contains(&t.item.tag)
            })
            .collect();
        if all.is_empty() {
            ide.set_status(app, "No TODO comments found.");
            return;
        }
        all.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.item.line.cmp(&b.1.item.line))
                .then(a.1.item.col.cmp(&b.1.item.col))
        });
        let here = ide.active_path(app).map(|p| model::relative_to(&roots, &p));
        let caret = ide.active_editor(app).map(|e| app[e].selection().end);
        let pos = match (&here, caret) {
            (Some(rel), Some(c)) => (rel.clone(), c.line as u32 + 1, c.col as u32 + 1),
            _ => (String::new(), 0, 0),
        };
        let key = |x: &(String, Todo)| (x.0.clone(), x.1.item.line, x.1.item.col);
        let n = all.len();
        let at = if forward {
            let i = all.partition_point(|x| key(x) <= pos);
            i % n
        } else {
            let i = all.partition_point(|x| key(x) < pos);
            (i + n - 1) % n
        };
        let t = all[at].1.clone();
        self.open_todo(ide, app, &t, false);
        ide.set_status(
            app,
            format!("{} {} of {}: {}", t.item.tag, at + 1, n, t.item.message),
        );
    }

    /// 'TODO: Insert TODO Comment': `TODO(user): ` in the language's comment syntax at the caret.
    fn insert_comment(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(e), Some(path)) = (ide.active_editor(app), ide.active_path(app)) else {
            ide.set_status(app, "Open a code file first.");
            return;
        };
        let tag = self
            .cfg
            .tags
            .iter()
            .find(|t| t.name == "TODO")
            .or(self.cfg.tags.first())
            .map_or("TODO".to_string(), |t| t.name.clone());
        let user = self.user_name(ide, app);
        let (mut text, back) = parse::comment_template(&path, &tag, &user);
        let sel = app[e].selection();
        let before: Option<char> = app[e]
            .line_text(sel.start.line)
            .chars()
            .nth(sel.start.col.wrapping_sub(1));
        if sel.start.col > 0 && before.is_some_and(|c| !c.is_whitespace()) {
            text.insert(0, ' ');
        }
        let len = text.chars().count();
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
            ed.insert_text(app, &text);
            let end = ed.selection().end;
            let col = end.col.saturating_sub(back);
            ed.goto(TextPos::new(end.line, col));
        });
        let _ = len;
        app.set_focus(e.id());
    }

    /// The name for `TODO(name)`: git's `user.name`, else the operating system's user.  Git is asked
    /// once on a worker (FEATA-11); until it answers the operating system's user is used.
    fn user_name(&mut self, ide: &Ide, app: &mut App) -> String {
        if let Some(u) = &self.user {
            return u.clone();
        }
        if !self.user_asked {
            self.user_asked = true;
            // Not in an untrusted folder: its `.git/config` is not ours to run (FEATA-01).
            let dir = ide
                .project_root
                .clone()
                .filter(|r| ide.path_trusted(r))
                .unwrap_or_else(std::env::temp_dir);
            let me = ide.component_id();
            crate::par::spawn_ui(
                app,
                "todo-user",
                move || {
                    crate::vcs::git::Git::find().and_then(|g| {
                        let o = g.run(&dir, &["config", "user.name"]);
                        o.ok.then(|| o.stdout.trim().to_string())
                            .filter(|s| !s.is_empty())
                    })
                },
                move |app, name| {
                    with_feature::<TodoFeature, _>(app, me, |f, _, _| {
                        if let Some(n) = name {
                            f.user = Some(short_handle(&n));
                        }
                    });
                },
            );
        }
        short_handle(
            &std::env::var("USERNAME")
                .ok()
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_default(),
        )
    }

    /// 'TODO: Export to Markdown': TODO.md in the project folder (and on the clipboard).
    fn export(&mut self, ide: &mut Ide, app: &mut App) {
        let roots = self.scan_roots(ide);
        let mut items: Vec<(String, Todo)> = self
            .all_todos()
            .into_iter()
            .filter(|t| Self::in_project(ide, &t.path))
            .map(|t| (model::relative_to(&roots, &t.path), t))
            .filter(|(rel, t)| !self.ignored.contains(&Self::ignore_key(rel, &t.item)))
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.item.line.cmp(&b.1.item.line)));
        let (rels, todos): (Vec<String>, Vec<Todo>) = items.into_iter().unzip();
        let md = model::to_markdown(&todos, &rels, &self.cfg);
        app.set_clipboard_text(&md);
        let Some(root) = ide.project_root.clone().or_else(|| roots.first().cloned()) else {
            ide.set_status(
                app,
                "Copied the TODO list as Markdown (open a folder to write TODO.md).",
            );
            return;
        };
        let file = root.join("TODO.md");
        // A TODO.md the user wrote by hand (not one of this export's) is not overwritten unasked.
        // Its own export has the marker in the first lines (`# TODO` alone is how a person starts one too).
        let handwritten = std::fs::read(&file).is_ok_and(|b| {
            let head = String::from_utf8_lossy(&b[..b.len().min(300)]).into_owned();
            !head.contains(model::EXPORT_MARKER)
        });
        if handwritten {
            let r = app.message_dlg(
                "Final Forge",
                &format!(
                    "{} exists and was not made by this export. Replace it?",
                    file.display()
                ),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]),
            );
            if r != ModalResult::Yes {
                ide.set_status(app, "Copied the TODO list as Markdown; TODO.md was kept.");
                return;
            }
        }
        match write_through_temp(&file, md.as_bytes()) {
            Ok(()) => {
                ide.set_status(
                    app,
                    format!(
                        "Wrote {} TODO{} to {} (also on the clipboard).",
                        todos.len(),
                        if todos.len() == 1 { "" } else { "s" },
                        file.display()
                    ),
                );
                ide.open_file(app, &file, None);
            }
            Err(e) => ide.set_status(app, format!("Could not write {}: {e}", file.display())),
        }
    }

    // ---- reading the window (tests, accessibility) -------------------------------------------

    /// The table's rows as text: headers as `# label (count)`, items as `TAG|message|rel|line`.
    pub fn rows_text(&self) -> Vec<String> {
        let v = self.view.borrow();
        v.rows
            .iter()
            .map(|r| match r {
                Row::Header { label, count, .. } => format!("# {label} ({count})"),
                Row::Item(i) => format!(
                    "{}|{}|{}|{}",
                    v.todos[*i].item.tag,
                    v.todos[*i].item.message,
                    v.rels[*i],
                    v.todos[*i].item.line
                ),
            })
            .collect()
    }

    /// Selects row `at` of the table.
    pub fn select_row(&mut self, app: &mut App, at: usize) {
        if let Some(u) = &self.ui {
            app[u.list].set_selected(Some(at));
        }
    }

    /// Selects the first TODO row whose message contains `text`; its index.
    pub fn select_message(&mut self, app: &mut App, text: &str) -> Option<usize> {
        let at = {
            let v = self.view.borrow();
            v.rows.iter().position(
                |r| matches!(r, Row::Item(i) if v.todos[*i].item.message.contains(text)),
            )?
        };
        self.select_row(app, at);
        Some(at)
    }

    /// The count on the tab and the text in the status bar.
    pub fn badge(&self) -> (usize, String) {
        (self.project_count, self.status_text.clone())
    }

    /// Whether the empty state shows.
    pub fn empty_visible(&self, app: &App) -> bool {
        self.ui.as_ref().is_some_and(|u| app[u.empty].ctl.visible())
    }

    /// The tag toggles' captions (`TODO 3`).
    pub fn tag_captions(&self, app: &App) -> Vec<String> {
        self.ui
            .iter()
            .flat_map(|u| {
                u.tag_checks
                    .iter()
                    .map(|(_, c)| app[*c].caption().to_string())
            })
            .collect()
    }

    /// Switches a tag's toggle.
    pub fn set_tag_shown(&mut self, ide: &mut Ide, app: &mut App, tag: &str, shown: bool) {
        if let Some(u) = &self.ui
            && let Some((_, c)) = u.tag_checks.iter().find(|(n, _)| n == tag)
        {
            app[*c].set_checked(shown);
        }
        self.tags_toggled(ide, app);
    }

    /// The status line of the window.
    pub fn status_line(&self, app: &App) -> String {
        self.ui
            .as_ref()
            .map(|u| app[u.status].caption().to_string())
            .unwrap_or_default()
    }

    /// The index file of the first root, for tests.
    pub fn index_file(&self, ide: &Ide) -> Option<PathBuf> {
        let dir = self.cache_folder(ide)?;
        Some(crate::todo::cache::file_for(
            &dir,
            self.scan_roots(ide).first()?,
        ))
    }

    /// The configuration in force.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// The files read (not taken from the cache) by the running or last scan.
    pub fn files_read(&self) -> usize {
        self.scan
            .as_ref()
            .map_or(self.last_read, |s| s.shared.read.load(Ordering::Relaxed))
    }
}

// ---- the MCP tool ---------------------------------------------------------------------------------

impl Ide {
    /// `list_todos`: the TODO comments as JSON.  `scope`: file, open, project (default), workspace;
    /// `tags`: comma separated; `file`: a part of the path.
    pub fn tool_todos(
        &mut self,
        app: &mut App,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let scope = Scope::parse(
            args.get("scope")
                .and_then(|v| v.as_str())
                .unwrap_or("project"),
        );
        let tags: Vec<String> = args
            .get("tags")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let file = args
            .get("file")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let active = self.active_path(app);
        let open: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        let found = self.with_feature::<TodoFeature, _>(app, |f, ide, _| {
            let roots = f.scan_roots(ide);
            let mut out: Vec<(String, Todo)> = f
                .all_todos()
                .into_iter()
                .filter(|t| match scope {
                    Scope::CurrentFile => active
                        .as_deref()
                        .is_some_and(|a| workspace::same_path(a, &t.path)),
                    Scope::OpenFiles => open.contains(&t.path),
                    Scope::Project => TodoFeature::in_project(ide, &t.path),
                    Scope::Workspace => true,
                })
                .map(|t| (model::relative_to(&roots, &t.path), t))
                .filter(|(rel, t)| !f.ignored.contains(&TodoFeature::ignore_key(rel, &t.item)))
                .filter(|(_, t)| {
                    tags.is_empty() || tags.iter().any(|x| t.item.tag.to_lowercase() == *x)
                })
                .filter(|(rel, _)| file.is_empty() || rel.to_lowercase().contains(&file))
                .collect();
            out.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then(a.1.item.line.cmp(&b.1.item.line))
                    .then(a.1.item.col.cmp(&b.1.item.col))
            });
            (out, f.scanning())
        });
        let Some((items, scanning)) = found else {
            return Err("The TODO feature is not available.".into());
        };
        let list: Vec<serde_json::Value> = items
            .iter()
            .map(|(rel, t)| serde_json::json!({ "path": rel, "line": t.item.line, "column": t.item.col, "tag": t.item.tag, "author": t.item.author, "priority": t.item.priority, "message": t.item.message }))
            .collect();
        Ok(serde_json::json!({ "scope": scope.id(), "count": list.len(), "scanning": scanning, "todos": list }).to_string())
    }
}

// ---- Tools > Options > Editor > TODO tags ------------------------------------------------------------

#[derive(Default)]
struct TodoOptions {
    checks: Vec<(&'static str, Handle<CheckBox>)>,
    tags: Option<Handle<Memo>>,
    regex: Option<Handle<Edit>>,
}

impl OptionsPage for TodoOptions {
    fn caption(&self) -> &str {
        OPTIONS_PAGE
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let on = |k: &str, d: bool| values.get_bool(k, d);
        page.group(app, "In the editor");
        page.columns(2);
        for (key, caption, d) in [
            (
                SET_HIGHLIGHT,
                "Highlight TODO comments (a chip on the tag)",
                true,
            ),
            (SET_GUTTER, "Mark lines with a TODO in the gutter", false),
            (SET_STATUS, "Show the TODO count in the status bar", true),
            (SET_HIDE_ZERO, "Hide that item when there are none", true),
        ] {
            let c = page.check(app, caption, on(key, d));
            self.checks.push((key, c));
        }
        page.group(app, "What counts as a TODO");
        page.columns(2);
        let c = page.check(app, "Tags are case sensitive", on(SET_CASE, true));
        self.checks.push((SET_CASE, c));
        let c = page.check(
            app,
            "Markdown task items (- [ ] text)",
            on(SET_TASKS, false),
        );
        self.checks.push((SET_TASKS, c));
        page.columns(1);
        let tags: String = values
            .get(SET_TAGS)
            .map(Config::parse_tags)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(crate::todo::default_tags)
            .iter()
            .map(|t| format!("{} {} {}", t.name, t.color, t.icon))
            .collect::<Vec<_>>()
            .join("\n");
        self.regex = Some(page.edit(
            app,
            "Regular expression (optional):",
            values.get(SET_REGEX).unwrap_or(""),
            Width::Fill,
        ));
        page.note(app, "Replaces the tag words: TODO\\(([^)]*)\\): finds only TODO(name): comments, the first group being the author.");
        page.text(
            app,
            "Tags, one per line: name, color, icon. The first is the most urgent when sorting.",
        );
        page.note(app, "Colors: accent, error, warning, info, success, hint (they follow the theme) or #RRGGBB. Icons are Lucide names.");
        // Last: it takes the height the rows above leave.
        let memo = page.create::<Memo>(app);
        app[memo].set_text(&tags);
        page.grow(memo.id(), 100);
        self.tags = Some(memo);
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        for (key, c) in &self.checks {
            values.set(key, if app[*c].checked() { "true" } else { "false" });
        }
        if let Some(m) = self.tags {
            let tags = Config::parse_tags(&app[m].text());
            let cfg = Config {
                tags,
                ..Config::default()
            };
            let setting = cfg.tags_setting();
            // The defaults are not kept as a setting (a new default tag then reaches everyone).
            let defaults = Config::default().tags_setting();
            values.set(
                SET_TAGS,
                if cfg.tags.is_empty() || setting == defaults {
                    String::new()
                } else {
                    setting
                },
            );
        }
        if let Some(r) = self.regex {
            values.set(SET_REGEX, app[r].text().trim().to_string());
        }
    }
}

/// A short handle reads better in a comment: the first word of the name.
fn short_handle(name: &str) -> String {
    name.split_whitespace().next().unwrap_or("").to_string()
}

/// Writes `bytes` to a temporary file beside `file`, then renames it over `file` (a crash or a full
/// disk never leaves a half-written file), keeping the old file's permissions.
fn write_through_temp(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let tmp = file.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    if let Ok(m) = std::fs::metadata(file) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}
