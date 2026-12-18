//! The Database Explorer's data tools (what DBeaver's data editor and data tools offer, without
//! JDBC): a table opens in a data viewer tab, paged on the server, filtered, sorted and edited in
//! place; the wizards export, import and transfer data, compare two tables and sync them, make
//! test data and profile columns.  The engines of it are [`crate::dbdata`]; this is the window
//! around them.

pub mod common;
pub mod dialogs;
pub mod view;
pub mod wizards;

use super::dbexplorer::{DbExplorerFeature, DbItem};
use super::*;
use crate::dbdata::formats::{self, ExportOptions, Fmt};
use crate::dbdata::viewer::{QuickFilter, TableView};
use crate::dbdata::{CANCELLED, Db, literal};
use crate::designer::dbmodule::ConnectionSpec;
use crate::sqltools::dialect::Dialect;
use ccl::db::schema::{Schema, TableInfo};
use ccl::stdctrls::{CheckBox, Edit};
use common::{runner_for, spec_of, text_of};
use view::*;
use wizards::Conn;

pub const VIEW_DATA: &str = "DataTools.ViewData";
pub const EXPORT_DATA: &str = "DataTools.ExportData";
pub const IMPORT_DATA: &str = "DataTools.ImportData";
pub const TRANSFER_DATA: &str = "DataTools.TransferData";
pub const COMPARE_DATA: &str = "DataTools.CompareData";
pub const MOCK_DATA: &str = "DataTools.MockData";
pub const PROFILE_DATA: &str = "DataTools.ProfileData";

/// Rows a page of the viewer holds to begin with.
const PAGE: usize = 200;

#[derive(Default)]
pub struct DataToolsFeature {
    viewers: Vec<Viewer>,
}

impl IdeFeature for DataToolsFeature {
    fn id(&self) -> &'static str {
        "datatools"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        let mut v = vec![
            CommandSpec::new(
                VIEW_DATA,
                "Database: View and Edit the Data of the Selected Table",
            ),
            CommandSpec::new(
                EXPORT_DATA,
                "Database: Export Data of the Selected Table or Connection...",
            ),
            CommandSpec::new(IMPORT_DATA, "Database: Import Data from a File..."),
            CommandSpec::new(
                TRANSFER_DATA,
                "Database: Transfer Data to Another Connection...",
            ),
            CommandSpec::new(
                COMPARE_DATA,
                "Database: Compare the Data of the Selected Table with Another Table...",
            ),
            CommandSpec::new(
                MOCK_DATA,
                "Database: Generate Test Data for the Selected Table...",
            ),
            CommandSpec::new(
                PROFILE_DATA,
                "Database: Column Statistics of the Selected Table...",
            ),
        ];
        for (id, caption) in [
            (FIRST, "Data Viewer: First Page"),
            (PREV, "Data Viewer: Previous Page"),
            (NEXT, "Data Viewer: Next Page"),
            (LAST, "Data Viewer: Last Page"),
            (REFRESH, "Data Viewer: Refresh"),
            (COUNT, "Data Viewer: Count the Rows"),
            (APPLY_FILTER, "Data Viewer: Apply the Filter"),
            (CLEAR_FILTER, "Data Viewer: Clear the Filter"),
            (ADD_ROW, "Data Viewer: Add a Row"),
            (DUPLICATE_ROW, "Data Viewer: Duplicate the Row"),
            (DELETE_ROW, "Data Viewer: Delete the Row"),
            (SET_NULL, "Data Viewer: Set the Cell to NULL"),
            (APPLY, "Data Viewer: Apply the Changes"),
            (REVERT, "Data Viewer: Revert the Changes"),
            (PREVIEW, "Data Viewer: Show the SQL of the Changes"),
            (COMMIT, "Data Viewer: Commit"),
            (ROLLBACK, "Data Viewer: Roll Back"),
            (MANUAL, "Data Viewer: Manual Commit"),
            (COLUMNS, "Data Viewer: Choose the Columns"),
            (RECORD, "Data Viewer: Record View"),
            (VALUE, "Data Viewer: Value Viewer"),
            (FOLLOW, "Data Viewer: Follow the Foreign Key"),
            (REFERENCING, "Data Viewer: Show Referencing Rows"),
            (DISTINCT, "Data Viewer: Distinct Values of the Column"),
            (COPY_AS, "Data Viewer: Copy As"),
            (COPY_HEADERS, "Data Viewer: Copy with Headers"),
            (PASTE_ROWS, "Data Viewer: Paste Rows"),
            (VIEW_EXPORT, "Data Viewer: Export"),
            (COLUMN_STATS, "Data Viewer: Column Statistics"),
            (FIND_IN_GRID, "Data Viewer: Find in the Grid"),
        ] {
            v.push(CommandSpec::new(id, caption));
        }
        for (k, f) in QuickFilter::ALL.iter().enumerate() {
            v.push(CommandSpec::new(
                QUICK[k],
                Box::leak(
                    format!("Data Viewer: Filter by This Value, {}", f.caption()).into_boxed_str(),
                ),
            ));
        }
        v
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            VIEW_DATA => self.cmd_view(ide, app),
            EXPORT_DATA | IMPORT_DATA | TRANSFER_DATA | COMPARE_DATA | MOCK_DATA | PROFILE_DATA => self.cmd_wizard(ide, app, id),
            _ => match self.active(ide, app) {
                Some(i) => self.viewer_command(ide, app, i, id),
                None => ide.set_status(app, "Open a table's data first: Database Explorer > right-click a table > View Data."),
            },
        }
    }

    fn close_page(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) -> bool {
        let Some(i) = self.viewers.iter().position(|v| v.page.id() == page) else {
            return false;
        };
        if !self.confirm_discard(app, i) {
            return true;
        }
        let v = self.viewers.remove(i);
        if v.manual {
            let mut db = v.db;
            let _ = db.exec("ROLLBACK");
        }
        app.destroy(v.page);
        if let Some(pc) = ide.editor_pages {
            let design = ide.design_page.map(|d| d.id());
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, design));
        }
        ide.editor_page_changed(app);
        true
    }

    /// A viewer with changes not applied asks before the project is left.
    fn project_closing(&mut self, _ide: &mut Ide, app: &mut App, _next: Option<&Path>) -> bool {
        (0..self.viewers.len()).all(|i| self.confirm_discard(app, i))
    }

    /// The viewers read the project's connections: their pages close (a manual transaction
    /// rolls back), and a viewer that still has changes (nobody asked) stays.
    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Reloaded {
            return;
        }
        let mut i = 0;
        while i < self.viewers.len() {
            if !self.viewers[i].changes.is_empty() {
                i += 1;
                continue;
            }
            let v = self.viewers.remove(i);
            if v.manual {
                let mut db = v.db;
                let _ = db.exec("ROLLBACK");
            }
            app.destroy(v.page);
        }
        ide.editor_page_changed(app);
    }

    fn on_event(&mut self, _ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        // The selection of the grid changed: its figures go to the status line.
        if let IdeEvent::ActiveFileChanged(_) = ev {
            let _ = app;
        }
    }

    fn idle(&mut self, _ide: &mut Ide, app: &mut App) {
        // The figures of the selected cells.
        for v in &self.viewers {
            if !app.exists(v.grid.id()) || !app[v.grid].ctl.visible() {
                continue;
            }
            let s = v.selection_stats(app);
            let note = if s.count > 1 { s.text() } else { String::new() };
            v.show_status(app, &note);
        }
    }
}

