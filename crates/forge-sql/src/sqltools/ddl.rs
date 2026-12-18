//! DDL, generated: a table described as data ([`TableDef`]), the changes between two
//! descriptions ([`Change`]) and the statements of each dialect that make them
//! ([`script`]).  Pure functions, no database: the table designer and the schema diff show the
//! script first and only then run it.
//!
//! What the dialects cannot do with `ALTER TABLE` is done the way their own documentation
//! says: SQLite (and DuckDB, for constraints) rebuild the table: a new table is created, the
//! rows are copied, the old table is dropped and the new one renamed.  A script says so in its
//! risks, so nobody is surprised by it.

use ccl::db::schema::{self, ColumnInfo, ForeignKey, IndexInfo, Schema, TableInfo, TableKind};

use super::dialect::Dialect;

// ---- the model --------------------------------------------------------------------------

/// A column as the designer edits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnDef {
    pub name: String,
    /// The name the column had when the table was read; `None` for a new column.  A column
    /// whose `name` differs from it is renamed.
    pub original: Option<String>,
    /// The type, as the dialect writes it (`varchar(60)`, `numeric(10,2)`).
    pub data_type: String,
    pub nullable: bool,
    /// An SQL expression.
    pub default: Option<String>,
    pub auto_increment: bool,
    pub comment: String,
}

impl ColumnDef {
    pub fn new(name: &str, data_type: &str) -> ColumnDef {
        ColumnDef {
            name: name.into(),
            original: None,
            data_type: data_type.into(),
            nullable: true,
            ..Default::default()
        }
    }

