//! Automatic layout: where to put the boxes of a graph.  Plain functions of
//! the boxes' sizes and the edges (indexes), so that they are tested
//! without a window and ordered by index only: the same graph always
//! gives the same drawing.
//!
//! * `Layered`: edges point down (or right); cycles are broken by a
//!   depth-first search, layers are the longest path from the sources,
//!   crossings are reduced by barycenter sweeps over layers that long edges
//!   cross through virtual nodes, and each box is pulled towards its
//!   neighbors' middle without overlapping (an exact least-squares fit
//!   under the ordering).
//! * `Tree`: a spanning forest (the first edge into a node is its parent's);
//!   leaves side by side, parents centered over their children.
//! * `Force`: springs along edges, repulsion between all boxes, then the
//!   remaining overlaps pushed apart.
//! * `Grid`: rows of equal count in index order.

use crate::types::{Point, Size};

crate::ccl_enum! {
    /// `GraphLayoutKind`: the algorithm of an automatic layout.
    #[derive(Default)]
    pub enum GraphLayoutKind {
        #[default]
        Layered => "glLayered",
        Tree => "glTree",
        Force => "glForce",
        Grid => "glGrid",
    }
}

crate::ccl_enum! {
    /// `GraphDirection`: where the first layer of a layered or tree layout
    /// is, and so the way edges run.
    #[derive(Default)]
    pub enum GraphDirection {
        #[default]
        TopDown => "gdTopDown",
        LeftRight => "gdLeftRight",
        BottomUp => "gdBottomUp",
        RightLeft => "gdRightLeft",
    }
}

impl GraphDirection {
    pub fn horizontal(self) -> bool {
        matches!(self, GraphDirection::LeftRight | GraphDirection::RightLeft)
    }
}

/// What a layout is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutOptions {
    pub kind: GraphLayoutKind,
    pub direction: GraphDirection,
    /// Between neighbors in a layer (or a grid's cells).
    pub node_gap: i32,
    /// Between layers.
    pub layer_gap: i32,
    /// `Grid`: boxes per row (0: about square).
    pub columns: usize,
    /// `Force`: the most rounds.
    pub iterations: usize,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions {
            kind: GraphLayoutKind::Layered,
            direction: GraphDirection::TopDown,
            node_gap: 32,
            layer_gap: 56,
            columns: 0,
            iterations: 300,
        }
    }
}

/// Room kept round a group's boxes for its frame, and its title bar.
pub const GROUP_PAD: i32 = 16;
pub const GROUP_TITLE: i32 = 22;

/// Top-left corners for boxes of `sizes` joined by `edges` (`from`, `to`
/// indexes; self loops, duplicates and bad indexes are ignored), the
/// top-left of everything at the origin.
pub fn layout(sizes: &[Size], edges: &[(usize, usize)], o: &LayoutOptions) -> Vec<Point> {
    let n = sizes.len();
    if n == 0 {
        return Vec::new();
    }
    let edges = clean_edges(n, edges);
    let mut pos = match o.kind {
        GraphLayoutKind::Layered => directed(sizes, &edges, o, true),
        GraphLayoutKind::Tree => directed(sizes, &edges, o, false),
        GraphLayoutKind::Force => force(sizes, &edges, o),
        GraphLayoutKind::Grid => grid(sizes, o),
    };
    normalize(&mut pos);
    pos
}

