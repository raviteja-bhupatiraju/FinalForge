//! Schema metadata: what a database holds, read from its catalog: the
//! tables and views, their columns (declared type, nullable, default,
//! auto-increment), primary keys, foreign keys (with the table and
//! columns they reference) and indexes.  Every engine with a connection
//! (`sqlite`, `duckdb`, `postgres`, `mysql`, `odbc`) answers
//! [`of_connection`]; the IDE draws ER diagrams and generates datasets
//! from it.

use super::FieldKind;
use crate::app::App;
use crate::component::ComponentId;

/// A table or a view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableKind {
    #[default]
    Table,
    View,
}

/// A column of a table or view.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnInfo {
    pub name: String,
    /// The type as the database declares it (`varchar(60)`,
    /// `numeric(10,2)`, `timestamp with time zone`, an enum's name).
    pub data_type: String,
    /// The field type CCL reads it as.
    pub kind: FieldKind,
    pub nullable: bool,
    /// The default, as an SQL expression (`0`, `'new'::order_status`,
    /// `now()`).
    pub default: Option<String>,
    /// Filled in by the database: `serial`, identity, `AUTO_INCREMENT`,
    /// SQLite's `INTEGER PRIMARY KEY`.
    pub auto_increment: bool,
}

/// A foreign key: `columns` of the table refer to `ref_columns` of
/// `ref_table` (in `ref_schema`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForeignKey {
    /// The constraint's name (empty when the database names none).
    pub name: String,
    pub columns: Vec<String>,
    pub ref_schema: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    /// `NO ACTION`, `CASCADE`, `SET NULL`, `SET DEFAULT`, `RESTRICT`.
    pub on_update: String,
    pub on_delete: String,
}

/// An index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexInfo {
    pub name: String,
    /// Its columns in order (an expression index lists none).
    pub columns: Vec<String>,
    pub unique: bool,
    /// The primary key's index.
    pub primary: bool,
}

/// A table or view of a database.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableInfo {
    /// The schema (PostgreSQL's `public`, MySQL's database; empty where
    /// there are none, SQLite's `main` is empty).
    pub schema: String,
    pub name: String,
    pub kind: TableKind,
    pub columns: Vec<ColumnInfo>,
    /// The primary key's columns in key order (empty: none).
    pub primary_key: Vec<String>,
    pub foreign_keys: Vec<ForeignKey>,
    pub indexes: Vec<IndexInfo>,
}

impl TableInfo {
    /// `schema.name` (just `name` without a schema).
    pub fn qualified_name(&self) -> String {
        if self.schema.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
    }
    pub fn column(&self, name: &str) -> Option<&ColumnInfo> {
        self.columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }
}

/// A relationship between two tables, from a foreign key: the table
/// holding the key (the detail, many) and the one it refers to (the
/// master, one).
#[derive(Clone, Debug, PartialEq)]
pub struct Relationship {
    /// The detail table (`schema.name`).
    pub from_table: String,
    pub from_columns: Vec<String>,
    /// The master table (`schema.name`).
    pub to_table: String,
    pub to_columns: Vec<String>,
    pub name: String,
}

/// What a database holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schema {
    pub tables: Vec<TableInfo>,
}

impl Schema {
    /// Table `name` (`schema.name`, or a name: the first table so named).
    pub fn table(&self, name: &str) -> Option<&TableInfo> {
        self.tables
            .iter()
            .find(|t| t.qualified_name().eq_ignore_ascii_case(name))
            .or_else(|| {
                self.tables
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(name))
            })
    }
    /// Every foreign key as a relationship.
    pub fn relationships(&self) -> Vec<Relationship> {
        let mut out = Vec::new();
        for t in &self.tables {
            for fk in &t.foreign_keys {
                let to = if fk.ref_schema.is_empty() {
                    fk.ref_table.clone()
                } else {
                    format!("{}.{}", fk.ref_schema, fk.ref_table)
                };
                out.push(Relationship {
                    from_table: t.qualified_name(),
                    from_columns: fk.columns.clone(),
                    to_table: to,
                    to_columns: fk.ref_columns.clone(),
                    name: fk.name.clone(),
                });
            }
        }
        out
    }
}

/// The field type of a column declared `decl` (SQL type names of any
/// dialect; dates and times are text and decimals floats, unless the
/// features `db-datetime` and `db-decimal` are on).
pub fn kind_of_type(decl: &str) -> FieldKind {
    let d = decl.trim().to_ascii_lowercase();
    let base = d.split(['(', ' ']).next().unwrap_or("");
    if d.ends_with("[]") || d.starts_with('_') {
        return FieldKind::Text;
    }
    #[cfg(feature = "db-decimal")]
    match base {
        "numeric" | "decimal" | "dec" | "fixed" | "number" => return FieldKind::Decimal,
        "money" | "smallmoney" => return FieldKind::Currency,
        _ => {}
    }
    #[cfg(feature = "db-datetime")]
    match base {
        "date" => return FieldKind::Date,
        "time" if !d.contains("with time zone") => return FieldKind::Time,
        "datetime" | "datetime2" | "smalldatetime" => return FieldKind::DateTime,
        "timestamp" if d.contains("with time zone") => return FieldKind::Timestamp,
        "timestamp" => return FieldKind::DateTime,
        "timestamptz" | "datetimeoffset" => return FieldKind::Timestamp,
        "uuid" | "guid" | "uniqueidentifier" => return FieldKind::Guid,
        _ => {}
    }
    match base {
        "bool" | "boolean" => FieldKind::Boolean,
        "bit" if d == "bit" || d == "bit(1)" => FieldKind::Boolean,
        "tinyint" if d.starts_with("tinyint(1)") => FieldKind::Boolean,
        "int" | "integer" | "int2" | "int4" | "int8" | "smallint" | "bigint" | "tinyint"
        | "mediumint" | "serial" | "bigserial" | "smallserial" | "serial4" | "serial8" | "oid"
        | "year" | "hugeint" | "ubigint" | "uinteger" | "usmallint" | "utinyint" | "counter" => {
            FieldKind::Integer
        }
        "real" | "float" | "float4" | "float8" | "double" | "numeric" | "decimal" | "money"
        | "smallmoney" | "number" | "dec" | "fixed" => FieldKind::Float,
        "bytea" | "blob" | "tinyblob" | "mediumblob" | "longblob" | "binary" | "varbinary"
        | "image" | "geometry" => FieldKind::Blob,
        _ if base.contains("int") => FieldKind::Integer,
        _ if base.contains("blob") => FieldKind::Blob,
        _ => FieldKind::Text,
    }
}

