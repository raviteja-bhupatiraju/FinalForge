//! Text transforms the editor runs on its selections or lines: sort and
//! de-duplicate lines, join lines, transpose characters, trim trailing
//! whitespace, change case (title, snake, kebab, camel, Pascal) and delete
//! to the line's start or end.  The pure functions come first; the
//! `CodeEdit` methods apply them as one undo step.

use super::*;

/// How [`convert_case`] writes words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseStyle {
    /// `Title Case`: each word starts with a capital, the rest is lower.
    Title,
    /// `snake_case`.
    Snake,
    /// `kebab-case`.
    Kebab,
    /// `camelCase`.
    Camel,
    /// `PascalCase`.
    Pascal,
}

/// `text`'s lines sorted (by character code, as VS Code does; the last
/// line break is kept).
pub fn sort_lines(text: &str, descending: bool) -> String {
    let (body, tail) = split_tail(text);
    let mut lines: Vec<&str> = body.split('\n').collect();
    lines.sort();
    if descending {
        lines.reverse();
    }
    format!("{}{tail}", lines.join("\n"))
}

/// `text`'s lines with the later duplicates removed.
pub fn unique_lines(text: &str) -> String {
    let (body, tail) = split_tail(text);
    let mut seen = std::collections::HashSet::new();
    let lines: Vec<&str> = body.split('\n').filter(|l| seen.insert(*l)).collect();
    format!("{}{tail}", lines.join("\n"))
}

/// `text`'s lines in the opposite order.
pub fn reverse_lines(text: &str) -> String {
    let (body, tail) = split_tail(text);
    let mut lines: Vec<&str> = body.split('\n').collect();
    lines.reverse();
    format!("{}{tail}", lines.join("\n"))
}

fn split_tail(text: &str) -> (&str, &str) {
    match text.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (text, ""),
    }
}

/// Two lines as one: the second's indentation goes and one space stays
/// between them (none next to an empty line, a trailing blank or a `)`).
pub fn join_two(left: &str, right: &str) -> String {
    let right = right.trim_start();
    if right.is_empty() || left.is_empty() || left.ends_with([' ', '\t']) || right.starts_with(')')
    {
        format!("{left}{right}")
    } else {
        format!("{left} {right}")
    }
}

/// The words of `s` split at `_`, `-`, blanks and case changes
/// (`HTTPServer2Go` is `HTTP`, `Server2`, `Go`).
pub fn split_words(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in s.split(['_', '-', ' ', '\t']).filter(|p| !p.is_empty()) {
        let chars: Vec<char> = piece.chars().collect();
        let mut word = String::new();
        for (i, &c) in chars.iter().enumerate() {
            if i > 0 && c.is_uppercase() {
                let prev = chars[i - 1];
                let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
                if prev.is_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_uppercase() && next_lower)
                {
                    out.push(std::mem::take(&mut word));
                }
            }
            word.push(c);
        }
        if !word.is_empty() {
            out.push(word);
        }
    }
    out
}

fn capitalized(w: &str) -> String {
    let mut it = w.chars();
    match it.next() {
        Some(f) => f
            .to_uppercase()
            .chain(it.flat_map(|c| c.to_lowercase()))
            .collect(),
        None => String::new(),
    }
}

/// `text` written in `style`; characters that are not part of a word
/// (punctuation, line breaks) stay where they are.
pub fn convert_case(text: &str, style: CaseStyle) -> String {
    if style == CaseStyle::Title {
        let mut out = String::with_capacity(text.len());
        let mut start = true;
        for c in text.chars() {
            if c.is_alphanumeric() {
                if start {
                    out.extend(c.to_uppercase());
                } else {
                    out.extend(c.to_lowercase());
                }
                start = false;
            } else {
                out.push(c);
                // A word's own apostrophe (`don't`) does not start a new one.
                start = c != '\'' && c != '\u{2019}' || start;
            }
        }
        return out;
    }
    let mut out = String::with_capacity(text.len());
    let mut seg = String::new();
    let flush = |seg: &mut String, out: &mut String| {
        if !seg.is_empty() {
            out.push_str(&convert_segment(seg, style));
            seg.clear();
        }
    };
    for c in text.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '-' | ' ') {
            seg.push(c);
        } else {
            flush(&mut seg, &mut out);
            out.push(c);
        }
    }
    flush(&mut seg, &mut out);
    out
}

