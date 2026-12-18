//! `MetaInfoQuery` (FireDAC's `TFDMetaInfoQuery`): the database's
//! metadata as a dataset, on any connection: tables, their fields,
//! primary keys, indexes, foreign keys, stored procedures and their
//! arguments, sequences (generators), schemas and catalogs (CCL's
//! `db-metainfo` feature).
//!
//! The tables' part comes from [`super::schema`] (every engine); stored
//! procedures and sequences from the catalog views (PostgreSQL's and
//! MySQL's `information_schema`, DuckDB's `duckdb_functions()` macros and
//! `duckdb_sequences()`, SQLite's `sqlite_sequence`).  Column names are
//! FireDAC's (`TABLE_NAME`, `COLUMN_NAME`, ...).

use super::fields::FieldType;
use super::{Backend, Field, FieldKind, FieldValue, Row, engine, params, transaction};
use crate::app::App;
use crate::component::ComponentId;

crate::ccl_enum! {
    /// `TFDPhysMetaInfoKind`: what the dataset lists.
    pub enum MetaInfoKind {
        Tables => "mkTables",
        TableFields => "mkTableFields",
        PrimaryKey => "mkPrimaryKey",
        Indexes => "mkIndexes",
        IndexFields => "mkIndexFields",
        ForeignKeys => "mkForeignKeys",
        ForeignKeyFields => "mkForeignKeyFields",
        Procs => "mkProcs",
        ProcArgs => "mkProcArgs",
        Generators => "mkGenerators",
        Schemas => "mkSchemas",
        Catalogs => "mkCatalogs",
    }
}

super::data_set_component! {
    /// `MetaInfoQuery`: see the module docs.
    MetaInfoQuery, "MetaInfoQuery" {
        connection: Option<ComponentId> = None,
        /// `MetaInfoKind`.
        meta_info_kind: MetaInfoKind = MetaInfoKind::Tables,
        /// `ObjectName`: the table (fields, keys, indexes) or the
        /// procedure (arguments); empty: all.
        object_name: String = String::new(),
        /// `SchemaName`: only this schema's objects (empty: all).
        schema_name: String = String::new(),
        /// `Wildcard`: object names `LIKE` this (`ord%`; empty: all).
        wildcard: String = String::new(),
    }
    published {
        Connection: Ref { get(s) s.connection; set(s, v) s.connection = v; }
        MetaInfoKind: Ident (meta_info_kind);
        ObjectName: Str (object_name);
        SchemaName: Str (schema_name);
        Wildcard: Str (wildcard);
    }
}

impl super::DataSet for MetaInfoQuery {
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String> {
        let id = self.connection.ok_or("Connection is not set")?;
        let c = transaction::connection(app, id).ok_or("Connection is not a connection")?;
        Ok(Box::new(MetaBackend {
            engine: c.engine(),
            params: c.engine_params()?,
            kind: self.meta_info_kind,
            object: self.object_name.trim().to_string(),
            schema: self.schema_name.trim().to_string(),
            wildcard: self.wildcard.trim().to_string(),
        }))
    }
}

/// `name LIKE pattern` (`%`, `_`; case-insensitive); an empty pattern
/// matches everything.
pub fn like(name: &str, pattern: &str) -> bool {
    fn go(n: &[char], p: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('%', rest)) => (0..=n.len()).any(|i| go(&n[i..], rest)),
            Some(('_', rest)) => !n.is_empty() && go(&n[1..], rest),
            Some((c, rest)) => {
                n.first()
                    .is_some_and(|x| x.to_lowercase().eq(c.to_lowercase()))
                    && go(&n[1..], rest)
            }
        }
    }
    pattern.is_empty()
        || go(
            &name.chars().collect::<Vec<_>>(),
            &pattern.chars().collect::<Vec<_>>(),
        )
}

