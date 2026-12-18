//! `DockHost`: a split tree of tab groups.  Every group is a [`PageControl`] (the tab strip and its
//! pages, `TabSheet`s), the groups are separated by splitters the user drags, and a tab dragged out
//! of a strip docks where it is dropped: into a strip, onto the middle of a group (as a tab), onto a
//! group's edge (a new group beside it) or onto the outer band of the whole host (a new group along
//! that edge).  A translucent [`OverlayPanel`](super::OverlayPanel) previews the drop.
//!
//! The rules (what a drop does, when a group goes, how sizes are shared, what is saved) are the
//! pure model of this module ([`DockLayout`], [`zones`], [`geom`]); the host reads nothing from the
//! controls but the tabs' names.  A pane is a `TabSheet`; its component name is its name in the
//! layout.
//!
//! A host in a `.rfm` has its groups as children (`PageControl`s with their sheets) and the saved
//! layout as `Layout`; on load the groups are adopted in order (as groups 0, 1, ...) and the layout
//! is applied.  Methods that take the application (`add_pane`, `drop_pane`, ...) are called through
//! `app.with_taken_as::<DockHost, _>(id, |app, host| ...)`, like the ones of `PageControl`.

use std::cell::Cell;
use std::collections::HashSet;

use super::geom::{self, Bar, Geometry};
use super::layout::{DockLayout, GroupState};
use super::overlay::DropOverlay;
use super::tree::{Node, TOTAL};
use super::zones::{self, DropTarget, GroupArea};
use crate::app::App;
use crate::comctrls::{PageControl, TabDragArgs, TabDragPhase, TabDropHint, TabSheet};
use crate::component::{Component, ComponentId, Handle};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

/// The width of a splitter.
const BAR: i32 = 5;
/// The least a group is dragged down to.
const MIN_GROUP: i32 = 60;

/// What `OnPaneClose` and `OnPaneFloat` tell about a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneArgs {
    /// The pane's name (its sheet's component name).
    pub name: String,
    pub sheet: ComponentId,
    /// Set false to keep the pane where it is.
    pub allow: bool,
}

/// Where a dragged tab would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockHit {
    pub target: DropTarget,
    /// In a strip: the sheet the tab goes before (`None`: at the end).
    pub before: Option<ComponentId>,
}

/// A splitter being dragged.
#[derive(Clone, Debug)]
struct BarDrag {
    bar: Bar,
    /// The mouse's offset into the bar when it was pressed.
    grab: i32,
    /// The kids' sizes when it was pressed.
    sizes: Vec<i32>,
}

#[derive(Debug)]
pub struct DockHost {
    pub ctl: ControlBase,
    layout: DockLayout,
    strips: Vec<(u32, Handle<PageControl>)>,
    /// A `Layout` property waiting for the groups to exist.
    pending: Option<String>,
    drag_bar: Option<BarDrag>,
    /// Where the mouse was pressed (to tell what a double click is on).
    pressed: (i32, i32),
    /// The tab being dragged and where it would land.
    tab_drag: Option<(ComponentId, Option<DockHit>)>,
    overlay: DropOverlay,
    /// Where the preview is, in this control's client coordinates.
    preview: Cell<Rect>,
    /// `OnPaneClose`: a pane's close box was pressed (set `allow` false to keep it).
    pub on_pane_close: Event<PaneArgs>,
    /// `OnPaneFloat`: a pane is to leave the host in a window of its own.  With no handler a pane
    /// does not float; the handler takes the sheet (it is detached afterwards unless it moved it).
    pub on_pane_float: Event<PaneArgs>,
    /// `OnLayoutChange`: a drop, a close, a maximize or a moved splitter changed the layout.
    pub on_layout_change: Event<()>,
}

impl Default for DockHost {
    fn default() -> Self {
        DockHost {
            ctl: ControlBase::with_size(400, 300),
            layout: DockLayout::single(Vec::new(), None),
            strips: Vec::new(),
            pending: None,
            drag_bar: None,
            pressed: (0, 0),
            tab_drag: None,
            overlay: DropOverlay::new(),
            preview: Cell::new(Rect::default()),
            on_pane_close: Event::new(),
            on_pane_float: Event::new(),
            on_layout_change: Event::new(),
        }
    }
}

impl DockHost {
    // ---- the model --------------------------------------------------------------------------

    /// The layout as it is.
    pub fn layout(&self) -> &DockLayout {
        &self.layout
    }

