//! Editor groups: up to four editor areas side by side or stacked (VS Code's split editors).
//!
//! The first group is `Ide::editor_pages`: it starts with the designer's pages (Design, the form's
//! text, the UML and data diagram pages and the feature pages).  The Design and form-text pages
//! can be dragged or moved into any group like a code tab (only one of each exists, it moves);
//! Close Project and a missing form bring them home to the first group.  A group goes when its
//! last tab leaves; when the first group is left without a tab, the next group takes its place
//! (`retire_first_group_if_blank`).  Tabs move between groups by their menu, by
//! commands, or by dragging a tab to the middle of a group, to its tab strip or to one of its edges
//! (which splits it).
//!
//! [`Layout`] is the tree of the groups: pure, tested here, and saved with the session.  The panels
//! and splitters that show it are built from it again whenever its shape changes.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use super::*;
use ccl::comctrls::{TabDragArgs, TabDragPhase, TabDropHint};
use ccl::dockhost::DropOverlay;

/// The most groups there can be.
pub const MAX_GROUPS: usize = 4;
/// The width of the splitter between two groups.
const SPLITTER: i32 = 5;
/// The least a group is dragged down to.
const MIN_GROUP: i32 = 80;
/// The accent of the drop zone.
const ACCENT: Color = Color::Rgb(0x00, 0x78, 0xD4);

// ---------------------------------------------------------------------------------------------
// The layout tree
// ---------------------------------------------------------------------------------------------

/// How the groups are arranged: a group, or a row (side by side) or a column (stacked) of nodes,
/// each with its share (percent) of the room.
#[derive(Clone, Debug, PartialEq)]
pub enum Layout {
    Leaf(u32),
    Split {
        vertical: bool,
        kids: Vec<(Layout, u32)>,
    },
}

impl Layout {
    /// The groups, in reading order (left to right, top to bottom).
    pub fn leaves(&self) -> Vec<u32> {
        match self {
            Layout::Leaf(id) => vec![*id],
            Layout::Split { kids, .. } => kids.iter().flat_map(|(k, _)| k.leaves()).collect(),
        }
    }

    pub fn contains(&self, id: u32) -> bool {
        self.leaves().contains(&id)
    }

    /// Group `new` is made beside group `target` (after it, or before with `before`), in a column
    /// when `vertical`.  A row or column that goes the same way takes it in; else `target` becomes
    /// a row or column of two.  `false` when `target` is not in the tree.
    pub fn split(&mut self, target: u32, vertical: bool, before: bool, new: u32) -> bool {
        let pair = |first: u32, second: u32| Layout::Split {
            vertical,
            kids: vec![(Layout::Leaf(first), 50), (Layout::Leaf(second), 50)],
        };
        let (first, second) = if before { (new, target) } else { (target, new) };
        match self {
            Layout::Leaf(id) if *id == target => {
                *self = pair(first, second);
                true
            }
            Layout::Leaf(_) => false,
            Layout::Split { vertical: v, kids } => {
                if let Some(k) = kids
                    .iter()
                    .position(|(n, _)| matches!(n, Layout::Leaf(id) if *id == target))
                {
                    if *v == vertical {
                        let share = kids[k].1;
                        let (mine, theirs) = (share - share / 2, share / 2);
                        if before {
                            kids[k].1 = mine;
                            kids.insert(k, (Layout::Leaf(new), theirs));
                        } else {
                            kids[k].1 = mine;
                            kids.insert(k + 1, (Layout::Leaf(new), theirs));
                        }
                    } else {
                        kids[k].0 = pair(first, second);
                    }
                    return true;
                }
                kids.iter_mut()
                    .any(|(n, _)| n.split(target, vertical, before, new))
            }
        }
    }

    /// Group `id` goes, its room to its neighbor; a row or column left with one node is that
    /// node.  `false` when `id` is not in the tree or is all of it.
    pub fn remove(&mut self, id: u32) -> bool {
        let Layout::Split { kids, .. } = self else {
            return false;
        };
        if let Some(k) = kids
            .iter()
            .position(|(n, _)| matches!(n, Layout::Leaf(x) if *x == id))
        {
            let (_, share) = kids.remove(k);
            let neighbour = k.saturating_sub(1);
            kids[neighbour].1 += share;
        } else if !kids.iter_mut().any(|(n, _)| n.remove(id)) {
            return false;
        }
        self.normalize();
        true
    }

    /// A row in a row (or a column in a column) is one row; a row of one node is the node.
    fn normalize(&mut self) {
        let Layout::Split { vertical, kids } = self else {
            return;
        };
        for (k, _) in kids.iter_mut() {
            k.normalize();
        }
        if kids.len() == 1 {
            let (only, _) = kids.pop().expect("one kid");
            *self = only;
            return;
        }
        let mut flat: Vec<(Layout, u32)> = Vec::new();
        for (k, share) in std::mem::take(kids) {
            match k {
                Layout::Split {
                    vertical: v,
                    kids: inner,
                } if v == *vertical => {
                    let mut left = share;
                    let n = inner.len();
                    for (j, (n2, s2)) in inner.into_iter().enumerate() {
                        let mine = if j + 1 == n {
                            left
                        } else {
                            (share * s2 / 100).min(left)
                        };
                        left -= mine;
                        flat.push((n2, mine));
                    }
                }
                other => flat.push((other, share)),
            }
        }
        *kids = flat;
    }

    /// Every row and column shares its room equally.
    pub fn equalize(&mut self) {
        let Layout::Split { kids, .. } = self else {
            return;
        };
        let n = kids.len() as u32;
        let mut left = 100;
        for (j, (k, share)) in kids.iter_mut().enumerate() {
            *share = if j as u32 + 1 == n { left } else { 100 / n };
            left -= *share;
            k.equalize();
        }
    }

    /// The tree as text: `0` a group, `H[0@50,1@50]` a row, `V[...]` a column; `@` the share.
    pub fn encode(&self) -> String {
        match self {
            Layout::Leaf(id) => id.to_string(),
            Layout::Split { vertical, kids } => {
                let inner: Vec<String> = kids
                    .iter()
                    .map(|(k, s)| format!("{}@{s}", k.encode()))
                    .collect();
                format!("{}[{}]", if *vertical { 'V' } else { 'H' }, inner.join(","))
            }
        }
    }

    /// [`encode`](Self::encode) read back; `None` for text that is not a tree of at most
    /// [`MAX_GROUPS`] groups.
    pub fn decode(text: &str) -> Option<Layout> {
        let b = text.trim().as_bytes();
        let mut at = 0;
        let tree = Self::parse(b, &mut at, 0)?;
        let leaves = tree.leaves();
        let mut sorted = leaves.clone();
        sorted.sort_unstable();
        sorted.dedup();
        (at == b.len() && sorted.len() == leaves.len() && leaves.len() <= MAX_GROUPS)
            .then_some(tree)
    }

