//! What the navigator does with an object: its context menu, the keys of its tree (F2, F4, F5,
//! Delete), Properties, Generate SQL, Copy, Rename / Drop / Truncate / Duplicate and the
//! maintenance commands (every one that writes goes through the designer's script preview),
//! Compare, Find in Database, the data search, server information, favorites, connection
//! settings and the import and export of definitions.

use std::cell::Cell;
use std::rc::Rc;

use ccl::comctrls::TreeView;
use ccl::menus::PopupMenu;

use super::sqlgen::{self as sg, Kind};
use super::*;
use crate::designer::dbmodule::DbEngine;
use crate::designer::ide::features::dbdesigner::script::{self, Choice};
use crate::designer::ide::features::dbdesigner::ui;
use crate::designer::ide::features::sqleditor::SqlEditorFeature;
use crate::sqltools::ddl::{Risk, RiskLevel, Script};

/// A node of the tree that is not a database object the rest of the IDE knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Extra {
    /// A folder of connections (its `/` path).
    Folder(String),
    /// The Favorites folder.
    Favorites,
    /// A group of sequences, routines or triggers of a connection.
    Group(String, &'static str),
    /// A sequence, routine, trigger or index: the connection, its kind, its name.
    Object(String, &'static str, String),
}

/// Asks for a line of text in a box that fits its prompt: whether the user pressed OK.
fn input_query(app: &mut App, title: &str, prompt: &str, value: &mut String) -> bool {
    match crate::designer::ide::code::input_dialog(app, title, prompt, value) {
        Some(v) => {
            *value = v;
            true
        }
        None => false,
    }
}

// ---- the popup menu --------------------------------------------------------------------------------

enum Entry {
    Item(&'static str, &'static str),
    Sub(&'static str, &'static [Entry]),
    Sep,
}
use Entry::*;

const MENU: &[Entry] = &[
    Item("&New Connection...", NEW),
    Item("&Edit Connection...", EDIT),
    Item("Connection &Settings...", CONN_SETTINGS),
    Item("&Test Connection", TEST),
    Item("&Refresh", REFRESH),
    Item("Add Sample Data&base...", super::super::demodb::ADD),
    Sep,
    Item("Create &Data Module", CREATE_MODULE),
    Item("Show Di&agram", DIAGRAM),
    Item("&Favorite", FAVORITE),
    Sep,
    Sub(
        "&Open",
        &[
            Item("Open SQL &Editor", "SqlEditor.OpenOnSelected"),
            Item("SE&LECT the First Rows", "SqlEditor.SelectTop"),
            Item("Pre&view Rows", PREVIEW),
            Item("&Properties", PROPERTIES),
        ],
    ),
    Item("&Generate SQL...", GENERATE),
    Sub(
        "&Copy",
        &[
            Item("&Name", COPY_NAME),
            Item("&Qualified Name", COPY_QUALIFIED),
            Item("&DDL", COPY_DDL),
        ],
    ),
    Sub(
        "&Manage",
        &[
            Item("&Rename", RENAME),
            Item("Du&plicate Table...", DUPLICATE),
            Item("Duplicate &Connection", DUPLICATE_CONN),
            Item("&Drop...", DROP),
            Item("&Truncate...", TRUNCATE),
        ],
    ),
    Sub(
        "&Utilities",
        &[
            Item("&Find in Database...", FIND_OBJECTS),
            Item("Search &Data...", SEARCH_DATA),
            Item("&Server Information...", SERVER_INFO),
            Item("Ma&intenance...", MAINTENANCE),
            Item("&Compare Tables", COMPARE),
            Item("Show Table Dia&gram", TABLE_DIAGRAM),
            Sep,
            Item("Design &Table...", "DbDesigner.DesignTable"),
            Item("&New Table...", "DbDesigner.NewTable"),
            Item("Compare Sc&hemas...", "DbDesigner.CompareSchemas"),
            Item("Schema Diagram (&Edit)...", "DbDesigner.SchemaDiagram"),
            Item("Docu&ment the Schema...", "DbDesigner.DocumentSchema"),
            Item(
                "Create Script of the Data&base...",
                "DbDesigner.ScriptDatabase",
            ),
            Item(
                "Copy Table to Another C&onnection...",
                "DbDesigner.CopyTable",
            ),
            Item("New &Visual Query...", super::super::qbe::NEW),
            Item("&Query This Table Visually", super::super::qbe::FROM_TABLE),
        ],
    ),
    Sub(
        "Da&ta",
        &[
            Item(
                "&View and Edit the Data",
                super::super::datatools::VIEW_DATA,
            ),
            Item("&Export Data...", super::super::datatools::EXPORT_DATA),
            Item("&Import Data...", super::super::datatools::IMPORT_DATA),
            Item(
                "&Transfer Data to Another Connection...",
                super::super::datatools::TRANSFER_DATA,
            ),
            Item(
                "&Compare Data with Another Table...",
                super::super::datatools::COMPARE_DATA,
            ),
            Item("&Generate Test Data...", super::super::datatools::MOCK_DATA),
            Item(
                "Generate Test Data for Se&veral Tables...",
                super::super::datagen::OPEN,
            ),
            Item(
                "Column &Statistics...",
                super::super::datatools::PROFILE_DATA,
            ),
        ],
    ),
    Sub(
        "&Import/Export",
        &[
            Item("&Export Connections...", EXPORT_CONNS),
            Item("&Import Connections...", IMPORT_CONNS),
            Item("Import from &DBeaver...", IMPORT_DBEAVER),
        ],
    ),
    Sep,
    Item("De&lete Connection", DELETE),
];

/// What the selected node is, for the menu: items that cannot act on it gray out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    /// Nothing is picked (or the menu could not ask).
    Nothing,
    Connection,
    Table,
    Column,
    Folder,
    Group,
    Object,
    /// Could not tell: everything stays enabled.
    Unknown,
}

