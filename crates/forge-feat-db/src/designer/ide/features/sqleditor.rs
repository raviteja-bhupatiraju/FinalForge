//! The SQL editor: `.sql` scripts are ordinary editor tabs (File > New >
//! SQL Script keeps them beside the settings), and the bottom SQL page is
//! their tool window: the connection of the script in front, Run /
//! Run Script / Cancel, Commit / Rollback, Explain, and below them the
//! results (one tab per result set), the messages, the query history.
//!
//! * **Running** (Ctrl+Enter, also Ctrl+Alt+Enter): the selection, else the statement at
//!   the caret; Shift+Ctrl+Alt+Enter runs the whole script, statement by
//!   statement with the window alive between them (Cancel stops it before
//!   the next).  `:name`, `?` and `$1` placeholders are asked for.  The
//!   engines of the IDE live on the UI thread, so one statement cannot be
//!   interrupted.
//! * **Transactions:** auto-commit, or manual (Commit and Rollback buttons;
//!   closing the script or disconnecting asks about open changes).
//! * **Results:** pages of rows (Fetch More), sorted by a header click,
//!   filtered by the box (`column:text` for one column), copied as CSV,
//!   TSV, JSON, Markdown or INSERTs, exported to files (CSV, JSON, Excel,
//!   Markdown, SQL) and compared with each other.  A result of one table
//!   with a primary key is editable in the grid: the changes wait in a
//!   bar until Apply writes them as `UPDATE`, `INSERT` and `DELETE`.
//! * **Editor aids** (from `crate::sqltools`): completion for tables,
//!   columns, aliases and joins from the connection's schema, error
//!   marks with quick fixes, format.
//! * **History and snippets:** every run is kept (`sql-history` beside
//!   the settings) and can be searched and run again; snippets are named
//!   queries.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::dbexplorer::{DbExplorerFeature, DbItem};
pub mod aids;
mod results;

use super::*;
use crate::designer::dbmodule::{ConnectionSpec, DbEngine};
use crate::sqlrun::edit::{self, Change};
use crate::sqlrun::export::{self, Format};
use crate::sqlrun::history::{self, History};
use crate::sqlrun::result::{self, Cell, ColKind, Column, ResultSet};
use crate::sqlrun::run::{self, Outcome};
use crate::sqlrun::session::{self, SqlSession};
use crate::sqlrun::split::{self, Placeholder, Statement};
use crate::sqltools::complete;
use crate::sqltools::dialect::Dialect;
use crate::sqltools::inspect;
use crate::sqltools::resolve::Catalog;
use ccl::db::schema::Schema;
use ccl::extra::TextPos;
use ccl::extra::codeedit::{CompletionEntry, DiagnosticSeverity, EditorDiagnostic, TextRange};
use ccl::grids::{GridOption, StringGrid};
use ccl::stdctrls::{CheckBox, Label};

/// The page id.
pub const PAGE: &str = "sql";

const SET_PAGE_SIZE: &str = "sql.page_size";
const SET_CONN: &str = "sql.connection.";
const DEFAULT_PAGE_SIZE: usize = 500;

pub const NEW: &str = "SqlEditor.New";
pub const SHOW: &str = "SqlEditor.Show";
pub const RUN: &str = "SqlEditor.Run";
pub const RUN_SCRIPT: &str = "SqlEditor.RunScript";
pub const OPEN_VISUAL: &str = "SqlEditor.OpenInVisualQuery";
pub const CANCEL: &str = "SqlEditor.Cancel";
pub const COMMIT: &str = "SqlEditor.Commit";
pub const ROLLBACK: &str = "SqlEditor.Rollback";
pub const EXPLAIN: &str = "SqlEditor.Explain";
pub const EXPLAIN_ANALYZE: &str = "SqlEditor.ExplainAnalyze";
pub const FORMAT: &str = "SqlEditor.Format";
pub const UPPERCASE: &str = "SqlEditor.UppercaseKeywords";
pub const CONNECT: &str = "SqlEditor.Connect";
pub const DISCONNECT: &str = "SqlEditor.Disconnect";
pub const FETCH_MORE: &str = "SqlEditor.FetchMore";
pub const EXPORT: &str = "SqlEditor.Export";
pub const COPY_AS: &str = "SqlEditor.CopyAs";
pub const MARK: &str = "SqlEditor.MarkResult";
pub const COMPARE: &str = "SqlEditor.CompareResults";
pub const SAVE_SNIPPET: &str = "SqlEditor.SaveSnippet";
pub const SNIPPETS: &str = "SqlEditor.InsertSnippet";
pub const HISTORY: &str = "SqlEditor.History";
pub const ASK_AI: &str = "SqlEditor.AskAI";
pub const OPEN_ON_SELECTED: &str = "SqlEditor.OpenOnSelected";
pub const SELECT_TOP: &str = "SqlEditor.SelectTop";
pub const APPLY: &str = "SqlEditor.ApplyChanges";
pub const REVERT: &str = "SqlEditor.RevertChanges";
pub const ADD_ROW: &str = "SqlEditor.AddRow";
pub const DELETE_ROW: &str = "SqlEditor.DeleteRow";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(NEW, "New &SQL Script")
        .menu("&File")
        .group(FEATURE_GROUP),
    CommandSpec::new(SHOW, "S&QL")
        .menu("&View/Tool &Windows")
        .group(FEATURE_GROUP),
    CommandSpec::new(RUN, "SQL: &Run Statement or Selection")
        .menu("&Run")
        .group(FEATURE_GROUP)
        .key("Ctrl+Alt+Enter")
        .extra_keys(&["Ctrl+Enter"])
        .tool(
            "zap",
            "Run the statement at the caret or the selection (Ctrl+Enter or Ctrl+Alt+Enter)",
        ),
    CommandSpec::new(RUN_SCRIPT, "SQL: Run &Script")
        .menu("&Run")
        .group(FEATURE_GROUP)
        .key("Shift+Ctrl+Alt+Enter"),
    CommandSpec::new(OPEN_VISUAL, "SQL: Open in Query &Editor")
        .menu("&Tools/&Database")
        .group(20)
        .key("Ctrl+Alt+Q")
        .context("Open in &Query Editor"),
    CommandSpec::new(CANCEL, "SQL: Cancel the Running Script"),
    CommandSpec::new(COMMIT, "SQL: &Commit"),
    CommandSpec::new(ROLLBACK, "SQL: Roll&back"),
    CommandSpec::new(EXPLAIN, "SQL: &Explain the Statement"),
    CommandSpec::new(
        EXPLAIN_ANALYZE,
        "SQL: Explain with &Analyze (runs the statement)",
    ),
    CommandSpec::new(FORMAT, "SQL: &Format the Script"),
    CommandSpec::new(UPPERCASE, "SQL: Make Keywords &Upper Case"),
    CommandSpec::new(CONNECT, "SQL: Choose the &Connection of the Script..."),
    CommandSpec::new(DISCONNECT, "SQL: &Disconnect the Script"),
    CommandSpec::new(FETCH_MORE, "SQL: Fetch &More Rows"),
    CommandSpec::new(EXPORT, "SQL: E&xport the Result..."),
    CommandSpec::new(COPY_AS, "SQL: Copy the Result &As..."),
    CommandSpec::new(MARK, "SQL: &Mark the Result for Comparing"),
    CommandSpec::new(COMPARE, "SQL: Compare the Result with the Marked One"),
    CommandSpec::new(SAVE_SNIPPET, "SQL: Save the Statement as a Snippet..."),
    CommandSpec::new(SNIPPETS, "SQL: Insert a Snippet..."),
    CommandSpec::new(HISTORY, "SQL: Query &History"),
    CommandSpec::new(ASK_AI, "SQL: Ask the Assistant about this Statement"),
    CommandSpec::new(
        OPEN_ON_SELECTED,
        "Database: Open SQL Editor on the Selected Item",
    ),
    CommandSpec::new(
        SELECT_TOP,
        "Database: SELECT the First Rows of the Selected Table",
    ),
    CommandSpec::new(APPLY, "SQL: Apply the Changes to the Result's Table"),
    CommandSpec::new(REVERT, "SQL: Revert the Changes to the Result"),
    CommandSpec::new(ADD_ROW, "SQL: Add a Row to the Result"),
    CommandSpec::new(DELETE_ROW, "SQL: Delete the Selected Row of the Result"),
];

/// One place of a script to run.
#[derive(Clone, Debug)]
struct Item {
    /// What is sent (placeholders bound).
    sql: String,
    /// The statement as written, for the history and the messages.
    shown: String,
    /// Where it is in the script (byte offsets), to select on an error.
    start: usize,
    end: usize,
}

/// What a running script does next.
struct Job {
    session: usize,
    items: Vec<Item>,
    next: usize,
    started: Instant,
    /// `Explain`: show the plan as text.
    plan: bool,
    /// The statement that is running on the session's thread (it was `next - 1`).
    running: Option<Item>,
    /// Cancel was asked for: the running statement is being stopped.
    cancelling: bool,
    /// When the statement that runs was started.
    stmt_started: Instant,
}

/// A result tab's data kept while another script is in front: the rows and also the edit state
/// (DB-11), so pending grid changes survive a tab switch.
struct Parked {
    rs: ResultSet,
    sort: Option<(usize, bool)>,
    filter: String,
    changes: Vec<Change>,
    added: Vec<usize>,
    originals: Vec<(usize, Vec<Cell>)>,
}

struct ResultTab {
    sheet: Handle<TabSheet>,
    grid: Handle<StringGrid>,
    rs: ResultSet,
    /// The rows shown: indices into `rs.rows`.
    order: Vec<usize>,
    sort: Option<(usize, bool)>,
    filter: String,
    changes: Vec<Change>,
    /// Rows added in the grid and not yet written (indices into `rs.rows`).
    added: Vec<usize>,
    /// A row as it was fetched, before the first edit of it (its key names it in the UPDATE).
    originals: Vec<(usize, Vec<Cell>)>,
}

