//! The Database Explorer (Delphi's Data Explorer): a pane beside
//! Structure and Outline listing the named connection definitions
//! (`crate::designer::conndefs`), each with its tables and views, their
//! columns (primary and foreign keys marked) and foreign keys, read from
//! the database itself.
//!
//! Its items are dragged onto the designer:
//! * a connection onto a data module: the module's connection, referring to
//!   the definition by name (`ConnectionDefName`; a file database's
//!   program finds its file by `DatabaseLocation`, `$(AppData)/<App>/<file>`),
//!   connected at design time only (`ActiveStoredUsage = [auDesignTime]`);
//!   onto a form: an offer to make a data module of it;
//! * a table onto a data module: its dataset and data source (with the
//!   lookups and master-detail links to the module's tables); onto a form:
//!   a `DBGrid` bound to it (the dataset of a data module loaded beside the
//!   form when one has it, else a dataset on the form);
//! * columns onto a form: labeled controls bound to them.
//!
//! Each drop is one undo step.  The schema is read with the module
//! generator's own reader (`ConnectionSpec::schema`) when a connection is
//! first expanded: on the UI thread, after the status bar says so (the
//! engines are the application's, not shared with other threads).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::designer::conndefs::{self, ConnectionDef, DefScope};
use crate::designer::dbmodule::{self as dm, ConnectionSpec, GenOptions, GenReport};
use crate::designer::ide::notifications::{Action, Severity};
use ccl::comctrls::{NodeId, TabDragPhase, TreeItemDragArgs};
use ccl::db::schema::{Schema, TableInfo};

pub mod catalog;
pub mod guard;
pub mod icons;
pub mod interchange;
mod objects;
mod probe;
pub mod props;
pub mod search;
pub mod settings;
pub mod sqlgen;
mod tree;
mod view;

pub const PAGE: &str = "dbexplorer";

pub const SHOW: &str = "DbExplorer.Show";
pub const NEW: &str = "DbExplorer.NewConnection";
pub const EDIT: &str = "DbExplorer.EditConnection";
pub const TEST: &str = "DbExplorer.TestConnection";
pub const REFRESH: &str = "DbExplorer.Refresh";
pub const DELETE: &str = "DbExplorer.DeleteConnection";
pub const CREATE_MODULE: &str = "DbExplorer.CreateDataModule";
pub const DIAGRAM: &str = "DbExplorer.ShowDataDiagram";
pub const PREVIEW: &str = "DbExplorer.PreviewRows";
/// The data module's context menu: every table of its connection's database.
pub const ADD_ALL_TABLES: &str = "DbExplorer.AddAllTables";

// The navigator's own commands (objects.rs).
pub const PROPERTIES: &str = "DbExplorer.Properties";
pub const RENAME: &str = "DbExplorer.Rename";
pub const DROP: &str = "DbExplorer.DropObject";
pub const TRUNCATE: &str = "DbExplorer.TruncateObject";
pub const DUPLICATE: &str = "DbExplorer.DuplicateObject";
pub const MAINTENANCE: &str = "DbExplorer.Maintenance";
pub const GENERATE: &str = "DbExplorer.GenerateSql";
pub const COPY_NAME: &str = "DbExplorer.CopyName";
pub const COPY_QUALIFIED: &str = "DbExplorer.CopyQualifiedName";
pub const COPY_DDL: &str = "DbExplorer.CopyDdl";
pub const COMPARE: &str = "DbExplorer.CompareObjects";
pub const FIND_OBJECTS: &str = "DbExplorer.FindInDatabase";
pub const SEARCH_DATA: &str = "DbExplorer.SearchData";
pub const SERVER_INFO: &str = "DbExplorer.ServerInfo";
pub const FAVORITE: &str = "DbExplorer.ToggleFavorite";
pub const CONN_SETTINGS: &str = "DbExplorer.ConnectionSettings";
pub const DUPLICATE_CONN: &str = "DbExplorer.DuplicateConnection";
pub const EXPORT_CONNS: &str = "DbExplorer.ExportConnections";
pub const IMPORT_CONNS: &str = "DbExplorer.ImportConnections";
pub const IMPORT_DBEAVER: &str = "DbExplorer.ImportDBeaver";
pub const COLLAPSE_ALL: &str = "DbExplorer.CollapseAll";
pub const TABLE_DIAGRAM: &str = "DbExplorer.ShowTableDiagram";

/// An item of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DbItem {
    /// A connection definition (by name).
    Connection(String),
    /// A table or view: the connection, its qualified name.
    Table(String, String),
    /// A column: the connection, the table, the column.
    Column(String, String, String),
    /// A foreign key: the connection, the table, the key's name.
    ForeignKey(String, String, String),
}

impl DbItem {
    pub fn connection(&self) -> &str {
        match self {
            DbItem::Connection(c)
            | DbItem::Table(c, _)
            | DbItem::Column(c, _, _)
            | DbItem::ForeignKey(c, _, _) => c,
        }
    }
}

#[derive(Default)]
pub struct DbExplorerFeature {
    tree: Option<Handle<TreeView>>,
    filter: Option<Handle<ccl::searchbox::SearchBox>>,
    /// The empty-state panel at the top: what to do with no connections yet.
    note: Option<Handle<Panel>>,
    /// The user's definitions (kept beside the IDE's settings when it has a
    /// settings file; for the session otherwise, as in tests).
    user: Vec<ConnectionDef>,
    /// The open project's (`.forge/connections.toml`).
    project: Vec<ConnectionDef>,
    project_root: Option<PathBuf>,
    /// The workspace is not trusted: the project's definitions run no init SQL and open no SSH
    /// tunnel (DB-04).
    restricted: bool,
    /// What each connection's database holds, once read (by lower-case name).
    schemas: Vec<(String, Result<Schema, String>)>,
    /// Why the last read of a connection failed, when that is not remembered in `schemas` (a
    /// missing file, a missing engine: the next opening reads again), by lower-case name.
    read_errors: Vec<(String, String)>,
    /// The tree's nodes.
    items: Vec<(NodeId, DbItem)>,
    /// The item being dragged onto the designer.
    dragging: Option<DbItem>,
    /// The nodes that are not database objects (folders, the Favorites folder, groups of
    /// sequences, procedures and triggers, those objects).
    extra: Vec<(NodeId, objects::Extra)>,
    /// What each connection's database holds besides tables (by lower-case name).
    catalogs: Vec<(String, catalog::Catalog)>,
    /// The favorite objects: `connection` or `connection\ttable`.
    favorites: Vec<String>,
    /// Which category folders the user left open or closed (`connection\tkind`).
    open_groups: Vec<(String, bool)>,
    /// Show Diagram making a data module, a step per idle turn.
    diagram_job: Option<DiagramJob>,
    probe: Option<ConnectionProbe>,
}

struct ConnectionProbe {
    name: String,
    dismissed: Arc<AtomicBool>,
    _task: super::bgtasks::TaskGuard,
}

impl Drop for ConnectionProbe {
    fn drop(&mut self) {
        self.dismissed.store(true, Ordering::Release);
    }
}

/// Why a connection of `engine` cannot be read and what to do: the data package's own problem
/// (not found, failed to load, uninstalled, still building), as Final Forge recorded it.
fn no_engine(ide: &Ide, engine: &str) -> String {
    let why = crate::designer::packages::data_package_problem()
        .unwrap_or_else(|| "the data package is not loaded".into());
    let todo = if why.contains("Component > ") {
        ""
    } else if ide.settings.no_data_package {
        " Component > Reset Packages installs it again."
    } else {
        " Component > Rebuild Packages loads it again."
    };
    format!(
        "there is no {engine} engine: {}.{todo}",
        why.trim_end_matches('.')
    )
}

/// The steps of [`DbExplorerFeature::module_step`].
const MODULE_STEPS: usize = 5;

/// What each step is called in the status line.
const MODULE_STEP_NAMES: [&str; MODULE_STEPS] = [
    "reading the database",
    "making the data module",
    "adding its tables",
    "updating the panes",
    "drawing the diagram",
];

/// Show Diagram, on its way.
struct DiagramJob {
    name: String,
    step: usize,
    /// The step's name is on the status line (painted before the step starts).
    announced: bool,
    report: Option<GenReport>,
}

