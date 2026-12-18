//! The layout of the tab groups: the split tree, which window (pane) is in which group and in what
//! order, each group's active tab, and which group is maximized.  Every operation the user has
//! (a drop, a move, a close) is a method here; the saved text is versioned and an older flat tab
//! list migrates to a single group.  Pure.

use super::tree::{MAX_GROUPS, Node};
use super::zones::{DropTarget, Side};

/// The version of the saved text.
pub const VERSION: u32 = 2;

/// One tab group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupState {
    pub id: u32,
    /// The windows of the group (visible or hidden), in tab order.
    pub panes: Vec<String>,
    /// The tab in front.
    pub active: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockLayout {
    pub tree: Node,
    pub groups: Vec<GroupState>,
    /// A group that has the whole area for now.
    pub maximised: Option<u32>,
}

impl DockLayout {
    /// One group (number 0) with `panes`.
    pub fn single(panes: Vec<String>, active: Option<String>) -> DockLayout {
        DockLayout {
            tree: Node::Leaf(0),
            groups: vec![GroupState {
                id: 0,
                panes,
                active,
            }],
            maximised: None,
        }
    }

    pub fn group(&self, id: u32) -> Option<&GroupState> {
        self.groups.iter().find(|g| g.id == id)
    }

    fn group_mut(&mut self, id: u32) -> Option<&mut GroupState> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// The group that has window `pane`.
    pub fn group_of(&self, pane: &str) -> Option<u32> {
        self.groups
            .iter()
            .find(|g| g.panes.iter().any(|p| p == pane))
            .map(|g| g.id)
    }

    /// The groups in reading order.
    pub fn order(&self) -> Vec<u32> {
        self.tree.leaves()
    }

    fn next_id(&self) -> u32 {
        self.groups.iter().map(|g| g.id + 1).max().unwrap_or(0)
    }

    /// Whether there is room for another group.
    pub fn can_split(&self) -> bool {
        self.groups.len() < MAX_GROUPS
    }

    /// Window `pane` leaves its group (its tab in front passes to the one before).
    fn take(&mut self, pane: &str, visible: &dyn Fn(&str) -> bool) {
        for g in &mut self.groups {
            if let Some(at) = g.panes.iter().position(|p| p == pane) {
                g.panes.remove(at);
                if g.active.as_deref() == Some(pane) {
                    g.active = g.panes[..at]
                        .iter()
                        .rev()
                        .chain(g.panes[at..].iter())
                        .find(|p| visible(p))
                        .cloned();
                }
            }
        }
    }

    /// Window `pane` is no longer in any group (it floats, or is gone); a group left with no
    /// visible window goes.  Whether it was in one.
    pub fn remove_pane(&mut self, pane: &str, visible: &dyn Fn(&str) -> bool) -> bool {
        if self.group_of(pane).is_none() {
            return false;
        }
        self.take(pane, visible);
        self.prune(visible);
        true
    }

    /// Window `pane` is added at the end of group `to` (a window nothing else lists).
    pub fn push_pane(&mut self, to: u32, pane: &str) {
        if self.group_of(pane).is_none()
            && let Some(g) = self.group_mut(to)
        {
            g.panes.push(pane.to_string());
        }
    }

    /// Window `pane` goes into group `to`, before `before` (else at the end) and is its active tab.
    fn put(&mut self, pane: &str, to: u32, before: Option<&str>) {
        if let Some(g) = self.group_mut(to) {
            let at = before
                .and_then(|b| g.panes.iter().position(|p| p == b))
                .unwrap_or(g.panes.len());
            g.panes.insert(at, pane.to_string());
            g.active = Some(pane.to_string());
        }
    }

