//! The page stacks at design time: Add Card / Add Page / Add Category /
//! Add Wizard Page, Delete, Next and Previous, and a click on a page
//! button (`NavigationPane`), a route map entry or a Back / Next button
//! (`Wizard`), a node of a `PageListTreeView` or a category header
//! (`CategoryPanel`) turns the page as the program would.

use ccl::app::App;
use ccl::cardpanel::{CardPanel, Notebook};
use ccl::categorypanel::{CategoryPanel, CategoryPanelGroup};
use ccl::component::{ComponentId, ComponentStateFlag};
use ccl::messages::MouseArgs;
use ccl::navpane::NavigationPane;
use ccl::pagelist::{PageList, PageListTreeView};
use ccl::reflect::Value;
use ccl::types::*;
use ccl::wizard::{Wizard, WizardButton};

use super::super::{DesignSurface, bounds_in_root, client_in_root};

/// A kind of page stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckKind {
    CardPanel,
    Notebook,
    PageList,
    Wizard,
    NavigationPane,
    CategoryPanelGroup,
}

impl DeckKind {
    /// The class of its pages.
    pub fn page_class(self) -> &'static str {
        match self {
            DeckKind::CardPanel | DeckKind::PageList => "Card",
            DeckKind::Notebook => "Page",
            DeckKind::Wizard => "WizardPage",
            DeckKind::NavigationPane => "NavPanePage",
            DeckKind::CategoryPanelGroup => "CategoryPanel",
        }
    }
    /// What a page is called in the verbs.
    pub fn noun(self) -> &'static str {
        match self {
            DeckKind::CardPanel => "Card",
            DeckKind::Wizard => "Wizard Page",
            DeckKind::CategoryPanelGroup => "Category",
            _ => "Page",
        }
    }
    /// Whether one page is shown at a time.
    pub fn has_active(self) -> bool {
        self != DeckKind::CategoryPanelGroup
    }
}

/// The kind of page stack `id` is.
pub fn deck_kind(app: &App, id: ComponentId) -> Option<DeckKind> {
    Some(match super::class_of(app, id) {
        "CardPanel" => DeckKind::CardPanel,
        "Notebook" => DeckKind::Notebook,
        "PageList" => DeckKind::PageList,
        "Wizard" => DeckKind::Wizard,
        "NavigationPane" => DeckKind::NavigationPane,
        "CategoryPanelGroup" => DeckKind::CategoryPanelGroup,
        _ => return None,
    })
}

/// The nearest page stack at or above `id` (a page, a control on a page).
pub fn deck_of(app: &App, mut id: ComponentId) -> Option<(ComponentId, DeckKind)> {
    for _ in 0..64 {
        if let Some(k) = deck_kind(app, id) {
            return Some((id, k));
        }
        id = app.control(id)?.ctl().parent()?;
    }
    None
}

/// What the page stacks share.
trait Deck {
    fn deck_pages(&self, app: &App) -> Vec<ComponentId>;
    fn deck_active(&self) -> Option<ComponentId>;
    fn deck_select(&mut self, app: &mut App, page: Option<ComponentId>) -> bool;
}

macro_rules! impl_deck {
    ($($t:ty),*) => {$(
        impl Deck for $t {
            fn deck_pages(&self, app: &App) -> Vec<ComponentId> {
                self.pages(app)
            }
            fn deck_active(&self) -> Option<ComponentId> {
                self.active()
            }
            fn deck_select(&mut self, app: &mut App, page: Option<ComponentId>) -> bool {
                self.select(app, page)
            }
        }
    )*};
}
impl_deck!(CardPanel, Notebook, PageList, Wizard, NavigationPane);

fn deck_ref(app: &App, id: ComponentId) -> Option<&dyn Deck> {
    let c = app.get_dyn(id)?;
    if let Some(d) = c.downcast_ref::<CardPanel>() {
        return Some(d);
    }
    if let Some(d) = c.downcast_ref::<Notebook>() {
        return Some(d);
    }
    if let Some(d) = c.downcast_ref::<PageList>() {
        return Some(d);
    }
    if let Some(d) = c.downcast_ref::<Wizard>() {
        return Some(d);
    }
    c.downcast_ref::<NavigationPane>().map(|d| d as &dyn Deck)
}

fn with_deck<R>(
    app: &mut App,
    id: ComponentId,
    f: impl FnOnce(&mut App, &mut dyn Deck) -> R,
) -> Option<R> {
    app.with_taken(id, |app, c| {
        if c.downcast_ref::<CardPanel>().is_some() {
            return c.downcast_mut::<CardPanel>().map(|d| f(app, d));
        }
        if c.downcast_ref::<Notebook>().is_some() {
            return c.downcast_mut::<Notebook>().map(|d| f(app, d));
        }
        if c.downcast_ref::<PageList>().is_some() {
            return c.downcast_mut::<PageList>().map(|d| f(app, d));
        }
        if c.downcast_ref::<Wizard>().is_some() {
            return c.downcast_mut::<Wizard>().map(|d| f(app, d));
        }
        c.downcast_mut::<NavigationPane>().map(|d| f(app, d))
    })
    .flatten()
}

