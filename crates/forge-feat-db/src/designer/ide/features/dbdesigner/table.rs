//! The table designer: one table as a form with tabs for its columns, indexes, foreign keys
//! and checks, and the DDL that would make the changes shown live.  A table read from the
//! database remembers what it was, so the script is an `ALTER`, not a drop and create; a new
//! table makes a `CREATE`.  Every edit can be undone before anything is applied.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::comctrls::{PageControl, TabSheet};
use ccl::component::ComponentId;
use ccl::grids::{CheckboxToggledArgs, SetEditTextArgs, StringGrid};
use ccl::stdctrls::{Edit, Label, Memo};
use ccl::types::*;

use super::script::{self, Choice};
use super::ui::{self, Col};
use crate::designer::dbmodule::ConnectionSpec;
use crate::sqltools::ddl::{
    self, Change, CheckDef, ColumnDef, ForeignKeyDef, IndexDef, Match, Script, TableDef,
    TriggerDef, apply, diff_table,
};
use crate::sqltools::dialect::Dialect;

const ACTIONS: &[&str] = &[
    "NO ACTION",
    "CASCADE",
    "SET NULL",
    "SET DEFAULT",
    "RESTRICT",
];

/// What the designer edits and what it knows around it.
pub struct DesignerModel {
    pub dialect: Dialect,
    /// The connection's name, for the titles.
    pub db_name: String,
    /// The table as the database has it; `None` for a new table.
    pub base: Option<TableDef>,
    pub work: TableDef,
    /// The database's other tables (what foreign keys can refer to).
    pub others: Vec<TableDef>,
    /// The triggers of the table: a rebuild drops them with the table, so the script writes them again.
    pub triggers: Vec<TriggerDef>,
    undo: Vec<TableDef>,
}

impl DesignerModel {
    pub fn new(
        dialect: Dialect,
        db_name: &str,
        base: Option<TableDef>,
        others: Vec<TableDef>,
    ) -> DesignerModel {
        let work = base.clone().unwrap_or_else(|| fresh_table(dialect));
        DesignerModel {
            dialect,
            db_name: db_name.into(),
            base,
            work,
            others,
            triggers: Vec::new(),
            undo: Vec::new(),
        }
    }

    /// The model, told which triggers the table has.
    pub fn with_triggers(mut self, triggers: Vec<TriggerDef>) -> DesignerModel {
        self.triggers = triggers;
        self
    }

    /// Changes the table, keeping the state before for [`undo`](Self::undo).
    pub fn edit(&mut self, f: impl FnOnce(&mut TableDef)) {
        self.undo.push(self.work.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        f(&mut self.work);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(t) => {
                self.work = t;
                true
            }
            None => false,
        }
    }

    /// Back to the table as read (or an empty new one).
    pub fn revert(&mut self) {
        let start = self
            .base
            .clone()
            .unwrap_or_else(|| fresh_table(self.dialect));
        if self.work != start {
            let again = start;
            self.edit(|t| *t = again);
        }
    }

    pub fn changes(&self) -> Vec<Change> {
        match &self.base {
            Some(b) => diff_table(b, &self.work, Match::ByOriginal),
            None => vec![Change::CreateTable(self.work.clone())],
        }
    }

    /// The script for the changes (empty when there are none).
    pub fn script(&self) -> Script {
        let base: Vec<TableDef> = self
            .base
            .iter()
            .cloned()
            .chain(self.others.iter().cloned())
            .collect();
        let changes = self.changes();
        // A rebuild (SQLite, DuckDB) drops the triggers with the table: the script writes them
        // again (the triggers of this table only; SQL-24).
        ddl::script_with(self.dialect, &base, &changes, Some(&self.triggers))
    }