    /// Whether `other` declares the same column (the name aside).
    pub fn same_definition(&self, other: &ColumnDef) -> bool {
        norm_type(&self.data_type) == norm_type(&other.data_type)
            && self.nullable == other.nullable
            && self.default.as_deref().map(str::trim) == other.default.as_deref().map(str::trim)
            && self.auto_increment == other.auto_increment
            && self.comment == other.comment
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexDef {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    /// A partial index's condition (PostgreSQL, SQLite).
    pub where_clause: Option<String>,
    /// The access method (`btree`, `gin`, `gist`, `hash`...; PostgreSQL's `USING`, MySQL's `USING`).
    pub method: String,
    /// Columns stored in the index beside its key (`INCLUDE`, PostgreSQL 11 and later).
    pub include: Vec<String>,
    /// Beside each entry of `columns`: its options (`DESC`, `COLLATE nocase`, an operator class).
    /// Shorter than `columns` where the last entries have none.  An entry of `columns` that is
    /// not a plain name is an expression (`lower(name)`) and is written as it is.
    pub column_options: Vec<String>,
}

/// Whether `entry` of an index is a plain column name (quoted when written) and not an expression.
pub fn is_plain_name(entry: &str) -> bool {
    !entry.is_empty()
        && entry
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForeignKeyDef {
    pub name: String,
    pub columns: Vec<String>,
    pub ref_schema: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    /// `NO ACTION`, `CASCADE`, `SET NULL`, `SET DEFAULT`, `RESTRICT` (empty: the default).
    pub on_update: String,
    pub on_delete: String,
}

impl ForeignKeyDef {
    /// The referenced table, `schema.name`.
    pub fn ref_qualified(&self) -> String {
        if self.ref_schema.is_empty() {
            self.ref_table.clone()
        } else {
            format!("{}.{}", self.ref_schema, self.ref_table)
        }
    }

    /// Whether `other` is the same key (the name aside).
    pub fn same_shape(&self, other: &ForeignKeyDef) -> bool {
        lower_all(&self.columns) == lower_all(&other.columns)
            && self.ref_table.eq_ignore_ascii_case(&other.ref_table)
            && lower_all(&self.ref_columns) == lower_all(&other.ref_columns)
            && action(&self.on_update) == action(&other.on_update)
            && action(&self.on_delete) == action(&other.on_delete)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckDef {
    pub name: String,
    pub expr: String,
}

/// A view as the database holds it: the query, not the `CREATE` statement around it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewDef {
    pub schema: String,
    pub name: String,
    /// The `SELECT` text as the database reports it.
    pub body: String,
    /// PostgreSQL's `MATERIALIZED VIEW`.
    pub materialized: bool,
}

impl ViewDef {
    pub fn qualified(&self) -> String {
        if self.schema.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
    }
}

/// A trigger: its full `CREATE TRIGGER` statement, which cannot be translated between dialects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriggerDef {
    pub schema: String,
    pub name: String,
    pub table: String,
    pub sql: String,
}

/// A table as the designer edits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableDef {
    pub schema: String,
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub primary_key: Vec<String>,
    pub indexes: Vec<IndexDef>,
    pub foreign_keys: Vec<ForeignKeyDef>,
    pub checks: Vec<CheckDef>,
    pub comment: String,
}

impl TableDef {
    pub fn new(name: &str) -> TableDef {
        TableDef {
            name: name.into(),
            ..Default::default()
        }
    }

    /// `schema.name` (just `name` without a schema).
    pub fn qualified(&self) -> String {
        if self.schema.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
    }

    pub fn column(&self, name: &str) -> Option<&ColumnDef> {
        self.columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// A table as the database has it (its columns remember their names).
    pub fn from_info(t: &TableInfo) -> TableDef {
        TableDef {
            schema: t.schema.clone(),
            name: t.name.clone(),
            columns: t
                .columns
                .iter()
                .map(|c: &ColumnInfo| ColumnDef {
                    name: c.name.clone(),
                    original: Some(c.name.clone()),
                    data_type: c.data_type.clone(),
                    nullable: c.nullable,
                    default: c.default.clone(),
                    auto_increment: c.auto_increment,
                    comment: String::new(),
                })
                .collect(),
            primary_key: t.primary_key.clone(),
            indexes: t
                .indexes
                .iter()
                .filter(|i: &&IndexInfo| {
                    !i.primary && !i.name.starts_with("sqlite_autoindex") && !i.columns.is_empty()
                })
                .map(|i| IndexDef {
                    name: i.name.clone(),
                    columns: i.columns.clone(),
                    unique: i.unique,
                    ..Default::default()
                })
                .collect(),
            foreign_keys: t
                .foreign_keys
                .iter()
                .map(|f: &ForeignKey| ForeignKeyDef {
                    name: if f.name.chars().all(|c| c.is_ascii_digit()) {
                        String::new()
                    } else {
                        f.name.clone()
                    },
                    columns: f.columns.clone(),
                    ref_schema: f.ref_schema.clone(),
                    ref_table: f.ref_table.clone(),
                    ref_columns: f.ref_columns.clone(),
                    on_update: f.on_update.clone(),
                    on_delete: f.on_delete.clone(),
                })
                .collect(),
            checks: Vec::new(),
            comment: String::new(),
        }
    }

    /// The same table as a [`TableInfo`] (for the diagrams and the documentation).
    pub fn to_info(&self) -> TableInfo {
        TableInfo {
            schema: self.schema.clone(),
            name: self.name.clone(),
            kind: TableKind::Table,
            columns: self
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
            primary_key: self.primary_key.clone(),
            foreign_keys: self
                .foreign_keys
                .iter()
                .map(|f| ForeignKey {
                    name: f.name.clone(),
                    columns: f.columns.clone(),
                    ref_schema: f.ref_schema.clone(),
                    ref_table: f.ref_table.clone(),
                    ref_columns: f.ref_columns.clone(),
                    on_update: f.on_update.clone(),
                    on_delete: f.on_delete.clone(),
                })
                .collect(),
            indexes: self
                .indexes
                .iter()
                .map(|i| IndexInfo {
                    name: i.name.clone(),
                    columns: i.columns.clone(),
                    unique: i.unique,
                    primary: false,
                })
                .collect(),
        }
    }

    /// The columns' names are their own originals: a fresh read.
    pub fn settled(mut self) -> TableDef {
        for c in &mut self.columns {
            c.original = Some(c.name.clone());
        }
        self
    }
}

/// The tables (not the views) of a schema, as definitions.
pub fn defs_of(s: &Schema) -> Vec<TableDef> {
    s.tables
        .iter()
        .filter(|t| t.kind == TableKind::Table)
        .map(TableDef::from_info)
        .collect()
}

fn lower_all(v: &[String]) -> Vec<String> {
    v.iter().map(|s| s.to_ascii_lowercase()).collect()
}

/// A foreign key action, compared: empty and `NO ACTION` are the same.
fn action(a: &str) -> String {
    let a = a.trim().to_ascii_uppercase();
    if a.is_empty() { "NO ACTION".into() } else { a }
}

// ---- types ---------------------------------------------------------------------------------

/// The types the designer offers for `d`.
pub fn type_names(d: Dialect) -> &'static [&'static str] {
    match d {
        Dialect::Sqlite => &[
            "INTEGER",
            "TEXT",
            "REAL",
            "NUMERIC",
            "BLOB",
            "BOOLEAN",
            "DATE",
            "DATETIME",
            "VARCHAR(255)",
            "DECIMAL(10,2)",
        ],
        Dialect::Postgres => &[
            "smallint",
            "integer",
            "bigint",
            "numeric(10,2)",
            "real",
            "double precision",
            "boolean",
            "text",
            "varchar(255)",
            "char(1)",
            "date",
            "time",
            "timestamp",
            "timestamptz",
            "uuid",
            "bytea",
            "json",
            "jsonb",
        ],
        Dialect::MySql => &[
            "tinyint",
            "smallint",
            "int",
            "bigint",
            "decimal(10,2)",
            "float",
            "double",
            "tinyint(1)",
            "varchar(255)",
            "char(1)",
            "text",
            "mediumtext",
            "longtext",
            "blob",
            "longblob",
            "date",
            "time",
            "datetime",
            "timestamp",
            "json",
        ],
        Dialect::DuckDb => &[
            "tinyint",
            "smallint",
            "integer",
            "bigint",
            "hugeint",
            "decimal(18,3)",
            "real",
            "double",
            "boolean",
            "varchar",
            "date",
            "time",
            "timestamp",
            "timestamptz",
            "uuid",
            "blob",
            "json",
        ],
        Dialect::Generic => &[
            "INTEGER",
            "SMALLINT",
            "BIGINT",
            "DECIMAL(10,2)",
            "FLOAT",
            "DOUBLE PRECISION",
            "VARCHAR(255)",
            "CHAR(1)",
            "CLOB",
            "BLOB",
            "DATE",
            "TIME",
            "TIMESTAMP",
            "BOOLEAN",
        ],
    }
}

/// Whether DDL takes part in the transaction (a failed script then leaves nothing behind).
pub fn transactional_ddl(d: Dialect) -> bool {
    matches!(d, Dialect::Sqlite | Dialect::Postgres | Dialect::DuckDb)
}

/// A type name compared: lower case, one spelling for each of the common synonyms.
pub fn norm_type(decl: &str) -> String {
    let mut t = decl
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
        .replace(", ", ",");
    for (long, short) in [
        ("character varying", "varchar"),
        ("timestamp without time zone", "timestamp"),
        ("timestamp with time zone", "timestamptz"),
        ("time without time zone", "time"),
        ("double precision", "double"),
        ("unsigned big int", "bigint"),
    ] {
        if let Some(rest) = t.strip_prefix(long) {
            t = format!("{short}{rest}");
        }
    }
    let (base, rest) = match t.find('(') {
        Some(i) => (t[..i].trim().to_string(), t[i..].to_string()),
        None => (t.clone(), String::new()),
    };
    let base = match base.as_str() {
        "int" | "int4" | "integer" => "integer",
        "int8" | "bigint" => "bigint",
        "int2" | "smallint" => "smallint",
        "bool" | "boolean" => "boolean",
        "float8" | "double" => "double",
        "float4" | "real" => "real",
        "decimal" | "numeric" => "numeric",
        "character" | "char" | "bpchar" => "char",
        other => other,
    };
    format!("{base}{rest}")
}

/// What kind of value a type holds, to move a column between dialects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    TinyInt,
    SmallInt,
    Int,
    BigInt,
    Numeric,
    Real,
    Double,
    Bool,
    Text,
    Char,
    Varchar,
    Blob,
    Date,
    Time,
    Timestamp,
    TimestampTz,
    Uuid,
    Json,
    Other,
}

fn family_of(decl: &str) -> (Family, String) {
    let n = norm_type(decl);
    let (base, args) = match n.find('(') {
        Some(i) => (n[..i].to_string(), n[i..].to_string()),
        None => (n.clone(), String::new()),
    };
    let f = match base.as_str() {
        "tinyint" if args == "(1)" => Family::Bool,
        "tinyint" => Family::TinyInt,
        "smallint" => Family::SmallInt,
        "integer" | "mediumint" | "serial" => Family::Int,
        "bigint" | "hugeint" | "bigserial" => Family::BigInt,
        "numeric" | "money" => Family::Numeric,
        "real" | "float" => Family::Real,
        "double" => Family::Double,
        "boolean" => Family::Bool,
        "text" | "mediumtext" | "longtext" | "tinytext" | "clob" | "string" => Family::Text,
        "char" | "nchar" => Family::Char,
        "varchar" | "nvarchar" | "varchar2" => Family::Varchar,
        "blob" | "bytea" | "longblob" | "mediumblob" | "tinyblob" | "binary" | "varbinary" => {
            Family::Blob
        }
        "date" => Family::Date,
        "time" | "timetz" => Family::Time,
        "datetime" | "timestamp" => Family::Timestamp,
        "timestamptz" => Family::TimestampTz,
        "uuid" => Family::Uuid,
        "json" | "jsonb" => Family::Json,
        _ => Family::Other,
    };
    (f, args)
}

/// `decl`, written the way dialect `to` writes its type (a column moved from one database
/// kind to another).  What it does not know it leaves as it is.
pub fn convert_type(from: Dialect, to: Dialect, decl: &str) -> String {
    if from == to {
        return decl.to_string();
    }
    let (family, args) = family_of(decl);
    let sized = |name: &str| {
        if args.is_empty() {
            name.to_string()
        } else {
            format!("{name}{args}")
        }
    };
    match (to, family) {
        (_, Family::Other) => decl.to_string(),
        (
            Dialect::Sqlite,
            Family::TinyInt | Family::SmallInt | Family::Int | Family::BigInt | Family::Bool,
        ) => "INTEGER".into(),
        (Dialect::Sqlite, Family::Numeric) => sized("NUMERIC"),
        (Dialect::Sqlite, Family::Real | Family::Double) => "REAL".into(),
        (Dialect::Sqlite, Family::Text | Family::Json | Family::Uuid) => "TEXT".into(),
        (Dialect::Sqlite, Family::Char | Family::Varchar) => {
            sized(if matches!(family, Family::Char) {
                "CHAR"
            } else {
                "VARCHAR"
            })
        }
        (Dialect::Sqlite, Family::Blob) => "BLOB".into(),
        (Dialect::Sqlite, Family::Date) => "DATE".into(),
        (Dialect::Sqlite, Family::Time) => "TEXT".into(),
        (Dialect::Sqlite, Family::Timestamp | Family::TimestampTz) => "DATETIME".into(),
        (Dialect::Postgres, Family::TinyInt | Family::SmallInt) => "smallint".into(),
        (Dialect::Postgres, Family::Int) => "integer".into(),
        (Dialect::Postgres, Family::BigInt) => "bigint".into(),
        (Dialect::Postgres, Family::Numeric) => sized("numeric"),
        (Dialect::Postgres, Family::Real) => "real".into(),
        (Dialect::Postgres, Family::Double) => "double precision".into(),
        (Dialect::Postgres, Family::Bool) => "boolean".into(),
        (Dialect::Postgres, Family::Text) => "text".into(),
        (Dialect::Postgres, Family::Char) => sized("char"),
        (Dialect::Postgres, Family::Varchar) => sized("varchar"),
        (Dialect::Postgres, Family::Blob) => "bytea".into(),
        (Dialect::Postgres, Family::Date) => "date".into(),
        (Dialect::Postgres, Family::Time) => "time".into(),
        (Dialect::Postgres, Family::Timestamp) => "timestamp".into(),
        (Dialect::Postgres, Family::TimestampTz) => "timestamptz".into(),
        (Dialect::Postgres, Family::Uuid) => "uuid".into(),
        (Dialect::Postgres, Family::Json) => "jsonb".into(),
        (Dialect::MySql, Family::TinyInt) => "tinyint".into(),
        (Dialect::MySql, Family::SmallInt) => "smallint".into(),
        (Dialect::MySql, Family::Int) => "int".into(),
        (Dialect::MySql, Family::BigInt) => "bigint".into(),
        (Dialect::MySql, Family::Numeric) => sized("decimal"),
        (Dialect::MySql, Family::Real) => "float".into(),
        (Dialect::MySql, Family::Double) => "double".into(),
        (Dialect::MySql, Family::Bool) => "tinyint(1)".into(),
        (Dialect::MySql, Family::Text) => "text".into(),
        (Dialect::MySql, Family::Char) => sized("char"),
        (Dialect::MySql, Family::Varchar) => {
            if args.is_empty() {
                "varchar(255)".into()
            } else {
                sized("varchar")
            }
        }
        (Dialect::MySql, Family::Blob) => "blob".into(),
        (Dialect::MySql, Family::Date) => "date".into(),
        (Dialect::MySql, Family::Time) => "time".into(),
        (Dialect::MySql, Family::Timestamp | Family::TimestampTz) => "datetime".into(),
        (Dialect::MySql, Family::Uuid) => "char(36)".into(),
        (Dialect::MySql, Family::Json) => "json".into(),
        (Dialect::DuckDb, Family::TinyInt) => "tinyint".into(),
        (Dialect::DuckDb, Family::SmallInt) => "smallint".into(),
        (Dialect::DuckDb, Family::Int) => "integer".into(),
        (Dialect::DuckDb, Family::BigInt) => "bigint".into(),
        (Dialect::DuckDb, Family::Numeric) => sized("decimal"),
        (Dialect::DuckDb, Family::Real) => "real".into(),
        (Dialect::DuckDb, Family::Double) => "double".into(),
        (Dialect::DuckDb, Family::Bool) => "boolean".into(),
        (Dialect::DuckDb, Family::Text | Family::Char | Family::Varchar) => "varchar".into(),
        (Dialect::DuckDb, Family::Blob) => "blob".into(),
        (Dialect::DuckDb, Family::Date) => "date".into(),
        (Dialect::DuckDb, Family::Time) => "time".into(),
        (Dialect::DuckDb, Family::Timestamp) => "timestamp".into(),
        (Dialect::DuckDb, Family::TimestampTz) => "timestamptz".into(),
        (Dialect::DuckDb, Family::Uuid) => "uuid".into(),
        (Dialect::DuckDb, Family::Json) => "json".into(),
        (Dialect::Generic, Family::TinyInt | Family::SmallInt) => "SMALLINT".into(),
        (Dialect::Generic, Family::Int) => "INTEGER".into(),
        (Dialect::Generic, Family::BigInt) => "BIGINT".into(),
        (Dialect::Generic, Family::Numeric) => sized("DECIMAL"),
        (Dialect::Generic, Family::Real) => "REAL".into(),
        (Dialect::Generic, Family::Double) => "DOUBLE PRECISION".into(),
        (Dialect::Generic, Family::Bool) => "BOOLEAN".into(),
        (Dialect::Generic, Family::Text | Family::Json) => "CLOB".into(),
        (Dialect::Generic, Family::Char) => sized("CHAR"),
        (Dialect::Generic, Family::Varchar) => {
            if args.is_empty() {
                "VARCHAR(255)".into()
            } else {
                sized("VARCHAR")
            }
        }
        (Dialect::Generic, Family::Blob) => "BLOB".into(),
        (Dialect::Generic, Family::Date) => "DATE".into(),
        (Dialect::Generic, Family::Time) => "TIME".into(),
        (Dialect::Generic, Family::Timestamp | Family::TimestampTz) => "TIMESTAMP".into(),
        (Dialect::Generic, Family::Uuid) => "CHAR(36)".into(),
    }
}

/// A table moved from dialect `from` to dialect `to`: its types written the way `to` writes
/// them (defaults, which are expressions, are kept as they are).
pub fn convert_table(from: Dialect, to: Dialect, t: &TableDef) -> TableDef {
    let mut out = t.clone();
    for c in &mut out.columns {
        c.data_type = convert_type(from, to, &c.data_type);
    }
    out
}

// ---- names ---------------------------------------------------------------------------------

fn quote(d: Dialect, name: &str) -> String {
    d.quote_ident(name, false)
}

/// `schema.name`, each part quoted.
fn qtable(d: Dialect, qualified: &str) -> String {
    let (s, t) = schema::split_table_name(qualified);
    if s.is_empty() {
        quote(d, &t)
    } else {
        format!("{}.{}", quote(d, &s), quote(d, &t))
    }
}

fn qcols(d: Dialect, cols: &[String]) -> String {
    cols.iter()
        .map(|c| quote(d, c))
        .collect::<Vec<_>>()
        .join(", ")
}

fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn bare(qualified: &str) -> String {
    schema::split_table_name(qualified).1
}

fn joined(cols: &[String]) -> String {
    cols.join("_")
}

/// The name a foreign key gets when it has none.
pub fn fk_name(table: &str, cols: &[String]) -> String {
    format!("fk_{}_{}", bare(table), joined(cols))
}

/// The name an index gets when it has none.
pub fn index_name(table: &str, cols: &[String], unique: bool) -> String {
    format!(
        "{}_{}_{}",
        if unique { "uq" } else { "idx" },
        bare(table),
        joined(cols)
    )
}

/// The name `DROP CONSTRAINT` must use for `check`: its own, else the generated name of the
/// check of `t` with the same expression (SQL-30); `None` when that cannot be told.
fn drop_check_name(t: &TableDef, check: &CheckDef) -> Option<String> {
    if !check.name.is_empty() {
        return Some(check.name.clone());
    }
    let want = super::objects::normalize(&check.expr);
    let pos = t
        .checks
        .iter()
        .position(|c| super::objects::normalize(&c.expr) == want)?;
    let c = &t.checks[pos];
    Some(if c.name.is_empty() {
        check_name(&t.name, pos + 1)
    } else {
        c.name.clone()
    })
}

fn check_name(table: &str, n: usize) -> String {
    format!("ck_{}_{}", bare(table), n)
}

// ---- CREATE TABLE ------------------------------------------------------------------------

/// Whether column `c` of `t` is SQLite's `INTEGER PRIMARY KEY AUTOINCREMENT` (the only way
/// SQLite has an auto-increment).
fn sqlite_rowid_alias(d: Dialect, t: &TableDef, c: &ColumnDef) -> bool {
    d == Dialect::Sqlite
        && c.auto_increment
        && t.primary_key.len() == 1
        && t.primary_key[0].eq_ignore_ascii_case(&c.name)
}

fn sequence_name(t: &TableDef, c: &ColumnDef) -> String {
    format!("seq_{}_{}", t.name, c.name)
}

fn column_sql(d: Dialect, t: &TableDef, c: &ColumnDef) -> String {
    let mut s = format!("{} ", quote(d, &c.name));
    if sqlite_rowid_alias(d, t, c) {
        s.push_str("INTEGER PRIMARY KEY AUTOINCREMENT");
        return s;
    }
    s.push_str(c.data_type.trim());
    match d {
        Dialect::Postgres | Dialect::Generic if c.auto_increment => {
            s.push_str(" GENERATED BY DEFAULT AS IDENTITY")
        }
        _ => {}
    }
    if !c.nullable {
        s.push_str(" NOT NULL");
    }
    if c.auto_increment && d == Dialect::MySql {
        s.push_str(" AUTO_INCREMENT");
    }
    if c.auto_increment && d == Dialect::DuckDb && c.default.is_none() {
        s.push_str(&format!(" DEFAULT nextval({})", lit(&sequence_name(t, c))));
    } else if let Some(def) = c
        .default
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())
    {
        s.push_str(&format!(" DEFAULT {def}"));
    }
    if d == Dialect::MySql && !c.comment.is_empty() {
        s.push_str(&format!(" COMMENT {}", lit(&c.comment)));
    }
    s
}

fn fk_sql(d: Dialect, table: &str, f: &ForeignKeyDef) -> String {
    let name = if f.name.is_empty() {
        fk_name(table, &f.columns)
    } else {
        f.name.clone()
    };
    let mut s = format!(
        "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
        quote(d, &name),
        qcols(d, &f.columns),
        qtable(d, &f.ref_qualified()),
        qcols(d, &f.ref_columns)
    );
    for (what, a) in [("DELETE", &f.on_delete), ("UPDATE", &f.on_update)] {
        let a = a.trim();
        if !a.is_empty() && !a.eq_ignore_ascii_case("NO ACTION") {
            s.push_str(&format!(" ON {what} {}", a.to_ascii_uppercase()));
        }
    }
    s
}

