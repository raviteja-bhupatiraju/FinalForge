//! Comparing two schemas: what must change to make one database like another (or like a saved
//! snapshot), as a list of changes the user ticks, and the migration script of the ones ticked,
//! with the script that undoes it.
//!
//! Tables are matched by name, columns by name (a rename shows as a drop and an add: two
//! schemas hold no history).  Views and triggers are compared by their definitions when the
//! objects of both sides are given ([`diff_with_objects`]); without them views are listed by name.

use ccl::db::schema::{Schema, TableKind};

use super::ddl::{self, Change, Match, Script, TableDef};
use super::dialect::Dialect;
use super::objects::{self, Objects};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Added,
    Removed,
    Changed,
}

/// One difference: a change to the target, in a table.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffEntry {
    pub kind: DiffKind,
    pub table: String,
    pub change: Change,
}

impl DiffEntry {
    pub fn text(&self) -> String {
        self.change.describe()
    }
}

/// The differences between a target (`from`) and a source (`to`): the changes that make the
/// target like the source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SchemaDiff {
    pub entries: Vec<DiffEntry>,
    /// The target's tables, as they are.
    pub from: Vec<TableDef>,
    /// The source's tables, written in the target's types.
    pub to: Vec<TableDef>,
    /// Views the source has and the target lacks, and the other way round.
    pub views_missing: Vec<String>,
    pub views_extra: Vec<String>,
    /// The dialects of the target and the source (view and trigger text is not translated).
    pub from_dialect: Dialect,
    pub to_dialect: Dialect,
    /// The target's triggers, when its objects were read: a rebuild of a table writes them again
    /// (`None`: not known) (SQL-24).
    pub from_triggers: Option<Vec<ddl::TriggerDef>>,
}

impl SchemaDiff {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.views_missing.is_empty() && self.views_extra.is_empty()
    }

    /// The tables with differences, in the order they appear.
    pub fn tables(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in &self.entries {
            if !out.iter().any(|t| t.eq_ignore_ascii_case(&e.table)) {
                out.push(e.table.clone());
            }
        }
        out
    }
}

fn bare(name: &str) -> String {
    ccl::db::schema::split_table_name(name)
        .1
        .to_ascii_lowercase()
}

/// The differences that make `from` (the target, written in dialect `from_dialect`) like `to`
/// (the source, in `to_dialect`).  The source's types are written in the target's dialect
/// first, so `INTEGER` against `integer` is no difference.
pub fn diff(from: &Schema, from_dialect: Dialect, to: &Schema, to_dialect: Dialect) -> SchemaDiff {
    diff_core(from, from_dialect, None, to, to_dialect, None)
}

fn diff_core(
    from: &Schema,
    from_dialect: Dialect,
    from_objects: Option<&Objects>,
    to: &Schema,
    to_dialect: Dialect,
    to_objects: Option<&Objects>,
) -> SchemaDiff {
    let views = |s: &Schema| -> Vec<String> {
        s.tables
            .iter()
            .filter(|t| t.kind == TableKind::View)
            .map(|t| t.qualified_name())
            .collect()
    };
    core(
        ddl::defs_of(from),
        from_dialect,
        from_objects,
        ddl::defs_of(to),
        to_dialect,
        to_objects,
        views(from),
        views(to),
    )
}

/// [`diff_with_objects`] for tables that are already definitions (a saved model keeps checks, comments
/// and index options a read schema lacks).
pub fn diff_defs(
    from: Vec<TableDef>,
    from_dialect: Dialect,
    from_objects: &Objects,
    to: Vec<TableDef>,
    to_dialect: Dialect,
    to_objects: &Objects,
) -> SchemaDiff {
    let names = |o: &Objects| -> Vec<String> { o.views.iter().map(|v| v.qualified()).collect() };
    let (vf, vt) = (names(from_objects), names(to_objects));
    let mut d = core(
        from,
        from_dialect,
        Some(from_objects),
        to,
        to_dialect,
        Some(to_objects),
        vf,
        vt,
    );
    add_object_changes(&mut d, from_objects, to_objects);
    d
}

