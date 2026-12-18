//! Line diffs (Myers' O(ND) algorithm): the hunks between two texts, the
//! change kind of each line for the editor's gutter bars, and the rows
//! of a side-by-side view.

/// A run of changed lines: `old_len` lines at `old_start` became
/// `new_len` lines at `new_start` (0-based).  An insertion has `old_len`
/// 0, a deletion `new_len` 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
}

impl Hunk {
    pub fn kind(&self) -> ChangeKind {
        match (self.old_len, self.new_len) {
            (0, _) => ChangeKind::Added,
            (_, 0) => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        }
    }
}

/// How a line of the new text changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    /// Lines were deleted just above this line (or below the last).
    Deleted,
}

/// The lines of `text` (without their endings; a final newline adds no
/// empty line).
pub fn lines(text: &str) -> Vec<&str> {
    let mut v: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if v.last() == Some(&"") {
        v.pop();
    }
    v
}

/// The hunks that turn `old` into `new`.
pub fn diff_lines(old: &[&str], new: &[&str]) -> Vec<Hunk> {
    // Common head and tail first: most edits are small.
    let mut head = 0;
    while head < old.len() && head < new.len() && old[head] == new[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < old.len() - head
        && tail < new.len() - head
        && old[old.len() - 1 - tail] == new[new.len() - 1 - tail]
    {
        tail += 1;
    }
    let a = &old[head..old.len() - tail];
    let b = &new[head..new.len() - tail];
    let mut ops = myers(a, b);
    for h in &mut ops {
        h.old_start += head;
        h.new_start += head;
    }
    ops
}

/// The hunks between two texts.
pub fn diff_texts(old: &str, new: &str) -> Vec<Hunk> {
    diff_lines(&lines(old), &lines(new))
}

/// Makes the change from `from` to `to` in `now`, a later version of `from`.  `None` when the
/// lines the change is in, or next to, are not in `now` as they were.
pub fn reapply(from: &str, to: &str, now: &str) -> Option<String> {
    let split = |t| -> Vec<&str> { str::split_inclusive(t, '\n').collect() };
    let (a, b, t) = (split(from), split(to), split(now));
    // Where each line of `from` is in `now`, both with a line before the first and after the last.
    let mut at: Vec<Option<usize>> = vec![Some(0)];
    let (mut o, mut n) = (0, 0);
    for h in diff_lines(&a, &t) {
        at.extend((o..h.old_start).map(|i| Some(i - o + n + 1)));
        at.extend(std::iter::repeat_n(None, h.old_len));
        (o, n) = (h.old_start + h.old_len, h.new_start + h.new_len);
    }
    at.extend((o..a.len()).map(|i| Some(i - o + n + 1)));
    at.push(Some(t.len() + 1));
    let says_something = |l: &str| l.chars().any(char::is_alphanumeric);
    // The lines around `p..p + len` are together as they were, and so is the last line before
    // them that is not just a bracket (which could be any).
    let fits = |p: usize, len: usize| {
        let known = (0..p).rev().find(|&i| says_something(a[i]));
        at[p].is_some_and(|first| (1..=len + 1).all(|k| at[p + k] == Some(first + k)))
            && known.is_none_or(|i| at[i + 1].is_some())
    };
    let hunks = diff_lines(&a, &b);
    let mut out = String::with_capacity(now.len() + to.len().saturating_sub(from.len()));
    let mut done = 0;
    for (i, h) in hunks.iter().enumerate() {
        let mut new = b[h.new_start..h.new_start + h.new_len].to_vec();
        let mut p = h.old_start;
        if h.old_len == 0 && !fits(p, 0) {
            // Inserted lines can be told from their neighbors in more than one way ("}" before
            // or after): take the one whose neighbors are still there.
            let low = i
                .checked_sub(1)
                .map_or(0, |j| hunks[j].old_start + hunks[j].old_len + 1);
            let high = hunks.get(i + 1).map_or(a.len(), |next| next.old_start - 1);
            while p > low && new.last() == Some(&a[p - 1]) {
                new.rotate_right(1);
                p -= 1;
            }
            while !fits(p, 0) && p < high && new[0] == a[p] {
                new.rotate_left(1);
                p += 1;
            }
        }
        if !fits(p, h.old_len) {
            return None;
        }
        let start = at[p]?;
        out.extend(t[done..start].iter().copied());
        out.extend(new);
        done = start + h.old_len;
    }
    out.extend(t[done..].iter().copied());
    Some(out)
}

/// Myers' greedy algorithm with the V arrays kept for the walk back.
fn myers(a: &[&str], b: &[&str]) -> Vec<Hunk> {
    let (n, m) = (a.len(), b.len());
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 || m == 0 {
        return vec![Hunk {
            old_start: 0,
            old_len: n,
            new_start: 0,
            new_len: m,
        }];
    }
    let max = n + m;
    // Too different to be worth it: one hunk.
    let limit = max.min(4000);
    // The V arrays hold x (at most `n + d`) as `u32`, half the memory of
    // `usize`; a longer text is one hunk.
    if u32::try_from(n + limit + 1).is_err() {
        return vec![Hunk {
            old_start: 0,
            old_len: n,
            new_start: 0,
            new_len: m,
        }];
    }
    let off = max as isize;
    let mut v = vec![0u32; 2 * max + 2];
    // Step `d`'s walk back reads diagonals `-d..=d` of the V before it:
    // only those are kept (O(D²) memory, not O(D·(N+M))).
    let mut trace: Vec<Vec<u32>> = Vec::new();
    let mut found = false;
    'outer: for d in 0..=limit as isize {
        trace.push(v[(off - d) as usize..=(off + d) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) {
                v[i + 1] as usize
            } else {
                v[i - 1] as usize + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[i] = x as u32;
            if x >= n && y >= m {
                found = true;
                break 'outer;
            }
            k += 2;
        }
    }
    if !found {
        return vec![Hunk {
            old_start: 0,
            old_len: n,
            new_start: 0,
            new_len: m,
        }];
    }
    // Walk back: each step is a deletion or an insertion, then a snake.
    let mut edits: Vec<(bool, usize, usize)> = Vec::new(); // (insert?, x, y) before the edit
    let (mut x, mut y) = (n as isize, m as isize);
    for d in (1..trace.len() as isize).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let i = |k: isize| (k + d) as usize;
        let prev_k = if k == -d || (k != d && v[i(k - 1)] < v[i(k + 1)]) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = v[i(prev_k)] as isize;
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            edits.push((true, prev_x as usize, prev_y as usize)); // insert b[prev_y]
        } else {
            edits.push((false, prev_x as usize, prev_y as usize)); // delete a[prev_x]
        }
        x = prev_x;
        y = prev_y;
    }
    edits.reverse();
    // Group consecutive edits into hunks.
    let mut hunks: Vec<Hunk> = Vec::new();
    for (insert, x, y) in edits {
        let (os, ns) = (x, y);
        match hunks.last_mut() {
            Some(h) if h.old_start + h.old_len == os && h.new_start + h.new_len == ns => {
                if insert {
                    h.new_len += 1;
                } else {
                    h.old_len += 1;
                }
            }
            _ => hunks.push(if insert {
                Hunk {
                    old_start: os,
                    old_len: 0,
                    new_start: ns,
                    new_len: 1,
                }
            } else {
                Hunk {
                    old_start: os,
                    old_len: 1,
                    new_start: ns,
                    new_len: 0,
                }
            }),
        }
    }
    hunks
}

