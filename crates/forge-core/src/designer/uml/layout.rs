//! Automatic layout: a layered (Sugiyama-style) drawing inside each group
//! (module), the groups packed in rows.
//!
//! Inside a group, edges point from the upper element to the lower one: a
//! trait above its implementations, a supertrait above its subtraits, a
//! whole above its parts, a user above what it uses.  Cycles are broken by
//! a depth-first search, layers are the longest path from the top,
//! crossings are reduced by barycenter sweeps, and each element is pulled
//! toward its neighbors' middle without overlapping.  Elements with no
//! edges in their group sit in a grid below.  Everything is ordered by key
//! first, so the same input always gives the same drawing.

use std::collections::BTreeMap;

use ccl::types::{Point, Rect, Size};

/// An element to place.
#[derive(Clone, Debug, PartialEq)]
pub struct LNode {
    pub key: String,
    pub size: Size,
    pub group: String,
}

/// `upper` is drawn above `lower`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LEdge {
    pub upper: usize,
    pub lower: usize,
}

/// Where everything went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placement {
    /// Top-left corners, by node.
    pub pos: Vec<Point>,
    /// Each group's frame (title bar included), by group name.
    pub groups: Vec<(String, Rect)>,
}

pub const H_GAP: i32 = 48;
pub const V_GAP: i32 = 64;
pub const GROUP_PAD: i32 = 20;
pub const GROUP_TITLE: i32 = 22;
pub const GROUP_GAP: i32 = 48;

/// How [`layout_with`] places the layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutOptions {
    /// Layers left to right (an edge's `upper` end at the left) instead of
    /// top to bottom.
    pub horizontal: bool,
    /// Between neighbors in a layer.
    pub node_gap: i32,
    /// Between layers.
    pub layer_gap: i32,
    /// Fit the drawing to this width over height: long layers are wrapped
    /// and a tall stack of layers is cut into columns side by side.
    pub aspect: Option<f64>,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions {
            horizontal: false,
            node_gap: H_GAP,
            layer_gap: V_GAP,
            aspect: None,
        }
    }
}