/// [`layout`] with groups: the boxes of one group (`Some(g)`) are laid out
/// on their own and kept together inside a frame; the ungrouped ones form
/// a block of their own.  The blocks are packed in rows.
pub fn layout_grouped(
    sizes: &[Size],
    edges: &[(usize, usize)],
    groups: &[Option<usize>],
    o: &LayoutOptions,
) -> Vec<Point> {
    let n = sizes.len();
    if groups.len() != n || groups.iter().all(|g| g.is_none()) {
        return layout(sizes, edges, o);
    }
    let mut keys: Vec<Option<usize>> = Vec::new();
    for g in groups {
        if !keys.contains(g) {
            keys.push(*g);
        }
    }
    // A block: its members, their places relative to the block, its size.
    struct Block {
        members: Vec<usize>,
        pos: Vec<Point>,
        size: Size,
    }
    let mut blocks: Vec<Block> = Vec::new();
    for key in keys {
        let members: Vec<usize> = (0..n).filter(|i| groups[*i] == key).collect();
        let local = |i: usize| members.iter().position(|m| *m == i);
        let sub_sizes: Vec<Size> = members.iter().map(|m| sizes[*m]).collect();
        let sub_edges: Vec<(usize, usize)> = edges
            .iter()
            .filter_map(|(a, b)| Some((local(*a)?, local(*b)?)))
            .collect();
        let pos = layout(&sub_sizes, &sub_edges, o);
        let (mut w, mut h) = (0, 0);
        for (p, s) in pos.iter().zip(&sub_sizes) {
            w = w.max(p.x + s.cx);
            h = h.max(p.y + s.cy);
        }
        let (pad, title) = if key.is_some() {
            (GROUP_PAD, GROUP_TITLE)
        } else {
            (0, 0)
        };
        let pos = pos
            .into_iter()
            .map(|p| Point::new(p.x + pad, p.y + pad + title))
            .collect();
        blocks.push(Block {
            members,
            pos,
            size: Size::new(w + 2 * pad, h + 2 * pad + title),
        });
    }
    // Shelf packing: rows no wider than about 1.6 times the square root of
    // the area.
    let area: f64 = blocks
        .iter()
        .map(|b| b.size.cx as f64 * b.size.cy as f64)
        .sum();
    let widest = blocks.iter().map(|b| b.size.cx).max().unwrap_or(0);
    let limit = ((area.sqrt() * 1.6) as i32).max(widest);
    let gap = o.node_gap.max(8) * 2;
    let mut out = vec![Point::new(0, 0); n];
    let (mut x, mut y, mut row_h) = (0, 0, 0);
    for b in &blocks {
        if x > 0 && x + b.size.cx > limit {
            x = 0;
            y += row_h + gap;
            row_h = 0;
        }
        for (m, p) in b.members.iter().zip(&b.pos) {
            out[*m] = Point::new(x + p.x, y + p.y);
        }
        x += b.size.cx + gap;
        row_h = row_h.max(b.size.cy);
    }
    normalize(&mut out);
    out
}

fn clean_edges(n: usize, edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    for &(a, b) in edges {
        if a < n && b < n && a != b && !out.contains(&(a, b)) {
            out.push((a, b));
        }
    }
    out
}

fn normalize(pos: &mut [Point]) {
    let (mx, my) = (
        pos.iter().map(|p| p.x).min().unwrap_or(0),
        pos.iter().map(|p| p.y).min().unwrap_or(0),
    );
    for p in pos {
        p.x -= mx;
        p.y -= my;
    }
}

// ---------------------------------------------------------------------------
// Layered and tree layouts
// ---------------------------------------------------------------------------

/// Runs the layered or tree algorithm top to bottom on boxes turned to suit
/// the direction, then turns the result back.
fn directed(
    sizes: &[Size],
    edges: &[(usize, usize)],
    o: &LayoutOptions,
    layered: bool,
) -> Vec<Point> {
    let horizontal = o.direction.horizontal();
    // In the abstract drawing breadth runs along x and depth along y.
    let abs: Vec<Size> = sizes
        .iter()
        .map(|s| {
            if horizontal {
                Size::new(s.cy, s.cx)
            } else {
                *s
            }
        })
        .collect();
    let (node_gap, layer_gap) = (o.node_gap.max(0), o.layer_gap.max(0));
    let mut p = if layered {
        layered_abstract(&abs, edges, node_gap, layer_gap)
    } else {
        tree_abstract(&abs, edges, node_gap, layer_gap)
    };
    let depth = p
        .iter()
        .zip(&abs)
        .map(|(p, s)| p.y + s.cy)
        .max()
        .unwrap_or(0);
    for (i, q) in p.iter_mut().enumerate() {
        let (bx, dy) = (q.x, q.y);
        let flipped = matches!(
            o.direction,
            GraphDirection::BottomUp | GraphDirection::RightLeft
        );
        let dy = if flipped { depth - dy - abs[i].cy } else { dy };
        *q = if horizontal {
            Point::new(dy, bx)
        } else {
            Point::new(bx, dy)
        };
    }
    p
}