/// The change of each line of the new text that changed: `(line, kind)`
/// for the gutter.  A deletion marks the line below it (the last line
/// when it was at the end).
pub fn line_changes(hunks: &[Hunk], new_line_count: usize) -> Vec<(usize, ChangeKind)> {
    let mut out = Vec::new();
    for h in hunks {
        match h.kind() {
            ChangeKind::Deleted => out.push((
                h.new_start.min(new_line_count.saturating_sub(1)),
                ChangeKind::Deleted,
            )),
            k => out.extend((h.new_start..h.new_start + h.new_len).map(|l| (l, k))),
        }
    }
    out
}

/// A row of a side-by-side diff: the old line, the new line (`None`: a
/// filler row on that side).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    /// Inside a hunk.
    pub changed: bool,
}

/// The rows of a side-by-side view: equal lines side by side, a hunk's
/// old and new lines paired, the shorter side padded.
pub fn side_by_side(hunks: &[Hunk], old_len: usize, new_len: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut o, mut n) = (0, 0);
    for h in hunks {
        while o < h.old_start && n < h.new_start {
            rows.push(Row {
                old: Some(o),
                new: Some(n),
                changed: false,
            });
            o += 1;
            n += 1;
        }
        for k in 0..h.old_len.max(h.new_len) {
            rows.push(Row {
                old: (k < h.old_len).then_some(h.old_start + k),
                new: (k < h.new_len).then_some(h.new_start + k),
                changed: true,
            });
        }
        o = h.old_start + h.old_len;
        n = h.new_start + h.new_len;
    }
    while o < old_len || n < new_len {
        rows.push(Row {
            old: (o < old_len).then_some(o),
            new: (n < new_len).then_some(n),
            changed: false,
        });
        o += 1;
        n += 1;
    }
    rows
}

