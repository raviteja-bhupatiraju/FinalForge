//! `TreeView` and its nodes.

use std::cmp::Ordering;

use super::*;
use crate::lineedit::{LineChange, LineEditor};
use crate::ownerdraw::{DrawItemArgs, OwnerDrawState, PaintEvent};
use crate::stdctrls::CheckBoxState;

// ---------------------------------------------------------------------------
// TreeView
// ---------------------------------------------------------------------------

/// Names a node of a [`TreeNodes`]: its slot, and above [`SLOT_BITS`] how
/// often the slot was reused.  Stays valid until the node is deleted, and
/// never names another one after that (`clear` starts again from 0).  At most
/// 31 bits, for the interfaces that take an `i32` or `u32`.
pub type NodeId = usize;

const SLOT_BITS: u32 = 24;
const SLOT_MASK: usize = (1 << SLOT_BITS) - 1;
/// A slot reused this often is not reused again.
const MAX_REUSE: u8 = 127;

crate::ccl_enum! {
    /// Where [`TreeNodes::move_to`] puts a node, relative to the target
    /// (`TNodeAttachMode`).
    pub enum NodeAttachMode {
        /// The last sibling of the target.
        Add => "naAdd",
        /// The first sibling of the target.
        AddFirst => "naAddFirst",
        /// The last child of the target.
        AddChild => "naAddChild",
        /// The first child of the target.
        AddChildFirst => "naAddChildFirst",
        /// Just before the target.
        Insert => "naInsert",
    }
}

crate::ccl_enum! {
    /// `MultiSelectStyle`: how the mouse and keyboard extend a multiple
    /// selection.
    pub enum MultiSelectStyle {
        /// Ctrl+click adds or removes a node.
        ControlSelect => "msControlSelect",
        /// Shift+click (and Shift+arrows) selects a range.
        ShiftSelect => "msShiftSelect",
        /// A range covers the visible nodes only (always so here).
        VisibleOnly => "msVisibleOnly",
        /// A range covers the siblings of the first node only.
        SiblingOnly => "msSiblingOnly",
    }
}
pub type MultiSelectStyles = EnumSet<MultiSelectStyle>;

crate::ccl_enum! {
    /// `SortType` of a tree: what keeps the nodes sorted (`TSortType`).
    pub enum TreeSortType {
        None => "stNone",
        Data => "stData",
        Text => "stText",
        Both => "stBoth",
    }
}

crate::ccl_enum! {
    /// What a point of a tree view is on (`THitTest`).
    pub enum TreeHitTest {
        Nowhere => "htNowhere",
        /// Left of the node, in its indentation.
        OnIndent => "htOnIndent",
        OnButton => "htOnButton",
        /// The check box or state picture.
        OnStateIcon => "htOnStateIcon",
        OnIcon => "htOnIcon",
        OnLabel => "htOnLabel",
        /// Right of the text, on the node's row.
        OnRight => "htOnRight",
    }
}

/// `TTreeNode`.
#[derive(Clone, Debug)]
pub struct TreeNode {
    pub text: String,
    pub image_index: i32,
    pub selected_index: i32,
    /// Application data (`TTreeNode.Data`), e.g. a component index.
    pub data: u64,
    pub expanded: bool,
    /// `StateIndex`: the picture from `StateImages`; -1 for none.
    pub state_index: i32,
    /// `CheckState` (shown when the tree has `CheckBoxes`).
    pub check_state: CheckBoxState,
    /// `Bold`: the text is drawn bold.
    pub bold: bool,
    /// `Enabled`: a disabled node is grayed and cannot be selected.
    pub enabled: bool,
    /// `HasChildren` before the children exist: the node shows its expand
    /// button, and expanding it fires `OnExpanding`, where the children are
    /// added (lazy loading).
    pub lazy: bool,
    /// The text color (`None`: the tree's); the selection's colors win.
    pub font_color: Option<Color>,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    alive: bool,
    /// How often the slot was reused.
    reused: u8,
}

impl Default for TreeNode {
    fn default() -> Self {
        TreeNode {
            text: String::new(),
            image_index: -1,
            selected_index: -1,
            data: 0,
            expanded: false,
            state_index: -1,
            check_state: CheckBoxState::Unchecked,
            bold: false,
            enabled: true,
            lazy: false,
            font_color: None,
            parent: None,
            children: Vec::new(),
            alive: false,
            reused: 0,
        }
    }
}

impl TreeNode {
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
    /// `HasChildren`: children, or the promise of them ([`TreeNode::lazy`]).
    pub fn has_children(&self) -> bool {
        !self.children.is_empty() || self.lazy
    }
    /// `Checked`: the check state is `Checked`.
    pub fn checked(&self) -> bool {
        self.check_state == CheckBoxState::Checked
    }
}

