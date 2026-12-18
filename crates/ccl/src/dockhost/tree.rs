//! The split tree: a group, or a row (side by side) or a column (stacked) of nodes, each with its
//! share of the room in permille ([`TOTAL`] in all).  Pure and tested here.

/// The shares of the children of a split add up to this.
pub const TOTAL: u32 = 1000;
/// The most groups a tree decodes to.
pub const MAX_GROUPS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Leaf(u32),
    /// `vertical`: a column (the kids stacked); else a row (side by side).
    Split {
        vertical: bool,
        kids: Vec<(Node, u32)>,
    },
}

impl Node {
    /// The groups in reading order (left to right, top to bottom).
    pub fn leaves(&self) -> Vec<u32> {
        match self {
            Node::Leaf(id) => vec![*id],
            Node::Split { kids, .. } => kids.iter().flat_map(|(k, _)| k.leaves()).collect(),
        }
    }

    pub fn contains(&self, id: u32) -> bool {
        match self {
            Node::Leaf(x) => *x == id,
            Node::Split { kids, .. } => kids.iter().any(|(k, _)| k.contains(id)),
        }
    }

    pub fn count(&self) -> usize {
        self.leaves().len()
    }

    /// Group `new` is made beside group `target` (after it, before with `before`), in a column
    /// when `vertical`.  A row or column that goes the same way takes it in (halving `target`'s
    /// share); else `target` becomes a row or column of two.  `false` when `target` is not there.
    pub fn split(&mut self, target: u32, vertical: bool, before: bool, new: u32) -> bool {
        let pair = |first: u32, second: u32| Node::Split {
            vertical,
            kids: vec![
                (Node::Leaf(first), TOTAL / 2),
                (Node::Leaf(second), TOTAL - TOTAL / 2),
            ],
        };
        let (first, second) = if before { (new, target) } else { (target, new) };
        match self {
            Node::Leaf(id) if *id == target => {
                *self = pair(first, second);
                true
            }
            Node::Leaf(_) => false,
            Node::Split { vertical: v, kids } => {
                if let Some(k) = kids
                    .iter()
                    .position(|(n, _)| matches!(n, Node::Leaf(id) if *id == target))
                {
                    if *v == vertical {
                        let share = kids[k].1;
                        let (mine, theirs) = (share - share / 2, share / 2);
                        kids[k].1 = mine;
                        kids.insert(if before { k } else { k + 1 }, (Node::Leaf(new), theirs));
                    } else {
                        kids[k].0 = pair(first, second);
                    }
                    return true;
                }
                kids.iter_mut()
                    .any(|(n, _)| n.split(target, vertical, before, new))
            }
        }
    }

    /// Group `new` along a whole edge of the tree: a third of the room, the rest shrinking to
    /// make it.  A row or column that goes the same way takes it in at its end.
    pub fn split_root(&mut self, vertical: bool, before: bool, new: u32) {
        let third = TOTAL / 3;
        match self {
            Node::Split { vertical: v, kids } if *v == vertical => {
                scale(kids, TOTAL - third);
                let at = if before { 0 } else { kids.len() };
                kids.insert(at, (Node::Leaf(new), third));
            }
            _ => {
                let old = std::mem::replace(self, Node::Leaf(new));
                let mut kids = vec![(old, TOTAL - third)];
                kids.insert(if before { 0 } else { 1 }, (Node::Leaf(new), third));
                *self = Node::Split { vertical, kids };
            }
        }
    }

    /// Group `id` goes, its room to its neighbor (the one before it, else after); a row or column
    /// left with one node is that node, and the same direction inside the same direction merges.
    /// `false` when `id` is not in the tree or is all of it.
    pub fn remove(&mut self, id: u32) -> bool {
        let Node::Split { kids, .. } = self else {
            return false;
        };
        if let Some(k) = kids
            .iter()
            .position(|(n, _)| matches!(n, Node::Leaf(x) if *x == id))
        {
            let (_, share) = kids.remove(k);
            let neighbour = k.saturating_sub(1);
            kids[neighbour].1 += share;
        } else if !kids.iter_mut().any(|(n, _)| n.remove(id)) {
            return false;
        }
        self.normalize();
        true
    }

