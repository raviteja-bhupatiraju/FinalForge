//! `PageList` (JVCL's `TJvPageList`): pages without tabs, and
//! `PageListTreeView` (`TJvPageListTreeView` / `TJvSettingsTreeView`): a
//! tree of the pages that turns them, for preferences dialogs.  A page
//! whose caption is a path (`Environment\Fonts`) goes under the node of
//! its first part.

use crate::app::App;
use crate::cardpanel::{deck_child_hook, deck_component_hooks, deck_container, is_deck_page};
use crate::comctrls::{NodeId, TreeView};
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::types::*;

deck_container! {
    /// `PageList`: a stack of [`Card`](crate::cardpanel::Card)s (or
    /// `Page`s) without tabs; `ActivePage` is shown.  A
    /// [`PageListTreeView`] can drive it.
    PageList, "PageList", is_deck_page, 300, 250, {
        /// The tree views showing this list's pages.
        pub(crate) trees: Vec<ComponentId> = Vec::new(),
    }
}

impl PageList {
    /// `ActivePage`.
    pub fn active_page(&self) -> Option<ComponentId> {
        self.deck.active
    }
    /// `ActivePageIndex`.
    pub fn active_page_index(&self) -> i32 {
        self.deck.index
    }
    fn deck_changed(&mut self, app: &mut App) {
        self.trees.retain(|t| app.exists(*t));
        for t in &self.trees {
            if let Some(t) = app.get_mut::<PageListTreeView>(*t) {
                t.pending = true;
            }
        }
    }
}

impl Component for PageList {
    deck_component_hooks!();
}

impl Control for PageList {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    deck_child_hook!(is_deck_page);
    // (A tree that drives the list is its tabs.)
    crate::cardpanel::deck_strip_hooks!(is_deck_page, |s| s.trees.is_empty());
}

crate::published! {
    impl PageList {
        @base ctl;
        ActivePage: Ref { get(s) s.deck.active; set(s, v) s.set_active(v); }
        Transition: Ident { get(s) s.deck.transition.kind; set(s, v) s.deck.transition.kind = v; }
        TransitionDuration: Int { get(s) s.deck.transition.duration; set(s, v) s.deck.transition.duration = v; }
        OnChange: Event (on_change);
    }
}

/// `PageListTreeView`: a tree of the pages of `PageList`; selecting a node
/// shows its page.  The tree is an inner [`TreeView`] (not streamed).
#[derive(Debug)]
pub struct PageListTreeView {
    pub ctl: ControlBase,
    page_list: Option<ComponentId>,
    tree: Option<ComponentId>,
    /// The pages (id, caption) the nodes were made from, and each page's node.
    shown: Vec<(ComponentId, String)>,
    nodes: Vec<(NodeId, ComponentId)>,
    pending: bool,
}

impl Default for PageListTreeView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 250);
        ctl.align = Align::Left;
        PageListTreeView {
            ctl,
            page_list: None,
            tree: None,
            shown: Vec::new(),
            nodes: Vec::new(),
            pending: true,
        }
    }
}

