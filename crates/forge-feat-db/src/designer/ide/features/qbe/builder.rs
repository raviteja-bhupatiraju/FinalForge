//! The query builder tab: its state, and making one.

use super::*;

/// A query builder tab.
pub struct Builder {
    /// Names the tab ("Query1").
    pub number: u32,
    pub page: Handle<TabSheet>,
    pub view: Handle<DiagramView>,
    pub grid: Handle<StringGrid>,
    pub sql: Handle<CodeEdit>,
    pub status: Handle<Label>,
    pub rows_edit: Handle<Edit>,
    pub results: ComponentId,
    /// The connection definition it runs on.
    pub connection: String,
    pub query: Query,
    pub schema: Schema,
    pub(super) undo: Vec<Query>,
    pub(super) redo: Vec<Query>,
    pub file: Option<PathBuf>,
    /// The SQL pane was edited at this time and is not read back yet.
    pub(super) edited: Option<Instant>,
    /// The SQL pane holds SQL the designer cannot draw.
    pub beyond: Option<String>,
    /// What the SQL pane completes from (the schema and the dialect of the query's connection).
    pub assist: std::rc::Rc<std::cell::RefCell<crate::designer::sql_assist::SqlContext>>,
    /// The SQL script statement this query is linked to, when it was opened from the SQL editor.
    pub origin: Option<Origin>,
    /// The designer is being filled from the SQL editor (its changes are not written back).
    pub(super) syncing: bool,
    /// The pane is being filled by the designer (its change event is not the user's).
    pub(super) filling: bool,
    /// How many boxes the canvas was last fitted to (it fits again when boxes come or go).
    pub(super) fitted: usize,
    /// What the last run made (the result's connection, query and source), destroyed by the next.
    pub(super) run_made: Vec<ComponentId>,
    /// Where a mouse press on the canvas was (a click and not a drag toggles a check mark).
    pub(super) pressed: Option<Point>,
    pub(super) popup: Option<ComponentId>,
    /// The queries around the one on the canvas (empty: the canvas shows the whole query).
    pub(super) frames: Vec<Frame>,
    /// The boxes show only the columns that are joined or shown (the diagram of the relationships).
    pub(super) rels_only: bool,
    /// The connection the queries run on (a thread of its own, so that a run can be canceled), and
    /// the component it was made from.
    pub(super) session: Option<SqlSession>,
    pub(super) session_conn: Option<ComponentId>,
    /// The rows of the last run, and the grid that shows them.
    pub(super) last: Option<ResultSet>,
    pub(super) result_grid: Option<ComponentId>,
    /// The toolbar's buttons by command (their enabled states follow the query and the selection).
    pub(super) tools: Vec<(&'static str, ComponentId)>,
    /// The view modes, the connection and view choosers, the schema browser, the parameters.
    pub x: Extras,
    /// The cell editor over the grid (Field, Alias, Criteria, Or, Having) while one is being typed in.
    pub(super) cell: Option<CellEdit>,
    /// The values of columns read for the criteria cells.
    pub(super) vals: ValueFetch,
    /// Measured box sizes by what the box shows (the text is measured once, not at every redraw).
    pub(super) measured: std::cell::RefCell<std::collections::HashMap<u64, (Size, i32, i32)>>,
}

impl QbeFeature {
    // ---- making a builder --------------------------------------------------------------

