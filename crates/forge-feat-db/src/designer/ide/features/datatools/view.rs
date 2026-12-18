//! The data viewer: a table in a tab, browsed page by page on the server (the filter and the
//! sort are `WHERE` and `ORDER BY`), edited in place with a bar of pending changes that
//! writes them as one unit, with foreign keys to follow, values to look at, and the selection's
//! figures in the status line.

use ccl::app::App;
use ccl::comctrls::{PageControl, TabSheet};
use ccl::component::{ComponentId, Handle};
use ccl::db::schema::{Schema, TableInfo};
use ccl::extctrls::Panel;
use ccl::grids::{GridOption, StringGrid};
use ccl::menus::PopupMenu;
use ccl::stdctrls::{CheckBox, Edit, Label};
use ccl::types::*;

use super::super::{ExtCommand, IdeCommand};
use super::common::grouped;
use crate::dbdata::viewer::{
    Link, QuickFilter, Stats, TableView, jump_condition, referencing_condition,
};
use crate::dbdata::{
    CANCELLED, CommitError, Db, RunnerDb, commit_by_user, kind_of_decl, quote_name,
};
use crate::designer::conndefs::ConnectionDef;
use crate::designer::ide::Ide;
use crate::sqlrun::edit::{self, Change};
use crate::sqlrun::result::{Cell, ColKind, Column, ResultSet, Source};
use crate::sqltools::dialect::Dialect;

pub const FIRST: &str = "DataTools.First";
pub const PREV: &str = "DataTools.Previous";
pub const NEXT: &str = "DataTools.Next";
pub const LAST: &str = "DataTools.Last";
pub const REFRESH: &str = "DataTools.Refresh";
pub const COUNT: &str = "DataTools.Count";
pub const APPLY_FILTER: &str = "DataTools.ApplyFilter";
pub const CLEAR_FILTER: &str = "DataTools.ClearFilter";
pub const ADD_ROW: &str = "DataTools.AddRow";
pub const DUPLICATE_ROW: &str = "DataTools.DuplicateRow";
pub const DELETE_ROW: &str = "DataTools.DeleteRow";
pub const SET_NULL: &str = "DataTools.SetNull";
pub const APPLY: &str = "DataTools.Apply";
pub const REVERT: &str = "DataTools.Revert";
pub const PREVIEW: &str = "DataTools.PreviewSql";
pub const COMMIT: &str = "DataTools.Commit";
pub const ROLLBACK: &str = "DataTools.Rollback";
pub const MANUAL: &str = "DataTools.ManualCommit";
pub const COLUMNS: &str = "DataTools.Columns";
pub const RECORD: &str = "DataTools.RecordView";
pub const VALUE: &str = "DataTools.ValueViewer";
pub const FOLLOW: &str = "DataTools.FollowKey";
pub const REFERENCING: &str = "DataTools.ShowReferencing";
pub const DISTINCT: &str = "DataTools.DistinctValues";
pub const COPY_AS: &str = "DataTools.CopyAs";
pub const COPY_HEADERS: &str = "DataTools.CopyWithHeaders";
pub const PASTE_ROWS: &str = "DataTools.PasteRows";
pub const VIEW_EXPORT: &str = "DataTools.ExportViewer";
pub const COLUMN_STATS: &str = "DataTools.ColumnStatistics";
pub const FIND_IN_GRID: &str = "DataTools.FindInGrid";
pub const QUICK: [&str; 8] = [
    "DataTools.Quick0",
    "DataTools.Quick1",
    "DataTools.Quick2",
    "DataTools.Quick3",
    "DataTools.Quick4",
    "DataTools.Quick5",
    "DataTools.Quick6",
    "DataTools.Quick7",
];

/// One open table.
pub struct Viewer {
    pub page: Handle<TabSheet>,
    pub grid: Handle<StringGrid>,
    pub filter: Handle<ccl::searchbox::SearchBox>,
    pub size: Handle<Edit>,
    pub status: Handle<Label>,
    pub changes_bar: Handle<Panel>,
    pub changes_label: Handle<Label>,
    pub manual_box: Handle<CheckBox>,
    pub conn: String,
    pub def: ConnectionDef,
    pub dialect: Dialect,
    pub db: RunnerDb,
    pub view: TableView,
    pub info: TableInfo,
    pub schema: Schema,
    pub rs: ResultSet,
    pub kinds: Vec<ColKind>,
    pub more: bool,
    pub total: Option<u64>,
    pub changes: Vec<Change>,
    pub added: Vec<usize>,
    pub originals: Vec<(usize, Vec<Cell>)>,
    pub manual: bool,
    pub read_only: bool,
    /// Find in grid: the last text looked for.
    pub find: String,
}

