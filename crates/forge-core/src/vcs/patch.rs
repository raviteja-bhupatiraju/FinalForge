//! Unified diffs of one file split into hunks, and patches for one hunk
//! or some of its lines (`git apply --cached` stages them, with
//! `--reverse` unstages or reverts them).

use std::collections::HashSet;

use super::diff::Hunk;

/// One hunk of a file's diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    /// The `@@ -a,b +c,d @@ context` line.
    pub header: String,
    pub old_start: usize,
    pub new_start: usize,
    /// The hunk's lines, each with its leading ` `, `+`, `-` or `\`.
    pub lines: Vec<String>,
}

impl DiffHunk {
    pub fn added(&self) -> usize {
        self.lines.iter().filter(|l| l.starts_with('+')).count()
    }
    pub fn removed(&self) -> usize {
        self.lines.iter().filter(|l| l.starts_with('-')).count()
    }
}

/// A file's diff: the lines before the first hunk, then the hunks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub header: String,
    pub hunks: Vec<DiffHunk>,
    /// `Binary files ... differ`.
    pub binary: bool,
}

/// Parses the output of `git diff` for one file.
pub fn parse(diff: &str) -> FileDiff {
    let mut out = FileDiff::default();
    let mut cur: Option<DiffHunk> = None;
    for line in diff.split_inclusive('\n') {
        let l = line.trim_end_matches(['\n', '\r']);
        if l.starts_with("@@ ") {
            if let Some(h) = cur.take() {
                out.hunks.push(h);
            }
            let (o, n) = starts(l);
            cur = Some(DiffHunk {
                header: l.to_string(),
                old_start: o,
                new_start: n,
                lines: Vec::new(),
            });
        } else if let Some(h) = &mut cur {
            h.lines.push(l.to_string());
        } else {
            if l.starts_with("Binary files") || l.starts_with("GIT binary patch") {
                out.binary = true;
            }
            out.header.push_str(line);
            if !line.ends_with('\n') {
                out.header.push('\n');
            }
        }
    }
    if let Some(h) = cur {
        out.hunks.push(h);
    }
    out
}

/// `@@ -12,3 +14,4 @@` -> (12, 14).
fn starts(header: &str) -> (usize, usize) {
    let mut it = header.split_whitespace().skip(1);
    let num = |s: Option<&str>, sign: char| {
        s.and_then(|s| s.strip_prefix(sign))
            .and_then(|s| s.split(',').next())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    };
    (num(it.next(), '-'), num(it.next(), '+'))
}

/// A patch of `diff`'s hunk `n`; `only`: the indexes (into the hunk's
/// lines) of the changed lines to take (`None`: all of them).  Lines not
/// taken stay as the side they would have been left as: unselected
/// additions are dropped, unselected removals become context.  For a
/// reverse patch (`reverse`, unstaging or reverting) it is the other way
/// around.
pub fn hunk_patch(
    diff: &FileDiff,
    n: usize,
    only: Option<&HashSet<usize>>,
    reverse: bool,
) -> Option<String> {
    let h = diff.hunks.get(n)?;
    let mut body = Vec::new();
    let (mut old_len, mut new_len) = (0usize, 0usize);
    for (i, l) in h.lines.iter().enumerate() {
        let taken = only.is_none_or(|s| s.contains(&i));
        let (kind, text) = l.split_at(l.chars().next().map_or(0, char::len_utf8));
        match kind {
            "+" if taken => {
                body.push(l.clone());
                new_len += 1;
            }
            "+" => {
                // Not taken: forward drops it; reverse keeps it as context (it is in the target).
                if reverse {
                    body.push(format!(" {text}"));
                    old_len += 1;
                    new_len += 1;
                }
            }
            "-" if taken => {
                body.push(l.clone());
                old_len += 1;
            }
            "-" => {
                if !reverse {
                    body.push(format!(" {text}"));
                    old_len += 1;
                    new_len += 1;
                }
            }
            "\\" => body.push(l.clone()),
            _ => {
                body.push(l.clone());
                old_len += 1;
                new_len += 1;
            }
        }
    }
    if only.is_some()
        && !body
            .iter()
            .any(|l| l.starts_with('+') || l.starts_with('-'))
    {
        return None;
    }
    let mut out = diff.header.clone();
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        h.old_start, old_len, h.new_start, new_len
    ));
    for l in body {
        out.push_str(&l);
        out.push('\n');
    }
    Some(out)
}

