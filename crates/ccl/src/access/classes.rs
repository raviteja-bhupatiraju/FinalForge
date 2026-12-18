//! What the built-in CCL-painted classes tell screen readers (N7): states,
//! values and items (tabs, grid rows and cells, tree nodes, list items,
//! status panels), and how their items are clicked, expanded and
//! collapsed.  Registered once, on the first tree built or action run
//! ([`ensure_registered`]), so a program that never meets a screen reader
//! never runs it; classes behind features register only with them.

use std::cell::Cell;

use super::AccessibleRole as R;
#[allow(unused_imports)]
use super::set_class_accessible_info;
use super::tree::{
    AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
    set_class_accessible_items,
};
use crate::reflect::Reflect;

/// Most items a long list hands over (screen readers read what is in view;
/// lists show far fewer).
const MAX_ITEMS: usize = 500;

/// Most bytes of a text a control hands over as its value (screen readers
/// read the text through it; the caret line is what they announce while
/// typing).
const MAX_TEXT: usize = 64 * 1024;

/// `text`, its end cut off past [`MAX_TEXT`].
fn cut(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(MAX_TEXT));
    text
}

thread_local! {
    static DONE: Cell<bool> = const { Cell::new(false) };
}

/// Registers the built-in classes' accessibility (idempotent).
pub fn ensure_registered() {
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    tabs();
    grids();
    trees_and_lists();
    others();
    modern();
}

/// The modern (web-style) controls and the media controls: each module
/// registers its own.
fn modern() {
    #[cfg(feature = "chip")]
    crate::chip::register_accessibility();
    #[cfg(feature = "badge")]
    crate::badge::register_accessibility();
    #[cfg(feature = "avatar")]
    crate::avatar::register_accessibility();
    #[cfg(feature = "rating")]
    crate::rating::register_accessibility();
    #[cfg(feature = "stepper")]
    crate::stepper::register_accessibility();
    #[cfg(feature = "breadcrumb")]
    crate::breadcrumb::register_accessibility();
    #[cfg(feature = "skeleton")]
    crate::skeleton::register_accessibility();
    #[cfg(feature = "empty-state")]
    crate::emptystate::register_accessibility();
    #[cfg(feature = "command-palette")]
    crate::cmdpalette::register_accessibility();
    #[cfg(feature = "lottie")]
    crate::lottie::register_accessibility();
    #[cfg(feature = "media-player")]
    crate::media::register_accessibility();
}

fn tabs() {
    use crate::comctrls::{PageControl, TabControl};
    set_class_accessible_items::<PageControl>(|p, app, out| {
        let active = p.active_page();
        // Items are numbered by the pages with a tab (what the action
        // selects from), not by the tabs scrolled into view.
        let tabbed = p.tabbed_pages(app);
        for (page, r) in p.tab_rects(app, app.metrics()) {
            let Some(i) = tabbed.iter().position(|t| *t == page) else {
                continue;
            };
            let name = app
                .control(page)
                .map(|c| super::strip_accelerator(c.ctl().caption()).0)
                .unwrap_or_default();
            let on = active == Some(page);
            let mut it = AccessibleItem::new(i as u32, R::PageTab, name)
                .with_bounds(r)
                .with_actions(AccessActions::CLICK)
                .selected(on);
            it.states.focused = on;
            out.push(it);
        }
    });
    set_class_accessible_action::<PageControl>(|p, app, item, a| {
        let i = item? as usize;
        if *a != AccessAction::Click {
            return Some(false);
        }
        // As a click on the tab: OnChanging may refuse, OnChange follows.
        let page = p.tabbed_pages(app).get(i).copied()?;
        Some(p.select_page(app, Some(page)))
    });
    set_class_accessible_items::<TabControl>(|t, app, out| {
        let font = app.effective_font(t.ctl.base.id());
        let rects = t.tab_rects(app.metrics(), &font);
        for i in 0..t.tabs().count() {
            let on = t.tab_index() == i as i32;
            let mut it = AccessibleItem::new(
                i as u32,
                R::PageTab,
                super::strip_accelerator(t.tabs().get(i).unwrap_or_default()).0,
            )
            .with_bounds(rects.get(i).copied().unwrap_or_default())
            .with_actions(AccessActions::CLICK)
            .selected(on);
            it.states.focused = on;
            out.push(it);
        }
    });
    set_class_accessible_action::<TabControl>(|t, _app, item, a| {
        let i = item? as i32;
        if *a != AccessAction::Click {
            return Some(false);
        }
        t.set_tab_index(i);
        Some(true)
    });
    #[cfg(feature = "tabbar")]
    {
        use crate::tabbar::{TabBar, TabSet};
        set_class_accessible_items::<TabBar>(|t, app, out| {
            let l = t.layout(app);
            for (i, tab) in t.tabs().iter().enumerate().filter(|(_, x)| x.visible) {
                let on = t.tab_index() == i as i32;
                let name = if tab.modified {
                    format!("{} (modified)", tab.caption)
                } else {
                    tab.caption.clone()
                };
                let mut it = AccessibleItem::new(i as u32, R::PageTab, name)
                    .with_bounds(l.tabs.get(i).copied().flatten().unwrap_or_default())
                    .with_actions(AccessActions::CLICK)
                    .selected(on);
                it.description = tab.hint.clone();
                it.states.focused = on;
                it.states.unavailable = !tab.enabled;
                out.push(it);
            }
        });
        set_class_accessible_action::<TabBar>(|t, app, item, a| {
            let i = item? as i32;
            Some(*a == AccessAction::Click && t.select_tab(app, i))
        });
        set_class_accessible_items::<TabSet>(|t, app, out| {
            let l = t.layout(app);
            for i in 0..t.tabs().count() {
                let on = t.tab_index() == i as i32;
                let mut it =
                    AccessibleItem::new(i as u32, R::PageTab, t.tabs().get(i).unwrap_or_default())
                        .with_bounds(l.tabs.get(i).copied().flatten().unwrap_or_default())
                        .with_actions(AccessActions::CLICK)
                        .selected(on);
                it.states.focused = on;
                out.push(it);
            }
        });
        set_class_accessible_action::<TabSet>(|t, app, item, a| {
            let i = item? as i32;
            Some(*a == AccessAction::Click && t.select_tab(app, i))
        });
    }
}