struct Session {
    path: PathBuf,
    def: Option<String>,
    spec: Option<ConnectionSpec>,
    engine: DbEngine,
    conn: Option<ComponentId>,
    /// The thread that runs the statements, with the connection and its transaction.
    link: Option<SqlSession>,
    /// The server closed the connection: the next run connects again.
    lost: bool,
    manual: bool,
    /// The connection's definition is read-only (results are not editable).
    read_only: bool,
    schema: Option<Schema>,
    /// The results of the runs, as the tabs show them (a tab is made when the session is in front).
    results: Vec<ResultTab>,
    /// The tabs' data kept while another script is in front.
    parked: Vec<Parked>,
    messages: Vec<String>,
    params: HashMap<String, String>,
    marked: Option<ResultSet>,
    /// The text last checked for errors.
    checked: u64,
}

impl Session {
    fn new(path: PathBuf) -> Session {
        Session {
            path,
            def: None,
            spec: None,
            engine: DbEngine::Sqlite,
            conn: None,
            link: None,
            lost: false,
            manual: false,
            read_only: false,
            schema: None,
            results: Vec::new(),
            parked: Vec::new(),
            messages: Vec::new(),
            params: HashMap::new(),
            marked: None,
            checked: 0,
        }
    }
}

#[derive(Default)]
pub struct SqlEditorFeature {
    me: Option<ComponentId>,
    sessions: Vec<Session>,
    /// The script in front.
    current: Option<usize>,
    history: Option<History>,
    job: Option<Job>,
    // The page.
    combo: Option<Handle<ComboBox>>,
    /// The hint bar shown while the script in front has no connection.
    connect_hint: Option<Handle<Panel>>,
    auto_commit: Option<Handle<CheckBox>>,
    filter: Option<Handle<ccl::searchbox::SearchBox>>,
    info: Option<Handle<Label>>,
    tabs: Option<Handle<PageControl>>,
    messages: Option<Handle<Memo>>,
    history_list: Option<Handle<ListBox>>,
    history_filter: Option<Handle<ccl::searchbox::SearchBox>>,
    changes_bar: Option<(Handle<Panel>, Handle<Label>)>,
    /// The context menu of the result grids.
    grid_popup: Option<ComponentId>,
    /// The connection names the combo lists.
    names: Vec<String>,
    last_idle: Option<Instant>,
    /// The info line was last refreshed while a statement ran.
    last_tick: Option<Instant>,
    /// The Cancel button (enabled while a script runs).
    cancel_btn: Option<ComponentId>,
    /// Entries of the history list.
    history_shown: Vec<history::Entry>,
    /// The history list shows only the statements that failed.
    failed_only: bool,
    /// The editors whose completion is wired already.
    hooked: Vec<ComponentId>,
    /// What completion remembers (recent names, schema age).
    aids: aids::AidState,
}

/// Whether `path` is a SQL script.
pub fn is_sql(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn key_of(path: &Path) -> String {
    format!(
        "{:016x}",
        fnv(&path.to_string_lossy().replace('\\', "/").to_lowercase())
    )
}

fn one_line(sql: &str, max: usize) -> String {
    let flat = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        format!("{}...", flat.chars().take(max).collect::<String>())
    }
}

fn clock() -> String {
    let secs = history::now() % 86400;
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// DB-02: a one-row query that tells whether the session is encrypted (engines that can say).
fn encryption_query(engine: DbEngine) -> Option<&'static str> {
    match engine {
        DbEngine::Postgres => Some("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()"),
        DbEngine::MySql => Some("SHOW SESSION STATUS LIKE 'Ssl_cipher'"),
        _ => None,
    }
}

/// The wording after "Connected to {name}" for the answer of [`encryption_query`] (nothing when unknown).
fn encryption_note(engine: DbEngine, rs: &ResultSet) -> &'static str {
    let Some(row) = rs.rows.first() else {
        return "";
    };
    let value = match engine {
        DbEngine::MySql => row.get(1),
        _ => row.first(),
    };
    let Some(cell) = value else { return "" };
    let on = match engine {
        DbEngine::MySql => !cell.null && !cell.text.is_empty(),
        _ => matches!(cell.text.to_ascii_lowercase().as_str(), "t" | "true" | "1"),
    };
    if on { " (TLS)" } else { " (not encrypted)" }
}

fn dialect_of(engine: DbEngine) -> Dialect {
    Dialect::from_engine(engine.engine())
}

impl IdeFeature for SqlEditorFeature {
    fn id(&self) -> &'static str {
        "sqleditor"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "SQL",
            place: PagePlace::Bottom,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.open_history(ide);
        if let Some(sheet) = ide.page(PAGE) {
            self.build_page(ide, app, sheet);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            NEW => {
                self.new_script(ide, app, None);
            }
            SHOW => ide.show_page(app, PAGE),
            RUN => self.run_command(ide, app, false),
            RUN_SCRIPT => self.run_command(ide, app, true),
            OPEN_VISUAL => self.open_visual(ide, app),
            CANCEL => self.cancel(ide, app),
            COMMIT => self.end_transaction(ide, app, true),
            ROLLBACK => self.end_transaction(ide, app, false),
            EXPLAIN => self.explain(ide, app, false),
            EXPLAIN_ANALYZE => self.explain(ide, app, true),
            FORMAT => self.format(ide, app),
            UPPERCASE => self.uppercase_keywords(ide, app),
            CONNECT => self.choose_connection(ide, app),
            DISCONNECT => self.disconnect_current(ide, app),
            FETCH_MORE => self.fetch_more(ide, app),
            EXPORT => self.export(ide, app),
            COPY_AS => self.copy_as(ide, app),
            MARK => self.mark_result(ide, app),
            COMPARE => self.compare_results(ide, app),
            SAVE_SNIPPET => self.save_snippet(ide, app),
            SNIPPETS => self.insert_snippet(ide, app),
            HISTORY => {
                ide.show_page(app, PAGE);
                self.select_tab_named(app, "History");
            }
            ASK_AI => self.ask_ai(ide, app),
            OPEN_ON_SELECTED => self.open_on_selected(ide, app, false),
            SELECT_TOP => self.open_on_selected(ide, app, true),
            APPLY => self.apply_changes(ide, app),
            REVERT => self.revert_changes(ide, app),
            ADD_ROW => self.add_row(ide, app),
            DELETE_ROW => self.delete_row(ide, app),
            _ => {}
        }
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if !ide
            .active_doc(app)
            .is_some_and(|i| is_sql(&ide.docs[i].path))
        {
            return false;
        }
        match cmd {
            IdeCommand::FormatDocument => {
                self.format(ide, app);
                true
            }
            IdeCommand::QuickFix => {
                self.quick_fix(ide, app);
                true
            }
            IdeCommand::RenameSymbol => {
                self.rename_symbol(ide, app);
                true
            }
            IdeCommand::FindReferences => {
                self.find_usages(ide, app);
                true
            }
            _ => false,
        }
    }

    /// Grid changes that were not applied, and changes waiting in a transaction, would go with the script.
    fn may_close_file(&mut self, ide: &mut Ide, app: &mut App, path: &Path) -> bool {
        let Some(s) = self
            .sessions
            .iter()
            .find(|s| crate::designer::workspace::same_path(&s.path, path))
        else {
            return true;
        };
        let n: usize = s.results.iter().map(|t| t.changes.len()).sum::<usize>()
            + s.parked.iter().map(|p| p.changes.len()).sum::<usize>();
        if n > 0
            && app.message_dlg(
                "SQL",
                &format!("The result has {n} pending change(s) that were not applied. Discard them and close?"),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
        {
            return false;
        }
        self.confirm_transaction_end(ide, app, path)
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, editor } if is_sql(path) => {
                self.hook_editor(ide, app, path, *editor)
            }
            IdeEvent::ActiveFileChanged(Some(p)) if is_sql(p) => self.show_script(ide, app, p),
            IdeEvent::FileClosed(p) if is_sql(p) => self.script_closed(ide, app, p),
            IdeEvent::SettingsFileAttached => self.open_history(ide),
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_) => self.fill_combo(ide, app),
            IdeEvent::Shutdown => {
                for i in 0..self.sessions.len() {
                    self.close_connection(app, i);
                }
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.job.is_some() {
            self.step(ide, app);
            return;
        }
        // Error marks: the script in front, a moment after it changed.
        if self
            .last_idle
            .is_some_and(|t| t.elapsed().as_millis() < 400)
        {
            return;
        }
        self.last_idle = Some(Instant::now());
        self.hooked.retain(|id| app.exists(*id));
        // A script opened while this feature was busy (or before) gets its editor aids now.
        if let Some(d) = ide.active_doc(app).filter(|i| is_sql(&ide.docs[*i].path)) {
            let (path, editor) = (ide.docs[d].path.clone(), ide.docs[d].editor);
            self.hook_editor(ide, app, &path, editor);
        }
        self.refresh_schema(app);
        self.refresh_marks(ide, app);
    }
}

// ---- the page --------------------------------------------------------------------------

impl SqlEditorFeature {
    fn open_history(&mut self, ide: &Ide) {
        let dir = ide
            .settings_file
            .clone()
            .or_else(super::super::settings::default_settings_file)
            .and_then(|f| f.parent().map(|p| p.join("sql-history")));
        self.history = Some(History::open(dir));
    }

    fn page_size(&self, ide: &Ide) -> usize {
        ide.feature_setting(SET_PAGE_SIZE)
            .and_then(|v| v.trim().parse().ok())
            .filter(|n| *n >= 10)
            .unwrap_or(DEFAULT_PAGE_SIZE)
    }

