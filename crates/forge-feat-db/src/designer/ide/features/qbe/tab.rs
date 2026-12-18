//! What makes the visual query tab the one Query Editor: the view modes (Visual, SQL, and the two
//! split views), the connection chooser, the schema browser that tables and columns are dragged
//! from, the parameters panel, Explain, Run Selection, export, and Create Fields from the Query.

use super::*;
use crate::designer::ide::features::dbexplorer::DbItem as Item;
use crate::sqltools::qbe_cells as cells;
use ccl::comctrls::{NodeId, TabDragPhase, TreeItemDragArgs, TreeView};
use ccl::db::schema::Schema;
use ccl::extra::CodeLanguage;
use ccl::stdctrls::{ComboBox, ComboBoxStyle};

pub const RUN_SELECTION: &str = "Qbe.RunSelection";
pub const EXPLAIN: &str = "Qbe.Explain";
pub const EXPORT_CSV: &str = "Qbe.ExportCsv";
pub const EXPORT_JSON: &str = "Qbe.ExportJson";
pub const CREATE_FIELDS: &str = "Qbe.CreateFields";
pub const SCHEMA_BROWSER: &str = "Qbe.SchemaBrowser";
pub const VIEW_VISUAL: &str = "Qbe.ViewVisual";
pub const VIEW_SQL: &str = "Qbe.ViewSql";
pub const VIEW_BELOW: &str = "Qbe.ViewSplitBelow";
pub const VIEW_SIDE: &str = "Qbe.ViewSplitSide";

/// The settings key the view mode is remembered under.
pub const VIEW_KEY: &str = "qbe.view";

/// How the tab shows the query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// The canvas and the grid.
    Visual,
    /// The SQL alone.
    Sql,
    /// The canvas and the grid on top, the SQL below.
    #[default]
    Below,
    /// The canvas and the grid, the SQL beside the grid.
    Side,
}

impl ViewMode {
    pub const ALL: [ViewMode; 4] = [
        ViewMode::Visual,
        ViewMode::Sql,
        ViewMode::Below,
        ViewMode::Side,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Visual => "Visual",
            ViewMode::Sql => "SQL",
            ViewMode::Below => "Split: SQL below",
            ViewMode::Side => "Split: side by side",
        }
    }

    fn key(self) -> &'static str {
        match self {
            ViewMode::Visual => "visual",
            ViewMode::Sql => "sql",
            ViewMode::Below => "below",
            ViewMode::Side => "side",
        }
    }

    pub fn of_key(s: &str) -> Option<ViewMode> {
        ViewMode::ALL.into_iter().find(|m| m.key() == s)
    }
}

/// The controls and state the tab has beside the canvas, the grid and the SQL pane.
pub struct Extras {
    pub mode: ViewMode,
    pub conn_combo: Handle<ComboBox>,
    pub view_combo: Handle<ComboBox>,
    pub sql_panel: Handle<Panel>,
    pub split_sql: Handle<Splitter>,
    pub split_results: Handle<Splitter>,
    pub split_lower: Handle<Splitter>,
    pub split_side: Handle<Splitter>,
    pub lower: Handle<Panel>,
    pub side: Handle<Panel>,
    pub split_browser: Handle<Splitter>,
    pub tree: Handle<TreeView>,
    pub side_items: Vec<(NodeId, Item)>,
    pub dragging: Option<Item>,
    pub params_panel: Handle<Panel>,
    pub params_grid: Handle<StringGrid>,
    pub params: Vec<ParamDecl>,
    /// A Run that was started as Explain.
    pub explain: bool,
    /// The query was made by the Explain command with these values (the plan names them).
    pub run_started: Option<Instant>,
}

/// The kinds a parameter can be declared as.
pub const PARAM_KINDS: [&str; 6] = ["Auto", "Text", "Integer", "Decimal", "Date", "Boolean"];

