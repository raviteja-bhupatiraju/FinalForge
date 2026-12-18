//! Editing commands: typing with auto-closing pairs, Enter, deletion, Tab,
//! line operations, comments, multi-cursor commands, the clipboard,
//! completion acceptance and snippet navigation.

use super::buffer::*;
use super::completion::{SnippetSession, parse_snippet};
use super::*;

impl CodeEdit {
    /// One indent level: a tab, or `tab_width` spaces.
    /// A completion or snippet text as it is inserted: line breaks `\n`, each
    /// tab one indent level (not a tab stop). Done before `parse_snippet`, so
    /// the tab-stop offsets stay valid (EDITOR-03).
    pub(super) fn snippet_source(&self, src: &str) -> String {
        let unit = if self.keep_tabs {
            self.indent_unit()
        } else {
            " ".repeat(self.tab_width.max(1))
        };
        normalize_newlines(src).replace('\t', &unit)
    }

    pub(super) fn indent_unit(&self) -> String {
        if self.keep_tabs && !self.insert_spaces {
            "\t".to_string()
        } else {
            " ".repeat(self.tab_width.max(1))
        }
    }

    /// The leading blanks of `line`.
    fn line_indent(&self, line: usize) -> String {
        self.line_text(line)
            .chars()
            .take_while(|c| is_blank(*c))
            .collect()
    }

    /// Types `ch` at every cursor.
    pub(crate) fn type_char(&mut self, app: &mut App, ch: char) {
        if self.read_only {
            return;
        }
        let pairs = self.pairs();
        let opener = pairs.iter().find(|(o, _)| *o == ch).copied();
        let is_closer = pairs.iter().any(|(_, c)| *c == ch);
        let unit = self.indent_unit();
        // A snippet placeholder is replaced, not wrapped.
        let wrap = self.snippet.is_none();
        // In a linked range (a tag name) the other ranges change too.
        let linked = if is_word(ch) || ch == '-' || ch == ':' || ch == '.' {
            self.linked_selections()
        } else {
            None
        };
        if let Some((sels, i)) = &linked {
            let mut d = self.dm();
            d.begin(EditKind::Typing);
            d.sels = sels.clone();
            d.primary = *i;
        }
        self.edit_selections(app, EditKind::Typing, |me, s| {
            let r = s.range();
            let (a, b) = (me.to_char(r.start), me.to_char(r.end));
            if !s.is_empty() {
                if let Some((o, c)) = opener.filter(|_| wrap) {
                    // Wrap the selection.
                    let inner = me.text_in(r);
                    let n = inner.chars().count() as isize;
                    let text = format!("{o}{inner}{c}");
                    return if s.caret >= s.anchor {
                        (a, b, text, 1, 1 + n)
                    } else {
                        (a, b, text, 1 + n, 1)
                    };
                }
                return (a, b, ch.to_string(), 1, 1);
            }
            if me.extras.overwrite
                && opener.is_none()
                && me.char_at(s.caret).is_some_and(|c| c != '\n')
            {
                return (a, a + 1, ch.to_string(), 1, 1);
            }
            if is_closer && me.should_type_over(s.caret, ch) && opener.is_none_or(|(o, c)| o == c) {
                // Type over the closer.
                return (a, a, String::new(), 1, 1);
            }
            if let Some((o, c)) = opener
                && me.should_autoclose(s.caret, o, c)
            {
                return (a, a, format!("{o}{c}"), 1, 1);
            }
            if ch == '}' && !me.in_string_or_comment(s.caret) {
                let line = me.line_text(s.caret.line);
                let before: String = line.chars().take(s.caret.col).collect();
                if !before.is_empty() && before.chars().all(is_blank) {
                    // Dedent to the line of the matching `{`.
                    let indent = match me.enclosing_open(a, 200_000) {
                        Some((i, '{')) => me.line_indent(me.to_pos(i).line),
                        _ => before.chars().skip(unit.len()).collect(),
                    };
                    let ls = me.to_char(TextPos::new(s.caret.line, 0));
                    let n = indent.chars().count() as isize + 1;
                    return (ls, a, format!("{indent}}}"), n, n);
                }
            }
            (a, a, ch.to_string(), 1, 1)
        });
        if linked.is_some() {
            self.end_linked_edit();
        }
        self.after_typed(app, ch);
    }

    /// Back to the one caret after an edit made in every linked range.
    fn end_linked_edit(&mut self) {
        let mut d = self.dm();
        let p = d.sels[d.primary.min(d.sels.len() - 1)];
        d.sels = vec![p];
        d.primary = 0;
        if let Some(g) = d.history.undo.last_mut() {
            g.after = vec![p];
        }
        drop(d);
        self.ctl.invalidate();
    }