    fn build_page(&mut self, ide: &mut Ide, app: &mut App, sheet: Handle<TabSheet>) {
        let me = ide.component_id();
        self.me = Some(me);
        let bar = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(30);
            p.bevel_outer = BevelKind::None;
        }
        let combo = app.create_control::<ComboBox>(Some(me), bar.id());
        app[combo].style = ComboBoxStyle::DropDownList;
        app[combo].ctl.set_bounds(4, 4, 190, 22);
        app[combo]
            .ctl
            .set_hint("The connection of the script in front (Database Explorer's definitions)");
        app[combo].ctl.set_show_hint(true);
        app[combo].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                let i = app.get::<ComboBox>(sid).map_or(-1, |c| c.item_index());
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.combo_picked(ide, app, i)
                });
            });
        });
        self.combo = Some(combo);
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let run_bar = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Sql",
            vec![
                tool(
                    "run",
                    "play",
                    "Run",
                    "Ctrl+Alt+Enter",
                    "run the statement at the caret or the selection",
                )
                .cmd(RUN),
                tool(
                    "script",
                    "list-video",
                    "Run Script",
                    "Shift+Ctrl+Alt+Enter",
                    "run every statement of the script",
                )
                .cmd(RUN_SCRIPT),
                tool(
                    "cancel",
                    "square",
                    "Cancel",
                    "",
                    "stop the running statement (the script stops with it)",
                )
                .cmd(CANCEL),
                SEP,
                tool(
                    "explain",
                    "git-compare-arrows",
                    "Explain",
                    "",
                    "show the statement's plan",
                )
                .cmd(EXPLAIN),
                SEP,
                tool(
                    "commit",
                    "check",
                    "Commit",
                    "",
                    "commit the open transaction",
                )
                .cmd(COMMIT),
                tool(
                    "rollback",
                    "undo-2",
                    "Rollback",
                    "",
                    "roll the open transaction back",
                )
                .cmd(ROLLBACK),
            ],
        );
        run_bar.place(app, Rect::bounds(198, 1, run_bar.width, 28));
        run_bar.set_enabled(app, "cancel", false);
        self.cancel_btn = run_bar.button(app, "cancel");
        let x = std::cell::Cell::new(198 + run_bar.width + 4);
        let auto = app.create_control::<CheckBox>(Some(me), bar.id());
        app[auto].set_caption("Auto-commit");
        // Wide enough for the caption in any IDE language (the translation may not be loaded yet when the
        // bar is built; German "Automatisch bestätigen" is 22 characters).
        let auto_w = 28
            + (crate::l10n::tr("Auto-commit").chars().count() as i32).max(
                if crate::l10n::current() == "en" {
                    0
                } else {
                    22
                },
            ) * 7;
        app[auto].ctl.set_bounds(x.get() + 4, 6, auto_w, 20);
        app[auto].ctl.set_auto_size(false);
        app[auto].set_checked(true);
        app[auto].ctl.on_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                let on = app.get::<CheckBox>(sid).is_some_and(|c| c.checked());
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.set_auto_commit(ide, app, on)
                });
            });
        });
        self.auto_commit = Some(auto);
        x.set(x.get() + auto_w + 10);
        let rows_bar = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "SqlRows",
            vec![
                tool(
                    "more",
                    "chevrons-down",
                    "Fetch More Rows",
                    "",
                    "fetch the next page of rows of the result",
                )
                .cmd(FETCH_MORE),
                tool(
                    "export",
                    "download",
                    "Export",
                    "",
                    "export the result to a file",
                )
                .cmd(EXPORT),
            ],
        );
        rows_bar.place(app, Rect::bounds(x.get(), 1, rows_bar.width, 28));
        x.set(x.get() + rows_bar.width);
        let filter =
            crate::designer::filterbox::filter_box(app, me, bar.id(), "Filter rows (column:text)");
        app[filter].ctl.set_bounds(x.get() + 8, 4, 180, 22);
        app[filter].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, _, app| {
                    f.filter_changed(app)
                });
            });
        });
        self.filter = Some(filter);
        // A narrow dock: the filter box takes what the buttons leave (and goes when nothing is left).
        let filter_left = x.get() + 8;
        let rows_id = rows_bar.bar;
        app[bar].ctl.on_resize.add(move |app, sender, _| {
            let w = sender.downcast_ref::<Panel>().map_or(0, |p| p.ctl.width());
            // What does not fit goes (a control beyond a narrow dock would paint over the next one).
            let fits = |app: &App, id: ComponentId| {
                app.control(id)
                    .is_none_or(|c| c.ctl().left() + c.ctl().width() <= w)
            };
            let rows_fit = fits(app, rows_id);
            if let Some(c) = app.control_mut(rows_id) {
                c.ctl_mut().set_visible(rows_fit);
            }
            let auto_fit = fits(app, auto.id());
            if let Some(c) = app.control_mut(auto.id()) {
                c.ctl_mut().set_visible(auto_fit);
            }
            // The bar's width is in screen pixels, `filter_left` was laid out at 100%.
            let room = if rows_fit {
                w - crate::a11y::scale::px(filter_left) - 6
            } else {
                0
            };
            if let Some(f) = app.get_mut::<ccl::searchbox::SearchBox>(filter.id()) {
                f.ctl.set_visible(room >= 60);
                f.ctl.set_width(room.clamp(60, 180));
            }
        });

        // The script has no connection: say so where it is seen, with the way out.
        let hint = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[hint];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(30);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_caption("");
            p.ctl.set_color(Color::System(SystemColor::InfoBk));
            p.ctl.set_visible(false);
        }
        let hint_text = app.create_control::<Label>(Some(me), hint.id());
        app[hint_text].set_show_accel_char(false);
        app[hint_text].ctl.set_position(8, 7);
        app[hint_text].set_caption("Choose a connection to run and complete");
        let hint_btn = app.create_control::<Button>(Some(me), hint.id());
        app[hint_btn].ctl.set_bounds(300, 3, 170, 24);
        app[hint_btn].ctl.set_caption("Choose connection...");
        app[hint_btn].ctl.set_hint("Pick the connection this script runs on (New Connection... is in the Database Explorer)");
        app[hint_btn].ctl.set_show_hint(true);
        app[hint_btn].ctl.on_click.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(CONNECT)))
            });
        });
        self.connect_hint = Some(hint);

        // The pending changes of an editable result.
        let cbar = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[cbar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(28);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_visible(false);
        }
        let clabel = app.create_control::<Label>(Some(me), cbar.id());
        app[clabel].ctl.set_position(8, 6);
        let ch_bar = iconbar::icon_bar(
            app,
            me,
            cbar.id(),
            "SqlChanges",
            vec![
                tool(
                    "apply",
                    "check",
                    "Apply",
                    "",
                    "write the pending changes of the result to the database",
                )
                .cmd(APPLY),
                tool(
                    "revert",
                    "undo-2",
                    "Revert",
                    "",
                    "discard the pending changes",
                )
                .cmd(REVERT),
            ],
        );
        ch_bar.place(app, Rect::bounds(420, 0, ch_bar.width, 28));
        self.changes_bar = Some((cbar, clabel));
        // The result grids' context menu.
        let popup = app.create::<ccl::menus::PopupMenu>(Some(me)).id();
        for (caption, cmd) in [
            ("Copy the Selected Rows &As...", Some(COPY_AS)),
            ("&Export the Result...", Some(EXPORT)),
            ("Fetch &More Rows", Some(FETCH_MORE)),
            ("-", None),
            ("&Add a Row", Some(ADD_ROW)),
            ("&Delete the Selected Row", Some(DELETE_ROW)),
            ("&Apply the Changes", Some(APPLY)),
            ("&Revert the Changes", Some(REVERT)),
            ("-", None),
            ("&Mark the Result for Comparing", Some(MARK)),
            ("&Compare with the Marked Result", Some(COMPARE)),
        ] {
            let item = app.create_menu_item(Some(me), popup, caption);
            if let Some(cmd) = cmd {
                app[item].on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
                    });
                });
            }
        }
        self.grid_popup = Some(popup);

        let info = app.create_control::<Label>(Some(me), sheet.id());
        app[info].ctl.set_align(Align::Bottom);
        app[info].set_caption("");
        self.info = Some(info);

        let tabs = app.create_control::<PageControl>(Some(me), sheet.id());
        app[tabs].ctl.set_align(Align::Client);
        self.tabs = Some(tabs);
        // The permanent tabs: Messages and History.
        let msheet = app.create_control::<TabSheet>(Some(me), tabs.id());
        app[msheet].set_caption("Messages");
        let memo = app.create_control::<Memo>(Some(me), msheet.id());
        app[memo].ctl.set_align(Align::Client);
        app[memo].set_read_only(true);
        self.messages = Some(memo);
        let hsheet = app.create_control::<TabSheet>(Some(me), tabs.id());
        app[hsheet].set_caption("History");
        let hbar = app.create_control::<Panel>(Some(me), hsheet.id());
        {
            let p = &mut app[hbar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(28);
            p.bevel_outer = BevelKind::None;
        }
        let hf = crate::designer::filterbox::filter_box(app, me, hbar.id(), "Search the history");
        app[hf].ctl.set_bounds(4, 3, 240, 22);
        app[hf].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, _, app| {
                    f.fill_history(app)
                });
            });
        });
        self.history_filter = Some(hf);
        let hist_bar = iconbar::icon_bar(
            app,
            me,
            hbar.id(),
            "SqlHistory",
            vec![
                tool(
                    "insert",
                    "corner-down-left",
                    "Insert",
                    "Double-click",
                    "insert the entry's statement into the script",
                ),
                tool(
                    "rerun",
                    "rotate-ccw",
                    "Run Again",
                    "",
                    "run the entry's statement again",
                ),
                tool(
                    "failed",
                    "circle-alert",
                    "Failed Only",
                    "",
                    "list only the statements that failed",
                )
                .toggle(),
                SEP,
                tool(
                    "clear",
                    "trash-2",
                    "Clear History",
                    "",
                    "delete the whole history",
                ),
            ],
        );
        hist_bar.place(app, Rect::bounds(252, 0, hist_bar.width, 28));
        for (name, action) in [("insert", 0), ("rerun", 1), ("failed", 2), ("clear", 3)] {
            hist_bar.on(app, name, move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.history_action(ide, app, action)
                });
            });
        }
        let hl = app.create_control::<ListBox>(Some(me), hsheet.id());
        app[hl].ctl.set_align(Align::Client);
        app[hl].ctl.on_dbl_click.set(move |app, _, _| {
            features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                f.history_action(ide, app, 0)
            });
        });
        self.history_list = Some(hl);
        self.fill_combo(ide, app);
        self.fill_history(app);
        self.update_controls(app);
    }

    /// Lists the connection definitions in the combo.
    fn fill_combo(&mut self, ide: &Ide, app: &mut App) {
        let names: Vec<String> = ide
            .feature::<DbExplorerFeature>()
            .map(|f| f.definitions().into_iter().map(|(d, _)| d.name).collect())
            .unwrap_or_default();
        self.names = names;
        let Some(c) = self.combo else { return };
        let mut items = vec!["(no connection)".to_string()];
        items.extend(self.names.iter().cloned());
        app[c].items_mut().set_from_vec(items);
        let at = self
            .current
            .and_then(|i| self.sessions[i].def.as_ref())
            .and_then(|d| self.names.iter().position(|n| n.eq_ignore_ascii_case(d)))
            .map_or(0, |p| p + 1);
        app[c].set_item_index(at as i32);
    }

    fn combo_picked(&mut self, ide: &mut Ide, app: &mut App, index: i32) {
        let Some(cur) = self.current else { return };
        let name = usize::try_from(index - 1)
            .ok()
            .and_then(|i| self.names.get(i))
            .cloned();
        if name == self.sessions[cur].def {
            return;
        }
        if !self.confirm_transaction_end(ide, app, &self.sessions[cur].path.clone()) {
            self.fill_combo(ide, app);
            return;
        }
        match name {
            Some(n) => {
                if let Err(e) = self.connect_session(ide, app, cur, &n) {
                    self.say(app, cur, format!("Could not connect to {n}: {e}"));
                    ide.set_status(app, format!("Could not connect to {n}: {e}"));
                    self.fill_combo(ide, app);
                }
            }
            None => self.disconnect_session(ide, app, cur),
        }
        self.update_controls(app);
    }

    fn set_auto_commit(&mut self, ide: &mut Ide, app: &mut App, on: bool) {
        let Some(cur) = self.current else { return };
        let s = &mut self.sessions[cur];
        s.manual = !on;
        if let Some(link) = s.link.as_mut() {
            let r = link.set_manual(app, !on);
            // A transaction that could not be committed keeps the session in manual mode.
            s.manual = link.manual();
            if let Err(e) = r {
                ide.set_status(app, format!("Could not change the commit mode: {e}"));
            }
        }
        self.update_controls(app);
    }

    /// Enables what the state allows and tells it in the info line.
    fn update_controls(&mut self, app: &mut App) {
        let running = self.job.is_some();
        let busy = self.job.as_ref().is_some_and(|j| j.running.is_some());
        // The page may have been built again: the handle can be stale.
        if let Some(b) = self
            .cancel_btn
            .and_then(|b| app.get_mut::<ccl::comctrls::ToolButton>(b))
        {
            b.ctl.set_enabled(running);
        }
        let (conn, manual, open_tx, def) = match self.current.map(|i| &self.sessions[i]) {
            Some(s) => (
                s.conn.is_some(),
                s.manual,
                s.link.as_ref().is_some_and(|l| l.in_transaction()),
                s.def.clone(),
            ),
            None => (false, false, false, None),
        };
        if let Some(h) = self.connect_hint.and_then(|h| app.get_mut::<Panel>(h)) {
            h.ctl
                .set_visible(self.current.is_some() && !conn && def.is_none());
        }
        if let Some(a) = self.auto_commit {
            app[a].set_checked(!manual);
            app[a].ctl.set_enabled(!running);
        }
        let engine_text = def.unwrap_or_else(|| {
            "no connection: choose one in the list at the left to run the script".into()
        });
        let tx = if !conn {
            String::new()
        } else if manual {
            if open_tx {
                " - transaction open (Commit or Rollback)".into()
            } else {
                " - manual commit".into()
            }
        } else {
            " - auto-commit".into()
        };
        let last = self
            .current
            .and_then(|i| self.sessions[i].results.last())
            .map(|t| {
                format!(
                    " - {} rows{} in {} ms",
                    t.rs.rows.len() + t.rs.offset,
                    if t.rs.more { " (more to fetch)" } else { "" },
                    t.rs.millis
                )
            })
            .unwrap_or_default();
        let elapsed = self
            .sessions
            .iter()
            .filter_map(|s| s.link.as_ref().and_then(|l| l.elapsed()))
            .next();
        let run_text = match (running, busy, elapsed) {
            (true, true, Some(t)) => {
                format!(" - running... {:.1} s (Cancel stops it)", t.as_secs_f32())
            }
            (true, _, _) => " - running...".to_string(),
            _ => String::new(),
        };
        if let Some(l) = self.info {
            app[l].set_caption(format!("{engine_text}{tx}{last}{run_text}"));
        }
    }

    /// Adds `text` to the messages of session `i` (and the Messages tab when it is in front).
    fn say(&mut self, app: &mut App, i: usize, text: String) {
        self.sessions[i]
            .messages
            .push(format!("[{}] {}", clock(), text));
        if self.current == Some(i)
            && let Some(m) = self.messages
        {
            let all = self.sessions[i].messages.join("\n");
            app[m].set_text(&all);
        }
    }

    fn select_tab_named(&mut self, app: &mut App, caption: &str) {
        let Some(tabs) = self.tabs else { return };
        let pages = app[tabs].pages(app);
        for p in pages {
            if app
                .get::<TabSheet>(p)
                .is_some_and(|s| s.caption() == caption)
            {
                app.with_taken_as::<PageControl, _>(tabs, |app, pc| pc.select_page(app, Some(p)));
                return;
            }
        }
    }
}

