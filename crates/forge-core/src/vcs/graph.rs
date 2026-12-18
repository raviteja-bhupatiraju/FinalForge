//! The commit graph: which lane each commit sits in and which lines
//! cross each row, from the commits and their parents (newest first, as
//! `git log` lists them).

/// How many lane colors repeat.
pub const COLORS: usize = 8;

/// One row of the graph: the commit's dot and the lines through its row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphRow {
    /// The commit's lane.
    pub node: usize,
    pub color: usize,
    /// The commit has a line from above (a child is above it).
    pub from_above: bool,
    /// The commit has a line going down (its first parent).
    pub to_below: bool,
    /// Lines passing the row: `(lane, color)`.
    pub through: Vec<(usize, usize)>,
    /// Lanes joining the dot from above (another child's line): `(lane, color)`.
    pub joins: Vec<(usize, usize)>,
    /// Lanes leaving the dot downward (a merge's other parents): `(lane, color)`.
    pub forks: Vec<(usize, usize)>,
    /// The lanes the row needs.
    pub width: usize,
    /// A merge commit (more than one parent).
    pub merge: bool,
}

/// The graph rows of `commits` (hash, parents).
pub fn layout(commits: &[(String, Vec<String>)]) -> Vec<GraphRow> {
    // The commit each lane waits for, and the lane's color.
    let mut lanes: Vec<Option<(String, usize)>> = Vec::new();
    let mut next_color = 0usize;
    let mut rows = Vec::with_capacity(commits.len());
    for (hash, parents) in commits {
        let mut row = GraphRow {
            merge: parents.len() > 1,
            ..Default::default()
        };
        let waiting: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.as_ref().is_some_and(|(h, _)| h == hash))
            .map(|(i, _)| i)
            .collect();
        let node = match waiting.first() {
            Some(i) => *i,
            None => {
                let i = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                    lanes.push(None);
                    lanes.len() - 1
                });
                lanes[i] = Some((hash.clone(), next_color));
                next_color += 1;
                i
            }
        };
        row.from_above = !waiting.is_empty();
        row.node = node;
        row.color = lanes[node].as_ref().map_or(0, |l| l.1) % COLORS;
        // Lanes passing the row, and the ones that end in this commit.
        for (i, l) in lanes.iter().enumerate() {
            if let Some((h, c)) = l {
                if i == node {
                    continue;
                }
                if h == hash {
                    row.joins.push((i, c % COLORS));
                } else {
                    row.through.push((i, c % COLORS));
                }
            }
        }
        for i in waiting.iter().skip(1) {
            lanes[*i] = None;
        }
        // The first parent continues in the lane; the others get a lane.
        match parents.first() {
            Some(p) => {
                let color = lanes[node].as_ref().map_or(0, |l| l.1);
                lanes[node] = Some((p.clone(), color));
                row.to_below = true;
            }
            None => lanes[node] = None,
        }
        for p in parents.iter().skip(1) {
            if let Some(i) = lanes
                .iter()
                .position(|l| l.as_ref().is_some_and(|(h, _)| h == p))
            {
                let c = lanes[i].as_ref().map_or(0, |l| l.1);
                row.forks.push((i, c % COLORS));
                continue;
            }
            let i = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                lanes.push(None);
                lanes.len() - 1
            });
            lanes[i] = Some((p.clone(), next_color));
            row.forks.push((i, next_color % COLORS));
            next_color += 1;
        }
        // Trailing empty lanes go.
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        row.width = (lanes.len().max(node + 1)).max(
            row.through
                .iter()
                .chain(&row.joins)
                .chain(&row.forks)
                .map(|l| l.0 + 1)
                .max()
                .unwrap_or(0),
        );
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(h: &str, p: &[&str]) -> (String, Vec<String>) {
        (h.to_string(), p.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn a_line_of_commits_stays_in_lane_zero() {
        let rows = layout(&[c("c", &["b"]), c("b", &["a"]), c("a", &[])]);
        assert!(rows.iter().all(|r| r.node == 0 && r.width == 1));
        assert!(!rows[0].from_above && rows[0].to_below);
        assert!(rows[1].from_above && rows[1].to_below);
        assert!(rows[2].from_above && !rows[2].to_below);
    }

    #[test]
    fn a_merge_forks_and_the_branch_joins_back() {
        // m merges b2 (side branch) into a1; both continue from base.
        let rows = layout(&[
            c("m", &["a1", "b2"]),
            c("a1", &["base"]),
            c("b2", &["base"]),
            c("base", &[]),
        ]);
        assert!(rows[0].merge);
        assert_eq!(rows[0].forks.len(), 1);
        assert_eq!(rows[0].forks[0].0, 1, "the second parent takes lane 1");
        assert_eq!(rows[1].node, 0);
        assert_eq!(rows[1].through.len(), 1, "lane 1 passes a1's row");
        assert_eq!(rows[2].node, 1);
        // base: both lanes wait for it; it sits in lane 0, lane 1 joins.
        assert_eq!(rows[3].node, 0);
        assert_eq!(rows[3].joins.len(), 1);
        assert_eq!(rows[3].joins[0].0, 1);
        assert_ne!(
            rows[0].color, rows[0].forks[0].1,
            "branches have their own colors"
        );
    }

    #[test]
    fn a_second_tip_takes_a_free_lane() {
        // Two unrelated tips (two branches): each its own lane.
        let rows = layout(&[c("x", &["p"]), c("y", &["p"]), c("p", &[])]);
        assert_eq!(rows[0].node, 0);
        assert_eq!(rows[1].node, 1);
        assert_eq!(rows[2].joins.len(), 1);
    }
}
