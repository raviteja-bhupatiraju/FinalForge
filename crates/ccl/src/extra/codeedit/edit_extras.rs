//! Text-editing extras, one module per feature next to the editor's core
//! files: CamelHump word stops (`humps`), toggle case, cycle-expand word
//! (Alt+/), overwrite mode (Insert), expand/shrink selection by syntax
//! node (tree-sitter), smart paste (`smart_paste`), auto-indent lines
//! (`reindent`) and Tab expansion of snippets and postfix templates
//! (`postfix`).  This file holds their settings and state (one field on
//! [`CodeEdit`]) and the small ones.

use super::*;

/// The extras' settings and the state their commands keep between runs.
#[derive(Default)]
pub(crate) struct EditExtras {
    /// Ctrl+Left/Right and Ctrl+Backspace/Delete stop inside camelCase names.
    pub camel_humps: bool,
    /// A pasted block takes the indentation of the line it lands on.
    pub smart_paste: bool,
    /// Typing replaces the character after the caret (the Insert key).
    pub overwrite: bool,
    expand_word: Option<ExpandWord>,
    /// The selections Expand Selection grew from, innermost last.
    select_stack: Vec<TextRange>,
    /// The selection the last expansion made (another one ends the chain).
    selected: Option<TextRange>,
}

/// An Alt+/ session: the word being completed and what it cycles through.
struct ExpandWord {
    start: TextPos,
    /// Where the shown text ends, and the version it was made at: a
    /// session goes on only while both still hold.
    end: TextPos,
    version: u64,
    original: String,
    candidates: Vec<String>,
    /// 0 is `original`, `i` is `candidates[i - 1]`.
    shown: usize,
}

/// `text` with every lower-case letter capitals, or (when it has none)
/// every capital lower case: the selection toggles between the two.
pub fn toggle_case_text(text: &str) -> String {
    if text.chars().any(char::is_lowercase) {
        text.to_uppercase()
    } else {
        text.to_lowercase()
    }
}

/// The words of `before` (nearest the word being typed first) and then
/// `after` that start with `prefix`, each once, without `prefix` itself.
pub fn expand_candidates(before: &str, after: &str, prefix: &str) -> Vec<String> {
    fn words(s: &str) -> impl Iterator<Item = &str> {
        s.split(|c: char| !is_word(c)).filter(|w| !w.is_empty())
    }
    // The rest of the word the caret is in is not a candidate.
    let after = after.trim_start_matches(is_word);
    let mut out: Vec<String> = Vec::new();
    let nearest_first: Vec<&str> = words(before).collect();
    for w in nearest_first.into_iter().rev().chain(words(after)) {
        if w.len() > prefix.len() && w.starts_with(prefix) && !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    }
    out
}

/// How far from the caret Alt+/ looks for words, in characters.
const EXPAND_WINDOW: usize = 200_000;

impl CodeEdit {
    /// Whether word motion and word deletion stop inside camelCase names.
    pub fn camel_humps(&self) -> bool {
        self.extras.camel_humps
    }

    pub fn set_camel_humps(&mut self, on: bool) {
        self.extras.camel_humps = on;
    }

    /// Whether pasted blocks take the indentation of the line they land on.
    pub fn smart_paste(&self) -> bool {
        self.extras.smart_paste
    }

    pub fn set_smart_paste(&mut self, on: bool) {
        self.extras.smart_paste = on;
    }

    /// Whether typing replaces the next character (the Insert key).
    pub fn overwrite(&self) -> bool {
        self.extras.overwrite
    }

    pub fn set_overwrite(&mut self, on: bool) {
        if self.extras.overwrite != on {
            self.extras.overwrite = on;
            self.ctl.invalidate();
        }
    }

    /// Insert: switches between inserting and overwriting.
    pub fn toggle_overwrite(&mut self) {
        self.set_overwrite(!self.extras.overwrite);
    }

    /// Shift+Ctrl+U: the selection (the word at a caret) to upper case, or
    /// to lower case when it has no lower-case letter.
    pub fn toggle_case(&mut self, app: &mut App) -> bool {
        self.map_selected_text(app, toggle_case_text)
    }