fn check_sql(d: Dialect, table: &str, i: usize, c: &CheckDef) -> String {
    let name = if c.name.is_empty() {
        check_name(table, i + 1)
    } else {
        c.name.clone()
    };
    format!("CONSTRAINT {} CHECK ({})", quote(d, &name), c.expr.trim())
}

fn index_sql(d: Dialect, table: &str, i: &IndexDef) -> String {
    let name = if i.name.is_empty() {
        index_name(table, &i.columns, i.unique)
    } else {
        i.name.clone()
    };
    let entries: Vec<String> = i
        .columns
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let mut e = if is_plain_name(c) {
                quote(d, c)
            } else {
                c.clone()
            };
            if let Some(o) = i
                .column_options
                .get(k)
                .map(|o| o.trim())
                .filter(|o| !o.is_empty())
            {
                e.push(' ');
                e.push_str(o);
            }
            e
        })
        .collect();
    let mut s = format!(
        "CREATE {}INDEX {} ON {}",
        if i.unique { "UNIQUE " } else { "" },
        quote(d, &name),
        qtable(d, table)
    );
    let method = i.method.trim();
    if !method.is_empty()
        && !method.eq_ignore_ascii_case("btree")
        && matches!(d, Dialect::Postgres | Dialect::DuckDb)
    {
        s.push_str(&format!(" USING {method}"));
    }
    s.push_str(&format!(" ({})", entries.join(", ")));
    if !i.include.is_empty() && d == Dialect::Postgres {
        s.push_str(&format!(" INCLUDE ({})", qcols(d, &i.include)));
    }
    if d == Dialect::MySql && !method.is_empty() && !method.eq_ignore_ascii_case("btree") {
        s.push_str(&format!(" USING {method}"));
    }
    if let Some(w) = i
        .where_clause
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        && matches!(d, Dialect::Sqlite | Dialect::Postgres)
    {
        s.push_str(&format!(" WHERE {w}"));
    }
    s
}

/// `CREATE TABLE` alone: the columns and the constraints.
fn create_table_core(d: Dialect, t: &TableDef, name: &str) -> String {
    let mut parts: Vec<String> = t.columns.iter().map(|c| column_sql(d, t, c)).collect();
    let rowid = t.columns.iter().any(|c| sqlite_rowid_alias(d, t, c));
    if !t.primary_key.is_empty() && !rowid {
        parts.push(format!("PRIMARY KEY ({})", qcols(d, &t.primary_key)));
    }
    for f in &t.foreign_keys {
        parts.push(fk_sql(d, name, f));
    }
    for (i, c) in t.checks.iter().enumerate() {
        parts.push(check_sql(d, name, i, c));
    }
    let mut s = format!(
        "CREATE TABLE {} (\n  {}\n)",
        qtable(d, name),
        parts.join(",\n  ")
    );
    if d == Dialect::MySql && !t.comment.is_empty() {
        s.push_str(&format!(" COMMENT = {}", lit(&t.comment)));
    }
    s
}

fn comment_statements(d: Dialect, t: &TableDef) -> Vec<String> {
    if !matches!(d, Dialect::Postgres | Dialect::DuckDb) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if !t.comment.is_empty() {
        out.push(format!(
            "COMMENT ON TABLE {} IS {}",
            qtable(d, &t.qualified()),
            lit(&t.comment)
        ));
    }
    for c in t.columns.iter().filter(|c| !c.comment.is_empty()) {
        out.push(format!(
            "COMMENT ON COLUMN {}.{} IS {}",
            qtable(d, &t.qualified()),
            quote(d, &c.name),
            lit(&c.comment)
        ));
    }
    out
}

fn sequences(d: Dialect, t: &TableDef) -> Vec<String> {
    if d != Dialect::DuckDb {
        return Vec::new();
    }
    t.columns
        .iter()
        .filter(|c| c.auto_increment && c.default.is_none())
        .map(|c| format!("CREATE SEQUENCE {}", quote(d, &sequence_name(t, c))))
        .collect()
}

fn index_statements(d: Dialect, t: &TableDef) -> Vec<String> {
    t.indexes
        .iter()
        .map(|i| index_sql(d, &t.qualified(), i))
        .collect()
}

/// The statements that create `t`: its sequences, the table, its indexes and comments.
pub fn create_table(d: Dialect, t: &TableDef) -> Vec<String> {
    let mut out = sequences(d, t);
    out.push(create_table_core(d, t, &t.qualified()));
    out.extend(index_statements(d, t));
    out.extend(comment_statements(d, t));
    out
}

pub fn drop_table(d: Dialect, qualified: &str) -> String {
    format!("DROP TABLE {}", qtable(d, qualified))
}

// ---- changes -------------------------------------------------------------------------------

/// One change to a database.  Every variant holds what its opposite needs ([`Change::inverse`]).
/// `table` is the table's `schema.name` at the time of the change.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    CreateTable(TableDef),
    DropTable(TableDef),
    RenameTable {
        from: String,
        to: String,
    },
    SetTableComment {
        table: String,
        from: String,
        to: String,
    },
    AddColumn {
        table: String,
        column: ColumnDef,
    },
    DropColumn {
        table: String,
        column: ColumnDef,
    },
    RenameColumn {
        table: String,
        from: String,
        to: String,
    },
    /// `from` and `to` carry the column's name after any rename.
    AlterColumn {
        table: String,
        from: ColumnDef,
        to: ColumnDef,
    },
    SetPrimaryKey {
        table: String,
        from: Vec<String>,
        to: Vec<String>,
    },
    /// The columns in a new order (`from` and `to` hold every column's name).
    ReorderColumns {
        table: String,
        from: Vec<String>,
        to: Vec<String>,
    },
    AddIndex {
        table: String,
        index: IndexDef,
    },
    DropIndex {
        table: String,
        index: IndexDef,
    },
    AddForeignKey {
        table: String,
        fk: ForeignKeyDef,
    },
    DropForeignKey {
        table: String,
        fk: ForeignKeyDef,
    },
    AddCheck {
        table: String,
        check: CheckDef,
    },
    DropCheck {
        table: String,
        check: CheckDef,
    },
    CreateView(ViewDef),
    DropView(ViewDef),
    ReplaceView {
        from: ViewDef,
        to: ViewDef,
    },
    CreateTrigger(TriggerDef),
    DropTrigger(TriggerDef),
    ReplaceTrigger {
        from: TriggerDef,
        to: TriggerDef,
    },
}

impl Change {
    /// A change to a view or a trigger (not to a table's own definition).
    pub fn is_object(&self) -> bool {
        matches!(
            self,
            Change::CreateView(_)
                | Change::DropView(_)
                | Change::ReplaceView { .. }
                | Change::CreateTrigger(_)
                | Change::DropTrigger(_)
                | Change::ReplaceTrigger { .. }
        )
    }

    /// The table the change is about.
    pub fn table(&self) -> String {
        match self {
            Change::CreateView(v) | Change::DropView(v) | Change::ReplaceView { to: v, .. } => {
                v.qualified()
            }
            Change::CreateTrigger(t)
            | Change::DropTrigger(t)
            | Change::ReplaceTrigger { to: t, .. } => t.table.clone(),
            Change::CreateTable(t) | Change::DropTable(t) => t.qualified(),
            Change::RenameTable { from, .. } => from.clone(),
            Change::SetTableComment { table, .. }
            | Change::AddColumn { table, .. }
            | Change::DropColumn { table, .. }
            | Change::RenameColumn { table, .. }
            | Change::AlterColumn { table, .. }
            | Change::SetPrimaryKey { table, .. }
            | Change::ReorderColumns { table, .. }
            | Change::AddIndex { table, .. }
            | Change::DropIndex { table, .. }
            | Change::AddForeignKey { table, .. }
            | Change::DropForeignKey { table, .. }
            | Change::AddCheck { table, .. }
            | Change::DropCheck { table, .. } => table.clone(),
        }
    }

    /// The change that undoes this one.
    pub fn inverse(&self) -> Change {
        match self.clone() {
            Change::CreateTable(t) => Change::DropTable(t),
            Change::DropTable(t) => Change::CreateTable(t),
            Change::RenameTable { from, to } => Change::RenameTable { from: to, to: from },
            Change::SetTableComment { table, from, to } => Change::SetTableComment {
                table,
                from: to,
                to: from,
            },
            Change::AddColumn { table, column } => Change::DropColumn { table, column },
            Change::DropColumn { table, column } => Change::AddColumn { table, column },
            Change::RenameColumn { table, from, to } => Change::RenameColumn {
                table,
                from: to,
                to: from,
            },
            Change::AlterColumn { table, from, to } => Change::AlterColumn {
                table,
                from: to,
                to: from,
            },
            Change::SetPrimaryKey { table, from, to } => Change::SetPrimaryKey {
                table,
                from: to,
                to: from,
            },
            Change::ReorderColumns { table, from, to } => Change::ReorderColumns {
                table,
                from: to,
                to: from,
            },
            Change::AddIndex { table, index } => Change::DropIndex { table, index },
            Change::DropIndex { table, index } => Change::AddIndex { table, index },
            Change::AddForeignKey { table, fk } => Change::DropForeignKey { table, fk },
            Change::DropForeignKey { table, fk } => Change::AddForeignKey { table, fk },
            Change::AddCheck { table, check } => Change::DropCheck { table, check },
            Change::DropCheck { table, check } => Change::AddCheck { table, check },
            Change::CreateView(v) => Change::DropView(v),
            Change::DropView(v) => Change::CreateView(v),
            Change::ReplaceView { from, to } => Change::ReplaceView { from: to, to: from },
            Change::CreateTrigger(t) => Change::DropTrigger(t),
            Change::DropTrigger(t) => Change::CreateTrigger(t),
            Change::ReplaceTrigger { from, to } => Change::ReplaceTrigger { from: to, to: from },
        }
    }

    /// One line for a list or a tree.
    pub fn describe(&self) -> String {
        match self {
            Change::CreateTable(t) => format!(
                "Create table {} ({} columns)",
                t.qualified(),
                t.columns.len()
            ),
            Change::DropTable(t) => format!("Drop table {}", t.qualified()),
            Change::RenameTable { from, to } => format!("Rename table {from} to {to}"),
            Change::SetTableComment { table, .. } => format!("Change the comment of {table}"),
            Change::AddColumn { column, .. } => {
                format!("Add column {} {}", column.name, column.data_type)
            }
            Change::DropColumn { column, .. } => format!("Drop column {}", column.name),
            Change::RenameColumn { from, to, .. } => format!("Rename column {from} to {to}"),
            Change::AlterColumn { from, to, .. } => {
                let mut what = Vec::new();
                if norm_type(&from.data_type) != norm_type(&to.data_type) {
                    what.push(format!("type {} to {}", from.data_type, to.data_type));
                }
                if from.nullable != to.nullable {
                    what.push(if to.nullable {
                        "allow NULL".into()
                    } else {
                        "NOT NULL".into()
                    });
                }
                if from.default != to.default {
                    what.push(format!(
                        "default {}",
                        to.default.as_deref().unwrap_or("none")
                    ));
                }
                if from.auto_increment != to.auto_increment {
                    what.push(if to.auto_increment {
                        "auto-increment on".into()
                    } else {
                        "auto-increment off".into()
                    });
                }
                if from.comment != to.comment {
                    what.push("comment".into());
                }
                format!("Change column {}: {}", to.name, what.join(", "))
            }
            Change::SetPrimaryKey { from, to, .. } => {
                format!("Primary key ({}) to ({})", from.join(", "), to.join(", "))
            }
            Change::ReorderColumns { to, .. } => format!("Reorder the columns: {}", to.join(", ")),
            Change::AddIndex { index, .. } => format!(
                "Add {}index {} ({})",
                if index.unique { "unique " } else { "" },
                index.name,
                index.columns.join(", ")
            ),
            Change::DropIndex { index, .. } => format!("Drop index {}", index.name),
            Change::AddForeignKey { fk, .. } => format!(
                "Add foreign key ({}) to {} ({})",
                fk.columns.join(", "),
                fk.ref_table,
                fk.ref_columns.join(", ")
            ),
            Change::DropForeignKey { fk, .. } => {
                format!("Drop foreign key {} ({})", fk.name, fk.columns.join(", "))
            }
            Change::AddCheck { check, .. } => format!("Add check {}", check.expr),
            Change::DropCheck { check, .. } => format!(
                "Drop check {}",
                if check.name.is_empty() {
                    &check.expr
                } else {
                    &check.name
                }
            ),
            Change::CreateView(v) => format!(
                "Create {}view {}",
                if v.materialized { "materialized " } else { "" },
                v.qualified()
            ),
            Change::DropView(v) => format!(
                "Drop {}view {}",
                if v.materialized { "materialized " } else { "" },
                v.qualified()
            ),
            Change::ReplaceView { to, .. } => {
                format!("Change the query of view {}", to.qualified())
            }
            Change::CreateTrigger(t) => format!("Create trigger {} on {}", t.name, t.table),
            Change::DropTrigger(t) => format!("Drop trigger {} on {}", t.name, t.table),
            Change::ReplaceTrigger { to, .. } => {
                format!("Change trigger {} on {}", to.name, to.table)
            }
        }
    }
}