    /// A row in a row (or a column in a column) is one row; a row of one node is the node.
    pub fn normalize(&mut self) {
        let Node::Split { vertical, kids } = self else {
            return;
        };
        for (k, _) in kids.iter_mut() {
            k.normalize();
        }
        if kids.len() == 1 {
            let (only, _) = kids.pop().expect("one kid");
            *self = only;
            return;
        }
        let mut flat: Vec<(Node, u32)> = Vec::new();
        for (k, share) in std::mem::take(kids) {
            match k {
                Node::Split {
                    vertical: v,
                    kids: inner,
                } if v == *vertical => {
                    let mut left = share;
                    let n = inner.len();
                    let sum: u32 = inner.iter().map(|k| k.1).sum::<u32>().max(1);
                    for (j, (n2, s2)) in inner.into_iter().enumerate() {
                        let mine = if j + 1 == n {
                            left
                        } else {
                            (share * s2 / sum).min(left)
                        };
                        left -= mine;
                        flat.push((n2, mine));
                    }
                }
                other => flat.push((other, share)),
            }
        }
        *kids = flat;
    }

    /// Every row and column shares its room equally.
    pub fn equalize(&mut self) {
        let Node::Split { kids, .. } = self else {
            return;
        };
        equal(kids);
        for (k, _) in kids.iter_mut() {
            k.equalize();
        }
    }

    /// The row or column at `path` (the indexes down from the root) shares its room equally (what
    /// a double click on one of its splitters does); the nodes inside keep theirs.
    pub fn equalize_at(&mut self, path: &[usize]) -> bool {
        match (self, path.split_first()) {
            (Node::Split { kids, .. }, None) => {
                equal(kids);
                true
            }
            (Node::Split { kids, .. }, Some((first, rest))) => kids
                .get_mut(*first)
                .is_some_and(|(k, _)| k.equalize_at(rest)),
            _ => false,
        }
    }

    /// The node at `path`.
    pub fn at(&self, path: &[usize]) -> Option<&Node> {
        match path.split_first() {
            None => Some(self),
            Some((first, rest)) => match self {
                Node::Split { kids, .. } => kids.get(*first)?.0.at(rest),
                Node::Leaf(_) => None,
            },
        }
    }

    /// Gives the kids of the split at `path` the shares `shares` (made to add up to [`TOTAL`]).
    pub fn set_shares_at(&mut self, path: &[usize], shares: &[u32]) -> bool {
        match (self, path.split_first()) {
            (Node::Split { kids, .. }, None) if kids.len() == shares.len() => {
                for (k, s) in kids.iter_mut().zip(normalize_shares(shares)) {
                    k.1 = s;
                }
                true
            }
            (Node::Split { kids, .. }, Some((first, rest))) => kids
                .get_mut(*first)
                .is_some_and(|(k, _)| k.set_shares_at(rest, shares)),
            _ => false,
        }
    }

    /// The group `delta` places along the reading order from `id` (wrapping).
    pub fn step(&self, id: u32, delta: isize) -> Option<u32> {
        let leaves = self.leaves();
        let at = leaves.iter().position(|l| *l == id)? as isize;
        Some(leaves[(at + delta).rem_euclid(leaves.len() as isize) as usize])
    }

    /// The tree as text: `0` a group, `H[0@500,1@500]` a row, `V[...]` a column; `@` the share.
    pub fn encode(&self) -> String {
        match self {
            Node::Leaf(id) => id.to_string(),
            Node::Split { vertical, kids } => {
                let inner: Vec<String> = kids
                    .iter()
                    .map(|(k, s)| format!("{}@{s}", k.encode()))
                    .collect();
                format!("{}[{}]", if *vertical { 'V' } else { 'H' }, inner.join(","))
            }
        }
    }