fn command(cmd: &'static str, me: ComponentId) -> impl Fn(&mut App) + 'static {
    move |app: &mut App| {
        app.with_taken_as::<Ide, _>(me, |app, ide| {
            ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
        });
    }
}

/// The tab, its bars and its grid.
#[allow(clippy::type_complexity)]
pub fn build(
    app: &mut App,
    me: ComponentId,
    pc: Handle<PageControl>,
    caption: &str,
    filter_text: &str,
    page_size: usize,
) -> (
    Handle<TabSheet>,
    Handle<StringGrid>,
    Handle<ccl::searchbox::SearchBox>,
    Handle<Edit>,
    Handle<Label>,
    Handle<Panel>,
    Handle<Label>,
    Handle<CheckBox>,
    ComponentId,
) {
    let page = app.create_control::<TabSheet>(Some(me), pc.id());
    app[page].set_caption(caption);
    let bar = app.create_control::<Panel>(Some(me), page.id());
    {
        let p = &mut app[bar];
        p.ctl.set_align(Align::Top);
        p.ctl.set_height(68);
        p.bevel_outer = BevelKind::None;
        p.ctl
            .set_color(ccl::styles::adapt(Color::Rgb(246, 247, 250)));
    }
    use crate::designer::ide::iconbar::{self, IconBar, SEP, tool};
    // A click runs the command after the click is over: a command may rebuild the grid.
    let wire = |app: &mut App, ib: &IconBar, names: &[(&'static str, &'static str)]| {
        for (name, cmd) in names.iter().copied() {
            let Some(id) = ib.button(app, name) else {
                continue;
            };
            ib.on(app, name, move |app| {
                let again = command(cmd, me);
                app.defer_until_back(id, move |app| again(app));
            });
        }
    };
    let nav = iconbar::icon_bar(
        app,
        me,
        bar.id(),
        "Data",
        vec![
            tool(
                "first",
                "chevrons-left",
                "First Page",
                "",
                "show the first page of rows",
            ),
            tool(
                "prev",
                "chevron-left",
                "Previous Page",
                "",
                "show the previous page of rows",
            ),
            tool(
                "next",
                "chevron-right",
                "Next Page",
                "",
                "show the next page of rows",
            ),
            tool(
                "last",
                "chevrons-right",
                "Last Page",
                "",
                "show the last page (counts the rows)",
            ),
            tool(
                "refresh",
                "refresh-cw",
                "Refresh",
                "",
                "read the page again from the database",
            ),
            SEP,
            tool(
                "add",
                "plus",
                "Add Row",
                "",
                "add a row (type its values in the grid, then Apply)",
            ),
            tool(
                "duplicate",
                "copy-plus",
                "Duplicate Row",
                "",
                "duplicate the selected row",
            ),
            tool(
                "delete",
                "trash-2",
                "Delete Rows",
                "",
                "delete the selected row(s)",
            ),
            SEP,
            tool(
                "columns",
                "columns-3",
                "Choose Columns",
                "",
                "choose the columns that are shown",
            ),
            tool(
                "record",
                "list",
                "Record View",
                "",
                "show the selected row as a list of its values",
            ),
            tool(
                "export",
                "download",
                "Export",
                "",
                "export this table, with the filter and the sort",
            ),
            tool(
                "count",
                "hash",
                "Count Rows",
                "",
                "count the rows the filter lets through",
            ),
            SEP,
            tool(
                "commit",
                "check",
                "Commit",
                "",
                "commit the open transaction (manual commit)",
            ),
            tool(
                "rollback",
                "undo-2",
                "Roll Back",
                "",
                "roll the open transaction back (manual commit)",
            ),
        ],
    );
    nav.place(app, Rect::bounds(4, 2, nav.width, 30));
    wire(
        app,
        &nav,
        &[
            ("first", FIRST),
            ("prev", PREV),
            ("next", NEXT),
            ("last", LAST),
            ("refresh", REFRESH),
            ("add", ADD_ROW),
            ("duplicate", DUPLICATE_ROW),
            ("delete", DELETE_ROW),
            ("columns", COLUMNS),
            ("record", RECORD),
            ("export", VIEW_EXPORT),
            ("count", COUNT),
            ("commit", COMMIT),
            ("rollback", ROLLBACK),
        ],
    );
    let x = 4 + nav.width;
    let manual = app.create_control::<CheckBox>(Some(me), bar.id());
    app[manual].set_caption("Manual commit");
    app[manual].ctl.set_bounds(x + 6, 7, 120, 20);
    app[manual].ctl.set_auto_size(false);
    app[manual]
        .ctl
        .set_hint("Writes stay in an open transaction until Commit; Rollback throws them away");
    app[manual].ctl.set_show_hint(true);
    app[manual].ctl.on_click.set(move |app, sender, _| {
        let sid = sender.base().id();
        let again = command(MANUAL, me);
        app.defer_until_back(sid, move |app| again(app));
    });
    let lf = app.create_control::<Label>(Some(me), bar.id());
    app[lf].set_caption("Filter (WHERE):");
    app[lf].ctl.set_bounds(8, 42, 96, 20);
    let filter = crate::designer::filterbox::filter_box(app, me, bar.id(), "");
    app[filter].ctl.set_bounds(108, 38, 520, 24);
    app[filter].set_text(filter_text);
    app[filter].ctl.set_hint(
        "A condition on the table's columns: status = 'open' AND total > 100. Enter applies it.",
    );
    app[filter].ctl.set_show_hint(true);
    app[filter].ctl.on_key_down.set(move |app, sender, a| {
        if a.key == Some(VirtualKey::RETURN) {
            a.key = None;
            let sid = sender.base().id();
            let again = command(APPLY_FILTER, me);
            app.defer_until_back(sid, move |app| again(app));
        }
    });
    let fbar = iconbar::icon_bar(
        app,
        me,
        bar.id(),
        "DataFilter",
        vec![
            tool(
                "apply",
                "funnel",
                "Apply Filter",
                "Enter",
                "read the rows that match the condition",
            ),
            tool(
                "clear",
                "funnel-x",
                "Clear Filter",
                "",
                "remove the condition and read all rows",
            ),
            tool(
                "distinct",
                "list-filter",
                "Distinct Values",
                "",
                "pick values of a column to filter by",
            ),
        ],
    );
    fbar.place(app, Rect::bounds(636, 35, fbar.width, 30));
    wire(
        app,
        &fbar,
        &[
            ("apply", APPLY_FILTER),
            ("clear", CLEAR_FILTER),
            ("distinct", DISTINCT),
        ],
    );
    let fx = 636 + fbar.width;
    let lr = app.create_control::<Label>(Some(me), bar.id());
    app[lr].set_caption("Rows a page:");
    app[lr].ctl.set_bounds(fx + 6, 42, 80, 20);
    let size = app.create_control::<Edit>(Some(me), bar.id());
    app[size].ctl.set_bounds(fx + 90, 38, 54, 24);
    app[size].set_text(page_size.to_string());
    // Status line and pending-changes bar at the bottom.
    let status = app.create_control::<Label>(Some(me), page.id());
    app[status].ctl.set_align(Align::Bottom);
    app[status].set_caption("");
    let changes_bar = app.create_control::<Panel>(Some(me), page.id());
    {
        let p = &mut app[changes_bar];
        p.ctl.set_align(Align::Bottom);
        p.ctl.set_height(30);
        p.bevel_outer = BevelKind::None;
        p.ctl
            .set_color(ccl::styles::adapt(Color::Rgb(255, 244, 214)));
        p.ctl.set_visible(false);
    }
    let changes_label = app.create_control::<Label>(Some(me), changes_bar.id());
    app[changes_label].ctl.set_position(8, 6);
    app[changes_label].set_caption("");
    let cbar = iconbar::icon_bar(
        app,
        me,
        changes_bar.id(),
        "DataChanges",
        vec![
            tool(
                "apply",
                "check",
                "Apply Changes",
                "",
                "write the pending changes to the database",
            ),
            tool(
                "revert",
                "undo-2",
                "Revert Changes",
                "",
                "discard the pending changes",
            ),
            tool(
                "sql",
                "file-code",
                "Show SQL",
                "",
                "preview the statements Apply would run",
            ),
        ],
    );
    cbar.place(app, Rect::bounds(470, 0, cbar.width, 30));
    wire(
        app,
        &cbar,
        &[("apply", APPLY), ("revert", REVERT), ("sql", PREVIEW)],
    );
    // The grid, with its context menu.
    let grid = app.create_control::<StringGrid>(Some(me), page.id());
    {
        let g = &mut app[grid];
        g.ctl.set_align(Align::Client);
        g.set_options(ccl::grids::GridOptions::of(&[
            GridOption::FixedVertLine,
            GridOption::FixedHorzLine,
            GridOption::VertLine,
            GridOption::HorzLine,
            GridOption::RangeSelect,
            GridOption::ColSizing,
            GridOption::ThumbTracking,
            GridOption::Editing,
        ]));
    }
    let popup = app.create::<PopupMenu>(Some(me)).id();
    type Entry = (&'static str, Option<&'static str>);
    let top: [Entry; 20] = [
        ("&Value Viewer...", Some(VALUE)),
        ("&Follow the Foreign Key", Some(FOLLOW)),
        ("Show Rows that &Reference This Row...", Some(REFERENCING)),
        ("-", None),
        ("&Copy with Headers", Some(COPY_HEADERS)),
        ("Copy &As...", Some(COPY_AS)),
        ("&Paste Rows from the Clipboard", Some(PASTE_ROWS)),
        ("Find in the &Grid...", Some(FIND_IN_GRID)),
        ("-", None),
        ("Distinct &Values of This Column...", Some(DISTINCT)),
        ("Column &Statistics...", Some(COLUMN_STATS)),
        ("-", None),
        ("Set to &NULL", Some(SET_NULL)),
        ("&Add a Row", Some(ADD_ROW)),
        ("D&uplicate the Row", Some(DUPLICATE_ROW)),
        ("&Delete the Row(s)", Some(DELETE_ROW)),
        ("-", None),
        ("&Apply the Changes", Some(APPLY)),
        ("&Revert the Changes", Some(REVERT)),
        ("&Record View...", Some(RECORD)),
    ];
    for (cap, cmd) in top {
        let item = app.create_menu_item(Some(me), popup, cap);
        if let Some(cmd) = cmd {
            app[item]
                .on_click
                .set(move |app, _, _| command(cmd, me)(app));
        }
    }
    let quick = app.create_menu_item(Some(me), popup, "Filter by This &Value");
    for (k, f) in QuickFilter::ALL.iter().enumerate() {
        let item = app.create_menu_item(Some(me), quick.id(), f.caption());
        let cmd = QUICK[k];
        app[item]
            .on_click
            .set(move |app, _, _| command(cmd, me)(app));
    }
    app[grid].ctl.popup_menu = Some(popup);
    (
        page,
        grid,
        filter,
        size,
        status,
        changes_bar,
        changes_label,
        manual,
        popup,
    )
}

impl Viewer {
    /// The key columns that are in the rows.
    pub fn source(&self) -> Option<Source> {
        if self.read_only
            || self.info.primary_key.is_empty()
            || self.info.kind != ccl::db::schema::TableKind::Table
        {
            return None;
        }
        if !self
            .info
            .primary_key
            .iter()
            .all(|k| self.rs.column_index(k).is_some())
        {
            return None;
        }
        Some(Source::new(
            quote_name(self.dialect, &self.view.table),
            &self.info,
        ))
    }

    pub fn is_editable(&self) -> bool {
        self.source().is_some()
    }

    /// Commits the transaction of manual commit.
    pub fn commit(&mut self) -> Result<(), CommitError> {
        commit_by_user(self.dialect, &mut |s| self.db.exec(s).map(drop))
    }

    pub fn pending_count(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| !matches!(c, Change::Insert { values } if values.is_empty()))
            .count()
    }

    pub fn links(&self) -> Vec<Link> {
        self.info
            .foreign_keys
            .iter()
            .map(|fk| Link {
                columns: fk.columns.clone(),
                ref_table: if fk.ref_schema.is_empty() {
                    fk.ref_table.clone()
                } else {
                    format!("{}.{}", fk.ref_schema, fk.ref_table)
                },
                ref_columns: fk.ref_columns.clone(),
            })
            .collect()
    }

    /// Columns of other tables that refer to this one: `(child table, child columns, parent columns)`.
    pub fn referencing(&self) -> Vec<(String, Vec<String>, Vec<String>)> {
        let mine = self.info.qualified_name();
        let mut out = Vec::new();
        for t in &self.schema.tables {
            for fk in &t.foreign_keys {
                let target = if fk.ref_schema.is_empty() {
                    fk.ref_table.clone()
                } else {
                    format!("{}.{}", fk.ref_schema, fk.ref_table)
                };
                if target.eq_ignore_ascii_case(&mine)
                    || fk.ref_table.eq_ignore_ascii_case(&self.info.name)
                        && fk.ref_schema.eq_ignore_ascii_case(&self.info.schema)
                {
                    out.push((
                        t.qualified_name(),
                        fk.columns.clone(),
                        fk.ref_columns.clone(),
                    ));
                }
            }
        }
        out
    }

    /// The kinds of the fetched columns, from the declared types (the engine's are a guess).
    pub fn kinds_of(&self, rs: &ResultSet) -> Vec<ColKind> {
        rs.columns
            .iter()
            .map(|c| {
                self.info
                    .column(&c.name)
                    .map_or(c.kind, |ci| match kind_of_decl(&ci.data_type) {
                        ColKind::Other if c.kind != ColKind::Other => c.kind,
                        k => k,
                    })
            })
            .collect()
    }

    /// Whether the text is a column of the table that is a foreign key's.
    pub fn fk_of_column(&self, name: &str) -> Option<Link> {
        self.links()
            .into_iter()
            .find(|l| l.columns.iter().any(|c| c.eq_ignore_ascii_case(name)))
    }

    /// Puts the page into the grid.
    pub fn fill_grid(&self, app: &mut App) {
        let g = self.grid;
        let cols = self.rs.columns.len();
        let rows = self.rs.rows.len();
        let titles: Vec<String> = self
            .rs
            .columns
            .iter()
            .map(|c| {
                let mut t = c.name.clone();
                if let Some((_, desc)) = self
                    .view
                    .order
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(&c.name))
                {
                    t.push_str(if *desc { " \u{25BC}" } else { " \u{25B2}" });
                }
                if self.fk_of_column(&c.name).is_some() {
                    t.push_str(" \u{2192}");
                }
                t
            })
            .collect();
        let numeric: Vec<bool> = self.kinds.iter().map(|k| k.is_numeric()).collect();
        let offset = self.view.offset;
        let cells: Vec<Vec<String>> = self
            .rs
            .rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| c.shown().replace(['\r', '\n'], " "))
                    .collect()
            })
            .collect();
        let grid = &mut app[g];
        grid.set_fixed_cols(1);
        grid.set_fixed_rows(1);
        grid.set_col_count(cols + 1);
        grid.set_row_count(rows + 1);
        grid.set_cell(0, 0, "");
        for (c, title) in titles.iter().enumerate() {
            grid.set_cell(c + 1, 0, title.clone());
            grid.set_col_alignment(
                c + 1,
                if numeric.get(c).copied().unwrap_or(false) {
                    Alignment::RightJustify
                } else {
                    Alignment::LeftJustify
                },
            );
        }
        for (r, row) in cells.iter().enumerate() {
            let added = self.added.contains(&r);
            grid.set_cell(
                0,
                r + 1,
                if added {
                    "+".to_string()
                } else {
                    (offset + r + 1).to_string()
                },
            );
            for (c, text) in row.iter().enumerate() {
                grid.set_cell(c + 1, r + 1, text.clone());
            }
        }
        let font = app[g].ctl.font().clone();
        let widths: Vec<i32> = (0..=cols)
            .map(|c| {
                (0..=rows.min(60))
                    .map(|r| app.metrics().text_width(app[g].cell(c, r), &font) + 14)
                    .max()
                    .unwrap_or(40)
                    .clamp(40, 360)
            })
            .collect();
        for (c, w) in widths.iter().enumerate() {
            app[g].set_col_width(c, *w);
        }
        let mut o = app[g].options();
        if self.is_editable() {
            o.include(GridOption::Editing);
        } else {
            o.exclude(GridOption::Editing);
        }
        app[g].set_options(o);
    }

    /// The status line.
    pub fn show_status(&self, app: &mut App, note: &str) {
        let from = if self.rs.rows.is_empty() {
            0
        } else {
            self.view.offset + 1
        };
        let to = self.view.offset + self.rs.rows.len();
        let total = match self.total {
            Some(t) => format!(" of {}", grouped(t)),
            None if self.more => " (more)".to_string(),
            None => String::new(),
        };
        let mut s = format!(
            "{} \u{2014} rows {}\u{2013}{}{total}",
            self.view.table,
            grouped(from as u64),
            grouped(to as u64)
        );
        if !self.view.filter.trim().is_empty() {
            s.push_str("  \u{2022} filtered");
        }
        if !self.view.order.is_empty() {
            s.push_str(&format!(
                "  \u{2022} sorted by {}",
                self.view
                    .order
                    .iter()
                    .map(|(c, d)| format!("{c}{}", if *d { " desc" } else { "" }))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if self.read_only {
            s.push_str("  \u{2022} read only (the connection is marked so)");
        } else if !self.is_editable() && self.info.primary_key.is_empty() {
            s.push_str("  \u{2022} no primary key: read only");
        }
        if self.manual {
            s.push_str("  \u{2022} manual commit");
        }
        if !note.is_empty() {
            s.push_str("  \u{2022} ");
            s.push_str(note);
        }
        app[self.status].set_caption(s);
    }

    pub fn update_changes_bar(&self, app: &mut App) {
        let n = self.pending_count();
        let any = !self.changes.is_empty();
        app[self.changes_bar].ctl.set_visible(any);
        app[self.changes_label].set_caption(format!(
            "{n} pending change{} (Apply writes them as one unit)",
            if n == 1 { "" } else { "s" }
        ));
    }

    /// The selected rows of the page (indices into `rs.rows`) and columns (into `rs.columns`).
    pub fn selection(&self, app: &App) -> (Vec<usize>, Vec<usize>) {
        let sel = app[self.grid].selection();
        let rows: Vec<usize> = (sel.top.max(1)..=sel.bottom)
            .filter(|r| *r >= 1 && r - 1 < self.rs.rows.len())
            .map(|r| r - 1)
            .collect();
        let cols: Vec<usize> = (sel.left.max(1)..=sel.right)
            .filter(|c| *c >= 1 && c - 1 < self.rs.columns.len())
            .map(|c| c - 1)
            .collect();
        (rows, cols)
    }

    /// The figures of the selected cells.
    pub fn selection_stats(&self, app: &App) -> Stats {
        let (rows, cols) = self.selection(app);
        Stats::of(
            rows.iter()
                .flat_map(|&r| cols.iter().map(move |&c| (r, c)))
                .filter_map(|(r, c)| self.rs.rows.get(r).and_then(|row| row.get(c))),
        )
    }

    // ---- editing ---------------------------------------------------------------------------

    /// A cell was edited in the grid: `col` and `row` are the grid's (1-based past the fixed ones).
    pub fn cell_edited(&mut self, app: &mut App, col: usize, row: usize, value: String) {
        if col == 0 || row == 0 || row > self.rs.rows.len() || col > self.rs.columns.len() {
            return;
        }
        let Some(source) = self.source() else { return };
        let (r, c) = (row - 1, col - 1);
        let old = self.rs.rows[r][c].clone();
        let new = if value == "NULL" || value == "[NULL]" {
            Cell::null()
        } else {
            Cell::text(value)
        };
        if old == new {
            return;
        }
        let name = self.rs.columns[c].name.clone();
        if self.added.contains(&r) {
            self.rs.rows[r][c] = new;
            self.rebuild_insert(r);
        } else {
            if !self.originals.iter().any(|(rr, _)| *rr == r) {
                self.originals.push((r, self.rs.rows[r].clone()));
            }
            let original = self
                .originals
                .iter()
                .find(|(rr, _)| *rr == r)
                .map(|(_, row)| row.clone())
                .unwrap_or_default();
            let key: Vec<(String, Cell)> = source
                .key
                .iter()
                .filter_map(|kc| {
                    self.rs
                        .column_index(kc)
                        .map(|ci| (self.rs.columns[ci].name.clone(), original[ci].clone()))
                })
                .collect();
            let was = (name.clone(), original[c].clone());
            self.rs.rows[r][c] = new.clone();
            match self
                .changes
                .iter_mut()
                .find(|ch| matches!(ch, Change::Update { key: kk, .. } if *kk == key))
            {
                Some(Change::Update { old, set, .. }) => {
                    match set.iter_mut().find(|(n, _)| *n == name) {
                        Some(s) => s.1 = new,
                        None => {
                            old.push(was);
                            set.push((name, new));
                        }
                    }
                }
                _ => self.changes.push(Change::Update {
                    key,
                    old: vec![was],
                    set: vec![(name, new)],
                }),
            }
        }
        self.fill_grid(app);
        self.update_changes_bar(app);
    }

    fn rebuild_insert(&mut self, r: usize) {
        let values: Vec<(String, Cell)> = self
            .rs
            .columns
            .iter()
            .zip(&self.rs.rows[r])
            .filter(|(_, c)| !(c.null && c.text.is_empty()))
            .map(|(col, c)| (col.name.clone(), c.clone()))
            .collect();
        let pos = self.added.iter().position(|a| *a == r).unwrap_or(0);
        let mut seen = 0;
        for ch in self.changes.iter_mut() {
            if let Change::Insert { values: v } = ch {
                if seen == pos {
                    *v = values;
                    return;
                }
                seen += 1;
            }
        }
        self.changes.push(Change::Insert { values });
    }

    /// A new row (`values` given, else empty) at the end of the page.
    pub fn add_row(&mut self, app: &mut App, values: Option<Vec<Cell>>) -> bool {
        if !self.is_editable() {
            return false;
        }
        let row = values.unwrap_or_else(|| self.rs.columns.iter().map(|_| Cell::null()).collect());
        self.rs.rows.push(row);
        self.added.push(self.rs.rows.len() - 1);
        self.changes.push(Change::Insert { values: Vec::new() });
        let r = self.rs.rows.len() - 1;
        self.rebuild_insert(r);
        self.fill_grid(app);
        let last = self.rs.rows.len();
        let g = self.grid.id();
        app.with_taken_as::<StringGrid, _>(g, |app, grid| {
            grid.select(app, 1, last);
        });
        // The command came from a menu or a button: typing goes to the new row (a grid edits what is typed).
        app.set_focus(g);
        self.update_changes_bar(app);
        true
    }

    /// The rows of the page copied as new rows (their auto-numbered keys left empty).
    pub fn duplicate_rows(&mut self, app: &mut App) -> usize {
        let (rows, _) = self.selection(app);
        let auto: Vec<usize> = self
            .rs
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                self.info
                    .column(&c.name)
                    .is_some_and(|ci| ci.auto_increment)
            })
            .map(|(i, _)| i)
            .collect();
        let mut n = 0;
        for r in rows {
            let mut copy = self.rs.rows[r].clone();
            for &a in &auto {
                copy[a] = Cell::null();
            }
            if self.add_row(app, Some(copy)) {
                n += 1;
            }
        }
        n
    }

    pub fn delete_rows(&mut self, app: &mut App) -> usize {
        let Some(source) = self.source() else {
            return 0;
        };
        let (mut rows, _) = self.selection(app);
        rows.sort_unstable();
        rows.dedup();
        let mut n = 0;
        for &r in rows.iter().rev() {
            if self.added.contains(&r) {
                continue;
            }
            let current = edit::key_of(&self.rs, &source, r);
            let key: Vec<(String, Cell)> = match self.originals.iter().find(|(rr, _)| *rr == r) {
                Some((_, original)) => source
                    .key
                    .iter()
                    .filter_map(|kc| {
                        self.rs
                            .column_index(kc)
                            .map(|ci| (self.rs.columns[ci].name.clone(), original[ci].clone()))
                    })
                    .collect(),
                None => current,
            };
            self.changes
                .retain(|ch| !matches!(ch, Change::Update { key: kk, .. } if *kk == key));
            self.changes.push(Change::Delete { key });
            self.originals.retain(|(rr, _)| *rr != r);
            self.originals.iter_mut().for_each(|(rr, _)| {
                if *rr > r {
                    *rr -= 1;
                }
            });
            self.rs.rows.remove(r);
            self.added.iter_mut().for_each(|a| {
                if *a > r {
                    *a -= 1;
                }
            });
            n += 1;
        }
        if n > 0 {
            self.fill_grid(app);
            self.update_changes_bar(app);
        }
        n
    }

    pub fn set_null(&mut self, app: &mut App) -> usize {
        let (rows, cols) = self.selection(app);
        let mut n = 0;
        for &r in &rows {
            for &c in &cols {
                let nullable = self
                    .info
                    .column(&self.rs.columns[c].name)
                    .is_none_or(|ci| ci.nullable);
                if nullable && !self.rs.rows[r][c].null {
                    self.cell_edited(app, c + 1, r + 1, "NULL".into());
                    n += 1;
                }
            }
        }
        n
    }

    /// The statements the pending changes come to.
    pub fn pending_sql(&self) -> Result<Vec<String>, String> {
        Ok(self
            .pending_statements()?
            .into_iter()
            .map(|(s, _)| s)
            .collect())
    }

    /// [`pending_sql`](Self::pending_sql) with, for each statement, whether it must change
    /// exactly one row.
    pub fn pending_statements(&self) -> Result<Vec<(String, bool)>, String> {
        let source = self.source().ok_or("this table cannot be edited")?;
        let live: Vec<Change> = self
            .changes
            .iter()
            .filter(|c| !matches!(c, Change::Insert { values } if values.is_empty()))
            .cloned()
            .collect();
        let d = self.dialect;
        edit::statements_with_kinds(&self.rs, &source, &live, &|n| d.quote_ident(n, false), d)
    }

    pub fn clear_changes(&mut self) {
        self.changes.clear();
        self.added.clear();
        self.originals.clear();
    }

    /// Pastes the clipboard's rows as new rows (cells in the order of the shown columns).
    pub fn paste_rows(&mut self, app: &mut App, text: &str) -> usize {
        let rows = crate::dbdata::viewer::rows_from_clipboard(text);
        let mut n = 0;
        for r in rows {
            let mut row: Vec<Cell> = self.rs.columns.iter().map(|_| Cell::null()).collect();
            for (i, c) in r.into_iter().enumerate().take(row.len()) {
                row[i] = c;
            }
            if self.add_row(app, Some(row)) {
                n += 1;
            }
        }
        n
    }

    /// Keeps the columns' names and kinds for an empty page.
    pub fn empty_result(&self) -> ResultSet {
        ResultSet {
            columns: self
                .view
                .columns
                .iter()
                .map(|c| Column {
                    name: c.clone(),
                    kind: self
                        .info
                        .column(c)
                        .map_or(ColKind::Text, |ci| kind_of_decl(&ci.data_type)),
                })
                .collect(),
            ..Default::default()
        }
    }

    /// Reads the page `self.view` names.  `pump` keeps the window alive and answers `false` to cancel.
    pub fn fetch(&mut self, app: &mut App) -> Result<(), String> {
        let sql = self.view.select_sql();
        let mut rs = self.db.query_pumped(&sql, &mut || {
            app.process_messages();
            true
        })?;
        self.more = rs.rows.len() > self.view.page_size;
        rs.rows.truncate(self.view.page_size);
        if rs.columns.is_empty() {
            rs = self.empty_result();
        }
        self.kinds = self.kinds_of(&rs);
        for (c, k) in rs.columns.iter_mut().zip(&self.kinds) {
            c.kind = *k;
        }
        rs.sql = sql;
        rs.offset = self.view.offset;
        rs.more = self.more;
        self.rs = rs;
        self.clear_changes();
        Ok(())
    }

    /// The condition that shows the row a foreign key of row `r` points to.
    pub fn jump(&self, r: usize, link: &Link) -> Option<String> {
        let row = self.rs.rows.get(r)?;
        jump_condition(
            self.dialect,
            link,
            row,
            &|c| self.rs.column_index(c),
            &|c| {
                self.info
                    .column(c)
                    .map_or(ColKind::Text, |ci| kind_of_decl(&ci.data_type))
            },
        )
    }

    pub fn referencing_condition(
        &self,
        r: usize,
        child_cols: &[String],
        parent_cols: &[String],
    ) -> Option<String> {
        let row = self.rs.rows.get(r)?;
        referencing_condition(
            self.dialect,
            child_cols,
            parent_cols,
            row,
            &|c| self.rs.column_index(c),
            &|c| {
                self.info
                    .column(c)
                    .map_or(ColKind::Text, |ci| kind_of_decl(&ci.data_type))
            },
        )
    }

    pub fn cancelled(e: &str) -> bool {
        e == CANCELLED
    }
}