/// Sorts `v` stably by `cmp` (a merge sort: an inconsistent comparison
/// from a handler gives some order, never a panic).
fn merge_sort<T: Copy>(v: &[T], cmp: &mut dyn FnMut(T, T) -> Ordering) -> Vec<T> {
    if v.len() <= 1 {
        return v.to_vec();
    }
    let (a, b) = v.split_at(v.len() / 2);
    let (a, b) = (merge_sort(a, cmp), merge_sort(b, cmp));
    let mut out = Vec::with_capacity(v.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if cmp(b[j], a[i]) == Ordering::Less {
            out.push(b[j]);
            j += 1;
        } else {
            out.push(a[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// The nodes by slot (indexed by the id of a live one).
#[derive(Clone, Debug, Default)]
struct Slots(Vec<TreeNode>);

impl Slots {
    /// Node `id`, while it is alive.
    fn get(&self, id: NodeId) -> Option<&TreeNode> {
        let n = self.0.get(id & SLOT_MASK)?;
        (n.alive && usize::from(n.reused) == id >> SLOT_BITS).then_some(n)
    }
}
impl std::ops::Index<NodeId> for Slots {
    type Output = TreeNode;
    fn index(&self, id: NodeId) -> &TreeNode {
        &self.0[id & SLOT_MASK]
    }
}
impl std::ops::IndexMut<NodeId> for Slots {
    fn index_mut(&mut self, id: NodeId) -> &mut TreeNode {
        &mut self.0[id & SLOT_MASK]
    }
}

/// `TTreeNodes`: the node arena of a [`TreeView`].
#[derive(Clone, Debug, Default)]
pub struct TreeNodes {
    nodes: Slots,
    roots: Vec<NodeId>,
    /// The ids the slots of deleted nodes get next.
    free: Vec<NodeId>,
    /// Bumped by `clear`, which makes node ids reusable.
    generation: u64,
    /// The nodes alive (CTRLS-23: `count` is not a walk over every node ever made).
    live: usize,
    /// Cached [`TreeNodes::visible_rows`].  Dropped by every `&mut self`
    /// method that can change the shape or `expanded` flags (`get_mut`
    /// included, since it hands out the flags), and by the in-module code
    /// that writes `nodes` directly.
    rows_cache: RowsCache,
}

/// Interior-mutable cache of the visible rows (several readers take `&self`).
#[derive(Default)]
struct RowsCache(std::sync::Mutex<Option<VisibleRows>>);

/// The visible rows: each node and its depth.
type VisibleRows = std::sync::Arc<Vec<(NodeId, usize)>>;

impl Clone for RowsCache {
    fn clone(&self) -> Self {
        RowsCache(std::sync::Mutex::new(self.get()))
    }
}
impl std::fmt::Debug for RowsCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RowsCache")
    }
}
impl RowsCache {
    fn get(&self) -> Option<std::sync::Arc<Vec<(NodeId, usize)>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn set(&self, v: std::sync::Arc<Vec<(NodeId, usize)>>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
    }
    fn clear(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl TreeNodes {
    /// `AddChild(parent, text)`; `None` adds a root node.
    pub fn add(&mut self, parent: Option<NodeId>, text: impl Into<String>) -> NodeId {
        let parent = parent.filter(|p| self.is_alive(*p));
        let at = self.siblings_of(parent).len();
        self.add_at(parent, at, text.into())
    }
    /// `AddChildFirst(parent, text)`: the first child (or root).
    pub fn add_first(&mut self, parent: Option<NodeId>, text: impl Into<String>) -> NodeId {
        let parent = parent.filter(|p| self.is_alive(*p));
        self.add_at(parent, 0, text.into())
    }
    /// `Insert(before, text)`: a sibling just before `before`.
    pub fn insert(&mut self, before: NodeId, text: impl Into<String>) -> NodeId {
        if !self.is_alive(before) {
            return self.add(None, text);
        }
        let parent = self.nodes[before].parent;
        let at = self.index(before).unwrap_or(0);
        self.add_at(parent, at, text.into())
    }
    fn add_at(&mut self, parent: Option<NodeId>, at: usize, text: String) -> NodeId {
        self.rows_cache.clear();
        let id = self.free.pop().unwrap_or(self.nodes.0.len());
        let node = TreeNode {
            text,
            parent,
            alive: true,
            reused: (id >> SLOT_BITS) as u8,
            ..Default::default()
        };
        if let Some(slot) = self.nodes.0.get_mut(id & SLOT_MASK) {
            *slot = node;
        } else {
            assert!(id <= SLOT_MASK, "a tree holds at most {SLOT_MASK} nodes");
            self.nodes.0.push(node);
        }
        self.live += 1;
        let sibs = self.siblings_mut(parent);
        let at = at.min(sibs.len());
        sibs.insert(at, id);
        id
    }
    fn siblings_of(&self, parent: Option<NodeId>) -> &Vec<NodeId> {
        match parent {
            Some(p) => &self.nodes[p].children,
            None => &self.roots,
        }
    }
    fn siblings_mut(&mut self, parent: Option<NodeId>) -> &mut Vec<NodeId> {
        match parent {
            Some(p) => &mut self.nodes[p].children,
            None => &mut self.roots,
        }
    }
    pub fn clear(&mut self) {
        self.nodes.0.clear();
        self.roots.clear();
        self.free.clear();
        self.live = 0;
        self.rows_cache.clear();
        self.generation += 1;
    }
    pub fn is_alive(&self, id: NodeId) -> bool {
        self.nodes.get(id).is_some()
    }
    /// Deletes `id` and its descendants.
    pub fn delete(&mut self, id: NodeId) {
        if !self.is_alive(id) {
            return;
        }
        self.rows_cache.clear();
        let parent = self.nodes[id].parent;
        self.siblings_mut(parent).retain(|c| *c != id);
        let mut doomed = vec![id];
        while let Some(id) = doomed.pop() {
            // CTRLS-23: a deleted node keeps no payload.
            let reused = self.nodes[id].reused;
            let gone = TreeNode {
                reused,
                ..Default::default()
            };
            doomed.extend(std::mem::replace(&mut self.nodes[id], gone).children);
            if reused < MAX_REUSE {
                self.free.push(id + (1 << SLOT_BITS));
            }
            self.live -= 1;
        }
    }
    pub fn get(&self, id: NodeId) -> Option<&TreeNode> {
        self.nodes.get(id)
    }
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut TreeNode> {
        self.rows_cache.clear();
        self.is_alive(id).then(|| &mut self.nodes[id])
    }
    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }
    pub fn count(&self) -> usize {
        self.live
    }
    pub fn level(&self, id: NodeId) -> usize {
        let mut d = 0;
        let mut cur = self.get(id).and_then(|n| n.parent);
        while let Some(p) = cur {
            d += 1;
            cur = self.get(p).and_then(|n| n.parent);
        }
        d
    }
    /// The first live node with `text` (depth first).
    pub fn find(&self, text: &str) -> Option<NodeId> {
        self.iter_depth_first()
            .find(|(id, _)| self.nodes[*id].text == text)
            .map(|(id, _)| id)
    }
    /// The first live node with `data`.
    pub fn find_data(&self, data: u64) -> Option<NodeId> {
        self.iter_depth_first()
            .find(|(id, _)| self.nodes[*id].data == data)
            .map(|(id, _)| id)
    }
    /// Every node with its level, depth first.
    pub fn iter_depth_first(&self) -> impl Iterator<Item = (NodeId, usize)> + '_ {
        let mut out = Vec::new();
        fn walk(n: &TreeNodes, ids: &[NodeId], depth: usize, out: &mut Vec<(NodeId, usize)>) {
            for id in ids {
                out.push((*id, depth));
                walk(n, &n.nodes[*id].children, depth + 1, out);
            }
        }
        walk(self, &self.roots, 0, &mut out);
        out.into_iter()
    }
    /// The rows a tree view shows: nodes whose ancestors are all expanded.
    pub fn visible_rows(&self) -> std::sync::Arc<Vec<(NodeId, usize)>> {
        if let Some(c) = self.rows_cache.get() {
            return c;
        }
        let mut out = Vec::new();
        fn walk(n: &TreeNodes, ids: &[NodeId], depth: usize, out: &mut Vec<(NodeId, usize)>) {
            for id in ids {
                out.push((*id, depth));
                if n.nodes[*id].expanded {
                    walk(n, &n.nodes[*id].children, depth + 1, out);
                }
            }
        }
        walk(self, &self.roots, 0, &mut out);
        let out = std::sync::Arc::new(out);
        self.rows_cache.set(out.clone());
        out
    }
    /// Whether `id` is the last of its siblings.
    pub fn is_last_sibling(&self, id: NodeId) -> bool {
        let Some(n) = self.get(id) else { return false };
        self.siblings_of(n.parent).last() == Some(&id)
    }

    // ---- navigation (`TTreeNode.GetNext`, ...) ----------------------------

    /// `Index`: the position among its siblings.
    pub fn index(&self, id: NodeId) -> Option<usize> {
        let n = self.get(id)?;
        self.siblings_of(n.parent).iter().position(|c| *c == id)
    }
    /// `AbsoluteIndex`: the position in the whole tree, depth first.
    pub fn absolute_index(&self, id: NodeId) -> Option<usize> {
        self.iter_depth_first().position(|(n, _)| n == id)
    }
    pub fn get_first_child(&self, id: NodeId) -> Option<NodeId> {
        self.get(id)?.children.first().copied()
    }
    pub fn get_last_child(&self, id: NodeId) -> Option<NodeId> {
        self.get(id)?.children.last().copied()
    }
    pub fn get_next_sibling(&self, id: NodeId) -> Option<NodeId> {
        let i = self.index(id)?;
        self.siblings_of(self.nodes[id].parent).get(i + 1).copied()
    }
    pub fn get_prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        let i = self.index(id)?;
        i.checked_sub(1)
            .and_then(|i| self.siblings_of(self.nodes[id].parent).get(i).copied())
    }
    /// `GetNext`: the next node depth first (expanded or not).
    pub fn get_next(&self, id: NodeId) -> Option<NodeId> {
        if let Some(c) = self.get_first_child(id) {
            return Some(c);
        }
        let mut cur = Some(id);
        while let Some(c) = cur {
            if let Some(s) = self.get_next_sibling(c) {
                return Some(s);
            }
            cur = self.get(c)?.parent;
        }
        None
    }
    /// `GetPrev`: the previous node depth first.
    pub fn get_prev(&self, id: NodeId) -> Option<NodeId> {
        match self.get_prev_sibling(id) {
            Some(mut s) => {
                while let Some(l) = self.get_last_child(s) {
                    s = l;
                }
                Some(s)
            }
            None => self.get(id)?.parent,
        }
    }
    /// `GetNextVisible`: the next row of the tree as shown.
    pub fn get_next_visible(&self, id: NodeId) -> Option<NodeId> {
        let rows = self.visible_rows();
        let i = rows.iter().position(|(n, _)| *n == id)?;
        rows.get(i + 1).map(|r| r.0)
    }
    /// `GetPrevVisible`.
    pub fn get_prev_visible(&self, id: NodeId) -> Option<NodeId> {
        let rows = self.visible_rows();
        let i = rows.iter().position(|(n, _)| *n == id)?;
        i.checked_sub(1).map(|i| rows[i].0)
    }
    /// Whether `a` is an ancestor of `b`.
    pub fn is_ancestor(&self, a: NodeId, b: NodeId) -> bool {
        let mut cur = self.get(b).and_then(|n| n.parent);
        while let Some(p) = cur {
            if p == a {
                return true;
            }
            cur = self.get(p).and_then(|n| n.parent);
        }
        false
    }
    /// `MoveTo(target, mode)`: moves `id` (with its subtree) relative to
    /// `target` (`None`: among the roots).  `false` when either node is
    /// gone or the target is inside the moved subtree.
    pub fn move_to(&mut self, id: NodeId, target: Option<NodeId>, mode: NodeAttachMode) -> bool {
        if !self.is_alive(id) {
            return false;
        }
        if let Some(t) = target
            && (!self.is_alive(t) || t == id || self.is_ancestor(id, t))
        {
            return false;
        }
        self.rows_cache.clear();
        let old = self.nodes[id].parent;
        self.siblings_mut(old).retain(|c| *c != id);
        let (parent, at) = match (mode, target) {
            (
                NodeAttachMode::AddFirst | NodeAttachMode::AddChildFirst | NodeAttachMode::Insert,
                None,
            ) => (None, 0),
            (_, None) => (None, usize::MAX),
            (NodeAttachMode::Add, Some(t)) => (self.nodes[t].parent, usize::MAX),
            (NodeAttachMode::AddFirst, Some(t)) => (self.nodes[t].parent, 0),
            (NodeAttachMode::AddChild, Some(t)) => (Some(t), usize::MAX),
            (NodeAttachMode::AddChildFirst, Some(t)) => (Some(t), 0),
            (NodeAttachMode::Insert, Some(t)) => (self.nodes[t].parent, self.index(t).unwrap_or(0)),
        };
        let sibs = self.siblings_mut(parent);
        let at = at.min(sibs.len());
        sibs.insert(at, id);
        self.nodes[id].parent = parent;
        true
    }

    // ---- check boxes ------------------------------------------------------

    /// Sets the check state of `id`; with `cascade` the descendants take
    /// it too and the ancestors become checked, unchecked or grayed after
    /// their children.
    pub fn set_check_state(&mut self, id: NodeId, state: CheckBoxState, cascade: bool) {
        if !self.is_alive(id) {
            return;
        }
        self.nodes[id].check_state = state;
        if !cascade {
            return;
        }
        if state != CheckBoxState::Grayed {
            let mut stack = self.nodes[id].children.clone();
            while let Some(c) = stack.pop() {
                self.nodes[c].check_state = state;
                stack.extend_from_slice(&self.nodes[c].children);
            }
        }
        let mut cur = self.nodes[id].parent;
        while let Some(p) = cur {
            let states: Vec<CheckBoxState> = self.nodes[p]
                .children
                .iter()
                .map(|c| self.nodes[*c].check_state)
                .collect();
            self.nodes[p].check_state = if states.iter().all(|s| *s == CheckBoxState::Checked) {
                CheckBoxState::Checked
            } else if states.iter().all(|s| *s == CheckBoxState::Unchecked) {
                CheckBoxState::Unchecked
            } else {
                CheckBoxState::Grayed
            };
            cur = self.nodes[p].parent;
        }
    }

    // ---- sorting ----------------------------------------------------------

    /// Sorts the children of `parent` (`None`: the roots) by `cmp`, stably,
    /// and with `recurse` every level below too.
    pub fn sort_children(
        &mut self,
        parent: Option<NodeId>,
        recurse: bool,
        cmp: &mut dyn FnMut(&TreeNode, &TreeNode) -> Ordering,
    ) {
        if parent.is_some_and(|p| !self.is_alive(p)) {
            return;
        }
        self.rows_cache.clear();
        let ids = self.siblings_of(parent).clone();
        let sorted = {
            let nodes = &self.nodes;
            merge_sort(&ids, &mut |a, b| cmp(&nodes[a], &nodes[b]))
        };
        *self.siblings_mut(parent) = sorted.clone();
        if recurse {
            for c in sorted {
                self.sort_children(Some(c), true, cmp);
            }
        }
    }

    // ---- streaming --------------------------------------------------------

    /// The `.rfm` form: one line per node, indented by one tab per level,
    /// with the node's [`item_attrs`] (`ImageIndex`, `SelectedIndex`,
    /// `Expanded`, `StateIndex`, `Checked`, `Bold`, `Enabled`,
    /// `HasChildren`) when they are not the defaults.
    pub fn to_lines(&self) -> Vec<String> {
        self.iter_depth_first()
            .map(|(id, d)| {
                let n = &self.nodes[id];
                let check = match n.check_state {
                    CheckBoxState::Unchecked => 0,
                    CheckBoxState::Checked => 1,
                    CheckBoxState::Grayed => 2,
                };
                let attrs = [
                    ("ImageIndex", n.image_index, -1),
                    ("SelectedIndex", n.selected_index, -1),
                    ("Expanded", n.expanded as i32, 0),
                    ("StateIndex", n.state_index, -1),
                    ("Checked", check, 0),
                    ("Bold", n.bold as i32, 0),
                    ("Enabled", n.enabled as i32, 1),
                    ("HasChildren", (n.lazy && n.children.is_empty()) as i32, 0),
                ];
                format!("{}{}{}", "\t".repeat(d), n.text, join_item_attrs(&attrs))
            })
            .collect()
    }
    /// Rebuilds the nodes from [`TreeNodes::to_lines`] output (tabs or two
    /// spaces per level).
    pub fn set_lines(&mut self, lines: &[String]) {
        self.clear();
        let mut stack: Vec<NodeId> = Vec::new();
        for line in lines {
            let mut depth = 0;
            let mut rest = line.as_str();
            loop {
                if let Some(r) = rest.strip_prefix('\t') {
                    rest = r;
                } else if let Some(r) = rest.strip_prefix("  ") {
                    rest = r;
                } else {
                    break;
                }
                depth += 1;
            }
            stack.truncate(depth.min(stack.len()));
            let parent = stack.last().copied();
            let (text, attrs) = split_item_attrs(rest);
            let id = self.add(parent, text);
            let n = &mut self.nodes[id];
            for (k, v) in attrs {
                match k {
                    "ImageIndex" => n.image_index = v,
                    "SelectedIndex" => n.selected_index = v,
                    "Expanded" => n.expanded = v != 0,
                    "StateIndex" => n.state_index = v,
                    "Checked" => {
                        n.check_state = match v {
                            1 => CheckBoxState::Checked,
                            2 => CheckBoxState::Grayed,
                            _ => CheckBoxState::Unchecked,
                        }
                    }
                    "Bold" => n.bold = v != 0,
                    "Enabled" => n.enabled = v != 0,
                    "HasChildren" => n.lazy = v != 0,
                    _ => {}
                }
            }
            stack.push(id);
        }
        self.rows_cache.clear();
    }
    /// `SaveToFile`: the node texts, one per line, indented by one tab per
    /// level.
    pub fn save_to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        let mut s = String::new();
        for (id, d) in self.iter_depth_first() {
            s.push_str(&"\t".repeat(d));
            s.push_str(&self.nodes[id].text);
            s.push('\n');
        }
        std::fs::write(path, s)
    }
    /// `LoadFromFile`: replaces the nodes with an indented text file (tabs
    /// or two spaces per level).
    pub fn load_from_file(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let s = std::fs::read_to_string(path)?;
        let lines: Vec<String> = s
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .filter(|l| !l.trim().is_empty())
            .collect();
        self.set_lines(&lines);
        Ok(())
    }
}

/// `OnChange`, `OnExpanded`, `OnCollapsed`, `OnAddition`, `OnDeletion`:
/// the node concerned.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeNodeArgs {
    pub node: Option<NodeId>,
}

