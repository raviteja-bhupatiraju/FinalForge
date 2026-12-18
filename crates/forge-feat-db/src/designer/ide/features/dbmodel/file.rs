//! The model file: an ER model (tables with their columns, keys, indexes and checks, views, where
//! each box sits) saved as JSON, `*.erm.json`.  It holds what the schema reader finds and what the
//! designer edits, so a model can be reverse engineered from a database, edited offline, and later
//! turned into a create-all script, an incremental script against a live database, or a migration.
//! Never a password or a connection string: only the connection's name.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sqltools::ddl::{CheckDef, ColumnDef, ForeignKeyDef, IndexDef, TableDef, ViewDef};
use crate::sqltools::dialect::Dialect;
use crate::sqltools::objects::Objects;

pub const FORMAT: &str = "final-forge-erm";
pub const EXTENSION: &str = "erm.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelFile {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// The dialect the types are written in: `PostgreSQL`, `MySQL`, `SQLite`, `DuckDB`, `SQL`.
    pub dialect: String,
    /// The connection the model was read from (its name in the Database Explorer).
    pub source: String,
    pub tables: Vec<ModelTable>,
    pub views: Vec<ModelView>,
    /// Top-left corners of the boxes, by the table's `schema.name`.
    pub positions: BTreeMap<String, (i32, i32)>,
    pub zoom: f64,
    /// What was left out when the model was read.
    pub filter: ModelFilter,
}

