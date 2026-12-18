//! Table design and schema tools for the Database Explorer: design a table, make a new one,
//! compare two schemas, edit the schema as a diagram, document it.  Everything that writes to
//! a database goes through [`script::preview`]: the script is shown first, risky ones ask
//! twice, and a failed script is rolled back where the database can.  The scripts themselves
//! are made by `crate::sqltools::ddl` and `schemadiff`.

pub mod compare;
pub mod copy;
pub mod diagram;
pub mod script;
pub mod table;
pub mod ui;

use std::path::PathBuf;

pub use super::dbexplorer::{DbExplorerFeature, DbItem};
use super::*;
use crate::designer::dbmodule::ConnectionSpec;
use crate::sqltools::ddl::{self, TableDef};
use crate::sqltools::objects::{self, Objects};
use ccl::db::schema::Schema;

pub const DESIGN_TABLE: &str = "DbDesigner.DesignTable";
pub const NEW_TABLE: &str = "DbDesigner.NewTable";
pub const COMPARE: &str = "DbDesigner.CompareSchemas";
pub const DIAGRAM: &str = "DbDesigner.SchemaDiagram";
pub const DOCUMENT: &str = "DbDesigner.DocumentSchema";
pub const SNAPSHOT: &str = "DbDesigner.SaveSnapshot";
pub const NEW_DIAGRAM: &str = "DbDesigner.NewSchemaDiagram";
pub const SCRIPT_DB: &str = "DbDesigner.ScriptDatabase";
pub const COPY_TABLE: &str = "DbDesigner.CopyTable";

#[derive(Default)]
pub struct DbDesignerFeature;

/// A connection of the Database Explorer with what its database holds.
#[derive(Clone)]
pub struct Target {
    pub name: String,
    pub spec: ConnectionSpec,
    pub schema: Schema,
    /// What the schema reader leaves out: the definitions of views and triggers, enum and domain
    /// types, the `CREATE INDEX` text of the indexes.
    pub objects: Objects,
    /// The definition is marked read-only: no script is applied to it (DB-07).
    pub read_only: bool,
}

/// Reads the views, triggers, types and index definitions of the database `spec` names, one
/// catalog query each; a query the database does not understand gives nothing.
pub fn read_objects(app: &mut App, spec: &ConnectionSpec) -> Objects {
    let d = script::dialect_of(spec.engine);
    let mut out = Objects::default();
    let Ok(conn) = crate::sqlrun::run::connect(app, spec, false) else {
        return out;
    };
    for (probe, sql) in objects::probes(d) {
        if let Ok(crate::sqlrun::run::Outcome::Rows(rs)) =
            crate::sqlrun::run::run_statement(app, conn, spec.engine, sql, 100_000, 0)
        {
            let rows: Vec<Vec<String>> = rs
                .rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| {
                            if c.null {
                                String::new()
                            } else {
                                c.text.clone()
                            }
                        })
                        .collect()
                })
                .collect();
            objects::read(d, probe, &rows, &mut out);
        }
    }
    crate::sqlrun::run::disconnect(app, conn);
    out
}

impl IdeFeature for DbDesignerFeature {
    fn id(&self) -> &'static str {
        "dbdesigner"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(DESIGN_TABLE, "Database: Design the Selected Table..."),
            CommandSpec::new(
                NEW_TABLE,
                "Database: New Table in the Selected Connection...",
            ),
            CommandSpec::new(COMPARE, "Database: Compare Schemas..."),
            CommandSpec::new(
                DIAGRAM,
                "Database: Edit the Schema Diagram of the Selected Connection...",
            ),
            CommandSpec::new(
                DOCUMENT,
                "Database: Document the Schema of the Selected Connection (Markdown)...",
            ),
            CommandSpec::new(
                NEW_DIAGRAM,
                "Database: New Schema Diagram (Design a Schema, Get Its Script)...",
            ),
            CommandSpec::new(
                SNAPSHOT,
                "Database: Save a Snapshot of the Selected Connection's Schema...",
            ),
            CommandSpec::new(
                SCRIPT_DB,
                "Database: Create Script of the Selected Connection's Database (for Any Dialect)...",
            ),
            CommandSpec::new(
                COPY_TABLE,
                "Database: Copy the Selected Table to Another Connection...",
            ),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        if id == NEW_DIAGRAM {
            let me = ide.component_id();
            app.defer_until_back(me, move |app| {
                diagram::run_subject(
                    app,
                    me,
                    diagram::Subject::blank(crate::sqltools::dialect::Dialect::Postgres),
                )
            });
            return;
        }
        let selected = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, app| f.selected_item(app))
            .flatten();
        let Some(item) = selected else {
            if id != COMPARE {
                ide.set_status(
                    app,
                    "Select a connection or a table in the Database Explorer first.",
                );
                return;
            }
            self.compare(ide, app, None);
            return;
        };
        let conn = item.connection().to_string();
        match id {
            DESIGN_TABLE => match &item {
                DbItem::Table(_, t) | DbItem::Column(_, t, _) | DbItem::ForeignKey(_, t, _) => {
                    self.design(ide, app, &conn, Some(t))
                }
                DbItem::Connection(_) => {
                    ide.set_status(app, "Select a table to design, or use New Table.")
                }
            },
            NEW_TABLE => self.design(ide, app, &conn, None),
            COMPARE => self.compare(ide, app, Some(&conn)),
            DIAGRAM => {
                let table = match &item {
                    DbItem::Table(_, t) | DbItem::Column(_, t, _) | DbItem::ForeignKey(_, t, _) => {
                        Some(t.as_str())
                    }
                    DbItem::Connection(_) => None,
                };
                self.diagram(ide, app, &conn, table)
            }
            DOCUMENT => self.document(ide, app, &conn),
            SNAPSHOT => self.snapshot(ide, app, &conn),
            SCRIPT_DB => self.script_database(ide, app, &conn),
            COPY_TABLE => match &item {
                DbItem::Table(_, t) | DbItem::Column(_, t, _) | DbItem::ForeignKey(_, t, _) => {
                    self.copy_table(ide, app, &conn, t)
                }
                DbItem::Connection(_) => ide.set_status(app, "Select the table to copy."),
            },
            _ => {}
        }
    }
}

