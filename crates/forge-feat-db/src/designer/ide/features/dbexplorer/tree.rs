//! Building the navigator's tree: folders of connections, the Favorites folder, each
//! connection's tables and views (with their columns, foreign keys and indexes) and the groups
//! of sequences, routines and triggers.  A connection of a large database adds a table's
//! children only when the table is opened.

use super::icons::{self, Ic};
use super::objects::Extra;
use super::search;
use super::*;
use ccl::types::Color;

/// Tables up to this many are drawn with their columns at once; more fill when opened (a database
/// of ten thousand tables would otherwise make hundreds of thousands of nodes).
const EAGER_TABLES: usize = 300;

impl DbExplorerFeature {
    /// Rebuilds the tree (the filter applied).
    pub fn refresh_tree(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(t) = self.tree else { return };
        let filter = self
            .filter
            .map(|f| app[f].text().trim().to_string())
            .unwrap_or_default();
        let matches = |s: &str| search::wild(&filter, s);
        self.items.clear();
        self.extra.clear();
        app[t].items_mut().clear();
        let defs = self.definitions();
        // The designer's connections that name a definition reach its development database.
        conndefs::use_for_designing(&defs.iter().map(|(d, _)| d.clone()).collect::<Vec<_>>());
        self.add_favorites(app, t, &defs, &filter);
        let mut folders: Vec<(String, NodeId)> = Vec::new();
        // The folders first (by path), then the connections of each level by name.
        let mut paths: Vec<Vec<String>> = defs
            .iter()
            .map(|(d, _)| d.folder_path())
            .filter(|p| !p.is_empty())
            .collect();
        paths.sort_by_key(|p| p.join("/").to_ascii_lowercase());
        paths.dedup();
        for p in &paths {
            // A folder with nothing that matches the filter stays out.
            if filter.is_empty() {
                self.folder_node(app, t, &mut folders, p);
            }
        }
        let open_groups = self.open_groups.clone();
        for (def, scope) in &defs {
            let key = def.name.to_ascii_lowercase();
            let schema = self
                .schemas
                .iter()
                .find(|(n, _)| *n == key)
                .map(|(_, s)| s.clone());
            let catalog = self
                .catalogs
                .iter()
                .find(|(n, _)| *n == key)
                .map(|(_, c)| c.clone())
                .unwrap_or_default();
            let tables: Vec<&TableInfo> = match &schema {
                Some(Ok(s)) => s
                    .tables
                    .iter()
                    .filter(|t| matches(&t.name) || t.columns.iter().any(|c| matches(&c.name)))
                    .collect(),
                _ => Vec::new(),
            };
            let others = filter.is_empty()
                || catalog.sequences.iter().any(|n| matches(n))
                || catalog.routines.iter().any(|(n, _)| matches(n))
                || catalog.triggers.iter().any(|(n, _)| matches(n));
            if !filter.is_empty()
                && tables.is_empty()
                && !matches(&def.name)
                && !(others && !catalog.is_empty())
            {
                continue;
            }
            let parent = self.folder_node(app, t, &mut folders, &def.folder_path());
            let kind = if def.kind.trim().is_empty() {
                String::new()
            } else {
                format!("  [{}]", def.kind.trim())
            };
            let caption = format!(
                "{}{}{kind}",
                def.name,
                if *scope == DefScope::Project {
                    "  (project)"
                } else {
                    ""
                }
            );
            let cn = app[t].items_mut().add(parent, caption);
            Self::set_icon(app, t, cn, Ic::of_engine(def.engine_kind()).index());
            if let Some(n) = app[t].items_mut().get_mut(cn) {
                n.bold = true;
                n.lazy = schema.is_none();
                n.font_color = def.color_rgb().map(|(r, g, b)| Color::Rgb(r, g, b));
            }
            self.items.push((cn, DbItem::Connection(def.name.clone())));
            // Why it could not be read shows under it, opened (not a node that seems never to open).
            let failure = match &schema {
                Some(Err(e)) => Some(e.clone()),
                Some(Ok(_)) => None,
                None => self
                    .read_errors
                    .iter()
                    .find(|(n, _)| *n == key)
                    .map(|(_, e)| e.clone()),
            };
            if let Some(e) = failure {
                let n = app[t]
                    .items_mut()
                    .add(Some(cn), format!("(could not be read: {e})"));
                Self::set_icon(app, t, n, Ic::Error.index());
                if let Some(n) = app[t].items_mut().get_mut(n) {
                    n.enabled = false;
                }
                if let Some(c) = app[t].items_mut().get_mut(cn) {
                    c.expanded = true;
                }
            }
            if let Some(Ok(s)) = &schema {
                let mut tables = tables.clone();
                tables.sort_by_key(|t| t.qualified_name().to_ascii_lowercase());
                let eager = tables.len() <= EAGER_TABLES || !filter.is_empty();
                let (views, tables): (Vec<&TableInfo>, Vec<&TableInfo>) = tables
                    .into_iter()
                    .partition(|x| x.kind == ccl::db::schema::TableKind::View);
                for (title, kind, list) in [("Tables", "Tables", tables), ("Views", "Views", views)]
                {
                    if list.is_empty() {
                        continue;
                    }
                    let g = self.group_node(
                        app,
                        t,
                        cn,
                        &def.name,
                        title,
                        kind,
                        list.len(),
                        !filter.is_empty(),
                        &open_groups,
                    );
                    for table in list {
                        let qn = dm::table_name_for(s, table);
                        let is_view = table.kind == ccl::db::schema::TableKind::View;
                        let mat = is_view
                            && catalog.matviews.iter().any(|m| {
                                m.eq_ignore_ascii_case(&table.qualified_name())
                                    || m.eq_ignore_ascii_case(&table.name)
                            });
                        let tn = app[t].items_mut().add(Some(g), qn.clone());
                        Self::set_icon(
                            app,
                            t,
                            tn,
                            if mat {
                                Ic::MatView
                            } else if is_view {
                                Ic::View
                            } else {
                                Ic::Table
                            }
                            .index(),
                        );
                        if is_view && let Some(x) = app[t].items_mut().get_mut(tn) {
                            x.font_color = Some(Color::Rgb(0x9B, 0x6B, 0xDF));
                        }
                        self.items
                            .push((tn, DbItem::Table(def.name.clone(), qn.clone())));
                        if eager {
                            self.fill_table(app, t, tn, &def.name, &qn, table);
                            if !filter.is_empty()
                                && let Some(x) = app[t].items_mut().get_mut(tn)
                            {
                                x.expanded = true;
                            }
                        } else if let Some(x) = app[t].items_mut().get_mut(tn) {
                            x.lazy = true;
                        }
                    }
                }
                // Indexes of the tables, as a folder of their own (a table also lists its own).
                let mut indexes: Vec<(String, String)> = Vec::new();
                for table in s
                    .tables
                    .iter()
                    .filter(|x| x.kind == ccl::db::schema::TableKind::Table)
                {
                    for i in table
                        .indexes
                        .iter()
                        .filter(|i| !i.primary && matches(&i.name))
                    {
                        indexes.push((i.name.clone(), format!("on {}", table.name)));
                    }
                }
                indexes.sort_by_key(|(n, _)| n.to_ascii_lowercase());
                self.add_group(
                    app,
                    t,
                    cn,
                    &def.name,
                    "Indexes",
                    indexes,
                    "Index",
                    &filter,
                    &open_groups,
                );
                self.add_catalog(app, t, cn, &def.name, &catalog, &filter, &open_groups);
                if let Some(x) = app[t].items_mut().get_mut(cn) {
                    x.expanded = true;
                }
            }
        }
        if let Some(note) = self.note {
            let empty = defs.is_empty();
            app[note].ctl.set_visible(empty);
        }
        app[t].ctl.invalidate();
    }