// ---- scripts and connections -------------------------------------------------------------

impl SqlEditorFeature {
    fn scripts_dir(ide: &Ide) -> PathBuf {
        ide.settings_file
            .clone()
            .or_else(super::super::settings::default_settings_file)
            .and_then(|f| f.parent().map(|p| p.join("sql-scripts")))
            .unwrap_or_else(|| forge_core::tempdirs::private_subdir("sql-scripts"))
    }

    /// File > New > SQL Script: a new file in the scripts folder, opened,
    /// on connection `def` when given.
    pub fn new_script(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        def: Option<&str>,
    ) -> Option<PathBuf> {
        let dir = Self::scripts_dir(ide);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            ide.set_status(app, format!("Could not make {}: {e}", dir.display()));
            return None;
        }
        // The first name nobody has (created at once, so that two new scripts never share one).
        let mut path = dir.join("Script 1.sql");
        for n in 1..10_000 {
            path = dir.join(format!("Script {n}.sql"));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    ide.set_status(app, format!("Could not write {}: {e}", path.display()));
                    return None;
                }
            }
        }
        if let Some(d) = def {
            ide.set_feature_setting(app, &format!("{SET_CONN}{}", key_of(&path)), d.to_string());
        }
        ide.open_file(app, &path, None);
        // The events about the new tab reach the features after this command (this feature is busy now).
        if let Some(d) = ide.doc_index(&path) {
            let editor = ide.docs[d].editor;
            self.hook_editor(ide, app, &path, editor);
        }
        self.show_script(ide, app, &path);
        ide.show_page(app, PAGE);
        Some(path)
    }

    /// The connection the script `path` uses (the one it is connected to, else the one it was made for).
    pub fn connection_of(&self, ide: &Ide, path: &Path) -> Option<String> {
        self.sessions
            .iter()
            .find(|s| crate::designer::workspace::same_path(&s.path, path))
            .and_then(|s| s.def.clone())
            .or_else(|| {
                ide.feature_setting(&format!("{SET_CONN}{}", key_of(path)))
                    .map(str::to_string)
            })
    }

    /// The dialect the script `path` is written in: its session's engine when connected, else
    /// that of the connection it was made for, else the generic one.
    fn script_dialect(&self, ide: &Ide, path: &Path) -> Dialect {
        if let Some(s) = self
            .sessions
            .iter()
            .find(|s| s.conn.is_some() && crate::designer::workspace::same_path(&s.path, path))
        {
            return dialect_of(s.engine);
        }
        self.connection_of(ide, path)
            .and_then(|c| {
                ide.feature::<DbExplorerFeature>()
                    .and_then(|f| f.definition(&c))
            })
            .and_then(|d| d.engine_kind())
            .map_or(Dialect::Generic, dialect_of)
    }

    /// A new script on connection `conn` holding `sql` (run now when `run`): what the Database
    /// Explorer's Generate SQL, Server Information and data search open.
    pub fn open_text(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        sql: &str,
        run: bool,
    ) -> Option<PathBuf> {
        self.fill_combo(ide, app);
        let path = self.new_script(ide, app, Some(conn))?;
        if let Some(i) = ide.doc_index(&path) {
            let editor = ide.docs[i].editor;
            app[editor].set_text(sql);
        }
        self.show_script(ide, app, &path);
        if run {
            self.run_command(ide, app, true);
        }
        Some(path)
    }

    fn session_index(&mut self, path: &Path) -> usize {
        match self
            .sessions
            .iter()
            .position(|s| crate::designer::workspace::same_path(&s.path, path))
        {
            Some(i) => i,
            None => {
                self.sessions.push(Session::new(path.to_path_buf()));
                self.sessions.len() - 1
            }
        }
    }

    /// The script `path` came to the front: its connection, results and messages show.
    fn show_script(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let i = self.session_index(path);
        if self.current == Some(i) {
            return;
        }
        if let Some(old) = self.current {
            self.park(app, old);
        }
        self.current = Some(i);
        // DB-12: the connection the script had last time is not opened here (an unreachable
        // server would freeze the window at every tab switch): Run connects to it.
        self.rebuild_results(app, i);
        if let Some(m) = self.messages {
            let all = self.sessions[i].messages.join("\n");
            app[m].set_text(&all);
        }
        self.fill_combo(ide, app);
        self.update_controls(app);
        self.update_changes_bar(app);
    }

    /// Keeps the data of the results of session `i` and frees their tabs.
    fn park(&mut self, app: &mut App, i: usize) {
        let tabs: Vec<ResultTab> = std::mem::take(&mut self.sessions[i].results);
        let mut parked = Vec::new();
        for t in tabs {
            app.destroy(t.sheet.id());
            parked.push(Parked {
                rs: t.rs,
                sort: t.sort,
                filter: t.filter,
                changes: t.changes,
                added: t.added,
                originals: t.originals,
            });
        }
        self.sessions[i].parked = parked;
    }

    /// Makes the tabs of session `i`'s parked results.
    fn rebuild_results(&mut self, app: &mut App, i: usize) {
        let parked = std::mem::take(&mut self.sessions[i].parked);
        for p in parked {
            let editable = p.rs.source.is_some();
            // A result with pending edits comes forward: the edits are what the user left.
            let pending = !p.changes.is_empty();
            self.add_result_tab(app, i, p.rs, pending);
            let Some(k) = self.sessions[i].results.len().checked_sub(1) else {
                continue;
            };
            let t = &mut self.sessions[i].results[k];
            (t.sort, t.filter, t.changes, t.added, t.originals) =
                (p.sort, p.filter, p.changes, p.added, p.originals);
            self.fill_grid(app, i, k);
            if editable {
                let g = self.sessions[i].results[k].grid;
                let o = app[g].options().with(GridOption::Editing);
                app[g].set_options(o);
            }
        }
    }

    fn script_closed(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let Some(i) = self
            .sessions
            .iter()
            .position(|s| crate::designer::workspace::same_path(&s.path, path))
        else {
            return;
        };
        if self.current == Some(i) {
            self.park(app, i);
            self.current = None;
        }
        self.close_connection(app, i);
        self.sessions.remove(i);
        if let Some(c) = self.current.as_mut()
            && *c > i
        {
            *c -= 1;
        }
        if let Some(job) = &mut self.job {
            if job.session == i {
                self.job = None;
            } else if job.session > i {
                // The running script's session moved down with the removal.
                job.session -= 1;
            }
        }
        self.fill_combo(ide, app);
        self.update_controls(app);
    }

    fn close_connection(&mut self, app: &mut App, i: usize) {
        // The statement thread first: it cancels what runs and closes its connection.
        self.sessions[i].link = None;
        self.sessions[i].lost = false;
        if let Some(c) = self.sessions[i].conn.take() {
            run::disconnect(app, c);
        }
    }

    fn disconnect_session(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        self.close_connection(app, i);
        let s = &mut self.sessions[i];
        s.def = None;
        s.spec = None;
        s.schema = None;
        let key = format!("{SET_CONN}{}", key_of(&s.path));
        ide.set_feature_setting(app, &key, String::new());
    }

    fn disconnect_current(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(cur) = self.current else { return };
        let path = self.sessions[cur].path.clone();
        if !self.confirm_transaction_end(ide, app, &path) {
            return;
        }
        self.disconnect_session(ide, app, cur);
        self.fill_combo(ide, app);
        self.update_controls(app);
    }

    /// Connects session `i` to definition `name`.  The connect itself runs on this thread (the
    /// engine's connection is thread-bound): the wait cursor and the status line say so (DB-12).
    pub fn connect_session(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        name: &str,
    ) -> Result<(), String> {
        ide.set_status(app, format!("Connecting to {name}..."));
        app.begin_wait_cursor();
        app.process_messages();
        let r = self.connect_session_now(ide, app, i, name);
        app.end_wait_cursor();
        r
    }

    fn connect_session_now(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        name: &str,
    ) -> Result<(), String> {
        let def = ide
            .feature::<DbExplorerFeature>()
            .and_then(|f| f.definition(name))
            .ok_or_else(|| format!("no connection definition is called {name}"))?;
        let spec = def
            .spec()
            .ok_or_else(|| format!("{name}: the engine {} is unknown", def.engine))?;
        self.close_connection(app, i);
        // A connection of a kind such as Production starts without auto-commit.
        let manual = self.sessions[i].manual || def.policy().manual_commit;
        self.sessions[i].manual = manual;
        self.sessions[i].read_only = def.policy().read_only;
        // The component reads the schema; the statements run on the session's own thread and connection.
        let conn = run::connect(app, &spec, false)?;
        // DB-20: a read-only session is made read-only before its first transaction starts.
        let read_only = def.policy().read_only;
        let mut link = match SqlSession::new(app, conn, spec.engine, manual && !read_only) {
            Ok(l) => l,
            Err(e) => {
                run::disconnect(app, conn);
                return Err(e);
            }
        };
        if read_only && let Some(stmt) = super::dbexplorer::guard::read_only_statement(spec.engine)
        {
            if let Err(e) = link.run_wait(app, stmt, 1, 0) {
                self.say(app, i, format!("Could not make the session read-only: {e}"));
            }
            if manual && let Err(e) = link.set_manual(app, true) {
                run::disconnect(app, conn);
                return Err(e);
            }
        } else if read_only
            && manual
            && let Err(e) = link.set_manual(app, true)
        {
            run::disconnect(app, conn);
            return Err(e);
        }
        // The definition's init statements, on the session's own connection (SET search_path...).
        for stmt in def
            .init_sql
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            if let Err(e) = link.run_wait(app, stmt, 1, 0) {
                self.say(app, i, format!("Init statement failed ({stmt}): {e}"));
            }
        }
        let note = match encryption_query(spec.engine) {
            Some(q) => match link.run_wait(app, q, 1, 0) {
                Ok(Outcome::Rows(rs)) => encryption_note(spec.engine, &rs),
                _ => "",
            },
            None => "",
        };
        let schema = spec.schema(app).ok();
        let s = &mut self.sessions[i];
        s.link = Some(link);
        s.def = Some(def.name.clone());
        s.engine = spec.engine;
        s.spec = Some(spec);
        s.conn = Some(conn);
        s.schema = schema;
        s.checked = 0;
        let key = format!("{SET_CONN}{}", key_of(&s.path));
        ide.set_feature_setting(app, &key, def.name.clone());
        self.say(app, i, format!("Connected to {}{note}.", def.name));
        Ok(())
    }

    /// When `e` says that the PostgreSQL server of session `i` closed the connection: says what
    /// went with it.  The next run connects again, so that the session is set up as it was
    /// (read-only, the init statements).
    fn note_lost_connection(&mut self, app: &mut App, i: usize, e: &str) {
        let s = &mut self.sessions[i];
        if s.lost || s.engine != DbEngine::Postgres || !connection_closed(e) {
            return;
        }
        s.lost = true;
        let open = s.link.as_ref().is_some_and(|l| l.in_transaction());
        self.say(
            app,
            i,
            if open {
                "The connection was lost, and its open transaction with it: the server rolled it back. The next run connects again."
            } else {
                "The connection was lost. The next run connects again."
            }
            .into(),
        );
    }

    /// Connects session `i`, whose connection was lost, again.  Whether it is connected.
    fn connect_again(&mut self, ide: &mut Ide, app: &mut App, i: usize) -> bool {
        let Some(name) = self.sessions[i].def.clone() else {
            return false;
        };
        self.say(
            app,
            i,
            format!("The connection to {name} was lost: connecting again, with its settings and init statements."),
        );
        let r = self.connect_session(ide, app, i, &name);
        if let Err(e) = &r {
            self.say(app, i, format!("Could not connect to {name}: {e}"));
            ide.set_status(app, format!("Could not connect to {name}: {e}"));
            self.fill_combo(ide, app);
            self.update_controls(app);
        }
        r.is_ok()
    }

    /// Asks which connection the script in front uses.
    fn choose_connection(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(cur) = self.ensure_session(ide, app) else {
            return;
        };
        self.fill_combo(ide, app);
        if self.names.is_empty() {
            ide.set_status(
                app,
                "No connection is defined yet: Database Explorer > New Connection...",
            );
            return;
        }
        let Some(k) = super::super::code::quick_pick_dialog(
            app,
            "Connection of the script",
            "Type a connection name",
            self.names.clone(),
            false,
        ) else {
            return;
        };
        let name = self.names[k].clone();
        let path = self.sessions[cur].path.clone();
        if !self.confirm_transaction_end(ide, app, &path) {
            return;
        }
        if let Err(e) = self.connect_session(ide, app, cur, &name) {
            self.say(app, cur, format!("Could not connect to {name}: {e}"));
            ide.set_status(app, format!("Could not connect to {name}: {e}"));
        }
        self.fill_combo(ide, app);
        self.update_controls(app);
    }

    /// The session of the script in front (a SQL tab must be in front).
    fn ensure_session(&mut self, ide: &mut Ide, app: &mut App) -> Option<usize> {
        let doc = ide.active_doc(app).filter(|i| is_sql(&ide.docs[*i].path));
        match doc {
            Some(d) => {
                let path = ide.docs[d].path.clone();
                self.show_script(ide, app, &path);
                self.current
            }
            None => {
                ide.set_status(app, "Open a SQL script first (File > New SQL Script).");
                None
            }
        }
    }

    /// `true` when the script may go on (no open transaction, or the user decided about it).
    fn confirm_transaction_end(&mut self, ide: &mut Ide, app: &mut App, path: &Path) -> bool {
        let Some(i) = self
            .sessions
            .iter()
            .position(|s| crate::designer::workspace::same_path(&s.path, path))
        else {
            return true;
        };
        if !self.sessions[i]
            .link
            .as_ref()
            .is_some_and(|l| l.manual() && l.in_transaction())
        {
            return true;
        }
        let name = self.sessions[i].def.clone().unwrap_or_default();
        let text = format!(
            "The script has an open transaction on {name}. Commit its changes?\n\nYes commits, No rolls them back."
        );
        match app.message_dlg(
            "SQL",
            &text,
            MsgDlgType::Warning,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
        ) {
            ModalResult::Yes => self.end_session_transaction(ide, app, i, true),
            ModalResult::No => {
                self.end_session_transaction(ide, app, i, false);
                true
            }
            _ => false,
        }
    }

    /// Commits or rolls back what is open in session `i`.  Whether that was done.
    fn end_session_transaction(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        commit: bool,
    ) -> bool {
        let Some(link) = self.sessions[i].link.as_mut() else {
            return true;
        };
        let r = if commit {
            link.commit(app)
        } else {
            link.rollback(app)
        };
        let done = r.is_ok();
        match r {
            Ok(()) => self.say(
                app,
                i,
                if commit {
                    "Committed.".into()
                } else {
                    "Rolled back.".into()
                },
            ),
            Err(e) => {
                self.say(
                    app,
                    i,
                    format!(
                        "{}: {e}",
                        if commit {
                            "Commit failed"
                        } else {
                            "Rollback failed"
                        }
                    ),
                );
                self.note_lost_connection(app, i, &e);
                ide.set_status(
                    app,
                    format!(
                        "{}: {e}",
                        if commit {
                            "Commit failed"
                        } else {
                            "Rollback failed"
                        }
                    ),
                );
            }
        }
        self.update_controls(app);
        done
    }

    fn end_transaction(&mut self, ide: &mut Ide, app: &mut App, commit: bool) {
        let Some(cur) = self.current.or_else(|| self.ensure_session(ide, app)) else {
            return;
        };
        if self.sessions[cur].conn.is_none() {
            ide.set_status(app, "The script has no connection.");
            return;
        }
        self.end_session_transaction(ide, app, cur, commit);
    }
}