/// Keeps the password typed in the connection wizard in the encrypted credential store (never in the
/// definitions file); a store that needs its master password asks for it once.
fn keep_password(app: &mut App, name: &str, spec: &ConnectionSpec) {
    if spec.password.is_empty() || !spec.password_env.trim().is_empty() {
        return;
    }
    if !crate::designer::credstore::ensure_unlocked(app) {
        app.show_message("The password was not saved: the credential store stayed locked. The connection will ask for it.");
        return;
    }
    if let Err(e) = crate::designer::credstore::save(name, &spec.password) {
        app.show_message(&format!("The password could not be saved: {e}"));
    }
}

/// Empties the stored `Password` property of the connection component `id`.
pub(crate) fn clear_password(app: &mut App, id: ComponentId) {
    if let Some(c) = app.get_dyn_mut(id)
        && c.has_prop("Password")
    {
        let _ = c.set_prop("Password", Value::Str(String::new()));
    }
}

impl IdeFeature for DbExplorerFeature {
    fn id(&self) -> &'static str {
        "dbexplorer"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "&Database Explorer")
                .menu("&View/Tool &Windows")
                .group(10)
                .tool(
                    "database",
                    "Database Explorer: show it and its connections (File > Database)",
                ),
            CommandSpec::new(NEW, "Database: New Connection..."),
            CommandSpec::new(EDIT, "Database: Edit the Selected Connection..."),
            CommandSpec::new(TEST, "Database: Test the Selected Connection"),
            CommandSpec::new(REFRESH, "Database: Refresh the Database Explorer"),
            CommandSpec::new(DELETE, "Database: Delete the Selected Connection"),
            CommandSpec::new(
                CREATE_MODULE,
                "Database: Create a Data Module from the Selected Connection",
            ),
            CommandSpec::new(
                DIAGRAM,
                "Database: Show the Data Diagram of the Selected Connection",
            ),
            CommandSpec::new(PREVIEW, "Database: Preview the Selected Table's Rows"),
            CommandSpec::new(
                ADD_ALL_TABLES,
                "Database: Add All Tables to the Data Module",
            ),
            CommandSpec::new(PROPERTIES, "Database: Properties of the Selected Object"),
            CommandSpec::new(RENAME, "Database: Rename the Selected Object"),
            CommandSpec::new(DROP, "Database: Drop the Selected Object..."),
            CommandSpec::new(
                TRUNCATE,
                "Database: Delete All Rows of the Selected Table...",
            ),
            CommandSpec::new(DUPLICATE, "Database: Duplicate the Selected Table..."),
            CommandSpec::new(
                MAINTENANCE,
                "Database: Maintenance of the Selected Object...",
            ),
            CommandSpec::new(GENERATE, "Database: Generate SQL for the Selected Table..."),
            CommandSpec::new(COPY_NAME, "Database: Copy the Selected Object's Name"),
            CommandSpec::new(
                COPY_QUALIFIED,
                "Database: Copy the Selected Object's Qualified Name",
            ),
            CommandSpec::new(COPY_DDL, "Database: Copy the Selected Table's DDL"),
            CommandSpec::new(COMPARE, "Database: Compare the Selected Tables' DDL"),
            CommandSpec::new(
                FIND_OBJECTS,
                "Database: Find in Database (Names, Columns, Types)...",
            ),
            CommandSpec::new(SEARCH_DATA, "Database: Search the Data of All Tables..."),
            CommandSpec::new(
                SERVER_INFO,
                "Database: Server Information (Sessions, Locks, Variables, Users)...",
            ),
            CommandSpec::new(
                FAVORITE,
                "Database: Add or Remove the Selected Object as a Favorite",
            ),
            CommandSpec::new(
                CONN_SETTINGS,
                "Database: Connection Settings (Folder, Type, Flags, SSH)...",
            ),
            CommandSpec::new(
                DUPLICATE_CONN,
                "Database: Duplicate the Selected Connection",
            ),
            CommandSpec::new(EXPORT_CONNS, "Database: Export Connections..."),
            CommandSpec::new(
                IMPORT_CONNS,
                "Database: Import Connections (connections.toml)...",
            ),
            CommandSpec::new(
                IMPORT_DBEAVER,
                "Database: Import Connections from DBeaver (data-sources.json)...",
            ),
            CommandSpec::new(COLLAPSE_ALL, "Database: Collapse the Database Explorer"),
            CommandSpec::new(
                TABLE_DIAGRAM,
                "Database: Show the Selected Table in the Schema Diagram",
            ),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Database",
            place: PagePlace::Left,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        if let Some(sheet) = ide.page(PAGE) {
            let filter = crate::designer::filterbox::filter_box(
                app,
                me,
                sheet.id(),
                "Filter tables and columns",
            );
            app[filter].set_align(Align::Top);
            app[filter].on_change.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                        f.refresh_tree(ide, app)
                    });
                });
            });
            // With no connection yet: what to do, at the top, with the two ways to start.
            let note = app.create_control::<Panel>(Some(me), sheet.id());
            {
                let n = &mut app[note];
                n.set_align(Align::Top);
                n.ctl.set_height(172);
                n.bevel_outer = BevelKind::None;
                n.ctl.set_visible(false);
            }
            // The demo database is a plain button along the bottom; New Connection is the empty state's own.
            let demo_row = app.create_control::<Panel>(Some(me), note.id());
            {
                let p = &mut app[demo_row];
                p.set_align(Align::Bottom);
                p.ctl.set_height(34);
                p.bevel_outer = BevelKind::None;
            }
            {
                let (caption, cmd, hint) = (
                    "Use &demo database (Harbor Foods)",
                    super::demodb::ADD,
                    "Makes the Harbor Foods sample database and connects to it",
                );
                let b = app.create_control::<Button>(Some(me), demo_row.id());
                let btn = &mut app[b];
                btn.ctl.set_bounds(8, 4, 250, 26);
                btn.ctl.set_anchors(Anchors::of(&[
                    AnchorKind::Left,
                    AnchorKind::Top,
                    AnchorKind::Right,
                ]));
                btn.ctl.set_caption(caption);
                btn.ctl.set_hint(hint);
                btn.ctl.set_show_hint(true);
                btn.ctl.on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
                    });
                });
            }
            let text = empty_state::empty_state(
                app,
                me,
                note.id(),
                "database",
                "No connections yet. Add one, or open the demo database to try tables, queries and diagrams.",
                Some(("New Connection...", IdeCommand::Ext(ExtCommand(NEW)))),
            );
            app[text]
                .ctl
                .set_hint("Add a connection to a SQLite, PostgreSQL, MySQL or ODBC database");
            app[text].ctl.set_show_hint(true);
            let tree = app.create_control::<TreeView>(Some(me), sheet.id());
            app[tree].set_align(Align::Client);
            app[tree].set_read_only(true);
            app[tree].set_border_style(BorderStyle::None);
            app[tree].set_multi_select(true);
            app[tree].set_right_click_select(true);
            app[tree].set_allow_item_drag(true);
            // The pictures: bundled vector icons (sharp at any DPI), a role mark beside a column's type glyph.
            ccl::icons::register_all();
            let images = app.create::<ccl::imglist::ImageList>(Some(me));
            for (_, spec) in icons::SPECS {
                app[images].add_icon_name(spec);
            }
            let roles = app.create::<ccl::imglist::ImageList>(Some(me));
            for (_, spec) in icons::ROLE_SPECS {
                app[roles].add_icon_name(spec);
            }
            app[tree].images = Some(images.id());
            app[tree].state_images = Some(roles.id());
            app[tree].set_hot_track(true);
            // The hint follows the row under the pointer (not only the selection).
            app[tree].ctl.on_mouse_move.set(
                move |app, sender, a: &mut ccl::messages::MouseMoveArgs| {
                    // The tree is out of the registry while its own hook runs: look the row up afterwards.
                    let (sid, x, y) = (sender.base().id(), a.x, a.y);
                    app.defer_until_back(sid, move |app| {
                        let node = app[tree].get_node_at(app, x, y);
                        with_feature::<DbExplorerFeature, _>(app, me, |f, _, app| {
                            f.hover_tooltip(app, node)
                        });
                    });
                },
            );
            app[tree].on_change.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<DbExplorerFeature, _>(app, me, |f, _, app| {
                        f.update_tooltip(app)
                    });
                });
            });
            app[tree]
                .on_expanded
                .set(move |app, sender, a: &mut ccl::comctrls::TreeNodeArgs| {
                    let (sid, node) = (sender.base().id(), a.node);
                    let Some(node) = node else { return };
                    app.defer_until_back(sid, move |app| {
                        with_feature::<DbExplorerFeature, _>(app, me, |f, _, _| {
                            f.group_toggled(node, true)
                        });
                    });
                });
            app[tree]
                .on_collapsed
                .set(move |app, sender, a: &mut ccl::comctrls::TreeNodeArgs| {
                    let (sid, node) = (sender.base().id(), a.node);
                    let Some(node) = node else { return };
                    app.defer_until_back(sid, move |app| {
                        with_feature::<DbExplorerFeature, _>(app, me, |f, _, _| {
                            f.group_toggled(node, false)
                        });
                    });
                });
            app[tree].ctl.set_hint("Drag a connection, a table or columns onto a data module or a form; right-click for more.");
            app[tree].ctl.set_show_hint(true);
            // A connection's tables are read when it is first opened.
            app[tree].on_expanding.set(
                move |app, sender, a: &mut ccl::comctrls::TreeExpandArgs| {
                    let (sid, node) = (sender.base().id(), a.node);
                    app.defer_until_back(sid, move |app| {
                        with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                            match f.item_of(node) {
                                Some(DbItem::Connection(c)) => f.load_schema(ide, app, &c),
                                Some(DbItem::Table(..)) => f.open_table_node(ide, app, node),
                                _ => {}
                            }
                        });
                    });
                },
            );
            app[tree]
                .on_item_drag
                .set(move |app, sender, a: &mut TreeItemDragArgs| {
                    let (sid, a) = (sender.base().id(), a.clone());
                    app.defer_until_back(sid, move |app| {
                        with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                            f.item_drag(ide, app, &a)
                        });
                    });
                });
            let popup = objects::build_popup(app, me);
            objects::wire_keys(app, me, tree);
            app[tree].ctl.popup_menu = Some(popup);
            self.tree = Some(tree);
            self.filter = Some(filter);
            self.note = Some(note);
        }
        self.load_user(ide);
        self.load_favorites(ide);
        let root = ide.project_root.clone();
        self.load_project(ide, app, root);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .probe
            .as_ref()
            .is_some_and(|p| p.dismissed.load(Ordering::Acquire))
        {
            self.probe = None;
            ide.set_status(app, "Connection test canceled.");
        }
        let Some(mut job) = self.diagram_job.take() else {
            return;
        };
        if !job.announced {
            // The window paints this before the step runs.
            ide.set_status(
                app,
                format!(
                    "Making the data diagram of {}: step {} of {}, {}...",
                    job.name,
                    job.step + 1,
                    MODULE_STEPS,
                    MODULE_STEP_NAMES[job.step]
                ),
            );
            job.announced = true;
            self.diagram_job = Some(job);
            return;
        }
        let name = job.name.clone();
        match self.module_step(ide, app, &name, job.step, &mut job.report) {
            Ok(()) if job.step + 1 < MODULE_STEPS => {
                job.step += 1;
                job.announced = false;
                self.diagram_job = Some(job);
            }
            Ok(()) => {}
            // A step that failed ends the job and says why (the status line must not stay on the step).
            Err(e) => {
                let step = MODULE_STEP_NAMES[job.step];
                if e == "canceled" {
                    ide.set_status(app, format!("The data diagram of {name} was canceled."));
                } else {
                    ide.set_status(
                        app,
                        format!("The data diagram of {name} could not be made ({step}): {e}"),
                    );
                    if job.step != 2 {
                        // (Step 2 shows its own message.)
                        app.show_message(&format!(
                            "The data diagram of {name} could not be made: {e}"
                        ));
                    }
                }
            }
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        let selected = self.selected_item(app);
        let conn = selected.as_ref().map(|i| i.connection().to_string());
        match id {
            SHOW => ide.show_page(app, PAGE),
            NEW => self.new_connection(ide, app),
            EDIT | TEST | DELETE | CREATE_MODULE | DIAGRAM | REFRESH
                if conn.is_none() && id != REFRESH =>
            {
                ide.set_status(app, "Select a connection in the Database Explorer first.");
            }
            EDIT => self.edit_connection(ide, app, &conn.unwrap()),
            TEST => self.test_connection(ide, app, &conn.unwrap()),
            DELETE => self.delete_connection(ide, app, &conn.unwrap()),
            CREATE_MODULE => {
                let _ = self.create_data_module(ide, app, &conn.unwrap());
            }
            DIAGRAM => self.show_diagram(ide, app, &conn.unwrap()),
            REFRESH => match conn {
                Some(c) => {
                    self.read_errors
                        .retain(|(n, _)| *n != c.to_ascii_lowercase());
                    self.schemas.retain(|(n, _)| *n != c.to_ascii_lowercase());
                    self.catalogs.retain(|(n, _)| *n != c.to_ascii_lowercase());
                    self.load_schema(ide, app, &c);
                }
                None => {
                    self.schemas.clear();
                    self.read_errors.clear();
                    self.catalogs.clear();
                    self.load_user(ide);
                    let root = ide.project_root.clone();
                    self.load_project(ide, app, root);
                }
            },
            PREVIEW => match selected {
                Some(
                    DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _),
                ) => self.preview_rows(ide, app, &c, &t),
                _ => ide.set_status(
                    app,
                    "Select a table in the Database Explorer, then Preview Rows.",
                ),
            },
            ADD_ALL_TABLES => self.add_all_tables(ide, app),
            other => self.navigator_command(ide, app, other),
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(p) | IdeEvent::ActiveRootChanged(p) => {
                let p = p.to_path_buf();
                self.load_project(ide, app, Some(p));
            }
            IdeEvent::ProjectClosed(_) => self.load_project(ide, app, None),
            IdeEvent::TrustChanged => {
                self.probe = None;
                self.restricted = !ide.workspace_trusted();
                self.say_restricted(ide, app);
            }
            IdeEvent::ActiveFileChanged(Some(path)) => self.link_with_editor(ide, app, path),
            IdeEvent::Shutdown => {
                self.probe = None;
                crate::designer::sshtunnel::close_all();
            }
            // The IDE sets up before the settings file is attached: the
            // user's definitions beside it are read now.
            IdeEvent::SettingsFileAttached => {
                self.load_user(ide);
                self.load_favorites(ide);
                let root = ide.project_root.clone();
                self.load_project(ide, app, root);
            }
            _ => {}
        }
    }
}

