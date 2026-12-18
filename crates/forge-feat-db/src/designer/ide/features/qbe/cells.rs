//! The cells of the query builder's grid that complete while typing: Field, Alias, Criteria, Or
//! and Having.  A cell opens a one-line SQL editor over itself (the code editor's own completion
//! popup, so it groups, ranks, documents and takes Tab/Enter/Esc like the script editor does);
//! Enter, Tab or leaving it hands the text to the grid ([`QbeFeature::grid_edited`]), Esc drops it.
//! What is offered comes from [`crate::sqltools::qbe_cells`].  The values of a column are read in
//! the background on a connection of their own and kept per column.

use std::collections::HashMap;

use super::*;
use crate::designer::ide::features::sqleditor::aids::entry_kind;
use crate::sqltools::qbe_cells::{self as cells, BoxInfo, CellCtx, CellKind, FieldInfo, Values};
use ccl::extra::codeedit::CompletionEntry;

/// How many rows of popup the overlay makes room for (the code editor shows twelve).
const POPUP_ROWS: i32 = 14;

/// The cell editor being shown.
pub(super) struct CellEdit {
    pub code: Handle<CodeEdit>,
    pub col: usize,
    pub row: usize,
    pub kind: CellKind,
    /// The text was filled by us (its change is not typing).
    filling: bool,
    /// The collapsed height (one row).
    row_h: i32,
    /// The right edge the open list may reach (form coordinates).
    right: i32,
    /// The popup has been made room for.
    grown: bool,
    /// The column whose values the list is waiting for.
    waiting: Option<(String, String)>,
    /// The text changed by typing at this time (the list is asked a moment later).
    typed: bool,
}

/// A column's most common values with how often each occurs.
type ValueCounts = Vec<(String, u64)>;

/// What was read of the values of columns.
#[derive(Default)]
pub(super) struct ValueFetch {
    cache: HashMap<(String, String), Option<ValueCounts>>,
    queue: Vec<(String, String)>,
    running: Option<(String, String)>,
    session: Option<SqlSession>,
    /// Opening the connection failed once: no more tries.
    failed: bool,
}

impl ValueFetch {
    pub fn cached(&self, table: &str, column: &str) -> Values {
        match self.cache.get(&(table.to_string(), column.to_string())) {
            Some(Some(v)) => Values::Ready(v.clone()),
            Some(None) => Values::None,
            None => Values::Loading,
        }
    }

    pub fn is_idle(&self) -> bool {
        self.running.is_none() && self.queue.is_empty()
    }
}

/// The kind of the cell at (`col`, `row`), when it completes.
pub fn cell_kind(col: usize, n_crit: usize) -> Option<CellKind> {
    match col {
        QbeFeature::COL_FIELD => Some(CellKind::Field),
        QbeFeature::COL_ALIAS => Some(CellKind::Alias),
        c if (QbeFeature::COL_CRITERIA..QbeFeature::COL_CRITERIA + n_crit).contains(&c) => {
            Some(CellKind::Criteria)
        }
        c if c == QbeFeature::COL_CRITERIA + n_crit => Some(CellKind::Having),
        _ => None,
    }
}

/// The entries of the code editor for the engine's items (kept in the engine's order).
pub fn entries_of(items: &[crate::sqltools::complete::CompletionItem]) -> Vec<CompletionEntry> {
    items
        .iter()
        .enumerate()
        .map(|(n, it)| {
            let (insert, snippet) = match it.caret {
                Some(c) if c <= it.insert_text.len() && it.insert_text.is_char_boundary(c) => {
                    let esc = |s: &str| {
                        s.replace('\\', "\\\\")
                            .replace('$', "\\$")
                            .replace('}', "\\}")
                    };
                    (
                        format!(
                            "{}$0{}",
                            esc(&it.insert_text[..c]),
                            esc(&it.insert_text[c..])
                        ),
                        true,
                    )
                }
                _ => (it.insert_text.clone(), false),
            };
            CompletionEntry {
                label: it.label.clone(),
                kind: entry_kind(it.kind),
                detail: (!it.detail.is_empty()).then(|| it.detail.clone()),
                documentation: (!it.doc.is_empty()).then(|| it.doc.clone()),
                insert_text: insert,
                is_snippet: snippet,
                sort_text: Some(it.sort_key.clone()),
                tag: n,
                ..Default::default()
            }
        })
        .collect()
}

