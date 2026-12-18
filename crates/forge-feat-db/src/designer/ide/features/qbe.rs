//! The visual query builder (Access, Visual Studio's Query Designer, Navicat): a tab beside the
//! code with the tables of a query as boxes (a check shows a column), the joins between them as
//! lines (from the foreign keys, or dragged from column to column), a grid of fields (alias, sort,
//! totals, criteria, OR rows), the SQL the designer stands for, and the first rows of the result.
//!
//! The model and the SQL writing and reading are [`crate::sqltools::qbe_model`]; this is the
//! window around them.  The canvas is the Data Diagram's view; the schema is what the Database
//! Explorer reads; a query runs on a connection of its own made from the definition, so nothing
//! of the open project is touched.  Everything the user changes is one undo step.
//!
//! The SQL pane is editable: the text is read back into the canvas and the grid a moment after
//! typing stops, when it is SQL the designer can draw; otherwise the pane says so and keeps what
//! was typed (the designer never overwrites SQL it could not read without asking).

use std::path::PathBuf;
use std::time::{Duration, Instant};

pub mod cells;
pub mod tab;

use super::dbexplorer::{DbExplorerFeature, DbItem};
use super::*;
use crate::designer::conndefs::ConnectionDef;
use crate::designer::dbmodule as dm;
use crate::designer::uml::diagram::DiagramKind;
use crate::designer::uml::erd_paint;
use crate::designer::uml::scene::{ColumnMarks, Edge, EdgeKind, Node, NodeKind, Row, Scene};
use crate::designer::uml::view::DiagramCommandArgs;
use crate::designer::uml::view::{
    DiagramEdgeArgs, DiagramHitArgs, DiagramLinkArgs, DiagramView, EdgeAction,
};
use crate::sqlrun::result::ResultSet;
use crate::sqlrun::run::Outcome;
use crate::sqlrun::session::{SqlSession, cancelled_text};
use crate::sqltools::dialect::Dialect;
use crate::sqltools::qbe_model::*;
use ccl::comctrls::{ToolBar, ToolButton, ToolButtonStyle, TreeView};
use ccl::controls::ControlAccess;
use ccl::db::schema::{Schema, TableInfo, TableKind};
use ccl::extra::CodeLanguage;
use ccl::extra::{TextPos, TextRange};
use ccl::grids::{ColumnButtonStyle, GridOption, SetEditTextArgs, StringGrid};
use ccl::menus::PopupMenu;
use ccl::messages::{KeyArgs, MouseArgs};
use ccl::stdctrls::Label;
use ccl::types::MouseButton;
use ccl::types::{ShiftKey, VirtualKey};
use cells::{CellEdit, ValueFetch};
use tab::Extras;

pub const NEW: &str = "Qbe.New";
pub const FROM_TABLE: &str = "Qbe.QueryTable";
pub const ADD_TABLE: &str = "Qbe.AddTable";
pub const RUN: &str = "Qbe.Run";
pub const OPEN_SQL: &str = "Qbe.OpenInSqlEditor";
pub const SAVE: &str = "Qbe.Save";
pub const OPEN: &str = "Qbe.Open";
pub const UNDO: &str = "Qbe.Undo";
pub const REDO: &str = "Qbe.Redo";
pub const REMOVE_FIELD: &str = "Qbe.RemoveField";
pub const CLEAR: &str = "Qbe.Clear";
pub const UP: &str = "Qbe.Up";
pub const MORE: &str = "Qbe.More";
pub const CANCEL: &str = "Qbe.Cancel";
pub const ADD_SET_OP: &str = "Qbe.AddSetOperation";
pub const ADD_DERIVED: &str = "Qbe.AddDerivedTable";
pub const ADD_WITH: &str = "Qbe.AddWithQuery";
pub const SUBQUERY: &str = "Qbe.SubqueryCondition";
pub const EDIT_PART: &str = "Qbe.EditPart";
pub const AUTO_LAYOUT: &str = "Qbe.AutoLayout";
pub const RELATIONS_ONLY: &str = "Qbe.ShowRelationshipsOnly";
pub const ZOOM_IN: &str = "Qbe.ZoomIn";
pub const ZOOM_OUT: &str = "Qbe.ZoomOut";
pub const ZOOM_RESET: &str = "Qbe.ZoomReset";
pub const EXPORT_IMAGE: &str = "Qbe.ExportImage";
pub const COPY_TABLES: &str = "Qbe.CopyTables";
pub const PASTE_TABLES: &str = "Qbe.PasteTables";
pub const CRITERION_FROM_RESULT: &str = "Qbe.CriterionFromResult";
pub const DELETE_SELECTION: &str = "Qbe.DeleteSelection";
pub const RESET_ORDER: &str = "Qbe.ResetColumnOrder";
pub const COPY_SQL: &str = "Qbe.CopySql";
pub const FORMAT_SQL: &str = "Qbe.FormatSql";
pub const TOGGLE_DISTINCT: &str = "Qbe.ToggleDistinct";
pub const JOIN_SELECTED: &str = "Qbe.JoinSelected";
pub const ZOOM_FIT: &str = "Qbe.ZoomFit";

