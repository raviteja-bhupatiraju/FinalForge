//! Database data modules: a data module made from a database in one go
//! (the "Connect to Database..." wizard, [`super::ide`]'s `db_wizard_ui`)
//! and kept in step with it ("Refresh from Database").
//!
//! * A connection component for the database ([`ConnectionSpec`]: a
//!   SQLite file, a PostgreSQL or MySQL/MariaDB server, an ODBC
//!   data source or connection string).
//! * One table dataset and one `DataSource` per table or view chosen
//!   (`OrderItemsTable`, `OrderItemsSource`), with persistent fields made
//!   from the columns: display labels (`customer_id` reads "Customer
//!   ID"), widths and number formats from the declared types, primary key
//!   columns flagged `pfInKey`, `Required` from `NOT NULL` (without a
//!   default the database fills in), auto-increment columns read-only.
//! * Lookup fields for foreign keys whose table has an obvious display
//!   column (`name`, `title`, `description`, ...): `orders.customer_id`
//!   gets `customer_name`, Customer's name.
//! * Master-detail links for the foreign keys that own their rows (part
//!   of the detail's primary key, or `ON DELETE CASCADE`): the detail's
//!   `MasterSource`, `MasterFields` (`order_id=id`) and `IndexFieldNames`.
//!   Other foreign keys are lookups, so lookup tables stay unfiltered.
//!
//! [`generate`] is all of it, on any root (the designer's, or a data
//! module loaded headless); run again it only adds: new tables and
//! columns, and reports what the database no longer has (the ERD shows
//! those in red) without touching what the user changed.
//!
//! What the database looked like when the module was made is kept beside
//! the project in `.forge/erd/<module>.json` ([`ErdFile`]) with the
//! diagram's layout: the Data Diagram ([`super::erd`]) draws keys and
//! relationships from it without connecting, and a refresh tells new
//! tables from tables the user left out.
//!
//! Also here: the SQL of queries made from a table or a relationship
//! ([`select_sql`], [`join_sql`]) and the tables a query reads
//! ([`referenced_tables`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ccl::app::App;
use ccl::component::{ComponentId, ComponentStateFlag};
use ccl::db::schema::{self, ColumnInfo, ForeignKey, Schema, TableInfo, TableKind};
use ccl::db::{FieldKind, FieldType, PersistentField, ProviderFlag};
use ccl::reflect::Value;
use ccl::types::{Alignment, Point};
use serde::{Deserialize, Serialize};

use super::fields_editor::{self as fe, Kind};
use forge_sql::sqltools::{dialect::Dialect, reserved::needs_quotes};

pub use forge_sql::dbspec::*;

// ---- what the database looked like ---------------------------------------------

/// A column as remembered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub auto_increment: bool,
    pub default: Option<String>,
}

/// A foreign key as remembered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapForeignKey {
    pub name: String,
    pub columns: Vec<String>,
    pub ref_schema: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    pub on_delete: String,
}

/// A table or view as remembered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapTable {
    pub schema: String,
    pub name: String,
    pub view: bool,
    pub columns: Vec<SnapColumn>,
    pub primary_key: Vec<String>,
    pub foreign_keys: Vec<SnapForeignKey>,
}

/// A database's tables, keys and relationships as they were read (the
/// indexes are left out).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DbSnapshot {
    pub tables: Vec<SnapTable>,
}