impl DbExplorerFeature {
    // ---- the definitions ----------------------------------------------------------

    fn user_file(ide: &Ide) -> Option<PathBuf> {
        ide.settings_file.as_deref().and_then(conndefs::user_path)
    }

    fn load_user(&mut self, ide: &Ide) {
        if let Some(p) = Self::user_file(ide) {
            self.user = conndefs::read(&p);
        }
    }

    fn load_project(&mut self, ide: &mut Ide, app: &mut App, root: Option<PathBuf>) {
        self.probe = None;
        self.project = root
            .as_deref()
            .map(|r| conndefs::read(&conndefs::project_path(r)))
            .unwrap_or_default();
        self.project_root = root;
        self.restricted = !ide.workspace_trusted();
        self.say_restricted(ide, app);
        self.refresh_tree(ide, app);
    }

    /// DB-04: tells (once per change) that a project's init SQL and SSH tunnels are off.
    fn say_restricted(&self, ide: &mut Ide, app: &mut App) {
        if self.restricted && self.project.iter().any(ConnectionDef::runs_on_connect) {
            ide.set_status(
                app,
                "Project connections: init SQL and SSH tunnels are off until the folder is trusted.",
            );
        }
    }

    fn save(&mut self, ide: &mut Ide, app: &mut App, scope: DefScope) {
        let r = match scope {
            DefScope::User => Self::user_file(ide).map(|p| conndefs::write(&p, &self.user)),
            DefScope::Project => self
                .project_root
                .as_deref()
                .map(|r| conndefs::write(&conndefs::project_path(r), &self.project)),
        };
        if let Some(Err(e)) = r {
            ide.set_status(
                app,
                format!("The connection definitions could not be saved: {e}"),
            );
        }
    }

    /// The definitions shown, with where each is kept.
    pub fn definitions(&self) -> Vec<(ConnectionDef, DefScope)> {
        conndefs::merged(&self.user, &self.project)
    }

    /// The definition named `name`.
    pub fn definition(&self, name: &str) -> Option<ConnectionDef> {
        self.definitions()
            .into_iter()
            .find(|(d, _)| d.name.eq_ignore_ascii_case(name.trim()))
            .map(|(d, scope)| {
                if self.restricted && scope == DefScope::Project {
                    d.without_executable_parts()
                } else {
                    d
                }
            })
    }

