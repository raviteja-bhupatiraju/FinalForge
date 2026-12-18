//! Comments for tools that work on text outside an editor (the IDE's TODO
//! scanner) and the tag chips the editor paints inside comments.
//!
//! * [`CodeLanguage::comment_tokens`]: the language's line and block comment
//!   tokens.
//! * [`CodeLanguage::comment_spans`]: the byte ranges of every comment of a
//!   text, found with the language's tree-sitter grammar (so a `// TODO`
//!   inside a string is not one).  `None` when the language has no grammar in
//!   this build or the text is too big to parse here.
//! * [`TagChip`]: a word (`TODO`) that the editor paints as a chip when it is
//!   inside a comment.

use std::cell::RefCell;

use tree_sitter::Parser;

use super::CodeLanguage;
use super::highlight::TokenKind;
use super::languages::LanguageDef;
use crate::types::Color;

/// Texts bigger than this are not parsed here (the caller falls back to its own lexer).
const MAX_BYTES: usize = 3 * 1024 * 1024;

impl CodeLanguage {
    /// The language's comment tokens: the line comment (`//`) and the block comment (`/*`, `*/`).
    pub fn comment_tokens(self) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
        match self.def() {
            Some(d) => (d.line_comment, d.block_comment),
            // OCaml without its grammar (the line-based lexer): block comments only, and they nest.
            None if matches!(self, CodeLanguage::OCaml | CodeLanguage::OCamlInterface) => {
                (None, Some(("(*", "*)")))
            }
            None => (None, None),
        }
    }

    /// Whether [`comment_spans`](Self::comment_spans) can answer for this language.
    pub fn has_comment_grammar(self) -> bool {
        // Markdown's block grammar has no comment nodes; JSON has none.
        !matches!(
            self,
            CodeLanguage::None
                | CodeLanguage::Rfm
                | CodeLanguage::Markdown
                | CodeLanguage::Json
                | CodeLanguage::Diff
        ) && self.def().is_some()
    }

    /// The byte ranges of the comments of `text`, in order (see the module documentation).
    pub fn comment_spans(self, text: &str) -> Option<Vec<(usize, usize)>> {
        if !self.has_comment_grammar() || text.len() > MAX_BYTES {
            return None;
        }
        let def = self.def()?;
        thread_local! {
            static PARSERS: RefCell<Vec<(usize, Parser)>> = const { RefCell::new(Vec::new()) };
        }
        let key = def as *const LanguageDef as usize;
        PARSERS.with(|ps| {
            let mut ps = ps.borrow_mut();
            let at = match ps.iter().position(|(k, _)| *k == key) {
                Some(i) => i,
                None => {
                    let mut p = Parser::new();
                    p.set_language(&(def.language)()).ok()?;
                    ps.push((key, p));
                    ps.len() - 1
                }
            };
            let tree = ps[at].1.parse(text, None)?;
            let mut out = Vec::new();
            let mut cur = tree.walk();
            // Depth-first without recursion; comment nodes are leaves for our purposes.
            'walk: loop {
                let n = cur.node();
                if n.kind().contains("comment") && n.end_byte() > n.start_byte() {
                    out.push((n.start_byte(), n.end_byte()));
                } else if cur.goto_first_child() {
                    continue;
                }
                loop {
                    if cur.goto_next_sibling() {
                        continue 'walk;
                    }
                    if !cur.goto_parent() {
                        break 'walk;
                    }
                }
            }
            Some(out)
        })
    }
}

/// A word the editor paints as a chip inside comments (`TODO`, `FIXME`).
#[derive(Clone, Debug, PartialEq)]
pub struct TagChip {
    pub word: String,
    /// The tag's color: the word's color and, blended into the editor background, its chip.
    pub color: Color,
}

/// The chips set on an editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TagChips {
    pub chips: Vec<TagChip>,
    pub case_sensitive: bool,
}

impl TagChips {
    /// The chips in a line: `(first char, end char, chip index)` of each tag word that lies in a
    /// comment (`kinds` per char).
    pub(crate) fn find(&self, chars: &[char], kinds: &[TokenKind]) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        let n = chars.len().min(kinds.len());
        let mut i = 0;
        while i < n {
            if !kinds[i].is_comment()
                || !(chars[i].is_alphanumeric() || chars[i] == '_')
                || (i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_'))
            {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < n && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let w = &chars[i..j];
            // The tag reads as one (not prose that mentions the word): it starts the comment's text, or
            // is followed by `:`, `(` or `!`.
            let marked = matches!(chars.get(j), Some(':' | '(' | '!'));
            let starts = !chars[..i]
                .iter()
                .zip(&kinds[..i])
                .rev()
                .take_while(|(_, k)| k.is_comment())
                .any(|(c, _)| c.is_alphanumeric());
            if !marked && !starts {
                i = j;
                continue;
            }
            if let Some(k) = self.chips.iter().position(|c| {
                let cw = c.word.chars();
                cw.clone().count() == w.len()
                    && cw.zip(w).all(|(a, b)| {
                        if self.case_sensitive {
                            a == *b
                        } else {
                            a.to_uppercase().eq(b.to_uppercase())
                        }
                    })
            }) {
                out.push((i, j, k));
            }
            i = j;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_comments_are_found_but_strings_are_not() {
        let src = "let a = \"// TODO not\"; // TODO yes\n/* FIXME block */ fn f() {}\n";
        let spans = CodeLanguage::Rust.comment_spans(src).expect("rust grammar");
        let texts: Vec<&str> = spans.iter().map(|(a, b)| &src[*a..*b]).collect();
        assert_eq!(texts, vec!["// TODO yes", "/* FIXME block */"]);
    }

    #[test]
    fn chips_only_in_comments() {
        let chips = TagChips {
            chips: vec![TagChip {
                word: "TODO".into(),
                color: Color::Rgb(1, 2, 3),
            }],
            case_sensitive: true,
        };
        let chars: Vec<char> = "x // TODO: a TODOS and the TODO list, see: TODO"
            .chars()
            .collect();
        let kinds: Vec<TokenKind> = (0..chars.len())
            .map(|i| {
                if i >= 2 {
                    TokenKind::Comment
                } else {
                    TokenKind::Text
                }
            })
            .collect();
        assert_eq!(
            chips.find(&chars, &kinds),
            vec![(5, 9, 0)],
            "the first; not TODOS, not prose, and a bare tag after prose is prose"
        );
        let code = vec![TokenKind::Text; chars.len()];
        assert!(chips.find(&chars, &code).is_empty());
    }
}