/// The connection and view chooser of the bar's second row.
pub fn bar_row(
    app: &mut App,
    me: ComponentId,
    bar: ComponentId,
    x: i32,
    y: i32,
) -> (Handle<ComboBox>, Handle<ComboBox>) {
    let l1 = app.create_control::<Label>(Some(me), bar);
    app[l1].set_caption("Connection:");
    app[l1].ctl.set_bounds(x + 118, y + 4, 72, 20);
    let conn = app.create_control::<ComboBox>(Some(me), bar);
    {
        let c = &mut app[conn];
        c.set_style(ComboBoxStyle::DropDownList);
        c.ctl.set_bounds(x + 192, y, 170, 24);
        c.ctl
            .set_hint("The connection the query runs on (the Database Explorer's connections)");
        c.ctl.set_show_hint(true);
    }
    let l2 = app.create_control::<Label>(Some(me), bar);
    app[l2].set_caption("View:");
    app[l2].ctl.set_bounds(x + 372, y + 4, 40, 20);
    let view = app.create_control::<ComboBox>(Some(me), bar);
    {
        let c = &mut app[view];
        c.set_style(ComboBoxStyle::DropDownList);
        c.ctl.set_bounds(x + 414, y, 170, 24);
        c.items_mut().set_from_vec(
            ViewMode::ALL
                .iter()
                .map(|m| m.label().to_string())
                .collect(),
        );
        c.set_item_index(2);
        c.ctl
            .set_hint("Visual, SQL, or both: the SQL below the grid, or beside it (remembered)");
        c.ctl.set_show_hint(true);
    }
    (conn, view)
}

impl QbeFeature {
    // ---- the view modes ------------------------------------------------------------------

