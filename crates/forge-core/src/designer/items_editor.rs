//! The Items Editors of `TreeView` and `ListView` (Delphi's): the nodes of
//! a tree, or the rows of a list with their sub-items, edited in a dialog
//! and applied to the component on OK as one undo step.
//!
//! The editors work on a copy (a [`TreeModel`], a list of `ListItem`s)
//! taken from the component's `Items` lines, so Cancel only drops the copy.
//! Design-time only.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::comctrls::{ListItem, ListView, NodeId, TreeNodes, TreeView};
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::event::Event;
use ccl::extctrls::Panel;
use ccl::forms::Form;
use ccl::graphics::{Canvas, Image, PenStyle, fit_text};
use ccl::imglist::ImageList;
use ccl::messages::*;
use ccl::reflect::{Reflect, Value};
use ccl::stdctrls::{Button, CheckBox, CheckBoxState, Edit, Label};
use ccl::types::*;

use super::DesignSurface;

// ---------------------------------------------------------------------------
// The tree model
// ---------------------------------------------------------------------------

/// A node of the tree being edited: its level and what the `Items` line
/// format holds of it.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeItem {
    pub level: usize,
    pub text: String,
    pub image_index: i32,
    pub selected_index: i32,
    pub expanded: bool,
    /// `StateIndex` (-1: none).
    pub state_index: i32,
    /// The check state: 0 unchecked, 1 checked, 2 grayed.
    pub checked: i32,
    pub bold: bool,
    pub enabled: bool,
    /// `HasChildren` of a node without children (filled in `OnExpanding`).
    pub has_children: bool,
}

impl TreeItem {
    pub fn new(level: usize, text: impl Into<String>) -> Self {
        TreeItem {
            level,
            text: text.into(),
            image_index: -1,
            selected_index: -1,
            expanded: false,
            state_index: -1,
            checked: 0,
            bold: false,
            enabled: true,
            has_children: false,
        }
    }
}

/// Where a dragged node goes, relative to node `t`: before or after it (at
/// its level; after one with children is its first child), onto it (its
/// last child), or after everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeDrop {
    Before(usize),
    After(usize),
    Onto(usize),
    End,
}

/// A tree as its nodes depth first, each with its level (the shape of the
/// `Items` lines).  Every operation keeps the levels well formed (the first
/// node at 0, none deeper than one below the node above it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeModel {
    pub items: Vec<TreeItem>,
}

impl TreeModel {
    /// The nodes of TreeView `Items` lines.
    pub fn from_lines(lines: &[String]) -> Self {
        let mut nodes = TreeNodes::default();
        nodes.set_lines(lines);
        let items = nodes
            .iter_depth_first()
            .filter_map(|(id, level)| {
                nodes.get(id).map(|n| TreeItem {
                    level,
                    text: n.text.clone(),
                    image_index: n.image_index,
                    selected_index: n.selected_index,
                    expanded: n.expanded,
                    state_index: n.state_index,
                    checked: match n.check_state {
                        CheckBoxState::Unchecked => 0,
                        CheckBoxState::Checked => 1,
                        CheckBoxState::Grayed => 2,
                    },
                    bold: n.bold,
                    enabled: n.enabled,
                    has_children: n.lazy && n.children().is_empty(),
                })
            })
            .collect();
        TreeModel { items }
    }

    /// The `Items` lines (the TreeView's own format).
    pub fn to_lines(&self) -> Vec<String> {
        let mut nodes = TreeNodes::default();
        let mut stack: Vec<NodeId> = Vec::new();
        for it in &self.items {
            stack.truncate(it.level.min(stack.len()));
            let id = nodes.add(stack.last().copied(), clean(&it.text));
            if let Some(n) = nodes.get_mut(id) {
                n.image_index = it.image_index;
                n.selected_index = it.selected_index;
                n.expanded = it.expanded;
                n.state_index = it.state_index;
                n.check_state = match it.checked {
                    1 => CheckBoxState::Checked,
                    2 => CheckBoxState::Grayed,
                    _ => CheckBoxState::Unchecked,
                };
                n.bold = it.bold;
                n.enabled = it.enabled;
                n.lazy = it.has_children;
            }
            stack.push(id);
        }
        nodes.to_lines()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// One past the last node of `i`'s subtree.
    pub fn subtree_end(&self, i: usize) -> usize {
        let l = self.items[i].level;
        (i + 1..self.items.len())
            .find(|&j| self.items[j].level <= l)
            .unwrap_or(self.items.len())
    }

    pub fn has_children(&self, i: usize) -> bool {
        self.items
            .get(i + 1)
            .is_some_and(|n| n.level > self.items[i].level)
    }

    pub fn parent(&self, i: usize) -> Option<usize> {
        let l = self.items[i].level;
        (0..i).rev().find(|&j| self.items[j].level < l)
    }

    pub fn prev_sibling(&self, i: usize) -> Option<usize> {
        let l = self.items[i].level;
        for j in (0..i).rev() {
            match self.items[j].level.cmp(&l) {
                std::cmp::Ordering::Less => return None,
                std::cmp::Ordering::Equal => return Some(j),
                std::cmp::Ordering::Greater => {}
            }
        }
        None
    }

    pub fn next_sibling(&self, i: usize) -> Option<usize> {
        let e = self.subtree_end(i);
        (e < self.items.len() && self.items[e].level == self.items[i].level).then_some(e)
    }

    /// New Item: a sibling after `after` (and its subtree), or a root node
    /// at the end.  Returns its index.
    pub fn add_item(&mut self, after: Option<usize>, text: &str) -> usize {
        match after.filter(|i| *i < self.items.len()) {
            Some(i) => {
                let at = self.subtree_end(i);
                self.items
                    .insert(at, TreeItem::new(self.items[i].level, text));
                at
            }
            None => {
                self.items.push(TreeItem::new(0, text));
                self.items.len() - 1
            }
        }
    }

    /// New Subitem: the last child of `of`.
    pub fn add_child(&mut self, of: usize, text: &str) -> usize {
        let at = self.subtree_end(of);
        self.items
            .insert(at, TreeItem::new(self.items[of].level + 1, text));
        at
    }

    /// Deletes `i` and its subtree; the node now in its place (or the last)
    /// is what to select.
    pub fn delete(&mut self, i: usize) -> Option<usize> {
        if i >= self.items.len() {
            return None;
        }
        let e = self.subtree_end(i);
        self.items.drain(i..e);
        (!self.items.is_empty()).then(|| i.min(self.items.len() - 1))
    }

    /// Moves `from` with its subtree to index `at` (counted before the
    /// move) at `level`.  `None` (and no change) where it cannot go: into
    /// itself, too deep, adopting the node after it, or where it is.
    pub fn move_to(&mut self, from: usize, at: usize, level: usize) -> Option<usize> {
        if from >= self.items.len() || at > self.items.len() {
            return None;
        }
        let end = self.subtree_end(from);
        if at > from && at < end {
            return None;
        }
        let mut rest = self.items.clone();
        let mut block: Vec<TreeItem> = rest.drain(from..end).collect();
        let at = if at >= end { at - (end - from) } else { at };
        let max = if at == 0 { 0 } else { rest[at - 1].level + 1 };
        if level > max || rest.get(at).is_some_and(|n| n.level > level) {
            return None;
        }
        let base = block[0].level;
        for it in &mut block {
            it.level = it.level - base + level;
        }
        rest.splice(at..at, block);
        if rest == self.items {
            return None;
        }
        self.items = rest;
        Some(at)
    }

    /// Up: before its previous sibling.
    pub fn move_up(&mut self, i: usize) -> Option<usize> {
        let p = self.prev_sibling(i)?;
        self.move_to(i, p, self.items[i].level)
    }

    /// Down: after its next sibling.
    pub fn move_down(&mut self, i: usize) -> Option<usize> {
        let n = self.next_sibling(i)?;
        self.move_to(i, self.subtree_end(n), self.items[i].level)
    }

    /// Indent: the last child of its previous sibling.
    pub fn indent(&mut self, i: usize) -> Option<usize> {
        self.prev_sibling(i)?;
        self.move_to(i, i, self.items[i].level + 1)
    }

    /// Outdent: after its parent, at the parent's level.
    pub fn outdent(&mut self, i: usize) -> Option<usize> {
        let q = self.parent(i)?;
        self.move_to(i, self.subtree_end(q), self.items[q].level)
    }

    /// The nodes shown: those whose parents are all expanded, in order.
    pub fn shown(&self) -> Vec<usize> {
        let mut out = Vec::new();
        // The level from which nodes are hidden (under a collapsed node).
        let mut hide: Option<usize> = None;
        for (i, it) in self.items.iter().enumerate() {
            if hide.is_some_and(|l| it.level > l) {
                continue;
            }
            hide = (!it.expanded).then_some(it.level);
            out.push(i);
        }
        out
    }

    /// Expands the parents of `i`, so that it is shown.
    pub fn reveal(&mut self, i: usize) {
        let mut at = i.min(self.items.len());
        while let Some(p) = (at < self.items.len()).then(|| self.parent(at)).flatten() {
            self.items[p].expanded = true;
            at = p;
        }
    }

    /// The `(index, level)` of [`TreeModel::move_to`] for a drop.  After an
    /// expanded node with children is its first child; after a collapsed
    /// one, after its subtree.
    pub fn drop_place(&self, d: TreeDrop) -> (usize, usize) {
        match d {
            TreeDrop::Before(t) => (t, self.items[t].level),
            TreeDrop::After(t) if self.has_children(t) && self.items[t].expanded => {
                (t + 1, self.items[t].level + 1)
            }
            TreeDrop::After(t) => (self.subtree_end(t), self.items[t].level),
            TreeDrop::Onto(t) => (self.subtree_end(t), self.items[t].level + 1),
            TreeDrop::End => (self.items.len(), 0),
        }
    }

    /// Where node `from` goes when dropped at row `at` (fractional) of the
    /// rows [`TreeModel::shown`]: the top part of a row is before it, the
    /// bottom after it, the middle onto it; below the last row, the end.
    /// `None` where it cannot go.
    pub fn drop_target(&self, from: usize, at: f32) -> Option<TreeDrop> {
        if from >= self.items.len() {
            return None;
        }
        let rows = self.shown();
        let d = if at >= rows.len() as f32 {
            TreeDrop::End
        } else {
            let r = at.max(0.0) as usize;
            let (i, frac) = (rows[r], at - r as f32);
            if frac < 0.3 {
                TreeDrop::Before(i)
            } else if frac > 0.7 {
                TreeDrop::After(i)
            } else {
                TreeDrop::Onto(i)
            }
        };
        let (a, l) = self.drop_place(d);
        let mut probe = self.clone();
        probe.move_to(from, a, l).map(|_| d)
    }

    /// Moves `from` to drop place `d`; its new index.
    pub fn drop_at(&mut self, from: usize, d: TreeDrop) -> Option<usize> {
        let (a, l) = self.drop_place(d);
        self.move_to(from, a, l)
    }
}

/// Text fit for an `Items` line: no tabs, line breaks or attribute marks.
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

// ---------------------------------------------------------------------------
// The list model
// ---------------------------------------------------------------------------

/// The items of ListView `Items` lines (the ListView's own format).
pub fn list_items_from_lines(lines: &[String]) -> Vec<ListItem> {
    let mut lv = ListView::default();
    let _ = lv.set_prop("Items", Value::List(lines.to_vec()));
    lv.items().to_vec()
}

/// The `Items` lines of `items`.
pub fn list_items_to_lines(items: &[ListItem]) -> Vec<String> {
    let mut lv = ListView::default();
    for it in items {
        let mut it = it.clone();
        it.caption = clean(&it.caption);
        it.sub_items = it.sub_items.iter().map(|s| clean(s)).collect();
        // Trailing empty sub-items say nothing.
        while it.sub_items.last().is_some_and(|s| s.is_empty()) {
            it.sub_items.pop();
        }
        lv.add_item(it);
    }
    lv.get_prop("Items")
        .and_then(|v| v.as_list())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Opening the editors
// ---------------------------------------------------------------------------

/// Whether `id` has an Items Editor (a TreeView or a ListView).
pub fn handles(app: &App, id: ComponentId) -> bool {
    app.get::<TreeView>(id).is_some() || app.get::<ListView>(id).is_some()
}

fn images_of(app: &App, il: Option<ComponentId>) -> Vec<Image> {
    il.and_then(|il| app.get::<ImageList>(il))
        .map(|l| {
            (0..l.count() as i32)
                .filter_map(|i| l.get(i).cloned())
                .collect()
        })
        .unwrap_or_default()
}

/// Opens the Items Editor of `target` (a TreeView or ListView) and, on OK,
/// sets its `Items` through the designer `surface` as one undo step.
/// Whether anything changed.
pub fn edit_items(
    app: &mut App,
    surface: ComponentId,
    target: ComponentId,
) -> Result<bool, String> {
    let name = app
        .get_dyn(target)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let lines = app
        .get_dyn(target)
        .and_then(|c| c.get_prop("Items"))
        .and_then(|v| v.as_list())
        .unwrap_or_default();
    let new = if let Some(tv) = app.get::<TreeView>(target) {
        let images = images_of(app, tv.images);
        let states = images_of(
            app,
            app.get_dyn(target)
                .and_then(|c| c.get_prop("StateImages"))
                .and_then(|v| if let Value::Ref(r) = v { r } else { None }),
        );
        tree_items_dialog_with_states(
            app,
            &format!("TreeView Items Editor - {name}"),
            TreeModel::from_lines(&lines),
            images,
            states,
        )
        .map(|m| m.to_lines())
    } else if let Some(lv) = app.get::<ListView>(target) {
        let columns: Vec<(String, i32)> = lv
            .columns()
            .iter()
            .map(|c| (c.caption.clone(), c.width))
            .collect();
        let checkboxes = lv.checkboxes();
        let images = images_of(app, lv.small_images());
        list_items_dialog(
            app,
            &format!("ListView Items Editor - {name}"),
            columns,
            list_items_from_lines(&lines),
            images,
            checkboxes,
        )
        .map(|v| list_items_to_lines(&v))
    } else {
        return Ok(false);
    };
    match new {
        Some(new) => apply_items(app, surface, target, new),
        None => Ok(false),
    }
}

/// Sets the `Items` lines of `target` through the designer `surface`, as
/// one undo step; nothing when they are the same.  Whether they changed.
pub fn apply_items(
    app: &mut App,
    surface: ComponentId,
    target: ComponentId,
    lines: Vec<String>,
) -> Result<bool, String> {
    let now = app
        .get_dyn(target)
        .and_then(|c| c.get_prop("Items"))
        .and_then(|v| v.as_list())
        .unwrap_or_default();
    if now == lines {
        return Ok(false);
    }
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property_value(app, target, "Items", Value::List(lines))
    })
    .unwrap_or(Ok(()))?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// The tree control
// ---------------------------------------------------------------------------

/// `OnSelect`, `OnChange` (the nodes changed; `index` is the selection)
/// and `OnRename` (`rect`: where the text is, for an editor over it).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemArgs {
    pub index: Option<usize>,
    pub column: usize,
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Pending { row: usize, start: Point },
    Moving { row: usize, over: Option<TreeDrop> },
}