    /// The columns, foreign keys and indexes of `table` as children of node `tn`.
    pub(super) fn fill_table(
        &mut self,
        app: &mut App,
        t: Handle<TreeView>,
        tn: NodeId,
        conn: &str,
        qn: &str,
        table: &TableInfo,
    ) {
        for c in &table.columns {
            let n = app[t]
                .items_mut()
                .add(Some(tn), Self::column_text(table, c));
            Self::set_icon(app, t, n, icons::type_icon(&c.data_type).index());
            if let Some(x) = app[t].items_mut().get_mut(n) {
                x.state_index = icons::role_of(table, c).index();
            }
            self.items.push((
                n,
                DbItem::Column(conn.to_string(), qn.to_string(), c.name.clone()),
            ));
        }
        for fk in &table.foreign_keys {
            let n = app[t].items_mut().add(
                Some(tn),
                format!(
                    "\u{2192} {} ({} \u{2192} {})",
                    fk.ref_table,
                    fk.columns.join(", "),
                    fk.ref_columns.join(", ")
                ),
            );
            Self::set_icon(app, t, n, Ic::ForeignKey.index());
            self.items.push((
                n,
                DbItem::ForeignKey(conn.to_string(), qn.to_string(), fk.name.clone()),
            ));
        }
        for i in table.indexes.iter().filter(|i| !i.primary) {
            let n = app[t].items_mut().add(
                Some(tn),
                format!(
                    "index {} ({}){}",
                    i.name,
                    i.columns.join(", "),
                    if i.unique { "  unique" } else { "" }
                ),
            );
            Self::set_icon(app, t, n, Ic::Index.index());
            self.extra
                .push((n, Extra::Object(conn.to_string(), "Index", i.name.clone())));
        }
        if let Some(x) = app[t].items_mut().get_mut(tn) {
            x.lazy = false;
        }
    }