/// The lines of `text` with their own endings (`\n` or `\r\n`; the last one may have none), as many
/// as `diff::lines` finds.  The patch builders write these, so a file's real line endings and a
/// missing final newline reach `git apply` unchanged (FEATA-03).
pub fn raw_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// One patch line: `sign`, the text of `raw` without its ending, `\n`; when `raw` has no final
/// newline, the `\ No newline at end of file` marker follows.  `strip_cr` drops a `\r` ending
/// (the file is converted to CRLF only when checked out: git's own index holds LF).
fn push_line(s: &mut String, sign: char, raw: &str, strip_cr: bool) {
    let body = raw.strip_suffix('\n').unwrap_or(raw);
    let body = if strip_cr {
        body.strip_suffix('\r').unwrap_or(body)
    } else {
        body
    };
    s.push(sign);
    s.push_str(body);
    s.push('\n');
    if !raw.ends_with('\n') {
        s.push_str("\\ No newline at end of file\n");
    }
}

/// `diff::lines` ignores whether the last line ends with a newline, but the patch must not: a change
/// that inserts after an unterminated last line, or deletes lines before one that becomes
/// unterminated, also replaces that line (with and without its newline).  Returns the range
/// `(old_start, old_len, new_start, new_len)` to write, widened by that line when needed;
/// `prev_old_end` / `prev_new_end`: what an earlier unit of the patch already covers.
fn widen_for_eof(
    old_raw: &[&str],
    new_raw: &[&str],
    r: (usize, usize, usize, usize),
    prev_old_end: usize,
    prev_new_end: usize,
) -> (usize, usize, usize, usize) {
    let (os, ol, ns, nl) = r;
    let open = |raw: &[&str]| raw.last().is_some_and(|l| !l.ends_with('\n'));
    let insert_after_open_end = ol == 0 && os == old_raw.len() && open(old_raw);
    let delete_before_open_end = nl == 0 && ns == new_raw.len() && open(new_raw);
    if (insert_after_open_end || delete_before_open_end)
        && os >= 1
        && ns >= 1
        && prev_old_end < os
        && prev_new_end < ns
    {
        (os - 1, ol + 1, ns - 1, nl + 1)
    } else {
        r
    }
}

/// A patch of one hunk of [`Hunk`]s between two texts, without context lines (apply it with
/// `git apply --unidiff-zero`).  `old_raw` / `new_raw`: [`raw_lines`] of the two texts.  The `-`
/// lines are the old lines as they are; the `+` lines are the new ones, and
/// `normalize_new_crlf` drops their `\r` (a working file git converts to CRLF at checkout).
pub fn zero_context_patch(
    rel: &str,
    old_raw: &[&str],
    new_raw: &[&str],
    h: &Hunk,
    normalize_new_crlf: bool,
) -> String {
    let (hos, hol, hns, hnl) = widen_for_eof(
        old_raw,
        new_raw,
        (h.old_start, h.old_len, h.new_start, h.new_len),
        0,
        0,
    );
    // A range of no lines is named by the line before it.
    let os = if hol == 0 { hos } else { hos + 1 };
    let ns = if hnl == 0 { hns } else { hns + 1 };
    let mut s = format!(
        "diff --git a/{rel} b/{rel}\n--- a/{rel}\n+++ b/{rel}\n@@ -{os},{hol} +{ns},{hnl} @@\n"
    );
    for l in old_raw.iter().skip(hos).take(hol) {
        push_line(&mut s, '-', l, false);
    }
    for l in new_raw.iter().skip(hns).take(hnl) {
        push_line(&mut s, '+', l, normalize_new_crlf);
    }
    s
}

/// The smallest change of a diff that can be taken alone: one removed line, one added line, or a
/// removed line and the added line that replaces it (the i-th removed line of a modified hunk pairs
/// with its i-th added line, so selecting the visible changed line takes both halves).  Line
/// numbers are 0-based; a length of 0 is a pure insertion or deletion at that position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineUnit {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
}

