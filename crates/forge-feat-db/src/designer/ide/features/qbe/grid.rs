//! The grid of fields and the showing of the query.

use super::*;

impl QbeFeature {
    // ---- the grid ----------------------------------------------------------------------

    pub fn criteria_columns(&self, i: usize) -> usize {
        let max = self.builders[i]
            .query
            .fields
            .iter()
            .map(|f| f.criteria.len())
            .max()
            .unwrap_or(0);
        (max + 1).max(3)
    }

    /// Column indexes of the grid: Field, Table, Alias, Show, Sort, Order, Totals, Group by, then the
    /// criteria, then Having.
    pub const COL_FIELD: usize = 0;
    pub const COL_TABLE: usize = 1;
    pub const COL_ALIAS: usize = 2;
    pub const COL_SHOW: usize = 3;
    pub const COL_SORT: usize = 4;
    pub const COL_ORDER: usize = 5;
    pub const COL_TOTALS: usize = 6;
    pub const COL_GROUP: usize = 7;
    pub const COL_CRITERIA: usize = 8;

    pub(super) fn fill_grid(&mut self, app: &mut App, i: usize) {
        let n_crit = self.criteria_columns(i);
        let b = &self.builders[i];
        let aliases: Vec<String> = b
            .query
            .tables
            .iter()
            .map(|t| b.query.alias_of(t.id))
            .collect();
        let g = b.grid;
        let fields = b.query.fields.clone();
        let q = b.query.clone();
        // Each column is at least as wide as its title (and room for the sort arrow or a check box):
        // fixed widths cut "Group by" in half at another font size or style.
        let header_w: Vec<(&str, i32)> = {
            let font = app[g].ctl.font().clone();
            let m = app.metrics();
            [
                "Field", "Table", "Alias", "Show", "Sort", "Order", "Totals", "Group by",
                "Criteria", "Or", "Having",
            ]
            .iter()
            .map(|t| (*t, m.text_width(t, &font) + 20))
            .collect()
        };
        let header_need = |title: &str| {
            header_w
                .iter()
                .find(|(t, _)| *t == title)
                .map_or(0, |(_, w)| *w)
        };
        let grid = &mut app[g];
        let keep_row = grid.row();
        // Rebuild the columns.
        grid.columns_mut().clear();
        grid.update_columns();
        let mut titles: Vec<(String, i32, ColumnButtonStyle, Vec<String>)> = vec![
            ("Field".into(), 150, ColumnButtonStyle::Auto, vec![]),
            (
                "Table".into(),
                110,
                ColumnButtonStyle::PickList,
                std::iter::once(String::new())
                    .chain(aliases.clone())
                    .collect(),
            ),
            ("Alias".into(), 90, ColumnButtonStyle::Auto, vec![]),
            ("Show".into(), 44, ColumnButtonStyle::CheckboxColumn, vec![]),
            (
                "Sort".into(),
                90,
                ColumnButtonStyle::PickList,
                SORTS.iter().map(|s| s.to_string()).collect(),
            ),
            (
                "Order".into(),
                46,
                ColumnButtonStyle::Auto,
                std::iter::once(String::new())
                    .chain((1..=fields.len().max(1)).map(|n| n.to_string()))
                    .collect(),
            ),
            (
                "Totals".into(),
                100,
                ColumnButtonStyle::PickList,
                TOTALS.iter().map(|s| s.to_string()).collect(),
            ),
            (
                "Group by".into(),
                62,
                ColumnButtonStyle::CheckboxColumn,
                vec![],
            ),
        ];
        for k in 0..n_crit {
            titles.push((
                if k == 0 {
                    "Criteria".into()
                } else {
                    "Or".into()
                },
                110,
                ColumnButtonStyle::Auto,
                vec![],
            ));
        }
        titles.push(("Having".into(), 90, ColumnButtonStyle::Auto, vec![]));
        for (title, w, style, pick) in &titles {
            let c = grid.add_column(title, (*w).max(header_need(title)));
            if let Some(col) = grid.columns_mut().get_mut(c) {
                // These cells are edited by the cell editor (it completes while typing).
                col.read_only = cells::cell_kind(c, n_crit).is_some();
                col.button_style = *style;
                col.pick_list = pick.clone();
                col.value_checked = "1".into();
                col.value_unchecked = "0".into();
            }
        }
        grid.update_columns();
        // One row per field, and an empty one to type a new field in.
        grid.set_row_count(fields.len() + 2);
        for (c, (title, ..)) in titles.iter().enumerate() {
            grid.set_cell(c, 0, title.clone());
        }
        let grouping = fields
            .iter()
            .any(|f| f.aggregate != Aggregate::None || f.group_by);
        for (r, f) in fields.iter().enumerate() {
            let row = r + 1;
            grid.set_cell(Self::COL_FIELD, row, f.column.clone());
            grid.set_cell(
                Self::COL_TABLE,
                row,
                f.table.map(|t| q.alias_of(t)).unwrap_or_default(),
            );
            grid.set_cell(Self::COL_ALIAS, row, f.alias.clone());
            grid.set_cell(Self::COL_SHOW, row, if f.show { "1" } else { "0" });
            grid.set_cell(Self::COL_SORT, row, f.sort.label());
            grid.set_cell(
                Self::COL_ORDER,
                row,
                if f.sort_order > 0 {
                    f.sort_order.to_string()
                } else {
                    String::new()
                },
            );
            grid.set_cell(Self::COL_TOTALS, row, totals_label(f, grouping));
            grid.set_cell(Self::COL_GROUP, row, if f.group_by { "1" } else { "0" });
            for k in 0..n_crit {
                let mut text = f.criteria.get(k).cloned().unwrap_or_default();
                // A subquery condition shows in the first criteria cell (Edit a Part opens it).
                if k == 0
                    && text.is_empty()
                    && let Some(sub) = &f.sub
                {
                    text = format!("{} (subquery)", sub.op.sql());
                }
                grid.set_cell(Self::COL_CRITERIA + k, row, text);
            }
            grid.set_cell(Self::COL_CRITERIA + n_crit, row, f.having.clone());
        }
        // The blank row.
        let blank = fields.len() + 1;
        for c in 0..titles.len() {
            grid.set_cell(
                c,
                blank,
                if c == Self::COL_SHOW || c == Self::COL_GROUP {
                    "0".to_string()
                } else {
                    String::new()
                },
            );
        }
        let _ = keep_row;
    }

