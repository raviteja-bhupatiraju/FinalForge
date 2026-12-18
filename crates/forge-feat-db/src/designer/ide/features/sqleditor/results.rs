//! The result tabs of the SQL editor: grids of the rows, sorting and
//! filtering them, fetching the next page, editing them in place,
//! copying, exporting and comparing them.

use super::*;

impl SqlEditorFeature {
    /// The result tab in front: `(session, index)`.
    pub(super) fn active_result(&self, app: &App) -> Option<(usize, usize)> {
        let cur = self.current?;
        let page = self.tabs.and_then(|t| app[t].active_page())?;
        let k = self.sessions[cur]
            .results
            .iter()
            .position(|r| r.sheet.id() == page)?;
        Some((cur, k))
    }

    /// Frees the result tabs of session `cur`.
    pub(super) fn clear_results(&mut self, app: &mut App, cur: usize) {
        for t in std::mem::take(&mut self.sessions[cur].results) {
            app.destroy(t.sheet.id());
        }
        self.update_changes_bar(app);
    }

    /// A tab for `rs` in session `cur`; `select` brings it forward.
    pub(super) fn add_result_tab(
        &mut self,
        app: &mut App,
        cur: usize,
        rs: ResultSet,
        select: bool,
    ) {
        let Some(tabs) = self.tabs else {
            return;
        };
        let Some(me) = self.me else { return };
        let n = self.sessions[cur].results.len() + 1;
        let sheet = app.create_control::<TabSheet>(Some(me), tabs.id());
        app[sheet].set_caption(format!("Result {n}"));
        // Results come before Messages and History.
        TabSheet::set_page_index(app, sheet.id(), n - 1);
        let grid = app.create_control::<StringGrid>(Some(me), sheet.id());
        app[grid].ctl.set_align(Align::Client);
        app[grid].set_options(ccl::grids::GridOptions::of(&[
            GridOption::FixedVertLine,
            GridOption::FixedHorzLine,
            GridOption::VertLine,
            GridOption::HorzLine,
            GridOption::RangeSelect,
            GridOption::ColSizing,
            GridOption::ThumbTracking,
        ]));
        let gid = grid.id();
        app[grid].ctl.popup_menu = self.grid_popup;
        app[grid].on_header_click.set(move |app, _, a| {
            if !a.is_column {
                return;
            }
            let col = a.index;
            app.defer_until_back(gid, move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, _, app| {
                    f.header_clicked(app, gid, col)
                });
            });
        });
        app[grid].on_set_edit_text.set(move |app, _, a| {
            let (col, row, value) = (a.col, a.row, a.value.clone());
            app.defer_until_back(gid, move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, _, app| {
                    f.cell_edited(app, gid, col, row, value)
                });
            });
        });
        let order: Vec<usize> = (0..rs.rows.len()).collect();
        let tab = ResultTab {
            sheet,
            grid,
            rs,
            order,
            sort: None,
            filter: String::new(),
            changes: Vec::new(),
            added: Vec::new(),
            originals: Vec::new(),
        };
        self.sessions[cur].results.push(tab);
        let k = self.sessions[cur].results.len() - 1;
        self.fill_grid(app, cur, k);
        if select {
            app.with_taken_as::<PageControl, _>(tabs, |app, pc| {
                pc.select_page(app, Some(sheet.id()))
            });
        }
    }

    /// A tab with the plan of a statement (text, one line per row).
    pub(super) fn add_plan_tab(&mut self, app: &mut App, cur: usize, text: &str) {
        let rs = ResultSet {
            columns: vec![Column {
                name: "Plan".into(),
                kind: ColKind::Text,
            }],
            rows: text.lines().map(|l| vec![Cell::text(l)]).collect(),
            ..Default::default()
        };
        self.add_result_tab(app, cur, rs, true);
        let k = self.sessions[cur].results.len() - 1;
        let sheet = self.sessions[cur].results[k].sheet;
        app[sheet].set_caption("Plan");
    }

    /// Whether the result just added can be edited: a plain `SELECT` of one table with its key.
    pub(super) fn detect_source(&mut self, app: &mut App, cur: usize) {
        let (Some(conn), engine) = (self.sessions[cur].conn, self.sessions[cur].engine) else {
            return;
        };
        let Some(k) = self.sessions[cur].results.len().checked_sub(1) else {
            return;
        };
        // The schema the window already holds answers first (no catalog read on the UI thread
        // after every SELECT); only when it knows no such table (created since) is it read again
        // (SQL-08).  A read-only connection's results cannot be edited (DB-06).
        let cached = self.sessions[cur].schema.as_ref().and_then(|schema| {
            let r = &self.sessions[cur].results[k].rs;
            run::editable_source_in(schema, &r.sql, r)
        });
        let source = if self.sessions[cur].read_only {
            None
        } else {
            match cached {
                Some(s) => Some(s),
                None => {
                    let sql = self.sessions[cur].results[k].rs.sql.clone();
                    let rs = self.sessions[cur].results[k].rs.clone();
                    run::editable_source(app, conn, engine, &sql, &rs)
                }
            }
        };
        let editable = source.is_some();
        self.sessions[cur].results[k].rs.source = source;
        self.fill_grid(app, cur, k);
        if editable {
            let g = self.sessions[cur].results[k].grid;
            let o = app[g].options().with(GridOption::Editing);
            app[g].set_options(o);
        }
    }

    /// Puts the rows of result `k` of session `cur` into its grid, in the order and filter chosen.
    pub(super) fn fill_grid(&mut self, app: &mut App, cur: usize, k: usize) {
        let t = &mut self.sessions[cur].results[k];
        t.order = t.rs.filter(&t.filter);
        if let Some((col, desc)) = t.sort {
            // Sort the view, not the fetched rows (edits refer to rows by index).
            let numeric = t.rs.columns.get(col).is_some_and(|c| c.kind.is_numeric());
            let rows = &t.rs.rows;
            t.order.sort_by(|&a, &b| {
                let (x, y) = (&rows[a][col], &rows[b][col]);
                let o = match (x.null, y.null) {
                    (true, true) => std::cmp::Ordering::Equal,
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    _ if numeric => x
                        .text
                        .parse::<f64>()
                        .unwrap_or(f64::NAN)
                        .total_cmp(&y.text.parse::<f64>().unwrap_or(f64::NAN)),
                    _ => x.text.to_lowercase().cmp(&y.text.to_lowercase()),
                };
                if desc { o.reverse() } else { o }
            });
        }
        let g = t.grid;
        let cols = t.rs.columns.len();
        let rows = t.order.len();
        let numeric: Vec<bool> = t.rs.columns.iter().map(|c| c.kind.is_numeric()).collect();
        let titles: Vec<String> =
            t.rs.columns
                .iter()
                .enumerate()
                .map(|(c, col)| match t.sort {
                    Some((s, desc)) if s == c => format!(
                        "{} {}",
                        col.name,
                        if desc { "\u{25BC}" } else { "\u{25B2}" }
                    ),
                    _ => col.name.clone(),
                })
                .collect();
        let offset = t.rs.offset;
        let cells: Vec<Vec<String>> = t
            .order
            .iter()
            .map(|&i| t.rs.rows[i].iter().map(|c| c.shown().to_string()).collect())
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
                if numeric[c] {
                    Alignment::RightJustify
                } else {
                    Alignment::LeftJustify
                },
            );
        }
        for (r, row) in cells.iter().enumerate() {
            grid.set_cell(0, r + 1, (offset + r + 1).to_string());
            for (c, text) in row.iter().enumerate() {
                grid.set_cell(c + 1, r + 1, text.clone());
            }
        }
        let font = app[g].ctl.font().clone();
        // A column as wide as its text, within reason.
        let widths: Vec<i32> = (0..=cols)
            .map(|c| {
                (0..=rows.min(60))
                    .map(|r| app.metrics().text_width(app[g].cell(c, r), &font) + 14)
                    .max()
                    .unwrap_or(40)
                    .clamp(40, 320)
            })
            .collect();
        for (c, w) in widths.iter().enumerate() {
            app[g].set_col_width(c, *w);
        }
    }

    pub(super) fn tab_of_grid(&self, grid: ComponentId) -> Option<(usize, usize)> {
        self.sessions.iter().enumerate().find_map(|(i, s)| {
            s.results
                .iter()
                .position(|t| t.grid.id() == grid)
                .map(|k| (i, k))
        })
    }

    pub(super) fn header_clicked(&mut self, app: &mut App, grid: ComponentId, col: usize) {
        let Some((cur, k)) = self.tab_of_grid(grid) else {
            return;
        };
        if col == 0 {
            return;
        }
        let t = &mut self.sessions[cur].results[k];
        t.sort = match t.sort {
            Some((c, false)) if c == col - 1 => Some((c, true)),
            Some((c, true)) if c == col - 1 => None,
            _ => Some((col - 1, false)),
        };
        self.fill_grid(app, cur, k);
    }

    pub(super) fn filter_changed(&mut self, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            return;
        };
        let text = self
            .filter
            .map(|f| app[f].text().to_string())
            .unwrap_or_default();
        self.sessions[cur].results[k].filter = text;
        self.fill_grid(app, cur, k);
    }

    // ---- fetching more -------------------------------------------------------------------

    pub(super) fn fetch_more(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            ide.set_status(app, "There is no result to fetch more rows of.");
            return;
        };
        let t = &self.sessions[cur].results[k];
        if !t.rs.more {
            ide.set_status(app, "All the rows are fetched.");
            return;
        }
        // DB-11: the next page starts after the rows the database sent; added and deleted grid
        // rows would shift it.
        if !t.changes.is_empty() {
            ide.set_status(
                app,
                "Apply or revert the pending changes before fetching more rows.",
            );
            return;
        }
        let (sql, from) = (t.rs.sql.clone(), t.rs.offset + t.rs.rows.len());
        let page = self.page_size(ide);
        let Some(link) = self.sessions[cur].link.as_mut() else {
            ide.set_status(app, "The script has no connection.");
            return;
        };
        match link.run_wait(app, &sql, page, from) {
            Ok(Outcome::Rows(more)) => {
                let t = &mut self.sessions[cur].results[k];
                t.rs.rows.extend(more.rows);
                t.rs.more = more.more;
                t.rs.millis += more.millis;
                self.fill_grid(app, cur, k);
                self.update_controls(app);
                let n = self.sessions[cur].results[k].rs.rows.len();
                ide.set_status(app, format!("{n} rows fetched."));
            }
            Ok(Outcome::Done { .. }) => {}
            Err(e) => ide.set_status(app, format!("Could not fetch more rows: {e}")),
        }
    }

    // ---- editing in place --------------------------------------------------------------------

    /// A cell was edited in the grid of result `grid`.
    pub(super) fn cell_edited(
        &mut self,
        app: &mut App,
        grid: ComponentId,
        col: usize,
        row: usize,
        value: String,
    ) {
        let Some((cur, k)) = self.tab_of_grid(grid) else {
            return;
        };
        if col == 0 || row == 0 {
            return;
        }
        let t = &mut self.sessions[cur].results[k];
        let Some(source) = t.rs.source.clone() else {
            return;
        };
        let Some(&r) = t.order.get(row - 1) else {
            return;
        };
        let c = col - 1;
        let old = t.rs.rows[r][c].clone();
        let new = if value == "NULL" || value == "[NULL]" {
            Cell::null()
        } else {
            Cell::text(value)
        };
        if old == new {
            return;
        }
        let name = t.rs.columns[c].name.clone();
        if t.added.contains(&r) {
            // A new row: its values are the insert's.
            t.rs.rows[r][c] = new;
            Self::rebuild_insert(t, r);
        } else {
            // The row as it was before the first edit names it.
            if !t.originals.iter().any(|(rr, _)| *rr == r) {
                t.originals.push((r, t.rs.rows[r].clone()));
            }
            let original = t
                .originals
                .iter()
                .find(|(rr, _)| *rr == r)
                .map(|(_, row)| row.clone())
                .unwrap_or_default();
            let key: Vec<(String, Cell)> = source
                .key
                .iter()
                .filter_map(|kc| {
                    t.rs.column_index(kc)
                        .map(|ci| (t.rs.columns[ci].name.clone(), original[ci].clone()))
                })
                .collect();
            let was = (name.clone(), original[c].clone());
            t.rs.rows[r][c] = new.clone();
            match t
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
                _ => t.changes.push(Change::Update {
                    key,
                    old: vec![was],
                    set: vec![(name, new)],
                }),
            }
        }
        self.fill_grid(app, cur, k);
        self.update_changes_bar(app);
    }

    /// The insert of added row `r` from its cells now.
    fn rebuild_insert(t: &mut ResultTab, r: usize) {
        let values: Vec<(String, Cell)> =
            t.rs.columns
                .iter()
                .zip(&t.rs.rows[r])
                .filter(|(_, c)| !(c.null && c.text.is_empty()))
                .map(|(col, c)| (col.name.clone(), c.clone()))
                .collect();
        let pos = t.added.iter().position(|a| *a == r).unwrap_or(0);
        let mut seen = 0;
        for ch in t.changes.iter_mut() {
            if let Change::Insert { values: v } = ch {
                if seen == pos {
                    *v = values;
                    return;
                }
                seen += 1;
            }
        }
        t.changes.push(Change::Insert { values });
    }

    pub(super) fn add_row(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            return;
        };
        let t = &mut self.sessions[cur].results[k];
        if t.rs.source.is_none() {
            let why = if self.sessions[cur].read_only {
                "Read-only connection: the result cannot be edited."
            } else {
                "This result cannot be edited: it must be a plain SELECT of one table with a primary key."
            };
            ide.set_status(app, why);
            return;
        }
        let t = &mut self.sessions[cur].results[k];
        t.rs.rows
            .push(t.rs.columns.iter().map(|_| Cell::null()).collect());
        t.added.push(t.rs.rows.len() - 1);
        t.changes.push(Change::Insert { values: Vec::new() });
        self.fill_grid(app, cur, k);
        let g = self.sessions[cur].results[k].grid;
        let last = self.sessions[cur].results[k].order.len();
        app.with_taken_as::<StringGrid, _>(g, |app, grid| {
            grid.select(app, 1, last);
        });
        self.update_changes_bar(app);
        ide.set_status(app, "Type the new row's values in the grid, then Apply.");
    }

    pub(super) fn delete_row(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            return;
        };
        let t = &mut self.sessions[cur].results[k];
        let Some(source) = t.rs.source.clone() else {
            let why = if self.sessions[cur].read_only {
                "Read-only connection: the result cannot be edited."
            } else {
                "This result cannot be edited: it must be a plain SELECT of one table with a primary key."
            };
            ide.set_status(app, why);
            return;
        };
        let t = &mut self.sessions[cur].results[k];
        let row = app[t.grid].row();
        let Some(&r) = row.checked_sub(1).and_then(|i| t.order.get(i)) else {
            return;
        };
        if t.added.contains(&r) {
            ide.set_status(app, "Revert removes rows that were added.");
            return;
        }
        let current = edit::key_of(&t.rs, &source, r);
        let key: Vec<(String, Cell)> = match t.originals.iter().find(|(rr, _)| *rr == r) {
            Some((_, original)) => source
                .key
                .iter()
                .filter_map(|kc| {
                    t.rs.column_index(kc)
                        .map(|ci| (t.rs.columns[ci].name.clone(), original[ci].clone()))
                })
                .collect(),
            None => current,
        };
        // Edits of that row are moot now.
        t.changes
            .retain(|ch| !matches!(ch, Change::Update { key: kk, .. } if *kk == key));
        t.changes.push(Change::Delete { key });
        t.originals.retain(|(rr, _)| *rr != r);
        t.originals.iter_mut().for_each(|(rr, _)| {
            if *rr > r {
                *rr -= 1;
            }
        });
        t.rs.rows.remove(r);
        t.added.iter_mut().for_each(|a| {
            if *a > r {
                *a -= 1;
            }
        });
        self.fill_grid(app, cur, k);
        self.update_changes_bar(app);
    }

    pub(super) fn update_changes_bar(&mut self, app: &mut App) {
        let Some((panel, label)) = self.changes_bar else {
            return;
        };
        let n = self.active_result(app).map_or(0, |(c, k)| {
            self.sessions[c].results[k]
                .changes
                .iter()
                .filter(|ch| !matches!(ch, Change::Insert { values } if values.is_empty()))
                .count()
        });
        let pending_inserts = self
            .active_result(app)
            .map_or(0, |(c, k)| self.sessions[c].results[k].changes.len());
        app[panel].ctl.set_visible(pending_inserts > 0);
        app[label].set_caption(format!(
            "{n} pending change{} to the table (Apply writes them with UPDATE, INSERT and DELETE)",
            if n == 1 { "" } else { "s" }
        ));
    }

    pub(super) fn revert_changes(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            return;
        };
        let (sql, to) = {
            let t = &self.sessions[cur].results[k];
            (
                t.rs.sql.clone(),
                t.rs.rows.len().saturating_sub(t.added.len()).max(1),
            )
        };
        let page = self.page_size(ide).max(to);
        let Some(link) = self.sessions[cur].link.as_mut() else {
            return;
        };
        match link.run_wait(app, &sql, page, 0) {
            Ok(Outcome::Rows(fresh)) => {
                let t = &mut self.sessions[cur].results[k];
                let source = t.rs.source.clone();
                t.rs = fresh;
                t.rs.source = source;
                t.changes.clear();
                t.added.clear();
                t.originals.clear();
                self.fill_grid(app, cur, k);
            }
            _ => ide.set_status(app, "The result could not be read again."),
        }
        self.update_changes_bar(app);
    }

    /// The statements the changes of the result in front come to.
    pub fn pending_sql(&self, app: &App) -> Result<Vec<String>, String> {
        Ok(self
            .pending_statements(app)?
            .into_iter()
            .map(|(s, _)| s)
            .collect())
    }

    /// [`pending_sql`](Self::pending_sql) with, for each statement, whether it must change
    /// exactly one row.
    fn pending_statements(&self, app: &App) -> Result<Vec<(String, bool)>, String> {
        let (cur, k) = self.active_result(app).ok_or("there is no result")?;
        let t = &self.sessions[cur].results[k];
        let source = t.rs.source.clone().ok_or("this result cannot be edited")?;
        let engine = self.sessions[cur].engine;
        let changes: Vec<Change> = t
            .changes
            .iter()
            .filter(|ch| !matches!(ch, Change::Insert { values } if values.is_empty()))
            .cloned()
            .collect();
        edit::statements_with_kinds(
            &t.rs,
            &source,
            &changes,
            &|n: &str| engine.quote(n),
            engine.dialect(),
        )
    }

    pub(super) fn apply_changes(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            return;
        };
        let (statements, expect_one): (Vec<String>, Vec<bool>) = match self.pending_statements(app)
        {
            Ok(s) => s.into_iter().unzip(),
            Err(e) => {
                ide.set_status(app, format!("Cannot apply: {e}"));
                return;
            }
        };
        if statements.is_empty() {
            return;
        }
        // DB-06: the grid's writes meet the connection's read-only / confirm guard.
        let items: Vec<Item> = statements
            .iter()
            .map(|s| Item {
                sql: s.clone(),
                shown: s.clone(),
                start: 0,
                end: 0,
            })
            .collect();
        if !self.guard_items(ide, app, cur, &items) {
            return;
        }
        // Auto-commit: the changes are all or nothing; manual: they join the open transaction.
        let Some(link) = self.sessions[cur].link.as_mut() else {
            return;
        };
        let failed = link
            .run_unit_checked(app, &statements, &expect_one)
            .err()
            .map(|(i, e)| (statements[i].clone(), e));
        match failed {
            Some((s, e)) => {
                // Without a savepoint (ODBC) the statements before the failing one stay in the open
                // transaction: the message must not say nothing was written (DB-08).
                let tail = if e.contains("still in the open transaction") {
                    "The statements before it are still in the open transaction: Roll back to undo them."
                } else {
                    "Nothing was written."
                };
                self.say(
                    app,
                    cur,
                    format!("ERROR  {}\n    {e}\n    {tail}", one_line(&s, 80)),
                );
                ide.set_status(app, format!("The changes were not written: {e}"));
                self.select_tab_named(app, "Messages");
            }
            None => {
                let connection = self.sessions[cur].def.clone().unwrap_or_default();
                for s in &statements {
                    self.record(&connection, s, true, 0, None, None);
                }
                self.say(
                    app,
                    cur,
                    format!(
                        "Wrote {} statement{} to {}.",
                        statements.len(),
                        if statements.len() == 1 { "" } else { "s" },
                        self.sessions[cur].results[k]
                            .rs
                            .source
                            .as_ref()
                            .map_or(String::new(), |s| s.table.clone())
                    ),
                );
                self.revert_changes(ide, app);
                self.fill_history(app);
            }
        }
        self.update_controls(app);
    }

    // ---- copying, exporting, comparing ---------------------------------------------------------

    /// The rows selected in the grid of the result in front (indices into its rows); all when none is.
    fn selected_rows(&self, app: &App, cur: usize, k: usize) -> Vec<usize> {
        let t = &self.sessions[cur].results[k];
        let sel = app[t.grid].selection();
        let (a, b) = (sel.top.min(sel.bottom).max(1), sel.top.max(sel.bottom));
        (a..=b)
            .filter_map(|r| t.order.get(r - 1).copied())
            .collect()
    }

    pub(super) fn copy_as(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            ide.set_status(app, "There is no result to copy.");
            return;
        };
        let Some(partial) = self.fetch_all_or_partial(ide, app, cur, k, "Copy the Result") else {
            return;
        };
        let formats: Vec<Format> = Format::ALL
            .into_iter()
            .filter(|f| *f != Format::Xlsx)
            .collect();
        let items: Vec<String> = formats.iter().map(|f| f.caption().to_string()).collect();
        let Some(i) = super::super::super::code::quick_pick_dialog(
            app,
            "Copy the selected rows as",
            "Choose a format",
            items,
            false,
        ) else {
            return;
        };
        let rows = self.selected_rows(app, cur, k);
        let table = self.sessions[cur].results[k]
            .rs
            .source
            .as_ref()
            .map(|s| s.table.clone())
            .unwrap_or_default();
        // Text pasted into another program is not an opened spreadsheet file: no formula guard.
        match export::to_text_with(
            &self.sessions[cur].results[k].rs,
            Some(&rows),
            formats[i],
            &table,
            dialect_of(self.sessions[cur].engine),
            false,
        ) {
            Ok(text) => {
                app.set_clipboard_text(&text);
                ide.set_status(
                    app,
                    format!(
                        "{} row{} copied as {}{}.",
                        rows.len(),
                        if rows.len() == 1 { "" } else { "s" },
                        formats[i].caption(),
                        if partial {
                            " (more exist; not all were fetched)"
                        } else {
                            ""
                        }
                    ),
                );
            }
            Err(e) => ide.set_status(app, e),
        }
    }

    /// DB-15: a result with more rows than were fetched is exported or copied only after the
    /// user chose: fetch all rows first (`Some(true)`), take these (`Some(false)`), or cancel
    /// (`None`).  Whether the result is still partial after that.
    fn fetch_all_or_partial(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        cur: usize,
        k: usize,
        what: &str,
    ) -> Option<bool> {
        if !self.sessions[cur].results[k].rs.more {
            return Some(false);
        }
        let n = self.sessions[cur].results[k].rs.rows.len();
        let answer = app.message_dlg(
            what,
            &format!(
                "Only the first {n} rows are fetched.\n\nYes: fetch all rows first.\nNo: use these {n} rows.\nCancel: do nothing."
            ),
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
        );
        match answer {
            ModalResult::Yes => {
                const CAP: usize = 1_000_000;
                loop {
                    let before = self.sessions[cur].results[k].rs.rows.len();
                    if !self.sessions[cur].results[k].rs.more {
                        break;
                    }
                    if before >= CAP {
                        ide.set_status(app, "Stopped at 1 000 000 rows.");
                        break;
                    }
                    // `fetch_more` works on the result in front.
                    self.fetch_more(ide, app);
                    if self.sessions[cur].results[k].rs.rows.len() == before {
                        break;
                    }
                }
                Some(self.sessions[cur].results[k].rs.more)
            }
            ModalResult::No => Some(true),
            _ => None,
        }
    }

    pub(super) fn export(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            ide.set_status(app, "There is no result to export.");
            return;
        };
        let Some(partial) = self.fetch_all_or_partial(ide, app, cur, k, "Export the Result") else {
            return;
        };
        let me = ide.component_id();
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
        {
            let d = &mut app[dlg].dlg;
            d.title = "Export the Result".into();
            d.filter = Format::ALL
                .iter()
                .map(|f| format!("{} (*.{})|*.{}", f.caption(), f.extension(), f.extension()))
                .collect::<Vec<_>>()
                .join("|");
            d.default_ext = "csv".into();
            d.file_name = "result.csv".into();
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
        let filtered = !self.sessions[cur].results[k].filter.is_empty();
        match self.export_to(app, cur, k, &file) {
            Ok(n) => ide.set_status(app, export_status(n, partial, filtered, &file)),
            Err(e) => ide.set_status(app, format!("Could not export: {e}")),
        }
    }

    /// Writes the result `k` of session `cur` to `file` (its format by the extension); the rows written.
    pub fn export_to(
        &mut self,
        app: &mut App,
        cur: usize,
        k: usize,
        file: &Path,
    ) -> Result<usize, String> {
        let t = &self.sessions[cur].results[k];
        let table =
            t.rs.source
                .as_ref()
                .map(|s| s.table.clone())
                .unwrap_or_default();
        // The rows as shown (sorted and filtered).
        let _ = app;
        export::to_file(
            &t.rs,
            Some(&t.order),
            file,
            None,
            &table,
            dialect_of(self.sessions[cur].engine),
        )?;
        Ok(t.order.len())
    }

    pub(super) fn mark_result(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            ide.set_status(app, "There is no result to mark.");
            return;
        };
        let rs = self.sessions[cur].results[k].rs.clone();
        self.sessions[cur].marked = Some(rs);
        ide.set_status(
            app,
            "The result is marked: show another and choose Compare the Result with the Marked One.",
        );
    }

    pub(super) fn compare_results(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((cur, k)) = self.active_result(app) else {
            ide.set_status(app, "There is no result to compare.");
            return;
        };
        let Some(left) = self.sessions[cur].marked.clone() else {
            ide.set_status(
                app,
                "Mark a result first (SQL: Mark the Result for Comparing).",
            );
            return;
        };
        let right = self.sessions[cur].results[k].rs.clone();
        let key: Vec<String> = right
            .source
            .as_ref()
            .map(|s| s.key.clone())
            .or_else(|| left.source.as_ref().map(|s| s.key.clone()))
            .unwrap_or_default();
        let d = result::compare(&left, &right, &key);
        let by = if key.is_empty() {
            "by row position".to_string()
        } else {
            format!("by {}", key.join(", "))
        };
        self.say(app, cur, format!("Comparison ({by}): {}", d.summary()));
        // The differences as a result of their own.
        let mut columns = vec![Column {
            name: "Difference".into(),
            kind: ColKind::Text,
        }];
        columns.extend(right.columns.iter().cloned());
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        for &i in &d.only_left {
            let mut r = vec![Cell::text("only in the marked result")];
            r.extend(right.columns.iter().map(|c| {
                left.column_index(&c.name)
                    .map_or_else(Cell::null, |ci| left.rows[i][ci].clone())
            }));
            rows.push(r);
        }
        for &j in &d.only_right {
            let mut r = vec![Cell::text("only in this result")];
            r.extend(right.rows[j].iter().cloned());
            rows.push(r);
        }
        for (i, j, cols) in &d.changed {
            let mut r = vec![Cell::text(format!("changed: {}", cols.join(", ")))];
            r.extend(right.rows[*j].iter().cloned());
            let _ = i;
            rows.push(r);
        }
        let diff = ResultSet {
            columns,
            rows,
            ..Default::default()
        };
        self.add_result_tab(app, cur, diff, true);
        let n = self.sessions[cur].results.len() - 1;
        let sheet = self.sessions[cur].results[n].sheet;
        app[sheet].set_caption("Comparison");
        ide.set_status(app, d.summary());
    }

    /// The table the editor reads from the Database Explorer's selection, for "Open SQL Editor" and "SELECT top".
    pub(super) fn open_on_selected(&mut self, ide: &mut Ide, app: &mut App, select: bool) {
        let item = ide
            .feature::<DbExplorerFeature>()
            .and_then(|f| f.selected_item(app));
        let Some(item) = item else {
            ide.set_status(
                app,
                "Select a connection or a table in the Database Explorer first.",
            );
            return;
        };
        let name = item.connection().to_string();
        self.fill_combo(ide, app);
        let Some(path) = self.new_script(ide, app, Some(&name)) else {
            return;
        };
        if select && let crate::designer::ide::features::dbexplorer::DbItem::Table(_, table) = &item
        {
            let engine = ide
                .feature::<DbExplorerFeature>()
                .and_then(|f| f.definition(&name))
                .and_then(|d| d.engine_kind())
                .unwrap_or(DbEngine::Sqlite);
            let sql = format!("SELECT *\nFROM {}\nLIMIT 100;\n", engine.quote_table(table));
            if let Some(i) = ide.doc_index(&path) {
                let editor = ide.docs[i].editor;
                app[editor].set_text(&sql);
            }
            self.show_script(ide, app, &path);
            self.run_command(ide, app, true);
        } else {
            self.show_script(ide, app, &path);
        }
    }
}

/// DB-15: the status line after an export: says when the file holds only the fetched page or
/// only the rows the grid filter lets through.
fn export_status(n: usize, partial: bool, filtered: bool, file: &Path) -> String {
    format!(
        "Exported {n}{} rows{} to {}.",
        if filtered { " filtered" } else { "" },
        if partial {
            " (more exist; not all were fetched)"
        } else {
            ""
        },
        file.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // DB-15
    fn exporting_a_partial_result_says_so() {
        let f = Path::new("r.csv");
        assert_eq!(
            export_status(2, false, false, f),
            "Exported 2 rows to r.csv."
        );
        assert!(export_status(2, true, false, f).contains("more exist; not all were fetched"));
        assert!(export_status(2, false, true, f).contains("2 filtered rows"));
    }
}