/// The user's data folder for scripts and documents written by these tools.
pub(super) fn out_dir() -> PathBuf {
    forge_core::tempdirs::private_subdir("Schema")
}

impl DbDesignerFeature {
    /// The connection `name` of the explorer, its spec and its schema (read when needed).
    pub fn target(&self, ide: &mut Ide, app: &mut App, name: &str) -> Result<Target, String> {
        ide.with_feature::<DbExplorerFeature, _>(app, |f, ide, app| {
            let def = f.definition(name);
            let read_only = def.as_ref().is_some_and(|d| d.policy().read_only);
            let spec = def
                .and_then(|d| d.spec())
                .ok_or_else(|| format!("{name} is not a connection of the Database Explorer."))?;
            let schema = f.schema(ide, app, name)?;
            let objects = read_objects(app, &spec);
            Ok(Target {
                name: name.to_string(),
                spec,
                schema,
                objects,
                read_only,
            })
        })
        .unwrap_or_else(|| Err("The Database Explorer is busy.".into()))
    }

    /// The database was changed: read it again.
    pub fn reload(&self, ide: &mut Ide, app: &mut App, name: &str) {
        ide.with_feature::<DbExplorerFeature, _>(app, |f, ide, app| f.reload(ide, app, name));
    }

    fn design(&mut self, ide: &mut Ide, app: &mut App, conn: &str, table: Option<&str>) {
        let t = match self.target(ide, app, conn) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let mut all = ddl::defs_of(&t.schema);
        objects::apply_index_options(&mut all, &t.objects);
        let base = match table {
            Some(name) => match t
                .schema
                .table(name)
                .filter(|i| i.kind == ccl::db::schema::TableKind::Table)
            {
                Some(info) => all
                    .iter()
                    .find(|d| d.qualified().eq_ignore_ascii_case(&info.qualified_name()))
                    .cloned()
                    .or_else(|| Some(TableDef::from_info(info))),
                None => {
                    ide.set_status(app, format!("{name} is a view: the designer edits tables."));
                    return;
                }
            },
            None => None,
        };
        let others: Vec<TableDef> = all
            .into_iter()
            .filter(|o| {
                base.as_ref()
                    .is_none_or(|b| !o.qualified().eq_ignore_ascii_case(&b.qualified()))
            })
            .collect();
        let triggers = base
            .as_ref()
            .map(|b| {
                t.objects
                    .triggers
                    .iter()
                    .filter(|x| x.table.eq_ignore_ascii_case(&b.name))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let ctx = table::Context {
            spec: t.spec.clone(),
            db_name: conn.to_string(),
            base,
            others,
            types: t.objects.type_names(),
            triggers,
            read_only: t.read_only,
        };
        let me = ide.component_id();
        app.defer_until_back(me, move |app| {
            let applied = table::run(app, &ctx);
            if applied {
                with_feature::<DbDesignerFeature, _>(app, me, |f, ide, app| {
                    f.reload(ide, app, &ctx.db_name);
                    ide.set_status(app, format!("{}: the change was applied.", ctx.db_name));
                });
            }
        });
    }

    fn compare(&mut self, ide: &mut Ide, app: &mut App, conn: Option<&str>) {
        let conn = conn.map(str::to_string);
        let me = ide.component_id();
        app.defer_until_back(me, move |app| compare::run(app, me, conn.as_deref()));
    }

    fn diagram(&mut self, ide: &mut Ide, app: &mut App, conn: &str, focus: Option<&str>) {
        let t = match self.target(ide, app, conn) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let me = ide.component_id();
        let focus = focus.map(str::to_string);
        app.defer_until_back(me, move |app| {
            diagram::run_focused(app, me, &t, focus.as_deref())
        });
    }

    fn document(&mut self, ide: &mut Ide, app: &mut App, conn: &str) {
        let t = match self.target(ide, app, conn) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let text =
            crate::sqltools::schemadoc::markdown(&t.schema, &format!("The {} database", t.name));
        let dir = out_dir();
        let path = dir.join(format!("{}.md", t.name.replace(['/', '\\', ' '], "_")));
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, text)) {
            Ok(()) => {
                ide.open_file(app, &path, None);
                ide.set_status(
                    app,
                    format!(
                        "The schema of {} is documented in {} (File > Save As puts it elsewhere).",
                        t.name,
                        path.display()
                    ),
                );
            }
            Err(e) => ide.set_status(app, format!("The document could not be written: {e}")),
        }
    }

    fn snapshot(&mut self, ide: &mut Ide, app: &mut App, conn: &str) {
        let t = match self.target(ide, app, conn) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let mut name = format!("{}.schema.json", t.name);
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            "Schema snapshot (*.json)|*.json",
            "json",
            "Save Schema Snapshot",
            "",
            true,
        ) {
            return;
        }
        let mut f = crate::designer::dbmodule::ErdFile::new(&t.name);
        f.schema = Some(crate::designer::dbmodule::DbSnapshot::of(&t.schema));
        match f.save(std::path::Path::new(&name)) {
            Ok(()) => ide.set_status(
                app,
                format!(
                    "Snapshot of {}: {name}. Compare Schemas can use it as the source.",
                    t.name
                ),
            ),
            Err(e) => ide.set_status(app, format!("The snapshot could not be saved: {e}")),
        }
    }
}