/// The nodes being edited, drawn as the TreeView shows them (picture,
/// text, indented by level; a node's children shown while it is
/// `Expanded`, its expand box or Left/Right closing and opening it).
/// Nodes are dragged to move them; Ctrl+arrow keys move, indent and
/// outdent; Ins adds, Del deletes, F2 renames.
pub struct ItemsTree {
    pub(crate) ctl: ControlBase,
    model: TreeModel,
    images: Vec<Image>,
    selected: Option<usize>,
    hover: Option<usize>,
    top: usize,
    drag: Option<Drag>,
    /// The last click was on an expand box (its double click renames
    /// nothing).
    box_click: bool,
    pub row_height: i32,
    pub on_select: Event<ItemArgs>,
    pub on_change: Event<ItemArgs>,
    pub on_rename: Event<ItemArgs>,
}

impl std::fmt::Debug for ItemsTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ItemsTree({} nodes)", self.model.len())
    }
}

impl Default for ItemsTree {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 300);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ItemsTree {
            ctl,
            model: TreeModel::default(),
            images: Vec::new(),
            selected: None,
            hover: None,
            top: 0,
            drag: None,
            box_click: false,
            row_height: 22,
            on_select: Event::new(),
            on_change: Event::new(),
            on_rename: Event::new(),
        }
    }
}

/// Tree commands, for the dialog's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeCommand {
    NewItem,
    NewSubitem,
    Delete,
    Up,
    Down,
    Indent,
    Outdent,
}

const LEVEL_W: i32 = 18;

impl ItemsTree {
    pub fn model(&self) -> &TreeModel {
        &self.model
    }

    pub fn set_model(&mut self, model: TreeModel, images: Vec<Image>) {
        self.selected = if model.is_empty() { None } else { Some(0) };
        self.model = model;
        self.images = images;
        self.top = 0;
        self.ctl.invalidate();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_item(&self) -> Option<&TreeItem> {
        self.selected.and_then(|i| self.model.items.get(i))
    }

    /// Changes the selected node (from the property fields).
    pub fn update_selected(&mut self, f: impl FnOnce(&mut TreeItem)) {
        if let Some(it) = self.selected.and_then(|i| self.model.items.get_mut(i)) {
            f(it);
            self.ctl.invalidate();
        }
    }

    fn visible_rows(&self) -> usize {
        ((self.ctl.height() - 4) / self.row_height).max(1) as usize
    }

    /// The row node `i` is shown in.
    fn row_of(&self, i: usize) -> Option<usize> {
        self.model.shown().iter().position(|k| *k == i)
    }

    fn scroll_to_selected(&mut self) {
        let Some(s) = self.selected.and_then(|i| self.row_of(i)) else {
            return;
        };
        let n = self.visible_rows();
        if s < self.top {
            self.top = s;
        } else if s >= self.top + n {
            self.top = s + 1 - n;
        }
    }

    /// The node shown at `y`.
    fn row_at(&self, y: i32) -> Option<usize> {
        let r = self.top + (y.max(0) / self.row_height) as usize;
        if y < 0 {
            None
        } else {
            self.model.shown().get(r).copied()
        }
    }

    fn picture_w(&self) -> i32 {
        if self.images.is_empty() {
            0
        } else {
            (self.row_height - 4).max(16) + 4
        }
    }

    /// Where a node of `level` starts: after its level's expand box column.
    fn node_left(level: usize) -> i32 {
        8 + (level as i32 + 1) * LEVEL_W
    }

    /// The expand box of a node of `level` in the row at `y`.
    fn expand_box(level: usize, y: i32, rh: i32) -> Rect {
        let (cx, cy) = (8 + level as i32 * LEVEL_W + 6, y + rh / 2);
        Rect::new(cx - 4, cy - 4, cx + 5, cy + 5)
    }

    fn text_left(&self, level: usize) -> i32 {
        Self::node_left(level) + self.picture_w()
    }

    /// Where the text of node `i` is (for an editor over it).
    pub fn text_rect(&self, i: usize) -> Rect {
        let level = self.model.items.get(i).map_or(0, |it| it.level);
        let y = (self.row_of(i).unwrap_or(i) as i32 - self.top as i32) * self.row_height;
        let x = self.text_left(level);
        Rect::new(
            x - 3,
            y + 1,
            (self.ctl.width() - 4).max(x + 80),
            y + self.row_height - 1,
        )
    }

    /// Expands (`Some(true)`), collapses or toggles (`None`) node `i`.  A
    /// selection it hides goes to `i`.
    pub fn set_expanded(&mut self, app: &mut App, i: usize, expand: Option<bool>) {
        if !self.model.has_children(i) {
            return;
        }
        let v = expand.unwrap_or(!self.model.items[i].expanded);
        if self.model.items[i].expanded == v {
            return;
        }
        self.model.items[i].expanded = v;
        let sel = self.selected.map(|s| {
            if !v && s > i && s < self.model.subtree_end(i) {
                i
            } else {
                s
            }
        });
        self.changed(app, sel);
    }

    pub fn select(&mut self, app: &mut App, i: Option<usize>) {
        let i = i.filter(|i| *i < self.model.len());
        if self.selected == i {
            return;
        }
        self.selected = i;
        self.scroll_to_selected();
        self.ctl.invalidate();
        let mut a = ItemArgs {
            index: i,
            column: 0,
            rect: Rect::default(),
        };
        ccl::fire!(self.on_select, app, self, &mut a);
    }

    /// The nodes changed: `sel` is selected (and shown).
    fn changed(&mut self, app: &mut App, sel: Option<usize>) {
        self.selected = sel.filter(|i| *i < self.model.len());
        if let Some(s) = self.selected {
            self.model.reveal(s);
        }
        let max = self.model.shown().len().saturating_sub(1);
        self.top = self.top.min(max);
        self.scroll_to_selected();
        self.ctl.invalidate();
        let mut a = ItemArgs {
            index: self.selected,
            column: 0,
            rect: Rect::default(),
        };
        ccl::fire!(self.on_change, app, self, &mut a);
    }

    /// Runs a command on the selected node.
    pub fn command(&mut self, app: &mut App, cmd: TreeCommand) {
        let cur = self.selected;
        let m = &mut self.model;
        let sel = match (cmd, cur) {
            (TreeCommand::NewItem, _) => Some(m.add_item(cur, "")),
            (TreeCommand::NewSubitem, Some(i)) => Some(m.add_child(i, "")),
            (TreeCommand::NewSubitem, None) => Some(m.add_item(None, "")),
            (TreeCommand::Delete, Some(i)) => match m.delete(i) {
                s @ Some(_) => s,
                None => {
                    self.changed(app, None);
                    return;
                }
            },
            (TreeCommand::Up, Some(i)) => m.move_up(i),
            (TreeCommand::Down, Some(i)) => m.move_down(i),
            (TreeCommand::Indent, Some(i)) => m.indent(i),
            (TreeCommand::Outdent, Some(i)) => m.outdent(i),
            _ => None,
        };
        if let Some(s) = sel {
            self.changed(app, Some(s));
            if matches!(cmd, TreeCommand::NewItem | TreeCommand::NewSubitem) {
                self.begin_rename(app, s);
            }
        }
    }

    /// Asks for the text of row `i` to be edited in place.
    pub fn begin_rename(&mut self, app: &mut App, i: usize) {
        if i >= self.model.len() {
            return;
        }
        let mut a = ItemArgs {
            index: Some(i),
            column: 0,
            rect: self.text_rect(i),
        };
        ccl::fire!(self.on_rename, app, self, &mut a);
    }

    /// Sets the text of node `i` (the in-place editor's result).
    pub fn set_text(&mut self, app: &mut App, i: usize, text: &str) {
        if let Some(it) = self.model.items.get_mut(i)
            && it.text != text
        {
            it.text = clean(text);
            self.changed(app, Some(i));
        }
    }
}

ccl::impl_component!(ItemsTree, class = "ItemsTree", control = ctl);

impl Component for ItemsTree {}

impl Control for ItemsTree {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::RETURN
                | VirtualKey::DELETE
                | VirtualKey::INSERT
                | VirtualKey(0x71)
        )
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        self.box_click = false;
        let Some(i) = self.row_at(args.y) else { return };
        // The expand box (its whole column) opens or closes the node.
        let level = self.model.items[i].level as i32;
        let col = 8 + level * LEVEL_W;
        if self.model.has_children(i) && args.x >= col && args.x < col + LEVEL_W {
            self.box_click = true;
            self.set_expanded(app, i, None);
            return;
        }
        self.select(app, Some(i));
        if args.button == MouseButton::Left {
            self.drag = Some(Drag::Pending {
                row: i,
                start: Point::new(args.x, args.y),
            });
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let hover = self.row_at(args.y);
        if hover != self.hover {
            self.hover = hover;
            self.ctl.invalidate();
        }
        let from = match self.drag {
            Some(Drag::Pending { row, start })
                if (args.x - start.x).abs() + (args.y - start.y).abs() > 4 =>
            {
                row
            }
            Some(Drag::Moving { row, .. }) => row,
            _ => return,
        };
        if args.y < 4 && self.top > 0 {
            self.top -= 1;
        } else if args.y > self.ctl.height() - 8
            && self.top + self.visible_rows() < self.model.shown().len()
        {
            self.top += 1;
        }
        let at = self.top as f32 + args.y.max(0) as f32 / self.row_height as f32;
        let over = self.model.drop_target(from, at);
        self.drag = Some(Drag::Moving { row: from, over });
        self.ctl.invalidate();
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(Drag::Moving { row, over: Some(d) }) = self.drag.take()
            && let Some(s) = self.model.drop_at(row, d)
        {
            self.changed(app, Some(s));
        }
        self.drag = None;
        self.ctl.invalidate();
    }

