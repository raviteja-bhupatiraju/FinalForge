//! The IDE's Data Diagram: View > Data Diagram, a tab beside the code
//! with the open data module's tables, views and queries as an entity
//! relationship diagram ([`crate::designer::erd`]).
//!
//! A click on a box selects its dataset in the Object Inspector, a double
//! click opens its Fields Editor; boxes move by any part of them and stay
//! where they were put (with the zoom, in the module's diagram file,
//! `.forge/erd/<module>.json`, which the "Connect to Database" wizard
//! shares).  A line is a foreign key: a click shows it, its menu makes a
//! query joining the two tables or selects either dataset.  A box's menu
//! makes a query of its table.  Every change of the module (the
//! inspector, undo, the wizard) redraws it.

use std::path::PathBuf;

use super::*;
use crate::designer::erd;
use crate::designer::uml::scene::NodeKind;
use crate::designer::uml::view::{
    DiagramCommandArgs, DiagramEdgeArgs, DiagramHitArgs, DiagramView, EdgeAction,
};

/// The Data Diagram's tab.
pub struct ErdTab {
    pub page: Handle<TabSheet>,
    pub view: Handle<DiagramView>,
    /// The module it shows.
    pub root: ComponentId,
    /// The positions the scene was built with (a change: the user moved
    /// something).
    shown: Vec<(String, Point)>,
    fitted: bool,
    popup: Option<ComponentId>,
    tools: Option<super::iconbar::IconBar>,
}

/// What the Data Diagram's toolbar and menus do (box and line keys as
/// the scene has them).
#[derive(Clone, Debug, PartialEq)]
pub enum ErdAction {
    /// "New Query from Table" on a box.
    QueryFromTable(String),
    /// "New Query from Relationship" on a line: the `JOIN`.
    QueryFromRelationship(String),
    /// "Drop foreign key...": the `ALTER TABLE ... DROP` script opens in the SQL editor for review.
    DropForeignKey(String),
    FieldsEditor(String),
    /// A box's dataset in the Object Inspector.
    Inspect(String),
    /// A line's detail (referencing) or master (referenced) dataset in the
    /// Object Inspector.
    SelectDetail(String),
    SelectMaster(String),
    Layout,
    Fit,
    ZoomIn,
    ZoomOut,
    /// SVG, or PNG (`true`).
    Export(bool),
    /// Deletes the datasets (and their data sources) of these boxes.
    Delete(Vec<String>),
    Rename(String),
    Duplicate(Vec<String>),
    /// A query's SQL editor.
    EditSql(String),
    SelectAll,
    Undo,
    Redo,
    /// "New Query from Table" for the one table box selected.
    NewQuery,
}

/// The keys a command on box `clicked` is about: the whole selection when
/// the box is in it, else the box alone.
pub fn command_keys(selected: &[String], clicked: &str) -> Vec<String> {
    if selected.iter().any(|k| k == clicked) {
        selected.to_vec()
    } else {
        vec![clicked.to_string()]
    }
}

/// What a Delete key (or button) says when nothing deletable is picked.
pub const NOTHING_TO_DELETE: &str = "Nothing to delete: click a table or query box first. A selected line is a foreign key: Delete offers to drop it (Drop foreign key...).";

impl Ide {
    /// The Data Diagram tab, when open.
    pub fn data_diagram_tab(&self) -> Option<&ErdTab> {
        self.data_diagram.as_ref()
    }