    /// The user edited a cell of the grid.
    pub fn grid_edited(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        col: usize,
        row: usize,
        value: &str,
    ) {
        if row == 0 {
            return;
        }
        let n_crit = self.criteria_columns(i);
        let idx = row - 1;
        let value = value.trim().to_string();
        self.push_undo(i);
        let schema = self.builders[i].schema.clone();
        let q = &mut self.builders[i].query;
        // A new field: typed in the blank row.
        if idx >= q.fields.len() {
            if col == Self::COL_FIELD && !value.is_empty() {
                let (table, column) = resolve_field(q, &schema, &value);
                q.fields.push(match table {
                    Some(t) => QField::column(t, &column),
                    None => QField::expression(&column),
                });
            } else {
                self.builders[i].undo.pop();
                self.refresh_grid_only(app, i);
                return;
            }
            self.refresh(ide, app, i, true);
            return;
        }
        let tables: Vec<(u32, String)> =
            q.tables.iter().map(|t| (t.id, q.alias_of(t.id))).collect();
        let f = &mut q.fields[idx];
        match col {
            Self::COL_FIELD => {
                if value.is_empty() {
                    q.fields.remove(idx);
                } else {
                    let table = f.table;
                    f.column = value;
                    if table.is_none() {
                        f.table = None;
                    }
                }
            }
            Self::COL_TABLE => {
                f.table = tables
                    .iter()
                    .find(|(_, a)| a.eq_ignore_ascii_case(&value))
                    .map(|(id, _)| *id);
            }
            Self::COL_ALIAS => f.alias = value,
            Self::COL_SHOW => f.show = value == "1",
            Self::COL_SORT => {
                f.sort = match value.to_ascii_lowercase().as_str() {
                    "ascending" | "asc" => Sort::Asc,
                    "descending" | "desc" => Sort::Desc,
                    _ => Sort::None,
                }
            }
            Self::COL_ORDER => f.sort_order = value.parse().unwrap_or(0),
            Self::COL_TOTALS => match value.to_ascii_lowercase().as_str() {
                // Group By, Where and Expression say how the field takes part; the others aggregate it.
                "group by" => {
                    f.aggregate = Aggregate::None;
                    f.group_by = true;
                }
                "where" => {
                    f.aggregate = Aggregate::None;
                    f.group_by = false;
                    f.show = false;
                }
                "expression" => {
                    f.aggregate = Aggregate::None;
                    f.group_by = false;
                    if let Some(t) = f.table.take() {
                        if f.column.trim() != "*" {
                            let alias = tables
                                .iter()
                                .find(|(id, _)| *id == t)
                                .map(|(_, a)| a.clone())
                                .unwrap_or_default();
                            f.column = format!("{alias}.{}", f.column);
                        } else {
                            f.table = Some(t);
                        }
                    }
                }
                _ => f.aggregate = Aggregate::from_label(&value),
            },
            Self::COL_GROUP => f.group_by = value == "1",
            c if c >= Self::COL_CRITERIA && c < Self::COL_CRITERIA + n_crit => {
                let k = c - Self::COL_CRITERIA;
                // The cell that shows the subquery condition: left alone, or emptied to remove it.
                let shown = f.sub.as_ref().map(|s| format!("{} (subquery)", s.op.sql()));
                if k == 0 && shown.is_some() && f.criterion(0).is_empty() {
                    if value.is_empty() {
                        f.sub = None;
                    } else if Some(&value) != shown.as_ref() {
                        f.set_criterion(0, &value);
                    }
                } else {
                    f.set_criterion(k, &value);
                }
            }
            c if c == Self::COL_CRITERIA + n_crit => f.having = value,
            _ => {}
        }
        self.refresh(ide, app, i, true);
    }

