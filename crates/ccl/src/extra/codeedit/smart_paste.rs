//! Smart paste: a multi-line block pasted where only blanks precede the
//! caret takes the indentation of the line it lands on, keeping its own
//! structure (the block moves as a whole, as in IntelliJ's "indent
//! block").  A paste after text, with several cursors, or of whole lines
//! is left as copied.

use super::reindent::{indent_width, make_indent};
use super::*;

/// `text` (a block of lines) with its lines after the first moved so the
/// block's own base indentation becomes `target` columns.  The base is
/// the shallowest indentation among the lines after the first, or among
/// all lines when the first has indentation of its own (a copied whole
/// line).  The first line loses its leading blanks (the caller supplies
/// them).  Blank lines become empty; a one-line `text` is returned as is.
pub fn rebase_indent(text: &str, target: usize, tab_width: usize, tabs: bool) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() < 2 {
        return text.to_string();
    }
    let blank = |l: &str| l.chars().all(is_blank);
    let first_indented = !blank(lines[0]) && lines[0].starts_with(is_blank);
    let counted = if first_indented {
        &lines[..]
    } else {
        &lines[1..]
    };
    let Some(base) = counted
        .iter()
        .filter(|l| !blank(l))
        .map(|l| indent_width(l, tab_width))
        .min()
    else {
        return text.to_string();
    };
    let body = |l: &str| l.trim_start_matches(is_blank).to_string();
    let rest = lines[1..].iter().map(|l| {
        if blank(l) {
            String::new()
        } else {
            let w = indent_width(l, tab_width).saturating_sub(base) + target;
            format!("{}{}", make_indent(w, tab_width, tabs), body(l))
        }
    });
    let first = if blank(lines[0]) {
        String::new()
    } else {
        body(lines[0])
    };
    std::iter::once(first)
        .chain(rest)
        .collect::<Vec<_>>()
        .join("\n")
}

impl CodeEdit {
    /// `text` as smart paste inserts it at the selection (see the module).
    pub(super) fn smart_pasted(&self, text: String, whole: bool) -> String {
        if !self.extras.smart_paste || whole || self.sels().len() != 1 || !text.contains('\n') {
            return text;
        }
        let (tw, tabs) = (self.tab_width.max(1), self.keep_tabs && !self.insert_spaces);
        let sel = self.selection();
        let prefix: String = self
            .line_text(sel.start.line)
            .chars()
            .take(sel.start.col)
            .collect();
        if !prefix.chars().all(is_blank) {
            return text;
        }
        let rest_empty = self
            .line_text(sel.end.line)
            .chars()
            .skip(sel.end.col)
            .all(is_blank);
        let have = indent_width(&prefix, tw);
        let target = if prefix.is_empty() && rest_empty {
            self.d().indent_for_new_text(sel.start, tw, tw).unwrap_or(0)
        } else {
            have
        };
        format!(
            "{}{}",
            make_indent(target.saturating_sub(have), tw, tabs),
            rebase_indent(&text, target, tw, tabs)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_moves_as_a_whole() {
        let block = "if x {\n        a();\n    }";
        assert_eq!(
            rebase_indent(block, 8, 4, false),
            "if x {\n            a();\n        }"
        );
        assert_eq!(rebase_indent(block, 0, 4, false), "if x {\n    a();\n}");
    }

    #[test]
    fn copied_whole_lines_use_their_own_first_indent() {
        let block = "    a();\n      b();\n    c();\n";
        assert_eq!(rebase_indent(block, 0, 4, false), "a();\n  b();\nc();\n");
        assert_eq!(rebase_indent(block, 2, 2, true), "a();\n\t\tb();\n\tc();\n");
    }

    #[test]
    fn single_lines_and_blank_blocks_are_untouched() {
        assert_eq!(rebase_indent("  one", 4, 4, false), "  one");
        assert_eq!(rebase_indent("one\n\n", 4, 4, false), "one\n\n");
    }
}