    /// Completion and signature triggers after typing `ch`.
    fn after_typed(&mut self, app: &mut App, ch: char) {
        let caret = self.caret();
        self.notified_caret = Some(caret);
        crate::fire!(self.on_caret_moved, app, self, &mut ());
        if self.completion.is_some() {
            self.refilter_completion(false);
        }
        let prev2 = (caret.col >= 2).then(|| self.d().rope.char(self.to_char(caret) - 2));
        // A server's trigger characters ask wherever they are typed.
        let custom = self.completion_triggers.contains(&ch);
        let trigger = custom
            || (self.completion_triggers.is_empty()
                && (ch == '.' || (ch == ':' && prev2 == Some(':'))));
        let quiet = self.in_string_or_comment(caret);
        if self.sels().len() == 1 && (custom || !quiet) {
            if trigger {
                self.completion = None;
                let mut args = CompletionRequestArgs {
                    pos: caret,
                    trigger: Some(ch),
                    manual: false,
                };
                crate::fire!(self.on_completion_request, app, self, &mut args);
            } else if is_word(ch) && (self.completion.is_none() || self.completion_incomplete) {
                // Not inside a number.
                let w = self.word_range_at(caret);
                let starts_digit = w
                    .and_then(|w| self.line_text(w.start.line).chars().nth(w.start.col))
                    .is_some_and(|c| c.is_ascii_digit());
                if !starts_digit {
                    let mut args = CompletionRequestArgs {
                        pos: caret,
                        trigger: Some(ch),
                        manual: false,
                    };
                    crate::fire!(self.on_completion_request, app, self, &mut args);
                }
            }
        }
        if ch == '(' || ch == ',' {
            if !quiet {
                let mut args = SignatureRequestArgs {
                    pos: caret,
                    trigger: Some(ch),
                    retrigger: self.signature.is_some(),
                };
                crate::fire!(self.on_signature_request, app, self, &mut args);
            }
        } else if self.signature.is_some() {
            self.update_signature(app, None);
        }
        if let Some(sn) = &self.snippet {
            let c = self.to_char(caret);
            if !sn.stops.iter().flatten().any(|(a, b)| *a <= c && c <= *b) {
                self.snippet = None;
            }
        }
        if self.sels().len() == 1 {
            let mut args = CharTypedArgs { ch, pos: caret };
            crate::fire!(self.on_char_typed, app, self, &mut args);
        }
    }