/// The metadata's columns (name, kind) and its records.
type MetaRows = (Vec<(&'static str, FieldKind)>, Vec<Vec<FieldValue>>);

/// Reads the metadata when the dataset opens (and on `Refresh`).
struct MetaBackend {
    engine: &'static str,
    params: engine::Params,
    kind: MetaInfoKind,
    object: String,
    schema: String,
    wildcard: String,
}

fn text(s: &str) -> FieldValue {
    FieldValue::Text(s.to_string())
}

fn opt(s: &Option<String>) -> FieldValue {
    s.as_deref().map_or(FieldValue::Null, text)
}

impl MetaBackend {
    fn same(a: &str, b: &str) -> bool {
        b.is_empty() || a.eq_ignore_ascii_case(b)
    }

    /// A catalog query's rows as text (`None`: the engine has no such
    /// catalog, or it is empty).
    fn catalog(&self, sql: &str, args: &[(&str, &str)]) -> Vec<Vec<FieldValue>> {
        let args: Vec<super::Param> = args
            .iter()
            .map(|(n, v)| {
                let mut p = super::Param::new(n);
                p.set_value(v.to_string());
                p
            })
            .collect();
        params::select(self.engine, &self.params, sql, &args)
            .map(|(_, rows)| rows.into_iter().map(|r| r.values).collect())
            .unwrap_or_default()
    }

    fn rows(&self) -> Result<MetaRows, String> {
        use FieldKind::{Boolean as B, Integer as I, Text as T};
        let mut out: Vec<Vec<FieldValue>> = Vec::new();
        let tables = || -> Result<Vec<super::schema::TableInfo>, String> {
            let s = engine::schema(self.engine, &self.params)?;
            Ok(s.tables
                .into_iter()
                .filter(|t| Self::same(&t.schema, &self.schema))
                .collect())
        };
        let this_table = |t: &super::schema::TableInfo| {
            Self::same(&t.name, &self.object) && like(&t.name, &self.wildcard)
        };
        let cols: Vec<(&'static str, FieldKind)> = match self.kind {
            MetaInfoKind::Tables => {
                for t in tables()?.iter().filter(|t| like(&t.name, &self.wildcard)) {
                    out.push(vec![
                        text(&t.schema),
                        text(&t.name),
                        text(if t.kind == super::schema::TableKind::View {
                            "VIEW"
                        } else {
                            "TABLE"
                        }),
                    ]);
                }
                vec![("SCHEMA_NAME", T), ("TABLE_NAME", T), ("TABLE_TYPE", T)]
            }
            MetaInfoKind::TableFields => {
                for t in tables()?.iter().filter(|t| this_table(t)) {
                    for (i, c) in t.columns.iter().enumerate() {
                        out.push(vec![
                            text(&t.schema),
                            text(&t.name),
                            text(&c.name),
                            FieldValue::Integer(i as i64 + 1),
                            text(&c.data_type),
                            text(&FieldType::of_kind(c.kind).to_string()),
                            FieldValue::Boolean(c.nullable),
                            opt(&c.default),
                            FieldValue::Boolean(c.auto_increment),
                            FieldValue::Boolean(t.primary_key.iter().any(|k| k == &c.name)),
                        ]);
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("TABLE_NAME", T),
                    ("COLUMN_NAME", T),
                    ("COLUMN_POSITION", I),
                    ("COLUMN_TYPENAME", T),
                    ("COLUMN_DATATYPE", T),
                    ("IS_NULLABLE", B),
                    ("COLUMN_DEFAULT", T),
                    ("IS_AUTOINC", B),
                    ("IN_PKEY", B),
                ]
            }
            MetaInfoKind::PrimaryKey => {
                for t in tables()?.iter().filter(|t| this_table(t)) {
                    for (i, k) in t.primary_key.iter().enumerate() {
                        out.push(vec![
                            text(&t.schema),
                            text(&t.name),
                            text(k),
                            FieldValue::Integer(i as i64 + 1),
                        ]);
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("TABLE_NAME", T),
                    ("COLUMN_NAME", T),
                    ("COLUMN_POSITION", I),
                ]
            }
            MetaInfoKind::Indexes => {
                for t in tables()?.iter().filter(|t| this_table(t)) {
                    for ix in &t.indexes {
                        out.push(vec![
                            text(&t.schema),
                            text(&t.name),
                            text(&ix.name),
                            FieldValue::Boolean(ix.unique),
                            FieldValue::Boolean(ix.primary),
                            text(&ix.columns.join(";")),
                        ]);
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("TABLE_NAME", T),
                    ("INDEX_NAME", T),
                    ("IS_UNIQUE", B),
                    ("IS_PRIMARY", B),
                    ("COLUMNS", T),
                ]
            }
            MetaInfoKind::IndexFields => {
                for t in tables()?.iter().filter(|t| this_table(t)) {
                    for ix in &t.indexes {
                        for (i, c) in ix.columns.iter().enumerate() {
                            out.push(vec![
                                text(&t.schema),
                                text(&t.name),
                                text(&ix.name),
                                text(c),
                                FieldValue::Integer(i as i64 + 1),
                            ]);
                        }
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("TABLE_NAME", T),
                    ("INDEX_NAME", T),
                    ("COLUMN_NAME", T),
                    ("COLUMN_POSITION", I),
                ]
            }
            MetaInfoKind::ForeignKeys => {
                for t in tables()?.iter().filter(|t| this_table(t)) {
                    for fk in &t.foreign_keys {
                        out.push(vec![
                            text(&t.schema),
                            text(&t.name),
                            text(&fk.name),
                            text(&fk.ref_schema),
                            text(&fk.ref_table),
                            text(&fk.on_update),
                            text(&fk.on_delete),
                        ]);
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("TABLE_NAME", T),
                    ("FKEY_NAME", T),
                    ("PKEY_SCHEMA_NAME", T),
                    ("PKEY_TABLE_NAME", T),
                    ("UPDATE_RULE", T),
                    ("DELETE_RULE", T),
                ]
            }
            MetaInfoKind::ForeignKeyFields => {
                for t in tables()?.iter().filter(|t| this_table(t)) {
                    for fk in &t.foreign_keys {
                        for (i, (c, r)) in fk.columns.iter().zip(&fk.ref_columns).enumerate() {
                            out.push(vec![
                                text(&t.schema),
                                text(&t.name),
                                text(&fk.name),
                                text(c),
                                text(r),
                                FieldValue::Integer(i as i64 + 1),
                            ]);
                        }
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("TABLE_NAME", T),
                    ("FKEY_NAME", T),
                    ("COLUMN_NAME", T),
                    ("PKEY_COLUMN_NAME", T),
                    ("COLUMN_POSITION", I),
                ]
            }
            MetaInfoKind::Procs => {
                let sql = match self.engine {
                    "postgres" => {
                        "SELECT routine_schema, routine_name, routine_type, data_type FROM information_schema.routines WHERE routine_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY 1, 2"
                    }
                    "mysql" => {
                        "SELECT ROUTINE_SCHEMA, ROUTINE_NAME, ROUTINE_TYPE, DTD_IDENTIFIER FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = DATABASE() ORDER BY 2"
                    }
                    "duckdb" => {
                        "SELECT schema_name, function_name, upper(function_type), return_type FROM duckdb_functions() WHERE NOT internal AND function_type IN ('macro', 'table_macro') ORDER BY 1, 2"
                    }
                    _ => "",
                };
                if !sql.is_empty() {
                    for r in self.catalog(sql, &[]) {
                        let name = r.get(1).map(FieldValue::display).unwrap_or_default();
                        if Self::same(&r[0].display(), &self.schema)
                            && like(&name, &self.wildcard)
                            && Self::same(&name, &self.object)
                        {
                            out.push(
                                r.iter()
                                    .take(4)
                                    .map(|v| {
                                        if v.is_null() {
                                            FieldValue::Null
                                        } else {
                                            text(&v.display())
                                        }
                                    })
                                    .collect(),
                            );
                        }
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("PROC_NAME", T),
                    ("PROC_TYPE", T),
                    ("RESULT_TYPE", T),
                ]
            }
            MetaInfoKind::ProcArgs => {
                let sql = match self.engine {
                    "postgres" => {
                        "SELECT r.routine_schema, r.routine_name, p.parameter_name, p.ordinal_position, p.parameter_mode, p.data_type FROM information_schema.parameters p JOIN information_schema.routines r ON p.specific_schema = r.specific_schema AND p.specific_name = r.specific_name WHERE (:ccl_name = '' OR r.routine_name = :ccl_name) AND r.routine_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY 2, 4"
                    }
                    "mysql" => {
                        "SELECT r.ROUTINE_SCHEMA, r.ROUTINE_NAME, p.PARAMETER_NAME, p.ORDINAL_POSITION, p.PARAMETER_MODE, p.DTD_IDENTIFIER FROM information_schema.PARAMETERS p JOIN information_schema.ROUTINES r ON p.SPECIFIC_SCHEMA = r.ROUTINE_SCHEMA AND p.SPECIFIC_NAME = r.SPECIFIC_NAME WHERE r.ROUTINE_SCHEMA = DATABASE() AND (:ccl_name = '' OR r.ROUTINE_NAME = :ccl_name) ORDER BY 2, 4"
                    }
                    _ => "",
                };
                if !sql.is_empty() {
                    for r in self.catalog(sql, &[("ccl_name", &self.object)]) {
                        let pos = r
                            .get(3)
                            .and_then(|v| v.display().parse::<i64>().ok())
                            .map_or(FieldValue::Null, FieldValue::Integer);
                        let mode = r
                            .get(4)
                            .map(FieldValue::display)
                            .filter(|m| !m.is_empty())
                            .unwrap_or_else(|| "RESULT".into());
                        out.push(vec![
                            text(&r[0].display()),
                            text(&r[1].display()),
                            r[2].clone(),
                            pos,
                            text(&mode),
                            text(&r.get(5).map(FieldValue::display).unwrap_or_default()),
                        ]);
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("PROC_NAME", T),
                    ("PARAM_NAME", T),
                    ("PARAM_POSITION", I),
                    ("PARAM_TYPE", T),
                    ("PARAM_TYPENAME", T),
                ]
            }
            MetaInfoKind::Generators => {
                let sql = match self.engine {
                    "postgres" => {
                        "SELECT sequence_schema, sequence_name, start_value, increment FROM information_schema.sequences ORDER BY 1, 2"
                    }
                    "duckdb" => {
                        "SELECT schema_name, sequence_name, start_value, increment_by FROM duckdb_sequences() ORDER BY 1, 2"
                    }
                    "mysql" => {
                        "SELECT TABLE_SCHEMA, TABLE_NAME, NULL, NULL FROM information_schema.TABLES WHERE TABLE_TYPE = 'SEQUENCE' AND TABLE_SCHEMA = DATABASE() ORDER BY 2"
                    }
                    "sqlite" => "SELECT 'main', name, NULL, seq FROM sqlite_sequence ORDER BY 2",
                    _ => "",
                };
                if !sql.is_empty() {
                    for r in self.catalog(sql, &[]) {
                        let name = r.get(1).map(FieldValue::display).unwrap_or_default();
                        if Self::same(&r[0].display(), &self.schema) && like(&name, &self.wildcard)
                        {
                            out.push(
                                r.iter()
                                    .take(4)
                                    .map(|v| {
                                        if v.is_null() {
                                            FieldValue::Null
                                        } else {
                                            text(&v.display())
                                        }
                                    })
                                    .collect(),
                            );
                        }
                    }
                }
                vec![
                    ("SCHEMA_NAME", T),
                    ("GENERATOR_NAME", T),
                    ("START_VALUE", T),
                    ("INCREMENT", T),
                ]
            }
            MetaInfoKind::Schemas => {
                let names = engine::list(self.engine, &self.params, "schemas").or_else(
                    |_| -> Result<Vec<String>, String> {
                        let mut v: Vec<String> = tables()?.into_iter().map(|t| t.schema).collect();
                        v.sort();
                        v.dedup();
                        Ok(v)
                    },
                )?;
                out.extend(
                    names
                        .into_iter()
                        .filter(|n| like(n, &self.wildcard))
                        .map(|n| vec![text(&n)]),
                );
                vec![("SCHEMA_NAME", T)]
            }
            MetaInfoKind::Catalogs => {
                let names =
                    engine::list(self.engine, &self.params, "databases").unwrap_or_default();
                out.extend(
                    names
                        .into_iter()
                        .filter(|n| like(n, &self.wildcard))
                        .map(|n| vec![text(&n)]),
                );
                vec![("CATALOG_NAME", T)]
            }
        };
        Ok((cols, out))
    }
}

impl Backend for MetaBackend {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        let (cols, rows) = self.rows()?;
        Ok((
            cols.into_iter().map(|(n, k)| Field::new(n, k)).collect(),
            rows.into_iter()
                .map(|values| Row { key: None, values })
                .collect(),
        ))
    }
    fn writable(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_match_like_sql() {
        assert!(like("Orders", "ord%"));
        assert!(like("order_items", "order%items"));
        assert!(like("abc", "a_c"));
        assert!(!like("abc", "a_"));
        assert!(like("anything", ""));
        assert!(!like("customers", "ord%"));
    }
}
