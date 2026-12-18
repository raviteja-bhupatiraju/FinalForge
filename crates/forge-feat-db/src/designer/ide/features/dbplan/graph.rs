//! The plan as a graph: the operators as boxes in a tree (parents above their children), the heat
//! color of a box by its share of the time, and the nodes and edges handed to CCL's `GraphView`,
//! which does the layout, the drawing, the zoom and pan and the hit testing.  The colors and the
//! box texts are plain functions so that they are tested without a window.

use std::collections::{HashMap, HashSet};

use ccl::graphview::{GraphEdge, GraphEdgeKind, GraphLayoutKind, GraphNode, GraphRow, GraphView};
use ccl::types::*;

use crate::sqltools::plan::{Metric, Plan, PlanNode, Severity, fmt_ms, fmt_num};

pub const BOX_W: i32 = 232;
pub const BOX_H: i32 = 64;
pub const GAP_X: i32 = 16;
pub const GAP_Y: i32 = 32;

/// White for nothing to see, through yellow and orange to red for a node that is most of the plan.
pub fn heat_rgb(share: f64) -> (u8, u8, u8) {
    let t = (share / 0.5).clamp(0.0, 1.0).powf(0.7);
    let stops: [(f64, (f64, f64, f64)); 4] = [
        (0.0, (250.0, 250.0, 246.0)),
        (0.25, (255.0, 243.0, 190.0)),
        (0.6, (255.0, 197.0, 120.0)),
        (1.0, (238.0, 104.0, 92.0)),
    ];
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if t <= b {
            let k = (t - a) / (b - a);
            let mix = |x: f64, y: f64| (x + (y - x) * k).round() as u8;
            return (mix(ca.0, cb.0), mix(ca.1, cb.1), mix(ca.2, cb.2));
        }
    }
    (238, 104, 92)
}

pub fn severity_rgb(s: Severity) -> (u8, u8, u8) {
    match s {
        Severity::Info => (60, 120, 200),
        Severity::Warn => (214, 140, 0),
        Severity::Bad => (200, 40, 40),
    }
}

pub fn worst(n: &PlanNode) -> Option<Severity> {
    n.warnings.iter().map(|w| w.severity).max()
}

fn rgb(c: (u8, u8, u8)) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// A share as a percentage that never reads `0%` for something that is not nothing.
pub fn pct(share: f64) -> String {
    let p = share * 100.0;
    if p <= 0.0 {
        "0%".into()
    } else if p < 1.0 {
        "<1%".into()
    } else {
        format!("{p:.0}%")
    }
}

/// The three lines in a box.
pub fn box_lines(n: &PlanNode, share: f64, timed: bool) -> [String; 3] {
    let rows = match (n.actual_rows, n.est_rows) {
        (Some(a), Some(e)) => format!("rows {} (est. {})", fmt_num(a), fmt_num(e)),
        (Some(a), None) => format!("rows {}", fmt_num(a)),
        (None, Some(e)) => format!("rows ~{}", fmt_num(e)),
        _ => String::new(),
    };
    let loops = n
        .loops
        .filter(|l| *l > 1.0)
        .map(|l| format!("  x{}", fmt_num(l)))
        .unwrap_or_default();
    let cost = if timed {
        match (n.self_ms, n.time_ms) {
            (Some(s), _) => format!("{} self, {}", fmt_ms(s), pct(share)),
            (None, Some(t)) => fmt_ms(t),
            _ => String::new(),
        }
    } else {
        match n.cost {
            Some(c) => format!("cost {}, {}", fmt_num(c), pct(share)),
            // No figures from the engine (SQLite): the share is a guess from the kind of operator.
            None if share > 0.0 => format!("~{} of the work", pct(share)),
            None => String::new(),
        }
    };
    [n.title(), format!("{rows}{loops}"), cost]
}

/// The text floating beside the pointer over a box: its lines and its condition.
pub fn tooltip(n: &PlanNode, share: f64, timed: bool) -> String {
    let mut lines: Vec<String> = box_lines(n, share, timed)
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect();
    if !n.condition().is_empty() {
        lines.push(n.condition().to_string());
    }
    lines.join("\n")
}

/// The state of one plan's graph beside the control that shows it.
pub struct PlanGraph {
    pub plan: Plan,
    pub shares: Vec<f64>,
    pub metric: Metric,
    pub selected: Option<usize>,
    pub collapsed: HashSet<usize>,
    /// Boxes drawn in another color (the comparison marks what changed).
    pub marks: HashMap<usize, (u8, u8, u8)>,
}

impl PlanGraph {
    pub fn new(plan: Plan) -> PlanGraph {
        let mut v = PlanGraph {
            plan,
            shares: Vec::new(),
            metric: Metric::Time,
            selected: None,
            collapsed: HashSet::new(),
            marks: HashMap::new(),
        };
        v.refresh();
        v
    }

    pub fn refresh(&mut self) {
        self.shares = self.plan.shares(self.metric);
    }

