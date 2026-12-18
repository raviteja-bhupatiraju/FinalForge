//! Merge conflict markers in a file: where each conflict is and what
//! taking one side leaves.

/// One conflict: line indexes (0-based) of its markers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The `<<<<<<<` line.
    pub start: usize,
    /// The `|||||||` line of a diff3 conflict.
    pub base: Option<usize>,
    /// The `=======` line.
    pub mid: usize,
    /// The `>>>>>>>` line.
    pub end: usize,
    /// The text after `<<<<<<<` (the current side's name).
    pub current: String,
    /// The text after `>>>>>>>` (the incoming side's name).
    pub incoming: String,
}

/// Which side to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    Current,
    Incoming,
    Both,
}

/// The conflicts of `text`, in order.
pub fn find(text: &str) -> Vec<Conflict> {
    let mut out = Vec::new();
    let mut open: Option<(usize, String, Option<usize>, Option<usize>)> = None;
    for (i, line) in text.lines().enumerate() {
        if let Some(rest) = line.strip_prefix("<<<<<<<") {
            if rest.is_empty() || rest.starts_with(' ') {
                open = Some((i, rest.trim().to_string(), None, None));
            }
        } else if let Some(o) = &mut open {
            if line.starts_with("|||||||") && o.3.is_none() {
                o.2 = Some(i);
            } else if line == "=======" && o.3.is_none() {
                o.3 = Some(i);
            } else if let Some(rest) = line.strip_prefix(">>>>>>>")
                && (rest.is_empty() || rest.starts_with(' '))
                && let Some(mid) = o.3
            {
                out.push(Conflict {
                    start: o.0,
                    base: o.2,
                    mid,
                    end: i,
                    current: o.1.clone(),
                    incoming: rest.trim().to_string(),
                });
                open = None;
            }
        }
    }
    out
}

/// What taking a side of conflict `n` (of [`find`]) leaves: the lines
/// `start..end` (end excluded) of `text` become the returned text.
pub fn replacement(text: &str, n: usize, take: Take) -> Option<(usize, usize, String)> {
    let conflicts = find(text);
    let c = conflicts.get(n)?;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let ours_end = c.base.unwrap_or(c.mid);
    let mut out = String::new();
    for i in c.start + 1..c.end {
        let keep = if Some(i) == c.base || i == c.mid {
            false
        } else if i < ours_end {
            matches!(take, Take::Current | Take::Both)
        } else if i > c.mid {
            matches!(take, Take::Incoming | Take::Both)
        } else {
            false
        };
        if keep && let Some(l) = lines.get(i) {
            out.push_str(l);
            if !l.ends_with('\n') && matches!(take, Take::Both) {
                out.push('\n');
            }
        }
    }
    Some((c.start, c.end + 1, out))
}

/// `text` with conflict `n` (of [`find`]) resolved by taking a side.
pub fn resolve(text: &str, n: usize, take: Take) -> Option<String> {
    let (from, to, with) = replacement(text, n, take)?;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out: String = lines[..from.min(lines.len())].concat();
    out.push_str(&with);
    if to < lines.len() {
        out.push_str(&lines[to..].concat());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "a\n<<<<<<< HEAD\nours 1\nours 2\n=======\ntheirs\n>>>>>>> feature\nb\n<<<<<<< HEAD\nx\n||||||| base\ny\n=======\nz\n>>>>>>> feature\n";

    #[test]
    fn conflicts_are_found() {
        let c = find(T);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].start, c[0].mid, c[0].end), (1, 4, 6));
        assert_eq!(c[0].current, "HEAD");
        assert_eq!(c[0].incoming, "feature");
        assert_eq!(c[1].base, Some(10));
        assert!(find("no markers\n=======\n").is_empty());
    }

    #[test]
    fn a_side_is_taken() {
        assert_eq!(
            resolve(T, 0, Take::Current)
                .unwrap()
                .lines()
                .take(4)
                .collect::<Vec<_>>(),
            ["a", "ours 1", "ours 2", "b"]
        );
        assert_eq!(
            resolve(T, 0, Take::Incoming)
                .unwrap()
                .lines()
                .take(3)
                .collect::<Vec<_>>(),
            ["a", "theirs", "b"]
        );
        assert_eq!(
            resolve(T, 0, Take::Both)
                .unwrap()
                .lines()
                .take(5)
                .collect::<Vec<_>>(),
            ["a", "ours 1", "ours 2", "theirs", "b"]
        );
        let r = resolve(T, 1, Take::Incoming).unwrap();
        assert!(r.ends_with("b\nz\n"));
        assert!(find(&r).len() == 1);
        assert!(resolve(T, 5, Take::Both).is_none());
    }
}
