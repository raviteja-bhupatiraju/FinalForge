//! Auto-indent (Eclipse Ctrl+I, IntelliJ Ctrl+Alt+I) and the indentation
//! smart paste gives a block.  Languages whose blocks are brackets only
//! (Rust, C family, Go, Java, JavaScript, TypeScript, JSON, CSS, ...): a
//! line's indentation is its enclosing bracket's line plus one level, or
//! that line's own for a closing bracket, read off the syntax tree (so
//! brackets in strings and comments do not count).  A line the rule does
//! not cover (a continuation of a statement, a line in a string or
//! comment) keeps its indentation, and a file with syntax errors is left
//! alone, so correct code never gets worse.

use std::collections::HashMap;

use super::*;

/// Languages whose indentation follows their brackets.
pub fn bracket_language(l: CodeLanguage) -> bool {
    use CodeLanguage::*;
    matches!(
        l,
        Rust | C
            | Cpp
            | CSharp
            | Css
            | Dart
            | Go
            | Java
            | JavaScript
            | Json
            | Php
            | Scala
            | Swift
            | TypeScript
            | Tsx
            | Zig
            | Protobuf
    )
}

/// The width in columns of `line`'s leading blanks (a tab goes to the next stop).
pub fn indent_width(line: &str, tab_width: usize) -> usize {
    let tw = tab_width.max(1);
    line.chars()
        .take_while(|c| is_blank(*c))
        .fold(0, |w, c| if c == '\t' { (w / tw + 1) * tw } else { w + 1 })
}

/// Blanks `width` columns wide: spaces, or tabs and then spaces.
pub fn make_indent(width: usize, tab_width: usize, tabs: bool) -> String {
    let tw = tab_width.max(1);
    if tabs {
        format!("{}{}", "\t".repeat(width / tw), " ".repeat(width % tw))
    } else {
        " ".repeat(width)
    }
}

impl CodeDoc {
    /// The tree, when it is current, error free and of a bracket language.
    fn indent_tree(&self) -> Option<&tree_sitter::Tree> {
        let tree = self.syntax.as_ref()?.tree()?;
        (bracket_language(self.language) && !tree.root_node().has_error()).then_some(tree)
    }

    /// The indentation (columns) for text starting at `byte`: the
    /// enclosing bracket's line (from `done` when it was re-indented
    /// already) plus `unit`, or without it for a `closer`.  `None` where
    /// the rule does not apply.
    fn block_indent_at(
        &self,
        tree: &tree_sitter::Tree,
        byte: usize,
        closer: bool,
        (unit, tw): (usize, usize),
        done: &HashMap<usize, usize>,
    ) -> Option<usize> {
        let leaf = tree.root_node().descendant_for_byte_range(byte, byte + 1)?;
        let mut child: Option<tree_sitter::Node> = None;
        let mut node = Some(leaf);
        while let Some(n) = node {
            if n.start_byte() < byte && byte < n.end_byte() {
                let open = (0..n.child_count())
                    .filter_map(|i| n.child(i))
                    .find(|c| matches!(c.kind(), "{" | "(" | "[") && c.start_byte() < byte);
                if let Some(open) = open {
                    // A statement that began on an earlier line goes on here.
                    if !closer && child.is_some_and(|c| c.start_byte() != byte) {
                        return None;
                    }
                    let row = open.start_position().row;
                    let base = done
                        .get(&row)
                        .copied()
                        .unwrap_or_else(|| indent_width(&self.line_text(row), tw));
                    return Some(if closer { base } else { base + unit });
                }
            }
            child = Some(n);
            node = n.parent();
        }
        let mut top = leaf;
        while let Some(p) = top.parent().filter(|p| p.parent().is_some()) {
            top = p;
        }
        (top.start_byte() == byte).then_some(0)
    }

    /// The indentation smart paste gives a block landing at `pos` on an
    /// empty line (`None` when it is not known).
    pub(super) fn indent_for_new_text(
        &self,
        pos: TextPos,
        unit: usize,
        tw: usize,
    ) -> Option<usize> {
        let tree = self.indent_tree()?;
        let byte = self.rope.char_to_byte(self.to_char(pos));
        self.block_indent_at(tree, byte, false, (unit, tw), &HashMap::new())
    }

    /// The lines among `first..=last` whose indentation differs from what
    /// the rule gives, with the width they should have; `None` for a
    /// language, or a file, the rule does not serve.
    pub(super) fn auto_indent_plan(
        &self,
        first: usize,
        last: usize,
        unit: usize,
        tw: usize,
    ) -> Option<Vec<(usize, usize)>> {
        let tree = self.indent_tree()?;
        let mut done: HashMap<usize, usize> = HashMap::new();
        let mut plan = Vec::new();
        for line in first..=last.min(self.line_count().saturating_sub(1)) {
            let text = self.line_text(line);
            let Some(col) = text.chars().position(|c| !is_blank(c)) else {
                continue;
            };
            let have = indent_width(&text, tw);
            let want = if self.in_string_or_comment(TextPos::new(line, 0)) {
                None
            } else {
                let byte = self
                    .rope
                    .char_to_byte(self.to_char(TextPos::new(line, col)));
                let closer = matches!(text.chars().nth(col), Some(')' | ']' | '}'));
                self.block_indent_at(tree, byte, closer, (unit, tw), &done)
            };
            let want = want.unwrap_or(have);
            done.insert(line, want);
            if want != have {
                plan.push((line, want));
            }
        }
        Some(plan)
    }
}

impl CodeEdit {
    /// Ctrl+I / Ctrl+Alt+I: re-indents the lines of the selections (the
    /// caret's line).  `false` when the language has no bracket-based
    /// rule, the file has syntax errors, or nothing needed a change.
    pub fn auto_indent_lines(&mut self, app: &mut App) -> bool {
        if self.read_only {
            return false;
        }
        let (tw, tabs) = (self.tab_width.max(1), self.keep_tabs && !self.insert_spaces);
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for (first, last) in self.line_blocks() {
            let Some(plan) = self.d().auto_indent_plan(first, last, tw, tw) else {
                return false;
            };
            for (line, width) in plan {
                let blanks = self
                    .line_text(line)
                    .chars()
                    .take_while(|c| is_blank(*c))
                    .count();
                edits.push((
                    self.to_char(TextPos::new(line, 0)),
                    self.to_char(TextPos::new(line, blanks)),
                    make_indent(width, tw, tabs),
                ));
            }
        }
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, edits, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_count_tabs_to_the_next_stop() {
        assert_eq!(indent_width("    x", 4), 4);
        assert_eq!(indent_width("  \tx", 4), 4);
        assert_eq!(indent_width("\t\tx", 4), 8);
        assert_eq!(make_indent(9, 4, true), "\t\t ");
        assert_eq!(make_indent(3, 4, false), "   ");
    }
}