    pub fn set_metric(&mut self, m: Metric) {
        self.metric = m;
        self.refresh();
    }

    /// Whether each operator (by id) is hidden under a collapsed one.
    pub fn hidden(&self) -> Vec<bool> {
        fn walk(n: &PlanNode, hidden: bool, collapsed: &HashSet<usize>, out: &mut Vec<bool>) {
            if n.id < out.len() {
                out[n.id] = hidden;
            }
            let below = hidden || collapsed.contains(&n.id);
            for c in &n.children {
                walk(c, below, collapsed, out);
            }
        }
        let mut out = vec![false; self.plan.flat().len()];
        walk(&self.plan.root, false, &self.collapsed, &mut out);
        out
    }

    /// The boxes (in the order of the operators' ids, so a node's index is the operator's id) and
    /// the lines from each operator to its children.
    pub fn nodes_and_edges(&self) -> (Vec<GraphNode>, Vec<GraphEdge>) {
        let timed = self.plan.has_times() && self.metric == Metric::Time;
        let hidden = self.hidden();
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for n in self.plan.flat() {
            let share = self.shares.get(n.id).copied().unwrap_or(0.0);
            let lines = box_lines(n, share, timed);
            let mut g = GraphNode::new(n.id.to_string(), lines[0].clone()).sized(BOX_W, BOX_H);
            g.data = n.id as u64;
            g.fill = rgb(self
                .marks
                .get(&n.id)
                .copied()
                .unwrap_or_else(|| heat_rgb(share)));
            g.border = Color::Rgb(150, 150, 146);
            g.text_color = Color::Rgb(30, 30, 30);
            g.visible = !hidden.get(n.id).copied().unwrap_or(false);
            g.movable = false;
            g.hint = tooltip(n, share, timed);
            for l in lines[1..].iter().filter(|l| !l.is_empty()) {
                g.rows.push(GraphRow::new(l.clone()));
            }
            if self.collapsed.contains(&n.id) && !n.children.is_empty() {
                // Said at the end of the last line (or on a line of its own).
                match g.rows.last_mut() {
                    Some(r) => r.detail = "+ collapsed".into(),
                    None => g.rows.push(GraphRow::new("").with_detail("+ collapsed")),
                }
            }
            if let Some(s) = worst(n) {
                g.badge = "!".into();
                g.badge_color = rgb(severity_rgb(s));
                if s >= Severity::Warn {
                    g.border = rgb(severity_rgb(s));
                }
            }
            nodes.push(g);
            for c in &n.children {
                edges.push(GraphEdge::new(
                    n.id.to_string(),
                    c.id.to_string(),
                    GraphEdgeKind::Plain,
                ));
            }
        }
        (nodes, edges)
    }

    /// Hands the boxes to the control (its zoom and pan stay); its selection follows `selected`.
    pub fn load(&self, g: &mut GraphView) {
        let (nodes, edges) = self.nodes_and_edges();
        g.clear();
        for n in nodes {
            g.add_node(n);
        }
        for e in edges {
            g.add_edge(e);
        }
        g.set_selected(&self.selected.into_iter().collect::<Vec<_>>());
    }
}