/// A grid cell's item key: the row in the high bits, the column in the low
/// 12 (`0xFFF`: the row itself).
fn cell_key(col: usize, row: usize) -> u32 {
    ((row.min(0xF_FFFF) as u32) << 12) | (col.min(0xFFE) as u32)
}
fn row_key(row: usize) -> u32 {
    ((row.min(0xF_FFFF) as u32) << 12) | 0xFFF
}

/// The rows of a grid in view (fixed rows first) with their cells.
fn grid_items<K: crate::grids::GridKind>(
    g: &crate::grids::CustomGrid<K>,
    text: impl Fn(usize, usize) -> String,
    out: &mut Vec<AccessibleItem>,
) where
    crate::grids::CustomGrid<K>: crate::controls::Control,
{
    let (cols, rows) = (g.col_count(), g.row_count());
    let fixed_rows = g.fixed_rows();
    let fixed_cols = g.fixed_cols();
    let first = g.top_row();
    let last = (first + g.visible_row_count() + 1).min(rows);
    let col_last = (g.left_col() + g.visible_col_count() + 1).min(cols);
    let sel = g.selection();
    let row_iter = (0..fixed_rows.min(rows)).chain(first.max(fixed_rows)..last);
    for r in row_iter.take(MAX_ITEMS) {
        let mut row = AccessibleItem::new(row_key(r), R::Row, String::new());
        let col_iter = (0..fixed_cols.min(cols)).chain(g.left_col().max(fixed_cols)..col_last);
        let mut names = Vec::new();
        for c in col_iter {
            let fixed = r < fixed_rows || c < fixed_cols;
            let role = if r < fixed_rows {
                R::ColumnHeader
            } else if c < fixed_cols {
                R::RowHeader
            } else {
                R::Cell
            };
            let t = text(c, r);
            if !t.is_empty() && names.len() < 4 {
                names.push(t.clone());
            }
            let mut cell =
                AccessibleItem::new(cell_key(c, r), role, t).with_bounds(g.cell_rect(c, r));
            if !fixed {
                cell.actions = AccessActions::CLICK | AccessActions::SCROLL_INTO_VIEW;
                cell.states.selected =
                    c >= sel.left && c <= sel.right && r >= sel.top && r <= sel.bottom;
                cell.states.focused = c == g.col() && r == g.row();
            }
            row.children.push(cell);
        }
        row.name = names.join(", ");
        out.push(row);
    }
}