    /// Adds (or replaces, by name) a definition, kept in `scope`.
    pub fn add_definition(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        def: ConnectionDef,
        scope: DefScope,
    ) {
        self.dismiss_probe(&def.name);
        let list = match scope {
            DefScope::User => &mut self.user,
            DefScope::Project => &mut self.project,
        };
        list.retain(|d| !d.name.eq_ignore_ascii_case(&def.name));
        self.schemas
            .retain(|(n, _)| *n != def.name.to_ascii_lowercase());
        self.catalogs
            .retain(|(n, _)| *n != def.name.to_ascii_lowercase());
        list.push(def);
        self.save(ide, app, scope);
        self.refresh_tree(ide, app);
    }

    fn new_connection(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        app.defer_until_back(me, move |app| {
            let Some(r) = crate::designer::db_wizard::run_wizard(app, None) else { return };
            with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                let taken: Vec<String> = f.definitions().into_iter().map(|(d, _)| d.name).collect();
                let name = conndefs::free_name(&r.spec, &taken);
                let def = ConnectionDef::of_spec(&name, &r.spec);
                keep_password(app, &name, &r.spec);
                f.add_definition(ide, app, def, DefScope::User);
                f.schemas.push((name.to_ascii_lowercase(), Ok(r.schema.clone())));
                f.refresh_tree(ide, app);
                ide.show_page(app, PAGE);
                ide.set_status(app, format!("Connection {name} added: drag it (or its tables) onto a data module or a form."));
            });
        });
    }

    fn edit_connection(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        let Some((def, scope)) = self
            .definitions()
            .into_iter()
            .find(|(d, _)| d.name.eq_ignore_ascii_case(name))
        else {
            return;
        };
        let me = ide.component_id();
        app.defer_until_back(me, move |app| {
            let Some(spec) = def.spec() else { return };
            let Some(r) = crate::designer::db_wizard::run_wizard(app, Some(&spec)) else {
                return;
            };
            with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                let changed = ConnectionDef::of_spec(&def.name, &r.spec);
                keep_password(app, &def.name, &r.spec);
                f.add_definition(ide, app, changed, scope);
                f.schemas
                    .push((def.name.to_ascii_lowercase(), Ok(r.schema.clone())));
                f.refresh_tree(ide, app);
            });
        });
    }

    fn dismiss_probe(&mut self, name: &str) {
        if self
            .probe
            .as_ref()
            .is_some_and(|p| p.name.eq_ignore_ascii_case(name))
        {
            self.probe = None;
        }
    }

    fn test_connection(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        self.probe = None;
        let Some((spec, tunnel)) = self.definition(name).and_then(|d| d.spec_and_tunnel()) else {
            return;
        };
        let probe = match probe::Probe::prepare(app, spec, tunnel) {
            Ok(p) => p,
            Err(e) => {
                Self::probe_failed(ide, app, name, &e);
                return;
            }
        };
        let dismissed = Arc::new(AtomicBool::new(false));
        let cancel = dismissed.clone();
        self.probe = Some(ConnectionProbe {
            name: name.to_owned(),
            dismissed: dismissed.clone(),
            _task: super::bgtasks::register(&format!("Testing connection {name}"), move || {
                cancel.store(true, Ordering::Release)
            }),
        });
        ide.set_status(app, format!("Connecting to {name}..."));
        let name = name.to_string();
        let sender = app.sender();
        let me = ide.component_id();
        std::thread::spawn(move || {
            let tested = probe.test(&dismissed);
            sender.queue(move |app| {
                with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                    if dismissed.load(Ordering::Acquire) {
                        return;
                    }
                    f.probe = None;
                    match tested {
                        Ok(()) => ide.set_status(app, format!("{name}: connected.")),
                        Err(e) => Self::probe_failed(ide, app, &name, &e),
                    }
                });
            });
        });
    }

    fn probe_failed(ide: &mut Ide, app: &mut App, name: &str, error: &str) {
        let message = format!("{name} could not connect: {error}");
        ide.set_status(app, &message);
        app.show_message(&message);
    }

    fn delete_connection(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        if app.message_dlg("Database Explorer", &format!("Delete the connection definition {name}?\n\nData modules that refer to it by name then need another one of that name."), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) != ModalResult::Yes {
            return;
        }
        self.remove_definition(ide, app, name);
    }

    /// Removes the definition named `name` (from where it is kept).
    pub fn remove_definition(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        self.dismiss_probe(name);
        let in_project = self
            .project
            .iter()
            .any(|d| d.name.eq_ignore_ascii_case(name));
        let scope = if in_project {
            DefScope::Project
        } else {
            DefScope::User
        };
        if let Some(d) = self
            .definitions()
            .into_iter()
            .map(|(d, _)| d)
            .find(|d| d.name.eq_ignore_ascii_case(name))
        {
            d.close_tunnel();
        }
        crate::designer::credstore::forget(name);
        self.project
            .retain(|d| !d.name.eq_ignore_ascii_case(name) || !in_project);
        if !in_project {
            self.user.retain(|d| !d.name.eq_ignore_ascii_case(name));
        }
        self.schemas
            .retain(|(n, _)| *n != name.to_ascii_lowercase());
        self.catalogs
            .retain(|(n, _)| *n != name.to_ascii_lowercase());
        self.save(ide, app, scope);
        self.refresh_tree(ide, app);
    }

    // ---- the schema -----------------------------------------------------------------

    /// What connection `name`'s database holds (read now when it was not).
    /// Forgets what was read of `name`'s database: the next [`schema`](Self::schema) asks it again
    /// (a read that failed is remembered too, until the database is fixed).
    pub fn forget_schema(&mut self, name: &str) {
        let key = name.to_ascii_lowercase();
        self.schemas.retain(|(n, _)| *n != key);
        self.catalogs.retain(|(n, _)| *n != key);
    }

    pub fn schema(&mut self, ide: &mut Ide, app: &mut App, name: &str) -> Result<Schema, String> {
        let key = name.to_ascii_lowercase();
        if let Some((_, s)) = self.schemas.iter().find(|(n, _)| *n == key) {
            return s.clone();
        }
        let r = match self.definition(name).and_then(|d| d.spec()) {
            Some(spec) => {
                ide.set_status(app, format!("Reading the database of {name}..."));
                app.begin_wait_cursor();
                app.process_messages();
                let read = spec.schema(app);
                app.end_wait_cursor();
                match read {
                    // A missing file is not remembered: the next try (after the file is made) reads it.
                    Err(e) if spec.missing_file().is_some() => {
                        let hint = if name.eq_ignore_ascii_case(super::demodb::NAME) {
                            " Use Database: Add Sample Database (Harbor Foods) to make it."
                        } else {
                            " Edit the connection to point at an existing file."
                        };
                        return Err(format!("{e}.{hint}"));
                    }
                    // No engine (the data package is not loaded): not remembered either, so the
                    // next opening reads once the package is there.
                    Err(_) if !ccl::db::engine::available(spec.engine.engine()) => {
                        return Err(no_engine(ide, spec.engine.engine()));
                    }
                    r => r,
                }
            }
            None => Err(format!(
                "{name} is not a connection definition this IDE knows (Database Explorer > New Connection)"
            )),
        };
        self.schemas.push((key, r.clone()));
        r
    }

    /// The database of connection `name` was changed (or may have been): read it again.
    pub fn reload(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        self.schemas
            .retain(|(n, _)| *n != name.to_ascii_lowercase());
        self.catalogs
            .retain(|(n, _)| *n != name.to_ascii_lowercase());
        self.load_schema(ide, app, name);
    }

    /// Reads connection `name`'s database (when it was not) and shows its
    /// tables.
    pub fn load_schema(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        let key = name.to_ascii_lowercase();
        self.read_errors.retain(|(n, _)| *n != key);
        match self.schema(ide, app, name) {
            Ok(s) => {
                ide.set_status(
                    app,
                    format!("{name}: {} table(s) and view(s).", s.tables.len()),
                );
                // Sequences, routines and triggers, once per read (an engine without them answers nothing).
                let key = name.to_ascii_lowercase();
                if !self.catalogs.iter().any(|(n, _)| *n == key)
                    && let Some(def) = self.definition(name)
                {
                    let cat = catalog::read(app, &def);
                    self.catalogs.push((key, cat));
                }
            }
            Err(_) if crate::designer::sshtunnel::confirm_pending(app) => {
                // The user trusted the SSH host's key: connect again.
                self.reload(ide, app, name);
                return;
            }
            Err(e) => {
                let tunnel = crate::designer::sshtunnel::last_error();
                let via = if tunnel.is_empty()
                    || self
                        .definition(name)
                        .is_none_or(|d| d.ssh_host.trim().is_empty())
                {
                    String::new()
                } else {
                    format!(" ({tunnel})")
                };
                ide.set_status(app, format!("{name}: {e}{via}"));
                if !self.schemas.iter().any(|(n, _)| *n == key) {
                    self.read_errors.push((key, format!("{e}{via}")));
                }
                // The way out, one click away: the data package loaded (or built) again.
                let no_engine = self
                    .definition(name)
                    .and_then(|d| d.engine_kind())
                    .is_some_and(|k| !ccl::db::engine::available(k.engine()));
                if no_engine {
                    let action = if ide.settings.no_data_package {
                        Action::run("Reset Packages", IdeCommand::ResetPackages)
                    } else {
                        Action::run("Rebuild Packages", IdeCommand::RebuildPackages)
                    };
                    let text = format!("{name}: {e}");
                    ide.notify(
                        app,
                        Severity::Error,
                        "Database Explorer",
                        Some(action),
                        &text,
                    );
                }
            }
        }
        self.refresh_tree(ide, app);
    }

    // ---- the tree -------------------------------------------------------------------

    fn item_of(&self, node: NodeId) -> Option<DbItem> {
        self.items
            .iter()
            .find(|(n, _)| *n == node)
            .map(|(_, i)| i.clone())
    }

    /// The selected item (the first of a multi-selection).
    pub fn selected_item(&self, app: &App) -> Option<DbItem> {
        let t = self.tree?;
        app[t].selected().and_then(|n| self.item_of(n))
    }

    /// The selected items.
    pub fn selected_items(&self, app: &App) -> Vec<DbItem> {
        let Some(t) = self.tree else {
            return Vec::new();
        };
        let mut v: Vec<NodeId> = app[t].selections();
        if v.is_empty() {
            v.extend(app[t].selected());
        }
        v.into_iter().filter_map(|n| self.item_of(n)).collect()
    }

    /// Selects the tree's node of `item` (tests; the user clicks it).
    pub fn select_item(&mut self, app: &mut App, item: &DbItem) -> bool {
        let (Some(t), Some(n)) = (
            self.tree,
            self.items.iter().find(|(_, i)| i == item).map(|(n, _)| *n),
        ) else {
            return false;
        };
        app[t].set_selected(Some(n));
        true
    }

    /// The hint of the row under the pointer (the selection's when the pointer is off any row).
    fn hover_tooltip(&mut self, app: &mut App, node: Option<NodeId>) {
        let Some(t) = self.tree else { return };
        let Some(n) = node else {
            return self.update_tooltip(app);
        };
        let tip = Some(self.tooltip_of(n)).filter(|s| !s.is_empty());
        let text = tip.unwrap_or_else(|| "Drag a connection, a table or columns onto a data module or a form; right-click for more.".to_string());
        if app[t].ctl.hint() != text {
            app[t].ctl.set_hint(text);
        }
    }

    /// The tree's hint follows the selection: the type, nullability and default of a column, the counts of a table.
    fn update_tooltip(&mut self, app: &mut App) {
        let Some(t) = self.tree else { return };
        let tip = app[t]
            .selected()
            .map(|n| self.tooltip_of(n))
            .filter(|s| !s.is_empty());
        app[t].ctl.set_hint(tip.unwrap_or_else(|| "Drag a connection, a table or columns onto a data module or a form; right-click for more.".to_string()));
    }

    /// The filter box (tests type into it).
    pub fn filter_box(&self) -> Option<Handle<ccl::searchbox::SearchBox>> {
        self.filter
    }

    /// The tree's rows, indented by depth (tests).
    pub fn tree_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.tree else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .map(|(n, depth)| {
                format!(
                    "{}{}",
                    "  ".repeat(depth),
                    app[t]
                        .items()
                        .get(n)
                        .map(|n| n.text.clone())
                        .unwrap_or_default()
                )
            })
            .collect()
    }

    /// The rows the tree shows (inside expanded nodes only), indented by depth (tests).
    pub fn visible_tree_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.tree else {
            return Vec::new();
        };
        let items = app[t].items();
        items
            .visible_rows()
            .iter()
            .map(|(n, depth)| {
                let text = items.get(*n).map(|n| n.text.as_str()).unwrap_or_default();
                format!("{}{text}", "  ".repeat(*depth))
            })
            .collect()
    }

    /// The tree and the node of `item` in it (tests: a click on its button).
    pub fn tree_node(&self, item: &DbItem) -> Option<(Handle<TreeView>, NodeId)> {
        let node = self
            .items
            .iter()
            .find(|(_, i)| i == item)
            .map(|(n, _)| *n)?;
        Some((self.tree?, node))
    }

    /// Each node's text with its picture and state picture (tests).
    pub fn tree_images(&self, app: &App) -> Vec<(String, i32, i32)> {
        let Some(t) = self.tree else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, _)| app[t].items().get(n))
            .map(|n| (n.text.clone(), n.image_index, n.state_index))
            .collect()
    }

    fn column_text(t: &TableInfo, c: &ccl::db::schema::ColumnInfo) -> String {
        let mut marks = Vec::new();
        if t.primary_key
            .iter()
            .any(|k| k.eq_ignore_ascii_case(&c.name))
        {
            marks.push("PK".to_string());
        }
        for fk in &t.foreign_keys {
            if let Some(i) = fk
                .columns
                .iter()
                .position(|k| k.eq_ignore_ascii_case(&c.name))
            {
                marks.push(format!(
                    "FK \u{2192} {}.{}",
                    fk.ref_table,
                    fk.ref_columns.get(i).cloned().unwrap_or_default()
                ));
            }
        }
        let marks = if marks.is_empty() {
            String::new()
        } else {
            format!("  [{}]", marks.join(", "))
        };
        format!(
            "{} : {}{}{marks}",
            c.name,
            c.data_type,
            if c.nullable { "" } else { " not null" }
        )
    }

    // ---- making the data module's parts -------------------------------------------------

    /// The application's name for a file database's run-time folder: the
    /// project's package.
    fn app_name(&self) -> String {
        self.project_root
            .as_deref()
            .map(crate::designer::codegen::package_name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "App".to_string())
    }

    /// Makes connection `conn` refer to definition `def` (where CCL has the
    /// connection's `ConnectionDefName`, `ActiveStoredUsage = [auDesignTime]`,
    /// and for a file database `DatabaseLocation` instead of the development
    /// file's path, which stays the definition's).  Whether it took them.
    fn apply_definition(&self, app: &mut App, conn: ComponentId, def: &ConnectionDef) -> bool {
        let app_name = self.app_name();
        let Some(c) = app.get_dyn_mut(conn) else {
            return false;
        };
        if !c.has_prop("ConnectionDefName") {
            return false;
        }
        let _ = c.set_prop("ConnectionDefName", Value::Str(def.name.clone()));
        if c.has_prop("ActiveStoredUsage") {
            let _ = c.set_prop("ActiveStoredUsage", Value::Set(vec!["auDesignTime".into()]));
        }
        if let Some(file) = def.file_name()
            && c.has_prop("DatabaseLocation")
        {
            let _ = c.set_prop(
                "DatabaseLocation",
                Value::Str(format!("$(AppData)/{app_name}/{file}")),
            );
            // The development file is the definition's, not the program's.
            let _ = c.set_prop("DatabaseName", Value::Str(String::new()));
        }
        true
    }

    /// The connection of `root` for definition `def`: one naming it, one
    /// reaching the same database, or a new one.
    fn connection_for(
        &self,
        app: &mut App,
        root: ComponentId,
        def: &ConnectionDef,
    ) -> Result<ComponentId, String> {
        let named = dm::connections(app, root).into_iter().find(|id| {
            app.get_dyn(*id)
                .and_then(|c| c.get_prop("ConnectionDefName"))
                .is_some_and(|v| v.to_text().eq_ignore_ascii_case(&def.name))
        });
        if let Some(id) = named {
            return Ok(id);
        }
        let spec = def
            .spec()
            .ok_or_else(|| format!("{} has an unknown engine ({})", def.name, def.engine))?;
        let before = dm::connections(app, root);
        let id = dm::ensure_connection(app, root, &spec)?;
        let named = self.apply_definition(app, id, def);
        // DB-01: the password of the credential store must not reach the form (.rfm); the
        // designer gets it in memory from `use_for_designing`.
        if named && !before.contains(&id) {
            clear_password(app, id);
        }
        Ok(id)
    }

    /// Makes the connection of `def` and the datasets of `tables` (none:
    /// only the connection) in the designed root, as one undo step; the
    /// connection.
    fn make_in_root(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        def_name: &str,
        tables: Option<Vec<String>>,
    ) -> Result<(ComponentId, GenReport), String> {
        let def = self
            .definition(def_name)
            .ok_or_else(|| format!("no connection named {def_name}"))?;
        let schema = if tables.is_some() {
            Some(self.schema(ide, app, def_name)?)
        } else {
            None
        };
        let root = ide.design_root.ok_or("nothing is being designed")?;
        let module = crate::designer::is_data_module(app, root);
        let this = &*self;
        let r = ide
            .with_surface(app, |app, s| {
                s.checkpoint(app);
                let made = this.connection_for(app, root, &def).and_then(|conn| {
                    match (&schema, &tables) {
                        (Some(sc), Some(t)) => {
                            let options = if t.is_empty() {
                                GenOptions::all(sc)
                            } else {
                                GenOptions {
                                    tables: t.clone(),
                                    ..Default::default()
                                }
                            };
                            dm::generate(app, root, conn, sc, &options).map(|rep| (conn, rep))
                        }
                        _ => Ok((
                            conn,
                            GenReport {
                                connection: app
                                    .get_dyn(conn)
                                    .map(|c| c.name().to_string())
                                    .unwrap_or_default(),
                                ..Default::default()
                            },
                        )),
                    }
                });
                match made {
                    Ok(x) => {
                        s.after_change(app);
                        Ok(x)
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
        // A data module remembers its database for the Data Diagram.
        if module && let Some(sc) = &schema {
            let mut f = ide.load_erd_file(app);
            f.schema = Some(dm::DbSnapshot::of(sc));
            if f.module.is_empty() {
                f.module = app
                    .get_dyn(root)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
            }
            ide.save_erd_file(app, &f);
        }
        Ok(r)
    }

    /// The steps of making a data module of connection `name` ([`create_data_module`] runs them one
    /// after the other; Show Diagram runs one per idle turn so the window repaints and answers
    /// between them): 0 reads the database, 1 makes the module (the project's new unit, or an unsaved
    /// one), 2 generates its datasets, 3 shows the result and the diagram.
    fn module_step(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        name: &str,
        step: usize,
        report: &mut Option<GenReport>,
    ) -> Result<(), String> {
        match step {
            0 => {
                let _busy = crate::perf::busy("data module: read the database");
                self.schema(ide, app, name)?;
            }
            1 => {
                let _busy = crate::perf::busy("data module: make the module");
                if ide.current_project(app).is_some() {
                    ide.new_unit(app, crate::designer::wizards::Wizard::DataModule);
                } else {
                    if !ide.confirm_discard(app) {
                        return Err("canceled".into());
                    }
                    let module = format!("{}Data", crate::designer::dbmodule::pascal(name));
                    ide.design_new_data_module(app, &module);
                }
                if !ide
                    .design_root
                    .is_some_and(|r| crate::designer::is_data_module(app, r))
                {
                    return Err("the data module could not be made".into());
                }
            }
            2 => {
                let _busy = crate::perf::busy("data module: generate the datasets");
                match self
                    .make_in_root(ide, app, name, Some(Vec::new()))
                    .map(|(_, rep)| rep)
                {
                    Ok(rep) => *report = Some(rep),
                    Err(e) => {
                        app.show_message(&format!("The data module could not be made: {e}"));
                        return Err(e);
                    }
                }
            }
            3 => {
                let _busy = crate::perf::busy("data module: show the components");
                // A unit of the project is saved now (its generated datasets are not a change to ask about
                // when another form opens); a module outside a project says it is not saved.
                let saved = ide.current_project(app).is_some();
                if saved {
                    ide.execute(app, IdeCommand::Save);
                }
                if let Some(rep) = report {
                    let note = if saved {
                        ""
                    } else {
                        " Not saved yet: File > Save As..."
                    };
                    ide.set_status(app, format!("{}: {}{note}", rep.connection, rep.summary()));
                }
                ide.database_changed_refresh(app);
            }
            _ => {
                let _busy = crate::perf::busy("data module: show the diagram");
                ide.database_changed_diagram(app);
                if let Some(rep) = report {
                    ide.set_status(app, format!("{}: {}", rep.connection, rep.summary()));
                }
            }
        }
        Ok(())
    }

    /// Create Data Module: a data module (of the project, or a new unsaved
    /// one) with connection `name` and every table of its database.
    pub fn create_data_module(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        name: &str,
    ) -> Result<GenReport, String> {
        let mut report = None;
        for step in 0..MODULE_STEPS {
            self.module_step(ide, app, name, step, &mut report)?;
        }
        report.ok_or_else(|| "the data module could not be made".to_string())
    }

    fn show_diagram(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        let designed = ide
            .design_root
            .filter(|r| crate::designer::is_data_module(app, *r));
        let uses = designed.is_some_and(|r| {
            dm::connections(app, r).into_iter().any(|c| {
                app.get_dyn(c)
                    .and_then(|x| x.get_prop("ConnectionDefName"))
                    .is_some_and(|v| v.to_text().eq_ignore_ascii_case(name))
                    || self
                        .definition(name)
                        .and_then(|d| d.spec())
                        .is_some_and(|s| {
                            ConnectionSpec::of_component(app, c).is_some_and(|x| {
                                x.engine == s.engine && x.database.eq_ignore_ascii_case(&s.database)
                            })
                        })
            })
        });
        if uses {
            // (Opening the diagram brings it up to date.)
            ide.open_data_diagram(app);
        } else {
            // The diagram is a data module's: one is made from the connection, a step at a time (see
            // `idle`), so that the window shows what is going on instead of freezing.
            self.diagram_job = Some(DiagramJob {
                name: name.to_string(),
                step: 0,
                announced: false,
                report: None,
            });
            ide.set_status(app, format!("Making the data diagram of {name}..."));
        }
    }

    /// The data module's context menu: every table of the database its
    /// connection reaches.
    fn add_all_tables(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = ide
            .design_root
            .filter(|r| crate::designer::is_data_module(app, *r))
        else {
            ide.set_status(
                app,
                "Add All Tables works on a data module with a connection.",
            );
            return;
        };
        let conns = dm::connections(app, root);
        let selected = ide
            .with_surface(app, |_, s| s.designer.selection.clone())
            .unwrap_or_default();
        let Some(conn) = selected
            .iter()
            .copied()
            .find(|c| conns.contains(c))
            .or_else(|| conns.first().copied())
        else {
            ide.set_status(
                app,
                "The data module has no connection: drag one from the Database Explorer first.",
            );
            return;
        };
        // The definition it names, else its own settings.
        let def_name = app
            .get_dyn(conn)
            .and_then(|c| c.get_prop("ConnectionDefName"))
            .map(|v| v.to_text())
            .filter(|n| !n.trim().is_empty());
        let schema = match def_name.as_deref() {
            Some(n) => self.schema(ide, app, n),
            None => ConnectionSpec::of_component(app, conn)
                .ok_or_else(|| "not a connection".to_string())
                .and_then(|s| s.schema(app)),
        };
        let schema = match schema {
            Ok(s) => s,
            Err(e) => {
                app.show_message(&format!("Could not read the database: {e}"));
                return;
            }
        };
        match ide.refresh_with(app, conn, &schema) {
            Ok(_) => {
                // Every table, including those a refresh leaves out.
                let r = ide.with_surface(app, |app, s| {
                    s.checkpoint(app);
                    match dm::generate(app, root, conn, &schema, &GenOptions::all(&schema)) {
                        Ok(rep) => {
                            s.after_change(app);
                            Ok(rep)
                        }
                        Err(e) => {
                            s.drop_checkpoint();
                            Err(e)
                        }
                    }
                });
                match r {
                    Some(Ok(rep)) => {
                        ide.set_status(app, format!("{}: {}", rep.connection, rep.summary()))
                    }
                    Some(Err(e)) => {
                        app.show_message(&format!("The tables could not be added: {e}"))
                    }
                    None => {}
                }
                ide.after_database_change(app);
            }
            Err(e) => app.show_message(&format!("The tables could not be added: {e}")),
        }
    }

    fn preview_rows(&mut self, ide: &mut Ide, app: &mut App, name: &str, table: &str) {
        let Some(spec) = self.definition(name).and_then(|d| d.spec()) else {
            return;
        };
        let conn = match spec.make(app) {
            Ok(c) => c,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let f = app.create_form::<ccl::forms::Form>();
        app[f].set_caption(format!("{table}: the first 100 rows"));
        app[f].ctl.set_bounds(200, 160, 760, 420);
        let q = app
            .classes
            .construct(&spec.engine.query_class())
            .map(|c| app.insert_boxed(c, Some(f.id())));
        let Some(q) = q else { return };
        let sql = dm::preview_sql(
            &[format!("SELECT * FROM {}", spec.engine.quote_table(table))],
            100,
        );
        if let Some(c) = app.get_dyn_mut(q) {
            let _ = c.set_prop("Connection", Value::Ref(Some(conn)));
            let _ = c.set_prop("SQL", Value::List(sql));
        }
        match app.open_data_set(q) {
            Ok(()) => {
                let src = app.create::<ccl::db::DataSource>(Some(f.id()));
                app[src].set_data_set(Some(q));
                let g = app.create_control::<ccl::db::DBGrid>(Some(f.id()), f.id());
                if let Some(c) = app.control_mut(g.id()) {
                    c.ctl_mut().set_align(Align::Client);
                }
                app[g].set_data_source(Some(src.id()));
                app.show_modal(f);
            }
            Err(e) => app.show_message(&format!("{table} could not be read: {e}")),
        }
        app.destroy(f.id());
        let _ = ccl::db::transaction::disconnect(app, conn);
        app.destroy(conn);
    }

    // ---- dragging onto the designer ------------------------------------------------------

    /// The designer's class a drop of `item` makes, for the drop outline.
    fn preview_class(&self, app: &App, ide: &Ide, item: &DbItem) -> String {
        let module = ide
            .design_root
            .is_some_and(|r| crate::designer::is_data_module(app, r));
        let engine = self
            .definition(item.connection())
            .and_then(|d| d.engine_kind());
        match (item, module) {
            (DbItem::Connection(_), _) => engine
                .map(|e| e.connection_class())
                .unwrap_or_else(|| "DataSource".into()),
            (DbItem::Table(..) | DbItem::ForeignKey(..), true) | (DbItem::Column(..), true) => {
                engine
                    .map(|e| e.table_class())
                    .unwrap_or_else(|| "DataSource".into())
            }
            (DbItem::Table(..) | DbItem::ForeignKey(..), false) => "DBGrid".into(),
            (DbItem::Column(..), false) => "Edit".into(),
        }
    }

    /// The point of the designed root under `pos` (the IDE's client
    /// coordinates), when it is on it.
    fn design_point(ide: &Ide, app: &App, pos: Point) -> Option<Point> {
        let root = ide.design_root?;
        let origin = app.client_to_form(root, Point::new(0, 0));
        let (w, h) = app
            .control(root)
            .map_or((0, 0), |c| (c.ctl().width(), c.ctl().height()));
        let p = Point::new(pos.x - origin.x, pos.y - origin.y);
        (p.x >= 0 && p.y >= 0 && p.x < w && p.y < h).then_some(p)
    }

    fn item_drag(&mut self, ide: &mut Ide, app: &mut App, a: &TreeItemDragArgs) {
        match a.phase {
            TabDragPhase::Begin => self.dragging = self.item_of(a.node),
            TabDragPhase::Move => {
                let Some(item) = self.dragging.clone() else {
                    return;
                };
                // Over a visual query's canvas the drop is a table for the query, not a component.
                if matches!(
                    item,
                    DbItem::Table(..) | DbItem::Column(..) | DbItem::ForeignKey(..)
                ) && super::qbe::over_canvas(ide, app, a.pos)
                {
                    ide.with_surface(app, |app, s| s.set_drop_preview(app, None));
                    return;
                }
                if matches!(
                    item,
                    DbItem::Table(..) | DbItem::Column(..) | DbItem::ForeignKey(..)
                ) && ide.erd_hit(app, a.pos)
                {
                    ide.with_surface(app, |app, s| s.set_drop_preview(app, None));
                    return;
                }
                let class = self.preview_class(app, ide, &item);
                let target = Self::design_point(ide, app, a.pos);
                ide.with_surface(app, |app, s| {
                    s.set_drop_preview(app, target.map(|p| (class.as_str(), p)))
                });
            }
            TabDragPhase::Drop => {
                ide.with_surface(app, |app, s| s.set_drop_preview(app, None));
                let Some(item) = self.dragging.take() else {
                    return;
                };
                // Columns: every column selected of the dragged one's table.
                let items = match &item {
                    DbItem::Column(c, t, _) => {
                        let mut v: Vec<DbItem> = self
                            .selected_items(app)
                            .into_iter()
                            .filter(
                                |i| matches!(i, DbItem::Column(c2, t2, _) if c2 == c && t2 == t),
                            )
                            .collect();
                        if !v.contains(&item) {
                            v = vec![item.clone()];
                        }
                        v
                    }
                    _ => vec![item],
                };
                if items.iter().all(|i| {
                    matches!(
                        i,
                        DbItem::Table(..) | DbItem::Column(..) | DbItem::ForeignKey(..)
                    )
                }) && super::qbe::drop_on_canvas(ide, app, &items, a.pos)
                {
                    return;
                }
                // Onto the Data Diagram: the table joins the module (its datasets, and so its box).
                if let [DbItem::Table(c, t) | DbItem::ForeignKey(c, t, _)] = items.as_slice()
                    && ide.erd_hit(app, a.pos)
                {
                    match self.make_in_root(ide, app, c, Some(vec![t.clone()])) {
                        Ok(_) => {
                            ide.refresh(app);
                            ide.data_diagram_refresh(app);
                            ide.set_status(
                                app,
                                format!("Added {t} to the data module and its diagram."),
                            );
                        }
                        Err(e) => ide.set_status(app, e),
                    }
                    return;
                }
                // Onto a SQL script: the names.
                if items
                    .iter()
                    .all(|i| matches!(i, DbItem::Table(..) | DbItem::Column(..)))
                    && super::sqleditor::drop_on_editor(ide, app, &items, a.pos)
                {
                    return;
                }
                let _ = self.drop_items(ide, app, &items, a.pos);
            }
            TabDragPhase::Cancel => {
                self.dragging = None;
                ide.with_surface(app, |app, s| s.set_drop_preview(app, None));
            }
        }
    }

    /// Drops `items` (one connection or table, or columns of one table) at
    /// `pos` (the IDE's client coordinates) on the designer; what it
    /// made.  The tree's drag ends here; tests call it directly.
    pub fn drop_items(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        items: &[DbItem],
        pos: Point,
    ) -> Result<Vec<ComponentId>, String> {
        let Some(first) = items.first().cloned() else {
            return Ok(Vec::new());
        };
        let Some(p) = Self::design_point(ide, app, pos) else {
            ide.set_status(
                app,
                "Drop it on the data module or the form being designed.",
            );
            return Err("not on the designer".into());
        };
        let root = ide.design_root.ok_or("nothing is being designed")?;
        let module = crate::designer::is_data_module(app, root);
        let r = match (&first, module) {
            (DbItem::Connection(c), true) => self
                .make_in_root(ide, app, c, None)
                .map(|(conn, _)| vec![conn]),
            (DbItem::Connection(c), false) => {
                let ask = app.message_dlg("Database Explorer", &format!("Connections live in data modules (shared by every form).\n\nCreate a data module with {c} and its tables?"), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
                if ask != ModalResult::Yes {
                    return Ok(Vec::new());
                }
                self.create_data_module(ide, app, c).map(|_| Vec::new())
            }
            (DbItem::Table(c, t) | DbItem::ForeignKey(c, t, _), true)
            | (DbItem::Column(c, t, _), true) => self
                .make_in_root(ide, app, c, Some(vec![t.clone()]))
                .map(|(conn, _)| vec![conn]),
            (DbItem::Table(c, t) | DbItem::ForeignKey(c, t, _), false) => {
                self.table_on_form(ide, app, c, t, p)
            }
            (DbItem::Column(c, t, _), false) => {
                let cols: Vec<String> = items
                    .iter()
                    .filter_map(|i| {
                        if let DbItem::Column(_, _, col) = i {
                            Some(col.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                self.columns_on_form(ide, app, c, t, &cols, p)
            }
        };
        match &r {
            Ok(made) if !made.is_empty() => {
                ide.refresh(app);
                ide.set_status(
                    app,
                    format!(
                        "Made {}.",
                        made.iter()
                            .map(|id| app.debug_name(*id))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
            }
            Err(e) => ide.set_status(app, e.clone()),
            _ => {}
        }
        r
    }

    /// The dataset that shows table `table` of connection `conn` for the
    /// designed form: one of the form's, or of a data module loaded beside
    /// it (by its table name and its connection's definition or database).
    fn data_set_for(
        &self,
        app: &App,
        root: ComponentId,
        conn: &str,
        table: &str,
    ) -> Option<ComponentId> {
        let def = self.definition(conn)?;
        let spec = def.spec()?;
        let mut roots = vec![root];
        roots.extend(
            crate::designer::livedata::module_copies()
                .into_iter()
                .map(|(_, r)| r),
        );
        for r in roots {
            for (ds, tname) in dm::table_data_sets(app, r) {
                if !tname.eq_ignore_ascii_case(table)
                    && !tname.rsplit('.').next().is_some_and(|n| {
                        n.eq_ignore_ascii_case(table.rsplit('.').next().unwrap_or(table))
                    })
                {
                    continue;
                }
                let Some(c) = app
                    .get_dyn(ds)
                    .and_then(|x| x.get_prop("Connection"))
                    .and_then(|v| v.as_ref().flatten())
                else {
                    continue;
                };
                let by_name = app
                    .get_dyn(c)
                    .and_then(|x| x.get_prop("ConnectionDefName"))
                    .is_some_and(|v| v.to_text().eq_ignore_ascii_case(&def.name));
                let same = ConnectionSpec::of_component(app, c).is_some_and(|s| {
                    s.engine == spec.engine
                        && (s.database.eq_ignore_ascii_case(&spec.database) || by_name)
                });
                if by_name || same {
                    return Some(ds);
                }
            }
        }
        None
    }

    /// A table dropped on a form: a `DBGrid` bound to it, at `p`.
    fn table_on_form(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        table: &str,
        p: Point,
    ) -> Result<Vec<ComponentId>, String> {
        let root = ide.design_root.ok_or("nothing is being designed")?;
        // The schema is read before the undo step starts.
        self.schema(ide, app, conn)?;
        let mut this = std::mem::take(self);
        let r = ide.with_surface(app, |app, s| {
            s.checkpoint(app);
            let n = s.designer.undo.len();
            let made = (|| -> Result<Vec<ComponentId>, String> {
                let ds = this.ensure_form_data_set_quiet(app, root, conn, table)?;
                let source = dm::source_of(
                    app,
                    app.get_dyn(ds)
                        .and_then(|c| c.base().owner())
                        .unwrap_or(root),
                    ds,
                )
                .ok_or("the dataset has no DataSource")?;
                let grid = s.add_component(app, "DBGrid", p).ok_or_else(|| {
                    s.designer
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "the grid could not be made".into())
                })?;
                let src_name = crate::designer::inspector::ref_name(app, root, source);
                s.set_properties(app, grid, &[("DataSource".to_string(), src_name)])?;
                Ok(vec![grid])
            })();
            s.designer.undo.truncate(n);
            match made {
                Ok(v) => {
                    s.after_change(app);
                    Ok(v)
                }
                Err(e) => {
                    if let Some(before) = s.designer.undo.pop() {
                        let _ = s.restore(app, &before);
                    }
                    Err(e)
                }
            }
        });
        *self = this;
        r.ok_or("no designer")?
    }

    /// Columns dropped on a form: labeled controls bound to them, at `p`.
    fn columns_on_form(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        table: &str,
        cols: &[String],
        p: Point,
    ) -> Result<Vec<ComponentId>, String> {
        let root = ide.design_root.ok_or("nothing is being designed")?;
        self.schema(ide, app, conn)?;
        let mut this = std::mem::take(self);
        let r = ide.with_surface(app, |app, s| {
            s.checkpoint(app);
            let n = s.designer.undo.len();
            let made = (|| -> Result<Vec<ComponentId>, String> {
                let ds = this.ensure_form_data_set_quiet(app, root, conn, table)?;
                let owner = app
                    .get_dyn(ds)
                    .and_then(|c| c.base().owner())
                    .unwrap_or(root);
                let source = dm::source_of(app, owner, ds).unwrap_or(ds);
                let drops = s.drop_fields(app, source, cols, p)?;
                Ok(drops.iter().map(|d| d.control).collect())
            })();
            s.designer.undo.truncate(n);
            match made {
                Ok(v) => {
                    s.after_change(app);
                    Ok(v)
                }
                Err(e) => {
                    if let Some(before) = s.designer.undo.pop() {
                        let _ = s.restore(app, &before);
                    }
                    Err(e)
                }
            }
        });
        *self = this;
        r.ok_or("no designer")?
    }

    /// The dataset of `table` for the form: a data module's when one has
    /// it, else one made on the form (with the connection), from the schema
    /// read already (inside the caller's undo step).
    fn ensure_form_data_set_quiet(
        &mut self,
        app: &mut App,
        root: ComponentId,
        conn: &str,
        table: &str,
    ) -> Result<ComponentId, String> {
        if let Some(ds) = self.data_set_for(app, root, conn, table) {
            return Ok(ds);
        }
        let def = self
            .definition(conn)
            .ok_or_else(|| format!("no connection named {conn}"))?;
        let schema = self
            .schemas
            .iter()
            .find(|(n, _)| *n == conn.to_ascii_lowercase())
            .map(|(_, s)| s.clone())
            .ok_or("the database was not read")??;
        let c = self.connection_for(app, root, &def)?;
        dm::generate(
            app,
            root,
            c,
            &schema,
            &GenOptions {
                tables: vec![table.to_string()],
                lookups: false,
                master_detail: false,
                ..Default::default()
            },
        )?;
        self.data_set_for(app, root, conn, table)
            .ok_or_else(|| format!("{table} was not found in {conn}'s database"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::credstore::{self, CredStore, Keyring};
    use crate::designer::datamodule::DataModuleDesign;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// A keyring that lives in memory.
    struct Memory(Mutex<HashMap<String, String>>);
    impl Keyring for Memory {
        fn label(&self) -> &'static str {
            "memory"
        }
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().get(name).cloned())
        }
        fn set(&self, name: &str, secret: &str) -> Result<(), String> {
            self.0.lock().unwrap().insert(name.into(), secret.into());
            Ok(())
        }
        fn remove(&self, name: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    #[test]
    fn explorer_connection_keeps_no_password_in_the_form() {
        let dir = std::env::temp_dir().join(format!("ff-db01-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        credstore::replace_store(CredStore::new(
            &dir,
            Some(Box::new(Memory(Mutex::new(HashMap::new())))),
        ));
        credstore::save("DB01Shop", "s3cret-DB01").unwrap();
        let def = ConnectionDef {
            name: "DB01Shop".into(),
            engine: "postgres".into(),
            host: "db.example".into(),
            database: "shop".into(),
            user: "u".into(),
            ..Default::default()
        };
        assert_eq!(
            def.spec().unwrap().password,
            "s3cret-DB01",
            "the spec has it"
        );
        let mut app = App::headless();
        let root = app.create::<DataModuleDesign>(None).id();
        let f = DbExplorerFeature::default();
        let id = f.connection_for(&mut app, root, &def).unwrap();
        let c = app.get_dyn(id).unwrap();
        assert_eq!(
            c.get_prop("ConnectionDefName").unwrap().to_text(),
            "DB01Shop"
        );
        assert_eq!(
            c.get_prop("Password").unwrap().to_text(),
            "",
            "no password in the form"
        );
        // CCL still gets it, in memory.
        conndefs::use_for_designing(std::slice::from_ref(&def));
        ccl::db::conndefs::set_definition_files(Some(Vec::new()));
        let d = ccl::db::conndefs::definition("DB01Shop", true)
            .unwrap()
            .expect("the definition");
        assert_eq!(d.get("Password"), Some("s3cret-DB01"));
        assert!(
            !def.to_ccl().get("Password").is_some_and(|p| !p.is_empty()),
            "to_ccl stays clean"
        );
    }
}