    fn parse(b: &[u8], at: &mut usize, depth: usize) -> Option<Layout> {
        // More nesting than MAX_GROUPS groups can need: damaged text, and the recursion must end.
        if depth > 8 {
            return None;
        }
        let number = |at: &mut usize| -> Option<u32> {
            let start = *at;
            while b.get(*at).is_some_and(u8::is_ascii_digit) {
                *at += 1;
            }
            std::str::from_utf8(&b[start..*at]).ok()?.parse().ok()
        };
        match b.get(*at)? {
            b'H' | b'V' => {
                let vertical = b[*at] == b'V';
                *at += 1;
                if b.get(*at)? != &b'[' {
                    return None;
                }
                *at += 1;
                let mut kids = Vec::new();
                loop {
                    let k = Self::parse(b, at, depth + 1)?;
                    if b.get(*at)? != &b'@' {
                        return None;
                    }
                    *at += 1;
                    let share = number(at)?.clamp(1, 100);
                    kids.push((k, share));
                    match b.get(*at)? {
                        b',' => *at += 1,
                        b']' => {
                            *at += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
                (kids.len() >= 2).then_some(Layout::Split { vertical, kids })
            }
            c if c.is_ascii_digit() => Some(Layout::Leaf(number(at)?)),
            _ => None,
        }
    }
}

/// `total` pixels shared by `shares` (percent), each at least `least`; the last takes the rest.
pub fn share_sizes(total: i32, shares: &[u32]) -> Vec<i32> {
    let n = shares.len();
    let sum: u64 = shares.iter().map(|s| u64::from(*s)).sum::<u64>().max(1);
    let mut out = Vec::with_capacity(n);
    let mut left = total.max(0);
    for (j, s) in shares.iter().enumerate() {
        let px = if j + 1 == n {
            left
        } else {
            ((i64::from(total.max(0)) * i64::from(*s) / (sum as i64)) as i32).clamp(0, left)
        };
        out.push(px);
        left -= px;
    }
    out
}

/// The shares (percent, summing to 100) of sizes in pixels.
pub fn sizes_to_shares(sizes: &[i32]) -> Vec<u32> {
    let total: i64 = sizes
        .iter()
        .map(|s| i64::from((*s).max(1)))
        .sum::<i64>()
        .max(1);
    let n = sizes.len();
    let mut out = Vec::with_capacity(n);
    let mut left = 100u32;
    for (j, s) in sizes.iter().enumerate() {
        let share = if j + 1 == n {
            left
        } else {
            ((i64::from((*s).max(1)) * 100 / total) as u32)
                .clamp(1, left.saturating_sub((n - j - 1) as u32).max(1))
        };
        out.push(share);
        left -= share.min(left);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The controls
// ---------------------------------------------------------------------------------------------

pub fn tab_visible_of(app: &App, page: ComponentId) -> bool {
    app.get::<TabSheet>(page).is_none_or(|t| t.tab_visible())
}

/// Where a dragged tab would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAt {
    /// In the tab strip of a group, before a tab (`None`: at the end).
    Strip {
        group: u32,
        before: Option<ComponentId>,
    },
    /// On the middle of a group.
    Middle { group: u32 },
    /// On an edge of a group: a new group is made there.
    Edge { group: u32, side: Side },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// A tab being dragged.
#[derive(Clone, Copy, Debug)]
pub struct GroupDrag {
    page: ComponentId,
    target: Option<DropAt>,
}

/// The editor groups of the IDE.
#[derive(Debug, Default)]
pub struct EditorGroups {
    /// Each group's number and page control; number 0 is `editor_pages`.
    list: Vec<(u32, Handle<PageControl>)>,
    /// How they are arranged; `None` while the first group is alone.
    layout: Option<Layout>,
    next: u32,
    /// The control the groups are in.
    host: Option<ComponentId>,
    /// The panels and splitters built for `layout`, outermost first, with the path in the tree.
    built: Vec<(Vec<usize>, ComponentId)>,
    /// The splitters (all of them), to be destroyed with their panels.
    active: Cell<u32>,
    /// A group made the active one by a command (not by the focus): it stays so until the focus
    /// moves into some group.
    forced: Cell<Option<u32>>,
    zone: DropOverlay,
    drag: Option<GroupDrag>,
    /// A session was restored before the window had its size: the groups' sizes and the carets
    /// are applied once it has (`groups_idle`).
    reflow: Option<PendingRestore>,
}

/// What a session restore leaves for after the window's first layout.
#[derive(Debug)]
struct PendingRestore {
    /// The room the layout's root had when it was built (the window's first layout changes it).
    guess: (i32, i32),
    carets: Vec<(Handle<ccl::extra::CodeEdit>, ccl::extra::TextPos)>,
    ticks: u32,
}

impl EditorGroups {
    fn handle(&self, gid: u32) -> Option<Handle<PageControl>> {
        self.list.iter().find(|(g, _)| *g == gid).map(|(_, h)| *h)
    }

    fn gid(&self, pc: ComponentId) -> Option<u32> {
        self.list
            .iter()
            .find(|(_, h)| h.id() == pc)
            .map(|(g, _)| *g)
    }

    /// The groups in reading order.
    fn ordered(&self) -> Vec<(u32, Handle<PageControl>)> {
        match &self.layout {
            Some(l) => l
                .leaves()
                .into_iter()
                .filter_map(|g| self.handle(g).map(|h| (g, h)))
                .collect(),
            None => self.list.first().copied().into_iter().collect(),
        }
    }
}

impl Ide {
    // ---- the groups -------------------------------------------------------------------------

    /// Sets up the first group (`editor_pages`) as group 0 in `host`; it takes tabs dragged to it.
    pub fn init_editor_groups(
        &mut self,
        app: &mut App,
        first: Handle<PageControl>,
        host: ComponentId,
    ) {
        self.groups.list = vec![(0, first)];
        self.groups.next = 1;
        self.groups.host = Some(host);
        self.wire_group(app, first, 0);
        self.update_group_accents(app);
    }

    /// The editor groups, in reading order.
    pub fn groups_in_order(&self) -> Vec<Handle<PageControl>> {
        self.groups.ordered().into_iter().map(|(_, h)| h).collect()
    }

    /// `id` is a panel built for the groups' split layout.
    pub fn is_group_panel(&self, id: ComponentId) -> bool {
        self.groups.built.iter().any(|(_, p)| *p == id)
    }

    /// How many editor groups there are.
    pub fn group_count(&self) -> usize {
        self.groups.list.len().max(1)
    }

    /// The editor group under `p` (the form's coordinates), when the point is over one.
    pub fn group_at(&self, app: &App, p: Point) -> Option<Handle<PageControl>> {
        self.groups.list.iter().map(|(_, h)| *h).find(|h| {
            let Some(c) = app.control(h.id()) else {
                return false;
            };
            let o = c.ctl().parent().map_or(Point::new(0, 0), |pp| {
                app.client_to_form(pp, Point::new(0, 0))
            });
            let b = c.ctl().bounds();
            Rect::new(o.x + b.left, o.y + b.top, o.x + b.right, o.y + b.bottom).contains(p)
        })
    }

    /// Makes `pc` the group the next file opens in (until the focus moves into some group).
    pub fn force_group(&mut self, pc: Handle<PageControl>) {
        if let Some(gid) = self.groups.gid(pc.id()) {
            self.groups.active.set(gid);
            self.groups.forced.set(Some(gid));
        }
    }

    /// The editor group that has the focus; the one that had it last when the focus is elsewhere;
    /// the first group when there is only that.
    pub fn active_group(&self, app: &App) -> Option<Handle<PageControl>> {
        let first = self.editor_pages?;
        if self.groups.list.len() < 2 {
            return Some(first);
        }
        if let Some(g) = self.groups.forced.get()
            && let Some(h) = self.groups.handle(g)
        {
            return Some(h);
        }
        if let Some(f) = app.focused() {
            for (gid, h) in &self.groups.list {
                if app.is_ancestor_of(h.id(), f) {
                    self.groups.active.set(*gid);
                }
            }
        }
        Some(
            self.groups
                .handle(self.groups.active.get())
                .unwrap_or(first),
        )
    }

    /// The tab strips show which group has the focus (when there are several).
    pub fn update_group_accents(&mut self, app: &mut App) {
        let several = self.groups.list.len() > 1;
        let active = self.active_group(app).map(|h| h.id());
        let order = self.groups.ordered();
        for (_, h) in self.groups.list.clone() {
            if app.exists(h.id()) {
                app[h].set_active_accent(several && Some(h.id()) == active);
                // Screen readers say which group it is.
                let name = match order.iter().position(|(_, o)| *o == h) {
                    Some(k) if several => format!("Editor group {} of {}", k + 1, order.len()),
                    _ => "Editors".to_string(),
                };
                app[h].ctl.set_accessible_name(name);
            }
        }
    }

    /// The focus entered group `pc` (its editor or its tab strip).
    pub fn note_group_focus(&mut self, app: &mut App, pc: ComponentId) {
        if let Some(g) = self.groups.gid(pc) {
            self.groups.forced.set(None);
            if self.groups.active.get() != g {
                self.groups.active.set(g);
                self.update_group_accents(app);
            }
        }
    }

    /// The focus entered an editor: its group is the active one.
    pub fn note_editor_focus(&mut self, app: &mut App, editor: ComponentId) {
        let pc = app
            .control(editor)
            .and_then(|c| c.ctl().parent())
            .and_then(|page| app.control(page))
            .and_then(|c| c.ctl().parent());
        if let Some(pc) = pc {
            self.note_group_focus(app, pc);
        }
    }

    /// The group a tab sheet is in (the parent page control).
    pub fn group_number_of_page(&self, app: &App, page: ComponentId) -> Option<u32> {
        let pc = app.control(page)?.ctl().parent()?;
        self.groups.gid(pc)
    }

    /// Makes group `pc` take part: close boxes, the context menu, tab dragging, and the focus
    /// tracking.  The first group has its own close and change handlers already.
    pub fn wire_group(&mut self, app: &mut App, pc: Handle<PageControl>, gid: u32) {
        let me = self.me();
        let p = &mut app[pc];
        p.set_show_close_buttons(true);
        p.set_allow_tab_docking(true);
        p.on_tab_drag.set(move |app, sender, a| {
            if a.phase == TabDragPhase::Begin {
                // The code tabs and the designer's two pages are dragged around (the diagrams and
                // feature pages stay in the first group).
                let doc = app.get::<Ide>(me).is_some_and(|ide| {
                    ide.docs.iter().any(|d| d.page.id() == a.page) || ide.is_designer_page(a.page)
                });
                if !doc {
                    a.allow = false;
                    return;
                }
            }
            let (a, sid) = (a.clone(), sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.editor_tab_drag(app, &a));
            });
        });
        p.ctl.on_enter.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.note_group_focus(app, sid));
            });
        });
        // Double-click a tab: Maximize Editor (the tab strip's hint says so).
        p.on_tab_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.editor_tab_double_clicked(app, sid));
            });
        });
        for (enter, text) in [
            (
                true,
                "Double-click a tab to maximize the editor (and again to restore)",
            ),
            (false, ""),
        ] {
            let handler = move |app: &mut App, sender: &mut dyn Component, _: &mut ()| {
                let id = sender.base().id();
                app.defer_until_back(id, move |app| {
                    if let Some(c) = app.control_mut(id) {
                        c.ctl_mut().set_hint(text);
                    }
                });
            };
            if enter {
                p.ctl.on_mouse_enter.set(handler);
            } else {
                p.ctl.on_mouse_leave.set(handler);
            }
        }
        if gid == 0 {
            return;
        }
        p.on_close_tab.set(move |app, sender, a| {
            a.allow = false;
            let page = a.page;
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    if let Some(i) = ide.docs.iter().position(|d| d.page.id() == page) {
                        ide.close_doc(app, i, true);
                    }
                });
            });
        });
        p.on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.note_group_focus(app, sid);
                    ide.editor_page_changed(app);
                });
            });
        });
        p.ctl.on_context_popup.set(move |app, sender, a| {
            a.handled = true;
            let (pos, sid) = (a.mouse_pos, sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.editor_tab_menu(app, sid, pos));
            });
        });
    }

    /// Makes a group (not yet placed): its number and page control.
    pub fn new_group(&mut self, app: &mut App) -> Option<(u32, Handle<PageControl>)> {
        let me = self.me();
        let host = self.groups.host?;
        let gid = self.groups.next;
        self.groups.next += 1;
        let pc = app.create_control::<PageControl>(Some(me), host);
        app[pc].ctl.set_align(Align::Client);
        self.wire_group(app, pc, gid);
        self.groups.list.push((gid, pc));
        Some((gid, pc))
    }

    /// Splits group `target`: a new group beside it (after it; before with `before`), under it
    /// when `vertical`.  `None` when there are four groups already.
    pub fn split_group(
        &mut self,
        app: &mut App,
        target: Handle<PageControl>,
        vertical: bool,
        before: bool,
    ) -> Option<Handle<PageControl>> {
        if self.groups.list.len() >= MAX_GROUPS {
            self.set_status(
                app,
                format!("There can be at most {MAX_GROUPS} editor groups."),
            );
            return None;
        }
        let tgid = self.groups.gid(target.id())?;
        self.sync_group_shares(app);
        let (gid, pc) = self.new_group(app)?;
        let mut layout = self.groups.layout.take().unwrap_or(Layout::Leaf(0));
        if !layout.split(tgid, vertical, before, gid) {
            self.groups.layout = Some(layout);
            self.drop_group(app, gid);
            return None;
        }
        self.groups.layout = Some(layout);
        self.rebuild_groups(app);
        self.update_group_accents(app);
        Some(pc)
    }

    /// A group made and not used goes.
    pub fn drop_group(&mut self, app: &mut App, gid: u32) {
        if let Some(h) = self.groups.handle(gid) {
            self.groups.list.retain(|(g, _)| *g != gid);
            if app.exists(h.id()) {
                app.destroy(h);
            }
        }
    }

    /// A group that has no tabs left goes (never the first).
    pub fn remove_group_if_empty(&mut self, app: &mut App, pc: Handle<PageControl>) {
        let Some(gid) = self.groups.gid(pc.id()) else {
            return;
        };
        if gid == 0 {
            return self.retire_first_group_if_blank(app);
        }
        if app.exists(pc.id()) && !app[pc].pages(app).is_empty() {
            return;
        }
        self.sync_group_shares(app);
        if let Some(l) = self.groups.layout.as_mut() {
            l.remove(gid);
        }
        let single = self
            .groups
            .layout
            .as_ref()
            .is_some_and(|l| matches!(l, Layout::Leaf(_)));
        if single {
            self.groups.layout = None;
        }
        if self.groups.active.get() == gid {
            self.groups.active.set(0);
        }
        if self.groups.forced.get() == Some(gid) {
            self.groups.forced.set(None);
        }
        // Out of the tree first: the rebuild moves the others, the empty one is destroyed after.
        self.rebuild_groups(app);
        self.drop_group(app, gid);
        self.update_group_accents(app);
    }

    /// The pages of `pc` that have a tab.
    pub fn tabbed_pages_of(app: &App, pc: Handle<PageControl>) -> Vec<ComponentId> {
        if !app.exists(pc.id()) {
            return Vec::new();
        }
        app[pc]
            .pages(app)
            .into_iter()
            .filter(|p| app.get::<TabSheet>(*p).is_none_or(|t| t.tab_visible()))
            .collect()
    }

    /// The Design page or the form's text page.
    pub fn is_designer_page(&self, page: ComponentId) -> bool {
        Some(page) == self.design_page.map(|p| p.id())
            || Some(page) == self.rfm_page.map(|p| p.id())
    }

    /// The group a page is in.
    pub fn group_of_page(&self, app: &App, page: ComponentId) -> Option<Handle<PageControl>> {
        let pc = app.control(page)?.ctl().parent()?;
        self.groups.gid(pc).map(|_| Handle::from_id(pc))
    }

    /// The group the Design page is in (the first group when it has none).
    pub fn design_group(&self, app: &App) -> Option<Handle<PageControl>> {
        self.design_page
            .and_then(|p| self.group_of_page(app, p.id()))
            .or(self.editor_pages)
    }

    /// The group the form's text page is in.
    pub fn rfm_group(&self, app: &App) -> Option<Handle<PageControl>> {
        self.rfm_page
            .and_then(|p| self.group_of_page(app, p.id()))
            .or(self.editor_pages)
    }

    /// The Design and form-text pages go back to the first group (Close Project, a lone file),
    /// and the groups they leave empty close.
    pub fn designer_pages_home(&mut self, app: &mut App) {
        let Some(first) = self.editor_pages else {
            return;
        };
        let mut left: Vec<Handle<PageControl>> = Vec::new();
        for p in [
            self.design_page.map(|p| p.id()),
            self.rfm_page.map(|p| p.id()),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(g) = self.group_of_page(app, p).filter(|g| *g != first) {
                app.set_parent(p, Some(first.id()));
                if !left.contains(&g) {
                    left.push(g);
                }
            }
        }
        for g in left {
            if app.exists(g.id()) {
                self.remove_group_if_empty(app, g);
            }
        }
    }

    /// The first group has no tab left (its code tabs went to another group, or the form closed)
    /// while another group has: that group's tabs come into the first group, in the other group's
    /// place, so no empty group stays.
    pub fn retire_first_group_if_blank(&mut self, app: &mut App) {
        let Some(first) = self.editor_pages else {
            return;
        };
        if self.groups.list.len() < 2 || !Self::tabbed_pages_of(app, first).is_empty() {
            return;
        }
        let Some((gid, other)) = self.groups.ordered().into_iter().find(|(g, _)| *g != 0) else {
            return;
        };
        self.sync_group_shares(app);
        let front = app[other].active_page();
        if let Some(mut l) = self.groups.layout.take() {
            l.remove(0);
            fn relabel(n: &mut Layout, from: u32, to: u32) {
                match n {
                    Layout::Leaf(g) if *g == from => *g = to,
                    Layout::Leaf(_) => {}
                    Layout::Split { kids, .. } => {
                        kids.iter_mut().for_each(|(k, _)| relabel(k, from, to))
                    }
                }
            }
            relabel(&mut l, gid, 0);
            self.groups.layout = if matches!(l, Layout::Leaf(_)) {
                None
            } else {
                Some(l)
            };
        }
        for page in app[other].pages(app) {
            app.set_parent(page, Some(first.id()));
        }
        if self.groups.active.get() == gid {
            self.groups.active.set(0);
        }
        if self.groups.forced.get() == Some(gid) {
            self.groups.forced.set(Some(0));
        }
        self.rebuild_groups(app);
        self.drop_group(app, gid);
        let front = front.filter(|f| app.exists(*f));
        app.with_taken_as::<PageControl, _>(first, |app, pc| pc.select_page(app, front));
        self.update_group_accents(app);
    }

    /// Every group's tabs go to the first group, and the other groups close.
    pub fn join_editor_groups(&mut self, app: &mut App) {
        let Some(first) = self.editor_pages else {
            return;
        };
        for (gid, h) in self.groups.list.clone() {
            if gid == 0 {
                continue;
            }
            for page in app[h].pages(app) {
                app.set_parent(page, Some(first.id()));
            }
        }
        for (gid, _) in self.groups.list.clone() {
            if gid != 0 {
                self.drop_group_now(app, gid);
            }
        }
        self.groups.layout = None;
        self.groups.active.set(0);
        self.groups.forced.set(None);
        self.rebuild_groups(app);
        self.update_group_accents(app);
        self.editor_page_changed(app);
    }

    pub fn drop_group_now(&mut self, app: &mut App, gid: u32) {
        self.drop_group(app, gid);
    }

    /// The groups take equal room.
    pub fn equalize_groups(&mut self, app: &mut App) {
        if let Some(l) = self.groups.layout.as_mut() {
            l.equalize();
            self.rebuild_groups(app);
        } else {
            self.set_status(app, "There is one editor group.");
        }
    }

    /// Reads the sizes the user dragged the splitters to back into the layout's shares.
    pub fn sync_group_shares(&mut self, app: &mut App) {
        let Some(mut layout) = self.groups.layout.take() else {
            return;
        };
        self.read_shares(app, &mut layout, &mut Vec::new());
        self.groups.layout = Some(layout);
    }

    pub fn read_shares(&self, app: &App, node: &mut Layout, path: &mut Vec<usize>) {
        let Layout::Split { vertical, kids } = node else {
            return;
        };
        let ids: Vec<Option<ComponentId>> = (0..kids.len())
            .map(|j| match &kids[j].0 {
                Layout::Leaf(g) => self.groups.handle(*g).map(|h| h.id()),
                Layout::Split { .. } => {
                    path.push(j);
                    let id = self
                        .groups
                        .built
                        .iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, id)| *id);
                    path.pop();
                    id
                }
            })
            .collect();
        let sizes: Vec<i32> = ids
            .iter()
            .map(|id| {
                id.and_then(|id| app.control(id)).map_or(0, |c| {
                    if *vertical {
                        c.ctl().height()
                    } else {
                        c.ctl().width()
                    }
                })
            })
            .collect();
        if sizes.iter().all(|s| *s > 0) {
            for (k, share) in kids.iter_mut().zip(sizes_to_shares(&sizes)) {
                k.1 = share;
            }
        }
        for (j, (k, _)) in kids.iter_mut().enumerate() {
            path.push(j);
            self.read_shares(app, k, path);
            path.pop();
        }
    }

    /// Builds the panels and splitters for the layout again and puts the groups in them.
    pub fn rebuild_groups(&mut self, app: &mut App) {
        // The groups change shape: the maximized editor goes back to the normal layout first.
        self.set_editor_maximized(app, None, false);
        let Some(host) = self.groups.host else { return };
        let focus = app.focused();
        // The room the groups have now.
        let area = {
            let root = self
                .groups
                .built
                .iter()
                .find(|(p, _)| p.is_empty())
                .map(|(_, id)| *id);
            let id = root.or(self.editor_pages.map(|h| h.id()));
            id.and_then(|id| app.control(id)).map_or((800, 600), |c| {
                (c.ctl().width().max(1), c.ctl().height().max(1))
            })
        };
        // The groups out of the old panels, which go.
        for (_, h) in &self.groups.list {
            if app.exists(h.id()) {
                app.set_parent(h.id(), Some(host));
            }
        }
        for (_, id) in std::mem::take(&mut self.groups.built) {
            if app.exists(id) {
                app.destroy(id);
            }
        }
        match self.groups.layout.clone() {
            None => {
                if let Some(first) = self.editor_pages {
                    app[first].ctl.set_align(Align::Client);
                }
            }
            Some(layout) => {
                let root = self.build_node(app, host, &layout, &mut Vec::new(), area);
                if let Some(c) = app.control_mut(root) {
                    c.ctl_mut().set_align(Align::Client);
                }
            }
        }
        // The find bar and the messages pane stay where they were: the groups are last.
        if let Some(c) = app.control_mut(host) {
            c.ctl_mut().invalidate();
        }
        if let Some(f) = focus.filter(|f| app.exists(*f)) {
            app.set_focus(f);
        }
    }

    /// The session restored before the window had its size: once it has, the groups get the sizes
    /// their shares say and the editors get their carets (a caret set in a tiny editor scrolls it
    /// sideways).
    pub fn groups_idle(&mut self, app: &mut App) {
        // A page added while the area was empty (a diagram, the start page) shows at once.
        self.sync_empty_states(app);
        let Some(pending) = self.groups.reflow.as_mut() else {
            return;
        };
        pending.ticks += 1;
        let root = self
            .groups
            .built
            .iter()
            .find(|(p, _)| p.is_empty())
            .map(|(_, id)| *id)
            .or(self.editor_pages.map(|h| h.id()));
        let now = root
            .and_then(|id| app.control(id))
            .map(|c| (c.ctl().width(), c.ctl().height()));
        // Laid out (the size changed), or waited long enough that it was laid out all along.
        if now.is_none_or(|n| n == pending.guess) && pending.ticks < 40 {
            return;
        }
        let Some(pending) = self.groups.reflow.take() else {
            return;
        };
        if let (Some(layout), Some(n)) = (self.groups.layout.clone(), now) {
            self.size_node(app, &layout, &mut Vec::new(), n);
        }
        for (editor, at) in pending.carets {
            if app.exists(editor.id()) {
                app[editor].set_caret(at, false);
            }
        }
    }

    /// The restore of the session put the carets in `carets`: they are set after the first layout.
    pub fn groups_restore_carets_later(
        &mut self,
        app: &App,
        carets: Vec<(Handle<ccl::extra::CodeEdit>, ccl::extra::TextPos)>,
    ) {
        let root = self
            .groups
            .built
            .iter()
            .find(|(p, _)| p.is_empty())
            .map(|(_, id)| *id)
            .or(self.editor_pages.map(|h| h.id()));
        let guess = root
            .and_then(|id| app.control(id))
            .map_or((0, 0), |c| (c.ctl().width(), c.ctl().height()));
        self.groups.reflow = Some(PendingRestore {
            guess,
            carets,
            ticks: 0,
        });
    }

    /// Gives the groups of `node` (which has room `area`) the sizes of their shares.
    pub fn size_node(&self, app: &mut App, node: &Layout, path: &mut Vec<usize>, area: (i32, i32)) {
        let Layout::Split { vertical, kids } = node else {
            return;
        };
        let n = kids.len();
        let along = if *vertical { area.1 } else { area.0 };
        let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
        let sizes = share_sizes(along - SPLITTER * (n as i32 - 1), &shares);
        for (j, (kid, _)) in kids.iter().enumerate() {
            let id = match kid {
                Layout::Leaf(g) => self.groups.handle(*g).map(|h| h.id()),
                Layout::Split { .. } => {
                    path.push(j);
                    let id = self
                        .groups
                        .built
                        .iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, id)| *id);
                    path.pop();
                    id
                }
            };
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
            self.size_node(app, kid, path, kid_area);
            path.pop();
        }
    }

    /// Builds `node` in `parent`; returns its control.
    pub fn build_node(
        &mut self,
        app: &mut App,
        parent: ComponentId,
        node: &Layout,
        path: &mut Vec<usize>,
        area: (i32, i32),
    ) -> ComponentId {
        match node {
            Layout::Leaf(g) => {
                let h = self
                    .groups
                    .handle(*g)
                    .expect("a group of the layout exists");
                app.set_parent(h.id(), Some(parent));
                app[h].ctl.set_bounds(0, 0, area.0, area.1);
                h.id()
            }
            Layout::Split { vertical, kids } => {
                let me = self.me();
                let panel = app.create_control::<Panel>(Some(me), parent);
                {
                    let p = &mut app[panel];
                    p.bevel_outer = BevelKind::None;
                    p.border_width = 0;
                    p.ctl.set_bounds(0, 0, area.0, area.1);
                }
                self.groups.built.push((path.clone(), panel.id()));
                let n = kids.len();
                let along = if *vertical { area.1 } else { area.0 };
                let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
                let sizes = share_sizes(along - SPLITTER * (n as i32 - 1), &shares);
                for (j, (kid, _)) in kids.iter().enumerate() {
                    let kid_area = if *vertical {
                        (area.0, sizes[j])
                    } else {
                        (sizes[j], area.1)
                    };
                    path.push(j);
                    let id = self.build_node(app, panel.id(), kid, path, kid_area);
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
                        if let Some(c) = app.control_mut(s.id()) {
                            let c = c.ctl_mut();
                            c.set_align(if *vertical { Align::Top } else { Align::Left });
                            if *vertical {
                                c.set_bounds(0, 0, area.0, SPLITTER);
                            } else {
                                c.set_bounds(0, 0, SPLITTER, area.1);
                            }
                        }
                    }
                }
                panel.id()
            }
        }
    }

    // ---- moving tabs between groups ------------------------------------------------------------

    /// Moves document `i`'s tab to group `to` (before `before`, else at the end) and shows it.  A
    /// group left without tabs closes.
    pub fn move_doc_to_group(
        &mut self,
        app: &mut App,
        i: usize,
        to: Handle<PageControl>,
        before: Option<ComponentId>,
    ) {
        let page = self.docs[i].page.id();
        self.move_page_to_group(app, page, to, before);
        if i < self.docs.len() && app.exists(self.docs[i].editor.id()) {
            app.set_focus(self.docs[i].editor.id());
        }
    }

    /// Moves a page (a code tab, the Design page, the form's text page) to group `to` and shows
    /// it.  The group it leaves closes when nothing is left in it.
    pub fn move_page_to_group(
        &mut self,
        app: &mut App,
        page: ComponentId,
        to: Handle<PageControl>,
        before: Option<ComponentId>,
    ) {
        let from = self.group_of_page(app, page);
        let moving = self.pages_moving_with(app, page, to);
        for p in &moving {
            if from != Some(to) {
                app.set_parent(*p, Some(to.id()));
            }
        }
        app.with_taken_as::<PageControl, _>(to, |app, pc| {
            for p in &moving {
                pc.move_page_before(app, *p, before.filter(|b| !moving.contains(b)));
            }
            pc.select_page(app, Some(page));
        });
        if let Some(from) = from.filter(|f| *f != to && app.exists(f.id())) {
            // The Design page is the one to show behind a moved code tab (not the form's text).
            let left = Self::tabbed_pages_of(app, from);
            let next = left
                .iter()
                .copied()
                .find(|p| Some(*p) == self.design_page.map(|d| d.id()))
                .or_else(|| left.last().copied());
            app.with_taken_as::<PageControl, _>(from, |app, pc| pc.select_page(app, next));
            self.remove_group_if_empty(app, from);
        }
        if let Some(gid) = self.groups.gid(to.id()) {
            self.groups.active.set(gid);
            self.groups.forced.set(Some(gid));
        }
        self.update_group_accents(app);
        if Some(page) == self.design_page.map(|p| p.id()) {
            self.focus_designer(app);
        }
        self.editor_page_changed(app);
        self.sync_empty_states(app);
    }

    /// The designer's pages go to groups `design` and `text` (reading-order numbers; a group
    /// that is not there yet is made on the right of the last one).
    pub fn apply_designer_placement(&mut self, app: &mut App, design: usize, text: usize) {
        for (page, g) in [(self.rfm_page, text), (self.design_page, design)] {
            let Some(page) = page.map(|p| p.id()) else {
                continue;
            };
            let order = self.groups_in_order();
            let target = match order.get(g).copied() {
                Some(t) => t,
                None => {
                    let Some(last) = order.last().copied() else {
                        continue;
                    };
                    match self.split_group(app, last, false, false) {
                        Some(n) => n,
                        None => continue,
                    }
                }
            };
            if self.group_of_page(app, page) != Some(target) {
                self.move_page_to_group(app, page, target, None);
            }
        }
    }

    /// Group `pc` is the active one (new tabs open in it).
    pub fn activate_group_of(&mut self, pc: Handle<PageControl>) {
        if let Some(gid) = self.groups.gid(pc.id()) {
            self.groups.active.set(gid);
            self.groups.forced.set(Some(gid));
        }
    }

    /// The pages that move when `page` goes to `to`: the form's text page goes with the Design page
    /// (they are the form's two views) when it is in the same group.
    pub fn pages_moving_with(
        &self,
        app: &App,
        page: ComponentId,
        to: Handle<PageControl>,
    ) -> Vec<ComponentId> {
        let mut v = vec![page];
        if Some(page) == self.design_page.map(|p| p.id())
            && let Some(rfm) = self
                .rfm_page
                .map(|p| p.id())
                .filter(|r| tab_visible_of(app, *r))
            && self.group_of_page(app, rfm) == self.group_of_page(app, page)
            && self.group_of_page(app, page) != Some(to)
        {
            v.push(rfm);
        }
        v
    }

    /// The page the Move Editor / Split Editor commands act on: the front page of the active
    /// group when it is a code tab or one of the designer's pages.
    pub fn movable_active_page(&self, app: &App) -> Option<ComponentId> {
        let page = self.active_group(app).and_then(|g| app[g].active_page())?;
        (self.is_designer_page(page) || self.docs.iter().any(|d| d.page.id() == page))
            .then_some(page)
    }

    /// Move Editor into the next (or previous) group: the one after (before) the page's group in
    /// reading order; after the last, a new group on its right.
    pub fn move_doc_to_neighbour_group(&mut self, app: &mut App, i: usize, forward: bool) {
        let page = self.docs[i].page.id();
        self.move_page_to_neighbour_group(app, page, forward);
        if i < self.docs.len() && app.exists(self.docs[i].editor.id()) {
            app.set_focus(self.docs[i].editor.id());
        }
    }

    /// [`move_doc_to_neighbour_group`](Self::move_doc_to_neighbour_group) for any movable page.
    pub fn move_page_to_neighbour_group(
        &mut self,
        app: &mut App,
        page: ComponentId,
        forward: bool,
    ) {
        let order = self.groups.ordered();
        let Some(here) = self.group_of_page(app, page) else {
            return;
        };
        let Some(at) = order.iter().position(|(_, h)| *h == here) else {
            return;
        };
        let lone =
            Self::tabbed_pages_of(app, here).len() <= self.pages_moving_with(app, page, here).len();
        let target = if forward {
            match order.get(at + 1) {
                Some((_, h)) => Some(*h),
                None if lone => None,
                None => self.split_group(app, here, false, false),
            }
        } else if at > 0 {
            order.get(at - 1).map(|(_, h)| *h)
        } else if lone {
            None
        } else {
            self.split_group(app, here, false, true)
        };
        match target {
            Some(t) => self.move_page_to_group(app, page, t, None),
            None => self.set_status(
                app,
                "This is the only tab here: there is nothing to put beside it.",
            ),
        }
    }

    /// Split Editor Right / Down for the Design or text page: it moves to a new group beside (under)
    /// its group (there is one Design page; it is not duplicated).
    pub fn split_page_off(&mut self, app: &mut App, page: ComponentId, vertical: bool) {
        let Some(here) = self.group_of_page(app, page) else {
            return;
        };
        if Self::tabbed_pages_of(app, here).len() <= self.pages_moving_with(app, page, here).len() {
            return self.set_status(
                app,
                "This is the only tab here: there is nothing to put beside it.",
            );
        }
        if let Some(n) = self.split_group(app, here, vertical, false) {
            self.move_page_to_group(app, page, n, None);
        }
    }

    /// Form Designer > Show Code Beside Designer: the form's unit opens in a group beside the
    /// designer, and stays there (handlers made by a double click on a component go to it).
    pub fn show_code_beside_designer(&mut self, app: &mut App, on: bool) {
        if !on {
            self.code_beside = false;
            if self.group_count() == 2 {
                self.join_editor_groups(app);
            }
            self.set_status(app, "The code opens in the designer's own group again.");
            return;
        }
        if self.form_closed || self.design_page.is_none() {
            return self.set_status(
                app,
                "No form is open: there is no designer to put code beside.",
            );
        }
        self.code_beside = true;
        self.open_code(app, None);
        if self.docs.is_empty() {
            self.code_beside = false;
        }
    }

    /// With code beside the designer: the code tab `i` is in another group than the designer.
    pub fn place_code_beside(&mut self, app: &mut App, i: usize) {
        if !self.code_beside || self.form_closed {
            return;
        }
        let page = self.docs[i].page.id();
        if self.group_of_page(app, page) == self.design_group(app) {
            self.move_page_to_neighbour_group(app, page, true);
        }
    }

    /// Group `n` (1 is the first in reading order) is the active one: new tabs open in it.
    pub fn activate_group_number(&mut self, n: usize) {
        if let Some((gid, _)) = self.groups.ordered().get(n.wrapping_sub(1)) {
            self.groups.active.set(*gid);
            self.groups.forced.set(Some(*gid));
        }
    }

    /// Focus Group `n` (1 is the first in reading order).
    pub fn focus_group(&mut self, app: &mut App, n: usize) {
        let order = self.groups.ordered();
        let Some((gid, pc)) = order.get(n.wrapping_sub(1)).copied() else {
            return self.set_status(
                app,
                format!(
                    "There {} {} editor group{}.",
                    if order.len() == 1 { "is" } else { "are" },
                    order.len(),
                    if order.len() == 1 { "" } else { "s" }
                ),
            );
        };
        self.groups.active.set(gid);
        self.groups.forced.set(Some(gid));
        match app[pc]
            .active_page()
            .and_then(|p| self.docs.iter().find(|d| d.page.id() == p))
        {
            Some(d) => {
                app.set_focus(d.editor.id());
            }
            None => {
                app.set_focus(pc.id());
            }
        }
        self.update_group_accents(app);
        self.editor_page_changed(app);
    }

    /// Focus the group `delta` places along the reading order (wrapping).
    pub fn focus_group_step(&mut self, app: &mut App, delta: isize) {
        let order = self.groups.ordered();
        if order.len() < 2 {
            return self.set_status(
                app,
                "There is one editor group: View > Split Editor Right makes another.",
            );
        }
        let active = self.active_group(app);
        let at = order
            .iter()
            .position(|(_, h)| Some(*h) == active)
            .unwrap_or(0) as isize;
        let to = (at + delta).rem_euclid(order.len() as isize) as usize;
        self.focus_group(app, to + 1);
    }

    /// Close Group: the group's tabs close (asking about unsaved ones).
    pub fn close_editor_group(&mut self, app: &mut App) {
        let Some(pc) = self.active_group(app) else {
            return;
        };
        let pages = app[pc].pages(app);
        let docs: Vec<PathBuf> = self
            .docs
            .iter()
            .filter(|d| pages.contains(&d.page.id()))
            .map(|d| d.path.clone())
            .collect();
        // The designer's pages are not closed with the group: they go to the first group.
        if Some(pc) != self.editor_pages && pages.iter().any(|p| self.is_designer_page(*p)) {
            self.designer_pages_home(app);
        }
        for p in docs {
            if let Some(i) = self.doc_index_in_group(app, &p, pc)
                && !self.close_doc(app, i, true)
            {
                return;
            }
        }
        self.remove_group_if_empty(app, pc);
    }

    /// The document of `path` whose tab is in group `pc`.
    pub fn doc_index_in_group(
        &self,
        app: &App,
        path: &Path,
        pc: Handle<PageControl>,
    ) -> Option<usize> {
        (0..self.docs.len()).find(|i| {
            crate::designer::workspace::same_path(&self.docs[*i].path, path)
                && self.doc_group(app, *i) == Some(pc)
        })
    }

    /// Which group number (1-based, reading order) document `i`'s tab is in.
    pub fn doc_group_number(&self, app: &App, i: usize) -> usize {
        let g = self.doc_group(app, i);
        self.groups
            .ordered()
            .iter()
            .position(|(_, h)| Some(*h) == g)
            .map_or(1, |p| p + 1)
    }

    // ---- dragging a tab ----------------------------------------------------------------------

    /// The rectangle of control `id` in the form's client coordinates.
    pub fn form_rect(app: &App, id: ComponentId) -> Option<Rect> {
        let c = app.control(id).filter(|_| app.is_showing(id))?;
        let b = c.ctl().bounds();
        let at = c.ctl().parent().map_or(Point::new(b.left, b.top), |p| {
            app.client_to_form(p, Point::new(b.left, b.top))
        });
        Some(Rect::new(at.x, at.y, at.x + b.width(), at.y + b.height()))
    }

    /// Where a tab dropped at `pos` (form coordinates) would go.
    pub fn editor_drop_target(&self, app: &App, pos: Point) -> Option<DropAt> {
        for (gid, h) in self.groups.ordered() {
            let Some(r) = Self::form_rect(app, h.id()).filter(|r| r.contains(pos)) else {
                continue;
            };
            let strip = app[h].tab_height();
            if pos.y < r.top + strip {
                let local = app.form_to_client(h.id(), pos);
                return Some(DropAt::Strip {
                    group: gid,
                    before: app[h].insert_position(app, local.x, local.y),
                });
            }
            let body = Rect::new(r.left, r.top + strip, r.right, r.bottom);
            let (w, hgt) = (body.width().max(1), body.height().max(1));
            let (fx, fy) = (
                (pos.x - body.left) as f64 / w as f64,
                (pos.y - body.top) as f64 / hgt as f64,
            );
            // The nearest edge, when the mouse is in the outer quarter next to it.
            let edges = [
                (fx, Side::Left),
                (1.0 - fx, Side::Right),
                (fy, Side::Top),
                (1.0 - fy, Side::Bottom),
            ];
            let (d, side) = edges
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("four edges");
            return Some(if d < 0.25 {
                DropAt::Edge { group: gid, side }
            } else {
                DropAt::Middle { group: gid }
            });
        }
        None
    }

    /// The part of the form (form coordinates) a drop at `at` takes.
    pub fn drop_rect(&self, app: &App, at: DropAt) -> Option<Rect> {
        let (gid, side) = match at {
            DropAt::Strip { .. } => return None,
            DropAt::Middle { group } => (group, None),
            DropAt::Edge { group, side } => (group, Some(side)),
        };
        let h = self.groups.handle(gid)?;
        let r = Self::form_rect(app, h.id())?;
        let body = Rect::new(r.left, r.top + app[h].tab_height(), r.right, r.bottom);
        Some(match side {
            None => body,
            Some(Side::Left) => Rect::new(
                body.left,
                body.top,
                body.left + body.width() / 2,
                body.bottom,
            ),
            Some(Side::Right) => Rect::new(
                body.left + body.width() / 2,
                body.top,
                body.right,
                body.bottom,
            ),
            Some(Side::Top) => Rect::new(
                body.left,
                body.top,
                body.right,
                body.top + body.height() / 2,
            ),
            Some(Side::Bottom) => Rect::new(
                body.left,
                body.top + body.height() / 2,
                body.right,
                body.bottom,
            ),
        })
    }

    pub fn show_zone(&mut self, app: &mut App, rect: Option<Rect>) {
        let Some(host) = self.groups.host else { return };
        let me = self.me();
        if self.groups.zone.id().is_none() {
            self.groups.zone = DropOverlay::styled(ACCENT, 70, 2);
        }
        self.groups.zone.show(app, me, host, rect);
    }

    pub fn editor_tab_drag(&mut self, app: &mut App, a: &TabDragArgs) {
        match a.phase {
            TabDragPhase::Begin => {
                self.end_editor_drag(app, None);
                self.groups.drag = Some(GroupDrag {
                    page: a.page,
                    target: None,
                });
                self.set_status(app, "Drop the tab on a tab strip, on the middle of a group, or on a group's edge to split it (Esc cancels).");
                self.editor_drag_over(app, a.pos);
            }
            TabDragPhase::Move => self.editor_drag_over(app, a.pos),
            TabDragPhase::Drop => {
                self.editor_drag_over(app, a.pos);
                let target = self.groups.drag.and_then(|d| d.target);
                self.end_editor_drag(app, target);
            }
            TabDragPhase::Cancel => self.end_editor_drag(app, None),
        }
    }

    /// What a drop of the dragged tab at `at` may do: not splitting a group's only tab off
    /// itself (that leaves an empty group), nor a fifth group.
    pub fn drop_allowed(&self, app: &App, page: ComponentId, at: DropAt) -> bool {
        let Some(from) = self.group_number_of_page(app, page) else {
            return false;
        };
        match at {
            DropAt::Strip { .. } | DropAt::Middle { .. } => true,
            DropAt::Edge { group, .. } => {
                let tabs = self
                    .groups
                    .handle(from)
                    .map_or(0, |h| Self::tabbed_pages_of(app, h).len());
                let leaving = self
                    .groups
                    .handle(group)
                    .map_or(1, |h| self.pages_moving_with(app, page, h).len().max(1));
                self.groups.list.len() < MAX_GROUPS && !(group == from && tabs <= leaving)
            }
        }
    }

    pub fn editor_drag_over(&mut self, app: &mut App, pos: Point) {
        let Some(page) = self.groups.drag.map(|d| d.page) else {
            return;
        };
        let target = self
            .editor_drop_target(app, pos)
            .filter(|t| self.drop_allowed(app, page, *t));
        for (gid, h) in self.groups.ordered() {
            let hint = match target {
                Some(DropAt::Strip { group, before }) if group == gid => Some(TabDropHint {
                    before: before.filter(|b| *b != page),
                }),
                _ => None,
            };
            app[h].set_drop_hint(hint);
        }
        let zone = target.and_then(|t| self.drop_rect(app, t));
        self.show_zone(app, zone);
        if let Some(d) = self.groups.drag.as_mut() {
            d.target = target;
        }
    }

    pub fn end_editor_drag(&mut self, app: &mut App, target: Option<DropAt>) {
        let Some(d) = self.groups.drag.take() else {
            return;
        };
        for (_, h) in self.groups.ordered() {
            app[h].set_drop_hint(None);
        }
        self.show_zone(app, None);
        let Some(target) = target else { return };
        if !self.docs.iter().any(|x| x.page.id() == d.page) && !self.is_designer_page(d.page) {
            return;
        }
        let page = d.page;
        match target {
            DropAt::Strip { group, before } => {
                if let Some(h) = self.groups.handle(group) {
                    self.move_page_to_group(app, page, h, before.filter(|b| *b != page));
                }
            }
            DropAt::Middle { group } => {
                if let Some(h) = self.groups.handle(group)
                    && self.group_of_page(app, page) != Some(h)
                {
                    self.move_page_to_group(app, page, h, None);
                }
            }
            DropAt::Edge { group, side } => {
                let Some(h) = self.groups.handle(group) else {
                    return;
                };
                let vertical = matches!(side, Side::Top | Side::Bottom);
                let before = matches!(side, Side::Left | Side::Top);
                if let Some(n) = self.split_group(app, h, vertical, before) {
                    self.move_page_to_group(app, page, n, None);
                }
            }
        }
        if let Some(i) = self.docs.iter().position(|x| x.page.id() == page)
            && app.exists(self.docs[i].editor.id())
        {
            app.set_focus(self.docs[i].editor.id());
        }
    }

    /// Escape during a drag is the page control's own; the zone is also hidden when it ends.
    pub fn editor_drag_active(&self) -> bool {
        self.groups.drag.is_some()
    }

    // ---- the layout in the session -------------------------------------------------------------

    /// The groups' arrangement as text, for the session; empty with one group.  The shares are
    /// read from the sizes now.
    pub fn groups_layout_text(&mut self, app: &mut App) -> String {
        self.sync_group_shares(app);
        self.groups
            .layout
            .as_ref()
            .map(Layout::encode)
            .unwrap_or_default()
    }

    /// Makes the groups the session text says (as many as it names, empty ones included; the
    /// caller puts the tabs in them, by position in reading order).
    pub fn restore_groups_layout(&mut self, app: &mut App, text: &str) -> bool {
        if text.trim().is_empty() || self.groups.list.len() != 1 {
            return false;
        }
        let Some(tree) = Layout::decode(text) else {
            return false;
        };
        // The room the groups have must be the real one: lay the window out first.
        app.sync();
        // Group 0 is the first group (it holds the designer's pages); the others are made now.
        let leaves = tree.leaves();
        if !leaves.contains(&0) {
            return false;
        }
        let mut map = std::collections::HashMap::new();
        for old in &leaves {
            if *old == 0 {
                map.insert(0, 0);
            } else {
                let Some((gid, _)) = self.new_group(app) else {
                    return false;
                };
                map.insert(*old, gid);
            }
        }
        fn rename(n: &Layout, map: &std::collections::HashMap<u32, u32>) -> Layout {
            match n {
                Layout::Leaf(g) => Layout::Leaf(map[g]),
                Layout::Split { vertical, kids } => Layout::Split {
                    vertical: *vertical,
                    kids: kids.iter().map(|(k, s)| (rename(k, map), *s)).collect(),
                },
            }
        }
        self.groups.layout = Some(rename(&tree, &map));
        self.rebuild_groups(app);

        self.update_group_accents(app);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(s: &str) -> Layout {
        Layout::decode(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn decode_refuses_deep_nesting() {
        let text = "H[".repeat(2000);
        assert!(Layout::decode(&text).is_none());
    }

    #[test]
    fn decode_clamps_shares() {
        let l = Layout::decode("H[0@4000000000,1@50]").expect("decodes");
        assert_eq!(l.encode(), "H[0@100,1@50]");
    }

    #[test]
    fn splitting_a_lone_group_makes_a_row_or_a_column() {
        let mut l = Layout::Leaf(0);
        assert!(l.split(0, false, false, 1));
        assert_eq!(l.encode(), "H[0@50,1@50]");
        let mut l = Layout::Leaf(0);
        assert!(l.split(0, true, true, 1));
        assert_eq!(l.encode(), "V[1@50,0@50]", "a group made before is first");
        assert!(!l.split(7, false, false, 2), "a group that is not there");
    }

    #[test]
    fn a_row_takes_another_group_in_and_a_column_goes_inside_it() {
        let mut l = Layout::Leaf(0);
        l.split(0, false, false, 1);
        l.split(1, false, false, 2);
        assert_eq!(l.encode(), "H[0@50,1@25,2@25]");
        l.split(2, true, false, 3);
        assert_eq!(l.encode(), "H[0@50,1@25,V[2@50,3@50]@25]");
        assert_eq!(l.leaves(), [0, 1, 2, 3]);
    }

    #[test]
    fn removing_a_group_gives_its_room_away_and_collapses_what_is_left() {
        let mut l = tree("H[0@50,1@25,V[2@50,3@50]@25]");
        assert!(l.remove(3));
        assert_eq!(l.encode(), "H[0@50,1@25,2@25]");
        assert!(l.remove(1));
        assert_eq!(l.encode(), "H[0@75,2@25]");
        assert!(l.remove(2));
        assert_eq!(l, Layout::Leaf(0), "one group is no row");
        assert!(!l.remove(0), "the last group stays");
        // The first of a row gives its room to the next.
        let mut l = tree("H[0@30,1@70]");
        l.remove(0);
        assert_eq!(l, Layout::Leaf(1));
    }

    #[test]
    fn a_column_left_in_a_column_is_merged() {
        let mut l = tree("V[0@50,H[1@50,V[2@50,3@50]@50]@50]");
        assert!(l.remove(1));
        // H[V[2,3]] collapses to V[2,3], which merges into the outer column.
        assert_eq!(l.encode(), "V[0@50,2@25,3@25]");
    }

    #[test]
    fn layouts_survive_the_session_text() {
        for s in [
            "0",
            "H[0@50,1@50]",
            "V[0@30,H[1@50,2@50]@70]",
            "H[0@25,1@25,2@25,3@25]",
        ] {
            assert_eq!(tree(s).encode(), s);
        }
        // Not trees, or too many groups, or a group twice.
        for s in [
            "",
            "H[0@50]",
            "H[0@50,1@50",
            "X[0@1,1@1]",
            "H[0@50,0@50]",
            "H[0@20,1@20,2@20,3@20,4@20]",
            "H[0,1]",
            "7x",
        ] {
            assert!(Layout::decode(s).is_none(), "{s:?}");
        }
    }

    #[test]
    fn equalizing_shares_the_room_evenly() {
        let mut l = tree("H[0@70,V[1@10,2@90]@30]");
        l.equalize();
        assert_eq!(l.encode(), "H[0@50,V[1@50,2@50]@50]");
        let mut l = tree("H[0@50,1@25,2@25]");
        l.equalize();
        assert_eq!(l.encode(), "H[0@33,1@33,2@34]");
    }

    #[test]
    fn pixel_sizes_follow_the_shares_and_fill_the_total() {
        assert_eq!(share_sizes(1000, &[50, 50]), [500, 500]);
        assert_eq!(share_sizes(1001, &[33, 33, 34]).iter().sum::<i32>(), 1001);
        assert_eq!(share_sizes(10, &[100]), [10]);
        assert_eq!(share_sizes(-5, &[50, 50]), [0, 0]);
        let shares = sizes_to_shares(&[300, 100]);
        assert_eq!(shares, [75, 25]);
        assert_eq!(sizes_to_shares(&[1, 1, 1]).iter().sum::<u32>(), 100);
        assert_eq!(
            sizes_to_shares(&[0, 0]).iter().sum::<u32>(),
            100,
            "zero sizes count as one pixel"
        );
    }
}