/// `t` with change `ch` made (a table-level change; creating and dropping tables are not).
pub fn apply(t: &mut TableDef, ch: &Change) {
    match ch {
        Change::CreateTable(_) | Change::DropTable(_) => {}
        Change::CreateView(_)
        | Change::DropView(_)
        | Change::ReplaceView { .. }
        | Change::CreateTrigger(_)
        | Change::DropTrigger(_)
        | Change::ReplaceTrigger { .. } => {}
        Change::RenameTable { to, .. } => {
            let (s, n) = schema::split_table_name(to);
            t.schema = s;
            t.name = n;
        }
        Change::SetTableComment { to, .. } => t.comment = to.clone(),
        Change::AddColumn { column, .. } => t.columns.push(column.clone()),
        Change::DropColumn { column, .. } => {
            t.columns
                .retain(|c| !c.name.eq_ignore_ascii_case(&column.name));
            t.primary_key
                .retain(|k| !k.eq_ignore_ascii_case(&column.name));
        }
        Change::RenameColumn { from, to, .. } => {
            let swap = |v: &mut Vec<String>| {
                for x in v.iter_mut().filter(|x| x.eq_ignore_ascii_case(from)) {
                    *x = to.clone();
                }
            };
            for c in t
                .columns
                .iter_mut()
                .filter(|c| c.name.eq_ignore_ascii_case(from))
            {
                c.name = to.clone();
            }
            swap(&mut t.primary_key);
            for i in &mut t.indexes {
                swap(&mut i.columns);
            }
            for f in &mut t.foreign_keys {
                swap(&mut f.columns);
            }
        }
        Change::AlterColumn { to, .. } => {
            if let Some(c) = t
                .columns
                .iter_mut()
                .find(|c| c.name.eq_ignore_ascii_case(&to.name))
            {
                let original = c.original.clone();
                *c = to.clone();
                c.original = original;
            }
        }
        Change::SetPrimaryKey { to, .. } => t.primary_key = to.clone(),
        Change::ReorderColumns { to, .. } => {
            let mut cols = std::mem::take(&mut t.columns);
            let mut ordered = Vec::with_capacity(cols.len());
            for name in to {
                if let Some(p) = cols.iter().position(|c| c.name.eq_ignore_ascii_case(name)) {
                    ordered.push(cols.remove(p));
                }
            }
            ordered.extend(cols);
            t.columns = ordered;
        }
        Change::AddIndex { index, .. } => t.indexes.push(index.clone()),
        Change::DropIndex { index, .. } => t
            .indexes
            .retain(|i| !i.name.eq_ignore_ascii_case(&index.name)),
        Change::AddForeignKey { fk, .. } => t.foreign_keys.push(fk.clone()),
        Change::DropForeignKey { fk, .. } => {
            let named = !fk.name.is_empty();
            t.foreign_keys.retain(|f| {
                if named {
                    !f.name.eq_ignore_ascii_case(&fk.name)
                } else {
                    !f.same_shape(fk)
                }
            });
        }
        Change::AddCheck { check, .. } => t.checks.push(check.clone()),
        Change::DropCheck { check, .. } => {
            let named = !check.name.is_empty();
            t.checks.retain(|c| {
                if named {
                    !c.name.eq_ignore_ascii_case(&check.name)
                } else {
                    c.expr.trim() != check.expr.trim()
                }
            });
        }
    }
}

/// How the columns of two descriptions are matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// By the original name each column of `new` remembers: renames are found.
    ByOriginal,
    /// By name (two schemas compared: no renames).
    ByName,
}

/// The changes that make `old` into `new`, in an order that works: constraints and indexes
/// out of the way first, columns, then the new constraints, the table's rename last (the
/// changes name the table as `old` has it).
pub fn diff_table(old: &TableDef, new: &TableDef, how: Match) -> Vec<Change> {
    let table = old.qualified();
    let mut out = Vec::new();
    // Columns of `new` paired with the column of `old` they come from.
    let source = |c: &ColumnDef| -> Option<&ColumnDef> {
        match how {
            Match::ByOriginal => c.original.as_deref().and_then(|o| old.column(o)),
            Match::ByName => old.column(&c.name),
        }
    };
    let kept: Vec<(&ColumnDef, &ColumnDef)> = new
        .columns
        .iter()
        .filter_map(|n| source(n).map(|o| (o, n)))
        .collect();
    let dropped: Vec<&ColumnDef> = old
        .columns
        .iter()
        .filter(|o| !kept.iter().any(|(k, _)| std::ptr::eq(*k, *o)))
        .collect();
    let renamed = |o: &ColumnDef, n: &ColumnDef| !o.name.eq_ignore_ascii_case(&n.name);
    let dropping = |name: &str| dropped.iter().any(|c| c.name.eq_ignore_ascii_case(name));
    // The name a column of `old` has after the renames.
    let renamed_to = |name: &str| -> String {
        kept.iter()
            .find(|(o, _)| o.name.eq_ignore_ascii_case(name))
            .map_or_else(|| name.to_string(), |(_, n)| n.name.clone())
    };

    // 1. Out of the way: foreign keys, checks and indexes that go or change.
    for f in &old.foreign_keys {
        let touches_dropped = f.columns.iter().any(|c| dropping(c));
        let stays = new.foreign_keys.iter().any(|n| {
            if f.name.is_empty() {
                n.same_shape(f)
            } else {
                n.name.eq_ignore_ascii_case(&f.name) && n.same_shape(f)
            }
        });
        // A key on a renamed column is carried by the rename (its columns are renamed too).
        let carried = new.foreign_keys.iter().any(|n| {
            let mut m = f.clone();
            m.columns = f.columns.iter().map(|c| renamed_to(c)).collect();
            n.same_shape(&m) && (f.name.is_empty() || n.name.eq_ignore_ascii_case(&f.name))
        });
        if touches_dropped || !(stays || carried) {
            out.push(Change::DropForeignKey {
                table: table.clone(),
                fk: f.clone(),
            });
        }
    }
    for c in &old.checks {
        if !new.checks.iter().any(|n| {
            if c.name.is_empty() {
                n.expr.trim() == c.expr.trim()
            } else {
                n.name.eq_ignore_ascii_case(&c.name) && n.expr.trim() == c.expr.trim()
            }
        }) {
            out.push(Change::DropCheck {
                table: table.clone(),
                check: c.clone(),
            });
        }
    }
    for i in &old.indexes {
        let touches_dropped = i.columns.iter().any(|c| dropping(c));
        let carried = new.indexes.iter().any(|n| {
            n.name.eq_ignore_ascii_case(&i.name)
                && n.unique == i.unique
                && lower_all(&n.columns)
                    == lower_all(&i.columns.iter().map(|c| renamed_to(c)).collect::<Vec<_>>())
                && n.where_clause == i.where_clause
                && n.method.eq_ignore_ascii_case(&i.method)
                && lower_all(&n.include) == lower_all(&i.include)
                && n.column_options == i.column_options
        });
        if touches_dropped || !carried {
            out.push(Change::DropIndex {
                table: table.clone(),
                index: i.clone(),
            });
        }
    }
    // 2. Columns: renames, additions, alterations.
    for (o, n) in &kept {
        if renamed(o, n) {
            out.push(Change::RenameColumn {
                table: table.clone(),
                from: o.name.clone(),
                to: n.name.clone(),
            });
        }
    }
    for n in new.columns.iter().filter(|n| source(n).is_none()) {
        out.push(Change::AddColumn {
            table: table.clone(),
            column: n.clone(),
        });
    }
    for (o, n) in &kept {
        if !o.same_definition(n) {
            let mut from = (*o).clone();
            from.name = n.name.clone();
            out.push(Change::AlterColumn {
                table: table.clone(),
                from,
                to: (*n).clone(),
            });
        }
    }
    // 3. The primary key (its columns by their new names).
    let old_pk: Vec<String> = old
        .primary_key
        .iter()
        .filter(|k| !dropping(k))
        .map(|k| renamed_to(k))
        .collect();
    if lower_all(&old_pk) != lower_all(&new.primary_key)
        || old.primary_key.iter().any(|k| dropping(k))
    {
        out.push(Change::SetPrimaryKey {
            table: table.clone(),
            from: old_pk,
            to: new.primary_key.clone(),
        });
    }
    // 4. Dropped columns.
    for c in &dropped {
        out.push(Change::DropColumn {
            table: table.clone(),
            column: (*c).clone(),
        });
    }
    // 5. New indexes, keys and checks.
    for n in &new.indexes {
        let was = out.iter().any(|c| matches!(c, Change::DropIndex { index, .. } if index.name.eq_ignore_ascii_case(&n.name)));
        let existed = old
            .indexes
            .iter()
            .any(|i| i.name.eq_ignore_ascii_case(&n.name));
        if was || !existed {
            out.push(Change::AddIndex {
                table: table.clone(),
                index: n.clone(),
            });
        }
    }
    for n in &new.foreign_keys {
        let dropped_it = out.iter().any(|c| matches!(c, Change::DropForeignKey { fk, .. } if (fk.name.is_empty() && fk.same_shape(n)) || (!fk.name.is_empty() && fk.name.eq_ignore_ascii_case(&n.name))));
        let existed = old.foreign_keys.iter().any(|f| {
            if n.name.is_empty() {
                f.same_shape(n)
            } else {
                f.name.eq_ignore_ascii_case(&n.name)
            }
        });
        let carried = old.foreign_keys.iter().any(|f| {
            let mut m = f.clone();
            m.columns = f.columns.iter().map(|c| renamed_to(c)).collect();
            m.same_shape(n)
        });
        if dropped_it || !(existed || carried) {
            out.push(Change::AddForeignKey {
                table: table.clone(),
                fk: n.clone(),
            });
        }
    }
    for n in &new.checks {
        let existed = old.checks.iter().any(|c| {
            c.expr.trim() == n.expr.trim()
                && (n.name.is_empty() || c.name.eq_ignore_ascii_case(&n.name))
        });
        if !existed {
            out.push(Change::AddCheck {
                table: table.clone(),
                check: n.clone(),
            });
        }
    }
    // The order of the columns: what the old ones (renamed, the dropped gone) followed by the new
    // ones make, against what `new` lists.
    // `kept` follows the order of `new`; the old order is the order of `old.columns`.
    let mut old_order: Vec<(usize, String)> = kept
        .iter()
        .map(|(o, n)| {
            (
                old.columns
                    .iter()
                    .position(|x| std::ptr::eq(x, *o))
                    .unwrap_or(0),
                n.name.clone(),
            )
        })
        .collect();
    old_order.sort_by_key(|(i, _)| *i);
    let mut current: Vec<String> = old_order.into_iter().map(|(_, n)| n).collect();
    current.extend(
        new.columns
            .iter()
            .filter(|n| source(n).is_none())
            .map(|n| n.name.clone()),
    );
    let wanted: Vec<String> = new.columns.iter().map(|c| c.name.clone()).collect();
    if lower_all(&current) != lower_all(&wanted) {
        out.push(Change::ReorderColumns {
            table: table.clone(),
            from: current,
            to: wanted,
        });
    }
    if old.comment != new.comment {
        out.push(Change::SetTableComment {
            table: table.clone(),
            from: old.comment.clone(),
            to: new.comment.clone(),
        });
    }
    if old.qualified() != new.qualified() {
        out.push(Change::RenameTable {
            from: table,
            to: new.qualified(),
        });
    }
    out
}

// ---- risks ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RiskLevel {
    /// Worth knowing.
    Info,
    /// May fail or change behavior.
    Warning,
    /// Loses data: needs a second confirmation.
    Danger,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    pub level: RiskLevel,
    pub text: String,
}

