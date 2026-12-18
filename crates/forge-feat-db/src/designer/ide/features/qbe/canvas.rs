//! The canvas: zoom, layout, tables, links, joins, selection.

use super::*;

impl QbeFeature {
    // ---- the canvas ------------------------------------------------------------------------

    pub fn zoom_by(&mut self, app: &mut App, i: usize, factor: f64) {
        let v = self.builders[i].view;
        let z = (app[v].zoom() * factor).clamp(0.2, 4.0);
        app[v].set_zoom(z, None);
    }

    pub fn toggle_relations_only(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let b = &mut self.builders[i];
        b.rels_only = !b.rels_only;
        let on = b.rels_only;
        self.refresh(ide, app, i, false);
        ide.set_status(
            app,
            if on {
                "The boxes show only the joined and the shown columns."
            } else {
                "The boxes show every column."
            },
        );
    }

    /// Places the boxes in layers by their joins (the referenced table above the one that refers to it).
    pub fn auto_layout(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        use crate::designer::uml::layout::{LEdge, LNode, LayoutOptions, layout_with};
        let scene = app[self.builders[i].view].scene().clone();
        let q = &self.builders[i].query;
        if q.tables.is_empty() {
            return;
        }
        let nodes: Vec<LNode> = q
            .tables
            .iter()
            .enumerate()
            .map(|(k, t)| LNode {
                key: t.id.to_string(),
                size: scene.nodes.get(k).map_or(Size::new(240, 200), |n| n.size),
                group: String::new(),
            })
            .collect();
        let index = |id: u32| q.tables.iter().position(|t| t.id == id);
        let edges: Vec<LEdge> = q
            .joins
            .iter()
            .filter_map(|j| {
                Some(LEdge {
                    upper: index(j.right)?,
                    lower: index(j.left)?,
                })
            })
            .filter(|e| e.upper != e.lower)
            .collect();
        // Layers left to right on a canvas that is wider than tall (the usual one), else top to bottom.
        let (vw, vh) = {
            let c = &app[self.builders[i].view].ctl;
            (c.width(), c.height())
        };
        let placed = layout_with(
            &nodes,
            &edges,
            false,
            &LayoutOptions {
                horizontal: vw > vh * 3 / 2,
                ..LayoutOptions::default()
            },
        );
        self.push_undo(i);
        let q = &mut self.builders[i].query;
        for (t, p) in q.tables.iter_mut().zip(&placed.pos) {
            t.x = p.x + 20;
            t.y = p.y + 20;
        }
        self.builders[i].fitted = 0;
        self.refresh(ide, app, i, false);
        ide.set_status(app, "The tables are arranged by their joins.");
    }

    /// The selected cell of the result below becomes a criterion on its field (`= value`, or `Null`).
    pub fn criterion_from_result(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let picked = self.selected_result_cell(app, i);
        let Some((field, value)) = picked else {
            ide.set_status(app, "Run the query, then select a cell of its result.");
            return;
        };
        let crit = match &value {
            None => "Null".to_string(),
            Some(v) => condition_text(v),
        };
        self.push_undo(i);
        let q = &mut self.builders[i].query;
        let found = q.fields.iter().position(|f| {
            f.show
                && f.aggregate == Aggregate::None
                && (if f.alias.is_empty() {
                    f.column.eq_ignore_ascii_case(&field)
                } else {
                    f.alias.eq_ignore_ascii_case(&field)
                })
        });
        let Some(fi) = found else {
            self.builders[i].undo.pop();
            ide.set_status(
                app,
                format!(
                    "{field} is not a plain field of the query: type its condition in the grid."
                ),
            );
            return;
        };
        // The first row when it is free, else the next free OR row.
        let row = (0..)
            .find(|r| q.fields[fi].criterion(*r).is_empty())
            .unwrap_or(0);
        q.fields[fi].set_criterion(row, &crit);
        self.refresh(ide, app, i, true);
        ide.set_status(app, format!("Added {field} {crit} to the criteria."));
    }