    /// The layout as text (versioned; what `Layout` streams).
    pub fn layout_text(&self) -> String {
        self.layout.encode()
    }

    /// The groups in reading order.
    pub fn groups(&self) -> Vec<u32> {
        self.layout.order()
    }

    /// The group that is maximized.
    pub fn maximised(&self) -> Option<u32> {
        self.layout.maximised
    }

    /// The tab strip of group `id`.
    pub fn strip(&self, id: u32) -> Option<Handle<PageControl>> {
        self.strips.iter().find(|s| s.0 == id).map(|s| s.1)
    }

    fn group_of_strip(&self, strip: ComponentId) -> Option<u32> {
        self.strips.iter().find(|s| s.1.id() == strip).map(|s| s.0)
    }

    /// The tree on screen: the maximized group alone, else the whole.
    fn display(&self) -> Node {
        match self.layout.maximised {
            Some(m) if self.layout.groups.len() > 1 => Node::Leaf(m),
            _ => self.layout.tree.clone(),
        }
    }

    fn area(&self) -> Rect {
        Rect::bounds(
            0,
            0,
            self.client_width().max(1),
            self.client_height().max(1),
        )
    }

    /// Where the groups and splitters are now (this control's client coordinates).
    pub fn geometry(&self) -> Geometry {
        geom::arrange(&self.display(), self.area(), BAR, MIN_GROUP)
    }

    fn sheet_name(app: &App, sheet: ComponentId) -> Option<String> {
        app.get::<TabSheet>(sheet)
            .map(|t| t.ctl.base.name().to_string())
    }

    /// The panes of the host: name and sheet, group by group.
    pub fn panes(&self, app: &App) -> Vec<(String, ComponentId)> {
        let mut out = Vec::new();
        for (_, h) in &self.strips {
            if let Some(pc) = app.get::<PageControl>(*h) {
                out.extend(
                    pc.pages(app)
                        .into_iter()
                        .filter_map(|s| Some((Self::sheet_name(app, s)?, s))),
                );
            }
        }
        out
    }

    /// The sheet of pane `name`.
    pub fn pane(&self, app: &App, name: &str) -> Option<ComponentId> {
        self.panes(app)
            .into_iter()
            .find(|p| p.0 == name)
            .map(|p| p.1)
    }

    fn visible_set(&self, app: &App) -> HashSet<String> {
        self.panes(app)
            .into_iter()
            .filter(|(_, s)| app.get::<TabSheet>(*s).is_none_or(|t| t.tab_visible()))
            .map(|p| p.0)
            .collect()
    }

    fn changed(&mut self, app: &mut App) {
        crate::fire!(self.on_layout_change, app, self, &mut ());
    }

    // ---- the groups -------------------------------------------------------------------------

