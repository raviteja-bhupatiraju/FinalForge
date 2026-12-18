//! Folding: the document's ranges (from the syntax tree, the indentation
//! or a language server), which of them are folded, the lines they hide,
//! and the commands: fold or unfold one range, all of them, to a nesting
//! level, a range with everything inside it, all regions or all comments
//! (VS Code's Ctrl+Shift+[ / ], Ctrl+K Ctrl+0..7, Ctrl+K Ctrl+[ / ],
//! Ctrl+K Ctrl+L, Ctrl+K Ctrl+/ and Ctrl+K Ctrl+8).
//!
//! The ranges and their folded state belong to the document: every view
//! of it hides the same lines.

use super::*;

/// Whether `line` opens a region (`// region`, `#region`, `# region`,
/// `//#region`, `/* #region`, `<!-- #region`).
pub(crate) fn is_region_start(line: &str) -> bool {
    let t = line.trim_start();
    let t = t
        .strip_prefix("<!--")
        .or_else(|| t.strip_prefix("/*"))
        .or_else(|| t.strip_prefix("//"))
        .or_else(|| t.strip_prefix('#'))
        .unwrap_or(t);
    let t = t.trim_start().trim_start_matches('#').trim_start();
    t.starts_with("region")
        && t["region".len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_')
}

/// Whether `line` starts a comment block (`/*`, `///`, `//!`, `//`).
pub(crate) fn is_comment_start(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("/*") || t.starts_with("//") || t.starts_with("<!--")
}

impl CodeDoc {
    /// The folding ranges, sorted by (unique) start line.
    pub fn folds(&self) -> &[FoldRange] {
        &self.folds
    }

    /// Recomputes the built-in folding ranges (unless a language server
    /// supplied them), keeping folded ones folded.
    pub(super) fn refresh_default_folds(&mut self) {
        self.folds_stale = false;
        if self.lsp_folds {
            self.recompute_hidden();
            return;
        }
        let ranges = self.default_fold_ranges();
        self.set_fold_list(ranges);
    }

    fn default_fold_ranges(&self) -> Vec<(usize, usize)> {
        match self.syntax.as_ref().filter(|s| s.tree().is_some()) {
            Some(s) => s.fold_ranges(&self.rope),
            None => self.indent_fold_ranges(),
        }
    }

    /// `ranges` without empty or out-of-range ones, sorted by start, one
    /// (the longest) per start line.
    fn clean_fold_ranges(&self, mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
        let n = self.line_count();
        ranges.retain(|(a, b)| b > a && *b < n);
        ranges.sort_by_key(|&(a, b)| (a, std::cmp::Reverse(b)));
        ranges.dedup_by_key(|r| r.0);
        ranges
    }

    fn set_fold_list(&mut self, ranges: Vec<(usize, usize)>) {
        let folded: std::collections::HashSet<usize> = self
            .folds
            .iter()
            .filter(|f| f.folded)
            .map(|f| f.start)
            .collect();
        self.folds = self
            .clean_fold_ranges(ranges)
            .into_iter()
            .map(|(start, end)| FoldRange {
                start,
                end,
                folded: folded.contains(&start),
            })
            .collect();
        self.recompute_hidden();
    }

    /// Recomputes what the last edits left stale (see `folds_stale`).
    pub(super) fn refresh_stale(&mut self) {
        if self.folds_stale {
            self.refresh_default_folds();
            self.unfold_carets();
        }
        if self.search_stale {
            self.refresh_search();
        }
    }

    /// Indentation-based ranges for languages without a parser.
    fn indent_fold_ranges(&self) -> Vec<(usize, usize)> {
        let n = self.line_count();
        if n > 50_000 {
            return Vec::new();
        }
        let indents: Vec<Option<usize>> = (0..n)
            .map(|i| {
                let l = self.rope.line(i);
                let mut c = 0;
                for ch in l.chars() {
                    match ch {
                        ' ' => c += 1,
                        '\t' => c += cells_at('\t', c, self.tab_width, 1),
                        '\n' => return None,
                        _ => return Some(c),
                    }
                }
                None
            })
            .collect();
        let mut out = Vec::new();
        let mut stack: Vec<(usize, usize)> = Vec::new(); // (indent, line)
        let mut last_nonblank = 0;
        for (i, ind) in indents.iter().enumerate() {
            let Some(ind) = *ind else { continue };
            while let Some(&(si, sl)) = stack.last() {
                if ind <= si {
                    stack.pop();
                    if last_nonblank > sl {
                        out.push((sl, last_nonblank));
                    }
                } else {
                    break;
                }
            }
            stack.push((ind, i));
            last_nonblank = i;
        }
        while let Some((_, sl)) = stack.pop() {
            if last_nonblank > sl {
                out.push((sl, last_nonblank));
            }
        }
        out.sort_unstable();
        out
    }

    pub(super) fn recompute_hidden(&mut self) {
        self.touch();
        let mut v: Vec<(usize, usize)> = self
            .folds
            .iter()
            .filter(|f| f.folded)
            .map(|f| (f.start + 1, f.end))
            .collect();
        v.sort_unstable();
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (a, b) in v {
            match out.last_mut() {
                Some(l) if a <= l.1 + 1 => l.1 = l.1.max(b),
                _ => out.push((a, b)),
            }
        }
        self.hidden = out;
    }

    /// Moves the folding ranges through the replacement of lines
    /// `sp.line..=ep.line` (`line_delta` lines more after it).
    pub(super) fn shift_folds(&mut self, sp: TextPos, ep: TextPos, line_delta: isize) {
        let mut out = Vec::with_capacity(self.folds.len());
        for f in &self.folds {
            let mut f = *f;
            if f.start > ep.line {
                f.start = (f.start as isize + line_delta) as usize;
                f.end = (f.end as isize + line_delta) as usize;
            } else if f.start > sp.line {
                continue;
            } else if f.end >= ep.line {
                f.end = (f.end as isize + line_delta) as usize;
            } else if f.end >= sp.line {
                f.end = sp.line.max(f.start);
            }
            if f.end > f.start {
                out.push(f);
            }
        }
        self.folds = out;
        self.recompute_hidden();
    }

    /// Supplies folding ranges `(start line, last hidden line)` (from a
    /// language server); an empty list returns to the built-in ranges.
    pub(super) fn set_folding_ranges(&mut self, ranges: Vec<(usize, usize)>) {
        self.lsp_folds = !ranges.is_empty();
        if ranges.is_empty() {
            self.refresh_default_folds();
        } else {
            self.set_fold_list(ranges);
        }
    }

    /// The folding ranges `(start line, last hidden line)`.
    pub(super) fn folding_ranges(&self) -> Vec<(usize, usize)> {
        if self.folds_stale && !self.lsp_folds {
            return self.clean_fold_ranges(self.default_fold_ranges());
        }
        self.folds.iter().map(|f| (f.start, f.end)).collect()
    }

    /// Whether a range starting at `line` is folded.
    pub(super) fn is_folded(&self, line: usize) -> bool {
        // The folds are sorted by (unique) start line.
        self.folds
            .binary_search_by_key(&line, |f| f.start)
            .is_ok_and(|i| self.folds[i].folded)
    }

    /// Whether `line` is hidden by a fold.
    #[inline]
    pub(super) fn is_line_hidden(&self, line: usize) -> bool {
        let i = self.hidden.partition_point(|h| h.1 < line);
        self.hidden.get(i).is_some_and(|h| h.0 <= line)
    }

    /// The range starting at `line`, else the innermost one around it.
    fn fold_at(&self, line: usize) -> Option<usize> {
        self.folds.iter().position(|f| f.start == line).or_else(|| {
            self.folds
                .iter()
                .enumerate()
                .filter(|(_, f)| f.start <= line && line <= f.end)
                .max_by_key(|(_, f)| f.start)
                .map(|(i, _)| i)
        })
    }

    /// Folds the range starting at `line` (or the innermost one around it).
    pub(super) fn fold(&mut self, line: usize) -> bool {
        self.refresh_stale();
        let idx = self
            .folds
            .iter()
            .position(|f| f.start == line && !f.folded)
            .or_else(|| {
                self.folds
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.start <= line && line <= f.end && !f.folded)
                    .max_by_key(|(_, f)| f.start)
                    .map(|(i, _)| i)
            });
        let Some(i) = idx else { return false };
        self.folds[i].folded = true;
        self.recompute_hidden();
        // Carets inside move to the fold's first line.
        let (s, e) = (self.folds[i].start, self.folds[i].end);
        let end = line_len(&self.rope, s);
        for sel in &mut self.sels {
            if sel.caret.line > s && sel.caret.line <= e {
                *sel = Selection::at(TextPos::new(s, end));
            }
        }
        self.normalize_sels();
        true
    }

    /// Unfolds the folds hiding or starting at `line`.
    pub(super) fn unfold(&mut self, line: usize) -> bool {
        self.refresh_stale();
        let mut any = false;
        for f in &mut self.folds {
            if f.folded && f.start <= line && line <= f.end {
                f.folded = false;
                any = true;
            }
        }
        if any {
            self.recompute_hidden();
        }
        any
    }

    /// Unfolds what hides `line` (not a fold starting there).
    pub(super) fn unfold_line(&mut self, line: usize) {
        if !self.is_line_hidden(line) {
            return;
        }
        for f in &mut self.folds {
            if f.folded && f.start < line && line <= f.end {
                f.folded = false;
            }
        }
        self.recompute_hidden();
    }

    /// A caret never sits in hidden lines: unfolds what hides the focused
    /// carets.
    pub(super) fn unfold_carets(&mut self) {
        for i in 0..self.sels.len() {
            let l = self.sels[i].caret.line;
            self.unfold_line(l);
        }
    }

    /// Whether the range starting at `line` is folded (`None`: no range
    /// starts there), stale ranges recomputed first.
    pub(super) fn fold_state_at(&mut self, line: usize) -> Option<bool> {
        self.refresh_stale();
        self.folds
            .iter()
            .position(|f| f.start == line)
            .map(|i| self.folds[i].folded)
    }

    pub(super) fn fold_all(&mut self) {
        self.refresh_stale();
        for f in &mut self.folds {
            f.folded = true;
        }
        self.recompute_hidden();
        for i in 0..self.sels.len() {
            let c = self.sels[i].caret;
            if self.is_line_hidden(c.line) {
                let mut l = c.line;
                while l > 0 && self.is_line_hidden(l) {
                    l -= 1;
                }
                self.sels[i] = Selection::at(TextPos::new(l, 0));
            }
        }
        self.normalize_sels();
    }

    pub(super) fn unfold_all(&mut self) {
        self.refresh_stale();
        for f in &mut self.folds {
            f.folded = false;
        }
        self.recompute_hidden();
    }

    /// The nesting depth (1 for an outermost range) of each fold.
    fn fold_depths(&self) -> Vec<usize> {
        self.folds
            .iter()
            .map(|f| {
                1 + self
                    .folds
                    .iter()
                    .filter(|o| {
                        (o.start < f.start && f.end <= o.end)
                            || (o.start == f.start && o.end > f.end)
                    })
                    .count()
            })
            .collect()
    }

    /// Lines the focused cursors are on.
    fn caret_lines(&self) -> Vec<usize> {
        self.sels.iter().map(|s| s.caret.line).collect()
    }

    /// After folds changed: the hidden lines, and carets in them moved to
    /// the end of the line above.
    fn refold(&mut self) {
        self.recompute_hidden();
        let carets = self.caret_lines();
        for (i, l) in carets.into_iter().enumerate() {
            if self.is_line_hidden(l) {
                let mut at = l;
                while at > 0 && self.is_line_hidden(at) {
                    at -= 1;
                }
                self.sels[i] = Selection::at(TextPos::new(at, self.line_len(at)));
            }
        }
        self.normalize_sels();
    }

    /// Folds the ranges `n` levels deep, except those around a cursor.
    pub(super) fn fold_level(&mut self, n: usize) -> bool {
        self.refresh_stale();
        let depths = self.fold_depths();
        let carets = self.caret_lines();
        let mut any = false;
        for (f, d) in self.folds.iter_mut().zip(depths) {
            if d == n && !f.folded && !carets.iter().any(|c| f.start <= *c && *c <= f.end) {
                f.folded = true;
                any = true;
            }
        }
        if any {
            self.refold();
        }
        any
    }

    pub(super) fn set_fold_recursively(&mut self, line: usize, folded: bool) -> bool {
        self.refresh_stale();
        let Some(root) = self.fold_at(line) else {
            return false;
        };
        let (s, e) = (self.folds[root].start, self.folds[root].end);
        let mut any = false;
        for f in &mut self.folds {
            if f.start >= s && f.end <= e && f.folded != folded {
                f.folded = folded;
                any = true;
            }
        }
        if any {
            self.refold();
        }
        any
    }

    /// The start line and folded state of the range at `line` (or the
    /// innermost one around it), stale ranges recomputed first.
    pub(super) fn fold_hit(&mut self, line: usize) -> Option<(usize, bool)> {
        self.refresh_stale();
        self.fold_at(line)
            .map(|i| (self.folds[i].start, self.folds[i].folded))
    }

    /// Folds every range whose first line `starts` (regions, comments).
    pub(super) fn fold_where(&mut self, starts: fn(&str) -> bool) -> bool {
        self.refresh_stale();
        let mut any = false;
        let lines: Vec<(usize, bool)> = self
            .folds
            .iter()
            .enumerate()
            .map(|(i, f)| (i, starts(&self.line_text(f.start))))
            .collect();
        for (i, hit) in lines {
            if hit && !self.folds[i].folded {
                self.folds[i].folded = true;
                any = true;
            }
        }
        if any {
            self.refold();
        }
        any
    }

    /// Folds every range except the ones around the cursors.
    pub(super) fn fold_other(&mut self) -> bool {
        self.refresh_stale();
        let carets = self.caret_lines();
        let mut any = false;
        for f in &mut self.folds {
            let keep = carets.iter().any(|c| f.start <= *c && *c <= f.end);
            if !keep && !f.folded {
                f.folded = true;
                any = true;
            }
        }
        if any {
            self.refold();
        }
        any
    }
}