    pub fn remove_selected_field(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let row = app[self.builders[i].grid].row();
        if row == 0 || row > self.builders[i].query.fields.len() {
            ide.set_status(app, "Select a row of the field grid first.");
            return;
        }
        self.push_undo(i);
        self.builders[i].query.fields.remove(row - 1);
        self.refresh(ide, app, i, true);
    }

    pub(super) fn refresh_grid_only(&mut self, app: &mut App, i: usize) {
        self.fill_grid(app, i);
    }

    // ---- showing the query -------------------------------------------------------------

    /// Redraws builder `i`: the canvas, the grid and (`sql`) the SQL pane.
    pub fn refresh(&mut self, ide: &mut Ide, app: &mut App, i: usize, sql: bool) {
        let scene = self.scene(app, i);
        let (view, sqle) = (self.builders[i].view, self.builders[i].sql);
        let selected = app[view].selected_keys();
        app[view].set_scene(scene, &selected);
        self.fill_grid(app, i);
        if sql {
            let (text, warnings) = self.builders[i].query.sql_with_warnings();
            let b = &mut self.builders[i];
            b.beyond = None;
            b.edited = None;
            b.filling = true;
            app[sqle].set_text(&text);
            // (Not scrolled away to where the old text was long.)
            app[sqle].set_caret(TextPos::new(0, 0), false);
            self.builders[i].filling = false;
            let pushed = if self.depth(i) == 0 {
                text.clone()
            } else {
                self.root_query(i).to_sql()
            };
            self.push_to_editor(ide, app, i, &pushed);
            let mut note = warnings.first().cloned().unwrap_or_default();
            if self.depth(i) > 0 {
                note = format!("{} | {note}", self.path_text(i));
            }
            self.say(app, i, &note);
        }
        let b = &mut self.builders[i];
        if b.fitted != b.query.tables.len()
            && !b.query.tables.is_empty()
            && app[view].ctl.width() > 50
        {
            b.fitted = b.query.tables.len();
            app[view].fit_within(0.7);
        }
        self.sync_params(app, i);
        let _ = ide;
    }

    pub(super) fn say(&self, app: &mut App, i: usize, text: &str) {
        app[self.builders[i].status].set_caption(text);
    }