impl LineUnit {
    fn touches(&self, old: &HashSet<usize>, new: &HashSet<usize>) -> bool {
        (self.old_start..self.old_start + self.old_len).any(|l| old.contains(&l))
            || (self.new_start..self.new_start + self.new_len).any(|l| new.contains(&l))
    }
}

/// The units of `hunks`, in file order.
pub fn line_units(hunks: &[Hunk]) -> Vec<LineUnit> {
    let mut out = Vec::new();
    for h in hunks {
        let (nr, na) = (h.old_len, h.new_len);
        for k in 0..nr.max(na) {
            out.push(if k < nr && k < na {
                LineUnit {
                    old_start: h.old_start + k,
                    old_len: 1,
                    new_start: h.new_start + k,
                    new_len: 1,
                }
            } else if k < nr {
                LineUnit {
                    old_start: h.old_start + k,
                    old_len: 1,
                    new_start: h.new_start + na,
                    new_len: 0,
                }
            } else {
                LineUnit {
                    old_start: h.old_start + nr,
                    old_len: 0,
                    new_start: h.new_start + k,
                    new_len: 1,
                }
            });
        }
    }
    out
}

/// The units that touch a selected old line or a selected new line (0-based line numbers).
pub fn units_touching(
    units: &[LineUnit],
    old_lines: &HashSet<usize>,
    new_lines: &HashSet<usize>,
) -> Vec<LineUnit> {
    units
        .iter()
        .filter(|u| u.touches(old_lines, new_lines))
        .copied()
        .collect()
}