impl CodeEdit {
    /// After the folded state changed: the view stays within the rows.
    fn folds_changed(&mut self) {
        self.top_row = self.top_row.min(self.max_top_row());
        self.ctl.invalidate();
    }

    /// A fold command's answer, the view updated when it folded anything.
    fn refolded(&mut self, any: bool) -> bool {
        if any {
            self.folds_changed();
        }
        any
    }

    /// Supplies folding ranges `(start line, last hidden line)` (from a
    /// language server); an empty list returns to the built-in ranges.
    pub fn set_folding_ranges(&mut self, ranges: Vec<(usize, usize)>) {
        self.dm().set_folding_ranges(ranges);
        self.ctl.invalidate();
    }

    /// The folding ranges `(start line, last hidden line)`.
    pub fn folding_ranges(&self) -> Vec<(usize, usize)> {
        self.d().folding_ranges()
    }

    /// Whether a range starting at `line` is folded.
    pub fn is_folded(&self, line: usize) -> bool {
        self.d().is_folded(line)
    }

    /// Whether `line` is hidden by a fold.
    pub fn is_line_hidden(&self, line: usize) -> bool {
        self.d().is_line_hidden(line)
    }

    /// Folds the range starting at `line` (or the innermost one around it).
    pub fn fold(&mut self, line: usize) -> bool {
        let any = self.dm().fold(line);
        self.refolded(any)
    }