    /// A table opened in a tree that left its children out: they are made now.
    pub(super) fn open_table_node(&mut self, ide: &mut Ide, app: &mut App, node: NodeId) {
        let Some(DbItem::Table(conn, qn)) = self.item_of(node) else {
            return;
        };
        let Some(t) = self.tree else { return };
        if app[t]
            .items()
            .get(node)
            .is_some_and(|n| !n.children().is_empty())
        {
            return;
        }
        let Ok(schema) = self.schema(ide, app, &conn) else {
            return;
        };
        if let Some(table) = schema.table(&qn).cloned() {
            self.fill_table(app, t, node, &conn, &qn, &table);
            app[t].ctl.invalidate();
        }
    }

    /// The folder node for `path` (made, with its parents, when it is new).
    fn folder_node(
        &mut self,
        app: &mut App,
        t: Handle<TreeView>,
        folders: &mut Vec<(String, NodeId)>,
        path: &[String],
    ) -> Option<NodeId> {
        let mut parent = None;
        let mut key = String::new();
        for part in path {
            key = if key.is_empty() {
                part.clone()
            } else {
                format!("{key}/{part}")
            };
            let lower = key.to_ascii_lowercase();
            parent = Some(match folders.iter().find(|(k, _)| *k == lower) {
                Some((_, n)) => *n,
                None => {
                    let n = app[t].items_mut().add(parent, part.clone());
                    Self::set_icon(app, t, n, Ic::Folder.index());
                    if let Some(x) = app[t].items_mut().get_mut(n) {
                        x.expanded = true;
                    }
                    self.extra.push((n, Extra::Folder(key.clone())));
                    folders.push((lower, n));
                    n
                }
            });
        }
        parent
    }