    fn mouse_leave(&mut self, _app: &mut App) {
        self.hover = None;
        self.ctl.invalidate();
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max = self.model.shown().len().saturating_sub(self.visible_rows());
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.drag = None;
        if self.box_click {
            return;
        }
        match self.selected {
            Some(i) => self.begin_rename(app, i),
            None => self.command(app, TreeCommand::NewItem),
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let cur = self.selected.unwrap_or(0);
        // Up and down go through the rows shown.
        let rows = self.model.shown();
        let r = self
            .selected
            .and_then(|i| rows.iter().position(|k| *k == i))
            .unwrap_or(0);
        let open = self
            .selected
            .is_some_and(|i| self.model.has_children(i) && self.model.items[i].expanded);
        let closed = self
            .selected
            .is_some_and(|i| self.model.has_children(i) && !self.model.items[i].expanded);
        match key {
            VirtualKey::UP if ctrl => self.command(app, TreeCommand::Up),
            VirtualKey::DOWN if ctrl => self.command(app, TreeCommand::Down),
            VirtualKey::RIGHT if ctrl => self.command(app, TreeCommand::Indent),
            VirtualKey::LEFT if ctrl => self.command(app, TreeCommand::Outdent),
            VirtualKey::UP => self.select(app, rows.get(r.saturating_sub(1)).copied()),
            VirtualKey::DOWN => self.select(
                app,
                rows.get((r + 1).min(rows.len().saturating_sub(1))).copied(),
            ),
            // Left: collapses, or goes to the parent; Right: expands, or
            // goes to the first child.
            VirtualKey::LEFT if open => self.set_expanded(app, cur, Some(false)),
            VirtualKey::LEFT => {
                let p = self.selected.and_then(|i| self.model.parent(i));
                if p.is_some() {
                    self.select(app, p);
                }
            }
            VirtualKey::RIGHT if closed => self.set_expanded(app, cur, Some(true)),
            VirtualKey::RIGHT => {
                if open {
                    self.select(app, Some(cur + 1));
                }
            }
            VirtualKey::HOME => self.select(app, rows.first().copied()),
            VirtualKey::END => self.select(app, rows.last().copied()),
            VirtualKey::RETURN | VirtualKey(0x71) => self.begin_rename(app, cur),
            VirtualKey::INSERT if ctrl => self.command(app, TreeCommand::NewSubitem),
            VirtualKey::INSERT => self.command(app, TreeCommand::NewItem),
            VirtualKey::DELETE => self.command(app, TreeCommand::Delete),
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), Color::WINDOW);
        let rh = self.row_height;
        let font = &info.font;
        let dim = ccl::styles::adapt(Color::Rgb(150, 150, 150));
        let (moving, over) = match self.drag {
            Some(Drag::Moving { row, over }) => (Some(row), over),
            _ => (None, None),
        };
        if self.model.is_empty() {
            c.text_rect(
                Rect::new(10, 6, w - 6, 6 + rh),
                "No items: New Item (Ins) adds one.",
                font,
                dim,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        let accent = ccl::styles::adapt(Color::Rgb(0, 120, 215));
        let rows = self.model.shown();
        for (r, &k) in rows.iter().enumerate().skip(self.top) {
            let it = &self.model.items[k];
            let y = (r - self.top) as i32 * rh;
            if y > h {
                break;
            }
            let indent = Self::node_left(it.level);
            // Each level's guide line, the elbow to the node, and its
            // expand box when it has children.
            for d in 0..it.level {
                let x = 8 + d as i32 * LEVEL_W + 6;
                c.line(
                    Point::new(x, y),
                    Point::new(x, y + rh),
                    ccl::styles::adapt(Color::Rgb(225, 225, 225)),
                    PenStyle::Solid,
                );
            }
            let bx = Self::expand_box(it.level, y, rh);
            if it.level > 0 {
                let x = 8 + (it.level as i32 - 1) * LEVEL_W + 6;
                c.line(
                    Point::new(x, y + rh / 2),
                    Point::new(indent - 2, y + rh / 2),
                    ccl::styles::adapt(Color::Rgb(210, 210, 210)),
                    PenStyle::Solid,
                );
            }
            if self.model.has_children(k) {
                c.fill_rect(bx, Color::WINDOW);
                c.frame_rect(bx, ccl::styles::adapt(Color::Rgb(140, 140, 140)));
                let (cx, cy) = (bx.left + 4, bx.top + 4);
                c.line(
                    Point::new(cx - 2, cy),
                    Point::new(cx + 3, cy),
                    ccl::styles::adapt(Color::Rgb(60, 60, 60)),
                    PenStyle::Solid,
                );
                if !it.expanded {
                    c.line(
                        Point::new(cx, cy - 2),
                        Point::new(cx, cy + 3),
                        ccl::styles::adapt(Color::Rgb(60, 60, 60)),
                        PenStyle::Solid,
                    );
                }
            }
            let tx = self.text_left(it.level);
            let selected = self.selected == Some(k);
            let tw = c.text_width(
                if it.text.is_empty() {
                    "(empty)"
                } else {
                    &it.text
                },
                font,
            );
            let hl = Rect::new(indent - 2, y + 1, (tx + tw + 6).min(w - 2), y + rh - 1);
            if selected {
                c.fill_rect(
                    hl,
                    if self.ctl.focused() {
                        ccl::styles::adapt(Color::Rgb(204, 228, 247))
                    } else {
                        ccl::styles::adapt(Color::Rgb(229, 229, 229))
                    },
                );
                c.frame_rect(hl, ccl::styles::adapt(Color::Rgb(153, 209, 255)));
            } else if self.hover == Some(k) && moving.is_none() {
                c.fill_rect(hl, ccl::styles::adapt(Color::Rgb(229, 243, 255)));
            }
            // The picture: SelectedIndex's when it is the selected node.
            let idx = if selected && it.selected_index >= 0 {
                it.selected_index
            } else {
                it.image_index
            };
            if let Some(img) = (idx >= 0).then(|| self.images.get(idx as usize)).flatten() {
                let side = (rh - 4).max(1);
                let img = if img.width > side || img.height > side {
                    img.scaled(side, side)
                } else {
                    img.clone()
                };
                c.draw_image(
                    Point::new(
                        indent + (self.picture_w() - img.width) / 2,
                        y + (rh - img.height) / 2,
                    ),
                    &img,
                );
            }
            let fg = if moving == Some(k) {
                dim
            } else {
                Color::WINDOW_TEXT
            };
            let text = if it.text.is_empty() {
                "(empty)".to_string()
            } else {
                fit_text(c, &it.text, (w - tx - 6).max(0), font)
            };
            c.text_rect(
                Rect::new(tx, y, w - 4, y + rh),
                &text,
                font,
                if it.text.is_empty() { dim } else { fg },
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            // Where the dragged node would land.
            let mark = |c: &mut dyn Canvas, ly: i32, level: usize| {
                let lx = Self::node_left(level);
                c.fill_rect(Rect::new(lx, ly - 1, w - 4, ly + 1), accent);
                c.fill_rect(Rect::new(lx, ly - 3, lx + 2, ly + 3), accent);
            };
            match over {
                Some(TreeDrop::Before(t)) if t == k => mark(c, y, it.level),
                Some(TreeDrop::After(t)) if t == k => {
                    mark(c, y + rh - 1, self.model.drop_place(TreeDrop::After(t)).1)
                }
                Some(TreeDrop::End) if r + 1 == rows.len() => mark(c, y + rh - 1, 0),
                Some(TreeDrop::Onto(t)) if t == k => {
                    c.frame_rect(Rect::new(indent - 3, y, w - 1, y + rh), accent);
                    c.frame_rect(Rect::new(indent - 2, y + 1, w - 2, y + rh - 1), accent);
                }
                _ => {}
            }
        }
        c.frame_rect(
            Rect::new(0, 0, w, h),
            ccl::styles::adapt(Color::Rgb(160, 160, 160)),
        );
    }
}

ccl::published! { impl ItemsTree { @base ctl; } }

// ---------------------------------------------------------------------------
// The list control
// ---------------------------------------------------------------------------

/// The rows being edited, drawn as the ListView's report: a header with the
/// column captions, then each item's caption (check box, picture) and
/// sub-items.  Click a cell to select it; F2, Enter or a double click edit
/// it in place; Space checks; dragging a row or Ctrl+Up/Down moves it; Ins
/// adds, Del deletes.
pub struct ItemsGrid {
    pub(crate) ctl: ControlBase,
    columns: Vec<(String, i32)>,
    items: Vec<ListItem>,
    images: Vec<Image>,
    checkboxes: bool,
    selected: Option<usize>,
    column: usize,
    top: usize,
    drag: Option<ListDrag>,
    pub row_height: i32,
    pub on_select: Event<ItemArgs>,
    pub on_change: Event<ItemArgs>,
    pub on_rename: Event<ItemArgs>,
}

/// A row of the list being dragged: pending until the mouse moves, then
/// over the gap `gap` (0: before the first row).
#[derive(Clone, Copy, Debug, PartialEq)]
enum ListDrag {
    Pending { row: usize, start: Point },
    Moving { row: usize, gap: usize },
}

/// Where row `from` of `n` goes when dropped at row `at` (fractional): its
/// index once it has left its place, `None` where it is.
pub fn list_drop_index(n: usize, from: usize, at: f32) -> Option<usize> {
    let gap = list_drop_gap(n, at);
    let to = if gap > from { gap - 1 } else { gap };
    (from < n && to != from).then_some(to)
}

/// The gap between rows nearest `at` (fractional rows): 0 before the
/// first, `n` after the last.
fn list_drop_gap(n: usize, at: f32) -> usize {
    (at.max(0.0).round() as usize).min(n)
}

impl std::fmt::Debug for ItemsGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ItemsGrid({} items)", self.items.len())
    }
}

impl Default for ItemsGrid {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 300);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ItemsGrid {
            ctl,
            columns: Vec::new(),
            items: Vec::new(),
            images: Vec::new(),
            checkboxes: false,
            selected: None,
            column: 0,
            top: 0,
            drag: None,
            row_height: 22,
            on_select: Event::new(),
            on_change: Event::new(),
            on_rename: Event::new(),
        }
    }
}