    /// Alt+/ (`backward`: Shift+Alt+/): completes the word before the
    /// caret with the nearest word of the file that starts the same, and
    /// the next one on each further press; after the last the typed text
    /// is back.  `false` when there is no word before the caret or no
    /// other word starts with it.
    pub fn cycle_expand_word(&mut self, app: &mut App, backward: bool) -> bool {
        if self.read_only || self.sels().len() != 1 || self.has_selection() {
            return false;
        }
        let caret = self.caret();
        let live = self
            .extras
            .expand_word
            .as_ref()
            .is_some_and(|e| e.version == self.version() && e.end == caret);
        if !live {
            self.extras.expand_word = self.start_expand_word(caret);
        }
        let Some(st) = self.extras.expand_word.as_mut() else {
            return false;
        };
        let total = st.candidates.len() + 1;
        st.shown = if backward {
            (st.shown + total - 1) % total
        } else {
            (st.shown + 1) % total
        };
        let text = match st.shown {
            0 => st.original.clone(),
            i => st.candidates[i - 1].clone(),
        };
        let (start, end) = (st.start, st.end);
        if !self.apply_edits(app, &[(TextRange::new(start, end), text.clone())]) {
            return false;
        }
        let end = TextPos::new(start.line, start.col + text.chars().count());
        self.set_caret(end, false);
        let version = self.version();
        if let Some(st) = self.extras.expand_word.as_mut() {
            st.end = end;
            st.version = version;
        }
        true
    }

    fn start_expand_word(&self, caret: TextPos) -> Option<ExpandWord> {
        let chars: Vec<char> = self.line_text(caret.line).chars().collect();
        let col = caret.col.min(chars.len());
        let first = (0..col).rev().take_while(|&i| is_word(chars[i])).last()?;
        let start = TextPos::new(caret.line, first);
        let original: String = chars[first..col].iter().collect();
        let (here, from) = (self.to_char(start), self.to_char(caret));
        let rope = self.rope();
        let before = rope
            .slice(here.saturating_sub(EXPAND_WINDOW)..here)
            .to_string();
        let after = rope
            .slice(from..rope.len_chars().min(from + EXPAND_WINDOW))
            .to_string();
        drop(rope);
        let candidates = expand_candidates(&before, &after, &original);
        (!candidates.is_empty()).then_some(ExpandWord {
            start,
            end: caret,
            version: self.version(),
            original,
            candidates,
            shown: 0,
        })
    }

    /// Shift+Alt+Up (`shrink`: Down): the selection grows to the syntax
    /// node around it (first the word at a caret), or back to what it was.
    /// `false` when the language has no syntax tree, nothing is left to
    /// grow to, or there is nothing to shrink back to.
    pub fn expand_selection_syntax(&mut self, shrink: bool) -> bool {
        let cur = self.selection();
        if self.extras.selected != Some(cur) {
            self.extras.select_stack.clear();
        }
        let next = if shrink {
            self.extras.select_stack.pop()
        } else if self.sels().len() == 1 {
            let word = self
                .word_range_at(cur.start)
                .filter(|w| cur.is_empty() && *w != cur);
            let next = word.or_else(|| self.d().syntax_parent_range(cur));
            if let Some(n) = next {
                self.extras.select_stack.push(cur);
                self.extras.selected = Some(n);
            }
            next
        } else {
            None
        };
        let Some(r) = next else { return false };
        self.select(r.start, r.end);
        if shrink {
            self.extras.selected = Some(r);
        }
        true
    }
}

impl CodeDoc {
    /// The smallest syntax node that strictly contains `sel`, as a range.
    pub(super) fn syntax_parent_range(&self, sel: TextRange) -> Option<TextRange> {
        let tree = self.syntax.as_ref()?.tree()?;
        let sel = sel.ordered();
        let byte = |p: TextPos| self.rope.char_to_byte(self.to_char(p));
        let (a, b) = (byte(sel.start), byte(sel.end));
        let mut node = tree.root_node().descendant_for_byte_range(a, b)?;
        loop {
            if node.start_byte() <= a
                && b <= node.end_byte()
                && (node.start_byte() < a || b < node.end_byte())
            {
                let pos = |byte: usize| self.to_pos(self.rope.byte_to_char(byte));
                return Some(TextRange::new(pos(node.start_byte()), pos(node.end_byte())));
            }
            node = node.parent()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_case_alternates() {
        assert_eq!(toggle_case_text("fooBar"), "FOOBAR");
        assert_eq!(toggle_case_text("FOOBAR"), "foobar");
        assert_eq!(toggle_case_text("123"), "123");
    }

    #[test]
    fn candidates_are_nearest_first_then_after_and_unique() {
        let c = expand_candidates("foo_one foo_two foo_one", " foo_three foo_two", "foo");
        assert_eq!(c, ["foo_one", "foo_two", "foo_three"]);
        assert!(expand_candidates("bar", "", "foo").is_empty());
        // The word being typed, and the rest of the word at the caret, are no candidates.
        assert!(expand_candidates("foo", "bar", "foo").is_empty());
    }
}