/// `OnExpanding` / `OnCollapsing`: set `allow` to false to refuse.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeExpandArgs {
    pub node: NodeId,
    pub allow: bool,
}

/// `OnChanging`: the selection is about to move to `node`; clear `allow`
/// to keep it where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeChangingArgs {
    pub node: Option<NodeId>,
    pub allow: bool,
}

/// `OnEditing`: the user is about to edit `node`'s text; clear `allow` to
/// refuse.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeEditingArgs {
    pub node: NodeId,
    pub allow: bool,
}

/// `OnEdited`: the edit of `node` ended with `text`, which the handler may
/// change; the node takes it afterwards.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeEditedArgs {
    pub node: NodeId,
    pub text: String,
}

/// `OnCheckStateChanged`: the user checked or unchecked `node`.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeCheckArgs {
    pub node: NodeId,
    pub state: CheckBoxState,
}

/// `OnCompare`: how `node1` sorts against `node2`; `compare` comes as the
/// text comparison (negative, 0, positive) for the handler to change.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeCompareArgs {
    pub node1: NodeId,
    pub node2: NodeId,
    pub compare: i32,
}

/// `OnGetImageIndex` / `OnGetSelectedIndex` (paint time): the picture
/// `node` shows; the handler may change `image_index`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeImageArgs {
    pub node: NodeId,
    pub image_index: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TreeDrag {
    Thumb { grab: i32 },
}

/// `on_item_drag` (with [`TreeView::set_allow_item_drag`]): a node dragged
/// out of the tree, for its owner to drop somewhere (an explorer's item on
/// a designer).  `pos` is the mouse in the form's client coordinates.  The
/// phases are the tab drag's: `Begin` (setting `allow` false refuses the
/// drag, the press stays a click), `Move`, `Drop` (the button went up) and
/// `Cancel` (Escape).  The tree moves nothing itself.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeItemDragArgs {
    pub phase: super::pages::TabDragPhase,
    pub node: NodeId,
    pub pos: Point,
    pub allow: bool,
}

/// How far the mouse moves, button down, before an item drag starts.
const ITEM_DRAG_START: i32 = 5;

/// The horizontal parts of a row: where the state box, the picture and the
/// label start, and where the label ends.
#[derive(Clone, Copy, Debug)]
struct RowParts {
    state: i32,
    icon: i32,
    label: i32,
    label_right: i32,
}

/// `TreeView`.
#[derive(Debug)]
pub struct TreeView {
    pub ctl: ControlBase,
    pub items: TreeNodes,
    selected: Option<NodeId>,
    top: usize,
    /// The `items` generation `selected` and `top` belong to.
    seen_generation: u64,
    pub images: Option<ComponentId>,
    /// `StateImages`: the pictures of the nodes' `StateIndex` (or of the
    /// check boxes: 1 unchecked, 2 checked, 3 grayed).
    pub state_images: Option<ComponentId>,
    pub(crate) indent: i32,
    pub(crate) item_height: i32,
    pub(crate) show_lines: bool,
    pub(crate) show_buttons: bool,
    pub(crate) show_root: bool,
    pub(crate) row_select: bool,
    pub(crate) hide_selection: bool,
    pub(crate) hot_track: bool,
    /// Thin overlay scroll bar (the design tokens' look): no layout space, shown while the pointer is over the tree.
    overlay_sb: bool,
    sb_inside: bool,
    sb_hover: bool,
    /// The overlay bar's last activity (the pointer over it, a scroll): it
    /// fades out [`SB_IDLE_MS`] after it.  `sb_seen_top` notices scrolls.
    sb_last: std::cell::Cell<Option<std::time::Instant>>,
    sb_seen_top: std::cell::Cell<usize>,
    pub(crate) multi_select: bool,
    pub(crate) multi_select_style: MultiSelectStyles,
    /// The selected nodes of a multi-select tree, in selection order.
    selections: Vec<NodeId>,
    /// Where a Shift range starts.
    anchor: Option<NodeId>,
    pub(crate) read_only: bool,
    editing: Option<(NodeId, LineEditor)>,
    pub(crate) checkboxes: bool,
    pub(crate) cascade_checks: bool,
    pub(crate) sort_type: TreeSortType,
    pub(crate) right_click_select: bool,
    pub(crate) auto_expand: bool,
    pub(crate) tool_tips: bool,
    update_count: u32,
    hot: Option<NodeId>,
    drag: Option<TreeDrag>,
    /// Nodes can be dragged out (`on_item_drag`).
    allow_item_drag: bool,
    /// The node pressed and where (an item drag starts when the mouse
    /// moves far enough).
    item_press: Option<(NodeId, Point)>,
    /// A press on a node of a multiple selection, which a plain click
    /// collapses to that node only once the button is released without a
    /// drag (so the whole selection can be dragged out).
    item_collapse: Option<NodeId>,
    /// The node being dragged out, and the cursor to put back.
    item_drag: Option<(NodeId, Cursor)>,
    /// A node dragged out of the tree; see [`TreeItemDragArgs`].
    pub on_item_drag: Event<TreeItemDragArgs>,
    pub on_change: Event<TreeNodeArgs>,
    pub on_changing: Event<TreeChangingArgs>,
    pub on_expanding: Event<TreeExpandArgs>,
    pub on_collapsing: Event<TreeExpandArgs>,
    pub on_expanded: Event<TreeNodeArgs>,
    pub on_collapsed: Event<TreeNodeArgs>,
    pub on_addition: Event<TreeNodeArgs>,
    pub on_deletion: Event<TreeNodeArgs>,
    pub on_editing: Event<TreeEditingArgs>,
    pub on_edited: Event<TreeEditedArgs>,
    pub on_check_state_changed: Event<TreeCheckArgs>,
    pub on_compare: Event<TreeCompareArgs>,
    /// `OnCustomDrawItem` (paint time): `index` is the node; a handler that
    /// sets `handled` drew the row's content itself.
    pub on_custom_draw_item: PaintEvent<DrawItemArgs>,
    pub on_get_image_index: PaintEvent<NodeImageArgs>,
    pub on_get_selected_index: PaintEvent<NodeImageArgs>,
}

impl Default for TreeView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 97);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        TreeView {
            ctl,
            items: TreeNodes::default(),
            selected: None,
            top: 0,
            seen_generation: 0,
            images: None,
            state_images: None,
            indent: 19,
            item_height: 18,
            show_lines: true,
            show_buttons: true,
            show_root: true,
            row_select: false,
            hide_selection: false,
            hot_track: false,
            overlay_sb: false,
            sb_inside: false,
            sb_hover: false,
            sb_last: std::cell::Cell::new(None),
            sb_seen_top: std::cell::Cell::new(0),
            multi_select: false,
            multi_select_style: MultiSelectStyles::of(&[MultiSelectStyle::ControlSelect]),
            selections: Vec::new(),
            anchor: None,
            read_only: false,
            editing: None,
            checkboxes: false,
            cascade_checks: true,
            sort_type: TreeSortType::None,
            right_click_select: true,
            auto_expand: false,
            tool_tips: true,
            update_count: 0,
            hot: None,
            drag: None,
            allow_item_drag: false,
            item_press: None,
            item_collapse: None,
            item_drag: None,
            on_item_drag: Event::new(),
            on_change: Event::new(),
            on_changing: Event::new(),
            on_expanding: Event::new(),
            on_collapsing: Event::new(),
            on_expanded: Event::new(),
            on_collapsed: Event::new(),
            on_addition: Event::new(),
            on_deletion: Event::new(),
            on_editing: Event::new(),
            on_edited: Event::new(),
            on_check_state_changed: Event::new(),
            on_compare: Event::new(),
            on_custom_draw_item: PaintEvent::new(),
            on_get_image_index: PaintEvent::new(),
            on_get_selected_index: PaintEvent::new(),
        }
    }
}

impl TreeView {
    /// Nodes can be dragged out of the tree: a press on a node and a move
    /// past a few pixels fires [`on_item_drag`](Self::on_item_drag)
    /// (`Begin`, `Move`, then `Drop` or, on Escape, `Cancel`); a press
    /// without a move is a plain click.  Off by default.  (A dragging tree
    /// edits no label in place: a second click does not start an edit.)
    pub fn set_allow_item_drag(&mut self, on: bool) {
        self.allow_item_drag = on;
        if !on {
            self.item_press = None;
            self.item_collapse = None;
        }
    }

    pub fn allow_item_drag(&self) -> bool {
        self.allow_item_drag
    }

    /// The node being dragged out, if any.
    pub fn dragged_item(&self) -> Option<NodeId> {
        self.item_drag.map(|(n, _)| n)
    }

    /// A client point in the form's client coordinates (the tree is taken
    /// out of the application while it handles the mouse: through its
    /// parent).
    fn to_form(&self, app: &App, p: Point) -> Point {
        let (b, o) = (self.ctl.bounds(), self.client_origin());
        let q = p.offset(b.left + o.x, b.top + o.y);
        match self.ctl.parent() {
            Some(parent) => app.client_to_form(parent, q),
            None => q,
        }
    }

    /// Ends an item drag: `on_item_drag` with `phase` (`Drop` or `Cancel`).
    fn end_item_drag(&mut self, app: &mut App, phase: super::pages::TabDragPhase, pos: Point) {
        self.item_press = None;
        // A drag that ran (or was canceled) is not a click: the selection stays.
        self.item_collapse = None;
        let Some((node, cursor)) = self.item_drag.take() else {
            return;
        };
        self.ctl.set_cursor(cursor);
        let mut a = TreeItemDragArgs {
            phase,
            node,
            pos,
            allow: true,
        };
        crate::fire!(self.on_item_drag, app, self, &mut a);
    }