impl PageListTreeView {
    /// `PageList`.
    pub fn page_list(&self) -> Option<ComponentId> {
        self.page_list
    }
    /// `PageList`: the list whose pages the tree shows (applied on the next
    /// idle cycle).
    pub fn set_page_list(&mut self, v: Option<ComponentId>) {
        if v != self.page_list {
            self.page_list = v;
            self.shown.clear();
            self.pending = true;
        }
    }
    /// The inner tree view.
    pub fn tree(&self) -> Option<ComponentId> {
        self.tree
    }
    /// The node of `page`.
    pub fn node_of(&self, page: ComponentId) -> Option<NodeId> {
        self.nodes.iter().find(|(_, p)| *p == page).map(|(n, _)| *n)
    }
    fn ensure_tree(&mut self, app: &mut App) {
        if self.tree.is_some_and(|t| app.exists(t)) {
            return;
        }
        let me = self.ctl.base.id();
        let t = app.create_control::<TreeView>(Some(me), me).id();
        if let Some(tv) = app.get_mut::<TreeView>(t) {
            tv.ctl.set_align(Align::Client);
            // The nodes are the pages' captions: not edited in place.
            tv.set_read_only(true);
            tv.on_change.set(move |app, sender, args| {
                let node = args.node;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<PageListTreeView, _>(me, |app, v| {
                        v.node_selected(app, node)
                    });
                });
            });
        }
        self.tree = Some(t);
    }
    /// Makes the nodes again if the pages changed, and selects the node of
    /// the active page.
    pub fn rebuild(&mut self, app: &mut App) {
        self.pending = false;
        self.ensure_tree(app);
        let me = self.ctl.base.id();
        let Some(pl) = self.page_list else { return };
        let active = match app.get_mut::<PageList>(pl) {
            Some(l) => {
                if !l.trees.contains(&me) {
                    l.trees.push(me);
                }
                l.deck.active
            }
            None => return,
        };
        let pages: Vec<(ComponentId, String)> = app
            .get::<PageList>(pl)
            .map(|l| l.pages(app))
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                (
                    p,
                    app.control(p)
                        .map(|c| c.ctl().caption().to_string())
                        .unwrap_or_default(),
                )
            })
            .collect();
        let Some(t) = self.tree else { return };
        let Some(tv) = app.get_mut::<TreeView>(t) else {
            return;
        };
        if pages != self.shown {
            let items = tv.items_mut();
            items.clear();
            let mut nodes: Vec<(NodeId, ComponentId)> = Vec::new();
            // Path prefix -> node.
            let mut made: Vec<(String, NodeId)> = Vec::new();
            for (page, caption) in &pages {
                let mut parent: Option<NodeId> = None;
                let parts: Vec<&str> = caption.split('\\').collect();
                let mut path = String::new();
                for (i, part) in parts.iter().enumerate() {
                    if !path.is_empty() {
                        path.push('\\');
                    }
                    path.push_str(part);
                    let node = match made.iter().find(|(p, _)| *p == path) {
                        Some((_, n)) => *n,
                        None => {
                            let n = items.add(parent, *part);
                            made.push((path.clone(), n));
                            n
                        }
                    };
                    if i + 1 == parts.len() {
                        nodes.push((node, *page));
                    }
                    parent = Some(node);
                }
            }
            // A node without a page of its own shows the first page under it.
            for (path, n) in &made {
                if !nodes.iter().any(|(m, _)| m == n)
                    && let Some((page, _)) = pages
                        .iter()
                        .find(|(_, c)| c.starts_with(&format!("{path}\\")))
                {
                    nodes.push((*n, *page));
                }
            }
            tv.full_expand();
            self.nodes = nodes;
            self.shown = pages;
        }
        let node = active.and_then(|a| self.nodes.iter().find(|(_, p)| *p == a).map(|(n, _)| *n));
        if tv.selected() != node {
            tv.set_selected(node);
        }
    }
    fn node_selected(&mut self, app: &mut App, node: Option<NodeId>) {
        let Some(page) = node
            .and_then(|n| self.nodes.iter().find(|(m, _)| *m == n))
            .map(|(_, p)| *p)
        else {
            return;
        };
        if let Some(pl) = self.page_list {
            app.with_taken_as::<PageList, _>(pl, |app, l| l.select(app, Some(page)));
        }
    }
}

crate::impl_component!(PageListTreeView, class = "PageListTreeView", control = ctl);

impl Component for PageListTreeView {
    fn after_construction(&mut self, app: &mut App) {
        self.ensure_tree(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.page_list == Some(component) {
            self.page_list = None;
            self.pending = true;
        }
    }
}

impl Control for PageListTreeView {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn accepts_children(&self) -> bool {
        false
    }
}

crate::published! {
    impl PageListTreeView {
        @base ctl;
        PageList: Ref (page_list, set_page_list);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<PageList>();
    classes.register::<PageListTreeView>();
}