/// Whether changing a column from `from` to `to` may lose values.
fn narrows(from: &str, to: &str) -> bool {
    let (a, aa) = family_of(from);
    let (b, ba) = family_of(to);
    let rank = |f: Family| match f {
        Family::TinyInt => Some(1),
        Family::SmallInt => Some(2),
        Family::Int => Some(3),
        Family::BigInt => Some(4),
        _ => None,
    };
    if let (Some(x), Some(y)) = (rank(a), rank(b)) {
        return y < x;
    }
    let size = |s: &str| {
        s.trim_matches(|c| c == '(' || c == ')')
            .split(',')
            .next()
            .and_then(|n| n.trim().parse::<u32>().ok())
    };
    if matches!(a, Family::Varchar | Family::Char | Family::Numeric) && a == b {
        return match (size(&aa), size(&ba)) {
            (Some(x), Some(y)) => y < x,
            (Some(_), None) | (None, Some(_)) => false,
            _ => false,
        };
    }
    let texty = |f: Family| matches!(f, Family::Text | Family::Varchar | Family::Char);
    // Text to something that is not text, a float to an integer, a timestamp to a date.
    (texty(a) && !texty(b))
        || (matches!(a, Family::Real | Family::Double | Family::Numeric) && rank(b).is_some())
        || (matches!(a, Family::Timestamp | Family::TimestampTz)
            && matches!(b, Family::Date | Family::Time))
        || (texty(b) && matches!(a, Family::Blob))
}

/// What can go wrong with `changes` on `d`: before they run, once for each.
pub fn risks(d: Dialect, changes: &[Change]) -> Vec<Risk> {
    risks_for(d, changes, None)
}

/// [`risks`] that knows the triggers of the database (`None`: not known) (SQL-24).
pub fn risks_for(d: Dialect, changes: &[Change], triggers: Option<&[TriggerDef]>) -> Vec<Risk> {
    let mut out = Vec::new();
    let mut add = |level: RiskLevel, text: String| out.push(Risk { level, text });
    for ch in changes {
        match ch {
            Change::DropTable(t) => add(
                RiskLevel::Danger,
                format!(
                    "Dropping {} deletes all its rows and cannot be undone.",
                    t.qualified()
                ),
            ),
            Change::DropColumn { table, column } => add(
                RiskLevel::Danger,
                format!(
                    "Dropping column {} of {table} deletes its values.",
                    column.name
                ),
            ),
            Change::AlterColumn { table, from, to } => {
                if norm_type(&from.data_type) != norm_type(&to.data_type) {
                    if narrows(&from.data_type, &to.data_type) {
                        add(
                            RiskLevel::Danger,
                            format!(
                                "{table}.{}: {} to {} may truncate or lose values.",
                                to.name, from.data_type, to.data_type
                            ),
                        );
                    } else {
                        add(
                            RiskLevel::Warning,
                            format!(
                                "{table}.{}: the values are converted from {} to {}; it fails when one cannot be.",
                                to.name, from.data_type, to.data_type
                            ),
                        );
                    }
                }
                if from.nullable && !to.nullable {
                    add(
                        RiskLevel::Warning,
                        format!(
                            "{table}.{} becomes NOT NULL: it fails when a row holds NULL there.",
                            to.name
                        ),
                    );
                }
            }
            Change::AddColumn { table, column }
                if !column.nullable && column.default.is_none() && !column.auto_increment =>
            {
                add(
                    RiskLevel::Warning,
                    format!(
                        "{table}.{} is NOT NULL without a default: it fails when the table has rows.",
                        column.name
                    ),
                );
            }
            Change::SetPrimaryKey { table, .. } => add(
                RiskLevel::Warning,
                format!(
                    "A new primary key on {table} fails when its columns hold duplicates or NULL; foreign keys that refer to the old one break."
                ),
            ),
            Change::AddIndex { table, index } if index.unique => add(
                RiskLevel::Warning,
                format!(
                    "Unique index {} on {table} fails when the rows already repeat its values.",
                    index.name
                ),
            ),
            Change::AddForeignKey { table, fk } => add(
                RiskLevel::Warning,
                format!(
                    "The foreign key on {table} ({}) fails when a row has no match in {}.",
                    fk.columns.join(", "),
                    fk.ref_table
                ),
            ),
            Change::AddCheck { table, check } => add(
                RiskLevel::Warning,
                format!(
                    "The check ({}) on {table} fails when a row already breaks it.",
                    check.expr
                ),
            ),
            Change::DropView(v) => add(
                RiskLevel::Warning,
                format!(
                    "Dropping view {} breaks the queries and views that read it.",
                    v.qualified()
                ),
            ),
            Change::ReplaceView { to, .. } if d == Dialect::Sqlite || to.materialized => add(
                RiskLevel::Warning,
                format!(
                    "View {} is dropped and created again; a materialized view loses its stored rows until it is refreshed.",
                    to.qualified()
                ),
            ),
            Change::DropTrigger(t) => add(
                RiskLevel::Warning,
                format!(
                    "Dropping trigger {} stops what it did on {}.",
                    t.name, t.table
                ),
            ),
            Change::ReorderColumns { table, .. }
                if matches!(d, Dialect::Postgres | Dialect::Generic) =>
            {
                add(
                    RiskLevel::Warning,
                    format!(
                        "{} cannot move the columns of {table}: the order change is not applied (only a table rebuilt by hand would do it).",
                        d.name()
                    ),
                )
            }
            Change::ReorderColumns { table, .. } if d == Dialect::MySql => add(
                RiskLevel::Info,
                format!(
                    "The columns of {table} are moved with MODIFY COLUMN ... AFTER: MySQL copies the table."
                ),
            ),
            Change::RenameTable { from, to } => add(
                RiskLevel::Warning,
                format!(
                    "Renaming {from} to {to} breaks the views, queries and programs that use the old name."
                ),
            ),
            Change::RenameColumn { table, from, to } => add(
                RiskLevel::Warning,
                format!(
                    "Renaming {table}.{from} to {to} breaks the views, queries and programs that use the old name."
                ),
            ),
            _ => {}
        }
    }
    let rebuilds = changes.iter().any(|c| needs_rebuild(d, c));
    if rebuilds {
        let head = format!(
            "{} cannot make this change in place: the table is rebuilt (a copy is made, the rows are copied over, the old table is dropped). Views on it stay;",
            d.name()
        );
        match triggers {
            Some(all) => {
                let rebuilt: Vec<String> = changes
                    .iter()
                    .filter(|c| needs_rebuild(d, c))
                    .map(|c| bare(&c.table()))
                    .collect();
                let names: Vec<&str> = all
                    .iter()
                    .filter(|t| {
                        rebuilt
                            .iter()
                            .any(|r| r.eq_ignore_ascii_case(&bare(&t.table)))
                    })
                    .map(|t| t.name.as_str())
                    .collect();
                if names.is_empty() {
                    add(
                        RiskLevel::Warning,
                        head.trim_end_matches(';').to_string() + ".",
                    );
                } else {
                    add(
                        RiskLevel::Warning,
                        format!(
                            "{head} its triggers ({}) are dropped with it and created again by this script.",
                            names.join(", ")
                        ),
                    );
                }
            }
            None => add(
                RiskLevel::Danger,
                format!("{head} its triggers are dropped with it: create them again afterwards."),
            ),
        }
    }
    if !transactional_ddl(d) {
        add(
            RiskLevel::Warning,
            format!(
                "{} commits each DDL statement at once: if one fails, the ones before it stay.",
                d.name()
            ),
        );
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.level));
    out
}

// ---- statements ----------------------------------------------------------------------------

/// Whether `d` has to rebuild the table to make `c`.
pub fn needs_rebuild(d: Dialect, c: &Change) -> bool {
    match d {
        Dialect::Sqlite => match c {
            Change::DropColumn { .. }
            | Change::SetPrimaryKey { .. }
            | Change::AddForeignKey { .. }
            | Change::DropForeignKey { .. }
            | Change::AddCheck { .. }
            | Change::DropCheck { .. }
            | Change::ReorderColumns { .. } => true,
            Change::AlterColumn { from, to, .. } => {
                !from.same_definition(to)
                    && (norm_type(&from.data_type) != norm_type(&to.data_type)
                        || from.nullable != to.nullable
                        || from.default != to.default
                        || from.auto_increment != to.auto_increment)
            }
            Change::AddColumn { column, .. } => {
                (!column.nullable && column.default.is_none()) || column.auto_increment
            }
            _ => false,
        },
        Dialect::DuckDb => matches!(
            c,
            Change::ReorderColumns { .. }
                | Change::SetPrimaryKey { .. }
                | Change::AddForeignKey { .. }
                | Change::DropForeignKey { .. }
                | Change::AddCheck { .. }
                | Change::DropCheck { .. }
        ),
        _ => false,
    }
}

/// A rebuild of `old` into `new`: a temporary table, the rows copied, the swap.
fn rebuild(d: Dialect, old: &TableDef, new: &TableDef) -> Vec<String> {
    let temp = TableDef {
        name: format!("{}__new", old.name),
        ..new.clone()
    };
    let mut out = Vec::new();
    if d == Dialect::Sqlite {
        out.push("PRAGMA foreign_keys=OFF".into());
    }
    out.extend(sequences(d, &temp));
    out.push(create_table_core(d, &temp, &temp.qualified()));
    // The columns that have rows to copy: those the old table had.
    let mut to_cols = Vec::new();
    let mut from_exprs = Vec::new();
    for n in &new.columns {
        let Some(o) = n.original.as_deref().and_then(|o| old.column(o)) else {
            continue;
        };
        to_cols.push(quote(d, &n.name));
        let src = quote(d, &o.name);
        from_exprs.push(if norm_type(&o.data_type) != norm_type(&n.data_type) {
            format!("CAST({src} AS {})", n.data_type.trim())
        } else {
            src
        });
    }
    if !to_cols.is_empty() {
        out.push(format!(
            "INSERT INTO {} ({}) SELECT {} FROM {}",
            qtable(d, &temp.qualified()),
            to_cols.join(", "),
            from_exprs.join(", "),
            qtable(d, &old.qualified())
        ));
    }
    out.push(drop_table(d, &old.qualified()));
    if d == Dialect::Sqlite {
        // Views that read the table are checked by the rename: while the table is away they would
        // fail it. The legacy mode leaves them alone (the table is back a moment later).
        out.push("PRAGMA legacy_alter_table=ON".into());
    }
    out.push(format!(
        "ALTER TABLE {} RENAME TO {}",
        qtable(d, &temp.qualified()),
        quote(d, &new.name)
    ));
    if d == Dialect::Sqlite {
        out.push("PRAGMA legacy_alter_table=OFF".into());
    }
    out.extend(index_statements(d, new));
    out.extend(comment_statements(d, new));
    if d == Dialect::Sqlite {
        out.push("PRAGMA foreign_keys=ON".into());
    }
    out
}

fn alter_column_pg(d: Dialect, table: &str, from: &ColumnDef, to: &ColumnDef) -> Vec<String> {
    let t = qtable(d, table);
    let c = quote(d, &to.name);
    let mut out = Vec::new();
    if norm_type(&from.data_type) != norm_type(&to.data_type) {
        match d {
            Dialect::Postgres => out.push(format!(
                "ALTER TABLE {t} ALTER COLUMN {c} TYPE {} USING {c}::{}",
                to.data_type.trim(),
                to.data_type.trim()
            )),
            _ => out.push(format!(
                "ALTER TABLE {t} ALTER COLUMN {c} SET DATA TYPE {}",
                to.data_type.trim()
            )),
        }
    }
    if from.nullable != to.nullable {
        out.push(format!(
            "ALTER TABLE {t} ALTER COLUMN {c} {} NOT NULL",
            if to.nullable { "DROP" } else { "SET" }
        ));
    }
    if from.default != to.default {
        match to
            .default
            .as_deref()
            .map(str::trim)
            .filter(|x| !x.is_empty())
        {
            Some(x) => out.push(format!("ALTER TABLE {t} ALTER COLUMN {c} SET DEFAULT {x}")),
            None => out.push(format!("ALTER TABLE {t} ALTER COLUMN {c} DROP DEFAULT")),
        }
    }
    if from.auto_increment != to.auto_increment && matches!(d, Dialect::Postgres | Dialect::Generic)
    {
        out.push(if to.auto_increment {
            format!("ALTER TABLE {t} ALTER COLUMN {c} ADD GENERATED BY DEFAULT AS IDENTITY")
        } else {
            format!("ALTER TABLE {t} ALTER COLUMN {c} DROP IDENTITY IF EXISTS")
        });
    }
    if from.comment != to.comment && matches!(d, Dialect::Postgres | Dialect::DuckDb) {
        out.push(format!(
            "COMMENT ON COLUMN {t}.{c} IS {}",
            if to.comment.is_empty() {
                "NULL".to_string()
            } else {
                lit(&to.comment)
            }
        ));
    }
    out
}

