//! Migrations as versioned files: the `up` and `down` scripts of a [`Migration`] written as
//! timestamped `.sql` pairs, as Flyway's `V<version>__<name>.sql` / `U<version>__<name>.sql`, or as
//! one Liquibase "formatted SQL" changelog, with the warnings of the script at the top of each
//! file.  Pure text: nothing here touches a database or the disk.
//!
//! A migration that is applied from a file runs in one transaction where the database can
//! (see [`ddl::transactional_ddl`]); MySQL commits each DDL statement at once, and the header says so.

use super::ddl::{self, RiskLevel, Script};
use super::dialect::Dialect;
use super::schemadiff::Migration;

/// How the files are named and laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// `20261026120000_add_email.up.sql` and `.down.sql` (golang-migrate, dbmate-like pairs).
    Timestamp,
    /// `V20261026120000__add_email.sql` and `U20261026120000__add_email.sql` (Flyway).
    Flyway,
    /// One `20261026120000_add_email.sql` changelog in Liquibase's formatted SQL.
    Liquibase,
}

impl Naming {
    pub const ALL: [Naming; 3] = [Naming::Timestamp, Naming::Flyway, Naming::Liquibase];

    pub fn label(self) -> &'static str {
        match self {
            Naming::Timestamp => "Timestamped up/down pair",
            Naming::Flyway => "Flyway (V / U files)",
            Naming::Liquibase => "Liquibase formatted SQL",
        }
    }

    pub fn from_label(s: &str) -> Naming {
        Naming::ALL
            .into_iter()
            .find(|n| n.label() == s)
            .unwrap_or(Naming::Timestamp)
    }
}

/// A file to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationFile {
    pub name: String,
    pub text: String,
}

/// `desc` as a file name part: lower case words joined by `_`, at most 60 characters.
pub fn slug(desc: &str) -> String {
    let mut out = String::new();
    for c in desc.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out: String = out.trim_end_matches('_').chars().take(60).collect();
    let out = out.trim_end_matches('_').to_string();
    if out.is_empty() {
        "migration".into()
    } else {
        out
    }
}