impl DbSnapshot {
    pub fn of(s: &Schema) -> DbSnapshot {
        DbSnapshot {
            tables: s
                .tables
                .iter()
                .map(|t| SnapTable {
                    schema: t.schema.clone(),
                    name: t.name.clone(),
                    view: t.kind == TableKind::View,
                    columns: t
                        .columns
                        .iter()
                        .map(|c| SnapColumn {
                            name: c.name.clone(),
                            data_type: c.data_type.clone(),
                            nullable: c.nullable,
                            auto_increment: c.auto_increment,
                            default: c.default.clone(),
                        })
                        .collect(),
                    primary_key: t.primary_key.clone(),
                    foreign_keys: t
                        .foreign_keys
                        .iter()
                        .map(|f| SnapForeignKey {
                            name: f.name.clone(),
                            columns: f.columns.clone(),
                            ref_schema: f.ref_schema.clone(),
                            ref_table: f.ref_table.clone(),
                            ref_columns: f.ref_columns.clone(),
                            on_delete: f.on_delete.clone(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Back as CCL's schema (each column's field type read from its
    /// declared type).
    pub fn schema(&self) -> Schema {
        Schema {
            tables: self
                .tables
                .iter()
                .map(|t| TableInfo {
                    schema: t.schema.clone(),
                    name: t.name.clone(),
                    kind: if t.view {
                        TableKind::View
                    } else {
                        TableKind::Table
                    },
                    columns: t
                        .columns
                        .iter()
                        .map(|c| ColumnInfo {
                            name: c.name.clone(),
                            data_type: c.data_type.clone(),
                            kind: schema::kind_of_type(&c.data_type),
                            nullable: c.nullable,
                            default: c.default.clone(),
                            auto_increment: c.auto_increment,
                        })
                        .collect(),
                    primary_key: t.primary_key.clone(),
                    foreign_keys: t
                        .foreign_keys
                        .iter()
                        .map(|f| ForeignKey {
                            name: f.name.clone(),
                            columns: f.columns.clone(),
                            ref_schema: f.ref_schema.clone(),
                            ref_table: f.ref_table.clone(),
                            ref_columns: f.ref_columns.clone(),
                            on_update: String::new(),
                            on_delete: f.on_delete.clone(),
                        })
                        .collect(),
                    indexes: Vec::new(),
                })
                .collect(),
        }
    }
}

/// What the Data Diagram and the refresh remember of a data module:
/// where boxes were put, the zoom, the database as last read and the
/// tables the user left out.  `<project>/.forge/erd/<module>.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ErdFile {
    pub version: u32,
    /// The data module's name.
    pub module: String,
    /// Top-left corners of the boxes the user moved, by box key (the
    /// dataset's name).
    pub positions: BTreeMap<String, (i32, i32)>,
    pub zoom: f64,
    /// The database as last read (generation, refresh).
    pub schema: Option<DbSnapshot>,
    /// Tables not ticked in the wizard (a refresh does not add them).
    pub excluded: Vec<String>,
}

impl ErdFile {
    pub fn new(module: &str) -> Self {
        ErdFile {
            version: 1,
            module: module.to_string(),
            zoom: 1.0,
            ..Default::default()
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut f: ErdFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if f.zoom <= 0.0 {
            f.zoom = 1.0;
        }
        Ok(f)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        ccl::fsutil::write_atomic(
            path,
            serde_json::to_string_pretty(self).unwrap_or_default() + "\n",
        )
        .map_err(|e| e.to_string())
    }

    /// A component renamed: its box keeps its place.
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(p) = self.positions.remove(old) {
            self.positions.insert(new.to_string(), p);
        }
    }
}

/// Where data module `module_file`'s diagram file is kept:
/// `<project>/.forge/erd/<module>.json` (its folder standing in for a
/// project).  `None`: a module not saved yet.
pub fn erd_path(project: Option<&Path>, module_file: Option<&Path>) -> Option<PathBuf> {
    let file = module_file?;
    let base = project
        .map(Path::to_path_buf)
        .or_else(|| file.parent().map(Path::to_path_buf))?;
    let stem = file.file_stem()?.to_string_lossy().to_string();
    Some(base.join(".forge").join("erd").join(format!("{stem}.json")))
}

// ---- fields --------------------------------------------------------------------

/// `(10,2)` of `numeric(10,2)`: precision and scale.
fn precision(decl: &str) -> Option<(i32, i32)> {
    let inner = decl.split_once('(')?.1.split_once(')')?.0;
    let mut it = inner.split(',').map(|s| s.trim().parse::<i32>().ok());
    let p = it.next()??;
    let s = it.next().flatten().unwrap_or(0);
    Some((p, s))
}

/// The number format of a column: two decimals for money and prices, the
/// declared scale of a `numeric(p,s)`.
pub fn display_format(c: &ColumnInfo) -> String {
    if !matches!(
        c.kind,
        FieldKind::Float | FieldKind::Decimal | FieldKind::Currency
    ) {
        return String::new();
    }
    let d = c.data_type.to_ascii_lowercase();
    if d.starts_with("money") || d.starts_with("smallmoney") {
        return "#,##0.00".into();
    }
    if let Some((_, s)) = precision(&d).filter(|_| {
        d.starts_with("numeric")
            || d.starts_with("decimal")
            || d.starts_with("number")
            || d.starts_with("dec")
            || d.starts_with("fixed")
    }) {
        return if s > 0 {
            format!("#,##0.{}", "0".repeat(s.min(6) as usize))
        } else {
            "#,##0".into()
        };
    }
    let n = c.name.to_ascii_lowercase();
    if [
        "price", "amount", "total", "cost", "balance", "salary", "fee",
    ]
    .iter()
    .any(|w| n.contains(w))
    {
        return "#,##0.00".into();
    }
    String::new()
}

/// The persistent field of column `c` of `table`.
pub fn field_for_column(table: &TableInfo, c: &ColumnInfo) -> PersistentField {
    let mut f = PersistentField::for_field(&ccl::db::Field::new(c.name.clone(), c.kind));
    let label = label_of(&c.name);
    if label != c.name {
        f.display_label = label;
    }
    let d = c.data_type.to_ascii_lowercase();
    if c.kind == FieldKind::Text
        && (d.starts_with("varchar")
            || d.starts_with("char")
            || d.starts_with("character")
            || d.starts_with("nvarchar")
            || d.starts_with("nchar")
            || d.starts_with("varchar2"))
        && let Some((n, _)) = precision(&d)
    {
        f.display_width = n.clamp(4, 40);
    }
    f.display_format = display_format(c);
    let key = table
        .primary_key
        .iter()
        .any(|k| k.eq_ignore_ascii_case(&c.name));
    if key {
        f.ext.provider_flags.include(ProviderFlag::InKey);
    }
    f.ext.required =
        !c.nullable && !c.auto_increment && c.default.is_none() && table.kind == TableKind::Table;
    f.read_only = c.auto_increment || table.kind == TableKind::View;
    if c.kind == FieldKind::Boolean {
        f.alignment = Alignment::Center;
    }
    f
}

/// The column of `table` that names its rows, when one is obvious:
/// `name`, `title`, `description`, `label`, `caption`, or a `..._name`.
pub fn display_column(table: &TableInfo) -> Option<&ColumnInfo> {
    let text = |c: &&ColumnInfo| c.kind == FieldKind::Text;
    for want in [
        "name",
        "title",
        "full_name",
        "display_name",
        "description",
        "label",
        "caption",
    ] {
        if let Some(c) = table
            .columns
            .iter()
            .filter(text)
            .find(|c| c.name.eq_ignore_ascii_case(want))
        {
            return Some(c);
        }
    }
    table.columns.iter().filter(text).find(|c| {
        c.name.to_ascii_lowercase().ends_with("_name")
            || (c.name.ends_with("Name") && c.name.len() > 4)
    })
}

/// The name of a lookup field for foreign key column `fk_column` showing
/// `display` (`customer_id`, `name` -> `customer_name`).
pub fn lookup_field_name(fk_column: &str, display: &str) -> String {
    let lc = fk_column.to_ascii_lowercase();
    let stem = ["_id", "id", "_no", "_code", "_key"]
        .iter()
        .find_map(|s| {
            (lc.len() > s.len() && lc.ends_with(s)).then(|| &fk_column[..fk_column.len() - s.len()])
        })
        .unwrap_or(fk_column);
    let stem = stem.trim_end_matches('_');
    let camel = fk_column.chars().any(|c| c.is_uppercase()) && !fk_column.contains('_');
    if camel {
        format!("{stem}{}", pascal(display))
    } else {
        format!("{}_{}", stem, display.to_ascii_lowercase())
    }
}

// ---- the module's datasets -----------------------------------------------------

fn name_of(app: &App, id: ComponentId) -> String {
    app.get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

fn text_prop(app: &App, id: ComponentId, p: &str) -> String {
    app.get_dyn(id)
        .and_then(|c| c.get_prop(p))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

fn ref_prop(app: &App, id: ComponentId, p: &str) -> Option<ComponentId> {
    app.get_dyn(id)?.get_prop(p)?.as_ref().flatten()
}

/// Whether table name `a` (as a `TableName` says it) is table `t`.
pub fn same_table(a: &str, t: &TableInfo) -> bool {
    let (s, n) = schema::split_table_name(a);
    n.eq_ignore_ascii_case(&t.name) && (s.is_empty() || s.eq_ignore_ascii_case(&t.schema))
}

/// The `TableName` a dataset of `t` gets: the bare name where the schema
/// goes without saying (one schema, `public`, `main`), else
/// `schema.table`.
pub fn table_name_for(s: &Schema, t: &TableInfo) -> String {
    let one = s.tables.windows(2).all(|w| w[0].schema == w[1].schema);
    if one || t.schema.is_empty() || t.schema == "public" || t.schema == "main" || t.schema == "dbo"
    {
        t.name.clone()
    } else {
        t.qualified_name()
    }
}

/// The table datasets of `root` (those with a `TableName`): each with its
/// table name, in the module's order.
pub fn table_data_sets(app: &App, root: ComponentId) -> Vec<(ComponentId, String)> {
    app.registry
        .owned_by(root)
        .into_iter()
        .filter(|id| {
            app.get_dyn(*id)
                .is_some_and(|c| c.as_data_set().is_some() && c.has_prop("TableName"))
        })
        .map(|id| (id, text_prop(app, id, "TableName")))
        .filter(|(_, t)| !t.trim().is_empty())
        .collect()
}

/// The query datasets of `root` (those with `SQL`).
pub fn query_data_sets(app: &App, root: ComponentId) -> Vec<ComponentId> {
    app.registry
        .owned_by(root)
        .into_iter()
        .filter(|id| {
            app.get_dyn(*id)
                .is_some_and(|c| c.as_data_set().is_some() && c.has_prop("SQL"))
        })
        .collect()
}

/// The dataset of `root` on connection `conn` for table `t`.
pub fn data_set_of(
    app: &App,
    root: ComponentId,
    conn: Option<ComponentId>,
    t: &TableInfo,
) -> Option<ComponentId> {
    table_data_sets(app, root)
        .into_iter()
        .find(|(id, name)| {
            same_table(name, t) && (conn.is_none() || ref_prop(app, *id, "Connection") == conn)
        })
        .map(|(id, _)| id)
}

/// The first `DataSource` of `root` on dataset `ds`.
pub fn source_of(app: &App, root: ComponentId, ds: ComponentId) -> Option<ComponentId> {
    app.registry.owned_by(root).into_iter().find(|id| {
        app.get_dyn(*id)
            .is_some_and(|c| c.class_name() == "DataSource")
            && ref_prop(app, *id, "DataSet") == Some(ds)
    })
}

/// The connections of `root` (any engine).
pub fn connections(app: &App, root: ComponentId) -> Vec<ComponentId> {
    app.registry
        .owned_by(root)
        .into_iter()
        .filter(|id| ConnectionSpec::of_component(app, *id).is_some())
        .collect()
}

/// The connection of `root` reaching what `spec` reaches, or a new one
/// with its settings (owned by `root`, named after the database).
pub fn ensure_connection(
    app: &mut App,
    root: ComponentId,
    spec: &ConnectionSpec,
) -> Result<ComponentId, String> {
    let same = |a: &ConnectionSpec| {
        a.engine == spec.engine
            && a.database.trim().eq_ignore_ascii_case(spec.database.trim())
            && a.host.trim().eq_ignore_ascii_case(spec.host.trim())
            && a.dsn.trim() == spec.dsn.trim()
            && a.connection_string.trim() == spec.connection_string.trim()
    };
    if let Some(id) = connections(app, root)
        .into_iter()
        .find(|id| ConnectionSpec::of_component(app, *id).is_some_and(|s| same(&s)))
    {
        return Ok(id);
    }
    let class = spec.engine.connection_class();
    let mut c = app
        .classes
        .construct(&class)
        .ok_or_else(|| format!("unknown class {class}"))?;
    for (p, v) in spec.props() {
        c.set_prop(p, v).map_err(|e| format!("{p}: {e:?}"))?;
    }
    let name = free_name(app, root, &spec.component_name());
    c.base_mut().name = name;
    if designing(app, root) {
        c.base_mut().state.include(ComponentStateFlag::Designing);
    }
    c.base_mut()
        .set_design_position(Point::new(GRID_LEFT, GRID_TOP));
    Ok(app.insert_boxed(c, Some(root)))
}

fn designing(app: &App, root: ComponentId) -> bool {
    app.get_dyn(root).is_some_and(|c| c.base().is_designing())
}

// ---- generation ----------------------------------------------------------------

/// What [`generate`] makes.
#[derive(Clone, Debug, PartialEq)]
pub struct GenOptions {
    /// The tables and views (`schema.name` or `name`).
    pub tables: Vec<String>,
    /// Persistent fields from the columns.
    pub fields: bool,
    /// Lookup fields for foreign keys.
    pub lookups: bool,
    /// Master-detail links for owning foreign keys.
    pub master_detail: bool,
}

impl Default for GenOptions {
    fn default() -> Self {
        GenOptions {
            tables: Vec::new(),
            fields: true,
            lookups: true,
            master_detail: true,
        }
    }
}

impl GenOptions {
    /// Every table and view of `s`.
    pub fn all(s: &Schema) -> Self {
        GenOptions {
            tables: s.tables.iter().map(|t| t.qualified_name()).collect(),
            ..Default::default()
        }
    }
}

/// What [`generate`] did, for the status line and the summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GenReport {
    pub connection: String,
    /// Datasets made (with their data sources).
    pub added_data_sets: Vec<String>,
    /// `(dataset, field)` added to datasets that were there.
    pub added_fields: Vec<(String, String)>,
    /// Lookup fields made: `(dataset, field)`.
    pub lookups: Vec<(String, String)>,
    /// Master-detail links made: `(detail, master)`.
    pub links: Vec<(String, String)>,
    /// Datasets whose table the database no longer has.
    pub missing_tables: Vec<String>,
    /// `(dataset, field)` whose column the database no longer has.
    pub missing_fields: Vec<(String, String)>,
}

impl GenReport {
    /// One line for the status bar.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        let n = self.added_data_sets.len();
        if n > 0 {
            parts.push(format!("{n} table{} added", if n == 1 { "" } else { "s" }));
        }
        if !self.added_fields.is_empty() {
            parts.push(format!("{} new field(s)", self.added_fields.len()));
        }
        if !self.links.is_empty() {
            parts.push(format!("{} master-detail link(s)", self.links.len()));
        }
        if !self.lookups.is_empty() {
            parts.push(format!("{} lookup field(s)", self.lookups.len()));
        }
        if !self.missing_tables.is_empty() {
            parts.push(format!(
                "no longer in the database: {}",
                self.missing_tables.join(", ")
            ));
        }
        if !self.missing_fields.is_empty() {
            parts.push(format!(
                "columns gone: {}",
                self.missing_fields
                    .iter()
                    .map(|(d, f)| format!("{d}.{f}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if parts.is_empty() {
            "Up to date with the database.".into()
        } else {
            parts.join("; ") + "."
        }
    }
}

/// Where generated components start, and their spacing (data module
/// coordinates).
pub const GRID_LEFT: i32 = 24;
pub const GRID_TOP: i32 = 24;
pub const CELL_W: i32 = 150;
pub const CELL_H: i32 = 120;
pub const COLUMNS: usize = 4;

/// The foreign key of `t` that makes it a detail: one that owns its rows
/// (part of `t`'s primary key, or `ON DELETE CASCADE`) and refers to
/// another of `chosen`'s tables.
pub fn master_key<'a>(
    s: &'a Schema,
    t: &'a TableInfo,
    chosen: &dyn Fn(&TableInfo) -> bool,
) -> Option<(&'a ForeignKey, &'a TableInfo)> {
    let mut best: Option<(i32, &ForeignKey, &TableInfo)> = None;
    for fk in &t.foreign_keys {
        let Some(m) = referenced(s, fk) else { continue };
        if std::ptr::eq(m, t)
            || !chosen(m)
            || fk.columns.is_empty()
            || fk.columns.len() != fk.ref_columns.len()
        {
            continue;
        }
        let identifying = fk
            .columns
            .iter()
            .all(|c| t.primary_key.iter().any(|k| k.eq_ignore_ascii_case(c)));
        let cascade = fk.on_delete.eq_ignore_ascii_case("CASCADE");
        let score = if identifying {
            2
        } else if cascade {
            1
        } else {
            0
        };
        if score > 0 && best.is_none_or(|b| score > b.0) {
            best = Some((score, fk, m));
        }
    }
    best.map(|(_, fk, m)| (fk, m))
}

/// The table foreign key `fk` refers to.
pub fn referenced<'a>(s: &'a Schema, fk: &ForeignKey) -> Option<&'a TableInfo> {
    let name = if fk.ref_schema.is_empty() {
        fk.ref_table.clone()
    } else {
        format!("{}.{}", fk.ref_schema, fk.ref_table)
    };
    s.table(&name).or_else(|| s.table(&fk.ref_table))
}

/// Makes (or completes) data module `root` from database schema `s`:
/// on connection `conn` (owned by `root`), a dataset and a data source
/// for each of `o.tables`, their fields, lookups and master-detail links.
/// What is there already is kept as the user left it (only missing
/// fields are added).  The caller makes it one undo step.
pub fn generate(
    app: &mut App,
    root: ComponentId,
    conn: ComponentId,
    s: &Schema,
    o: &GenOptions,
) -> Result<GenReport, String> {
    let engine = app
        .get_dyn(conn)
        .and_then(|c| DbEngine::of_class(c.class_name()))
        .ok_or("not a connection")?;
    let mut report = GenReport {
        connection: name_of(app, conn),
        ..Default::default()
    };
    let wanted = |t: &TableInfo| {
        o.tables
            .iter()
            .any(|n| same_table(n, t) || n.eq_ignore_ascii_case(&t.qualified_name()))
    };
    // Masters before their details, then the module's order.
    let mut order: Vec<&TableInfo> = s.tables.iter().filter(|t| wanted(t)).collect();
    order.sort_by_key(|t| depth(s, t, &wanted));
    let design = designing(app, root);
    // The next free cells.
    let mut cell = app
        .registry
        .owned_by(root)
        .iter()
        .filter(|id| app.get_dyn(**id).is_some_and(|c| c.as_data_set().is_some()))
        .count();
    // Pass 1: a dataset and a data source per table.
    let mut sets: Vec<(&TableInfo, ComponentId, ComponentId)> = Vec::new();
    for t in &order {
        let (ds, src) = match data_set_of(app, root, Some(conn), t) {
            Some(ds) => {
                let src = match source_of(app, root, ds) {
                    Some(src) => src,
                    None => make_source(
                        app,
                        root,
                        ds,
                        &format!("{}Source", base_name(&t.name)),
                        design,
                    )?,
                };
                (ds, src)
            }
            None => {
                let view = t.kind == TableKind::View;
                let class = engine.table_class();
                let mut c = app
                    .classes
                    .construct(&class)
                    .ok_or_else(|| format!("unknown class {class}"))?;
                c.base_mut().name = free_name(app, root, &data_set_name(&t.name, view));
                if design {
                    c.base_mut().state.include(ComponentStateFlag::Designing);
                }
                let (x, y) = (
                    GRID_LEFT + (cell % COLUMNS) as i32 * CELL_W,
                    GRID_TOP + 72 + (cell / COLUMNS) as i32 * CELL_H,
                );
                c.base_mut().set_design_position(Point::new(x, y));
                cell += 1;
                c.set_prop("Connection", Value::Ref(Some(conn)))
                    .map_err(|e| format!("Connection: {e:?}"))?;
                c.set_prop("TableName", Value::Str(table_name_for(s, t)))
                    .map_err(|e| format!("TableName: {e:?}"))?;
                if view {
                    let _ = c.set_prop("ReadOnly", Value::Bool(true));
                }
                let ds = app.insert_boxed(c, Some(root));
                let src = make_source(
                    app,
                    root,
                    ds,
                    &format!("{}Source", base_name(&t.name)),
                    design,
                )?;
                if let Some(c) = app.get_dyn_mut(src) {
                    c.base_mut().set_design_position(Point::new(x, y + 56));
                }
                report.added_data_sets.push(name_of(app, ds));
                (ds, src)
            }
        };
        sets.push((t, ds, src));
    }
    // Pass 2: fields, lookups, links.
    for &(t, ds, _) in &sets {
        let ds_name = name_of(app, ds);
        let mut list = fe::items(app, ds, Kind::Fields);
        let was_empty = list.is_empty();
        let has = |list: &[Vec<(String, Value)>], n: &str| {
            list.iter()
                .any(|it| fe::text(it, "FieldName").eq_ignore_ascii_case(n))
        };
        let mut changed = false;
        if o.fields {
            for c in &t.columns {
                if !has(&list, &c.name) {
                    list.push(fe::streamed(field_for_column(t, c)));
                    if !was_empty {
                        report.added_fields.push((ds_name.clone(), c.name.clone()));
                    }
                    changed = true;
                }
            }
        }
        // Stored fields whose column is gone.
        for it in &list {
            let n = fe::text(it, "FieldName");
            let data = matches!(fe::text(it, "FieldKind").as_str(), "" | "fkData");
            if data && !n.is_empty() && t.column(&n).is_none() {
                report.missing_fields.push((ds_name.clone(), n));
            }
        }
        if o.lookups && o.fields {
            for fk in &t.foreign_keys {
                let Some(m) = referenced(s, fk) else { continue };
                if fk.columns.len() != 1 || std::ptr::eq(m, t) {
                    continue;
                }
                let Some(&(_, mds, _)) = sets.iter().find(|(x, _, _)| std::ptr::eq(*x, m)) else {
                    continue;
                };
                let Some(disp) = display_column(m) else {
                    continue;
                };
                let key = &fk.columns[0];
                let mds_name = name_of(app, mds);
                let exists = list.iter().any(|it| {
                    fe::text(it, "FieldKind") == "fkLookup"
                        && fe::text(it, "KeyFields").eq_ignore_ascii_case(key)
                        && fe::text(it, "LookupDataSet").eq_ignore_ascii_case(&mds_name)
                });
                if exists {
                    continue;
                }
                let mut name = lookup_field_name(key, &disp.name);
                if has(&list, &name) || t.column(&name).is_some() {
                    name = format!("{name}_lookup");
                }
                if has(&list, &name) {
                    continue;
                }
                let mut f =
                    PersistentField::lookup(&name, &mds_name, key, &fk.ref_columns[0], &disp.name);
                f.ext.data_type = FieldType::String;
                f.display_label = label_of(&lookup_stem(key));
                f.display_width = 20;
                // Right after its key field.
                let at = list
                    .iter()
                    .position(|it| fe::text(it, "FieldName").eq_ignore_ascii_case(key))
                    .map_or(list.len(), |i| i + 1);
                list.insert(at, fe::streamed(f));
                report.lookups.push((ds_name.clone(), name));
                changed = true;
            }
        }
        if changed {
            app.get_dyn_mut(ds)
                .ok_or("dataset vanished")?
                .set_prop("Fields", Value::Items(list))
                .map_err(|e| format!("Fields: {e:?}"))?;
        }
        if o.master_detail && ref_prop(app, ds, "MasterSource").is_none() {
            let chosen = |x: &TableInfo| sets.iter().any(|(y, _, _)| std::ptr::eq(*y, x));
            if let Some((fk, m)) = master_key(s, t, &chosen)
                && let Some(&(_, mds, msrc)) = sets.iter().find(|(x, _, _)| std::ptr::eq(*x, m))
            {
                let pairs: Vec<String> = fk
                    .columns
                    .iter()
                    .zip(&fk.ref_columns)
                    .map(|(d, m)| format!("{d}={m}"))
                    .collect();
                // The details in key order: the link's columns, then the
                // rest of the primary key.
                let mut index: Vec<String> = fk.columns.clone();
                for k in &t.primary_key {
                    if !index.iter().any(|i| i.eq_ignore_ascii_case(k)) {
                        index.push(k.clone());
                    }
                }
                let c = app.get_dyn_mut(ds).ok_or("dataset vanished")?;
                c.set_prop("MasterSource", Value::Ref(Some(msrc)))
                    .map_err(|e| format!("MasterSource: {e:?}"))?;
                c.set_prop("MasterFields", Value::Str(pairs.join(";")))
                    .map_err(|e| format!("MasterFields: {e:?}"))?;
                if text_prop(app, ds, "IndexFieldNames").is_empty() {
                    let _ = app
                        .get_dyn_mut(ds)
                        .map(|c| c.set_prop("IndexFieldNames", Value::Str(index.join(";"))));
                }
                report.links.push((ds_name.clone(), name_of(app, mds)));
            }
        }
    }
    // Datasets on this connection whose table is gone.
    for (id, tn) in table_data_sets(app, root) {
        if ref_prop(app, id, "Connection") == Some(conn)
            && !s.tables.iter().any(|t| same_table(&tn, t))
        {
            report.missing_tables.push(name_of(app, id));
        }
    }
    grow_to_fit(app, root);
    Ok(report)
}

/// `customer_id` -> `customer`: the foreign key column without its
/// `_id`.
fn lookup_stem(fk_column: &str) -> String {
    let lc = fk_column.to_ascii_lowercase();
    ["_id", "id", "_no", "_code", "_key"]
        .iter()
        .find_map(|s| {
            (lc.len() > s.len() && lc.ends_with(s)).then(|| {
                fk_column[..fk_column.len() - s.len()]
                    .trim_end_matches('_')
                    .to_string()
            })
        })
        .unwrap_or_else(|| fk_column.to_string())
}

/// How many masters (among the wanted tables) stand above `t`: masters
/// are made first.
fn depth(s: &Schema, t: &TableInfo, wanted: &dyn Fn(&TableInfo) -> bool) -> usize {
    let mut d = 0;
    let mut cur = t;
    for _ in 0..16 {
        match master_key(s, cur, wanted) {
            Some((_, m)) if !std::ptr::eq(m, t) => {
                d += 1;
                cur = m;
            }
            _ => break,
        }
    }
    d
}

fn make_source(
    app: &mut App,
    root: ComponentId,
    ds: ComponentId,
    name: &str,
    design: bool,
) -> Result<ComponentId, String> {
    let mut c = app
        .classes
        .construct("DataSource")
        .ok_or("no DataSource class")?;
    c.base_mut().name = free_name(app, root, name);
    if design {
        c.base_mut().state.include(ComponentStateFlag::Designing);
    }
    let p = app
        .get_dyn(ds)
        .map(|c| c.base().design_position())
        .unwrap_or_default();
    c.base_mut().set_design_position(Point::new(p.x, p.y + 56));
    c.set_prop("DataSet", Value::Ref(Some(ds)))
        .map_err(|e| format!("DataSet: {e:?}"))?;
    Ok(app.insert_boxed(c, Some(root)))
}

/// A designed data module grows to show every component.
fn grow_to_fit(app: &mut App, root: ComponentId) {
    let (mut w, mut h) = (0, 0);
    for id in app.registry.owned_by(root) {
        if let Some(c) = app.get_dyn(id).filter(|c| c.as_control().is_none()) {
            let p = c.base().design_position();
            w = w.max(p.x + CELL_W);
            h = h.max(p.y + 64);
        }
    }
    let Some(c) = app.get_dyn_mut(root) else {
        return;
    };
    if c.class_name() != "DataModule" {
        return;
    }
    let cw = c
        .get_prop("Width")
        .and_then(|v| v.to_text().parse::<i64>().ok())
        .unwrap_or(0);
    let ch = c
        .get_prop("Height")
        .and_then(|v| v.to_text().parse::<i64>().ok())
        .unwrap_or(0);
    if (w as i64) > cw {
        let _ = c.set_prop("Width", Value::Int(w as i64 + 16));
    }
    if (h as i64) > ch {
        let _ = c.set_prop("Height", Value::Int(h as i64 + 16));
    }
}

/// What a refresh makes: the tables the module has datasets for, and
/// the tables new since `previous` (not left out by the user).
pub fn refresh_options(
    app: &App,
    root: ComponentId,
    conn: ComponentId,
    s: &Schema,
    previous: Option<&ErdFile>,
) -> GenOptions {
    let mut tables: Vec<String> = Vec::new();
    for t in &s.tables {
        let present = data_set_of(app, root, Some(conn), t).is_some();
        let known = previous
            .and_then(|p| p.schema.as_ref())
            .is_some_and(|snap| {
                snap.tables.iter().any(|x| {
                    x.name.eq_ignore_ascii_case(&t.name) && x.schema.eq_ignore_ascii_case(&t.schema)
                })
            });
        let excluded = previous.is_some_and(|p| {
            p.excluded
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&t.qualified_name()))
        });
        if present || (!known && !excluded && previous.and_then(|p| p.schema.as_ref()).is_some()) {
            tables.push(t.qualified_name());
        }
    }
    GenOptions {
        tables,
        ..Default::default()
    }
}

/// The tables related to `chosen` by foreign keys (either way), with
/// them: the wizard's "Select Related".
pub fn related_tables(s: &Schema, chosen: &[String]) -> Vec<String> {
    let mut out: Vec<String> = chosen.to_vec();
    let has = |out: &[String], t: &TableInfo| {
        out.iter()
            .any(|n| n.eq_ignore_ascii_case(&t.qualified_name()))
    };
    loop {
        let mut grew = false;
        for r in s.relationships() {
            let (Some(a), Some(b)) = (s.table(&r.from_table), s.table(&r.to_table)) else {
                continue;
            };
            if has(&out, a) != has(&out, b) {
                out.push(if has(&out, a) {
                    b.qualified_name()
                } else {
                    a.qualified_name()
                });
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    out
}

// ---- queries -------------------------------------------------------------------

/// A short alias for a table (`order_items` -> `oi`), not in `taken`.
pub fn alias(table: &str, taken: &[String]) -> String {
    let (_, t) = schema::split_table_name(table);
    let base: String = words(&t)
        .iter()
        .filter_map(|w| w.chars().next())
        .flat_map(|c| c.to_lowercase())
        .collect();
    let base = if base.is_empty() {
        "t".to_string()
    } else {
        base
    };
    let base = if needs_quotes(&base, Dialect::Generic) {
        format!("{base}1")
    } else {
        base
    };
    if !taken.contains(&base) {
        return base;
    }
    (2..)
        .map(|k| format!("{base}{k}"))
        .find(|a| !taken.contains(a))
        .unwrap_or_default()
}

/// `SELECT` of every column of `t` (`table_name` as the dataset names
/// it); with a master link (`where`: detail column = `:param`), the rows
/// of the master's current record.
pub fn select_sql(
    engine: DbEngine,
    t: &TableInfo,
    table_name: &str,
    filter: &[(String, String)],
) -> Vec<String> {
    let cols: Vec<String> = t.columns.iter().map(|c| engine.quote(&c.name)).collect();
    let mut lines = vec![
        format!(
            "SELECT {}",
            if cols.is_empty() {
                "*".to_string()
            } else {
                cols.join(", ")
            }
        ),
        format!("FROM {}", engine.quote_table(table_name)),
    ];
    if !filter.is_empty() {
        lines.push(format!(
            "WHERE {}",
            filter
                .iter()
                .map(|(c, p)| format!("{} = :{p}", engine.quote(c)))
                .collect::<Vec<_>>()
                .join(" AND ")
        ));
    }
    if !t.primary_key.is_empty() {
        lines.push(format!(
            "ORDER BY {}",
            t.primary_key
                .iter()
                .map(|k| engine.quote(k))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    lines
}

/// The `JOIN` across foreign key `fk` of `detail` (to `master`): the
/// detail's columns and the master's (named `<master>_<column>` where a
/// name repeats), with the detail's master link as a `WHERE` when given.
pub fn join_sql(
    engine: DbEngine,
    detail: &TableInfo,
    detail_name: &str,
    fk: &ForeignKey,
    master: &TableInfo,
    master_name: &str,
    filter: &[(String, String)],
) -> Vec<String> {
    let mut taken: Vec<String> = Vec::new();
    let d = alias(detail_name, &taken);
    taken.push(d.clone());
    let m = alias(master_name, &taken);
    let mut cols: Vec<String> = detail
        .columns
        .iter()
        .map(|c| format!("{d}.{}", engine.quote(&c.name)))
        .collect();
    let singular = |t: &str| {
        let (_, t) = schema::split_table_name(t);
        let l = t.to_ascii_lowercase();
        if let Some(s) = l.strip_suffix("ies") {
            format!("{s}y")
        } else if l.ends_with("ses") || l.ends_with("xes") {
            l[..l.len() - 2].to_string()
        } else {
            l.strip_suffix('s').unwrap_or(&l).to_string()
        }
    };
    for c in &master.columns {
        if fk
            .ref_columns
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&c.name))
        {
            continue;
        }
        if detail.column(&c.name).is_some() {
            cols.push(format!(
                "{m}.{} AS {}",
                engine.quote(&c.name),
                engine.quote(&format!("{}_{}", singular(&master.name), c.name))
            ));
        } else {
            cols.push(format!("{m}.{}", engine.quote(&c.name)));
        }
    }
    let on: Vec<String> = fk
        .columns
        .iter()
        .zip(&fk.ref_columns)
        .map(|(a, b)| format!("{m}.{} = {d}.{}", engine.quote(b), engine.quote(a)))
        .collect();
    let mut lines = vec![
        format!("SELECT {}", cols.join(",\n       ")),
        format!("FROM {} {d}", engine.quote_table(detail_name)),
        format!(
            "JOIN {} {m} ON {}",
            engine.quote_table(master_name),
            on.join(" AND ")
        ),
    ];
    if !filter.is_empty() {
        lines.push(format!(
            "WHERE {}",
            filter
                .iter()
                .map(|(c, p)| format!("{d}.{} = :{p}", engine.quote(c)))
                .collect::<Vec<_>>()
                .join(" AND ")
        ));
    }
    if !detail.primary_key.is_empty() {
        lines.push(format!(
            "ORDER BY {}",
            detail
                .primary_key
                .iter()
                .map(|k| format!("{d}.{}", engine.quote(k)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    lines.join("\n").lines().map(str::to_string).collect()
}

/// The tables a query reads: the names after `FROM` and `JOIN` (and the
/// comma-separated list of a `FROM`), unquoted, without aliases or
/// subqueries.  Simple parsing: enough to draw a query's lines.
pub fn referenced_tables(sql: &str) -> Vec<String> {
    // Tokens without comments and string literals.
    let mut toks: Vec<String> = Vec::new();
    let chars: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '-' && chars.get(i + 1) == Some(&'-') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i += 1;
            toks.push("''".into());
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '"' || c == '`' || c == '[' {
            let close = if c == '[' { ']' } else { c };
            let mut t = String::new();
            t.push(c);
            i += 1;
            while i < chars.len() && chars[i] != close {
                t.push(chars[i]);
                i += 1;
            }
            t.push(close);
            i += 1;
            // `"schema"."table"`
            if chars.get(i) == Some(&'.')
                && let Some(last) = toks.last_mut().filter(|l| l.ends_with('.'))
            {
                last.push_str(&t);
            } else {
                toks.push(t);
            }
        } else if c.is_alphanumeric() || c == '_' || c == '.' || c == '$' || c == '#' {
            let mut t = String::new();
            while i < chars.len()
                && (chars[i].is_alphanumeric()
                    || matches!(chars[i], '_' | '.' | '$' | '#' | '"' | '`'))
            {
                if chars[i] == '"' || chars[i] == '`' {
                    let q = chars[i];
                    t.push(q);
                    i += 1;
                    while i < chars.len() && chars[i] != q {
                        t.push(chars[i]);
                        i += 1;
                    }
                }
                if i < chars.len() {
                    t.push(chars[i]);
                    i += 1;
                }
            }
            toks.push(t);
        } else {
            toks.push(c.to_string());
            i += 1;
        }
    }
    let kw = |t: &str, k: &str| t.eq_ignore_ascii_case(k);
    let stop = [
        "where",
        "group",
        "order",
        "having",
        "limit",
        "union",
        "on",
        "using",
        "join",
        "inner",
        "left",
        "right",
        "full",
        "cross",
        "natural",
        "outer",
        "window",
        "offset",
        "fetch",
        "for",
        "lateral",
        ")",
        ";",
        "except",
        "intersect",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut k = 0;
    while k < toks.len() {
        let in_list = kw(&toks[k], "from");
        if kw(&toks[k], "from")
            || kw(&toks[k], "join")
            || kw(&toks[k], "update")
            || kw(&toks[k], "into")
        {
            k += 1;
            while let Some(t) = toks.get(k) {
                if t == "(" {
                    // A subquery: its own FROMs are found by the outer loop.
                    break;
                }
                let name: String = t
                    .chars()
                    .filter(|c| !matches!(c, '"' | '`' | '[' | ']'))
                    .collect();
                if !name.is_empty()
                    && name != "''"
                    && !stop.iter().any(|s| kw(&name, s))
                    && !out.iter().any(|o| o.eq_ignore_ascii_case(&name))
                {
                    out.push(name);
                }
                k += 1;
                // An alias (`AS x` or `x`), then a comma for another table.
                if toks.get(k).is_some_and(|t| kw(t, "as")) {
                    k += 1;
                }
                if toks.get(k).is_some_and(|t| {
                    t != ","
                        && !stop.iter().any(|s| kw(t, s))
                        && t.chars().next().is_some_and(|c| {
                            c.is_alphanumeric() || c == '_' || c == '"' || c == '`'
                        })
                }) {
                    k += 1;
                }
                if in_list && toks.get(k).is_some_and(|t| t == ",") {
                    k += 1;
                    continue;
                }
                break;
            }
        } else {
            k += 1;
        }
    }
    out
}

/// The `:name` parameters a master link needs, as `(detail column,
/// parameter)`: the master's columns (a query's `DataSource` fills
/// parameters by the master's field names).
pub fn master_filter(app: &App, ds: ComponentId) -> (Vec<(String, String)>, Option<ComponentId>) {
    let Some(src) = ref_prop(app, ds, "MasterSource") else {
        return (Vec::new(), None);
    };
    let pairs = super::data_editors::parse_links(&text_prop(app, ds, "MasterFields"));
    let index: Vec<String> = text_prop(app, ds, "IndexFieldNames")
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let pairs: Vec<(String, String)> = pairs
        .into_iter()
        .enumerate()
        .map(|(k, (d, m))| {
            // A bare name: the detail's side is IndexFieldNames' (as the
            // dataset reads it).
            if d == m && !index.is_empty() {
                (index.get(k).cloned().unwrap_or(d), m)
            } else {
                (d, m)
            }
        })
        .collect();
    (pairs, Some(src))
}

/// Makes a query on `root`'s connection `conn` with `sql`, a data source
/// for it, and (with `master`) its parameters filled from that data
/// source; the query and its data source.  Near `near` on the module.
pub fn add_query(
    app: &mut App,
    root: ComponentId,
    conn: ComponentId,
    name: &str,
    sql: Vec<String>,
    master: Option<ComponentId>,
    near: Point,
) -> Result<(ComponentId, ComponentId), String> {
    let engine = app
        .get_dyn(conn)
        .and_then(|c| DbEngine::of_class(c.class_name()))
        .ok_or("not a connection")?;
    let class = engine.query_class();
    let mut c = app
        .classes
        .construct(&class)
        .ok_or_else(|| format!("unknown class {class}"))?;
    c.base_mut().name = free_name(app, root, name);
    let design = designing(app, root);
    if design {
        c.base_mut().state.include(ComponentStateFlag::Designing);
    }
    c.base_mut().set_design_position(near);
    c.set_prop("Connection", Value::Ref(Some(conn)))
        .map_err(|e| format!("Connection: {e:?}"))?;
    c.set_prop("SQL", Value::List(sql))
        .map_err(|e| format!("SQL: {e:?}"))?;
    if let Some(m) = master {
        c.set_prop("DataSource", Value::Ref(Some(m)))
            .map_err(|e| format!("DataSource: {e:?}"))?;
    }
    let q = app.insert_boxed(c, Some(root));
    let base = name.strip_suffix("Query").unwrap_or(name);
    let src = make_source(app, root, q, &format!("{base}QuerySource"), design)?;
    grow_to_fit(app, root);
    Ok((q, src))
}

/// The table of `s` a dataset's `TableName` names.
pub fn table_of<'a>(s: &'a Schema, table_name: &str) -> Option<&'a TableInfo> {
    s.tables.iter().find(|t| same_table(table_name, t))
}

/// A free spot for a new component: below the module's others.
pub fn next_spot(app: &App, root: ComponentId) -> Point {
    let n = app
        .registry
        .owned_by(root)
        .iter()
        .filter(|id| app.get_dyn(**id).is_some_and(|c| c.as_data_set().is_some()))
        .count();
    Point::new(
        GRID_LEFT + (n % COLUMNS) as i32 * CELL_W,
        GRID_TOP + 72 + (n / COLUMNS) as i32 * CELL_H,
    )
}

/// "New Query from Table": a query of every column of `ds`'s table (its
/// master link as a parameter from the master's data source).
pub fn query_from_table(
    app: &mut App,
    root: ComponentId,
    s: &Schema,
    ds: ComponentId,
) -> Result<(ComponentId, ComponentId), String> {
    let conn = ref_prop(app, ds, "Connection").ok_or("the dataset has no Connection")?;
    let engine = app
        .get_dyn(conn)
        .and_then(|c| DbEngine::of_class(c.class_name()))
        .ok_or("not a connection")?;
    let tn = text_prop(app, ds, "TableName");
    let t = table_of(s, &tn).ok_or_else(|| format!("{tn} is not in the database"))?;
    let (filter, master) = master_filter(app, ds);
    let params: Vec<(String, String)> =
        filter.iter().map(|(d, m)| (d.clone(), m.clone())).collect();
    let sql = select_sql(engine, t, &tn, &params);
    let near = next_spot(app, root);
    add_query(
        app,
        root,
        conn,
        &format!("{}Query", base_name(&tn)),
        sql,
        master,
        near,
    )
}

/// "New Query from Relationship": the `JOIN` of `detail`'s table with
/// the one its foreign key `fk_columns` refers to.
pub fn query_from_relationship(
    app: &mut App,
    root: ComponentId,
    s: &Schema,
    detail: ComponentId,
    fk_columns: &[String],
) -> Result<(ComponentId, ComponentId), String> {
    let conn = ref_prop(app, detail, "Connection").ok_or("the dataset has no Connection")?;
    let engine = app
        .get_dyn(conn)
        .and_then(|c| DbEngine::of_class(c.class_name()))
        .ok_or("not a connection")?;
    let tn = text_prop(app, detail, "TableName");
    let t = table_of(s, &tn).ok_or_else(|| format!("{tn} is not in the database"))?;
    let fk = t
        .foreign_keys
        .iter()
        .find(|f| {
            f.columns.len() == fk_columns.len()
                && f.columns
                    .iter()
                    .zip(fk_columns)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
        .ok_or("no such foreign key")?;
    let m = referenced(s, fk).ok_or("the foreign key's table is not in the database")?;
    let mname = data_set_of(app, root, Some(conn), m)
        .map(|id| text_prop(app, id, "TableName"))
        .unwrap_or_else(|| table_name_for(s, m));
    let (filter, master) = master_filter(app, detail);
    let sql = join_sql(engine, t, &tn, fk, m, &mname, &filter);
    let near = next_spot(app, root);
    add_query(
        app,
        root,
        conn,
        &format!("{}{}Query", base_name(&tn), base_name(&m.name)),
        sql,
        master,
        near,
    )
}

// ---- the query editor's helpers ----------------------------------------------------

/// The query `sql` limited to its first `n` rows for a preview (a
/// `SELECT` or `WITH` wrapped as a subquery); other statements as they
/// are.
pub fn preview_sql(sql: &[String], n: usize) -> Vec<String> {
    let text = sql.join("\n");
    let t = text.trim().trim_end_matches(';').trim_end();
    let head = t
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if head != "select" && head != "with" {
        return sql.to_vec();
    }
    let mut out = vec!["SELECT * FROM (".to_string()];
    out.extend(t.lines().map(|l| format!("  {l}")));
    out.push(format!(") preview LIMIT {n}"));
    out
}

/// A table dataset's `SELECT` from what the module knows of it: its
/// persistent data fields, else every column (`*`).
pub fn select_of_data_set(app: &App, ds: ComponentId) -> Option<Vec<String>> {
    let tn = text_prop(app, ds, "TableName");
    if tn.trim().is_empty() {
        return None;
    }
    let engine = ref_prop(app, ds, "Connection")
        .and_then(|c| app.get_dyn(c))
        .and_then(|c| DbEngine::of_class(c.class_name()))
        .unwrap_or_default();
    let cols: Vec<String> = fe::items(app, ds, Kind::Fields)
        .iter()
        .filter(|it| matches!(fe::text(it, "FieldKind").as_str(), "" | "fkData"))
        .map(|it| engine.quote(&fe::text(it, "FieldName")))
        .collect();
    let mut lines = vec![
        format!(
            "SELECT {}",
            if cols.is_empty() {
                "*".to_string()
            } else {
                cols.join(", ")
            }
        ),
        format!("FROM {}", engine.quote_table(&tn)),
    ];
    let (filter, _) = master_filter(app, ds);
    if !filter.is_empty() {
        lines.push(format!(
            "WHERE {}",
            filter
                .iter()
                .map(|(c, p)| format!("{} = :{p}", engine.quote(c)))
                .collect::<Vec<_>>()
                .join(" AND ")
        ));
    }
    Some(lines)
}

/// A query's persistent fields for the columns `fields` of its result:
/// the ones it has keep what the user set, new ones get labels and
/// alignment, columns no longer there go (calculated and lookup fields
/// stay).
pub fn fields_for_result(
    existing: &[Vec<(String, Value)>],
    fields: &[ccl::db::Field],
) -> Vec<Vec<(String, Value)>> {
    let mut out: Vec<Vec<(String, Value)>> = Vec::new();
    for f in fields {
        match existing
            .iter()
            .find(|it| fe::text(it, "FieldName").eq_ignore_ascii_case(&f.name))
        {
            Some(it) => out.push(it.clone()),
            None => {
                let mut p = PersistentField::for_field(f);
                let label = label_of(&f.name);
                if label != f.name {
                    p.display_label = label;
                }
                out.push(fe::streamed(p));
            }
        }
    }
    out.extend(
        existing
            .iter()
            .filter(|it| !matches!(fe::text(it, "FieldKind").as_str(), "" | "fkData"))
            .cloned(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_names_aliases_and_labels_follow_the_table_and_field_names() {
        assert_eq!(pascal("order_items"), "OrderItems");
        assert_eq!(pascal("OrderItems"), "OrderItems");
        assert_eq!(pascal("2fa codes"), "T2faCodes");
        assert_eq!(
            data_set_name("public.order_items", false),
            "OrderItemsTable"
        );
        assert_eq!(data_set_name("order_totals", true), "OrderTotalsView");
        assert_eq!(label_of("customer_id"), "Customer ID");
        assert_eq!(label_of("unitPrice"), "Unit Price");
        assert_eq!(lookup_field_name("customer_id", "name"), "customer_name");
        assert_eq!(lookup_field_name("CategoryID", "Title"), "CategoryTitle");
        assert_eq!(alias("order_items", &[]), "oi");
        assert_eq!(alias("orders", &["o".into()]), "o2");
    }

    #[test]
    fn identifiers_are_quoted_only_when_needed() {
        assert_eq!(DbEngine::Postgres.quote("name"), "name");
        assert_eq!(DbEngine::Postgres.quote("Order"), "\"Order\"");
        assert_eq!(DbEngine::MySql.quote("order"), "`order`");
        assert_eq!(
            DbEngine::Sqlite.quote_table("main.order items"),
            "main.\"order items\""
        );
    }

    #[test]
    fn referenced_tables_lists_from_and_join_tables_including_subqueries_and_quoted_names() {
        assert_eq!(
            referenced_tables("select * from orders o join customers c on c.id = o.customer_id"),
            ["orders", "customers"]
        );
        assert_eq!(
            referenced_tables(
                "SELECT a FROM \"Order Items\" AS i, public.products p WHERE x IN (SELECT y FROM tags)"
            ),
            ["Order Items", "public.products", "tags"]
        );
        assert_eq!(
            referenced_tables(
                "-- from nowhere\nselect 'from x' from `t1` left outer join t2 using (id)"
            ),
            ["t1", "t2"]
        );
        assert!(referenced_tables("select 1").is_empty());
    }
}