    /// A tab dropped at `target`.  `before`: in a strip, the window it goes before.  `visible`
    /// says which windows have their tab shown (a group with none goes).  `false` when nothing
    /// changed: an unknown window or group, splitting a group's only tab off itself, a seventh
    /// group.
    pub fn drop_pane(
        &mut self,
        pane: &str,
        target: DropTarget,
        before: Option<&str>,
        visible: &dyn Fn(&str) -> bool,
    ) -> bool {
        let Some(src) = self.group_of(pane) else {
            return false;
        };
        let alone = self
            .group(src)
            .is_some_and(|g| !g.panes.iter().any(|p| p != pane && visible(p)));
        match target {
            DropTarget::Strip { group } => {
                if self.group(group).is_none() {
                    return false;
                }
                let before = before.filter(|b| *b != pane);
                self.take(pane, visible);
                self.put(pane, group, before);
            }
            DropTarget::Centre { group } => {
                if self.group(group).is_none() || group == src {
                    return false;
                }
                self.take(pane, visible);
                self.put(pane, group, None);
            }
            DropTarget::Edge { group, side } => {
                if self.group(group).is_none() || !self.can_split() || (group == src && alone) {
                    return false;
                }
                self.take(pane, visible);
                let id = self.next_id();
                if !self.tree.split(group, side.vertical(), side.before(), id) {
                    self.put(pane, src, None);
                    return false;
                }
                self.groups.push(GroupState {
                    id,
                    panes: Vec::new(),
                    active: None,
                });
                self.put(pane, id, None);
            }
            DropTarget::Outer { side } => {
                if !self.can_split() || (self.groups.len() == 1 && alone) {
                    return false;
                }
                self.take(pane, visible);
                let id = self.next_id();
                self.tree.split_root(side.vertical(), side.before(), id);
                self.groups.push(GroupState {
                    id,
                    panes: Vec::new(),
                    active: None,
                });
                self.put(pane, id, None);
            }
        }
        self.prune(visible);
        true
    }

    /// `pane` to a new group beside its own, on `side`.
    pub fn move_to_new_group(
        &mut self,
        pane: &str,
        side: Side,
        visible: &dyn Fn(&str) -> bool,
    ) -> bool {
        match self.group_of(pane) {
            Some(g) => self.drop_pane(pane, DropTarget::Edge { group: g, side }, None, visible),
            None => false,
        }
    }

    /// `pane` to the group `delta` places along the reading order (wrapping); with one group, a
    /// new one on the right (or the left for a negative `delta`).
    pub fn move_to_other_group(
        &mut self,
        pane: &str,
        delta: isize,
        visible: &dyn Fn(&str) -> bool,
    ) -> bool {
        let Some(src) = self.group_of(pane) else {
            return false;
        };
        if self.groups.len() < 2 {
            return self.move_to_new_group(
                pane,
                if delta < 0 { Side::Left } else { Side::Right },
                visible,
            );
        }
        match self.tree.step(src, delta) {
            Some(to) if to != src => {
                self.drop_pane(pane, DropTarget::Strip { group: to }, None, visible)
            }
            _ => false,
        }
    }

    /// Groups with no visible window go: the windows they hide pass to the group before (else
    /// after), and a maximized group that goes is no more.  The last group stays.  The groups
    /// that went.
    pub fn prune(&mut self, visible: &dyn Fn(&str) -> bool) -> Vec<u32> {
        let mut gone = Vec::new();
        loop {
            if self.groups.len() < 2 {
                break;
            }
            let order = self.order();
            let Some(id) = order.iter().copied().find(|id| {
                self.group(*id)
                    .is_some_and(|g| !g.panes.iter().any(|p| visible(p)))
            }) else {
                break;
            };
            let at = order.iter().position(|x| *x == id).unwrap_or(0);
            let heir = if at > 0 { order[at - 1] } else { order[1] };
            let Some(pos) = self.groups.iter().position(|g| g.id == id) else {
                break;
            };
            let g = self.groups.remove(pos);
            if let Some(h) = self.group_mut(heir) {
                h.panes.extend(g.panes);
            }
            self.tree.remove(id);
            if self.maximised == Some(id) {
                self.maximised = None;
            }
            gone.push(id);
        }
        if self.maximised.is_some_and(|m| self.group(m).is_none()) {
            self.maximised = None;
        }
        gone
    }