/// The cell (column, row) of item `key` when `a` selects it.
fn cell_to_select<K: crate::grids::GridKind>(
    g: &crate::grids::CustomGrid<K>,
    key: u32,
    a: &AccessAction,
) -> Option<(usize, usize)>
where
    crate::grids::CustomGrid<K>: crate::controls::Control,
{
    let (row, col) = ((key >> 12) as usize, (key & 0xFFF) as usize);
    let selects = matches!(a, AccessAction::Click | AccessAction::ScrollIntoView);
    let cell = (g.fixed_cols()..g.col_count().min(0xFFF)).contains(&col)
        && (g.fixed_rows()..g.row_count()).contains(&row);
    (selects && cell).then_some((col, row))
}

fn grid_action<K: crate::grids::GridKind>(
    g: &mut crate::grids::CustomGrid<K>,
    item: Option<u32>,
    a: &AccessAction,
) -> Option<bool>
where
    crate::grids::CustomGrid<K>: crate::controls::Control,
{
    let Some((col, row)) = cell_to_select(g, item?, a) else {
        return Some(false);
    };
    g.set_selection(crate::grids::GridRect {
        left: col,
        top: row,
        right: col,
        bottom: row,
    });
    Some(true)
}

fn grids() {
    use crate::grids::{DrawGrid, StringGrid};
    set_class_accessible_items::<StringGrid>(|g, _app, out| {
        grid_items(g, |c, r| g.cell(c, r).to_string(), out)
    });
    set_class_accessible_action::<StringGrid>(|g, _app, item, a| grid_action(g, item, a));
    set_class_accessible_items::<DrawGrid>(|g, _app, out| grid_items(g, |_, _| String::new(), out));
    set_class_accessible_action::<DrawGrid>(|g, _app, item, a| grid_action(g, item, a));
    #[cfg(feature = "db")]
    {
        use crate::db::DBGrid;
        set_class_accessible_items::<DBGrid>(|g, _app, out| {
            // The first column only marks the current record with a sign.
            let text = |c: usize, r: usize| match c {
                0 => String::new(),
                _ => g.grid().cell(c, r).to_string(),
            };
            grid_items(g.grid(), text, out)
        });
        set_class_accessible_action::<DBGrid>(|g, app, item, a| {
            let cell = cell_to_select(g.grid(), item?, a);
            Some(cell.is_some_and(|(col, row)| g.select_cell(app, col, row)))
        });
    }
}