/// The file extension of a saved query.
pub const EXT: &str = "qbe";
/// How long after typing stops the SQL pane is read back.
const READ_AFTER: Duration = Duration::from_millis(700);
const CHECK: &str = "\u{2713} ";
const NO_CHECK: &str = "   ";
/// Width of the check mark's click zone, in diagram pixels from a box's left edge.
const CHECK_ZONE: i32 = 62;

const SORTS: [&str; 3] = ["", "Ascending", "Descending"];
const TOTALS: [&str; 10] = [
    "",
    "Group By",
    "Count",
    "Count distinct",
    "Sum",
    "Average",
    "Min",
    "Max",
    "Where",
    "Expression",
];

mod builder;
mod canvas;
mod export;
mod grid;
mod helpers;
mod menus;
mod model;
mod run;
mod sqlpane;
mod subqueries;
#[cfg(test)]
mod tests;
mod undo;

pub use builder::*;
pub use helpers::*;
pub use model::*;

#[derive(Default)]
pub struct QbeFeature {
    pub builders: Vec<Builder>,
    counter: u32,
    /// Boxes copied with Copy Tables.
    copied: Vec<CopiedBox>,
    /// When the linked SQL scripts were last compared with their queries.
    last_sync: Option<Instant>,
    /// SQL scripts opened from the Script property of an `SQLScript` component: their text is
    /// written back to the component as it changes.
    script_links: Vec<ScriptLink>,
    /// The tables added lately (the table picker lists them first).
    recent_tables: Vec<String>,
}

/// A script of the SQL editor that stands for the `Script` of a component.
struct ScriptLink {
    path: PathBuf,
    surface: ComponentId,
    target: ComponentId,
    /// The script's text as of the last write to the component.
    snapshot: String,
}

