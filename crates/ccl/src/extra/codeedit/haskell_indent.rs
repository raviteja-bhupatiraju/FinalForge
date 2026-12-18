use std::ops::Range;

use tree_sitter::Node;

use super::buffer::{leading_cols, visual_col};
use super::{CodeEdit, TextPos};

impl CodeEdit {
    pub(super) fn haskell_indent(&self, caret: TextPos, indent: &str) -> String {
        let unit = self.indent_unit();
        let d = self.d();
        let start = d.rope.line_to_byte(caret.line);
        let end = d.rope.char_to_byte(d.to_char(caret));
        let head = d.rope.byte_slice(start..end).to_string();
        let Some(tree) = d.syntax.as_ref().and_then(|syntax| syntax.tree()) else {
            let code = head.split(" --").next().unwrap_or("").trim_end();
            return if opens_body(code.split_whitespace().next_back().unwrap_or("")) {
                format!("{indent}{unit}")
            } else {
                indent.to_owned()
            };
        };
        let text = |node: Node<'_>| {
            &head[node.start_byte().saturating_sub(start)..node.end_byte().min(end) - start]
        };
        let tokens: Vec<_> = code_tokens(tree.root_node(), start..end)
            .into_iter()
            .filter(|node| !text(*node).trim().is_empty())
            .collect();
        let mut depth: usize = 0;
        let mut layouts: Vec<(&str, usize, usize)> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            if token.end_byte() > end || matches!(token.kind(), "string" | "char") {
                continue;
            }
            match text(*token) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    layouts.retain(|(_, level, _)| *level < depth);
                    depth = depth.saturating_sub(1);
                }
                "in" => {
                    if let Some(index) = layouts.iter().rposition(|(word, _, _)| *word == "let") {
                        layouts.truncate(index);
                    }
                }
                word @ ("where" | "do" | "mdo" | "rec" | "let" | "of") => {
                    if let Some(next) = tokens.get(index + 1)
                        && text(*next) != "{"
                    {
                        let prefix = &head[..next.start_byte() - start];
                        let column = visual_col(prefix, prefix.chars().count(), self.tab_width);
                        layouts.push((word, depth, column));
                    }
                }
                _ => {}
            }
        }
        let mut result = indent.to_owned();
        if let Some((_, _, column)) = layouts.last() {
            result
                .push_str(&" ".repeat(column.saturating_sub(leading_cols(indent, self.tab_width))));
        }
        if let Some(last) = tokens.last()
            && last.end_byte() <= end
            && !matches!(last.kind(), "string" | "char")
        {
            let last = text(*last);
            let lambda_case = matches!(last, "case" | "cases")
                && tokens
                    .iter()
                    .rev()
                    .nth(1)
                    .is_some_and(|node| text(*node) == "\\");
            if opens_body(last) || lambda_case {
                result.push_str(&unit);
            }
        }
        result
    }
}

fn opens_body(word: &str) -> bool {
    matches!(
        word,
        "where"
            | "do"
            | "mdo"
            | "rec"
            | "of"
            | "let"
            | "="
            | "->"
            | "then"
            | "else"
            | "\\case"
            | "\\cases"
    )
}

/// Comments are trivia; literals remain opaque so their contents cannot open layout.
fn code_tokens(root: Node<'_>, bytes: Range<usize>) -> Vec<Node<'_>> {
    let mut tokens = Vec::new();
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.start_byte() >= bytes.end {
            break;
        }
        if node.end_byte() > bytes.start && !matches!(node.kind(), "comment" | "haddock" | "pragma")
        {
            if !matches!(node.kind(), "string" | "char")
                && cursor.goto_first_child_for_byte(bytes.start).is_some()
            {
                continue;
            }
            if node.end_byte() > node.start_byte() {
                tokens.push(node);
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return tokens;
            }
        }
    }
    tokens
}

#[cfg(all(test, feature = "code-editor-haskell"))]
#[path = "haskell_indent_tests.rs"]
mod tests;