/// Depths from the top of the layers: each layer as tall as its tallest box,
/// `gap` apart; boxes centered in their layer.
fn layer_tops(layer_of: &[usize], heights: &[i32], layers: usize, gap: i32) -> Vec<i32> {
    let mut h = vec![0; layers];
    for (v, l) in layer_of.iter().enumerate() {
        h[*l] = h[*l].max(heights[v]);
    }
    let mut tops = Vec::with_capacity(layers);
    let mut y = 0;
    for hl in &h {
        tops.push(y);
        y += hl + gap;
    }
    tops.iter().zip(&h).map(|(t, hl)| t + hl / 2).collect()
}

/// Depth-first search from the nodes in index order; edges closing a cycle
/// are turned round.
fn break_cycles(n: usize, edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(a, b) in edges {
        out_of[a].push(b);
    }
    // 0 unseen, 1 on the stack, 2 done.
    let mut state = vec![0u8; n];
    let mut reversed: Vec<(usize, usize)> = Vec::new();
    for s in 0..n {
        if state[s] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(s, 0)];
        state[s] = 1;
        while let Some(&(v, i)) = stack.last() {
            if i < out_of[v].len() {
                let w = out_of[v][i];
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
                match state[w] {
                    0 => {
                        state[w] = 1;
                        stack.push((w, 0));
                    }
                    1 => reversed.push((v, w)),
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    for &(a, b) in edges {
        let e = if reversed.contains(&(a, b)) {
            (b, a)
        } else {
            (a, b)
        };
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// Layer of each node: the longest path from a source.
fn longest_path_layers(n: usize, dag: &[(usize, usize)]) -> Vec<usize> {
    let mut indeg = vec![0usize; n];
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(a, b) in dag {
        indeg[b] += 1;
        out_of[a].push(b);
    }
    let mut layer = vec![0usize; n];
    let mut queue: Vec<usize> = (0..n).filter(|v| indeg[*v] == 0).collect();
    let mut head = 0;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        for &w in &out_of[v] {
            layer[w] = layer[w].max(layer[v] + 1);
            indeg[w] -= 1;
            if indeg[w] == 0 {
                queue.push(w);
            }
        }
    }
    layer
}

fn layered_abstract(
    sizes: &[Size],
    edges: &[(usize, usize)],
    node_gap: i32,
    layer_gap: i32,
) -> Vec<Point> {
    let n = sizes.len();
    let dag = break_cycles(n, edges);
    let layer0 = longest_path_layers(n, &dag);
    let layers = layer0.iter().max().map_or(1, |m| m + 1);

    // Nodes 0..n are the boxes; the rest are virtual nodes on long edges.
    let mut layer_of = layer0;
    let mut widths: Vec<i32> = sizes.iter().map(|s| s.cx).collect();
    let mut heights: Vec<i32> = sizes.iter().map(|s| s.cy).collect();
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); n];
    let virtual_width = 8.min(node_gap.max(2));
    for &(a, b) in &dag {
        let mut prev = a;
        for l in layer_of[a] + 1..layer_of[b] {
            let d = layer_of.len();
            layer_of.push(l);
            widths.push(virtual_width);
            heights.push(0);
            up.push(Vec::new());
            down.push(Vec::new());
            down[prev].push(d);
            up[d].push(prev);
            prev = d;
        }
        down[prev].push(b);
        up[b].push(prev);
    }
    let total = layer_of.len();

    let mut order: Vec<Vec<usize>> = vec![Vec::new(); layers];
    for v in 0..total {
        order[layer_of[v]].push(v);
    }
    let mut place = vec![0usize; total];
    let set_places = |order: &Vec<Vec<usize>>, place: &mut Vec<usize>| {
        for l in order {
            for (i, v) in l.iter().enumerate() {
                place[*v] = i;
            }
        }
    };
    set_places(&order, &mut place);

    // Crossings between neighboring layers, fewer by barycenter sweeps; the
    // best order seen stays.
    let count_crossings = |order: &Vec<Vec<usize>>, place: &Vec<usize>| -> usize {
        let mut total_c = 0;
        // Fenwick tree over the lower layer's places (counts per place).
        let mut tree = vec![0usize; place.len() + 1];
        for layer in &order[..order.len().saturating_sub(1)] {
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            for v in layer {
                for w in &down[*v] {
                    pairs.push((place[*v], place[*w]));
                }
            }
            // Two edges cross when their ends are in opposite orders: in
            // upper-place order (ties by lower place, which cannot cross),
            // the inversions of the lower places, counted in O(e log n).
            pairs.sort_unstable();
            tree.fill(0);
            for (seen, &(_, p)) in pairs.iter().enumerate() {
                let (mut i, mut at_most) = (p + 1, 0);
                while i > 0 {
                    at_most += tree[i];
                    i &= i - 1;
                }
                total_c += seen - at_most;
                let mut i = p + 1;
                while i < tree.len() {
                    tree[i] += 1;
                    i += i.isolate_lowest_one();
                }
            }
        }
        total_c
    };
    let mut best = order.clone();
    let mut best_c = count_crossings(&order, &place);
    for sweep in 0..24 {
        if best_c == 0 {
            break;
        }
        let downward = sweep % 2 == 0;
        let range: Vec<usize> = if downward {
            (1..layers).collect()
        } else {
            (0..layers.saturating_sub(1)).rev().collect()
        };
        for l in range {
            let neighbors = if downward { &up } else { &down };
            let mut keyed: Vec<(f64, usize, usize)> = order[l]
                .iter()
                .map(|v| {
                    let ns = &neighbors[*v];
                    let b = if ns.is_empty() {
                        place[*v] as f64
                    } else {
                        ns.iter().map(|w| place[*w] as f64).sum::<f64>() / ns.len() as f64
                    };
                    (b, place[*v], *v)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.1.cmp(&b.1))
            });
            order[l] = keyed.into_iter().map(|k| k.2).collect();
            for (i, v) in order[l].iter().enumerate() {
                place[*v] = i;
            }
        }
        let c = count_crossings(&order, &place);
        if c < best_c {
            best_c = c;
            best = order.clone();
        }
    }
    order = best;
    set_places(&order, &mut place);

    // Breadth: side by side, then pulled towards the neighbors.
    let sep = |a: usize, b: usize| -> f64 {
        let gap = if a >= n || b >= n {
            node_gap.min(12)
        } else {
            node_gap
        };
        (widths[a] + widths[b]) as f64 / 2.0 + gap as f64
    };
    let mut center = vec![0.0f64; total];
    for l in &order {
        let mut x = 0.0;
        for (i, v) in l.iter().enumerate() {
            if i > 0 {
                x += sep(l[i - 1], *v);
            }
            center[*v] = x;
        }
    }
    for pass in 0..12 {
        let downward = pass % 2 == 0;
        let range: Vec<usize> = if downward {
            (1..layers).collect()
        } else {
            (0..layers.saturating_sub(1)).rev().collect()
        };
        let last = pass >= 10;
        for l in range {
            let desired: Vec<f64> = order[l]
                .iter()
                .map(|v| {
                    let mut ns: Vec<usize> = Vec::new();
                    if downward || last {
                        ns.extend(&up[*v]);
                    }
                    if !downward || last {
                        ns.extend(&down[*v]);
                    }
                    if ns.is_empty() {
                        center[*v]
                    } else {
                        ns.iter().map(|w| center[*w]).sum::<f64>() / ns.len() as f64
                    }
                })
                .collect();
            let seps: Vec<f64> = order[l].windows(2).map(|w| sep(w[0], w[1])).collect();
            let fitted = fit_ordered(&desired, &seps);
            for (v, c) in order[l].iter().zip(fitted) {
                center[*v] = c;
            }
        }
    }

    let tops = layer_tops(&layer_of, &heights, layers, layer_gap);
    (0..n)
        .map(|v| {
            Point::new(
                (center[v] - widths[v] as f64 / 2.0).round() as i32,
                tops[layer_of[v]] - heights[v] / 2,
            )
        })
        .collect()
}

/// The positions closest (least squares) to `desired` that keep the order
/// with `seps[i]` at least between `i` and `i + 1`: the isotonic regression
/// of the desired positions less the cumulative separations.
fn fit_ordered(desired: &[f64], seps: &[f64]) -> Vec<f64> {
    let n = desired.len();
    let mut offset = vec![0.0; n];
    for i in 1..n {
        offset[i] = offset[i - 1] + seps[i - 1];
    }
    // Pool adjacent violators: blocks of (sum, count).
    let mut blocks: Vec<(f64, usize)> = Vec::new();
    for i in 0..n {
        blocks.push((desired[i] - offset[i], 1));
        while blocks.len() > 1 {
            let (b, a) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
            if a.0 / a.1 as f64 <= b.0 / b.1 as f64 {
                break;
            }
            blocks.pop();
            let last = blocks.len() - 1;
            blocks[last] = (a.0 + b.0, a.1 + b.1);
        }
    }
    let mut out = Vec::with_capacity(n);
    for (sum, count) in blocks {
        let mean = sum / count as f64;
        for _ in 0..count {
            let i = out.len();
            out.push(mean + offset[i]);
        }
    }
    out
}

fn tree_abstract(
    sizes: &[Size],
    edges: &[(usize, usize)],
    node_gap: i32,
    layer_gap: i32,
) -> Vec<Point> {
    let n = sizes.len();
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for &(a, b) in edges {
        out_of[a].push(b);
        indeg[b] += 1;
    }
    let mut seen = vec![false; n];
    let mut depth = vec![0usize; n];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    // Preorder: parents before children, children left to right.
    let mut pre: Vec<usize> = Vec::with_capacity(n);
    let mut roots: Vec<usize> = (0..n).filter(|v| indeg[*v] == 0).collect();
    roots.extend((0..n).filter(|v| indeg[*v] != 0));
    let mut is_root = vec![false; n];
    for r in roots {
        if seen[r] {
            continue;
        }
        is_root[r] = true;
        seen[r] = true;
        let mut stack = vec![r];
        while let Some(v) = stack.pop() {
            pre.push(v);
            let mut kids = Vec::new();
            for &w in &out_of[v] {
                if !seen[w] {
                    seen[w] = true;
                    depth[w] = depth[v] + 1;
                    kids.push(w);
                }
            }
            for &w in kids.iter().rev() {
                stack.push(w);
            }
            children[v] = kids;
        }
    }
    let mut center = vec![0.0f64; n];
    let mut cursor = 0.0;
    for &v in &pre {
        if children[v].is_empty() {
            center[v] = cursor + sizes[v].cx as f64 / 2.0;
            cursor += (sizes[v].cx + node_gap) as f64;
        }
    }
    for &v in pre.iter().rev() {
        if let (Some(&a), Some(&b)) = (children[v].first(), children[v].last()) {
            center[v] = (center[a] + center[b]) / 2.0;
        }
    }
    // A box wider than the gap it was given pushes its layer's later boxes.
    let layers = depth.iter().max().map_or(1, |m| m + 1);
    let mut by_layer: Vec<Vec<usize>> = vec![Vec::new(); layers];
    for v in 0..n {
        by_layer[depth[v]].push(v);
    }
    for l in &mut by_layer {
        l.sort_by(|a, b| {
            center[*a]
                .partial_cmp(&center[*b])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.cmp(b))
        });
        for i in 1..l.len() {
            let min = center[l[i - 1]]
                + (sizes[l[i - 1]].cx + sizes[l[i]].cx) as f64 / 2.0
                + node_gap as f64;
            if center[l[i]] < min {
                center[l[i]] = min;
            }
        }
    }
    let heights: Vec<i32> = sizes.iter().map(|s| s.cy).collect();
    let tops = layer_tops(&depth, &heights, layers, layer_gap);
    (0..n)
        .map(|v| {
            Point::new(
                (center[v] - sizes[v].cx as f64 / 2.0).round() as i32,
                tops[depth[v]] - heights[v] / 2,
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Force-directed and grid layouts
// ---------------------------------------------------------------------------

fn force(sizes: &[Size], edges: &[(usize, usize)], o: &LayoutOptions) -> Vec<Point> {
    let n = sizes.len();
    if n == 1 {
        return vec![Point::new(0, 0)];
    }
    let mean_diag = sizes
        .iter()
        .map(|s| ((s.cx * s.cx + s.cy * s.cy) as f64).sqrt())
        .sum::<f64>()
        / n as f64;
    let k = mean_diag + o.node_gap.max(0) as f64 * 2.0;
    // A golden-angle spiral: deterministic and nothing on top of another.
    let mut p: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = i as f64 * 2.399963;
            let r = k * 0.8 * ((i + 1) as f64).sqrt();
            (r * a.cos(), r * a.sin())
        })
        .collect();
    let rounds = o.iterations.min((40_000_000 / (n * n + 1)).max(20)).max(1);
    let mut temp = k * 2.0;
    for it in 0..rounds {
        let mut disp = vec![(0.0f64, 0.0f64); n];
        for i in 0..n {
            for j in i + 1..n {
                let (dx, dy) = (p[i].0 - p[j].0, p[i].1 - p[j].1);
                let d = (dx * dx + dy * dy).sqrt().max(0.01);
                let f = k * k / d;
                let (ux, uy) = (dx / d * f, dy / d * f);
                disp[i].0 += ux;
                disp[i].1 += uy;
                disp[j].0 -= ux;
                disp[j].1 -= uy;
            }
        }
        for &(a, b) in edges {
            let (dx, dy) = (p[a].0 - p[b].0, p[a].1 - p[b].1);
            let d = (dx * dx + dy * dy).sqrt().max(0.01);
            let f = d * d / k;
            let (ux, uy) = (dx / d * f, dy / d * f);
            disp[a].0 -= ux;
            disp[a].1 -= uy;
            disp[b].0 += ux;
            disp[b].1 += uy;
        }
        for i in 0..n {
            let d = (disp[i].0 * disp[i].0 + disp[i].1 * disp[i].1)
                .sqrt()
                .max(0.01);
            let m = d.min(temp);
            p[i].0 += disp[i].0 / d * m;
            p[i].1 += disp[i].1 / d * m;
        }
        temp = k * 2.0 * (1.0 - (it + 1) as f64 / rounds as f64);
    }
    // Overlaps that are left: pushed apart along the shallower side.
    let margin = (o.node_gap.max(0) / 2) as f64;
    for _ in 0..60 {
        let mut moved = false;
        for i in 0..n {
            for j in i + 1..n {
                let ox =
                    (sizes[i].cx + sizes[j].cx) as f64 / 2.0 + margin - (p[i].0 - p[j].0).abs();
                let oy =
                    (sizes[i].cy + sizes[j].cy) as f64 / 2.0 + margin - (p[i].1 - p[j].1).abs();
                if ox > 0.0 && oy > 0.0 {
                    moved = true;
                    if ox < oy {
                        let s = if p[i].0 >= p[j].0 { 1.0 } else { -1.0 };
                        p[i].0 += s * ox / 2.0;
                        p[j].0 -= s * ox / 2.0;
                    } else {
                        let s = if p[i].1 >= p[j].1 { 1.0 } else { -1.0 };
                        p[i].1 += s * oy / 2.0;
                        p[j].1 -= s * oy / 2.0;
                    }
                }
            }
        }
        if !moved {
            break;
        }
    }
    (0..n)
        .map(|i| {
            Point::new(
                (p[i].0 - sizes[i].cx as f64 / 2.0).round() as i32,
                (p[i].1 - sizes[i].cy as f64 / 2.0).round() as i32,
            )
        })
        .collect()
}

fn grid(sizes: &[Size], o: &LayoutOptions) -> Vec<Point> {
    let n = sizes.len();
    let cols = if o.columns > 0 {
        o.columns
    } else {
        (n as f64).sqrt().ceil() as usize
    }
    .clamp(1, n);
    let rows = n.div_ceil(cols);
    let mut col_w = vec![0; cols];
    let mut row_h = vec![0; rows];
    for (i, s) in sizes.iter().enumerate() {
        col_w[i % cols] = col_w[i % cols].max(s.cx);
        row_h[i / cols] = row_h[i / cols].max(s.cy);
    }
    let gap = o.node_gap.max(0);
    let mut xs = vec![0; cols];
    for c in 1..cols {
        xs[c] = xs[c - 1] + col_w[c - 1] + gap;
    }
    let mut ys = vec![0; rows];
    for r in 1..rows {
        ys[r] = ys[r - 1] + row_h[r - 1] + gap;
    }
    (0..n)
        .map(|i| Point::new(xs[i % cols], ys[i / cols]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Rect;

    fn rects(sizes: &[Size], pos: &[Point]) -> Vec<Rect> {
        sizes
            .iter()
            .zip(pos)
            .map(|(s, p)| Rect::bounds(p.x, p.y, s.cx, s.cy))
            .collect()
    }

    fn no_overlap(r: &[Rect]) -> bool {
        (0..r.len()).all(|i| {
            (i + 1..r.len()).all(|j| {
                r[i].right <= r[j].left
                    || r[j].right <= r[i].left
                    || r[i].bottom <= r[j].top
                    || r[j].bottom <= r[i].top
            })
        })
    }

    fn opts(kind: GraphLayoutKind) -> LayoutOptions {
        LayoutOptions {
            kind,
            ..Default::default()
        }
    }

    #[test]
    fn layers_run_along_the_edges() {
        let sizes = vec![Size::new(100, 40); 5];
        // 0 -> 1 -> 3, 0 -> 2 -> 3, 3 -> 4 and a long edge 0 -> 4.
        let edges = [(0, 1), (0, 2), (1, 3), (2, 3), (3, 4), (0, 4)];
        let p = layout(&sizes, &edges, &opts(GraphLayoutKind::Layered));
        assert!(p[0].y < p[1].y && p[1].y < p[3].y && p[3].y < p[4].y);
        assert_eq!(p[1].y, p[2].y, "same layer");
        assert!(no_overlap(&rects(&sizes, &p)));
        assert_eq!(
            (p.iter().map(|q| q.x).min(), p.iter().map(|q| q.y).min()),
            (Some(0), Some(0))
        );
        // Without the long edge pulling it, a parent is centered over its two
        // children, to the pixel.
        let q = layout(
            &sizes[..3],
            &[(0, 1), (0, 2)],
            &opts(GraphLayoutKind::Layered),
        );
        assert_eq!(q[0].x + 50, (q[1].x + 50 + q[2].x + 50) / 2);
    }

    #[test]
    fn directions_turn_the_drawing() {
        let sizes = vec![Size::new(100, 40), Size::new(60, 30), Size::new(60, 30)];
        let edges = [(0, 1), (0, 2)];
        let mut o = opts(GraphLayoutKind::Layered);
        o.direction = GraphDirection::LeftRight;
        let p = layout(&sizes, &edges, &o);
        assert!(p[0].x + 100 < p[1].x && p[1].x == p[2].x && p[1].y != p[2].y);
        assert!(no_overlap(&rects(&sizes, &p)));
        o.direction = GraphDirection::BottomUp;
        let p = layout(&sizes, &edges, &o);
        assert!(p[0].y > p[1].y);
        o.direction = GraphDirection::RightLeft;
        let p = layout(&sizes, &edges, &o);
        assert!(p[0].x > p[1].x);
    }

    #[test]
    fn cycles_and_bad_edges_do_not_hang_or_panic() {
        let sizes = vec![Size::new(50, 20); 4];
        let edges = [(0, 1), (1, 2), (2, 0), (3, 3), (9, 1), (1, 9), (0, 1)];
        for kind in [
            GraphLayoutKind::Layered,
            GraphLayoutKind::Tree,
            GraphLayoutKind::Force,
            GraphLayoutKind::Grid,
        ] {
            let p = layout(&sizes, &edges, &opts(kind));
            assert_eq!(p.len(), 4, "{kind:?}");
            assert!(no_overlap(&rects(&sizes, &p)), "{kind:?}: {p:?}");
        }
        assert!(layout(&[], &[], &LayoutOptions::default()).is_empty());
    }

    #[test]
    fn the_same_graph_gives_the_same_drawing() {
        let sizes: Vec<Size> = (0..12).map(|i| Size::new(60 + i * 3, 30)).collect();
        let edges: Vec<(usize, usize)> = (1..12usize).map(|i| (i / 2, i)).collect();
        for kind in [
            GraphLayoutKind::Layered,
            GraphLayoutKind::Tree,
            GraphLayoutKind::Force,
            GraphLayoutKind::Grid,
        ] {
            assert_eq!(
                layout(&sizes, &edges, &opts(kind)),
                layout(&sizes, &edges, &opts(kind)),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_tree_centers_parents_over_their_children() {
        // The shape of a query plan: 0 > 1 > 2 > (3, 4 > 5).
        let sizes = vec![Size::new(232, 64); 6];
        let edges = [(0, 1), (1, 2), (2, 3), (2, 4), (4, 5)];
        let mut o = opts(GraphLayoutKind::Tree);
        o.node_gap = 16;
        o.layer_gap = 32;
        let p = layout(&sizes, &edges, &o);
        assert_eq!(p[3].x, 0);
        assert_eq!(p[5].x, 232 + 16, "second leaf beside the first");
        assert_eq!(p[4].x, p[5].x, "a single child sits under its parent");
        assert_eq!(p[2].x + 116, (p[3].x + 116 + p[4].x + 116) / 2);
        assert_eq!(p[1].x, p[2].x);
        assert_eq!(p[0].y, 0);
        assert_eq!(p[1].y, 64 + 32);
        assert_eq!(p[5].y, 4 * (64 + 32));
        assert!(no_overlap(&rects(&sizes, &p)));
    }

    #[test]
    fn wide_parents_do_not_overlap_their_neighbors() {
        let sizes = vec![
            Size::new(400, 30),
            Size::new(40, 30),
            Size::new(40, 30),
            Size::new(40, 30),
        ];
        // 0 > 1 and 2 > 3: the wide parent has a single narrow child.
        let p = layout(&sizes, &[(0, 1), (2, 3)], &opts(GraphLayoutKind::Tree));
        assert!(no_overlap(&rects(&sizes, &p)), "{p:?}");
    }

    #[test]
    fn force_keeps_boxes_apart_and_neighbors_near() {
        let sizes = vec![Size::new(80, 40); 8];
        let edges: Vec<(usize, usize)> = (1..8).map(|i| (i / 2, i)).collect();
        let p = layout(&sizes, &edges, &opts(GraphLayoutKind::Force));
        assert!(no_overlap(&rects(&sizes, &p)));
        let dist = |a: usize, b: usize| {
            (((p[a].x - p[b].x).pow(2) + (p[a].y - p[b].y).pow(2)) as f64).sqrt()
        };
        let linked: f64 = edges.iter().map(|(a, b)| dist(*a, *b)).sum::<f64>() / edges.len() as f64;
        let all: f64 = (0..8)
            .flat_map(|a| (a + 1..8).map(move |b| (a, b)))
            .map(|(a, b)| dist(a, b))
            .sum::<f64>()
            / 28.0;
        assert!(linked < all, "{linked} vs {all}");
    }

    #[test]
    fn a_grid_fills_rows() {
        let sizes = vec![
            Size::new(50, 20),
            Size::new(70, 30),
            Size::new(50, 20),
            Size::new(50, 20),
            Size::new(50, 20),
        ];
        let mut o = opts(GraphLayoutKind::Grid);
        o.columns = 2;
        o.node_gap = 10;
        let p = layout(&sizes, &[], &o);
        assert_eq!(p[0], Point::new(0, 0));
        assert_eq!(p[1], Point::new(60, 0));
        assert_eq!(
            p[2],
            Point::new(0, 40),
            "after the taller cell of the first row"
        );
        assert_eq!(p[4].y, 70);
        // About square when the columns are left to the layout.
        let p = layout(&[Size::new(10, 10); 9], &[], &opts(GraphLayoutKind::Grid));
        assert_eq!(p.iter().map(|q| q.x).max(), Some(2 * (10 + 32)));
    }

    #[test]
    fn isotonic_fit_respects_order_and_separation() {
        // Both want the same place: they end up centered on it, apart.
        let f = fit_ordered(&[100.0, 100.0], &[40.0]);
        assert_eq!(f, vec![80.0, 120.0]);
        // Already apart: untouched.
        assert_eq!(fit_ordered(&[0.0, 100.0], &[40.0]), vec![0.0, 100.0]);
        // A crossed wish keeps the order.
        let f = fit_ordered(&[50.0, 10.0], &[20.0]);
        assert!(f[1] - f[0] >= 20.0 - 1e-9);
    }

    #[test]
    fn groups_stay_together_in_frames() {
        let sizes = vec![Size::new(60, 30); 6];
        let edges = [(0, 1), (2, 3), (4, 5), (1, 2)];
        let groups = [Some(0), Some(0), Some(1), Some(1), None, None];
        let p = layout_grouped(&sizes, &edges, &groups, &LayoutOptions::default());
        let bounds = |g: Option<usize>| {
            let r: Vec<Rect> = (0..6)
                .filter(|i| groups[*i] == g)
                .map(|i| Rect::bounds(p[i].x, p[i].y, 60, 30))
                .collect();
            Rect::new(
                r.iter().map(|x| x.left).min().unwrap(),
                r.iter().map(|x| x.top).min().unwrap(),
                r.iter().map(|x| x.right).max().unwrap(),
                r.iter().map(|x| x.bottom).max().unwrap(),
            )
        };
        let (a, b) = (bounds(Some(0)), bounds(Some(1)));
        let apart =
            a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;
        assert!(apart, "{a:?} {b:?}");
        assert!(no_overlap(&rects(&sizes, &p)));
        // Without groups it is the plain layout.
        assert_eq!(
            layout_grouped(&sizes, &edges, &[None; 6], &LayoutOptions::default()),
            layout(&sizes, &edges, &LayoutOptions::default())
        );
    }
}
