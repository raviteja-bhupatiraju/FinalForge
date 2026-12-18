//! The IDE's Bindings Designer and Bindings Manager (FireMonkey's
//! LiveBindings Designer and BindingsList editor).
//!
//! * View > Bindings Designer (or "Bind Visually..." on a component of the
//!   form): a tab beside the code with the form's bindings as a diagram
//!   ([`crate::designer::binding_designer`]).  A member dragged onto
//!   another binds them, a click on a line selects its binding in the
//!   Object Inspector, Delete removes it, a double click edits it; boxes
//!   moved stay where they were put (per form, in `.forge/bindings`).
//!   Every edit is a designer edit: one undo step, the form modified; any
//!   change elsewhere (the inspector, the Structure view, undo) redraws it.
//! * View > Bindings Manager (or a double click on the Structure view's
//!   "Bindings"): every binding in one list
//!   ([`crate::designer::bindings_manager`]).

use std::path::PathBuf;

use super::iconbar::{self, IconBar, tool};
use super::*;
use crate::designer::binding_designer::{self as bd, BindingsLayout, BoxState};
use crate::designer::bindings_manager::{self, ManagerResult};
use crate::designer::uml::links;
use crate::designer::uml::view::{
    DiagramCommandArgs, DiagramEdgeArgs, DiagramHitArgs, DiagramLinkArgs, DiagramView, EdgeAction,
};

/// The Bindings Designer's tab.
pub struct BindingsTab {
    pub page: Handle<TabSheet>,
    pub view: Handle<DiagramView>,
    /// The form it shows.
    pub root: ComponentId,
    pub layout: BindingsLayout,
    /// Where the layout is kept (`None`: a form not saved yet).
    pub path: Option<PathBuf>,
    /// The positions the scene was built with (a change: the user moved
    /// something).
    shown: Vec<(String, Point)>,
    fitted: bool,
    popup: Option<ComponentId>,
    /// The type-to-filter box of the toolbar.
    pub filter: Option<Handle<ccl::searchbox::SearchBox>>,
    /// The icon toolbar.
    pub tools: Option<IconBar>,
    /// The toolbar's hint text, hidden with the filter box in list mode.
    pub hint: Option<Handle<ccl::stdctrls::Label>>,
    /// The Sources | Targets lists, shown instead of the diagram when
    /// `list_mode`.
    pub lists: Option<ListPane>,
    pub list_mode: bool,
    /// Components being dragged out of the Structure view (by name) while
    /// the drag runs.
    drag_names: Vec<String>,
}

/// The two-pane Sources | Targets alternative to the diagram.
pub struct ListPane {
    pub panel: Handle<Panel>,
    pub search: Handle<ccl::searchbox::SearchBox>,
    pub compat: Handle<ccl::stdctrls::CheckBox>,
    pub src: Handle<ListBox>,
    pub tgt: Handle<ListBox>,
    pub status: Handle<ccl::stdctrls::Label>,
    pub bar: IconBar,
    /// What the rows stand for.
    pub src_items: Vec<bd::ListMember>,
    pub tgt_items: Vec<bd::ListMember>,
}

/// What the designer's context menu does.
#[derive(Clone, Debug)]
pub enum BdAction {
    EditBinding(String),
    DeleteBinding(String),
    InspectBinding(String),
    ToggleMembers(String),
    ToggleFold(String),
    FocusMode,
    BoundOnly,
    FitSelection,
    /// A box's 3-state control: (component, state).
    SetState(String, BoxState),
    /// The state of this box for every box, or for the selected ones.
    ApplyState(String, bool),
    /// Pin (true) or unpin a property as a key one: (class, component, property, pin).
    PinKey(String, String, String, bool),
    /// Show every row of a long box, or cut it at the row limit again.
    ToggleRows(String),
    CommonOnly,
    ListMode,
    ListBind,
    ListClear,
    Hide(String),
    SelectOnForm(String),
    ShowComponent,
    Layout,
    Fit,
    Export(bool),
    Manager,
}

impl Ide {
    /// The Bindings Designer tab, when open.
    pub fn bindings_tab(&self) -> Option<&BindingsTab> {
        self.bindings_designer.as_ref()
    }

    pub fn bindings_layout_path(&self, app: &mut App) -> Option<PathBuf> {
        let file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()?;
        bd::layout_path(
            self.project_root.as_deref(),
            Some(std::path::Path::new(&file)),
        )
    }

    pub fn load_bindings_layout(
        &self,
        app: &mut App,
        root: ComponentId,
    ) -> (BindingsLayout, Option<PathBuf>) {
        let name = app
            .get_dyn(root)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let path = self.bindings_layout_path(app);
        let layout = path
            .as_deref()
            .and_then(|p| BindingsLayout::load(p).ok())
            .unwrap_or_else(|| BindingsLayout::new(&name));
        (layout, path)
    }