    /// The Favorites folder at the top, when there are favorites that show.
    fn add_favorites(
        &mut self,
        app: &mut App,
        t: Handle<TreeView>,
        defs: &[(ConnectionDef, DefScope)],
        filter: &str,
    ) {
        let shown: Vec<DbItem> = self
            .favorites
            .iter()
            .filter_map(|f| objects::favorite_item(f))
            .filter(|i| {
                defs.iter()
                    .any(|(d, _)| d.name.eq_ignore_ascii_case(i.connection()))
            })
            .filter(|i| search::wild(filter, &objects::item_label(i)))
            .collect();
        if shown.is_empty() {
            return;
        }
        let fav = app[t].items_mut().add(None, "Favorites");
        Self::set_icon(app, t, fav, Ic::Favorites.index());
        if let Some(x) = app[t].items_mut().get_mut(fav) {
            x.bold = true;
            x.expanded = true;
        }
        self.extra.push((fav, Extra::Favorites));
        for item in shown {
            let n = app[t]
                .items_mut()
                .add(Some(fav), objects::item_label(&item));
            Self::set_icon(
                app,
                t,
                n,
                match &item {
                    DbItem::Connection(c) => {
                        Ic::of_engine(self.definition(c).and_then(|d| d.engine_kind()))
                    }
                    DbItem::ForeignKey(..) => Ic::ForeignKey,
                    _ => Ic::Table,
                }
                .index(),
            );
            self.items.push((n, item));
        }
    }

    /// Whether the group `kind` of `conn` is open (what the user left; Tables and Views start open).
    fn group_is_open(open: &[(String, bool)], conn: &str, kind: &str) -> bool {
        let key = format!("{}\t{kind}", conn.to_ascii_lowercase());
        open.iter()
            .find(|(k, _)| *k == key)
            .map_or(matches!(kind, "Tables" | "Views"), |(_, o)| *o)
    }