    /// What must be fixed before the script can run.
    pub fn problems(&self) -> Vec<String> {
        let t = &self.work;
        let mut out = Vec::new();
        if t.name.trim().is_empty() {
            out.push("The table needs a name.".to_string());
        }
        if self.base.is_none()
            && self
                .others
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(&t.name))
        {
            out.push(format!("There is a table {} already.", t.name));
        }
        if let Some(b) = &self.base
            && !b.name.eq_ignore_ascii_case(&t.name)
            && self
                .others
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(&t.name))
        {
            out.push(format!("There is a table {} already.", t.name));
        }
        if t.columns.is_empty() {
            out.push("The table needs a column.".to_string());
        }
        for (i, c) in t.columns.iter().enumerate() {
            if c.name.trim().is_empty() {
                out.push(format!("Column {} needs a name.", i + 1));
            } else if t
                .columns
                .iter()
                .take(i)
                .any(|o| o.name.eq_ignore_ascii_case(&c.name))
            {
                out.push(format!("Column {} is there twice.", c.name));
            }
            if c.data_type.trim().is_empty() {
                out.push(format!("Column {} needs a type.", c.name));
            }
            if c.auto_increment
                && self.dialect == Dialect::Sqlite
                && !(t.primary_key.len() == 1 && t.primary_key[0].eq_ignore_ascii_case(&c.name))
            {
                out.push(format!(
                    "SQLite's auto-increment column {} must be the whole primary key.",
                    c.name
                ));
            }
        }
        let has = |n: &str| t.column(n).is_some();
        for (i, ix) in t.indexes.iter().enumerate() {
            if ix.columns.is_empty() {
                out.push(format!("Index {} has no columns.", i + 1));
            }
            for c in ix
                .columns
                .iter()
                .filter(|c| ddl::is_plain_name(c) && !has(c))
            {
                out.push(format!(
                    "Index {} names a column that is not there: {c}.",
                    i + 1
                ));
            }
        }
        for (i, f) in t.foreign_keys.iter().enumerate() {
            if f.columns.is_empty() || f.ref_table.trim().is_empty() || f.ref_columns.is_empty() {
                out.push(format!(
                    "Foreign key {} needs columns, a table and its columns.",
                    i + 1
                ));
                continue;
            }
            if f.columns.len() != f.ref_columns.len() {
                out.push(format!(
                    "Foreign key {} has {} column(s) and refers to {}.",
                    i + 1,
                    f.columns.len(),
                    f.ref_columns.len()
                ));
            }
            for c in f.columns.iter().filter(|c| !has(c)) {
                out.push(format!(
                    "Foreign key {} names a column that is not there: {c}.",
                    i + 1
                ));
            }
            let target: Option<&TableDef> = if f.ref_table.eq_ignore_ascii_case(&t.name) {
                Some(t)
            } else {
                self.others
                    .iter()
                    .find(|o| o.name.eq_ignore_ascii_case(&f.ref_table))
            };
            match target {
                None => out.push(format!(
                    "Foreign key {} refers to {}, which is not a table of this database.",
                    i + 1,
                    f.ref_table
                )),
                Some(r) => {
                    for c in f.ref_columns.iter().filter(|c| r.column(c).is_none()) {
                        out.push(format!(
                            "Foreign key {}: {} has no column {c}.",
                            i + 1,
                            r.name
                        ));
                    }
                }
            }
        }
        for (i, c) in t.checks.iter().enumerate() {
            if c.expr.trim().is_empty() {
                out.push(format!("Check {} has no condition.", i + 1));
            }
        }
        out
    }

    // ---- the columns ----------------------------------------------------------------------

    pub fn add_column(&mut self) {
        self.edit(|t| {
            let mut n = t.columns.len() + 1;
            while t
                .columns
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(&format!("column{n}")))
            {
                n += 1;
            }
            let ty = if t.columns.is_empty() {
                "integer"
            } else {
                "text"
            };
            t.columns.push(ColumnDef::new(&format!("column{n}"), ty));
        });
    }

    pub fn delete_column(&mut self, i: usize) {
        if i >= self.work.columns.len() {
            return;
        }
        self.edit(|t| {
            let c = t.columns.remove(i);
            t.primary_key.retain(|k| !k.eq_ignore_ascii_case(&c.name));
            for ix in &mut t.indexes {
                ix.columns.retain(|k| !k.eq_ignore_ascii_case(&c.name));
            }
            t.indexes.retain(|ix| !ix.columns.is_empty());
            t.foreign_keys
                .retain(|f| !f.columns.iter().any(|k| k.eq_ignore_ascii_case(&c.name)));
        });
    }

    pub fn move_column(&mut self, i: usize, up: bool) -> Option<usize> {
        let to = if up { i.checked_sub(1)? } else { i + 1 };
        if i >= self.work.columns.len() || to >= self.work.columns.len() {
            return None;
        }
        self.edit(|t| t.columns.swap(i, to));
        Some(to)
    }

    /// Sets a text field of column `i`: 0 name, 1 type, 5 default, 6 comment.
    pub fn set_column_text(&mut self, i: usize, field: usize, value: &str) {
        if i >= self.work.columns.len() {
            return;
        }
        let v = value.trim().to_string();
        self.edit(|t| match field {
            0 => {
                let old = t.columns[i].name.clone();
                if !v.is_empty() && !old.eq_ignore_ascii_case(&v) {
                    // The references follow the rename.
                    let table = t.qualified();
                    apply(
                        t,
                        &Change::RenameColumn {
                            table,
                            from: old,
                            to: v.clone(),
                        },
                    );
                } else {
                    t.columns[i].name = v.clone();
                }
            }
            1 => t.columns[i].data_type = v.clone(),
            5 => t.columns[i].default = if v.is_empty() { None } else { Some(v.clone()) },
            6 => t.columns[i].comment = v.clone(),
            _ => {}
        });
    }

    /// Sets a flag of column `i`: 2 not null, 3 primary key, 4 auto-increment.
    pub fn set_column_flag(&mut self, i: usize, field: usize, on: bool) {
        if i >= self.work.columns.len() {
            return;
        }
        self.edit(|t| match field {
            2 => t.columns[i].nullable = !on,
            3 => {
                let name = t.columns[i].name.clone();
                t.primary_key.retain(|k| !k.eq_ignore_ascii_case(&name));
                if on {
                    t.primary_key.push(name);
                    t.columns[i].nullable = false;
                }
                // Key order follows the column order.
                let order: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
                t.primary_key.sort_by_key(|k| {
                    order
                        .iter()
                        .position(|c| c.eq_ignore_ascii_case(k))
                        .unwrap_or(usize::MAX)
                });
            }
            4 => t.columns[i].auto_increment = on,
            _ => {}
        });
    }

    // ---- indexes, keys, checks -------------------------------------------------------------

    pub fn add_index(&mut self) {
        self.edit(|t| t.indexes.push(IndexDef::default()));
    }

    pub fn set_index(&mut self, i: usize, field: usize, value: &str, on: bool) {
        if i >= self.work.indexes.len() {
            return;
        }
        self.edit(|t| match field {
            0 => t.indexes[i].name = value.trim().to_string(),
            1 => {
                let (columns, options) = crate::sqltools::objects::parse_key_list(value);
                t.indexes[i].columns = columns;
                t.indexes[i].column_options = options;
            }
            2 => t.indexes[i].unique = on,
            3 => t.indexes[i].method = value.trim().to_ascii_lowercase(),
            4 => t.indexes[i].include = split_list(value),
            5 => {
                t.indexes[i].where_clause = Some(value.trim().to_string()).filter(|w| !w.is_empty())
            }
            _ => {}
        });
    }

    pub fn add_foreign_key(&mut self) {
        self.edit(|t| t.foreign_keys.push(ForeignKeyDef::default()));
    }

    pub fn set_foreign_key(&mut self, i: usize, field: usize, value: &str) {
        if i >= self.work.foreign_keys.len() {
            return;
        }
        self.edit(|t| {
            let f = &mut t.foreign_keys[i];
            match field {
                0 => f.name = value.trim().to_string(),
                1 => f.columns = split_list(value),
                2 => {
                    let (s, n) = ccl::db::schema::split_table_name(value.trim());
                    f.ref_schema = s;
                    f.ref_table = n;
                }
                3 => f.ref_columns = split_list(value),
                4 => f.on_delete = value.trim().to_string(),
                5 => f.on_update = value.trim().to_string(),
                _ => {}
            }
        });
    }

    pub fn add_check(&mut self) {
        self.edit(|t| t.checks.push(CheckDef::default()));
    }

    pub fn set_check(&mut self, i: usize, field: usize, value: &str) {
        if i >= self.work.checks.len() {
            return;
        }
        self.edit(|t| match field {
            0 => t.checks[i].name = value.trim().to_string(),
            _ => t.checks[i].expr = value.trim().to_string(),
        });
    }

    pub fn delete_row(&mut self, tab: Tab, i: usize) {
        self.edit(|t| match tab {
            Tab::Indexes if i < t.indexes.len() => {
                t.indexes.remove(i);
            }
            Tab::ForeignKeys if i < t.foreign_keys.len() => {
                t.foreign_keys.remove(i);
            }
            Tab::Checks if i < t.checks.len() => {
                t.checks.remove(i);
            }
            _ => {}
        });
    }

    pub fn set_name(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name != self.work.name {
            self.edit(|t| {
                let (s, n) = ccl::db::schema::split_table_name(&name);
                if !s.is_empty() {
                    t.schema = s;
                }
                t.name = n;
            });
        }
    }

    pub fn set_comment(&mut self, c: &str) {
        if c != self.work.comment {
            self.edit(|t| t.comment = c.to_string());
        }
    }
}

