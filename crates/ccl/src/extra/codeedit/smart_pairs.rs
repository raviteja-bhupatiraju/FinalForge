use super::*;

impl CodeEdit {
    pub(super) fn pairs(&self) -> &'static [(char, char)] {
        match self.language() {
            CodeLanguage::Rfm => &[('(', ')'), ('[', ']'), ('\'', '\'')],
            CodeLanguage::None => &[('(', ')'), ('[', ']'), ('{', '}'), ('"', '"')],
            CodeLanguage::OCaml | CodeLanguage::OCamlInterface => self
                .language()
                .def()
                .map_or(&[('(', ')'), ('[', ']'), ('{', '}'), ('"', '"')], |d| {
                    d.pairs
                }),
            l => l.def().map_or(&[], |d| d.pairs),
        }
    }

    pub(super) fn should_autoclose(&self, p: TextPos, open: char, close: char) -> bool {
        if self.in_string_or_comment(p) {
            return false;
        }
        let ok_next = match self.char_at(p) {
            None | Some('\n') => true,
            Some(c) => c.is_whitespace() || ")]};:.,=>".contains(c),
        };
        if !ok_next {
            return false;
        }
        if open == close {
            let prev = self.char_before(p);
            if prev.is_some_and(is_word) && !(open == '"' && self.after_string_prefix(p)) {
                return false;
            }
            if open == '\'' && prev.is_some_and(|c| c == '&' || c == '<' || c == '\'') {
                return false;
            }
            if open == '"' && prev == Some('"') {
                return false;
            }
        }
        true
    }

    pub(super) fn should_type_over(&self, p: TextPos, ch: char) -> bool {
        if self.char_at(p) != Some(ch) {
            return false;
        }
        if matches!(ch, '\'' | '"' | '`') {
            if ch == '"' && self.in_rust_raw_string(p) {
                return true;
            }
            let end = self.to_char(p);
            let escapes = self
                .d()
                .rope
                .chars_at(end)
                .reversed()
                .take_while(|c| *c == '\\')
                .count();
            escapes.is_multiple_of(2)
        } else {
            !self.in_string_or_comment(p)
        }
    }

    fn after_string_prefix(&self, p: TextPos) -> bool {
        let line: Vec<char> = self.line_text(p.line).chars().take(p.col).collect();
        let start = line.iter().rposition(|c| !is_word(*c)).map_or(0, |i| i + 1);
        let word: String = line[start..]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        matches!(
            word.as_str(),
            "r" | "b" | "br" | "rb" | "c" | "cr" | "f" | "fr" | "rf" | "u" | "l" | "u8"
        )
    }

    fn in_rust_raw_string(&self, p: TextPos) -> bool {
        if self.language() != CodeLanguage::Rust {
            return false;
        }
        let d = self.d();
        let Some(tree) = d.syntax.as_ref().and_then(|s| s.tree()) else {
            return false;
        };
        let byte = d.rope.char_to_byte(d.to_char(p));
        let mut node = tree.root_node().descendant_for_byte_range(byte, byte);
        while let Some(n) = node {
            if n.kind() == "raw_string_literal" {
                return true;
            }
            node = n.parent();
        }
        false
    }
}