/// Whether PostgreSQL's error `e` is the end of the connection: the client library's own (no
/// SQLSTATE), or the server's word that it shuts the session down.  A statement's error about
/// some other connection (`dblink`) has another state.
fn connection_closed(e: &str) -> bool {
    use ccl::db::errors::{DbErrorKind, classify, sqlstate};
    classify(e) == DbErrorKind::ServerGone && sqlstate(e).is_none_or(|s| s.starts_with("57P"))
}

// ---- running -----------------------------------------------------------------------------

impl SqlEditorFeature {
    /// The text and offset of the script in front.
    fn script_text(&self, ide: &Ide, app: &App) -> Option<(usize, String)> {
        let d = ide.active_doc(app).filter(|i| is_sql(&ide.docs[*i].path))?;
        Some((d, app[ide.docs[d].editor].text()))
    }

    /// Opens the selection, else the statement at the caret, else the whole script in the Visual
    /// Query Editor, linked to the script (both follow each other).
    fn open_visual(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((d, text)) = self.script_text(ide, app) else {
            ide.set_status(
                app,
                "Open an SQL script first: the Query Editor opens its SQL.",
            );
            return;
        };
        let path = ide.docs[d].path.clone();
        let Some(conn) = self.connection_of(ide, &path) else {
            ide.set_status(app, "Choose the connection of the script first (SQL: Choose the Connection): the Query Editor needs its schema.");
            return;
        };
        let editor = ide.docs[d].editor;
        let (start, end) = if app[editor].has_selection() {
            let sel = app[editor].selection();
            let (a, b) = (
                split::offset_of(&text, sel.start.line, sel.start.col),
                split::offset_of(&text, sel.end.line, sel.end.col),
            );
            let (a, b) = (a.min(b), a.max(b));
            let region = &text[a..b];
            let lead = region.len() - region.trim_start().len();
            let body = region.trim().trim_end_matches(';').trim_end();
            (a + lead, a + lead + body.len())
        } else {
            let statements = split::split_for(&text, self.script_dialect(ide, &path));
            let caret = app[editor].caret();
            let at = split::offset_of(&text, caret.line, caret.col);
            match split::statement_at(&statements, at).or(if statements.len() == 1 {
                Some(0)
            } else {
                None
            }) {
                Some(k) => {
                    let st = &statements[k];
                    if text.get(st.start..st.start + st.text.len()) == Some(st.text.as_str()) {
                        (st.start, st.start + st.text.len())
                    } else {
                        let a = text.find(st.text.as_str()).unwrap_or(0);
                        (a, a + st.text.len())
                    }
                }
                None => {
                    let lead = text.len() - text.trim_start().len();
                    let body = text.trim().trim_end_matches(';').trim_end();
                    (lead, lead + body.len())
                }
            }
        };
        if start >= end {
            ide.set_status(app, "There is no SQL to open in the Query Editor.");
            return;
        }
        let opened = ide
            .with_feature::<super::qbe::QbeFeature, _>(app, |f, ide, app| {
                f.open_from_sql(ide, app, &conn, &path, &text, start, end)
            })
            .flatten();
        if opened.is_none() {
            ide.set_status(
                app,
                "The Query Editor could not open (is the connection defined?).",
            );
        }
    }

