//! The "Connect to Database..." wizard and "Refresh from Database" of a
//! data module ([`crate::designer::dbmodule`]): File > New Database Data
//! Module, File > Database, and the data module designer's context menu.
//!
//! The wizard ([`crate::designer::db_wizard`]) asks for the database (a
//! SQLite file, a PostgreSQL or MySQL/MariaDB server, an ODBC
//! data source), tests the connection, lists the server's databases, then
//! its tables and views (all ticked; a filter; "Select Related"); the
//! connection, datasets, data sources, fields, lookups and master-detail
//! links are made in the data module as one undo step.  What the
//! database looked like is kept in the module's diagram file
//! ([`ErdFile`]), which the Data Diagram shares.
//!
//! A query dropped on a data module is put on the module's connection
//! with a data source of its own, its SQL started from the table dataset
//! picked last; a double click edits it (the SQL editor runs it and
//! lists its columns).

use std::path::PathBuf;

use super::*;
use crate::designer::db_wizard::{self, WizardResult};
use crate::designer::dbmodule::{self as dm, ConnectionSpec, ErdFile, GenReport};

impl Ide {
    /// Where the open data module's diagram file is kept (`None`: a
    /// module not saved yet; its file lives in memory until then).
    pub fn erd_file_path(&self, app: &mut App) -> Option<PathBuf> {
        let file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()?;
        dm::erd_path(
            self.project_root.as_deref(),
            Some(std::path::Path::new(&file)),
        )
    }

    /// The open data module's diagram file: from disk, or the one kept in
    /// memory for a module not saved yet, or a new one.
    pub fn load_erd_file(&mut self, app: &mut App) -> ErdFile {
        let root = self.design_root;
        let name = root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        if let Some(p) = self.erd_file_path(app)
            && let Ok(f) = ErdFile::load(&p)
        {
            return f;
        }
        match root.and_then(|r| self.erd_unsaved.get(&r)) {
            Some(f) => f.clone(),
            None => ErdFile::new(&name),
        }
    }

    /// Saves the open data module's diagram file (in memory until the
    /// module has a file; then beside the project).
    pub fn save_erd_file(&mut self, app: &mut App, f: &ErdFile) {
        if let Some(r) = self.design_root {
            self.erd_unsaved.insert(r, f.clone());
        }
        if let Some(p) = self.erd_file_path(app)
            && let Err(e) = f.save(&p)
        {
            self.set_status(app, format!("Could not save the data diagram: {e}"));
        }
    }

    pub fn designing_data_module(&self, app: &App) -> bool {
        self.design_root
            .filter(|_| !self.form_closed)
            .is_some_and(|r| crate::designer::is_data_module(app, r))
    }

    /// File > New Database Data Module: a data module (of the project, or
    /// a new unsaved one outside a project), then the wizard.
    pub fn new_database_data_module(&mut self, app: &mut App) {
        if self.current_project(app).is_some() {
            self.new_unit(app, crate::designer::wizards::Wizard::DataModule);
        } else {
            if !self.confirm_discard(app) {
                return;
            }
            self.reset_design_root(app, "DataModule", "DataModule1");
        }
        if self.designing_data_module(app) {
            self.connect_to_database(app);
        }
    }

    /// Designs a new, unsaved data module `name` (what File > New
    /// Database Data Module does outside a project, without the wizard).
    pub fn design_new_data_module(&mut self, app: &mut App, name: &str) {
        self.reset_design_root(app, "DataModule", name);
    }

    /// "Connect to Database...": the wizard, once the IDE is back; what it
    /// is finished with is made in the data module.
    pub fn connect_to_database(&mut self, app: &mut App) {
        if !self.designing_data_module(app) {
            self.set_status(app, "Connect to Database works on a data module: File > New Database Data Module makes one.");
            return;
        }
        let root = self.design_root.unwrap();
        // The module's connection, to start from.
        let initial = dm::connections(app, root)
            .first()
            .and_then(|c| ConnectionSpec::of_component(app, *c));
        let me = self.me();
        app.defer_until_back(me, move |app| {
            let r = db_wizard::run_wizard(app, initial.as_ref());
            if let Some(r) = r {
                app.with_taken_as::<Ide, _>(me, |app, ide| match ide.apply_wizard(app, &r) {
                    Ok(rep) => {
                        ide.set_status(app, format!("{}: {}", rep.connection, rep.summary()));
                        ide.after_database_change(app);
                    }
                    Err(e) => app.show_message(&format!("The data module could not be made: {e}")),
                });
            }
        });
    }

