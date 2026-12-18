//! Where the groups and the splitters between them are, for a tree in a rectangle.  Pure.

use super::tree::{Node, fit_sizes};
use crate::types::Rect;

/// A splitter between kid `index` and kid `index + 1` of the split at `path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub path: Vec<usize>,
    pub index: usize,
    /// The split is a column (the bar runs across, the mouse moves in y).
    pub vertical: bool,
    pub rect: Rect,
    /// Where kid `index` begins along the split's axis.
    pub lead: i32,
    /// The room the split's kids share (its length less the bars).
    pub avail: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Geometry {
    pub groups: Vec<(u32, Rect)>,
    pub bars: Vec<Bar>,
}

impl Geometry {
    pub fn group(&self, id: u32) -> Option<Rect> {
        self.groups.iter().find(|g| g.0 == id).map(|g| g.1)
    }
    pub fn bar_at(&self, x: i32, y: i32) -> Option<&Bar> {
        self.bars
            .iter()
            .find(|b| x >= b.rect.left && x < b.rect.right && y >= b.rect.top && y < b.rect.bottom)
    }
}

/// `node` laid out in `area`: splitters `bar` pixels wide, no group under `min`.
pub fn arrange(node: &Node, area: Rect, bar: i32, min: i32) -> Geometry {
    let mut out = Geometry::default();
    go(node, area, bar, min, &mut Vec::new(), &mut out);
    out
}

/// The sizes the kids of the split at `path` have in `area` (and the room they share).
pub fn kid_sizes(root: &Node, path: &[usize], area: Rect, bar: i32, min: i32) -> Option<Vec<i32>> {
    let g = arrange(root, area, bar, min);
    let b = g.bars.iter().find(|b| b.path == path)?;
    let Node::Split { kids, .. } = root.at(path)? else {
        return None;
    };
    let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
    Some(fit_sizes(b.avail, &shares, min))
}

fn go(node: &Node, area: Rect, bar: i32, min: i32, path: &mut Vec<usize>, out: &mut Geometry) {
    match node {
        Node::Leaf(id) => out.groups.push((*id, area)),
        Node::Split { vertical, kids } => {
            let n = kids.len() as i32;
            let len = if *vertical {
                area.height()
            } else {
                area.width()
            };
            let avail = (len - bar * (n - 1)).max(0);
            let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
            let sizes = fit_sizes(avail, &shares, min);
            let mut at = if *vertical { area.top } else { area.left };
            for (j, (kid, _)) in kids.iter().enumerate() {
                let r = if *vertical {
                    Rect::new(area.left, at, area.right, at + sizes[j])
                } else {
                    Rect::new(at, area.top, at + sizes[j], area.bottom)
                };
                path.push(j);
                go(kid, r, bar, min, path, out);
                path.pop();
                let lead = at;
                at += sizes[j];
                if j + 1 < kids.len() {
                    let b = if *vertical {
                        Rect::new(area.left, at, area.right, at + bar)
                    } else {
                        Rect::new(at, area.top, at + bar, area.bottom)
                    };
                    out.bars.push(Bar {
                        path: path.clone(),
                        index: j,
                        vertical: *vertical,
                        rect: b,
                        lead,
                        avail,
                    });
                    at += bar;
                }
            }
        }
    }
}

/// The sizes of the kids of a split after the bar between kid `index` and the next was moved so
/// that kid `index` is `want` pixels (kept between `min` and what the two share less `min`).
pub fn move_bar(sizes: &[i32], index: usize, want: i32, min: i32) -> Vec<i32> {
    let mut out = sizes.to_vec();
    if index + 1 >= out.len() {
        return out;
    }
    let pair = out[index] + out[index + 1];
    if pair < 2 * min {
        return out;
    }
    let v = want.clamp(min, pair - min);
    out[index] = v;
    out[index + 1] = pair - v;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dockhost::tree::TOTAL;

    fn row() -> Node {
        Node::Split {
            vertical: false,
            kids: vec![(Node::Leaf(0), TOTAL / 2), (Node::Leaf(1), TOTAL / 2)],
        }
    }

    #[test]
    fn a_row_shares_the_width_less_the_bar() {
        let g = arrange(&row(), Rect::new(0, 0, 505, 100), 5, 50);
        assert_eq!(g.group(0), Some(Rect::new(0, 0, 250, 100)));
        assert_eq!(g.group(1), Some(Rect::new(255, 0, 505, 100)));
        assert_eq!(g.bars.len(), 1);
        assert_eq!(g.bars[0].rect, Rect::new(250, 0, 255, 100));
        assert_eq!(g.bar_at(252, 10).map(|b| b.index), Some(0));
        assert!(g.bar_at(100, 10).is_none());
    }

    #[test]
    fn nested_splits_have_paths() {
        let mut t = row();
        assert!(t.split(1, true, false, 2));
        let g = arrange(&t, Rect::new(0, 0, 505, 205), 5, 50);
        assert_eq!(g.groups.len(), 3);
        assert!(g.bars.iter().any(|b| b.path.is_empty() && !b.vertical));
        assert!(g.bars.iter().any(|b| b.path == [1] && b.vertical));
    }

    #[test]
    fn a_moved_bar_keeps_the_pair_and_the_minimum() {
        assert_eq!(move_bar(&[250, 250], 0, 100, 50), vec![100, 400]);
        assert_eq!(move_bar(&[250, 250], 0, 10, 50), vec![50, 450]);
        assert_eq!(move_bar(&[250, 250], 0, 480, 50), vec![450, 50]);
        assert_eq!(move_bar(&[40, 40], 0, 10, 50), vec![40, 40]);
    }

    #[test]
    fn kid_sizes_match_the_arrangement() {
        let t = row();
        let a = Rect::new(0, 0, 505, 100);
        assert_eq!(kid_sizes(&t, &[], a, 5, 50), Some(vec![250, 250]));
        assert_eq!(kid_sizes(&t, &[0], a, 5, 50), None);
    }
}