/// The pages of stack `deck`, in order (the panels of a category group).
pub fn pages(app: &App, deck: ComponentId) -> Vec<ComponentId> {
    if let Some(g) = app.get::<CategoryPanelGroup>(deck) {
        return g.panels(app);
    }
    deck_ref(app, deck)
        .map(|d| d.deck_pages(app))
        .unwrap_or_default()
}

/// The page shown.
pub fn active(app: &App, deck: ComponentId) -> Option<ComponentId> {
    deck_ref(app, deck).and_then(|d| d.deck_active())
}

/// Shows `page` (no undo step: which page shows at design time is a view,
/// as with a page control's tabs).
pub fn activate(app: &mut App, deck: ComponentId, page: ComponentId) {
    with_deck(app, deck, |app, d| d.deck_select(app, Some(page)));
    app.sync();
}

/// The page after (`forward`) or before the one shown, wrapping around;
/// it is shown.  Design time steps to every page, enabled or not.
pub fn step(app: &mut App, deck: ComponentId, forward: bool) -> Option<ComponentId> {
    let pages = pages(app, deck);
    let n = pages.len();
    if n == 0 {
        return None;
    }
    let cur = active(app, deck).and_then(|a| pages.iter().position(|p| *p == a));
    let next = match cur {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None => 0,
    };
    let page = pages[next];
    activate(app, deck, page);
    Some(page)
}

/// Adds a page of `kind`'s class to stack `deck` (one undo step) and shows
/// it; the new page.
pub fn add_page(
    s: &mut DesignSurface,
    app: &mut App,
    deck: ComponentId,
    kind: DeckKind,
) -> Result<ComponentId, String> {
    let root = s.root();
    let class = kind.page_class();
    let mut page = app
        .classes
        .construct(class)
        .ok_or_else(|| format!("{class} is not in this build"))?;
    let name = s.unique_name(app, class);
    page.base_mut().name = name.clone();
    page.base_mut().state.include(ComponentStateFlag::Designing);
    let _ = page.set_prop("Caption", Value::Str(name));
    s.checkpoint(app);
    let id = app.insert_boxed(page, Some(root));
    app.set_parent(id, Some(deck));
    // Categories stack in their order: the new one goes last.
    if kind.has_active() {
        activate(app, deck, id);
    }
    Ok(id)
}

/// A click at `p` (root client coordinates) on `hit`: turns the page of a
/// navigation pane, wizard or page list tree view, or folds a category
/// panel, and selects what it shows.  Whether the click was taken.
pub fn design_click(s: &mut DesignSurface, app: &mut App, hit: ComponentId, p: Point) -> bool {
    let root = s.root();
    let client = client_in_root(app, root, hit);
    let local = Point::new(p.x - client.left, p.y - client.top);
    match super::class_of(app, hit) {
        // The page buttons are under the client area, the header above it.
        "NavigationPane" if local.y >= client.height() => forward_click(s, app, hit, local),
        "Wizard" => {
            for (b, forward) in [(WizardButton::Next, true), (WizardButton::Back, false)] {
                let button = app.get::<Wizard>(hit).and_then(|w| w.button(b));
                if button.is_some_and(|b| bounds_in_root(app, root, b).contains(p)) {
                    if let Some(page) = step(app, hit, forward) {
                        s.select_one(app, page);
                    }
                    return true;
                }
            }
            // The route map is left of the client area.
            local.x < 0 && forward_click(s, app, hit, local)
        }
        "CategoryPanel" if local.y < 0 => {
            let collapsed = app.get::<CategoryPanel>(hit).is_some_and(|c| c.collapsed());
            s.select_one(app, hit);
            let _ = s.set_property(
                app,
                hit,
                "Collapsed",
                if collapsed { "False" } else { "True" },
            );
            true
        }
        "PageListTreeView" => {
            let Some((list, tree)) = app
                .get::<PageListTreeView>(hit)
                .and_then(|v| Some((v.page_list()?, v.tree()?)))
            else {
                return false;
            };
            let tr = client_in_root(app, root, tree);
            let node = app
                .get::<ccl::comctrls::TreeView>(tree)
                .and_then(|t| t.get_node_at(app, p.x - tr.left, p.y - tr.top));
            let Some(node) = node else { return false };
            let page = app.get::<PageListTreeView>(hit).and_then(|v| {
                pages(app, list)
                    .into_iter()
                    .find(|pg| v.node_of(*pg) == Some(node))
            });
            let Some(page) = page else { return false };
            activate(app, list, page);
            if let Some(v) = app.get_mut::<PageListTreeView>(hit) {
                v.ctl.invalidate();
            }
            s.select_one(app, page);
            true
        }
        _ => false,
    }
}

/// Hands a click to the stack itself (its page buttons, its route map);
/// when that turned the page, the page is selected.
fn forward_click(s: &mut DesignSurface, app: &mut App, deck: ComponentId, local: Point) -> bool {
    let before = active(app, deck);
    let mut args = MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::default(),
        x: local.x,
        y: local.y,
    };
    app.with_taken(deck, |app, c| {
        if let Some(ctl) = c.as_control_mut() {
            ctl.mouse_down(app, &mut args);
            ctl.mouse_up(app, &mut args);
        }
    });
    app.sync();
    match active(app, deck) {
        Some(page) if Some(page) != before => {
            s.select_one(app, page);
            true
        }
        _ => false,
    }
}