    /// Enter: keep the indent, indent after an opening bracket, open a
    /// block between brackets, continue doc comments.
    pub(crate) fn new_line(&mut self, app: &mut App) {
        let unit = self.indent_unit();
        let rust = self.language() == CodeLanguage::Rust;
        let markup = matches!(self.language(), CodeLanguage::Html | CodeLanguage::Xml);
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            let (a, b) = (me.to_char(r.start), me.to_char(r.end));
            let line = me.line_text(r.start.line);
            let chars: Vec<char> = line.chars().collect();
            let indent: String = chars
                .iter()
                .take_while(|c| is_blank(**c))
                .take(r.start.col)
                .collect();
            let before = chars[..r.start.col.min(chars.len())]
                .iter()
                .rev()
                .find(|c| !is_blank(**c))
                .copied();
            let after_line = me.line_text(r.end.line);
            let after = after_line.chars().skip(r.end.col).find(|c| !is_blank(*c));
            let trimmed = line.trim_start();
            let doc = if rust
                && (trimmed.starts_with("///") || trimmed.starts_with("//!"))
                && r.start.col >= indent.len() + 3
            {
                Some(format!("{} ", &trimmed[..3]))
            } else {
                None
            };
            // After an element's start tag: an indented line, and between
            // it and its end tag the end tag goes below.
            if markup && before == Some('>') {
                let head: String = chars[..r.start.col.min(chars.len())].iter().collect();
                if open_tag_before(head.trim_end(), me.language() == CodeLanguage::Html) {
                    let skip = after_line
                        .chars()
                        .skip(r.end.col)
                        .take_while(|c| is_blank(*c))
                        .count();
                    let rest: String = after_line.chars().skip(r.end.col + skip).collect();
                    let text = if rest.starts_with("</") {
                        format!("\n{indent}{unit}\n{indent}")
                    } else {
                        format!("\n{indent}{unit}")
                    };
                    let n = 1 + (indent.len() + unit.len()) as isize;
                    return (a, b + skip, text, n, n);
                }
            }
            let close = match before {
                Some('{') => Some('}'),
                Some('(') => Some(')'),
                Some('[') => Some(']'),
                _ => None,
            };
            if let Some(cl) = close
                && (me.language() != CodeLanguage::Haskell || !me.in_string_or_comment(r.start))
            {
                if after == Some(cl) {
                    // Between brackets: an indented line, the closer below.
                    let skip = after_line
                        .chars()
                        .skip(r.end.col)
                        .take_while(|c| is_blank(*c))
                        .count();
                    let text = format!("\n{indent}{unit}\n{indent}");
                    let n = 1 + (indent.len() + unit.len()) as isize;
                    return (a, b + skip, text, n, n);
                }
                let text = format!("\n{indent}{unit}");
                let n = text.chars().count() as isize;
                return (a, b, text, n, n);
            }
            // Python and Craw: a line that ends in a colon opens a block (as does a Craw form's
            // `object Name: Class`), and the line after `return`, `pass`... steps back out of one.
            let mut indent = indent;
            let mut block = false;
            if me.language() == CodeLanguage::Python {
                let head: String = chars[..r.start.col.min(chars.len())].iter().collect();
                let code = without_hash_comment(&head);
                let code = code.trim();
                block = code.ends_with(':') || (code.starts_with("object ") && code.contains(": "));
                let word = code
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                if !block
                    && matches!(word, "return" | "pass" | "break" | "continue" | "raise")
                    && indent.ends_with(unit.as_str())
                {
                    indent.truncate(indent.len() - unit.len());
                }
            }
            // Nim: a line that ends in `:` or in the `=` of a definition opens a block.
            if me.language() == CodeLanguage::Nim {
                let head: String = chars[..r.start.col.min(chars.len())].iter().collect();
                block = nim_opens_block(without_hash_comment(&head).trim());
            }
            if me.language() == CodeLanguage::Haskell {
                indent = me.haskell_indent(r.start, &indent);
            }
            // OCaml: `let f x =`, `type t =`, a match arm's `->`, and the keywords that open a body.
            if matches!(
                me.language(),
                CodeLanguage::OCaml | CodeLanguage::OCamlInterface
            ) {
                let head: String = chars[..r.start.col.min(chars.len())].iter().collect();
                let mut code = head.trim_end();
                // A trailing `(* comment *)` is not code.
                while code.ends_with("*)")
                    && let Some(i) = code.rfind("(*")
                {
                    code = code[..i].trim_end();
                }
                let last = code
                    .rsplit(|c: char| c.is_whitespace() || c == '(')
                    .next()
                    .unwrap_or("");
                block = !me.in_string_or_comment(r.start)
                    && (matches!(
                        last,
                        "=" | "->"
                            | "<-"
                            | "begin"
                            | "struct"
                            | "sig"
                            | "object"
                            | "do"
                            | "then"
                            | "else"
                            | "try"
                            | "function"
                            | "lazy"
                    ) || code.ends_with("= fun")
                        || code.ends_with("->"));
            }
            let text = match doc {
                Some(d) => format!("\n{indent}{d}"),
                None if block => format!("\n{indent}{unit}"),
                None => format!("\n{indent}"),
            };
            let n = text.chars().count() as isize;
            // Blanks after the caret go (the new line starts at the indent).
            let skip = after_line
                .chars()
                .skip(r.end.col)
                .take_while(|c| is_blank(*c))
                .count();
            (a, b + skip, text, n, n)
        });
    }

    /// Backspace (`word`: Ctrl+Backspace).
    pub(crate) fn delete_back(&mut self, app: &mut App, word: bool) {
        let pairs = self.pairs();
        let tw = self.tab_width.max(1);
        let linked = !word && self.linked_delete(true);
        self.edit_selections(app, EditKind::Deleting, |me, s| {
            let r = s.range();
            let (a, b) = (me.to_char(r.start), me.to_char(r.end));
            if !s.is_empty() {
                return (a, b, String::new(), 0, 0);
            }
            let p = s.caret;
            if word {
                let t = me.word_left(p);
                return (me.to_char(t), a, String::new(), 0, 0);
            }
            if p.col > 0 {
                let prev = me.char_before(p);
                let next = me.char_at(p);
                if let (Some(pc), Some(nc)) = (prev, next)
                    && pairs.iter().any(|(o, c)| *o == pc && *c == nc)
                    && (pc == nc || !me.in_string_or_comment(p))
                {
                    return (a - 1, a + 1, String::new(), 0, 0);
                }
                let line = me.line_text(p.line);
                if line.chars().take(p.col).all(|c| c == ' ') {
                    let to = (p.col - 1) / tw * tw;
                    return (a - (p.col - to), a, String::new(), 0, 0);
                }
                // A whole grapheme cluster goes.
                let back = p.col - me.step_left(p).col;
                return (a - back, a, String::new(), 0, 0);
            }
            (a.saturating_sub(1), a, String::new(), 0, 0)
        });
        if linked {
            self.end_linked_edit();
        }
    }

    /// Before Backspace (`back`) or Delete with the caret in a linked
    /// range: a cursor in every range, when the deletion stays inside it.
    fn linked_delete(&mut self, back: bool) -> bool {
        let Some((sels, i)) = self.linked_selections() else {
            return false;
        };
        let s = self.sels()[0];
        let r = self.linked.as_ref().map(|l| l[i]).unwrap_or_default();
        let inside = !s.is_empty()
            || if back {
                s.caret > r.start
            } else {
                s.caret < r.end
            };
        if !inside {
            return false;
        }
        let mut d = self.dm();
        d.begin(EditKind::Deleting);
        d.sels = sels;
        d.primary = i;
        true
    }

    /// Delete (`word`: Ctrl+Delete).
    pub(crate) fn delete_forward(&mut self, app: &mut App, word: bool) {
        let linked = !word && self.linked_delete(false);
        self.edit_selections(app, EditKind::Deleting, |me, s| {
            let r = s.range();
            let (a, b) = (me.to_char(r.start), me.to_char(r.end));
            if !s.is_empty() {
                return (a, b, String::new(), 0, 0);
            }
            let t = if word {
                me.word_right(s.caret)
            } else {
                me.step_right(s.caret)
            };
            (a, me.to_char(t), String::new(), 0, 0)
        });
        if linked {
            self.end_linked_edit();
        }
    }

    /// The lines covered by the cursors, as merged blocks.
    pub(super) fn line_blocks(&self) -> Vec<(usize, usize)> {
        let mut v: Vec<(usize, usize)> = self
            .sels()
            .iter()
            .map(|s| {
                let r = s.range();
                let end = if r.end.col == 0 && r.end.line > r.start.line {
                    r.end.line - 1
                } else {
                    r.end.line
                };
                (r.start.line, end)
            })
            .collect();
        v.sort_unstable();
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (a, b) in v {
            match out.last_mut() {
                Some(l) if a <= l.1 + 1 => l.1 = l.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    /// Tab: insert blanks to the next stop, or indent the selected lines.
    pub(crate) fn tab(&mut self, app: &mut App) {
        if self.sels().iter().any(|s| !s.range().is_single_line()) {
            self.indent_lines(app, false);
            return;
        }
        if self.tab_expansion(app) {
            return;
        }
        let tw = self.tab_width.max(1);
        let tabs = self.keep_tabs && !self.insert_spaces;
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            if tabs {
                return (
                    me.to_char(r.start),
                    me.to_char(r.end),
                    "\t".to_string(),
                    1,
                    1,
                );
            }
            // To the next tab stop (visual: a tab before the caret counts its width).
            let vcol = visual_col(&me.line_text(r.start.line), r.start.col, tw);
            let n = tw - vcol % tw;
            (
                me.to_char(r.start),
                me.to_char(r.end),
                " ".repeat(n),
                n as isize,
                n as isize,
            )
        });
    }

    /// Indents (or outdents, `back`) the lines of every cursor.
    pub(crate) fn indent_lines(&mut self, app: &mut App, back: bool) {
        if self.read_only {
            return;
        }
        let tw = self.tab_width.max(1);
        let unit = self.indent_unit();
        let mut edits = Vec::new();
        for (a, b) in self.line_blocks() {
            for l in a..=b {
                let ls = self.to_char(TextPos::new(l, 0));
                let text = self.line_text(l);
                if back {
                    // A tab, or the spaces back to the previous stop.
                    let n = if text.starts_with('\t') {
                        1
                    } else {
                        let blanks = text.chars().take_while(|c| *c == ' ').count();
                        if blanks == 0 {
                            0
                        } else if blanks % tw == 0 {
                            tw
                        } else {
                            blanks % tw
                        }
                    };
                    if n > 0 {
                        edits.push((ls, ls + n, String::new()));
                    }
                } else if self.line_len(l) > 0 || a == b {
                    edits.push((ls, ls, unit.clone()));
                }
            }
        }
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, edits, true);
    }

    /// Ctrl+/: comments or uncomments the lines of every cursor (with a
    /// block comment around them in languages without line comments).
    pub(crate) fn toggle_comment(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        // A script or style element of a page has its language's comments.
        let first = self.line_blocks().first().map_or(0, |b| b.0);
        let (line_tok, block_tok) = match self.embedded_comment_tokens(first) {
            Some(t) => t,
            None => (self.line_comment_token(), self.block_comment_tokens()),
        };
        let Some(tok) = line_tok else {
            let ranges: Vec<(TextPos, TextPos)> = self
                .line_blocks()
                .into_iter()
                .map(|(a, b)| (TextPos::new(a, 0), TextPos::new(b, self.line_len(b))))
                .collect();
            self.toggle_block_comment_in(app, ranges, block_tok);
            return;
        };
        let blocks = self.line_blocks();
        let lines: Vec<usize> = blocks.iter().flat_map(|(a, b)| *a..=*b).collect();
        let nonblank: Vec<usize> = lines
            .iter()
            .copied()
            .filter(|l| !self.line_text(*l).trim().is_empty())
            .collect();
        let targets = if nonblank.is_empty() {
            lines.clone()
        } else {
            nonblank
        };
        let all_commented = targets.iter().all(|l| {
            self.line_text(*l)
                .trim_start_matches(is_blank)
                .starts_with(tok)
        });
        let mut edits = Vec::new();
        if all_commented {
            for l in &targets {
                let text = self.line_text(*l);
                let ind = text.chars().take_while(|c| is_blank(*c)).count();
                let rest: String = text.chars().skip(ind + tok.len()).collect();
                let n = tok.len() + usize::from(rest.starts_with(' '));
                let ls = self.to_char(TextPos::new(*l, ind));
                edits.push((ls, ls + n, String::new()));
            }
        } else {
            let min_ind = targets
                .iter()
                .map(|l| {
                    self.line_text(*l)
                        .chars()
                        .take_while(|c| is_blank(*c))
                        .count()
                })
                .min()
                .unwrap_or(0);
            for l in &targets {
                let p = self.to_char(TextPos::new(*l, min_ind.min(self.line_len(*l))));
                edits.push((p, p, format!("{tok} ")));
            }
        }
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, edits, true);
    }

    /// Shift+Alt+A: puts a block comment around every selection (the
    /// caret's line when nothing is selected), or removes the one there.
    pub(crate) fn toggle_block_comment(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        let ranges: Vec<(TextPos, TextPos)> = self
            .sels()
            .iter()
            .map(|s| {
                let r = s.range();
                if s.is_empty() {
                    (
                        TextPos::new(r.start.line, 0),
                        TextPos::new(r.start.line, self.line_len(r.start.line)),
                    )
                } else {
                    (r.start, r.end)
                }
            })
            .collect();
        let first = ranges.first().map_or(0, |r| r.0.line);
        let tokens = self
            .embedded_comment_tokens(first)
            .map_or_else(|| self.block_comment_tokens(), |t| t.1);
        self.toggle_block_comment_in(app, ranges, tokens);
    }

    /// Comments or uncomments each range (blanks at its ends excluded) with
    /// the language's block comment tokens.
    fn toggle_block_comment_in(
        &mut self,
        app: &mut App,
        ranges: Vec<(TextPos, TextPos)>,
        tokens: Option<(&str, &str)>,
    ) {
        let Some((open, close)) = tokens else { return };
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for (a, b) in ranges {
            let (a, b) = (self.to_char(a), self.to_char(b));
            let text = String::from(self.d().rope.slice(a..b));
            let lead = text.chars().take_while(|c| c.is_whitespace()).count();
            let trail = text.chars().rev().take_while(|c| c.is_whitespace()).count();
            if lead == text.chars().count() {
                continue;
            }
            let (s, e) = (a + lead, b - trail);
            let inner = String::from(self.d().rope.slice(s..e));
            if inner.len() >= open.len() + close.len()
                && inner.starts_with(open)
                && inner.ends_with(close)
            {
                let body = &inner[open.len()..inner.len() - close.len()];
                let n_open = open.chars().count() + usize::from(body.starts_with(' '));
                let n_close =
                    close.chars().count() + usize::from(body.ends_with(' ') && body.trim() != "");
                edits.push((s, s + n_open, String::new()));
                edits.push((e - n_close, e, String::new()));
            } else {
                edits.push((s, s, format!("{open} ")));
                edits.push((e, e, format!(" {close}")));
            }
        }
        edits.sort_by_key(|e| (e.0, e.1));
        if edits.windows(2).any(|w| w[1].0 < w[0].1) {
            return;
        }
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, edits, true);
    }

    /// Lines `a..=b` as text without the final line break.
    pub(super) fn lines_text(&self, a: usize, b: usize) -> String {
        let s = self.to_char(TextPos::new(a, 0));
        let e = self.to_char(TextPos::new(b, self.line_len(b)));
        String::from(self.d().rope.slice(s..e))
    }

    /// Alt+Up/Down: moves the lines of every cursor.
    pub(crate) fn move_lines(&mut self, app: &mut App, up: bool) {
        if self.read_only {
            return;
        }
        let blocks = self.line_blocks();
        let n = self.line_count();
        if blocks.is_empty()
            || (up && blocks[0].0 == 0)
            || (!up && blocks.last().unwrap().1 + 1 >= n)
        {
            return;
        }
        let mut edits = Vec::new();
        for &(a, b) in &blocks {
            if up {
                let s = self.to_char(TextPos::new(a - 1, 0));
                let e = self.to_char(TextPos::new(b, self.line_len(b)));
                edits.push((
                    s,
                    e,
                    format!("{}\n{}", self.lines_text(a, b), self.line_text(a - 1)),
                ));
            } else {
                let s = self.to_char(TextPos::new(a, 0));
                let e = self.to_char(TextPos::new(b + 1, self.line_len(b + 1)));
                edits.push((
                    s,
                    e,
                    format!("{}\n{}", self.line_text(b + 1), self.lines_text(a, b)),
                ));
            }
        }
        let shift = |p: TextPos| TextPos::new(if up { p.line - 1 } else { p.line + 1 }, p.col);
        let sels: Vec<Selection> = self
            .sels()
            .iter()
            .map(|s| Selection::new(shift(s.anchor), shift(s.caret)))
            .collect();
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        self.raw_edit(&edits);
        self.dm().sels = sels;
        self.commit(app);
    }

    /// Shift+Alt+Up/Down: duplicates the lines of every cursor.
    pub(crate) fn copy_lines(&mut self, app: &mut App, up: bool) {
        if self.read_only {
            return;
        }
        let blocks = self.line_blocks();
        let mut edits = Vec::new();
        for &(a, b) in &blocks {
            let text = self.lines_text(a, b);
            if up {
                let s = self.to_char(TextPos::new(a, 0));
                edits.push((s, s, format!("{text}\n")));
            } else {
                let e = self.to_char(TextPos::new(b, self.line_len(b)));
                edits.push((e, e, format!("\n{text}")));
            }
        }
        let sels: Vec<Selection> = self
            .sels()
            .iter()
            .map(|s| {
                let l = s.caret.line;
                let before: usize = blocks
                    .iter()
                    .filter(|(_, b)| *b < l)
                    .map(|(a, b)| b - a + 1)
                    .sum();
                let own = blocks
                    .iter()
                    .find(|(a, b)| *a <= l && l <= *b)
                    .map_or(0, |(a, b)| b - a + 1);
                let d = before + if up { 0 } else { own };
                Selection::new(
                    TextPos::new(s.anchor.line + d, s.anchor.col),
                    TextPos::new(s.caret.line + d, s.caret.col),
                )
            })
            .collect();
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        self.raw_edit(&edits);
        self.dm().sels = sels;
        self.commit(app);
    }

    /// Ctrl+Shift+K: deletes the lines of every cursor.
    pub(crate) fn delete_lines(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        let blocks = self.line_blocks();
        let n = self.line_count();
        let mut edits = Vec::new();
        for &(a, b) in &blocks {
            if b + 1 < n {
                edits.push((
                    self.to_char(TextPos::new(a, 0)),
                    self.to_char(TextPos::new(b + 1, 0)),
                    String::new(),
                ));
            } else if a > 0 {
                edits.push((
                    self.to_char(TextPos::new(a - 1, self.line_len(a - 1))),
                    self.d().rope.len_chars(),
                    String::new(),
                ));
            } else {
                edits.push((0, self.d().rope.len_chars(), String::new()));
            }
        }
        let carets: Vec<(usize, usize)> = blocks
            .iter()
            .map(|&(a, _)| {
                let before: usize = blocks
                    .iter()
                    .filter(|(_, b)| *b < a)
                    .map(|(x, y)| y - x + 1)
                    .sum();
                let col = self
                    .sels()
                    .iter()
                    .find(|s| s.caret.line >= a)
                    .map_or(0, |s| s.caret.col);
                (a - before, col)
            })
            .collect();
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        self.raw_edit(&edits);
        {
            let mut d = self.dm();
            d.sels = carets
                .into_iter()
                .map(|(l, c)| Selection::at(d.clamp(TextPos::new(l, c))))
                .collect();
        }
        self.commit(app);
    }

    /// Ctrl+Enter (`above`: Ctrl+Shift+Enter): a new line below or above.
    pub(crate) fn insert_line(&mut self, app: &mut App, above: bool) {
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let l = s.caret.line;
            let indent = me.line_indent(l);
            let n = indent.chars().count() as isize;
            if above {
                let ls = me.to_char(TextPos::new(l, 0));
                (ls, ls, format!("{indent}\n"), n, n)
            } else {
                let le = me.to_char(TextPos::new(l, me.line_len(l)));
                (le, le, format!("\n{indent}"), n + 1, n + 1)
            }
        });
    }

    /// Upper or lower case of every selection (the word at a caret
    /// without one); the selections stay.
    pub(crate) fn change_case(&mut self, app: &mut App, upper: bool) {
        self.map_selected_text(app, |t| {
            if upper {
                t.to_uppercase()
            } else {
                t.to_lowercase()
            }
        });
    }

    /// Ctrl+L: selects the caret's line (again: one more line).
    pub fn select_line(&mut self) {
        let mut g = self.dm();
        let d = &mut *g;
        let n = d.line_count();
        for s in &mut d.sels {
            let r = s.range();
            let whole = r.start.col == 0 && r.end.col == 0 && r.end.line > r.start.line;
            let start = if whole {
                r.start
            } else {
                TextPos::new(r.start.line, 0)
            };
            let end_line = r.end.line + 1;
            let end = if end_line < n {
                TextPos::new(end_line, 0)
            } else {
                TextPos::new(n - 1, line_len(&d.rope, n - 1))
            };
            *s = Selection::new(start, end);
        }
        drop(g);
        self.cursor_moved();
        self.reveal_caret();
    }

    /// Ctrl+Shift+\: to the matching bracket.
    pub fn jump_to_bracket(&mut self) {
        let p = self.caret();
        let target = self.bracket_partner(p).or_else(|| {
            let b = (p.col > 0).then(|| TextPos::new(p.line, p.col - 1))?;
            self.bracket_partner(b)
        });
        let target = target.or_else(|| {
            self.enclosing_open(self.to_char(p), 200_000)
                .map(|(i, _)| self.to_pos(i))
        });
        if let Some(t) = target {
            self.set_caret(t, false);
        }
    }

    /// Ctrl+Alt+Up/Down: a new cursor above the first (below the last).
    pub fn add_cursor_vertically(&mut self, up: bool) {
        let s = if up {
            self.sels()[0]
        } else {
            *self.sels().last().unwrap()
        };
        let Some(line) = self.next_visible(s.caret.line, up) else {
            return;
        };
        // EDITOR-16: in word-wrap mode the wanted position is a pixel x.
        let (want, px, col) = if self.word_wrap {
            let x = match s.want_col.filter(|_| s.want_px) {
                Some(w) => w as f64,
                None => self
                    .pos_to_point(s.caret)
                    .map_or(0.0, |p| (p.x - self.geom().text_x) as f64),
            };
            (
                x.max(0.0).round() as usize,
                true,
                self.wrapped_col_at_x(line, 0, x),
            )
        } else {
            let want = s
                .want_col
                .filter(|_| !s.want_px)
                .unwrap_or_else(|| self.wanted_col(&self.line_text(s.caret.line), s.caret.col));
            (want, false, self.col_at_wanted(&self.line_text(line), want))
        };
        let p = TextPos::new(line, col);
        let mut ns = Selection::at(p);
        ns.want_col = Some(want);
        ns.want_px = px;
        {
            let mut d = self.dm();
            d.sels.push(ns);
            d.normalize_sels();
            d.primary = d.sels.iter().position(|x| x.caret == p).unwrap_or(0);
        }
        self.cursor_moved();
        self.reveal(p, false);
    }

    /// Ctrl+D: selects the word, then adds the next occurrence.
    pub fn add_next_occurrence(&mut self) {
        let s = self.psel();
        if s.is_empty() {
            if let Some(w) = self.word_range_at(s.caret) {
                let mut d = self.dm();
                let i = d.primary;
                d.sels[i] = Selection::new(w.start, w.end);
                drop(d);
                self.cursor_moved();
            }
            return;
        }
        let needle = self.selected_text();
        if needle.is_empty() {
            return;
        }
        let text = String::from(&self.d().rope);
        let from = self.d().rope.char_to_byte(self.to_char(s.range().end));
        let taken: Vec<TextRange> = self.selections();
        let whole = self.word_range_at(s.range().start) == Some(s.range());
        let ok = |b: usize| -> bool {
            if !whole {
                return true;
            }
            let pre = text[..b].chars().next_back().is_some_and(is_word);
            let post = text[b + needle.len()..].chars().next().is_some_and(is_word);
            !pre && !post
        };
        let mut found = None;
        let mut start = from;
        let mut wrapped = false;
        loop {
            let hay = &text[start..];
            match hay.find(&needle) {
                Some(i) => {
                    let b = start + i;
                    let r = TextRange::new(
                        self.to_pos(self.d().rope.byte_to_char(b)),
                        self.to_pos(self.d().rope.byte_to_char(b + needle.len())),
                    );
                    if ok(b) && !taken.contains(&r) {
                        found = Some(r);
                        break;
                    }
                    start = b + needle.len().max(1);
                    if wrapped && start >= from {
                        break;
                    }
                }
                None => {
                    if wrapped {
                        break;
                    }
                    wrapped = true;
                    start = 0;
                }
            }
            if wrapped && start >= from {
                break;
            }
        }
        if let Some(r) = found {
            {
                let mut d = self.dm();
                d.sels.push(Selection::new(r.start, r.end));
                d.normalize_sels();
                d.primary = d.sels.iter().position(|x| x.range() == r).unwrap_or(0);
            }
            self.cursor_moved();
            self.reveal(r.end, false);
        }
    }

    /// Shift+Alt+I: a cursor at the end of every line of the selections.
    pub fn add_cursors_to_line_ends(&mut self) {
        let mut lines: Vec<usize> = Vec::new();
        for s in self.sels().iter() {
            let r = s.range();
            // A selection ending at column 0 does not take that line.
            let last = if r.end.col == 0 && r.end.line > r.start.line {
                r.end.line - 1
            } else {
                r.end.line
            };
            lines.extend(r.start.line..=last);
        }
        lines.sort_unstable();
        lines.dedup();
        lines.retain(|l| !self.is_line_hidden(*l));
        if lines.is_empty() {
            return;
        }
        let sels: Vec<Selection> = lines
            .iter()
            .map(|&l| Selection::at(TextPos::new(l, self.line_len(l))))
            .collect();
        {
            let mut d = self.dm();
            d.sels = sels;
            d.primary = d.sels.len() - 1;
        }
        self.cursor_moved();
        self.reveal_caret();
    }

    /// Ctrl+Shift+L: a cursor on every occurrence of the selection (or of
    /// the word at the caret).
    pub fn select_all_occurrences(&mut self) {
        let s = self.psel();
        let (range, whole) = if s.is_empty() {
            match self.word_range_at(s.caret) {
                Some(w) => (w, true),
                None => return,
            }
        } else {
            (s.range(), false)
        };
        let needle = self.text_in(range);
        if needle.is_empty() {
            return;
        }
        let text = String::from(&self.d().rope);
        let mut sels = Vec::new();
        for (b, _) in text.match_indices(&needle) {
            if whole {
                let pre = text[..b].chars().next_back().is_some_and(is_word);
                let post = text[b + needle.len()..].chars().next().is_some_and(is_word);
                if pre || post {
                    continue;
                }
            }
            let a = self.to_pos(self.d().rope.byte_to_char(b));
            let e = self.to_pos(self.d().rope.byte_to_char(b + needle.len()));
            sels.push(Selection::new(a, e));
        }
        if sels.is_empty() {
            return;
        }
        {
            let mut d = self.dm();
            d.sels = sels;
            d.primary = d.sels.iter().position(|x| x.range() == range).unwrap_or(0);
        }
        self.cursor_moved();
    }

    /// The mouse was released after dragging the selected text `range`:
    /// it goes to `to` (Ctrl: a copy stays); not having moved, it was a
    /// click that puts the caret at `to`.
    pub(crate) fn finish_text_drag(
        &mut self,
        app: &mut App,
        range: TextRange,
        moved: bool,
        to: TextPos,
        copy: bool,
    ) {
        self.ctl.invalidate();
        if !moved {
            self.set_caret(to, false);
            return;
        }
        // Dropped on itself: nothing.
        if self.read_only || (to >= range.start && to <= range.end) {
            return;
        }
        let text = self.text_in(range);
        let (s, e, at) = (
            self.to_char(range.start),
            self.to_char(range.end),
            self.to_char(to),
        );
        let edits: Vec<(usize, usize, String)> = if copy {
            vec![(at, at, text.clone())]
        } else {
            vec![(s, e, String::new()), (at, at, text.clone())]
        };
        let inserted = edits.len() - 1;
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        let post = self.raw_edit(&edits);
        let n = text.chars().count();
        self.dm().sels = vec![Selection::new(
            self.to_pos(post[inserted]),
            self.to_pos(post[inserted] + n),
        )];
        self.dm().primary = 0;
        self.commit(app);
    }

    /// Esc: closes a popup, leaves the snippet, drops extra cursors or the
    /// selection.  `false` when there was nothing to do.
    pub(crate) fn escape(&mut self) -> bool {
        let tinted = self.pending_tint.is_some();
        self.end_completion_pending();
        if self.completion.is_some() {
            self.hide_completions();
        } else if self.signature.is_some() {
            self.hide_signature();
        } else if self.hover.is_some() {
            self.hide_hover();
        } else if self.snippet.is_some() {
            self.snippet = None;
        } else if self.sels().len() > 1 {
            let p = self.psel();
            self.dm().sels = vec![p];
            self.dm().primary = 0;
            self.cursor_moved();
        } else if self.has_selection() {
            let c = self.caret();
            self.dm().sels = vec![Selection::at(c)];
            self.cursor_moved();
        } else {
            return tinted;
        }
        true
    }

    // ---- completion and snippets -----------------------------------------------

    /// Inserts the selected completion entry.
    pub(crate) fn accept_completion(&mut self, app: &mut App) -> bool {
        let Some(c) = self.completion.take() else {
            return false;
        };
        let Some((idx, _)) = c.filtered.get(c.selected) else {
            return false;
        };
        let e = c.entries[*idx].clone();
        self.ctl.invalidate();
        if self.read_only {
            return false;
        }
        let caret = self.caret();
        let range = match e.replace_range {
            Some(r) => {
                let r = r.ordered();
                if r.end.line == caret.line && r.end < caret && r.start <= caret {
                    TextRange::new(r.start, caret)
                } else {
                    r
                }
            }
            None => TextRange::new(c.anchor.min(caret), caret),
        };
        let (mut text, mut stops) = if e.is_snippet {
            let s = parse_snippet(&self.snippet_source(&e.insert_text));
            (
                s.text,
                s.stops.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
            )
        } else {
            (self.snippet_source(&e.insert_text), Vec::new())
        };
        // Continuation lines take the indentation of the line.
        if text.contains('\n') {
            let indent = self.line_indent(range.start.line);
            if !indent.is_empty() {
                let mut out = String::new();
                let mut map = Vec::with_capacity(text.chars().count() + 1);
                for ch in text.chars() {
                    map.push(out.chars().count());
                    out.push(ch);
                    if ch == '\n' {
                        out.push_str(&indent);
                    }
                }
                map.push(out.chars().count());
                for v in &mut stops {
                    for r in v.iter_mut() {
                        *r = (map[r.0], map[r.1]);
                    }
                }
                text = out;
            }
        }
        let (a, b) = (self.to_char(range.start), self.to_char(range.end));
        let mut edits = vec![(a, b, text.clone())];
        for (r, t) in &e.additional_edits {
            let r = r.ordered();
            let (x, y) = (self.to_char(r.start), self.to_char(r.end));
            if y <= a || x >= b {
                edits.push((x, y, normalize_newlines(t).into_owned()));
            }
        }
        // Drop overlapping extra edits.
        let mut sorted: Vec<(usize, usize)> = edits.iter().map(|(s, e, _)| (*s, *e)).collect();
        sorted.sort_unstable();
        if sorted.windows(2).any(|w| w[1].0 < w[0].1) {
            edits.truncate(1);
        }
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        let post = self.raw_edit(&edits);
        let start = post[0];
        let len = text.chars().count();
        self.snippet = None;
        if !stops.is_empty() {
            let mut abs: Vec<Vec<(usize, usize)>> = stops
                .iter()
                .map(|v| v.iter().map(|(x, y)| (start + x, start + y)).collect())
                .collect();
            // Without `$0` the snippet ends after the text.
            let has_final = e.insert_text.contains("$0") || e.insert_text.contains("${0");
            if !has_final {
                abs.push(vec![(start + len, start + len)]);
            }
            let first = abs[0].clone();
            {
                let mut d = self.dm();
                d.sels = first
                    .iter()
                    .map(|(x, y)| Selection::new(d.to_pos(*x), d.to_pos(*y)))
                    .collect();
                d.primary = 0;
            }
            if abs.len() > 1 {
                self.snippet = Some(SnippetSession {
                    stops: abs,
                    current: 0,
                });
            }
        } else {
            let mut d = self.dm();
            d.sels = vec![Selection::at(d.to_pos(start + len))];
            d.primary = 0;
        }
        self.commit(app);
        let mut tag = e.tag;
        crate::fire!(self.on_completion_accepted, app, self, &mut tag);
        // A call: ask for signature help.
        let caret = self.caret();
        if self.char_before(caret) == Some('(')
            || (self.char_before(caret) != Some(')')
                && self
                    .enclosing_open(self.to_char(caret), 2000)
                    .is_some_and(|(i, c)| c == '(' && i + 1 >= start))
        {
            let mut args = SignatureRequestArgs {
                pos: caret,
                trigger: Some('('),
                retrigger: self.signature.is_some(),
            };
            crate::fire!(self.on_signature_request, app, self, &mut args);
        }
        self.notified_caret = Some(caret);
        true
    }

    /// Tab / Shift+Tab in a snippet: the next (previous) placeholder.
    pub(crate) fn snippet_move(&mut self, forward: bool) -> bool {
        let Some(sn) = &mut self.snippet else {
            return false;
        };
        let next = if forward {
            sn.current + 1
        } else {
            sn.current.saturating_sub(1)
        };
        if !forward && sn.current == 0 {
            return true;
        }
        if next >= sn.stops.len() {
            self.snippet = None;
            return false;
        }
        sn.current = next;
        let ranges = sn.stops[next].clone();
        let last = next + 1 == sn.stops.len();
        {
            let mut d = self.dm();
            d.sels = ranges
                .iter()
                .map(|(x, y)| Selection::new(d.to_pos(*x), d.to_pos(*y)))
                .collect();
            d.primary = 0;
        }
        if last {
            self.snippet = None;
        }
        self.normalize_sels();
        self.dm().history.open = false;
        self.blink_epoch = std::time::Instant::now();
        self.reveal_caret();
        self.ctl.invalidate();
        true
    }

    // ---- caret steps ---------------------------------------------------------------

    pub(crate) fn step_left(&self, p: TextPos) -> TextPos {
        self.d().grapheme_left_in_line(p).unwrap_or_else(|| {
            self.next_visible(p.line, true)
                .map_or(p, |l| TextPos::new(l, self.line_len(l)))
        })
    }

    pub(crate) fn step_right(&self, p: TextPos) -> TextPos {
        self.d().grapheme_right_in_line(p).unwrap_or_else(|| {
            self.next_visible(p.line, false)
                .map_or(p, |l| TextPos::new(l, 0))
        })
    }

    pub(crate) fn word_left(&self, p: TextPos) -> TextPos {
        if self.extras.camel_humps && p.col > 0 {
            let chars: Vec<char> = self.line_text(p.line).chars().collect();
            return TextPos::new(p.line, humps::hump_left(&chars, p.col));
        }
        self.d()
            .word_left_in_line(p)
            .unwrap_or_else(|| self.step_left(p))
    }

    pub(crate) fn word_right(&self, p: TextPos) -> TextPos {
        if self.extras.camel_humps && p.col < self.line_len(p.line) {
            let chars: Vec<char> = self.line_text(p.line).chars().collect();
            return TextPos::new(p.line, humps::hump_right(&chars, p.col));
        }
        self.d()
            .word_right_in_line(p)
            .unwrap_or_else(|| self.step_right(p))
    }

    /// The word at `p` for a double click (or the character there).
    pub(crate) fn word_at(&self, p: TextPos) -> TextRange {
        if let Some(w) = self.word_range_at(p)
            && w.start.col <= p.col
            && p.col <= w.end.col
        {
            return w;
        }
        let len = self.line_len(p.line);
        TextRange::on_line(p.line, p.col.min(len), (p.col + 1).min(len))
    }
}