    /// Shows the tab as `mode` (the SQL pane moves between its places).
    pub fn apply_view_mode(&mut self, app: &mut App, i: usize, mode: ViewMode) {
        let b = &mut self.builders[i];
        b.x.mode = mode;
        let (view, lower, sql, sql_panel, split_sql, split_lower, split_side) = (
            b.view,
            b.x.lower,
            b.sql,
            b.x.sql_panel,
            b.x.split_sql,
            b.x.split_lower,
            b.x.split_side,
        );
        let show = |app: &mut App, id: ComponentId, on: bool| {
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_visible(on);
            }
        };
        match mode {
            ViewMode::Visual => {
                for (id, on) in [
                    (view.id(), true),
                    (lower.id(), true),
                    (split_lower.id(), true),
                    (sql_panel.id(), false),
                    (split_sql.id(), false),
                    (split_side.id(), false),
                ] {
                    show(app, id, on);
                }
                app.set_parent(sql.id(), Some(sql_panel.id()));
            }
            ViewMode::Sql => {
                for (id, on) in [
                    (view.id(), false),
                    (lower.id(), false),
                    (split_lower.id(), false),
                    (sql_panel.id(), true),
                    (split_sql.id(), false),
                    (split_side.id(), false),
                ] {
                    show(app, id, on);
                }
                app.set_parent(sql.id(), Some(sql_panel.id()));
                app[sql_panel].ctl.set_align(Align::Client);
            }
            ViewMode::Below => {
                for (id, on) in [
                    (view.id(), true),
                    (lower.id(), true),
                    (split_lower.id(), true),
                    (sql_panel.id(), true),
                    (split_sql.id(), true),
                    (split_side.id(), false),
                ] {
                    show(app, id, on);
                }
                app.set_parent(sql.id(), Some(sql_panel.id()));
                app[sql_panel].ctl.set_align(Align::Bottom);
                app[sql_panel].ctl.set_height(100);
            }
            ViewMode::Side => {
                for (id, on) in [
                    (view.id(), true),
                    (lower.id(), true),
                    (split_lower.id(), true),
                    (sql_panel.id(), false),
                    (split_sql.id(), false),
                    (split_side.id(), true),
                ] {
                    show(app, id, on);
                }
                app.set_parent(sql.id(), Some(lower.id()));
                app[sql].ctl_mut().set_align(Align::Right);
                app[sql].ctl_mut().set_width(320);
            }
        }
        if mode != ViewMode::Side {
            app[sql].ctl_mut().set_align(Align::Client);
        }
        let idx = ViewMode::ALL.iter().position(|m| *m == mode).unwrap_or(2) as i32;
        let combo = self.builders[i].x.view_combo;
        if app[combo].item_index() != idx {
            app[combo].set_item_index(idx);
        }
        let parent = app
            .control(self.builders[i].page.id())
            .map(|_| self.builders[i].page.id());
        if let Some(p) = parent {
            ccl::layout::align_controls(app, p);
        }
    }

    /// The user chose a view: it is kept for the next tabs and the next sessions.
    pub fn choose_view_mode(&mut self, ide: &mut Ide, app: &mut App, i: usize, mode: ViewMode) {
        self.apply_view_mode(app, i, mode);
        ide.set_feature_setting(app, VIEW_KEY, mode.key());
        for k in 0..self.builders.len() {
            if k != i && self.builders[k].x.mode != mode {
                self.apply_view_mode(app, k, mode);
            }
        }
    }

    pub fn view_mode(&self, i: usize) -> ViewMode {
        self.builders[i].x.mode
    }

    pub fn saved_view_mode(ide: &Ide) -> ViewMode {
        ide.feature_setting(VIEW_KEY)
            .and_then(ViewMode::of_key)
            .unwrap_or_default()
    }

    // ---- the join condition ------------------------------------------------------------------

    /// The completion for the ON condition of join `k` at byte `caret` of `text`: the foreign
    /// keys between its two tables first, then the columns of both.
    pub fn complete_join_condition(
        &self,
        app: &App,
        i: usize,
        k: usize,
        text: &str,
        caret: usize,
    ) -> (
        crate::sqltools::complete::Completion,
        Option<(String, String)>,
    ) {
        let _ = app;
        let b = &self.builders[i];
        let q = &b.query;
        let mut ctx = cells::CellCtx::new(&b.schema, q.dialect);
        for t in &q.tables {
            let table = match &t.source {
                Source::Table(name) => b.schema.table(name).map(|info| info.qualified_name()),
                Source::Query(_) => None,
            };
            ctx.boxes.push(cells::BoxInfo {
                alias: q.alias_of(t.id),
                table,
                columns: vec![],
            });
        }
        if let Some(j) = q.joins.get(k) {
            let pos = |id: u32| q.tables.iter().position(|t| t.id == id);
            ctx.join = pos(j.left).zip(pos(j.right));
        }
        (
            cells::complete_cell(cells::CellKind::Join, text, caret, &ctx),
            None,
        )
    }

    /// The condition of join `k` as text: `orders.customer_id = customers.id AND ...`.
    pub fn join_condition_text(&self, i: usize, k: usize) -> String {
        let q = &self.builders[i].query;
        let Some(j) = q.joins.get(k) else {
            return String::new();
        };
        let (l, r) = (q.alias_of(j.left), q.alias_of(j.right));
        j.pairs
            .iter()
            .map(|(a, b)| format!("{l}.{a} {} {r}.{b}", j.op))
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    /// Sets the condition of join `k` from `text` (one undo step); why not, when it does not fit.
    pub fn set_join_condition(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        k: usize,
        text: &str,
    ) -> Result<(), String> {
        let (l, r) = {
            let q = &self.builders[i].query;
            let j = q.joins.get(k).ok_or("there is no such join")?;
            (q.alias_of(j.left), q.alias_of(j.right))
        };
        let (pairs, op) = cells::parse_join_condition(text, &l, &r)?;
        self.push_undo(i);
        let j = &mut self.builders[i].query.joins[k];
        j.pairs = pairs;
        j.op = op;
        self.refresh(ide, app, i, true);
        Ok(())
    }

    /// The join condition editor: a one-line SQL editor with completion (the foreign key between
    /// the two tables first, then their columns), checked when OK is pressed.
    pub fn edit_join_condition(&mut self, ide: &mut Ide, app: &mut App, i: usize, k: usize) {
        let text = self.join_condition_text(i, k);
        let Some((names, owned)) = self.owned_join_context(i, k) else {
            return;
        };
        match join_condition_dialog(app, &names, &text, owned) {
            Some(new) if new.trim() != text.trim() => {
                if let Err(e) = self.set_join_condition(ide, app, i, k, &new) {
                    app.show_message(&format!(
                        "The join condition is not one the designer can draw: {e}"
                    ));
                    ide.set_status(app, format!("Join condition: {e}"));
                }
            }
            _ => {}
        }
    }

    fn owned_join_context(&self, i: usize, k: usize) -> Option<((String, String), JoinCtx)> {
        let b = &self.builders[i];
        let q = &b.query;
        let j = q.joins.get(k)?;
        let boxes: Vec<cells::BoxInfo> = q
            .tables
            .iter()
            .map(|t| cells::BoxInfo {
                alias: q.alias_of(t.id),
                table: match &t.source {
                    Source::Table(name) => b.schema.table(name).map(|info| info.qualified_name()),
                    Source::Query(_) => None,
                },
                columns: vec![],
            })
            .collect();
        let pos = |id: u32| q.tables.iter().position(|t| t.id == id);
        let join = pos(j.left).zip(pos(j.right));
        Some((
            (q.alias_of(j.left), q.alias_of(j.right)),
            JoinCtx {
                schema: b.schema.clone(),
                dialect: q.dialect,
                boxes,
                join,
            },
        ))
    }

    // ---- the connection chooser -------------------------------------------------------------

    /// Fills the chooser with the Database Explorer's connections.
    pub fn fill_connections(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let names = Self::definition_names(ide, app);
        let cur = self.builders[i].connection.clone();
        let combo = self.builders[i].x.conn_combo;
        let mut items = names.clone();
        if !items.contains(&cur) {
            items.insert(0, cur.clone());
        }
        let at = items.iter().position(|n| *n == cur).unwrap_or(0) as i32;
        app[combo].items_mut().set_from_vec(items);
        app[combo].set_item_index(at);
    }

    /// The query runs on connection definition `name` from now on.
    pub fn switch_connection(&mut self, ide: &mut Ide, app: &mut App, i: usize, name: &str) {
        if self.builders[i].connection == name {
            return;
        }
        let Some(def) = Self::definition(ide, app, name) else {
            ide.set_status(
                app,
                format!(
                    "{name} is not a connection definition (Database Explorer > New Connection)."
                ),
            );
            return;
        };
        let read = |ide: &mut Ide, app: &mut App, forget: bool| {
            ide.with_feature::<DbExplorerFeature, _>(app, |f, ide, app| {
                if forget {
                    f.forget_schema(&def.name);
                }
                f.schema(ide, app, &def.name)
            })
        };
        let schema = match read(ide, app, false) {
            Some(Ok(s)) => s,
            Some(Err(_)) => match read(ide, app, true) {
                Some(Ok(s)) => s,
                Some(Err(e)) => {
                    app.show_message(&format!(
                        "The database of {} could not be read: {e}",
                        def.name
                    ));
                    return;
                }
                None => return,
            },
            None => return,
        };
        // The old run connection goes; the next Run opens the new one.
        if self.is_running(i) {
            self.cancel_run(ide, app, i);
        }
        let b = &mut self.builders[i];
        let (session, conn) = (b.session.take(), b.session_conn.take());
        drop(session);
        b.vals = Default::default();
        if let Some(c) = conn.filter(|c| app.exists(*c)) {
            crate::sqlrun::run::disconnect(app, c);
        }
        let dialect = Dialect::from_engine(&def.engine);
        let b = &mut self.builders[i];
        b.connection = def.name.clone();
        b.schema = schema.clone();
        b.query.dialect = dialect;
        b.query.sql_server = is_sql_server(&def);
        {
            let mut a = b.assist.borrow_mut();
            a.schema = schema;
            a.dialect = dialect;
            a.label = format!("Connection - {}", def.name);
        }
        self.fill_side(app, i);
        self.refresh(ide, app, i, true);
        ide.set_status(app, format!("The query runs on {} now.", def.name));
    }

    // ---- the schema browser ----------------------------------------------------------------

    pub fn fill_side(&mut self, app: &mut App, i: usize) {
        let tree = self.builders[i].x.tree;
        let conn = self.builders[i].connection.clone();
        let tables: Vec<(String, TableKind, Vec<String>)> = self.builders[i]
            .schema
            .tables
            .iter()
            .map(|t| {
                (
                    t.qualified_name(),
                    t.kind,
                    t.columns.iter().map(|c| c.name.clone()).collect(),
                )
            })
            .collect();
        app[tree].items_mut().clear();
        let mut items: Vec<(NodeId, Item)> = Vec::new();
        for (name, kind, cols) in tables {
            let label = if kind == TableKind::View {
                format!("{name} (view)")
            } else {
                name.clone()
            };
            let n = app
                .with_taken_as::<TreeView, _>(tree.id(), |app, t| t.add_node(app, None, label))
                .unwrap_or_default();
            items.push((n, Item::Table(conn.clone(), name.clone())));
            for c in cols {
                let cn = app
                    .with_taken_as::<TreeView, _>(tree.id(), |app, t| {
                        t.add_node(app, Some(n), c.clone())
                    })
                    .unwrap_or_default();
                items.push((cn, Item::Column(conn.clone(), name.clone(), c)));
            }
        }
        self.builders[i].x.side_items = items;
    }

    pub fn toggle_schema_browser(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let side = self.builders[i].x.side;
        let open = !app[side].ctl.visible();
        for id in [side.id(), self.builders[i].x.split_browser.id()] {
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_visible(open);
            }
        }
        if open && self.builders[i].x.side_items.is_empty() {
            self.fill_side(app, i);
        }
        let page = self.builders[i].page.id();
        ccl::layout::align_controls(app, page);
        ide.set_status(
            app,
            if open {
                "Schema browser: double-click or drag a table or column into the query."
            } else {
                "Schema browser closed."
            },
        );
    }

    fn side_item(&self, i: usize, node: NodeId) -> Option<Item> {
        self.builders[i]
            .x
            .side_items
            .iter()
            .find(|(n, _)| *n == node)
            .map(|(_, it)| it.clone())
    }

    fn side_drag(&mut self, ide: &mut Ide, app: &mut App, i: usize, a: &TreeItemDragArgs) {
        match a.phase {
            TabDragPhase::Begin => self.builders[i].x.dragging = self.side_item(i, a.node),
            TabDragPhase::Move => {}
            TabDragPhase::Drop => {
                if let Some(item) = self.builders[i].x.dragging.take() {
                    self.drop_items(ide, app, &[item], a.pos);
                }
            }
            TabDragPhase::Cancel => self.builders[i].x.dragging = None,
        }
    }

    fn side_activate(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let tree = self.builders[i].x.tree;
        let Some(item) = app[tree].selected().and_then(|n| self.side_item(i, n)) else {
            return;
        };
        let n = self.builders[i].query.tables.len() as i32;
        let at = Point::new(20 + n * 230, 20);
        self.add_dropped(ide, app, i, &[item], at);
    }

    // ---- wiring ---------------------------------------------------------------------------------

    pub(super) fn wire_extras(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let me = ide.component_id();
        let (page, view_combo, conn_combo, tree, pgrid) = {
            let b = &self.builders[i];
            (
                b.page.id(),
                b.x.view_combo,
                b.x.conn_combo,
                b.x.tree,
                b.x.params_grid,
            )
        };
        app[view_combo].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                let idx = app.get::<ComboBox>(sid).map_or(-1, |c| c.item_index());
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let (Some(i), Some(m)) = (
                        f.index_of(page),
                        usize::try_from(idx)
                            .ok()
                            .and_then(|k| ViewMode::ALL.get(k).copied()),
                    ) && f.builders[i].x.mode != m
                    {
                        f.choose_view_mode(ide, app, i, m);
                    }
                });
            });
        });
        app[conn_combo].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                let name = app
                    .get::<ComboBox>(sid)
                    .map(|c| c.text().to_string())
                    .unwrap_or_default();
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let Some(i) = f.index_of(page) {
                        f.switch_connection(ide, app, i, &name);
                    }
                });
            });
        });
        app[tree]
            .on_item_drag
            .set(move |app, sender, a: &mut TreeItemDragArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.side_drag(ide, app, i, &a);
                        }
                    });
                });
            });
        app[tree].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let Some(i) = f.index_of(page) {
                        f.side_activate(ide, app, i);
                    }
                });
            });
        });
        app[pgrid]
            .on_set_edit_text
            .set(move |app, sender, a: &mut SetEditTextArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, _ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.param_edited(app, i, a.col, a.row, &a.value);
                        }
                    });
                });
            });
        self.fill_connections(ide, app, i);
        let mode = Self::saved_view_mode(ide);
        self.apply_view_mode(app, i, mode);
        self.sync_params(app, i);
    }

    // ---- the parameters ------------------------------------------------------------------------

    /// One row per `:name` of the SQL, keeping what was declared for the names that stay.
    pub fn sync_params(&mut self, app: &mut App, i: usize) {
        let sql = app[self.builders[i].sql].text();
        let names = parameters_in(&sql);
        let b = &mut self.builders[i];
        let old = std::mem::take(&mut b.x.params);
        b.x.params = names
            .iter()
            .map(|n| {
                old.iter()
                    .find(|p| p.name == *n)
                    .cloned()
                    .unwrap_or_else(|| ParamDecl {
                        name: n.clone(),
                        ..Default::default()
                    })
            })
            .collect();
        let (panel, grid) = (b.x.params_panel, b.x.params_grid);
        let params = b.x.params.clone();
        let g = &mut app[grid];
        g.set_row_count(params.len() + 1);
        for (r, p) in params.iter().enumerate() {
            g.set_cell(0, r + 1, p.name.clone());
            g.set_cell(
                1,
                r + 1,
                if p.kind.is_empty() {
                    "Auto".to_string()
                } else {
                    p.kind.clone()
                },
            );
            g.set_cell(2, r + 1, p.value.clone());
        }
        let show = !params.is_empty();
        if app[panel].ctl.visible() != show {
            app[panel].ctl.set_visible(show);
            let page = self.builders[i].page.id();
            ccl::layout::align_controls(app, page);
        }
    }

    pub fn param_edited(&mut self, app: &mut App, i: usize, col: usize, row: usize, value: &str) {
        let Some(p) = row
            .checked_sub(1)
            .and_then(|r| self.builders[i].x.params.get_mut(r))
        else {
            return;
        };
        match col {
            1 => {
                p.kind = if value == "Auto" {
                    String::new()
                } else {
                    value.to_string()
                }
            }
            2 => p.value = value.to_string(),
            _ => {}
        }
        let _ = app;
    }

    /// The values the query runs with: the declared ones; the ones with no value are asked for (and
    /// kept).  `None`: the user canceled.
    pub fn parameter_values(
        &mut self,
        app: &mut App,
        i: usize,
        sql: &str,
    ) -> Option<Vec<(String, String)>> {
        let names = parameters_in(sql);
        if names.is_empty() {
            return Some(Vec::new());
        }
        self.sync_params(app, i);
        let missing: Vec<usize> = (0..self.builders[i].x.params.len())
            .filter(|k| self.builders[i].x.params[*k].value.is_empty())
            .collect();
        if !missing.is_empty() {
            let prompts: Vec<String> = missing
                .iter()
                .map(|k| format!("{}:", self.builders[i].x.params[*k].name))
                .collect();
            let prompts: Vec<&str> = prompts.iter().map(String::as_str).collect();
            let mut values = vec![String::new(); missing.len()];
            if !ccl::dialogs::input_query_multi(app, "Query Parameters", &prompts, &mut values) {
                return None;
            }
            for (k, v) in missing.iter().zip(values) {
                self.builders[i].x.params[*k].value = v;
            }
            self.sync_params_cells(app, i);
        }
        Some(
            self.builders[i]
                .x
                .params
                .iter()
                .map(|p| (p.name.clone(), p.value.clone()))
                .collect(),
        )
    }

    fn sync_params_cells(&mut self, app: &mut App, i: usize) {
        let grid = self.builders[i].x.params_grid;
        let params = self.builders[i].x.params.clone();
        for (r, p) in params.iter().enumerate() {
            app[grid].set_cell(2, r + 1, p.value.clone());
        }
    }

    pub fn param_kinds(&self, i: usize) -> Vec<(String, String)> {
        self.builders[i]
            .x
            .params
            .iter()
            .map(|p| (p.name.clone(), p.kind.clone()))
            .collect()
    }

    // ---- running part of the SQL, explaining, exporting ------------------------------------------

    pub fn run_selection(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let sel = app[self.builders[i].sql].selected_text();
        if sel.trim().is_empty() {
            ide.set_status(
                app,
                "Select some SQL in the SQL pane first (Run runs all of it).",
            );
            return;
        }
        self.run_text(ide, app, i, &sel, false);
    }

    /// Runs `sql` with its parameters; `explain`: shows the plan instead of the rows.
    pub(super) fn run_text(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        sql: &str,
        explain: bool,
    ) {
        if sql.trim().is_empty() {
            ide.set_status(app, "The query is empty: add a table first.");
            return;
        }
        let Some(bound) = self.parameter_values(app, i, sql) else {
            return;
        };
        if explain {
            let dialect = self.builders[i].query.dialect;
            let plain = if bound.is_empty() {
                sql.to_string()
            } else {
                bind_parameters(sql, &bound)
            };
            match crate::sqltools::plan::explain_sql(dialect, &plain, false) {
                Ok(e) => {
                    self.builders[i].x.explain = true;
                    let limit = usize::MAX / 4;
                    self.run_async(ide, app, i, &e, limit);
                    if !self.is_running(i) {
                        self.builders[i].x.explain = false;
                    }
                }
                Err(e) => {
                    self.say(app, i, &e);
                    ide.set_status(app, e);
                }
            }
            return;
        }
        self.run_sql(ide, app, i, sql, &bound);
    }

    pub fn explain(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let sql = if self.depth(i) == 0 {
            self.current_sql(app, i)
        } else {
            self.root_query(i).to_sql()
        };
        self.run_text(ide, app, i, &sql, true);
    }

    /// The rows of an Explain: the plan window (or its text).
    pub(super) fn show_plan(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        rs: crate::sqlrun::result::ResultSet,
    ) {
        let engine = self.builders[i].session.as_ref().map(SqlSession::engine);
        let Some(engine) = engine else { return };
        let dialect = Dialect::from_engine(engine.engine());
        let sql = self.current_sql(app, i);
        match crate::sqltools::plan_parse::parse_result(dialect, &rs) {
            Ok(mut plan) => {
                plan.sql = sql;
                let text = plan.to_text();
                self.say(app, i, &format!("Plan: {}", plan.total_text()));
                let _ = text;
                let me = ide.component_id();
                let recent = ide.with_feature::<super::dbplan::DbPlanFeature, _>(app, |f, _, _| {
                    let before = f.recent.clone();
                    f.remember(plan.clone());
                    before
                });
                app.defer_until_back(me, move |app| {
                    super::dbplan::view::show(app, plan, recent.unwrap_or_default())
                });
            }
            Err(_) => {
                let text = crate::sqlrun::run::plan_text(engine, &rs);
                self.say(app, i, "Plan read as text.");
                self.show_rows(
                    ide,
                    app,
                    i,
                    crate::sqlrun::result::ResultSet {
                        columns: vec![crate::sqlrun::result::Column {
                            name: "Plan".into(),
                            kind: crate::sqlrun::result::ColKind::Text,
                        }],
                        rows: text
                            .lines()
                            .map(|l| vec![crate::sqlrun::result::Cell::text(l)])
                            .collect(),
                        ..Default::default()
                    },
                );
            }
        }
    }

    /// Writes the rows of the last run as `ext` (csv or json) to a file the user chooses.
    pub fn export_result(&mut self, ide: &mut Ide, app: &mut App, i: usize, ext: &str) {
        if self.builders[i].last.is_none() {
            ide.set_status(app, "Run the query first: there is no result to export.");
            return;
        }
        let me = ide.component_id();
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
        {
            let d = &mut app[dlg].dlg;
            d.title = "Export the Result".into();
            d.filter = if ext == "json" {
                "JSON (*.json)|*.json".into()
            } else {
                "CSV (*.csv)|*.csv".into()
            };
            d.default_ext = ext.into();
            d.file_name = format!("query{}.{ext}", self.builders[i].number);
            d.options = d.options.with(ccl::dialogs::OpenOption::OverwritePrompt);
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(file) = chosen.filter(|f| !f.is_empty()).map(PathBuf::from) else {
            return;
        };
        match self.export_result_to(i, &file) {
            Ok(n) => ide.set_status(app, format!("Exported {n} row(s) to {}.", file.display())),
            Err(e) => ide.set_status(app, format!("Could not export: {e}")),
        }
    }

    /// Writes the last run's rows to `file` (CSV or JSON by its extension); how many.
    pub fn export_result_to(&self, i: usize, file: &Path) -> Result<usize, String> {
        let rs = self.builders[i]
            .last
            .as_ref()
            .ok_or("there is no result to export")?;
        crate::sqlrun::export::to_file(rs, None, file, None, "", self.builders[i].query.dialect)?;
        Ok(rs.rows.len())
    }

    // ---- fields of the dataset from the query ------------------------------------------------------

    /// The dataset this tab is linked to: the design surface and the component.
    pub fn linked_dataset(&self, i: usize) -> Option<(ComponentId, ComponentId)> {
        self.builders[i].origin.as_ref().and_then(|o| o.dataset)
    }

    /// Makes the dataset's persistent Fields from the query's result columns (new ones get labels,
    /// the ones there are keep what was set, columns that are gone go).
    pub fn create_fields(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let Some((surface, target)) = self.linked_dataset(i) else {
            ide.set_status(app, "This query is not linked to a dataset: open it from a dataset's SQL (double-click the query in the data diagram) to make its fields.");
            return;
        };
        // The dataset has the SQL as of the last synchronization: make sure of it.
        let sql = self.current_sql(app, i);
        let lines: Vec<String> = sql.lines().map(String::from).collect();
        if !app.exists(target) {
            ide.set_status(app, "The dataset is gone.");
            return;
        }
        let r = app.with_taken_as::<crate::designer::DesignSurface, _>(surface, |app, s| {
            if crate::designer::data_editors::sql_text(app, target) != sql {
                crate::designer::data_editors::set_values(
                    app,
                    s,
                    target,
                    vec![("SQL".to_string(), Value::List(lines.clone()))],
                )?;
            }
            crate::designer::data_editors::fields_from_query(app, s, target)
        });
        match r {
            Some(Ok(n)) => ide.set_status(
                app,
                format!("The dataset has {n} persistent field(s) from the query's columns."),
            ),
            Some(Err(e)) => {
                self.say(app, i, &format!("Fields: {e}"));
                ide.set_status(app, format!("Create Fields from Query: {e}"));
            }
            None => ide.set_status(app, "The designer is busy."),
        }
        ide.refresh(app);
    }
}