    /// The column name and the value (`None`: NULL) of the selected cell of the result.
    pub fn selected_result_cell(&self, app: &App, i: usize) -> Option<(String, Option<String>)> {
        let b = &self.builders[i];
        if let (Some(rs), Some(g)) = (&b.last, b.result_grid) {
            let grid = app.get::<StringGrid>(g)?;
            let (col, row) = (grid.col(), grid.row());
            let cell = rs.rows.get(row.checked_sub(1)?)?.get(col)?;
            return Some((
                rs.columns.get(col)?.name.clone(),
                (!cell.null).then(|| cell.text.clone()),
            ));
        }
        // A run with parameters shows a database grid.
        let results = b.results;
        let grid = app
            .control(results)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .find(|id| app.get::<ccl::db::DBGrid>(*id).is_some())?;
        let ds = b.run_made.get(1).copied()?;
        let field = app.get::<ccl::db::DBGrid>(grid)?.selected_field(app)?;
        let value = ccl::db::data_set(app, ds)?.field_by_name(&field)?.clone();
        Some((field, (!value.is_null()).then(|| value.display())))
    }

    // ---- changes -----------------------------------------------------------------------

    /// Adds table `name` to the canvas with its joins (the foreign keys, else the names) and
    /// every column shown.  The caller made the undo step.
    pub(super) fn add_table_to(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        name: &str,
        at: Point,
    ) -> Option<u32> {
        if let Some(cols) = self.builders[i].cte_columns(name) {
            // A WITH query is read like a table: its name, its columns.
            let b = &mut self.builders[i];
            let at = Self::free_spot(&b.query, &b.schema, at);
            let id = b.query.add_table(name, at.x, at.y);
            for c in &cols {
                b.query.fields.push(QField::column(id, c));
            }
            return Some(id);
        }
        let b = &mut self.builders[i];
        let Some(t) = b.schema.table(name).cloned() else {
            ide.set_status(
                app,
                format!("{name} is not in the database of {}.", b.connection),
            );
            return None;
        };
        let at = Self::free_spot(&b.query, &b.schema, at);
        let id = b.query.add_table(&t.qualified_name(), at.x, at.y);
        for c in &t.columns {
            b.query.fields.push(QField::column(id, &c.name));
        }
        let suggested = suggest_joins(&b.schema, &b.query, id);
        let mut said = Vec::new();
        for s in suggested {
            if b.query.add_join(s.join.clone()) && !s.declared {
                said.push(format!(
                    "{} = {}",
                    s.join
                        .pairs
                        .first()
                        .map(|p| p.0.clone())
                        .unwrap_or_default(),
                    s.join
                        .pairs
                        .first()
                        .map(|p| p.1.clone())
                        .unwrap_or_default()
                ));
            }
        }
        if !said.is_empty() {
            ide.set_status(
                app,
                format!(
                    "Joined by name (no foreign key): {}. Double-click the line to change it.",
                    said.join(", ")
                ),
            );
        }
        Some(id)
    }