    crate::property! {
        /// `Images`: the image list the nodes draw their `ImageIndex` from.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `StateImages`: the image list of the nodes' `StateIndex`.
        state_images, set_state_images: Option<ComponentId> => Dirty::PAINT;
        /// `Indent`: the horizontal offset of each tree level, in pixels.
        indent, set_indent: i32 => Dirty::PAINT;
        /// `DefaultItemHeight`: the minimum row height, in pixels.
        item_height, set_item_height: i32 => Dirty::PAINT;
        /// `ShowLines`: draw the dotted lines connecting the nodes.
        show_lines, set_show_lines: bool => Dirty::PAINT;
        /// `ShowButtons`: draw the +/- expand buttons.
        show_buttons, set_show_buttons: bool => Dirty::PAINT;
        /// `ShowRoot`: draw lines and buttons for the top-level nodes too.
        show_root, set_show_root: bool => Dirty::PAINT;
        /// `RowSelect`: the selection highlight spans the whole row.
        row_select, set_row_select: bool => Dirty::PAINT;
        /// `HideSelection`: hide the selection while the tree is not focused.
        hide_selection, set_hide_selection: bool => Dirty::PAINT;
        /// `MultiSelectStyle`: what Ctrl and Shift do in a multi-select tree.
        multi_select_style, set_multi_select_style: MultiSelectStyles;
        /// `ReadOnly`: the node texts cannot be edited in place (false
        /// by default, as in the VCL: F2 / a click on the selected node
        /// edits it).
        read_only, set_read_only: bool;
        /// `CheckBoxes`: each node has a check box (`CheckState`).
        checkboxes, set_checkboxes: bool => Dirty::PAINT;
        /// `CascadeChecks`: checking a node checks its subtree, and a parent
        /// shows whether all, none or some (grayed) of its children are.
        cascade_checks, set_cascade_checks: bool;
        /// `RightClickSelect`: the right button selects too.
        right_click_select, set_right_click_select: bool;
        /// `AutoExpand`: selecting a node with the mouse expands it.
        auto_expand, set_auto_expand: bool;
        /// `ToolTips`: show a node's whole text when it is cut off.
        tool_tips, set_tool_tips: bool;
    }
    /// Whether the vertical scroll bar is a thin overlay (the IDE's look) instead of the classic strip.
    /// Overlay in effect: asked for, or the Material look's thin scroll bar.
    fn overlay(&self) -> bool {
        self.overlay_sb || crate::visuals::ml::on()
    }
    pub fn overlay_scrollbar(&self) -> bool {
        self.overlay_sb
    }
    pub fn set_overlay_scrollbar(&mut self, v: bool) {
        if v != self.overlay_sb {
            self.overlay_sb = v;
            self.ctl.invalidate();
        }
    }
    /// `HotTrack`: highlight the node under the mouse.
    pub fn hot_track(&self) -> bool {
        self.hot_track
    }
    /// `HotTrack`: highlight the node under the mouse.
    pub fn set_hot_track(&mut self, v: bool) {
        if v != self.hot_track {
            self.hot_track = v;
            self.hot = None;
            self.ctl.invalidate();
        }
    }
    /// `MultiSelect`: several nodes can be selected (`Selections`).
    pub fn multi_select(&self) -> bool {
        self.multi_select
    }
    pub fn set_multi_select(&mut self, v: bool) {
        if v != self.multi_select {
            self.multi_select = v;
            self.selections = self.selected().into_iter().collect();
            self.ctl.invalidate();
        }
    }
    /// `SortType`: keeps the nodes sorted by text and/or data (sorts now).
    pub fn sort_type(&self) -> TreeSortType {
        self.sort_type
    }
    pub fn set_sort_type(&mut self, v: TreeSortType) {
        self.sort_type = v;
        if v != TreeSortType::None && self.update_count == 0 {
            self.sort_by_type(None, true);
        }
    }
    /// `Items`: the nodes of the tree.
    pub fn items(&self) -> &TreeNodes {
        &self.items
    }
    /// `Items` for changing: adding, deleting or editing nodes repaints the tree.
    pub fn items_mut(&mut self) -> &mut TreeNodes {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        &mut self.items
    }
    fn set_item_lines(&mut self, lines: &[String]) {
        self.items.set_lines(lines);
        self.selected = None;
        self.selections.clear();
        self.anchor = None;
        self.editing = None;
        self.top = 0;
        if self.sort_type != TreeSortType::None {
            self.sort_by_type(None, true);
        }
        self.ctl.invalidate();
    }
    /// `Items.AddChild(parent, text)` with `OnAddition` (and the sort of
    /// `SortType`).
    pub fn add_node(
        &mut self,
        app: &mut App,
        parent: Option<NodeId>,
        text: impl Into<String>,
    ) -> NodeId {
        self.refresh();
        let id = self.items.add(parent, text);
        if self.sort_type != TreeSortType::None && self.update_count == 0 {
            let p = self.items.get(id).and_then(|n| n.parent);
            self.sort_by_type(p, false);
        }
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        let mut a = TreeNodeArgs { node: Some(id) };
        crate::fire!(self.on_addition, app, self, &mut a);
        id
    }
    /// `Node.Delete` with `OnDeletion` for it and every descendant
    /// (children first).
    pub fn delete_node(&mut self, app: &mut App, node: NodeId) {
        self.refresh();
        if !self.items.is_alive(node) {
            return;
        }
        let mut order = Vec::new();
        fn post(n: &TreeNodes, id: NodeId, out: &mut Vec<NodeId>) {
            for c in &n.nodes[id].children {
                post(n, *c, out);
            }
            out.push(id);
        }
        post(&self.items, node, &mut order);
        for id in &order {
            let mut a = TreeNodeArgs { node: Some(*id) };
            crate::fire!(self.on_deletion, app, self, &mut a);
        }
        let had_selection = self.selected().is_some();
        self.items.delete(node);
        let items = &self.items;
        self.editing.take_if(|(n, _)| !items.is_alive(*n));
        self.selections.retain(|n| items.is_alive(*n));
        let lost_selection = had_selection && self.selected().is_none();
        if lost_selection {
            self.selected = None;
        }
        self.clamp_top(app.metrics());
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        if lost_selection {
            let mut a = TreeNodeArgs { node: None };
            crate::fire!(self.on_change, app, self, &mut a);
        }
    }
    /// `BeginUpdate`: changes until the matching `EndUpdate` are not sorted
    /// one by one.
    pub fn begin_update(&mut self) {
        self.update_count += 1;
    }
    /// `EndUpdate`: sorts (`SortType`) and repaints after the last one.
    pub fn end_update(&mut self) {
        self.update_count = self.update_count.saturating_sub(1);
        if self.update_count == 0 {
            if self.sort_type != TreeSortType::None {
                self.sort_by_type(None, true);
            }
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn is_updating(&self) -> bool {
        self.update_count > 0
    }

    // ---- sorting ----------------------------------------------------------

    fn type_compare(sort: TreeSortType, a: &TreeNode, b: &TreeNode) -> Ordering {
        let text = || a.text.to_lowercase().cmp(&b.text.to_lowercase());
        match sort {
            TreeSortType::None => Ordering::Equal,
            TreeSortType::Text => text(),
            TreeSortType::Data => a.data.cmp(&b.data),
            TreeSortType::Both => text().then(a.data.cmp(&b.data)),
        }
    }
    fn sort_by_type(&mut self, parent: Option<NodeId>, recurse: bool) {
        let st = self.sort_type;
        self.items
            .sort_children(parent, recurse, &mut |a, b| Self::type_compare(st, a, b));
        self.ctl.invalidate();
    }
    /// `AlphaSort(recurse)`: sorts the nodes by text, or through `OnCompare`
    /// when it is assigned.
    pub fn alpha_sort(&mut self, app: &mut App, recurse: bool) {
        self.refresh();
        if self.on_compare.is_assigned() {
            self.sort_with_event(app, None, recurse);
        } else {
            self.items.sort_children(None, recurse, &mut |a, b| {
                Self::type_compare(TreeSortType::Text, a, b)
            });
        }
        self.ctl.invalidate();
    }
    fn sort_with_event(&mut self, app: &mut App, parent: Option<NodeId>, recurse: bool) {
        let ids = self.items.siblings_of(parent).clone();
        let sorted = merge_sort(&ids, &mut |a, b| {
            let compare = match Self::type_compare(
                TreeSortType::Text,
                &self.items.nodes[a],
                &self.items.nodes[b],
            ) {
                Ordering::Less => -1,
                Ordering::Equal => 0,
                Ordering::Greater => 1,
            };
            let mut args = TreeCompareArgs {
                node1: a,
                node2: b,
                compare,
            };
            crate::fire!(self.on_compare, app, self, &mut args);
            args.compare.cmp(&0)
        });
        *self.items.siblings_mut(parent) = sorted.clone();
        if recurse {
            for c in sorted {
                self.sort_with_event(app, Some(c), true);
            }
        }
    }
    /// `CustomSort`: sorts the nodes by `cmp` (the roots, and with
    /// `recurse` every level).
    pub fn custom_sort(
        &mut self,
        mut cmp: impl FnMut(&TreeNode, &TreeNode) -> Ordering,
        recurse: bool,
    ) {
        self.refresh();
        self.items.sort_children(None, recurse, &mut cmp);
        self.ctl.invalidate();
    }

    // ---- selection --------------------------------------------------------

    pub fn selected(&self) -> Option<NodeId> {
        self.selected
            .filter(|s| self.items.generation == self.seen_generation && self.items.is_alive(*s))
    }
    /// Selects `node` without firing `OnChange`.
    pub fn set_selected(&mut self, node: Option<NodeId>) {
        self.refresh();
        let node = node.filter(|n| self.items.is_alive(*n));
        if node != self.selected {
            self.selected = node;
            self.selections = node.into_iter().collect();
            self.anchor = node;
            self.ctl.invalidate();
        }
    }
    /// `Selections[]`: the selected nodes (the one `Selected` node when the
    /// tree is not `MultiSelect`).
    pub fn selections(&self) -> Vec<NodeId> {
        if !self.multi_select || self.items.generation != self.seen_generation {
            return self.selected().into_iter().collect();
        }
        self.selections
            .iter()
            .copied()
            .filter(|n| self.items.is_alive(*n))
            .collect()
    }
    /// `SelectionCount`.
    pub fn selection_count(&self) -> usize {
        self.selections().len()
    }
    /// Whether `node` is one of the selected nodes.
    pub fn is_node_selected(&self, node: NodeId) -> bool {
        if self.multi_select && self.items.generation == self.seen_generation {
            self.items.is_alive(node) && self.selections.contains(&node)
        } else {
            self.selected() == Some(node)
        }
    }
    /// `Select(nodes)`: selects exactly `nodes` (the last one becomes
    /// `Selected`), without events.
    pub fn select_nodes(&mut self, nodes: &[NodeId]) {
        self.refresh();
        let nodes: Vec<NodeId> = nodes
            .iter()
            .copied()
            .filter(|n| self.items.is_alive(*n))
            .collect();
        if !self.multi_select {
            self.set_selected(nodes.last().copied());
            return;
        }
        self.selected = nodes.last().copied();
        self.anchor = nodes.first().copied();
        self.selections = nodes;
        self.ctl.invalidate();
    }
    /// `ClearSelection`.
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selections.clear();
        self.anchor = None;
        self.ctl.invalidate();
    }
    /// Asks `OnChanging` whether the selection may move to `node`.
    fn change_allowed(&mut self, app: &mut App, node: Option<NodeId>) -> bool {
        let mut a = TreeChangingArgs { node, allow: true };
        crate::fire!(self.on_changing, app, self, &mut a);
        a.allow
    }
    /// Selects `node` (only it), scrolls it into view and fires `OnChange`
    /// (after `OnChanging`, which may refuse).
    pub fn select(&mut self, app: &mut App, node: Option<NodeId>) {
        self.refresh();
        let node = node.filter(|n| self.items.is_alive(*n));
        if node == self.selected {
            if self.multi_select && self.selections != node.into_iter().collect::<Vec<_>>() {
                self.selections = node.into_iter().collect();
                self.anchor = node;
                self.ctl.invalidate();
            }
            return;
        }
        if !self.change_allowed(app, node) {
            return;
        }
        self.selected = node;
        self.selections = node.into_iter().collect();
        self.anchor = node;
        if let Some(n) = node {
            self.make_visible(app.metrics(), n);
        }
        self.ctl.invalidate();
        let mut args = TreeNodeArgs { node };
        crate::fire!(self.on_change, app, self, &mut args);
    }
    /// A click or arrow key on `node` with `shift`: a plain selection, a
    /// Ctrl toggle or a Shift range in a multi-select tree.
    fn select_with(&mut self, app: &mut App, node: NodeId, shift: ShiftState) {
        let ctrl = self.multi_select
            && self
                .multi_select_style
                .contains(MultiSelectStyle::ControlSelect)
            && shift.contains(ShiftKey::Ctrl);
        let range = self.multi_select
            && self
                .multi_select_style
                .contains(MultiSelectStyle::ShiftSelect)
            && shift.contains(ShiftKey::Shift);
        if !ctrl && !range {
            self.select(app, Some(node));
            return;
        }
        if self.selected != Some(node) && !self.change_allowed(app, Some(node)) {
            return;
        }
        self.selections.retain(|n| self.items.is_alive(*n));
        if ctrl {
            match self.selections.iter().position(|n| *n == node) {
                Some(i) => {
                    self.selections.remove(i);
                }
                None => self.selections.push(node),
            }
            self.anchor = Some(node);
        } else {
            let anchor = self
                .anchor
                .filter(|a| self.items.is_alive(*a))
                .or(self.selected())
                .unwrap_or(node);
            let rows = self.items.visible_rows();
            let a = rows.iter().position(|(n, _)| *n == anchor);
            let b = rows.iter().position(|(n, _)| *n == node);
            if let (Some(a), Some(b)) = (a, b) {
                let parent = self.items.get(anchor).and_then(|n| n.parent);
                let siblings = self
                    .multi_select_style
                    .contains(MultiSelectStyle::SiblingOnly);
                let (lo, hi) = (a.min(b), a.max(b));
                let mut sel: Vec<NodeId> = rows[lo..=hi]
                    .iter()
                    .map(|r| r.0)
                    .filter(|n| !siblings || self.items.get(*n).and_then(|x| x.parent) == parent)
                    .collect();
                if a > b {
                    sel.reverse();
                }
                self.selections = sel;
            }
            self.anchor = Some(anchor);
        }
        let changed = self.selected != Some(node);
        self.selected = Some(node);
        self.make_visible(app.metrics(), node);
        self.ctl.invalidate();
        if changed {
            let mut args = TreeNodeArgs { node: Some(node) };
            crate::fire!(self.on_change, app, self, &mut args);
        }
    }

    // ---- check boxes ------------------------------------------------------

    /// `CheckState` of `node`.
    pub fn check_state(&self, node: NodeId) -> CheckBoxState {
        self.items
            .get(node)
            .map_or(CheckBoxState::Unchecked, |n| n.check_state)
    }
    /// Sets the check state of `node` (cascading with `CascadeChecks`) and
    /// fires `OnCheckStateChanged`.
    pub fn set_check_state(&mut self, app: &mut App, node: NodeId, state: CheckBoxState) {
        if !self.items.is_alive(node) {
            return;
        }
        self.items.set_check_state(node, state, self.cascade_checks);
        self.ctl.invalidate();
        let mut a = TreeCheckArgs { node, state };
        crate::fire!(self.on_check_state_changed, app, self, &mut a);
    }
    /// What a click on the check box (or Space) does: checked becomes
    /// unchecked, anything else checked.
    pub fn toggle_check(&mut self, app: &mut App, node: NodeId) {
        if !self.items.get(node).is_some_and(|n| n.enabled) {
            return;
        }
        let next = if self.check_state(node) == CheckBoxState::Checked {
            CheckBoxState::Unchecked
        } else {
            CheckBoxState::Checked
        };
        self.set_check_state(app, node, next);
    }

    // ---- label editing ----------------------------------------------------

    /// `IsEditing`.
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }
    /// The node being edited and the editor's text.
    pub fn edit_text(&self) -> Option<(NodeId, String)> {
        self.editing.as_ref().map(|(n, e)| (*n, e.text()))
    }
    /// `Node.EditText`: starts editing `node`'s text in place (unless
    /// `ReadOnly`, or `OnEditing` refuses).
    pub fn edit_node(&mut self, app: &mut App, node: NodeId) -> bool {
        self.refresh();
        if self.read_only || !self.items.get(node).is_some_and(|n| n.enabled) {
            return false;
        }
        self.end_edit(app, false);
        let mut a = TreeEditingArgs { node, allow: true };
        crate::fire!(self.on_editing, app, self, &mut a);
        if !a.allow || !self.items.is_alive(node) {
            return false;
        }
        self.make_visible(app.metrics(), node);
        let mut e = LineEditor::new(&self.items.nodes[node].text);
        e.select_all();
        self.editing = Some((node, e));
        self.ctl.invalidate();
        true
    }
    /// `Node.EndEdit(cancel)`: ends an edit; unless canceled, `OnEdited`
    /// sees the text and the node takes it.
    pub fn end_edit(&mut self, app: &mut App, cancel: bool) {
        let Some((node, e)) = self.editing.take() else {
            return;
        };
        self.ctl.invalidate();
        if cancel || !self.items.is_alive(node) {
            return;
        }
        let mut a = TreeEditedArgs {
            node,
            text: e.text(),
        };
        crate::fire!(self.on_edited, app, self, &mut a);
        if let Some(n) = self.items.get_mut(node) {
            n.text = a.text;
        }
        if self.sort_type != TreeSortType::None && self.update_count == 0 {
            let p = self.items.get(node).and_then(|n| n.parent);
            self.sort_by_type(p, false);
        }
    }