/// A new table: an `id` that is the primary key (and counts up, where the database can).
fn fresh_table(d: Dialect) -> TableDef {
    let mut t = TableDef::new("new_table");
    let mut id = ColumnDef::new("id", "integer");
    id.nullable = false;
    id.auto_increment = true;
    if d == Dialect::Generic {
        id.auto_increment = false;
    }
    t.columns.push(id);
    t.primary_key = vec!["id".into()];
    t
}

fn split_list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `n` data rows under the title row (a grid keeps at least one row below its fixed one).
fn set_rows(g: &mut StringGrid, n: usize) {
    g.set_row_count((n + 1).max(2));
    g.set_fixed_rows(1);
}

fn grid(app: &mut App, id: ComponentId) -> &mut StringGrid {
    app.get_mut::<StringGrid>(id).expect("a grid")
}

/// The tabs that hold a list of rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Columns,
    Indexes,
    ForeignKeys,
    Checks,
}

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

/// What the dialog needs to know to talk to the database.
#[derive(Clone)]
pub struct Context {
    pub spec: ConnectionSpec,
    pub db_name: String,
    pub base: Option<TableDef>,
    pub others: Vec<TableDef>,
    /// Type names beside the built-in ones: the database's enums and domains.
    pub types: Vec<String>,
    /// The table's triggers (written again after a rebuild).
    pub triggers: Vec<TriggerDef>,
    /// The connection is read-only: Apply is refused (DB-07).
    pub read_only: bool,
}