fn view_create(d: Dialect, v: &ViewDef) -> String {
    let body = v.body.trim().trim_end_matches(';');
    if v.materialized && d == Dialect::Postgres {
        format!(
            "CREATE MATERIALIZED VIEW {} AS {body}",
            qtable(d, &v.qualified())
        )
    } else {
        format!("CREATE VIEW {} AS {body}", qtable(d, &v.qualified()))
    }
}

/// Whether a changed view is replaced with `CREATE OR REPLACE` (the dependants stay) and not dropped.
fn view_replaces_in_place(d: Dialect, to: &ViewDef) -> bool {
    matches!(d, Dialect::Postgres | Dialect::MySql | Dialect::DuckDb) && !to.materialized
}

fn view_drop(d: Dialect, v: &ViewDef) -> String {
    format!(
        "DROP {}VIEW {}",
        if v.materialized && d == Dialect::Postgres {
            "MATERIALIZED "
        } else {
            ""
        },
        qtable(d, &v.qualified())
    )
}

fn trigger_drop(d: Dialect, t: &TriggerDef) -> String {
    match d {
        Dialect::Postgres => format!(
            "DROP TRIGGER {} ON {}",
            quote(d, &t.name),
            qtable(d, &t.table)
        ),
        _ => format!("DROP TRIGGER {}", quote(d, &t.name)),
    }
}

/// The statements of one change that needs no rebuild.  `t` is the table before it.
fn change_sql(d: Dialect, t: &TableDef, ch: &Change) -> Vec<String> {
    match ch {
        Change::CreateView(v) => vec![view_create(d, v)],
        Change::DropView(v) => vec![view_drop(d, v)],
        Change::ReplaceView { from, to } => {
            if view_replaces_in_place(d, to) {
                vec![format!(
                    "CREATE OR REPLACE VIEW {} AS {}",
                    qtable(d, &to.qualified()),
                    to.body.trim().trim_end_matches(';')
                )]
            } else {
                vec![view_drop(d, from), view_create(d, to)]
            }
        }
        Change::CreateTrigger(tr) => vec![tr.sql.trim().trim_end_matches(';').to_string()],
        Change::DropTrigger(tr) => vec![trigger_drop(d, tr)],
        Change::ReplaceTrigger { from, to } => vec![
            trigger_drop(d, from),
            to.sql.trim().trim_end_matches(';').to_string(),
        ],
        Change::CreateTable(n) => create_table(d, n),
        Change::DropTable(n) => vec![drop_table(d, &n.qualified())],
        Change::RenameTable { from, to } => match d {
            Dialect::MySql => vec![format!(
                "RENAME TABLE {} TO {}",
                qtable(d, from),
                qtable(d, to)
            )],
            _ => vec![format!(
                "ALTER TABLE {} RENAME TO {}",
                qtable(d, from),
                quote(d, &bare(to))
            )],
        },
        Change::SetTableComment { table, to, .. } => match d {
            Dialect::MySql => vec![format!(
                "ALTER TABLE {} COMMENT = {}",
                qtable(d, table),
                lit(to)
            )],
            Dialect::Postgres | Dialect::DuckDb => vec![format!(
                "COMMENT ON TABLE {} IS {}",
                qtable(d, table),
                if to.is_empty() {
                    "NULL".to_string()
                } else {
                    lit(to)
                }
            )],
            _ => Vec::new(),
        },
        Change::AddColumn { table, column } => {
            let mut v = Vec::new();
            if d == Dialect::DuckDb && column.auto_increment && column.default.is_none() {
                v.push(format!(
                    "CREATE SEQUENCE {}",
                    quote(d, &sequence_name(t, column))
                ));
            }
            v.push(format!(
                "ALTER TABLE {} ADD COLUMN {}",
                qtable(d, table),
                column_sql(d, t, column)
            ));
            if matches!(d, Dialect::Postgres | Dialect::DuckDb) && !column.comment.is_empty() {
                v.push(format!(
                    "COMMENT ON COLUMN {}.{} IS {}",
                    qtable(d, table),
                    quote(d, &column.name),
                    lit(&column.comment)
                ));
            }
            v
        }
        Change::DropColumn { table, column } => vec![format!(
            "ALTER TABLE {} DROP COLUMN {}",
            qtable(d, table),
            quote(d, &column.name)
        )],
        Change::RenameColumn { table, from, to } => vec![format!(
            "ALTER TABLE {} RENAME COLUMN {} TO {}",
            qtable(d, table),
            quote(d, from),
            quote(d, to)
        )],
        Change::AlterColumn { table, from, to } => {
            if d == Dialect::MySql {
                vec![format!(
                    "ALTER TABLE {} MODIFY COLUMN {}",
                    qtable(d, table),
                    column_sql(d, t, to)
                )]
            } else {
                alter_column_pg(d, table, from, to)
            }
        }
        Change::SetPrimaryKey { table, from, to } => {
            let tq = qtable(d, table);
            let mut v = Vec::new();
            if !from.is_empty() {
                v.push(match d {
                    Dialect::MySql => format!("ALTER TABLE {tq} DROP PRIMARY KEY"),
                    _ => format!(
                        "ALTER TABLE {tq} DROP CONSTRAINT {}",
                        quote(d, &format!("{}_pkey", bare(table)))
                    ),
                });
            }
            if !to.is_empty() {
                v.push(format!(
                    "ALTER TABLE {tq} ADD PRIMARY KEY ({})",
                    qcols(d, to)
                ));
            }
            v
        }
        Change::ReorderColumns { table, to, .. } => {
            if d != Dialect::MySql {
                // PostgreSQL has no way to move a column; SQLite and DuckDB rebuild the table.
                return Vec::new();
            }
            // MODIFY ... FIRST / AFTER one column at a time, simulating the order as it goes.
            let mut current: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
            let mut out = Vec::new();
            for (i, name) in to.iter().enumerate() {
                if current.get(i).is_some_and(|c| c.eq_ignore_ascii_case(name)) {
                    continue;
                }
                let Some(col) = t.column(name) else { continue };
                let place = if i == 0 {
                    "FIRST".to_string()
                } else {
                    format!("AFTER {}", quote(d, &to[i - 1]))
                };
                out.push(format!(
                    "ALTER TABLE {} MODIFY COLUMN {} {place}",
                    qtable(d, table),
                    column_sql(d, t, col)
                ));
                if let Some(p) = current.iter().position(|c| c.eq_ignore_ascii_case(name)) {
                    let c = current.remove(p);
                    current.insert(i.min(current.len()), c);
                }
            }
            out
        }
        Change::AddIndex { table, index } => vec![index_sql(d, table, index)],
        Change::DropIndex { table, index } => match d {
            Dialect::MySql => vec![format!(
                "DROP INDEX {} ON {}",
                quote(d, &index.name),
                qtable(d, table)
            )],
            _ => {
                let (s, _) = schema::split_table_name(table);
                let name = if s.is_empty() || d == Dialect::Sqlite {
                    quote(d, &index.name)
                } else {
                    format!("{}.{}", quote(d, &s), quote(d, &index.name))
                };
                vec![format!("DROP INDEX {name}")]
            }
        },
        Change::AddForeignKey { table, fk } => vec![format!(
            "ALTER TABLE {} ADD {}",
            qtable(d, table),
            fk_sql(d, table, fk)
        )],
        Change::DropForeignKey { table, fk } => {
            let name = if fk.name.is_empty() {
                fk_name(table, &fk.columns)
            } else {
                fk.name.clone()
            };
            vec![match d {
                Dialect::MySql => format!(
                    "ALTER TABLE {} DROP FOREIGN KEY {}",
                    qtable(d, table),
                    quote(d, &name)
                ),
                _ => format!(
                    "ALTER TABLE {} DROP CONSTRAINT {}",
                    qtable(d, table),
                    quote(d, &name)
                ),
            }]
        }
        Change::AddCheck { table, check } => {
            let i = t.checks.len();
            vec![format!(
                "ALTER TABLE {} ADD {}",
                qtable(d, table),
                check_sql(d, table, i, check)
            )]
        }
        Change::DropCheck { table, check } => {
            let Some(name) = drop_check_name(t, check) else {
                // SQL-30: no known name; `script_with` warns (drop it by hand).
                return Vec::new();
            };
            vec![match d {
                Dialect::MySql => format!(
                    "ALTER TABLE {} DROP CHECK {}",
                    qtable(d, table),
                    quote(d, &name)
                ),
                _ => format!(
                    "ALTER TABLE {} DROP CONSTRAINT {}",
                    qtable(d, table),
                    quote(d, &name)
                ),
            }]
        }
    }
}

/// What a script is: its statements, in order, and the risks it carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    pub statements: Vec<String>,
    pub risks: Vec<Risk>,
}

