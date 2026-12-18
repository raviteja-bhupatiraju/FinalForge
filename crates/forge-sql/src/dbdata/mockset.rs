//! Test data for several tables at once: a [`GenProfile`] says, per table, how many rows and how
//! each column is made (guessed from names, types, keys and `CHECK` constraints, changeable), the
//! foreign keys pick rows of the parent tables, the tables are filled parents first, and the whole
//! run is one transaction with progress and cancel.  The same seed makes the same rows (each
//! table has a generator of its own, derived from the seed and its name, so leaving a table out
//! does not change the others).  A profile is saved as JSON and loaded again.
//!
//! The single-column generators and the row maker are in [`super::mock`].

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::mock::{
    self, ColumnPlan, Dist, Extras, FkRuntime, Gen, Generator, RowRule, apply_checks, enum_values,
    group_key, infer_plans_with, insert_statements,
};
use super::{CANCELLED, Db, Progress, Report, quote_name};
use crate::sqlrun::result::Cell;
use crate::sqltools::ddl::{CheckDef, TableDef};
use crate::sqltools::dialect::Dialect;

/// Parent rows read from the database for a key (more are not needed to spread the children).
pub const POOL_LIMIT: usize = 100_000;
/// Existing values read to keep unique columns unique against rows already there.
pub const RESERVE_LIMIT: usize = 200_000;
const CHUNK: usize = 1000;

/// A foreign key of a table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FkPlan {
    pub name: String,
    pub columns: Vec<String>,
    /// As the database names it (`schema.table`).
    pub parent_table: String,
    pub parent_columns: Vec<String>,
    /// `Skewed`: a few parents get most of the children.
    pub dist: Dist,
    /// Share of rows whose whole key is NULL (only for keys that may be).
    pub null_rate: f64,
    /// All the columns of the key may be NULL.
    pub nullable: bool,
    /// `false`: the key is left NULL (the profile breaks a cycle of tables this way).
    pub enabled: bool,
}

/// What is generated for one table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TablePlan {
    /// `schema.table` as the database names it.
    pub table: String,
    /// A table that is not enabled is left alone.
    pub enabled: bool,
    pub rows: usize,
    pub columns: Vec<ColumnPlan>,
    pub fks: Vec<FkPlan>,
    /// `(low column, high column, strict)` from `CHECK (high >= low)`.
    pub rules: Vec<(String, String, bool)>,
    /// Sets of columns that are unique together (composite keys and indexes).
    pub unique_groups: Vec<Vec<String>>,
}

impl TablePlan {
    /// The plan the definition suggests: rich guesses, the constraints applied, the foreign keys
    /// pointing at their parents.
    pub fn infer(def: &TableDef, rows: usize) -> TablePlan {
        let mut columns = infer_plans_with(def, &[], true);
        let rules = apply_checks(def, &mut columns);
        let mut fks: Vec<FkPlan> = Vec::new();
        for fk in &def.foreign_keys {
            if fk.columns.is_empty() || fk.columns.len() != fk.ref_columns.len() {
                continue;
            }
            let idx = fks.len();
            let nullable = fk
                .columns
                .iter()
                .all(|c| def.column(c).is_none_or(|c| c.nullable));
            for c in &fk.columns {
                if let Some(p) = columns.iter_mut().find(|p| p.name.eq_ignore_ascii_case(c))
                    && !matches!(p.how, Gen::Parent { .. })
                {
                    p.how = Gen::Parent { fk: idx };
                    p.null_rate = 0.0;
                }
            }
            fks.push(FkPlan {
                name: fk.name.clone(),
                columns: fk.columns.clone(),
                parent_table: fk.ref_qualified(),
                parent_columns: fk.ref_columns.clone(),
                dist: Dist::Skewed,
                null_rate: if nullable { 0.05 } else { 0.0 },
                nullable,
                enabled: true,
            });
        }
        let is_parent = |name: &str| {
            columns
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(name) && matches!(c.how, Gen::Parent { .. }))
        };
        let mut groups: Vec<Vec<String>> = Vec::new();
        if def.primary_key.len() > 1 || def.primary_key.len() == 1 && is_parent(&def.primary_key[0])
        {
            groups.push(def.primary_key.clone());
        }
        for ix in &def.indexes {
            if ix.unique
                && ix.where_clause.is_none()
                && !ix.columns.is_empty()
                && (ix.columns.len() > 1 || is_parent(&ix.columns[0]))
                && !groups.iter().any(|g| g == &ix.columns)
            {
                groups.push(ix.columns.clone());
            }
        }
        TablePlan {
            table: def.qualified(),
            enabled: true,
            rows,
            columns,
            fks,
            rules,
            unique_groups: groups,
        }
    }

    pub fn column(&self, name: &str) -> Option<&ColumnPlan> {
        self.columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }
}

/// The whole job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GenProfile {
    pub version: u32,
    pub seed: u64,
    pub tables: Vec<TablePlan>,
    /// Commit at the end (`false`: a trial run that is rolled back).
    pub commit: bool,
}

impl Default for GenProfile {
    fn default() -> Self {
        GenProfile {
            version: 1,
            seed: 1,
            tables: Vec::new(),
            commit: true,
        }
    }
}