    /// Ctrl+Alt+Enter: the selection or the statement at the caret; `script`: all of them.
    fn run_command(&mut self, ide: &mut Ide, app: &mut App, script: bool) {
        let Some(cur) = self.ensure_session(ide, app) else {
            return;
        };
        let Some((d, text)) = self.script_text(ide, app) else {
            return;
        };
        if self.job.is_some() {
            ide.set_status(app, "A script is running: Cancel stops it.");
            return;
        }
        let editor = ide.docs[d].editor;
        let sel = app[editor].selection();
        let (base, region) = if script {
            (0, text.clone())
        } else if app[editor].has_selection() {
            let (a, b) = (
                split::offset_of(&text, sel.start.line, sel.start.col),
                split::offset_of(&text, sel.end.line, sel.end.col),
            );
            (a, text[a..b].to_string())
        } else {
            (0, text.clone())
        };
        // The statement at the caret unless it is the script or the selection.
        let at = (!script && !app[editor].has_selection()).then(|| {
            let caret = app[editor].caret();
            split::offset_of(&text, caret.line, caret.col)
        });
        let statements_in = |dialect: Dialect| -> Vec<Statement> {
            let statements = split::split_for(&region, dialect);
            match at {
                None => statements,
                Some(at) => split::statement_at(&statements, at)
                    .map(|k| vec![statements[k].clone()])
                    .unwrap_or_default(),
            }
        };
        let mut dialect = self.script_dialect(ide, &ide.docs[d].path);
        let mut statements = statements_in(dialect);
        if statements.is_empty() {
            ide.set_status(app, "There is no statement to run here.");
            return;
        }
        if self.sessions[cur].conn.is_none() {
            if !self.pick_default_connection(ide, app, cur) {
                return;
            }
            // The connection picked may write strings another way.
            let now = dialect_of(self.sessions[cur].engine);
            if now != dialect {
                dialect = now;
                statements = statements_in(dialect);
                if statements.is_empty() {
                    ide.set_status(app, "There is no statement to run here.");
                    return;
                }
            }
        }
        let Some(items) = self.items_of(app, cur, base, statements, dialect) else {
            return;
        };
        if !self.guard_items(ide, app, cur, &items) {
            return;
        }
        self.start_job(ide, app, cur, items, false);
    }

    /// Whether the connection's flags (read-only, confirm; Production confirms) allow running `items`.
    fn guard_items(&mut self, ide: &mut Ide, app: &mut App, cur: usize, items: &[Item]) -> bool {
        use super::dbexplorer::guard::{Verdict, modifies, script_verdict};
        let Some(name) = self.sessions[cur].def.clone() else {
            return true;
        };
        let Some(def) = ide
            .feature::<DbExplorerFeature>()
            .and_then(|f| f.definition(&name))
        else {
            return true;
        };
        let dialect = Dialect::from_engine(&def.engine);
        match script_verdict(def.policy(), dialect, items.iter().map(|x| x.sql.as_str())) {
            Verdict::Allow => true,
            Verdict::Refuse(why) => {
                self.say(app, cur, format!("Not run: {why}."));
                ide.set_status(app, format!("{name}: {why}."));
                false
            }
            Verdict::Confirm => {
                let first = items
                    .iter()
                    .find(|x| modifies(&x.sql, dialect))
                    .map_or("", |x| x.sql.lines().next().unwrap_or(""));
                app.message_dlg(&format!("Run on {name}?"), &format!("{name} is marked {}.\n\nThis changes data or the schema:\n{first}\n\nRun it?", if def.is_production() { "Production" } else { "as asking first" }), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) == ModalResult::Yes
            }
        }
    }

    /// With no connection yet: the only definition, else a pick.  Whether the script has one now.
    fn pick_default_connection(&mut self, ide: &mut Ide, app: &mut App, cur: usize) -> bool {
        self.fill_combo(ide, app);
        // The connection the script had last time (DB-12).
        let last = ide
            .feature_setting(&format!("{SET_CONN}{}", key_of(&self.sessions[cur].path)))
            .map(str::to_string)
            .and_then(|n| {
                self.names
                    .iter()
                    .find(|x| x.eq_ignore_ascii_case(&n))
                    .cloned()
            });
        if let Some(name) = last {
            return match self.connect_session(ide, app, cur, &name) {
                Ok(()) => {
                    self.fill_combo(ide, app);
                    true
                }
                Err(e) => {
                    self.say(app, cur, format!("Could not connect to {name}: {e}"));
                    ide.set_status(app, format!("Could not connect to {name}: {e}"));
                    false
                }
            };
        }
        let name = match self.names.len() {
            0 => {
                ide.set_status(
                    app,
                    "No connection is defined yet: Database Explorer > New Connection...",
                );
                return false;
            }
            1 => self.names[0].clone(),
            _ => match super::super::code::quick_pick_dialog(
                app,
                "Run on which connection?",
                "Type a connection name",
                self.names.clone(),
                false,
            ) {
                Some(k) => self.names[k].clone(),
                None => return false,
            },
        };
        match self.connect_session(ide, app, cur, &name) {
            Ok(()) => {
                self.fill_combo(ide, app);
                true
            }
            Err(e) => {
                self.say(app, cur, format!("Could not connect to {name}: {e}"));
                ide.set_status(app, format!("Could not connect to {name}: {e}"));
                false
            }
        }
    }