/// The designer's form and controls.
#[derive(Clone)]
pub struct TableDesigner {
    pub form: ComponentId,
    pub model: Rc<RefCell<DesignerModel>>,
    pub name: ComponentId,
    pub comment: ComponentId,
    pub columns: ComponentId,
    pub indexes: ComponentId,
    pub foreign_keys: ComponentId,
    pub checks: ComponentId,
    pub ddl: ComponentId,
    pub status: ComponentId,
    pub undo: ComponentId,
    pub revert: ComponentId,
    pub apply: ComponentId,
    /// Set when the script was run.
    pub applied: Rc<RefCell<bool>>,
}

impl TableDesigner {
    pub fn new(app: &mut App, ctx: &Context) -> TableDesigner {
        let dialect = script::dialect_of(ctx.spec.engine);
        let model = Rc::new(RefCell::new(
            DesignerModel::new(dialect, &ctx.db_name, ctx.base.clone(), ctx.others.clone())
                .with_triggers(ctx.triggers.clone()),
        ));
        let title = match &ctx.base {
            Some(b) => format!("Design Table {} ({})", b.qualified(), ctx.db_name),
            None => format!("New Table ({})", ctx.db_name),
        };
        let f = ui::form(app, &title, 940, 640);
        let top = ui::panel(app, f, f, Align::Top, 66);
        ui::label(app, f, top, "&Name", 12, 10, 60);
        let name = ui::edit(app, f, top, &model.borrow().work.name, 78, 7, 240);
        ui::label(app, f, top, "&Comment", 12, 38, 60);
        let comment = ui::edit(app, f, top, &model.borrow().work.comment, 78, 35, 600);
        let engine = ui::label(
            app,
            f,
            top,
            &format!("{} on {}", dialect.name(), ctx.db_name),
            340,
            10,
            560,
        );
        let _ = engine;
        let bar = ui::panel(app, f, f, Align::Bottom, 44);
        let status = ui::label(app, f, bar, "", 12, 13, 520);
        let btns = ui::dialog_buttons(
            app,
            f,
            bar,
            &[
                ("&Undo", ModalResult::None, 80),
                ("&Revert", ModalResult::None, 80),
                ("&Review and Apply...", ModalResult::None, 150),
                ("Close", ModalResult::Cancel, 90),
            ],
        );
        let (undo, revert, apply_b) = (btns[0], btns[1], btns[2]);
        let pages = app.create_control::<PageControl>(Some(f), f);
        app[pages].ctl.set_align(Align::Client);
        let sheet = |app: &mut App, caption: &str| -> ComponentId {
            let s = app.create_control::<TabSheet>(Some(f), pages.id());
            app[s].set_caption(caption);
            s.id()
        };
        let s_cols = sheet(app, "Columns");
        let s_idx = sheet(app, "Indexes");
        let s_fk = sheet(app, "Foreign Keys");
        let s_chk = sheet(app, "Checks");
        let s_ddl = sheet(app, "DDL");
        // One icon bar per tab: (name, icon, label, effect) of each button; the ids come back in order.
        let toolbar = |app: &mut App,
                       parent: ComponentId,
                       items: &[(&'static str, &'static str, &'static str, &'static str)]|
         -> Vec<ComponentId> {
            use crate::designer::ide::iconbar::{self, tool};
            let tb = ui::panel(app, f, parent, Align::Top, 34);
            let bar = iconbar::icon_bar(
                app,
                f,
                tb,
                "Table",
                items
                    .iter()
                    .map(|&(n, i, l, t)| tool(n, i, l, "", t))
                    .collect(),
            );
            bar.place(app, Rect::bounds(4, 2, bar.width, 30));
            items
                .iter()
                .filter_map(|&(n, ..)| bar.button(app, n))
                .collect()
        };
        let col_btns = toolbar(
            app,
            s_cols,
            &[
                ("add", "plus", "Add Column", "append a column to the table"),
                (
                    "delete",
                    "trash-2",
                    "Delete Column",
                    "remove the selected column",
                ),
                (
                    "up",
                    "arrow-up",
                    "Move Column Up",
                    "move the selected column one place up",
                ),
                (
                    "down",
                    "arrow-down",
                    "Move Column Down",
                    "move the selected column one place down",
                ),
            ],
        );
        let columns = ui::grid(
            app,
            f,
            s_cols,
            &[
                Col::text("Name", 150),
                Col::pick("Type", 150, ddl::type_names(dialect)),
                Col::check("Not null", 64),
                Col::check("Primary key", 84),
                Col::check("Auto-increment", 100),
                Col::text("Default", 130),
                Col::text("Comment", 220),
            ],
        );
        let idx_btns = toolbar(
            app,
            s_idx,
            &[
                ("add", "plus", "Add Index", "add an index to the table"),
                (
                    "delete",
                    "trash-2",
                    "Delete Index",
                    "remove the selected index",
                ),
            ],
        );
        let indexes = ui::grid(
            app,
            f,
            s_idx,
            &[
                Col::text("Name", 150),
                Col::text("Columns (a DESC, lower(b))", 250),
                Col::check("Unique", 64),
                Col::text("Method", 80),
                Col::text("Include", 110),
                Col::text("Where (partial)", 200),
            ],
        );
        let fk_btns = toolbar(
            app,
            s_fk,
            &[
                (
                    "add",
                    "plus",
                    "Add Foreign Key",
                    "add a foreign key to the table",
                ),
                (
                    "delete",
                    "trash-2",
                    "Delete Foreign Key",
                    "remove the selected foreign key",
                ),
            ],
        );
        let foreign_keys = ui::grid(
            app,
            f,
            s_fk,
            &[
                Col::text("Name", 150),
                Col::text("Columns (a, b)", 150),
                Col::text("References table", 160),
                Col::text("Its columns", 150),
                Col::pick("On delete", 110, ACTIONS),
                Col::pick("On update", 110, ACTIONS),
            ],
        );
        let chk_btns = toolbar(
            app,
            s_chk,
            &[
                (
                    "add",
                    "plus",
                    "Add Check",
                    "add a check constraint to the table",
                ),
                (
                    "delete",
                    "trash-2",
                    "Delete Check",
                    "remove the selected check constraint",
                ),
            ],
        );
        let checks = ui::grid(
            app,
            f,
            s_chk,
            &[Col::text("Name", 200), Col::text("Condition", 560)],
        );
        let ddl_memo = ui::memo(app, f, s_ddl, Align::Client, "");
        if let Some(c) = app.control_mut(ddl_memo) {
            c.ctl_mut().set_font(Font {
                name: "Consolas".into(),
                size: 10,
                ..Font::default()
            });
        }
        // The type pick list: the built-in names and the database's enums and domains.
        {
            let mut types: Vec<String> = ddl::type_names(dialect)
                .iter()
                .map(|s| s.to_string())
                .collect();
            for t in &ctx.types {
                if !types.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    types.push(t.clone());
                }
            }
            if let Some(c) = grid(app, columns).columns_mut().get_mut(1) {
                c.pick_list = types;
            }
        }
        // The references table's pick list: the database's other tables.
        {
            let names: Vec<String> = ctx.others.iter().map(|t| t.qualified()).collect();
            if let Some(c) = grid(app, foreign_keys).columns_mut().get_mut(2) {
                c.pick_list = names;
            }
        }
        let d = TableDesigner {
            form: f,
            model,
            name,
            comment,
            columns,
            indexes,
            foreign_keys,
            checks,
            ddl: ddl_memo,
            status,
            undo,
            revert,
            apply: apply_b,
            applied: Rc::new(RefCell::new(false)),
        };
        d.wire(app, ctx, &col_btns, &idx_btns, &fk_btns, &chk_btns);
        d.refresh(app);
        d
    }

    /// Everything on the form from the model.
    pub fn refresh(&self, app: &mut App) {
        // A grid in the middle of its own event is not there to be filled: the redraw that its
        // handler asked for comes after.
        if [self.columns, self.indexes, self.foreign_keys, self.checks]
            .iter()
            .any(|g| app.get::<StringGrid>(*g).is_none())
        {
            return;
        }
        let m = self.model.borrow();
        let t = &m.work;
        if let Some(e) = app.get_mut::<Edit>(self.name)
            && e.text() != t.qualified_for_edit()
        {
            e.set_text(t.qualified_for_edit());
        }
        if let Some(e) = app.get_mut::<Edit>(self.comment)
            && e.text() != t.comment
        {
            e.set_text(&t.comment);
        }
        // Columns.
        let g = grid(app, self.columns);
        set_rows(g, t.columns.len());
        for (i, c) in t.columns.iter().enumerate() {
            let r = i + 1;
            g.set_cell(0, r, c.name.clone());
            g.set_cell(1, r, c.data_type.clone());
            g.set_cell(2, r, flag(!c.nullable));
            g.set_cell(
                3,
                r,
                flag(
                    t.primary_key
                        .iter()
                        .any(|k| k.eq_ignore_ascii_case(&c.name)),
                ),
            );
            g.set_cell(4, r, flag(c.auto_increment));
            g.set_cell(5, r, c.default.clone().unwrap_or_default());
            g.set_cell(6, r, c.comment.clone());
        }
        let g = grid(app, self.indexes);
        set_rows(g, t.indexes.len());
        for (i, x) in t.indexes.iter().enumerate() {
            let r = i + 1;
            g.set_cell(0, r, x.name.clone());
            g.set_cell(
                1,
                r,
                crate::sqltools::objects::key_list_text(&x.columns, &x.column_options),
            );
            g.set_cell(2, r, flag(x.unique));
            g.set_cell(3, r, x.method.clone());
            g.set_cell(4, r, x.include.join(", "));
            g.set_cell(5, r, x.where_clause.clone().unwrap_or_default());
        }
        let g = grid(app, self.foreign_keys);
        set_rows(g, t.foreign_keys.len());
        for (i, k) in t.foreign_keys.iter().enumerate() {
            let r = i + 1;
            g.set_cell(0, r, k.name.clone());
            g.set_cell(1, r, k.columns.join(", "));
            g.set_cell(2, r, k.ref_qualified());
            g.set_cell(3, r, k.ref_columns.join(", "));
            g.set_cell(4, r, k.on_delete.clone());
            g.set_cell(5, r, k.on_update.clone());
        }
        let g = grid(app, self.checks);
        set_rows(g, t.checks.len());
        for (i, c) in t.checks.iter().enumerate() {
            g.set_cell(0, i + 1, c.name.clone());
            g.set_cell(1, i + 1, c.expr.clone());
        }
        // The DDL, the problems, the buttons.
        let problems = m.problems();
        let script = m.script();
        let mut text = String::new();
        if !problems.is_empty() {
            text.push_str(
                &problems
                    .iter()
                    .map(|p| format!("-- PROBLEM: {p}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            text.push_str("\n\n");
        }
        if script.statements.is_empty() {
            text.push_str("-- No changes.");
        } else {
            text.push_str(&script.text());
        }
        let risks = script::risk_lines(&script);
        if !risks.is_empty() {
            text.push_str("\n\n");
            text.push_str(
                &risks
                    .iter()
                    .map(|r| format!("-- {r}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        if let Some(memo) = app.get_mut::<Memo>(self.ddl) {
            memo.set_text(&text);
        }
        let summary = if !problems.is_empty() {
            format!("{} problem(s): {}", problems.len(), problems[0])
        } else if script.statements.is_empty() {
            "No changes.".to_string()
        } else {
            format!(
                "{} statement(s) to run.{}",
                script.statements.len(),
                if script.dangerous() {
                    " This deletes data."
                } else {
                    ""
                }
            )
        };
        if let Some(l) = app.get_mut::<Label>(self.status) {
            l.set_caption(summary);
        }
        let (can_undo, has_changes) = (
            m.can_undo(),
            !m.changes().is_empty() && m.base.is_some() || m.base.is_none(),
        );
        drop(m);
        let _ = has_changes;
        if let Some(c) = app.control_mut(self.undo) {
            c.ctl_mut().set_enabled(can_undo);
        }
    }

    /// Applies the model's edits and redraws, outside the grid's own event.
    fn changed(&self, app: &mut App, source: ComponentId) {
        let d = self.clone();
        // After the grid's own event is over (the grid is taken out of the application until then).
        app.defer_until_back(source, move |app| d.refresh(app));
    }

    fn wire(
        &self,
        app: &mut App,
        ctx: &Context,
        col_btns: &[ComponentId],
        idx_btns: &[ComponentId],
        fk_btns: &[ComponentId],
        chk_btns: &[ComponentId],
    ) {
        // The name and the comment.
        {
            let (m, d) = (self.model.clone(), self.clone());
            app.get_mut::<Edit>(self.name)
                .unwrap()
                .on_change
                .set(move |app, sender, _| {
                    if let Some(e) = sender.downcast_ref::<Edit>() {
                        let text = e.text().to_string();
                        // No redraw of the edit being typed in: the model follows, the DDL is redrawn.
                        m.borrow_mut().set_name(&text);
                        d.redraw_script(app);
                    }
                });
            let (m, d) = (self.model.clone(), self.clone());
            app.get_mut::<Edit>(self.comment)
                .unwrap()
                .on_change
                .set(move |app, sender, _| {
                    if let Some(e) = sender.downcast_ref::<Edit>() {
                        let text = e.text().to_string();
                        m.borrow_mut().set_comment(&text);
                        d.redraw_script(app);
                    }
                });
        }
        // The columns' cells.
        {
            let (m, d) = (self.model.clone(), self.clone());
            grid(app, self.columns).on_set_edit_text.set(
                move |app, sender, a: &mut SetEditTextArgs| {
                    if a.row >= 1 {
                        m.borrow_mut().set_column_text(a.row - 1, a.col, &a.value);
                        d.changed(app, sender.base().id());
                    }
                },
            );
            let (m, d) = (self.model.clone(), self.clone());
            grid(app, self.columns).on_checkbox_toggled.set(
                move |app, sender, a: &mut CheckboxToggledArgs| {
                    if a.row >= 1 {
                        m.borrow_mut().set_column_flag(a.row - 1, a.col, a.checked);
                        d.changed(app, sender.base().id());
                    }
                },
            );
            let (m, d) = (self.model.clone(), self.clone());
            grid(app, self.indexes).on_set_edit_text.set(
                move |app, sender, a: &mut SetEditTextArgs| {
                    if a.row >= 1 {
                        m.borrow_mut().set_index(a.row - 1, a.col, &a.value, false);
                        d.changed(app, sender.base().id());
                    }
                },
            );
            let (m, d) = (self.model.clone(), self.clone());
            grid(app, self.indexes).on_checkbox_toggled.set(
                move |app, sender, a: &mut CheckboxToggledArgs| {
                    if a.row >= 1 {
                        m.borrow_mut().set_index(a.row - 1, 2, "", a.checked);
                        d.changed(app, sender.base().id());
                    }
                },
            );
            let (m, d) = (self.model.clone(), self.clone());
            grid(app, self.foreign_keys).on_set_edit_text.set(
                move |app, sender, a: &mut SetEditTextArgs| {
                    if a.row >= 1 {
                        m.borrow_mut().set_foreign_key(a.row - 1, a.col, &a.value);
                        d.changed(app, sender.base().id());
                    }
                },
            );
            let (m, d) = (self.model.clone(), self.clone());
            grid(app, self.checks).on_set_edit_text.set(
                move |app, sender, a: &mut SetEditTextArgs| {
                    if a.row >= 1 {
                        m.borrow_mut().set_check(a.row - 1, a.col, &a.value);
                        d.changed(app, sender.base().id());
                    }
                },
            );
        }
        // The buttons of each tab.
        let grid_row = |app: &App, grid: ComponentId| -> Option<usize> {
            app.get::<StringGrid>(grid)
                .map(|g| g.row())
                .filter(|r| *r >= 1)
                .map(|r| r - 1)
        };
        {
            let (m, d) = (self.model.clone(), self.clone());
            ui::on_click(app, col_btns[0], move |app| {
                m.borrow_mut().add_column();
                d.refresh(app);
            });
            let (m, d, g) = (self.model.clone(), self.clone(), self.columns);
            ui::on_click(app, col_btns[1], move |app| {
                if let Some(r) = grid_row(app, g) {
                    m.borrow_mut().delete_column(r);
                    d.refresh(app);
                }
            });
            for (k, up) in [(2usize, true), (3, false)] {
                let (m, d, g) = (self.model.clone(), self.clone(), self.columns);
                ui::on_click(app, col_btns[k], move |app| {
                    if let Some(r) = grid_row(app, g) {
                        let to = m.borrow_mut().move_column(r, up);
                        d.refresh(app);
                        if let (Some(to), Some(gr)) = (to, app.get_mut::<StringGrid>(g)) {
                            gr.set_selection(ccl::grids::GridRect {
                                left: 0,
                                top: to + 1,
                                right: 0,
                                bottom: to + 1,
                            });
                        }
                    }
                });
            }
            let (m, d) = (self.model.clone(), self.clone());
            ui::on_click(app, idx_btns[0], move |app| {
                m.borrow_mut().add_index();
                d.refresh(app);
            });
            let (m, d, g) = (self.model.clone(), self.clone(), self.indexes);
            ui::on_click(app, idx_btns[1], move |app| {
                if let Some(r) = grid_row(app, g) {
                    m.borrow_mut().delete_row(Tab::Indexes, r);
                    d.refresh(app);
                }
            });
            let (m, d) = (self.model.clone(), self.clone());
            ui::on_click(app, fk_btns[0], move |app| {
                m.borrow_mut().add_foreign_key();
                d.refresh(app);
            });
            let (m, d, g) = (self.model.clone(), self.clone(), self.foreign_keys);
            ui::on_click(app, fk_btns[1], move |app| {
                if let Some(r) = grid_row(app, g) {
                    m.borrow_mut().delete_row(Tab::ForeignKeys, r);
                    d.refresh(app);
                }
            });
            let (m, d) = (self.model.clone(), self.clone());
            ui::on_click(app, chk_btns[0], move |app| {
                m.borrow_mut().add_check();
                d.refresh(app);
            });
            let (m, d, g) = (self.model.clone(), self.clone(), self.checks);
            ui::on_click(app, chk_btns[1], move |app| {
                if let Some(r) = grid_row(app, g) {
                    m.borrow_mut().delete_row(Tab::Checks, r);
                    d.refresh(app);
                }
            });
        }
        // Undo, revert, apply.
        let (m, d) = (self.model.clone(), self.clone());
        ui::on_click(app, self.undo, move |app| {
            m.borrow_mut().undo();
            d.refresh(app);
        });
        let (m, d) = (self.model.clone(), self.clone());
        ui::on_click(app, self.revert, move |app| {
            m.borrow_mut().revert();
            d.refresh(app);
        });
        let (d, spec) = (self.clone(), ctx.spec.clone());
        let (read_only, db_name) = (ctx.read_only, ctx.db_name.clone());
        ui::on_click(app, self.apply, move |app| {
            if read_only {
                app.show_message(&super::super::dbexplorer::guard::read_only_text(
                    &db_name,
                    "Applying the table",
                ));
                return;
            }
            d.review_and_apply(app, &spec)
        });
    }

    /// Only the DDL and the status (the edit being typed in keeps its caret).
    fn redraw_script(&self, app: &mut App) {
        let (text, summary) = {
            let m = self.model.borrow();
            let s = m.script();
            let problems = m.problems();
            let mut text = String::new();
            if !problems.is_empty() {
                text.push_str(
                    &problems
                        .iter()
                        .map(|p| format!("-- PROBLEM: {p}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                text.push_str("\n\n");
            }
            text.push_str(&if s.statements.is_empty() {
                "-- No changes.".to_string()
            } else {
                s.text()
            });
            let summary = if let Some(p) = problems.first() {
                format!("{} problem(s): {p}", problems.len())
            } else if s.statements.is_empty() {
                "No changes.".into()
            } else {
                format!("{} statement(s) to run.", s.statements.len())
            };
            (text, summary)
        };
        if let Some(memo) = app.get_mut::<Memo>(self.ddl) {
            memo.set_text(&text);
        }
        if let Some(l) = app.get_mut::<Label>(self.status) {
            l.set_caption(summary);
        }
    }

    /// "Review and Apply": the problems first, then the script's preview, then the run.
    pub fn review_and_apply(&self, app: &mut App, spec: &ConnectionSpec) {
        let (problems, script, dialect, db) = {
            let m = self.model.borrow();
            (m.problems(), m.script(), m.dialect, m.db_name.clone())
        };
        if !problems.is_empty() {
            app.show_message(&format!("Fix this first:\n\n{}", problems.join("\n")));
            return;
        }
        if script.statements.is_empty() {
            app.show_message("There is nothing to apply: the table is as the database has it.");
            return;
        }
        if script::preview(app, &format!("Apply to {db}"), Some(&db), &script) != Choice::Apply {
            return;
        }
        match script::run(app, spec, dialect, &script) {
            Ok(r) if r.done => {
                *self.applied.borrow_mut() = true;
                if let Some(f) = app.get_mut::<ccl::forms::Form>(self.form) {
                    f.form.set_modal_result(ModalResult::Ok);
                }
            }
            Ok(r) => app.show_message(&script::report_text(&r)),
            Err(e) => app.show_message(&format!("The script could not be run: {e}")),
        }
    }
}

trait EditName {
    fn qualified_for_edit(&self) -> String;
}

impl EditName for TableDef {
    fn qualified_for_edit(&self) -> String {
        self.qualified()
    }
}

/// Shows the designer; `true` when its script was run.
pub fn run(app: &mut App, ctx: &Context) -> bool {
    let d = TableDesigner::new(app, ctx);
    app.sync();
    app.show_modal(d.form);
    let applied = *d.applied.borrow();
    app.destroy(d.form);
    applied
}