    /// The user opened or closed `node`, when it is a group: remembered over rebuilds.
    pub fn group_toggled(&mut self, node: NodeId, open: bool) {
        let Some((_, Extra::Group(conn, kind))) = self.extra.iter().find(|(n, _)| *n == node)
        else {
            return;
        };
        let key = format!("{}\t{kind}", conn.to_ascii_lowercase());
        match self.open_groups.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = open,
            None => self.open_groups.push((key, open)),
        }
    }

    /// Whether group `kind` of `conn` is remembered open (tests).
    pub fn group_open(&self, conn: &str, kind: &str) -> bool {
        Self::group_is_open(&self.open_groups, conn, kind)
    }

    /// A folder node `title (count)` under connection node `cn`.
    #[allow(clippy::too_many_arguments)]
    fn group_node(
        &mut self,
        app: &mut App,
        t: Handle<TreeView>,
        cn: NodeId,
        conn: &str,
        title: &str,
        kind: &'static str,
        count: usize,
        filtering: bool,
        open: &[(String, bool)],
    ) -> NodeId {
        let g = app[t]
            .items_mut()
            .add(Some(cn), format!("{title} ({count})"));
        Self::set_icon(app, t, g, icons::folder_icon(kind).index());
        if let Some(x) = app[t].items_mut().get_mut(g) {
            x.expanded = filtering || Self::group_is_open(open, conn, kind);
        }
        self.extra.push((g, Extra::Group(conn.to_string(), kind)));
        g
    }

    /// A folder of named objects (nothing when there are none).
    #[allow(clippy::too_many_arguments)]
    fn add_group(
        &mut self,
        app: &mut App,
        t: Handle<TreeView>,
        cn: NodeId,
        conn: &str,
        title: &str,
        names: Vec<(String, String)>,
        kind: &'static str,
        filter: &str,
        open: &[(String, bool)],
    ) {
        if names.is_empty() {
            return;
        }
        let g = self.group_node(
            app,
            t,
            cn,
            conn,
            title,
            kind,
            names.len(),
            !filter.is_empty(),
            open,
        );
        for (name, detail) in names {
            let text = if detail.is_empty() {
                name.clone()
            } else {
                format!("{name}  ({detail})")
            };
            let n = app[t].items_mut().add(Some(g), text);
            Self::set_icon(app, t, n, icons::object_icon(kind).index());
            self.extra
                .push((n, Extra::Object(conn.to_string(), kind, name)));
        }
    }

    /// Sets the picture of `node` (the same when selected).
    pub(super) fn set_icon(app: &mut App, t: Handle<TreeView>, node: NodeId, image: i32) {
        if let Some(x) = app[t].items_mut().get_mut(node) {
            x.image_index = image;
            x.selected_index = image;
        }
    }

    /// Sequences, routines and triggers of a connection, as groups.
    #[allow(clippy::too_many_arguments)]
    fn add_catalog(
        &mut self,
        app: &mut App,
        t: Handle<TreeView>,
        cn: NodeId,
        conn: &str,
        catalog: &catalog::Catalog,
        filter: &str,
        open: &[(String, bool)],
    ) {
        let keep = |s: &str| search::wild(filter, s);
        let seq = catalog
            .sequences
            .iter()
            .filter(|n| keep(n))
            .map(|n| (n.clone(), String::new()))
            .collect();
        self.add_group(app, t, cn, conn, "Sequences", seq, "Sequence", filter, open);
        let rou = catalog
            .routines
            .iter()
            .filter(|(n, _)| keep(n))
            .map(|(n, k)| (n.clone(), k.to_lowercase()))
            .collect();
        self.add_group(app, t, cn, conn, "Routines", rou, "Routine", filter, open);
        let trg = catalog
            .triggers
            .iter()
            .filter(|(n, _)| keep(n))
            .map(|(n, t)| (n.clone(), format!("on {t}")))
            .collect();
        self.add_group(app, t, cn, conn, "Triggers", trg, "Trigger", filter, open);
    }

    /// The first category folder `kind` ("Tables", "Trigger"...) of the tree (tests).
    pub fn group_node_of(&self, _app: &App, kind: &str) -> Option<NodeId> {
        self.extra
            .iter()
            .find(|(_, x)| matches!(x, Extra::Group(_, k) if *k == kind))
            .map(|(n, _)| *n)
    }

    /// The tooltip of `item` (tests).
    pub fn tooltip_for(&self, _app: &App, item: &DbItem) -> String {
        self.items
            .iter()
            .find(|(_, i)| i == item)
            .map(|(n, _)| self.tooltip_of(*n))
            .unwrap_or_default()
    }

    /// The tooltip of `node`: type, nullability, default, key role; counts for a table.
    pub fn tooltip_of(&self, node: NodeId) -> String {
        let Some(item) = self.item_of(node) else {
            return String::new();
        };
        let schema = |c: &str| {
            self.schemas
                .iter()
                .find(|(n, _)| *n == c.to_ascii_lowercase())
                .and_then(|(_, s)| s.as_ref().ok())
        };
        match item {
            DbItem::Column(c, tb, col) => {
                let Some(table) = schema(&c).and_then(|s| s.table(&tb)) else {
                    return String::new();
                };
                let Some(ci) = table
                    .columns
                    .iter()
                    .find(|x| x.name.eq_ignore_ascii_case(&col))
                else {
                    return String::new();
                };
                let mut s = format!(
                    "{}.{}\nType: {}\n{}",
                    table.name,
                    ci.name,
                    if ci.data_type.is_empty() {
                        "(none declared)"
                    } else {
                        &ci.data_type
                    },
                    if ci.nullable { "Nullable" } else { "Not null" }
                );
                if let Some(d) = &ci.default {
                    s.push_str(&format!("\nDefault: {d}"));
                }
                if ci.auto_increment {
                    s.push_str("\nGenerated by the database");
                }
                s.push_str(&format!("\nRole: {}", icons::role_of(table, ci).caption()));
                s
            }
            DbItem::Table(c, tb) => {
                let Some(table) = schema(&c).and_then(|s| s.table(&tb)) else {
                    return String::new();
                };
                let kind = if table.kind == ccl::db::schema::TableKind::View {
                    "View"
                } else {
                    "Table"
                };
                format!(
                    "{kind} {}\n{} column(s), {} foreign key(s), {} index(es)",
                    table.qualified_name(),
                    table.columns.len(),
                    table.foreign_keys.len(),
                    table.indexes.len()
                )
            }
            DbItem::Connection(c) => self
                .definition(&c)
                .map(|d| {
                    format!(
                        "{}\nEngine: {}",
                        d.name,
                        d.engine_kind()
                            .map_or(d.engine.clone(), |e| e.caption().to_string())
                    )
                })
                .unwrap_or_default(),
            DbItem::ForeignKey(..) => String::new(),
        }
    }
}