    /// Unfolds the folds hiding or starting at `line`.
    pub fn unfold(&mut self, line: usize) -> bool {
        let any = self.dm().unfold(line);
        if any {
            self.ctl.invalidate();
        }
        any
    }

    /// Unfolds what hides `line` (not a fold starting there).
    pub(super) fn unfold_line(&mut self, line: usize) {
        self.dm().unfold_line(line);
    }

    /// Folds or unfolds the range starting at `line`.
    pub fn toggle_fold(&mut self, line: usize) -> bool {
        let state = self.dm().fold_state_at(line);
        match state {
            Some(true) => self.unfold(line),
            Some(false) => self.fold(line),
            None => false,
        }
    }

    pub fn fold_all(&mut self) {
        self.dm().fold_all();
        self.folds_changed();
    }

    pub fn unfold_all(&mut self) {
        self.dm().unfold_all();
        self.ctl.invalidate();
    }

    /// Folds the ranges `n` levels deep (1 is the outermost), except those
    /// around a cursor; the other ranges stay as they are.
    pub fn fold_level(&mut self, n: usize) -> bool {
        let any = self.dm().fold_level(n);
        self.refolded(any)
    }

    /// Folds the range at `line` and every range inside it.
    pub fn fold_recursively(&mut self, line: usize) -> bool {
        let any = self.dm().set_fold_recursively(line, true);
        self.refolded(any)
    }