/// List commands, for the dialog's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListCommand {
    NewItem,
    Delete,
    Up,
    Down,
}

impl ItemsGrid {
    /// Shows `items` under `columns` (`(caption, width)`; a column per
    /// sub-item beyond them is added).
    pub fn set_items(
        &mut self,
        columns: Vec<(String, i32)>,
        items: Vec<ListItem>,
        images: Vec<Image>,
        checkboxes: bool,
    ) {
        let mut columns = columns;
        if columns.is_empty() {
            columns.push(("Caption".to_string(), 160));
        }
        let need = items
            .iter()
            .map(|i| i.sub_items.len() + 1)
            .max()
            .unwrap_or(1);
        while columns.len() < need {
            columns.push((format!("SubItem {}", columns.len()), 100));
        }
        for c in &mut columns {
            c.1 = c.1.max(40);
        }
        self.columns = columns;
        self.selected = if items.is_empty() { None } else { Some(0) };
        self.items = items;
        self.images = images;
        self.checkboxes = checkboxes;
        self.column = 0;
        self.top = 0;
        self.ctl.invalidate();
    }

    pub fn items(&self) -> &[ListItem] {
        &self.items
    }

    pub fn columns(&self) -> &[(String, i32)] {
        &self.columns
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_item(&self) -> Option<&ListItem> {
        self.selected.and_then(|i| self.items.get(i))
    }

    pub fn update_selected(&mut self, f: impl FnOnce(&mut ListItem)) {
        if let Some(it) = self.selected.and_then(|i| self.items.get_mut(i)) {
            f(it);
            self.ctl.invalidate();
        }
    }

    fn header_h(&self) -> i32 {
        self.row_height + 2
    }

    fn visible_rows(&self) -> usize {
        ((self.ctl.height() - self.header_h() - 4) / self.row_height).max(1) as usize
    }

    fn scroll_to_selected(&mut self) {
        let Some(s) = self.selected else { return };
        let n = self.visible_rows();
        if s < self.top {
            self.top = s;
        } else if s >= self.top + n {
            self.top = s + 1 - n;
        }
    }

    /// The left edge of each column, then the end.
    fn column_lefts(&self) -> Vec<i32> {
        let mut x = 1;
        let mut out = vec![x];
        for (k, c) in self.columns.iter().enumerate() {
            x += if k + 1 == self.columns.len() {
                c.1.max(self.ctl.width() - 2 - x)
            } else {
                c.1
            };
            out.push(x);
        }
        out
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let y = y - self.header_h();
        let i = self.top + (y.max(0) / self.row_height) as usize;
        (y >= 0 && i < self.items.len()).then_some(i)
    }

    fn check_w(&self) -> i32 {
        if self.checkboxes { 20 } else { 0 }
    }

    fn picture_w(&self) -> i32 {
        if self.images.is_empty() {
            0
        } else {
            (self.row_height - 4).max(16) + 4
        }
    }

    /// Where cell (`row`, `col`)'s text is (for an editor over it).
    pub fn cell_rect(&self, row: usize, col: usize) -> Rect {
        let lefts = self.column_lefts();
        let y = self.header_h() + (row as i32 - self.top as i32) * self.row_height;
        let col = col.min(self.columns.len() - 1);
        let x = lefts[col]
            + if col == 0 {
                self.check_w() + self.picture_w()
            } else {
                0
            };
        Rect::new(x, y, lefts[col + 1].max(x + 60), y + self.row_height)
    }

    fn select(&mut self, app: &mut App, row: Option<usize>, col: usize) {
        let row = row.filter(|i| *i < self.items.len());
        let col = col.min(self.columns.len().saturating_sub(1));
        if self.selected == row && self.column == col {
            return;
        }
        let moved = self.selected != row;
        self.selected = row;
        self.column = col;
        self.scroll_to_selected();
        self.ctl.invalidate();
        if moved {
            let mut a = ItemArgs {
                index: row,
                column: col,
                rect: Rect::default(),
            };
            ccl::fire!(self.on_select, app, self, &mut a);
        }
    }

    fn changed(&mut self, app: &mut App, sel: Option<usize>) {
        self.selected = sel.filter(|i| *i < self.items.len());
        self.scroll_to_selected();
        self.ctl.invalidate();
        let mut a = ItemArgs {
            index: self.selected,
            column: self.column,
            rect: Rect::default(),
        };
        ccl::fire!(self.on_change, app, self, &mut a);
    }

    pub fn command(&mut self, app: &mut App, cmd: ListCommand) {
        let cur = self.selected;
        let n = self.items.len();
        let sel = match (cmd, cur) {
            (ListCommand::NewItem, _) => {
                let at = cur.map_or(n, |i| i + 1);
                self.items.insert(at, ListItem::new("", &[]));
                self.column = 0;
                Some(at)
            }
            (ListCommand::Delete, Some(i)) => {
                self.items.remove(i);
                if self.items.is_empty() {
                    self.changed(app, None);
                    return;
                }
                Some(i.min(self.items.len() - 1))
            }
            (ListCommand::Up, Some(i)) if i > 0 => {
                self.items.swap(i, i - 1);
                Some(i - 1)
            }
            (ListCommand::Down, Some(i)) if i + 1 < n => {
                self.items.swap(i, i + 1);
                Some(i + 1)
            }
            _ => None,
        };
        if let Some(s) = sel {
            self.changed(app, Some(s));
            if cmd == ListCommand::NewItem {
                self.begin_rename(app, s, 0);
            }
        }
    }

    /// Asks for cell (`row`, `col`) to be edited in place.
    pub fn begin_rename(&mut self, app: &mut App, row: usize, col: usize) {
        if row >= self.items.len() {
            return;
        }
        let mut a = ItemArgs {
            index: Some(row),
            column: col,
            rect: self.cell_rect(row, col),
        };
        ccl::fire!(self.on_rename, app, self, &mut a);
    }

    /// Sets the text of cell (`row`, `col`): the caption, or a sub-item.
    pub fn set_text(&mut self, app: &mut App, row: usize, col: usize, text: &str) {
        let Some(it) = self.items.get_mut(row) else {
            return;
        };
        if it.text(col) == text {
            return;
        }
        set_cell(it, col, &clean(text));
        self.changed(app, Some(row));
    }

    fn toggle_check(&mut self, app: &mut App, row: usize) {
        if let Some(it) = self.items.get_mut(row) {
            it.checked = !it.checked;
            self.changed(app, Some(row));
        }
    }
}

/// Sets column `col` of `it` (0: the caption), adding empty sub-items
/// before it as needed.
pub fn set_cell(it: &mut ListItem, col: usize, text: &str) {
    if col == 0 {
        it.caption = text.to_string();
        return;
    }
    while it.sub_items.len() < col {
        it.sub_items.push(String::new());
    }
    it.sub_items[col - 1] = text.to_string();
}

ccl::impl_component!(ItemsGrid, class = "ItemsGrid", control = ctl);

impl Component for ItemsGrid {}

impl Control for ItemsGrid {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::RETURN
                | VirtualKey::DELETE
                | VirtualKey::INSERT
                | VirtualKey::SPACE
                | VirtualKey(0x71)
        )
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        let Some(row) = self.row_at(args.y) else {
            return;
        };
        let lefts = self.column_lefts();
        let col = lefts
            .windows(2)
            .position(|w| args.x >= w[0] && args.x < w[1])
            .unwrap_or(0);
        self.select(app, Some(row), col);
        if self.checkboxes && col == 0 && args.x < lefts[0] + self.check_w() {
            self.toggle_check(app, row);
        } else if args.button == MouseButton::Left {
            self.drag = Some(ListDrag::Pending {
                row,
                start: Point::new(args.x, args.y),
            });
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let row = match self.drag {
            Some(ListDrag::Pending { row, start })
                if (args.x - start.x).abs() + (args.y - start.y).abs() > 4 =>
            {
                row
            }
            Some(ListDrag::Moving { row, .. }) => row,
            _ => return,
        };
        let y = args.y - self.header_h();
        if y < 4 && self.top > 0 {
            self.top -= 1;
        } else if args.y > self.ctl.height() - 8
            && self.top + self.visible_rows() < self.items.len()
        {
            self.top += 1;
        }
        let at = self.top as f32 + y as f32 / self.row_height as f32;
        self.drag = Some(ListDrag::Moving {
            row,
            gap: list_drop_gap(self.items.len(), at),
        });
        self.ctl.invalidate();
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(ListDrag::Moving { row, gap }) = self.drag.take()
            && let Some(to) = list_drop_index(self.items.len(), row, gap as f32)
        {
            let it = self.items.remove(row);
            self.items.insert(to, it);
            self.changed(app, Some(to));
        }
        self.drag = None;
        self.ctl.invalidate();
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max = self.items.len().saturating_sub(self.visible_rows());
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.drag = None;
        match self.selected {
            Some(i) => self.begin_rename(app, i, self.column),
            None => self.command(app, ListCommand::NewItem),
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let cur = self.selected.unwrap_or(0);
        let last = self.items.len().saturating_sub(1);
        let col = self.column;
        match key {
            VirtualKey::UP if ctrl => self.command(app, ListCommand::Up),
            VirtualKey::DOWN if ctrl => self.command(app, ListCommand::Down),
            VirtualKey::UP => self.select(app, Some(cur.saturating_sub(1)), col),
            VirtualKey::DOWN => self.select(app, Some((cur + 1).min(last)), col),
            VirtualKey::LEFT => self.select(app, self.selected, col.saturating_sub(1)),
            VirtualKey::RIGHT => self.select(app, self.selected, col + 1),
            VirtualKey::HOME => self.select(app, Some(0), col),
            VirtualKey::END => self.select(app, Some(last), col),
            VirtualKey::RETURN | VirtualKey(0x71) => self.begin_rename(app, cur, col),
            VirtualKey::SPACE => {
                if let Some(i) = self.selected {
                    self.toggle_check(app, i);
                }
            }
            VirtualKey::INSERT => self.command(app, ListCommand::NewItem),
            VirtualKey::DELETE => self.command(app, ListCommand::Delete),
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), Color::WINDOW);
        let rh = self.row_height;
        let hh = self.header_h();
        let font = &info.font;
        let dim = ccl::styles::adapt(Color::Rgb(150, 150, 150));
        let grid = ccl::styles::adapt(Color::Rgb(232, 232, 232));
        let lefts = self.column_lefts();
        // The header.
        c.fill_rect(
            Rect::new(1, 1, w - 1, hh),
            ccl::styles::adapt(Color::Rgb(243, 243, 243)),
        );
        c.line(
            Point::new(1, hh - 1),
            Point::new(w - 1, hh - 1),
            ccl::styles::adapt(Color::Rgb(213, 213, 213)),
            PenStyle::Solid,
        );
        for (k, (caption, _)) in self.columns.iter().enumerate() {
            let (l, r) = (lefts[k], lefts[k + 1]);
            let text = fit_text(c, caption, (r - l - 12).max(0), font);
            c.text_rect(
                Rect::new(l + 6, 1, r - 4, hh - 1),
                &text,
                font,
                Color::WINDOW_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.line(
                Point::new(r - 1, 4),
                Point::new(r - 1, hh - 4),
                ccl::styles::adapt(Color::Rgb(213, 213, 213)),
                PenStyle::Solid,
            );
        }
        if self.items.is_empty() {
            c.text_rect(
                Rect::new(10, hh + 4, w - 6, hh + 4 + rh),
                "No items: New Item (Ins) adds one.",
                font,
                dim,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        for (k, it) in self.items.iter().enumerate().skip(self.top) {
            let y = hh + (k - self.top) as i32 * rh;
            if y > h {
                break;
            }
            let selected = self.selected == Some(k);
            if selected {
                c.fill_rect(
                    Rect::new(1, y, w - 1, y + rh),
                    if self.ctl.focused() {
                        ccl::styles::adapt(Color::Rgb(204, 228, 247))
                    } else {
                        ccl::styles::adapt(Color::Rgb(229, 229, 229))
                    },
                );
            }
            for col in 0..self.columns.len() {
                let (l, r) = (lefts[col], lefts[col + 1]);
                let mut x = l + 6;
                if col == 0 {
                    if self.checkboxes {
                        let b = Rect::bounds(l + 5, y + (rh - 13) / 2, 13, 13);
                        c.fill_rect(b, Color::WINDOW);
                        c.frame_rect(b, ccl::styles::adapt(Color::Rgb(110, 110, 110)));
                        if it.checked {
                            let (x0, y0) = (b.left + 3, b.top + 6);
                            for d in 0..2 {
                                c.line(
                                    Point::new(x0, y0 + d),
                                    Point::new(x0 + 2, y0 + 2 + d),
                                    Color::WINDOW_TEXT,
                                    PenStyle::Solid,
                                );
                                c.line(
                                    Point::new(x0 + 2, y0 + 2 + d),
                                    Point::new(x0 + 7, y0 - 3 + d),
                                    Color::WINDOW_TEXT,
                                    PenStyle::Solid,
                                );
                            }
                        }
                        x += self.check_w();
                    }
                    if !self.images.is_empty() {
                        if let Some(img) = (it.image_index >= 0)
                            .then(|| self.images.get(it.image_index as usize))
                            .flatten()
                        {
                            let side = (rh - 4).max(1);
                            let img = if img.width > side || img.height > side {
                                img.scaled(side, side)
                            } else {
                                img.clone()
                            };
                            c.draw_image(
                                Point::new(
                                    x - 2 + (self.picture_w() - img.width) / 2,
                                    y + (rh - img.height) / 2,
                                ),
                                &img,
                            );
                        }
                        x += self.picture_w();
                    }
                }
                let t = it.text(col);
                let text = fit_text(c, t, (r - x - 4).max(0), font);
                c.text_rect(
                    Rect::new(x, y, r - 2, y + rh),
                    &text,
                    font,
                    Color::WINDOW_TEXT,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                if selected && col == self.column {
                    c.frame_rect(
                        Rect::new(l, y, r, y + rh),
                        ccl::styles::adapt(Color::Rgb(0, 120, 215)),
                    );
                }
                c.line(
                    Point::new(r - 1, y),
                    Point::new(r - 1, y + rh),
                    grid,
                    PenStyle::Solid,
                );
            }
            c.line(
                Point::new(1, y + rh - 1),
                Point::new(w - 1, y + rh - 1),
                grid,
                PenStyle::Solid,
            );
        }
        // Where the dragged row would land.
        if let Some(ListDrag::Moving { row, gap }) = self.drag
            && list_drop_index(self.items.len(), row, gap as f32).is_some()
            && gap >= self.top
        {
            let accent = ccl::styles::adapt(Color::Rgb(0, 120, 215));
            let ly = hh + (gap - self.top) as i32 * rh - if gap > 0 { 1 } else { 0 };
            c.fill_rect(Rect::new(4, ly - 1, w - 4, ly + 1), accent);
            c.fill_rect(Rect::new(4, ly - 3, 6, ly + 3), accent);
        }
        c.frame_rect(
            Rect::new(0, 0, w, h),
            ccl::styles::adapt(Color::Rgb(160, 160, 160)),
        );
    }
}

ccl::published! { impl ItemsGrid { @base ctl; } }

// ---------------------------------------------------------------------------
// The dialogs
// ---------------------------------------------------------------------------

type Commit = Box<dyn FnOnce(&mut App, String)>;

/// The in-place text editor over a row (hidden until asked for): Enter or
/// leaving it keeps the text, Esc drops it.
#[derive(Clone)]
struct InlineEdit {
    eid: ComponentId,
    pending: Rc<RefCell<Option<(Commit, ComponentId)>>>,
}

impl InlineEdit {
    fn new(app: &mut App, form: ComponentId) -> Self {
        let e = app.create_control::<Edit>(Some(form), form);
        app[e].ctl.set_visible(false);
        let me = InlineEdit {
            eid: e.id(),
            pending: Rc::new(RefCell::new(None)),
        };
        {
            let m = me.clone();
            app[e].ctl.on_key_down.set(move |app, sender, args| {
                let keep = match args.key {
                    Some(VirtualKey::RETURN) => true,
                    Some(VirtualKey::ESCAPE) => false,
                    _ => return,
                };
                args.key = None;
                let m = m.clone();
                app.defer_until_back(sender.base().id(), move |app| m.end(app, keep));
            });
        }
        {
            let m = me.clone();
            app[e].ctl.on_exit.set(move |app, sender, _| {
                let m = m.clone();
                app.defer_until_back(sender.base().id(), move |app| m.end(app, true));
            });
        }
        me
    }

    /// Edits `text` over `rect` of control `over`; `commit` gets the text.
    fn start(&self, app: &mut App, over: ComponentId, rect: Rect, text: &str, commit: Commit) {
        self.end(app, true);
        let (ox, oy) = app
            .control(over)
            .map_or((0, 0), |c| (c.ctl().left(), c.ctl().top()));
        *self.pending.borrow_mut() = Some((commit, over));
        if let Some(e) = app.get_mut::<Edit>(self.eid) {
            e.set_text(text);
            e.ctl.set_bounds(
                ox + rect.left + 1,
                oy + rect.top + 1,
                rect.width().max(120),
                rect.height().max(22),
            );
            e.ctl.set_visible(true);
        }
        app.set_focus(self.eid);
    }

    fn end(&self, app: &mut App, keep: bool) {
        let Some((commit, over)) = self.pending.borrow_mut().take() else {
            return;
        };
        let text = app
            .get::<Edit>(self.eid)
            .map(|e| e.text().to_string())
            .unwrap_or_default();
        if let Some(e) = app.get_mut::<Edit>(self.eid) {
            e.ctl.set_visible(false);
        }
        if keep {
            commit(app, text);
        }
        app.set_focus(over);
    }
}

fn new_form(app: &mut App, title: &str, w: i32, h: i32) -> ComponentId {
    let f = app.create_form::<Form>();
    let form = app.get_mut::<Form>(f).unwrap();
    form.form.set_caption(title);
    form.form.ctl.set_size(w, h);
    form.form.set_position(Position::MainFormCenter);
    f.id()
}

fn panel(app: &mut App, fid: ComponentId, align: Align, size: i32) -> ComponentId {
    let p = app.create_control::<Panel>(Some(fid), fid);
    let pn = app.get_mut::<Panel>(p).unwrap();
    match align {
        Align::Top | Align::Bottom => pn.ctl.set_height(size),
        _ => pn.ctl.set_width(size),
    }
    pn.ctl.set_align(align);
    pn.bevel_outer = BevelKind::None;
    p.id()
}

fn label(
    app: &mut App,
    fid: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let l = app.create_control::<Label>(Some(fid), parent);
    app[l].ctl.set_bounds(x, y, w, 18);
    app[l].set_caption(caption);
    l.id()
}

fn edit(
    app: &mut App,
    fid: ComponentId,
    parent: ComponentId,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let e = app.create_control::<Edit>(Some(fid), parent);
    app[e].ctl.set_bounds(x, y, w, 23);
    e.id()
}

fn button(
    app: &mut App,
    fid: ComponentId,
    parent: ComponentId,
    caption: &str,
    r: Rect,
    hint: &str,
) -> ComponentId {
    let b = app.create_control::<Button>(Some(fid), parent);
    let btn = app.get_mut::<Button>(b).unwrap();
    btn.ctl.set_caption(caption);
    btn.ctl.set_bounds(r.left, r.top, r.width(), r.height());
    btn.ctl.set_hint(hint);
    btn.ctl.set_show_hint(!hint.is_empty());
    b.id()
}

/// OK and Cancel at the right of the bottom bar `bar` of a form `w` wide.
fn ok_cancel(app: &mut App, fid: ComponentId, bar: ComponentId, w: i32) {
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, w - 196),
        ("Cancel", ModalResult::Cancel, w - 106),
    ] {
        let b = button(app, fid, bar, caption, Rect::bounds(x, 9, 84, 26), "");
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    }
}

/// An index edit's value: empty is -1; `None` while it is not a number.
fn index_value(text: &str) -> Option<i32> {
    let t = text.trim();
    if t.is_empty() {
        Some(-1)
    } else {
        t.parse::<i32>().ok().map(|v| v.max(-1))
    }
}

/// The TreeView Items Editor: the nodes of `model` in a tree with New
/// Item, New Subitem, Delete, Up, Down, Indent and Outdent, and the
/// selected node's Text, Image Index, Selected Index and Expanded beside
/// it (`images`: the TreeView's image list, for the pictures).  The edited
/// nodes, or `None` when canceled.
pub fn tree_items_dialog(
    app: &mut App,
    title: &str,
    model: TreeModel,
    images: Vec<Image>,
) -> Option<TreeModel> {
    tree_items_dialog_with_states(app, title, model, images, Vec::new())
}

/// [`tree_items_dialog`], with the TreeView's `StateImages` pictures for
/// the State Index picker; Checked (grayed too), Bold, Enabled and Has
/// Children are edited beside the pictures.
pub fn tree_items_dialog_with_states(
    app: &mut App,
    title: &str,
    model: TreeModel,
    images: Vec<Image>,
    state_images: Vec<Image>,
) -> Option<TreeModel> {
    const W: i32 = 700;
    let fid = new_form(app, title, W, 470);
    let bar = panel(app, fid, Align::Top, 36);
    let bottom = panel(app, fid, Align::Bottom, 44);
    let side = panel(app, fid, Align::Right, 250);
    let tree = app.create_control::<ItemsTree>(Some(fid), fid);
    app[tree].ctl.set_align(Align::Client);
    let tid = tree.id();
    app.with_taken_as::<ItemsTree, _>(tid, |_, t| t.set_model(model, images.clone()));
    let inline = InlineEdit::new(app, fid);
    label(
        app,
        fid,
        bottom,
        "Drag to move, onto a node for a child.  Left/Right collapse and expand.  F2 renames.",
        8,
        14,
        W - 220,
    );

    // The selected node's properties.
    label(app, fid, side, "Text", 12, 8, 200);
    let text_e = edit(app, fid, side, 12, 27, 224);
    label(app, fid, side, "Image Index", 12, 60, 110);
    let image_e = edit(app, fid, side, 12, 79, 70);
    let image_b = button(
        app,
        fid,
        side,
        "...",
        Rect::bounds(86, 78, 30, 25),
        "Pick the picture",
    );
    label(app, fid, side, "Selected Index", 124, 60, 120);
    let sel_e = edit(app, fid, side, 124, 79, 70);
    let sel_b = button(
        app,
        fid,
        side,
        "...",
        Rect::bounds(198, 78, 30, 25),
        "Pick the picture shown while selected",
    );
    // The node's flags: Expanded, Bold, Enabled, Has Children, Checked
    // (grayed too).
    let flag = |app: &mut App, caption: &str, x: i32, y: i32| {
        let cb = app.create_control::<CheckBox>(Some(fid), side);
        app[cb].ctl.set_bounds(x, y, 110, 20);
        app[cb].set_caption(caption);
        cb.id()
    };
    let expanded = flag(app, "Expanded", 12, 112);
    let bold = flag(app, "Bold", 124, 112);
    let enabled = flag(app, "Enabled", 12, 136);
    let has_children = flag(app, "Has Children", 124, 136);
    let checked = flag(app, "Checked", 12, 160);
    if let Some(c) = app.get_dyn_mut(checked) {
        let _ = c.set_prop("AllowGrayed", Value::Bool(true));
    }
    if let Some(c) = app.control_mut(has_children) {
        c.ctl_mut()
            .set_hint("A node without children shows its expand button; OnExpanding adds them");
        c.ctl_mut().set_show_hint(true);
    }
    label(app, fid, side, "State Index", 12, 188, 110);
    let state_e = edit(app, fid, side, 12, 207, 70);
    let state_b = button(
        app,
        fid,
        side,
        "...",
        Rect::bounds(86, 206, 30, 25),
        "Pick the state picture (StateImages)",
    );
    if state_images.is_empty()
        && let Some(c) = app.control_mut(state_b)
    {
        c.ctl_mut().set_enabled(false);
    }
    let note = if images.is_empty() {
        "The TreeView has no Images: set Images to an image list to give the nodes pictures."
    } else {
        "-1 is no picture; Selected Index -1 shows the Image Index picture."
    };
    let nl = label(app, fid, side, note, 12, 240, 226);
    if let Some(l) = app.get_mut::<Label>(nl) {
        l.ctl.set_height(54);
        l.set_word_wrap(true);
    }
    if images.is_empty() {
        for b in [image_b, sel_b] {
            if let Some(c) = app.control_mut(b) {
                c.ctl_mut().set_enabled(false);
            }
        }
    }
    let fields = [text_e, image_e, sel_e, state_e];
    let flags = [expanded, bold, enabled, has_children];

    // The fields from the selected node.
    let load: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
        let it = app
            .get::<ItemsTree>(tid)
            .and_then(|t| t.selected_item().cloned());
        let vals = match &it {
            Some(it) => [
                it.text.clone(),
                it.image_index.to_string(),
                it.selected_index.to_string(),
                it.state_index.to_string(),
            ],
            None => Default::default(),
        };
        for (e, v) in fields.iter().zip(vals) {
            if let Some(e) = app.get_mut::<Edit>(*e) {
                if e.text() != v {
                    e.set_text(v);
                }
                e.ctl.set_enabled(it.is_some());
            }
        }
        let on = |i: &TreeItem| [i.expanded, i.bold, i.enabled, i.has_children];
        for (k, f) in flags.iter().enumerate() {
            if let Some(cb) = app.get_mut::<CheckBox>(*f) {
                let v = it.as_ref().is_some_and(|i| on(i)[k]);
                if cb.checked() != v {
                    cb.set_checked(v);
                }
                cb.ctl.set_enabled(it.is_some());
            }
        }
        if let Some(cb) = app.get_mut::<CheckBox>(checked) {
            let st = match it.as_ref().map_or(0, |i| i.checked) {
                1 => CheckBoxState::Checked,
                2 => CheckBoxState::Grayed,
                _ => CheckBoxState::Unchecked,
            };
            if cb.state() != st {
                cb.set_state(st);
            }
            cb.ctl.set_enabled(it.is_some());
        }
    });
    {
        let load = load.clone();
        app[tree].on_select.set(move |app, sender, _| {
            let load = load.clone();
            app.defer_until_back(sender.base().id(), move |app| load(app));
        });
    }
    {
        let load = load.clone();
        app[tree].on_change.set(move |app, sender, _| {
            let load = load.clone();
            app.defer_until_back(sender.base().id(), move |app| load(app));
        });
    }
    {
        let inline = inline.clone();
        app[tree]
            .on_rename
            .set(move |app, sender, a: &mut ItemArgs| {
                let (Some(i), rect) = (a.index, a.rect) else {
                    return;
                };
                let text = sender
                    .downcast_ref::<ItemsTree>()
                    .and_then(|t| t.model().items.get(i))
                    .map(|it| it.text.clone())
                    .unwrap_or_default();
                let inline = inline.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    inline.start(
                        app,
                        tid,
                        rect,
                        &text,
                        Box::new(move |app, s| {
                            app.with_taken_as::<ItemsTree, _>(tid, |app, t| t.set_text(app, i, &s));
                        }),
                    );
                });
            });
    }
    // The fields to the selected node.
    let field_set = move |app: &mut App, f: Box<dyn FnOnce(&mut TreeItem)>| {
        if let Some(t) = app.get_mut::<ItemsTree>(tid) {
            t.update_selected(f);
        }
    };
    app.get_mut::<Edit>(text_e)
        .unwrap()
        .on_change
        .set(move |app, sender, _| {
            let s = clean(
                sender
                    .downcast_ref::<Edit>()
                    .map(|e| e.text().to_string())
                    .unwrap_or_default()
                    .as_str(),
            );
            field_set(app, Box::new(move |it| it.text = s));
        });
    for (e, which) in [(image_e, 0u8), (sel_e, 1), (state_e, 2)] {
        app.get_mut::<Edit>(e)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let Some(v) = sender
                    .downcast_ref::<Edit>()
                    .and_then(|e| index_value(e.text()))
                else {
                    return;
                };
                field_set(
                    app,
                    Box::new(move |it| match which {
                        0 => it.image_index = v,
                        1 => it.selected_index = v,
                        _ => it.state_index = v,
                    }),
                );
            });
    }
    for (k, f) in flags.into_iter().enumerate() {
        app.get_mut::<CheckBox>(f)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let v = sender
                    .downcast_ref::<CheckBox>()
                    .is_some_and(|c| c.checked());
                field_set(
                    app,
                    Box::new(move |it| match k {
                        0 => it.expanded = v,
                        1 => it.bold = v,
                        2 => it.enabled = v,
                        _ => it.has_children = v,
                    }),
                );
            });
    }
    app.get_mut::<CheckBox>(checked)
        .unwrap()
        .on_change
        .set(move |app, sender, _| {
            let v = match sender.downcast_ref::<CheckBox>().map(|c| c.state()) {
                Some(CheckBoxState::Checked) => 1,
                Some(CheckBoxState::Grayed) => 2,
                _ => 0,
            };
            field_set(app, Box::new(move |it| it.checked = v));
        });
    {
        let (state_images, load) = (state_images.clone(), load.clone());
        app.get_mut::<Button>(state_b)
            .unwrap()
            .ctl
            .on_click
            .set(move |app, sender, _| {
                let (state_images, load) = (state_images.clone(), load.clone());
                app.defer_until_back(sender.base().id(), move |app| {
                    let Some(it) = app
                        .get::<ItemsTree>(tid)
                        .and_then(|t| t.selected_item().cloned())
                    else {
                        return;
                    };
                    if let Some(v) = super::picture::image_index_dialog(
                        app,
                        &format!("State picture of {}", it.text),
                        state_images,
                        it.state_index,
                    ) {
                        field_set(app, Box::new(move |it| it.state_index = v));
                        load(app);
                        app.set_focus(state_e);
                    }
                });
            });
    }
    for (b, e, selected) in [(image_b, image_e, false), (sel_b, sel_e, true)] {
        let images = images.clone();
        let load = load.clone();
        app.get_mut::<Button>(b)
            .unwrap()
            .ctl
            .on_click
            .set(move |app, sender, _| {
                let images = images.clone();
                let load = load.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    let Some(it) = app
                        .get::<ItemsTree>(tid)
                        .and_then(|t| t.selected_item().cloned())
                    else {
                        return;
                    };
                    let now = if selected {
                        it.selected_index
                    } else {
                        it.image_index
                    };
                    let what = if selected {
                        "Selected picture"
                    } else {
                        "Picture"
                    };
                    if let Some(v) = super::picture::image_index_dialog(
                        app,
                        &format!("{what} of {}", it.text),
                        images,
                        now,
                    ) {
                        field_set(
                            app,
                            Box::new(move |it| {
                                if selected {
                                    it.selected_index = v
                                } else {
                                    it.image_index = v
                                }
                            }),
                        );
                        load(app);
                        app.set_focus(e);
                    }
                });
            });
    }

    // The button bar: what the keys do, for the mouse.
    use super::iconbar::{self, SEP, tool};
    let tbar = iconbar::icon_bar(
        app,
        fid,
        bar,
        "ItemsTree",
        vec![
            tool(
                "new",
                "plus",
                "New Item",
                "Ins",
                "add a node after the selected one",
            ),
            tool(
                "sub",
                "corner-down-right",
                "New Subitem",
                "Ctrl+Ins",
                "add a child of the selected node",
            ),
            tool(
                "delete",
                "trash",
                "Delete",
                "Del",
                "delete the node and its children",
            ),
            SEP,
            tool("up", "arrow-up", "Move Up", "Ctrl+Up", "move the node up"),
            tool(
                "down",
                "arrow-down",
                "Move Down",
                "Ctrl+Down",
                "move the node down",
            ),
            SEP,
            tool(
                "indent",
                "list-indent-increase",
                "Indent",
                "Ctrl+Right",
                "move the node into the node above, as its last child",
            ),
            tool(
                "outdent",
                "list-indent-decrease",
                "Outdent",
                "Ctrl+Left",
                "move the node out of its parent",
            ),
        ],
    );
    tbar.place(app, Rect::bounds(4, 3, tbar.width, 30));
    for (name, cmd) in [
        ("new", TreeCommand::NewItem),
        ("sub", TreeCommand::NewSubitem),
        ("delete", TreeCommand::Delete),
        ("up", TreeCommand::Up),
        ("down", TreeCommand::Down),
        ("indent", TreeCommand::Indent),
        ("outdent", TreeCommand::Outdent),
    ] {
        tbar.on(app, name, move |app| {
            app.set_focus(tid);
            app.with_taken_as::<ItemsTree, _>(tid, |app, t| t.command(app, cmd));
        });
    }
    ok_cancel(app, fid, bottom, W);
    load(app);
    app.sync();
    if let Some(f) = app.get_dyn_mut(fid) {
        let _ = f.set_prop("ActiveControl", Value::Ref(Some(tid)));
    }
    app.set_focus(tid);
    let r = app.show_modal(fid);
    inline.end(app, r == ModalResult::Ok);
    let out = (r == ModalResult::Ok).then(|| {
        app.get::<ItemsTree>(tid)
            .map(|t| t.model().clone())
            .unwrap_or_default()
    });
    app.destroy(fid);
    out
}