impl QbeFeature {
    /// What cell completion knows of builder `i`'s query, and the completion for `kind` at `caret`
    /// of `text` in the row `row` of the grid.  Also the column whose values are wanted.
    pub fn complete_in_cell(
        &self,
        app: &App,
        i: usize,
        kind: CellKind,
        row: usize,
        text: &str,
        caret: usize,
    ) -> (
        crate::sqltools::complete::Completion,
        Option<(String, String)>,
    ) {
        let b = &self.builders[i];
        let q = &b.query;
        let mut ctx = CellCtx::new(&b.schema, q.dialect);
        for t in &q.tables {
            let alias = q.alias_of(t.id);
            let (table, columns) = match &t.source {
                Source::Table(name) => match b.schema.table(name) {
                    Some(info) => (Some(info.qualified_name()), vec![]),
                    None => (
                        None,
                        b.cte_columns(name)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|c| (c, String::new()))
                            .collect(),
                    ),
                },
                Source::Query(sub) => (
                    None,
                    output_names(sub)
                        .into_iter()
                        .map(|c| (c, String::new()))
                        .collect(),
                ),
            };
            ctx.boxes.push(BoxInfo {
                alias,
                table,
                columns,
            });
        }
        ctx.field_count = q.fields.len().max(1);
        ctx.params = parameters_in(&app[b.sql].text());
        if let Some(f) = row.checked_sub(1).and_then(|r| q.fields.get(r)) {
            ctx.field = Some(FieldInfo {
                box_index: f
                    .table
                    .and_then(|id| q.tables.iter().position(|t| t.id == id)),
                column: f.column.clone(),
                aggregate: if f.aggregate == Aggregate::None {
                    String::new()
                } else {
                    f.aggregate.apply("{}")
                },
            });
        }
        let wanted = cells::wanted_values(kind, &ctx);
        if let Some((t, c)) = &wanted {
            ctx.values = b.vals.cached(t, c);
        }
        (cells::complete_cell(kind, text, caret, &ctx), wanted)
    }

    /// Starts the editor over cell (`col`, `row`): `initial` is the first character typed (the text
    /// is replaced by it), or none (the cell's text, all selected).  `list`: the list opens at once.
    pub fn start_cell(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        (col, row): (usize, usize),
        initial: Option<char>,
        list: bool,
    ) {
        if row == 0 || self.builders[i].cell.is_some() {
            return;
        }
        let n_crit = self.criteria_columns(i);
        let Some(kind) = cell_kind(col, n_crit) else {
            return;
        };
        let grid = self.builders[i].grid;
        let rect = app[grid].cell_rect(col, row);
        if rect.width() <= 0 || rect.height() <= 0 {
            return;
        }
        // The editor goes on the widest control above the grid that can be reached (the IDE itself is
        // out of the registry while a feature runs), so that its list can reach over the panes around.
        let mut top = grid.id();
        while let Some(p) = app.control(top).and_then(|c| c.ctl().parent()) {
            if app.control(p).is_none() {
                break;
            }
            top = p;
        }
        let form = top;
        let base = app.client_to_form(top, Point::new(0, 0));
        let origin = app[grid].client_origin();
        let at = app.client_to_form(
            grid.id(),
            Point::new(rect.left + origin.x, rect.top + origin.y),
        );
        let at = Point::new(at.x - base.x, at.y - base.y);
        let top_w = app.control(top).map_or(0, |c| c.ctl().width());
        let me = ide.component_id();
        let text = app[grid].cell(col, row).to_string();
        let code = app.create_control::<CodeEdit>(Some(me), form);
        let row_h = rect.height() + 2;
        let font = app[grid].ctl.font().clone();
        {
            let c = &mut app[code];
            c.set_language(CodeLanguage::Sql);
            c.set_show_line_numbers(false);
            c.set_word_wrap(false);
            c.set_completion_triggers(vec!['.', ':']);
            c.set_completion_keep_order(true);
            c.ctl_mut().set_font(font);
            c.ctl_mut().set_accessible_name(match kind {
                CellKind::Field => {
                    "Field cell editor: a column or an expression; Ctrl+Space lists the choices"
                }
                CellKind::Alias => "Alias cell editor",
                CellKind::Criteria => {
                    "Criteria cell editor: a condition on the field; Ctrl+Space lists the choices"
                }
                CellKind::Having => "Having cell editor: a condition on the total",
                _ => "Cell editor",
            });
            c.ctl_mut()
                .set_bounds(at.x - 1, at.y - 1, rect.width().max(180) + 2, row_h);
            c.ctl_mut().set_hint("Type; Tab or Enter accepts the highlighted entry; Ctrl+Space lists the choices; Esc closes");
            c.ctl_mut().set_show_hint(true);
        }
        app.set_parent(code.id(), Some(form));
        let page = self.builders[i].page.id();
        let mut edit = CellEdit {
            code,
            col,
            row,
            kind,
            filling: true,
            row_h,
            right: top_w,
            grown: false,
            waiting: None,
            typed: false,
        };
        match initial {
            Some(ch) => app[code].set_text(&ch.to_string()),
            None => app[code].set_text(&text),
        }
        let end = {
            let n = app[code].line_len(0);
            TextPos::new(0, n)
        };
        match initial {
            Some(_) => app[code].set_caret(end, false),
            None => app[code].set_selections(&[(TextPos::new(0, 0), end)]),
        }
        edit.filling = false;
        edit.typed = initial.is_some();
        self.builders[i].cell = Some(edit);
        self.wire_cell(app, me, code, page);
        // (The IDE is out of the registry now: the focus moves when it is back.)
        app.defer_until_back(code.id(), move |app| {
            app.set_focus(code.id());
        });
        if list || initial.is_some() {
            self.cell_complete(ide, app, i, list);
        }
    }

    fn wire_cell(
        &mut self,
        app: &mut App,
        me: ComponentId,
        code: Handle<CodeEdit>,
        page: ComponentId,
    ) {
        let id = code.id();
        // Keys: Enter and Tab hand the text over when no list is open; Esc drops it.
        app[code]
            .ctl_mut()
            .on_key_down
            .add(move |app, sender, a: &mut KeyArgs| {
                let Some(key) = a.key else { return };
                // (The editor is out of the registry while its own event runs: ask the sender.)
                let listed = sender
                    .as_any()
                    .downcast_ref::<CodeEdit>()
                    .is_some_and(|c| c.completion_visible());
                let shift = a.shift.contains(ShiftKey::Shift);
                let (commit, advance) = match key {
                    VirtualKey::RETURN if !listed => (true, (0, 1)),
                    VirtualKey::TAB if !listed => (true, (if shift { -1 } else { 1 }, 0)),
                    VirtualKey::ESCAPE if !listed => (false, (0, 0)),
                    _ => return,
                };
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                        if let Some(i) = f.index_of(page) {
                            f.finish_cell(ide, app, i, commit, advance);
                        }
                    });
                });
            });
        app[code].on_completion_request.set(move |app, sender, a| {
            let (sid, manual) = (sender.base().id(), a.manual);
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let Some(i) = f.index_of(page) {
                        f.cell_complete(ide, app, i, manual);
                    }
                });
            });
        });
        // An entry that was just accepted changed the text: that change must not open the list again.
        let accepted = std::rc::Rc::new(std::cell::Cell::new(false));
        {
            let accepted = accepted.clone();
            app[code]
                .on_completion_accepted
                .set(move |_, _, _| accepted.set(true));
        }
        app[code].on_change.add(move |app, sender, _| {
            let sid = sender.base().id();
            let accepted = accepted.clone();
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    let Some(i) = f.index_of(page) else { return };
                    let Some(c) = &mut f.builders[i].cell else {
                        return;
                    };
                    if c.code.id() != id || c.filling {
                        return;
                    }
                    if accepted.replace(false) {
                        return;
                    }
                    f.cell_complete(ide, app, i, false);
                });
            });
        });
        // Leaving the cell keeps what was typed.
        app[code].ctl_mut().on_exit.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<QbeFeature, _>(app, me, |f, ide, app| {
                    if let Some(i) = f.index_of(page)
                        && f.builders[i]
                            .cell
                            .as_ref()
                            .is_some_and(|c| c.code.id() == id)
                    {
                        f.finish_cell(ide, app, i, true, (0, 0));
                    }
                });
            });
        });
    }

    /// Asks the engine and shows the list (`manual`: also an empty word completes).
    pub fn cell_complete(&mut self, ide: &mut Ide, app: &mut App, i: usize, manual: bool) {
        let Some((code, kind, row)) = self.builders[i]
            .cell
            .as_ref()
            .map(|c| (c.code, c.kind, c.row))
        else {
            return;
        };
        let text = app[code].text();
        let line = text.lines().next().unwrap_or("").to_string();
        let caret = app[code].caret();
        let off = line
            .char_indices()
            .nth(caret.col)
            .map_or(line.len(), |(b, _)| b);
        // While typing, the list opens after a word character, a dot or a colon; not after a blank
        // or an operator (Ctrl+Space asks for it there).
        let before = line[..off].chars().next_back();
        let typing_ok = before
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '\'' | '$'))
            || (line.is_empty() && kind != CellKind::Alias);
        if !manual && !typing_ok {
            app[code].hide_completions();
            self.shrink_cell(app, i);
            return;
        }
        let (comp, wanted) = self.complete_in_cell(app, i, kind, row, &line, off);
        if let Some((t, c)) = &wanted {
            self.want_values(ide, app, i, t, c);
        }
        let loading = wanted
            .filter(|(t, col)| matches!(self.builders[i].vals.cached(t, col), Values::Loading));
        if let Some(c) = &mut self.builders[i].cell {
            c.waiting = loading;
        }
        if comp.items.is_empty() {
            app[code].hide_completions();
            self.shrink_cell(app, i);
            return;
        }
        let start_col = line[..comp.replace.start.min(line.len())].chars().count();
        self.grow_cell(app, i);
        app[code].show_completions(TextPos::new(0, start_col), entries_of(&comp.items));
    }

    fn grow_cell(&mut self, app: &mut App, i: usize) {
        let Some(c) = &mut self.builders[i].cell else {
            return;
        };
        if c.grown {
            return;
        }
        c.grown = true;
        let lh = app.metrics().text_height(app[c.code].ctl.font()) + 4;
        let b = app[c.code].ctl.bounds();
        let w = 640.min(c.right - b.left).max(b.width());
        let h = c.row_h + POPUP_ROWS * lh + 12;
        app[c.code].ctl_mut().set_bounds(b.left, b.top, w, h);
    }

    fn shrink_cell(&mut self, app: &mut App, i: usize) {
        let grid = self.builders[i].grid;
        let Some(c) = &mut self.builders[i].cell else {
            return;
        };
        if !c.grown {
            return;
        }
        c.grown = false;
        let (code, row_h, col, row) = (c.code, c.row_h, c.col, c.row);
        let b = app[code].ctl.bounds();
        let w = app[grid].cell_rect(col, row).width().max(180) + 2;
        app[code].ctl_mut().set_bounds(b.left, b.top, w, row_h);
    }

    /// Ends the cell editor: the text goes to the grid (`commit`), then the selection moves by
    /// `advance` cells.
    pub fn finish_cell(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        commit: bool,
        advance: (i32, i32),
    ) {
        let Some(c) = self.builders[i].cell.take() else {
            return;
        };
        let text = app[c.code]
            .text()
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let old = app[self.builders[i].grid].cell(c.col, c.row).to_string();
        app.destroy(c.code);
        let grid = self.builders[i].grid;
        app.defer_until_back(grid.id(), move |app| {
            app.set_focus(grid.id());
        });
        if commit && text != old.trim() {
            self.grid_edited(ide, app, i, c.col, c.row, &text);
        }
        if advance != (0, 0) {
            let g = &app[grid];
            let nc = (c.col as i32 + advance.0).clamp(0, g.col_count() as i32 - 1) as usize;
            let nr = (c.row as i32 + advance.1).clamp(1, g.row_count() as i32 - 1) as usize;
            app.with_taken_as::<StringGrid, _>(grid.id(), |app, g| g.select(app, nc, nr));
        }
    }

    pub(super) fn drop_cell(&mut self, app: &mut App, i: usize) {
        if let Some(c) = self.builders[i].cell.take()
            && app.exists(c.code.id())
        {
            app.destroy(c.code);
        }
    }

    // ---- the values of a column ----------------------------------------------------------------

    /// Asks for the most frequent values of `table`.`column`, once.
    pub fn want_values(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        table: &str,
        column: &str,
    ) {
        let key = (table.to_string(), column.to_string());
        let v = &mut self.builders[i].vals;
        if v.cache.contains_key(&key)
            || v.queue.contains(&key)
            || v.running.as_ref() == Some(&key)
            || v.failed
        {
            return;
        }
        v.queue.push(key);
        self.pump_values(ide, app, i);
    }

    /// Starts the next read, or collects the finished one.
    pub fn pump_values(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        if self.builders[i].vals.is_idle() {
            return;
        }
        if let Some(key) = self.builders[i].vals.running.clone() {
            let Some(r) = self.builders[i]
                .vals
                .session
                .as_mut()
                .and_then(SqlSession::poll)
            else {
                return;
            };
            self.builders[i].vals.running = None;
            let rows = match r {
                Ok(Outcome::Rows(rs)) => Some(
                    rs.rows
                        .iter()
                        .map(|row| {
                            (
                                row.first().map(|c| c.text.clone()).unwrap_or_default(),
                                row.get(1)
                                    .and_then(|c| c.text.trim().parse::<u64>().ok())
                                    .unwrap_or(0),
                            )
                        })
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            };
            self.builders[i].vals.cache.insert(key.clone(), rows);
            // A list that waited for them is made again.
            let waiting = self.builders[i]
                .cell
                .as_ref()
                .is_some_and(|c| c.waiting.as_ref() == Some(&key));
            if waiting {
                self.cell_complete(ide, app, i, true);
            }
        }
        if self.builders[i].vals.running.is_some() || self.builders[i].vals.queue.is_empty() {
            return;
        }
        // Another connection: the Run's session may be busy.
        if self.builders[i].vals.session.is_none() {
            if self.builders[i].session_conn.is_none() && self.open_session(ide, app, i).is_err() {
                self.builders[i].vals.failed = true;
                self.builders[i].vals.queue.clear();
                return;
            }
            let (conn, engine) = (
                self.builders[i].session_conn,
                self.builders[i].session.as_ref().map(SqlSession::engine),
            );
            match (conn, engine)
                .try_into_pair()
                .and_then(|(c, e)| SqlSession::new(app, c, e, false).ok())
            {
                Some(s) => self.builders[i].vals.session = Some(s),
                None => {
                    self.builders[i].vals.failed = true;
                    self.builders[i].vals.queue.clear();
                    return;
                }
            }
        }
        let key = self.builders[i].vals.queue.remove(0);
        let d = self.builders[i].query.dialect;
        let (t, c) = (
            key.0
                .split('.')
                .map(|p| d.quote_ident(p, false))
                .collect::<Vec<_>>()
                .join("."),
            d.quote_ident(&key.1, false),
        );
        let sql = format!(
            "SELECT {c}, COUNT(*) FROM {t} WHERE {c} IS NOT NULL GROUP BY {c} ORDER BY 2 DESC, 1 LIMIT 50"
        );
        let started = self.builders[i]
            .vals
            .session
            .as_mut()
            .map(|s| s.start(&sql, 50, 0));
        match started {
            Some(Ok(())) => self.builders[i].vals.running = Some(key),
            _ => {
                self.builders[i].vals.cache.insert(key, None);
            }
        }
    }

    /// The cell editor over the grid, while one is open.
    pub fn cell_editor(&self, i: usize) -> Option<Handle<CodeEdit>> {
        self.builders[i].cell.as_ref().map(|c| c.code)
    }

    /// Waits (at most about five seconds) for the values being read: for tests and scripts.
    pub fn wait_values(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        for _ in 0..500 {
            self.pump_values(ide, app, i);
            if self.builders[i].vals.is_idle() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// On idle: the values that arrived, a list that has to follow the text.
    pub(super) fn cell_tick(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        self.pump_values(ide, app, i);
        let Some((code, grown)) = self.builders[i].cell.as_ref().map(|c| (c.code, c.grown)) else {
            return;
        };
        if !app.exists(code.id()) {
            self.builders[i].cell = None;
            return;
        }
        if grown && !app[code].completion_visible() {
            self.shrink_cell(app, i);
        }
    }
}

trait TryIntoPair<A, B> {
    fn try_into_pair(self) -> Option<(A, B)>;
}

impl<A, B> TryIntoPair<A, B> for (Option<A>, Option<B>) {
    fn try_into_pair(self) -> Option<(A, B)> {
        Some((self.0?, self.1?))
    }
}