#[allow(clippy::too_many_arguments)]
fn core(
    mut have: Vec<TableDef>,
    from_dialect: Dialect,
    from_objects: Option<&Objects>,
    mut to_defs: Vec<TableDef>,
    to_dialect: Dialect,
    to_objects: Option<&Objects>,
    vf: Vec<String>,
    vt: Vec<String>,
) -> SchemaDiff {
    // The catalogs' `CREATE INDEX` text gives the indexes their options (and the expression indexes
    // the schema reader leaves out), so they are compared too.
    if let Some(o) = from_objects {
        objects::apply_index_options(&mut have, o);
    }
    if let Some(o) = to_objects {
        objects::apply_index_options(&mut to_defs, o);
    }
    let want: Vec<TableDef> = to_defs
        .iter()
        .map(|t| ddl::convert_table(to_dialect, from_dialect, t).settled())
        .collect();
    // Tables are matched by bare name (a MySQL database `shop` against a PostgreSQL schema
    // `public`), unless a name is in two schemas on a side: then by schema and name (SQL-23).
    let count = |tables: &[TableDef], b: &str| tables.iter().filter(|t| bare(&t.name) == b).count();
    let by_schema = have.iter().any(|t| count(&have, &bare(&t.name)) > 1)
        || want.iter().any(|t| count(&want, &bare(&t.name)) > 1);
    let matches = |h: &TableDef, w: &TableDef| -> bool {
        let b = bare(&h.name);
        if b != bare(&w.name) {
            return false;
        }
        if !by_schema || h.schema.eq_ignore_ascii_case(&w.schema) {
            return true;
        }
        // A schema the other side lacks altogether: the bare name, when it is unique on both.
        !have
            .iter()
            .any(|x| x.schema.eq_ignore_ascii_case(&w.schema))
            && count(&have, &b) == 1
            && count(&want, &b) == 1
    };
    let mut entries = Vec::new();
    for w in &want {
        match have.iter().find(|h| matches(h, w)) {
            None => {
                // MySQL's schema is its database: a table that is new here is made in this one,
                // not in the database it was read from.
                let mut added = w.clone();
                if from_dialect == Dialect::MySql {
                    let home = have.first().map(|h| h.schema.clone()).unwrap_or_default();
                    for f in &mut added.foreign_keys {
                        if f.ref_schema.eq_ignore_ascii_case(&w.schema) {
                            f.ref_schema = home.clone();
                        }
                    }
                    added.schema = home;
                }
                entries.push(DiffEntry {
                    kind: DiffKind::Added,
                    table: added.qualified(),
                    change: Change::CreateTable(added),
                });
            }
            Some(h) => {
                // The target's name wins: the changes name the table as the target has it.
                let mut target = w.clone();
                target.schema = h.schema.clone();
                target.name = h.name.clone();
                for c in ddl::diff_table(h, &target, Match::ByName) {
                    entries.push(DiffEntry {
                        kind: DiffKind::Changed,
                        table: h.qualified(),
                        change: c,
                    });
                }
            }
        }
    }
    for h in &have {
        if !want.iter().any(|w| matches(h, w)) {
            entries.push(DiffEntry {
                kind: DiffKind::Removed,
                table: h.qualified(),
                change: Change::DropTable(h.clone()),
            });
        }
    }
    let view_key = |v: &str| {
        if by_schema {
            v.to_ascii_lowercase()
        } else {
            bare(v)
        }
    };
    let views_missing = vt
        .iter()
        .filter(|v| !vf.iter().any(|x| view_key(x) == view_key(v)))
        .cloned()
        .collect();
    let views_extra = vf
        .iter()
        .filter(|v| !vt.iter().any(|x| view_key(x) == view_key(v)))
        .cloned()
        .collect();
    SchemaDiff {
        entries,
        from: have,
        to: want,
        views_missing,
        views_extra,
        from_dialect,
        to_dialect,
        from_triggers: from_objects.map(|o| o.triggers.clone()),
    }
}

/// [`diff`], with the views and triggers compared by their definitions too.
pub fn diff_with_objects(
    from: &Schema,
    from_dialect: Dialect,
    from_objects: &Objects,
    to: &Schema,
    to_dialect: Dialect,
    to_objects: &Objects,
) -> SchemaDiff {
    let mut d = diff_core(
        from,
        from_dialect,
        Some(from_objects),
        to,
        to_dialect,
        Some(to_objects),
    );
    add_object_changes(&mut d, from_objects, to_objects);
    d
}