/// The ListView Items Editor: the items in a grid under the ListView's
/// columns (`(caption, width)`), with New Item, Delete, Up and Down, cells
/// edited in place, and the selected item's caption, sub-items, Image
/// Index (`images`: SmallImages' pictures) and Checked beside it.  The
/// edited items, or `None` when canceled.
pub fn list_items_dialog(
    app: &mut App,
    title: &str,
    columns: Vec<(String, i32)>,
    items: Vec<ListItem>,
    images: Vec<Image>,
    checkboxes: bool,
) -> Option<Vec<ListItem>> {
    const W: i32 = 780;
    let fid = new_form(app, title, W, 480);
    let bar = panel(app, fid, Align::Top, 36);
    let bottom = panel(app, fid, Align::Bottom, 44);
    let side = panel(app, fid, Align::Right, 250);
    let grid = app.create_control::<ItemsGrid>(Some(fid), fid);
    app[grid].ctl.set_align(Align::Client);
    let gid = grid.id();
    app.with_taken_as::<ItemsGrid, _>(gid, |_, g| {
        g.set_items(columns, items, images.clone(), checkboxes)
    });
    let cols: Vec<String> = app
        .get::<ItemsGrid>(gid)
        .map(|g| g.columns().iter().map(|c| c.0.clone()).collect())
        .unwrap_or_default();
    let inline = InlineEdit::new(app, fid);
    label(
        app,
        fid,
        bottom,
        "Click a cell and press F2 (or double click) to edit it.  Drag an item (or Ctrl+Up/Down) to move it.",
        8,
        14,
        W - 220,
    );

    // The selected item's caption and sub-items, one edit per column (as
    // many as fit), then Image Index and Checked.
    let shown = cols.len().min(8);
    let mut cells = Vec::new();
    let mut y = 8;
    for (k, c) in cols.iter().take(shown).enumerate() {
        let cap = if k == 0 {
            format!("Caption ({c})")
        } else {
            c.clone()
        };
        label(app, fid, side, &cap, 12, y, 224);
        cells.push(edit(app, fid, side, 12, y + 18, 224));
        y += 46;
    }
    label(app, fid, side, "Image Index", 12, y, 110);
    let image_e = edit(app, fid, side, 12, y + 18, 70);
    let image_b = button(
        app,
        fid,
        side,
        "...",
        Rect::bounds(86, y + 17, 30, 25),
        "Pick the picture",
    );
    let checked = app.create_control::<CheckBox>(Some(fid), side);
    app[checked].ctl.set_bounds(130, y + 20, 110, 20);
    app[checked].set_caption("Checked");
    let checked = checked.id();
    y += 54;
    let mut note = String::new();
    if images.is_empty() {
        note.push_str("The ListView has no SmallImages: set it to an image list to give the items pictures.  ");
    }
    if !checkboxes {
        note.push_str("Checked shows when Checkboxes is set.");
    }
    if !note.is_empty() {
        let nl = label(app, fid, side, note.trim(), 12, y, 226);
        if let Some(l) = app.get_mut::<Label>(nl) {
            l.ctl.set_height(70);
            l.set_word_wrap(true);
        }
    }
    if images.is_empty()
        && let Some(c) = app.control_mut(image_b)
    {
        c.ctl_mut().set_enabled(false);
    }
    let cells = Rc::new(cells);

    let load: Rc<dyn Fn(&mut App)> = {
        let cells = cells.clone();
        Rc::new(move |app: &mut App| {
            let it = app
                .get::<ItemsGrid>(gid)
                .and_then(|g| g.selected_item().cloned());
            for (k, e) in cells.iter().chain(std::iter::once(&image_e)).enumerate() {
                let v = match &it {
                    Some(it) if k < cells.len() => it.text(k).to_string(),
                    Some(it) => it.image_index.to_string(),
                    None => String::new(),
                };
                if let Some(e) = app.get_mut::<Edit>(*e) {
                    if e.text() != v {
                        e.set_text(v);
                    }
                    e.ctl.set_enabled(it.is_some());
                }
            }
            if let Some(cb) = app.get_mut::<CheckBox>(checked) {
                cb.set_checked(it.as_ref().is_some_and(|i| i.checked));
                cb.ctl.set_enabled(it.is_some());
            }
        })
    };
    {
        let load = load.clone();
        app[grid].on_select.set(move |app, sender, _| {
            let load = load.clone();
            app.defer_until_back(sender.base().id(), move |app| load(app));
        });
    }
    {
        let load = load.clone();
        app[grid].on_change.set(move |app, sender, _| {
            let load = load.clone();
            app.defer_until_back(sender.base().id(), move |app| load(app));
        });
    }
    {
        let inline = inline.clone();
        let load = load.clone();
        app[grid]
            .on_rename
            .set(move |app, sender, a: &mut ItemArgs| {
                let (Some(row), col, rect) = (a.index, a.column, a.rect) else {
                    return;
                };
                let text = sender
                    .downcast_ref::<ItemsGrid>()
                    .and_then(|g| g.items().get(row))
                    .map(|it| it.text(col).to_string())
                    .unwrap_or_default();
                let inline = inline.clone();
                let load = load.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    inline.start(
                        app,
                        gid,
                        rect,
                        &text,
                        Box::new(move |app, s| {
                            app.with_taken_as::<ItemsGrid, _>(gid, |app, g| {
                                g.set_text(app, row, col, &s)
                            });
                            load(app);
                        }),
                    );
                });
            });
    }
    let field_set = move |app: &mut App, f: Box<dyn FnOnce(&mut ListItem)>| {
        if let Some(g) = app.get_mut::<ItemsGrid>(gid) {
            g.update_selected(f);
        }
    };
    for (k, e) in cells.iter().enumerate() {
        app.get_mut::<Edit>(*e)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let s = clean(
                    sender
                        .downcast_ref::<Edit>()
                        .map(|e| e.text().to_string())
                        .unwrap_or_default()
                        .as_str(),
                );
                field_set(
                    app,
                    Box::new(move |it| {
                        if it.text(k) != s {
                            set_cell(it, k, &s)
                        }
                    }),
                );
            });
    }
    app.get_mut::<Edit>(image_e)
        .unwrap()
        .on_change
        .set(move |app, sender, _| {
            let Some(v) = sender
                .downcast_ref::<Edit>()
                .and_then(|e| index_value(e.text()))
            else {
                return;
            };
            field_set(app, Box::new(move |it| it.image_index = v));
        });
    app.get_mut::<CheckBox>(checked)
        .unwrap()
        .on_change
        .set(move |app, sender, _| {
            let v = sender
                .downcast_ref::<CheckBox>()
                .is_some_and(|c| c.checked());
            field_set(app, Box::new(move |it| it.checked = v));
        });
    {
        let images = images.clone();
        let load = load.clone();
        app.get_mut::<Button>(image_b)
            .unwrap()
            .ctl
            .on_click
            .set(move |app, sender, _| {
                let images = images.clone();
                let load = load.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    let Some(it) = app
                        .get::<ItemsGrid>(gid)
                        .and_then(|g| g.selected_item().cloned())
                    else {
                        return;
                    };
                    if let Some(v) = super::picture::image_index_dialog(
                        app,
                        &format!("Picture of {}", it.caption),
                        images,
                        it.image_index,
                    ) {
                        field_set(app, Box::new(move |it| it.image_index = v));
                        load(app);
                    }
                });
            });
    }

    use super::iconbar::{self, SEP, tool};
    let lbar = iconbar::icon_bar(
        app,
        fid,
        bar,
        "ItemsGrid",
        vec![
            tool(
                "new",
                "plus",
                "New Item",
                "Ins",
                "add an item after the selected one",
            ),
            tool("delete", "trash", "Delete", "Del", "delete the item"),
            SEP,
            tool("up", "arrow-up", "Move Up", "Ctrl+Up", "move the item up"),
            tool(
                "down",
                "arrow-down",
                "Move Down",
                "Ctrl+Down",
                "move the item down",
            ),
        ],
    );
    lbar.place(app, Rect::bounds(4, 3, lbar.width, 30));
    for (name, cmd) in [
        ("new", ListCommand::NewItem),
        ("delete", ListCommand::Delete),
        ("up", ListCommand::Up),
        ("down", ListCommand::Down),
    ] {
        lbar.on(app, name, move |app| {
            app.set_focus(gid);
            app.with_taken_as::<ItemsGrid, _>(gid, |app, g| g.command(app, cmd));
        });
    }
    ok_cancel(app, fid, bottom, W);
    load(app);
    app.sync();
    if let Some(f) = app.get_dyn_mut(fid) {
        let _ = f.set_prop("ActiveControl", Value::Ref(Some(gid)));
    }
    app.set_focus(gid);
    let r = app.show_modal(fid);
    inline.end(app, r == ModalResult::Ok);
    let out = (r == ModalResult::Ok).then(|| {
        app.get::<ItemsGrid>(gid)
            .map(|g| g.items().to_vec())
            .unwrap_or_default()
    });
    app.destroy(fid);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(lines: &[&str]) -> TreeModel {
        TreeModel::from_lines(&lines.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    fn shape(m: &TreeModel) -> Vec<String> {
        m.items
            .iter()
            .map(|it| format!("{}{}", "-".repeat(it.level), it.text))
            .collect()
    }

    #[test]
    fn lines_round_trip_with_pictures_and_expanded() {
        let mut m = model(&["A", "\tA1", "\t\tA11", "\tA2", "B"]);
        assert_eq!(shape(&m), ["A", "-A1", "--A11", "-A2", "B"]);
        assert!(
            m.items
                .iter()
                .all(|it| it.image_index == -1 && it.selected_index == -1 && !it.expanded)
        );
        // Plain nodes stay plain lines.
        assert_eq!(m.to_lines(), ["A", "\tA1", "\t\tA11", "\tA2", "B"]);
        m.items[0].image_index = 2;
        m.items[0].expanded = true;
        m.items[3].selected_index = 4;
        let lines = m.to_lines();
        assert_eq!(lines[0], "A\u{1}ImageIndex=2 Expanded");
        assert_eq!(lines[3], "\tA2\u{1}SelectedIndex=4");
        assert_eq!(TreeModel::from_lines(&lines), m);
        // Two spaces per level are read too; a stray tab in a text is not
        // written as a level or a mark.
        assert_eq!(shape(&model(&["A", "  B"])), ["A", "-B"]);
        let odd = TreeModel {
            items: vec![TreeItem::new(0, "a\tb\u{1}c")],
        };
        assert_eq!(odd.to_lines(), ["a b c"]);
    }

    #[test]
    fn lines_keep_checks_states_bold_enabled_and_has_children() {
        let lines: Vec<String> = [
            "A\u{1}StateIndex=3 Checked Bold",
            "\tA1\u{1}Checked=2 Enabled=0",
            "B\u{1}HasChildren",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let m = TreeModel::from_lines(&lines);
        assert_eq!(
            (m.items[0].state_index, m.items[0].checked, m.items[0].bold),
            (3, 1, true)
        );
        assert_eq!((m.items[1].checked, m.items[1].enabled), (2, false));
        assert!(m.items[2].has_children && m.items[2].enabled);
        assert_eq!(m.to_lines(), lines, "the editor keeps every attribute");
        // Editing them writes them.
        let mut m = model(&["X"]);
        m.items[0].checked = 1;
        m.items[0].bold = true;
        m.items[0].state_index = 0;
        assert_eq!(m.to_lines(), ["X\u{1}StateIndex=0 Checked Bold"]);
    }

    #[test]
    fn new_items_and_delete() {
        let mut m = model(&["A", "\tA1", "B"]);
        assert_eq!(m.add_item(Some(0), "C"), 2);
        assert_eq!(shape(&m), ["A", "-A1", "C", "B"]);
        assert_eq!(m.add_child(0, "A2"), 2);
        assert_eq!(shape(&m), ["A", "-A1", "-A2", "C", "B"]);
        assert_eq!(m.add_item(None, "Z"), 5);
        assert_eq!(m.delete(0), Some(0));
        assert_eq!(shape(&m), ["C", "B", "Z"]);
        let mut one = model(&["A", "\tA1"]);
        assert_eq!(one.delete(0), None);
        assert!(one.is_empty());
    }

    #[test]
    fn up_down_indent_outdent_carry_the_subtree() {
        let mut m = model(&["A", "\tA1", "\tA2", "B", "\tB1"]);
        // B (with B1) up: before A.
        assert_eq!(m.move_up(3), Some(0));
        assert_eq!(shape(&m), ["B", "-B1", "A", "-A1", "-A2"]);
        assert_eq!(m.move_up(0), None);
        assert_eq!(m.move_down(0), Some(3));
        assert_eq!(shape(&m), ["A", "-A1", "-A2", "B", "-B1"]);
        assert_eq!(m.move_down(3), None);
        // A2 into A1; then out again, after A1.
        assert_eq!(m.indent(2), Some(2));
        assert_eq!(shape(&m), ["A", "-A1", "--A2", "B", "-B1"]);
        assert_eq!(m.indent(1), None, "no sibling above");
        assert_eq!(m.outdent(2), Some(2));
        assert_eq!(shape(&m), ["A", "-A1", "-A2", "B", "-B1"]);
        // A1 out of A: after A's subtree (A2 stays A's).
        assert_eq!(m.outdent(1), Some(2));
        assert_eq!(shape(&m), ["A", "-A2", "A1", "B", "-B1"]);
        // B indented: under A1, with B1.
        assert_eq!(m.indent(3), Some(3));
        assert_eq!(shape(&m), ["A", "-A2", "A1", "-B", "--B1"]);
        assert_eq!(m.outdent(0), None);
    }

    #[test]
    fn drops_go_before_after_or_onto_a_node() {
        let m = model(&["A\u{1}Expanded", "\tA1", "\tA2", "B"]);
        // B onto A1's middle: A1's child.
        let mut x = m.clone();
        let d = x.drop_target(3, 1.5).unwrap();
        assert_eq!(d, TreeDrop::Onto(1));
        assert_eq!(x.drop_at(3, d), Some(2));
        assert_eq!(shape(&x), ["A", "-A1", "--B", "-A2"]);
        // B before A1: A's first child.
        let mut x = m.clone();
        let d = x.drop_target(3, 1.1).unwrap();
        assert_eq!(x.drop_at(3, d), Some(1));
        assert_eq!(shape(&x), ["A", "-B", "-A1", "-A2"]);
        // After A (which has children): its first child.
        let mut x = m.clone();
        assert_eq!(x.drop_at(3, TreeDrop::After(0)), Some(1));
        assert_eq!(shape(&x), ["A", "-B", "-A1", "-A2"]);
        // A1 below everything: the last root.
        let mut x = m.clone();
        assert_eq!(x.drop_target(1, 9.0), Some(TreeDrop::End));
        assert_eq!(x.drop_at(1, TreeDrop::End), Some(3));
        assert_eq!(shape(&x), ["A", "-A2", "B", "A1"]);
        // A into its own child, or onto itself: nowhere.
        assert_eq!(m.drop_target(0, 1.5), None);
        assert_eq!(m.drop_target(0, 0.5), None);
        // B where it is: nowhere.
        assert_eq!(m.drop_target(3, 3.1), None);
        // A collapsed: rows A, B.  After A is after its subtree; row 1 is B.
        let mut c = m.clone();
        c.items[0].expanded = false;
        assert_eq!(c.drop_target(1, 1.5), Some(TreeDrop::Onto(3)));
        let mut x = c.clone();
        assert_eq!(x.drop_at(1, TreeDrop::After(0)), Some(2));
        assert_eq!(shape(&x), ["A", "-A2", "A1", "B"]);
    }

    #[test]
    fn collapsed_nodes_hide_their_children_until_revealed() {
        let mut m = model(&["A", "\tA1", "\t\tA11", "\tA2", "B\u{1}Expanded", "\tB1"]);
        assert_eq!(m.shown(), [0, 4, 5]);
        m.items[0].expanded = true;
        assert_eq!(m.shown(), [0, 1, 3, 4, 5]);
        m.items[0].expanded = false;
        m.reveal(2);
        assert_eq!(m.shown(), [0, 1, 2, 3, 4, 5]);
        assert!(m.items[0].expanded && m.items[1].expanded && !m.items[2].expanded);
    }

    #[test]
    fn the_tree_control_opens_and_closes_nodes() {
        let mut app = App::headless();
        let host = app.create_form::<Form>();
        let t = app.create_control::<ItemsTree>(Some(host.id()), host.id());
        let changes = Rc::new(std::cell::Cell::new(0));
        {
            let changes = changes.clone();
            app.get_mut::<ItemsTree>(t)
                .unwrap()
                .on_change
                .set(move |_, _, _| changes.set(changes.get() + 1));
        }
        let key = |app: &mut App, k: VirtualKey| {
            app.with_taken_as::<ItemsTree, _>(t, |app, t| {
                t.key_down(
                    app,
                    &mut KeyArgs {
                        key: Some(k),
                        shift: ShiftState::default(),
                    },
                )
            })
        };
        let get = |app: &App| {
            let t = app.get::<ItemsTree>(t).unwrap();
            (t.selected(), t.model().items[0].expanded)
        };
        app.with_taken_as::<ItemsTree, _>(t, |_, t| {
            t.ctl.set_bounds(0, 0, 300, 400);
            t.set_model(model(&["A", "\tA1", "B"]), Vec::new());
        });
        // A is collapsed: Down goes to B; Right on A opens it, then goes in.
        key(&mut app, VirtualKey::DOWN);
        assert_eq!(get(&app), (Some(2), false));
        key(&mut app, VirtualKey::UP);
        key(&mut app, VirtualKey::RIGHT);
        assert_eq!(get(&app), (Some(0), true));
        assert_eq!(changes.get(), 1, "Expanded is the node's: a change");
        key(&mut app, VirtualKey::RIGHT);
        assert_eq!(get(&app), (Some(1), true));
        // Left on A1 goes up to A; Left again closes it.
        key(&mut app, VirtualKey::LEFT);
        key(&mut app, VirtualKey::LEFT);
        assert_eq!(get(&app), (Some(0), false));
        assert_eq!(
            app.get::<ItemsTree>(t).unwrap().model().to_lines(),
            ["A", "\tA1", "B"]
        );
        // A click in A's expand box opens it without selecting; closing it
        // with A1 selected selects A.
        let rh = app.get::<ItemsTree>(t).unwrap().row_height;
        let click = |app: &mut App, x: i32, y: i32| {
            app.with_taken_as::<ItemsTree, _>(t, |app, t| {
                t.mouse_down(
                    app,
                    &mut MouseArgs {
                        button: MouseButton::Left,
                        shift: ShiftState::default(),
                        x,
                        y,
                    },
                );
                t.mouse_up(
                    app,
                    &mut MouseArgs {
                        button: MouseButton::Left,
                        shift: ShiftState::default(),
                        x,
                        y,
                    },
                );
            });
        };
        click(&mut app, 14, rh / 2);
        assert_eq!(get(&app), (Some(0), true));
        assert_eq!(
            app.get::<ItemsTree>(t).unwrap().model().to_lines(),
            ["A\u{1}Expanded", "\tA1", "B"]
        );
        click(&mut app, 60, rh + rh / 2);
        assert_eq!(get(&app), (Some(1), true));
        click(&mut app, 14, rh / 2);
        assert_eq!(get(&app), (Some(0), false));
    }

    #[test]
    fn list_rows_are_dragged_to_a_new_place() {
        assert_eq!(list_drop_index(4, 0, 2.2), Some(1));
        assert_eq!(list_drop_index(4, 0, 3.8), Some(3));
        assert_eq!(list_drop_index(4, 3, 0.2), Some(0));
        assert_eq!(list_drop_index(4, 1, 1.4), None);
        assert_eq!(list_drop_index(4, 1, 2.0), None, "the gap right after it");
        let mut app = App::headless();
        let host = app.create_form::<Form>();
        let g = app.create_control::<ItemsGrid>(Some(host.id()), host.id());
        let items: Vec<ListItem> = ["One", "Two", "Three"]
            .iter()
            .map(|c| ListItem::new(*c, &[]))
            .collect();
        app.with_taken_as::<ItemsGrid, _>(g, |_, g| {
            g.ctl.set_bounds(0, 0, 300, 300);
            g.set_items(vec![("Name".into(), 120)], items, Vec::new(), false);
        });
        let (rh, hh) = {
            let g = app.get::<ItemsGrid>(g).unwrap();
            (g.row_height, g.header_h())
        };
        // One dragged below Three.
        app.with_taken_as::<ItemsGrid, _>(g, |app, g| {
            g.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 30,
                    y: hh + 5,
                },
            );
            g.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: 30,
                    y: hh + rh + 5,
                },
            );
            g.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: 30,
                    y: hh + 3 * rh - 3,
                },
            );
            g.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 30,
                    y: hh + 3 * rh - 3,
                },
            );
        });
        let g = app.get::<ItemsGrid>(g).unwrap();
        assert_eq!(
            g.items()
                .iter()
                .map(|i| i.caption.as_str())
                .collect::<Vec<_>>(),
            ["Two", "Three", "One"]
        );
        assert_eq!(g.selected(), Some(2));
    }

    #[test]
    fn list_lines_round_trip_with_pictures_and_checks() {
        let lines: Vec<String> = ["One\ta\tb", "Two", "Three\t\tc\u{1}ImageIndex=1 Checked"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let items = list_items_from_lines(&lines);
        assert_eq!(items[0].sub_items, ["a", "b"]);
        assert_eq!(
            (items[2].image_index, items[2].checked, items[2].text(2)),
            (1, true, "c")
        );
        assert_eq!(list_items_to_lines(&items), lines);
        let mut it = ListItem::new("x", &[]);
        set_cell(&mut it, 3, "z");
        assert_eq!(it.sub_items, ["", "", "z"]);
        // Trailing empty sub-items are dropped.
        set_cell(&mut it, 3, "");
        assert_eq!(list_items_to_lines(&[it]), ["x"]);
    }

    #[test]
    fn the_tree_control_moves_by_keys_and_drag() {
        let mut app = App::headless();
        let host = app.create_form::<Form>();
        let t = app.create_control::<ItemsTree>(Some(host.id()), host.id());
        app.with_taken_as::<ItemsTree, _>(t, |app, t| {
            t.ctl.set_bounds(0, 0, 300, 400);
            t.set_model(model(&["A\u{1}Expanded", "\tA1", "B"]), Vec::new());
            t.select(app, Some(2));
            t.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::UP),
                    shift: ShiftState::of(&[ShiftKey::Ctrl]),
                },
            );
        });
        assert_eq!(
            shape(app.get::<ItemsTree>(t).unwrap().model()),
            ["B", "A", "-A1"]
        );
        assert_eq!(app.get::<ItemsTree>(t).unwrap().selected(), Some(0));
        let rh = app.get::<ItemsTree>(t).unwrap().row_height;
        // B dragged onto the middle of A1 (row 2).
        app.with_taken_as::<ItemsTree, _>(t, |app, t| {
            t.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 40,
                    y: 5,
                },
            );
            t.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: 40,
                    y: rh + 5,
                },
            );
            t.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: 40,
                    y: 2 * rh + rh / 2,
                },
            );
            t.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 40,
                    y: 2 * rh + rh / 2,
                },
            );
        });
        assert_eq!(
            shape(app.get::<ItemsTree>(t).unwrap().model()),
            ["A", "-A1", "--B"]
        );
        assert_eq!(app.get::<ItemsTree>(t).unwrap().selected(), Some(2));
    }
}