    /// [`encode`](Self::encode) read back; `None` for text that is not a tree of at most
    /// [`MAX_GROUPS`] different groups.
    pub fn decode(text: &str) -> Option<Node> {
        let b = text.trim().as_bytes();
        let mut at = 0;
        let mut tree = Self::parse(b, &mut at, 0)?;
        let leaves = tree.leaves();
        let mut sorted = leaves.clone();
        sorted.sort_unstable();
        sorted.dedup();
        if at != b.len() || sorted.len() != leaves.len() || leaves.len() > MAX_GROUPS {
            return None;
        }
        tree.fix_shares();
        Some(tree)
    }

    /// Shares that do not add up (text edited by hand) are scaled to.
    fn fix_shares(&mut self) {
        if let Node::Split { kids, .. } = self {
            let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
            for (k, s) in kids.iter_mut().zip(normalize_shares(&shares)) {
                k.1 = s;
            }
            for (k, _) in kids.iter_mut() {
                k.fix_shares();
            }
        }
    }

    fn parse(b: &[u8], at: &mut usize, depth: usize) -> Option<Node> {
        let number = |at: &mut usize| -> Option<u32> {
            let start = *at;
            while b.get(*at).is_some_and(u8::is_ascii_digit) {
                *at += 1;
            }
            std::str::from_utf8(&b[start..*at]).ok()?.parse().ok()
        };
        match b.get(*at)? {
            b'H' | b'V' if depth < 8 => {
                let vertical = b[*at] == b'V';
                *at += 1;
                if b.get(*at)? != &b'[' {
                    return None;
                }
                *at += 1;
                let mut kids = Vec::new();
                loop {
                    let k = Self::parse(b, at, depth + 1)?;
                    if b.get(*at)? != &b'@' {
                        return None;
                    }
                    *at += 1;
                    let share = number(at)?;
                    kids.push((k, share));
                    match b.get(*at)? {
                        b',' => *at += 1,
                        b']' => {
                            *at += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
                (kids.len() >= 2).then_some(Node::Split { vertical, kids })
            }
            c if c.is_ascii_digit() => Some(Node::Leaf(number(at)?)),
            _ => None,
        }
    }
}

fn equal(kids: &mut [(Node, u32)]) {
    let n = kids.len() as u32;
    let mut left = TOTAL;
    for (j, (_, share)) in kids.iter_mut().enumerate() {
        *share = if j as u32 + 1 == n { left } else { TOTAL / n };
        left -= *share;
    }
}

/// Scales the kids' shares to add up to `to`.
fn scale(kids: &mut [(Node, u32)], to: u32) {
    let shares: Vec<u32> = kids.iter().map(|k| k.1).collect();
    let sum: u64 = shares.iter().map(|s| u64::from(*s)).sum::<u64>().max(1);
    let n = kids.len();
    let mut left = to;
    for (j, k) in kids.iter_mut().enumerate() {
        let s = if j + 1 == n {
            left
        } else {
            ((u64::from(shares[j]) * u64::from(to) / sum) as u32).min(left)
        };
        k.1 = s;
        left -= s;
    }
}

/// `shares` scaled to add up to [`TOTAL`], each at least 1.
pub fn normalize_shares(shares: &[u32]) -> Vec<u32> {
    let n = shares.len();
    if n == 0 {
        return Vec::new();
    }
    let sum: u64 = shares.iter().map(|s| u64::from((*s).max(1))).sum();
    let mut out = Vec::with_capacity(n);
    let mut left = TOTAL;
    for (j, s) in shares.iter().enumerate() {
        let v = if j + 1 == n {
            left.max(1)
        } else {
            ((u64::from((*s).max(1)) * u64::from(TOTAL) / sum) as u32)
                .clamp(1, left.saturating_sub((n - j - 1) as u32).max(1))
        };
        out.push(v);
        left = left.saturating_sub(v);
    }
    out
}

/// `total` pixels shared by `shares`, none under `min` (while `total` allows it: else all equal);
/// the sizes add up to `total`.
pub fn fit_sizes(total: i32, shares: &[u32], min: i32) -> Vec<i32> {
    let n = shares.len();
    if n == 0 {
        return Vec::new();
    }
    let total = total.max(0);
    if i64::from(total) <= i64::from(min.max(0)) * n as i64 {
        let each = total / n as i32;
        let mut out = vec![each; n];
        out[n - 1] = total - each * (n as i32 - 1);
        return out;
    }
    let mut locked = vec![false; n];
    let mut out = vec![0i32; n];
    loop {
        let free_total = total
            - out
                .iter()
                .zip(&locked)
                .filter(|(_, l)| **l)
                .map(|(s, _)| *s)
                .sum::<i32>();
        let free_sum: u64 = shares
            .iter()
            .zip(&locked)
            .filter(|(_, l)| !**l)
            .map(|(s, _)| u64::from((*s).max(1)))
            .sum::<u64>()
            .max(1);
        let mut newly = false;
        for j in 0..n {
            if locked[j] {
                continue;
            }
            let px = (i64::from(free_total) * i64::from(shares[j].max(1)) / free_sum as i64) as i32;
            if px < min {
                locked[j] = true;
                out[j] = min;
                newly = true;
            } else {
                out[j] = px;
            }
        }
        if !newly {
            break;
        }
    }
    // The rounding goes to the last free one.
    let sum: i32 = out.iter().sum();
    if let Some(j) = (0..n).rev().find(|j| !locked[*j]).or(Some(n - 1)) {
        out[j] += total - sum;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Node {
        Node::decode(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn splitting_a_lone_group_makes_a_row_or_a_column() {
        let mut n = Node::Leaf(0);
        assert!(n.split(0, false, false, 1));
        assert_eq!(n.encode(), "H[0@500,1@500]");
        let mut c = Node::Leaf(0);
        assert!(c.split(0, true, true, 1));
        assert_eq!(c.encode(), "V[1@500,0@500]");
        assert!(!c.split(9, true, true, 2));
    }

    #[test]
    fn a_row_takes_another_group_in_and_a_column_goes_inside_it() {
        let mut n = Node::Leaf(0);
        n.split(0, false, false, 1);
        n.split(1, false, false, 2);
        assert_eq!(n.encode(), "H[0@500,1@250,2@250]");
        n.split(1, true, false, 3);
        assert_eq!(n.encode(), "H[0@500,V[1@500,3@500]@250,2@250]");
        assert_eq!(n.leaves(), [0, 1, 3, 2]);
    }

    #[test]
    fn an_outer_split_takes_a_third_of_the_whole_edge() {
        let mut n = t("H[0@500,1@500]");
        n.split_root(false, false, 2);
        assert_eq!(n.encode(), "H[0@333,1@334,2@333]");
        n.split_root(true, true, 3);
        assert_eq!(n, t("V[3@333,H[0@333,1@334,2@333]@667]"));
        let mut l = Node::Leaf(0);
        l.split_root(false, true, 1);
        assert_eq!(l.encode(), "H[1@333,0@667]");
    }

    #[test]
    fn removing_a_group_gives_its_room_away_and_collapses_what_is_left() {
        let mut n = t("H[0@500,V[1@500,2@500]@500]");
        assert!(n.remove(2));
        assert_eq!(n.encode(), "H[0@500,1@500]");
        assert!(n.remove(0));
        assert_eq!(n, Node::Leaf(1));
        assert!(!n.remove(1), "the last group stays");
        assert!(!n.remove(7));
        // A column left inside a column merges into it.
        let mut m = t("V[0@400,H[1@500,V[2@500,3@500]@500]@600]");
        assert!(m.remove(1));
        assert_eq!(m.leaves(), [0, 2, 3]);
        assert_eq!(m.encode(), "V[0@400,2@300,3@300]");
    }

    #[test]
    fn the_first_group_removed_gives_its_room_to_the_next() {
        let mut n = t("H[0@300,1@300,2@400]");
        n.remove(0);
        assert_eq!(n.encode(), "H[1@600,2@400]");
    }

    #[test]
    fn equalizing_all_or_one_row() {
        let mut n = t("H[0@800,V[1@900,2@100]@200]");
        let mut one = n.clone();
        assert!(one.equalize_at(&[]));
        assert_eq!(one.encode(), "H[0@500,V[1@900,2@100]@500]");
        n.equalize();
        assert_eq!(n.encode(), "H[0@500,V[1@500,2@500]@500]");
        assert!(!n.equalize_at(&[0]), "a group is not a row");
        let mut three = t("H[0@900,1@50,2@50]");
        three.equalize();
        assert_eq!(three.encode(), "H[0@333,1@333,2@334]");
    }

    #[test]
    fn shares_are_set_at_a_path_and_made_to_add_up() {
        let mut n = t("H[0@500,V[1@500,2@500]@500]");
        assert!(n.set_shares_at(&[1], &[1, 3]));
        assert_eq!(n.encode(), "H[0@500,V[1@250,2@750]@500]");
        assert!(n.set_shares_at(&[], &[3, 1]));
        assert_eq!(n.encode(), "H[0@750,V[1@250,2@750]@250]");
        assert!(!n.set_shares_at(&[], &[1]));
        assert_eq!(n.at(&[1, 1]), Some(&Node::Leaf(2)));
        assert_eq!(n.at(&[0, 1]), None);
    }

    #[test]
    fn the_tree_survives_its_text_and_bad_text_is_refused() {
        for s in ["0", "H[0@500,1@500]", "V[0@300,H[1@500,2@500]@700]"] {
            assert_eq!(t(s).encode(), s);
        }
        for s in [
            "",
            "H[0@500]",
            "H[0@500,0@500]",
            "X[0@1,1@1]",
            "H[0@500,1@500",
            "H[0,1]",
            "H[0@5,1@5]x",
        ] {
            assert!(Node::decode(s).is_none(), "{s}");
        }
        // Too many groups.
        let many = format!(
            "H[{}]",
            (0..7)
                .map(|i| format!("{i}@100"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(Node::decode(&many).is_none());
        // Shares edited by hand are scaled.
        assert_eq!(t("H[0@1,1@1]").encode(), "H[0@500,1@500]");
    }

    #[test]
    fn stepping_wraps_round_the_reading_order() {
        let n = t("H[0@500,V[1@500,2@500]@500]");
        assert_eq!(n.step(0, 1), Some(1));
        assert_eq!(n.step(2, 1), Some(0));
        assert_eq!(n.step(0, -1), Some(2));
        assert_eq!(n.step(9, 1), None);
    }

    #[test]
    fn sizes_follow_the_shares_and_add_up() {
        assert_eq!(fit_sizes(1000, &[500, 500], 80), [500, 500]);
        assert_eq!(
            fit_sizes(1001, &[333, 333, 334], 80).iter().sum::<i32>(),
            1001
        );
        assert_eq!(fit_sizes(0, &[1, 1], 80), [0, 0]);
    }

    #[test]
    fn no_size_goes_under_the_least_while_there_is_room() {
        // A sliver is lifted to the least; the others give it up in proportion.
        let s = fit_sizes(600, &[990, 5, 5], 100);
        assert!(s.iter().all(|x| *x >= 100), "{s:?}");
        assert_eq!(s.iter().sum::<i32>(), 600);
        assert_eq!(s[1], 100);
        // No room for the least: all equal.
        assert_eq!(fit_sizes(150, &[900, 100], 100), [75, 75]);
        // Two slivers.
        let s = fit_sizes(500, &[1, 1, 998], 120);
        assert_eq!(s, [120, 120, 260]);
    }
}