/// The filter a reverse engineering ran with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelFilter {
    /// Schema name patterns, separated by commas (`public, sales_*`; `!tmp*` leaves one out). Empty: all.
    pub schemas: String,
    /// Table and view name patterns, in the same notation.
    pub names: String,
    pub views: bool,
    /// Only the tables within `depth` foreign keys of this one.
    pub focus: String,
    pub depth: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelTable {
    pub schema: String,
    pub name: String,
    pub comment: String,
    pub columns: Vec<ModelColumn>,
    pub primary_key: Vec<String>,
    pub indexes: Vec<ModelIndex>,
    pub foreign_keys: Vec<ModelForeignKey>,
    pub checks: Vec<ModelCheck>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub auto_increment: bool,
    pub comment: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelIndex {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub where_clause: Option<String>,
    pub method: String,
    pub include: Vec<String>,
    pub column_options: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelForeignKey {
    pub name: String,
    pub columns: Vec<String>,
    pub ref_schema: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelCheck {
    pub name: String,
    pub expr: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelView {
    pub schema: String,
    pub name: String,
    pub body: String,
    pub materialized: bool,
    /// The columns the view has (`name`, type), for the diagram.
    pub columns: Vec<(String, String)>,
}

pub fn dialect_name(d: Dialect) -> String {
    d.name().to_string()
}

pub fn dialect_of(name: &str) -> Dialect {
    [
        Dialect::Postgres,
        Dialect::MySql,
        Dialect::Sqlite,
        Dialect::DuckDb,
    ]
    .into_iter()
    .find(|d| d.name().eq_ignore_ascii_case(name.trim()))
    .unwrap_or(Dialect::Generic)
}

impl ModelTable {
    pub fn from_def(t: &TableDef) -> ModelTable {
        ModelTable {
            schema: t.schema.clone(),
            name: t.name.clone(),
            comment: t.comment.clone(),
            columns: t
                .columns
                .iter()
                .map(|c| ModelColumn {
                    name: c.name.clone(),
                    data_type: c.data_type.clone(),
                    nullable: c.nullable,
                    default: c.default.clone(),
                    auto_increment: c.auto_increment,
                    comment: c.comment.clone(),
                })
                .collect(),
            primary_key: t.primary_key.clone(),
            indexes: t
                .indexes
                .iter()
                .map(|i| ModelIndex {
                    name: i.name.clone(),
                    columns: i.columns.clone(),
                    unique: i.unique,
                    where_clause: i.where_clause.clone(),
                    method: i.method.clone(),
                    include: i.include.clone(),
                    column_options: i.column_options.clone(),
                })
                .collect(),
            foreign_keys: t
                .foreign_keys
                .iter()
                .map(|f| ModelForeignKey {
                    name: f.name.clone(),
                    columns: f.columns.clone(),
                    ref_schema: f.ref_schema.clone(),
                    ref_table: f.ref_table.clone(),
                    ref_columns: f.ref_columns.clone(),
                    on_update: f.on_update.clone(),
                    on_delete: f.on_delete.clone(),
                })
                .collect(),
            checks: t
                .checks
                .iter()
                .map(|c| ModelCheck {
                    name: c.name.clone(),
                    expr: c.expr.clone(),
                })
                .collect(),
        }
    }

    pub fn to_def(&self) -> TableDef {
        TableDef {
            schema: self.schema.clone(),
            name: self.name.clone(),
            columns: self
                .columns
                .iter()
                .map(|c| ColumnDef {
                    name: c.name.clone(),
                    original: Some(c.name.clone()),
                    data_type: c.data_type.clone(),
                    nullable: c.nullable,
                    default: c.default.clone(),
                    auto_increment: c.auto_increment,
                    comment: c.comment.clone(),
                })
                .collect(),
            primary_key: self.primary_key.clone(),
            indexes: self
                .indexes
                .iter()
                .map(|i| IndexDef {
                    name: i.name.clone(),
                    columns: i.columns.clone(),
                    unique: i.unique,
                    where_clause: i.where_clause.clone(),
                    method: i.method.clone(),
                    include: i.include.clone(),
                    column_options: i.column_options.clone(),
                })
                .collect(),
            foreign_keys: self
                .foreign_keys
                .iter()
                .map(|f| ForeignKeyDef {
                    name: f.name.clone(),
                    columns: f.columns.clone(),
                    ref_schema: f.ref_schema.clone(),
                    ref_table: f.ref_table.clone(),
                    ref_columns: f.ref_columns.clone(),
                    on_update: f.on_update.clone(),
                    on_delete: f.on_delete.clone(),
                })
                .collect(),
            checks: self
                .checks
                .iter()
                .map(|c| CheckDef {
                    name: c.name.clone(),
                    expr: c.expr.clone(),
                })
                .collect(),
            comment: self.comment.clone(),
        }
    }
}

impl ModelFile {
    pub fn new(name: &str, dialect: Dialect) -> ModelFile {
        ModelFile {
            format: FORMAT.into(),
            version: 1,
            name: name.into(),
            dialect: dialect_name(dialect),
            zoom: 1.0,
            ..Default::default()
        }
    }

    pub fn dialect(&self) -> Dialect {
        dialect_of(&self.dialect)
    }

    pub fn with_tables(mut self, tables: &[TableDef]) -> ModelFile {
        self.tables = tables.iter().map(ModelTable::from_def).collect();
        self
    }

    pub fn table_defs(&self) -> Vec<TableDef> {
        self.tables.iter().map(ModelTable::to_def).collect()
    }

    /// The views as the objects the schema diff and the script maker take.
    pub fn objects(&self) -> Objects {
        Objects {
            views: self
                .views
                .iter()
                .map(|v| ViewDef {
                    schema: v.schema.clone(),
                    name: v.name.clone(),
                    body: v.body.clone(),
                    materialized: v.materialized,
                })
                .collect(),
            ..Default::default()
        }
    }

    pub fn load(path: &Path) -> Result<ModelFile, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut f: ModelFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if f.format != FORMAT {
            return Err(format!(
                "{} is not a Final Forge model file.",
                path.display()
            ));
        }
        if f.version > 1 {
            return Err(format!(
                "{} was made by a newer Final Forge (model version {}).",
                path.display(),
                f.version
            ));
        }
        if f.zoom <= 0.0 {
            f.zoom = 1.0;
        }
        Ok(f)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        ccl::fsutil::write_atomic(
            path,
            serde_json::to_string_pretty(self).map_err(|e| e.to_string())? + "\n",
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ModelFile {
        let mut orders = TableDef::new("orders");
        orders.schema = "shop".into();
        orders.comment = "Orders".into();
        let mut id = ColumnDef::new("id", "integer");
        id.nullable = false;
        id.auto_increment = true;
        let mut note = ColumnDef::new("note", "varchar(40)");
        note.default = Some("'x'".into());
        note.comment = "free text".into();
        orders.columns = vec![id, note, ColumnDef::new("customer_id", "integer")];
        orders.primary_key = vec!["id".into()];
        orders.indexes = vec![IndexDef {
            name: "ix_n".into(),
            columns: vec!["note".into(), "lower(note)".into()],
            unique: true,
            where_clause: Some("id > 0".into()),
            method: "btree".into(),
            include: vec!["id".into()],
            column_options: vec!["DESC".into()],
        }];
        orders.foreign_keys = vec![ForeignKeyDef {
            name: "fk_c".into(),
            columns: vec!["customer_id".into()],
            ref_schema: "shop".into(),
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            on_update: String::new(),
            on_delete: "CASCADE".into(),
        }];
        orders.checks = vec![CheckDef {
            name: "ck".into(),
            expr: "id > 0".into(),
        }];
        let mut f = ModelFile::new("Shop", Dialect::Postgres).with_tables(&[orders]);
        f.positions.insert("shop.orders".into(), (10, -20));
        f.views.push(ModelView {
            schema: "shop".into(),
            name: "v".into(),
            body: "SELECT 1".into(),
            materialized: false,
            columns: vec![("a".into(), "integer".into())],
        });
        f
    }

    #[test]
    fn a_model_survives_a_file_with_everything_the_designer_edits() {
        let f = sample();
        let dir = std::env::temp_dir().join(format!("rs-erm-test-{}", std::process::id()));
        let path = dir.join("shop.erm.json");
        f.save(&path).unwrap();
        let back = ModelFile::load(&path).unwrap();
        assert_eq!(back, f);
        assert_eq!(back.table_defs()[0], f.table_defs()[0]);
        assert_eq!(back.dialect(), Dialect::Postgres);
        assert_eq!(back.objects().views[0].name, "v");
        // Not a model.
        std::fs::write(dir.join("other.json"), "{\"format\":\"x\"}").unwrap();
        assert!(ModelFile::load(&dir.join("other.json")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_holds_no_secret_fields() {
        let json = serde_json::to_string(&sample())
            .unwrap()
            .to_ascii_lowercase();
        assert!(!json.contains("password") && !json.contains("secret"));
    }

    #[test]
    fn dialect_names_round_trip() {
        for d in [
            Dialect::Postgres,
            Dialect::MySql,
            Dialect::Sqlite,
            Dialect::DuckDb,
            Dialect::Generic,
        ] {
            assert_eq!(dialect_of(&dialect_name(d)), d);
        }
    }
}
