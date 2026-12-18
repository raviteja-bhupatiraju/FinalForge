//! The schema diagram, editable: the tables of a database (or none, for a design that starts
//! on the page) as an entity relationship diagram.  Add a table or a column, rename, delete,
//! draw a foreign key from one column to another; every edit is a pending change that shows
//! as DDL, and nothing is written to the database until "Review and Apply".  The same diagram
//! makes the script for a new database (forward engineering), the Markdown documentation and
//! the SVG or PNG picture.

use std::collections::BTreeMap;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::schema::Schema;
use ccl::graphics::TextMetrics;
use ccl::menus::PopupMenu;
use ccl::stdctrls::{ComboBox, Label};
use ccl::types::*;

use super::script::{self, Choice};
use super::ui;
use super::{DbDesignerFeature, Target};
use crate::designer::erd;
use crate::designer::ide::features::dbmodel::{
    self,
    file::{ModelFile, ModelFilter, ModelView},
    layout as clusters,
};
use crate::designer::ide::features::with_feature;
use crate::designer::uml::diagram::DiagramKind;
use crate::designer::uml::erd_paint;
use crate::designer::uml::layout::{self, LEdge, LNode, LayoutOptions};
use crate::designer::uml::scene::{ColumnMarks, Edge, EdgeKind, Node, NodeKind, Row, Scene};
use crate::designer::uml::view::{DiagramHitArgs, DiagramLinkArgs, DiagramView};
use crate::sqltools::ddl::{
    self, Change, ColumnDef, ForeignKeyDef, Match, Script, TableDef, apply, diff_table,
};
use crate::sqltools::dialect::Dialect;
use crate::sqltools::schemadoc;

const LAYER_GAP: i32 = 120;
const NODE_GAP: i32 = 36;

/// What the diagram is about: a database, or a blank page.
#[derive(Clone)]
pub struct Subject {
    pub name: String,
    pub spec: Option<crate::designer::dbmodule::ConnectionSpec>,
    pub schema: Schema,
    pub dialect: Dialect,
    /// The views, drawn beside the tables (not edited here).
    pub views: Vec<ModelView>,
    /// Boxes placed by hand or by a saved model, by table key.
    pub positions: BTreeMap<String, (i32, i32)>,
    /// What a reverse engineering left out; applied again when the diagram reads the database anew.
    pub filter: Option<ModelFilter>,
    /// The tables of a model file: the diagram starts from them (against the database's, if any).
    pub model_tables: Option<(Dialect, Vec<TableDef>)>,
    /// The connection is read-only: Apply is refused (DB-07).
    pub read_only: bool,
}

impl Subject {
    pub fn of(t: &Target) -> Subject {
        let views = dbmodel::reverse::views_of(&t.schema, &t.objects);
        Subject {
            name: t.name.clone(),
            spec: Some(t.spec.clone()),
            read_only: t.read_only,
            schema: t.schema.clone(),
            dialect: script::dialect_of(t.spec.engine),
            views,
            positions: BTreeMap::new(),
            filter: None,
            model_tables: None,
        }
    }

    /// The part of `t` that `filter` lets through.
    pub fn filtered(
        t: &Target,
        filter: &ModelFilter,
    ) -> Result<(Subject, dbmodel::reverse::Filtered), String> {
        let f = dbmodel::reverse::apply(&t.schema, &t.objects, filter)?;
        let mut s = Subject::of(t);
        s.views = dbmodel::reverse::views_of(&f.schema, &f.objects);
        s.schema = f.schema.clone();
        s.filter = Some(filter.clone());
        Ok((s, f))
    }

    pub fn blank(dialect: Dialect) -> Subject {
        Subject {
            name: "(new schema)".into(),
            spec: None,
            schema: Schema::default(),
            dialect,
            views: Vec::new(),
            positions: BTreeMap::new(),
            filter: None,
            model_tables: None,
            read_only: false,
        }
    }

    /// A model file, opened offline.
    pub fn of_model(m: &ModelFile) -> Subject {
        Subject {
            name: m.name.clone(),
            spec: None,
            schema: Schema::default(),
            dialect: m.dialect(),
            views: m.views.clone(),
            positions: m.positions.clone(),
            filter: Some(m.filter.clone()),
            model_tables: Some((m.dialect(), m.table_defs())),
            read_only: false,
        }
    }
}

/// A table of the diagram and the name it had in the database.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub original: Option<String>,
    pub table: TableDef,
}