    /// About how big box `t` draws (diagram pixels): wide as a table's names, tall as its columns.
    pub(super) fn box_size(query: &Query, schema: &Schema, t: &QTable) -> (i32, i32) {
        let rows = match &t.source {
            Source::Table(n) => query
                .ctes
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(n))
                .map(|c| output_names(&c.query).len())
                .or_else(|| schema.table(n).map(|x| x.columns.len()))
                .unwrap_or(4),
            Source::Query(q) => q.fields.iter().filter(|f| f.show).count(),
        };
        (240, 40 + (rows as i32 + 1) * 25)
    }

    /// `at`, or the nearest place to its right where a new box would not touch another: a join line
    /// needs room between two boxes to run straight.
    pub(super) fn free_spot(query: &Query, schema: &Schema, at: Point) -> Point {
        let (w, h) = (240, 40 + 9 * 25);
        let gap = 90;
        let mut p = at;
        for _ in 0..40 {
            let hit = query.tables.iter().find(|t| {
                let (tw, th) = Self::box_size(query, schema, t);
                p.x < t.x + tw + gap
                    && t.x < p.x + w + gap
                    && p.y < t.y + th + 20
                    && t.y < p.y + h + 20
            });
            match hit {
                None => return p,
                Some(t) => {
                    let (tw, _) = Self::box_size(query, schema, t);
                    p = Point::new(t.x + tw + gap, p.y);
                }
            }
        }
        p
    }

    pub(super) fn add_table_dialog(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let withs: Vec<String> = {
            let b = &self.builders[i];
            let mut v: Vec<String> = b.query.ctes.iter().map(|c| c.name.clone()).collect();
            for f in &b.frames {
                v.extend(f.parent.ctes.iter().map(|c| c.name.clone()));
            }
            v
        };
        // Tables and views, schema-qualified, the ones added lately first; the WITH queries too.
        let mut entries: Vec<(String, String)> = {
            let b = &self.builders[i];
            withs
                .iter()
                .map(|w| (format!("{w} (WITH query)"), w.clone()))
                .chain(b.schema.tables.iter().map(|t| {
                    (
                        if t.kind == TableKind::View {
                            format!("{} (view)", t.qualified_name())
                        } else {
                            t.qualified_name()
                        },
                        t.qualified_name(),
                    )
                }))
                .collect()
        };
        let recent = self.recent_tables.clone();
        let rank = |t: &str| {
            recent
                .iter()
                .position(|r| r.eq_ignore_ascii_case(t))
                .unwrap_or(usize::MAX)
        };
        entries.sort_by_key(|(_, t)| rank(t));
        for (label, t) in entries
            .iter_mut()
            .take_while(|(_, t)| rank(t) != usize::MAX)
        {
            let _ = t;
            label.push_str("  - recent");
        }
        let names: Vec<String> = entries.iter().map(|(l, _)| l.clone()).collect();
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Add a Table to the Query",
            "Type to filter the tables, views and WITH queries",
            names,
            false,
        ) else {
            return;
        };
        let table = entries[k].1.clone();
        self.recent_tables
            .retain(|r| !r.eq_ignore_ascii_case(&table));
        self.recent_tables.insert(0, table.clone());
        self.recent_tables.truncate(8);
        self.push_undo(i);
        let n = self.builders[i].query.tables.len() as i32;
        self.add_table_to(ide, app, i, &table, Point::new(20 + n * 230, 20));
        self.refresh(ide, app, i, true);
    }

    /// A line dragged from a row of one box to a row of another: a join.
    pub fn link(&mut self, ide: &mut Ide, app: &mut App, i: usize, a: &DiagramLinkArgs) {
        let (Ok(from), Ok(to)) = (a.from_key.parse::<u32>(), a.to_key.parse::<u32>()) else {
            return;
        };
        if a.from_port == "*" || a.to_port == "*" {
            return;
        }
        self.push_undo(i);
        let added = self.builders[i].query.add_join(Join {
            left: from,
            right: to,
            pairs: vec![(a.from_port.clone(), a.to_port.clone())],
            kind: JoinKind::Inner,
            op: "=".into(),
        });
        if added {
            self.refresh(ide, app, i, true);
        } else {
            self.builders[i].undo.pop();
            ide.set_status(app, "Those columns are joined already.");
        }
    }

    /// The check mark of row `row` (0 is `*`) of box `key`.
    pub fn toggle_row(&mut self, ide: &mut Ide, app: &mut App, i: usize, key: &str, row: usize) {
        let Ok(id) = key.parse::<u32>() else { return };
        let column = match self.row_column(app, i, id, row) {
            Some(c) => c,
            None => return,
        };
        self.push_undo(i);
        let q = &mut self.builders[i].query;
        let shown = q.fields.iter().any(|f| {
            f.table == Some(id) && f.column == column && f.show && f.aggregate == Aggregate::None
        });
        if column == "*" {
            // `*` shows all: the single-column fields of the box go, `*` comes (or the reverse).
            if q.fields
                .iter()
                .any(|f| f.table == Some(id) && f.column == "*")
            {
                q.fields
                    .retain(|f| !(f.table == Some(id) && f.column == "*"));
            } else {
                q.fields.retain(|f| {
                    f.table != Some(id) || f.aggregate != Aggregate::None || !f.criteria.is_empty()
                });
                q.fields.push(QField::column(id, "*"));
            }
        } else if shown {
            // Hidden, not removed, when it carries criteria or a sort.
            let keep = q.fields.iter().any(|f| {
                f.table == Some(id)
                    && f.column == column
                    && (!f.criteria.is_empty()
                        || f.sort != Sort::None
                        || f.aggregate != Aggregate::None)
            });
            if keep {
                for f in q.fields.iter_mut().filter(|f| {
                    f.table == Some(id) && f.column == column && f.aggregate == Aggregate::None
                }) {
                    f.show = false;
                }
            } else {
                q.fields.retain(|f| {
                    !(f.table == Some(id) && f.column == column && f.aggregate == Aggregate::None)
                });
            }
        } else if let Some(f) = q
            .fields
            .iter_mut()
            .find(|f| f.table == Some(id) && f.column == column && f.aggregate == Aggregate::None)
        {
            f.show = true;
        } else {
            q.fields.push(QField::column(id, &column));
        }
        self.refresh(ide, app, i, true);
    }

    /// The column row `row` of box `id` stands for.
    pub(super) fn row_column(&self, app: &App, i: usize, id: u32, row: usize) -> Option<String> {
        let b = &self.builders[i];
        // The rows as drawn (the relationships view hides some).
        let key = id.to_string();
        if let Some(n) = app[b.view].scene().nodes.iter().find(|n| n.key == key) {
            return n.compartments.first()?.get(row)?.port.clone();
        }
        let node = app_scene_columns(b, id)?;
        node.get(row).cloned()
    }

    /// A click on the canvas at `p`: on a check mark, it toggles the column.
    pub(super) fn click(&mut self, ide: &mut Ide, app: &mut App, i: usize, p: Point) {
        let Some(down) = self.builders[i].pressed.take() else {
            return;
        };
        if (down.x - p.x).abs() > 3 || (down.y - p.y).abs() > 3 {
            return;
        }
        let view = self.builders[i].view;
        let hit = app[view].hit(p);
        let (Some(key), Some((_, row))) = (hit.key.clone(), hit.row) else {
            return;
        };
        let Some(node) = app[view].scene().nodes.iter().find(|n| n.key == key) else {
            return;
        };
        let left = app[view].to_client(node.pos).x;
        let zoom = app[view].zoom();
        if (p.x - left) as f64 <= f64::from(CHECK_ZONE) * zoom {
            self.toggle_row(ide, app, i, &key, row);
        }
    }

    // ---- deleting, reordering, re-attaching ------------------------------------------------

    /// Deletes what the canvas has selected: the selected join, else the selected tables (one undo step).
    pub fn delete_selection(&mut self, ide: &mut Ide, app: &mut App, i: usize) -> bool {
        let view = self.builders[i].view;
        let (keys, edge) = (app[view].selected_keys(), app[view].selected_edge_key());
        self.delete_keys(ide, app, i, &keys, edge)
    }

    pub(super) fn delete_keys(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        keys: &[String],
        edge: Option<String>,
    ) -> bool {
        let view = self.builders[i].view;
        let join = edge
            .and_then(|k| k.strip_prefix('j').and_then(|n| n.parse::<usize>().ok()))
            .filter(|k| *k < self.builders[i].query.joins.len());
        if let Some(k) = join {
            self.push_undo(i);
            self.builders[i].query.joins.remove(k);
            app[view].select_edge_key(None);
            self.refresh(ide, app, i, true);
            app[view].select_edge_key(None);
            return true;
        }
        let ids: Vec<u32> = keys
            .iter()
            .filter_map(|k| k.parse::<u32>().ok())
            .filter(|id| self.builders[i].query.table(*id).is_some())
            .collect();
        if ids.is_empty() {
            ide.set_status(app, "Select a table or a join on the canvas first.");
            return false;
        }
        self.push_undo(i);
        for id in ids {
            self.builders[i].query.remove_table(id);
        }
        self.refresh(ide, app, i, true);
        true
    }

    /// The columns of box `id` in the order it lists them.
    pub fn ordered_columns(&self, i: usize, id: u32) -> Vec<String> {
        let cols = self.table_columns(i, id);
        match self.builders[i].query.table(id) {
            Some(t) => t.ordered(cols),
            None => cols,
        }
    }

    /// A column was dragged onto another of its box: it takes that place (one undo step; the order is
    /// saved with the query).
    pub fn reorder_column(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        a: &DiagramLinkArgs,
    ) -> bool {
        let Ok(id) = a.from_key.parse::<u32>() else {
            return false;
        };
        if a.from_port == "*" || a.to_port == "*" {
            return false;
        }
        let cols = self.ordered_columns(i, id);
        self.push_undo(i);
        if !self.builders[i]
            .query
            .move_column(id, &cols, &a.from_port, &a.to_port)
        {
            self.builders[i].undo.pop();
            return false;
        }
        self.refresh(ide, app, i, false);
        ide.set_status(
            app,
            format!("{} moved to the place of {}.", a.from_port, a.to_port),
        );
        true
    }

    /// Alt+drag of a joined column onto another box's column: the join's end moves there.
    pub fn reattach_join(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        a: &DiagramLinkArgs,
    ) -> bool {
        let (Ok(from), Ok(to)) = (a.from_key.parse::<u32>(), a.to_key.parse::<u32>()) else {
            return false;
        };
        if a.from_port == "*" || a.to_port == "*" {
            return false;
        }
        if self.builders[i]
            .query
            .joins_at(from, &a.from_port)
            .is_empty()
        {
            ide.set_status(
                app,
                "That column has no join to move: drag it without Alt to make one.",
            );
            return false;
        }
        self.push_undo(i);
        let mut moved = 0;
        for _ in 0..16 {
            let Some((k, _)) = self.builders[i]
                .query
                .joins_at(from, &a.from_port)
                .first()
                .copied()
            else {
                break;
            };
            if !self.builders[i]
                .query
                .reattach_join(k, from, &a.from_port, to, &a.to_port)
            {
                break;
            }
            moved += 1;
        }
        if moved == 0 {
            self.builders[i].undo.pop();
            ide.set_status(app, "The join cannot end there (it would repeat a join).");
            return false;
        }
        self.refresh(ide, app, i, true);
        true
    }

    /// Back to the tables' own column order (the selected boxes', else all).
    pub fn reset_order(&mut self, ide: &mut Ide, app: &mut App, i: usize) -> bool {
        let view = self.builders[i].view;
        let ids: Vec<u32> = app[view]
            .selected_keys()
            .iter()
            .filter_map(|k| k.parse().ok())
            .collect();
        let any = self.builders[i]
            .query
            .tables
            .iter()
            .any(|t| !t.order.is_empty() && (ids.is_empty() || ids.contains(&t.id)));
        if !any {
            ide.set_status(app, "The columns are in their own order.");
            return false;
        }
        self.push_undo(i);
        self.builders[i].query.reset_column_order(&ids);
        self.refresh(ide, app, i, false);
        true
    }

    /// Joins the two selected boxes by what they share (a foreign key, else the same column names).
    pub fn join_selected(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let view = self.builders[i].view;
        let ids: Vec<u32> = app[view]
            .selected_keys()
            .iter()
            .filter_map(|k| k.parse().ok())
            .collect();
        if ids.len() != 2 {
            ide.set_status(
                app,
                "Select two tables (Shift+click) to join them, or drag a column onto another.",
            );
            return;
        }
        self.push_undo(i);
        let b = &mut self.builders[i];
        let mut added = 0;
        for s in suggest_joins(&b.schema, &b.query, ids[1])
            .into_iter()
            .chain(suggest_joins(&b.schema, &b.query, ids[0]))
        {
            if ids.contains(&s.join.left) && ids.contains(&s.join.right) && b.query.add_join(s.join)
            {
                added += 1;
                break;
            }
        }
        if added == 0 {
            self.builders[i].undo.pop();
            ide.set_status(
                app,
                "Those tables share no foreign key or column name: drag a column onto another.",
            );
            return;
        }
        self.refresh(ide, app, i, true);
    }

    /// The toolbar's buttons follow the query and the selection.
    pub(super) fn sync_tools(&self, app: &mut App, i: usize) {
        let b = &self.builders[i];
        let (sel, edge) = (
            app[b.view].selected_count(),
            app[b.view].selected_edge().is_some(),
        );
        let running = b.session.as_ref().is_some_and(SqlSession::is_running);
        let field_row = {
            let r = app[b.grid].row();
            r > 0 && r <= b.query.fields.len()
        };
        let tables = !b.query.tables.is_empty();
        for &(cmd, id) in &b.tools {
            let on = match cmd {
                CANCEL => running,
                RUN => !running,
                UNDO => !b.undo.is_empty(),
                REDO => !b.redo.is_empty(),
                DELETE_SELECTION => sel > 0 || edge,
                REMOVE_FIELD => field_row,
                CLEAR => tables || !b.query.fields.is_empty(),
                JOIN_SELECTED => sel == 2,
                RESET_ORDER => b.query.tables.iter().any(|t| !t.order.is_empty()),
                COPY_TABLES => sel > 0,
                PASTE_TABLES => !self.copied.is_empty(),
                UP => !b.frames.is_empty(),
                AUTO_LAYOUT | ZOOM_FIT | RELATIONS_ONLY => tables,
                _ => true,
            };
            if let Some(t) = app.get_mut::<ToolButton>(id) {
                if t.ctl.enabled() != on {
                    t.ctl.set_enabled(on);
                }
                if cmd == TOGGLE_DISTINCT && t.down() != b.query.distinct {
                    t.set_down(b.query.distinct);
                }
            }
        }
    }

    pub(super) fn remember_positions(&mut self, app: &mut App, i: usize) {
        let positions = app[self.builders[i].view].positions();
        let b = &mut self.builders[i];
        for (k, p) in positions {
            if let Some(t) = k.parse::<u32>().ok().and_then(|id| b.query.table_mut(id)) {
                t.x = p.x;
                t.y = p.y;
            }
        }
    }
}