    /// View > Data Diagram: the tab of the open module's tables, made or
    /// brought forward.
    pub fn open_data_diagram(&mut self, app: &mut App) {
        let Some(root) = self.design_root.filter(|_| !self.form_closed) else {
            self.set_status(app, "Open a data module to see its data diagram.");
            return;
        };
        if self
            .data_diagram
            .as_ref()
            .is_none_or(|t| !app.exists(t.page.id()))
        {
            self.make_erd_tab(app, root);
        }
        let page = self.data_diagram.as_ref().map(|t| t.page.id());
        if let Some(pc) = self.editor_pages {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, page));
        }
        self.data_diagram_refresh(app);
        self.editor_page_changed(app);
    }

    pub fn make_erd_tab(&mut self, app: &mut App, root: ComponentId) {
        let me = self.me();
        let Some(pages) = self.editor_pages else {
            return;
        };
        let page = app.create_control::<TabSheet>(Some(me), pages.id());
        app[page].set_caption("Data Diagram");
        let bar = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(34);
            p.bevel_outer = BevelKind::None;
            p.ctl
                .set_color(ccl::styles::adapt(Color::Rgb(246, 247, 250)));
        }
        use super::iconbar::{self, SEP, tool};
        let tools = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Erd",
            vec![
                tool(
                    "query",
                    "plus",
                    "New Query",
                    "Ins",
                    "make a query of the selected table",
                ),
                tool(
                    "rename",
                    "pencil",
                    "Rename",
                    "F2",
                    "rename the selected box's dataset",
                ),
                tool(
                    "duplicate",
                    "copy",
                    "Duplicate",
                    "",
                    "copy the selected boxes' datasets",
                ),
                tool(
                    "delete",
                    "trash",
                    "Delete",
                    "Del",
                    "delete the selected boxes' datasets from the module (Ctrl+Z undoes it)",
                ),
                SEP,
                tool(
                    "layout",
                    "workflow",
                    "Layout",
                    "",
                    "lay the diagram out again (forgets where boxes were moved)",
                ),
                tool("fit", "scan", "Fit", "Home", "show the whole diagram"),
                SEP,
                tool(
                    "zoom_in",
                    "zoom-in",
                    "Zoom In",
                    "Ctrl+Wheel, +",
                    "make the diagram larger",
                ),
                tool(
                    "zoom_out",
                    "zoom-out",
                    "Zoom Out",
                    "Ctrl+Wheel, -",
                    "make the diagram smaller",
                ),
                SEP,
                tool(
                    "export",
                    "download",
                    "Export",
                    "",
                    "save the diagram as SVG or PNG",
                ),
            ],
        );
        tools.place(app, Rect::bounds(4, 2, tools.width, 30));
        for (name, a) in [
            ("query", ErdAction::NewQuery),
            ("duplicate", ErdAction::Duplicate(Vec::new())),
            ("delete", ErdAction::Delete(Vec::new())),
            ("layout", ErdAction::Layout),
            ("fit", ErdAction::Fit),
            ("zoom_in", ErdAction::ZoomIn),
            ("zoom_out", ErdAction::ZoomOut),
            ("export", ErdAction::Export(false)),
        ] {
            tools.on(app, name, move |app| {
                let a = a.clone();
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.data_diagram_action(app, a));
            });
        }
        // Rename names the one box selected.
        tools.on(app, "rename", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                if let Some(k) = ide.erd_selected_keys(app).first().cloned() {
                    ide.data_diagram_action(app, ErdAction::Rename(k));
                }
            });
        });
        let x = 8 + tools.width;
        let hint = app.create_control::<ccl::stdctrls::Label>(Some(me), bar.id());
        app[hint].set_caption("Click a box to select it \u{00B7} Del deletes \u{00B7} F2 renames \u{00B7} double-click opens fields (SQL for a query) \u{00B7} right-click for more");
        app[hint].ctl.set_bounds(x + 12, 9, 900, 20);
        app[hint].ctl.font_mut().color = ccl::styles::adapt(Color::Rgb(110, 116, 128));
        let view = app.create_control::<DiagramView>(Some(me), page.id());
        {
            let v = &mut app[view];
            v.ctl.set_align(Align::Client);
            v.links = true;
            // Rows do not start lines: boxes move by any part of them.
            v.row_drag = false;
            v.link_filter = Some(|_, _, _| false);
        }
        self.hook_erd_view(app, view);
        let zoom = self.load_erd_file(app).zoom;
        self.data_diagram = Some(ErdTab {
            page,
            view,
            root,
            shown: Vec::new(),
            fitted: false,
            popup: None,
            tools: Some(tools),
        });
        self.erd_sync_tools(app);
        app[view].set_zoom(if zoom > 0.0 { zoom } else { 1.0 }, Some(Point::new(0, 0)));
        app.sync();
    }

    pub fn hook_erd_view(&mut self, app: &mut App, view: Handle<DiagramView>) {
        let me = self.me();
        let v = &mut app[view];
        v.on_edge.set(move |app, sender, a: &mut DiagramEdgeArgs| {
            let a = a.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.erd_edge(app, &a));
            });
        });
        v.on_changed.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.erd_view_changed(app));
            });
        });
        v.on_command
            .set(move |app, sender, a: &mut DiagramCommandArgs| {
                let a = a.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.erd_command(app, &a));
                });
            });
        v.on_activate
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let a = a.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(k) = a.key.clone() {
                            // A query opens its SQL, a table its fields.
                            let query = ide.erd_is_query(app, &k);
                            ide.data_diagram_action(
                                app,
                                if query {
                                    ErdAction::EditSql(k)
                                } else {
                                    ErdAction::FieldsEditor(k)
                                },
                            );
                        }
                    });
                });
            });
        v.on_context
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let a = a.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.erd_context_menu(app, &a));
                });
            });
    }

    /// The diagram again from the module and its diagram file (keeping the
    /// view's zoom, scroll and selection); another module brings its own
    /// layout.  The wizard calls it after it generates.
    pub fn data_diagram_refresh(&mut self, app: &mut App) {
        let Some(root) = self.design_root.filter(|_| !self.form_closed) else {
            return;
        };
        let Some(t) = self.data_diagram.as_ref() else {
            return;
        };
        if !app.exists(t.page.id()) {
            self.data_diagram = None;
            return;
        }
        let new_root = t.root != root || !app.exists(t.root);
        let file = self.load_erd_file(app);
        let t = self.data_diagram.as_mut().unwrap();
        if new_root {
            t.root = root;
            t.fitted = false;
        }
        let view = t.view;
        let scene = erd::erd_scene(app, root, &file, app.metrics());
        let shown: Vec<(String, Point)> =
            scene.nodes.iter().map(|n| (n.key.clone(), n.pos)).collect();
        let empty = scene.nodes.is_empty();
        let sel = app[view].selected_keys();
        app[view].message = if crate::designer::is_data_module(app, root) {
            "No tables yet: right-click the data module and choose Connect to Database..., or drop a table dataset on it.".into()
        } else {
            "No tables here: open a data module (or drop table datasets on the form) to see its data diagram.".into()
        };
        app[view].set_scene(scene, &sel);
        if new_root && file.zoom > 0.0 {
            app[view].set_zoom(file.zoom, Some(Point::new(0, 0)));
        }
        let t = self.data_diagram.as_mut().unwrap();
        t.shown = shown;
        if !t.fitted && !empty && app[view].ctl.width() > 50 {
            t.fitted = true;
            if file.positions.is_empty() || file.zoom == 1.0 {
                app[view].fit_within(0.75);
            }
        }
        self.erd_sync_tools(app);
    }

    /// Whether `pos` (the IDE's client coordinates) is on the Data Diagram while it is in front: a
    /// table dragged from the Database Explorer is dropped on it.
    pub fn erd_hit(&self, app: &App, pos: Point) -> bool {
        let Some(t) = self
            .data_diagram
            .as_ref()
            .filter(|t| app.exists(t.page.id()))
        else {
            return false;
        };
        let v = &app[t.view].ctl;
        if !app.is_showing(t.view.id()) || v.width() <= 0 {
            return false;
        }
        let o = app.client_to_form(t.view.id(), Point::new(0, 0));
        let (x, y) = (pos.x - o.x, pos.y - o.y);
        x >= 0 && y >= 0 && x < v.width() && y < v.height()
    }

    /// The keys of the boxes picked in the diagram.
    pub fn erd_selected_keys(&self, app: &App) -> Vec<String> {
        self.data_diagram
            .as_ref()
            .map(|t| app[t.view].selected_keys())
            .unwrap_or_default()
    }

    /// Whether box `key` is a query's.
    pub fn erd_is_query(&self, app: &App, key: &str) -> bool {
        self.data_diagram.as_ref().is_some_and(|t| {
            app[t.view]
                .scene()
                .nodes
                .iter()
                .any(|n| n.key == key && n.kind == NodeKind::Query)
        })
    }

    /// The toolbar's buttons follow the selection: they gray when they
    /// have nothing to act on.
    pub fn erd_sync_tools(&mut self, app: &mut App) {
        let Some(t) = self.data_diagram.as_ref() else {
            return;
        };
        let Some(bar) = t.tools.clone() else { return };
        let sel = app[t.view].selected_keys();
        let one_table = sel.len() == 1 && !self.erd_is_query(app, &sel[0]);
        bar.set_enabled(app, "query", one_table);
        bar.set_enabled(app, "rename", sel.len() == 1);
        bar.set_enabled(app, "duplicate", !sel.is_empty());
        bar.set_enabled(app, "delete", !sel.is_empty());
    }

    /// A key of the diagram: Delete or Shift+Delete (the boxes' datasets),
    /// F2, Insert; Delete on a line says why a line stays.
    pub fn erd_command(&mut self, app: &mut App, a: &DiagramCommandArgs) {
        match a.command.as_str() {
            "hide" | "delete" => self.data_diagram_action(app, ErdAction::Delete(a.keys.clone())),
            "delete-edge" => match a.edge.clone().filter(|k| erd::parse_relationship_key(k).is_some()) {
                Some(k) => self.data_diagram_action(app, ErdAction::DropForeignKey(k)),
                None => self.set_status(app, "A line is a foreign key of the database: right-click it for a JOIN query, or change the key in the database designer."),
            },
            "rename" => {
                if let Some(k) = a.keys.first().cloned() {
                    self.data_diagram_action(app, ErdAction::Rename(k));
                } else {
                    self.set_status(app, "Click a box first, then press F2 to rename its dataset.");
                }
            }
            "insert" => self.data_diagram_action(app, ErdAction::NewQuery),
            _ => {}
        }
    }

    /// Edit > Undo, Redo, Select All and Delete while the Data Diagram is
    /// the page in front: they act on the diagram (`true`: done here).
    pub fn erd_edit_command(&mut self, app: &mut App, cmd: IdeCommand) -> bool {
        let active = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        let Some(view) = self
            .data_diagram
            .as_ref()
            .filter(|t| Some(t.page.id()) == active)
            .map(|t| t.view)
        else {
            return false;
        };
        let a = match cmd {
            IdeCommand::Undo => ErdAction::Undo,
            IdeCommand::Redo => ErdAction::Redo,
            IdeCommand::SelectAll => ErdAction::SelectAll,
            IdeCommand::Delete => ErdAction::Delete(app[view].selected_keys()),
            _ => return false,
        };
        self.data_diagram_action(app, a);
        true
    }

    /// The Data Diagram's page came forward (`true`: it is the active
    /// page).
    pub fn data_diagram_page_activated(&mut self, app: &mut App) -> bool {
        let active = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        let Some(t) = self
            .data_diagram
            .as_ref()
            .filter(|t| Some(t.page.id()) == active)
        else {
            return false;
        };
        let view = t.view;
        self.data_diagram_refresh(app);
        app.set_focus(view.id());
        let name = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        self.set_status(app, format!("Data diagram of {name}: click a box to select it (Del deletes, F2 renames, Ins makes a query), double-click opens it; right-click for more."));
        true
    }

    /// The Data Diagram's page is closing.
    pub fn data_diagram_close_page(&mut self, app: &mut App, page: ComponentId) -> bool {
        if self
            .data_diagram
            .as_ref()
            .is_none_or(|t| t.page.id() != page)
        {
            return false;
        }
        self.save_erd_layout(app);
        let t = self.data_diagram.take().unwrap();
        app.destroy(t.page);
        self.show_design_page(app);
        true
    }

    /// The view's box positions (when moved) and zoom into the module's
    /// diagram file; the rest of the file (the database as read, the
    /// tables left out) is kept.
    pub fn save_erd_layout(&mut self, app: &mut App) {
        let Some(t) = self.data_diagram.as_ref() else {
            return;
        };
        let view = t.view;
        let (positions, zoom) = (app[view].positions(), app[view].zoom());
        let moved =
            positions.len() != t.shown.len() || positions.iter().zip(&t.shown).any(|(a, b)| a != b);
        let mut f = self.load_erd_file(app);
        let zoom = (zoom * 100.0).round() / 100.0;
        if !moved && (f.zoom - zoom).abs() < 1e-9 {
            return;
        }
        if moved {
            f.positions = positions
                .iter()
                .map(|(k, p)| (k.clone(), (p.x, p.y)))
                .collect();
        }
        f.zoom = zoom;
        self.save_erd_file(app, &f);
        if let Some(t) = self.data_diagram.as_mut() {
            t.shown = positions;
        }
    }

    /// Boxes moved, the zoom or the selection changed: remembered, and a
    /// box picked is picked in the Object Inspector.
    pub fn erd_view_changed(&mut self, app: &mut App) {
        let Some(view) = self.data_diagram.as_ref().map(|t| t.view) else {
            return;
        };
        self.save_erd_layout(app);
        self.erd_sync_tools(app);
        let sel = app[view].selected_keys();
        if let (Some(root), [one]) = (self.design_root, sel.as_slice())
            && let Some(id) = erd::data_set(app, root, one)
        {
            let current = self
                .with_surface(app, |_, s| s.designer.selected())
                .flatten();
            if current != Some(id) {
                self.with_surface(app, |app, s| s.select_one(app, id));
                self.refresh(app);
            }
        }
    }

    /// A line selected: what it relates, in the status bar.
    pub fn erd_edge(&mut self, app: &mut App, a: &DiagramEdgeArgs) {
        let Some(key) = a.key.clone() else { return };
        match a.action {
            EdgeAction::Select => {
                let text = match erd::parse_relationship_key(&key) {
                    Some((d, cols, m)) => format!(
                        "{d} ({}) refers to {m}: many to one. Right-click for a JOIN query.",
                        cols.join(", ")
                    ),
                    None => key.replace("->", " reads "),
                };
                self.set_status(app, text);
            }
            EdgeAction::Activate => self.data_diagram_action(app, ErdAction::SelectDetail(key)),
        }
    }

    pub fn erd_context_menu(&mut self, app: &mut App, hit: &DiagramHitArgs) {
        let me = self.me();
        let Some(t) = self.data_diagram.as_mut() else {
            return;
        };
        let view = t.view;
        let popup = match t.popup.filter(|p| app.exists(*p)) {
            Some(p) => p,
            None => {
                let p = app.create::<PopupMenu>(Some(me)).id();
                t.popup = Some(p);
                p
            }
        };
        for item in app.menu_items(popup) {
            app.destroy(item);
        }
        let mut actions: Vec<(ComponentId, ErdAction)> = Vec::new();
        let mut add = |app: &mut App, caption: &str, a: Option<ErdAction>| {
            let item = app.create_menu_item(Some(me), popup, caption);
            if let Some(a) = a {
                actions.push((item.id(), a));
            }
        };
        let selected = app[view].selected_keys();
        if let Some(k) = hit.edge_key.clone() {
            if let Some((d, _, m)) = erd::parse_relationship_key(&k) {
                add(
                    app,
                    "New Query from &Relationship (JOIN)",
                    Some(ErdAction::QueryFromRelationship(k.clone())),
                );
                add(
                    app,
                    "Drop Foreign &Key...\tDel",
                    Some(ErdAction::DropForeignKey(k.clone())),
                );
                add(app, "-", None);
                add(
                    app,
                    &format!("Select &Detail ({d})"),
                    Some(ErdAction::SelectDetail(k.clone())),
                );
                add(
                    app,
                    &format!("Select &Master ({m})"),
                    Some(ErdAction::SelectMaster(k)),
                );
            } else {
                add(app, "Select the &Query", Some(ErdAction::SelectDetail(k)));
            }
        } else if let Some(k) = hit.key.clone() {
            let keys = command_keys(&selected, &k);
            let table = app[view]
                .scene()
                .nodes
                .iter()
                .find(|n| n.key == k)
                .is_some_and(|n| n.kind != NodeKind::Query);
            if table {
                add(
                    app,
                    "New &Query from Table\tIns",
                    Some(ErdAction::QueryFromTable(k.clone())),
                );
                add(app, "-", None);
            } else {
                add(
                    app,
                    "Edit &SQL...\tEnter",
                    Some(ErdAction::EditSql(k.clone())),
                );
            }
            add(
                app,
                "&Fields Editor...",
                Some(ErdAction::FieldsEditor(k.clone())),
            );
            add(
                app,
                "Select in &Object Inspector",
                Some(ErdAction::Inspect(k.clone())),
            );
            add(app, "-", None);
            if keys.len() == 1 {
                add(app, "&Rename...\tF2", Some(ErdAction::Rename(k.clone())));
            }
            add(app, "D&uplicate", Some(ErdAction::Duplicate(keys.clone())));
            let caption = if keys.len() > 1 {
                format!("&Delete {} Datasets\tDel", keys.len())
            } else {
                "&Delete from Module\tDel".to_string()
            };
            add(app, &caption, Some(ErdAction::Delete(keys)));
        } else {
            let (undo, redo) = self
                .with_surface(app, |_, s| {
                    (!s.designer.undo.is_empty(), !s.designer.redo.is_empty())
                })
                .unwrap_or((false, false));
            add(app, "&Undo", Some(ErdAction::Undo));
            add(app, "&Redo", Some(ErdAction::Redo));
            add(app, "Select &All", Some(ErdAction::SelectAll));
            add(app, "-", None);
            add(app, "&Layout Automatically", Some(ErdAction::Layout));
            add(app, "&Fit to Window\tHome", Some(ErdAction::Fit));
            add(app, "Zoom &In\t+", Some(ErdAction::ZoomIn));
            add(app, "Zoom O&ut\t-", Some(ErdAction::ZoomOut));
            add(app, "-", None);
            add(app, "Export as S&VG...", Some(ErdAction::Export(false)));
            add(app, "Export as &PNG...", Some(ErdAction::Export(true)));
            for (item, a) in &actions {
                if ((*a == ErdAction::Undo && !undo) || (*a == ErdAction::Redo && !redo))
                    && let Some(m) = app.get_mut::<MenuItem>(*item)
                {
                    m.set_enabled(false);
                }
            }
        }
        let pos = app.client_to_form(view.id(), hit.pos);
        let chosen = app.popup(popup, me, pos, Some(view.id()));
        if let Some(a) = chosen
            .and_then(|c| actions.iter().find(|(i, _)| *i == c))
            .map(|(_, a)| a.clone())
        {
            self.data_diagram_action(app, a);
        }
    }

    /// Selects dataset `key` of the module (in the designer and the Object
    /// Inspector).
    pub fn erd_select(&mut self, app: &mut App, key: &str) -> Option<ComponentId> {
        let root = self.design_root?;
        let id = erd::data_set(app, root, key)?;
        self.with_surface(app, |app, s| s.select_one(app, id));
        self.refresh(app);
        Some(id)
    }

    /// Runs a Data Diagram command (the toolbar's, the menus').
    pub fn data_diagram_action(&mut self, app: &mut App, a: ErdAction) {
        let Some(view) = self.data_diagram.as_ref().map(|t| t.view) else {
            return;
        };
        let master = matches!(a, ErdAction::SelectMaster(_));
        match a {
            ErdAction::QueryFromTable(k) | ErdAction::QueryFromRelationship(k)
                if self.surface.is_some() =>
            {
                let join = erd::parse_relationship_key(&k).is_some();
                let file = self.load_erd_file(app);
                let r = self.with_surface(app, |app, s| {
                    if join {
                        erd::new_query_from_relationship(app, s, &file, &k)
                    } else {
                        erd::new_query_from_table(app, s, &file, &k)
                    }
                });
                match r {
                    Some(Ok(q)) => {
                        let name = app
                            .get_dyn(q)
                            .map(|c| c.name().to_string())
                            .unwrap_or_default();
                        self.with_surface(app, |app, s| s.select_one(app, q));
                        self.refresh(app);
                        app[view].select_keys(std::slice::from_ref(&name));
                        app[view].reveal(&name);
                        self.set_status(
                            app,
                            format!(
                                "Added {name}{}.",
                                if join {
                                    ", the JOIN of the two tables"
                                } else {
                                    ""
                                }
                            ),
                        );
                    }
                    Some(Err(e)) => self.set_status(app, e),
                    None => {}
                }
            }
            ErdAction::QueryFromTable(_) | ErdAction::QueryFromRelationship(_) => {}
            ErdAction::DropForeignKey(k) => {
                let file = self.load_erd_file(app);
                let root = self.design_root;
                let made = root
                    .ok_or_else(|| "Open the data module first.".to_string())
                    .and_then(|r| erd::drop_foreign_key_script(app, r, &file, &k));
                match made {
                    Ok((conn, text)) => {
                        let opened = self
                            .call_feature(app, "sqleditor.open_text", &[&conn, &text])
                            .then_some(());
                        self.set_status(app, if opened.is_some() { "The script that drops the foreign key is open in the SQL editor: review it, then run it." } else { "Could not open the SQL editor." });
                    }
                    Err(e) => self.set_status(app, e),
                }
            }
            ErdAction::FieldsEditor(k) => {
                if self.erd_select(app, &k).is_some() {
                    self.run_verb(app, &crate::designer::Verb::FieldsEditor);
                }
            }
            ErdAction::Inspect(k) => {
                self.erd_select(app, &k);
            }
            ErdAction::SelectDetail(k) | ErdAction::SelectMaster(k) => {
                let (d, m) = match erd::parse_relationship_key(&k) {
                    Some((d, _, m)) => (d, m),
                    None => match k.split_once("->") {
                        Some((q, t)) => (q.to_string(), t.to_string()),
                        None => return,
                    },
                };
                let key = if master { m } else { d };
                self.erd_select(app, &key);
                app[view].select_keys(std::slice::from_ref(&key));
            }
            ErdAction::Layout => {
                let mut f = self.load_erd_file(app);
                f.positions.clear();
                self.save_erd_file(app, &f);
                self.data_diagram_refresh(app);
                app[view].fit_within(0.5);
                self.save_erd_layout(app);
            }
            ErdAction::Fit => {
                app[view].fit_within(0.3);
                self.save_erd_layout(app);
            }
            ErdAction::ZoomIn | ErdAction::ZoomOut => {
                let z = app[view].zoom();
                app[view].set_zoom(
                    if a == ErdAction::ZoomIn {
                        z * 1.2
                    } else {
                        z / 1.2
                    },
                    None,
                );
                self.save_erd_layout(app);
            }
            ErdAction::Export(png) => self.erd_export(app, png),
            ErdAction::Delete(keys) => {
                let keys = if keys.is_empty() {
                    app[view].selected_keys()
                } else {
                    keys
                };
                self.erd_delete(app, keys);
            }
            ErdAction::Rename(k) => self.erd_rename(app, &k),
            ErdAction::Duplicate(keys) => {
                let keys = if keys.is_empty() {
                    app[view].selected_keys()
                } else {
                    keys
                };
                self.erd_duplicate(app, keys);
            }
            ErdAction::EditSql(k) => {
                if self.erd_select(app, &k).is_some() {
                    self.run_verb(
                        app,
                        &crate::designer::Verb::Data(
                            crate::designer::data_editors::DataVerb::SqlEditor,
                        ),
                    );
                }
            }
            ErdAction::SelectAll => {
                let keys: Vec<String> = app[view]
                    .scene()
                    .nodes
                    .iter()
                    .map(|n| n.key.clone())
                    .collect();
                app[view].select_keys(&keys);
                self.erd_sync_tools(app);
                self.set_status(
                    app,
                    format!("{} boxes selected. Del deletes their datasets.", keys.len()),
                );
            }
            ErdAction::Undo | ErdAction::Redo => {
                let undo = a == ErdAction::Undo;
                let done = self
                    .with_surface(app, |app, s| if undo { s.undo(app) } else { s.redo(app) })
                    .unwrap_or(false);
                self.refresh(app);
                self.data_diagram_refresh(app);
                self.set_status(
                    app,
                    match (done, undo) {
                        (true, true) => "Undone.",
                        (true, false) => "Redone.",
                        (false, true) => "Nothing to undo.",
                        (false, false) => "Nothing to redo.",
                    },
                );
            }
            ErdAction::NewQuery => match self.erd_selected_keys(app).as_slice() {
                [one] if !self.erd_is_query(app, one) => {
                    let k = one.clone();
                    self.data_diagram_action(app, ErdAction::QueryFromTable(k));
                }
                _ => self.set_status(app, "Click one table box first, then New Query."),
            },
        }
    }

    /// The dataset of box `key`, when it is one.
    pub fn erd_data_set(&self, app: &App, key: &str) -> Option<ComponentId> {
        erd::data_set(app, self.design_root?, key)
    }

    /// Deletes the datasets of `keys` (and their data sources) as one undo
    /// step.  Only tables ask first: a query is its SQL, which undo brings
    /// back like the rest.
    pub fn erd_delete(&mut self, app: &mut App, keys: Vec<String>) {
        let ids: Vec<(String, ComponentId)> = keys
            .iter()
            .filter_map(|k| self.erd_data_set(app, k).map(|id| (k.clone(), id)))
            .collect();
        if ids.is_empty() {
            self.set_status(app, NOTHING_TO_DELETE);
            return;
        }
        let tables: Vec<String> = ids
            .iter()
            .filter(|(k, _)| !self.erd_is_query(app, k))
            .map(|(k, _)| k.clone())
            .collect();
        if !tables.is_empty() {
            let text = format!(
                "Delete {} from the data module?\n\nThe dataset component goes (with its data source); the table in the database is not touched. Edit > Undo brings it back.",
                if tables.len() == 1 {
                    tables[0].clone()
                } else {
                    format!("{} table datasets", tables.len())
                }
            );
            if app.message_dlg(
                "Final Forge",
                &text,
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
            {
                return;
            }
        }
        let set: Vec<ComponentId> = ids.iter().map(|(_, id)| *id).collect();
        match self.with_surface(app, |app, s| erd::delete_data_sets(app, s, &set)) {
            Some(Ok(_)) => {
                self.refresh(app);
                self.data_diagram_refresh(app);
                let what = if ids.len() == 1 {
                    ids[0].0.clone()
                } else {
                    format!("{} datasets", ids.len())
                };
                self.set_status(
                    app,
                    format!("Deleted {what}. Edit > Undo (Ctrl+Z) brings it back."),
                );
            }
            Some(Err(e)) => self.set_status(app, e),
            None => {}
        }
    }

    /// F2 / Rename: a new name for box `key`'s dataset (the box keeps its
    /// place).
    pub fn erd_rename(&mut self, app: &mut App, key: &str) {
        let Some(id) = self.erd_data_set(app, key) else {
            self.set_status(app, "Click a table or query box first, then rename it.");
            return;
        };
        let Some(new) = super::code::input_dialog(app, "Rename Dataset", "New name:", key) else {
            return;
        };
        let new = new.trim().to_string();
        if new.is_empty() || new == key {
            return;
        }
        self.save_erd_layout(app);
        if let Some(Err(e)) = self.with_surface(app, |app, s| s.rename(app, id, &new)) {
            self.set_status(app, e);
            return;
        }
        let mut f = self.load_erd_file(app);
        if let Some(p) = f.positions.remove(key) {
            f.positions.insert(new.clone(), p);
        }
        self.save_erd_file(app, &f);
        self.refresh(app);
        self.data_diagram_refresh(app);
        if let Some(view) = self.data_diagram.as_ref().map(|t| t.view) {
            app[view].select_keys(std::slice::from_ref(&new));
        }
        self.set_status(app, format!("Renamed {key} to {new}."));
    }

    /// Copies the datasets of `keys` (with their data sources) as one undo
    /// step; the copies are picked.
    pub fn erd_duplicate(&mut self, app: &mut App, keys: Vec<String>) {
        let set: Vec<ComponentId> = keys
            .iter()
            .filter_map(|k| self.erd_data_set(app, k))
            .collect();
        if set.is_empty() {
            self.set_status(app, "Click a table or query box first, then Duplicate.");
            return;
        }
        match self.with_surface(app, |app, s| erd::duplicate_data_sets(app, s, &set)) {
            Some(Ok(new)) => {
                self.refresh(app);
                self.data_diagram_refresh(app);
                let names: Vec<String> = new
                    .iter()
                    .filter(|id| {
                        self.design_root
                            .and_then(|r| {
                                erd::data_set(app, r, app.get_dyn(**id).map_or("", |c| c.name()))
                                    .filter(|d| d == *id)
                            })
                            .is_some()
                    })
                    .filter_map(|id| app.get_dyn(*id).map(|c| c.name().to_string()))
                    .collect();
                if let Some(view) = self.data_diagram.as_ref().map(|t| t.view) {
                    app[view].select_keys(&names);
                    if let Some(n) = names.first() {
                        app[view].reveal(n);
                    }
                }
                self.set_status(app, format!("Duplicated: {}.", names.join(", ")));
            }
            Some(Err(e)) => self.set_status(app, format!("Duplicate failed: {e}")),
            None => {}
        }
    }

    pub fn erd_export(&mut self, app: &mut App, png: bool) {
        let me = self.me();
        let Some(view) = self.data_diagram.as_ref().map(|t| t.view) else {
            return;
        };
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
        {
            let name = self
                .design_root
                .and_then(|r| app.get_dyn(r))
                .map(|c| c.name().to_string())
                .unwrap_or_else(|| "data".into());
            let d = &mut app[dlg].dlg;
            d.title = "Export Data Diagram".into();
            d.filter = if png {
                "PNG picture (*.png)|*.png|SVG drawing (*.svg)|*.svg".into()
            } else {
                "SVG drawing (*.svg)|*.svg|PNG picture (*.png)|*.png".into()
            };
            d.default_ext = if png { "png".into() } else { "svg".into() };
            d.file_name = format!("{name}.erd.{}", if png { "png" } else { "svg" });
            if let Some(r) = &self.project_root {
                d.initial_dir = r.display().to_string();
            }
            d.options = d.options.with(ccl::dialogs::OpenOption::OverwritePrompt);
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(file) = chosen.filter(|f| !f.is_empty()).map(PathBuf::from) else {
            return;
        };
        let scene = app[view].scene().clone();
        match super::bindings_ui::export_scene(app, &scene, &file) {
            Ok(()) => self.set_status(
                app,
                format!("Exported the data diagram to {}.", file.display()),
            ),
            Err(e) => self.set_status(app, format!("Could not export the diagram: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::command_keys;

    #[test]
    fn a_command_on_a_picked_box_takes_the_whole_selection() {
        let sel = vec!["A".to_string(), "B".to_string()];
        assert_eq!(command_keys(&sel, "B"), sel);
        assert_eq!(command_keys(&sel, "C"), vec!["C".to_string()]);
        assert_eq!(command_keys(&[], "C"), vec!["C".to_string()]);
    }
}