/// `YYYYMMDDHHMMSS` (UTC) of Unix time `secs`.
pub fn timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}{:02}{:02}{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The timestamp of now.
pub fn now_timestamp() -> String {
    timestamp(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

/// What to read before a migration runs: its risks, and what the way back cannot restore.
pub fn warnings(d: Dialect, m: &Migration) -> Vec<String> {
    let tag = |l: RiskLevel| match l {
        RiskLevel::Danger => "DANGER",
        RiskLevel::Warning => "Warning",
        RiskLevel::Info => "Note",
    };
    let mut out: Vec<String> =
        m.up.risks
            .iter()
            .map(|r| format!("{}: {}", tag(r.level), r.text))
            .collect();
    for r in m.up.risks.iter().filter(|r| r.level == RiskLevel::Danger) {
        out.push(format!("DANGER (down): the down script makes the structure again but cannot bring back the data. {}", r.text));
    }
    for r in &m.down.risks {
        let line = format!("{} (down): {}", tag(r.level), r.text);
        if !out.iter().any(|o| o.ends_with(&r.text)) {
            out.push(line);
        }
    }
    if m.down.statements.is_empty() && !m.up.statements.is_empty() {
        out.push("Warning (down): this migration has no way back.".into());
    }
    if !ddl::transactional_ddl(d) && !m.up.statements.is_empty() {
        out.push(format!("Warning: {} commits each DDL statement at once; a failure half-way leaves the earlier statements in place. Run the down script to undo them.", d.name()));
    }
    out
}

/// Whether applying the migration loses data.
pub fn destructive(m: &Migration) -> bool {
    m.up.dangerous()
}

fn comment_lines(prefix: &str, text: &str) -> String {
    text.lines().map(|l| format!("{prefix}{l}\n")).collect()
}

fn header(
    d: Dialect,
    version: &str,
    description: &str,
    direction: &str,
    warns: &[String],
) -> String {
    let mut s = format!(
        "-- {description} ({direction})\n-- Version: {version}\n-- Dialect: {}\n-- Generated by Final Forge\n",
        d.name()
    );
    for w in warns {
        s.push_str(&comment_lines("-- ", w));
    }
    s
}

/// The script's statements as text: the pragmas that must run outside a transaction around it, and
/// `BEGIN` / `COMMIT` around the rest when `wrap` and the database has transactional DDL.
fn body(d: Dialect, script: &Script, wrap: bool) -> String {
    if script.statements.is_empty() {
        return "-- Nothing to do.\n".into();
    }
    let (before, rest): (Vec<&String>, Vec<&String>) = script
        .statements
        .iter()
        .partition(|s| ddl::is_pragma(s) && s.to_ascii_uppercase().contains("=OFF"));
    let (after, inside): (Vec<&String>, Vec<&String>) =
        rest.into_iter().partition(|s| ddl::is_pragma(s));
    let tx = wrap && ddl::transactional_ddl(d);
    let mut out = String::new();
    for s in before {
        out.push_str(&format!("{s};\n"));
    }
    if tx {
        out.push_str(if d == Dialect::Sqlite {
            "BEGIN TRANSACTION;\n"
        } else {
            "BEGIN;\n"
        });
    }
    for s in inside {
        out.push_str(&format!("{s};\n"));
    }
    if tx {
        out.push_str("COMMIT;\n");
    }
    for s in after {
        out.push_str(&format!("{s};\n"));
    }
    out
}

fn has_inner_semicolon(stmt: &str) -> bool {
    stmt.trim().trim_end_matches(';').contains(';')
}

/// A Liquibase changelog: one changeset for the plain statements, one of their own for those with
/// a `;` inside (trigger bodies), the whole down script as the rollback.
fn liquibase(
    d: Dialect,
    version: &str,
    description: &str,
    author: &str,
    m: &Migration,
    warns: &[String],
) -> String {
    let id = format!("{version}-{}", slug(description));
    let mut out = String::from("--liquibase formatted sql\n\n");
    out.push_str(&comment_lines(
        "-- ",
        &header(d, version, description, "changelog", warns).replace("-- ", ""),
    ));
    out.push('\n');
    let mut groups: Vec<(bool, Vec<&String>)> = Vec::new();
    for s in &m.up.statements {
        let single = has_inner_semicolon(s);
        match groups.last_mut() {
            Some((g_single, items)) if !single && !*g_single => items.push(s),
            _ => groups.push((single, vec![s])),
        }
    }
    if groups.is_empty() {
        groups.push((false, Vec::new()));
    }
    let n = groups.len();
    for (i, (single, items)) in groups.iter().enumerate() {
        let cid = if n == 1 {
            id.clone()
        } else {
            format!("{id}-{}", i + 1)
        };
        let opts = if *single {
            "splitStatements:false"
        } else {
            "splitStatements:true endDelimiter:;"
        };
        out.push_str(&format!("--changeset {author}:{cid} {opts}\n"));
        if items.is_empty() {
            out.push_str("SELECT 1;\n");
        }
        for s in items {
            out.push_str(&format!("{s};\n"));
        }
        // Rollbacks run in reverse order: the first changeset undoes the whole migration, the others have nothing left to do.
        if i == 0 && !m.down.statements.is_empty() {
            for s in &m.down.statements {
                for line in format!("{s};").lines() {
                    out.push_str(&format!("--rollback {line}\n"));
                }
            }
        } else {
            out.push_str("--rollback not required\n");
        }
        out.push('\n');
    }
    out
}

/// The files of migration `description` with version `version` (a [`timestamp`] or a number) for a
/// database of dialect `d`.
pub fn files(
    d: Dialect,
    naming: Naming,
    version: &str,
    description: &str,
    author: &str,
    m: &Migration,
) -> Vec<MigrationFile> {
    let s = slug(description);
    let warns = warnings(d, m);
    // SQL-35: a line break in the description would leave the header comment; an author with a
    // space or `:` would change the Liquibase changeset identity.
    let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
    let description = description.as_str();
    let author: String = author
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '@') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let author = if author.is_empty() {
        "final-forge"
    } else {
        author.as_str()
    };
    match naming {
        Naming::Timestamp => {
            let mut out = vec![MigrationFile {
                name: format!("{version}_{s}.up.sql"),
                text: format!(
                    "{}\n{}",
                    header(d, version, description, "up", &warns),
                    body(d, &m.up, true)
                ),
            }];
            if !m.down.statements.is_empty() {
                out.push(MigrationFile {
                    name: format!("{version}_{s}.down.sql"),
                    text: format!(
                        "{}\n{}",
                        header(d, version, description, "down", &warns),
                        body(d, &m.down, true)
                    ),
                });
            }
            out
        }
        Naming::Flyway => {
            // Flyway wraps a migration in a transaction itself where the database allows it.
            let mut out = vec![MigrationFile {
                name: format!("V{version}__{s}.sql"),
                text: format!(
                    "{}\n{}",
                    header(d, version, description, "up", &warns),
                    body(d, &m.up, false)
                ),
            }];
            if !m.down.statements.is_empty() {
                out.push(MigrationFile {
                    name: format!("U{version}__{s}.sql"),
                    text: format!(
                        "{}\n{}",
                        header(d, version, description, "undo", &warns),
                        body(d, &m.down, false)
                    ),
                });
            }
            out
        }
        Naming::Liquibase => vec![MigrationFile {
            name: format!("{version}_{s}.sql"),
            text: liquibase(d, version, description, author, m, &warns),
        }],
    }
}

/// Writes `files` into `dir` (made when missing); a file that exists is not overwritten.  The paths written.
pub fn write(
    dir: &std::path::Path,
    files: &[MigrationFile],
) -> Result<Vec<std::path::PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for f in files {
        if dir.join(&f.name).exists() {
            return Err(format!(
                "{} exists already: nothing was written.",
                dir.join(&f.name).display()
            ));
        }
    }
    let mut out = Vec::new();
    for f in files {
        let p = dir.join(&f.name);
        std::fs::write(&p, &f.text).map_err(|e| format!("{}: {e}", p.display()))?;
        out.push(p);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::schemadiff;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, Schema, TableInfo};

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

    fn table(name: &str, cols: Vec<ColumnInfo>) -> TableInfo {
        TableInfo {
            name: name.into(),
            columns: cols,
            primary_key: vec!["id".into()],
            ..Default::default()
        }
    }

    #[test]
    fn a_multi_line_description_stays_in_the_comment() {
        // SQL-35
        let m = sample(Dialect::Postgres);
        let desc = "line one\nDROP TABLE x;";
        let f = files(Dialect::Postgres, Naming::Timestamp, "1", desc, "", &m);
        let head: Vec<&str> = f[0].text.lines().take(4).collect();
        assert!(head.iter().all(|l| l.starts_with("--")), "{head:?}");
        let l = files(Dialect::Postgres, Naming::Liquibase, "1", desc, "a b:c", &m);
        assert!(l[0].text.contains("--changeset a_b_c:"), "{}", l[0].text);
        assert!(
            l[0].text.lines().all(|x| !x.starts_with("DROP TABLE x")),
            "{}",
            l[0].text
        );
    }

    fn sample(d: Dialect) -> Migration {
        let target = Schema {
            tables: vec![
                table(
                    "people",
                    vec![col("id", "integer", false), col("old", "text", true)],
                ),
                table("gone", vec![col("id", "integer", false)]),
            ],
        };
        let source = Schema {
            tables: vec![table(
                "people",
                vec![col("id", "integer", false), col("email", "text", true)],
            )],
        };
        schemadiff::full_migration(d, &schemadiff::diff(&target, d, &source, d))
    }

    #[test]
    fn names_and_versions() {
        assert_eq!(slug("Add e-mail  column!"), "add_e_mail_column");
        assert_eq!(slug("  "), "migration");
        assert_eq!(slug(&"x".repeat(100)).len(), 60);
        assert_eq!(timestamp(0), "19700101000000");
        assert_eq!(timestamp(1_800_000_000), "20270115080000");
        assert_eq!(timestamp(951_782_400 + 86_399), "20000229235959");
        assert_eq!(now_timestamp().len(), 14);
    }

    #[test]
    fn a_timestamped_pair_wraps_both_scripts_in_a_transaction() {
        let m = sample(Dialect::Postgres);
        let f = files(
            Dialect::Postgres,
            Naming::Timestamp,
            "20261026120000",
            "Drop old things",
            "me",
            &m,
        );
        assert_eq!(
            f.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
            [
                "20261026120000_drop_old_things.up.sql",
                "20261026120000_drop_old_things.down.sql"
            ]
        );
        let up = &f[0].text;
        assert!(up.contains("-- DANGER: Dropping gone deletes"), "{up}");
        assert!(up.contains("-- DANGER (down): the down script"), "{up}");
        let begin = up.find("BEGIN;\n").unwrap();
        let commit = up.find("COMMIT;\n").unwrap();
        assert!(
            begin < up.find("DROP TABLE gone;").unwrap()
                && up.find("DROP TABLE gone;").unwrap() < commit
        );
        assert!(f[1].text.contains("CREATE TABLE gone"), "{}", f[1].text);
        assert!(destructive(&m));
    }

    #[test]
    fn flyway_and_liquibase_layouts() {
        let m = sample(Dialect::Postgres);
        let f = files(
            Dialect::Postgres,
            Naming::Flyway,
            "7",
            "Drop old things",
            "",
            &m,
        );
        assert_eq!(f[0].name, "V7__drop_old_things.sql");
        assert_eq!(f[1].name, "U7__drop_old_things.sql");
        assert!(
            !f[0].text.contains("BEGIN;"),
            "Flyway opens its own transaction"
        );
        let l = files(
            Dialect::Postgres,
            Naming::Liquibase,
            "20261026120000",
            "Drop old things",
            "ana",
            &m,
        );
        assert_eq!(l.len(), 1);
        let t = &l[0].text;
        assert!(t.starts_with("--liquibase formatted sql\n"), "{t}");
        assert!(
            t.contains(
                "--changeset ana:20261026120000-drop_old_things splitStatements:true endDelimiter:;"
            ),
            "{t}"
        );
        assert!(t.contains("--rollback CREATE TABLE gone"), "{t}");
        assert_eq!(Naming::from_label(Naming::Flyway.label()), Naming::Flyway);
    }

    #[test]
    fn mysql_says_it_commits_as_it_goes_and_sqlite_pragmas_stay_outside() {
        let m = sample(Dialect::MySql);
        let f = files(Dialect::MySql, Naming::Timestamp, "1", "x", "", &m);
        assert!(f[0].text.contains("commits each DDL statement at once"));
        assert!(!f[0].text.contains("BEGIN;"));
        let s = Migration {
            up: Script {
                statements: vec![
                    "PRAGMA foreign_keys=OFF".into(),
                    "CREATE TABLE a (id integer)".into(),
                    "PRAGMA foreign_keys=ON".into(),
                ],
                risks: vec![],
            },
            down: Script::default(),
        };
        let f = files(Dialect::Sqlite, Naming::Timestamp, "1", "x", "", &s);
        let t = &f[0].text;
        assert_eq!(f.len(), 1, "no down file without a way back");
        assert!(t.contains("no way back"));
        assert!(
            t.find("PRAGMA foreign_keys=OFF;").unwrap() < t.find("BEGIN TRANSACTION;").unwrap()
        );
        assert!(t.find("COMMIT;").unwrap() < t.find("PRAGMA foreign_keys=ON;").unwrap());
    }

    #[test]
    fn trigger_bodies_get_their_own_changeset() {
        let m = Migration {
            up: Script {
                statements: vec![
                    "CREATE TABLE a (id integer)".into(),
                    "CREATE TRIGGER t AFTER INSERT ON a BEGIN SELECT 1; END".into(),
                    "CREATE TABLE b (id integer)".into(),
                ],
                risks: vec![],
            },
            down: Script {
                statements: vec!["DROP TABLE b".into()],
                risks: vec![],
            },
        };
        let t = &files(Dialect::Sqlite, Naming::Liquibase, "1", "x", "a", &m)[0].text;
        assert_eq!(t.matches("--changeset").count(), 3, "{t}");
        assert!(t.contains("splitStatements:false"));
        assert_eq!(t.matches("--rollback not required").count(), 2);
    }

    #[test]
    fn existing_files_are_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("rs-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = vec![MigrationFile {
            name: "a.sql".into(),
            text: "x".into(),
        }];
        assert_eq!(write(&dir, &f).unwrap().len(), 1);
        assert!(write(&dir, &f).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