/// Sets the control up for plans: boxes cannot be dragged, the layout is a tree.
pub fn configure(g: &mut GraphView) {
    g.set_read_only(true);
    g.set_multi_select(false);
    g.set_min_zoom(0.25);
    g.set_max_zoom(2.5);
    g.set_layout_kind(GraphLayoutKind::Tree);
    g.set_node_gap(GAP_X);
    g.set_layer_gap(GAP_Y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::plan_parse::parse_pg_json;

    fn plan() -> Plan {
        parse_pg_json(include_str!(
            "../../../../../tests/fixtures/plans/pg_join_analyze.json"
        ))
        .unwrap()
    }

    #[test]
    fn the_boxes_follow_the_operators_and_the_lines_their_children() {
        let p = plan();
        let g = PlanGraph::new(p.clone());
        let (nodes, edges) = g.nodes_and_edges();
        // Sort > Aggregate > Hash Join > (Seq Scan, Hash > Seq Scan): six boxes, five lines.
        assert_eq!((nodes.len(), edges.len()), (6, 5));
        for (i, n) in nodes.iter().enumerate() {
            assert_eq!(n.data, i as u64);
            assert_eq!(n.title, p.node(i).unwrap().title());
            assert!(n.fixed_size() && !n.movable && n.visible);
        }
        assert_eq!((edges[0].from.as_str(), edges[0].to.as_str()), ("0", "1"));
        // The shares color the boxes: the biggest share is the reddest.
        let top = (0..6)
            .max_by(|a, b| g.shares[*a].total_cmp(&g.shares[*b]))
            .unwrap();
        let green = |i: usize| nodes[i].fill.to_rgb_default().1;
        assert!((0..6).all(|i| green(top) <= green(i)));
        // Marks win over the heat.
        let mut m = PlanGraph::new(p);
        m.marks.insert(1, (186, 232, 188));
        assert_eq!(m.nodes_and_edges().0[1].fill, Color::Rgb(186, 232, 188));
    }

    #[test]
    fn a_collapsed_operator_hides_its_subtree_and_says_so() {
        let mut g = PlanGraph::new(plan());
        g.collapsed.insert(2);
        let hidden = g.hidden();
        assert_eq!(hidden.iter().filter(|h| **h).count(), 3, "{hidden:?}");
        assert!(!hidden[2], "the collapsed operator itself stays");
        let (nodes, _) = g.nodes_and_edges();
        assert_eq!(nodes.iter().filter(|n| n.visible).count(), 3);
        assert!(nodes[2].rows.iter().any(|r| r.detail == "+ collapsed"));
        // A leaf cannot be collapsed.
        let mut leaf = PlanGraph::new(plan());
        let id = leaf
            .plan
            .flat()
            .iter()
            .find(|n| n.children.is_empty())
            .unwrap()
            .id;
        leaf.collapsed.insert(id);
        assert!(
            !leaf.nodes_and_edges().0[id]
                .rows
                .iter()
                .any(|r| r.detail == "+ collapsed")
        );
    }

    #[test]
    fn warnings_become_badges() {
        let g = PlanGraph::new(plan());
        let (nodes, _) = g.nodes_and_edges();
        let warned = g.plan.warned();
        assert!(!warned.is_empty());
        for id in warned {
            assert_eq!(nodes[id].badge, "!");
        }
        assert!(nodes.iter().any(|n| n.badge.is_empty()));
    }

    #[test]
    fn the_tree_layout_puts_children_below_and_apart() {
        use ccl::graphview::layout::{LayoutOptions, layout};
        let p = plan();
        let sizes = vec![Size::new(BOX_W, BOX_H); 6];
        let edges: Vec<(usize, usize)> = p
            .flat()
            .iter()
            .flat_map(|n| n.children.iter().map(move |c| (n.id, c.id)))
            .collect();
        let o = LayoutOptions {
            kind: GraphLayoutKind::Tree,
            node_gap: GAP_X,
            layer_gap: GAP_Y,
            ..Default::default()
        };
        let pos = layout(&sizes, &edges, &o);
        assert!(pos[1].y > pos[0].y && pos[2].y > pos[1].y);
        let leaves: Vec<Point> = p
            .flat()
            .iter()
            .filter(|n| n.children.is_empty())
            .map(|n| pos[n.id])
            .collect();
        assert_eq!(leaves.len(), 2);
        assert_eq!((leaves[1].x - leaves[0].x).abs(), BOX_W + GAP_X);
    }

    #[test]
    fn heat_runs_from_white_to_red() {
        let (a, b, c) = (heat_rgb(0.0), heat_rgb(0.2), heat_rgb(0.9));
        assert_eq!(a, (250, 250, 246));
        assert!(b.2 < a.2, "yellower");
        assert!(c.1 < b.1 && c.0 > 200, "redder");
        let mut last = 256i32;
        for i in 0..=20 {
            let g = heat_rgb(i as f64 / 20.0).1 as i32;
            assert!(g <= last + 1);
            last = g;
        }
    }

    #[test]
    fn the_tooltip_has_the_lines_and_the_condition() {
        let p = plan();
        let g = PlanGraph::new(p.clone());
        let join = p
            .flat()
            .into_iter()
            .find(|n| !n.condition().is_empty())
            .unwrap();
        let t = tooltip(join, g.shares[join.id], true);
        assert!(
            t.starts_with(&join.title()) && t.ends_with(join.condition()),
            "{t}"
        );
    }

    #[test]
    fn a_plan_without_figures_still_has_shares() {
        use crate::sqltools::plan_parse::parse_sqlite;
        let rows: Vec<(i64, i64, String)> = vec![
            (2, 0, "SCAN o".into()),
            (3, 0, "SEARCH c USING INTEGER PRIMARY KEY (rowid=?)".into()),
            (4, 0, "USE TEMP B-TREE FOR ORDER BY".into()),
        ];
        let p = parse_sqlite(&rows).unwrap();
        assert!(!p.has_measures());
        for m in [Metric::Time, Metric::Cost, Metric::Rows] {
            let s = p.shares(m);
            assert!((s.iter().sum::<f64>() - 1.0).abs() < 1e-9, "{m:?}: {s:?}");
        }
        let v = PlanGraph::new(p.clone());
        let scan = p.flat().iter().find(|n| n.relation == "o").unwrap().id;
        let lines = box_lines(p.node(scan).unwrap(), v.shares[scan], false);
        assert!(
            lines[2].contains('%') && !lines[2].contains(" 0%"),
            "{lines:?}"
        );
        assert_eq!(pct(0.004), "<1%");
        assert_eq!(pct(0.0), "0%");
        assert_eq!(pct(0.256), "26%");
    }
}
