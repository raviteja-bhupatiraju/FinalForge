//! Tool window groups: the bottom pane as a tree of tab groups (VS Code's editor groups, JetBrains'
//! split, Visual Studio's wells), the view of the pure model in `crate::dock`.
//!
//! The bottom pane starts as one group, `bottom_pages` (group 0).  Dragging a tool window's tab to
//! the edge of a group splits it (a translucent preview shows where the window lands; the middle
//! merges it into the group as a tab, a tab strip puts it before a tab, and the thin band along the
//! outer edge of the whole pane splits the whole pane); Esc cancels.  Every group has its own tab
//! strip with a close box, the overflow list and the context menu, and the groups are separated by
//! splitters (drag to size, double click to equalize).  A group with no tab showing goes, and the
//! tree simplifies.
//!
//! The model ([`DockLayout`]) is read from the controls, an operation is applied to it, and the
//! result is applied back: the tabs are moved to the strips, strips are made or freed, and the
//! panels and splitters are built again when the shape changed.  The layout is saved per layout
//! mode as `layout.<mode>.dock` (versioned); an older flat list migrates to one group.

use std::cell::Cell;
use std::collections::HashSet;

use super::*;
use crate::dock::layout::DockLayout;
use crate::dock::tree::{Node, fit_sizes, normalize_shares};
use crate::dock::zones::{self, DropTarget, GroupArea, Side};
use ccl::comctrls::TabDropHint;
use ccl::dockhost::DropOverlay;

/// The width of the splitter between two groups.
const SPLITTER: i32 = 5;
/// The least a group is dragged down to.
const MIN_GROUP: i32 = 90;
/// The accent of the drop zone.
const ACCENT: Color = Color::Rgb(0x00, 0x78, 0xD4);

/// Where a dragged tool window would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolHit {
    pub target: DropTarget,
    /// In a strip: the tab it goes before.
    pub before: Option<ComponentId>,
}

/// The state of the bottom pane's groups.
#[derive(Debug, Default)]
pub struct ToolGroups {
    /// The groups that are placed, with their strips.
    list: Vec<(u32, Handle<PageControl>)>,
    /// A strip that is in no group (`bottom_pages` when its group went).
    spare: Option<Handle<PageControl>>,
    /// How they are arranged; `None` while there is one.
    tree: Option<Node>,
    maximised: Option<u32>,
    /// The panels built for the tree, outermost first, with their path in it.
    built: Vec<(Vec<usize>, ComponentId)>,
    /// The group that has the focus (or had it last).
    active: Cell<u32>,
    zone: DropOverlay,
    /// The size the panels were last given room for.
    area: Cell<(i32, i32)>,
}

impl ToolGroups {
    fn handle(&self, gid: u32) -> Option<Handle<PageControl>> {
        self.list.iter().find(|(g, _)| *g == gid).map(|(_, h)| *h)
    }

    fn gid(&self, pc: ComponentId) -> Option<u32> {
        self.list
            .iter()
            .find(|(_, h)| h.id() == pc)
            .map(|(g, _)| *g)
    }

    /// The tree on screen: the maximized group alone, else the whole.
    fn display(&self) -> Node {
        match (self.maximised, &self.tree) {
            (Some(m), Some(_)) => Node::Leaf(m),
            (_, Some(t)) => t.clone(),
            _ => Node::Leaf(self.list.first().map_or(0, |l| l.0)),
        }
    }
}

/// The rectangle of control `id` in the form's client coordinates, when it is showing.
pub fn form_rect(app: &App, id: ComponentId) -> Option<Rect> {
    let c = app.control(id).filter(|_| app.is_showing(id))?;
    let b = c.ctl().bounds();
    let at = c.ctl().parent().map_or(Point::new(b.left, b.top), |p| {
        app.client_to_form(p, Point::new(b.left, b.top))
    });
    Some(Rect::new(at.x, at.y, at.x + b.width(), at.y + b.height()))
}

impl Ide {
    // ---- the groups and their strips --------------------------------------------------------

    /// Sets up group 0 (`bottom_pages`); false while the window has no bottom pane.
    pub fn tg_ready(&mut self) -> bool {
        let (Some(_), Some(first)) = (self.messages_pane, self.bottom_pages) else {
            return false;
        };
        let g = &mut self.layout.tg;
        if g.list.is_empty() {
            g.list.push((0, first));
            g.spare = None;
        }
        true
    }

    /// The groups in reading order.
    pub fn tg_ordered(&self) -> Vec<(u32, Handle<PageControl>)> {
        let g = &self.layout.tg;
        match &g.tree {
            Some(t) => t
                .leaves()
                .into_iter()
                .filter_map(|id| g.handle(id).map(|h| (id, h)))
                .collect(),
            None => g.list.first().copied().into_iter().collect(),
        }
    }

    /// The tab strips of the bottom pane, in reading order.
    pub fn bottom_strips(&self) -> Vec<Handle<PageControl>> {
        if self.layout.tg.list.is_empty() {
            return self.bottom_pages.into_iter().collect();
        }
        self.tg_ordered().into_iter().map(|(_, h)| h).collect()
    }

    /// How many groups the bottom pane has.
    pub fn tool_group_count(&self) -> usize {
        self.layout.tg.list.len().max(1)
    }