fn trees_and_lists() {
    use crate::comctrls::{ListView, NodeId, TreeView};
    set_class_accessible_items::<TreeView>(|t, app, out| {
        use crate::controls::ControlAccess;
        use crate::types::Rect;
        use std::collections::HashMap;
        // The rows in view: their node by hit testing each row's middle.
        let (w, h) = (t.ctl().width(), t.ctl().height());
        let rh = t.row_height(app.metrics()).max(1);
        let mut rows: Vec<(NodeId, Rect)> = Vec::new();
        let mut y = 0;
        while y < h {
            if let Some(n) = t.get_node_at(app, w / 2, y + rh / 2) {
                rows.push((n, Rect::new(0, y, w, (y + rh).min(h))));
            }
            y += rh;
        }
        let items = t.items();
        let parent = |n: NodeId| items.get(n).and_then(|n| n.parent());
        // Their ancestors above the view (all of them are the first row's),
        // then the selected node and its: the nodes told, by their parent.
        let mut above: Vec<(NodeId, Rect)> =
            std::iter::successors(rows.first().and_then(|r| parent(r.0)), |n| parent(*n))
                .map(|n| (n, Rect::default()))
                .collect();
        above.reverse();
        let mut bounds: HashMap<NodeId, Rect> = HashMap::new();
        let mut kids: HashMap<Option<NodeId>, Vec<NodeId>> = HashMap::new();
        for (n, r) in above.into_iter().chain(rows) {
            bounds.insert(n, r);
            kids.entry(parent(n)).or_default().push(n);
        }
        let mut next = t.selected();
        while let Some(n) = next.filter(|n| !bounds.contains_key(n)) {
            bounds.insert(n, Rect::default());
            next = parent(n);
            // Beside those in view it is before or after all of them.
            let siblings = kids.entry(next).or_default();
            let before = siblings
                .first()
                .is_some_and(|first| items.index(n) < items.index(*first));
            siblings.insert(if before { 0 } else { siblings.len() }, n);
        }
        fn add(
            t: &TreeView,
            bounds: &HashMap<NodeId, Rect>,
            kids: &HashMap<Option<NodeId>, Vec<NodeId>>,
            parent: Option<NodeId>,
            out: &mut Vec<AccessibleItem>,
        ) {
            for &id in kids.get(&parent).into_iter().flatten() {
                let Some(n) = t.items().get(id) else { continue };
                let selected = t.selected() == Some(id);
                let mut it = AccessibleItem::new(id as u32, R::OutlineItem, n.text.clone())
                    .selected(selected)
                    .with_bounds(bounds.get(&id).copied().unwrap_or_default());
                it.states.focused = selected;
                it.states.unavailable = !n.enabled;
                it.actions = AccessActions::CLICK | AccessActions::SCROLL_INTO_VIEW;
                if n.has_children() {
                    it.states.expanded = Some(n.expanded);
                    it.actions.insert(if n.expanded {
                        AccessActions::COLLAPSE
                    } else {
                        AccessActions::EXPAND
                    });
                }
                add(t, bounds, kids, Some(id), &mut it.children);
                out.push(it);
            }
        }
        add(t, &bounds, &kids, None, out);
    });
    set_class_accessible_action::<TreeView>(|t, app, item, a| {
        let node = item? as usize;
        t.items().get(node)?;
        match a {
            AccessAction::Click => t.select(app, Some(node)),
            AccessAction::Expand => t.set_expanded(app, node, true),
            AccessAction::Collapse => t.set_expanded(app, node, false),
            AccessAction::ScrollIntoView => {}
            _ => return Some(false),
        }
        Some(true)
    });
    set_class_accessible_items::<ListView>(|l, app, out| {
        let checks = l
            .get_prop("Checkboxes")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let multi = l.selected_indexes();
        let windowed = l.owner_data() || l.item_count() > MAX_ITEMS;
        let start = if windowed { l.top_index() } else { 0 };
        for i in start..l.item_count().min(start.saturating_add(MAX_ITEMS)) {
            let bounds = l.item_rect(app, i);
            if windowed && bounds.is_none() {
                break;
            }
            let Some(item) = l.item(app, i) else { continue };
            let selected = l.selected() == Some(i) || multi.contains(&i);
            let mut it = AccessibleItem::new(i as u32, R::ListItem, item.caption.clone())
                .with_bounds(bounds.unwrap_or_default())
                .with_actions(AccessActions::CLICK | AccessActions::SCROLL_INTO_VIEW)
                .selected(selected);
            it.states.focused = l.selected() == Some(i);
            if checks {
                it.states.checked = Some(item.checked);
            }
            if !item.sub_items.is_empty() {
                it.description = item.sub_items.join(", ");
            }
            out.push(it);
        }
    });
    set_class_accessible_action::<ListView>(|l, _app, item, a| {
        let i = item? as usize;
        if !matches!(a, AccessAction::Click | AccessAction::ScrollIntoView) || i >= l.item_count() {
            return Some(false);
        }
        l.set_selected(Some(i));
        Some(true)
    });
    use crate::checklst::CheckListBox;
    set_class_accessible_items::<CheckListBox>(|l, _app, out| {
        for i in 0..l.items().count().min(MAX_ITEMS) {
            let mut it = AccessibleItem::new(
                i as u32,
                R::CheckButton,
                l.items().get(i).unwrap_or_default(),
            )
            .with_actions(AccessActions::CLICK)
            .selected(l.selected(i));
            it.states.checked = Some(l.checked(i));
            it.states.focused = l.item_index() == i as i32;
            out.push(it);
        }
    });
    set_class_accessible_action::<CheckListBox>(|l, app, item, a| {
        let i = item? as usize;
        if *a != AccessAction::Click || i >= l.items().count() {
            return Some(false);
        }
        l.set_item_index(i as i32);
        l.toggle(app, i);
        Some(true)
    });
    #[cfg(feature = "log-view")]
    {
        use crate::logview::LogView;
        set_class_accessible_items::<LogView>(|l, _app, out| {
            let top = l.top_row().max(0);
            for row in top..(top + l.visible_rows() + 1).min(l.row_count()) {
                let Some(rec) = l.row_record(row) else {
                    continue;
                };
                let mut it = AccessibleItem::new(
                    row as u32,
                    R::ListItem,
                    format!("{:?}: {}", rec.level, rec.message),
                )
                .with_actions(AccessActions::CLICK)
                .selected(l.item_index() == row);
                it.description = rec.source.clone();
                it.states.focused = l.item_index() == row;
                out.push(it);
            }
        });
        set_class_accessible_action::<LogView>(|l, _app, item, a| {
            let row = item? as i32;
            if *a != AccessAction::Click {
                return Some(false);
            }
            l.set_item_index(row);
            Some(true)
        });
    }
}