/// Lays out one group: positions relative to its top-left, and its size.
/// Drawn top to bottom; a horizontal layout swaps the axes around it.
fn layout_group(
    nodes: &[&LNode],
    edges: &[(usize, usize)],
    o: &LayoutOptions,
) -> (Vec<Point>, Size) {
    let (h_gap, v_gap) = (o.node_gap, o.layer_gap);
    let n = nodes.len();
    if n == 0 {
        return (Vec::new(), Size::new(0, 0));
    }
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, l) in edges {
        if u != l && !down[u].contains(&l) {
            down[u].push(l);
        }
    }
    for d in &mut down {
        d.sort_by(|a, b| nodes[*a].key.cmp(&nodes[*b].key));
    }
    // Break cycles: edges to a node on the DFS stack are dropped.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| nodes[*a].key.cmp(&nodes[*b].key));
    let mut state = vec![0u8; n];
    let mut acyclic: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut discovery: Vec<usize> = Vec::new();
    // Roots first (nothing above them), then the rest.
    let mut has_up = vec![false; n];
    for (u, d) in down.iter().enumerate() {
        for &l in d {
            if l != u {
                has_up[l] = true;
            }
        }
    }
    let starts: Vec<usize> = order
        .iter()
        .copied()
        .filter(|&v| !has_up[v])
        .chain(order.iter().copied().filter(|&v| has_up[v]))
        .collect();
    for &s in &starts {
        if state[s] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(s, 0)];
        state[s] = 1;
        discovery.push(s);
        while let Some(&mut (v, ref mut i)) = stack.last_mut() {
            if *i < down[v].len() {
                let w = down[v][*i];
                *i += 1;
                match state[w] {
                    0 => {
                        acyclic[v].push(w);
                        state[w] = 1;
                        discovery.push(w);
                        stack.push((w, 0));
                    }
                    2 => acyclic[v].push(w),
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
    let connected: Vec<bool> = (0..n)
        .map(|v| !acyclic[v].is_empty() || acyclic.iter().any(|d| d.contains(&v)))
        .collect();
    // Layers: the longest path from the top (in topological order).
    let mut layer = vec![0usize; n];
    let mut indeg = vec![0usize; n];
    for d in &acyclic {
        for &w in d {
            indeg[w] += 1;
        }
    }
    let mut queue: Vec<usize> = discovery
        .iter()
        .copied()
        .filter(|&v| indeg[v] == 0)
        .collect();
    let mut qi = 0;
    while qi < queue.len() {
        let v = queue[qi];
        qi += 1;
        for &w in &acyclic[v] {
            layer[w] = layer[w].max(layer[v] + 1);
            indeg[w] -= 1;
            if indeg[w] == 0 {
                queue.push(w);
            }
        }
    }
    // A node is pulled down next to what is under it (a leaf trait stays
    // just above its implementations).
    for &v in queue.iter().rev() {
        if let Some(min_below) = acyclic[v].iter().map(|&w| layer[w]).min()
            && !acyclic.iter().any(|d| d.contains(&v))
        {
            layer[v] = layer[v].max(min_below.saturating_sub(1));
        }
    }
    let layered: Vec<usize> = discovery
        .iter()
        .copied()
        .filter(|&v| connected[v])
        .collect();
    let loose: Vec<usize> = order.iter().copied().filter(|&v| !connected[v]).collect();
    let nl = layered.iter().map(|&v| layer[v] + 1).max().unwrap_or(0);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); nl];
    for &v in &layered {
        rows[layer[v]].push(v);
    }
    // Compact: a layer much wider than the drawing should be goes on
    // several rows.
    if let Some(aspect) = o.aspect {
        let area: f64 = layered
            .iter()
            .map(|&v| (nodes[v].size.cx + h_gap) as f64 * (nodes[v].size.cy + v_gap) as f64)
            .sum();
        let widest = layered.iter().map(|&v| nodes[v].size.cx).max().unwrap_or(0) as f64;
        let target = (area * aspect).sqrt().max(widest + h_gap as f64) as i32;
        let mut wrapped: Vec<Vec<usize>> = Vec::new();
        for r in rows.drain(..) {
            let (mut cur, mut w) = (Vec::new(), 0);
            for v in r {
                let vw = nodes[v].size.cx + h_gap;
                if !cur.is_empty() && w + vw > target {
                    wrapped.push(std::mem::take(&mut cur));
                    w = 0;
                }
                cur.push(v);
                w += vw;
            }
            if !cur.is_empty() {
                wrapped.push(cur);
            }
        }
        rows = wrapped;
    }
    let nl = rows.len();
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (v, d) in acyclic.iter().enumerate() {
        for &w in d {
            up[w].push(v);
        }
    }
    // Crossing reduction: barycenter sweeps down and up.
    let index_in = |rows: &Vec<Vec<usize>>| -> Vec<f64> {
        let mut at = vec![0.0; n];
        for r in rows {
            for (i, &v) in r.iter().enumerate() {
                at[v] = i as f64;
            }
        }
        at
    };
    for sweep in 0..6 {
        let at = index_in(&rows);
        let downward = sweep % 2 == 0;
        let range: Vec<usize> = if downward {
            (1..nl).collect()
        } else {
            (0..nl.saturating_sub(1)).rev().collect()
        };
        for li in range {
            let mut keyed: Vec<(f64, usize)> = rows[li]
                .iter()
                .map(|&v| {
                    let nb = if downward { &up[v] } else { &acyclic[v] };
                    let b = if nb.is_empty() {
                        at[v]
                    } else {
                        nb.iter().map(|&w| at[w]).sum::<f64>() / nb.len() as f64
                    };
                    (b, v)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap()
                    .then_with(|| nodes[a.1].key.cmp(&nodes[b.1].key))
            });
            rows[li] = keyed.into_iter().map(|(_, v)| v).collect();
        }
    }
    // Coordinates: rows stacked; each row packed, then pulled toward the
    // middle of its neighbors above (and the first row toward below).
    let mut x = vec![0i32; n];
    let mut y = vec![0i32; n];
    let mut top = 0;
    for r in &rows {
        let h = r.iter().map(|&v| nodes[v].size.cy).max().unwrap_or(0);
        let mut cx = 0;
        for &v in r {
            x[v] = cx;
            y[v] = top;
            cx += nodes[v].size.cx + h_gap;
        }
        top += h + v_gap;
    }
    let center = |x: &Vec<i32>, v: usize| x[v] + nodes[v].size.cx / 2;
    let place_row = |x: &mut Vec<i32>, r: &[usize], want: &[Option<i32>]| {
        // Wanted left edges, then no overlaps: left to right, then right to
        // left, averaged.
        let w: Vec<i32> = r
            .iter()
            .zip(want)
            .map(|(&v, d)| d.unwrap_or(x[v]))
            .collect();
        let mut a = w.clone();
        for i in 1..r.len() {
            a[i] = a[i].max(a[i - 1] + nodes[r[i - 1]].size.cx + h_gap);
        }
        let mut b = w.clone();
        for i in (0..r.len().saturating_sub(1)).rev() {
            b[i] = b[i].min(b[i + 1] - nodes[r[i]].size.cx - h_gap);
        }
        for (i, &v) in r.iter().enumerate() {
            x[v] = (a[i] + b[i]) / 2;
        }
        for i in 1..r.len() {
            let min = x[r[i - 1]] + nodes[r[i - 1]].size.cx + h_gap;
            if x[r[i]] < min {
                x[r[i]] = min;
            }
        }
    };
    for _ in 0..4 {
        for row in rows.iter().take(nl).skip(1) {
            let want: Vec<Option<i32>> = row
                .iter()
                .map(|&v| {
                    (!up[v].is_empty()).then(|| {
                        up[v].iter().map(|&w| center(&x, w)).sum::<i32>() / up[v].len() as i32
                            - nodes[v].size.cx / 2
                    })
                })
                .collect();
            place_row(&mut x, row, &want);
        }
        for row in rows.iter().take(nl.saturating_sub(1)).rev() {
            let want: Vec<Option<i32>> = row
                .iter()
                .map(|&v| {
                    (!acyclic[v].is_empty()).then(|| {
                        acyclic[v].iter().map(|&w| center(&x, w)).sum::<i32>()
                            / acyclic[v].len() as i32
                            - nodes[v].size.cx / 2
                    })
                })
                .collect();
            place_row(&mut x, row, &want);
        }
    }
    let min_x = layered.iter().map(|&v| x[v]).min().unwrap_or(0);
    for &v in &layered {
        x[v] -= min_x;
    }
    // Compact: the stack of layers is cut into bands, side by side, as many
    // as bring the drawing closest to the wanted shape.
    if let Some(aspect) = o.aspect
        && nl > 1
    {
        let heights: Vec<i32> = rows
            .iter()
            .map(|r| r.iter().map(|&v| nodes[v].size.cy).max().unwrap_or(0))
            .collect();
        let total_h: i32 = heights.iter().sum::<i32>() + v_gap * (nl as i32 - 1);
        let width0 = layered
            .iter()
            .map(|&v| x[v] + nodes[v].size.cx)
            .max()
            .unwrap_or(0);
        let band_gap = h_gap * 2;
        let split = |k: usize| -> Vec<Vec<usize>> {
            // Contiguous row ranges of about equal height: a row goes to the
            // band its middle falls in.
            let mut bands: Vec<Vec<usize>> = vec![Vec::new(); k];
            let mut acc = 0;
            for (i, h) in heights.iter().enumerate() {
                let mid = (acc + h / 2) as f64 / total_h.max(1) as f64;
                bands[((mid * k as f64) as usize).min(k - 1)].push(i);
                acc += h + v_gap;
            }
            bands.retain(|b| !b.is_empty());
            bands
        };
        let shape = |bands: &Vec<Vec<usize>>| -> f64 {
            let h = bands
                .iter()
                .map(|b| b.iter().map(|&i| heights[i]).sum::<i32>() + v_gap * (b.len() as i32 - 1))
                .max()
                .unwrap_or(1)
                .max(1);
            let w = bands.len() as i32 * (width0 + band_gap) - band_gap;
            (w as f64 / h as f64 / aspect).ln().abs()
        };
        let mut best = split(1);
        let mut best_score = shape(&best);
        for k in 2..=nl {
            let b = split(k);
            let sc = shape(&b);
            if sc + 1e-9 < best_score {
                best = b;
                best_score = sc;
            }
        }
        if best.len() > 1 {
            let mut off = 0;
            for band in &best {
                let nodes_in: Vec<usize> =
                    band.iter().flat_map(|&i| rows[i].iter().copied()).collect();
                let min_x = nodes_in.iter().map(|&v| x[v]).min().unwrap_or(0);
                let max_x = nodes_in
                    .iter()
                    .map(|&v| x[v] + nodes[v].size.cx)
                    .max()
                    .unwrap_or(0);
                let top_y = nodes_in.iter().map(|&v| y[v]).min().unwrap_or(0);
                for &v in &nodes_in {
                    x[v] = x[v] - min_x + off;
                    y[v] -= top_y;
                }
                off += max_x - min_x + band_gap;
            }
        }
    }
    let mut width = layered
        .iter()
        .map(|&v| x[v] + nodes[v].size.cx)
        .max()
        .unwrap_or(0);
    let mut height = layered
        .iter()
        .map(|&v| y[v] + nodes[v].size.cy)
        .max()
        .unwrap_or(0);
    // The loose ones: a grid under the rest, about as wide (or square).
    if !loose.is_empty() {
        let total: i32 = loose.iter().map(|&v| nodes[v].size.cx + h_gap).sum();
        let area: i64 = loose
            .iter()
            .map(|&v| (nodes[v].size.cx + h_gap) as i64 * (nodes[v].size.cy + v_gap / 2) as i64)
            .sum();
        let square = ((area as f64).sqrt() * 1.6) as i32;
        let limit = width
            .max(square)
            .max(loose.iter().map(|&v| nodes[v].size.cx).max().unwrap_or(0))
            .min(total);
        let mut cx = 0;
        let mut cy = if layered.is_empty() {
            0
        } else {
            height + v_gap
        };
        let mut row_h = 0;
        for &v in &loose {
            if cx > 0 && cx + nodes[v].size.cx > limit {
                cx = 0;
                cy += row_h + v_gap / 2;
                row_h = 0;
            }
            x[v] = cx;
            y[v] = cy;
            cx += nodes[v].size.cx + h_gap;
            row_h = row_h.max(nodes[v].size.cy);
            width = width.max(x[v] + nodes[v].size.cx);
        }
        height = cy + row_h;
    }
    (
        (0..n).map(|v| Point::new(x[v], y[v])).collect(),
        Size::new(width, height),
    )
}