/// A zero-context patch of `units` (in file order) of the change from `old` to `new`, for
/// `git apply --unidiff-zero`: forward it stages (or applies to a file holding `old`); with
/// `reverse` it is for `git apply --reverse` to a file holding `new` (unstage, revert).  The
/// position hints of every hunk account for the hunks before it, which is how git finds a pure
/// insertion.  `old_raw` / `new_raw` are [`raw_lines`] of the texts; `normalize_new_crlf`: see
/// [`zero_context_patch`].  `None`: no units.
pub fn units_patch(
    rel: &str,
    old_raw: &[&str],
    new_raw: &[&str],
    units: &[LineUnit],
    reverse: bool,
    normalize_new_crlf: bool,
) -> Option<String> {
    if units.is_empty() {
        return None;
    }
    let mut s = format!("diff --git a/{rel} b/{rel}\n--- a/{rel}\n+++ b/{rel}\n");
    let mut cum: i64 = 0;
    let (mut prev_old_end, mut prev_new_end) = (0usize, 0usize);
    for u in units {
        let (uos, uol, uns, unl) = widen_for_eof(
            old_raw,
            new_raw,
            (u.old_start, u.old_len, u.new_start, u.new_len),
            prev_old_end,
            prev_new_end,
        );
        let one = |n: usize| usize::from(n > 0);
        let (os, ns) = if reverse {
            // The hint is where the lines go in the file being reverted; the other number is true.
            let target = (uns as i64 - cum).max(0) as usize;
            (target + one(uol), uns + one(unl))
        } else {
            let target = (uos as i64 + cum).max(0) as usize;
            (uos + one(uol), target + one(unl))
        };
        s.push_str(&format!("@@ -{os},{uol} +{ns},{unl} @@\n"));
        for l in old_raw.iter().skip(uos).take(uol) {
            push_line(&mut s, '-', l, false);
        }
        for l in new_raw.iter().skip(uns).take(unl) {
            push_line(&mut s, '+', l, normalize_new_crlf);
        }
        cum += u.new_len as i64 - u.old_len as i64;
        prev_old_end = uos + uol;
        prev_new_end = uns + unl;
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = "diff --git a/f.txt b/f.txt\nindex 1..2 100644\n--- a/f.txt\n+++ b/f.txt\n@@ -1,4 +1,5 @@\n a\n-b\n+B\n+B2\n c\n@@ -20,2 +21,2 @@ fn x\n d\n-e\n+E\n";

    #[test]
    fn hunks_are_split() {
        let d = parse(D);
        assert!(d.header.ends_with("+++ b/f.txt\n"));
        assert_eq!(d.hunks.len(), 2);
        assert_eq!((d.hunks[0].old_start, d.hunks[0].new_start), (1, 1));
        assert_eq!((d.hunks[1].old_start, d.hunks[1].new_start), (20, 21));
        assert_eq!((d.hunks[0].added(), d.hunks[0].removed()), (2, 1));
        assert!(parse("Binary files a/x and b/x differ\n").binary);
    }

    #[test]
    fn a_hunk_becomes_a_patch() {
        let d = parse(D);
        let p = hunk_patch(&d, 1, None, false).unwrap();
        assert!(p.contains("@@ -20,2 +21,2 @@\n d\n-e\n+E\n"));
        assert!(p.starts_with("diff --git"));
    }

    #[test]
    fn a_hunk_of_two_texts_becomes_a_zero_context_patch() {
        let (old, new) = (["a", "b", "c"], ["a", "B", "B2", "c", "d"]);
        let hunks = crate::vcs::diff::diff_lines(&old, &new);
        assert_eq!(hunks.len(), 2);
        let (oraw, nraw) = (
            ["a\n", "b\n", "c\n"],
            ["a\n", "B\n", "B2\n", "c\r\n", "d\r\n"],
        );
        let p = zero_context_patch("f.txt", &oraw, &nraw, &hunks[0], false);
        assert!(p.contains("@@ -2,1 +2,2 @@\n-b\n+B\n+B2\n"), "{p}");
        let p = zero_context_patch("f.txt", &oraw, &nraw, &hunks[1], false);
        assert!(p.contains("@@ -3,0 +5,1 @@\n+d\r\n"), "{p}");
        let p = zero_context_patch("f.txt", &oraw, &nraw, &hunks[1], true);
        assert!(p.contains("@@ -3,0 +5,1 @@\n+d\n"), "{p}");
    }

    #[test]
    fn some_lines_of_a_hunk_make_a_partial_patch() {
        let d = parse(D);
        // Take only the first added line (index 2 is "+B"): the removal stays context.
        let only: HashSet<usize> = [2].into_iter().collect();
        let p = hunk_patch(&d, 0, Some(&only), false).unwrap();
        assert!(p.contains("@@ -1,3 +1,4 @@\n a\n b\n+B\n c\n"), "{p}");
        // Nothing changed selected: no patch.
        let none: HashSet<usize> = [0].into_iter().collect();
        assert!(hunk_patch(&d, 0, Some(&none), false).is_none());
    }

    #[test]
    fn raw_lines_match_diff_lines() {
        for t in ["", "a", "a\n", "a\r\nb", "\n", "a\n\n"] {
            assert_eq!(
                raw_lines(t).len(),
                crate::vcs::diff::lines(t).len(),
                "{t:?}"
            );
        }
        assert_eq!(raw_lines("a\r\nb"), ["a\r\n", "b"]);
    }

    #[test]
    fn a_last_line_without_newline_gets_the_marker() {
        // FEATA-03: old `a\nb`, new `a\nB`.
        let (oraw, nraw) = (raw_lines("a\nb"), raw_lines("a\nB"));
        let (o, n) = (
            crate::vcs::diff::lines("a\nb"),
            crate::vcs::diff::lines("a\nB"),
        );
        let hunks = crate::vcs::diff::diff_lines(&o, &n);
        let p = zero_context_patch("f", &oraw, &nraw, &hunks[0], false);
        assert!(
            p.ends_with("@@ -2,1 +2,1 @@\n-b\n\\ No newline at end of file\n+B\n\\ No newline at end of file\n"),
            "{p}"
        );
    }

    #[test]
    fn an_insertion_after_an_unterminated_line_replaces_that_line() {
        // FEATA-03: old `a\nb`, new `a\nb\nc\n`.
        let (oraw, nraw) = (raw_lines("a\nb"), raw_lines("a\nb\nc\n"));
        let (o, n) = (
            crate::vcs::diff::lines("a\nb"),
            crate::vcs::diff::lines("a\nb\nc\n"),
        );
        let hunks = crate::vcs::diff::diff_lines(&o, &n);
        let p = zero_context_patch("f", &oraw, &nraw, &hunks[0], false);
        assert!(
            p.ends_with("@@ -2,1 +2,2 @@\n-b\n\\ No newline at end of file\n+b\n+c\n"),
            "{p}"
        );
    }
}