/// A unified (inline) diff for people: `(text, kind)` lines, kind `' '`,
/// `'-'` or `'+'`, with `context` equal lines around each hunk and `@@`
/// headers; the line numbers each row has on its side.
pub fn unified(
    old: &[&str],
    new: &[&str],
    hunks: &[Hunk],
    context: usize,
) -> Vec<(String, char, Option<usize>, Option<usize>)> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < hunks.len() {
        // Merge hunks whose context overlaps.
        let start = k;
        while k + 1 < hunks.len()
            && hunks[k + 1].old_start <= hunks[k].old_start + hunks[k].old_len + 2 * context
        {
            k += 1;
        }
        let (first, last) = (hunks[start], hunks[k]);
        let o0 = first.old_start.saturating_sub(context);
        let n0 = first.new_start - (first.old_start - o0).min(first.new_start);
        let o1 = (last.old_start + last.old_len + context).min(old.len());
        let n1 = (last.new_start + last.new_len + context).min(new.len());
        out.push((
            format!("@@ -{},{} +{},{} @@", o0 + 1, o1 - o0, n0 + 1, n1 - n0),
            '@',
            None,
            None,
        ));
        let (mut o, mut n) = (o0, n0);
        for h in &hunks[start..=k] {
            while o < h.old_start {
                out.push((old[o].to_string(), ' ', Some(o), Some(n)));
                o += 1;
                n += 1;
            }
            for (l, line) in old.iter().enumerate().skip(h.old_start).take(h.old_len) {
                out.push((line.to_string(), '-', Some(l), None));
            }
            for (l, line) in new.iter().enumerate().skip(h.new_start).take(h.new_len) {
                out.push((line.to_string(), '+', None, Some(l)));
            }
            o = h.old_start + h.old_len;
            n = h.new_start + h.new_len;
        }
        while o < o1 && n < n1 {
            out.push((old[o].to_string(), ' ', Some(o), Some(n)));
            o += 1;
            n += 1;
        }
        k += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_made_again_in_a_later_text() {
        let with = "impl F {\n    fn a() {\n    }\n\n    fn b() {\n    }\n}\n";
        let without = "impl F {\n    fn a() {\n    }\n}\n";
        assert_eq!(reapply(without, with, without).as_deref(), Some(with));
        // Edits before, after, and in the method the removed one followed.
        let edited = "// note\nimpl F {\n    fn a() {\n        go();\n    }\n}\nfn end() {}\n";
        assert_eq!(
            reapply(without, with, edited).unwrap(),
            "// note\nimpl F {\n    fn a() {\n        go();\n    }\n\n    fn b() {\n    }\n}\nfn end() {}\n"
        );
        // A method added in the same place.
        let added = "impl F {\n    fn a() {\n    }\n\n    fn c() {\n    }\n}\n";
        let both = reapply(without, with, added).unwrap();
        assert_eq!(both.matches("fn ").count(), 3, "{both}");
        assert_eq!(
            both.matches('{').count(),
            both.matches('}').count(),
            "{both}"
        );
        // The place is gone, or only looks alike.
        assert_eq!(reapply(without, with, "// rewritten\n"), None);
        assert_eq!(
            reapply(without, with, "mod x {\n    fn z() {\n    }\n}\n"),
            None
        );
        // A changed line, changed again since.
        assert_eq!(
            reapply("a\nb\nc\n", "a\nB\nc\n", "x\na\nb\nc\n").unwrap(),
            "x\na\nB\nc\n"
        );
        assert_eq!(reapply("a\nb\nc\n", "a\nB\nc\n", "a\nbb\nc\n"), None);
    }

    fn apply(old: &[&str], new: &[&str], hunks: &[Hunk]) -> Vec<String> {
        let mut out = Vec::new();
        let mut o = 0;
        for h in hunks {
            out.extend(old[o..h.old_start].iter().map(|s| s.to_string()));
            out.extend(
                new[h.new_start..h.new_start + h.new_len]
                    .iter()
                    .map(|s| s.to_string()),
            );
            o = h.old_start + h.old_len;
        }
        out.extend(old[o..].iter().map(|s| s.to_string()));
        out
    }

    #[test]
    fn hunks_rebuild_the_new_text() {
        let cases: &[(&str, &str)] = &[
            ("a\nb\nc\n", "a\nb\nc\n"),
            ("a\nb\nc\n", "a\nx\nc\n"),
            ("a\nb\nc\n", "a\nb\nc\nd\n"),
            ("a\nb\nc\n", "b\nc\n"),
            ("", "a\nb\n"),
            ("a\nb\n", ""),
            ("a\nb\nc\nd\ne\nf\n", "x\na\nc\nd\ny\nf\nz\n"),
            (
                "one\ntwo\nthree\nfour\n",
                "zero\none\nthree\nthree and a half\nfour\nfive\n",
            ),
        ];
        for (old, new) in cases {
            let (o, n) = (lines(old), lines(new));
            let h = diff_lines(&o, &n);
            assert_eq!(
                apply(&o, &n, &h),
                n.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                "{old:?} -> {new:?}: {h:?}"
            );
            if old == new {
                assert!(h.is_empty());
            }
        }
    }

    #[test]
    fn hunks_say_what_changed() {
        let h = diff_texts("a\nb\nc\nd\n", "a\nB\nc\nnew\nd\n");
        assert_eq!(
            h,
            [
                Hunk {
                    old_start: 1,
                    old_len: 1,
                    new_start: 1,
                    new_len: 1
                },
                Hunk {
                    old_start: 3,
                    old_len: 0,
                    new_start: 3,
                    new_len: 1
                }
            ]
        );
        assert_eq!(
            line_changes(&h, 5),
            [(1, ChangeKind::Modified), (3, ChangeKind::Added)]
        );
        let del = diff_texts("a\nb\nc\n", "a\nc\n");
        assert_eq!(del[0].kind(), ChangeKind::Deleted);
        assert_eq!(line_changes(&del, 2), [(1, ChangeKind::Deleted)]);
        assert_eq!(
            line_changes(&diff_texts("a\nb\n", "a\n"), 1),
            [(0, ChangeKind::Deleted)]
        );
        // CRLF and LF are the same lines.
        assert!(diff_texts("a\r\nb\r\n", "a\nb\n").is_empty());
    }

    #[test]
    fn side_by_side_rows_pad_the_shorter_side() {
        let (o, n) = (lines("a\nb\nc\n"), lines("a\nx\ny\nc\n"));
        let h = diff_lines(&o, &n);
        let rows = side_by_side(&h, o.len(), n.len());
        let pairs: Vec<(Option<usize>, Option<usize>)> =
            rows.iter().map(|r| (r.old, r.new)).collect();
        assert_eq!(
            pairs,
            [
                (Some(0), Some(0)),
                (Some(1), Some(1)),
                (None, Some(2)),
                (Some(2), Some(3))
            ]
        );
        assert!(rows[1].changed && rows[2].changed && !rows[3].changed);
        let u = unified(&o, &n, &h, 3);
        let kinds: String = u.iter().map(|r| r.1).collect();
        assert_eq!(kinds, "@ -++ ");
        assert_eq!(u[0].0, "@@ -1,3 +1,4 @@");
    }
}