fn add_object_changes(d: &mut SchemaDiff, from_objects: &Objects, to_objects: &Objects) {
    if from_objects.views.is_empty()
        && from_objects.triggers.is_empty()
        && to_objects.views.is_empty()
        && to_objects.triggers.is_empty()
    {
        return;
    }
    // Definitions are known: the lists of names give way to the changes.
    d.views_missing.clear();
    d.views_extra.clear();
    for ch in objects::diff(from_objects, to_objects) {
        let kind = match &ch {
            Change::CreateView(_) | Change::CreateTrigger(_) => DiffKind::Added,
            Change::DropView(_) | Change::DropTrigger(_) => DiffKind::Removed,
            _ => DiffKind::Changed,
        };
        d.entries.push(DiffEntry {
            kind,
            table: ch.table(),
            change: ch,
        });
    }
}

/// The script that creates the whole database `schema` + `objects` (read from a database of dialect
/// `source`) as a database of dialect `target`: the enum and domain types, the tables (the
/// referenced ones first) with their indexes and comments, then the views (the ones other views
/// read first) and the triggers.  Types of one dialect are written in the other's.
pub fn dump(target: Dialect, source: Dialect, schema: &Schema, objects: &Objects) -> Script {
    dump_defs(target, source, ddl::defs_of(schema), objects)
}