/// The diagram's tables, their edits and the changes they make.
pub struct DiagramModel {
    pub dialect: Dialect,
    pub base: Vec<TableDef>,
    pub work: Vec<Entry>,
    undo: Vec<Vec<Entry>>,
    /// The views drawn beside the tables.
    pub views: Vec<ModelView>,
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl DiagramModel {
    pub fn new(dialect: Dialect, base: Vec<TableDef>) -> DiagramModel {
        let work = base
            .iter()
            .map(|t| Entry {
                original: Some(t.qualified()),
                table: t.clone(),
            })
            .collect();
        DiagramModel {
            dialect,
            base,
            work,
            undo: Vec::new(),
            views: Vec::new(),
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut Vec<Entry>)) {
        self.undo.push(self.work.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        f(&mut self.work);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Replaces the tables of the diagram by `tables`, written in dialect `from`: the ones the database
    /// has (by name) are changed to match, the new ones are created, the ones missing are dropped by
    /// the script.  One undo step.
    pub fn import_tables(&mut self, from: Dialect, tables: Vec<TableDef>) {
        let dialect = self.dialect;
        let work: Vec<Entry> = tables
            .into_iter()
            .map(|t| {
                let mut t = ddl::convert_table(from, dialect, &t);
                match self.base.iter().find(|b| same(&b.name, &t.name)) {
                    Some(b) => {
                        t.schema = b.schema.clone();
                        for c in &mut t.columns {
                            c.original = b.column(&c.name).map(|x| x.name.clone());
                        }
                        Entry {
                            original: Some(b.qualified()),
                            table: t,
                        }
                    }
                    None => {
                        for c in &mut t.columns {
                            c.original = None;
                        }
                        Entry {
                            original: None,
                            table: t,
                        }
                    }
                }
            })
            .collect();
        let old = std::mem::replace(&mut self.work, work);
        self.undo.push(old);
    }

    /// The pending changes as a migration: the script and the one that takes it back.
    pub fn migration(&self) -> crate::sqltools::schemadiff::Migration {
        crate::sqltools::schemadiff::migration_of(self.dialect, &self.base, &self.changes())
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(w) => {
                self.work = w;
                true
            }
            None => false,
        }
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        self.work
            .iter()
            .position(|e| same(&e.table.qualified(), key) || same(&e.table.name, key))
    }

    pub fn table(&self, key: &str) -> Option<&TableDef> {
        self.index_of(key).map(|i| &self.work[i].table)
    }

    // ---- edits ---------------------------------------------------------------------------

    /// A new table with an `id` key; its key in the diagram.
    pub fn add_table(&mut self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("The table needs a name.".into());
        }
        if self.index_of(name).is_some() {
            return Err(format!("There is a table {name} already."));
        }
        let mut t = TableDef::new(name);
        let mut id = ColumnDef::new("id", "integer");
        id.nullable = false;
        id.auto_increment = !matches!(self.dialect, Dialect::DuckDb);
        t.columns.push(id);
        t.primary_key = vec!["id".into()];
        let key = t.qualified();
        self.edit(|w| {
            w.push(Entry {
                original: None,
                table: t,
            })
        });
        Ok(key)
    }

    pub fn rename_table(&mut self, key: &str, new: &str) -> Result<(), String> {
        let new = new.trim();
        let i = self.index_of(key).ok_or("No such table.")?;
        if new.is_empty() {
            return Err("The table needs a name.".into());
        }
        if self.index_of(new).is_some_and(|j| j != i) {
            return Err(format!("There is a table {new} already."));
        }
        let old_name = self.work[i].table.name.clone();
        self.edit(|w| {
            w[i].table.name = new.to_string();
            for e in w.iter_mut() {
                for f in &mut e.table.foreign_keys {
                    if same(&f.ref_table, &old_name) {
                        f.ref_table = new.to_string();
                    }
                }
            }
        });
        Ok(())
    }

    pub fn delete_table(&mut self, key: &str) {
        let Some(i) = self.index_of(key) else { return };
        let name = self.work[i].table.name.clone();
        self.edit(|w| {
            w.remove(i);
            for e in w.iter_mut() {
                e.table.foreign_keys.retain(|f| !same(&f.ref_table, &name));
            }
        });
    }

    pub fn add_column(&mut self, key: &str, name: &str, ty: &str) -> Result<(), String> {
        let i = self.index_of(key).ok_or("No such table.")?;
        let name = name.trim();
        if name.is_empty() {
            return Err("The column needs a name.".into());
        }
        if self.work[i].table.column(name).is_some() {
            return Err(format!(
                "{} has a column {name} already.",
                self.work[i].table.name
            ));
        }
        let ty = if ty.trim().is_empty() {
            "text"
        } else {
            ty.trim()
        };
        self.edit(|w| w[i].table.columns.push(ColumnDef::new(name, ty)));
        Ok(())
    }

    pub fn rename_column(&mut self, key: &str, col: &str, new: &str) -> Result<(), String> {
        let i = self.index_of(key).ok_or("No such table.")?;
        let new = new.trim();
        if new.is_empty() {
            return Err("The column needs a name.".into());
        }
        if self.work[i]
            .table
            .column(new)
            .is_some_and(|c| !same(&c.name, col))
        {
            return Err(format!("There is a column {new} already."));
        }
        let table_name = self.work[i].table.name.clone();
        self.edit(|w| {
            let q = w[i].table.qualified();
            apply(
                &mut w[i].table,
                &Change::RenameColumn {
                    table: q,
                    from: col.to_string(),
                    to: new.to_string(),
                },
            );
            // Keys of other tables that refer to the column follow it.
            for e in w.iter_mut() {
                for f in &mut e.table.foreign_keys {
                    if same(&f.ref_table, &table_name) {
                        for c in f.ref_columns.iter_mut().filter(|c| same(c, col)) {
                            *c = new.to_string();
                        }
                    }
                }
            }
        });
        Ok(())
    }

    pub fn set_column_type(&mut self, key: &str, col: &str, ty: &str) {
        let Some(i) = self.index_of(key) else { return };
        self.edit(|w| {
            if let Some(c) = w[i].table.columns.iter_mut().find(|c| same(&c.name, col)) {
                c.data_type = ty.trim().to_string();
            }
        });
    }

    pub fn toggle_primary_key(&mut self, key: &str, col: &str) {
        let Some(i) = self.index_of(key) else { return };
        self.edit(|w| {
            let t = &mut w[i].table;
            if t.primary_key.iter().any(|k| same(k, col)) {
                t.primary_key.retain(|k| !same(k, col));
            } else if let Some(c) = t.columns.iter_mut().find(|c| same(&c.name, col)) {
                c.nullable = false;
                t.primary_key.push(c.name.clone());
                let order: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
                t.primary_key
                    .sort_by_key(|k| order.iter().position(|c| same(c, k)).unwrap_or(usize::MAX));
            }
        });
    }

    pub fn toggle_not_null(&mut self, key: &str, col: &str) {
        let Some(i) = self.index_of(key) else { return };
        self.edit(|w| {
            if let Some(c) = w[i].table.columns.iter_mut().find(|c| same(&c.name, col)) {
                c.nullable = !c.nullable;
            }
        });
    }

    pub fn delete_column(&mut self, key: &str, col: &str) {
        let Some(i) = self.index_of(key) else { return };
        let table_name = self.work[i].table.name.clone();
        self.edit(|w| {
            let t = &mut w[i].table;
            t.columns.retain(|c| !same(&c.name, col));
            t.primary_key.retain(|k| !same(k, col));
            for ix in &mut t.indexes {
                ix.columns.retain(|c| !same(c, col));
            }
            t.indexes.retain(|ix| !ix.columns.is_empty());
            t.foreign_keys
                .retain(|f| !f.columns.iter().any(|c| same(c, col)));
            for e in w.iter_mut() {
                e.table.foreign_keys.retain(|f| {
                    !(same(&f.ref_table, &table_name) && f.ref_columns.iter().any(|c| same(c, col)))
                });
            }
        });
    }

    /// A foreign key from `from.col` to `to.ref_col` (the column's type follows the referenced
    /// one when the new key's column was just made).
    pub fn add_foreign_key(
        &mut self,
        from: &str,
        col: &str,
        to: &str,
        ref_col: &str,
    ) -> Result<(), String> {
        let i = self.index_of(from).ok_or("No such table.")?;
        let j = self.index_of(to).ok_or("No such table.")?;
        if self.work[i].table.column(col).is_none() || self.work[j].table.column(ref_col).is_none()
        {
            return Err("A foreign key joins two columns.".into());
        }
        if self.work[i].table.foreign_keys.iter().any(|f| {
            f.columns.len() == 1
                && same(&f.columns[0], col)
                && same(&f.ref_table, &self.work[j].table.name)
        }) {
            return Err("That foreign key is there already.".into());
        }
        let (rt, rs) = (
            self.work[j].table.name.clone(),
            self.work[j].table.schema.clone(),
        );
        let (cn, rcn) = (
            self.work[i].table.column(col).unwrap().name.clone(),
            self.work[j].table.column(ref_col).unwrap().name.clone(),
        );
        self.edit(|w| {
            w[i].table.foreign_keys.push(ForeignKeyDef {
                name: String::new(),
                columns: vec![cn],
                ref_schema: rs,
                ref_table: rt,
                ref_columns: vec![rcn],
                on_update: String::new(),
                on_delete: String::new(),
            });
        });
        Ok(())
    }

    pub fn delete_foreign_key(&mut self, from: &str, columns: &[String], to: &str) {
        let Some(i) = self.index_of(from) else { return };
        self.edit(|w| {
            w[i].table.foreign_keys.retain(|f| {
                !(f.columns
                    .iter()
                    .map(|c| c.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    == columns
                        .iter()
                        .map(|c| c.to_ascii_lowercase())
                        .collect::<Vec<_>>()
                    && same(&f.ref_table, to))
            })
        });
    }

    pub fn set_delete_action(&mut self, from: &str, columns: &[String], to: &str, action: &str) {
        let Some(i) = self.index_of(from) else { return };
        self.edit(|w| {
            for f in &mut w[i].table.foreign_keys {
                if f.columns
                    .iter()
                    .map(|c| c.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    == columns
                        .iter()
                        .map(|c| c.to_ascii_lowercase())
                        .collect::<Vec<_>>()
                    && same(&f.ref_table, to)
                {
                    f.on_delete = action.to_string();
                }
            }
        });
    }

    // ---- what the edits make --------------------------------------------------------------

    /// The changes from the database as read to the diagram as drawn.
    pub fn changes(&self) -> Vec<Change> {
        // A renamed table keeps the keys that refer to it: the databases carry them over.
        let renamed: Vec<(String, String)> = self
            .work
            .iter()
            .filter_map(|e| {
                e.original
                    .as_ref()
                    .filter(|o| !same(o, &e.table.qualified()))
                    .map(|o| (ddl_bare(o), e.table.name.clone()))
            })
            .collect();
        let adjust = |t: &TableDef| -> TableDef {
            let mut t = t.clone();
            for f in &mut t.foreign_keys {
                if let Some((_, n)) = renamed.iter().find(|(o, _)| same(o, &f.ref_table)) {
                    f.ref_table = n.clone();
                }
            }
            t
        };
        let mut out = Vec::new();
        for e in &self.work {
            match &e.original {
                None => out.push(Change::CreateTable(e.table.clone())),
                Some(o) => {
                    if let Some(b) = self.base.iter().find(|b| same(&b.qualified(), o)) {
                        out.extend(diff_table(&adjust(b), &e.table, Match::ByOriginal));
                    }
                }
            }
        }
        for b in &self.base {
            if !self.work.iter().any(|e| {
                e.original
                    .as_deref()
                    .is_some_and(|o| same(o, &b.qualified()))
            }) {
                out.push(Change::DropTable(b.clone()));
            }
        }
        out
    }

    pub fn script(&self) -> Script {
        ddl::script(self.dialect, &self.base, &self.changes())
    }

    /// The whole diagram as a script for a new database of dialect `d`.
    pub fn forward_script(&self, d: Dialect) -> Script {
        let creates: Vec<Change> = self
            .work
            .iter()
            .map(|e| Change::CreateTable(ddl::convert_table(self.dialect, d, &e.table)))
            .collect();
        ddl::script(d, &[], &creates)
    }

    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for e in &self.work {
            let t = &e.table;
            if t.columns.is_empty() {
                out.push(format!("{} has no columns.", t.name));
            }
            for f in &t.foreign_keys {
                let ok = self.work.iter().any(|o| {
                    same(&o.table.name, &f.ref_table)
                        && f.ref_columns.iter().all(|c| o.table.column(c).is_some())
                });
                if !ok {
                    out.push(format!(
                        "{}: a foreign key refers to {}, which is not in the diagram.",
                        t.name, f.ref_table
                    ));
                }
            }
        }
        out
    }

    /// The schema the diagram stands for (the documentation, the picture).
    pub fn schema(&self) -> Schema {
        Schema {
            tables: self.work.iter().map(|e| e.table.to_info()).collect(),
        }
    }

    // ---- the picture ----------------------------------------------------------------------

    pub fn scene(&self, m: &dyn TextMetrics, moved: &BTreeMap<String, (i32, i32)>) -> Scene {
        let mut nodes: Vec<Node> = Vec::new();
        for e in &self.work {
            let t = &e.table;
            let rows: Vec<Row> = t
                .columns
                .iter()
                .map(|c| {
                    let pk = t.primary_key.iter().any(|k| same(k, &c.name));
                    let fk = t
                        .foreign_keys
                        .iter()
                        .any(|f| f.columns.iter().any(|k| same(k, &c.name)));
                    let mut r = Row::plain(c.name.clone());
                    r.port = Some(c.name.clone());
                    r.detail = Some(erd::short_type(&c.data_type)).filter(|d| !d.is_empty());
                    r.column = Some(ColumnMarks {
                        pk,
                        fk,
                        nullable: c.nullable && !pk,
                        missing: false,
                    });
                    r
                })
                .collect();
            let pending = e.original.is_none();
            let mut n = Node {
                key: t.qualified(),
                kind: NodeKind::Table,
                title: t.name.clone(),
                stereotype: pending.then(|| "new".to_string()),
                template: None,
                tags: None,
                compartments: vec![rows],
                group: String::new(),
                at: None,
                pos: Point::new(0, 0),
                size: Size::new(0, 0),
                alert: false,
                header_h: 0,
                row_h: 0,
                focus: false,
            };
            erd_paint::measure(&mut n, m);
            nodes.push(n);
        }
        let mut edges: Vec<Edge> = Vec::new();
        for (i, e) in self.work.iter().enumerate() {
            for f in &e.table.foreign_keys {
                let Some(j) = self
                    .work
                    .iter()
                    .position(|o| same(&o.table.name, &f.ref_table))
                else {
                    continue;
                };
                let key = erd::relationship_key(&nodes[i].key, &f.columns, &nodes[j].key);
                let mut ed = Edge::new(i, j, EdgeKind::ForeignKey);
                ed.from_rows = f
                    .columns
                    .iter()
                    .filter_map(|c| nodes[i].port_row(c))
                    .collect();
                ed.to_rows = f
                    .ref_columns
                    .iter()
                    .filter_map(|c| nodes[j].port_row(c))
                    .collect();
                ed.from_row = ed.from_rows.first().copied();
                ed.to_row = ed.to_rows.first().copied();
                let optional = f
                    .columns
                    .iter()
                    .any(|c| e.table.column(c).is_some_and(|c| c.nullable));
                ed.multiplicity = Some(if optional { "0..1" } else { "1" }.into());
                ed.key = Some(key);
                edges.push(ed);
            }
        }
        // Views, drawn beside the tables, with a dashed-looking dependency to the tables they read.
        let table_count = nodes.len();
        for v in &self.views {
            let key = if v.schema.is_empty() {
                v.name.clone()
            } else {
                format!("{}.{}", v.schema, v.name)
            };
            if nodes.iter().any(|n| same(&n.key, &key)) {
                continue;
            }
            let rows: Vec<Row> = v
                .columns
                .iter()
                .map(|(name, ty)| {
                    let mut r = Row::plain(name.clone());
                    r.port = Some(name.clone());
                    r.detail = Some(erd::short_type(ty)).filter(|d| !d.is_empty());
                    r
                })
                .collect();
            let mut n = Node {
                key,
                kind: NodeKind::View,
                title: v.name.clone(),
                stereotype: Some(
                    if v.materialized {
                        "materialized view"
                    } else {
                        "view"
                    }
                    .to_string(),
                ),
                template: None,
                tags: None,
                compartments: vec![rows],
                group: String::new(),
                at: None,
                pos: Point::new(0, 0),
                size: Size::new(0, 0),
                alert: false,
                header_h: 0,
                row_h: 0,
                focus: false,
            };
            erd_paint::measure(&mut n, m);
            nodes.push(n);
        }
        for (vi, v) in self.views.iter().enumerate() {
            let from = table_count + vi;
            if from >= nodes.len() {
                break;
            }
            let read: std::collections::BTreeSet<String> = v
                .body
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect();
            for (j, e) in self.work.iter().enumerate() {
                if read.contains(&e.table.name.to_lowercase()) {
                    let mut ed = Edge::new(from, j, EdgeKind::Dependency);
                    ed.key = Some(format!("view:{}>{}", nodes[from].key, nodes[j].key));
                    edges.push(ed);
                }
            }
        }
        let mut s = Scene {
            kind: DiagramKind::Erd,
            nodes,
            edges,
            groups: Vec::new(),
            compact: false,
            ..Default::default()
        };
        place(&mut s, moved);
        s
    }
}

fn ddl_bare(q: &str) -> String {
    ccl::db::schema::split_table_name(q).1
}

/// Boxes where the user left them, the layered layout's places for the rest.  Tables linked by foreign
/// keys are laid out as clusters (a big schema reads as blocks, not one tangle); the ones with no link
/// wait in rows below.
fn place(s: &mut Scene, moved: &BTreeMap<String, (i32, i32)>) {
    let pairs: Vec<(usize, usize)> = s.edges.iter().map(|e| (e.from, e.to)).collect();
    let cluster = clusters::clusters(s.nodes.len(), &pairs, CLUSTER_SIZE);
    let lnodes: Vec<LNode> = s
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| LNode {
            key: n.key.clone(),
            size: n.size,
            group: clusters::group_name(cluster[i]),
        })
        .collect();
    let ledges: Vec<LEdge> = s
        .edges
        .iter()
        .filter(|e| e.from != e.to)
        .map(|e| LEdge {
            upper: e.to,
            lower: e.from,
        })
        .collect();
    let linked: Vec<bool> = (0..s.nodes.len())
        .map(|i| {
            s.edges
                .iter()
                .any(|e| e.from != e.to && (e.from == i || e.to == i))
        })
        .collect();
    let mut auto = layout::layout_with(
        &lnodes,
        &ledges,
        false,
        &LayoutOptions {
            horizontal: true,
            node_gap: NODE_GAP,
            layer_gap: LAYER_GAP,
            aspect: None,
        },
    )
    .pos;
    let bottom = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].y + s.nodes[i].size.cy)
        .max()
        .map_or(0, |b| b + NODE_GAP * 2);
    let left = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].x)
        .min()
        .unwrap_or(0);
    let right = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].x + s.nodes[i].size.cx)
        .max()
        .unwrap_or(0);
    // The loose tables in rows as wide as the linked ones (at least 1800 px), not in one endless line.
    let limit = (right - left).max(1800);
    let (mut x, mut y, mut row_h) = (left, bottom, 0);
    for i in 0..s.nodes.len() {
        if !linked[i] {
            if x > left && x - left + s.nodes[i].size.cx > limit {
                x = left;
                y += row_h + NODE_GAP;
                row_h = 0;
            }
            auto[i] = Point::new(x, y);
            x += s.nodes[i].size.cx + NODE_GAP;
            row_h = row_h.max(s.nodes[i].size.cy);
        }
    }
    for (n, p) in s.nodes.iter_mut().zip(&auto) {
        n.pos = moved.get(&n.key).map_or(*p, |(x, y)| Point::new(*x, *y));
    }
}