    /// The things to run: placeholders asked for and bound.
    fn items_of(
        &mut self,
        app: &mut App,
        cur: usize,
        base: usize,
        statements: Vec<Statement>,
        dialect: Dialect,
    ) -> Option<Vec<Item>> {
        let mut wanted: Vec<Placeholder> = Vec::new();
        for s in &statements {
            for p in split::placeholders_for(&s.text, dialect) {
                if !wanted.contains(&p) {
                    wanted.push(p);
                }
            }
        }
        let mut answers: Vec<(Placeholder, String)> = Vec::new();
        for p in &wanted {
            let key = p.label();
            let default = self.sessions[cur]
                .params
                .get(&key)
                .cloned()
                .unwrap_or_default();
            let v = super::super::code::input_dialog(
                app,
                "SQL parameter",
                &format!(
                    "Value for {key} (a number, text, or NULL; type {} itself to leave it in the statement):",
                    p.source_text()
                ),
                &default,
            )?;
            self.sessions[cur].params.insert(key, v.clone());
            // The placeholder's own text means "leave it as written" (a PostgreSQL `?`).
            if v.trim() != p.source_text() {
                answers.push((p.clone(), v));
            }
        }
        Some(
            statements
                .into_iter()
                .map(|s| Item {
                    sql: split::bind_for(&s.text, &answers, dialect),
                    shown: s.text.clone(),
                    start: base + s.start,
                    end: base + s.end,
                })
                .collect(),
        )
    }

    fn start_job(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        cur: usize,
        items: Vec<Item>,
        plan: bool,
    ) {
        // DB-11: a run clears the results, and with them the grid edits not yet applied.
        let pending: usize = self.sessions[cur]
            .results
            .iter()
            .map(|t| t.changes.len())
            .sum();
        if pending > 0
            && app.message_dlg(
                "SQL",
                &format!("The result has {pending} pending change(s) that were not applied. Discard them and run?"),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
        {
            return;
        }
        self.sessions[cur].messages.clear();
        if let Some(m) = self.messages {
            app[m].set_text("");
        }
        // Earlier results go when a run starts (a script's results stay together).
        self.clear_results(app, cur);
        if self.sessions[cur].lost && !self.connect_again(ide, app, cur) {
            return;
        }
        self.job = Some(Job {
            session: cur,
            items,
            next: 0,
            started: Instant::now(),
            plan,
            running: None,
            cancelling: false,
            stmt_started: Instant::now(),
        });
        ide.show_page(app, PAGE);
        // Rows need room: the bottom pane is made taller when it is short.
        if let Some(p) = ide
            .messages_pane
            .map(|p| p.id())
            .filter(|p| app.control(*p).is_some_and(|c| c.ctl().height() < 300))
            && let Some(c) = app.control_mut(p)
        {
            c.ctl_mut().set_height(320);
        }
        self.update_controls(app);
    }

    fn cancel(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(job) = self.job.as_mut() else { return };
        let cur = job.session;
        // A statement is running: the engine is told, and the step that sees it end reports the cancel.
        if job.running.is_some() {
            job.cancelling = true;
            if let Some(link) = self.sessions.get_mut(cur).and_then(|s| s.link.as_mut()) {
                link.cancel();
            }
            ide.set_status(app, "Canceling...");
            self.update_controls(app);
            return;
        }
        if let Some(job) = self.job.take() {
            let rest = job.items.len() - job.next;
            self.say(
                app,
                job.session,
                format!(
                    "Canceled: {rest} statement{} not run.",
                    if rest == 1 { "" } else { "s" }
                ),
            );
            ide.set_status(app, "The script was canceled.");
            self.update_controls(app);
        }
    }

    /// On idle: starts the next statement of the job, or takes the outcome of the one that runs.
    fn step(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(mut job) = self.job.take() else {
            return;
        };
        let cur = job.session;
        if cur >= self.sessions.len() {
            return;
        }
        // A statement runs on the session's thread: the window goes on; look whether it is done.
        if let Some(item) = job.running.take() {
            let Some(link) = self.sessions[cur].link.as_mut() else {
                self.say(
                    app,
                    cur,
                    "The connection was closed while the statement ran.".into(),
                );
                self.finish(ide, app, cur, job.started, false);
                return;
            };
            match link.poll() {
                None => {
                    job.running = Some(item);
                    self.job = Some(job);
                    // The elapsed time in the info line, a few times a second.
                    if self
                        .last_tick
                        .is_none_or(|t| t.elapsed().as_millis() >= 200)
                    {
                        self.last_tick = Some(Instant::now());
                        self.update_controls(app);
                    }
                }
                Some(outcome) => self.statement_done(ide, app, job, item, outcome),
            }
            return;
        }
        let item = job.items[job.next].clone();
        job.next += 1;
        let page = self.page_size(ide);
        let Some(link) = self.sessions[cur].link.as_mut() else {
            self.say(app, cur, "The script has no connection.".into());
            self.update_controls(app);
            return;
        };
        job.stmt_started = Instant::now();
        if let Err(e) = link.start(&item.sql, if job.plan { usize::MAX / 4 } else { page }, 0) {
            self.statement_done(ide, app, job, item, Err(e));
            return;
        }
        job.running = Some(item);
        self.job = Some(job);
        self.update_controls(app);
    }

    /// A statement ended: show what it gave and go on with the script.
    fn statement_done(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        mut job: Job,
        item: Item,
        outcome: Result<Outcome, String>,
    ) {
        let cur = job.session;
        let engine = self.sessions[cur].engine;
        let connection = self.sessions[cur].def.clone().unwrap_or_default();
        let millis = job.stmt_started.elapsed().as_millis() as u64;
        match outcome {
            Ok(Outcome::Rows(rs)) => {
                let n = rs.rows.len();
                self.say(
                    app,
                    cur,
                    format!(
                        "OK  {} - {n} row{}{} in {} ms",
                        one_line(&item.shown, 80),
                        if n == 1 { "" } else { "s" },
                        if rs.more { " (more to fetch)" } else { "" },
                        rs.millis
                    ),
                );
                self.record(
                    &connection,
                    &item.shown,
                    true,
                    rs.millis as u64,
                    Some(n),
                    None,
                );
                if job.plan {
                    // The plan window when the engine's output reads as a plan; the text otherwise.
                    match crate::sqltools::plan_parse::parse_result(dialect_of(engine), &rs) {
                        Ok(mut plan) => {
                            plan.sql = item.shown.clone();
                            let text = plan.to_text();
                            self.say(app, cur, format!("Plan:\n{text}"));
                            self.add_plan_tab(app, cur, &text);
                            let me = ide.component_id();
                            let recent = ide.with_feature::<super::dbplan::DbPlanFeature, _>(
                                app,
                                |f, _, _| {
                                    let before = f.recent.clone();
                                    f.remember(plan.clone());
                                    before
                                },
                            );
                            app.defer_until_back(me, move |app| {
                                super::dbplan::view::show(app, plan, recent.unwrap_or_default())
                            });
                        }
                        Err(_) => {
                            let text = run::plan_text(engine, &rs);
                            self.say(app, cur, format!("Plan:\n{text}"));
                            self.add_plan_tab(app, cur, &text);
                        }
                    }
                } else {
                    self.add_result_tab(app, cur, rs, true);
                    self.detect_source(app, cur);
                }
            }
            Ok(Outcome::Done { affected, millis }) => {
                self.say(
                    app,
                    cur,
                    format!(
                        "OK  {} - {affected} row{} affected in {millis} ms",
                        one_line(&item.shown, 80),
                        if affected == 1 { "" } else { "s" }
                    ),
                );
                self.record(
                    &connection,
                    &item.shown,
                    true,
                    millis as u64,
                    Some(affected),
                    None,
                );
            }
            Err(e) if job.cancelling || e == session::cancelled_text() => {
                let rest = job.items.len() - job.next;
                self.say(app, cur, format!("CANCELED  {}", one_line(&item.shown, 80)));
                self.record(
                    &connection,
                    &item.shown,
                    false,
                    millis,
                    None,
                    Some("canceled".into()),
                );
                if rest > 0 {
                    self.say(
                        app,
                        cur,
                        format!(
                            "Canceled: {rest} statement{} not run.",
                            if rest == 1 { "" } else { "s" }
                        ),
                    );
                }
                ide.set_status(app, "The statement was canceled.");
                self.finish(ide, app, cur, job.started, false);
                return;
            }
            Err(e) => {
                self.say(
                    app,
                    cur,
                    format!("ERROR  {}\n    {e}", one_line(&item.shown, 80)),
                );
                self.note_lost_connection(app, cur, &e);
                self.record(
                    &connection,
                    &item.shown,
                    false,
                    millis,
                    None,
                    Some(e.clone()),
                );
                self.select_failing(ide, app, item.start, item.end);
                ide.set_status(app, format!("SQL error: {e}"));
                self.select_tab_named(app, "Messages");
                let rest = job.items.len() - job.next;
                if rest > 0 {
                    self.say(
                        app,
                        cur,
                        format!(
                            "Stopped: {rest} statement{} not run.",
                            if rest == 1 { "" } else { "s" }
                        ),
                    );
                }
                self.finish(ide, app, cur, job.started, false);
                return;
            }
        }
        if job.cancelling {
            // The statement ended before the cancel got to it: the rest of the script does not run.
            let rest = job.items.len() - job.next;
            if rest > 0 {
                self.say(
                    app,
                    cur,
                    format!(
                        "Canceled: {rest} statement{} not run.",
                        if rest == 1 { "" } else { "s" }
                    ),
                );
            }
            ide.set_status(app, "The script was canceled.");
            self.finish(ide, app, cur, job.started, false);
            return;
        }
        if job.next < job.items.len() {
            job.running = None;
            self.job = Some(job);
            return;
        }
        self.finish(ide, app, cur, job.started, true);
    }

    fn finish(&mut self, ide: &mut Ide, app: &mut App, cur: usize, started: Instant, ok: bool) {
        self.job = None;
        if ok {
            let results = self.sessions[cur].results.len();
            ide.set_status(
                app,
                format!(
                    "SQL done in {} ms{}.",
                    started.elapsed().as_millis(),
                    if results > 0 {
                        format!(" - {results} result{}", if results == 1 { "" } else { "s" })
                    } else {
                        String::new()
                    }
                ),
            );
        }
        self.fill_history(app);
        self.update_controls(app);
    }

    fn record(
        &mut self,
        connection: &str,
        sql: &str,
        ok: bool,
        millis: u64,
        rows: Option<usize>,
        error: Option<String>,
    ) {
        self.aids.note_statement(sql);
        if let Some(h) = self.history.as_mut() {
            h.add(history::Entry {
                time: history::now(),
                connection: connection.to_string(),
                sql: sql.to_string(),
                ok,
                millis,
                rows,
                error,
            });
        }
    }

    /// Selects the statement that failed in the script in front.
    fn select_failing(&mut self, ide: &mut Ide, app: &mut App, start: usize, end: usize) {
        let Some((d, text)) = self.script_text(ide, app) else {
            return;
        };
        let (a, b) = (
            split::pos_of(&text, start),
            split::pos_of(&text, end.min(text.len())),
        );
        let editor = ide.docs[d].editor;
        app[editor].select(TextPos::new(a.0, a.1), TextPos::new(b.0, b.1));
    }

    fn explain(&mut self, ide: &mut Ide, app: &mut App, analyze: bool) {
        let Some(cur) = self.ensure_session(ide, app) else {
            return;
        };
        let Some((d, text)) = self.script_text(ide, app) else {
            return;
        };
        let editor = ide.docs[d].editor;
        let caret = app[editor].caret();
        let statements = split::split_for(&text, self.script_dialect(ide, &ide.docs[d].path));
        let Some(k) =
            split::statement_at(&statements, split::offset_of(&text, caret.line, caret.col))
        else {
            ide.set_status(app, "There is no statement to explain here.");
            return;
        };
        if self.sessions[cur].conn.is_none() && !self.pick_default_connection(ide, app, cur) {
            return;
        }
        let s = &statements[k];
        let engine = self.sessions[cur].engine;
        // Placeholders are asked for and bound, then the statement is wrapped in its EXPLAIN.
        let Some(items) = self.items_of(
            app,
            cur,
            0,
            vec![Statement {
                start: s.start,
                end: s.end,
                text: s.text.clone(),
                line: s.line,
            }],
            dialect_of(engine),
        ) else {
            return;
        };
        let sql =
            match crate::sqltools::plan::explain_sql(dialect_of(engine), &items[0].sql, analyze) {
                Ok(sql) => sql,
                Err(e) => {
                    self.say(app, cur, e.clone());
                    ide.set_status(app, e);
                    return;
                }
            };
        let items = vec![Item {
            sql,
            ..items[0].clone()
        }];
        // DB-06: EXPLAIN ANALYZE runs the statement, so the connection's guard applies.
        if !self.guard_items(ide, app, cur, &items) {
            return;
        }
        self.start_job(ide, app, cur, items, true);
    }
}

// ---- what tests and other features read -------------------------------------------------------

impl SqlEditorFeature {
    /// The results of the script in front, in tab order.
    pub fn current_results(&self) -> Vec<&ResultSet> {
        self.current
            .map(|i| self.sessions[i].results.iter().map(|t| &t.rs).collect())
            .unwrap_or_default()
    }