/// [`dump`] of tables that are definitions already (a saved model).
pub fn dump_defs(
    target: Dialect,
    source: Dialect,
    mut tables: Vec<TableDef>,
    objects: &Objects,
) -> Script {
    objects::apply_index_options(&mut tables, objects);
    let mut changes: Vec<Change> = tables
        .iter()
        .map(|t| {
            let mut t = ddl::convert_table(source, target, t).settled();
            // MySQL's schema is the database the dump was read from: the script is for another one.
            if target == Dialect::MySql {
                t.schema.clear();
                for f in &mut t.foreign_keys {
                    f.ref_schema.clear();
                }
            }
            Change::CreateTable(t)
        })
        .collect();
    changes.extend(
        ordered_views(&objects.views)
            .into_iter()
            .map(Change::CreateView),
    );
    changes.extend(objects.triggers.iter().cloned().map(Change::CreateTrigger));
    let mut script = ddl::script(target, &[], &changes);
    let mut types = Vec::new();
    if matches!(target, Dialect::Postgres | Dialect::DuckDb) {
        for t in &objects.types {
            let name = target.quote_ident(&t.name, false);
            types.push(if t.labels.is_empty() {
                if target == Dialect::Postgres {
                    format!("CREATE DOMAIN {name} AS {}", t.base)
                } else {
                    continue;
                }
            } else {
                format!(
                    "CREATE TYPE {name} AS ENUM ({})",
                    t.labels
                        .iter()
                        .map(|l| format!("'{}'", l.replace('\'', "''")))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            });
        }
    }
    types.append(&mut script.statements);
    script.statements = types;
    if source != target && (!objects.views.is_empty() || !objects.triggers.is_empty()) {
        script.risks.push(ddl::Risk { level: ddl::RiskLevel::Warning, text: format!("Views and triggers are written as {} has them: {} may not understand all of the text; read them before running the script.", source.name(), target.name()) });
    }
    script
}

/// Views in an order that creates the ones other views read first (a cycle keeps its order).
fn ordered_views(views: &[ddl::ViewDef]) -> Vec<ddl::ViewDef> {
    let words = |body: &str| -> Vec<String> {
        objects::normalize(body)
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let deps: Vec<Vec<usize>> = views
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let w = words(&v.body);
            views
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && w.contains(&o.name.to_ascii_lowercase()))
                .map(|(j, _)| j)
                .collect()
        })
        .collect();
    let mut done = vec![false; views.len()];
    let mut out = Vec::new();
    for _ in 0..views.len() {
        let mut progressed = false;
        for i in 0..views.len() {
            if !done[i] && deps[i].iter().all(|d| done[*d]) {
                done[i] = true;
                out.push(views[i].clone());
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    out.extend(
        (0..views.len())
            .filter(|i| !done[*i])
            .map(|i| views[i].clone()),
    );
    out
}

/// A migration: the script that makes the changes and the one that takes them back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Migration {
    pub up: Script,
    pub down: Script,
}

/// The migration of the entries `selected` (parallel to `diff.entries`) for a database of
/// dialect `d`.
pub fn migration(d: Dialect, diff: &SchemaDiff, selected: &[bool]) -> Migration {
    let picked: Vec<Change> = diff
        .entries
        .iter()
        .zip(selected.iter().chain(std::iter::repeat(&false)))
        .filter(|(_, on)| **on)
        .map(|(e, _)| e.change.clone())
        .collect();
    let mut m = migration_of_with(d, &diff.from, &picked, diff.from_triggers.as_deref());
    if diff.from_dialect != diff.to_dialect && picked.iter().any(Change::is_object) {
        let risk = ddl::Risk {
            level: ddl::RiskLevel::Warning,
            text: format!(
                "Views and triggers are written as {} has them: {} may not understand all of the text; read them before applying.",
                diff.to_dialect.name(),
                d.name()
            ),
        };
        m.up.risks.push(risk.clone());
        m.down.risks.push(risk);
    }
    m
}

/// The migration of `changes` made to a database that has the tables `base`: the script, and the
/// script that takes the changes back (the inverse changes in reverse order, written for the
/// tables as they are after the changes).
pub fn migration_of(d: Dialect, base: &[TableDef], changes: &[Change]) -> Migration {
    migration_of_with(d, base, changes, None)
}

/// [`migration_of`] that knows the database's triggers, so that a table rebuild writes them again
/// in the script and in its inverse (SQL-24).
pub fn migration_of_with(
    d: Dialect,
    base: &[TableDef],
    changes: &[Change],
    triggers: Option<&[ddl::TriggerDef]>,
) -> Migration {
    let up = ddl::script_with(d, base, changes, triggers);
    let after = ddl::apply_all(base, changes);
    let inverse: Vec<Change> = changes.iter().rev().map(Change::inverse).collect();
    // The triggers as they are after `up`: the base's, less the dropped ones, plus the new.
    let after_triggers: Option<Vec<ddl::TriggerDef>> = triggers.map(|all| {
        let mut v: Vec<ddl::TriggerDef> = all.to_vec();
        for c in changes {
            match c {
                Change::DropTrigger(x) => v.retain(|t| !t.name.eq_ignore_ascii_case(&x.name)),
                Change::CreateTrigger(x) => v.push(x.clone()),
                Change::ReplaceTrigger { from, to } => {
                    v.retain(|t| !t.name.eq_ignore_ascii_case(&from.name));
                    v.push(to.clone());
                }
                _ => {}
            }
        }
        v
    });
    let down = ddl::script_with(d, &after, &inverse, after_triggers.as_deref());
    Migration { up, down }
}

/// The migration of every difference.
pub fn full_migration(d: Dialect, diff: &SchemaDiff) -> Migration {
    migration(d, diff, &vec![true; diff.entries.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, TableInfo};

    fn col(name: &str, ty: &str, nullable: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: ty.into(),
            kind: FieldKind::Text,
            nullable,
            default: None,
            auto_increment: false,
        }
    }

    fn table(name: &str, cols: Vec<ColumnInfo>, pk: &[&str]) -> TableInfo {
        TableInfo {
            name: name.into(),
            columns: cols,
            primary_key: pk.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn two_schemas_differ_by_tables_columns_and_indexes() {
        let target = Schema {
            tables: vec![
                table(
                    "people",
                    vec![
                        col("id", "integer", false),
                        col("name", "text", true),
                        col("old", "text", true),
                    ],
                    &["id"],
                ),
                table("gone", vec![col("id", "integer", false)], &["id"]),
            ],
        };
        let source = Schema {
            tables: vec![
                table(
                    "people",
                    vec![
                        col("id", "integer", false),
                        col("name", "varchar(80)", false),
                        col("email", "text", true),
                    ],
                    &["id"],
                ),
                table("pets", vec![col("id", "integer", false)], &["id"]),
            ],
        };
        let d = diff(&target, Dialect::Postgres, &source, Dialect::Postgres);
        let text: Vec<String> = d
            .entries
            .iter()
            .map(|e| format!("{:?} {} {}", e.kind, e.table, e.text()))
            .collect();
        assert_eq!(
            text,
            [
                "Changed people Add column email text",
                "Changed people Change column name: type text to varchar(80), NOT NULL",
                "Changed people Drop column old",
                "Added pets Create table pets (1 columns)",
                "Removed gone Drop table gone",
            ]
        );
        assert_eq!(d.tables(), ["people", "pets", "gone"]);
    }

    #[test]
    fn spelling_differences_between_dialects_are_not_differences() {
        let sqlite = Schema {
            tables: vec![table(
                "t",
                vec![
                    col("id", "INTEGER", false),
                    col("at", "DATETIME", true),
                    col("name", "TEXT", true),
                ],
                &["id"],
            )],
        };
        let pg = Schema {
            tables: vec![table(
                "t",
                vec![
                    col("id", "integer", false),
                    col("at", "timestamp", true),
                    col("name", "text", true),
                ],
                &["id"],
            )],
        };
        assert!(
            diff(&pg, Dialect::Postgres, &sqlite, Dialect::Sqlite).is_empty(),
            "{:?}",
            diff(&pg, Dialect::Postgres, &sqlite, Dialect::Sqlite).entries
        );
        assert!(diff(&sqlite, Dialect::Sqlite, &pg, Dialect::Postgres).is_empty());
    }

    #[test]
    fn the_migration_has_a_way_back() {
        let target = Schema {
            tables: vec![table(
                "people",
                vec![col("id", "integer", false), col("name", "text", true)],
                &["id"],
            )],
        };
        let source = Schema {
            tables: vec![
                table(
                    "people",
                    vec![
                        col("id", "integer", false),
                        col("name", "text", true),
                        col("email", "text", true),
                    ],
                    &["id"],
                ),
                table("pets", vec![col("id", "integer", false)], &["id"]),
            ],
        };
        let d = diff(&target, Dialect::Postgres, &source, Dialect::Postgres);
        let m = full_migration(Dialect::Postgres, &d);
        assert!(
            m.up.statements[0].starts_with("CREATE TABLE pets"),
            "{:?}",
            m.up.statements
        );
        assert_eq!(
            m.up.statements[1],
            "ALTER TABLE people ADD COLUMN email text"
        );
        assert!(
            m.down.statements.contains(&"DROP TABLE pets".to_string()),
            "{:?}",
            m.down.statements
        );
        assert!(
            m.down
                .statements
                .contains(&"ALTER TABLE people DROP COLUMN email".to_string())
        );
        // Only the ticked entries.
        let only_column = migration(Dialect::Postgres, &d, &[true, false]);
        assert_eq!(
            only_column.up.statements,
            ["ALTER TABLE people ADD COLUMN email text"]
        );
    }

    #[test]
    fn views_and_triggers_migrate_around_the_tables() {
        use super::super::objects::{Probe, read};
        let obj = |views: &[(&str, &str)], trg: &[(&str, &str, &str)]| {
            let mut o = Objects::default();
            read(
                Dialect::Sqlite,
                Probe::Views,
                &views
                    .iter()
                    .map(|(n, b)| vec![String::new(), n.to_string(), b.to_string(), "view".into()])
                    .collect::<Vec<_>>(),
                &mut o,
            );
            read(
                Dialect::Sqlite,
                Probe::Triggers,
                &trg.iter()
                    .map(|(n, t, s)| {
                        vec![String::new(), n.to_string(), t.to_string(), s.to_string()]
                    })
                    .collect::<Vec<_>>(),
                &mut o,
            );
            o
        };
        let target = Schema {
            tables: vec![table(
                "people",
                vec![col("id", "integer", false), col("name", "text", true)],
                &["id"],
            )],
        };
        let source = Schema {
            tables: vec![table(
                "people",
                vec![
                    col("id", "integer", false),
                    col("name", "text", true),
                    col("email", "text", true),
                ],
                &["id"],
            )],
        };
        let t_obj = obj(
            &[
                (
                    "v_people",
                    "CREATE VIEW v_people AS SELECT id, name FROM people",
                ),
                ("v_old", "CREATE VIEW v_old AS SELECT 1"),
            ],
            &[],
        );
        let s_obj = obj(
            &[(
                "v_people",
                "CREATE VIEW v_people AS SELECT id, name, email FROM people",
            )],
            &[(
                "trg_people",
                "people",
                "CREATE TRIGGER trg_people AFTER INSERT ON people BEGIN SELECT 1; END",
            )],
        );
        let d = diff_with_objects(
            &target,
            Dialect::Sqlite,
            &t_obj,
            &source,
            Dialect::Sqlite,
            &s_obj,
        );
        let text: Vec<String> = d
            .entries
            .iter()
            .map(|e| format!("{:?} {}", e.kind, e.text()))
            .collect();
        assert_eq!(
            text,
            [
                "Changed Add column email text",
                "Changed Change the query of view v_people",
                "Removed Drop view v_old",
                "Added Create trigger trg_people on people"
            ]
        );
        let m = full_migration(Dialect::Sqlite, &d);
        let up = &m.up.statements;
        // Views that go or change are dropped before the table changes, the new ones come after.
        let pos = |needle: &str| {
            up.iter()
                .position(|s| s.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in {up:?}"))
        };
        assert!(pos("DROP VIEW v_old") < pos("ADD COLUMN email"), "{up:?}");
        assert!(
            pos("DROP VIEW v_people") < pos("ADD COLUMN email"),
            "{up:?}"
        );
        assert!(
            pos("ADD COLUMN email") < pos("CREATE VIEW v_people AS SELECT id, name, email"),
            "{up:?}"
        );
        assert!(
            pos("ADD COLUMN email") < pos("CREATE TRIGGER trg_people"),
            "{up:?}"
        );
        assert!(
            m.up.risks
                .iter()
                .any(|r| r.text.contains("Dropping view v_old"))
        );
        // And the way back.
        let down = &m.down.statements;
        assert!(
            down.iter().any(|s| s == "DROP TRIGGER trg_people"),
            "{down:?}"
        );
        assert!(
            down.iter().any(|s| s == "CREATE VIEW v_old AS SELECT 1"),
            "{down:?}"
        );
        // Dialects that differ warn that the text is carried over as it is.
        let d2 = diff_with_objects(
            &target,
            Dialect::Postgres,
            &t_obj,
            &source,
            Dialect::Sqlite,
            &s_obj,
        );
        assert!(
            full_migration(Dialect::Postgres, &d2)
                .up
                .risks
                .iter()
                .any(|r| r
                    .text
                    .contains("Views and triggers are written as SQLite has them"))
        );
        // PostgreSQL replaces a view in place.
        let pg = migration(Dialect::Postgres, &d, &[false, true, false, false]);
        assert_eq!(
            pg.up.statements,
            ["CREATE OR REPLACE VIEW v_people AS SELECT id, name, email FROM people"]
        );
    }

    #[test]
    fn the_whole_database_dumps_in_dependency_order() {
        use super::super::objects::{Probe, read};
        let mut parent = table("customers", vec![col("id", "integer", false)], &["id"]);
        let mut child = table(
            "orders",
            vec![
                col("id", "integer", false),
                col("customer_id", "integer", true),
            ],
            &["id"],
        );
        child.foreign_keys.push(ccl::db::schema::ForeignKey {
            columns: vec!["customer_id".into()],
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        });
        parent.indexes.push(ccl::db::schema::IndexInfo {
            name: "ix_c".into(),
            columns: vec!["id".into()],
            unique: false,
            primary: false,
        });
        // The child comes first in the schema.
        let schema = Schema {
            tables: vec![child, parent],
        };
        let mut o = Objects::default();
        read(
            Dialect::Postgres,
            Probe::Views,
            &[
                vec![
                    "public".into(),
                    "v_top".into(),
                    "SELECT * FROM v_base".into(),
                    "view".into(),
                ],
                vec![
                    "public".into(),
                    "v_base".into(),
                    "SELECT id FROM orders".into(),
                    "view".into(),
                ],
            ],
            &mut o,
        );
        read(
            Dialect::Postgres,
            Probe::Types,
            &[vec![
                "public".into(),
                "mood".into(),
                "e".into(),
                "sad,ok".into(),
            ]],
            &mut o,
        );
        let s = dump(Dialect::Postgres, Dialect::Postgres, &schema, &o);
        let at = |needle: &str| {
            s.statements
                .iter()
                .position(|x| x.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in {:?}", s.statements))
        };
        assert_eq!(s.statements[0], "CREATE TYPE mood AS ENUM ('sad', 'ok')");
        assert!(at("CREATE TABLE customers") < at("CREATE TABLE orders"));
        assert!(at("CREATE TABLE orders") < at("CREATE VIEW v_base"));
        assert!(at("CREATE VIEW v_base") < at("CREATE VIEW v_top"));
        assert!(at("CREATE INDEX ix_c ON customers") > at("CREATE TABLE customers"));
        assert!(
            s.risks
                .iter()
                .all(|r| !r.text.contains("Views and triggers are written"))
        );
        // Into another dialect: types converted, the objects carried with a warning.
        let m = dump(Dialect::MySql, Dialect::Postgres, &schema, &o);
        assert!(m.statements.iter().all(|x| !x.contains("CREATE TYPE")));
        assert!(m.risks.iter().any(|r| {
            r.text
                .contains("Views and triggers are written as PostgreSQL has them")
        }));
    }

    #[test]
    fn a_model_of_definitions_diffs_with_its_checks_and_indexes_and_migrates_both_ways() {
        let mut model = ddl::TableDef::new("people");
        model.columns = vec![
            ddl::ColumnDef::new("id", "integer"),
            ddl::ColumnDef::new("email", "text"),
        ];
        model.columns[0].nullable = false;
        model.primary_key = vec!["id".into()];
        model.indexes = vec![ddl::IndexDef {
            name: "ix_email".into(),
            columns: vec!["email".into()],
            unique: true,
            ..Default::default()
        }];
        model.checks = vec![ddl::CheckDef {
            name: "ck_email".into(),
            expr: "length(email) > 3".into(),
        }];
        let live = Schema {
            tables: vec![table("people", vec![col("id", "integer", false)], &["id"])],
        };
        let d = diff_defs(
            ddl::defs_of(&live),
            Dialect::Postgres,
            &Objects::default(),
            vec![model],
            Dialect::Postgres,
            &Objects::default(),
        );
        let text: Vec<String> = d.entries.iter().map(|e| e.text()).collect();
        assert!(
            text.iter().any(|t| t.starts_with("Add column email")),
            "{text:?}"
        );
        assert!(text.iter().any(|t| t.contains("ix_email")), "{text:?}");
        assert!(
            text.iter().any(|t| t.contains("length(email) > 3")),
            "{text:?}"
        );
        let m = full_migration(Dialect::Postgres, &d);
        let up = m.up.statements.join("\n");
        assert!(
            up.contains("ADD COLUMN email text")
                && up.contains("CREATE UNIQUE INDEX ix_email")
                && up.contains("ck_email"),
            "{up}"
        );
        // The way back drops what the way forward added, in the opposite order.
        let down = &m.down.statements;
        let pos = |needle: &str| {
            down.iter()
                .position(|s| s.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in {down:?}"))
        };
        assert!(
            pos("ck_email") < pos("DROP COLUMN email")
                && pos("DROP INDEX ix_email") < pos("DROP COLUMN email"),
            "{down:?}"
        );
        // migration_of is the same script from the changes.
        let again = migration_of(
            Dialect::Postgres,
            &d.from,
            &d.entries
                .iter()
                .map(|e| e.change.clone())
                .collect::<Vec<_>>(),
        );
        assert_eq!(again, m);
    }

    #[test]
    fn a_dump_of_circular_tables_adds_the_keys_after_the_tables() {
        let mut a = table(
            "a",
            vec![col("id", "integer", false), col("b_id", "integer", true)],
            &["id"],
        );
        let mut b = table(
            "b",
            vec![col("id", "integer", false), col("a_id", "integer", true)],
            &["id"],
        );
        a.foreign_keys.push(ccl::db::schema::ForeignKey {
            columns: vec!["b_id".into()],
            ref_table: "b".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        });
        b.foreign_keys.push(ccl::db::schema::ForeignKey {
            columns: vec!["a_id".into()],
            ref_table: "a".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        });
        let s = dump(
            Dialect::Postgres,
            Dialect::Postgres,
            &Schema { tables: vec![a, b] },
            &Objects::default(),
        );
        let last_create = s
            .statements
            .iter()
            .rposition(|x| x.starts_with("CREATE TABLE"))
            .unwrap();
        let alter = s
            .statements
            .iter()
            .position(|x| x.starts_with("ALTER TABLE") && x.contains("FOREIGN KEY"))
            .unwrap_or_else(|| panic!("{:?}", s.statements));
        assert!(alter > last_create, "{:?}", s.statements);
    }

    #[test]
    fn views_are_listed_by_name() {
        let mut a = Schema::default();
        a.tables.push(TableInfo {
            name: "v_old".into(),
            kind: TableKind::View,
            ..Default::default()
        });
        let mut b = Schema::default();
        b.tables.push(TableInfo {
            name: "v_new".into(),
            kind: TableKind::View,
            ..Default::default()
        });
        let d = diff(&a, Dialect::Sqlite, &b, Dialect::Sqlite);
        assert_eq!(
            (d.views_missing, d.views_extra),
            (vec!["v_new".to_string()], vec!["v_old".to_string()])
        );
    }

    #[test]
    fn a_sqlite_rebuild_writes_the_triggers_again() {
        // SQL-24
        use super::super::objects::{Probe, read};
        let target = Schema {
            tables: vec![table(
                "people",
                vec![
                    col("id", "integer", false),
                    col("name", "text", true),
                    col("old", "text", true),
                ],
                &["id"],
            )],
        };
        let source = Schema {
            tables: vec![table(
                "people",
                vec![col("id", "integer", false), col("name", "text", true)],
                &["id"],
            )],
        };
        let trigger = "CREATE TRIGGER trg_people AFTER INSERT ON people BEGIN SELECT 1; END";
        let obj = |trg: &[(&str, &str, &str)]| {
            let mut o = Objects::default();
            read(
                Dialect::Sqlite,
                Probe::Triggers,
                &trg.iter()
                    .map(|(n, t, s)| {
                        vec![String::new(), n.to_string(), t.to_string(), s.to_string()]
                    })
                    .collect::<Vec<_>>(),
                &mut o,
            );
            o
        };
        let t_obj = obj(&[("trg_people", "people", trigger)]);
        let s_obj = obj(&[("trg_people", "people", trigger)]);
        let d = diff_with_objects(
            &target,
            Dialect::Sqlite,
            &t_obj,
            &source,
            Dialect::Sqlite,
            &s_obj,
        );
        let m = full_migration(Dialect::Sqlite, &d);
        let up = &m.up.statements;
        let drop = up
            .iter()
            .position(|s| s.starts_with("DROP TABLE"))
            .expect("a rebuild");
        let create = up
            .iter()
            .position(|s| s.starts_with("CREATE TRIGGER"))
            .expect("the trigger again");
        assert!(drop < create, "{up:?}");
        assert!(
            m.up.risks
                .iter()
                .any(|r| r.text.contains("trg_people") && r.text.contains("created again")),
            "{:?}",
            m.up.risks
        );
        // Without the objects the triggers are not known: the risk says to create them by hand.
        let plain = diff(&target, Dialect::Sqlite, &source, Dialect::Sqlite);
        let m = full_migration(Dialect::Sqlite, &plain);
        assert!(
            m.up.statements
                .iter()
                .all(|s| !s.starts_with("CREATE TRIGGER"))
        );
        assert!(
            m.up.risks
                .iter()
                .any(|r| r.text.contains("create them again afterwards"))
        );
    }

    #[test]
    fn tables_of_two_schemas_with_one_name_are_matched_by_schema() {
        // SQL-23
        let in_schema = |schema: &str, name: &str, cols: Vec<ColumnInfo>| TableInfo {
            schema: schema.into(),
            ..table(name, cols, &["id"])
        };
        let target = Schema {
            tables: vec![
                in_schema("public", "log", vec![col("id", "integer", false)]),
                in_schema(
                    "audit",
                    "log",
                    vec![col("id", "integer", false), col("extra", "text", true)],
                ),
            ],
        };
        let source = Schema {
            tables: vec![
                in_schema("public", "log", vec![col("id", "integer", false)]),
                in_schema("audit", "log", vec![col("id", "integer", false)]),
            ],
        };
        let d = diff(&target, Dialect::Postgres, &source, Dialect::Postgres);
        let text: Vec<String> = d
            .entries
            .iter()
            .map(|e| format!("{} {}", e.table, e.text()))
            .collect();
        assert_eq!(
            text,
            ["audit.log Drop column extra"],
            "only audit.log differs: {text:?}"
        );
        // One schema each side keeps matching by bare name (MySQL database against `public`).
        let my = Schema {
            tables: vec![in_schema("shop", "log", vec![col("id", "integer", false)])],
        };
        let pg = Schema {
            tables: vec![in_schema(
                "public",
                "log",
                vec![col("id", "integer", false)],
            )],
        };
        assert!(
            diff(&my, Dialect::MySql, &pg, Dialect::Postgres)
                .entries
                .is_empty()
        );
    }
}