fn convert_segment(seg: &str, style: CaseStyle) -> String {
    match style {
        CaseStyle::Snake | CaseStyle::Kebab => {
            let sep = if style == CaseStyle::Snake { "_" } else { "-" };
            // Blanks stay; each blank-free token is converted by itself.
            seg.split(' ')
                .map(|tok| {
                    let words = split_words(tok);
                    if words.is_empty() {
                        tok.to_string()
                    } else {
                        words
                            .iter()
                            .map(|w| w.to_lowercase())
                            .collect::<Vec<_>>()
                            .join(sep)
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
        CaseStyle::Camel | CaseStyle::Pascal => {
            let lead: String = seg.chars().take_while(|c| *c == ' ').collect();
            let trail: String = seg.chars().rev().take_while(|c| *c == ' ').collect();
            let words = split_words(seg);
            if words.is_empty() {
                return seg.to_string();
            }
            let mut s = String::new();
            for (i, w) in words.iter().enumerate() {
                if i == 0 && style == CaseStyle::Camel {
                    s.push_str(&w.to_lowercase());
                } else {
                    s.push_str(&capitalized(w));
                }
            }
            format!("{lead}{s}{trail}")
        }
        CaseStyle::Title => seg.to_string(),
    }
}

/// `line` without trailing blanks.
pub fn trim_line_end(line: &str) -> &str {
    line.trim_end_matches([' ', '\t'])
}

impl CodeEdit {
    /// The line blocks a line command works on: the cursors' lines; one
    /// empty cursor means the whole text when `whole_if_empty`.
    fn command_blocks(&self, whole_if_empty: bool) -> Vec<(usize, usize)> {
        if whole_if_empty && self.sels().len() == 1 && self.sels()[0].is_empty() {
            return vec![(0, self.line_count() - 1)];
        }
        self.line_blocks()
    }

    /// Replaces each block of lines with `f`'s text for it (`None`: keep)
    /// and selects the results.  `false` when nothing changed.
    fn rewrite_blocks(
        &mut self,
        app: &mut App,
        blocks: Vec<(usize, usize)>,
        mut f: impl FnMut(&Self, usize, usize, &str) -> Option<String>,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for &(a, b) in &blocks {
            let s = self.to_char(TextPos::new(a, 0));
            let e = self.to_char(TextPos::new(b, self.line_len(b)));
            let old = self.lines_text(a, b);
            if let Some(new) = f(self, a, b, &old).filter(|n| *n != old) {
                edits.push((s, e, new));
            }
        }
        if edits.is_empty() {
            return false;
        }
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        let post = self.raw_edit(&edits);
        let sels: Vec<Selection> = edits
            .iter()
            .zip(post)
            .map(|(ed, p)| Selection::new(self.to_pos(p), self.to_pos(p + ed.2.chars().count())))
            .collect();
        {
            let mut d = self.dm();
            d.sels = sels;
            d.primary = 0;
        }
        self.commit(app)
    }

    /// Sorts the selected lines (a lone caret: every line).
    pub fn sort_lines(&mut self, app: &mut App, descending: bool) -> bool {
        let blocks = self.command_blocks(true);
        self.rewrite_blocks(app, blocks, |_, _, _, old| {
            Some(sort_lines(old, descending))
        })
    }

    /// Removes the later duplicates of the selected lines (a lone caret:
    /// every line).
    pub fn delete_duplicate_lines(&mut self, app: &mut App) -> bool {
        let blocks = self.command_blocks(true);
        self.rewrite_blocks(app, blocks, |_, _, _, old| Some(unique_lines(old)))
    }

    /// Reverses the order of the selected lines (a lone caret: every line).
    pub fn reverse_lines(&mut self, app: &mut App) -> bool {
        let blocks = self.command_blocks(true);
        self.rewrite_blocks(app, blocks, |_, _, _, old| Some(reverse_lines(old)))
    }

    /// Ctrl+J in VS Code: joins each selected block of lines into one (a
    /// lone caret: the caret's line and the next).
    pub fn join_lines(&mut self, app: &mut App) -> bool {
        if self.read_only {
            return false;
        }
        let n = self.line_count();
        let blocks: Vec<(usize, usize)> = self
            .line_blocks()
            .into_iter()
            .map(|(a, b)| {
                if a == b {
                    (a, (b + 1).min(n - 1))
                } else {
                    (a, b)
                }
            })
            .filter(|(a, b)| b > a)
            .collect();
        if blocks.is_empty() {
            return false;
        }
        let mut carets: Vec<usize> = Vec::new();
        let mut edits = Vec::new();
        for &(a, b) in &blocks {
            let mut joined = self.line_text(a);
            let mut first_join = None;
            for l in a + 1..=b {
                first_join.get_or_insert(joined.chars().count());
                joined = join_two(&joined, &self.line_text(l));
            }
            carets.push(first_join.unwrap_or(0));
            edits.push((
                self.to_char(TextPos::new(a, 0)),
                self.to_char(TextPos::new(b, self.line_len(b))),
                joined,
            ));
        }
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        let post = self.raw_edit(&edits);
        self.dm().sels = post
            .iter()
            .zip(&carets)
            .map(|(p, c)| Selection::at(self.to_pos(p + c)))
            .collect();
        self.dm().primary = 0;
        self.commit(app)
    }

    /// Ctrl+T on macOS: swaps the characters either side of each caret
    /// (at a line's end, the last two).
    pub fn transpose_characters(&mut self, app: &mut App) -> bool {
        if self.read_only || self.sels().iter().any(|s| !s.is_empty()) {
            return false;
        }
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let (l, c) = (s.caret.line, s.caret.col);
            let len = me.line_len(l);
            if len < 2 || c == 0 {
                let at = me.to_char(s.caret);
                return (at, at, String::new(), 0, 0);
            }
            let c = c.min(len);
            let (x, y) = if c == len { (c - 2, c - 1) } else { (c - 1, c) };
            let text = me.line_text(l);
            let chars: Vec<char> = text.chars().collect();
            let swapped: String = [chars[y], chars[x]].iter().collect();
            let a = me.to_char(TextPos::new(l, x));
            (a, a + 2, swapped, 2, 2)
        })
    }

    /// Puts `open` before and `close` after each selection (the word at an empty caret); the selections stay.
    pub fn surround_selections(&mut self, app: &mut App, open: &str, close: &str) -> bool {
        let (open, close) = (open.to_string(), close.to_string());
        self.map_selected_text(app, move |t| format!("{open}{t}{close}"))
    }

    /// Writes the selections (the word at an empty caret) in `style`.
    pub fn change_case_to(&mut self, app: &mut App, style: CaseStyle) -> bool {
        self.map_selected_text(app, |t| convert_case(t, style))
    }

    /// Replaces each selection (the word at an empty caret) with `f` of
    /// its text; the selections stay.
    pub(crate) fn map_selected_text(&mut self, app: &mut App, f: impl Fn(&str) -> String) -> bool {
        if self.read_only {
            return false;
        }
        let ranges: Vec<Selection> = self
            .sels()
            .iter()
            .map(|s| {
                if !s.is_empty() {
                    return *s;
                }
                let w = self
                    .word_range_at(s.caret)
                    .unwrap_or_else(|| TextRange::empty(s.caret));
                Selection::new(w.start, w.end)
            })
            .collect();
        self.dm().sels = ranges;
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            let (a, b) = (me.to_char(r.start), me.to_char(r.end));
            let text = f(&me.text_in(r));
            let n = text.chars().count() as isize;
            if s.caret >= s.anchor {
                (a, b, text, 0, n)
            } else {
                (a, b, text, n, 0)
            }
        })
    }

    /// Removes the blanks at the end of every line; returns how many lines
    /// changed.  The cursors stay on their text.
    pub fn trim_trailing_whitespace(&mut self, app: &mut App) -> usize {
        if self.read_only {
            return 0;
        }
        let mut edits = Vec::new();
        for l in 0..self.line_count() {
            let text = self.line_text(l);
            let keep = trim_line_end(&text).chars().count();
            let len = text.chars().count();
            if keep < len {
                edits.push((
                    self.to_char(TextPos::new(l, keep)),
                    self.to_char(TextPos::new(l, len)),
                    String::new(),
                ));
            }
        }
        let n = edits.len();
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, edits, false);
        n
    }

    /// Makes the text end with exactly one line break (see
    /// [`fix_final_newlines`](Self::fix_final_newlines)).
    pub fn ensure_final_newline(&mut self, app: &mut App) -> bool {
        self.fix_final_newlines(app, true, true)
    }

    /// The text's end, as EditorConfig and VS Code's `files.*` settings have
    /// it: `insert` adds a line break when the text has none, `trim`
    /// removes the extra ones (blank lines) after the last.  `false` when
    /// nothing changed.
    pub fn fix_final_newlines(&mut self, app: &mut App, insert: bool, trim: bool) -> bool {
        if self.read_only {
            return false;
        }
        let total = self.d().rope.len_chars();
        if total == 0 {
            return false;
        }
        // Count the line breaks that end the text.
        let mut end = total;
        while end > 0 && self.d().rope.char(end - 1) == '\n' {
            end -= 1;
        }
        let breaks = total - end;
        let edit = if breaks == 0 && insert {
            (total, total, "\n".to_string())
        } else if breaks > 1 && trim {
            (end + 1, total, String::new())
        } else {
            return false;
        };
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, vec![edit], false)
    }

    /// Ctrl+K Backspace: deletes from each caret back to its line's start.
    pub fn delete_all_left(&mut self, app: &mut App) -> bool {
        self.delete_to_line_edge(app, true)
    }

    /// Ctrl+K Ctrl+K: deletes from each caret to its line's end.
    pub fn delete_all_right(&mut self, app: &mut App) -> bool {
        self.delete_to_line_edge(app, false)
    }

    fn delete_to_line_edge(&mut self, app: &mut App, left: bool) -> bool {
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            let (a, b) = if !s.is_empty() {
                (r.start, r.end)
            } else if left {
                (TextPos::new(s.caret.line, 0), s.caret)
            } else {
                (
                    s.caret,
                    TextPos::new(s.caret.line, me.line_len(s.caret.line)),
                )
            };
            (me.to_char(a), me.to_char(b), String::new(), 0, 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_and_duplicates() {
        assert_eq!(sort_lines("b\na\nc\n", false), "a\nb\nc\n");
        assert_eq!(sort_lines("b\na\nc", true), "c\nb\na");
        assert_eq!(unique_lines("a\nb\na\nc\nb"), "a\nb\nc");
        assert_eq!(reverse_lines("1\n2\n3\n"), "3\n2\n1\n");
    }

    #[test]
    fn joining_two_lines() {
        assert_eq!(join_two("let a =", "    5;"), "let a = 5;");
        assert_eq!(join_two("f(", ")"), "f()");
        assert_eq!(join_two("x ", "y"), "x y");
        assert_eq!(join_two("", "  y"), "y");
        assert_eq!(join_two("x", ""), "x");
    }

    #[test]
    fn words_split_at_case_changes() {
        assert_eq!(split_words("HTTPServer2Go"), vec!["HTTP", "Server2", "Go"]);
        assert_eq!(
            split_words("fooBar_baz-qux"),
            vec!["foo", "Bar", "baz", "qux"]
        );
        assert_eq!(split_words("a1B"), vec!["a1", "B"]);
    }

    #[test]
    fn cases() {
        assert_eq!(convert_case("fooBarBaz", CaseStyle::Snake), "foo_bar_baz");
        assert_eq!(convert_case("foo_bar baz", CaseStyle::Kebab), "foo-bar baz");
        assert_eq!(convert_case("foo_bar baz", CaseStyle::Camel), "fooBarBaz");
        assert_eq!(convert_case("foo_bar baz", CaseStyle::Pascal), "FooBarBaz");
        assert_eq!(
            convert_case("hello wORLD, don't", CaseStyle::Title),
            "Hello World, Don't"
        );
        assert_eq!(convert_case("a.b_c", CaseStyle::Camel), "a.bC");
        assert_eq!(convert_case("  foo_bar ", CaseStyle::Pascal), "  FooBar ");
    }
}