/// HTML's void elements: no end tag follows their start tag.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Whether `head` (a line up to the caret) ends with an element's start
/// tag that an end tag closes (`<div class="a">`; not `<br>` in HTML,
/// `<a/>`, `</a>`, `<!-- -->` or `<?xml ?>`).
pub(crate) fn open_tag_before(head: &str, html: bool) -> bool {
    let Some(lt) = head.rfind('<') else {
        return false;
    };
    let tag = &head[lt + 1..];
    if !tag.ends_with('>') || tag.ends_with("/>") || tag[..tag.len() - 1].contains('>') {
        return false;
    }
    if !tag.starts_with(|c: char| c.is_alphabetic()) {
        return false;
    }
    let name: String = tag
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | ':' | '_' | '.'))
        .collect();
    !(html && VOID_ELEMENTS.contains(&name.to_ascii_lowercase().as_str()))
}

/// Whether a line of Nim code (comment removed, trimmed) opens an indented block: it ends in `:`,
/// in the `=` of a definition (not `==`, `<=`, `+=`...), in `object`, `enum`, `tuple` or `concept`
/// after an `=` (also `ref object`), or it is a bare section keyword.
fn nim_opens_block(code: &str) -> bool {
    if code.ends_with(':') {
        return true;
    }
    if let Some(head) = code.strip_suffix('=') {
        return !head.ends_with(|c: char| "=<>!+-*/%&|^~@$.?:".contains(c));
    }
    let word = code
        .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        .unwrap_or("");
    let before = code[..code.len() - word.len()].trim_end();
    let before = before
        .strip_suffix("ref")
        .or_else(|| before.strip_suffix("ptr"))
        .unwrap_or(before)
        .trim_end();
    (matches!(word, "object" | "enum" | "tuple" | "concept") && before.ends_with('='))
        || matches!(
            code,
            "type" | "var" | "let" | "const" | "else" | "try" | "finally" | "block"
        )
}

/// `line` without a trailing `#` comment (a `#` inside a string does not start one).
fn without_hash_comment(line: &str) -> String {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return line[..i].to_string(),
            None => {}
        }
    }
    line.to_string()
}