impl Script {
    /// The script as text, each statement ended by `;`.
    pub fn text(&self) -> String {
        self.statements
            .iter()
            .map(|s| format!("{s};"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The worst risk is a danger: the script needs a second confirmation.
    pub fn dangerous(&self) -> bool {
        self.risks.iter().any(|r| r.level == RiskLevel::Danger)
    }
}

/// Whether `stmt` is a `PRAGMA` (SQLite's `foreign_keys` has no effect inside a transaction:
/// the runner puts it outside).
pub fn is_pragma(stmt: &str) -> bool {
    let up = stmt.trim_start().to_ascii_uppercase();
    // `legacy_alter_table` works inside a transaction, so it stays where the script puts it.
    up.starts_with("PRAGMA") && !up.contains("LEGACY_ALTER_TABLE")
}

/// Tables ordered so that a table comes after the ones its foreign keys refer to (cycles are
/// left in the order given).
fn dependency_order(tables: &[&TableDef]) -> Vec<usize> {
    let mut done = vec![false; tables.len()];
    let mut order = Vec::new();
    for _ in 0..tables.len() {
        let mut progressed = false;
        for (i, t) in tables.iter().enumerate() {
            if done[i] {
                continue;
            }
            let ready = t.foreign_keys.iter().all(|f| {
                f.ref_table.eq_ignore_ascii_case(&t.name)
                    || !tables.iter().enumerate().any(|(j, o)| {
                        !done[j] && j != i && o.name.eq_ignore_ascii_case(&f.ref_table)
                    })
            });
            if ready {
                done[i] = true;
                order.push(i);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    order.extend((0..tables.len()).filter(|i| !done[*i]));
    order
}

/// The script that makes `changes` to a database that has `base`.  Tables are created first
/// (the referenced ones first), altered next, dropped last (the referring ones first).
pub fn script(d: Dialect, base: &[TableDef], changes: &[Change]) -> Script {
    script_with(d, base, changes, None)
}

/// [`script`] that knows the triggers of the database: a table rebuild (SQLite, DuckDB) drops
/// the table's triggers with it, so the script creates them again after the rebuild, except
/// those the same changes drop or replace (SQL-24).  `None`: the triggers are not known, and the
/// risk text says to create them by hand.
pub fn script_with(
    d: Dialect,
    base: &[TableDef],
    changes: &[Change],
    triggers: Option<&[TriggerDef]>,
) -> Script {
    let mut state: Vec<TableDef> = base.to_vec();
    let mut statements = Vec::new();
    // Views and triggers that go (or are replaced) first: they may read what the tables lose.
    for c in changes {
        match c {
            Change::DropView(_) | Change::DropTrigger(_) => {
                statements.extend(change_sql(d, &TableDef::default(), c))
            }
            Change::ReplaceView { from, to } if !view_replaces_in_place(d, to) => {
                statements.push(view_drop(d, from))
            }
            Change::ReplaceTrigger { from, .. } => statements.push(trigger_drop(d, from)),
            _ => {}
        }
    }
    // Creates.
    let creates: Vec<&TableDef> = changes
        .iter()
        .filter_map(|c| {
            if let Change::CreateTable(t) = c {
                Some(t)
            } else {
                None
            }
        })
        .collect();
    // Tables that refer to each other in a circle cannot all be made with their keys in place: the
    // keys to a table that does not exist yet are added once every table is there (SQLite takes
    // forward references in `CREATE TABLE`; DuckDB has no `ADD FOREIGN KEY`).
    let defer_keys = matches!(d, Dialect::Postgres | Dialect::MySql | Dialect::Generic);
    let mut made: Vec<String> = Vec::new();
    let mut deferred: Vec<(TableDef, ForeignKeyDef)> = Vec::new();
    for i in dependency_order(&creates) {
        let mut now = creates[i].clone();
        if defer_keys {
            let keys = std::mem::take(&mut now.foreign_keys);
            for f in keys {
                let later = !f.ref_table.eq_ignore_ascii_case(&now.name)
                    && creates
                        .iter()
                        .any(|o| o.name.eq_ignore_ascii_case(&f.ref_table))
                    && !made.iter().any(|m| m.eq_ignore_ascii_case(&f.ref_table));
                if later {
                    deferred.push((creates[i].clone(), f));
                } else {
                    now.foreign_keys.push(f);
                }
            }
        }
        made.push(now.name.clone());
        statements.extend(create_table(d, &now));
        state.push(creates[i].clone());
    }
    for (t, f) in deferred {
        statements.extend(change_sql(
            d,
            &t,
            &Change::AddForeignKey {
                table: t.qualified(),
                fk: f,
            },
        ));
    }
    // Alterations, table by table in the order each is first named.
    let mut tables: Vec<String> = Vec::new();
    for c in changes {
        if !matches!(c, Change::CreateTable(_) | Change::DropTable(_)) && !c.is_object() {
            let t = c.table();
            if !tables.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                tables.push(t);
            }
        }
    }
    for name in &tables {
        let mine: Vec<&Change> = changes
            .iter()
            .filter(|c| {
                !matches!(c, Change::CreateTable(_) | Change::DropTable(_))
                    && !c.is_object()
                    && c.table().eq_ignore_ascii_case(name)
            })
            .collect();
        let Some(pos) = state.iter().position(|t| {
            t.qualified().eq_ignore_ascii_case(name) || t.name.eq_ignore_ascii_case(name)
        }) else {
            // A table the base lacks: the statements are written as if it were there.
            let empty = TableDef::new(&bare(name));
            for c in &mine {
                statements.extend(change_sql(d, &empty, c));
            }
            continue;
        };
        let old = state[pos].clone();
        let mut new = old.clone();
        for c in &mine {
            apply(&mut new, c);
        }
        if mine.iter().any(|c| needs_rebuild(d, c)) {
            // Changes that need no rebuild but touch what the rebuild recreates (indexes,
            // comments) are in `new`; renames of the table come with the rebuild.
            let mut target = new.clone();
            if let Some(Change::RenameTable { to, .. }) = mine
                .iter()
                .rev()
                .find(|c| matches!(c, Change::RenameTable { .. }))
            {
                let (s, n) = schema::split_table_name(to);
                target.schema = s;
                target.name = n;
            }
            // A renamed table is renamed first, by the database itself: that updates the foreign
            // keys of other tables that refer to it; then the rebuild works under the new name.
            let mut base = old.clone();
            if let Some(rename) = mine
                .iter()
                .rev()
                .find(|c| matches!(c, Change::RenameTable { .. }))
            {
                statements.extend(change_sql(d, &old, rename));
                base.schema = target.schema.clone();
                base.name = target.name.clone();
            }
            statements.extend(rebuild_with_rename(d, &base, &target));
            for tr in triggers_to_restore(d, changes, triggers.unwrap_or(&[]), &old, &target) {
                statements.push(tr.sql.trim().trim_end_matches(';').to_string());
            }
        } else {
            let mut cur = old.clone();
            for c in &mine {
                statements.extend(change_sql(d, &cur, c));
                apply(&mut cur, c);
            }
        }
        state[pos] = new;
    }
    // Drops, the tables that refer to others first.
    let drops: Vec<&TableDef> = changes
        .iter()
        .filter_map(|c| {
            if let Change::DropTable(t) = c {
                Some(t)
            } else {
                None
            }
        })
        .collect();
    let mut order = dependency_order(&drops);
    order.reverse();
    // A table dropped while another one still refers to it (a circle of keys): PostgreSQL drops the
    // keys with `CASCADE`, MySQL is told to leave them unchecked meanwhile.
    let pos = |name: &str| {
        order
            .iter()
            .position(|&j| drops[j].name.eq_ignore_ascii_case(name))
    };
    let circular = |i: usize| {
        drops[i].foreign_keys.iter().any(|f| {
            !f.ref_table.eq_ignore_ascii_case(&drops[i].name)
                && pos(&f.ref_table)
                    .zip(pos(&drops[i].name))
                    .is_some_and(|(r, me)| r < me)
        })
    };
    let any_circle = (0..drops.len()).any(circular);
    if any_circle && d == Dialect::MySql {
        statements.push("SET FOREIGN_KEY_CHECKS=0".into());
    }
    for &i in &order {
        let mut sql = drop_table(d, &drops[i].qualified());
        if any_circle
            && d == Dialect::Postgres
            && drops.iter().any(|o| {
                o.foreign_keys.iter().any(|f| {
                    f.ref_table.eq_ignore_ascii_case(&drops[i].name)
                        && !o.name.eq_ignore_ascii_case(&drops[i].name)
                        && pos(&o.name).is_some_and(|p| {
                            order.iter().position(|&j| j == i).is_some_and(|me| p > me)
                        })
                })
            })
        {
            sql.push_str(" CASCADE");
        }
        statements.push(sql);
    }
    if any_circle && d == Dialect::MySql {
        statements.push("SET FOREIGN_KEY_CHECKS=1".into());
    }
    // Views and triggers that come (or come back changed) last: they read the new tables.
    for c in changes {
        match c {
            Change::CreateView(v) => statements.push(view_create(d, v)),
            Change::CreateTrigger(tr) => {
                statements.push(tr.sql.trim().trim_end_matches(';').to_string())
            }
            Change::ReplaceView { from, to } if view_replaces_in_place(d, to) => {
                statements.extend(change_sql(
                    d,
                    &TableDef::default(),
                    &Change::ReplaceView {
                        from: from.clone(),
                        to: to.clone(),
                    },
                ))
            }
            Change::ReplaceView { to, .. } => statements.push(view_create(d, to)),
            Change::ReplaceTrigger { to, .. } => {
                statements.push(to.sql.trim().trim_end_matches(';').to_string())
            }
            _ => {}
        }
    }
    let mut risks = risks_for(d, changes, triggers);
    for c in changes {
        if let Change::DropCheck { table, check } = c {
            let known = base
                .iter()
                .find(|t| {
                    t.qualified().eq_ignore_ascii_case(table) || t.name.eq_ignore_ascii_case(table)
                })
                .is_some_and(|t| drop_check_name(t, check).is_some());
            if !known {
                risks.push(Risk {
                    level: RiskLevel::Warning,
                    text: format!(
                        "the check ({}) of {table} has no known name: drop it by hand",
                        check.expr
                    ),
                });
            }
        }
    }
    Script { risks, statements }
}

/// The triggers on `old` (or its new name) that a rebuild of the table drops and that the
/// changes do not drop or replace themselves.
fn triggers_to_restore<'a>(
    d: Dialect,
    changes: &[Change],
    triggers: &'a [TriggerDef],
    old: &TableDef,
    new: &TableDef,
) -> Vec<&'a TriggerDef> {
    if d == Dialect::DuckDb {
        return Vec::new();
    }
    triggers
        .iter()
        .filter(|tr| {
            let t = bare(&tr.table);
            (t.eq_ignore_ascii_case(&old.name) || t.eq_ignore_ascii_case(&new.name))
                && !changes.iter().any(|c| match c {
                    Change::DropTrigger(x) => x.name.eq_ignore_ascii_case(&tr.name),
                    Change::ReplaceTrigger { from, .. } => from.name.eq_ignore_ascii_case(&tr.name),
                    _ => false,
                })
        })
        .collect()
}

/// The tables `base` becomes when `changes` are made to it.
pub fn apply_all(base: &[TableDef], changes: &[Change]) -> Vec<TableDef> {
    let mut out: Vec<TableDef> = base.to_vec();
    // The exact `schema.name` first; the bare name only when one table has it (SQL-23).
    let find = |out: &[TableDef], name: &str| {
        if let Some(i) = out
            .iter()
            .position(|t| t.qualified().eq_ignore_ascii_case(name))
        {
            return Some(i);
        }
        let named: Vec<usize> = out
            .iter()
            .enumerate()
            .filter(|(_, t)| t.name.eq_ignore_ascii_case(&bare(name)))
            .map(|(i, _)| i)
            .collect();
        (named.len() == 1).then(|| named[0])
    };
    for c in changes {
        match c {
            Change::CreateTable(t) => out.push(t.clone()),
            Change::DropTable(t) => {
                if let Some(i) = find(&out, &t.qualified()) {
                    out.remove(i);
                }
            }
            other => {
                if let Some(i) = find(&out, &other.table()) {
                    apply(&mut out[i], other);
                }
            }
        }
    }
    out
}

/// [`rebuild`], when the table also changes its name: the copy is made under the new name.
fn rebuild_with_rename(d: Dialect, old: &TableDef, new: &TableDef) -> Vec<String> {
    rebuild(d, old, new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people() -> TableDef {
        let mut id = ColumnDef::new("id", "integer");
        id.nullable = false;
        id.auto_increment = true;
        let mut name = ColumnDef::new("name", "varchar(60)");
        name.nullable = false;
        let mut t = TableDef::new("people");
        t.columns = vec![id, name, ColumnDef::new("born", "date")];
        t.primary_key = vec!["id".into()];
        t.indexes = vec![IndexDef {
            name: "people_name".into(),
            columns: vec!["name".into()],
            ..Default::default()
        }];
        t.settled()
    }

    #[test]
    fn dropping_the_second_unnamed_check_names_the_second() {
        // SQL-30
        let mut t = people();
        t.checks = vec![
            CheckDef {
                name: String::new(),
                expr: "id > 0".into(),
            },
            CheckDef {
                name: String::new(),
                expr: "born IS NOT NULL".into(),
            },
        ];
        let drop = Change::DropCheck {
            table: "people".into(),
            check: CheckDef {
                name: String::new(),
                expr: "born IS NOT NULL".into(),
            },
        };
        let s = script(
            Dialect::Postgres,
            std::slice::from_ref(&t),
            std::slice::from_ref(&drop),
        );
        assert_eq!(
            s.statements,
            vec!["ALTER TABLE people DROP CONSTRAINT ck_people_2"]
        );
        assert!(s.risks.is_empty(), "{:?}", s.risks);
        let unknown = Change::DropCheck {
            table: "people".into(),
            check: CheckDef {
                name: String::new(),
                expr: "x > 1".into(),
            },
        };
        let s = script(Dialect::Postgres, &[t], &[unknown]);
        assert!(s.statements.is_empty());
        assert!(s.risks.iter().any(|r| r.text.contains("no known name")));
    }

    #[test]
    fn create_table_in_each_dialect() {
        let t = people();
        let sqlite = create_table(Dialect::Sqlite, &t);
        assert!(
            sqlite[0].contains("id INTEGER PRIMARY KEY AUTOINCREMENT"),
            "{}",
            sqlite[0]
        );
        assert!(!sqlite[0].contains("PRIMARY KEY (id)"));
        assert_eq!(sqlite[1], "CREATE INDEX people_name ON people (name)");
        let pg = create_table(Dialect::Postgres, &t);
        assert!(
            pg[0].contains("id integer GENERATED BY DEFAULT AS IDENTITY NOT NULL"),
            "{}",
            pg[0]
        );
        assert!(pg[0].contains("PRIMARY KEY (id)"));
        let my = create_table(Dialect::MySql, &t);
        assert!(
            my[0].contains("id integer NOT NULL AUTO_INCREMENT"),
            "{}",
            my[0]
        );
        let duck = create_table(Dialect::DuckDb, &t);
        assert_eq!(duck[0], "CREATE SEQUENCE seq_people_id");
        assert!(
            duck[1].contains("DEFAULT nextval('seq_people_id')"),
            "{}",
            duck[1]
        );
    }

    #[test]
    fn reserved_and_mixed_case_names_are_quoted() {
        let mut t = TableDef::new("Order");
        t.columns = vec![
            ColumnDef::new("group", "text"),
            ColumnDef::new("Total", "integer"),
        ];
        let s = create_table(Dialect::Postgres, &t).remove(0);
        assert!(s.starts_with("CREATE TABLE \"Order\""), "{s}");
        assert!(
            s.contains("\"group\" text") && s.contains("\"Total\" integer"),
            "{s}"
        );
        let m = create_table(Dialect::MySql, &t).remove(0);
        assert!(m.contains("`group` text"), "{m}");
    }

    #[test]
    fn foreign_keys_checks_and_comments() {
        let mut t = TableDef::new("orders");
        let mut c = ColumnDef::new("customer_id", "integer");
        c.comment = "who".into();
        t.columns = vec![c];
        t.foreign_keys = vec![ForeignKeyDef {
            name: String::new(),
            columns: vec!["customer_id".into()],
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            on_delete: "CASCADE".into(),
            ..Default::default()
        }];
        t.checks = vec![CheckDef {
            name: String::new(),
            expr: "customer_id > 0".into(),
        }];
        t.comment = "orders placed".into();
        let pg = create_table(Dialect::Postgres, &t);
        assert!(pg[0].contains("CONSTRAINT fk_orders_customer_id FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE"), "{}", pg[0]);
        assert!(pg[0].contains("CONSTRAINT ck_orders_1 CHECK (customer_id > 0)"));
        assert!(pg.contains(&"COMMENT ON TABLE orders IS 'orders placed'".to_string()));
        assert!(pg.contains(&"COMMENT ON COLUMN orders.customer_id IS 'who'".to_string()));
        let my = create_table(Dialect::MySql, &t);
        assert!(
            my[0].contains("customer_id integer COMMENT 'who'")
                && my[0].ends_with("COMMENT = 'orders placed'"),
            "{}",
            my[0]
        );
    }

    #[test]
    fn a_designer_session_becomes_changes() {
        let old = people();
        let mut new = old.clone();
        // Rename name -> full_name, widen it, add a column, drop born, new unique index.
        new.columns[1].name = "full_name".into();
        new.columns[1].data_type = "varchar(120)".into();
        new.columns.push(ColumnDef::new("email", "text"));
        new.columns.remove(2);
        new.indexes[0].columns = vec!["full_name".into()];
        new.indexes.push(IndexDef {
            name: "people_email".into(),
            columns: vec!["email".into()],
            unique: true,
            ..Default::default()
        });
        let ch = diff_table(&old, &new, Match::ByOriginal);
        let text: Vec<String> = ch.iter().map(Change::describe).collect();
        assert_eq!(
            text,
            [
                "Rename column name to full_name",
                "Add column email text",
                "Change column full_name: type varchar(60) to varchar(120)",
                "Drop column born",
                "Add unique index people_email (email)",
            ]
        );
        let mut replay = old.clone();
        for c in &ch {
            apply(&mut replay, c);
        }
        assert_eq!(
            replay
                .columns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "full_name", "email"]
        );
        assert_eq!(replay.indexes.len(), 2);
    }

    #[test]
    fn postgres_alters_in_place() {
        let old = people();
        let mut new = old.clone();
        new.columns[1].name = "full_name".into();
        new.columns[1].data_type = "varchar(120)".into();
        new.columns[1].nullable = true;
        new.columns[2].default = Some("'1970-01-01'".into());
        new.indexes[0].columns = vec!["full_name".into()];
        let s = script(
            Dialect::Postgres,
            &[old],
            &diff_table(&people(), &new, Match::ByOriginal),
        );
        assert_eq!(
            s.statements,
            [
                "ALTER TABLE people RENAME COLUMN name TO full_name",
                "ALTER TABLE people ALTER COLUMN full_name TYPE varchar(120) USING full_name::varchar(120)",
                "ALTER TABLE people ALTER COLUMN full_name DROP NOT NULL",
                "ALTER TABLE people ALTER COLUMN born SET DEFAULT '1970-01-01'",
            ]
        );
        assert!(!s.dangerous());
    }

    #[test]
    fn mysql_modifies_columns_and_drops_by_its_own_syntax() {
        let old = people();
        let mut new = old.clone();
        new.columns[1].data_type = "varchar(120)".into();
        new.indexes.clear();
        new.foreign_keys.clear();
        let s = script(
            Dialect::MySql,
            &[old],
            &diff_table(&people(), &new, Match::ByOriginal),
        );
        assert_eq!(
            s.statements,
            [
                "DROP INDEX people_name ON people",
                "ALTER TABLE people MODIFY COLUMN name varchar(120) NOT NULL"
            ]
        );
        assert!(
            s.risks
                .iter()
                .any(|r| r.text.contains("commits each DDL statement"))
        );
    }

    #[test]
    fn sqlite_rebuilds_the_table_for_what_alter_cannot_do() {
        let old = people();
        let mut new = old.clone();
        new.columns[1].data_type = "text".into();
        new.columns.remove(2);
        let ch = diff_table(&old, &new, Match::ByOriginal);
        let s = script(Dialect::Sqlite, &[old], &ch);
        assert_eq!(s.statements[0], "PRAGMA foreign_keys=OFF");
        assert!(
            s.statements[1].starts_with("CREATE TABLE people__new"),
            "{:?}",
            s.statements
        );
        assert_eq!(
            s.statements[2],
            "INSERT INTO people__new (id, name) SELECT id, CAST(name AS text) FROM people"
        );
        assert_eq!(s.statements[3], "DROP TABLE people");
        assert_eq!(s.statements[4], "PRAGMA legacy_alter_table=ON");
        assert_eq!(s.statements[5], "ALTER TABLE people__new RENAME TO people");
        assert_eq!(s.statements[6], "PRAGMA legacy_alter_table=OFF");
        assert!(
            !is_pragma(&s.statements[4]),
            "it runs inside the transaction, in its place"
        );
        assert!(
            s.statements
                .contains(&"CREATE INDEX people_name ON people (name)".to_string())
        );
        assert_eq!(s.statements.last().unwrap(), "PRAGMA foreign_keys=ON");
        assert!(s.risks.iter().any(|r| r.text.contains("is rebuilt")));
        assert!(s.dangerous(), "dropping a column is dangerous");
    }

    #[test]
    fn sqlite_adds_a_nullable_column_in_place() {
        let old = people();
        let mut new = old.clone();
        new.columns.push(ColumnDef::new("email", "text"));
        let s = script(
            Dialect::Sqlite,
            &[old],
            &diff_table(&people(), &new, Match::ByOriginal),
        );
        assert_eq!(s.statements, ["ALTER TABLE people ADD COLUMN email text"]);
    }

    #[test]
    fn risks_say_what_can_go_wrong() {
        let old = people();
        let mut new = old.clone();
        new.columns[0].data_type = "smallint".into();
        new.columns[2].nullable = false;
        new.columns.push({
            let mut c = ColumnDef::new("code", "text");
            c.nullable = false;
            c
        });
        new.indexes.push(IndexDef {
            name: "u".into(),
            columns: vec!["born".into()],
            unique: true,
            ..Default::default()
        });
        let r = risks(
            Dialect::Postgres,
            &diff_table(&old, &new, Match::ByOriginal),
        );
        let texts: Vec<&str> = r.iter().map(|x| x.text.as_str()).collect();
        assert!(
            texts.iter().any(|t| t.contains("may truncate")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t.contains("becomes NOT NULL")));
        assert!(texts.iter().any(|t| t.contains("without a default")));
        assert!(texts.iter().any(|t| t.contains("Unique index u")));
        assert_eq!(r[0].level, RiskLevel::Danger, "dangers first");
    }

    #[test]
    fn creates_follow_the_foreign_keys_and_drops_go_the_other_way() {
        let mut orders = TableDef::new("orders");
        orders.columns = vec![ColumnDef::new("customer_id", "integer")];
        orders.foreign_keys = vec![ForeignKeyDef {
            columns: vec!["customer_id".into()],
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        let mut customers = TableDef::new("customers");
        customers.columns = vec![ColumnDef::new("id", "integer")];
        customers.primary_key = vec!["id".into()];
        let create = script(
            Dialect::Postgres,
            &[],
            &[
                Change::CreateTable(orders.clone()),
                Change::CreateTable(customers.clone()),
            ],
        );
        assert!(
            create.statements[0].starts_with("CREATE TABLE customers"),
            "{:?}",
            create.statements
        );
        assert!(create.statements[1].starts_with("CREATE TABLE orders"));
        let drop = script(
            Dialect::Postgres,
            &[],
            &[Change::DropTable(customers), Change::DropTable(orders)],
        );
        assert_eq!(
            drop.statements,
            ["DROP TABLE orders", "DROP TABLE customers"]
        );
        assert!(drop.dangerous());
    }

    #[test]
    fn tables_that_refer_to_each_other_are_made_and_dropped_without_a_failing_statement() {
        let make = |name: &str, other: &str| {
            let mut t = TableDef::new(name);
            t.columns = vec![
                ColumnDef::new("id", "integer"),
                ColumnDef::new("other_id", "integer"),
            ];
            t.primary_key = vec!["id".into()];
            t.foreign_keys = vec![ForeignKeyDef {
                columns: vec!["other_id".into()],
                ref_table: other.into(),
                ref_columns: vec!["id".into()],
                ..Default::default()
            }];
            t
        };
        let (a, b) = (make("a", "b"), make("b", "a"));
        let up = script(
            Dialect::Postgres,
            &[],
            &[
                Change::CreateTable(a.clone()),
                Change::CreateTable(b.clone()),
            ],
        );
        let at = |needle: &str| {
            up.statements
                .iter()
                .position(|s| s.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in {:?}", up.statements))
        };
        assert!(at("CREATE TABLE a") < at("CREATE TABLE b"));
        assert!(
            !up.statements[at("CREATE TABLE a")].contains("REFERENCES"),
            "{:?}",
            up.statements
        );
        assert!(
            at("CREATE TABLE b") < at("ALTER TABLE a ADD"),
            "{:?}",
            up.statements
        );
        assert!(up.statements[at("ALTER TABLE a ADD")].contains("REFERENCES b"));
        // SQLite takes forward references as they are.
        let lite = script(
            Dialect::Sqlite,
            &[],
            &[
                Change::CreateTable(a.clone()),
                Change::CreateTable(b.clone()),
            ],
        );
        assert!(
            lite.statements
                .iter()
                .all(|s| !s.starts_with("ALTER TABLE")),
            "{:?}",
            lite.statements
        );
        let down = script(
            Dialect::Postgres,
            &[],
            &[Change::DropTable(a.clone()), Change::DropTable(b.clone())],
        );
        assert!(
            down.statements.iter().any(|s| s.ends_with("CASCADE")),
            "{:?}",
            down.statements
        );
        let my = script(
            Dialect::MySql,
            &[],
            &[Change::DropTable(a), Change::DropTable(b)],
        );
        assert_eq!(
            my.statements.first().map(String::as_str),
            Some("SET FOREIGN_KEY_CHECKS=0")
        );
        assert_eq!(
            my.statements.last().map(String::as_str),
            Some("SET FOREIGN_KEY_CHECKS=1")
        );
    }

    #[test]
    fn every_change_has_an_inverse_that_undoes_it() {
        let old = people();
        let mut new = old.clone();
        new.columns[1].name = "full_name".into();
        new.columns.push(ColumnDef::new("email", "text"));
        new.primary_key = vec!["id".into(), "full_name".into()];
        new.comment = "people".into();
        let ch = diff_table(&old, &new, Match::ByOriginal);
        let mut t = old.clone();
        for c in &ch {
            apply(&mut t, c);
        }
        for c in ch.iter().rev() {
            apply(&mut t, &c.inverse());
        }
        assert_eq!(
            t.columns
                .iter()
                .map(|c| (c.name.as_str(), norm_type(&c.data_type)))
                .collect::<Vec<_>>(),
            old.columns
                .iter()
                .map(|c| (c.name.as_str(), norm_type(&c.data_type)))
                .collect::<Vec<_>>()
        );
        assert_eq!(t.primary_key, old.primary_key);
        assert_eq!(t.comment, old.comment);
    }

    #[test]
    fn types_move_between_dialects() {
        assert_eq!(
            convert_type(
                Dialect::Postgres,
                Dialect::Sqlite,
                "timestamp with time zone"
            ),
            "DATETIME"
        );
        assert_eq!(
            convert_type(Dialect::Sqlite, Dialect::Postgres, "INTEGER"),
            "integer"
        );
        assert_eq!(
            convert_type(Dialect::MySql, Dialect::Postgres, "tinyint(1)"),
            "boolean"
        );
        assert_eq!(
            convert_type(Dialect::Postgres, Dialect::MySql, "numeric(10,2)"),
            "decimal(10,2)"
        );
        assert_eq!(
            convert_type(Dialect::Postgres, Dialect::MySql, "uuid"),
            "char(36)"
        );
        assert_eq!(
            convert_type(Dialect::Postgres, Dialect::DuckDb, "text"),
            "varchar"
        );
        assert_eq!(
            convert_type(Dialect::Postgres, Dialect::Postgres, "citext"),
            "citext"
        );
        assert_eq!(norm_type("CHARACTER VARYING(60)"), "varchar(60)");
        assert_eq!(norm_type("INT"), "integer");
    }
}