impl IdeFeature for QbeFeature {
    fn id(&self) -> &'static str {
        "qbe"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(NEW, "&Query Editor...")
                .menu("&Tools/&Database")
                .group(20),
            CommandSpec::new(FROM_TABLE, "Database: Query the Selected Table Visually"),
            CommandSpec::new(OPEN, "Database: Open a Saved Visual Query..."),
            CommandSpec::new(ADD_TABLE, "Query Builder: Add a Table..."),
            CommandSpec::new(RUN, "Query Builder: Run the Query"),
            CommandSpec::new(OPEN_SQL, "Query Builder: Open the SQL in the SQL Editor"),
            CommandSpec::new(SAVE, "Query Builder: Save the Query..."),
            CommandSpec::new(UNDO, "Query Builder: Undo"),
            CommandSpec::new(REDO, "Query Builder: Redo"),
            CommandSpec::new(REMOVE_FIELD, "Query Builder: Remove the Selected Field"),
            CommandSpec::new(CLEAR, "Query Builder: Clear the Query"),
            CommandSpec::new(CANCEL, "Query Builder: Cancel the Running Query"),
            CommandSpec::new(UP, "Query Builder: Back to the Enclosing Query"),
            CommandSpec::new(
                MORE,
                "Query Builder: More (Set Operations, Subqueries, Layout...)",
            ),
            CommandSpec::new(
                ADD_SET_OP,
                "Query Builder: Add a Set Operation (UNION, INTERSECT, EXCEPT)...",
            ),
            CommandSpec::new(
                ADD_DERIVED,
                "Query Builder: Add a Derived Table (a Query as a Table)...",
            ),
            CommandSpec::new(ADD_WITH, "Query Builder: Add a WITH Query..."),
            CommandSpec::new(
                SUBQUERY,
                "Query Builder: Subquery Condition on the Selected Field (IN, EXISTS...)...",
            ),
            CommandSpec::new(
                EDIT_PART,
                "Query Builder: Edit or Remove a Part (UNION, WITH, Subquery...)...",
            ),
            CommandSpec::new(
                AUTO_LAYOUT,
                "Query Builder: Arrange the Tables Automatically",
            ),
            CommandSpec::new(
                RELATIONS_ONLY,
                "Query Builder: Show Only the Joined and Shown Columns",
            ),
            CommandSpec::new(ZOOM_IN, "Query Builder: Zoom In"),
            CommandSpec::new(ZOOM_OUT, "Query Builder: Zoom Out"),
            CommandSpec::new(ZOOM_RESET, "Query Builder: Zoom to 100%"),
            CommandSpec::new(
                EXPORT_IMAGE,
                "Query Builder: Save the Diagram as an Image...",
            ),
            CommandSpec::new(COPY_TABLES, "Query Builder: Copy the Selected Tables"),
            CommandSpec::new(PASTE_TABLES, "Query Builder: Paste Tables"),
            CommandSpec::new(
                CRITERION_FROM_RESULT,
                "Query Builder: Use the Selected Result Cell as a Criterion",
            ),
            CommandSpec::new(
                DELETE_SELECTION,
                "Query Builder: Delete the Selected Tables or Join",
            ),
            CommandSpec::new(
                RESET_ORDER,
                "Query Builder: Reset the Column Order of the Tables",
            ),
            CommandSpec::new(COPY_SQL, "Query Builder: Copy the SQL"),
            CommandSpec::new(FORMAT_SQL, "Query Builder: Format the SQL"),
            CommandSpec::new(TOGGLE_DISTINCT, "Query Builder: Toggle DISTINCT"),
            CommandSpec::new(JOIN_SELECTED, "Query Builder: Join the Two Selected Tables"),
            CommandSpec::new(ZOOM_FIT, "Query Builder: Fit the Diagram to the Window"),
            CommandSpec::new(tab::RUN_SELECTION, "Query Builder: Run the Selected SQL"),
            CommandSpec::new(
                tab::EXPLAIN,
                "Query Builder: Explain the Query (Show the Plan)",
            ),
            CommandSpec::new(
                tab::EXPORT_CSV,
                "Query Builder: Export the Result as CSV...",
            ),
            CommandSpec::new(
                tab::EXPORT_JSON,
                "Query Builder: Export the Result as JSON...",
            ),
            CommandSpec::new(
                tab::CREATE_FIELDS,
                "Query Builder: Create or Update the Dataset's Fields from the Query",
            ),
            CommandSpec::new(
                tab::SCHEMA_BROWSER,
                "Query Builder: Show or Hide the Schema Browser",
            ),
            CommandSpec::new(
                tab::VIEW_VISUAL,
                "Query Builder: View the Visual Query Only",
            ),
            CommandSpec::new(tab::VIEW_SQL, "Query Builder: View the SQL Only"),
            CommandSpec::new(
                tab::VIEW_BELOW,
                "Query Builder: Split View with the SQL Below",
            ),
            CommandSpec::new(
                tab::VIEW_SIDE,
                "Query Builder: Split View with the SQL Beside the Grid",
            ),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            NEW => {
                let conn = Self::explorer_selection(ide, app)
                    .map(|(c, _)| c)
                    .or_else(|| Self::definition_names(ide, app).into_iter().next());
                match conn {
                    Some(c) => {
                        let _ = self.open_builder(ide, app, &c, None, None);
                    }
                    None => ide.set_status(
                        app,
                        "Make a connection first: Database Explorer > New Connection.",
                    ),
                }
            }
            FROM_TABLE => match Self::explorer_selection(ide, app) {
                Some((c, Some(t))) => {
                    let _ = self.open_builder(ide, app, &c, Some(&t), None);
                }
                Some((c, None)) => {
                    let _ = self.open_builder(ide, app, &c, None, None);
                }
                None => ide.set_status(app, "Select a table in the Database Explorer first."),
            },
            OPEN => self.open_file(ide, app),
            _ => {
                let Some(i) = self.active(ide, app) else {
                    ide.set_status(
                        app,
                        "Open a visual query first (Tools > Database > Query Editor).",
                    );
                    return;
                };
                match id {
                    ADD_TABLE => self.add_table_dialog(ide, app, i),
                    RUN => self.run(ide, app, i),
                    OPEN_SQL => self.open_in_sql_editor(ide, app, i),
                    FORMAT_SQL => {
                        let text = app[self.builders[i].sql].text();
                        let new = crate::designer::sql_assist::formatted(
                            &text,
                            &self.builders[i].assist.borrow(),
                        );
                        if new != text {
                            app[self.builders[i].sql].set_text(&new);
                        }
                    }
                    SAVE => self.save(ide, app, i, false),
                    UNDO => self.undo(ide, app, i),
                    REDO => self.redo(ide, app, i),
                    REMOVE_FIELD => self.remove_selected_field(ide, app, i),
                    CLEAR => {
                        self.push_undo(i);
                        let d = self.builders[i].query.dialect;
                        self.builders[i].query = Query::new(d);
                        self.refresh(ide, app, i, true);
                    }
                    CANCEL => self.cancel_run(ide, app, i),
                    UP => self.up(ide, app, i),
                    MORE => self.more_menu(ide, app, i),
                    ADD_SET_OP => self.add_set_op(ide, app, i),
                    ADD_DERIVED => self.add_derived_table(ide, app, i),
                    ADD_WITH => self.add_with_query(ide, app, i),
                    SUBQUERY => self.subquery_condition(ide, app, i),
                    EDIT_PART => self.edit_part(ide, app, i),
                    AUTO_LAYOUT => self.auto_layout(ide, app, i),
                    RELATIONS_ONLY => self.toggle_relations_only(ide, app, i),
                    ZOOM_IN => self.zoom_by(app, i, 1.25),
                    ZOOM_OUT => self.zoom_by(app, i, 0.8),
                    ZOOM_RESET => app[self.builders[i].view].set_zoom(1.0, None),
                    EXPORT_IMAGE => self.export_image(ide, app, i),
                    COPY_TABLES => self.copy_tables(ide, app, i),
                    PASTE_TABLES => self.paste_tables(ide, app, i),
                    CRITERION_FROM_RESULT => self.criterion_from_result(ide, app, i),
                    DELETE_SELECTION => {
                        self.delete_selection(ide, app, i);
                    }
                    RESET_ORDER => {
                        self.reset_order(ide, app, i);
                    }
                    COPY_SQL => {
                        let sql = self.current_sql(app, i);
                        app.set_clipboard_text(&sql);
                        ide.set_status(app, "The SQL is on the clipboard.");
                    }
                    TOGGLE_DISTINCT => {
                        self.push_undo(i);
                        let q = &mut self.builders[i].query;
                        q.distinct = !q.distinct;
                        self.refresh(ide, app, i, true);
                    }
                    JOIN_SELECTED => self.join_selected(ide, app, i),
                    ZOOM_FIT => app[self.builders[i].view].fit_within(0.75),
                    tab::RUN_SELECTION => self.run_selection(ide, app, i),
                    tab::EXPLAIN => self.explain(ide, app, i),
                    tab::EXPORT_CSV => self.export_result(ide, app, i, "csv"),
                    tab::EXPORT_JSON => self.export_result(ide, app, i, "json"),
                    tab::CREATE_FIELDS => self.create_fields(ide, app, i),
                    tab::SCHEMA_BROWSER => self.toggle_schema_browser(ide, app, i),
                    tab::VIEW_VISUAL => self.choose_view_mode(ide, app, i, tab::ViewMode::Visual),
                    tab::VIEW_SQL => self.choose_view_mode(ide, app, i, tab::ViewMode::Sql),
                    tab::VIEW_BELOW => self.choose_view_mode(ide, app, i, tab::ViewMode::Below),
                    tab::VIEW_SIDE => self.choose_view_mode(ide, app, i, tab::ViewMode::Side),
                    _ => {}
                }
            }
        }
    }

    fn close_page(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) -> bool {
        let Some(i) = self.builders.iter().position(|b| b.page.id() == page) else {
            return false;
        };
        if !self.confirm_close(app, i) {
            return true;
        }
        self.drop_builder(app, i);
        if let Some(pc) = ide.editor_pages {
            let design = ide.design_page.map(|d| d.id());
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, design));
        }
        ide.editor_page_changed(app);
        true
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        self.sync_from_editors(ide, app);
        self.sync_script_links(ide, app);
        for i in 0..self.builders.len() {
            if self.builders[i]
                .edited
                .is_some_and(|t| t.elapsed() >= READ_AFTER)
            {
                self.read_sql_pane(ide, app, i);
            }
            if self.builders[i]
                .session
                .as_ref()
                .is_some_and(SqlSession::is_running)
            {
                self.poll_run(ide, app, i);
            }
            self.sync_tools(app, i);
            self.cell_tick(ide, app, i);
        }
    }

    /// A query not saved yet is asked about before the project is left.
    fn project_closing(&mut self, ide: &mut Ide, app: &mut App, _next: Option<&Path>) -> bool {
        for i in 0..self.builders.len() {
            if self.builders[i].file.is_some() || self.builders[i].query.tables.is_empty() {
                continue;
            }
            let text = format!(
                "Save the query {} before leaving the project?",
                self.builders[i].number
            );
            match app.message_dlg(
                "Final Forge",
                &text,
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            ) {
                ModalResult::Yes => {
                    self.save(ide, app, i, false);
                    if self.builders[i].file.is_none() {
                        return false;
                    }
                }
                ModalResult::No => {}
                _ => return false,
            }
        }
        true
    }

    /// The query tabs run on the project's connection definitions and save into its
    /// `.forge/queries`: they close with the project (the same folder again keeps them).
    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Reloaded || self.builders.is_empty() {
            return;
        }
        while !self.builders.is_empty() {
            self.drop_builder(app, 0);
        }
        ide.editor_page_changed(app);
    }
}