    /// View > Bindings Designer: the tab of the form's bindings, made or
    /// brought forward.
    pub fn open_bindings_designer(&mut self, app: &mut App) {
        let Some(root) = self.design_root.filter(|_| !self.form_closed) else {
            self.set_status(app, "Open a form to see its bindings.");
            return;
        };
        if self
            .bindings_designer
            .as_ref()
            .is_none_or(|t| !app.exists(t.page.id()))
        {
            self.make_bindings_tab(app, root);
        }
        let page = self.bindings_designer.as_ref().map(|t| t.page.id());
        if let Some(pc) = self.editor_pages {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, page));
        }
        self.bindings_designer_refresh(app);
        self.editor_page_changed(app);
    }

    /// "Bind Visually...": the selected components shown in the designer
    /// with all their members.
    pub fn bind_visually(&mut self, app: &mut App) {
        let Some(root) = self.design_root else { return };
        let sel = self
            .with_surface(app, |_, s| s.designer.selection().to_vec())
            .unwrap_or_default();
        self.open_bindings_designer(app);
        let names: Vec<String> = sel
            .iter()
            .filter(|id| **id != root || sel.len() == 1)
            .filter_map(|id| app.get_dyn(*id).map(|c| c.name().to_string()))
            .filter(|n| !n.is_empty())
            .collect();
        if let Some(t) = self.bindings_designer.as_mut() {
            for n in &names {
                t.layout.show_common(n);
            }
        }
        self.save_bindings_layout(app);
        self.bindings_designer_refresh(app);
        if let Some(t) = &self.bindings_designer {
            let v = t.view;
            app[v].select_keys(&names);
            if let Some(n) = names.first() {
                app[v].reveal(n);
            }
        }
        self.set_status(
            app,
            "Drag from a member to another member to bind them; click a line to edit it.",
        );
    }

    pub fn make_bindings_tab(&mut self, app: &mut App, root: ComponentId) {
        let me = self.me();
        let Some(pages) = self.editor_pages else {
            return;
        };
        let page = app.create_control::<TabSheet>(Some(me), pages.id());
        app[page].set_caption("Bindings");
        let bar = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(34);
            p.bevel_outer = BevelKind::None;
            p.ctl
                .set_color(ccl::styles::adapt(Color::Rgb(246, 247, 250)));
        }
        let tools = iconbar::icon_bar(app, me, bar.id(), "Bindings", vec![
            tool("layout", "workflow", "Layout", "", "Lay the diagram out again (forgets where boxes were moved)"),
            tool("fit", "maximize", "Fit", "Home", "Show the whole diagram"),
            tool("fit_sel", "scan", "Fit Selection", "", "Zoom to the selected components"),
            iconbar::SEP,
            tool("show", "eye", "Show Component", "", "Show another component of the form"),
            tool("focus", "focus", "Focus", "", "Show only the selected component and what it is bound to (again: all)").toggle(),
            tool("bound", "link", "Bound Only", "", "Show only bound components and their bound members (again: all)").toggle(),
            tool("common", "list-checks", "Common Only", "", "Show only the common (published) properties of components, besides the bound ones").toggle(),
            iconbar::SEP,
            tool("lists", "columns-2", "Sources | Targets", "", "Bind from two searchable lists instead of the diagram").toggle(),
            tool("manager", "table-properties", "Bindings Manager", "", "Every binding of the form in a list, editable"),
            tool("export", "download", "Export", "", "Save the diagram as SVG or PNG"),
        ]);
        tools.place(app, Rect::bounds(4, 2, tools.width, 30));
        for (name, a) in [
            ("layout", BdAction::Layout),
            ("fit", BdAction::Fit),
            ("fit_sel", BdAction::FitSelection),
            ("show", BdAction::ShowComponent),
            ("focus", BdAction::FocusMode),
            ("bound", BdAction::BoundOnly),
            ("common", BdAction::CommonOnly),
            ("lists", BdAction::ListMode),
            ("manager", BdAction::Manager),
            ("export", BdAction::Export(false)),
        ] {
            let Some(btn) = tools.button(app, name) else {
                continue;
            };
            tools.on(app, name, move |app| {
                let a = a.clone();
                app.defer_until_back(btn, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_action(app, a));
                });
            });
        }
        let mut x = tools.width + 4;
        let filter = crate::designer::filterbox::filter_box(app, me, bar.id(), "");
        app[filter].ctl.set_bounds(x + 8, 5, 190, 24);
        app[filter]
            .ctl
            .set_hint("Type to filter components and properties (Ctrl+F; Esc clears)");
        app[filter].ctl.set_show_hint(true);
        app[filter].on_change.set(move |app, sender, _| {
            let text = sender
                .downcast_ref::<ccl::searchbox::SearchBox>()
                .map(|e| e.text())
                .unwrap_or_default();
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_set_filter(app, &text));
            });
        });
        app[filter].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::ESCAPE) {
                a.key = None;
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_set_filter(app, ""));
                });
            }
        });
        x += 198;
        let hint = app.create_control::<ccl::stdctrls::Label>(Some(me), bar.id());
        app[hint]
            .set_caption("Drag a member onto another \u{00B7} Del removes \u{00B7} Enter edits");
        app[hint].ctl.set_bounds(x + 12, 9, 420, 20);
        app[hint].ctl.font_mut().color = ccl::styles::adapt(Color::Rgb(110, 116, 128));
        let view = app.create_control::<DiagramView>(Some(me), page.id());
        {
            let v = &mut app[view];
            v.ctl.set_align(Align::Client);
            v.links = true;
            v.link_filter = Some(bd::link_filter);
            v.ctl
                .set_hint("Click a pill to change how much of the box shows");
            v.ctl.set_show_hint(true);
            v.message = "No bindings yet: Bind Visually on a component, or drop a DataSource and drag a field onto a control's property.".into();
        }
        self.hook_bindings_view(app, view);
        let lists = self.make_bindings_lists(app, page.id());
        let (layout, path) = self.load_bindings_layout(app, root);
        let zoom = layout.zoom;
        self.bindings_designer = Some(BindingsTab {
            page,
            view,
            root,
            layout,
            path,
            shown: Vec::new(),
            fitted: false,
            popup: None,
            filter: Some(filter),
            tools: Some(tools),
            hint: Some(hint),
            lists: Some(lists),
            list_mode: false,
            drag_names: Vec::new(),
        });
        app[view].set_zoom(zoom, Some(Point::new(0, 0)));
        app.sync();
    }

    /// The Sources | Targets pane (hidden until its toolbar button).
    pub fn make_bindings_lists(&mut self, app: &mut App, page: ComponentId) -> ListPane {
        let me = self.me();
        let panel = app.create_control::<Panel>(Some(me), page);
        {
            let p = &mut app[panel];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_visible(false);
        }
        let top = app.create_control::<Panel>(Some(me), panel.id());
        {
            let p = &mut app[top];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(36);
            p.bevel_outer = BevelKind::None;
            p.ctl
                .set_color(ccl::styles::adapt(Color::Rgb(246, 247, 250)));
        }
        let search = crate::designer::filterbox::filter_box(
            app,
            me,
            top.id(),
            "Search sources and targets (Component.Member, class)",
        );
        app[search].ctl.set_bounds(8, 6, 240, 24);
        app[search].ctl.set_hint("Words that must all appear in Component.Member or the class; a search reaches every property");
        app[search].ctl.set_show_hint(true);
        app[search].on_change.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_fill_lists(app));
            });
        });
        let compat = app.create_control::<ccl::stdctrls::CheckBox>(Some(me), top.id());
        app[compat].ctl.set_caption("Compatible types only");
        app[compat].ctl.set_bounds(258, 8, 170, 20);
        app[compat].ctl.set_hint("With a member picked on one side, list only what its type can be bound to without a converter");
        app[compat].ctl.set_show_hint(true);
        app[compat].set_checked(true);
        app[compat].on_change.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_fill_lists(app));
            });
        });
        let bar = iconbar::icon_bar(
            app,
            me,
            top.id(),
            "BindingsLists",
            vec![
                tool(
                    "bind",
                    "link",
                    "Bind",
                    "Enter",
                    "Bind the picked source to the picked target",
                ),
                tool(
                    "clear",
                    "x",
                    "Clear Picks",
                    "Esc",
                    "Forget both picks and list everything again",
                ),
            ],
        );
        bar.place(app, Rect::bounds(436, 3, bar.width, 30));
        for (name, a) in [("bind", BdAction::ListBind), ("clear", BdAction::ListClear)] {
            let Some(btn) = bar.button(app, name) else {
                continue;
            };
            bar.on(app, name, move |app| {
                let a = a.clone();
                app.defer_until_back(btn, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_action(app, a));
                });
            });
        }
        bar.set_enabled(app, "bind", false);
        let status = app.create_control::<ccl::stdctrls::Label>(Some(me), top.id());
        app[status]
            .ctl
            .set_bounds(436 + bar.width + 12, 10, 520, 20);
        app[status].ctl.font_mut().color = ccl::styles::adapt(Color::Rgb(110, 116, 128));
        let mut boxes = Vec::new();
        let left = app.create_control::<Panel>(Some(me), panel.id());
        {
            let p = &mut app[left];
            p.ctl.set_align(Align::Left);
            p.ctl.set_width(480);
            p.bevel_outer = BevelKind::None;
        }
        let splitter = app.create_control::<Splitter>(Some(me), panel.id());
        if let Some(c) = app.control_mut(splitter.id()) {
            c.ctl_mut().set_align(Align::Left);
            c.ctl_mut().set_width(6);
        }
        let right = app.create_control::<Panel>(Some(me), panel.id());
        {
            let p = &mut app[right];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        for (side, parent, caption) in [
            (
                bd::Side::Sources,
                left,
                "Sources (data and properties that supply a value)",
            ),
            (
                bd::Side::Targets,
                right,
                "Targets (properties that show or take the value)",
            ),
        ] {
            let head = app.create_control::<ccl::stdctrls::Label>(Some(me), parent.id());
            app[head].set_caption(caption);
            app[head].ctl.set_align(Align::Top);
            app[head].ctl.set_height(24);
            let bold = app[head].ctl.font().clone().with_style(FontStyle::Bold);
            *app[head].ctl.font_mut() = bold;
            let lb = app.create_control::<ListBox>(Some(me), parent.id());
            app[lb].ctl.set_align(Align::Client);
            app[lb].on_selection_change.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_fill_lists(app));
                });
            });
            if side == bd::Side::Targets {
                app[lb].on_dbl_click.set(move |app, sender, _| {
                    app.defer_until_back(sender.base().id(), move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_list_bind(app));
                    });
                });
            }
            boxes.push(lb);
        }
        ListPane {
            panel,
            search,
            compat,
            src: boxes[0],
            tgt: boxes[1],
            status,
            bar,
            src_items: Vec::new(),
            tgt_items: Vec::new(),
        }
    }

    /// Shows the Sources | Targets pane instead of the diagram (`None`:
    /// the other way round than now).
    pub fn bindings_set_list_mode(&mut self, app: &mut App, on: Option<bool>) {
        let Some(t) = self.bindings_designer.as_mut() else {
            return;
        };
        let on = on.unwrap_or(!t.list_mode);
        t.list_mode = on;
        let view = t.view;
        if let Some(lp) = &t.lists {
            app[lp.panel].ctl.set_visible(on);
        }
        app[view].ctl.set_visible(!on);
        let (filter, hint) = (t.filter, t.hint);
        if let Some(f) = filter {
            app[f].ctl.set_visible(!on);
        }
        if let Some(h) = hint {
            app[h].ctl.set_visible(!on);
        }
        if on {
            self.bindings_fill_lists(app);
            if let Some(lp) = self
                .bindings_designer
                .as_ref()
                .and_then(|t| t.lists.as_ref())
            {
                app.set_focus(lp.search.id());
            }
        }
        if let Some(bar) = self
            .bindings_designer
            .as_ref()
            .and_then(|t| t.tools.clone())
        {
            bar.set_down(app, "lists", on);
        }
    }

    /// The member picked in a list.
    pub fn picked_member(&self, app: &App, side: bd::Side) -> Option<bd::ListMember> {
        let lp = self.bindings_designer.as_ref()?.lists.as_ref()?;
        let (lb, items) = match side {
            bd::Side::Sources => (lp.src, &lp.src_items),
            bd::Side::Targets => (lp.tgt, &lp.tgt_items),
        };
        usize::try_from(app[lb].item_index())
            .ok()
            .and_then(|i| items.get(i).cloned())
    }

    /// The two lists again from the form and the search, the picks kept;
    /// a pick on one side narrows the other to what it can be bound to.
    pub fn bindings_fill_lists(&mut self, app: &mut App) {
        let Some(root) = self.design_root else { return };
        let Some(t) = self.bindings_designer.as_ref().filter(|t| t.list_mode) else {
            return;
        };
        let Some(lp) = t.lists.as_ref() else { return };
        let (search, compat, common, bar) = (
            app[lp.search].text().to_string(),
            app[lp.compat].checked(),
            t.layout.common_only,
            lp.bar.clone(),
        );
        let (src_box, tgt_box, status) = (lp.src, lp.tgt, lp.status);
        let s = self.picked_member(app, bd::Side::Sources);
        let g = self.picked_member(app, bd::Side::Targets);
        let key = |m: &Option<bd::ListMember>| m.as_ref().map(|m| (m.comp.clone(), m.port.clone()));
        let qs = bd::ListQuery {
            search: search.clone(),
            partner: key(&g),
            compatible: compat,
            common_only: common,
        };
        let qt = bd::ListQuery {
            search,
            partner: key(&s),
            compatible: compat,
            common_only: common,
        };
        let srcs = bd::list_members(app, root, bd::Side::Sources, &qs);
        let tgts = bd::list_members(app, root, bd::Side::Targets, &qt);
        let text = |m: &bd::ListMember| {
            let ty = m.group.caption();
            format!(
                "{}{}   \u{00B7} {}{}",
                if m.bound { "\u{25CF} " } else { "    " },
                m.label(),
                m.class,
                if ty.is_empty() {
                    String::new()
                } else {
                    format!(" \u{00B7} {ty}")
                }
            )
        };
        for (lb, items, pick) in [(src_box, &srcs, &s), (tgt_box, &tgts, &g)] {
            let lines: Vec<String> = items.iter().map(&text).collect();
            let same = app[lb].items().as_slice() == lines.as_slice();
            if !same {
                let mut it = app[lb].items_mut();
                it.clear();
                for l in &lines {
                    it.add(l.clone());
                }
            }
            let at = pick
                .as_ref()
                .and_then(|p| {
                    items
                        .iter()
                        .position(|m| m.comp == p.comp && m.port == p.port)
                })
                .map_or(-1, |i| i as i32);
            if app[lb].item_index() != at {
                app[lb].set_item_index(at);
            }
        }
        let ready = s.is_some() && g.is_some();
        bar.set_enabled(app, "bind", ready);
        let msg = match (&s, &g) {
            (Some(a), Some(b)) => format!(
                "Bind {} to {}  (Enter, or double-click the target)",
                a.label(),
                b.label()
            ),
            (Some(_), None) => format!(
                "{} source(s), {} target(s) fit the source: pick a target",
                srcs.len(),
                tgts.len()
            ),
            (None, Some(_)) => format!(
                "{} target(s), {} source(s) fit the target: pick a source",
                tgts.len(),
                srcs.len()
            ),
            (None, None) => format!(
                "{} source(s), {} target(s): pick one of each",
                srcs.len(),
                tgts.len()
            ),
        };
        app[status].set_caption(&msg);
        if let Some(lp) = self
            .bindings_designer
            .as_mut()
            .and_then(|t| t.lists.as_mut())
        {
            lp.src_items = srcs;
            lp.tgt_items = tgts;
        }
    }

    /// Bind the picked source to the picked target (one undo step).
    pub fn bindings_list_bind(&mut self, app: &mut App) {
        let (Some(s), Some(g)) = (
            self.picked_member(app, bd::Side::Sources),
            self.picked_member(app, bd::Side::Targets),
        ) else {
            self.set_status(app, "Pick a source and a target first.");
            return;
        };
        let a = DiagramLinkArgs {
            from_key: s.comp,
            from_port: s.port,
            to_key: g.comp,
            to_port: g.port,
        };
        self.bindings_link(app, &a);
        self.bindings_designer_refresh(app);
    }

    /// Forget both picks.
    pub fn bindings_list_clear(&mut self, app: &mut App) {
        let Some(lp) = self
            .bindings_designer
            .as_ref()
            .and_then(|t| t.lists.as_ref())
        else {
            return;
        };
        let (a, b) = (lp.src, lp.tgt);
        app[a].set_item_index(-1);
        app[b].set_item_index(-1);
        self.bindings_fill_lists(app);
    }

    pub fn hook_bindings_view(&mut self, app: &mut App, view: Handle<DiagramView>) {
        let me = self.me();
        let v = &mut app[view];
        v.on_link.set(move |app, sender, a: &mut DiagramLinkArgs| {
            let a = a.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_link(app, &a));
            });
        });
        v.on_edge.set(move |app, sender, a: &mut DiagramEdgeArgs| {
            let a = a.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_edge(app, &a));
            });
        });
        v.on_command
            .set(move |app, sender, a: &mut DiagramCommandArgs| {
                let a = a.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_command(app, &a));
                });
            });
        v.on_changed.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_view_changed(app));
            });
        });
        v.on_activate
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let a = a.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_activate(app, &a));
                });
            });
        v.on_context
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let a = a.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.bindings_context_menu(app, &a));
                });
            });
    }

    /// The diagram again from the form (keeping the view's zoom, scroll
    /// and selection); a new form brings its own layout.
    pub fn bindings_designer_refresh(&mut self, app: &mut App) {
        let Some(root) = self.design_root.filter(|_| !self.form_closed) else {
            return;
        };
        let Some(t) = self.bindings_designer.as_ref() else {
            return;
        };
        if !app.exists(t.page.id()) {
            self.bindings_designer = None;
            return;
        }
        if t.root != root || !app.exists(t.root) {
            let (layout, path) = self.load_bindings_layout(app, root);
            let t = self.bindings_designer.as_mut().unwrap();
            t.root = root;
            t.layout = layout;
            t.path = path;
            t.fitted = false;
        }
        // A box never grows past what the view's height holds.
        let h = self
            .bindings_designer
            .as_ref()
            .map_or(0, |t| app[t.view].ctl.height());
        if h > 50 {
            self.bindings_designer.as_mut().unwrap().layout.row_cap = bd::viewport_cap(h, 25);
        }
        let t = self.bindings_designer.as_ref().unwrap();
        let view = t.view;
        let scene = bd::bindings_scene(app, root, &t.layout, app.metrics());
        let shown: Vec<(String, Point)> =
            scene.nodes.iter().map(|n| (n.key.clone(), n.pos)).collect();
        let empty = scene.nodes.is_empty();
        let sel = app[view].selected_keys();
        let scene = {
            let t = self.bindings_designer.as_mut().unwrap();
            t.layout.selected = sel.clone();
            bd::bindings_scene(app, root, &t.layout, app.metrics())
        };
        app[view].set_scene(scene, &sel);
        let t = self.bindings_designer.as_mut().unwrap();
        t.shown = shown;
        if let Some(bar) = t.tools.clone() {
            for (name, on) in [
                ("focus", t.layout.focus.is_some()),
                ("bound", t.layout.bound_only),
                ("common", t.layout.common_only),
                ("lists", t.list_mode),
            ] {
                bar.set_down(app, name, on);
            }
        }
        if t.list_mode {
            self.bindings_fill_lists(app);
        }
        let t = self.bindings_designer.as_mut().unwrap();
        if !t.fitted && !empty && app[view].ctl.width() > 50 {
            t.fitted = true;
            if t.layout.positions.is_empty() || t.layout.zoom == 1.0 {
                app[view].fit_within(0.75);
            }
        }
    }

    /// The Bindings Designer's page came forward (`true`: it is the
    /// active page).
    pub fn bindings_page_activated(&mut self, app: &mut App) -> bool {
        let active = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        let Some(t) = self
            .bindings_designer
            .as_ref()
            .filter(|t| Some(t.page.id()) == active)
        else {
            return false;
        };
        let view = t.view;
        self.bindings_designer_refresh(app);
        app.set_focus(view.id());
        let name = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        self.set_status(
            app,
            format!(
                "Bindings of {name}: drag a member onto another to bind them; right-click for more."
            ),
        );
        true
    }

    /// The Bindings Designer's page is closing.
    pub fn bindings_close_page(&mut self, app: &mut App, page: ComponentId) -> bool {
        if self
            .bindings_designer
            .as_ref()
            .is_none_or(|t| t.page.id() != page)
        {
            return false;
        }
        self.save_bindings_layout(app);
        let t = self.bindings_designer.take().unwrap();
        app.destroy(t.page);
        self.show_design_page(app);
        true
    }

    pub fn save_bindings_layout(&mut self, app: &mut App) {
        let Some(t) = self.bindings_designer.as_ref() else {
            return;
        };
        if let Some(p) = &t.path
            && let Err(e) = t.layout.save(p)
        {
            self.set_status(app, format!("Could not save the bindings layout: {e}"));
        }
    }

    /// Boxes moved, zoom changed: remembered.
    pub fn bindings_view_changed(&mut self, app: &mut App) {
        let Some(t) = self.bindings_designer.as_ref() else {
            return;
        };
        let view = t.view;
        let (positions, zoom, sel) = {
            let v = &app[view];
            (v.positions(), v.zoom(), v.selected_keys())
        };
        let t = self.bindings_designer.as_mut().unwrap();
        let moved =
            positions.len() != t.shown.len() || positions.iter().zip(&t.shown).any(|(a, b)| a != b);
        if moved {
            t.layout.positions = positions
                .iter()
                .map(|(k, p)| (k.clone(), (p.x, p.y)))
                .collect();
            t.shown = positions;
        }
        t.layout.zoom = (zoom * 100.0).round() / 100.0;
        let reselect = t.layout.selected != sel
            && (t.shown.len() > bd::COLLAPSE_AFTER || t.layout.focus.is_some());
        if reselect {
            t.layout.selected = sel.clone();
        }
        self.save_bindings_layout(app);
        if reselect {
            self.bindings_designer_refresh(app);
        }
        // A box picked in the diagram is picked on the form too.
        if let (Some(root), [one]) = (self.design_root, sel.as_slice())
            && let Some(id) = bd::component(app, root, one)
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

    /// A member dragged onto another: the binding.
    pub fn bindings_link(&mut self, app: &mut App, a: &DiagramLinkArgs) {
        let Some(root) = self.design_root else { return };
        let (Some(from), Some(to)) = (
            bd::component(app, root, &a.from_key),
            bd::component(app, root, &a.to_key),
        ) else {
            return;
        };
        let r = self.with_surface(app, |app, s| {
            s.link_members(app, from, &a.from_port, to, &a.to_port)
        });
        match r {
            Some(Ok(b)) => {
                let d = crate::designer::bindings::describe(app, b);
                let key = app.get_dyn(b).map(|c| c.name().to_string());
                self.with_surface(app, |app, s| s.select_one(app, b));
                self.refresh(app);
                if let Some(t) = &self.bindings_designer {
                    app[t.view].select_edge_key(key.as_deref());
                }
                self.set_status(app, format!("Bound: {d}."));
            }
            Some(Err(e)) => self.set_status(app, e),
            None => {}
        }
    }

    /// A line selected (its binding in the Object Inspector) or activated
    /// (edited).
    pub fn bindings_edge(&mut self, app: &mut App, a: &DiagramEdgeArgs) {
        let Some(root) = self.design_root else { return };
        let Some(b) = a
            .key
            .as_deref()
            .and_then(|k| bd::edge_binding(app, root, k))
        else {
            return;
        };
        match a.action {
            EdgeAction::Select => {
                self.with_surface(app, |app, s| s.select_one(app, b));
                self.refresh(app);
                let d = crate::designer::bindings::describe(app, b);
                let status = crate::designer::bindings::binding_status(app, b)
                    .map(|e| format!(" \u{2014} {e}"))
                    .unwrap_or_default();
                self.set_status(app, format!("{d}{status}"));
            }
            EdgeAction::Activate => self.edit_binding(app, b),
        }
    }

    /// Edits binding `b`: the Bind dialog of its property (a list binding
    /// in the Object Inspector).
    pub fn edit_binding(&mut self, app: &mut App, b: ComponentId) {
        let list = app
            .get_dyn(b)
            .is_some_and(|c| c.class_name() == "ListBinding");
        let target = app
            .get_dyn(b)
            .and_then(|c| c.get_prop("Target"))
            .and_then(|v| v.as_ref().flatten());
        let prop = app
            .get_dyn(b)
            .and_then(|c| c.get_prop("TargetProperty"))
            .map(|v| v.to_text())
            .unwrap_or_default();
        match target {
            Some(t) if !list && !prop.is_empty() => self.bind_property(app, t, &prop),
            _ => {
                self.with_surface(app, |app, s| s.select_one(app, b));
                self.refresh(app);
                self.set_status(app, "Edit the list binding in the Object Inspector.");
            }
        }
    }

    /// The filter box changed: the diagram shows what matches.
    pub fn bindings_set_filter(&mut self, app: &mut App, text: &str) {
        let Some(t) = self.bindings_designer.as_mut() else {
            return;
        };
        if t.layout.filter == text {
            return;
        }
        t.layout.filter = text.to_string();
        let (view, edit) = (t.view, t.filter);
        if let Some(e) = edit.filter(|e| app[*e].text() != text) {
            app[e].set_text(text);
        }
        self.bindings_designer_refresh(app);
        app[view].fit_within(0.5);
    }

    /// Ctrl+F in the Bindings Designer: the filter box takes the focus.
    pub fn bindings_find(&mut self, app: &mut App) -> bool {
        let active = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        let Some(e) = self
            .bindings_designer
            .as_ref()
            .filter(|t| Some(t.page.id()) == active)
            .and_then(|t| t.filter)
        else {
            return false;
        };
        app.set_focus(e.id());
        true
    }

    /// Zooms to the selected boxes (all of them when none is).
    pub fn bindings_fit_selection(&mut self, app: &mut App) {
        let Some(view) = self.bindings_designer.as_ref().map(|t| t.view) else {
            return;
        };
        let keys = app[view].selected_keys();
        match keys.first() {
            Some(k) => {
                app[view].reveal(k);
                app[view].set_zoom(1.0, None);
                app[view].reveal(k);
            }
            None => app[view].fit_within(0.3),
        }
        self.bindings_view_changed(app);
    }

    pub fn bindings_remove(&mut self, app: &mut App, key: &str) {
        let Some(root) = self.design_root else { return };
        let Some(b) = bd::edge_binding(app, root, key) else {
            return;
        };
        let d = crate::designer::bindings::describe(app, b);
        match self.with_surface(app, |app, s| s.remove_binding(app, b)) {
            Some(Ok(())) => self.set_status(app, format!("Removed the binding {d}.")),
            Some(Err(e)) => self.set_status(app, e),
            None => {}
        }
        self.refresh(app);
    }

    pub fn bindings_command(&mut self, app: &mut App, a: &DiagramCommandArgs) {
        match a.command.as_str() {
            "delete-edge" => {
                if let Some(k) = a.edge.clone() {
                    self.bindings_remove(app, &k);
                }
            }
            "hide" => {
                for k in &a.keys {
                    if let Some(t) = self.bindings_designer.as_mut() {
                        t.layout.hide(k);
                    }
                }
                self.save_bindings_layout(app);
                self.bindings_designer_refresh(app);
            }
            c if c.starts_with("state:") => {
                // A header pill: that state, or the next one when it is the box's now.
                let Some(k) = a.keys.first().cloned() else {
                    return;
                };
                let want = c["state:".len()..]
                    .parse::<usize>()
                    .map(BoxState::from_index)
                    .unwrap_or(BoxState::Key);
                let view = self.bindings_designer.as_ref().map(|t| t.view);
                let now = view
                    .and_then(|v| {
                        app[v]
                            .scene()
                            .index_of(&k)
                            .and_then(|i| links::box_state_of(&app[v].scene().nodes[i]))
                    })
                    .map(BoxState::from_index);
                self.bindings_set_state(
                    app,
                    &[k],
                    if now == Some(want) { want.next() } else { want },
                );
            }
            "rename" => {
                if let Some(k) = a.edge.clone() {
                    self.bindings_edge(
                        app,
                        &DiagramEdgeArgs {
                            action: EdgeAction::Activate,
                            edge: None,
                            key: Some(k),
                        },
                    );
                }
            }
            _ => {}
        }
    }

    /// A click on a box's "... more" row shows (or hides) its other
    /// members; a double click on a box selects its component.
    pub fn bindings_activate(&mut self, app: &mut App, a: &DiagramHitArgs) {
        let Some(t) = self.bindings_designer.as_ref() else {
            return;
        };
        let view = t.view;
        let Some(key) = a.key.clone() else { return };
        let more = a
            .node
            .zip(a.row)
            .and_then(|(i, (c, r))| {
                app[view]
                    .scene()
                    .nodes
                    .get(i)
                    .and_then(|n| n.compartments.get(c))
                    .and_then(|c| c.get(r))
                    .map(links::is_more_row)
            })
            .unwrap_or(false);
        let folded = a
            .node
            .and_then(|i| app[view].scene().nodes.get(i))
            .is_some_and(|n| n.compartments.is_empty());
        let cap = a
            .node
            .zip(a.row)
            .and_then(|(i, (c, r))| {
                app[view]
                    .scene()
                    .nodes
                    .get(i)
                    .and_then(|n| n.compartments.get(c))
                    .and_then(|c| c.get(r))
                    .map(links::is_cap_row)
            })
            .unwrap_or(false);
        if cap {
            self.bindings_action(app, BdAction::ToggleRows(key));
        } else if more {
            self.bindings_action(app, BdAction::ToggleMembers(key));
        } else if folded {
            self.bindings_action(app, BdAction::ToggleFold(key));
        } else {
            self.bindings_action(app, BdAction::SelectOnForm(key));
        }
    }

    /// Gives the boxes of `names` the state `st` (remembered), redrawn.
    pub fn bindings_set_state(&mut self, app: &mut App, names: &[String], st: BoxState) {
        let Some(t) = self.bindings_designer.as_mut() else {
            return;
        };
        t.layout.set_states(names, st);
        self.save_bindings_layout(app);
        self.bindings_designer_refresh(app);
        let n = names.len();
        self.set_status(
            app,
            format!(
                "{} box{} show {}.",
                n,
                if n == 1 { "" } else { "es" },
                st.caption().to_lowercase()
            ),
        );
    }

    /// Whether the Bindings Designer's diagram is what the editor shows now.
    pub fn bindings_surface_visible(&self, app: &App) -> bool {
        let active = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        self.bindings_designer
            .as_ref()
            .is_some_and(|t| Some(t.page.id()) == active && !t.list_mode && app.exists(t.view.id()))
    }

    /// The diagram point under `pos` (the IDE's client coordinates) when it
    /// is over the Bindings Designer's diagram.
    pub fn bindings_drop_point(&self, app: &App, pos: Point) -> Option<Point> {
        if !self.bindings_surface_visible(app) {
            return None;
        }
        let view = self.bindings_designer.as_ref()?.view;
        let origin = app.client_to_form(view.id(), Point::new(0, 0));
        let (w, h) = (app[view].ctl.width(), app[view].ctl.height());
        let local = Point::new(pos.x - origin.x, pos.y - origin.y);
        (local.x >= 0 && local.y >= 0 && local.x < w && local.y < h)
            .then(|| app[view].to_diagram(local))
    }

    /// The components a drag out of the Structure view carries: the dragged
    /// row, and the other selected rows when it is one of them.
    pub fn structure_drag_names(&self, app: &App, node: ccl::comctrls::NodeId) -> Vec<String> {
        let (Some(root), Some(st)) = (self.design_root, self.structure) else {
            return Vec::new();
        };
        let rows = crate::designer::inspector::tree(app, root);
        let selected = app[st].selections();
        let nodes = if selected.contains(&node) {
            selected
        } else {
            vec![node]
        };
        nodes
            .into_iter()
            .filter_map(|n| app[st].items.get(n).map(|x| x.data as usize))
            .filter_map(|i| rows.get(i))
            .filter(|r| {
                !crate::designer::inspector::is_group_row(r)
                    && !r.name.is_empty()
                    && !crate::designer::bindings::is_binding(app, r.id)
            })
            .map(|r| r.name.clone())
            .collect()
    }

    /// The Structure view's rows dragged out (`on_item_drag`): over the
    /// Bindings Designer's diagram the boxes of the components would land
    /// as outlines at the pointer, and the drop adds them there.  Anywhere
    /// else the drag does nothing.
    pub fn structure_item_drag(&mut self, app: &mut App, a: &ccl::comctrls::TreeItemDragArgs) {
        use ccl::comctrls::TabDragPhase;
        match a.phase {
            TabDragPhase::Begin => {
                let names = self.structure_drag_names(app, a.node);
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.drag_names = names;
                }
            }
            TabDragPhase::Move => {
                let Some(t) = self
                    .bindings_designer
                    .as_ref()
                    .filter(|t| !t.drag_names.is_empty())
                else {
                    return;
                };
                let (view, names) = (t.view, t.drag_names.clone());
                match self.bindings_drop_point(app, a.pos) {
                    Some(at) => {
                        let ghosts = self.bindings_ghosts(app, &names, at);
                        let (new, old) =
                            (ghosts.len(), names.len() - ghosts.len().min(names.len()));
                        app[view].set_drop_ghosts(ghosts);
                        let msg = match (new, old) {
                            (0, _) => "Already on the diagram: drop to select them.".to_string(),
                            (n, 0) => format!(
                                "Drop to add {n} component{} to the diagram here.",
                                if n == 1 { "" } else { "s" }
                            ),
                            (n, o) => format!(
                                "Drop to add {n} component{} here ({o} already on the diagram will be selected).",
                                if n == 1 { "" } else { "s" }
                            ),
                        };
                        self.set_status(app, msg);
                    }
                    None => app[view].set_drop_ghosts(Vec::new()),
                }
            }
            TabDragPhase::Drop => {
                let Some(t) = self.bindings_designer.as_mut() else {
                    return;
                };
                let (view, names) = (t.view, std::mem::take(&mut t.drag_names));
                app[view].set_drop_ghosts(Vec::new());
                if names.is_empty() {
                    return;
                }
                if let Some(at) = self.bindings_drop_point(app, a.pos) {
                    self.bindings_drop_components(app, &names, Some(at));
                }
            }
            TabDragPhase::Cancel => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.drag_names.clear();
                    let view = t.view;
                    app[view].set_drop_ghosts(Vec::new());
                }
            }
        }
    }

    /// The outlines of the boxes that `names` would add at diagram point
    /// `at`: the sizes of the boxes (a typical one for a new box).
    pub fn bindings_ghosts(&self, app: &App, names: &[String], at: Point) -> Vec<(Rect, String)> {
        let Some(t) = self.bindings_designer.as_ref() else {
            return Vec::new();
        };
        let scene = app[t.view].scene();
        let new: Vec<&String> = names
            .iter()
            .filter(|n| scene.index_of(n).is_none())
            .collect();
        let sizes: Vec<Size> = new.iter().map(|_| Size::new(190, 110)).collect();
        let at_pts = bd::drop_positions(&sizes, at, bd::NODE_GAP);
        new.into_iter()
            .zip(sizes)
            .zip(at_pts)
            .map(|((n, s), p)| (Rect::new(p.x, p.y, p.x + s.cx, p.y + s.cy), n.clone()))
            .collect()
    }

    /// Adds the boxes of the components `names` (a drop from the Structure
    /// view) in the key-properties state, laid out in a grid from `at` (a
    /// diagram point; `None`: where the layout puts new boxes).  A
    /// component already on the diagram is only selected and brought into
    /// view.  Returns how many boxes were added.
    pub fn bindings_drop_components(
        &mut self,
        app: &mut App,
        names: &[String],
        at: Option<Point>,
    ) -> usize {
        let Some(root) = self.design_root else {
            return 0;
        };
        let Some(view) = self.bindings_designer.as_ref().map(|t| t.view) else {
            return 0;
        };
        let mut wanted: Vec<String> = Vec::new();
        for n in names {
            if let Some(id) = bd::component(app, root, n)
                && !crate::designer::bindings::is_binding(app, id)
                && let Some(c) = app
                    .get_dyn(id)
                    .map(|c| c.name().to_string())
                    .filter(|c| !c.is_empty())
                && !wanted.contains(&c)
            {
                wanted.push(c);
            }
        }
        if wanted.is_empty() {
            return 0;
        }
        // Whatever hides boxes (focus, only bound, the filter) would hide the new ones too.
        let edit = {
            let t = self.bindings_designer.as_mut().unwrap();
            let hiding =
                t.layout.focus.is_some() || t.layout.bound_only || !t.layout.filter.is_empty();
            t.layout.focus = None;
            t.layout.bound_only = false;
            t.layout.filter.clear();
            // The first box dropped on an empty diagram stays where it was put (no fit-to-view).
            t.fitted |= at.is_some();
            hiding.then_some(t.filter).flatten()
        };
        if let Some(e) = edit {
            app[e].set_text("");
        }
        self.bindings_designer_refresh(app);
        let on: Vec<bool> = wanted
            .iter()
            .map(|n| app[view].scene().index_of(n).is_some())
            .collect();
        let new: Vec<String> = wanted
            .iter()
            .zip(&on)
            .filter(|(_, o)| !**o)
            .map(|(n, _)| n.clone())
            .collect();
        if !new.is_empty() {
            // The boxes now on the diagram keep their places while the new ones come.
            let here = app[view].positions();
            let t = self.bindings_designer.as_mut().unwrap();
            t.layout.positions = here.iter().map(|(k, p)| (k.clone(), (p.x, p.y))).collect();
            for n in &new {
                t.layout.show(n, false);
                t.layout.set_state(n, BoxState::Key);
            }
            self.bindings_designer_refresh(app);
            if let Some(at) = at {
                let sizes: Vec<Size> = new
                    .iter()
                    .map(|n| {
                        app[view]
                            .scene()
                            .index_of(n)
                            .map_or(Size::new(190, 110), |i| app[view].scene().nodes[i].size)
                    })
                    .collect();
                let pts = bd::drop_positions(&sizes, at, bd::NODE_GAP);
                let t = self.bindings_designer.as_mut().unwrap();
                for (n, p) in new.iter().zip(pts) {
                    t.layout.positions.insert(n.clone(), (p.x, p.y));
                }
                self.bindings_designer_refresh(app);
            }
        }
        app[view].select_keys(&wanted);
        if at.is_none() || new.is_empty() {
            app[view].reveal(&wanted[0]);
        }
        self.bindings_view_changed(app);
        let (n, o) = (new.len(), wanted.len() - new.len());
        self.set_status(
            app,
            match (n, o) {
                (0, _) => format!("{} already on the diagram; selected.", wanted.join(", ")),
                (_, 0) => format!("Added {} to the diagram.", new.join(", ")),
                _ => format!(
                    "Added {}; {o} already on the diagram selected.",
                    new.join(", ")
                ),
            },
        );
        n
    }

    pub fn bindings_context_menu(&mut self, app: &mut App, hit: &DiagramHitArgs) {
        let me = self.me();
        let Some(t) = self.bindings_designer.as_mut() else {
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
        let mut actions: Vec<(ComponentId, BdAction)> = Vec::new();
        let mut add = |app: &mut App, caption: &str, a: Option<BdAction>| {
            let item = app.create_menu_item(Some(me), popup, caption);
            if let Some(a) = a {
                actions.push((item.id(), a));
            }
        };
        if let Some(k) = hit.edge_key.clone() {
            add(
                app,
                "&Edit Binding...\tEnter",
                Some(BdAction::EditBinding(k.clone())),
            );
            add(
                app,
                "Select in &Object Inspector",
                Some(BdAction::InspectBinding(k.clone())),
            );
            add(app, "-", None);
            add(
                app,
                "&Delete Binding\tDel",
                Some(BdAction::DeleteBinding(k)),
            );
        } else if let Some(k) = hit.key.clone() {
            add(
                app,
                &format!("&Select {k} on the Form"),
                Some(BdAction::SelectOnForm(k.clone())),
            );
            let node = hit
                .node
                .and_then(|i| app[view].scene().nodes.get(i))
                .cloned();
            let now = node
                .as_ref()
                .and_then(links::box_state_of)
                .map_or(BoxState::Key, BoxState::from_index);
            add(app, "-", None);
            for st in BoxState::EVERY {
                let mark = if st == now { "\u{25CF} " } else { "    " };
                add(
                    app,
                    &format!("{mark}{}", st.caption()),
                    Some(BdAction::SetState(k.clone(), st)),
                );
            }
            add(
                app,
                "Apply this state to &all boxes",
                Some(BdAction::ApplyState(k.clone(), false)),
            );
            add(
                app,
                "Apply this state to s&elected boxes",
                Some(BdAction::ApplyState(k.clone(), true)),
            );
            // A property row: pin it as a key property of the class, or take it off.
            if let (Some(port), Some(n)) = (
                hit.port.clone().filter(|p| p != bd::LIST_PORT),
                node.as_ref()
                    .filter(|n| n.kind == crate::designer::uml::scene::NodeKind::Component),
            ) {
                let class = n.stereotype.clone().unwrap_or_default();
                let is_key = hit.node.is_some()
                    && self
                        .bindings_designer
                        .as_ref()
                        .zip(self.design_root.and_then(|r| bd::component(app, r, &k)))
                        .is_some_and(|(t, id)| {
                            t.layout
                                .key_set(&class, &bd::key_names(app, id, &class))
                                .iter()
                                .any(|p| p.eq_ignore_ascii_case(&port))
                        });
                add(app, "-", None);
                if is_key {
                    add(
                        app,
                        &format!("Unpin {port} as a key property of {class}"),
                        Some(BdAction::PinKey(class, k.clone(), port, false)),
                    );
                } else {
                    add(
                        app,
                        &format!("Pin {port} as a key property of {class}"),
                        Some(BdAction::PinKey(class, k.clone(), port, true)),
                    );
                }
            }
            add(app, "-", None);
            add(
                app,
                "Fol&d / Unfold Box",
                Some(BdAction::ToggleFold(k.clone())),
            );
            add(app, "Focus on This (&Isolate)", Some(BdAction::FocusMode));
            add(app, "-", None);
            add(app, "&Hide from Diagram\tDel", Some(BdAction::Hide(k)));
        } else {
            add(app, "&Show Component...", Some(BdAction::ShowComponent));
            add(app, "&Layout Automatically", Some(BdAction::Layout));
            add(app, "&Fit to Window\tHome", Some(BdAction::Fit));
            add(app, "-", None);
            add(app, "Export as S&VG...", Some(BdAction::Export(false)));
            add(app, "Export as &PNG...", Some(BdAction::Export(true)));
            add(app, "-", None);
            add(app, "Bindings &Manager...", Some(BdAction::Manager));
        }
        let pos = app.client_to_form(view.id(), hit.pos);
        let chosen = app.popup(popup, me, pos, Some(view.id()));
        if let Some(a) = chosen
            .and_then(|c| actions.iter().find(|(i, _)| *i == c))
            .map(|(_, a)| a.clone())
        {
            self.bindings_action(app, a);
        }
    }

    pub fn bindings_action(&mut self, app: &mut App, a: BdAction) {
        let Some(root) = self.design_root else { return };
        let Some(view) = self.bindings_designer.as_ref().map(|t| t.view) else {
            return;
        };
        match a {
            BdAction::EditBinding(k) => {
                if let Some(b) = bd::edge_binding(app, root, &k) {
                    self.edit_binding(app, b);
                }
            }
            BdAction::DeleteBinding(k) => self.bindings_remove(app, &k),
            BdAction::InspectBinding(k) => {
                if let Some(b) = bd::edge_binding(app, root, &k) {
                    self.with_surface(app, |app, s| s.select_one(app, b));
                    self.refresh(app);
                }
            }
            BdAction::ToggleMembers(k) => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    if t.layout.explicit_state(&k).is_some() {
                        t.layout.set_state(&k, BoxState::All);
                    } else {
                        t.layout.cycle_members(&k);
                    }
                }
                self.save_bindings_layout(app);
                self.bindings_designer_refresh(app);
            }
            BdAction::ToggleFold(k) => {
                let now = app[view]
                    .scene()
                    .index_of(&k)
                    .is_some_and(|i| app[view].scene().nodes[i].compartments.is_empty());
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.toggle_collapsed(&k, now);
                }
                self.save_bindings_layout(app);
                self.bindings_designer_refresh(app);
            }
            BdAction::SetState(k, st) => self.bindings_set_state(app, &[k], st),
            BdAction::ApplyState(k, selected) => {
                let st = app[view]
                    .scene()
                    .index_of(&k)
                    .and_then(|i| links::box_state_of(&app[view].scene().nodes[i]))
                    .map_or(BoxState::Key, BoxState::from_index);
                let names: Vec<String> = if selected {
                    app[view].selected_keys()
                } else {
                    app[view]
                        .scene()
                        .nodes
                        .iter()
                        .map(|n| n.key.clone())
                        .collect()
                };
                self.bindings_set_state(app, &names, st);
            }
            BdAction::PinKey(class, k, prop, pin) => {
                let library = bd::component(app, root, &k)
                    .map(|id| bd::key_names(app, id, &class))
                    .unwrap_or_default();
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.set_key(&class, &prop, pin, &library);
                }
                self.save_bindings_layout(app);
                self.bindings_designer_refresh(app);
                self.set_status(
                    app,
                    if pin {
                        format!("{prop} is a key property of every {class} now.")
                    } else {
                        format!("{prop} is no key property of {class} any more.")
                    },
                );
            }
            BdAction::ToggleRows(k) => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.toggle_uncapped(&k);
                }
                self.bindings_designer_refresh(app);
            }
            BdAction::FocusMode => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.focus = match (&t.layout.focus, app[view].selected_keys().first()) {
                        (None, Some(k)) => Some(k.clone()),
                        _ => None,
                    };
                }
                self.bindings_designer_refresh(app);
                app[view].fit_within(0.5);
            }
            BdAction::BoundOnly => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.bound_only = !t.layout.bound_only;
                }
                self.bindings_designer_refresh(app);
                app[view].fit_within(0.5);
            }
            BdAction::FitSelection => self.bindings_fit_selection(app),
            BdAction::CommonOnly => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.common_only = !t.layout.common_only;
                }
                self.bindings_designer_refresh(app);
                app[view].fit_within(0.5);
            }
            BdAction::ListMode => self.bindings_set_list_mode(app, None),
            BdAction::ListBind => self.bindings_list_bind(app),
            BdAction::ListClear => self.bindings_list_clear(app),
            BdAction::Hide(k) => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.hide(&k);
                }
                self.save_bindings_layout(app);
                self.bindings_designer_refresh(app);
            }
            BdAction::SelectOnForm(k) => {
                if let Some(id) = bd::component(app, root, &k) {
                    self.with_surface(app, |app, s| s.select_one(app, id));
                    self.refresh(app);
                }
            }
            BdAction::ShowComponent => {
                let shown: Vec<String> = app[view]
                    .scene()
                    .nodes
                    .iter()
                    .map(|n| n.key.clone())
                    .collect();
                let names: Vec<String> = std::iter::once(root)
                    .chain(app.registry.owned_by(root))
                    .filter(|id| !crate::designer::bindings::is_binding(app, *id))
                    .filter_map(|id| app.get_dyn(id).map(|c| c.name().to_string()))
                    .filter(|n| !n.is_empty() && !shown.contains(n))
                    .collect();
                if names.is_empty() {
                    self.set_status(app, "Every component of the form is in the diagram.");
                    return;
                }
                if let Some(i) = code::quick_pick_dialog(
                    app,
                    "Show Component",
                    "A component of the form to show",
                    names.clone(),
                    false,
                ) {
                    if let Some(t) = self.bindings_designer.as_mut() {
                        t.layout.show(&names[i], true);
                    }
                    self.save_bindings_layout(app);
                    self.bindings_designer_refresh(app);
                    app[view].select_keys(std::slice::from_ref(&names[i]));
                    app[view].reveal(&names[i]);
                }
            }
            BdAction::Layout => {
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.layout.positions.clear();
                }
                self.save_bindings_layout(app);
                self.bindings_designer_refresh(app);
                app[view].fit_within(0.5);
                self.bindings_view_changed(app);
            }
            BdAction::Fit => {
                app[view].fit_within(0.3);
                self.bindings_view_changed(app);
            }
            BdAction::Export(png) => self.bindings_export(app, png),
            BdAction::Manager => self.bindings_overview(app),
        }
    }

    pub fn bindings_export(&mut self, app: &mut App, png: bool) {
        // EXT-07: PNG export draws with GDI; elsewhere only SVG is offered.
        let png = png && cfg!(windows);
        let me = self.me();
        let Some(view) = self.bindings_designer.as_ref().map(|t| t.view) else {
            return;
        };
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
        {
            let name = self
                .design_root
                .and_then(|r| app.get_dyn(r))
                .map(|c| c.name().to_string())
                .unwrap_or_else(|| "form".into());
            let d = &mut app[dlg].dlg;
            d.title = "Export Bindings Diagram".into();
            d.filter = if png {
                "PNG picture (*.png)|*.png|SVG drawing (*.svg)|*.svg".into()
            } else if !cfg!(windows) {
                "SVG drawing (*.svg)|*.svg".into()
            } else {
                "SVG drawing (*.svg)|*.svg|PNG picture (*.png)|*.png".into()
            };
            d.default_ext = if png { "png".into() } else { "svg".into() };
            d.file_name = format!("{name}.bindings.{}", if png { "png" } else { "svg" });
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
        let r = export_scene(app, &scene, &file);
        match r {
            Ok(()) => self.set_status(
                app,
                format!("Exported the bindings diagram to {}.", file.display()),
            ),
            Err(e) => self.set_status(app, format!("Could not export the diagram: {e}")),
        }
    }

    /// View > Bindings Manager: every binding of the form in a list; what
    /// it was closed for happens once the IDE is back.
    pub fn bindings_overview(&mut self, app: &mut App) {
        let (Some(root), Some(surface)) = (self.design_root, self.surface) else {
            return;
        };
        let me = self.me();
        app.defer_until_back(me, move |app| {
            let r = bindings_manager::run_manager(app, surface.id(), root);
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.manager_closed(app, r));
        });
    }

    /// What the Bindings Manager was closed to do.
    pub fn manager_closed(&mut self, app: &mut App, r: Option<ManagerResult>) {
        match r {
            Some(ManagerResult::GoToTarget(t)) if app.exists(t) => {
                self.show_design_page(app);
                self.with_surface(app, |app, s| s.select_one(app, t));
            }
            Some(ManagerResult::ShowInDesigner(b)) if app.exists(b) => {
                let key = app.get_dyn(b).map(|c| c.name().to_string());
                self.open_bindings_designer(app);
                self.with_surface(app, |app, s| s.select_one(app, b));
                if let Some(t) = &self.bindings_designer {
                    let v = t.view;
                    app[v].select_edge_key(key.as_deref());
                    let ends: Vec<String> = app[v]
                        .scene()
                        .edges
                        .iter()
                        .find(|e| e.key == key)
                        .map(|e| vec![app[v].scene().nodes[e.to].key.clone()])
                        .unwrap_or_default();
                    if let Some(n) = ends.first() {
                        app[v].reveal(n);
                    }
                }
            }
            Some(ManagerResult::Inspect(b)) if app.exists(b) => {
                self.with_surface(app, |app, s| s.select_one(app, b));
            }
            _ => {}
        }
        self.refresh(app);
    }

    /// A double click on the Structure view: its "Bindings" node opens the
    /// Bindings Manager.
    pub fn structure_dbl_click(&mut self, app: &mut App) {
        let Some(root) = self.design_root else { return };
        let Some(t) = self.structure else { return };
        let data = app[t]
            .selected()
            .and_then(|n| app[t].items.get(n))
            .map(|n| n.data as usize);
        let Some(i) = data else { return };
        let rows = crate::designer::inspector::tree(app, root);
        if rows
            .get(i)
            .is_some_and(crate::designer::inspector::is_uses_row)
        {
            self.use_data_module(app);
        } else if rows
            .get(i)
            .is_some_and(crate::designer::inspector::is_group_row)
        {
            self.bindings_overview(app);
        }
    }
}

/// Writes `scene` to `file` (SVG or PNG, by its extension).
pub fn export_scene(
    app: &App,
    scene: &crate::designer::uml::Scene,
    file: &std::path::Path,
) -> Result<(), String> {
    let png = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let bytes = if png {
        crate::designer::uml::export::to_png(scene)?
    } else {
        crate::designer::uml::export::to_svg(scene, app.metrics()).into_bytes()
    };
    std::fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))
}