    // ---- scrolling and expanding -----------------------------------------

    pub fn top_index(&self) -> usize {
        if self.items.generation == self.seen_generation {
            self.top
        } else {
            0
        }
    }
    /// Forgets the selection and scroll position after `items.clear()`
    /// (node ids are reused after a clear).
    fn refresh(&mut self) {
        if self.items.generation != self.seen_generation {
            self.seen_generation = self.items.generation;
            self.selected = None;
            self.selections.clear();
            self.anchor = None;
            self.editing = None;
            self.top = 0;
            self.hot = None;
        }
    }
    pub fn set_top_index(&mut self, top: usize) {
        self.refresh();
        let max = self.items.visible_rows().len().saturating_sub(1);
        let top = top.min(max);
        if top != self.top_index() {
            self.top = top;
            self.ctl.invalidate();
        }
    }
    /// Expands or collapses `node` (with `OnExpanding` / `OnCollapsing`
    /// before and `OnExpanded` / `OnCollapsed` after).  A node with
    /// `HasChildren` but no children yet gets them from `OnExpanding`.
    pub fn set_expanded(&mut self, app: &mut App, node: NodeId, expanded: bool) {
        self.refresh();
        let Some(n) = self.items.get(node) else {
            return;
        };
        if n.expanded == expanded || (n.children.is_empty() && !(expanded && n.lazy)) {
            return;
        }
        let mut args = TreeExpandArgs { node, allow: true };
        if expanded {
            crate::fire!(self.on_expanding, app, self, &mut args);
        } else {
            crate::fire!(self.on_collapsing, app, self, &mut args);
        }
        if !args.allow {
            return;
        }
        let Some(n) = self.items.get_mut(node) else {
            return;
        };
        if expanded {
            // The promise is kept (or broken) by now.
            n.lazy = false;
            if n.children.is_empty() {
                self.ctl.invalidate();
                return;
            }
        }
        n.expanded = expanded;
        let mut selection_moved = false;
        if !expanded {
            // A selected descendant moves to the collapsed node.
            if let Some(s) = self.selected()
                && self.items.is_ancestor(node, s)
            {
                self.selected = Some(node);
                self.selections = vec![node];
                self.anchor = Some(node);
                selection_moved = true;
            }
            if self
                .editing
                .as_ref()
                .is_some_and(|(e, _)| self.items.is_ancestor(node, *e))
            {
                self.editing = None;
            }
        }
        self.clamp_top(app.metrics());
        self.ctl.invalidate();
        if selection_moved {
            let mut args = TreeNodeArgs {
                node: self.selected,
            };
            crate::fire!(self.on_change, app, self, &mut args);
        }
        let mut a = TreeNodeArgs { node: Some(node) };
        if expanded {
            crate::fire!(self.on_expanded, app, self, &mut a);
        } else {
            crate::fire!(self.on_collapsed, app, self, &mut a);
        }
    }
    pub fn full_expand(&mut self) {
        self.items.rows_cache.clear();
        for n in &mut self.items.nodes.0 {
            n.expanded |= !n.children.is_empty();
        }
        self.ctl.invalidate();
    }
    pub fn full_collapse(&mut self) {
        self.refresh();
        self.items.rows_cache.clear();
        for n in &mut self.items.nodes.0 {
            n.expanded = false;
        }
        self.top = 0;
        self.ctl.invalidate();
    }
    /// Expands the ancestors of `node` and scrolls it into view.
    pub fn make_visible(&mut self, m: &dyn TextMetrics, node: NodeId) {
        self.refresh();
        self.items.rows_cache.clear();
        let mut cur = self.items.get(node).and_then(|n| n.parent);
        while let Some(p) = cur {
            self.items.nodes[p].expanded = true;
            cur = self.items.nodes[p].parent;
        }
        let rows = self.items.visible_rows();
        if let Some(i) = rows.iter().position(|(n, _)| *n == node) {
            let page = self.page_rows(m);
            if i < self.top_index() {
                self.top = i;
            } else if i >= self.top_index() + page {
                self.top = i + 1 - page;
            }
        }
        self.ctl.invalidate();
    }
    /// Row height in pixels: one character cell on a grid device.
    pub fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        self.ctl.grid_cell.set(m.character_cell());
        match m.character_cell() {
            Some(c) => c.cy,
            None if crate::visuals::ml::on() => self
                .item_height
                .max(m.text_height(&self.ctl.font) + 2)
                .max(crate::visuals::ml::row_h()),
            None => self.item_height.max(m.text_height(&self.ctl.font) + 2),
        }
    }
    fn page_rows(&self, m: &dyn TextMetrics) -> usize {
        (self.client_height() / self.row_height(m).max(1)).max(1) as usize
    }
    fn clamp_top(&mut self, m: &dyn TextMetrics) {
        self.refresh();
        let total = self.items.visible_rows().len();
        let page = self.page_rows(m);
        self.top = self.top_index().min(total.saturating_sub(page));
    }
    /// Marks the overlay bar active now; it is repainted until it has faded.
    fn sb_touch(&self) {
        let now = std::time::Instant::now();
        self.sb_last.set(Some(now));
        crate::visuals::repaint_until(
            self.ctl.base.id(),
            now + std::time::Duration::from_millis(SB_IDLE_MS + SB_FADE_MS),
        );
    }
    /// How visible the overlay thumb is, 0 to 1: fully while the pointer is
    /// over the tree or the thumb is dragged, then it fades.
    fn sb_level(&self) -> f64 {
        if self.sb_inside || self.drag.is_some() {
            return 1.0;
        }
        let Some(t) = self.sb_last.get() else {
            return 0.0;
        };
        let ms = t.elapsed().as_millis() as u64;
        if ms < SB_IDLE_MS {
            1.0
        } else if !crate::visuals::animations_enabled() {
            0.0
        } else {
            1.0 - ((ms - SB_IDLE_MS) as f64 / SB_FADE_MS as f64).min(1.0)
        }
    }
    fn scrollbar_width(&self, m: &dyn TextMetrics) -> i32 {
        if self.overlay() && m.character_cell().is_none() {
            let sb = crate::styles::tokens::current().metrics.scrollbar;
            return if self.sb_hover || self.drag.is_some() {
                sb + 4
            } else {
                sb
            };
        }
        m.character_cell().map_or(16, |c| c.cx)
    }
    fn needs_scrollbar(&self, m: &dyn TextMetrics) -> bool {
        self.items.visible_rows().len() > self.page_rows(m)
    }
    /// Track and thumb of the vertical scroll bar, client coordinates (the shared helper of
    /// `vscroll.rs`).
    fn scrollbar(&self, m: &dyn TextMetrics) -> Option<(Rect, Rect)> {
        if !self.needs_scrollbar(m) {
            return None;
        }
        let page = self.page_rows(m);
        let range = self.items.visible_rows().len().saturating_sub(page);
        let cr = self.client_rect();
        super::vscroll::geom_w(
            Rect::new(0, 0, cr.right, cr.bottom),
            0,
            self.scrollbar_width(m),
            range,
            page,
            self.top_index(),
        )
        .map(|g| (g.track, g.thumb))
    }
    /// The visible row at client `y`, if any.
    fn row_at(&self, m: &dyn TextMetrics, y: i32) -> Option<(NodeId, usize)> {
        if y < 0 {
            return None;
        }
        let i = self.top_index() + (y / self.row_height(m).max(1)) as usize;
        self.items.visible_rows().get(i).copied()
    }
    fn level_x(&self, depth: usize) -> i32 {
        (depth as i32 + i32::from(self.show_root)) * self.indent
    }
    /// Whether client `x` on a row of `depth` hits the expand button.
    fn on_button(&self, depth: usize, x: i32) -> bool {
        if !self.show_buttons || (!self.show_root && depth == 0) {
            return false;
        }
        let bx = self.level_x(depth) - self.indent;
        x >= bx && x < bx + self.indent
    }
    /// The width of the check box / state picture column of `node`.
    fn state_width(&self, m: &dyn TextMetrics, sil: Option<&ImageList>, node: &TreeNode) -> i32 {
        let cell = m.character_cell();
        if self.checkboxes {
            match (cell, sil) {
                (Some(c), _) => c.cx * 4,
                (None, Some(il)) => il.width + 2,
                (None, None) => 16,
            }
        } else if let Some(il) = sil.filter(|_| node.state_index >= 0) {
            cell.map_or(il.width + 2, |c| c.cx * 2)
        } else {
            0
        }
    }
    fn row_parts(
        &self,
        m: &dyn TextMetrics,
        il: Option<&ImageList>,
        sil: Option<&ImageList>,
        node: NodeId,
        depth: usize,
        font: &Font,
    ) -> RowParts {
        let n = &self.items.nodes[node];
        let state = self.level_x(depth) + 2;
        let icon = state + self.state_width(m, sil, n);
        let coarse = m.character_cell().is_some();
        let label = match (il, m.character_cell()) {
            (Some(il), None) if n.image_index >= 0 => icon + il.width + 3,
            (Some(il), Some(cell)) if il.cell_glyph(n.image_index).is_some() => icon + cell.cx * 2,
            _ => icon,
        };
        let font = if n.bold {
            font.clone().with_style(FontStyle::Bold)
        } else {
            font.clone()
        };
        let pad = if coarse { 0 } else { 2 };
        RowParts {
            state,
            icon,
            label,
            label_right: label + m.text_width(&n.text, &font) + pad,
        }
    }
    /// `GetHitTestInfoAt(x, y)`: what client point (`x`, `y`) is on, and
    /// the node of its row.
    pub fn hit_test(&self, app: &App, x: i32, y: i32) -> (TreeHitTest, Option<NodeId>) {
        let m = app.metrics();
        let Some((node, depth)) = self.row_at(m, y) else {
            return (TreeHitTest::Nowhere, None);
        };
        if x < 0 || x >= self.client_width() {
            return (TreeHitTest::Nowhere, None);
        }
        if self.on_button(depth, x) && self.items.nodes[node].has_children() {
            return (TreeHitTest::OnButton, Some(node));
        }
        let p = self.row_parts(
            m,
            image_list(app, self.images),
            image_list(app, self.state_images),
            node,
            depth,
            &self.ctl.font,
        );
        let hit = if x < p.state {
            TreeHitTest::OnIndent
        } else if x < p.icon {
            TreeHitTest::OnStateIcon
        } else if x < p.label {
            TreeHitTest::OnIcon
        } else if x < p.label_right {
            TreeHitTest::OnLabel
        } else {
            TreeHitTest::OnRight
        };
        (hit, Some(node))
    }
    /// `GetHitTestInfoAt`.
    pub fn get_hit_test_info_at(&self, app: &App, x: i32, y: i32) -> TreeHitTest {
        self.hit_test(app, x, y).0
    }
    /// `GetNodeAt(x, y)`: the node of the row at client `y` (`None` below
    /// the last row).
    pub fn get_node_at(&self, app: &App, x: i32, y: i32) -> Option<NodeId> {
        self.hit_test(app, x, y).1
    }
    fn toggle(&mut self, app: &mut App, node: NodeId) {
        let exp = self.items.get(node).is_some_and(|n| n.expanded);
        self.set_expanded(app, node, !exp);
    }
}