/// Whether menu command `cmd` can act on a node of `scope`.
pub(super) fn applies(cmd: &str, scope: Scope) -> bool {
    use Scope::*;
    if scope == Unknown {
        return true;
    }
    let has_conn = matches!(scope, Connection | Table | Column | Group | Object);
    let table = matches!(scope, Table | Column);
    match cmd {
        // Only a connection's own commands.
        EDIT | TEST | CONN_SETTINGS | DUPLICATE_CONN | DELETE | CREATE_MODULE | DIAGRAM => {
            scope == Connection
        }
        // A table or view (a column or key stands for its table).
        PREVIEW | COPY_NAME | COPY_QUALIFIED | COPY_DDL | RENAME | DUPLICATE | DROP | TRUNCATE
        | COMPARE | TABLE_DIAGRAM | MAINTENANCE | GENERATE | PROPERTIES => {
            if matches!(cmd, COPY_NAME | COPY_QUALIFIED) {
                table || matches!(scope, Connection | Object)
            } else if matches!(cmd, COPY_DDL | RENAME | DROP | PROPERTIES | GENERATE) {
                table || scope == Object
            } else {
                table
            }
        }
        FAVORITE => matches!(scope, Connection | Table | Column),
        FIND_OBJECTS | SEARCH_DATA | SERVER_INFO => has_conn,
        "SqlEditor.OpenOnSelected"
        | "DbDesigner.NewTable"
        | "DbDesigner.CompareSchemas"
        | "DbDesigner.SchemaDiagram"
        | "DbDesigner.DocumentSchema"
        | "DbDesigner.ScriptDatabase" => has_conn,
        "SqlEditor.SelectTop" | "DbDesigner.DesignTable" | "DbDesigner.CopyTable" => table,
        c if c == super::super::qbe::FROM_TABLE => table,
        c if c == super::super::datagen::OPEN => has_conn,
        c if c.starts_with("DataTools.") => table,
        // Connections, folders, the sample database, a visual query, Refresh: always.
        _ => true,
    }
}

/// The leaves of the popup (item, command) and, per sub-menu, its leaves.
#[derive(Default)]
struct Built {
    leaves: Vec<(ComponentId, &'static str)>,
    subs: Vec<(ComponentId, Vec<ComponentId>)>,
}

fn add_entries(
    app: &mut App,
    me: ComponentId,
    parent: ComponentId,
    entries: &[Entry],
    built: &mut Built,
) -> Vec<ComponentId> {
    let mut mine = Vec::new();
    for e in entries {
        match e {
            Sep => {
                app.create_menu_item(Some(me), parent, "-");
            }
            Item(caption, cmd) => {
                let item = app.create_menu_item(Some(me), parent, caption);
                let cmd = *cmd;
                app[item].on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
                    });
                });
                built.leaves.push((item.id(), cmd));
                mine.push(item.id());
            }
            Sub(caption, sub) => {
                let item = app.create_menu_item(Some(me), parent, caption);
                let kids = add_entries(app, me, item.id(), sub, built);
                built.subs.push((item.id(), kids.clone()));
                mine.extend(kids);
            }
        }
    }
    mine
}

/// The tree's context menu: its items gray out when the node under the
/// pointer (a right click selects it) cannot take them.
pub(super) fn build_popup(app: &mut App, me: ComponentId) -> ComponentId {
    let popup = app.create::<PopupMenu>(Some(me)).id();
    let mut built = Built::default();
    add_entries(app, me, popup, MENU, &mut built);
    let Built { leaves, subs } = built;
    app.get_mut::<PopupMenu>(popup)
        .unwrap()
        .on_popup
        .set(move |app, _, _| {
            let scope =
                with_feature::<DbExplorerFeature, _>(app, me, |f, _, app| f.menu_scope(app))
                    .unwrap_or(Scope::Unknown);
            let on: Vec<(ComponentId, bool)> = leaves
                .iter()
                .map(|(id, cmd)| (*id, applies(cmd, scope)))
                .collect();
            for (id, ok) in &on {
                if let Some(m) = app.get_mut::<ccl::menus::MenuItem>(*id) {
                    m.set_enabled(*ok);
                }
            }
            for (sub, kids) in &subs {
                let ok = kids
                    .iter()
                    .any(|k| on.iter().any(|(id, ok)| id == k && *ok));
                if let Some(m) = app.get_mut::<ccl::menus::MenuItem>(*sub) {
                    m.set_enabled(ok);
                }
            }
        });
    popup
}

impl DbExplorerFeature {
    /// What the selected node is, for the context menu.
    pub(super) fn menu_scope(&self, app: &App) -> Scope {
        let Some(node) = self.tree.and_then(|t| app[t].selected()) else {
            return Scope::Nothing;
        };
        if let Some(item) = self.item_of(node) {
            return match item {
                DbItem::Connection(_) => Scope::Connection,
                DbItem::Table(..) => Scope::Table,
                DbItem::Column(..) | DbItem::ForeignKey(..) => Scope::Column,
            };
        }
        match self.extra.iter().find(|(n, _)| *n == node) {
            Some((_, Extra::Group(..))) => Scope::Group,
            Some((_, Extra::Object(..))) => Scope::Object,
            Some((_, Extra::Folder(_) | Extra::Favorites)) => Scope::Folder,
            None => Scope::Nothing,
        }
    }
}