/// The most tables a cluster of the layout holds.
const CLUSTER_SIZE: usize = 24;

// ---- the dialog ------------------------------------------------------------------------------

use std::cell::RefCell;
use std::rc::Rc;

/// The dialog's state.
pub struct State {
    pub model: DiagramModel,
    pub subject: Subject,
    pub moved: BTreeMap<String, (i32, i32)>,
    pub applied: bool,
}

#[derive(Clone)]
pub struct DiagramDialog {
    pub form: ComponentId,
    pub ide: ComponentId,
    pub state: Rc<RefCell<State>>,
    pub view: ComponentId,
    pub status: ComponentId,
    pub forward_for: ComponentId,
}

const DIALECTS: &[(&str, Dialect)] = &[
    ("PostgreSQL", Dialect::Postgres),
    ("MySQL", Dialect::MySql),
    ("SQLite", Dialect::Sqlite),
    ("DuckDB", Dialect::DuckDb),
    ("Standard SQL", Dialect::Generic),
];

impl DiagramDialog {
    pub fn new(app: &mut App, ide: ComponentId, subject: Subject) -> DiagramDialog {
        let mut model = DiagramModel::new(subject.dialect, ddl::defs_of(&subject.schema));
        model.views = subject.views.clone();
        if let Some((from, tables)) = subject.model_tables.clone() {
            model.import_tables(from, tables);
            model.undo.clear();
        }
        let moved = subject.positions.clone();
        let title = if subject.spec.is_some() {
            format!("Schema Diagram: {}", subject.name)
        } else {
            "New Schema Diagram".to_string()
        };
        let f = ui::form(app, &title, 1180, 740);
        let bar = ui::panel(app, f, f, Align::Top, 36);
        let bottom = ui::panel(app, f, f, Align::Bottom, 40);
        let status = ui::label(app, f, bottom, "", 12, 11, 700);
        let close = ui::dialog_buttons(app, f, bottom, &[("Close", ModalResult::Cancel, 90)]);
        let _ = close;
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let tools = iconbar::icon_bar(
            app,
            f,
            bar,
            "DgDlg",
            vec![
                tool(
                    "table",
                    "table-properties",
                    "Add Table",
                    "Insert",
                    "add a new table to the schema",
                ),
                tool(
                    "column",
                    "list-plus",
                    "Add Column",
                    "",
                    "add a column to the selected table",
                ),
                tool(
                    "rename",
                    "pencil",
                    "Rename",
                    "F2",
                    "rename the selected table or column",
                ),
                tool(
                    "delete",
                    "trash",
                    "Delete",
                    "Delete",
                    "delete the selected table or column",
                ),
                SEP,
                tool(
                    "undo",
                    "undo-2",
                    "Undo",
                    "",
                    "undo the last change to the schema",
                ),
                SEP,
                tool("fit", "scan", "Fit", "", "zoom to show the whole diagram"),
                tool(
                    "zoom_in",
                    "zoom-in",
                    "Zoom In",
                    "",
                    "make the diagram larger",
                ),
                tool(
                    "zoom_out",
                    "zoom-out",
                    "Zoom Out",
                    "",
                    "make the diagram smaller",
                ),
                SEP,
                tool(
                    "image",
                    "image-down",
                    "Save Image",
                    "",
                    "save the diagram as an image",
                ),
                tool(
                    "doc",
                    "file-text",
                    "Document",
                    "",
                    "write a document describing the schema",
                ),
                tool(
                    "script",
                    "file-code",
                    "Script",
                    "",
                    "show the SQL script of the schema",
                ),
                SEP,
                tool(
                    "open_model",
                    "folder-open",
                    "Open Model",
                    "",
                    "open a saved ER model file (*.erm.json) in this diagram",
                ),
                tool(
                    "save_model",
                    "save",
                    "Save Model",
                    "",
                    "save the diagram as an ER model file (tables, keys, indexes, views, box positions)",
                ),
                tool(
                    "layout",
                    "layout-grid",
                    "Auto-Layout",
                    "",
                    "arrange the boxes again: tables linked by foreign keys form clusters",
                ),
                tool(
                    "sync",
                    "git-compare",
                    "Match a Database",
                    "",
                    "choose a connection: the review script then alters it to match this diagram",
                ),
                tool(
                    "migration",
                    "file-output",
                    "Migration Files",
                    "",
                    "write the pending changes as a versioned up/down migration (timestamped, Flyway or Liquibase)",
                ),
            ],
        );
        tools.place(app, Rect::bounds(4, 3, tools.width, 30));
        let mut x = 8 + tools.width;
        let b_apply = ui::button(app, f, bar, "Re&view and Apply...", x, 5, 150);
        x += 154;
        let items: Vec<&str> = DIALECTS.iter().map(|(n, _)| *n).collect();
        let current = DIALECTS
            .iter()
            .find(|(_, d)| *d == subject.dialect)
            .map_or("PostgreSQL", |(n, _)| *n);
        ui::label(app, f, bar, "Script for:", x + 8, 10, 70);
        let forward_for = ui::combo(app, f, bar, &items, current, x + 80, 6, 130, true);
        let view = app.create_control::<DiagramView>(Some(f), f);
        {
            let v = &mut app[view];
            v.ctl.set_align(Align::Client);
            v.links = true;
            v.row_drag = true;
            v.message = "An empty schema: Add Table, or right-click.".into();
        }
        let d = DiagramDialog {
            form: f,
            ide,
            state: Rc::new(RefCell::new(State {
                model,
                subject,
                moved,
                applied: false,
            })),
            view: view.id(),
            status,
            forward_for,
        };
        let dd = d.clone();
        tools.on(app, "table", move |app| dd.add_table(app));
        let dd = d.clone();
        tools.on(app, "column", move |app| dd.add_column(app, None));
        let dd = d.clone();
        tools.on(app, "rename", move |app| dd.rename_selected(app));
        let dd = d.clone();
        tools.on(app, "delete", move |app| dd.delete_selected(app));
        let dd = d.clone();
        tools.on(app, "undo", move |app| {
            dd.state.borrow_mut().model.undo();
            dd.redraw(app, false);
        });
        let dd = d.clone();
        tools.on(app, "fit", move |app| {
            if let Some(v) = app.get_mut::<DiagramView>(dd.view) {
                v.fit_within(0.5);
            }
        });
        for (name, factor) in [("zoom_in", 1.2), ("zoom_out", 1.0 / 1.2)] {
            let dd = d.clone();
            tools.on(app, name, move |app| {
                if let Some(v) = app.get_mut::<DiagramView>(dd.view) {
                    let z = v.zoom();
                    v.set_zoom(z * factor, None);
                }
            });
        }
        let dd = d.clone();
        tools.on(app, "image", move |app| dd.export_image(app));
        let dd = d.clone();
        tools.on(app, "doc", move |app| dd.document(app));
        let dd = d.clone();
        tools.on(app, "script", move |app| dd.show_script(app));
        let dd = d.clone();
        tools.on(app, "open_model", move |app| dd.open_model(app));
        let dd = d.clone();
        tools.on(app, "save_model", move |app| dd.save_model(app));
        let dd = d.clone();
        tools.on(app, "layout", move |app| {
            dd.state.borrow_mut().moved.clear();
            dd.redraw(app, true);
        });
        let dd = d.clone();
        tools.on(app, "sync", move |app| dd.match_database(app));
        let dd = d.clone();
        tools.on(app, "migration", move |app| dd.export_migration(app));
        let dd = d.clone();
        ui::on_click(app, b_apply, move |app| dd.apply(app));
        // The view.
        let dd = d.clone();
        app[view]
            .on_link
            .set(move |app, sender, a: &mut DiagramLinkArgs| {
                let (a, dd) = (a.clone(), dd.clone());
                app.defer_until_back(sender.base().id(), move |app| dd.link(app, &a));
            });
        let dd = d.clone();
        app[view]
            .on_context
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let (a, dd) = (a.clone(), dd.clone());
                app.defer_until_back(sender.base().id(), move |app| dd.context_menu(app, &a));
            });
        let dd = d.clone();
        app[view].on_command.set(
            move |app, sender, a: &mut crate::designer::uml::view::DiagramCommandArgs| {
                let (a, dd) = (a.clone(), dd.clone());
                app.defer_until_back(sender.base().id(), move |app| {
                    dd.command(app, &a.command, &a.keys, a.edge.clone())
                });
            },
        );
        let dd = d.clone();
        app[view].on_changed.set(move |app, _, _| {
            let positions = app
                .get::<DiagramView>(dd.view)
                .map(|v| v.positions())
                .unwrap_or_default();
            dd.state.borrow_mut().moved = positions
                .into_iter()
                .map(|(k, p)| (k, (p.x, p.y)))
                .collect();
        });
        d
    }

    fn selected_table(&self, app: &App) -> Option<String> {
        app.get::<DiagramView>(self.view)
            .and_then(|v| v.selected_keys().into_iter().next())
    }

    fn say(&self, app: &mut App, text: &str) {
        if let Some(l) = app.get_mut::<Label>(self.status) {
            l.set_caption(text);
        }
    }

    /// The scene and the status from the model; `fit` zooms to the whole diagram.
    pub fn redraw(&self, app: &mut App, fit: bool) {
        let (scene, summary) = {
            let st = self.state.borrow();
            let scene = st.model.scene(app.metrics(), &st.moved);
            let s = st.model.script();
            let problems = st.model.problems();
            let summary = if let Some(p) = problems.first() {
                format!("{} problem(s): {p}", problems.len())
            } else if s.statements.is_empty() {
                "No changes yet: right-click a table or a column; drag from one column to another to make a foreign key.".to_string()
            } else {
                format!(
                    "{} pending statement(s){}.",
                    s.statements.len(),
                    if s.dangerous() {
                        ", some lose data"
                    } else {
                        ""
                    }
                )
            };
            (scene, summary)
        };
        let sel = app
            .get::<DiagramView>(self.view)
            .map(|v| v.selected_keys())
            .unwrap_or_default();
        if let Some(v) = app.get_mut::<DiagramView>(self.view) {
            v.set_scene(scene, &sel);
            if fit {
                v.fit_within(0.75);
            }
        }
        self.say(app, &summary);
    }

    fn ask(&self, app: &mut App, caption: &str, prompt: &str, initial: &str) -> Option<String> {
        let mut v = initial.to_string();
        if ccl::dialogs::input_query(app, caption, prompt, &mut v) && !v.trim().is_empty() {
            Some(v.trim().to_string())
        } else {
            None
        }
    }

    fn fail(&self, app: &mut App, e: String) {
        app.show_message(&e);
    }

    pub fn add_table(&self, app: &mut App) {
        let Some(name) = self.ask(app, "Add Table", "Table name:", "new_table") else {
            return;
        };
        let r = self.state.borrow_mut().model.add_table(&name);
        match r {
            Ok(_) => self.redraw(app, false),
            Err(e) => self.fail(app, e),
        }
    }

    pub fn add_column(&self, app: &mut App, table: Option<String>) {
        let Some(t) = table.or_else(|| self.selected_table(app)) else {
            self.fail(app, "Select a table first.".into());
            return;
        };
        let Some(spec) = self.ask(
            app,
            "Add Column",
            "Column name and type (name type):",
            "name text",
        ) else {
            return;
        };
        let (name, ty) = spec
            .split_once(char::is_whitespace)
            .map_or((spec.as_str(), ""), |(a, b)| (a, b.trim()));
        let r = self.state.borrow_mut().model.add_column(&t, name, ty);
        match r {
            Ok(()) => self.redraw(app, false),
            Err(e) => self.fail(app, e),
        }
    }

    fn rename_selected(&self, app: &mut App) {
        match self.selected_table(app) {
            Some(t) => self.rename_table(app, &t),
            None => self.fail(app, "Select a table first.".into()),
        }
    }

    pub fn rename_table(&self, app: &mut App, t: &str) {
        let Some(new) = self.ask(app, "Rename Table", "New name:", &ddl_bare(t)) else {
            return;
        };
        let r = self.state.borrow_mut().model.rename_table(t, &new);
        match r {
            Ok(()) => self.redraw(app, false),
            Err(e) => self.fail(app, e),
        }
    }

    fn delete_selected(&self, app: &mut App) {
        let edge = app
            .get::<DiagramView>(self.view)
            .and_then(|v| v.selected_edge_key());
        if let Some(k) = edge {
            self.delete_edge(app, &k);
            return;
        }
        let Some(t) = self.selected_table(app) else {
            self.fail(app, "Select a table or a line first.".into());
            return;
        };
        self.delete_table(app, &t);
    }

    pub fn delete_table(&self, app: &mut App, t: &str) {
        let r = app.message_dlg(
            "Final Forge",
            &format!(
                "Delete table {t} from the diagram? Applying it drops the table and its rows."
            ),
            ccl::types::MsgDlgType::Warning,
            ccl::types::MsgDlgButtons::of(&[ccl::types::MsgDlgBtn::Yes, ccl::types::MsgDlgBtn::No]),
        );
        if r == ModalResult::Yes {
            self.state.borrow_mut().model.delete_table(t);
            self.redraw(app, false);
        }
    }

    fn delete_edge(&self, app: &mut App, key: &str) {
        if let Some((from, cols, to)) = erd::parse_relationship_key(key) {
            self.state
                .borrow_mut()
                .model
                .delete_foreign_key(&from, &cols, &to);
            self.redraw(app, false);
        }
    }

    /// A row dragged onto another: a foreign key from the first to the second.
    pub fn link(&self, app: &mut App, a: &DiagramLinkArgs) {
        let r = self.state.borrow_mut().model.add_foreign_key(
            &a.from_key,
            &a.from_port,
            &a.to_key,
            &a.to_port,
        );
        match r {
            Ok(()) => self.redraw(app, false),
            Err(e) => self.fail(app, e),
        }
    }

    fn command(&self, app: &mut App, command: &str, keys: &[String], edge: Option<String>) {
        match command {
            "delete" => {
                if let Some(e) = edge {
                    self.delete_edge(app, &e);
                } else if let Some(k) = keys.first() {
                    self.delete_table(app, k);
                }
            }
            "rename" => {
                if let Some(k) = keys.first() {
                    self.rename_table(app, k);
                }
            }
            "insert" => self.add_table(app),
            _ => {}
        }
    }

    fn context_menu(&self, app: &mut App, hit: &DiagramHitArgs) {
        #[derive(Clone)]
        enum Act {
            AddTable,
            AddColumn(String),
            RenameTable(String),
            DeleteTable(String),
            RenameColumn(String, String),
            ChangeType(String, String),
            TogglePk(String, String),
            ToggleNotNull(String, String),
            DeleteColumn(String, String),
            DeleteEdge(String),
            OnDelete(String, String),
            Fit,
        }
        let popup = app.create::<PopupMenu>(Some(self.form)).id();
        let mut acts: Vec<(ComponentId, Act)> = Vec::new();
        let mut add = |app: &mut App, caption: &str, a: Option<Act>| {
            let item = app.create_menu_item(Some(self.form), popup, caption);
            if let Some(a) = a {
                acts.push((item.id(), a));
            }
        };
        if let Some(k) = hit.edge_key.clone() {
            add(app, "Delete &Foreign Key", Some(Act::DeleteEdge(k.clone())));
            add(app, "-", None);
            for action in ["CASCADE", "SET NULL", "RESTRICT", "NO ACTION"] {
                add(
                    app,
                    &format!("ON DELETE {action}"),
                    Some(Act::OnDelete(k.clone(), action.to_string())),
                );
            }
        } else if let Some(t) = hit.key.clone() {
            if let Some(c) = hit.port.clone() {
                add(
                    app,
                    "&Rename Column...",
                    Some(Act::RenameColumn(t.clone(), c.clone())),
                );
                add(
                    app,
                    "Change &Type...",
                    Some(Act::ChangeType(t.clone(), c.clone())),
                );
                add(
                    app,
                    "&Primary Key",
                    Some(Act::TogglePk(t.clone(), c.clone())),
                );
                add(
                    app,
                    "&Not Null",
                    Some(Act::ToggleNotNull(t.clone(), c.clone())),
                );
                add(app, "&Delete Column", Some(Act::DeleteColumn(t.clone(), c)));
                add(app, "-", None);
            }
            add(app, "Add &Column...", Some(Act::AddColumn(t.clone())));
            add(app, "Re&name Table...", Some(Act::RenameTable(t.clone())));
            add(app, "Delete &Table", Some(Act::DeleteTable(t)));
        } else {
            add(app, "Add &Table...", Some(Act::AddTable));
            add(app, "&Fit to Window", Some(Act::Fit));
        }
        let pos = app.client_to_form(self.view, hit.pos);
        let chosen = app.popup(popup, self.form, pos, Some(self.view));
        app.destroy(popup);
        let Some(act) = chosen
            .and_then(|c| acts.iter().find(|(i, _)| *i == c))
            .map(|(_, a)| a.clone())
        else {
            return;
        };
        match act {
            Act::AddTable => self.add_table(app),
            Act::AddColumn(t) => self.add_column(app, Some(t)),
            Act::RenameTable(t) => self.rename_table(app, &t),
            Act::DeleteTable(t) => self.delete_table(app, &t),
            Act::RenameColumn(t, c) => {
                if let Some(new) = self.ask(app, "Rename Column", "New name:", &c) {
                    let r = self.state.borrow_mut().model.rename_column(&t, &c, &new);
                    match r {
                        Ok(()) => self.redraw(app, false),
                        Err(e) => self.fail(app, e),
                    }
                }
            }
            Act::ChangeType(t, c) => {
                let current = self
                    .state
                    .borrow()
                    .model
                    .table(&t)
                    .and_then(|x| x.column(&c).map(|c| c.data_type.clone()))
                    .unwrap_or_default();
                if let Some(ty) = self.ask(app, "Change Type", "Type:", &current) {
                    self.state.borrow_mut().model.set_column_type(&t, &c, &ty);
                    self.redraw(app, false);
                }
            }
            Act::TogglePk(t, c) => {
                self.state.borrow_mut().model.toggle_primary_key(&t, &c);
                self.redraw(app, false);
            }
            Act::ToggleNotNull(t, c) => {
                self.state.borrow_mut().model.toggle_not_null(&t, &c);
                self.redraw(app, false);
            }
            Act::DeleteColumn(t, c) => {
                self.state.borrow_mut().model.delete_column(&t, &c);
                self.redraw(app, false);
            }
            Act::DeleteEdge(k) => self.delete_edge(app, &k),
            Act::OnDelete(k, action) => {
                if let Some((from, cols, to)) = erd::parse_relationship_key(&k) {
                    self.state
                        .borrow_mut()
                        .model
                        .set_delete_action(&from, &cols, &to, &action);
                    self.redraw(app, false);
                }
            }
            Act::Fit => {
                if let Some(v) = app.get_mut::<DiagramView>(self.view) {
                    v.fit_within(0.5);
                }
            }
        }
    }

    fn target_dialect(&self, app: &App) -> Dialect {
        let name = app
            .get::<ComboBox>(self.forward_for)
            .map(|c| c.text().to_string())
            .unwrap_or_default();
        DIALECTS
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(Dialect::Generic, |(_, d)| *d)
    }

    /// The whole diagram as a script for a new database of the chosen kind.
    pub fn show_script(&self, app: &mut App) {
        let d = self.target_dialect(app);
        let (forward, pending, own) = {
            let st = self.state.borrow();
            (
                st.model.forward_script(d),
                st.model.script(),
                st.model.dialect,
            )
        };
        if d == own
            && pending.statements.len() < forward.statements.len()
            && self.state.borrow().subject.spec.is_some()
        {
            // For the connection's own kind there are two scripts: what is pending, and the whole schema.
            let answer = app.message_dlg("Final Forge", "Show the changes still to be applied (Yes) or the whole diagram as a script for a new database (No)?", ccl::types::MsgDlgType::Confirmation, ccl::types::MsgDlgButtons::of(&[ccl::types::MsgDlgBtn::Yes, ccl::types::MsgDlgBtn::No, ccl::types::MsgDlgBtn::Cancel]));
            match answer {
                ModalResult::Yes => {
                    script::preview(app, "Pending changes", None, &pending);
                }
                ModalResult::No => {
                    script::preview(
                        app,
                        "The schema as a script for a new database",
                        None,
                        &forward,
                    );
                }
                _ => {}
            }
            return;
        }
        script::preview(
            app,
            "The schema as a script for a new database",
            None,
            &forward,
        );
    }

    pub fn export_image(&self, app: &mut App) {
        let mut name = format!(
            "{}.erd.svg",
            self.state.borrow().subject.name.replace(' ', "_")
        );
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            "SVG drawing (*.svg)|*.svg|PNG picture (*.png)|*.png",
            "svg",
            "Export Schema Diagram",
            "",
            true,
        ) {
            return;
        }
        let scene = app.get::<DiagramView>(self.view).map(|v| v.scene().clone());
        let Some(scene) = scene else { return };
        match crate::designer::ide::bindings_ui::export_scene(
            app,
            &scene,
            std::path::Path::new(&name),
        ) {
            Ok(()) => self.say(app, &format!("Exported to {name}.")),
            Err(e) => self.fail(app, format!("Could not export the diagram: {e}")),
        }
    }

    pub fn document(&self, app: &mut App) {
        let (text, title) = {
            let st = self.state.borrow();
            (
                schemadoc::markdown(
                    &st.model.schema(),
                    &format!("The {} schema", st.subject.name),
                ),
                st.subject.name.clone(),
            )
        };
        let mut name = format!("{}.md", title.replace(' ', "_"));
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            "Markdown (*.md)|*.md",
            "md",
            "Document the Schema",
            "",
            true,
        ) {
            return;
        }
        match std::fs::write(&name, text) {
            Ok(()) => self.say(app, &format!("Documented in {name}.")),
            Err(e) => self.fail(app, format!("{name}: {e}")),
        }
    }

    /// The model file of the diagram as it is now.
    fn model_file(&self, app: &App) -> ModelFile {
        let st = self.state.borrow();
        let tables: Vec<TableDef> = st.model.work.iter().map(|e| e.table.clone()).collect();
        let mut f = ModelFile::new(&st.subject.name, st.model.dialect).with_tables(&tables);
        f.views = st.model.views.clone();
        f.filter = st.subject.filter.clone().unwrap_or_default();
        f.source = if st.subject.spec.is_some() {
            st.subject.name.clone()
        } else {
            String::new()
        };
        let positions = app
            .get::<DiagramView>(self.view)
            .map(|v| v.positions())
            .unwrap_or_default();
        f.positions = if positions.is_empty() {
            st.moved.clone()
        } else {
            positions
                .into_iter()
                .map(|(k, p)| (k, (p.x, p.y)))
                .collect()
        };
        f
    }

    pub fn save_model(&self, app: &mut App) {
        let mut name = format!(
            "{}.{}",
            self.state
                .borrow()
                .subject
                .name
                .replace([' ', '(', ')', '/', '\\'], "_"),
            dbmodel::file::EXTENSION
        );
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            "ER model (*.erm.json)|*.erm.json|All files (*.*)|*.*",
            "json",
            "Save ER Model",
            "",
            true,
        ) {
            return;
        }
        let f = self.model_file(app);
        match f.save(std::path::Path::new(&name)) {
            Ok(()) => self.say(
                app,
                &format!(
                    "Model saved: {name} ({} tables, {} views).",
                    f.tables.len(),
                    f.views.len()
                ),
            ),
            Err(e) => self.fail(app, format!("{name}: {e}")),
        }
    }

    pub fn open_model(&self, app: &mut App) {
        let mut name = String::new();
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            "ER model (*.erm.json)|*.erm.json|All files (*.*)|*.*",
            "json",
            "Open ER Model",
            "",
            false,
        ) {
            return;
        }
        let f = match ModelFile::load(std::path::Path::new(&name)) {
            Ok(f) => f,
            Err(e) => {
                self.fail(app, e);
                return;
            }
        };
        {
            let mut st = self.state.borrow_mut();
            st.model.import_tables(f.dialect(), f.table_defs());
            st.model.views = f.views.clone();
            st.moved = f.positions.clone();
        }
        self.redraw(app, true);
        let pending = self.state.borrow().model.script().statements.len();
        self.say(app, &format!("Model opened: {} tables, {} views; {pending} statement(s) would make a database like it.", f.tables.len(), f.views.len()));
    }

    /// Compares the diagram with a live database: afterwards the review script alters that database
    /// so that it matches the diagram.
    pub fn match_database(&self, app: &mut App) {
        let ide = self.ide;
        let names = with_feature::<super::DbExplorerFeature, _>(app, ide, |f, _, _| {
            f.definitions()
                .into_iter()
                .map(|(d, _)| d.name)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        if names.is_empty() {
            app.show_message("There are no connections in the Database Explorer: add one first.");
            return;
        }
        let Some(pick) = dbmodel::dialogs::pick_one(
            app,
            "Match a Database",
            "The database to alter so that it matches this diagram:",
            &names,
        ) else {
            return;
        };
        let read = with_feature::<DbDesignerFeature, _>(app, ide, |f, ide, app| {
            f.reload(ide, app, &pick);
            f.target(ide, app, &pick)
        })
        .unwrap_or_else(|| Err("The IDE is busy.".into()));
        let t = match read {
            Ok(t) => t,
            Err(e) => {
                self.fail(app, format!("{pick}: {e}"));
                return;
            }
        };
        let dialect = script::dialect_of(t.spec.engine);
        {
            let mut st = self.state.borrow_mut();
            let (from, tables) = (
                st.model.dialect,
                st.model
                    .work
                    .iter()
                    .map(|e| e.table.clone())
                    .collect::<Vec<_>>(),
            );
            let views = std::mem::take(&mut st.model.views);
            st.model = DiagramModel::new(dialect, ddl::defs_of(&t.schema));
            st.model.views = views;
            st.model.import_tables(from, tables);
            st.subject.spec = Some(t.spec.clone());
            st.subject.name = t.name.clone();
            st.subject.dialect = dialect;
            st.subject.schema = t.schema.clone();
        }
        self.redraw(app, false);
        let (n, risky) = {
            let s = self.state.borrow().model.script();
            (s.statements.len(), s.dangerous())
        };
        self.say(app, &format!("Compared with {pick}: {n} statement(s) would make it match{}. Review and Apply runs them.", if risky { " (some lose data)" } else { "" }));
    }

    /// The pending changes as migration files.
    pub fn export_migration(&self, app: &mut App) {
        let (m, d, name, problems) = {
            let st = self.state.borrow();
            (
                st.model.migration(),
                st.model.dialect,
                st.subject.name.clone(),
                st.model.problems(),
            )
        };
        if !problems.is_empty() {
            app.show_message(&format!("Fix this first:\n\n{}", problems.join("\n")));
            return;
        }
        if m.up.statements.is_empty() {
            app.show_message("There are no pending changes to write: use Match a Database first, or edit the diagram.");
            return;
        }
        dbmodel::dialogs::export_migration(app, d, &format!("{name} changes"), &m);
    }

    /// Review and Apply: the pending script, then the run.
    pub fn apply(&self, app: &mut App) {
        let (problems, script, spec, dialect, name, read_only) = {
            let st = self.state.borrow();
            (
                st.model.problems(),
                st.model.script(),
                st.subject.spec.clone(),
                st.model.dialect,
                st.subject.name.clone(),
                st.subject.read_only,
            )
        };
        if read_only {
            app.show_message(
                &crate::designer::ide::features::dbexplorer::guard::read_only_text(
                    &name,
                    "Applying the diagram",
                ),
            );
            return;
        }
        let Some(spec) = spec else {
            app.show_message("This diagram is not attached to a database, so there is nothing to apply it to.\n\nScript... (Write Migration Files) writes the changes as SQL files to run where you like. To apply them here, open the diagram from a connection in the Database Explorer.");
            return;
        };
        if !problems.is_empty() {
            app.show_message(&format!("Fix this first:\n\n{}", problems.join("\n")));
            return;
        }
        if script.statements.is_empty() {
            app.show_message("There is nothing to apply.");
            return;
        }
        if script::preview(app, &format!("Apply to {name}"), Some(&name), &script) != Choice::Apply
        {
            return;
        }
        match script::run(app, &spec, dialect, &script) {
            Ok(r) if r.done => {
                let ide = self.ide;
                let fresh = with_feature::<DbDesignerFeature, _>(app, ide, |f, ide, app| {
                    f.reload(ide, app, &name);
                    f.target(ide, app, &name)
                })
                .and_then(Result::ok);
                if let Some(t) = fresh {
                    let mut st = self.state.borrow_mut();
                    let (schema, objects) = match st
                        .subject
                        .filter
                        .as_ref()
                        .and_then(|f| dbmodel::reverse::apply(&t.schema, &t.objects, f).ok())
                    {
                        Some(f) => (f.schema, f.objects),
                        None => (t.schema, t.objects),
                    };
                    st.model = DiagramModel::new(dialect, ddl::defs_of(&schema));
                    st.model.views = dbmodel::reverse::views_of(&schema, &objects);
                    st.subject.schema = schema;
                    st.applied = true;
                }
                self.redraw(app, false);
                self.say(app, "Applied: the diagram is what the database has now.");
            }
            Ok(r) => app.show_message(&script::report_text(&r)),
            Err(e) => app.show_message(&format!("The script could not be run: {e}")),
        }
    }
}

/// Shows the diagram of `t`, modally.
pub fn run(app: &mut App, ide: ComponentId, t: &Target) {
    run_focused(app, ide, t, None);
}

/// [`run`] with the box of table `focus` selected and in view.
pub fn run_focused(app: &mut App, ide: ComponentId, t: &Target, focus: Option<&str>) {
    run_subject_focused(app, ide, Subject::of(t), focus);
}

/// Shows a diagram of `subject`, modally.
pub fn run_subject(app: &mut App, ide: ComponentId, subject: Subject) {
    run_subject_focused(app, ide, subject, None);
}

fn run_subject_focused(app: &mut App, ide: ComponentId, subject: Subject, focus: Option<&str>) {
    let key = focus.and_then(|f| subject.schema.table(f).map(|t| t.qualified_name()));
    let d = DiagramDialog::new(app, ide, subject);
    d.redraw(app, true);
    if let (Some(key), Some(v)) = (key, app.get_mut::<DiagramView>(d.view)) {
        v.select_keys(std::slice::from_ref(&key));
        v.reveal(&key);
    }
    app.sync();
    app.show_modal(d.form);
    app.destroy(d.form);
}