    /// A new builder on connection `conn`, with `table` already on the canvas, or the saved `file`.
    pub fn open_builder(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        table: Option<&str>,
        file: Option<QueryFile>,
    ) -> Option<usize> {
        let def = Self::definition(ide, app, conn);
        let Some(def) = def else {
            ide.set_status(
                app,
                format!(
                    "{conn} is not a connection definition (Database Explorer > New Connection)."
                ),
            );
            return None;
        };
        // A read that failed earlier (the engine was not loaded yet) is tried again.
        let read = |ide: &mut Ide, app: &mut App, forget: bool| {
            ide.with_feature::<DbExplorerFeature, _>(app, |f, ide, app| {
                if forget {
                    f.forget_schema(&def.name);
                }
                f.schema(ide, app, &def.name)
            })
        };
        let first = read(ide, app, false);
        let schema = match if matches!(first, Some(Err(_))) {
            read(ide, app, true)
        } else {
            first
        } {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                app.show_message(&format!(
                    "The database of {} could not be read: {e}",
                    def.name
                ));
                return None;
            }
            None => return None,
        };
        let dialect = Dialect::from_engine(&def.engine);
        let (mut query, path, params) = match file {
            Some(mut f) => {
                f.set_dialect(dialect);
                (f.query, None::<PathBuf>, f.params)
            }
            None => (Query::new(dialect), None, Vec::new()),
        };
        query.sql_server = is_sql_server(&def);
        let pc = ide.editor_pages?;
        self.counter += 1;
        let number = self.counter;
        let me = ide.component_id();
        let b = Self::build(app, me, pc, number, &def.name, query, schema, path);
        self.builders.push(b);
        let i = self.builders.len() - 1;
        if let Some(t) = table {
            self.push_undo_silently(i);
            self.add_table_to(ide, app, i, t, Point::new(20, 20));
            // Every column shown to begin with: the common start (`SELECT *`).
        }
        self.wire(ide, app, i);
        let page = self.builders[i].page.id();
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page)));
        self.refresh(ide, app, i, true);
        // The parameters a saved query was declared with (kept by name, as the SQL has them).
        if !params.is_empty() {
            self.builders[i].x.params = params;
            self.sync_params(app, i);
        }
        ide.editor_page_changed(app);
        ide.set_status(app, "Visual query: drag tables from the Database Explorer, check the columns to show, drag a column onto another to join.");
        Some(i)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build(
        app: &mut App,
        me: ComponentId,
        pc: Handle<PageControl>,
        number: u32,
        conn: &str,
        query: Query,
        schema: Schema,
        file: Option<PathBuf>,
    ) -> Builder {
        let assist_ctx = std::rc::Rc::new(std::cell::RefCell::new(
            crate::designer::sql_assist::SqlContext {
                schema: schema.clone(),
                dialect: query.dialect,
                label: format!("Connection - {conn}"),
                ..Default::default()
            },
        ));
        let page = app.create_control::<TabSheet>(Some(me), pc.id());
        app[page].set_caption(format!("Query{number}"));
        // The toolbar.
        let bar = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(66);
            p.bevel_outer = BevelKind::None;
            p.ctl
                .set_color(ccl::styles::adapt(Color::Rgb(246, 247, 250)));
        }
        // Icon buttons of the IDE's tool bar, grouped; tooltips name the command and its key.
        ccl::icons::register_all();
        let tool_bar = app.create_control::<ToolBar>(Some(me), bar.id());
        {
            let tb = &mut app[tool_bar];
            tb.button_width = 28;
            tb.button_height = 26;
            tb.ctl.set_align(Align::Top);
            tb.ctl.set_height(30);
        }
        let buttons: &[(&str, &str, &'static str)] = &[
            (
                "table-2",
                "Add Table...: add a table or view to the query (or drag one from the Database Explorer)",
                ADD_TABLE,
            ),
            (
                "link",
                "Join the Two Selected Tables by their foreign key (or drag a column onto another column)",
                JOIN_SELECTED,
            ),
            ("", "", ""),
            ("play", "Run the Query and show its first rows below", RUN),
            (
                "step-forward",
                "Run Selection: run only the SQL selected in the SQL pane",
                tab::RUN_SELECTION,
            ),
            ("square", "Cancel the Running Query", CANCEL),
            (
                "git-compare-arrows",
                "Explain: show the plan the database makes for the query",
                tab::EXPLAIN,
            ),
            (
                "file-down",
                "Export the result as CSV (the command palette has JSON)",
                tab::EXPORT_CSV,
            ),
            (
                "list-plus",
                "Create Fields from Query: make the dataset's persistent fields from the query's columns (a query opened from a dataset)",
                tab::CREATE_FIELDS,
            ),
            (
                "panel-left",
                "Schema browser: tables and columns to drag into the query",
                tab::SCHEMA_BROWSER,
            ),
            ("", "", ""),
            ("undo-2", "Undo the last change to the query (Ctrl+Z)", UNDO),
            ("redo-2", "Redo (Ctrl+Y)", REDO),
            ("", "", ""),
            (
                "trash-2",
                "Delete the Selected Tables or Join (Delete, Backspace)",
                DELETE_SELECTION,
            ),
            (
                "list-x",
                "Remove the Selected Field of the grid (Ctrl+Delete in the grid)",
                REMOVE_FIELD,
            ),
            ("eraser", "Clear: start the query again", CLEAR),
            ("", "", ""),
            (
                "layout-grid",
                "Arrange the Tables Automatically by their joins",
                AUTO_LAYOUT,
            ),
            ("maximize", "Fit the Diagram to the Window (Home)", ZOOM_FIT),
            ("", "", ""),
            (
                "sigma",
                "DISTINCT: leave out repeated rows",
                TOGGLE_DISTINCT,
            ),
            (
                "align-left",
                "Format the SQL pane (keywords upper case, one clause per line)",
                FORMAT_SQL,
            ),
            ("file-code", "Open the SQL in the SQL Editor", OPEN_SQL),
            (
                "save",
                "Save the query as a file (the connection's name, never a path or a password)",
                SAVE,
            ),
            ("", "", ""),
            (
                "ellipsis",
                "More: set operations (UNION...), derived tables, WITH queries, subqueries, layout, zoom, image",
                MORE,
            ),
            (
                "corner-up-left",
                "Back to the enclosing query (while a part, a subquery or a WITH query is open)",
                UP,
            ),
        ];
        let mut tools: Vec<(&'static str, ComponentId)> = Vec::new();
        for &(icon, hint, cmd) in buttons {
            let btn = app.create_control::<ToolButton>(Some(me), tool_bar.id());
            if cmd.is_empty() {
                app[btn].style = ToolButtonStyle::Divider;
                continue;
            }
            app[btn].set_icon_name(icon);
            app[btn].ctl.set_hint(hint);
            app[btn].ctl.set_show_hint(true);
            if cmd == TOGGLE_DISTINCT {
                app[btn].style = ToolButtonStyle::Check;
            }
            app[btn].ctl.on_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
                    });
                });
            });
            tools.push((cmd, btn.id()));
        }
        let (x, y) = (8, 34);
        let rows_label = app.create_control::<Label>(Some(me), bar.id());
        app[rows_label].set_caption("Rows:");
        app[rows_label].ctl.set_bounds(x + 8, y + 4, 40, 20);
        let rows_edit = app.create_control::<Edit>(Some(me), bar.id());
        app[rows_edit].ctl.set_bounds(x + 52, y, 56, 24);
        app[rows_edit].set_text("200");
        app[rows_edit].ctl.set_hint("How many rows Run shows");
        app[rows_edit].ctl.set_show_hint(true);
        let status = app.create_control::<Label>(Some(me), bar.id());
        // As wide as what is left of the bar, following it when the page is resized (a label wider than
        // its bar paints over the panes beside it).
        let (conn_combo, view_combo) = tab::bar_row(app, me, bar.id(), x, y);
        app[rows_edit].ctl.set_accessible_name("Rows Run shows");
        app[status].ctl.set_bounds(x + 596, y + 4, 380, 20);
        app[status].ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
        // A long message is cut with "..." at the label's end, not painted over the panes beside the bar.
        app[status].ctl.set_auto_size(false);
        app[status].set_ellipsis_position(ccl::stdctrls::EllipsisPosition::EndEllipsis);
        app[status].ctl.font_mut().color = ccl::styles::adapt(Color::Rgb(110, 116, 128));
        // The schema browser (closed to begin with): a tree of tables and columns to drag into the query.
        let side = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[side];
            p.ctl.set_align(Align::Left);
            p.ctl.set_width(210);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_visible(false);
        }
        let split_browser = app.create_control::<Splitter>(Some(me), page.id());
        app[split_browser].ctl_mut().set_align(Align::Left);
        app[split_browser].ctl_mut().set_width(5);
        app[split_browser].ctl_mut().set_cursor(Cursor::HSplit);
        app[split_browser].ctl_mut().set_visible(false);
        let tree = app.create_control::<TreeView>(Some(me), side.id());
        {
            let t = &mut app[tree];
            t.set_align(Align::Client);
            t.set_read_only(true);
            t.set_allow_item_drag(true);
            t.set_border_style(BorderStyle::None);
            t.ctl.set_hint(
                "Tables and columns of the connection: double-click or drag one into the query",
            );
            t.ctl.set_show_hint(true);
        }
        // The bottom: results (and the parameters), the SQL, the grid, the canvas on top.
        let results_panel = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[results_panel];
            p.ctl.set_align(Align::Bottom);
            p.ctl.set_height(96);
            p.bevel_outer = BevelKind::None;
        }
        let hint = app.create_control::<Label>(Some(me), results_panel.id());
        {
            let l = &mut app[hint];
            l.set_caption("Run (the play button) shows the first rows of the query here.");
            l.ctl.set_bounds(12, 10, 520, 20);
            l.ctl.font_mut().color = ccl::styles::adapt(Color::Rgb(110, 116, 128));
        }
        let params_panel = app.create_control::<Panel>(Some(me), results_panel.id());
        {
            let p = &mut app[params_panel];
            p.ctl.set_align(Align::Right);
            p.ctl.set_width(250);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_visible(false);
        }
        let params_grid = app.create_control::<StringGrid>(Some(me), params_panel.id());
        {
            let g = &mut app[params_grid];
            g.ctl.set_align(Align::Client);
            g.set_fixed_cols(0);
            g.set_fixed_rows(1);
            let mut o = g.options();
            o.include(GridOption::Editing);
            o.include(GridOption::ColSizing);
            g.set_options(o);
            g.ctl.set_hint("The parameters (:name) of the query: their types and the values Run uses; they are saved with the query");
            g.ctl.set_show_hint(true);
            for (title, w, ro, pick) in [
                ("Parameter", 80, true, vec![]),
                (
                    "Type",
                    70,
                    false,
                    tab::PARAM_KINDS
                        .iter()
                        .map(|k| k.to_string())
                        .collect::<Vec<_>>(),
                ),
                ("Value", 90, false, vec![]),
            ] {
                let c = g.add_column(title, w);
                if let Some(col) = g.columns_mut().get_mut(c) {
                    col.read_only = ro;
                    col.pick_list = pick;
                }
            }
            g.update_columns();
            g.set_row_count(1);
            for (c, t) in ["Parameter", "Type", "Value"].iter().enumerate() {
                g.set_cell(c, 0, t.to_string());
            }
        }
        let split_r = app.create_control::<Splitter>(Some(me), page.id());
        app[split_r].ctl_mut().set_align(Align::Bottom);
        app[split_r].ctl_mut().set_height(5);
        app[split_r].ctl_mut().set_cursor(Cursor::VSplit);
        let sql_panel = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[sql_panel];
            p.ctl.set_align(Align::Bottom);
            p.ctl.set_height(120);
            p.bevel_outer = BevelKind::None;
        }
        let split_sql = app.create_control::<Splitter>(Some(me), page.id());
        app[split_sql].ctl_mut().set_align(Align::Bottom);
        app[split_sql].ctl_mut().set_height(5);
        app[split_sql].ctl_mut().set_cursor(Cursor::VSplit);
        let lower = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[lower];
            p.ctl.set_align(Align::Bottom);
            p.ctl.set_height(130);
            p.bevel_outer = BevelKind::None;
        }
        let split_l = app.create_control::<Splitter>(Some(me), page.id());
        app[split_l].ctl_mut().set_align(Align::Bottom);
        app[split_l].ctl_mut().set_height(5);
        app[split_l].ctl_mut().set_cursor(Cursor::VSplit);
        let sql = app.create_control::<CodeEdit>(Some(me), lower.id());
        {
            let c = &mut app[sql];
            c.set_language(CodeLanguage::Sql);
            c.ctl_mut().set_align(Align::Right);
            c.ctl_mut().set_width(320);
            c.ctl_mut()
                .set_hint("The query's SQL: edit it and the designer follows when it can draw it");
            c.ctl_mut().set_show_hint(true);
        }
        let split_s = app.create_control::<Splitter>(Some(me), lower.id());
        app[split_s].ctl_mut().set_align(Align::Right);
        app[split_s].ctl_mut().set_width(5);
        app[split_s].ctl_mut().set_cursor(Cursor::HSplit);
        let x = Extras {
            mode: tab::ViewMode::Side,
            conn_combo,
            view_combo,
            sql_panel,
            split_sql,
            split_results: split_r,
            split_lower: split_l,
            split_side: split_s,
            lower,
            side,
            split_browser,
            tree,
            side_items: Vec::new(),
            dragging: None,
            params_panel,
            params_grid,
            params: Vec::new(),
            explain: false,
            run_started: None,
        };
        let grid = app.create_control::<StringGrid>(Some(me), lower.id());
        {
            let g = &mut app[grid];
            g.ctl.set_align(Align::Client);
            g.set_fixed_cols(0);
            g.set_fixed_rows(1);
            let mut o = g.options();
            o.include(GridOption::Editing);
            o.include(GridOption::ColSizing);
            o.include(GridOption::RowSelect);
            g.set_options(o);
            g.ctl.set_hint("The fields of the query: type a column in the empty row; Sort, Totals and the criteria rows (Or) shape the SQL");
            g.ctl.set_show_hint(true);
        }
        let view = app.create_control::<DiagramView>(Some(me), page.id());
        {
            let v = &mut app[view];
            v.ctl.set_align(Align::Client);
            v.links = true;
            v.row_drag = true;
            v.backspace_deletes = true;
            v.row_gestures = true;
            v.message = "Drag tables here from the Database Explorer, or press Add Table.".into();
            v.ctl.set_hint("The tables of the query: a click on a check mark shows or hides a column; drag a column onto another to join (Alt+drag moves a join's end), onto another column of its own table to reorder; Delete removes the selected tables or join; double-click a line to change the join; right-click for more");
            v.ctl.set_show_hint(true);
        }
        app[sql].ctl_mut().set_accessible_name("SQL of the query");
        app[grid].ctl.set_accessible_name("Fields of the query");
        app[view].ctl.set_accessible_name("Tables of the query");
        app[params_grid]
            .ctl
            .set_accessible_name("Parameters of the query");
        app[tree].ctl.set_accessible_name("Schema browser");
        app[conn_combo].ctl.set_accessible_name("Connection");
        app[view_combo]
            .ctl
            .set_accessible_name("View: visual, SQL or split");
        Builder {
            number,
            page,
            view,
            grid,
            sql,
            status,
            rows_edit,
            results: results_panel.id(),
            connection: conn.to_string(),
            query,
            schema,
            undo: Vec::new(),
            redo: Vec::new(),
            file,
            edited: None,
            beyond: None,
            assist: assist_ctx,
            origin: None,
            syncing: false,
            filling: false,
            fitted: 0,
            run_made: Vec::new(),
            pressed: None,
            popup: None,
            frames: Vec::new(),
            rels_only: false,
            session: None,
            session_conn: None,
            last: None,
            result_grid: None,
            tools,
            x,
            cell: None,
            vals: Default::default(),
            measured: Default::default(),
        }
    }

    /// The events of builder `i`'s controls.
    pub(super) fn wire(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let me = ide.component_id();
        let (view, grid, sql, page) = {
            let b = &self.builders[i];
            (b.view, b.grid, b.sql, b.page.id())
        };
        // Handlers find their builder by its page (tabs close and move).
        let v = &mut app[view];
        v.on_link.set(move |app, sender, a: &mut DiagramLinkArgs| {
            let (sid, a) = (sender.base().id(), a.clone());
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let Some(i) = f.index_of(page) {
                        f.link(ide, app, i, &a);
                    }
                });
            });
        });
        v.on_edge.set(move |app, sender, a: &mut DiagramEdgeArgs| {
            let (sid, a) = (sender.base().id(), a.clone());
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let (Some(i), EdgeAction::Activate, Some(k)) =
                        (f.index_of(page), a.action, a.key.clone())
                    {
                        f.join_menu(ide, app, i, &k, None);
                    }
                });
            });
        });
        v.on_activate
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let (Some(i), Some(k), Some((_, r))) =
                            (f.index_of(page), a.key.clone(), a.row)
                        {
                            f.toggle_row(ide, app, i, &k, r);
                        }
                    });
                });
            });
        v.on_context
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.context_menu(ide, app, i, &a);
                        }
                    });
                });
            });
        v.on_command
            .set(move |app, sender, a: &mut DiagramCommandArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let (Some(i), "hide" | "delete" | "delete-edge") =
                            (f.index_of(page), a.command.as_str())
                        {
                            f.delete_keys(ide, app, i, &a.keys, a.edge.clone());
                        }
                    });
                });
            });
        v.on_reorder
            .set(move |app, sender, a: &mut DiagramLinkArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.reorder_column(ide, app, i, &a);
                        }
                    });
                });
            });
        v.on_reattach
            .set(move |app, sender, a: &mut DiagramLinkArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.reattach_join(ide, app, i, &a);
                        }
                    });
                });
            });
        v.on_changed.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, _ide, app| {
                    if let Some(i) = f.index_of(page) {
                        f.remember_positions(app, i);
                    }
                });
            });
        });
        // A click (not a drag) on a box's check mark shows or hides the column.
        v.ctl
            .on_mouse_down
            .set(move |app, sender, a: &mut MouseArgs| {
                let (sid, p) = (sender.base().id(), Point::new(a.x, a.y));
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, _ide, _app| {
                        if let Some(i) = f.index_of(page) {
                            f.builders[i].pressed = Some(p);
                        }
                    });
                });
            });
        v.ctl
            .on_mouse_up
            .set(move |app, sender, a: &mut MouseArgs| {
                if a.button != MouseButton::Left {
                    return;
                }
                let (sid, p) = (sender.base().id(), Point::new(a.x, a.y));
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.click(ide, app, i, p);
                        }
                    });
                });
            });
        // The grid.
        let g = &mut app[grid];
        // Ctrl+Delete removes the field of the current row (Delete alone clears the cell).
        g.ctl.on_key_down.set(move |app, sender, a: &mut KeyArgs| {
            if a.key == Some(VirtualKey::DELETE) && a.shift.contains(ShiftKey::Ctrl) {
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.remove_selected_field(ide, app, i);
                        }
                    });
                });
            }
        });
        // The completing cells: a letter, F2, Enter or Ctrl+Space starts the cell editor, a click on the
        // cell that is current too.
        g.ctl.on_key_down.add(move |app, sender, a: &mut KeyArgs| {
            let Some(key) = a.key else { return };
            let ctrl = a.shift.contains(ShiftKey::Ctrl);
            let (list, ok) = match key {
                VirtualKey::SPACE if ctrl => (true, true),
                VirtualKey::RETURN | VirtualKey(0x71) if !ctrl => (false, true),
                _ => (false, false),
            };
            if !ok {
                return;
            }
            let sid = sender.base().id();
            // (The grid is out of the registry while its own event runs: ask the sender.)
            let handled = sender
                .as_any()
                .downcast_ref::<StringGrid>()
                .is_some_and(|g| {
                    g.col_count() > 0
                        && g.row() >= 1
                        && g.options().contains(GridOption::Editing)
                        && cells::cell_kind(
                            g.col(),
                            g.col_count().saturating_sub(QbeFeature::COL_CRITERIA + 1),
                        )
                        .is_some()
                });
            if !handled {
                return;
            }
            a.key = None;
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let Some(i) = f.index_of(page) {
                        let (c, r) = (app[f.builders[i].grid].col(), app[f.builders[i].grid].row());
                        f.start_cell(ide, app, i, (c, r), None, list);
                    }
                });
            });
        });
        g.ctl
            .on_key_press
            .add(move |app, sender, a: &mut ccl::messages::KeyPressArgs| {
                let Some(ch) = a.ch.filter(|c| !c.is_control() && *c != ' ') else {
                    return;
                };
                let sid = sender.base().id();
                let on = sender
                    .as_any()
                    .downcast_ref::<StringGrid>()
                    .is_some_and(|g| {
                        g.col_count() > 0
                            && g.row() >= 1
                            && cells::cell_kind(
                                g.col(),
                                g.col_count().saturating_sub(QbeFeature::COL_CRITERIA + 1),
                            )
                            .is_some()
                    });
                if !on {
                    return;
                }
                a.ch = None;
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            let (c, r) =
                                (app[f.builders[i].grid].col(), app[f.builders[i].grid].row());
                            f.start_cell(ide, app, i, (c, r), Some(ch), false);
                        }
                    });
                });
            });
        g.ctl
            .on_mouse_up
            .add(move |app, sender, a: &mut MouseArgs| {
                if a.button != MouseButton::Left
                    || a.shift.contains(ShiftKey::Shift)
                    || a.shift.contains(ShiftKey::Ctrl)
                {
                    return;
                }
                let (sid, p) = (sender.base().id(), Point::new(a.x, a.y));
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        let Some(i) = f.index_of(page) else { return };
                        let g = &app[f.builders[i].grid];
                        if let Some((c, r)) = g
                            .mouse_to_cell(p)
                            .filter(|&(c, r)| r >= 1 && (c, r) == (g.col(), g.row()))
                        {
                            f.start_cell(ide, app, i, (c, r), None, true);
                        }
                    });
                });
            });
        g.on_set_edit_text
            .set(move |app, sender, a: &mut SetEditTextArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.grid_edited(ide, app, i, a.col, a.row, &a.value);
                        }
                    });
                });
            });
        g.on_checkbox_toggled.set(
            move |app, sender, a: &mut ccl::grids::CheckboxToggledArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.grid_edited(
                                ide,
                                app,
                                i,
                                a.col,
                                a.row,
                                if a.checked { "1" } else { "0" },
                            );
                        }
                    });
                });
            },
        );
        self.wire_extras(ide, app, i);
        // The SQL pane.
        crate::designer::sql_assist::attach(app, sql, self.builders[i].assist.clone());
        app[sql].on_change.add(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, _ide, _app| {
                    if let Some(i) = f.index_of(page)
                        && !f.builders[i].filling
                    {
                        f.builders[i].edited = Some(Instant::now());
                    }
                });
            });
        });
    }

    pub(super) fn index_of(&self, page: ComponentId) -> Option<usize> {
        self.builders.iter().position(|b| b.page.id() == page)
    }

    /// The builder whose tab is in front.
    pub(super) fn active(&self, ide: &Ide, app: &App) -> Option<usize> {
        let active = ide
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page())?;
        self.builders
            .iter()
            .position(|b| b.page.id() == active)
            .or(if self.builders.len() == 1 {
                Some(0)
            } else {
                None
            })
    }

    /// The builder `n` of the numbered tab (tests and commands).
    pub fn builder_numbered(&self, n: u32) -> Option<usize> {
        self.builders.iter().position(|b| b.number == n)
    }

    /// Adds table `name` (one undo step), as a drop or Add Table does.
    pub fn add_table_named(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        name: &str,
    ) -> Option<u32> {
        self.push_undo(i);
        let n = self.builders[i].query.tables.len() as i32;
        let id = self.add_table_to(ide, app, i, name, Point::new(20 + n * 230, 20));
        if id.is_none() {
            self.builders[i].undo.pop();
        }
        self.refresh(ide, app, i, true);
        id
    }

    /// Types `sql` in the SQL pane, as the user would, and reads it back at once.
    pub fn type_sql(&mut self, ide: &mut Ide, app: &mut App, i: usize, sql: &str) {
        app[self.builders[i].sql].set_text(sql);
        self.read_sql_pane(ide, app, i);
    }

    /// How many rows the last Run shows (`None`: nothing ran, or it failed).
    pub fn result_rows(&self, app: &App, i: usize) -> Option<usize> {
        if let Some(r) = &self.builders[i].last {
            return Some(r.rows.len());
        }
        let q = *self.builders[i].run_made.get(1)?;
        ccl::db::data_set(app, q).map(|d| d.record_count())
    }

    /// What the status line of builder `i` says.
    pub fn status_text(&self, app: &App, i: usize) -> String {
        app[self.builders[i].status].caption().to_string()
    }
}

impl Builder {
    /// The toolbar's buttons by command.
    pub fn tools(&self) -> &[(&'static str, ComponentId)] {
        &self.tools
    }

    /// The columns of the `WITH` query `name` (of this query or one around it), if there is one.
    pub(super) fn cte_columns(&self, name: &str) -> Option<Vec<String>> {
        let find = |q: &Query| {
            q.ctes
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))
                .map(|c| {
                    if c.columns.is_empty() {
                        output_names(&c.query)
                    } else {
                        c.columns.clone()
                    }
                })
        };
        find(&self.query).or_else(|| self.frames.iter().rev().find_map(|f| find(&f.parent)))
    }

    /// The diagram point under the view's client point `p`.
    pub(super) fn view_to_diagram(&self, app: &App, p: Point) -> Point {
        app[self.view].to_diagram(p)
    }
}