impl GenProfile {
    /// A profile for `defs`, `rows` rows each.
    pub fn infer(defs: &[TableDef], rows: usize, seed: u64) -> GenProfile {
        GenProfile {
            seed,
            tables: defs.iter().map(|d| TablePlan::infer(d, rows)).collect(),
            ..Default::default()
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<GenProfile, String> {
        let p: GenProfile = serde_json::from_str(text)
            .map_err(|e| format!("not a data generation profile: {e}"))?;
        if p.version != 1 {
            return Err(format!(
                "the profile is version {}, this IDE reads version 1",
                p.version
            ));
        }
        Ok(p)
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        std::fs::write(path, self.to_json()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load(path: &std::path::Path) -> Result<GenProfile, String> {
        let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        GenProfile::from_json(&t)
    }

    /// Brings a loaded profile in line with the tables as they are now: the plan of a column that
    /// is gone is dropped, a new column or table gets the suggested plan, a changed column type
    /// keeps the user's choice.  `defs` in the order the profile should have.  The notes tell what
    /// changed.
    pub fn reconcile(&mut self, defs: &[TableDef]) -> Vec<String> {
        let mut notes = Vec::new();
        let mut out = Vec::new();
        for def in defs {
            let fresh = TablePlan::infer(def, 100);
            match self
                .tables
                .iter()
                .find(|t| same_table(&t.table, &def.qualified()))
                .cloned()
            {
                None => {
                    notes.push(format!(
                        "{}: new in the database, suggested plan used",
                        def.qualified()
                    ));
                    out.push(fresh);
                }
                Some(mut old) => {
                    let before = old.columns.len();
                    old.columns.retain(|c| def.column(&c.name).is_some());
                    if old.columns.len() != before {
                        notes.push(format!(
                            "{}: {} column(s) no longer exist",
                            old.table,
                            before - old.columns.len()
                        ));
                    }
                    for c in &fresh.columns {
                        if old.column(&c.name).is_none() {
                            notes.push(format!(
                                "{}.{}: new column, suggested plan used",
                                old.table, c.name
                            ));
                            old.columns.push(c.clone());
                        }
                    }
                    // The keys, rules and groups follow the database.
                    old.fks = fresh
                        .fks
                        .iter()
                        .map(|f| {
                            old.fks
                                .iter()
                                .find(|o| {
                                    o.columns == f.columns
                                        && same_table(&o.parent_table, &f.parent_table)
                                })
                                .cloned()
                                .unwrap_or_else(|| f.clone())
                        })
                        .collect();
                    for (k, f) in old.fks.iter().enumerate() {
                        for c in &f.columns {
                            if let Some(p) = old
                                .columns
                                .iter_mut()
                                .find(|p| p.name.eq_ignore_ascii_case(c))
                                && matches!(p.how, Gen::Parent { .. })
                            {
                                p.how = Gen::Parent { fk: k };
                            }
                        }
                    }
                    old.rules = fresh.rules.clone();
                    old.unique_groups = fresh.unique_groups.clone();
                    // Keep the table's column order.
                    old.columns.sort_by_key(|c| {
                        def.columns
                            .iter()
                            .position(|d| d.name.eq_ignore_ascii_case(&c.name))
                            .unwrap_or(usize::MAX)
                    });
                    out.push(old);
                }
            }
        }
        for t in &self.tables {
            if !defs.iter().any(|d| same_table(&t.table, &d.qualified())) {
                notes.push(format!("{}: no longer in the database, dropped", t.table));
            }
        }
        self.tables = out;
        notes
    }
}

/// Whether two table names are the same table (`public.t` and `t` are).
pub fn same_table(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    if a == b {
        return true;
    }
    let (sa, ta) = a.rsplit_once('.').map_or(("", a.as_str()), |(s, t)| (s, t));
    let (sb, tb) = b.rsplit_once('.').map_or(("", b.as_str()), |(s, t)| (s, t));
    ta == tb && (sa.is_empty() || sb.is_empty())
}

fn hash_name(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.to_ascii_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The seed of one table's generator.
pub fn table_seed(seed: u64, table: &str) -> u64 {
    seed ^ hash_name(table)
}

// ---- the order ----------------------------------------------------------------------------------

/// The order to fill the enabled tables in (parents first) and the foreign keys left NULL to break
/// cycles, `(table index, fk index)`, and what to tell the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub tables: Vec<usize>,
    pub disabled: Vec<(usize, usize)>,
    pub notes: Vec<String>,
}

pub fn plan_order(profile: &GenProfile) -> Result<Order, String> {
    let n = profile.tables.len();
    let mut disabled: Vec<(usize, usize)> = Vec::new();
    let mut notes = Vec::new();
    loop {
        // child -> parents
        let parents_of = |i: usize| -> Vec<usize> {
            let mut v = Vec::new();
            for (k, f) in profile.tables[i].fks.iter().enumerate() {
                if !f.enabled || disabled.contains(&(i, k)) {
                    continue;
                }
                if let Some(p) = (0..n).find(|&j| {
                    j != i
                        && profile.tables[j].enabled
                        && same_table(&profile.tables[j].table, &f.parent_table)
                }) && !v.contains(&p)
                {
                    v.push(p);
                }
            }
            v
        };
        let enabled: Vec<usize> = (0..n).filter(|&i| profile.tables[i].enabled).collect();
        let mut placed: Vec<usize> = Vec::new();
        let mut left = enabled.clone();
        while !left.is_empty() {
            let ready: Vec<usize> = left
                .iter()
                .copied()
                .filter(|&i| parents_of(i).iter().all(|p| placed.contains(p)))
                .collect();
            if ready.is_empty() {
                break;
            }
            for i in ready {
                placed.push(i);
                left.retain(|x| *x != i);
            }
        }
        if left.is_empty() {
            return Ok(Order {
                tables: placed,
                disabled,
                notes,
            });
        }
        // A cycle among `left`: leave one key NULL, one whose columns may be.
        let mut broke = false;
        'find: for &i in &left {
            for (k, f) in profile.tables[i].fks.iter().enumerate() {
                if !f.enabled || !f.nullable || disabled.contains(&(i, k)) {
                    continue;
                }
                if left
                    .iter()
                    .any(|&j| j != i && same_table(&profile.tables[j].table, &f.parent_table))
                {
                    disabled.push((i, k));
                    notes.push(format!(
                        "{}({}) references {} which references it back: that key is left NULL",
                        profile.tables[i].table,
                        f.columns.join(", "),
                        f.parent_table
                    ));
                    broke = true;
                    break 'find;
                }
            }
        }
        if !broke {
            let names: Vec<&str> = left
                .iter()
                .map(|&i| profile.tables[i].table.as_str())
                .collect();
            return Err(format!(
                "the tables {} reference each other with keys that may not be NULL: leave one of them out, or make one of the keys nullable",
                names.join(", ")
            ));
        }
    }
}

// ---- building a generator ---------------------------------------------------------------------

/// A generator for one table; `pools[k]` are the parent rows of foreign key `k` (one cell per
/// column of the key).  Keys that are switched off, or whose columns are gone, give NULL.
pub fn build_generator(plan: &TablePlan, seed: u64, mut pools: Vec<Vec<Vec<Cell>>>) -> Generator {
    let idx = |name: &str| {
        plan.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    };
    let mut fks = Vec::new();
    for (k, fk) in plan.fks.iter().enumerate() {
        let cols: Vec<usize> = fk.columns.iter().filter_map(|c| idx(c)).collect();
        let whole = cols.len() == fk.columns.len();
        let self_ref = same_table(&plan.table, &fk.parent_table);
        let mut own_key = None;
        let mut pool = if fk.enabled && whole && !self_ref {
            pools.get_mut(k).map(std::mem::take).unwrap_or_default()
        } else {
            Vec::new()
        };
        if self_ref && fk.enabled && whole {
            let key: Vec<usize> = fk.parent_columns.iter().filter_map(|c| idx(c)).collect();
            // Only keys the generator makes itself can be offered to the rows after them.
            if key.len() == fk.parent_columns.len()
                && key
                    .iter()
                    .all(|i| !matches!(plan.columns[*i].how, Gen::Skip | Gen::Parent { .. }))
            {
                own_key = Some(key);
            } else {
                pool.clear();
            }
        }
        fks.push(FkRuntime {
            columns: cols,
            pool,
            dist: fk.dist,
            null_rate: if fk.nullable { fk.null_rate } else { 0.0 },
            own_key,
        });
    }
    let unique_groups = plan
        .unique_groups
        .iter()
        .filter_map(|g| {
            let ix: Vec<usize> = g.iter().filter_map(|c| idx(c)).collect();
            (ix.len() == g.len()
                && !ix.is_empty()
                && ix
                    .iter()
                    .all(|i| !matches!(plan.columns[*i].how, Gen::Skip)))
            .then_some(ix)
        })
        .collect();
    let rules = plan
        .rules
        .iter()
        .filter_map(|(l, h, s)| {
            Some(RowRule {
                low: idx(l)?,
                high: idx(h)?,
                strict: *s,
            })
        })
        .collect();
    Generator::with_extras(
        plan.columns.clone(),
        seed,
        Extras {
            fks,
            unique_groups,
            rules,
        },
    )
}

// ---- reading from the database ---------------------------------------------------------------

/// The key tuples of a parent table (`cols`), up to `limit`, rows with a NULL in them left out.
pub fn load_pool(
    db: &mut dyn Db,
    table: &str,
    cols: &[String],
    limit: usize,
) -> Result<Vec<Vec<Cell>>, String> {
    let d = db.dialect();
    let list = cols
        .iter()
        .map(|c| d.quote_ident(c, false))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {list} FROM {} ORDER BY 1", quote_name(d, table));
    let mut out: Vec<Vec<Cell>> = Vec::new();
    db.for_each_page(&sql, 2000, &mut |rs| {
        out.extend(
            rs.rows
                .iter()
                .filter(|r| r.iter().all(|c| !c.null))
                .cloned(),
        );
        out.len() < limit
    })?;
    out.truncate(limit);
    Ok(out)
}

/// The definitions of `tables`, with the unique constraints the engine keeps as indexes of its own
/// (SQLite's `UNIQUE` column constraint) added, which [`TableDef::from_info`] leaves out.
pub fn defs_of(tables: &[&ccl::db::schema::TableInfo]) -> Vec<TableDef> {
    tables
        .iter()
        .map(|t| {
            let mut d = TableDef::from_info(t);
            for ix in &t.indexes {
                if ix.unique
                    && !ix.primary
                    && !ix.columns.is_empty()
                    && !d
                        .indexes
                        .iter()
                        .any(|x| x.columns == ix.columns && x.unique)
                {
                    d.indexes.push(crate::sqltools::ddl::IndexDef {
                        name: ix.name.clone(),
                        columns: ix.columns.clone(),
                        unique: true,
                        ..Default::default()
                    });
                }
            }
            d
        })
        .collect()
}

/// The `CHECK` constraints of a table, as far as the engine tells them (none when it cannot).
pub fn read_checks(db: &mut dyn Db, def: &TableDef) -> Vec<CheckDef> {
    let d = db.dialect();
    let lit = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let one_col = |db: &mut dyn Db, sql: &str| -> Vec<CheckDef> {
        db.query(sql)
            .map(|rs| {
                rs.rows
                    .iter()
                    .filter_map(|r| {
                        r.first().filter(|c| !c.null).map(|c| CheckDef {
                            name: String::new(),
                            expr: c.text.clone(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    match d {
        Dialect::Postgres => {
            let reg = if def.schema.is_empty() {
                def.name.clone()
            } else {
                format!("{}.{}", def.schema, def.name)
            };
            one_col(
                db,
                &format!(
                    "SELECT pg_get_constraintdef(c.oid) FROM pg_constraint c WHERE c.contype = 'c' AND c.conrelid = {}::regclass",
                    lit(&quote_name(d, &reg))
                ),
            )
        }
        Dialect::MySql => one_col(
            db,
            &format!(
                "SELECT cc.CHECK_CLAUSE FROM information_schema.CHECK_CONSTRAINTS cc JOIN information_schema.TABLE_CONSTRAINTS tc ON tc.CONSTRAINT_SCHEMA = cc.CONSTRAINT_SCHEMA AND tc.CONSTRAINT_NAME = cc.CONSTRAINT_NAME WHERE tc.CONSTRAINT_TYPE = 'CHECK' AND tc.TABLE_NAME = {} AND tc.TABLE_SCHEMA = {}",
                lit(&def.name),
                if def.schema.is_empty() {
                    "DATABASE()".to_string()
                } else {
                    lit(&def.schema)
                }
            ),
        ),
        Dialect::DuckDb => one_col(
            db,
            &format!(
                "SELECT expression FROM duckdb_constraints() WHERE constraint_type = 'CHECK' AND table_name = {}",
                lit(&def.name)
            ),
        ),
        Dialect::Sqlite => {
            let sql = db
                .query(&format!(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND lower(name) = {}",
                    lit(&def.name.to_ascii_lowercase())
                ))
                .ok()
                .and_then(|rs| {
                    rs.rows
                        .first()
                        .and_then(|r| r.first())
                        .map(|c| c.text.clone())
                })
                .unwrap_or_default();
            sqlite_checks(&sql)
        }
        Dialect::Generic => Vec::new(),
    }
}

/// The `CHECK (...)` clauses in the text of a `CREATE TABLE`.
pub fn sqlite_checks(sql: &str) -> Vec<CheckDef> {
    let low = sql.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = low[from..].find("check") {
        let at = from + i;
        from = at + 5;
        let before_ok = at == 0
            || !low.as_bytes()[at - 1].is_ascii_alphanumeric() && low.as_bytes()[at - 1] != b'_';
        let rest = sql[at + 5..].trim_start();
        if !before_ok || !rest.starts_with('(') {
            continue;
        }
        let start = sql.len() - rest.len();
        let (mut depth, mut quote) = (0i32, false);
        for (j, c) in sql[start..].char_indices() {
            match c {
                '\'' => quote = !quote,
                '(' if !quote => depth += 1,
                ')' if !quote => {
                    depth -= 1;
                    if depth == 0 {
                        out.push(CheckDef {
                            name: String::new(),
                            expr: sql[start..start + j + 1].to_string(),
                        });
                        from = start + j + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// PostgreSQL's enum types and their labels, by type name.
pub fn read_pg_enums(db: &mut dyn Db) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    if db.dialect() != Dialect::Postgres {
        return map;
    }
    if let Ok(rs) = db.query("SELECT t.typname, e.enumlabel FROM pg_enum e JOIN pg_type t ON t.oid = e.enumtypid ORDER BY t.typname, e.enumsortorder") {
        for r in &rs.rows {
            if r.len() >= 2 {
                map.entry(r[0].text.to_ascii_lowercase()).or_default().push(r[1].text.clone());
            }
        }
    }
    map
}

/// The definitions of `tables` with their `CHECK` constraints read, and the enum columns of
/// PostgreSQL given their labels (a profile made from them is [`GenProfile::infer`] and
/// [`refine`]).
pub fn load_defs(db: &mut dyn Db, tables: &[crate::sqltools::ddl::TableDef]) -> Vec<TableDef> {
    tables
        .iter()
        .map(|t| {
            let mut t = t.clone();
            t.checks = read_checks(db, &t);
            t
        })
        .collect()
}

/// Uses what only the database knows: PostgreSQL's enum labels.
pub fn refine(profile: &mut GenProfile, defs: &[TableDef], enums: &HashMap<String, Vec<String>>) {
    for (plan, def) in profile.tables.iter_mut().zip(defs) {
        for c in &def.columns {
            let ty = c
                .data_type
                .trim_matches('"')
                .rsplit('.')
                .next()
                .unwrap_or("")
                .trim_matches('"')
                .to_ascii_lowercase();
            let values = enums
                .get(&ty)
                .cloned()
                .or_else(|| (ty.starts_with("enum(")).then(|| enum_values(&c.data_type)));
            if let (Some(v), Some(p)) = (
                values,
                plan.columns
                    .iter_mut()
                    .find(|p| p.name.eq_ignore_ascii_case(&c.name)),
            ) && !v.is_empty()
                && !matches!(p.how, Gen::Parent { .. } | Gen::Skip)
            {
                p.how = Gen::Choice(v);
            }
        }
    }
}

// ---- warnings before the run -------------------------------------------------------------------

/// Problems the run would hit, found without running it.
pub fn validate(profile: &GenProfile, defs: &[TableDef]) -> Vec<String> {
    let mut out = Vec::new();
    let order = match plan_order(profile) {
        Ok(o) => o,
        Err(e) => return vec![e],
    };
    out.extend(order.notes.iter().cloned());
    for (plan, def) in profile.tables.iter().zip(defs).filter(|(p, _)| p.enabled) {
        let name = &plan.table;
        for c in &plan.columns {
            let Some(cd) = def.column(&c.name) else {
                continue;
            };
            let required = !cd.nullable && cd.default.is_none() && !cd.auto_increment;
            if required && matches!(c.how, Gen::Null | Gen::Skip) {
                out.push(format!("{name}.{}: required but left empty", c.name));
            }
            if let Gen::Choice(v) = &c.how
                && c.unique
                && v.len() < plan.rows
            {
                out.push(format!(
                    "{name}.{}: unique, but only {} different values for {} rows",
                    c.name,
                    v.len(),
                    plan.rows
                ));
            }
            if let Gen::Int { min, max } | Gen::IntDist { min, max, .. } = &c.how {
                let span = (*max - *min + 1).max(0) as usize;
                if c.unique && span < plan.rows {
                    out.push(format!(
                        "{name}.{}: unique, but the range holds {span} numbers for {} rows",
                        c.name, plan.rows
                    ));
                }
            }
        }
        for (k, f) in plan.fks.iter().enumerate() {
            if !f.enabled
                || order.disabled.contains(&(
                    profile
                        .tables
                        .iter()
                        .position(|t| std::ptr::eq(t, plan))
                        .unwrap_or(0),
                    k,
                ))
            {
                if !f.nullable {
                    out.push(format!(
                        "{name}({}): the key is left NULL but may not be",
                        f.columns.join(", ")
                    ));
                }
                continue;
            }
            let parent_in_run = profile.tables.iter().any(|t| {
                t.enabled && same_table(&t.table, &f.parent_table) && !std::ptr::eq(t, plan)
            });
            let self_ref = same_table(&plan.table, &f.parent_table);
            if self_ref && !f.nullable {
                out.push(format!("{name}({}): a table that references itself needs a key that may be NULL for its first row", f.columns.join(", ")));
            }
            if parent_in_run
                && let Some(p) = profile
                    .tables
                    .iter()
                    .find(|t| t.enabled && same_table(&t.table, &f.parent_table))
                && p.rows == 0
                && !f.nullable
            {
                out.push(format!("{name}: the parent table {} gets no rows", p.table));
            }
        }
        if plan.rows == 0 {
            out.push(format!("{name}: 0 rows"));
        }
    }
    out
}

// ---- preview and run ----------------------------------------------------------------------------

/// A few rows of one table.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    pub notes: Vec<String>,
}

/// What making the preview's rows reads and writes, table after table: the profile, the table
/// definitions, the foreign keys left out (table, key), the database (when connected) for the
/// parents outside the profile, and the notes.
struct Sim<'a, 'b> {
    profile: &'a GenProfile,
    defs: &'a [TableDef],
    disabled: &'a [(usize, usize)],
    db: &'a mut Option<&'b mut dyn Db>,
    notes: &'a mut Vec<String>,
}

/// The key tuples the rows of table `idx` would have, for the children's preview: made by the
/// generator in memory (a key the database makes itself counts 1, 2, 3...).
fn simulated_keys(sim: &mut Sim, idx: usize, cols: &[String], depth: usize) -> Vec<Vec<Cell>> {
    let plan = &sim.profile.tables[idx];
    let count = plan.rows.min(500);
    let (names, rows) = match rows_of(sim, idx, count, depth + 1) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let pos: Vec<Option<usize>> = cols
        .iter()
        .map(|c| names.iter().position(|n| n.eq_ignore_ascii_case(c)))
        .collect();
    (0..rows.len().max(if pos.iter().any(|p| p.is_none()) {
        count
    } else {
        0
    }))
        .map(|i| {
            pos.iter()
                .map(|p| {
                    p.and_then(|p| rows.get(i).map(|r| r[p].clone()))
                        .unwrap_or_else(|| Cell::text((i + 1).to_string()))
                })
                .collect::<Vec<Cell>>()
        })
        .filter(|t| t.iter().all(|c| !c.null))
        .collect()
}

fn rows_of(
    sim: &mut Sim,
    idx: usize,
    n: usize,
    depth: usize,
) -> Result<(Vec<String>, Vec<Vec<Cell>>), String> {
    let (profile, defs, disabled) = (sim.profile, sim.defs, sim.disabled);
    let plan = &profile.tables[idx];
    if depth > 8 {
        return Err("the tables are nested too deeply".into());
    }
    let mut pools: Vec<Vec<Vec<Cell>>> = Vec::new();
    for (k, f) in plan.fks.iter().enumerate() {
        if !f.enabled || disabled.contains(&(idx, k)) || same_table(&plan.table, &f.parent_table) {
            pools.push(Vec::new());
            continue;
        }
        let in_run = (0..profile.tables.len()).find(|&j| {
            j != idx
                && profile.tables[j].enabled
                && same_table(&profile.tables[j].table, &f.parent_table)
        });
        let pool = match in_run {
            Some(p) => simulated_keys(sim, p, &f.parent_columns, depth),
            None => {
                match sim.db.as_deref_mut() {
                    Some(d) => load_pool(d, &f.parent_table, &f.parent_columns, 2000)
                        .unwrap_or_else(|e| {
                            sim.notes.push(format!(
                                "{}: could not read {}: {e}",
                                plan.table, f.parent_table
                            ));
                            Vec::new()
                        }),
                    None => {
                        sim.notes.push(format!("{}: not connected, the parent rows of {} are not known: key shown empty", plan.table, f.parent_table));
                        Vec::new()
                    }
                }
            }
        };
        pools.push(pool);
    }
    let mut plan = plan.clone();
    for (t, k) in disabled {
        if *t == idx
            && let Some(f) = plan.fks.get_mut(*k)
        {
            f.enabled = false;
        }
    }
    let mut g = build_generator(&plan, table_seed(profile.seed, &plan.table), pools);
    let names: Vec<String> = g.columns().iter().map(|c| c.name.clone()).collect();
    let rows = g.next_rows(n);
    let _ = defs;
    Ok((names, rows))
}

/// The first `n` rows table `table` of the profile would get.  Parents that are in the profile are
/// made in memory; the others are read from `db` (when given).
pub fn preview(
    profile: &GenProfile,
    defs: &[TableDef],
    table: usize,
    n: usize,
    mut db: Option<&mut dyn Db>,
) -> Result<Preview, String> {
    let order = plan_order(profile)?;
    let mut notes = order.notes.clone();
    let mut sim = Sim {
        profile,
        defs,
        disabled: &order.disabled,
        db: &mut db,
        notes: &mut notes,
    };
    let (columns, rows) = rows_of(&mut sim, table, n, 0)?;
    Ok(Preview {
        columns,
        rows,
        notes,
    })
}

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunReport {
    /// `(table, rows inserted, rows that could not be made)` in the order they were filled.
    pub tables: Vec<(String, usize, usize)>,
    pub notes: Vec<String>,
    pub committed: bool,
    pub millis: u128,
}

impl RunReport {
    pub fn total(&self) -> usize {
        self.tables.iter().map(|t| t.1).sum()
    }

    pub fn summary(&self) -> String {
        let mut s = format!(
            "{} rows in {} table(s) {} ({} ms)\n",
            self.total(),
            self.tables.len(),
            if self.committed {
                "inserted and committed"
            } else {
                "inserted and rolled back (trial run)"
            },
            self.millis
        );
        for (t, n, failed) in &self.tables {
            s.push_str(&format!(
                "  {t}: {n}{}\n",
                if *failed > 0 {
                    format!(" ({failed} could not be made: unique values ran out)")
                } else {
                    String::new()
                }
            ));
        }
        for n in &self.notes {
            s.push_str(&format!("  note: {n}\n"));
        }
        s
    }
}

/// Fills the enabled tables, parents first, in one transaction: canceled or failed, nothing stays.
/// `defs[i]` is the definition of `profile.tables[i]`.
pub fn run(
    db: &mut dyn Db,
    profile: &GenProfile,
    defs: &[TableDef],
    report: Report,
) -> Result<RunReport, String> {
    if defs.len() != profile.tables.len() {
        return Err("the profile and the table definitions do not match".into());
    }
    let order = plan_order(profile)?;
    let d = db.dialect();
    let total: u64 = order
        .tables
        .iter()
        .map(|&i| profile.tables[i].rows as u64)
        .sum();
    let started = std::time::Instant::now();
    db.exec(if d == Dialect::MySql {
        "START TRANSACTION"
    } else {
        "BEGIN"
    })?;
    let result = (|| -> Result<RunReport, String> {
        let mut rep = RunReport {
            notes: order.notes.clone(),
            ..Default::default()
        };
        let mut done_all = 0u64;
        for &i in &order.tables {
            let mut plan = profile.tables[i].clone();
            let def = &defs[i];
            for (t, k) in &order.disabled {
                if *t == i
                    && let Some(f) = plan.fks.get_mut(*k)
                {
                    f.enabled = false;
                }
            }
            // Parent rows: the ones in the database now (the parents of this run are in).
            let mut pools = Vec::new();
            for f in &plan.fks {
                if !f.enabled || same_table(&plan.table, &f.parent_table) {
                    pools.push(Vec::new());
                    continue;
                }
                let pool = load_pool(db, &f.parent_table, &f.parent_columns, POOL_LIMIT)?;
                if pool.is_empty() {
                    if f.nullable {
                        rep.notes.push(format!(
                            "{}: {} has no rows, so ({}) is NULL",
                            plan.table,
                            f.parent_table,
                            f.columns.join(", ")
                        ));
                    } else {
                        return Err(format!(
                            "{}: {} has no rows to point at and ({}) may not be NULL: generate rows for {} first",
                            plan.table,
                            f.parent_table,
                            f.columns.join(", "),
                            f.parent_table
                        ));
                    }
                }
                pools.push(pool);
            }
            prepare_unique(db, &mut plan, def)?;
            let mut g = build_generator(&plan, table_seed(profile.seed, &plan.table), pools);
            reserve_existing(db, &plan, def, &mut g)?;
            let used: Vec<ColumnPlan> = g.columns().into_iter().cloned().collect();
            if used.is_empty() {
                rep.notes
                    .push(format!("{}: no column is filled", plan.table));
                continue;
            }
            let refs: Vec<&ColumnPlan> = used.iter().collect();
            let mut inserted = 0usize;
            let mut asked = 0usize;
            while asked < plan.rows {
                let n = (plan.rows - asked).min(CHUNK);
                let rows = g.next_rows(n);
                asked += n;
                for stmt in insert_statements(d, &def.qualified(), &refs, def, &rows, 200) {
                    db.exec(&stmt)?;
                }
                inserted += rows.len();
                done_all += n as u64;
                if !report(&Progress {
                    done: done_all,
                    total: Some(total),
                    note: format!("{}: {} of {} rows", plan.table, asked, plan.rows),
                }) {
                    return Err(CANCELLED.into());
                }
            }
            rep.tables.push((plan.table.clone(), inserted, g.failed));
        }
        Ok(rep)
    })();
    match result {
        Ok(mut rep) => {
            if profile.commit {
                super::commit_or_roll_back(db)?;
                rep.committed = true;
            } else {
                db.exec("ROLLBACK")?;
            }
            rep.millis = started.elapsed().as_millis();
            Ok(rep)
        }
        Err(e) => {
            let _ = db.exec("ROLLBACK");
            Err(e)
        }
    }
}

/// A sequence starts after the largest number the table holds.
fn prepare_unique(db: &mut dyn Db, plan: &mut TablePlan, def: &TableDef) -> Result<(), String> {
    let d = db.dialect();
    for c in plan.columns.iter_mut() {
        if let Gen::Sequence { start, step } = &mut c.how {
            let sql = format!(
                "SELECT max({}) FROM {}",
                d.quote_ident(&c.name, false),
                quote_name(d, &def.qualified())
            );
            let max = db.query(&sql).ok().and_then(|rs| {
                rs.rows
                    .first()
                    .and_then(|r| r.first())
                    .filter(|c| !c.null)
                    .and_then(|c| c.text.trim().parse::<f64>().ok())
            });
            if let Some(m) = max {
                *start = (*start).max(m as i64 + (*step).max(1));
            }
        }
    }
    Ok(())
}

/// Tells the generator which unique values the table already has.
fn reserve_existing(
    db: &mut dyn Db,
    plan: &TablePlan,
    def: &TableDef,
    g: &mut Generator,
) -> Result<(), String> {
    let d = db.dialect();
    let table = quote_name(d, &def.qualified());
    for (i, c) in plan.columns.iter().enumerate() {
        if c.unique && !matches!(c.how, Gen::Sequence { .. } | Gen::Parent { .. } | Gen::Skip) {
            let q = d.quote_ident(&c.name, false);
            if let Ok(rs) = db.query(&format!(
                "SELECT {q} FROM {table} WHERE {q} IS NOT NULL LIMIT {RESERVE_LIMIT}"
            )) {
                g.reserve(
                    i,
                    rs.rows
                        .into_iter()
                        .filter_map(|r| r.into_iter().next())
                        .map(|c| c.text),
                );
            }
        }
    }
    let groups = g.extras().unique_groups.clone();
    for (k, cols) in groups.iter().enumerate() {
        let list = cols
            .iter()
            .map(|i| d.quote_ident(&plan.columns[*i].name, false))
            .collect::<Vec<_>>()
            .join(", ");
        if let Ok(rs) = db.query(&format!("SELECT {list} FROM {table} LIMIT {RESERVE_LIMIT}")) {
            g.reserve_group(
                k,
                rs.rows
                    .into_iter()
                    .filter(|r| r.iter().all(|c| !c.null))
                    .map(|r| group_key(r.iter().map(|c| c.text.as_str()))),
            );
        }
    }
    Ok(())
}

/// Convenience for the dialog: the generator catalog entry that suits a column best is in
/// [`mock::catalog`]; this is the list of captions for a pick list.
pub fn captions() -> Vec<String> {
    mock::catalog()
        .iter()
        .map(|g| g.caption().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlrun::result::{ColKind, Column, ResultSet};
    use crate::sqltools::ddl::{ColumnDef, ForeignKeyDef, IndexDef};

    /// A database that remembers what was written: counts the rows inserted per table and
    /// answers key queries with 1..=count (or with the preset rows).
    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        rows: HashMap<String, usize>,
        preset: HashMap<String, Vec<String>>,
    }

    impl Db for Fake {
        fn dialect(&self) -> Dialect {
            Dialect::Sqlite
        }
        fn query(&mut self, sql: &str) -> Result<ResultSet, String> {
            let low = sql.to_ascii_lowercase();
            let mut rs = ResultSet {
                columns: vec![Column {
                    name: "k".into(),
                    kind: ColKind::Number,
                }],
                ..Default::default()
            };
            if low.contains("max(")
                || low.contains("is not null limit")
                || low.contains(" limit 200000") && !low.contains("rs_page")
            {
                return Ok(rs);
            }
            for (t, vals) in &self.preset {
                if low.contains(&format!("from {t}")) {
                    rs.rows = vals.iter().map(|v| vec![Cell::text(v.clone())]).collect();
                    return Ok(rs);
                }
            }
            for (t, n) in &self.rows {
                if low.contains(&format!("from {t}")) {
                    rs.rows = (1..=*n).map(|i| vec![Cell::text(i.to_string())]).collect();
                    return Ok(rs);
                }
            }
            Ok(rs)
        }
        fn exec(&mut self, sql: &str) -> Result<usize, String> {
            self.log.push(sql.chars().take(60).collect());
            if let Some(rest) = sql.strip_prefix("INSERT INTO ") {
                let table = rest.split_whitespace().next().unwrap_or("").to_string();
                let n = sql[sql.find("VALUES").unwrap_or(0)..].matches('(').count();
                *self.rows.entry(table).or_default() += n;
            }
            Ok(0)
        }
    }

    fn customers() -> TableDef {
        let mut t = TableDef::new("customers");
        let mut id = ColumnDef::new("id", "integer");
        id.nullable = false;
        id.auto_increment = true;
        let mut email = ColumnDef::new("email", "varchar(60)");
        email.nullable = false;
        t.columns = vec![id, ColumnDef::new("name", "text"), email];
        t.primary_key = vec!["id".into()];
        t.indexes = vec![IndexDef {
            name: "ix_email".into(),
            columns: vec!["email".into()],
            unique: true,
            ..Default::default()
        }];
        t
    }

    fn orders() -> TableDef {
        let mut t = TableDef::new("orders");
        let mut id = ColumnDef::new("id", "integer");
        id.nullable = false;
        let mut cust = ColumnDef::new("customer_id", "integer");
        cust.nullable = false;
        t.columns = vec![
            id,
            cust,
            ColumnDef::new("total", "numeric(10,2)"),
            ColumnDef::new("status", "varchar(10)"),
        ];
        t.primary_key = vec!["id".into()];
        t.foreign_keys = vec![ForeignKeyDef {
            name: "fk_c".into(),
            columns: vec!["customer_id".into()],
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        t.checks = vec![CheckDef {
            name: String::new(),
            expr: "CHECK ((total >= 10))".into(),
        }];
        t
    }

    fn items() -> TableDef {
        let mut t = TableDef::new("items");
        let mut o = ColumnDef::new("order_id", "integer");
        o.nullable = false;
        let mut p = ColumnDef::new("line", "integer");
        p.nullable = false;
        t.columns = vec![o, p, ColumnDef::new("qty", "integer")];
        t.primary_key = vec!["order_id".into(), "line".into()];
        t.foreign_keys = vec![ForeignKeyDef {
            columns: vec!["order_id".into()],
            ref_table: "orders".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        t
    }

    fn profile() -> (GenProfile, Vec<TableDef>) {
        // The tables are given child first on purpose.
        let defs = vec![items(), orders(), customers()];
        let mut p = GenProfile::infer(&defs, 50, 11);
        p.tables[0].rows = 120;
        p.tables[1].rows = 40;
        p.tables[2].rows = 10;
        (p, defs)
    }

    #[test]
    fn tables_are_filled_parents_first() {
        let (p, _) = profile();
        let o = plan_order(&p).unwrap();
        assert_eq!(o.tables, vec![2, 1, 0]);
        assert!(o.disabled.is_empty());
        let mut p2 = p.clone();
        p2.tables[1].enabled = false;
        let mut left_over = plan_order(&p2).unwrap().tables;
        left_over.sort();
        assert_eq!(
            left_over,
            vec![0, 2],
            "the junction table no longer waits for the orders"
        );
    }

    #[test]
    fn cycles_are_broken_at_a_nullable_key_or_refused() {
        let mut a = TableDef::new("a");
        a.columns = vec![
            ColumnDef::new("id", "integer"),
            ColumnDef::new("b_id", "integer"),
        ];
        a.primary_key = vec!["id".into()];
        a.foreign_keys = vec![ForeignKeyDef {
            columns: vec!["b_id".into()],
            ref_table: "b".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        let mut b = TableDef::new("b");
        let mut a_id = ColumnDef::new("a_id", "integer");
        a_id.nullable = false;
        b.columns = vec![ColumnDef::new("id", "integer"), a_id];
        b.primary_key = vec!["id".into()];
        b.foreign_keys = vec![ForeignKeyDef {
            columns: vec!["a_id".into()],
            ref_table: "a".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        let p = GenProfile::infer(&[a.clone(), b.clone()], 5, 1);
        let o = plan_order(&p).unwrap();
        assert_eq!(
            o.tables,
            vec![0, 1],
            "b waits for a: a.b_id (nullable) is the key left NULL"
        );
        assert_eq!(o.disabled, vec![(0, 0)]);
        // Both required: refused.
        let mut a2 = a.clone();
        a2.columns[1].nullable = false;
        let p = GenProfile::infer(&[a2, b], 5, 1);
        assert!(plan_order(&p).unwrap_err().contains("reference each other"));
    }

    #[test]
    fn the_inferred_profile_follows_keys_checks_and_names() {
        let (p, _) = profile();
        let o = &p.tables[1];
        assert_eq!(o.fks.len(), 1);
        assert_eq!(o.fks[0].parent_table, "customers");
        assert!(matches!(
            o.column("customer_id").unwrap().how,
            Gen::Parent { fk: 0 }
        ));
        assert!(
            matches!(o.column("total").unwrap().how, Gen::DecimalDist { min, .. } if min >= 10.0),
            "{:?}",
            o.column("total").unwrap().how
        );
        assert!(matches!(o.column("status").unwrap().how, Gen::Weighted(_)));
        // The junction table: its composite key is a unique group.
        assert_eq!(
            p.tables[0].unique_groups,
            vec![vec!["order_id".to_string(), "line".to_string()]]
        );
        // The identity column is left to the database.
        assert_eq!(p.tables[2].column("id").unwrap().how, Gen::Skip);
        assert!(p.tables[2].column("email").unwrap().unique);
    }

    #[test]
    fn a_run_inserts_in_order_in_one_transaction_with_valid_keys() {
        let (p, defs) = profile();
        let mut db = Fake::default();
        let mut seen = Vec::new();
        let rep = run(&mut db, &p, &defs, &mut |pr| {
            seen.push(pr.note.clone());
            true
        })
        .unwrap();
        assert!(rep.committed);
        assert_eq!(
            rep.tables
                .iter()
                .map(|t| (t.0.as_str(), t.1))
                .collect::<Vec<_>>(),
            vec![("customers", 10), ("orders", 40), ("items", 120)]
        );
        assert_eq!(db.log.first().map(String::as_str), Some("BEGIN"));
        assert_eq!(db.log.last().map(String::as_str), Some("COMMIT"));
        let first_orders = db.log.iter().position(|l| l.contains("orders")).unwrap();
        let last_customers = db
            .log
            .iter()
            .rposition(|l| l.contains("customers"))
            .unwrap();
        assert!(last_customers < first_orders);
        assert!(seen.last().unwrap().contains("items"));
        assert_eq!(db.rows["customers"], 10);
    }

    #[test]
    fn trial_cancel_and_failure_roll_back() {
        let (mut p, defs) = profile();
        p.commit = false;
        let mut db = Fake::default();
        let rep = run(&mut db, &p, &defs, &mut |_| true).unwrap();
        assert!(!rep.committed);
        assert_eq!(db.log.last().map(String::as_str), Some("ROLLBACK"));
        p.commit = true;
        let mut db = Fake::default();
        let mut calls = 0;
        let err = run(&mut db, &p, &defs, &mut |_| {
            calls += 1;
            calls < 3
        })
        .unwrap_err();
        assert_eq!(err, CANCELLED);
        assert_eq!(db.log.last().map(String::as_str), Some("ROLLBACK"));
        // A parent that is left out and empty: the required key cannot be filled.
        p.tables[2].enabled = false;
        let mut db = Fake::default();
        let err = run(&mut db, &p, &defs, &mut |_| true).unwrap_err();
        assert!(err.contains("no rows to point at"), "{err}");
        assert_eq!(db.log.last().map(String::as_str), Some("ROLLBACK"));
        // With rows there it works, and the keys come from them.
        let mut db = Fake::default();
        db.preset
            .insert("customers".into(), vec!["100".into(), "200".into()]);
        let rep = run(&mut db, &p, &defs, &mut |_| true).unwrap();
        assert_eq!(rep.tables.len(), 2);
    }

    #[test]
    fn the_same_seed_gives_the_same_rows_and_tables_do_not_disturb_each_other() {
        let (p, defs) = profile();
        let a = preview(&p, &defs, 1, 30, None).unwrap();
        let b = preview(&p, &defs, 1, 30, None).unwrap();
        assert_eq!(a.rows, b.rows);
        let mut q = p.clone();
        q.seed = 12;
        assert_ne!(preview(&q, &defs, 1, 30, None).unwrap().rows, a.rows);
        // Leaving the junction table out does not change the orders.
        let mut r = p.clone();
        r.tables[0].enabled = false;
        assert_eq!(preview(&r, &defs, 1, 30, None).unwrap().rows, a.rows);
        // The orders point at customers that exist (ids 1..=10 as the database would make them).
        let cust = a.columns.iter().position(|c| c == "customer_id").unwrap();
        assert!(
            a.rows
                .iter()
                .all(|r| (1..=10).contains(&r[cust].text.parse::<i64>().unwrap()))
        );
        // Skewed: the first parents get more children than the last.
        let first = a
            .rows
            .iter()
            .filter(|r| r[cust].text.parse::<i64>().unwrap() <= 3)
            .count();
        let last = a
            .rows
            .iter()
            .filter(|r| r[cust].text.parse::<i64>().unwrap() >= 8)
            .count();
        assert!(first >= last, "{first} vs {last}");
        // The junction rows are unique per (order, line).
        let items = preview(&p, &defs, 0, 120, None).unwrap();
        let keys: std::collections::HashSet<_> = items
            .rows
            .iter()
            .map(|r| (r[0].text.clone(), r[1].text.clone()))
            .collect();
        assert_eq!(keys.len(), items.rows.len());
    }

    #[test]
    fn a_table_that_references_itself_makes_a_tree() {
        let mut t = TableDef::new("nodes");
        t.columns = vec![
            ColumnDef::new("id", "integer"),
            ColumnDef::new("parent_id", "integer"),
        ];
        t.columns[0].nullable = false;
        t.primary_key = vec!["id".into()];
        t.foreign_keys = vec![ForeignKeyDef {
            columns: vec!["parent_id".into()],
            ref_table: "nodes".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        let mut p = GenProfile::infer(&[t.clone()], 60, 3);
        p.tables[0].fks[0].null_rate = 0.0;
        let pr = preview(&p, &[t], 0, 60, None).unwrap();
        assert_eq!(pr.rows.len(), 60);
        assert!(pr.rows[0][1].null, "the first row has no parent");
        for (i, r) in pr.rows.iter().enumerate().skip(1) {
            let parent: usize = r[1].text.parse().unwrap();
            assert!(
                parent >= 1 && parent <= i,
                "row {} points at {}",
                i + 1,
                parent
            );
        }
    }

    #[test]
    fn profiles_are_saved_loaded_and_reconciled() {
        let (p, defs) = profile();
        let q = GenProfile::from_json(&p.to_json()).unwrap();
        assert_eq!(p, q);
        assert!(GenProfile::from_json("{\"version\": 9}").is_err());
        assert!(GenProfile::from_json("nope").is_err());
        let dir = std::env::temp_dir().join(format!("rs-datagen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.json");
        p.save(&file).unwrap();
        assert_eq!(GenProfile::load(&file).unwrap(), p);
        let _ = std::fs::remove_dir_all(&dir);
        // The schema changed: a column went, one came, a table went.
        let mut changed = defs.clone();
        changed[1].columns.retain(|c| c.name != "status");
        changed[1].columns.push(ColumnDef::new("note", "text"));
        changed.remove(0);
        let mut r = q.clone();
        let notes = r.reconcile(&changed);
        assert_eq!(r.tables.len(), 2);
        assert!(r.tables[0].column("status").is_none() && r.tables[0].column("note").is_some());
        assert!(
            notes.iter().any(|n| n.contains("items"))
                && notes
                    .iter()
                    .any(|n| n.contains("status") || n.contains("no longer exist")),
            "{notes:?}"
        );
        // The user's choice survives.
        let mut s = q.clone();
        s.tables[1].columns[2].how = Gen::Constant("x".into());
        s.tables[1].rows = 7;
        s.reconcile(&defs);
        assert_eq!(s.tables[1].columns[2].how, Gen::Constant("x".into()));
        assert_eq!(s.tables[1].rows, 7);
    }

    #[test]
    fn problems_are_found_before_the_run() {
        let (mut p, defs) = profile();
        p.tables[2].columns[2].how = Gen::Choice(vec!["a@x".into()]);
        p.tables[1].columns[2].how = Gen::Null;
        let v = validate(&p, &defs);
        assert!(
            v.iter()
                .any(|m| m.contains("customers.email") && m.contains("only 1")),
            "{v:?}"
        );
        // `total` is nullable, so Null is fine; make a required one empty.
        p.tables[1].columns[1].how = Gen::Skip;
        let v = validate(&p, &defs);
        assert!(
            v.iter()
                .any(|m| m.contains("orders.customer_id") && m.contains("required")),
            "{v:?}"
        );
    }

    #[test]
    fn check_clauses_are_found_in_sqlite_sql() {
        let c = sqlite_checks(
            "CREATE TABLE t (a int CHECK (a > 0), b text, CONSTRAINT x CHECK (b IN ('a', 'b)')), \"check\" int)",
        );
        assert_eq!(
            c.iter().map(|c| c.expr.as_str()).collect::<Vec<_>>(),
            vec!["(a > 0)", "(b IN ('a', 'b)'))"]
        );
    }
}