/// Splits `schema.table` (either part may be `"quoted"` or `` `quoted` ``);
/// no dot: an empty schema.
pub fn split_table_name(name: &str) -> (String, String) {
    let mut parts = table_name_parts(name);
    let table = parts.pop().unwrap_or_default();
    (parts.pop().unwrap_or_default(), table)
}

/// The parts of a table's name (`database.schema.table`), without their quotes (a doubled one
/// stands for itself).
pub fn table_name_parts(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = name.trim().chars().peekable();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (None, '"' | '`' | '[') => quote = Some(if ch == '[' { ']' } else { ch }),
            (Some(q), c) if c == q && chars.peek() == Some(&q) => cur.extend(chars.next()),
            (Some(q), c) if c == q => quote = None,
            (None, '.') => parts.push(std::mem::take(&mut cur)),
            (_, c) => cur.push(c),
        }
    }
    parts.push(cur);
    parts
}

/// The schema of connection component `id`'s database (connecting it
/// if needed).
pub fn of_connection(app: &mut App, id: ComponentId) -> Result<Schema, String> {
    super::transaction::connect(app, id)?;
    let c = super::transaction::connection(app, id).ok_or("not a connection")?;
    super::engine::schema(c.engine(), &c.engine_params()?)
}

/// What connection component `id` can list without a database chosen:
/// `what` is `databases` (PostgreSQL, MySQL), `schemas`, or for ODBC
/// `dsns` (the data sources) and `drivers`.
pub fn list(app: &App, id: ComponentId, what: &str) -> Result<Vec<String>, String> {
    let c = super::transaction::connection(app, id).ok_or("not a connection")?;
    super::engine::list(c.engine(), &c.engine_params()?, what)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_types_map_to_field_kinds() {
        let mut cases = vec![
            ("integer", FieldKind::Integer),
            ("BIGINT UNSIGNED", FieldKind::Integer),
            ("tinyint(1)", FieldKind::Boolean),
            ("tinyint(4)", FieldKind::Integer),
            ("boolean", FieldKind::Boolean),
            ("bit(1)", FieldKind::Boolean),
            ("double precision", FieldKind::Float),
            ("bytea", FieldKind::Blob),
            ("longblob", FieldKind::Blob),
            ("integer[]", FieldKind::Text),
            ("enum('a','b')", FieldKind::Text),
            ("timetz", FieldKind::Text),
            ("year", FieldKind::Integer),
        ];
        // Decimals and dates, as the features say.
        #[cfg(not(feature = "db-decimal"))]
        cases.extend([
            ("numeric(10,2)", FieldKind::Float),
            ("money", FieldKind::Float),
            ("decimal(5)", FieldKind::Float),
        ]);
        #[cfg(feature = "db-decimal")]
        cases.extend([
            ("numeric(10,2)", FieldKind::Decimal),
            ("DECIMAL(5)", FieldKind::Decimal),
            ("number", FieldKind::Decimal),
            ("money", FieldKind::Currency),
            ("smallmoney", FieldKind::Currency),
        ]);
        #[cfg(not(feature = "db-datetime"))]
        cases.extend([
            ("timestamp with time zone", FieldKind::Text),
            ("uuid", FieldKind::Text),
            ("date", FieldKind::Text),
            ("datetime", FieldKind::Text),
        ]);
        #[cfg(feature = "db-datetime")]
        cases.extend([
            ("timestamp with time zone", FieldKind::Timestamp),
            ("timestamptz", FieldKind::Timestamp),
            ("timestamp without time zone", FieldKind::DateTime),
            ("timestamp(3)", FieldKind::DateTime),
            ("datetime", FieldKind::DateTime),
            ("datetime2(7)", FieldKind::DateTime),
            ("date", FieldKind::Date),
            ("time", FieldKind::Time),
            ("time without time zone", FieldKind::Time),
            ("uuid", FieldKind::Guid),
            ("uniqueidentifier", FieldKind::Guid),
        ]);
        for (t, k) in cases {
            assert_eq!(kind_of_type(t), k, "{t}");
        }
    }

    #[test]
    fn table_names_split_at_the_schema() {
        assert_eq!(
            split_table_name("public.orders"),
            ("public".into(), "orders".into())
        );
        assert_eq!(
            split_table_name("\"my.schema\".\"Order Items\""),
            ("my.schema".into(), "Order Items".into())
        );
        assert_eq!(split_table_name("orders"), (String::new(), "orders".into()));
        assert_eq!(split_table_name("`db`.`t`"), ("db".into(), "t".into()));
    }
}