    /// The messages of the script in front.
    pub fn message_log(&self) -> Vec<String> {
        self.current
            .map(|i| self.sessions[i].messages.clone())
            .unwrap_or_default()
    }

    /// A script is running (Cancel stops it).
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn history_entries(&self) -> Vec<history::Entry> {
        self.history
            .as_ref()
            .map(|h| h.entries().to_vec())
            .unwrap_or_default()
    }

    /// The definition the script in front is connected to.
    pub fn connection_name(&self) -> Option<String> {
        self.current.and_then(|i| self.sessions[i].def.clone())
    }

    /// The script in front has a transaction open.
    pub fn transaction_open(&self, app: &App) -> bool {
        let _ = app;
        self.current
            .and_then(|i| self.sessions[i].link.as_ref())
            .is_some_and(|l| l.in_transaction())
    }

    /// The script in front commits by hand (what the Auto-commit box shows).
    pub fn manual_mode(&self) -> bool {
        self.current.is_some_and(|i| self.sessions[i].manual)
    }

    /// The text of the cell of result `k` (grid row and column, 0 is the fixed one).
    pub fn grid_text(&self, app: &App, k: usize, row: usize, col: usize) -> String {
        self.current
            .and_then(|i| self.sessions[i].results.get(k))
            .map(|t| app[t.grid].cell(col, row).to_string())
            .unwrap_or_default()
    }

    /// Types `value` into a cell of result `k` the way the grid's editor does (`row` and `col` count from 1).
    pub fn edit_cell(&mut self, app: &mut App, k: usize, row: usize, col: usize, value: &str) {
        let Some(g) = self
            .current
            .and_then(|i| self.sessions[i].results.get(k))
            .map(|t| t.grid.id())
        else {
            return;
        };
        self.cell_edited(app, g, col, row, value.to_string());
    }

    /// A click on the header of column `col` (from 1) of result `k`.
    pub fn click_header(&mut self, app: &mut App, k: usize, col: usize) {
        let Some(g) = self
            .current
            .and_then(|i| self.sessions[i].results.get(k))
            .map(|t| t.grid.id())
        else {
            return;
        };
        self.header_clicked(app, g, col);
    }

    /// Selects result tab `k`.
    pub fn select_result(&mut self, app: &mut App, k: usize) {
        let (Some(tabs), Some(sheet)) = (
            self.tabs,
            self.current
                .and_then(|i| self.sessions[i].results.get(k))
                .map(|t| t.sheet.id()),
        ) else {
            return;
        };
        app.with_taken_as::<PageControl, _>(tabs, |app, pc| pc.select_page(app, Some(sheet)));
    }

    /// Sets the filter box.
    pub fn set_filter(&mut self, app: &mut App, text: &str) {
        if let Some(f) = self.filter {
            app[f].set_text(text);
        }
        self.filter_changed(app);
    }

    /// The history list's lines.
    pub fn history_lines(&self, app: &App) -> Vec<String> {
        self.history_list
            .map(|l| app[l].items().iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Switches the script in front between auto-commit and manual commit (the check box).
    pub fn set_manual_mode(&mut self, ide: &mut Ide, app: &mut App, manual: bool) {
        self.set_auto_commit(ide, app, !manual);
    }

    /// The completion labels the script's schema offers at byte `offset` of `text`.
    pub fn completion_labels(&self, text: &str, offset: usize) -> Vec<String> {
        let (schema, engine) = match self.current.map(|i| &self.sessions[i]) {
            Some(s) => (s.schema.clone().unwrap_or_default(), s.engine),
            None => (Schema::default(), DbEngine::Sqlite),
        };
        let cat = Catalog::new(&schema, dialect_of(engine));
        complete::complete(text, offset, &cat)
            .items
            .into_iter()
            .map(|i| i.label)
            .collect()
    }

    /// Checks the script in front for errors now (the idle tick does it a moment after typing).
    pub fn refresh_marks_now(&mut self, ide: &mut Ide, app: &mut App) {
        self.refresh_marks(ide, app);
    }
}

/// A table or columns of the Database Explorer dropped at `pos` (the IDE's client coordinates):
/// their names go into the SQL script in front when the drop is on its editor.  Whether it was.
pub fn drop_on_editor(ide: &mut Ide, app: &mut App, items: &[DbItem], pos: Point) -> bool {
    let Some(d) = ide.active_doc(app).filter(|i| is_sql(&ide.docs[*i].path)) else {
        return false;
    };
    let editor = ide.docs[d].editor;
    let o = app.client_to_form(editor.id(), Point::new(0, 0));
    let (w, h) = (app[editor].ctl.width(), app[editor].ctl.height());
    if pos.x < o.x || pos.y < o.y || pos.x >= o.x + w || pos.y >= o.y + h {
        return false;
    }
    let engine = items
        .first()
        .and_then(|i| {
            ide.feature::<DbExplorerFeature>()
                .and_then(|f| f.definition(i.connection()))
        })
        .and_then(|d| d.engine_kind())
        .unwrap_or(DbEngine::Sqlite);
    let text = match items.first() {
        Some(DbItem::Table(_, t)) => engine.quote_table(t),
        Some(DbItem::Column(..)) => items
            .iter()
            .filter_map(|i| {
                if let DbItem::Column(_, _, c) = i {
                    Some(engine.quote(c))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => return false,
    };
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor.id(), |app, e| e.insert_text(app, &text));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlrun::result::Cell;

    fn rs(cells: &[&str]) -> ResultSet {
        ResultSet {
            rows: vec![cells.iter().map(|c| Cell::text(*c)).collect()],
            ..Default::default()
        }
    }

    #[test]
    fn only_the_sessions_own_connection_counts_as_lost() {
        for lost in [
            "connection closed",
            "FATAL: terminating connection due to administrator command [SQLSTATE 57P01]",
            "error communicating with the server: Connection reset by peer (os error 104)",
        ] {
            assert!(connection_closed(lost), "{lost}");
        }
        for other in [
            "ERROR: could not establish connection (connection refused) [SQLSTATE 08001]",
            "ERROR: connection closed by the remote side [SQLSTATE XX000]",
            "ERROR: syntax error at or near \"x\" [SQLSTATE 42601]",
        ] {
            assert!(!connection_closed(other), "{other}");
        }
    }

    #[test]
    // DB-02
    fn encryption_note_names_tls_or_unencrypted_for_postgres_and_mysql() {
        assert_eq!(encryption_note(DbEngine::Postgres, &rs(&["t"])), " (TLS)");
        assert_eq!(
            encryption_note(DbEngine::Postgres, &rs(&["f"])),
            " (not encrypted)"
        );
        assert_eq!(
            encryption_note(
                DbEngine::MySql,
                &rs(&["Ssl_cipher", "TLS_AES_256_GCM_SHA384"])
            ),
            " (TLS)"
        );
        assert_eq!(
            encryption_note(DbEngine::MySql, &rs(&["Ssl_cipher", ""])),
            " (not encrypted)"
        );
        assert_eq!(
            encryption_note(DbEngine::Postgres, &ResultSet::default()),
            ""
        );
        assert!(encryption_query(DbEngine::Sqlite).is_none());
    }
}