    fn wire_strip(&self, app: &mut App, h: Handle<PageControl>) {
        let me = self.ctl.base.id();
        let p = &mut app[h];
        p.set_show_close_buttons(true);
        p.set_tab_list_button(true);
        p.set_hot_track(true);
        p.set_allow_tab_docking(true);
        p.set_shrink_tabs(true);
        p.ctl.set_align(Align::None);
        p.on_tab_drag.set(move |app, sender, a| {
            let (a, sid) = (a.clone(), sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<DockHost, _>(me, |app, d| d.tab_drag(app, &a));
            });
        });
        p.on_close_tab.set(move |app, sender, a| {
            a.allow = false;
            let (page, sid) = (a.page, sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<DockHost, _>(me, |app, d| d.close_pane(app, page));
            });
        });
        p.on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<DockHost, _>(me, |app, d| d.note_active(app, sid));
            });
        });
    }

    fn make_strip(&mut self, app: &mut App, id: u32) -> Handle<PageControl> {
        let me = self.ctl.base.id();
        let owner = self.ctl.base.owner().unwrap_or(me);
        let h = app.create_control::<PageControl>(Some(owner), me);
        self.wire_strip(app, h);
        self.strips.push((id, h));
        h
    }

    /// The front tab of a group changed: the model follows.
    fn note_active(&mut self, app: &mut App, strip: ComponentId) {
        let Some(g) = self.group_of_strip(strip) else {
            return;
        };
        let name = app
            .get::<PageControl>(strip)
            .and_then(|pc| pc.active_page())
            .and_then(|s| Self::sheet_name(app, s));
        if let Some(gs) = self.layout.groups.iter_mut().find(|x| x.id == g) {
            gs.active = name;
        }
    }

    /// Reads the groups that came with a streamed host (its `PageControl` children, in order) and
    /// applies a `Layout` that was streamed with them.
    fn adopt(&mut self, app: &mut App) {
        let found: Vec<Handle<PageControl>> = self
            .ctl
            .children()
            .iter()
            .copied()
            .filter(|c| app.get::<PageControl>(*c).is_some())
            .map(|c| c.typed::<PageControl>())
            .collect();
        if !found.is_empty() && self.strips.is_empty() {
            let mut groups = Vec::new();
            for (i, h) in found.iter().enumerate() {
                let id = i as u32;
                self.wire_strip(app, *h);
                self.strips.push((id, *h));
                let pc = &app[*h];
                let name_of = |s: ComponentId| Self::sheet_name(app, s);
                groups.push(GroupState {
                    id,
                    panes: pc.pages(app).into_iter().filter_map(name_of).collect(),
                    active: pc.active_page().and_then(name_of),
                });
            }
            let n = groups.len();
            let tree = if n == 1 {
                Node::Leaf(0)
            } else {
                Node::Split {
                    vertical: false,
                    kids: (0..n as u32)
                        .map(|i| (Node::Leaf(i), TOTAL / n as u32))
                        .collect(),
                }
            };
            self.layout = DockLayout {
                tree,
                groups,
                maximised: None,
            };
        }
        if let Some(text) = self.pending.take() {
            self.restore_layout(app, &text);
        } else {
            self.apply(app);
        }
    }

    /// Makes the controls show the layout: strips made or freed, the tabs in their strips and
    /// order, the front tabs, the strips shown.
    fn apply(&mut self, app: &mut App) {
        let want: Vec<u32> = self.layout.groups.iter().map(|g| g.id).collect();
        let gone: Vec<(u32, Handle<PageControl>)> = self
            .strips
            .iter()
            .filter(|s| !want.contains(&s.0))
            .copied()
            .collect();
        // The sheets of the strips that go are still found by name.
        let mut names = self.panes(app);
        self.strips.retain(|s| want.contains(&s.0));
        for id in &want {
            if self.strip(*id).is_none() {
                self.make_strip(app, *id);
            }
        }
        names.retain(|(_, s)| app.exists(*s));
        let sheet_of = |n: &str| names.iter().find(|p| p.0 == n).map(|p| p.1);
        let groups = self.layout.groups.clone();
        for gs in &groups {
            let Some(pc) = self.strip(gs.id) else {
                continue;
            };
            let sheets: Vec<ComponentId> = gs.panes.iter().filter_map(|p| sheet_of(p)).collect();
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
        // What a freed strip still holds (a sheet the model does not list) goes to the first group.
        let heir = self.layout.order().first().and_then(|id| self.strip(*id));
        for (_, h) in &gone {
            if let Some(heir) = heir {
                let left: Vec<ComponentId> = app
                    .get::<PageControl>(*h)
                    .map(|pc| pc.pages(app))
                    .unwrap_or_default();
                for page in left {
                    app.set_parent(page, Some(heir.id()));
                }
            }
            if app.exists(h.id()) {
                app.destroy(*h);
            }
        }
        for gs in &groups {
            let Some(pc) = self.strip(gs.id) else {
                continue;
            };
            let tabs: Vec<ComponentId> = app[pc].tab_list(app).into_iter().map(|t| t.0).collect();
            let wanted = gs
                .active
                .as_deref()
                .and_then(sheet_of)
                .filter(|s| tabs.contains(s));
            let current = app[pc].active_page().filter(|a| tabs.contains(a));
            let next = wanted.or(current).or(tabs.first().copied());
            if next != app[pc].active_page() {
                app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
            }
        }
        let shown = self.display().leaves();
        for (g, h) in self.strips.clone() {
            if let Some(c) = app.control_mut(h.id()) {
                c.ctl_mut().set_visible(shown.contains(&g));
            }
        }
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }

    // ---- the panes --------------------------------------------------------------------------

    /// Makes a pane named `name` (a `TabSheet` of that component name) with the tab `caption`, in
    /// group `group` (else the first), and returns the sheet to put controls on.
    pub fn add_pane(
        &mut self,
        app: &mut App,
        name: &str,
        caption: &str,
        group: Option<u32>,
    ) -> ComponentId {
        let me = self.ctl.base.id();
        let owner = self.ctl.base.owner().unwrap_or(me);
        if self.strips.is_empty() {
            let id = self.layout.order().first().copied().unwrap_or(0);
            self.make_strip(app, id);
        }
        let gid = group
            .filter(|g| self.strip(*g).is_some())
            .or_else(|| self.layout.order().first().copied())
            .unwrap_or(0);
        let strip = self.strip(gid).expect("the group has a strip");
        let sheet = app.create_named::<TabSheet>(Some(owner), name).id();
        app[sheet.typed::<TabSheet>()].set_caption(caption);
        app.set_parent(sheet, Some(strip.id()));
        self.layout.push_pane(gid, name);
        if let Some(g) = self.layout.groups.iter_mut().find(|g| g.id == gid)
            && g.active.is_none()
        {
            g.active = Some(name.to_string());
        }
        self.apply(app);
        sheet
    }

    /// Pane `name` shows its tab again (after it was closed).
    pub fn show_pane(&mut self, app: &mut App, name: &str) -> bool {
        let Some(s) = self.pane(app, name) else {
            return false;
        };
        if let Some(t) = app.get_mut::<TabSheet>(s) {
            t.set_tab_visible(true);
        }
        self.apply(app);
        true
    }

    /// A tab dropped at `target` (before the sheet `before` in a strip).  Whether anything moved.
    pub fn drop_pane(
        &mut self,
        app: &mut App,
        name: &str,
        target: DropTarget,
        before: Option<ComponentId>,
    ) -> bool {
        let vis = self.visible_set(app);
        let before_name = before.and_then(|b| Self::sheet_name(app, b));
        if !self
            .layout
            .drop_pane(name, target, before_name.as_deref(), &|p| vis.contains(p))
        {
            return false;
        }
        self.apply(app);
        self.changed(app);
        true
    }

    /// The close box of a tab: `OnPaneClose`, then the tab is hidden (`show_pane` brings it back)
    /// and a group left with no tab goes.
    pub fn close_pane(&mut self, app: &mut App, sheet: ComponentId) -> bool {
        let Some(name) = Self::sheet_name(app, sheet) else {
            return false;
        };
        let mut args = PaneArgs {
            name,
            sheet,
            allow: true,
        };
        crate::fire!(self.on_pane_close, app, self, &mut args);
        if !args.allow {
            return false;
        }
        if let Some(t) = app.get_mut::<TabSheet>(sheet) {
            t.set_tab_visible(false);
        }
        let vis = self.visible_set(app);
        self.layout.prune(&|p| vis.contains(p));
        self.apply(app);
        self.changed(app);
        true
    }

    /// Pane `name` is to float: `OnPaneFloat` takes the sheet; the pane leaves the layout.  A host
    /// with no handler keeps the pane (`false`).
    pub fn float_pane(&mut self, app: &mut App, name: &str) -> bool {
        let Some(sheet) = self.pane(app, name) else {
            return false;
        };
        if !self.on_pane_float.is_assigned() {
            return false;
        }
        let mut args = PaneArgs {
            name: name.to_string(),
            sheet,
            allow: true,
        };
        crate::fire!(self.on_pane_float, app, self, &mut args);
        if !args.allow {
            return false;
        }
        let vis = self.visible_set(app);
        self.layout
            .remove_pane(name, &|p| p != name && vis.contains(p));
        // Unless the handler moved the sheet, it leaves its strip.
        let in_strip = app
            .control(sheet)
            .and_then(|c| c.ctl().parent())
            .is_some_and(|p| self.group_of_strip(p).is_some());
        if in_strip {
            app.set_parent(sheet, None);
        }
        self.apply(app);
        self.changed(app);
        true
    }

    /// A pane that floated is docked again, in group `group` (else the first).
    pub fn dock_pane(&mut self, app: &mut App, sheet: ComponentId, group: Option<u32>) -> bool {
        let Some(name) = Self::sheet_name(app, sheet) else {
            return false;
        };
        if self.layout.group_of(&name).is_some() {
            return false;
        }
        let gid = group
            .filter(|g| self.layout.group(*g).is_some())
            .or_else(|| self.layout.order().first().copied())
            .unwrap_or(0);
        if self.strip(gid).is_none() {
            self.make_strip(app, gid);
        }
        self.layout.push_pane(gid, &name);
        app.set_parent(sheet, self.strip(gid).map(|h| h.id()));
        self.apply(app);
        self.changed(app);
        true
    }

    // ---- maximize, sizes --------------------------------------------------------------------

    /// Group `id` takes the whole host (`None`: the groups share it again).
    pub fn set_maximised(&mut self, app: &mut App, id: Option<u32>) {
        let id = id.filter(|g| self.layout.groups.len() > 1 && self.layout.group(*g).is_some());
        if self.layout.maximised == id {
            return;
        }
        self.layout.maximised = id;
        self.apply(app);
        self.changed(app);
    }

    /// Maximizes group `id`, or restores when it is the maximized one.
    pub fn toggle_maximised(&mut self, app: &mut App, id: u32) {
        let now = self.layout.maximised;
        self.set_maximised(app, if now == Some(id) { None } else { Some(id) });
    }

    /// The kids of the row or column at `path` (the indexes down from the root) get these shares
    /// of its room.
    pub fn set_shares(&mut self, app: &mut App, path: &[usize], shares: &[u32]) -> bool {
        if !self.layout.tree.set_shares_at(path, shares) {
            return false;
        }
        self.apply(app);
        self.changed(app);
        true
    }

    /// Every row and column shares its room equally.
    pub fn equalize(&mut self, app: &mut App) {
        self.layout.tree.equalize();
        self.apply(app);
        self.changed(app);
    }

    /// Restores a saved layout (`layout_text`): the panes the host has move to their groups, the
    /// unknown ones in the text are ignored, the unlisted ones join the first group.  `false` for
    /// text that is not a layout of this version (nothing changes).
    pub fn restore_layout(&mut self, app: &mut App, text: &str) -> bool {
        let Some(mut l) = DockLayout::decode(text) else {
            return false;
        };
        let known: Vec<String> = self.panes(app).into_iter().map(|p| p.0).collect();
        l.reconcile(&known);
        self.layout = l;
        self.apply(app);
        self.changed(app);
        true
    }

    // ---- dragging a tab ---------------------------------------------------------------------

    /// The groups on screen (this control's client coordinates) with their strips.
    fn areas(&self, app: &App) -> Vec<GroupArea> {
        self.geometry()
            .groups
            .into_iter()
            .map(|(id, rect)| GroupArea {
                id,
                rect,
                strip: self
                    .strip(id)
                    .and_then(|h| app.get::<PageControl>(h))
                    .map_or(24, |pc| pc.tab_height()),
            })
            .collect()
    }

    /// Where a tab of `sheet` dropped at `pos` (form coordinates) lands; `None` outside the groups
    /// or where the drop would change nothing.
    pub fn drag_target(&self, app: &App, sheet: ComponentId, pos: Point) -> Option<DockHit> {
        let local = app.form_to_client(self.ctl.base.id(), pos);
        let target = zones::hit_test(&self.areas(app), local)?;
        let name = Self::sheet_name(app, sheet)?;
        let before = match target {
            DropTarget::Strip { group } => {
                let h = self.strip(group)?;
                let at = app.form_to_client(h.id(), pos);
                app.get::<PageControl>(h)?
                    .insert_position(app, at.x, at.y)
                    .filter(|b| *b != sheet)
            }
            _ => None,
        };
        let vis = self.visible_set(app);
        let before_name = before.and_then(|b| Self::sheet_name(app, b));
        let mut m = self.layout.clone();
        m.drop_pane(&name, target, before_name.as_deref(), &|p| vis.contains(p))
            .then_some(DockHit { target, before })
    }

    /// The preview of a drop: the strip's hint and the translucent rectangle.
    fn feedback(&mut self, app: &mut App, hit: Option<DockHit>) {
        let me = self.ctl.base.id();
        let rect = hit.and_then(|t| zones::preview(&self.areas(app), t.target));
        for (gid, h) in self.strips.clone() {
            let hint = match hit {
                Some(DockHit {
                    target: DropTarget::Strip { group },
                    before,
                }) if group == gid => Some(TabDropHint { before }),
                _ => None,
            };
            if let Some(pc) = app.get_mut::<PageControl>(h) {
                pc.set_drop_hint(hint);
            }
        }
        let owner = self.ctl.base.owner().unwrap_or(me);
        // The overlay takes form coordinates.
        let form = rect.map(|r| {
            let a = app.client_to_form(me, Point::new(r.left, r.top));
            Rect::bounds(a.x, a.y, r.width(), r.height())
        });
        self.preview.set(rect.unwrap_or_default());
        self.overlay.show(app, owner, me, form);
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }

    /// Where the drop preview is showing (this control's client coordinates), if it is.
    pub fn drop_preview(&self, app: &App) -> Option<Rect> {
        self.overlay.rect(app)
    }

    /// `OnTabDrag` of a strip.
    pub fn tab_drag(&mut self, app: &mut App, a: &TabDragArgs) {
        match a.phase {
            TabDragPhase::Begin | TabDragPhase::Move => {
                let hit = self.drag_target(app, a.page, a.pos);
                self.tab_drag = Some((a.page, hit));
                self.feedback(app, hit);
            }
            TabDragPhase::Drop => {
                let hit = self.drag_target(app, a.page, a.pos);
                self.tab_drag = None;
                self.feedback(app, None);
                if let (Some(hit), Some(name)) = (hit, Self::sheet_name(app, a.page)) {
                    self.drop_pane(app, &name, hit.target, hit.before);
                }
            }
            TabDragPhase::Cancel => {
                self.tab_drag = None;
                self.feedback(app, None);
            }
        }
    }

    // ---- the splitters ----------------------------------------------------------------------

    fn along(bar: &Bar, x: i32, y: i32) -> i32 {
        if bar.vertical { y } else { x }
    }

    fn set_sizes(&mut self, path: &[usize], sizes: &[i32]) {
        let shares: Vec<u32> = sizes.iter().map(|s| (*s).max(1) as u32).collect();
        self.layout.tree.set_shares_at(path, &shares);
    }
}