    /// Windows that exist are the only ones listed: the unknown go, the unlisted join the first
    /// group; a group left with nothing goes.
    pub fn reconcile(&mut self, known: &[String]) {
        for g in &mut self.groups {
            g.panes.retain(|p| known.contains(p));
            if g.active.as_ref().is_some_and(|a| !g.panes.contains(a)) {
                g.active = None;
            }
        }
        let empty: Vec<u32> = self
            .groups
            .iter()
            .filter(|g| g.panes.is_empty())
            .map(|g| g.id)
            .collect();
        for id in empty {
            if self.groups.len() > 1 {
                self.groups.retain(|g| g.id != id);
                self.tree.remove(id);
            }
        }
        if self.maximised.is_some_and(|m| self.group(m).is_none()) {
            self.maximised = None;
        }
        let first = self.order().first().copied();
        for k in known {
            if self.group_of(k).is_none()
                && let Some(f) = first
                && let Some(g) = self.group_mut(f)
            {
                g.panes.push(k.clone());
            }
        }
    }

    /// Keeps only the windows `keep` says (the layout to save leaves out the ones made at run time).
    pub fn filtered(&self, keep: &dyn Fn(&str) -> bool) -> DockLayout {
        let mut l = self.clone();
        for g in &mut l.groups {
            g.panes.retain(|p| keep(p));
            if g.active.as_ref().is_some_and(|a| !keep(a)) {
                g.active = None;
            }
        }
        l
    }

    // ---- the saved text ---------------------------------------------------------------------

    /// `v2|T=H[0@500,1@500]|G0=messages,output|A0=messages|G1=terminal|A1=terminal|M=1`.
    pub fn encode(&self) -> String {
        let mut parts = vec![format!("v{VERSION}"), format!("T={}", self.tree.encode())];
        for g in &self.groups {
            parts.push(format!("G{}={}", g.id, g.panes.join(",")));
            if let Some(a) = &g.active {
                parts.push(format!("A{}={a}", g.id));
            }
        }
        if let Some(m) = self.maximised {
            parts.push(format!("M={m}"));
        }
        parts.join("|")
    }

    /// The version a saved text says it is.
    pub fn version_of(text: &str) -> Option<u32> {
        text.trim()
            .split('|')
            .next()?
            .strip_prefix('v')?
            .parse()
            .ok()
    }

    /// [`encode`](Self::encode) read back; `None` for another version or text that is not a
    /// layout (a tree whose groups are not the listed ones, a window in two groups).
    pub fn decode(text: &str) -> Option<DockLayout> {
        let mut fields = text.trim().split('|');
        if Self::version_of(text)? != VERSION {
            return None;
        }
        fields.next();
        let mut tree = None;
        let mut groups: Vec<GroupState> = Vec::new();
        let mut actives: Vec<(u32, String)> = Vec::new();
        let mut maximised = None;
        for f in fields {
            let (k, v) = f.split_once('=')?;
            match k.as_bytes().first()? {
                b'T' if k == "T" => tree = Some(Node::decode(v)?),
                b'G' => {
                    let id: u32 = k[1..].parse().ok()?;
                    let panes: Vec<String> = v
                        .split(',')
                        .filter(|p| !p.is_empty())
                        .map(str::to_string)
                        .collect();
                    groups.push(GroupState {
                        id,
                        panes,
                        active: None,
                    });
                }
                b'A' => actives.push((k[1..].parse().ok()?, v.to_string())),
                b'M' if k == "M" => maximised = Some(v.parse().ok()?),
                _ => return None,
            }
        }
        let tree = tree?;
        let mut leaves = tree.leaves();
        let mut ids: Vec<u32> = groups.iter().map(|g| g.id).collect();
        leaves.sort_unstable();
        ids.sort_unstable();
        if leaves != ids {
            return None;
        }
        for (id, a) in actives {
            let g = groups.iter_mut().find(|g| g.id == id)?;
            if g.panes.contains(&a) {
                g.active = Some(a);
            }
        }
        let mut seen = std::collections::HashSet::new();
        if !groups
            .iter()
            .flat_map(|g| g.panes.iter())
            .all(|p| seen.insert(p.clone()))
        {
            return None;
        }
        if maximised.is_some_and(|m| !ids.contains(&m)) {
            return None;
        }
        Some(DockLayout {
            tree,
            groups,
            maximised,
        })
    }