impl QbeFeature {
    /// How many query tabs are open.
    pub fn builder_count(&self) -> usize {
        self.builders.len()
    }

    /// Removes builder `i` and its page: what its last run made, then its connection.
    fn drop_builder(&mut self, app: &mut App, i: usize) {
        self.drop_cell(app, i);
        let b = self.builders.remove(i);
        Self::destroy_run(app, &b.run_made);
        // The session goes first (it cancels what runs), then its connection component.
        let Builder {
            session,
            session_conn,
            ..
        } = &b;
        let _ = session;
        if let Some(c) = *session_conn
            && app.exists(c)
        {
            crate::sqlrun::run::disconnect(app, c);
        }
        app.destroy(b.page);
    }
}

impl QbeFeature {
    // ---- the explorer ------------------------------------------------------------------

    /// The connection (and table) selected in the Database Explorer.
    fn explorer_selection(ide: &mut Ide, app: &mut App) -> Option<(String, Option<String>)> {
        ide.with_feature::<DbExplorerFeature, _>(app, |f, _, app| match f.selected_item(app)? {
            DbItem::Connection(c) => Some((c, None)),
            DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _) => {
                Some((c, Some(t)))
            }
        })
        .flatten()
    }

    fn definition_names(ide: &mut Ide, app: &mut App) -> Vec<String> {
        ide.with_feature::<DbExplorerFeature, _>(app, |f, _, _| {
            f.definitions().into_iter().map(|(d, _)| d.name).collect()
        })
        .unwrap_or_default()
    }

    fn definition(ide: &mut Ide, app: &mut App, name: &str) -> Option<ConnectionDef> {
        ide.with_feature::<DbExplorerFeature, _>(app, |f, _, _| f.definition(name))
            .flatten()
    }

    /// The builder whose canvas is under `pos` (the IDE's client coordinates).
    fn builder_at(&self, ide: &Ide, app: &App, pos: Point) -> Option<usize> {
        let active = ide
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        self.builders.iter().position(|b| {
            let v = b.view.id();
            if !app.exists(v) || active != Some(b.page.id()) {
                return false;
            }
            let origin = app.client_to_form(v, Point::new(0, 0));
            let c = &app[b.view].ctl;
            point_in(origin, c.width(), c.height(), pos)
        })
    }

    /// Tables dragged from the Database Explorer and dropped at `pos`: onto a canvas, they are
    /// added to its query.  `false`: the drop is not on a canvas (the designer's, then).
    pub fn drop_items(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        items: &[DbItem],
        pos: Point,
    ) -> bool {
        let Some(i) = self.builder_at(ide, app, pos) else {
            return false;
        };
        let origin = app.client_to_form(self.builders[i].view.id(), Point::new(0, 0));
        let at =
            self.builders[i].view_to_diagram(app, Point::new(pos.x - origin.x, pos.y - origin.y));
        self.add_dropped(ide, app, i, items, at);
        true
    }

    /// Adds the tables of `items` to builder `i` at the diagram point `at`, joined by their keys
    /// (one undo step); another connection's items are refused.
    pub fn add_dropped(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        items: &[DbItem],
        at: Point,
    ) {
        let conn = self.builders[i].connection.clone();
        let mut tables: Vec<String> = Vec::new();
        for it in items {
            match it {
                DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _)
                    if c.eq_ignore_ascii_case(&conn) =>
                {
                    if !tables.contains(t) {
                        tables.push(t.clone());
                    }
                }
                _ => {
                    ide.set_status(
                        app,
                        format!("The query runs on {conn}: drop its tables here."),
                    );
                    return;
                }
            }
        }
        self.push_undo(i);
        for (n, t) in tables.iter().enumerate() {
            self.add_table_to(ide, app, i, t, Point::new(at.x + n as i32 * 230, at.y));
        }
        self.refresh(ide, app, i, true);
    }
}