crate::impl_component!(DockHost, class = "DockHost", control = ctl);

impl Component for DockHost {
    fn loaded(&mut self, app: &mut App) {
        self.adopt(app);
    }
}

impl Control for DockHost {
    fn layout_children(
        &self,
        _client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let g = self.geometry();
        Some(
            children
                .iter()
                .map(|(id, s, _)| match self.group_of_strip(*id) {
                    Some(gid) => g.group(gid).unwrap_or_default(),
                    None if Some(*id) == self.overlay.id() => self.preview.get(),
                    None => Rect::bounds(0, 0, s.cx, s.cy),
                })
                .collect(),
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        self.pressed = (args.x, args.y);
        if args.button != MouseButton::Left {
            return;
        }
        let g = self.geometry();
        if let Some(bar) = g.bar_at(args.x, args.y).cloned()
            && let Some(sizes) =
                geom::kid_sizes(&self.display(), &bar.path, self.area(), BAR, MIN_GROUP)
        {
            let start = if bar.vertical {
                bar.rect.top
            } else {
                bar.rect.left
            };
            self.drag_bar = Some(BarDrag {
                grab: Self::along(&bar, args.x, args.y) - start,
                bar,
                sizes,
            });
            self.ctl.invalidate();
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if let Some(d) = self.drag_bar.clone() {
            let want = Self::along(&d.bar, args.x, args.y) - d.grab - d.bar.lead;
            let sizes = geom::move_bar(&d.sizes, d.bar.index, want, MIN_GROUP);
            self.set_sizes(&d.bar.path, &sizes);
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        } else if let Some(bar) = self.geometry().bar_at(args.x, args.y) {
            self.ctl.set_cursor(if bar.vertical {
                Cursor::VSplit
            } else {
                Cursor::HSplit
            });
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if self.drag_bar.take().is_some() {
            self.ctl.invalidate();
            self.changed(app);
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        let (x, y) = self.pressed;
        if let Some(bar) = self.geometry().bar_at(x, y).cloned()
            && self.layout.tree.equalize_at(&bar.path)
        {
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
            self.changed(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
        let hot = self.drag_bar.as_ref().map(|d| d.bar.rect);
        for b in self.geometry().bars {
            let col = if hot == Some(b.rect) {
                Color::HIGHLIGHT
            } else {
                Color::BTN_FACE
            };
            c.fill_rect(b.rect, col);
        }
    }
}

crate::published! {
    impl DockHost {
        @base ctl;
        Layout: Str { get(s) s.layout.encode(); set(s, v) s.pending = if v.is_empty() { None } else { Some(v.to_string()) }; }
        OnPaneClose: Event (on_pane_close);
        OnPaneFloat: Event (on_pane_float);
        OnLayoutChange: Event (on_layout_change);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<DockHost>();
    classes.register::<super::overlay::OverlayPanel>();
    crate::event::register_args_type::<PaneArgs>("ccl::dockhost::PaneArgs");
}