fn others() {
    use crate::comctrls::StatusBar;
    set_class_accessible_items::<StatusBar>(|s, _app, out| {
        // The problems counter first: a button that opens the Problems pane.
        if s.problems().is_some() {
            out.push(
                AccessibleItem::new(
                    1000,
                    R::PushButton,
                    format!("Problems: {}", s.problems_text()),
                )
                .with_actions(AccessActions::CLICK),
            );
        }
        for (i, p) in s.panels().iter().enumerate() {
            out.push(AccessibleItem::new(i as u32, R::StaticText, p.text.clone()));
        }
    });
    set_class_accessible_action::<StatusBar>(|s, app, item, a| {
        if item != Some(1000) || *a != AccessAction::Click {
            return None;
        }
        let args = &mut crate::comctrls::PanelClickArgs {
            index: StatusBar::LEAD,
        };
        crate::fire!(s.on_panel_click, app, s, args);
        Some(true)
    });
    #[cfg(feature = "toggleswitch")]
    set_class_accessible_info::<crate::toggleswitch::ToggleSwitch>(|t, _app, info| {
        info.states.checked = Some(t.is_on());
        info.states.read_only = t.read_only;
        if info.name.is_empty() {
            info.name = if t.is_on() {
                t.state_captions().caption_on.clone()
            } else {
                t.state_captions().caption_off.clone()
            };
        }
    });
    #[cfg(feature = "numberbox")]
    set_class_accessible_info::<crate::numberbox::NumberBox>(|n, _app, info| {
        info.value = Some(n.text());
    });
    #[cfg(feature = "property-grid")]
    {
        use crate::propgrid::PropertyGrid;
        set_class_accessible_info::<PropertyGrid>(|g, _app, info| {
            info.role = R::Table;
            info.name = if g.events() {
                "Events".to_string()
            } else {
                "Properties".to_string()
            };
        });
        set_class_accessible_items::<PropertyGrid>(|g, app, out| {
            let selected = g.selected_row().map(|r| r.key());
            for (i, r) in g.rows().iter().enumerate().take(MAX_ITEMS) {
                let on = selected.as_deref() == Some(r.key().as_str());
                let mut it = AccessibleItem::new(
                    i as u32,
                    if r.kind.is_some() {
                        R::Row
                    } else {
                        R::Grouping
                    },
                    r.name.clone(),
                )
                .selected(on);
                if r.kind.is_some() {
                    let value = g.value_text(app, &r.key());
                    let mut d = vec![crate::propgrid::kind_label(r).to_string()];
                    if g.is_pinned(&r.name) && r.top && r.member.is_none() {
                        d.push("pinned as favorite".to_string());
                    }
                    if g.is_modified(app, &r.key()) {
                        d.push("modified".to_string());
                    }
                    if !r.description.is_empty() {
                        d.push(r.description.clone());
                    }
                    it.description = d.join(", ");
                    if r.kind == Some(crate::reflect::PropKind::Bool) {
                        it.states.checked = Some(value == "True");
                    }
                    if r.expandable {
                        it.states.expanded = Some(r.expanded);
                    }
                    it.value = Some(value);
                    it.actions = AccessActions::CLICK;
                } else {
                    it.description = format!("Category {}", r.value.trim_matches(['(', ')']));
                    it.states.expanded = Some(r.expanded);
                }
                it.states.focused = on;
                out.push(it);
            }
        });
    }
    #[cfg(feature = "code-editor-core")]
    set_class_accessible_info::<crate::extra::codeedit::CodeEdit>(|e, _app, info| {
        info.role = R::Text;
        info.states.multi_line = true;
        info.value = Some(cut(e.text()));
    });
    set_class_accessible_info::<crate::richedit::RichEdit>(|e, _app, info| {
        info.states.multi_line = true;
        info.value = Some(cut(e.text()));
    });
    #[cfg(feature = "terminal")]
    set_class_accessible_info::<crate::extra::terminal::Terminal>(|t, _app, info| {
        info.role = R::Text;
        info.states.multi_line = true;
        // What is typed goes to the program, not into the text.
        info.states.read_only = true;
        info.value = Some(t.last_text(MAX_TEXT));
        if info.name.is_empty() {
            info.name = match t.title() {
                "" => "Terminal".to_string(),
                title => title.to_string(),
            };
        }
    });
}