    /// Unfolds the range at `line` and every range inside it.
    pub fn unfold_recursively(&mut self, line: usize) -> bool {
        let any = self.dm().set_fold_recursively(line, false);
        self.refolded(any)
    }

    /// Ctrl+K Ctrl+L: folds the range at `line`, or unfolds it.
    pub fn toggle_fold_at(&mut self, line: usize) -> bool {
        let hit = self.dm().fold_hit(line);
        match hit {
            Some((start, true)) => self.unfold(start),
            Some((start, false)) => self.fold(start),
            None => false,
        }
    }

    /// Ctrl+K Ctrl+8: folds every `region`.
    pub fn fold_all_regions(&mut self) -> bool {
        let any = self.dm().fold_where(is_region_start);
        self.refolded(any)
    }

    /// Ctrl+K Ctrl+/: folds every comment block.
    pub fn fold_all_comments(&mut self) -> bool {
        let any = self.dm().fold_where(is_comment_start);
        self.refolded(any)
    }

    /// Ctrl+K Ctrl+-: folds every range except the ones around the cursors.
    pub fn fold_other(&mut self) -> bool {
        let any = self.dm().fold_other();
        self.refolded(any)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_and_comment_markers() {
        for l in [
            "// region Foo",
            "  //#region",
            "#region x",
            "# region",
            "/* #region */",
            "<!-- #region -->",
            "//region",
        ] {
            assert!(is_region_start(l), "{l}");
        }
        for l in [
            "// regional",
            "let region = 1;",
            "# regions",
            "fn region() {}",
        ] {
            assert!(!is_region_start(l), "{l}");
        }
        assert!(is_comment_start("  /// doc"));
        assert!(!is_comment_start("fn main() {"));
    }
}