    /// Makes what the wizard was finished with in the open data module,
    /// as one undo step; the diagram file remembers the database.
    pub fn apply_wizard(&mut self, app: &mut App, r: &WizardResult) -> Result<GenReport, String> {
        let root = self.design_root.ok_or("no data module")?;
        let rep = self
            .with_surface(app, |app, s| {
                s.checkpoint(app);
                let made = dm::ensure_connection(app, root, &r.spec)
                    .and_then(|conn| dm::generate(app, root, conn, &r.schema, &r.options));
                match made {
                    Ok(rep) => {
                        s.after_change(app);
                        Ok(rep)
                    }
                    Err(e) => {
                        if let Some(before) = s.designer.undo.pop() {
                            let _ = s.restore(app, &before);
                        }
                        Err(e)
                    }
                }
            })
            .ok_or("no designer")??;
        let mut f = self.load_erd_file(app);
        f.schema = Some(dm::DbSnapshot::of(&r.schema));
        f.excluded = r.excluded.clone();
        if f.module.is_empty() {
            f.module = app
                .get_dyn(root)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
        }
        self.save_erd_file(app, &f);
        Ok(rep)
    }

    /// "Refresh from Database": the module's connection's database read
    /// again; new tables and columns added, what is gone reported (one
    /// undo step; nothing the user changed is touched).
    pub fn refresh_from_database(&mut self, app: &mut App) {
        if !self.designing_data_module(app) {
            self.set_status(
                app,
                "Refresh from Database works on a data module made from a database.",
            );
            return;
        }
        let root = self.design_root.unwrap();
        // The connection most datasets use.
        let conns = dm::connections(app, root);
        let used = |c: ComponentId| {
            dm::table_data_sets(app, root)
                .iter()
                .filter(|(d, _)| {
                    app.get_dyn(*d)
                        .and_then(|x| x.get_prop("Connection"))
                        .and_then(|v| v.as_ref().flatten())
                        == Some(c)
                })
                .count()
        };
        let Some(conn) = conns.iter().copied().max_by_key(|c| used(*c)) else {
            self.set_status(
                app,
                "The data module has no database connection: Connect to Database... first.",
            );
            return;
        };
        let Some(spec) = ConnectionSpec::of_component(app, conn) else {
            return;
        };
        self.set_status(app, "Reading the database...");
        let schema = match spec.schema(app) {
            Ok(s) => s,
            Err(e) => {
                app.show_message(&format!("Could not read the database: {e}"));
                return;
            }
        };
        match self.refresh_with(app, conn, &schema) {
            Ok(rep) => {
                let gone = !rep.missing_tables.is_empty() || !rep.missing_fields.is_empty();
                self.set_status(app, format!("{}: {}", rep.connection, rep.summary()));
                self.after_database_change(app);
                if gone {
                    let mut text = String::from("The database no longer has:\n");
                    for t in &rep.missing_tables {
                        text.push_str(&format!("\n  \u{2022} the table of {t}"));
                    }
                    for (d, f) in &rep.missing_fields {
                        text.push_str(&format!("\n  \u{2022} {d}.{f}"));
                    }
                    text.push_str("\n\nThey are kept (marked in red in the Data Diagram): delete them when you no longer need them.");
                    app.show_message(&text);
                }
            }
            Err(e) => app.show_message(&format!("The data module could not be refreshed: {e}")),
        }
    }

    /// The refresh with the database's schema `schema` read for
    /// connection `conn` (one undo step).
    pub fn refresh_with(
        &mut self,
        app: &mut App,
        conn: ComponentId,
        schema: &ccl::db::schema::Schema,
    ) -> Result<GenReport, String> {
        let root = self.design_root.ok_or("no data module")?;
        let mut f = self.load_erd_file(app);
        let options = dm::refresh_options(app, root, conn, schema, Some(&f));
        let rep = self
            .with_surface(app, |app, s| {
                s.checkpoint(app);
                match dm::generate(app, root, conn, schema, &options) {
                    Ok(rep) => {
                        s.after_change(app);
                        Ok(rep)
                    }
                    Err(e) => {
                        if let Some(before) = s.designer.undo.pop() {
                            let _ = s.restore(app, &before);
                        }
                        Err(e)
                    }
                }
            })
            .ok_or("no designer")??;
        f.schema = Some(dm::DbSnapshot::of(schema));
        self.save_erd_file(app, &f);
        Ok(rep)
    }