/// Places `nodes`; `framed`: groups get frames (and room for them).
pub fn layout(nodes: &[LNode], edges: &[LEdge], framed: bool) -> Placement {
    layout_with(nodes, edges, framed, &LayoutOptions::default())
}

/// [`layout`] with other gaps, or the layers left to right.
pub fn layout_with(nodes: &[LNode], edges: &[LEdge], framed: bool, o: &LayoutOptions) -> Placement {
    if o.horizontal {
        // The same drawing on its side: sizes swapped in, positions out.
        let t: Vec<LNode> = nodes
            .iter()
            .map(|n| LNode {
                key: n.key.clone(),
                size: Size::new(n.size.cy, n.size.cx),
                group: n.group.clone(),
            })
            .collect();
        let mut p = layout_with(
            &t,
            edges,
            framed,
            &LayoutOptions {
                horizontal: false,
                ..*o
            },
        );
        for q in &mut p.pos {
            *q = Point::new(q.y, q.x);
        }
        for g in &mut p.groups {
            g.1 = Rect::new(g.1.top, g.1.left, g.1.bottom, g.1.right);
        }
        return p;
    }
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        groups.entry(n.group.as_str()).or_default().push(i);
    }
    let mut pos = vec![Point::new(0, 0); nodes.len()];
    let mut boxes: Vec<(String, Vec<usize>, Vec<Point>, Size)> = Vec::new();
    for (g, members) in &groups {
        let local: Vec<&LNode> = members.iter().map(|&i| &nodes[i]).collect();
        let at = |i: usize| members.iter().position(|&m| m == i);
        let es: Vec<(usize, usize)> = edges
            .iter()
            .filter_map(|e| Some((at(e.upper)?, at(e.lower)?)))
            .collect();
        let (p, s) = layout_group(&local, &es, o);
        boxes.push((g.to_string(), members.clone(), p, s));
    }
    // Groups in rows, about as wide as the widest group or 1600 pixels.
    let pad = if framed { GROUP_PAD } else { 0 };
    let title = if framed { GROUP_TITLE } else { 0 };
    let gap = if framed { GROUP_GAP } else { H_GAP };
    let limit = boxes
        .iter()
        .map(|b| b.3.cx + 2 * pad)
        .max()
        .unwrap_or(0)
        .max(1600);
    let (mut cx, mut cy, mut row_h) = (0, 0, 0);
    let mut out_groups = Vec::new();
    for (g, members, p, s) in boxes {
        let (w, h) = (s.cx + 2 * pad, s.cy + 2 * pad + title);
        if cx > 0 && cx + w > limit {
            cx = 0;
            cy += row_h + gap;
            row_h = 0;
        }
        for (k, &i) in members.iter().enumerate() {
            pos[i] = Point::new(cx + pad + p[k].x, cy + pad + title + p[k].y);
        }
        out_groups.push((g, Rect::new(cx, cy, cx + w, cy + h)));
        cx += w + gap;
        row_h = row_h.max(h);
    }
    Placement {
        pos,
        groups: out_groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(key: &str, w: i32, h: i32, g: &str) -> LNode {
        LNode {
            key: key.into(),
            size: Size::new(w, h),
            group: g.into(),
        }
    }

    #[test]
    fn layout_puts_traits_above_their_implementations_without_overlap() {
        // Shape <- Circle, Square; Circle -> Style (composition, below).
        let nodes = vec![
            node("m::Circle", 120, 80, "m"),
            node("m::Shape", 100, 60, "m"),
            node("m::Square", 110, 70, "m"),
            node("m::Style", 90, 40, "m"),
            node("m::Loose", 80, 40, "m"),
        ];
        let edges = vec![
            LEdge { upper: 1, lower: 0 },
            LEdge { upper: 1, lower: 2 },
            LEdge { upper: 0, lower: 3 },
        ];
        let p = layout(&nodes, &edges, false);
        let y = |i: usize| p.pos[i].y;
        assert!(y(1) < y(0) && y(1) < y(2), "{:?}", p.pos);
        assert!(y(0) < y(3));
        assert!(
            y(4) > y(3),
            "the loose node goes under the rest: {:?}",
            p.pos
        );
        // No two boxes overlap.
        let r = |i: usize| {
            Rect::new(
                p.pos[i].x,
                p.pos[i].y,
                p.pos[i].x + nodes[i].size.cx,
                p.pos[i].y + nodes[i].size.cy,
            )
        };
        for a in 0..nodes.len() {
            for b in a + 1..nodes.len() {
                assert!(
                    r(a).intersect(&r(b)).is_empty(),
                    "{a} and {b} overlap: {:?}",
                    p.pos
                );
            }
        }
        // The trait sits over the middle of its two implementations.
        let mid = (p.pos[0].x + 60 + p.pos[2].x + 55) / 2;
        assert!((p.pos[1].x + 50 - mid).abs() <= 2, "{:?}", p.pos);
    }

    #[test]
    fn layout_is_deterministic_and_handles_cycles_and_groups() {
        let nodes = vec![
            node("a::X", 100, 50, "a"),
            node("a::Y", 100, 50, "a"),
            node("b::Z", 100, 50, "b"),
            node("a::W", 100, 50, "a"),
        ];
        // X -> Y -> W -> X: a cycle; Z alone in group b.
        let edges = vec![
            LEdge { upper: 0, lower: 1 },
            LEdge { upper: 1, lower: 3 },
            LEdge { upper: 3, lower: 0 },
            LEdge { upper: 0, lower: 2 },
        ];
        let p1 = layout(&nodes, &edges, true);
        let p2 = layout(&nodes, &edges, true);
        assert_eq!(p1, p2);
        assert_eq!(
            p1.groups.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        // Each node is inside its group's frame, below its title.
        for (i, n) in nodes.iter().enumerate() {
            let g = p1.groups.iter().find(|g| g.0 == n.group).unwrap().1;
            assert!(
                p1.pos[i].x >= g.left + GROUP_PAD
                    && p1.pos[i].y >= g.top + GROUP_TITLE
                    && p1.pos[i].x + n.size.cx <= g.right,
                "{i}: {:?} in {g:?}",
                p1.pos[i]
            );
        }
        // The cycle still gives three rows.
        let mut ys: Vec<i32> = [0, 1, 3].iter().map(|&i| p1.pos[i].y).collect();
        ys.sort();
        ys.dedup();
        assert_eq!(ys.len(), 3);
    }
}