/// What the join condition editor completes from (owned: it lives in a modal dialog).
#[derive(Clone)]
pub struct JoinCtx {
    schema: Schema,
    dialect: Dialect,
    boxes: Vec<cells::BoxInfo>,
    join: Option<(usize, usize)>,
}

impl JoinCtx {
    fn complete(&self, text: &str, caret: usize) -> crate::sqltools::complete::Completion {
        let mut ctx = cells::CellCtx::new(&self.schema, self.dialect);
        ctx.boxes = self.boxes.clone();
        ctx.join = self.join;
        cells::complete_cell(cells::CellKind::Join, text, caret, &ctx)
    }
}

/// The dialog of the join condition: the text typed (`None`: canceled).
fn join_condition_dialog(
    app: &mut App,
    sides: &(String, String),
    text: &str,
    ctx: JoinCtx,
) -> Option<String> {
    let f = app.create_form::<Form>();
    let fid = f.id();
    {
        let form = app.get_mut::<Form>(f)?;
        form.form
            .set_caption(format!("Join Condition: {} and {}", sides.0, sides.1));
        form.form.ctl.set_size(600, 330);
        form.form.set_position(Position::MainFormCenter);
    }
    let hint = app.create_control::<Label>(Some(fid), fid);
    app[hint].set_caption(format!("Compare columns of {} and {} (a.x = b.y AND ...); Ctrl+Space lists the choices, the foreign key first.", sides.0, sides.1));
    app[hint].ctl.set_bounds(12, 8, 576, 20);
    let code = app.create_control::<CodeEdit>(Some(fid), fid);
    {
        let c = &mut app[code];
        c.set_language(CodeLanguage::Sql);
        c.set_show_line_numbers(false);
        c.set_completion_triggers(vec!['.']);
        c.set_completion_keep_order(true);
        c.set_text(text);
        c.ctl_mut().set_bounds(12, 34, 576, 230);
        c.ctl_mut().set_hint(
            "The condition: Tab or Enter accepts the highlighted entry, Esc closes the list",
        );
        c.ctl_mut().set_show_hint(true);
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 600 - 12 - 184),
        ("Cancel", ModalResult::Cancel, 600 - 12 - 92),
    ] {
        let b = app.create_control::<Button>(Some(fid), fid);
        let btn = &mut app[b];
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, 276, 82, 26);
    }
    let ctx = std::rc::Rc::new(ctx);
    let id = code.id();
    let show = {
        let ctx = ctx.clone();
        move |app: &mut App| {
            let Some(c) = app.get::<CodeEdit>(id) else {
                return;
            };
            let text = c.text();
            let caret = c.caret();
            let line = text.lines().nth(caret.line).unwrap_or("");
            let off: usize = text
                .lines()
                .take(caret.line)
                .map(|l| l.len() + 1)
                .sum::<usize>()
                + line
                    .char_indices()
                    .nth(caret.col)
                    .map_or(line.len(), |(b, _)| b);
            let comp = ctx.complete(&text, off.min(text.len()));
            if comp.items.is_empty() {
                return;
            }
            let (l, col) = crate::sqlrun::split::pos_of(&text, comp.replace.start);
            let entries = super::cells::entries_of(&comp.items);
            if let Some(c) = app.get_mut::<CodeEdit>(id) {
                c.show_completions(TextPos::new(l, col), entries);
            }
        }
    };
    {
        let show = show.clone();
        app[code].on_completion_request.set(move |app, sender, _| {
            let show = show.clone();
            app.defer_until_back(sender.base().id(), move |app| show(app));
        });
    }
    {
        let show = show.clone();
        let accepted = std::rc::Rc::new(std::cell::Cell::new(false));
        let a2 = accepted.clone();
        app[code]
            .on_completion_accepted
            .set(move |_, _, _| a2.set(true));
        app[code].on_change.add(move |app, sender, _| {
            let (show, accepted) = (show.clone(), accepted.clone());
            app.defer_until_back(sender.base().id(), move |app| {
                if accepted.replace(false) {
                    return;
                }
                if app
                    .get::<CodeEdit>(id)
                    .is_some_and(|c| c.caret().col > 0 || c.caret().line > 0)
                {
                    show(app);
                }
            });
        });
    }
    app.sync();
    app.set_focus(id);
    let r = app.show_modal(fid);
    let new = app.get::<CodeEdit>(id).map(|c| c.text());
    app.destroy(f);
    if r == ModalResult::Ok { new } else { None }
}