    /// After the module was made or refreshed: the IDE shows it.
    pub fn after_database_change(&mut self, app: &mut App) {
        self.database_changed_refresh(app);
        self.database_changed_diagram(app);
    }

    /// The first half of [`after_database_change`]: the IDE's panes show the new components.
    pub fn database_changed_refresh(&mut self, app: &mut App) {
        self.refresh(app);
    }

    /// The second: the Data Diagram opens (opening brings it up to date).
    pub fn database_changed_diagram(&mut self, app: &mut App) {
        self.open_data_diagram(app);
    }

    /// A component dropped on the designer: a query on a data module gets
    /// the module's connection, a data source, and SQL started from the
    /// table dataset picked last.
    pub fn component_dropped(&mut self, app: &mut App, id: ComponentId) {
        self.uses_prebind_dropped(app, id);
        // The "click on the form to place..." hint is done with.
        if let Some(name) = app.get_dyn(id).map(|c| c.name().to_string()) {
            self.set_status(app, format!("{name} added."));
        }
        let Some(root) = self.design_root else { return };
        if !crate::designer::is_data_module(app, root)
            || !app
                .get_dyn(id)
                .is_some_and(|c| c.as_data_set().is_some() && c.has_prop("SQL"))
        {
            return;
        }
        let Some(engine) = app
            .get_dyn(id)
            .and_then(|c| dm::DbEngine::of_class(c.class_name()))
        else {
            return;
        };
        let conns: Vec<ComponentId> = dm::connections(app, root)
            .into_iter()
            .filter(|c| {
                app.get_dyn(*c)
                    .is_some_and(|x| x.class_name() == engine.connection_class())
            })
            .collect();
        let [conn] = conns.as_slice() else { return };
        let conn = *conn;
        let name = app
            .get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        // SQL from the last table picked (on this connection), when the
        // diagram file knows its columns.
        let picked = self
            .last_table_pick
            .clone()
            .and_then(|n| app.find_component(root, &n))
            .filter(|d| {
                app.get_dyn(*d)
                    .and_then(|x| x.get_prop("Connection"))
                    .and_then(|v| v.as_ref().flatten())
                    == Some(conn)
            });
        let schema = self.load_erd_file(app).schema.map(|s| s.schema());
        let sql: Option<(Vec<String>, Option<ComponentId>)> = picked.and_then(|d| {
            let tn = app.get_dyn(d)?.get_prop("TableName")?.to_text();
            let t = dm::table_of(schema.as_ref()?, &tn)?.clone();
            let (filter, master) = dm::master_filter(app, d);
            Some((dm::select_sql(engine, &t, &tn, &filter), master))
        });
        let r = self.with_surface(app, |app, s| {
            // Part of the drop's undo step.
            let q = app.find_component(root, &name)?;
            let c = app.get_dyn_mut(q)?;
            let _ = c.set_prop("Connection", ccl::reflect::Value::Ref(Some(conn)));
            if let Some((lines, master)) = &sql {
                let _ = c.set_prop("SQL", ccl::reflect::Value::List(lines.clone()));
                if let Some(m) = master {
                    let _ = c.set_prop("DataSource", ccl::reflect::Value::Ref(Some(*m)));
                }
            }
            let mut src = app.classes.construct("DataSource")?;
            src.base_mut().name = dm::free_name(app, root, &format!("{name}Source"));
            src.base_mut()
                .state
                .include(ccl::component::ComponentStateFlag::Designing);
            let p = app
                .get_dyn(q)
                .map(|c| c.base().design_position())
                .unwrap_or_default();
            src.base_mut()
                .set_design_position(Point::new(p.x, p.y + 56));
            let _ = src.set_prop("DataSet", ccl::reflect::Value::Ref(Some(q)));
            app.insert_boxed(src, Some(root));
            s.after_change(app);
            Some(sql.is_some())
        });
        if let Some(Some(filled)) = r {
            let conn_name = app
                .get_dyn(conn)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            self.set_status(app, if filled { format!("{name} on {conn_name}, its SQL from the table picked last: double-click to edit and run it.") } else { format!("{name} on {conn_name}: double-click it to write its SQL (start from a table there).") });
            self.refresh(app);
        }
    }
}