    /// The layout of a settings file that kept a flat list of the tabs of each place
    /// (`bottom=messages,output;left=structure;right=projects`): the bottom pane's tabs in one
    /// group.
    pub fn migrate_flat(order: &str, active: Option<&str>) -> DockLayout {
        let bottom: Vec<String> = order
            .split(';')
            .filter_map(|part| part.split_once('='))
            .find(|(place, _)| place.trim() == "bottom")
            .map(|(_, ids)| {
                ids.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let active = active
            .filter(|a| bottom.iter().any(|p| p == a))
            .map(str::to_string);
        DockLayout::single(bottom, active)
    }

    /// What the settings say: the saved layout, else the flat list of an older version migrated,
    /// else a single group.
    pub fn load(
        dock: Option<&str>,
        old_order: Option<&str>,
        old_active: Option<&str>,
    ) -> DockLayout {
        dock.filter(|d| !d.trim().is_empty())
            .and_then(DockLayout::decode)
            .unwrap_or_else(|| DockLayout::migrate_flat(old_order.unwrap_or_default(), old_active))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn all(_: &str) -> bool {
        true
    }

    fn base() -> DockLayout {
        DockLayout::single(
            s(&["messages", "problems", "output", "terminal"]),
            Some("messages".into()),
        )
    }

    #[test]
    fn dropping_a_tab_on_a_right_edge_makes_a_group_beside_the_old() {
        let mut l = base();
        assert!(l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right
            },
            None,
            &all
        ));
        assert_eq!(l.order(), [0, 1]);
        assert_eq!(l.tree.encode(), "H[0@500,1@500]");
        assert_eq!(
            l.group(0).unwrap().panes,
            s(&["messages", "problems", "output"])
        );
        assert_eq!(l.group(1).unwrap().panes, s(&["terminal"]));
        assert_eq!(l.group(1).unwrap().active.as_deref(), Some("terminal"));
        assert_eq!(l.group_of("terminal"), Some(1));
    }

    #[test]
    fn a_top_or_left_edge_puts_the_new_group_before() {
        let mut l = base();
        l.drop_pane(
            "output",
            DropTarget::Edge {
                group: 0,
                side: Side::Top,
            },
            None,
            &all,
        );
        assert_eq!(l.tree.encode(), "V[1@500,0@500]");
        let mut m = base();
        m.drop_pane(
            "output",
            DropTarget::Edge {
                group: 0,
                side: Side::Left,
            },
            None,
            &all,
        );
        assert_eq!(m.order(), [1, 0]);
    }

    #[test]
    fn the_source_keeps_a_front_tab_when_the_front_one_leaves() {
        let mut l = base();
        l.drop_pane(
            "messages",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        assert_eq!(l.group(0).unwrap().active.as_deref(), Some("problems"));
    }

    #[test]
    fn a_strip_drop_reorders_within_a_group_and_merges_across() {
        let mut l = base();
        assert!(l.drop_pane(
            "terminal",
            DropTarget::Strip { group: 0 },
            Some("problems"),
            &all
        ));
        assert_eq!(
            l.group(0).unwrap().panes,
            s(&["messages", "terminal", "problems", "output"])
        );
        l.drop_pane(
            "output",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        assert!(l.drop_pane(
            "problems",
            DropTarget::Strip { group: 1 },
            Some("output"),
            &all
        ));
        assert_eq!(l.group(1).unwrap().panes, s(&["problems", "output"]));
        assert!(l.drop_pane("messages", DropTarget::Centre { group: 1 }, None, &all));
        assert_eq!(
            l.group(1).unwrap().panes,
            s(&["problems", "output", "messages"])
        );
        assert_eq!(l.group(1).unwrap().active.as_deref(), Some("messages"));
        // Onto its own group's middle: nothing.
        assert!(!l.drop_pane("messages", DropTarget::Centre { group: 1 }, None, &all));
    }

    #[test]
    fn a_group_with_no_tab_left_goes_and_the_tree_simplifies() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        assert!(l.drop_pane("terminal", DropTarget::Centre { group: 0 }, None, &all));
        assert_eq!(l.groups.len(), 1);
        assert_eq!(l.tree, Node::Leaf(0));
        assert_eq!(l.group(0).unwrap().panes.len(), 4);
    }

    #[test]
    fn hiding_the_last_tab_of_a_group_collapses_it_and_its_hidden_windows_move_on() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        l.drop_pane("output", DropTarget::Strip { group: 1 }, None, &all);
        // Terminal and output are closed (output stays listed): group 1 has nothing showing.
        let shown = |p: &str| p != "terminal" && p != "output";
        let gone = l.prune(&shown);
        assert_eq!(gone, [1]);
        assert_eq!(l.groups.len(), 1);
        assert_eq!(
            l.group(0).unwrap().panes,
            s(&["messages", "problems", "terminal", "output"])
        );
    }

    #[test]
    fn splitting_a_groups_only_tab_off_itself_does_nothing() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        let before = l.clone();
        assert!(!l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 1,
                side: Side::Left
            },
            None,
            &all
        ));
        assert!(!l.move_to_new_group("terminal", Side::Bottom, &all));
        assert_eq!(l, before);
        let mut lone = DockLayout::single(s(&["a"]), None);
        assert!(!lone.drop_pane("a", DropTarget::Outer { side: Side::Right }, None, &all));
    }

    #[test]
    fn an_outer_drop_takes_a_third_along_the_whole_edge() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        l.drop_pane(
            "output",
            DropTarget::Outer { side: Side::Right },
            None,
            &all,
        );
        assert_eq!(l.order(), [0, 1, 2]);
        assert_eq!(l.tree.encode(), "H[0@333,1@334,2@333]");
        l.drop_pane(
            "problems",
            DropTarget::Outer { side: Side::Bottom },
            None,
            &all,
        );
        assert_eq!(l.order(), [0, 1, 2, 3]);
        assert_eq!(l.tree.encode(), "V[H[0@333,1@334,2@333]@667,3@333]");
    }

    #[test]
    fn at_most_six_groups() {
        let mut l = DockLayout::single((0..8).map(|i| format!("p{i}")).collect(), None);
        for i in 1..6 {
            assert!(
                l.drop_pane(
                    &format!("p{i}"),
                    DropTarget::Edge {
                        group: 0,
                        side: Side::Right
                    },
                    None,
                    &all
                ),
                "{i}"
            );
        }
        assert_eq!(l.groups.len(), 6);
        assert!(!l.drop_pane(
            "p7",
            DropTarget::Edge {
                group: 0,
                side: Side::Right
            },
            None,
            &all
        ));
        assert!(!l.drop_pane("p7", DropTarget::Outer { side: Side::Left }, None, &all));
        assert!(l.drop_pane("p7", DropTarget::Strip { group: 3 }, None, &all));
    }

    #[test]
    fn move_to_the_other_group_wraps_and_a_lone_group_splits() {
        let mut l = base();
        assert!(l.move_to_other_group("terminal", 1, &all));
        assert_eq!(l.order(), [0, 1]);
        assert!(l.move_to_other_group("terminal", 1, &all));
        assert_eq!(
            l.group_of("terminal"),
            Some(0),
            "wrapped, and the empty group went"
        );
        assert_eq!(l.groups.len(), 1);
        assert!(l.move_to_other_group("output", -1, &all));
        assert_eq!(l.order(), [1, 0], "a new group on the left");
    }

    #[test]
    fn the_saved_text_round_trips() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        l.drop_pane(
            "output",
            DropTarget::Edge {
                group: 1,
                side: Side::Bottom,
            },
            None,
            &all,
        );
        l.maximised = Some(1);
        l.tree.set_shares_at(&[], &[300, 700]);
        let text = l.encode();
        assert!(text.starts_with("v2|T=H["), "{text}");
        assert_eq!(DockLayout::decode(&text), Some(l.clone()));
        assert_eq!(DockLayout::version_of(&text), Some(2));
    }

    #[test]
    fn text_that_is_not_a_layout_is_refused() {
        for t in [
            "",
            "garbage",
            "v3|T=0|G0=a",
            "v2|G0=a",
            "v2|T=H[0@500,1@500]|G0=a",
            "v2|T=0|G0=a|G1=b",
            "v2|T=0|G0=a,a",
            "v2|T=H[0@500,1@500]|G0=a|G1=a",
            "v2|T=0|G0=a|M=4",
            "v2|T=0|G0=a|X=1",
            "v2|T=0|G0=a|A9=a",
        ] {
            assert!(DockLayout::decode(t).is_none(), "{t:?}");
        }
        // An active tab that is not in its group is dropped, not an error.
        let l = DockLayout::decode("v2|T=0|G0=a,b|A0=zzz").unwrap();
        assert_eq!(l.group(0).unwrap().active, None);
    }

    #[test]
    fn an_older_flat_list_becomes_one_group() {
        let flat = "bottom=messages,problems,output;left=structure,outline;right=projects";
        let l = DockLayout::migrate_flat(flat, Some("problems"));
        assert_eq!(l.tree, Node::Leaf(0));
        assert_eq!(
            l.group(0).unwrap().panes,
            s(&["messages", "problems", "output"])
        );
        assert_eq!(l.group(0).unwrap().active.as_deref(), Some("problems"));
        assert_eq!(
            DockLayout::migrate_flat(flat, Some("structure"))
                .group(0)
                .unwrap()
                .active,
            None
        );
        assert_eq!(DockLayout::migrate_flat("", None).groups.len(), 1);
        assert_eq!(
            DockLayout::migrate_flat("left=a", None)
                .group(0)
                .unwrap()
                .panes
                .len(),
            0
        );
    }

    #[test]
    fn load_prefers_the_saved_layout_then_the_flat_list_then_nothing() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        let text = l.encode();
        assert_eq!(DockLayout::load(Some(&text), Some("bottom=x"), None), l);
        assert_eq!(
            DockLayout::load(Some("v9|whatever"), Some("bottom=x,y"), Some("y"))
                .group(0)
                .unwrap()
                .panes,
            s(&["x", "y"])
        );
        assert_eq!(
            DockLayout::load(None, Some("bottom=x"), None).groups.len(),
            1
        );
        assert_eq!(
            DockLayout::load(None, None, None)
                .group(0)
                .unwrap()
                .panes
                .len(),
            0
        );
    }

    #[test]
    fn reconcile_drops_unknown_windows_and_places_the_unlisted() {
        let mut l = DockLayout::decode("v2|T=H[0@500,1@500]|G0=a,gone|A0=gone|G1=ghost").unwrap();
        l.reconcile(&s(&["a", "b"]));
        assert_eq!(l.groups.len(), 1, "a group of unknown windows goes");
        assert_eq!(l.group(0).unwrap().panes, s(&["a", "b"]));
        assert_eq!(l.group(0).unwrap().active, None);
        assert_eq!(l.tree, Node::Leaf(0));
    }

    #[test]
    fn the_run_time_windows_are_left_out_of_what_is_saved() {
        let mut l = base();
        l.groups[0].panes.push("page.7".into());
        l.groups[0].active = Some("page.7".into());
        let f = l.filtered(&|p| !p.starts_with("page."));
        assert_eq!(f.group(0).unwrap().panes.len(), 4);
        assert_eq!(f.group(0).unwrap().active, None);
    }

    #[test]
    fn the_maximised_group_is_released_when_it_goes() {
        let mut l = base();
        l.drop_pane(
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right,
            },
            None,
            &all,
        );
        l.maximised = Some(1);
        l.drop_pane("terminal", DropTarget::Centre { group: 0 }, None, &all);
        assert_eq!(l.maximised, None);
    }
}