/// F2 renames, F4 shows the properties, F5 refreshes, Delete drops (or deletes a connection).
pub(super) fn wire_keys(app: &mut App, me: ComponentId, tree: Handle<TreeView>) {
    app[tree].ctl.on_key_down.set(move |app, sender, a| {
        let Some(key) = a.key else { return };
        if a.shift.contains(ShiftKey::Ctrl) || a.shift.contains(ShiftKey::Alt) {
            return;
        }
        let cmd = match key {
            VirtualKey(0x71) => RENAME,
            VirtualKey(0x73) => PROPERTIES,
            VirtualKey(0x74) => REFRESH,
            VirtualKey::DELETE => DROP,
            _ => return,
        };
        a.key = None;
        let sid = sender.base().id();
        app.defer_until_back(sid, move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
            });
        });
    });
    // A double click on a table opens its data (a connection or a column keeps its tree behavior).
    app[tree].ctl.on_dbl_click.set(move |app, sender, _| {
        let sid = sender.base().id();
        app.defer_until_back(sid, move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                let is_table = ide
                    .with_feature::<DbExplorerFeature, _>(app, |f, _, app| {
                        matches!(f.selected_item(app), Some(DbItem::Table(..)))
                    })
                    .unwrap_or(false);
                if is_table {
                    ide.execute(
                        app,
                        IdeCommand::Ext(ExtCommand(super::super::datatools::VIEW_DATA)),
                    );
                }
            });
        });
    });
}

// ---- favorites ---------------------------------------------------------------------------------------

const FAVORITES_KEY: &str = "dbexplorer.favorites";

fn esc(s: &str) -> String {
    s.replace('%', "%25")
        .replace('|', "%7C")
        .replace('\t', "%09")
}

fn unesc(s: &str) -> String {
    s.replace("%09", "\t")
        .replace("%7C", "|")
        .replace("%25", "%")
}

/// `connection` or `connection\ttable` for an item (columns and keys favor their table).
pub(super) fn favorite_key(item: &DbItem) -> String {
    match item {
        DbItem::Connection(c) => esc(c),
        DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _) => {
            format!("{}\t{}", esc(c), esc(t))
        }
    }
}

pub(super) fn favorite_item(key: &str) -> Option<DbItem> {
    match key.split_once('\t') {
        Some((c, t)) => Some(DbItem::Table(unesc(c), unesc(t))),
        None if !key.is_empty() => Some(DbItem::Connection(unesc(key))),
        None => None,
    }
}

/// What a favorite is called in the tree.
pub(super) fn item_label(item: &DbItem) -> String {
    match item {
        DbItem::Connection(c) => c.clone(),
        DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _) => {
            format!("{t}  ({c})")
        }
    }
}