    /// The strip new bottom tabs go to and "the bottom pane" means: the group that has the focus.
    pub fn default_bottom_strip(&self) -> Option<Handle<PageControl>> {
        let g = &self.layout.tg;
        g.handle(g.active.get())
            .or_else(|| g.list.first().map(|l| l.1))
            .or(self.bottom_pages)
    }

    /// The strip a bottom pane's tab is in.
    pub fn strip_of_pane(&self, app: &App, p: &Pane) -> Option<Handle<PageControl>> {
        if p.place != PagePlace::Bottom {
            return self.page_control_of(p.place);
        }
        let parent = app.control(p.sheet).and_then(|c| c.ctl().parent());
        let g = &self.layout.tg;
        g.list
            .iter()
            .map(|l| l.1)
            .chain(g.spare)
            .find(|h| Some(h.id()) == parent)
            .or_else(|| self.default_bottom_strip())
    }

    /// Brings `page` forward in whichever group of the bottom pane it is in (the group that has the
    /// focus when it is in none).
    pub fn select_bottom_page(&mut self, app: &mut App, page: Option<ComponentId>) {
        let holder = page.and_then(|s| {
            self.bottom_strips()
                .into_iter()
                .find(|h| Self::tg_sheet_in(app, *h, s))
        });
        if let Some(pc) = holder.or_else(|| self.default_bottom_strip()) {
            self.tg_note_shown(app, pc);
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, page));
        }
    }

    /// Which group (1 is the first in reading order) window `id` is in.
    pub fn tool_group_of(&self, app: &App, id: &str) -> Option<usize> {
        let p = self
            .layout
            .panes
            .iter()
            .find(|p| p.id == id && p.place == PagePlace::Bottom)?;
        self.tg_ordered()
            .into_iter()
            .position(|(_, h)| Self::tg_sheet_in(app, h, p.sheet))
            .map(|k| k + 1)
    }

    pub fn tg_sheet_in(app: &App, h: Handle<PageControl>, sheet: ComponentId) -> bool {
        app.control(sheet).and_then(|c| c.ctl().parent()) == Some(h.id())
    }

    /// The windows of group `n` (1 is the first in reading order), in tab order.
    pub fn tool_group_panes(&self, app: &App, n: usize) -> Vec<String> {
        let Some((_, h)) = self.tg_ordered().get(n.wrapping_sub(1)).copied() else {
            return Vec::new();
        };
        app[h]
            .pages(app)
            .into_iter()
            .filter_map(|s| {
                self.layout
                    .panes
                    .iter()
                    .find(|p| p.sheet == s)
                    .map(|p| p.id.clone())
            })
            .collect()
    }

    /// Group `n`'s rectangle in the form's coordinates, when it is showing.
    pub fn tool_group_rect(&self, app: &App, n: usize) -> Option<Rect> {
        let (_, h) = self.tg_ordered().get(n.wrapping_sub(1)).copied()?;
        form_rect(app, h.id())
    }

    /// The saved text of the layout now (see [`DockLayout::encode`]).
    pub fn tool_layout_text(&mut self, app: &mut App) -> String {
        if !self.tg_ready() {
            return String::new();
        }
        self.tg_sync_shares(app);
        self.tg_model(app)
            .filtered(&|p| !p.starts_with("page."))
            .encode()
    }

    /// The window in front in the group that has the focus.
    pub fn current_tool_pane(&self, app: &App) -> Option<String> {
        let h = self
            .tg_focused_strip(app)
            .or_else(|| self.default_bottom_strip())?;
        let sheet = app[h].active_page()?;
        self.layout
            .panes
            .iter()
            .find(|p| p.sheet == sheet)
            .map(|p| p.id.clone())
    }

    /// The strip of the bottom pane the keyboard is in.
    pub fn tg_focused_strip(&self, app: &App) -> Option<Handle<PageControl>> {
        let f = app.focused()?;
        self.tg_ordered()
            .into_iter()
            .map(|(_, h)| h)
            .find(|h| app.is_ancestor_of(h.id(), f))
    }

    pub fn tg_host(&self) -> Option<ComponentId> {
        self.messages_pane.map(|p| p.id())
    }

    // ---- the model of the controls ----------------------------------------------------------

    /// The layout as the controls show it (the shares as last read).
    pub fn tg_model(&self, app: &App) -> DockLayout {
        let ordered = self.tg_ordered();
        let name_of = |s: ComponentId| {
            self.layout
                .panes
                .iter()
                .find(|p| p.sheet == s && p.place == PagePlace::Bottom)
                .map(|p| p.id.clone())
        };
        let groups = ordered
            .iter()
            .map(|(id, h)| crate::dock::GroupState {
                id: *id,
                panes: app[*h].pages(app).into_iter().filter_map(name_of).collect(),
                active: app[*h].active_page().and_then(name_of),
            })
            .collect();
        let g = &self.layout.tg;
        DockLayout {
            tree: g
                .tree
                .clone()
                .unwrap_or(Node::Leaf(ordered.first().map_or(0, |o| o.0))),
            groups,
            maximised: g.maximised,
        }
    }

    /// The bottom pane's groups to bring back later (`None` while it is one group).
    pub fn tg_snapshot(&mut self, app: &mut App) -> Option<DockLayout> {
        if !self.tg_ready() || self.layout.tg.list.len() < 2 {
            return None;
        }
        self.tg_sync_shares(app);
        Some(self.tg_model(app))
    }

    /// Puts the groups of [`Ide::tg_snapshot`] back.
    pub fn tg_reapply(&mut self, app: &mut App, l: &DockLayout) {
        if self.tg_ready() {
            self.tg_apply(app, l);
        }
    }

    /// The windows whose tab is showing.
    pub fn tg_visible(&self, app: &App) -> HashSet<String> {
        self.layout
            .panes
            .iter()
            .filter(|p| {
                app.get::<TabSheet>(p.sheet)
                    .is_some_and(|s| s.tab_visible())
            })
            .map(|p| p.id.clone())
            .collect()
    }

    /// Reads the sizes the user dragged the splitters to back into the tree's shares.
    pub fn tg_sync_shares(&mut self, app: &App) {
        let Some(mut tree) = self.layout.tg.tree.take() else {
            return;
        };
        self.tg_read_shares(app, &mut tree, &mut Vec::new());
        self.layout.tg.tree = Some(tree);
    }

    pub fn tg_node_control(
        &self,
        kid: &Node,
        j: usize,
        path: &mut Vec<usize>,
    ) -> Option<ComponentId> {
        match kid {
            Node::Leaf(g) => self.layout.tg.handle(*g).map(|h| h.id()),
            Node::Split { .. } => {
                path.push(j);
                let id = self
                    .layout
                    .tg
                    .built
                    .iter()
                    .find(|(p, _)| p == path)
                    .map(|(_, id)| *id);
                path.pop();
                id
            }
        }
    }

    pub fn tg_read_shares(&self, app: &App, node: &mut Node, path: &mut Vec<usize>) {
        let Node::Split { vertical, kids } = node else {
            return;
        };
        let sizes: Vec<i32> = (0..kids.len())
            .map(|j| {
                self.tg_node_control(&kids[j].0, j, path)
                    .and_then(|id| app.control(id))
                    .map_or(0, |c| {
                        if *vertical {
                            c.ctl().height()
                        } else {
                            c.ctl().width()
                        }
                    })
            })
            .collect();
        if sizes.iter().all(|s| *s > 0) {
            let shares: Vec<u32> = sizes.iter().map(|s| *s as u32).collect();
            for (k, share) in kids.iter_mut().zip(normalize_shares(&shares)) {
                k.1 = share;
            }
        }
        for (j, (k, _)) in kids.iter_mut().enumerate() {
            path.push(j);
            self.tg_read_shares(app, k, path);
            path.pop();
        }
    }

    // ---- applying a layout ------------------------------------------------------------------

    /// Makes the controls show `l`: strips made or freed, the tabs in their strips and order, the
    /// panels and splitters built.
    pub fn tg_apply(&mut self, app: &mut App, l: &DockLayout) {
        if !self.tg_ready() {
            return;
        }
        let me = self.me();
        let Some(host) = self.tg_host() else { return };
        let want: Vec<u32> = l.groups.iter().map(|g| g.id).collect();
        // The strips of the groups that stay; the others are free for the new ones.
        let mut free: Vec<Handle<PageControl>> = Vec::new();
        {
            let g = &mut self.layout.tg;
            let (keep, drop): (Vec<_>, Vec<_>) = std::mem::take(&mut g.list)
                .into_iter()
                .partition(|(id, _)| want.contains(id));
            g.list = keep;
            free.extend(g.spare.take());
            free.extend(drop.into_iter().map(|d| d.1));
        }
        let first_strip = self.bottom_pages;
        free.sort_by_key(|h| Some(*h) != first_strip);
        for id in &want {
            if self.layout.tg.handle(*id).is_none() {
                let h = if free.is_empty() {
                    let h = app.create_control::<PageControl>(Some(me), host);
                    app[h].ctl.set_align(Align::Client);
                    self.wire_pane_strip(app, h);
                    h
                } else {
                    free.remove(0)
                };
                self.layout.tg.list.push((*id, h));
            }
        }
        // The tabs.
        let sheet_of =
            |layout: &Layout, id: &str| layout.panes.iter().find(|p| p.id == id).map(|p| p.sheet);
        for gs in &l.groups {
            let Some(pc) = self.layout.tg.handle(gs.id) else {
                continue;
            };
            let sheets: Vec<ComponentId> = gs
                .panes
                .iter()
                .filter_map(|p| sheet_of(&self.layout, p))
                .collect();
            for s in &sheets {
                if app.control(*s).and_then(|c| c.ctl().parent()) != Some(pc.id()) {
                    app.set_parent(*s, Some(pc.id()));
                }
            }
            app.with_taken_as::<PageControl, _>(pc, |app, pc| {
                for s in sheets.iter().rev() {
                    let first = pc.pages(app).first().copied();
                    if first != Some(*s) {
                        pc.move_page_before(app, *s, first);
                    }
                }
            });
        }
        // What a freed strip still holds (windows made at run time) goes to the first group.
        let heir = l.order().first().and_then(|id| self.layout.tg.handle(*id));
        for h in &free {
            if let Some(heir) = heir {
                for page in app[*h].pages(app) {
                    app.set_parent(page, Some(heir.id()));
                }
            }
        }
        // The strip of group 0 is kept for the next group; the others go.
        for h in free {
            if Some(h) == first_strip {
                self.layout.tg.spare = Some(h);
            } else if app.exists(h.id()) {
                app.destroy(h);
            }
        }
        // The front tab of each group.
        for gs in &l.groups {
            let Some(pc) = self.layout.tg.handle(gs.id) else {
                continue;
            };
            let tabs: Vec<ComponentId> = app[pc].tab_list(app).into_iter().map(|t| t.0).collect();
            let wanted = gs
                .active
                .as_deref()
                .and_then(|a| sheet_of(&self.layout, a))
                .filter(|s| tabs.contains(s));
            let current = app[pc].active_page().filter(|a| tabs.contains(a));
            let next = wanted.or(current).or(tabs.first().copied());
            if next != app[pc].active_page() {
                app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
            }
        }
        let g = &mut self.layout.tg;
        let several = l.groups.len() > 1;
        g.tree = several.then(|| l.tree.clone());
        g.maximised = l.maximised.filter(|m| several && want.contains(m));
        if g.handle(g.active.get()).is_none() {
            g.active.set(g.list.first().map_or(0, |l| l.0));
        }
        self.tg_rebuild(app);
    }

    /// Builds the panels and splitters of the tree again and puts the strips in them.
    pub fn tg_rebuild(&mut self, app: &mut App) {
        let Some(host) = self.tg_host() else { return };
        let me = self.me();
        let focus = app.focused();
        let area = app.control(host).map_or((600, 190), |c| {
            (c.client_width().max(1), c.client_height().max(1))
        });
        let all: Vec<Handle<PageControl>> = self
            .layout
            .tg
            .list
            .iter()
            .map(|l| l.1)
            .chain(self.layout.tg.spare)
            .collect();
        for h in &all {
            if app.exists(h.id()) {
                app.set_parent(h.id(), Some(host));
            }
        }
        for (_, id) in std::mem::take(&mut self.layout.tg.built) {
            if app.exists(id) {
                app.destroy(id);
            }
        }
        let display = self.layout.tg.display();
        let order = self
            .layout
            .tg
            .tree
            .as_ref()
            .map(Node::leaves)
            .unwrap_or_default();
        let root = self.tg_build_node(app, host, &display, &mut Vec::new(), area, &order, me);
        if let Some(c) = app.control_mut(root) {
            c.ctl_mut().set_align(Align::Client);
        }
        let shown = display.leaves();
        for (gid, h) in self.layout.tg.list.clone() {
            if let Some(c) = app.control_mut(h.id()) {
                c.ctl_mut().set_visible(shown.contains(&gid));
            }
        }
        if let Some(h) = self.layout.tg.spare
            && let Some(c) = app.control_mut(h.id())
        {
            c.ctl_mut().set_visible(false);
            c.ctl_mut().set_align(Align::None);
        }
        self.layout.tg.area.set((0, 0));
        if let Some(c) = app.control_mut(host) {
            c.ctl_mut().invalidate();
        }
        if let Some(f) = focus.filter(|f| app.exists(*f)) {
            app.set_focus(f);
        }
        self.tg_decorate(app);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tg_build_node(
        &mut self,
        app: &mut App,
        parent: ComponentId,
        node: &Node,
        path: &mut Vec<usize>,
        area: (i32, i32),
        order: &[u32],
        me: ComponentId,
    ) -> ComponentId {
        match node {
            Node::Leaf(g) => {
                let h = self
                    .layout
                    .tg
                    .handle(*g)
                    .expect("a group of the tree exists");
                app.set_parent(h.id(), Some(parent));
                app[h].ctl.set_bounds(0, 0, area.0, area.1);
                h.id()
            }
            Node::Split { vertical, kids } => {
                let panel = app.create_control::<Panel>(Some(me), parent);
                {
                    let p = &mut app[panel];
                    p.bevel_outer = BevelKind::None;
                    p.border_width = 0;
                    p.ctl.set_bounds(0, 0, area.0, area.1);
                }
                self.layout.tg.built.push((path.clone(), panel.id()));
                let n = kids.len();
                let along = if *vertical { area.1 } else { area.0 };
                let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
                let sizes = fit_sizes(along - SPLITTER * (n as i32 - 1), &shares, MIN_GROUP);
                for (j, (kid, _)) in kids.iter().enumerate() {
                    let kid_area = if *vertical {
                        (area.0, sizes[j])
                    } else {
                        (sizes[j], area.1)
                    };
                    path.push(j);
                    let id = self.tg_build_node(app, panel.id(), kid, path, kid_area, order, me);
                    path.pop();
                    if let Some(c) = app.control_mut(id) {
                        let c = c.ctl_mut();
                        if j + 1 == n {
                            c.set_align(Align::Client);
                        } else if *vertical {
                            c.set_align(Align::Top);
                            c.set_height(sizes[j]);
                        } else {
                            c.set_align(Align::Left);
                            c.set_width(sizes[j]);
                        }
                    }
                    if j + 1 < n {
                        let s = app.create_control::<Splitter>(Some(me), panel.id());
                        app[s].set_min_size(MIN_GROUP);
                        // Between the last group of this kid and the first of the next.
                        let before = kid.leaves().last().copied();
                        let after = kids[j + 1].0.leaves().first().copied();
                        let ord = |g: Option<u32>| {
                            g.and_then(|g| order.iter().position(|o| *o == g))
                                .map_or(0, |p| p + 1)
                        };
                        let name = if order.is_empty() {
                            "Splitter between tool window groups".to_string()
                        } else {
                            format!(
                                "Splitter between tool window groups {} and {}",
                                ord(before),
                                ord(after)
                            )
                        };
                        let at = path.clone();
                        if let Some(c) = app.control_mut(s.id()) {
                            let c = c.ctl_mut();
                            c.set_accessible_name(name);
                            c.set_hint(
                                "Drag to resize; double click to share the room equally"
                                    .to_string(),
                            );
                            c.set_show_hint(true);
                            c.set_align(if *vertical { Align::Top } else { Align::Left });
                            if *vertical {
                                c.set_bounds(0, 0, area.0, SPLITTER);
                            } else {
                                c.set_bounds(0, 0, SPLITTER, area.1);
                            }
                        }
                        let dbl_path = at.clone();
                        if let Some(c) = app.control_mut(s.id()) {
                            c.ctl_mut().on_dbl_click.set(move |app, sender, _| {
                                let (sid, p) = (sender.base().id(), dbl_path.clone());
                                app.defer_until_back(sid, move |app| {
                                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                                        ide.tool_equalize_at(app, &p)
                                    });
                                });
                            });
                        }
                        app[s].on_moved.set(move |app, sender, _| {
                            let sid = sender.base().id();
                            app.defer_until_back(sid, move |app| {
                                app.with_taken_as::<Ide, _>(me, |app, ide| {
                                    ide.tool_splitter_moved(app)
                                });
                            });
                        });
                    }
                }
                panel.id()
            }
        }
    }

    /// Gives the groups of `node` (which has room `area`) the sizes their shares say.
    pub fn tg_size_node(
        &self,
        app: &mut App,
        node: &Node,
        path: &mut Vec<usize>,
        area: (i32, i32),
    ) {
        let Node::Split { vertical, kids } = node else {
            return;
        };
        let n = kids.len();
        let along = if *vertical { area.1 } else { area.0 };
        let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
        let sizes = fit_sizes(along - SPLITTER * (n as i32 - 1), &shares, MIN_GROUP);
        for (j, (kid, _)) in kids.iter().enumerate() {
            let id = self.tg_node_control(kid, j, path);
            if j + 1 < n
                && let Some(c) = id.and_then(|id| app.control_mut(id))
            {
                let c = c.ctl_mut();
                if *vertical {
                    c.set_height(sizes[j]);
                } else {
                    c.set_width(sizes[j]);
                }
            }
            let kid_area = if *vertical {
                (area.0, sizes[j])
            } else {
                (sizes[j], area.1)
            };
            path.push(j);
            self.tg_size_node(app, kid, path, kid_area);
            path.pop();
        }
    }

    /// Every idle tick: when the pane's room changed (the window was resized, the pane dragged
    /// taller), the groups keep their shares of it.
    pub fn tg_idle(&mut self, app: &mut App) {
        let g = &self.layout.tg;
        if g.maximised.is_some() {
            return;
        }
        let Some(tree) = g.tree.clone() else { return };
        let Some(root) = g
            .built
            .iter()
            .find(|(p, _)| p.is_empty())
            .map(|(_, id)| *id)
        else {
            return;
        };
        let Some(now) = app
            .control(root)
            .map(|c| (c.ctl().width(), c.ctl().height()))
        else {
            return;
        };
        if now == g.area.get() || now.0 <= 0 || now.1 <= 0 {
            return;
        }
        g.area.set(now);
        self.tg_size_node(app, &tree, &mut Vec::new(), now);
    }

    /// The strips show which group has the focus (when there are several) and say what they are.
    pub fn tg_decorate(&mut self, app: &mut App) {
        let order = self.tg_ordered();
        let several = order.len() > 1;
        let active = self.layout.tg.active.get();
        for (k, (gid, h)) in order.iter().enumerate() {
            if !app.exists(h.id()) {
                continue;
            }
            app[*h].set_active_accent(several && *gid == active);
            let name = if several {
                format!("Tool window group {} of {}", k + 1, order.len())
            } else {
                "Tool windows".to_string()
            };
            app[*h].ctl.set_accessible_name(name);
        }
    }

    /// The focus entered the strip `pc` (or a window in it): its group is the active one.
    pub fn note_tool_focus(&mut self, app: &mut App, pc: ComponentId) {
        if let Some(g) = self.layout.tg.gid(pc)
            && self.layout.tg.active.get() != g
        {
            self.layout.tg.active.set(g);
            self.tg_decorate(app);
        }
    }

    // ---- operations -------------------------------------------------------------------------

    /// Applies `f` to the model of the controls; when it changed something the controls follow.
    pub fn tg_operate(
        &mut self,
        app: &mut App,
        f: impl FnOnce(&mut DockLayout, &dyn Fn(&str) -> bool) -> bool,
    ) -> bool {
        if !self.tg_ready() {
            return false;
        }
        self.tg_sync_shares(app);
        let mut l = self.tg_model(app);
        let vis = self.tg_visible(app);
        if !f(&mut l, &|p| vis.contains(p)) {
            return false;
        }
        self.tg_apply(app, &l);
        true
    }

    /// Groups with no tab showing go (a tab was closed or hidden).
    pub fn tg_prune(&mut self, app: &mut App) {
        if self.layout.tg.list.len() > 1 {
            let _ = self.tg_operate(app, |l, vis| !l.prune(vis).is_empty());
        }
    }

    /// Whether the bottom pane has a tab showing in any group.
    pub fn tg_any_tabs(&self, app: &App) -> bool {
        self.bottom_strips()
            .iter()
            .any(|h| !app[*h].tab_list(app).is_empty())
    }

    /// After window `id` was shown in the strip `pc`: its group is the active one, and a maximized
    /// group that is not it gives its room back.
    pub fn tg_note_shown(&mut self, app: &mut App, pc: Handle<PageControl>) {
        let Some(gid) = self.layout.tg.gid(pc.id()) else {
            return;
        };
        self.layout.tg.active.set(gid);
        if self.layout.tg.maximised.is_some_and(|m| m != gid) {
            self.tool_set_maximised(app, None);
        }
        self.tg_decorate(app);
    }

    pub fn tool_changed(&mut self, app: &mut App) {
        self.layout_changed(app);
    }

    /// Window `id`'s tab dropped at `target` (before window `before` in a strip).
    pub fn tool_drop_at(
        &mut self,
        app: &mut App,
        id: &str,
        target: DropTarget,
        before: Option<&str>,
    ) -> bool {
        let Some(pane) = self.layout.panes.iter().find(|p| p.id == id).cloned() else {
            return false;
        };
        if pane.place != PagePlace::Bottom
            && (id.starts_with("page.") || !self.dock_pane(app, id, PagePlace::Bottom))
        {
            return false;
        }
        let before = before.map(str::to_string);
        if !self.tg_operate(app, |l, vis| {
            l.drop_pane(id, target, before.as_deref(), vis)
        }) {
            return false;
        }
        self.show_pane(app, id);
        // (Where the windows are and in which group: the settings.)
        self.save_pane_places(app);
        self.tool_changed(app);
        true
    }

    /// The window `id` to a new group beside its own.
    pub fn tool_move_to_new_group(&mut self, app: &mut App, id: &str, side: Side) -> bool {
        let Some(group) = self.tg_gid_of_pane(app, id) else {
            return false;
        };
        let ok = self.tool_drop_at(app, id, DropTarget::Edge { group, side }, None);
        if !ok {
            self.set_status(app, "A tool window group cannot be split off its only window, and there can be at most six groups.");
        }
        ok
    }

    pub fn tg_gid_of_pane(&self, app: &App, id: &str) -> Option<u32> {
        let p = self
            .layout
            .panes
            .iter()
            .find(|p| p.id == id && p.place == PagePlace::Bottom)?;
        self.tg_ordered()
            .into_iter()
            .find(|(_, h)| Self::tg_sheet_in(app, *h, p.sheet))
            .map(|(g, _)| g)
    }

    /// The window `id` to the group `delta` places along the reading order (a new group beside its
    /// own when there is only one).
    pub fn tool_move_to_other_group(&mut self, app: &mut App, id: &str, delta: isize) -> bool {
        if self.tg_gid_of_pane(app, id).is_none() {
            return false;
        }
        let moved = self.tg_operate(app, |l, vis| l.move_to_other_group(id, delta, vis));
        if moved {
            self.show_pane(app, id);
            self.tool_changed(app);
        }
        moved
    }

    /// Focus the group `delta` places along the reading order (wrapping).
    pub fn tool_focus_step(&mut self, app: &mut App, delta: isize) {
        let order = self.tg_ordered();
        if order.len() < 2 {
            return self.set_status(app, "There is one tool window group: drag a tool window's tab to the edge of the bottom pane to split it.");
        }
        let cur = self
            .tg_focused_strip(app)
            .map(|h| h.id())
            .and_then(|id| self.layout.tg.gid(id))
            .unwrap_or_else(|| self.layout.tg.active.get());
        let at = order.iter().position(|(g, _)| *g == cur).unwrap_or(0) as isize;
        let (gid, pc) = order[(at + delta).rem_euclid(order.len() as isize) as usize];
        self.layout.tg.active.set(gid);
        self.tg_decorate(app);
        let page = app[pc].active_page();
        let target = page
            .and_then(|p| app.tab_order_list(p).first().copied())
            .filter(|t| app.can_focus(*t))
            .unwrap_or(pc.id());
        app.set_focus(target);
    }

    /// Move the active window to the next (previous) group.
    pub fn tool_move_current(&mut self, app: &mut App, delta: isize) {
        match self.current_tool_pane(app) {
            Some(id) => {
                self.tool_move_to_other_group(app, &id, delta);
            }
            None => self.set_status(app, "There is no tool window to move."),
        }
    }

    /// The active window to a new group on `side`.
    pub fn tool_move_current_new_group(&mut self, app: &mut App, side: Side) {
        match self.current_tool_pane(app) {
            Some(id) => {
                self.tool_move_to_new_group(app, &id, side);
            }
            None => self.set_status(app, "There is no tool window to move."),
        }
    }

    /// Maximize the active group (it takes the whole bottom pane) or give the room back.
    pub fn tool_toggle_maximised(&mut self, app: &mut App) {
        if self.layout.tg.list.len() < 2 {
            return self.set_status(app, "There is one tool window group.");
        }
        let now = self.layout.tg.maximised;
        let active = self
            .tg_focused_strip(app)
            .and_then(|h| self.layout.tg.gid(h.id()))
            .unwrap_or_else(|| self.layout.tg.active.get());
        self.tool_set_maximised(app, if now.is_some() { None } else { Some(active) });
    }

    pub fn tool_set_maximised(&mut self, app: &mut App, group: Option<u32>) {
        if self.layout.tg.maximised == group {
            return;
        }
        self.tg_sync_shares(app);
        self.layout.tg.maximised = group;
        self.tg_rebuild(app);
        self.tool_changed(app);
    }

    /// Whether a group has the whole bottom pane.
    pub fn tool_group_maximised(&self) -> bool {
        self.layout.tg.maximised.is_some()
    }

    /// The groups share the room equally.
    pub fn tool_equalize(&mut self, app: &mut App) {
        if let Some(t) = self.layout.tg.tree.as_mut() {
            t.equalize();
            self.tg_rebuild(app);
            self.tool_changed(app);
        } else {
            self.set_status(app, "There is one tool window group.");
        }
    }

    /// A double click on a splitter: the row or column it is in shares its room equally.
    pub fn tool_equalize_at(&mut self, app: &mut App, path: &[usize]) {
        self.tg_sync_shares(app);
        if let Some(t) = self.layout.tg.tree.as_mut()
            && t.equalize_at(path)
        {
            self.tg_rebuild(app);
            self.tool_changed(app);
        }
    }

    /// A splitter was dragged: the sizes are the layout now.
    pub fn tool_splitter_moved(&mut self, app: &mut App) {
        self.tg_sync_shares(app);
        self.tool_changed(app);
    }

    /// Close Group: every window of the active group is closed (the group goes with them).
    pub fn tool_close_group(&mut self, app: &mut App) {
        let Some(h) = self
            .tg_focused_strip(app)
            .or_else(|| self.default_bottom_strip())
        else {
            return;
        };
        let ids: Vec<String> = app[h]
            .pages(app)
            .into_iter()
            .filter_map(|s| {
                self.layout
                    .panes
                    .iter()
                    .find(|p| p.sheet == s)
                    .map(|p| p.id.clone())
            })
            .collect();
        for id in ids {
            self.hide_pane(app, &id);
        }
    }

    /// Close Others: the group's other windows are closed.
    pub fn tool_close_others(&mut self, app: &mut App, id: &str) {
        let Some(p) = self.layout.panes.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let Some(h) = self.strip_of_pane(app, &p) else {
            return;
        };
        let ids: Vec<String> = app[h]
            .pages(app)
            .into_iter()
            .filter(|s| *s != p.sheet)
            .filter_map(|s| {
                self.layout
                    .panes
                    .iter()
                    .find(|q| q.sheet == s)
                    .map(|q| q.id.clone())
            })
            .collect();
        for other in ids {
            self.hide_pane(app, &other);
        }
    }

    // ---- the tab's menu ---------------------------------------------------------------------

    /// The items of a bottom window's tab menu that move it between groups.
    pub fn tg_menu_items(&mut self, app: &mut App, menu: ComponentId, pane: &Pane) {
        if pane.place != PagePlace::Bottom {
            return;
        }
        let me = self.me();
        let several = self.tool_group_count() > 1;
        let id = pane.id.clone();
        let add = |app: &mut App, caption: &str, enabled: bool, f: fn(&mut Ide, &mut App, &str)| {
            let item = app.create_menu_item(Some(me), menu, caption);
            app[item].set_enabled(enabled);
            let id = id.clone();
            app[item].on_click.set(move |app, _, _| {
                let id = id.clone();
                app.with_taken_as::<Ide, _>(me, |app, ide| f(ide, app, &id));
            });
        };
        add(app, "Move to New Group &Right", true, |ide, app, id| {
            ide.tool_move_to_new_group(app, id, Side::Right);
        });
        add(app, "Move to New Group &Down", true, |ide, app, id| {
            ide.tool_move_to_new_group(app, id, Side::Bottom);
        });
        add(app, "Move to &Other Group", several, |ide, app, id| {
            ide.tool_move_to_other_group(app, id, 1);
        });
        app.create_menu_item(Some(me), menu, "-");
        let max = if self.layout.tg.maximised.is_some() {
            "Restore Gro&up Size"
        } else {
            "Ma&ximize Group"
        };
        add(app, max, several, |ide, app, _| {
            ide.tool_toggle_maximised(app)
        });
        add(app, "&Equalize Group Sizes", several, |ide, app, _| {
            ide.tool_equalize(app)
        });
        add(app, "Close Gro&up", true, |ide, app, _| {
            ide.tool_close_group(app)
        });
        add(app, "Close O&thers", true, |ide, app, id| {
            ide.tool_close_others(app, id)
        });
    }

    // ---- dragging a tab ---------------------------------------------------------------------

    /// The groups on screen with their rectangles in the form's coordinates; `None` while the
    /// bottom pane is not showing.
    pub fn tg_areas(&self, app: &App) -> Option<Vec<GroupArea>> {
        let host = self.tg_host().filter(|h| app.is_showing(*h))?;
        let _ = host;
        let shown = self.layout.tg.display().leaves();
        let areas: Vec<GroupArea> = self
            .tg_ordered()
            .into_iter()
            .filter(|(g, _)| shown.contains(g))
            .filter_map(|(id, h)| {
                Some(GroupArea {
                    id,
                    rect: form_rect(app, h.id())?,
                    strip: app[h].tab_height(),
                })
            })
            .collect();
        (!areas.is_empty()).then_some(areas)
    }

    /// Where a window's tab dropped at `pos` (the form's coordinates) lands in the bottom pane;
    /// `None` outside it, or where the drop would change nothing.
    pub fn tool_drag_target(&self, app: &App, sheet: ComponentId, pos: Point) -> Option<ToolHit> {
        let areas = self.tg_areas(app)?;
        let target = zones::hit_test(&areas, pos)?;
        let pane = self.layout.panes.iter().find(|p| p.sheet == sheet)?;
        let before = match target {
            DropTarget::Strip { group } => {
                let h = self.layout.tg.handle(group)?;
                let local = app.form_to_client(h.id(), pos);
                app[h]
                    .insert_position(app, local.x, local.y)
                    .filter(|b| *b != sheet)
            }
            _ => None,
        };
        // Does it change anything?  (A window of a dock is not in the model yet.)
        let mut m = self.tg_model(app);
        if m.group_of(&pane.id).is_none() {
            let first = m.order().first().copied()?;
            m.push_pane(first, &pane.id);
        }
        let vis = self.tg_visible(app);
        let before_id = before
            .and_then(|b| self.layout.panes.iter().find(|p| p.sheet == b))
            .map(|p| p.id.clone());
        m.drop_pane(&pane.id, target, before_id.as_deref(), &|p| vis.contains(p))
            .then_some(ToolHit { target, before })
    }

    /// The preview follows the drag: the strip's bar, or the translucent rectangle.
    pub fn tg_drag_feedback(&mut self, app: &mut App, hit: Option<ToolHit>) {
        let rect = hit.and_then(|t| {
            self.tg_areas(app)
                .and_then(|a| zones::preview(&a, t.target))
        });
        for (gid, h) in self.tg_ordered() {
            let hint = match hit {
                Some(ToolHit {
                    target: DropTarget::Strip { group },
                    before,
                }) if group == gid => Some(TabDropHint { before }),
                _ => None,
            };
            app[h].set_drop_hint(hint);
        }
        self.tg_show_zone(app, rect);
    }

    /// The drag ended or was canceled: no hint, no preview.
    pub fn tg_drag_clear(&mut self, app: &mut App) {
        for h in self.layout.tg.list.iter().map(|l| l.1).collect::<Vec<_>>() {
            if app.exists(h.id()) {
                app[h].set_drop_hint(None);
            }
        }
        self.tg_show_zone(app, None);
    }

    /// Whether the preview is showing (tests).
    pub fn tool_drop_zone(&self, app: &App) -> Option<Rect> {
        self.layout.tg.zone.rect(app)
    }

    pub fn tg_show_zone(&mut self, app: &mut App, rect: Option<Rect>) {
        let Some(host) = self.tg_host() else { return };
        let me = self.me();
        if self.layout.tg.zone.id().is_none() {
            self.layout.tg.zone = DropOverlay::styled(ACCENT, 70, 2);
        }
        self.layout.tg.zone.show(app, me, host, rect);
    }

    /// The drop: window `sheet` lands at `hit`.  Whether it moved.
    pub fn tool_drop(&mut self, app: &mut App, sheet: ComponentId, hit: ToolHit) -> bool {
        let Some(pane) = self.layout.panes.iter().find(|p| p.sheet == sheet).cloned() else {
            return false;
        };
        let before = hit
            .before
            .and_then(|b| self.layout.panes.iter().find(|p| p.sheet == b))
            .map(|p| p.id.clone());
        self.tool_drop_at(app, &pane.id, hit.target, before.as_deref())
    }

    // ---- the settings -----------------------------------------------------------------------

    /// Writes the groups into the current mode's settings (`layout.<mode>.dock`).
    pub fn tg_save(&mut self, app: &mut App) {
        if !self.tg_ready() {
            return;
        }
        self.tg_sync_shares(app);
        let l = self.tg_model(app).filtered(&|p| !p.starts_with("page."));
        let m = self.layout.mode.key();
        self.settings
            .features
            .set(&format!("layout.{m}.dock"), l.encode());
    }

    /// Makes the groups the current mode's settings say (one group with every bottom window when
    /// they say nothing; the flat list of an older version in one group).
    pub fn tg_restore(&mut self, app: &mut App) {
        if !self.tg_ready() {
            return;
        }
        let m = self.layout.mode.key();
        let get = |k: &str| {
            self.settings
                .features
                .get(&format!("layout.{m}.{k}"))
                .map(str::to_string)
        };
        let mut l = DockLayout::load(
            get("dock").as_deref(),
            get("order").as_deref(),
            get("active").as_deref(),
        );
        let known: Vec<String> = self
            .layout
            .panes
            .iter()
            .filter(|p| p.place == PagePlace::Bottom)
            .map(|p| p.id.clone())
            .collect();
        // A window nothing lists (a terminal made at run time) stays in the group it is in.
        let now = self.tg_model(app);
        for k in &known {
            if l.group_of(k).is_none()
                && let Some(g) = now.group_of(k).filter(|g| l.group(*g).is_some())
            {
                l.push_pane(g, k);
            }
        }
        l.reconcile(&known);
        self.tg_apply(app, &l);
    }
}