crate::impl_component!(TreeView, class = "TreeView", control = ctl);

impl Component for TreeView {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// Nodes nested by `parents` (in row order among siblings); each node's
/// row is in its `Data` (plus one).  Expanded nodes stay expanded (by
/// text); the first fill expands everything.
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for TreeView {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let first = self.items.count() == 0;
        let expanded: std::collections::HashSet<String> = self
            .items
            .iter_depth_first()
            .filter_map(|(id, _)| self.items.get(id))
            .filter(|n| n.expanded)
            .map(|n| n.text.clone())
            .collect();
        let n = items.rows.len();
        let mut children = vec![Vec::new(); n];
        let mut roots = Vec::new();
        for i in 0..n {
            match items.parent(i) {
                Some(p) => children[p].push(i),
                None => roots.push(i),
            }
        }
        let nodes = self.items_mut();
        nodes.clear();
        let mut ids: Vec<Option<NodeId>> = vec![None; n];
        // Rows in a parent cycle are reached from none of the roots: they
        // go to the top.
        let starts: Vec<usize> = roots.into_iter().chain(0..n).collect();
        for start in starts {
            if ids[start].is_some() {
                continue;
            }
            let mut stack = vec![(None, start)];
            while let Some((parent, row)) = stack.pop() {
                if ids[row].is_some() {
                    continue;
                }
                let id = nodes.add(parent, items.text(row));
                ids[row] = Some(id);
                if let Some(node) = nodes.get_mut(id) {
                    node.data = row as u64 + 1;
                }
                for &c in children[row].iter().rev() {
                    stack.push((Some(id), c));
                }
            }
        }
        for id in ids.into_iter().flatten() {
            let has_children = nodes.get(id).is_some_and(TreeNode::has_children);
            if let Some(node) = nodes.get_mut(id) {
                node.expanded = has_children && (first || expanded.contains(&node.text));
            }
        }
        self.refresh();
        self.ctl.invalidate();
    }
    fn bound_index(&self) -> Option<usize> {
        let id = self.selected()?;
        (self.items.get(id)?.data as usize).checked_sub(1)
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        let node = row.and_then(|r| self.items.find_data(r as u64 + 1));
        self.set_selected(node);
    }
}