/// A line diff of two texts: `- old`, `+ new`, `  same`, from the longest common subsequence.
pub fn diff_lines(a: &str, b: &str) -> Vec<String> {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let mut lcs = vec![vec![0usize; y.len() + 1]; x.len() + 1];
    for i in (0..x.len()).rev() {
        for j in (0..y.len()).rev() {
            lcs[i][j] = if x[i] == y[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < x.len() && j < y.len() {
        if x[i] == y[j] {
            out.push(format!("  {}", x[i]));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            out.push(format!("- {}", x[i]));
            i += 1;
        } else {
            out.push(format!("+ {}", y[j]));
            j += 1;
        }
    }
    out.extend(x[i..].iter().map(|l| format!("- {l}")));
    out.extend(y[j..].iter().map(|l| format!("+ {l}")));
    out
}

/// The selected table, with everything the commands on it need.
struct Target {
    conn: String,
    def: ConnectionDef,
    engine: DbEngine,
    table: TableInfo,
    schema: Schema,
}

impl DbExplorerFeature {
    pub(super) fn load_favorites(&mut self, ide: &Ide) {
        self.favorites = ide
            .feature_setting(FAVORITES_KEY)
            .map(|v| {
                v.split('|')
                    .filter(|k| !k.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
    }

    fn save_favorites(&self, ide: &mut Ide, app: &mut App) {
        ide.set_feature_setting(app, FAVORITES_KEY, self.favorites.join("|"));
    }

    fn selected_target(&mut self, ide: &mut Ide, app: &mut App, what: &str) -> Option<Target> {
        let item = self.selected_item(app);
        let Some(DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _)) =
            item
        else {
            ide.set_status(
                app,
                format!("Select a table or view in the Database Explorer, then {what}."),
            );
            return None;
        };
        let def = self.definition(&c)?;
        let engine = def.engine_kind()?;
        let schema = match self.schema(ide, app, &c) {
            Ok(s) => s,
            Err(e) => {
                ide.set_status(app, format!("{c}: {e}"));
                return None;
            }
        };
        let table = schema.table(&t)?.clone();
        Some(Target {
            conn: c,
            def,
            engine,
            table,
            schema,
        })
    }

    /// Opens a SQL script on `conn` holding `sql` (run now when `run`).
    pub(super) fn open_sql(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        sql: &str,
        run: bool,
    ) {
        let conn = conn.to_string();
        let sql = sql.to_string();
        let me = ide.component_id();
        // This feature is busy while it handles the command: the editor is opened right after.
        app.defer_until_back(me, move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.with_feature::<SqlEditorFeature, _>(app, |f, ide, app| {
                    f.open_text(ide, app, &conn, &sql, run);
                });
            });
        });
    }

    pub(super) fn navigator_command(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            PROPERTIES => self.properties(ide, app),
            RENAME => self.rename(ide, app),
            DROP => self.drop_object(ide, app),
            TRUNCATE => self.truncate(ide, app),
            DUPLICATE => self.duplicate(ide, app),
            MAINTENANCE => self.maintenance(ide, app),
            GENERATE => self.generate(ide, app),
            COPY_NAME | COPY_QUALIFIED | COPY_DDL => self.copy(ide, app, id),
            COMPARE => self.compare(ide, app),
            FIND_OBJECTS => self.find_objects(ide, app),
            SEARCH_DATA => self.search_data(ide, app),
            SERVER_INFO => self.server_info(ide, app),
            FAVORITE => self.toggle_favorite(ide, app),
            CONN_SETTINGS => self.connection_settings(ide, app),
            DUPLICATE_CONN => self.duplicate_connection(ide, app),
            EXPORT_CONNS => self.export_connections(ide, app),
            IMPORT_CONNS => self.import_connections(ide, app, false),
            IMPORT_DBEAVER => self.import_connections(ide, app, true),
            COLLAPSE_ALL => self.collapse_all(app),
            TABLE_DIAGRAM => self.table_diagram(ide, app),
            _ => {}
        }
    }

    fn collapse_all(&mut self, app: &mut App) {
        let Some(t) = self.tree else { return };
        let nodes: Vec<NodeId> = app[t].items().iter_depth_first().map(|(n, _)| n).collect();
        for n in nodes {
            if let Some(x) = app[t].items_mut().get_mut(n) {
                x.expanded = false;
            }
        }
        app[t].ctl.invalidate();
    }

    // ---- reading ------------------------------------------------------------------------------------------

    fn properties(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.selected_target(ide, app, "open its properties (F4)") else {
            return;
        };
        let cat = self
            .catalogs
            .iter()
            .find(|(n, _)| *n == t.conn.to_ascii_lowercase())
            .map(|(_, c)| c.clone())
            .unwrap_or_default();
        props::show(app, &t.def, &t.schema, &t.table, &cat);
    }

    fn copy(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        let item = self.selected_item(app);
        let text = match (id, &item) {
            (COPY_DDL, _) => {
                let Some(t) = self.selected_target(ide, app, "copy its DDL") else {
                    return;
                };
                props::ddl_text(app, &t.def, t.engine, &t.table)
            }
            (_, Some(DbItem::Connection(c))) => c.clone(),
            (_, Some(DbItem::Column(c, t, col))) => {
                let e = self
                    .definition(c)
                    .and_then(|d| d.engine_kind())
                    .unwrap_or(DbEngine::Sqlite);
                if id == COPY_QUALIFIED {
                    format!("{}.{}", e.quote_table(t), e.quote(col))
                } else {
                    col.clone()
                }
            }
            (_, Some(DbItem::Table(c, t) | DbItem::ForeignKey(c, t, _))) => {
                let e = self
                    .definition(c)
                    .and_then(|d| d.engine_kind())
                    .unwrap_or(DbEngine::Sqlite);
                if id == COPY_QUALIFIED {
                    e.quote_table(t)
                } else {
                    ccl::db::schema::split_table_name(t).1
                }
            }
            _ => {
                ide.set_status(app, "Select an object in the Database Explorer first.");
                return;
            }
        };
        app.set_clipboard_text(&text);
        ide.set_status(app, format!("Copied {} characters.", text.chars().count()));
    }

    fn generate(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.selected_target(ide, app, "generate SQL for it") else {
            return;
        };
        let items: Vec<String> = Kind::ALL.iter().map(|(_, c)| c.to_string()).collect();
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Generate SQL",
            "Which statement?",
            items,
            false,
        ) else {
            return;
        };
        let sql = sg::generate(Kind::ALL[k].0, t.engine, &t.table);
        self.open_sql(ide, app, &t.conn, &sql, false);
    }

    fn compare(&mut self, ide: &mut Ide, app: &mut App) {
        let picked: Vec<(String, String)> = self
            .selected_items(app)
            .into_iter()
            .filter_map(|i| {
                if let DbItem::Table(c, t) = i {
                    Some((c, t))
                } else {
                    None
                }
            })
            .collect();
        if picked.len() != 2 {
            ide.set_status(
                app,
                "Select two tables (Ctrl+click) in the Database Explorer to compare their DDL.",
            );
            return;
        }
        let mut texts = Vec::new();
        for (c, t) in &picked {
            let Some(def) = self.definition(c) else {
                return;
            };
            let Some(e) = def.engine_kind() else { return };
            let Ok(schema) = self.schema(ide, app, c) else {
                return;
            };
            let Some(info) = schema.table(t).cloned() else {
                return;
            };
            texts.push(props::ddl_text(app, &def, e, &info));
        }
        let lines = diff_lines(&texts[0], &texts[1]);
        let same = lines.iter().all(|l| l.starts_with("  "));
        let body = if same {
            "The two definitions are the same.".to_string()
        } else {
            lines.join("\n")
        };
        view::text_dialog(
            app,
            &format!("{} \u{2194} {}", picked[0].1, picked[1].1),
            &format!(
                "- only in {} ({}); + only in {} ({})",
                picked[0].1, picked[0].0, picked[1].1, picked[1].0
            ),
            &body,
        );
    }

    fn table_diagram(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .selected_target(ide, app, "see it in the schema diagram")
            .is_some()
        {
            // After this command: the diagram looks the selection up in this feature, which is running now.
            ide.queue_feature_command("DbDesigner.SchemaDiagram");
        }
    }

    // ---- searching ----------------------------------------------------------------------------------------

    fn find_objects(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(conn) = self.selected_item(app).map(|i| i.connection().to_string()) else {
            ide.set_status(app, "Select a connection in the Database Explorer first.");
            return;
        };
        let mut pattern = String::new();
        if !input_query(
            app,
            "Find in database",
            "Name to find (* and ? are wildcards; start with type: to search column types)",
            &mut pattern,
        ) || pattern.trim().is_empty()
        {
            return;
        }
        let Ok(schema) = self.schema(ide, app, &conn) else {
            return;
        };
        let cat = self
            .catalogs
            .iter()
            .find(|(n, _)| *n == conn.to_ascii_lowercase())
            .map(|(_, c)| c.clone())
            .unwrap_or_default();
        let (pat, scope) = match pattern.trim().strip_prefix("type:") {
            Some(rest) => (
                rest.trim().to_string(),
                search::Scope {
                    types: true,
                    columns: false,
                    tables: false,
                    indexes: false,
                    others: false,
                },
            ),
            None => (pattern.trim().to_string(), search::Scope::default()),
        };
        let hits = search::find_objects(&schema, &cat, &pat, scope);
        if hits.is_empty() {
            ide.set_status(app, format!("{conn}: nothing is called {pat}."));
            return;
        }
        let rows: Vec<Vec<String>> = hits
            .iter()
            .map(|h| vec![h.kind.to_string(), h.name.clone(), h.detail.clone()])
            .collect();
        let chosen = view::table_dialog(
            app,
            &format!("Find in {conn}: {pat}"),
            &format!(
                "{} found; Open selects the table in the explorer.",
                hits.len()
            ),
            &[("Kind", 100), ("Name", 260), ("Where", 420)],
            &rows,
            Some("&Open"),
        );
        if let Some(k) = chosen
            && !hits[k].table.is_empty()
        {
            self.select_item(app, &DbItem::Table(conn, hits[k].table.clone()));
        }
    }

    fn search_data(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(conn) = self.selected_item(app).map(|i| i.connection().to_string()) else {
            ide.set_status(app, "Select a connection in the Database Explorer first.");
            return;
        };
        let mut needle = String::new();
        if !input_query(
            app,
            "Search the data",
            "Text to find in the text columns of every table (% and _ are taken literally)",
            &mut needle,
        ) || needle.is_empty()
        {
            return;
        }
        let (Some(def), Ok(schema)) = (self.definition(&conn), self.schema(ide, app, &conn)) else {
            return;
        };
        let Some(engine) = def.engine_kind() else {
            return;
        };
        let tables = search::text_columns(&schema, false);
        // A small window with a Cancel button, the program's messages going between the tables.
        let f = ui::form(app, &format!("Searching {conn}"), 460, 120);
        let top = ui::panel(app, f, f, Align::Client, 0);
        let label = ui::label(app, f, top, "", 14, 14, 420);
        let cancel = ui::button(app, f, top, "Cancel", 180, 52, 100);
        let stop = Rc::new(Cell::new(false));
        let s2 = stop.clone();
        ui::on_click(app, cancel, move |_| s2.set(true));
        app.show_form(f);
        let mut found: Vec<Vec<String>> = Vec::new();
        let mut hits: Vec<(String, String)> = Vec::new();
        let n = tables.len();
        let res = catalog::with_connection(app, &def, |app, c, e| {
            for (k, (table, cols)) in tables.iter().enumerate() {
                if stop.get() {
                    break;
                }
                if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(label) {
                    l.set_caption(format!(
                        "{table}  ({} of {n})   {} hit(s)",
                        k + 1,
                        found.len()
                    ));
                }
                app.process_messages();
                let any = catalog::rows(app, c, e, &search::count_sql(e, table, cols, &needle))
                    .ok()
                    .and_then(|r| {
                        r.first()
                            .and_then(|x| x.first())
                            .and_then(|v| v.trim().parse::<u64>().ok())
                    })
                    .unwrap_or(0);
                if any == 0 {
                    continue;
                }
                for col in cols {
                    let sql = format!(
                        "SELECT COUNT(*) FROM {} WHERE {}",
                        e.quote_table(table),
                        search::like_predicate(e, col, &needle)
                    );
                    let count = catalog::rows(app, c, e, &sql)
                        .ok()
                        .and_then(|r| {
                            r.first()
                                .and_then(|x| x.first())
                                .and_then(|v| v.trim().parse::<u64>().ok())
                        })
                        .unwrap_or(0);
                    if count > 0 {
                        found.push(vec![table.clone(), col.clone(), count.to_string()]);
                        hits.push((table.clone(), col.clone()));
                    }
                }
            }
        });
        app.destroy(f);
        if let Err(e) = res {
            app.show_message(&format!("{conn} could not be searched: {e}"));
            return;
        }
        let canceled = if stop.get() { " (canceled)" } else { "" };
        if found.is_empty() {
            ide.set_status(
                app,
                format!("{conn}: no text column holds \"{needle}\"{canceled}."),
            );
            return;
        }
        let chosen = view::table_dialog(
            app,
            &format!("\"{needle}\" in {conn}{canceled}"),
            "Open runs the search in the SQL editor.",
            &[("Table", 280), ("Column", 200), ("Rows", 80)],
            &found,
            Some("&Open"),
        );
        if let Some(k) = chosen {
            let (table, col) = &hits[k];
            let sql = search::rows_sql(engine, table, col, &needle);
            self.open_sql(ide, app, &conn, &sql, true);
        }
    }

    fn server_info(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(conn) = self.selected_item(app).map(|i| i.connection().to_string()) else {
            ide.set_status(app, "Select a connection in the Database Explorer first.");
            return;
        };
        let Some(engine) = self.definition(&conn).and_then(|d| d.engine_kind()) else {
            return;
        };
        let queries = catalog::server_queries(engine);
        if queries.is_empty() {
            ide.set_status(
                app,
                format!(
                    "{conn}: {} gives no server information here.",
                    engine.caption()
                ),
            );
            return;
        }
        let items: Vec<String> = queries.iter().map(|(c, _)| c.to_string()).collect();
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            &format!("Server information: {conn}"),
            "Which question?",
            items,
            false,
        ) else {
            return;
        };
        let sql = format!("{};\n", queries[k].1);
        self.open_sql(ide, app, &conn, &sql, true);
    }

    // ---- writing, always through the preview ----------------------------------------------------------------

    fn run_changes(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        title: &str,
        statements: Vec<String>,
        risks: Vec<Risk>,
    ) {
        let Some(def) = self.definition(conn) else {
            return;
        };
        let Some(spec) = def.spec() else { return };
        if def.policy().read_only {
            app.show_message(&format!(
                "{conn} is read-only (Connection Settings > Read-only): the script was not run."
            ));
            return;
        }
        let d = script::dialect_of(spec.engine);
        let s = Script { statements, risks };
        if script::preview(app, title, Some(&def.name), &s) != Choice::Apply {
            return;
        }
        match script::run(app, &spec, d, &s) {
            Ok(rep) => {
                ide.set_status(app, script::report_text(&rep));
                self.reload(ide, app, conn);
            }
            Err(e) => app.show_message(&format!("{conn}: {e}")),
        }
    }

    fn rename(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(DbItem::Connection(c)) = self.selected_item(app) {
            self.rename_connection(ide, app, &c);
            return;
        }
        let Some(t) = self.selected_target(ide, app, "rename it") else {
            return;
        };
        let mut name = t.table.name.clone();
        if !input_query(
            app,
            "Rename",
            &format!("New name for {}", t.table.qualified_name()),
            &mut name,
        ) || name.trim().is_empty()
            || name.trim() == t.table.name
        {
            return;
        }
        let sql = sg::rename_table(t.engine, &t.table, name.trim());
        let risks = vec![Risk { level: RiskLevel::Warning, text: "Data modules, queries and views that use the old name stop working until they are changed.".into() }];
        self.run_changes(
            ide,
            app,
            &t.conn,
            &format!("Rename {}", t.table.name),
            vec![sql],
            risks,
        );
    }

    fn drop_object(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(DbItem::Connection(c)) = self.selected_item(app) {
            self.delete_connection(ide, app, &c);
            return;
        }
        let Some(t) = self.selected_target(ide, app, "drop it") else {
            return;
        };
        let is_view = t.table.kind == ccl::db::schema::TableKind::View;
        let stmt = sg::generate(Kind::Drop, t.engine, &t.table)
            .trim_end()
            .trim_end_matches(';')
            .to_string();
        let text = if is_view {
            format!(
                "Drops the view {}. Its definition is lost.",
                t.table.qualified_name()
            )
        } else {
            format!(
                "Drops the table {} with all its rows, its indexes and its triggers.",
                t.table.qualified_name()
            )
        };
        let mut risks = vec![Risk {
            level: RiskLevel::Danger,
            text,
        }];
        let refs = t
            .schema
            .relationships()
            .into_iter()
            .filter(|r| {
                r.to_table.eq_ignore_ascii_case(&t.table.qualified_name())
                    && !r.from_table.eq_ignore_ascii_case(&t.table.qualified_name())
            })
            .count();
        if refs > 0 {
            risks.push(Risk {
                level: RiskLevel::Danger,
                text: format!("{refs} foreign key(s) of other tables point at it."),
            });
        }
        self.run_changes(
            ide,
            app,
            &t.conn,
            &format!("Drop {}", t.table.name),
            vec![stmt],
            risks,
        );
    }

    fn truncate(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.selected_target(ide, app, "delete its rows") else {
            return;
        };
        if t.table.kind == ccl::db::schema::TableKind::View {
            ide.set_status(app, "A view holds no rows of its own.");
            return;
        }
        let stmt = sg::truncate(t.engine, &t.engine.quote_table(&t.table.qualified_name()))
            .trim_end()
            .trim_end_matches(';')
            .to_string();
        let risks = vec![Risk {
            level: RiskLevel::Danger,
            text: format!("Deletes every row of {}.", t.table.qualified_name()),
        }];
        self.run_changes(
            ide,
            app,
            &t.conn,
            &format!("Delete all rows of {}", t.table.name),
            vec![stmt],
            risks,
        );
    }

    fn duplicate(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.selected_target(ide, app, "duplicate it") else {
            return;
        };
        if t.table.kind == ccl::db::schema::TableKind::View {
            ide.set_status(app, "Duplicate works on tables; copy a view's DDL instead.");
            return;
        }
        let mut name = format!("{}_copy", t.table.name);
        if !input_query(
            app,
            "Duplicate table",
            &format!(
                "Name of the copy of {} (structure and rows)",
                t.table.qualified_name()
            ),
            &mut name,
        ) || name.trim().is_empty()
        {
            return;
        }
        let stmts = sg::duplicate_table(t.engine, &t.table, name.trim());
        let risks = vec![Risk {
            level: RiskLevel::Info,
            text: "Creates the table and copies every row; sequences and triggers are not copied."
                .into(),
        }];
        self.run_changes(
            ide,
            app,
            &t.conn,
            &format!("Duplicate {}", t.table.name),
            stmts,
            risks,
        );
    }

    fn maintenance(&mut self, ide: &mut Ide, app: &mut App) {
        let item = self.selected_item(app);
        let (conn, table) = match item {
            Some(DbItem::Connection(c)) => (c, None),
            Some(DbItem::Table(c, t) | DbItem::Column(c, t, _) | DbItem::ForeignKey(c, t, _)) => {
                (c, Some(t))
            }
            None => {
                ide.set_status(
                    app,
                    "Select a connection or a table in the Database Explorer first.",
                );
                return;
            }
        };
        let Some(engine) = self.definition(&conn).and_then(|d| d.engine_kind()) else {
            return;
        };
        let cmds = sg::maintenance(engine, table.as_deref());
        if cmds.is_empty() {
            ide.set_status(
                app,
                format!(
                    "{}: {} has no maintenance commands{}.",
                    conn,
                    engine.caption(),
                    if table.is_some() {
                        " for a single table"
                    } else {
                        " for a database"
                    }
                ),
            );
            return;
        }
        let items: Vec<String> = cmds.iter().map(|(c, s)| format!("{c}  ({s})")).collect();
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Maintenance",
            "Which command?",
            items,
            false,
        ) else {
            return;
        };
        let risks = vec![Risk {
            level: RiskLevel::Info,
            text: "Maintenance can lock the table for a while on a busy server.".into(),
        }];
        self.run_changes(
            ide,
            app,
            &conn,
            &format!("{} ({conn})", cmds[k].0),
            vec![cmds[k].1.clone()],
            risks,
        );
    }

    // ---- favorites and connections ---------------------------------------------------------------------------

    fn toggle_favorite(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(item) = self.selected_item(app) else {
            ide.set_status(
                app,
                "Select a connection or a table in the Database Explorer first.",
            );
            return;
        };
        let key = favorite_key(&item);
        if let Some(p) = self.favorites.iter().position(|f| *f == key) {
            self.favorites.remove(p);
            ide.set_status(
                app,
                format!("{} is no longer a favorite.", item_label(&item)),
            );
        } else {
            self.favorites.push(key);
            ide.set_status(
                app,
                format!(
                    "{} is a favorite: it is listed first in the explorer.",
                    item_label(&item)
                ),
            );
        }
        self.save_favorites(ide, app);
        self.refresh_tree(ide, app);
    }

    fn selected_connection(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
    ) -> Option<(ConnectionDef, DefScope)> {
        let name = self.selected_item(app).map(|i| i.connection().to_string());
        let found = name.and_then(|n| {
            self.definitions()
                .into_iter()
                .find(|(d, _)| d.name.eq_ignore_ascii_case(&n))
        });
        if found.is_none() {
            ide.set_status(app, "Select a connection in the Database Explorer first.");
        }
        found
    }

    fn connection_settings(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((def, scope)) = self.selected_connection(ide, app) else {
            return;
        };
        let me = ide.component_id();
        app.defer_until_back(me, move |app| {
            let Some(changed) = settings::edit(app, &def) else {
                return;
            };
            with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                f.add_definition(ide, app, changed.clone(), scope);
                ide.set_status(app, format!("{}: settings saved.", changed.name));
            });
        });
    }

    fn duplicate_connection(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((def, scope)) = self.selected_connection(ide, app) else {
            return;
        };
        let taken: Vec<String> = self
            .definitions()
            .into_iter()
            .map(|(d, _)| d.name)
            .collect();
        let mut name = format!("{} copy", def.name);
        let mut n = 2;
        while taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
            name = format!("{} copy {n}", def.name);
            n += 1;
        }
        let copy = ConnectionDef {
            name: name.clone(),
            ..def
        };
        self.add_definition(ide, app, copy, scope);
        ide.set_status(app, format!("{name} is a copy of the connection."));
    }

    fn rename_connection(&mut self, ide: &mut Ide, app: &mut App, old: &str) {
        let Some((def, scope)) = self
            .definitions()
            .into_iter()
            .find(|(d, _)| d.name.eq_ignore_ascii_case(old))
        else {
            return;
        };
        let mut name = def.name.clone();
        if !input_query(
            app,
            "Rename the connection",
            "New name (data modules that name the old one then need the new name)",
            &mut name,
        ) {
            return;
        }
        let name = name.trim().to_string();
        if name.is_empty() || name == def.name {
            return;
        }
        if self.definitions().iter().any(|(d, _)| {
            d.name.eq_ignore_ascii_case(&name) && !d.name.eq_ignore_ascii_case(&def.name)
        }) {
            ide.set_status(app, format!("A connection called {name} exists already."));
            return;
        }
        self.remove_definition(ide, app, &def.name);
        let favs: Vec<String> = self.favorites.clone();
        self.add_definition(
            ide,
            app,
            ConnectionDef {
                name: name.clone(),
                ..def.clone()
            },
            scope,
        );
        // Favorites follow the new name.
        self.favorites = favs
            .into_iter()
            .map(|f| match favorite_item(&f) {
                Some(DbItem::Connection(c)) if c.eq_ignore_ascii_case(&def.name) => {
                    favorite_key(&DbItem::Connection(name.clone()))
                }
                Some(DbItem::Table(c, t)) if c.eq_ignore_ascii_case(&def.name) => {
                    favorite_key(&DbItem::Table(name.clone(), t))
                }
                _ => f,
            })
            .collect();
        self.save_favorites(ide, app);
        self.refresh_tree(ide, app);
        ide.set_status(app, format!("{} is now called {name}.", def.name));
    }

    fn export_connections(&mut self, ide: &mut Ide, app: &mut App) {
        let defs: Vec<ConnectionDef> = self.definitions().into_iter().map(|(d, _)| d).collect();
        if defs.is_empty() {
            ide.set_status(app, "There are no connections to export.");
            return;
        }
        let me = ide.component_id();
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
        {
            let d = &mut app[dlg].dlg;
            d.title = "Export Connections".into();
            d.filter = "Connection definitions (*.toml)|*.toml".into();
            d.default_ext = "toml".into();
            d.file_name = "connections.toml".into();
            d.options = d.options.with(ccl::dialogs::OpenOption::OverwritePrompt);
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(file) = chosen.filter(|f| !f.is_empty()) else {
            return;
        };
        match ccl::fsutil::write_atomic(&file, conndefs::to_text(&defs)) {
            Ok(()) => ide.set_status(
                app,
                format!(
                    "Exported {} connection(s) to {file}; no password is in it.",
                    defs.len()
                ),
            ),
            Err(e) => ide.set_status(app, format!("Could not write {file}: {e}")),
        }
    }

    fn import_connections(&mut self, ide: &mut Ide, app: &mut App, dbeaver: bool) {
        let me = ide.component_id();
        let dlg = app.create::<ccl::dialogs::OpenDialog>(Some(me));
        app[dlg].dlg.title = if dbeaver {
            "Import from DBeaver".into()
        } else {
            "Import Connections".into()
        };
        app[dlg].dlg.filter = if dbeaver {
            "DBeaver data sources (data-sources*.json)|data-sources*.json|JSON (*.json)|*.json"
                .into()
        } else {
            "Connection definitions (*.toml)|*.toml".into()
        };
        let chosen = app
            .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(file) = chosen.filter(|f| !f.is_empty()) else {
            return;
        };
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, format!("Could not read {file}: {e}"));
                return;
            }
        };
        let (defs, skipped) = if dbeaver {
            match interchange::import_dbeaver(&text) {
                Ok(i) => (i.defs, i.skipped),
                Err(e) => {
                    app.show_message(&e);
                    return;
                }
            }
        } else {
            (conndefs::parse(&text), Vec::new())
        };
        self.add_imported(ide, app, defs, skipped);
    }

    /// Adds imported definitions to the user's, renamed where the name is taken.
    pub fn add_imported(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        defs: Vec<ConnectionDef>,
        skipped: Vec<String>,
    ) {
        let taken: Vec<String> = self
            .definitions()
            .into_iter()
            .map(|(d, _)| d.name)
            .collect();
        let defs = interchange::unique_names(defs, &taken);
        let n = defs.len();
        for d in defs {
            self.user.retain(|x| !x.name.eq_ignore_ascii_case(&d.name));
            self.user.push(d);
        }
        self.save(ide, app, DefScope::User);
        self.refresh_tree(ide, app);
        let left = if skipped.is_empty() {
            String::new()
        } else {
            format!(" {} left out: {}", skipped.len(), skipped.join("; "))
        };
        ide.set_status(app, format!("Imported {n} connection(s); passwords are not part of a definition (PasswordEnv or the login prompt).{left}"));
    }

    /// The connection of the SQL script now in front is selected in the tree.
    pub(super) fn link_with_editor(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &std::path::Path,
    ) {
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
        {
            return;
        }
        let me = ide.component_id();
        let path = path.to_path_buf();
        app.defer_until_back(me, move |app| {
            with_feature::<DbExplorerFeature, _>(app, me, |f, ide, app| {
                let name = ide
                    .feature::<SqlEditorFeature>()
                    .and_then(|s| s.connection_of(ide, &path));
                if let Some(n) = name {
                    f.select_item(app, &DbItem::Connection(n));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favourites_survive_the_settings_file_and_odd_names() {
        let t = DbItem::Table("Shop".into(), "public.order|items".into());
        let key = favorite_key(&t);
        assert!(
            !key.contains('|') || key.contains("%7C"),
            "the separator is escaped: {key}"
        );
        assert_eq!(favorite_item(&key), Some(t));
        assert_eq!(
            favorite_item(&favorite_key(&DbItem::Connection("A B".into()))),
            Some(DbItem::Connection("A B".into()))
        );
        assert_eq!(
            favorite_item(&favorite_key(&DbItem::Column(
                "S".into(),
                "t".into(),
                "c".into()
            ))),
            Some(DbItem::Table("S".into(), "t".into())),
            "a column favors its table"
        );
        assert_eq!(favorite_item(""), None);
    }

    #[test]
    fn the_diff_marks_what_differs() {
        let d = diff_lines("a\nb\nc", "a\nB\nc\nd");
        assert_eq!(d, ["  a", "- b", "+ B", "  c", "+ d"]);
        assert!(
            diff_lines("x\ny", "x\ny")
                .iter()
                .all(|l| l.starts_with("  "))
        );
        assert_eq!(diff_lines("", "a"), ["+ a"]);
    }
}

#[cfg(test)]
mod menu_scope_tests {
    use super::*;

    #[test]
    fn items_grey_out_on_nodes_they_cannot_act_on() {
        assert!(applies(EDIT, Scope::Connection));
        assert!(!applies(EDIT, Scope::Table));
        assert!(!applies(DELETE, Scope::Nothing));
        assert!(applies(PREVIEW, Scope::Table) && applies(PREVIEW, Scope::Column));
        assert!(!applies(PREVIEW, Scope::Connection));
        assert!(applies(NEW, Scope::Nothing));
        assert!(applies(DROP, Scope::Object) && !applies(DROP, Scope::Group));
        assert!(applies(DROP, Scope::Unknown));
        assert!(applies(COPY_NAME, Scope::Connection));
    }
}
