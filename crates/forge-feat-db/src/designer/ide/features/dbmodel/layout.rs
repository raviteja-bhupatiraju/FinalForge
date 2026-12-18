//! Clusters for the auto-layout of big schemas: the tables that belong together (linked by foreign
//! keys) are drawn together, a cluster as a block, the loose tables in one block of their own.  A
//! linked group that is too big to read is split by modularity-driven local moves (Louvain's first phase), which keeps
//! densely linked tables together.  Pure functions on indexes; the diagram turns the cluster
//! numbers into the layout's groups.

/// The cluster of each of `n` tables linked by `edges` (pairs of table indexes).  Numbers start at 0
/// and run from the biggest cluster down; tables with no link at all share the last one.  A linked
/// group of more than `max_size` tables is split into smaller clusters.
pub fn clusters(n: usize, edges: &[(usize, usize)], max_size: usize) -> Vec<usize> {
    let max_size = max_size.max(2);
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(a, b) in edges {
        if a != b && a < n && b < n {
            if !adj[a].contains(&b) {
                adj[a].push(b);
            }
            if !adj[b].contains(&a) {
                adj[b].push(a);
            }
        }
    }
    // Connected components.
    let mut comp = vec![usize::MAX; n];
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for s in 0..n {
        if comp[s] != usize::MAX || adj[s].is_empty() {
            continue;
        }
        let mut members = vec![s];
        comp[s] = comps.len();
        let mut k = 0;
        while k < members.len() {
            for &m in &adj[members[k]] {
                if comp[m] == usize::MAX {
                    comp[m] = comps.len();
                    members.push(m);
                }
            }
            k += 1;
        }
        comps.push(members);
    }
    // Big components are split.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for members in comps {
        if members.len() <= max_size {
            groups.push(members);
        } else {
            groups.extend(split(&members, &adj, max_size));
        }
    }
    groups.sort_by(|a, b| b.len().cmp(&a.len()).then(a[0].cmp(&b[0])));
    let loose = groups.len();
    let mut out = vec![loose; n];
    for (c, g) in groups.iter().enumerate() {
        for &m in g {
            out[m] = c;
        }
    }
    out
}

/// Louvain's first phase inside one component: every table starts alone and moves to the
/// neighboring cluster that raises the modularity most (the smallest cluster number on a tie), in
/// index order, until nothing moves or 20 rounds are done.  That keeps densely linked tables together
/// and cuts where few foreign keys cross.  A cluster still over `max_size` is cut in index order.
fn split(members: &[usize], adj: &[Vec<usize>], max_size: usize) -> Vec<Vec<usize>> {
    let mut members: Vec<usize> = members.to_vec();
    members.sort_unstable();
    let deg = |m: usize| adj[m].len() as f64;
    let two_m: f64 = members.iter().map(|&m| deg(m)).sum();
    let mut comm: Vec<usize> = (0..adj.len()).collect();
    let mut tot: Vec<f64> = (0..adj.len()).map(&deg).collect();
    for _ in 0..20 {
        let mut moved = false;
        for &i in &members {
            let k = deg(i);
            let current = comm[i];
            tot[current] -= k;
            let mut links: Vec<(usize, f64)> = vec![(current, 0.0)];
            for &o in &adj[i] {
                match links.iter_mut().find(|(c, _)| *c == comm[o]) {
                    Some(l) => l.1 += 1.0,
                    None => links.push((comm[o], 1.0)),
                }
            }
            let gain = |c: usize, w: f64| w - tot[c] * k / two_m;
            let stay = gain(current, links[0].1);
            let mut best = (current, stay);
            for &(c, w) in &links[1..] {
                let g = gain(c, w);
                if g > best.1 + 1e-9
                    || ((g - best.1).abs() <= 1e-9 && c < best.0 && best.0 != current)
                {
                    best = (c, g);
                }
            }
            comm[i] = best.0;
            tot[best.0] += k;
            if best.0 != current {
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let mut by: Vec<(usize, Vec<usize>)> = Vec::new();
    for &m in &members {
        match by.iter_mut().find(|(c, _)| *c == comm[m]) {
            Some((_, v)) => v.push(m),
            None => by.push((comm[m], vec![m])),
        }
    }
    by.into_iter()
        .flat_map(|(_, v)| {
            v.chunks(max_size)
                .map(<[usize]>::to_vec)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The layout group name of a cluster number (sorts in cluster order).
pub fn group_name(cluster: usize) -> String {
    format!("{cluster:04}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_tables_share_a_cluster_and_loose_ones_the_last() {
        // 0-1-2 linked, 3-4 linked, 5 and 6 alone.
        let c = clusters(7, &[(0, 1), (1, 2), (3, 4)], 10);
        assert_eq!(c[0], c[1]);
        assert_eq!(c[1], c[2]);
        assert_eq!(c[3], c[4]);
        assert_ne!(c[0], c[3]);
        assert_eq!(c[0], 0, "the biggest first");
        assert_eq!((c[5], c[6]), (2, 2), "{c:?}");
    }

    #[test]
    fn two_dense_groups_joined_by_one_key_are_split() {
        // Two cliques of 6 joined by a single edge; at most 8 per cluster.
        let mut edges = Vec::new();
        for base in [0usize, 6] {
            for i in 0..6 {
                for j in i + 1..6 {
                    edges.push((base + i, base + j));
                }
            }
        }
        edges.push((5, 6));
        let c = clusters(12, &edges, 8);
        assert!((0..6).all(|i| c[i] == c[0]), "{c:?}");
        assert!((6..12).all(|i| c[i] == c[6]), "{c:?}");
        assert_ne!(c[0], c[6]);
    }

    #[test]
    fn a_long_chain_is_cut_to_the_size_limit_and_every_table_gets_a_cluster() {
        let edges: Vec<(usize, usize)> = (0..29).map(|i| (i, i + 1)).collect();
        let c = clusters(30, &edges, 10);
        let max = *c.iter().max().unwrap();
        for k in 0..=max {
            let n = c.iter().filter(|x| **x == k).count();
            assert!((1..=10).contains(&n), "cluster {k} has {n}: {c:?}");
        }
    }

    #[test]
    fn no_tables_and_self_references_are_fine() {
        assert!(clusters(0, &[], 5).is_empty());
        assert_eq!(clusters(2, &[(0, 0), (1, 1)], 5), [0, 0]);
        assert_eq!(group_name(3), "0003");
    }
}