/// What a viewer shows now, for tests and for other features.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub table: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub offset: usize,
    pub more: bool,
    pub pending: usize,
    pub editable: bool,
    pub manual: bool,
    pub filter: String,
    pub status: String,
}

impl DataToolsFeature {
    /// How many viewer tabs are open.
    pub fn viewer_count(&self) -> usize {
        self.viewers.len()
    }

    /// What viewer `i` shows.
    pub fn snapshot(&self, app: &App, i: usize) -> Option<Snapshot> {
        let v = self.viewers.get(i)?;
        Some(Snapshot {
            table: v.view.table.clone(),
            columns: v.rs.columns.iter().map(|c| c.name.clone()).collect(),
            rows: v
                .rs
                .rows
                .iter()
                .map(|r| r.iter().map(|c| c.shown().to_string()).collect())
                .collect(),
            offset: v.view.offset,
            more: v.more,
            pending: v.pending_count(),
            editable: v.is_editable(),
            manual: v.manual,
            filter: v.view.filter.clone(),
            status: app[v.status].caption().to_string(),
        })
    }

    /// The grid of viewer `i`.
    pub fn grid(&self, i: usize) -> Option<Handle<ccl::grids::StringGrid>> {
        self.viewers.get(i).map(|v| v.grid)
    }

    /// The filter box of viewer `i`.
    pub fn filter_edit(&self, i: usize) -> Option<Handle<ccl::searchbox::SearchBox>> {
        self.viewers.get(i).map(|v| v.filter)
    }

    /// Types `value` into the cell (`col`, `row`) of viewer `i`'s grid (1-based past the fixed ones).
    pub fn edit_cell(&mut self, app: &mut App, i: usize, col: usize, row: usize, value: &str) {
        if let Some(v) = self.viewers.get_mut(i) {
            v.cell_edited(app, col, row, value.to_string());
        }
    }

    /// A click on the header of column `col` of viewer `i`.
    pub fn click_header(&mut self, ide: &mut Ide, app: &mut App, i: usize, col: usize) {
        if let Some(g) = self.viewers.get(i).map(|v| v.grid.id()) {
            self.header_clicked(ide, app, g, col);
        }
    }

    /// Moves viewer `i`'s grid to the cell (`col`, `row`).
    pub fn select_cell(&mut self, app: &mut App, i: usize, col: usize, row: usize) {
        if let Some(g) = self.viewers.get(i).map(|v| v.grid.id()) {
            app.with_taken_as::<ccl::grids::StringGrid, _>(g, |app, g| {
                g.select(app, col, row);
            });
        }
    }

    /// Pastes `text` (tab separated, a row a line) into viewer `i` as new rows; how many.
    pub fn paste_text(&mut self, app: &mut App, i: usize, text: &str) -> usize {
        self.viewers
            .get_mut(i)
            .map_or(0, |v| v.paste_rows(app, text))
    }