    /// The canvas's scene: a box per table, a line per join.
    pub(super) fn scene(&self, app: &App, i: usize) -> Scene {
        let b = &self.builders[i];
        let m = app.metrics();
        let mut nodes: Vec<Node> = Vec::new();
        for t in &b.query.tables {
            let (title, class, kind, mut rows) = match &t.source {
                Source::Table(name) if b.cte_columns(name).is_some() => {
                    let rows = b
                        .cte_columns(name)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|name| {
                            let mut r = Row::plain(name.clone());
                            r.port = Some(name);
                            r.column = Some(ColumnMarks::default());
                            r
                        });
                    let mut star = Row::plain("* (all columns)");
                    star.port = Some("*".into());
                    star.dim = true;
                    (
                        b.query.alias_of(t.id),
                        Some("WITH query".to_string()),
                        NodeKind::Query,
                        std::iter::once(star).chain(rows).collect(),
                    )
                }
                Source::Table(name) => {
                    let info = b.schema.table(name);
                    (
                        b.query.alias_of(t.id),
                        Some(name.clone()),
                        if info.is_some_and(|x| x.kind == TableKind::View) {
                            NodeKind::View
                        } else {
                            NodeKind::Table
                        },
                        table_rows(info),
                    )
                }
                Source::Query(q) => (
                    b.query.alias_of(t.id),
                    Some("subquery".to_string()),
                    NodeKind::Query,
                    q.fields
                        .iter()
                        .filter(|f| f.show)
                        .map(|f| {
                            let name = if f.alias.is_empty() {
                                f.column.clone()
                            } else {
                                f.alias.clone()
                            };
                            let mut r = Row::plain(name.clone());
                            r.port = Some(name);
                            r.column = Some(ColumnMarks::default());
                            r
                        })
                        .collect(),
                ),
            };
            // The diagram of the relationships: only the joined and the shown columns stay.
            if b.rels_only {
                rows.retain(|r| {
                    let col = r.port.clone().unwrap_or_default();
                    b.query.joins.iter().any(|j| {
                        (j.left == t.id && j.pairs.iter().any(|p| p.0.eq_ignore_ascii_case(&col)))
                            || (j.right == t.id
                                && j.pairs.iter().any(|p| p.1.eq_ignore_ascii_case(&col)))
                    }) || b.query.fields.iter().any(|f| {
                        f.table == Some(t.id) && f.show && f.column.eq_ignore_ascii_case(&col)
                    })
                });
            }
            // The order the user dragged the columns into (`*` stays first).
            if !t.order.is_empty() {
                let names: Vec<String> = rows
                    .iter()
                    .filter(|r| r.port.as_deref() != Some("*"))
                    .map(|r| r.port.clone().unwrap_or_default())
                    .collect();
                let ord = t.ordered(names);
                rows.sort_by_key(|r| match r.port.as_deref() {
                    Some("*") => 0,
                    p => {
                        1 + ord
                            .iter()
                            .position(|o| Some(o.as_str()) == p)
                            .unwrap_or(usize::MAX - 2)
                    }
                });
            }
            // The check marks: a row shows when a shown field reads the column.
            for r in rows.iter_mut() {
                let col = r.port.clone().unwrap_or_default();
                let on = b.query.fields.iter().any(|f| {
                    f.table == Some(t.id) && f.show && (f.column == col || f.column == "*")
                });
                r.text = format!("{}{}", if on { CHECK } else { NO_CHECK }, col);
            }
            let mut n = Node {
                key: t.id.to_string(),
                kind,
                title,
                stereotype: class,
                template: None,
                tags: None,
                compartments: vec![rows],
                group: String::new(),
                at: None,
                pos: Point::new(t.x, t.y),
                size: Size::new(0, 0),
                alert: false,
                header_h: 0,
                row_h: 0,
                focus: false,
            };
            // Measured once per look of the box: the text is not measured at every redraw.
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (
                    &n.title,
                    &n.stereotype,
                    &n.tags,
                    n.alert,
                    std::mem::discriminant(&n.kind),
                )
                    .hash(&mut h);
                for r in &n.compartments[0] {
                    (
                        &r.text,
                        &r.detail,
                        r.italic,
                        r.column.is_some_and(|c| c.nullable),
                    )
                        .hash(&mut h);
                }
                h.finish()
            };
            if b.measured.borrow().len() > 512 {
                b.measured.borrow_mut().clear();
            }
            let hit = b.measured.borrow().get(&key).copied();
            match hit {
                Some((size, header_h, row_h)) => {
                    n.size = size;
                    n.header_h = header_h;
                    n.row_h = row_h;
                }
                None => {
                    erd_paint::measure(&mut n, m);
                    b.measured
                        .borrow_mut()
                        .insert(key, (n.size, n.header_h, n.row_h));
                }
            }
            nodes.push(n);
        }
        let index = |id: u32| b.query.tables.iter().position(|t| t.id == id);
        let mut edges = Vec::new();
        for (k, j) in b.query.joins.iter().enumerate() {
            let (Some(l), Some(r)) = (index(j.left), index(j.right)) else {
                continue;
            };
            let mut e = Edge::new(l, r, EdgeKind::ForeignKey);
            e.from_rows = j
                .pairs
                .iter()
                .filter_map(|p| nodes[l].port_row(&p.0))
                .collect();
            e.to_rows = j
                .pairs
                .iter()
                .filter_map(|p| nodes[r].port_row(&p.1))
                .collect();
            e.from_row = e.from_rows.first().copied();
            e.to_row = e.to_rows.first().copied();
            e.label = Some(match j.kind {
                JoinKind::Inner => j.op.clone(),
                JoinKind::Left => format!("LEFT {}", j.op),
                JoinKind::Right => format!("RIGHT {}", j.op),
                JoinKind::Full => format!("FULL {}", j.op),
            });
            e.key = Some(format!("j{k}"));
            // The pins' names: table.column, the first pair of a composite join.
            let more = if j.pairs.len() > 1 {
                format!(" +{}", j.pairs.len() - 1)
            } else {
                String::new()
            };
            e.from_pin = j
                .pairs
                .first()
                .map(|p| format!("{}.{}{more}", b.query.alias_of(j.left), p.0));
            e.to_pin = j
                .pairs
                .first()
                .map(|p| format!("{}.{}{more}", b.query.alias_of(j.right), p.1));
            edges.push(e);
        }
        Scene {
            kind: DiagramKind::Erd,
            nodes,
            edges,
            groups: Vec::new(),
            compact: false,
            ..Default::default()
        }
    }
}