impl Control for TreeView {
    fn accepts_children(&self) -> bool {
        false
    }
    fn client_insets(&self) -> Rect {
        self.ctl.cell_frame_insets()
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        if self.editing.is_some() {
            return key != VirtualKey::TAB;
        }
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        ) || (key == VirtualKey::SPACE && self.checkboxes)
            || (key == VirtualKey(0x71) && !self.read_only)
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        let m = app.metrics();
        if let Some((track, thumb)) = self.scrollbar(m)
            && track.contains(Point::new(args.x, args.y))
        {
            let page = self.page_rows(m);
            if thumb.contains(Point::new(args.x, args.y)) {
                self.drag = Some(TreeDrag::Thumb {
                    grab: args.y - thumb.top,
                });
            } else if args.y < thumb.top {
                self.set_top_index(self.top_index().saturating_sub(page));
            } else {
                let t = self.top_index() + page;
                self.set_top_index(t);
                self.clamp_top(app.metrics());
            }
            return;
        }
        let (hit, node) = self.hit_test(app, args.x, args.y);
        if let Some(enode) = self.editing.as_ref().map(|(n, _)| *n) {
            if node == Some(enode) && matches!(hit, TreeHitTest::OnLabel | TreeHitTest::OnRight) {
                let depth = self.items.level(enode);
                let p = self.row_parts(
                    app.metrics(),
                    image_list(app, self.images),
                    image_list(app, self.state_images),
                    enode,
                    depth,
                    &self.ctl.font,
                );
                let font = self.ctl.font.clone();
                if let Some((_, e)) = &mut self.editing {
                    e.click(
                        app.metrics(),
                        &font,
                        args.x - p.label,
                        args.shift.contains(ShiftKey::Shift),
                    );
                }
                self.ctl.invalidate();
                return;
            }
            self.end_edit(app, false);
        }
        if args.button != MouseButton::Left
            && !(args.button == MouseButton::Right && self.right_click_select)
        {
            return;
        }
        let Some(node) = node else { return };
        let left = args.button == MouseButton::Left;
        match hit {
            TreeHitTest::OnButton if left => self.toggle(app, node),
            TreeHitTest::OnStateIcon if left && self.checkboxes => self.toggle_check(app, node),
            _ => {
                if !self.items.get(node).is_some_and(|n| n.enabled) {
                    return;
                }
                let plain =
                    !args.shift.contains(ShiftKey::Ctrl) && !args.shift.contains(ShiftKey::Shift);
                let was = self.selected() == Some(node)
                    && self.selections().len() <= 1
                    && self.ctl.focused();
                // A plain press on one of several selected nodes keeps the
                // selection for a drag out; a click collapses it on release.
                if left
                    && plain
                    && self.allow_item_drag
                    && self.selection_count() > 1
                    && self.is_node_selected(node)
                {
                    self.item_press = Some((node, Point::new(args.x, args.y)));
                    self.item_collapse = Some(node);
                    return;
                }
                self.select_with(
                    app,
                    node,
                    if left {
                        args.shift
                    } else {
                        ShiftState::empty()
                    },
                );
                // A drag out may start from here (no in-place edit then).
                if left && plain && self.allow_item_drag {
                    self.item_press = Some((node, Point::new(args.x, args.y)));
                    if self.auto_expand {
                        self.set_expanded(app, node, true);
                    }
                    return;
                }
                if left && plain && was && hit == TreeHitTest::OnLabel {
                    self.edit_node(app, node);
                } else if left && self.auto_expand {
                    self.set_expanded(app, node, true);
                }
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if self.overlay() {
            let hover = self
                .scrollbar(app.metrics())
                .is_some_and(|(t, _)| t.contains(Point::new(args.x, args.y)));
            if !self.sb_inside || hover != self.sb_hover {
                self.sb_inside = true;
                self.sb_hover = hover;
                self.sb_touch();
                self.ctl.invalidate();
            }
        }
        // An item dragged out: it starts once the mouse moved far enough.
        if let Some((node, from)) = self.item_press {
            let pos = self.to_form(app, Point::new(args.x, args.y));
            let step = if app.metrics().character_cell().is_some() {
                1
            } else {
                ITEM_DRAG_START
            };
            if self.item_drag.is_none()
                && ((args.x - from.x).abs() >= step || (args.y - from.y).abs() >= step)
            {
                let mut a = TreeItemDragArgs {
                    phase: super::pages::TabDragPhase::Begin,
                    node,
                    pos,
                    allow: true,
                };
                crate::fire!(self.on_item_drag, app, self, &mut a);
                if a.allow {
                    self.item_drag = Some((node, self.ctl.cursor()));
                    self.ctl.set_cursor(Cursor::Drag);
                } else {
                    self.item_press = None;
                }
            } else if self.item_drag.is_some() {
                let mut a = TreeItemDragArgs {
                    phase: super::pages::TabDragPhase::Move,
                    node,
                    pos,
                    allow: true,
                };
                crate::fire!(self.on_item_drag, app, self, &mut a);
            }
            if self.item_drag.is_some() {
                return;
            }
        }
        let m = app.metrics();
        if let Some(TreeDrag::Thumb { grab }) = self.drag {
            if let Some((track, thumb)) = self.scrollbar(m) {
                let range = self
                    .items
                    .visible_rows()
                    .len()
                    .saturating_sub(self.page_rows(m));
                let g = super::vscroll::BarGeom { track, thumb };
                let top = super::vscroll::top_from_drag(&g, range, args.y - grab - track.top);
                self.set_top_index(top);
                self.clamp_top(app.metrics());
            }
            return;
        }
        if self.hot_track {
            self.refresh();
            let hot = self.row_at(app.metrics(), args.y).map(|r| r.0);
            if hot != self.hot {
                self.hot = hot;
                self.ctl.invalidate();
            }
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.drag = None;
        if self.item_drag.is_some() {
            let pos = self.to_form(app, Point::new(args.x, args.y));
            self.end_item_drag(app, super::pages::TabDragPhase::Drop, pos);
        } else if let Some(node) = self.item_collapse.filter(|n| self.items.is_alive(*n)) {
            // No drag came of the press: it was a click.
            self.select_with(app, node, ShiftState::empty());
        }
        self.item_collapse = None;
        self.item_press = None;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.sb_inside || self.sb_hover {
            self.sb_inside = false;
            self.sb_hover = false;
            self.sb_touch();
            self.ctl.invalidate();
        }
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        let lines = (args.delta * 3 / 120).unsigned_abs() as usize;
        if args.delta > 0 {
            self.set_top_index(self.top_index().saturating_sub(lines.max(1)));
        } else {
            let t = self.top_index() + lines.max(1);
            self.set_top_index(t);
            self.clamp_top(app.metrics());
        }
        args.handled = true;
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self.editing.is_some() {
            return;
        }
        if let Some(s) = self.selected() {
            self.toggle(app, s);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        // Escape cancels an item dragged out.
        if args.key == Some(VirtualKey::ESCAPE) && self.item_drag.is_some() {
            self.end_item_drag(app, super::pages::TabDragPhase::Cancel, Point::new(-1, -1));
            args.key = None;
            return;
        }
        let Some(key) = args.key else { return };
        if self.editing.is_some() {
            match key {
                VirtualKey::RETURN => self.end_edit(app, false),
                VirtualKey::ESCAPE => self.end_edit(app, true),
                _ => {
                    let Some((_, e)) = self.editing.as_mut() else {
                        return;
                    };
                    if e.key(app, key, args.shift) == LineChange::Ignored {
                        return;
                    }
                }
            }
            self.ctl.invalidate();
            args.key = None;
            return;
        }
        let rows = self.items.visible_rows();
        if rows.is_empty() {
            return;
        }
        let cur = self
            .selected()
            .and_then(|s| rows.iter().position(|(n, _)| *n == s));
        let page = self.page_rows(app.metrics());
        let last = rows.len() - 1;
        let target = match key {
            VirtualKey(0x71) => {
                // F2
                if let Some(s) = self.selected()
                    && !self.read_only
                {
                    self.edit_node(app, s);
                    args.key = None;
                }
                return;
            }
            VirtualKey::SPACE if self.checkboxes => {
                if let Some(s) = self.selected() {
                    self.toggle_check(app, s);
                }
                args.key = None;
                return;
            }
            VirtualKey::UP => Some(cur.map_or(0, |i| i.saturating_sub(1))),
            VirtualKey::DOWN => Some(cur.map_or(0, |i| (i + 1).min(last))),
            VirtualKey::HOME => Some(0),
            VirtualKey::END => Some(last),
            VirtualKey::PRIOR => Some(cur.map_or(0, |i| i.saturating_sub(page))),
            VirtualKey::NEXT => Some(cur.map_or(0, |i| (i + page).min(last))),
            VirtualKey::LEFT => {
                if let Some(i) = cur {
                    let node = rows[i].0;
                    if self
                        .items
                        .get(node)
                        .is_some_and(|n| n.expanded && n.has_children())
                    {
                        self.set_expanded(app, node, false);
                        None
                    } else {
                        self.items
                            .get(node)
                            .and_then(|n| n.parent)
                            .and_then(|p| rows.iter().position(|(n, _)| *n == p))
                    }
                } else {
                    None
                }
            }
            VirtualKey::RIGHT => {
                if let Some(i) = cur {
                    let node = rows[i].0;
                    match self.items.get(node) {
                        Some(n) if n.has_children() && !n.expanded => {
                            self.set_expanded(app, node, true);
                            None
                        }
                        Some(n) if n.has_children() => Some((i + 1).min(last)),
                        _ => None,
                    }
                } else {
                    None
                }
            }
            _ => return,
        };
        if let Some(t) = target
            && let Some(node) = rows.get(t).map(|r| r.0)
        {
            // Shift extends a range; Ctrl alone only moves in VCL, kept
            // simple here: arrows select.
            let shift = if args.shift.contains(ShiftKey::Shift) {
                ShiftState::of(&[ShiftKey::Shift])
            } else {
                ShiftState::empty()
            };
            self.select_with(app, node, shift);
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if let Some((_, e)) = &mut self.editing {
            if !ch.is_control() {
                e.type_char(ch);
                self.ctl.invalidate();
            }
            args.ch = None;
        }
    }
    fn do_exit(&mut self, app: &mut App) {
        self.end_edit(app, false);
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let coarse = c.character_cell().is_some();
        self.ctl.grid_cell.set(c.character_cell());
        let origin = self.client_origin();
        let old_origin = c.set_origin(c.origin().offset(origin.x, origin.y));
        let cr = self.client_rect();
        let sb = self.scrollbar(c);
        let content_right = if self.overlay() && !coarse {
            cr.right
        } else {
            sb.map_or(cr.right, |(t, _)| t.left)
        };
        let rh = self.row_height(c);
        let il = image_list(app, self.images);
        let sil = image_list(app, self.state_images);
        // A refilled tree (after `items.clear()`) paints its new rows
        // straight away; the old selection, hot node and editor are not
        // shown on them (they are forgotten on the next `refresh`).
        let fresh = self.items.generation == self.seen_generation;
        let rows = self.items.visible_rows();
        let text_color = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let line_color = Color::GRAY;
        let look = crate::visuals::row_look();
        let sel_set: Option<std::collections::HashSet<NodeId>> =
            if self.multi_select && fresh && self.selections.len() > 8 {
                Some(self.selections.iter().copied().collect())
            } else {
                None
            };
        for (i, (node, depth)) in rows.iter().enumerate().skip(self.top_index()) {
            let y = (i - self.top_index()) as i32 * rh;
            // (A partly visible row on a cell screen would be drawn over the row above it.)
            if y >= cr.bottom || (coarse && y + rh > cr.bottom && i > self.top_index()) {
                break;
            }
            let n = &self.items.nodes[*node];
            let x = self.level_x(*depth);
            let mid_y = y + rh / 2;
            let selected = match &sel_set {
                Some(s) => s.contains(node) && self.items.is_alive(*node),
                None => self.is_node_selected(*node),
            };
            let editing = self
                .editing
                .as_ref()
                .filter(|(e, _)| fresh && e == node)
                .map(|(_, e)| e);
            // The selection (or hot) background: behind the label, or with
            // `RowSelect` the whole row's, drawn first so that the lines,
            // button, check box and image show on it.
            let shows_selection = selected && (info.focused || !self.hide_selection);
            let row_bg = if shows_selection {
                Some(look.fill(info.focused))
            } else if fresh && self.hot == Some(*node) && !coarse {
                Some(hot_fill())
            } else {
                None
            };
            if self.row_select
                && editing.is_none()
                && let Some(bg) = row_bg
            {
                c.fill_rect(Rect::new(0, y, content_right, y + rh), bg);
                if shows_selection {
                    look.bar(c, Rect::new(0, y, content_right, y + rh), info.focused);
                }
            }
            // Lines.
            if self.show_lines
                && !coarse
                && !crate::visuals::ml::on()
                && (self.show_root || *depth > 0)
            {
                let bx = x - self.indent / 2 - 1;
                c.line(
                    Point::new(bx, mid_y),
                    Point::new(x - 2, mid_y),
                    line_color,
                    PenStyle::Dot,
                );
                let first_root = *depth == 0 && self.items.roots.first() == Some(node);
                let top_y = if first_root { mid_y } else { y };
                let bottom_y = if self.items.is_last_sibling(*node) {
                    mid_y
                } else {
                    y + rh - 1
                };
                c.line(
                    Point::new(bx, top_y),
                    Point::new(bx, bottom_y),
                    line_color,
                    PenStyle::Dot,
                );
                // Continuation lines of the ancestors.
                let mut anc = n.parent;
                let mut d = *depth;
                while let Some(a) = anc {
                    d -= 1;
                    if !self.items.is_last_sibling(a) && (self.show_root || d > 0) {
                        let ax = self.level_x(d) - self.indent / 2 - 1;
                        c.line(
                            Point::new(ax, y),
                            Point::new(ax, y + rh - 1),
                            line_color,
                            PenStyle::Dot,
                        );
                    }
                    anc = self.items.nodes[a].parent;
                }
            }
            // Expand button.
            if self.show_buttons && n.has_children() && (self.show_root || *depth > 0) {
                let bx = x - self.indent / 2 - 1;
                if coarse {
                    let cell = c.character_cell().map_or(8, |cc| cc.cx);
                    let br = Rect::bounds(x - self.indent.max(cell), y, cell, rh);
                    c.text_rect(
                        br,
                        if n.expanded { "▾" } else { "▸" },
                        &info.font,
                        text_color,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                } else {
                    if crate::visuals::ml::on() {
                        // Material: a chevron, pointing right while collapsed.
                        let col = if info.enabled {
                            crate::visuals::ml::on_variant()
                        } else {
                            crate::visuals::ml::disabled(
                                crate::visuals::ml::on_surface(),
                                info.color,
                            )
                        };
                        let cx = x - self.indent / 2;
                        let h = 4.0;
                        let (fx, fy) = (f64::from(cx), f64::from(mid_y));
                        let pts = if n.expanded {
                            [
                                (fx - h, fy - h / 2.0),
                                (fx, fy + h / 2.0),
                                (fx + h, fy - h / 2.0),
                            ]
                        } else {
                            [
                                (fx - h / 2.0, fy - h),
                                (fx + h / 2.0, fy),
                                (fx - h / 2.0, fy + h),
                            ]
                        };
                        crate::visuals::ml::stroke(c, &pts, 2, col);
                        // (the classic box below is skipped)
                    }
                    let br = Rect::bounds(bx - 4, mid_y - 4, 9, 9);
                    if crate::visuals::ml::on() {
                        // nothing more
                    } else {
                        c.fill_rect(br, info.color);
                        c.frame_rect(br, Color::GRAY);
                        c.line(
                            Point::new(bx - 2, mid_y),
                            Point::new(bx + 2, mid_y),
                            Color::WINDOW_TEXT,
                            PenStyle::Solid,
                        );
                        if !n.expanded {
                            c.line(
                                Point::new(bx, mid_y - 2),
                                Point::new(bx, mid_y + 2),
                                Color::WINDOW_TEXT,
                                PenStyle::Solid,
                            );
                        }
                    }
                }
            }
            let parts = self.row_parts(c, il, sil, *node, *depth, &info.font);
            let focused_node = self.selected() == Some(*node);
            let mut args = DrawItemArgs {
                index: *node as i32,
                rect: Rect::new(parts.state, y, content_right, y + rh),
                state: OwnerDrawState {
                    selected,
                    focused: info.focused && focused_node,
                    disabled: !n.enabled || !info.enabled,
                    hot: fresh && self.hot == Some(*node),
                    ..Default::default()
                },
                handled: false,
            };
            if editing.is_none() {
                self.on_custom_draw_item.fire(app, self, c, &mut args);
                if args.handled {
                    continue;
                }
            }
            // Check box or state picture.
            if self.checkboxes {
                let st = n.check_state;
                if coarse {
                    let mark = match st {
                        CheckBoxState::Unchecked => "[ ]",
                        CheckBoxState::Checked => "[x]",
                        CheckBoxState::Grayed => "[-]",
                    };
                    c.text_out(Point::new(parts.state, y), mark, &info.font, text_color);
                } else if let Some(sil) = sil {
                    let idx = match st {
                        CheckBoxState::Unchecked => 1,
                        CheckBoxState::Checked => 2,
                        CheckBoxState::Grayed => 3,
                    };
                    sil.draw(
                        c,
                        Point::new(parts.state, y + (rh - sil.height) / 2),
                        idx,
                        info.enabled && n.enabled,
                    );
                } else {
                    let b = Rect::bounds(parts.state, y + (rh - 13) / 2, 13, 13);
                    crate::graphics::paint_check_box(
                        c,
                        b,
                        match st {
                            CheckBoxState::Unchecked => 0,
                            CheckBoxState::Checked => 1,
                            CheckBoxState::Grayed => 2,
                        },
                        n.enabled,
                    );
                }
            } else if let Some(sil) = sil.filter(|_| n.state_index >= 0 && !coarse) {
                sil.draw(
                    c,
                    Point::new(parts.state, y + (rh - sil.height) / 2),
                    n.state_index,
                    info.enabled && n.enabled,
                );
            }
            // Image.
            if let Some(il) = il
                && n.image_index >= 0
            {
                let mut a = NodeImageArgs {
                    node: *node,
                    image_index: n.image_index,
                };
                self.on_get_image_index.fire(app, self, c, &mut a);
                let mut idx = a.image_index;
                if focused_node {
                    let mut s = NodeImageArgs {
                        node: *node,
                        image_index: n.selected_index,
                    };
                    self.on_get_selected_index.fire(app, self, c, &mut s);
                    if s.image_index >= 0 {
                        idx = s.image_index;
                    }
                }
                if idx >= 0 {
                    il.draw(
                        c,
                        Point::new(parts.icon, y + (rh - il.height) / 2),
                        idx,
                        info.enabled && n.enabled,
                    );
                }
            }
            let tx = parts.label;
            // The editor.
            if let Some(e) = editing {
                let r = Rect::new(tx - 2, y, content_right, y + rh);
                c.fill_rect(r, Color::WINDOW);
                if !coarse {
                    c.frame_rect(r, Color::HIGHLIGHT);
                }
                e.paint(
                    c,
                    Rect::new(tx, y, content_right - 2, y + rh),
                    &info.font,
                    Color::WINDOW_TEXT,
                    info.focused,
                );
                continue;
            }
            // Text and selection.
            let font = if n.bold {
                info.font.clone().with_style(FontStyle::Bold)
            } else {
                info.font.clone()
            };
            let pad = if coarse { 0 } else { 2 };
            let mut fg = if n.enabled {
                n.font_color.unwrap_or(text_color)
            } else {
                Color::GRAY_TEXT
            };
            if !self.row_select
                && let Some(bg) = row_bg
            {
                let lr = Rect::new(tx - pad, y, parts.label_right.min(content_right), y + rh);
                c.fill_rect(lr, bg);
                if shows_selection {
                    look.bar(c, lr, info.focused);
                }
            }
            if shows_selection && info.focused {
                fg = look.text(true, fg);
            }
            let text = fit_text(c, &n.text, (content_right - tx).max(0), &font);
            c.text_rect(
                Rect::new(tx, y, content_right, y + rh),
                &text,
                &font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        if self.overlay() && !coarse && self.top_index() != self.sb_seen_top.get() {
            self.sb_seen_top.set(self.top_index());
            self.sb_touch();
        }
        let level = if self.overlay() && !coarse {
            self.sb_level()
        } else {
            0.0
        };
        if let Some((track, thumb)) = sb.filter(|_| level > 0.0) {
            let t = crate::styles::tokens::current();
            let active = self.sb_hover || self.drag.is_some();
            if active && !crate::visuals::ml::on() {
                c.fill_rect(
                    track,
                    crate::visuals::mix(info.color, t.accent_subtle, level),
                );
            }
            let thumb_fill = if active { t.accent } else { t.text_muted };
            if crate::visuals::ml::on() {
                let w = thumb.width().min(if active { 8 } else { 4 });
                let tr = Rect::new(
                    thumb.right - w - 1,
                    thumb.top + 1,
                    thumb.right - 1,
                    thumb.bottom - 1,
                );
                crate::visuals::ml::fill_rr(
                    c,
                    tr,
                    w / 2,
                    crate::visuals::mix(info.color, crate::visuals::ml::on_variant(), level),
                );
            } else {
                c.fill_rect(
                    thumb.inflate(-1, 0),
                    crate::visuals::mix(info.color, thumb_fill, level),
                );
            }
        } else if let Some((track, thumb)) = sb.filter(|_| !self.overlay() || coarse) {
            if coarse {
                // (The terminal widgetset draws the thumb itself, on the frame.)
                c.fill_rect(track, info.color);
            } else {
                c.fill_rect(track, crate::graphics::scroll_track_color());
                c.fill_rect(
                    thumb.inflate(-3, -1),
                    crate::graphics::scroll_thumb_color(self.drag.is_some()),
                );
            }
        }
        c.set_origin(old_origin);
        if self.ctl.border_style() == BorderStyle::Single {
            // (A cell grid frames it with box drawing, a cell thick: see `client_insets`.)
            c.frame_rect(bounds, Color::System(SystemColor::BtnShadow));
        }
    }
}

/// The overlay scroll bar stays this long after the last activity, then fades.
const SB_IDLE_MS: u64 = 1000;
const SB_FADE_MS: u64 = 140;

crate::published! {
    impl TreeView {
        @base ctl;
        Items: Strings { get(s) s.items.to_lines(); set(s, v) s.set_item_lines(&v); }
        Images: Ref (images, set_images);
        StateImages: Ref (state_images, set_state_images);
        Indent: Int (indent, set_indent);
        ItemHeight: Int (item_height, set_item_height);
        ShowLines: Bool (show_lines, set_show_lines);
        ShowButtons: Bool (show_buttons, set_show_buttons);
        ShowRoot: Bool (show_root, set_show_root);
        RowSelect: Bool (row_select, set_row_select);
        HideSelection: Bool (hide_selection, set_hide_selection);
        HotTrack: Bool (hot_track, set_hot_track);
        MultiSelect: Bool (multi_select, set_multi_select);
        MultiSelectStyle: Set { get(s) s.multi_select_style; set(s, v) s.set_multi_select_style(v); }
        ReadOnly: Bool (read_only, set_read_only);
        CheckBoxes: Bool (checkboxes, set_checkboxes);
        CascadeChecks: Bool (cascade_checks, set_cascade_checks);
        SortType: Ident (sort_type, set_sort_type);
        RightClickSelect: Bool (right_click_select, set_right_click_select);
        AutoExpand: Bool (auto_expand, set_auto_expand);
        ToolTips: Bool (tool_tips, set_tool_tips);
        OnChange: Event (on_change);
        OnChanging: Event (on_changing);
        OnExpanding: Event (on_expanding);
        OnCollapsing: Event (on_collapsing);
        OnExpanded: Event (on_expanded);
        OnCollapsed: Event (on_collapsed);
        OnAddition: Event (on_addition);
        OnDeletion: Event (on_deletion);
        OnEditing: Event (on_editing);
        OnEdited: Event (on_edited);
        OnCheckStateChanged: Event (on_check_state_changed);
        OnCompare: Event (on_compare);
        OnCustomDrawItem: Event (on_custom_draw_item);
        OnGetImageIndex: Event (on_get_image_index);
        OnGetSelectedIndex: Event (on_get_selected_index);
    }
}

/// Registers this module's classes and event argument types.
pub(crate) fn register_treeview_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
    crate::event::register_args_type::<TreeChangingArgs>("ccl::comctrls::TreeChangingArgs");
    crate::event::register_args_type::<TreeEditingArgs>("ccl::comctrls::TreeEditingArgs");
    crate::event::register_args_type::<TreeEditedArgs>("ccl::comctrls::TreeEditedArgs");
    crate::event::register_args_type::<TreeCheckArgs>("ccl::comctrls::TreeCheckArgs");
    crate::event::register_args_type::<TreeCompareArgs>("ccl::comctrls::TreeCompareArgs");
    crate::event::register_paint_args_type::<NodeImageArgs>("ccl::comctrls::NodeImageArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_reused_under_new_ids() {
        let mut t = TreeNodes::default();
        let root = t.add(None, "root");
        let mut seen = std::collections::HashSet::from([root]);
        for round in 0..1000 {
            let parent = t.add(Some(root), format!("parent {round}"));
            let child = t.add(Some(parent), "child");
            assert!(seen.insert(parent) && seen.insert(child), "an id came back");
            assert!(i32::try_from(parent.max(child)).is_ok());
            t.delete(parent);
            assert!(!t.is_alive(parent) && t.get(child).is_none() && t.get_mut(child).is_none());
            assert_eq!(t.count(), 1);
        }
        assert!(t.nodes.0.len() < 20, "{} slots for 1 node", t.nodes.0.len());
        // An old id stays dead when its slot is taken.
        let a = t.add(Some(root), "a");
        t.delete(a);
        let b = t.add(Some(root), "b");
        assert_eq!(a & SLOT_MASK, b & SLOT_MASK);
        t.delete(a);
        assert!(t.add(Some(a), "top").ne(&a) && !t.is_ancestor(a, b));
        assert_eq!(t.get(b).map(|n| n.text.as_str()), Some("b"));
        assert_eq!(t.get(root).unwrap().children(), [b]);
    }
}