    /// The tables that refer to the table of viewer `i`: `(table, its columns, this table's columns)`.
    pub fn referencing_of(&self, i: usize) -> Vec<(String, Vec<String>, Vec<String>)> {
        self.viewers
            .get(i)
            .map(|v| v.referencing())
            .unwrap_or_default()
    }

    /// The manual-commit box of viewer `i`.
    pub fn manual_box(&self, i: usize) -> Option<Handle<CheckBox>> {
        self.viewers.get(i).map(|v| v.manual_box)
    }

    /// Runs viewer command `id` on the viewer `i`.
    pub fn run_command(&mut self, ide: &mut Ide, app: &mut App, i: usize, id: &str) {
        if i < self.viewers.len() {
            self.viewer_command(ide, app, i, id);
        }
    }

    fn active(&self, ide: &Ide, app: &App) -> Option<usize> {
        let page = ide
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page())?;
        self.viewers.iter().position(|v| v.page.id() == page)
    }

    /// The connection, schema and table selected in the explorer.
    fn explorer_target(
        ide: &mut Ide,
        app: &mut App,
    ) -> Result<(Conn, Schema, Option<TableInfo>), String> {
        let item = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, app| f.selected_item(app))
            .flatten()
            .ok_or("Select a connection or a table in the Database Explorer first.")?;
        let name = item.connection().to_string();
        let def = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, _| f.definition(&name))
            .flatten()
            .ok_or_else(|| format!("{name} is not a connection of the Database Explorer."))?;
        let conn = Conn::of(def)?;
        let schema = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, ide, app| f.schema(ide, app, &name))
            .ok_or("The Database Explorer is busy.")??;
        let table = match &item {
            DbItem::Table(_, t) | DbItem::Column(_, t, _) | DbItem::ForeignKey(_, t, _) => {
                schema.table(t).cloned()
            }
            DbItem::Connection(_) => None,
        };
        Ok((conn, schema, table))
    }

    fn cmd_view(&mut self, ide: &mut Ide, app: &mut App) {
        match Self::explorer_target(ide, app) {
            Ok((conn, schema, Some(t))) => {
                if let Err(e) = self.open_table(ide, app, conn, schema, t, None) {
                    ide.set_status(app, e);
                }
            }
            Ok(_) => ide.set_status(app, "Select a table in the Database Explorer."),
            Err(e) => ide.set_status(app, e),
        }
    }

    fn cmd_wizard(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        let me = ide.component_id();
        let (conn, schema, table) = match Self::explorer_target(ide, app) {
            Ok(t) => t,
            Err(e) => return ide.set_status(app, e),
        };
        let need_table = |ide: &mut Ide, app: &mut App, what: &str| -> Option<TableInfo> {
            match &table {
                Some(t) => Some(t.clone()),
                None => {
                    ide.set_status(app, format!("Select a table to {what}."));
                    None
                }
            }
        };
        match id {
            EXPORT_DATA => {
                let req = match &table {
                    Some(t) => {
                        let mut v = TableView::new(
                            conn.dialect,
                            &t.qualified_name(),
                            t.columns.iter().map(|c| c.name.clone()).collect(),
                            t.primary_key.clone(),
                        );
                        v.blob_columns = blob_columns_of(t);
                        wizards::export_req_for_view(
                            conn.clone(),
                            &v,
                            Some(crate::sqltools::ddl::TableDef::from_info(t)),
                        )
                    }
                    None => {
                        // A connection: its first table is the start; the SQL can be edited in the SQL editor for more.
                        let Some(t) = schema.tables.first() else {
                            return ide.set_status(app, "The connection holds no table.");
                        };
                        let mut v = TableView::new(
                            conn.dialect,
                            &t.qualified_name(),
                            t.columns.iter().map(|c| c.name.clone()).collect(),
                            t.primary_key.clone(),
                        );
                        v.blob_columns = blob_columns_of(t);
                        wizards::export_req_for_view(conn.clone(), &v, None)
                    }
                };
                app.defer_until_back(me, move |app| wizards::export_dialog(app, req));
            }
            IMPORT_DATA => {
                let into = table.as_ref().map(|t| t.qualified_name());
                app.defer_until_back(me, move |app| {
                    wizards::import_dialog(app, me, conn, schema, into)
                });
            }
            TRANSFER_DATA => {
                let pre = table.as_ref().map(|t| t.qualified_name());
                app.defer_until_back(me, move |app| {
                    wizards::transfer_dialog(app, me, conn, schema, pre)
                });
            }
            COMPARE_DATA => {
                let Some(t) = need_table(ide, app, "compare") else {
                    return;
                };
                app.defer_until_back(me, move |app| wizards::compare_dialog(app, me, conn, t));
            }
            MOCK_DATA => {
                let Some(t) = need_table(ide, app, "fill") else {
                    return;
                };
                app.defer_until_back(me, move |app| {
                    wizards::mock_dialog(app, me, conn, schema, t)
                });
            }
            _ => {
                let Some(t) = need_table(ide, app, "profile") else {
                    return;
                };
                app.defer_until_back(me, move |app| wizards::profile_dialog(app, conn, t, None));
            }
        }
    }

    /// Opens table `t` of `conn` in a viewer tab (the one that shows it already, with `filter`
    /// set when given).
    pub fn open_table(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: Conn,
        schema: Schema,
        t: TableInfo,
        filter: Option<String>,
    ) -> Result<(), String> {
        let pc = ide.editor_pages.ok_or("The editor is not ready.")?;
        if let Some(i) = self
            .viewers
            .iter()
            .position(|v| v.conn == conn.name && v.info.qualified_name() == t.qualified_name())
        {
            if let Some(f) = filter {
                if !self.confirm_discard(app, i) {
                    return Ok(());
                }
                self.viewers[i].view.filter = f.clone();
                self.viewers[i].view.offset = 0;
                self.viewers[i].total = None;
                app[self.viewers[i].filter].set_text(f);
                self.reload_unchecked(ide, app, i);
            }
            let page = self.viewers[i].page.id();
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page)));
            ide.editor_page_changed(app);
            return Ok(());
        }
        let mut db = runner_for(app, &conn.spec)?;
        let policy = conn.def.policy();
        // DB-20: a read-only connection's viewer session refuses writes in the database too.
        if policy.read_only
            && let Some(stmt) = super::dbexplorer::guard::read_only_statement(conn.spec.engine)
        {
            let _ = crate::dbdata::Db::exec(&mut db, stmt);
        }
        let me = ide.component_id();
        let filter_text = filter.clone().unwrap_or_default();
        let (page, grid, filter_edit, size, status, bar, label, manual_box, _popup) = view::build(
            app,
            me,
            pc,
            &format!("Data: {}", t.name),
            &filter_text,
            PAGE,
        );
        let columns: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
        let mut tv = TableView::new(
            conn.dialect,
            &t.qualified_name(),
            columns,
            t.primary_key.clone(),
        );
        tv.blob_columns = blob_columns_of(&t);
        tv.page_size = PAGE;
        tv.filter = filter_text;
        let mut v = Viewer {
            page,
            grid,
            filter: filter_edit,
            size,
            status,
            changes_bar: bar,
            changes_label: label,
            manual_box,
            conn: conn.name.clone(),
            def: conn.def.clone(),
            dialect: conn.dialect,
            db,
            view: tv,
            info: t,
            schema,
            rs: Default::default(),
            kinds: Vec::new(),
            more: false,
            total: None,
            changes: Vec::new(),
            added: Vec::new(),
            originals: Vec::new(),
            manual: false,
            read_only: policy.read_only,
            find: String::new(),
        };
        if policy.manual_commit
            && !policy.read_only
            && v.db
                .exec(if v.dialect == Dialect::MySql {
                    "START TRANSACTION"
                } else {
                    "BEGIN"
                })
                .is_ok()
        {
            v.manual = true;
            app[manual_box].set_checked(true);
        }
        // Edits of the grid come back as pending changes; a click on the header sorts.
        let gid = grid.id();
        app[grid].on_header_click.set(move |app, _, a| {
            if !a.is_column || a.index == 0 {
                return;
            }
            let col = a.index;
            app.defer_until_back(gid, move |app| {
                with_feature::<DataToolsFeature, _>(app, me, |f, ide, app| {
                    f.header_clicked(ide, app, gid, col)
                });
            });
        });
        app[grid].on_set_edit_text.set(move |app, _, a| {
            let (col, row, value) = (a.col, a.row, a.value.clone());
            app.defer_until_back(gid, move |app| {
                with_feature::<DataToolsFeature, _>(app, me, |f, _, app| {
                    if let Some(v) = f.viewers.iter_mut().find(|v| v.grid.id() == gid) {
                        v.cell_edited(app, col, row, value);
                    }
                });
            });
        });
        self.viewers.push(v);
        let i = self.viewers.len() - 1;
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page.id())));
        self.reload_unchecked(ide, app, i);
        ide.editor_page_changed(app);
        Ok(())
    }

    fn header_clicked(&mut self, ide: &mut Ide, app: &mut App, grid: ComponentId, col: usize) {
        let Some(i) = self.viewers.iter().position(|v| v.grid.id() == grid) else {
            return;
        };
        if !self.confirm_discard(app, i) {
            return;
        }
        let Some(name) = self.viewers[i]
            .rs
            .columns
            .get(col - 1)
            .map(|c| c.name.clone())
        else {
            return;
        };
        self.viewers[i].view.toggle_sort(&name, false);
        self.reload_unchecked(ide, app, i);
    }

    /// Asks before pending changes are thrown away; whether to go on.
    fn confirm_discard(&self, app: &mut App, i: usize) -> bool {
        let v = &self.viewers[i];
        if v.changes.is_empty() {
            return true;
        }
        app.message_dlg(
            "Data",
            &format!(
                "{} has {} change{} that are not applied.\n\nDiscard them?",
                v.view.table,
                v.pending_count(),
                if v.pending_count() == 1 { "" } else { "s" }
            ),
            MsgDlgType::Warning,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) == ModalResult::Yes
    }

    /// Reads the page again (after the user agreed to drop pending changes).
    fn reload(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        if self.confirm_discard(app, i) {
            self.reload_unchecked(ide, app, i);
        }
    }

    fn reload_unchecked(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let v = &mut self.viewers[i];
        let size = text_of(app, v.size.id())
            .trim()
            .replace(',', "")
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .unwrap_or(v.view.page_size)
            .min(100_000);
        v.view.page_size = size;
        match v.fetch(app) {
            Ok(()) => {
                v.fill_grid(app);
                v.show_status(app, "");
                v.update_changes_bar(app);
            }
            Err(e) => {
                v.show_status(app, &format!("error: {}", e.lines().next().unwrap_or("")));
                ide.set_status(app, format!("{}: {e}", v.view.table));
            }
        }
    }

    fn count(&mut self, ide: &mut Ide, app: &mut App, i: usize) -> Option<u64> {
        let v = &mut self.viewers[i];
        let sql = v.view.count_sql();
        match v.db.query_pumped(&sql, &mut || {
            app.process_messages();
            true
        }) {
            Ok(r) => {
                let n = r
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .and_then(|c| c.text.trim().parse::<u64>().ok())?;
                v.total = Some(n);
                Some(n)
            }
            Err(e) => {
                ide.set_status(app, format!("Could not count: {e}"));
                None
            }
        }
    }

    /// The cell the grid is on: `(grid col, grid row)`, both past the fixed ones.
    fn current(&self, app: &App, i: usize) -> Option<(usize, usize)> {
        let g = &app[self.viewers[i].grid];
        let (c, r) = (g.col(), g.row());
        (c >= 1
            && r >= 1
            && r <= self.viewers[i].rs.rows.len()
            && c <= self.viewers[i].rs.columns.len())
        .then_some((c, r))
    }

    fn viewer_command(&mut self, ide: &mut Ide, app: &mut App, i: usize, id: &str) {
        match id {
            FIRST => {
                self.viewers[i].view.offset = 0;
                self.reload(ide, app, i);
            }
            PREV => {
                self.viewers[i].view.offset = self.viewers[i].view.previous_offset();
                self.reload(ide, app, i);
            }
            NEXT => {
                if self.viewers[i].more {
                    self.viewers[i].view.offset = self.viewers[i].view.next_offset();
                    self.reload(ide, app, i);
                } else {
                    ide.set_status(app, "This is the last page.");
                }
            }
            LAST => {
                if let Some(n) = self.count(ide, app, i) {
                    self.viewers[i].view.offset = self.viewers[i].view.last_offset(n);
                    self.reload(ide, app, i);
                }
            }
            REFRESH => {
                self.viewers[i].total = None;
                self.reload(ide, app, i);
            }
            COUNT => {
                if let Some(n) = self.count(ide, app, i) {
                    self.viewers[i].show_status(app, &format!("{} rows match", common::grouped(n)));
                }
            }
            APPLY_FILTER | CLEAR_FILTER => {
                if !self.confirm_discard(app, i) {
                    return;
                }
                if id == CLEAR_FILTER {
                    app[self.viewers[i].filter].set_text("");
                }
                let new = text_of(app, self.viewers[i].filter.id());
                let old = std::mem::replace(&mut self.viewers[i].view.filter, new);
                self.viewers[i].view.offset = 0;
                self.viewers[i].total = None;
                self.reload_unchecked(ide, app, i);
                // A condition the database refuses is not kept.
                if self.viewers[i].rs.sql.is_empty()
                    || self.viewers[i].rs.sql != self.viewers[i].view.select_sql()
                {
                    self.viewers[i].view.filter = old.clone();
                    app[self.viewers[i].filter].set_text(old);
                }
            }
            ADD_ROW => {
                if !self.viewers[i].add_row(app, None) {
                    ide.set_status(app, "This table cannot be edited (no primary key, a view, or the connection is read only).");
                } else {
                    ide.set_status(app, "Type the new row's values in the grid, then Apply.");
                }
            }
            DUPLICATE_ROW => {
                let n = self.viewers[i].duplicate_rows(app);
                ide.set_status(
                    app,
                    format!(
                        "{n} row{} duplicated: change them, then Apply.",
                        if n == 1 { "" } else { "s" }
                    ),
                );
            }
            DELETE_ROW => {
                let n = self.viewers[i].delete_rows(app);
                if n == 0 {
                    ide.set_status(app, "Select the rows to delete (rows that were just added are removed by Revert).");
                }
            }
            SET_NULL => {
                self.viewers[i].set_null(app);
            }
            APPLY => self.apply(ide, app, i),
            REVERT => {
                self.viewers[i].clear_changes();
                self.reload_unchecked(ide, app, i);
            }
            PREVIEW => match self.viewers[i].pending_sql() {
                Ok(s) if !s.is_empty() => common::show_text(
                    app,
                    "The changes as SQL",
                    &(s.join(";\n") + ";\n"),
                    720,
                    420,
                ),
                Ok(_) => ide.set_status(app, "There are no changes."),
                Err(e) => ide.set_status(app, e),
            },
            MANUAL => self.toggle_manual(ide, app, i),
            COMMIT | ROLLBACK => {
                if !self.viewers[i].manual {
                    return ide.set_status(
                        app,
                        "Commit is automatic: tick Manual commit to keep writes open until Commit.",
                    );
                }
                let v = &mut self.viewers[i];
                let begin = if v.dialect == Dialect::MySql {
                    "START TRANSACTION"
                } else {
                    "BEGIN"
                };
                let ended = if id == COMMIT {
                    match v.commit() {
                        Err(e) if e.open => return ide.set_status(app, e.text),
                        r => r.map_err(|e| e.text),
                    }
                } else {
                    v.db.exec("ROLLBACK").map(drop)
                };
                // Manual commit stays on, so the next transaction starts however this one ended.
                let begun = v.db.exec(begin).map(drop);
                let r = ended.and(begun);
                let undone = r.is_err() && self.viewers[i].pending_count() == 0;
                if id == ROLLBACK || undone {
                    self.viewers[i].clear_changes();
                    self.reload_unchecked(ide, app, i);
                }
                match r {
                    Ok(()) => ide.set_status(
                        app,
                        if id == COMMIT {
                            "Committed."
                        } else {
                            "Rolled back."
                        },
                    ),
                    Err(e) => ide.set_status(app, e),
                }
            }
            COLUMNS => {
                let (all, hidden, key) = (
                    self.viewers[i].view.columns.clone(),
                    self.viewers[i].view.hidden.clone(),
                    self.viewers[i].view.key.clone(),
                );
                if let Some(h) = dialogs::columns_dialog(app, &all, &hidden, &key) {
                    self.viewers[i].view.hidden = h;
                    self.reload(ide, app, i);
                }
            }
            RECORD => {
                if let Some((_, r)) = self.current(app, i) {
                    dialogs::record_dialog(
                        app,
                        &format!(
                            "{} \u{2014} row {}",
                            self.viewers[i].view.table,
                            self.viewers[i].view.offset + r
                        ),
                        &self.viewers[i].rs,
                        r - 1,
                    );
                }
            }
            VALUE => {
                let Some((c, r)) = self.current(app, i) else {
                    return;
                };
                let text = self.viewers[i].rs.rows[r - 1][c - 1].text.clone();
                let title = format!(
                    "{}.{}",
                    self.viewers[i].view.table,
                    self.viewers[i].rs.columns[c - 1].name
                );
                let editable = self.viewers[i].is_editable();
                if let Some(new) = dialogs::value_dialog(app, &title, &text, editable)
                    && new != text
                {
                    self.viewers[i].cell_edited(app, c, r, new);
                }
            }
            FOLLOW => self.follow(ide, app, i),
            REFERENCING => self.show_referencing(ide, app, i),
            DISTINCT => self.distinct(ide, app, i),
            COPY_AS => self.copy_as(ide, app, i, None),
            COPY_HEADERS => self.copy_as(ide, app, i, Some(Fmt::Tsv)),
            PASTE_ROWS => {
                let text = app.clipboard_text();
                let n = self.viewers[i].paste_rows(app, &text);
                ide.set_status(app, if n == 0 { "The clipboard holds no rows (tab separated, a row a line) or the table cannot be edited.".to_string() } else { format!("{n} row{} pasted: check them, then Apply.", if n == 1 { "" } else { "s" }) });
            }
            VIEW_EXPORT => {
                let v = &self.viewers[i];
                let conn = match Conn::of(v.def.clone()) {
                    Ok(c) => c,
                    Err(e) => return ide.set_status(app, e),
                };
                let def = Some(crate::sqltools::ddl::TableDef::from_info(&v.info));
                let req = wizards::export_req_for_view(conn, &v.view, def);
                let me = ide.component_id();
                app.defer_until_back(me, move |app| wizards::export_dialog(app, req));
            }
            COLUMN_STATS => {
                let (conn, info, col) = {
                    let v = &self.viewers[i];
                    let col = self
                        .current(app, i)
                        .map(|(c, _)| v.rs.columns[c - 1].name.clone());
                    (Conn::of(v.def.clone()), v.info.clone(), col)
                };
                match conn {
                    Ok(c) => {
                        let me = ide.component_id();
                        app.defer_until_back(me, move |app| {
                            wizards::profile_dialog(app, c, info, col)
                        });
                    }
                    Err(e) => ide.set_status(app, e),
                }
            }
            FIND_IN_GRID => {
                let mut text = self.viewers[i].find.clone();
                if !ccl::dialogs::input_query(app, "Find in the grid", "Find:", &mut text)
                    || text.is_empty()
                {
                    return;
                }
                self.viewers[i].find = text.clone();
                let from = self.current(app, i).unwrap_or((1, 1));
                match dialogs::find_next(&self.viewers[i].rs, &text, from) {
                    Some((c, r)) => {
                        let gid = self.viewers[i].grid.id();
                        app.with_taken_as::<ccl::grids::StringGrid, _>(gid, |app, g| {
                            g.select(app, c, r);
                        });
                    }
                    None => ide.set_status(app, format!("\"{text}\" is not on this page.")),
                }
            }
            other => {
                if let Some(k) = QUICK.iter().position(|q| *q == other) {
                    self.quick_filter(ide, app, i, QuickFilter::ALL[k]);
                }
            }
        }
    }

    fn quick_filter(&mut self, ide: &mut Ide, app: &mut App, i: usize, q: QuickFilter) {
        let Some((c, r)) = self.current(app, i) else {
            return;
        };
        if !self.confirm_discard(app, i) {
            return;
        }
        let v = &mut self.viewers[i];
        let col = v.rs.columns[c - 1].clone();
        let cond = q.condition(v.dialect, &col.name, &v.rs.rows[r - 1][c - 1], col.kind);
        v.view.add_condition(&cond);
        let f = v.view.filter.clone();
        app[v.filter].set_text(f);
        v.total = None;
        self.reload_unchecked(ide, app, i);
    }

    fn distinct(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let Some((c, _)) = self
            .current(app, i)
            .or_else(|| (!self.viewers[i].rs.columns.is_empty()).then_some((1, 1)))
        else {
            return;
        };
        let (col, sql) = {
            let v = &self.viewers[i];
            let name = v.rs.columns[c - 1].name.clone();
            (name.clone(), v.view.distinct_sql(&name, 500))
        };
        let rs = match self.viewers[i].db.query_pumped(&sql, &mut || {
            app.process_messages();
            true
        }) {
            Ok(r) => r,
            Err(e) => return ide.set_status(app, format!("Could not read the values: {e}")),
        };
        let items: Vec<String> = rs.rows.iter().map(|r| r[0].shown().to_string()).collect();
        if items.is_empty() {
            return ide.set_status(app, "The column holds no values.");
        }
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            &format!("Values of {col}"),
            "Pick a value to filter by (type to narrow the list)",
            items,
            false,
        ) else {
            return;
        };
        if !self.confirm_discard(app, i) {
            return;
        }
        let v = &mut self.viewers[i];
        let kind = v.rs.columns[c - 1].kind;
        let cond = format!(
            "{} = {}",
            v.dialect.quote_ident(&col, false),
            literal(v.dialect, &rs.rows[k][0], kind)
        );
        let cond = if rs.rows[k][0].null {
            format!("{} IS NULL", v.dialect.quote_ident(&col, false))
        } else {
            cond
        };
        v.view.add_condition(&cond);
        let f = v.view.filter.clone();
        app[v.filter].set_text(f);
        v.total = None;
        self.reload_unchecked(ide, app, i);
    }

    fn follow(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let Some((c, r)) = self.current(app, i) else {
            return;
        };
        let v = &self.viewers[i];
        let name = v.rs.columns[c - 1].name.clone();
        let Some(link) = v.fk_of_column(&name) else {
            return ide.set_status(app, format!("{name} is not a foreign key."));
        };
        let Some(cond) = v.jump(r - 1, &link) else {
            return ide.set_status(app, "The key is NULL: there is no row to go to.");
        };
        let Some(target) = v.schema.table(&link.ref_table).cloned() else {
            return ide.set_status(app, format!("{} is not in the schema.", link.ref_table));
        };
        let (def, schema) = (v.def.clone(), v.schema.clone());
        match Conn::of(def) {
            Ok(conn) => {
                if let Err(e) = self.open_table(ide, app, conn, schema, target, Some(cond)) {
                    ide.set_status(app, e);
                }
            }
            Err(e) => ide.set_status(app, e),
        }
    }

    fn show_referencing(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let Some((_, r)) = self.current(app, i) else {
            return;
        };
        let refs = self.viewers[i].referencing();
        if refs.is_empty() {
            return ide.set_status(app, "No table refers to this one.");
        }
        let items: Vec<String> = refs
            .iter()
            .map(|(t, cols, _)| format!("{t}  ({})", cols.join(", ")))
            .collect();
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Rows that refer to this row",
            "Choose a table",
            items,
            false,
        ) else {
            return;
        };
        let (table, child_cols, parent_cols) = refs[k].clone();
        let Some(cond) = self.viewers[i].referencing_condition(r - 1, &child_cols, &parent_cols)
        else {
            return ide.set_status(app, "The key of this row is NULL.");
        };
        let Some(target) = self.viewers[i].schema.table(&table).cloned() else {
            return;
        };
        let (def, schema) = (self.viewers[i].def.clone(), self.viewers[i].schema.clone());
        match Conn::of(def) {
            Ok(conn) => {
                if let Err(e) = self.open_table(ide, app, conn, schema, target, Some(cond)) {
                    ide.set_status(app, e);
                }
            }
            Err(e) => ide.set_status(app, e),
        }
    }

    fn copy_as(&mut self, ide: &mut Ide, app: &mut App, i: usize, fixed: Option<Fmt>) {
        let fmt = match fixed {
            Some(f) => f,
            None => {
                let formats: Vec<Fmt> = Fmt::ALL.into_iter().filter(|f| f.is_text()).collect();
                let items: Vec<String> = formats.iter().map(|f| f.caption().to_string()).collect();
                let Some(k) = crate::designer::ide::code::quick_pick_dialog(
                    app,
                    "Copy the selected rows as",
                    "Choose a format",
                    items,
                    false,
                ) else {
                    return;
                };
                formats[k]
            }
        };
        let (mut rows, _) = self.viewers[i].selection(app);
        if rows.is_empty() {
            rows = (0..self.viewers[i].rs.rows.len()).collect();
        }
        let mut o = ExportOptions::new(fmt, self.viewers[i].dialect);
        o.table = self.viewers[i].view.table.clone();
        o.header = true;
        // SQL-16: text pasted into another program is not an opened spreadsheet file.
        o.guard_formulas = false;
        match formats::to_text(&self.viewers[i].rs, Some(&rows), &o) {
            Ok(t) => {
                app.set_clipboard_text(&t);
                ide.set_status(
                    app,
                    format!(
                        "{} row{} copied as {}.",
                        rows.len(),
                        if rows.len() == 1 { "" } else { "s" },
                        fmt.caption()
                    ),
                );
            }
            Err(e) => ide.set_status(app, e),
        }
    }

    fn toggle_manual(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let on = app[self.viewers[i].manual_box].checked();
        let v = &mut self.viewers[i];
        if v.read_only {
            app[v.manual_box].set_checked(false);
            return;
        }
        let begin = if v.dialect == Dialect::MySql {
            "START TRANSACTION"
        } else {
            "BEGIN"
        };
        let r = if on {
            v.db.exec(begin).map(drop)
        } else {
            v.commit().map_err(|e| {
                // The box stays ticked: a transaction that ended starts again.
                if !e.open {
                    let _ = v.db.exec(begin);
                }
                e.text
            })
        };
        match r {
            Ok(_) => {
                v.manual = on;
                v.show_status(app, "");
                ide.set_status(
                    app,
                    if on {
                        "Manual commit: writes stay open until Commit."
                    } else {
                        "Auto-commit: what was open is committed."
                    },
                );
            }
            Err(e) => {
                app[v.manual_box].set_checked(!on);
                ide.set_status(app, e);
            }
        }
    }

    fn apply(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let (stmts, expect_one): (Vec<String>, Vec<bool>) =
            match self.viewers[i].pending_statements() {
                Ok(s) if !s.is_empty() => s.into_iter().unzip(),
                Ok(_) => return ide.set_status(app, "There are no changes to apply."),
                Err(e) => return ide.set_status(app, e),
            };
        let policy = self.viewers[i].def.policy();
        if policy.confirm {
            let ask = format!(
                "{} is marked {}.\n\nWrite {} change{} to {}?",
                self.viewers[i].conn,
                if self.viewers[i].def.is_production() {
                    "Production"
                } else {
                    "as asking first"
                },
                stmts.len(),
                if stmts.len() == 1 { "" } else { "s" },
                self.viewers[i].view.table
            );
            if app.message_dlg(
                "Apply the changes",
                &ask,
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
            {
                return;
            }
        }
        let v = &mut self.viewers[i];
        let r = if v.manual {
            // In the open transaction: one statement after the other; a failure stops, the user rolls back.
            let mut total = 0;
            let mut failed = None;
            for (k, s) in stmts.iter().enumerate() {
                match crate::dbdata::viewer::exec_checked(
                    &mut v.db,
                    s,
                    expect_one.get(k).copied().unwrap_or(false),
                ) {
                    Ok(n) => total += n,
                    Err(e) => {
                        failed = Some((k, e));
                        break;
                    }
                }
            }
            match failed {
                None => Ok(total),
                Some(f) => Err(f),
            }
        } else {
            crate::dbdata::viewer::apply_changes_checked(&mut v.db, &stmts, &expect_one)
        };
        match r {
            Ok(n) => {
                ide.set_status(
                    app,
                    format!(
                        "{n} row{} changed{}.",
                        if n == 1 { "" } else { "s" },
                        if v.manual { " (not committed yet)" } else { "" }
                    ),
                );
                v.clear_changes();
                self.reload_unchecked(ide, app, i);
            }
            Err((k, e)) => {
                let first = stmts.get(k).cloned().unwrap_or_default();
                let note = if v.manual {
                    "The earlier statements are still in the transaction: Roll back to undo them."
                } else {
                    "Nothing was written: the unit was undone."
                };
                app.show_message(&format!(
                    "Statement {} failed.\n\n{}\n\n{e}\n\n{note}",
                    k + 1,
                    first
                ));
                if e == CANCELLED {
                    ide.set_status(app, "Canceled.");
                }
            }
        }
    }
}

/// `ConnectionSpec` of a definition, for other features that want to open a table.
pub fn spec_for(def: &crate::designer::conndefs::ConnectionDef) -> Result<ConnectionSpec, String> {
    spec_of(def)
}

#[allow(dead_code)]
fn _types(_: &Edit, _: &CheckBox) {}

/// The columns of `t` whose declared type is binary (an export reads them as hex, SQL-01).
fn blob_columns_of(t: &ccl::db::schema::TableInfo) -> Vec<String> {
    t.columns
        .iter()
        .filter(|c| {
            crate::dbdata::kind_of_decl(&c.data_type) == crate::sqlrun::result::ColKind::Blob
        })
        .map(|c| c.name.clone())
        .collect()
}
