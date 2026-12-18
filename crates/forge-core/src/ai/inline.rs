//! Inline completions: the fill-in-the-middle prompt around the caret
//! (a limited window of the text before and after it), and the model's
//! answer cleaned into the text to insert.

use serde_json::{Value, json};

/// How much text around the caret goes into a prompt (characters).
pub const PREFIX_CHARS: usize = 3000;
pub const SUFFIX_CHARS: usize = 1000;
/// The most lines a suggestion has.
pub const MAX_LINES: usize = 16;

/// The marker the model fills.
pub const CURSOR: &str = "<|cursor|>";

const SYSTEM: &str = "You are a code completion engine inside an IDE. You get a file with the marker <|cursor|> where the caret is. \
Answer with ONLY the text to insert at the marker: no explanations, no Markdown fences, no repetition of the text before or after the marker. \
Complete the current statement or the next few lines (a whole small block at most), matching the file's style and indentation. If nothing sensible fits, answer with nothing.";

/// The text before and after the caret, cut to the window at line
/// boundaries where possible.
pub fn window(prefix: &str, suffix: &str) -> (String, String) {
    let p: String = if prefix.chars().count() > PREFIX_CHARS {
        let cut: String = prefix
            .chars()
            .rev()
            .take(PREFIX_CHARS)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        match cut.find('\n') {
            Some(i) if i < cut.len() / 2 => cut[i + 1..].to_string(),
            _ => cut,
        }
    } else {
        prefix.to_string()
    };
    let s: String = if suffix.chars().count() > SUFFIX_CHARS {
        let cut: String = suffix.chars().take(SUFFIX_CHARS).collect();
        match cut.rfind('\n') {
            Some(i) if i > cut.len() / 2 => cut[..i].to_string(),
            _ => cut,
        }
    } else {
        suffix.to_string()
    };
    (p, s)
}

/// The chat messages of a completion request for a file of `language`
/// (`rust`, `nim`...) named `file`.
pub fn messages(language: &str, file: &str, prefix: &str, suffix: &str) -> Vec<Value> {
    let (p, s) = window(prefix, suffix);
    vec![
        json!({"role": "system", "content": SYSTEM}),
        json!({"role": "user", "content": format!("Language: {language}\nFile: {file}\n\n{p}{CURSOR}{s}")}),
    ]
}

/// The model's answer as the text to insert after `prefix` (before
/// `suffix`): fences and echoed context removed, at most [`MAX_LINES`]
/// lines.  Empty: nothing to suggest.
pub fn clean(answer: &str, prefix: &str, suffix: &str) -> String {
    let mut t = answer.replace("\r\n", "\n").replace(CURSOR, "");
    // A fenced answer: its body.
    if let Some(start) = t.find("```") {
        let after = &t[start + 3..];
        let body_start = after.find('\n').map_or(after.len(), |i| i + 1);
        let body = &after[body_start..];
        let end = body.find("```").unwrap_or(body.len());
        t = body[..end].to_string();
        t = t.strip_suffix('\n').unwrap_or(&t).to_string();
    }
    // The current line echoed back.
    let line_before = prefix.rsplit('\n').next().unwrap_or_default();
    if !line_before.trim().is_empty() && t.starts_with(line_before) {
        t = t[line_before.len()..].to_string();
    } else if !line_before.trim().is_empty()
        && t.trim_start().starts_with(line_before.trim_start())
        && line_before.trim_start().len() > 2
    {
        let k = t.find(line_before.trim_start()).unwrap_or(0) + line_before.trim_start().len();
        t = t[k..].to_string();
    }
    // What already follows the caret.
    let first_after = suffix
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim();
    if !first_after.is_empty()
        && let Some(i) = t.rfind(first_after)
        && i + first_after.len() == t.trim_end().len()
    {
        t.truncate(i);
    }
    let lines: Vec<&str> = t.split('\n').take(MAX_LINES).collect();
    let t = lines.join("\n");
    // In the middle of a line its trailing blanks matter (`f(` + `a, ` +
    // `b)`); at the end they do not.
    let mid_line = !suffix
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim()
        .is_empty();
    let t = if mid_line && !t.contains('\n') {
        t.trim_end_matches(['\n', '\r']).to_string()
    } else {
        t.trim_end().to_string()
    };
    if t.trim().is_empty() {
        String::new()
    } else {
        t
    }
}

/// Whether an inline completion fits at column `col` of `line`: not inside
/// a word (an identifier character on both sides).
pub fn completes_at(line: &str, col: usize) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let before = col.checked_sub(1).and_then(|i| line.chars().nth(i));
    !(word(before) && word(line.chars().nth(col)))
}

/// Whether completions are on for a file with `language_id` when the
/// setting lists `langs` (comma-separated ids; empty or `all`: every
/// language).
pub fn language_enabled(langs: &str, language_id: &str) -> bool {
    let l = langs.trim();
    l.is_empty()
        || l.eq_ignore_ascii_case("all")
        || l.split(',')
            .any(|x| x.trim().eq_ignore_ascii_case(language_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_cleaned_to_the_insertion() {
        assert_eq!(
            clean("```rust\nlet y = x + 1;\n```", "fn f() {\n    ", "\n}"),
            "let y = x + 1;"
        );
        assert_eq!(
            clean("    let total = a + b;", "    let total = ", ""),
            "a + b;"
        );
        assert_eq!(clean("a + b;\n}", "let t = ", "\n}"), "a + b;");
        assert_eq!(clean("   \n", "x", ""), "");
        // In the middle of a line: what follows the caret is not repeated
        // and the blank before it is kept.
        assert_eq!(
            clean("&config, &data);", "    let v = compute(", "&data);\n}"),
            "&config, "
        );
        assert_eq!(clean("a + b", "let t = ", ";\n"), "a + b");
        assert!(
            completes_at("let x = ;", 8)
                && completes_at("foo()", 4)
                && completes_at("abc", 3)
                && !completes_at("abc", 1)
        );
        let many: String = (0..40).map(|i| format!("l{i}\n")).collect();
        assert_eq!(clean(&many, "", "").lines().count(), MAX_LINES);
    }

    #[test]
    fn the_prompt_window_is_limited() {
        let big: String = (0..2000).map(|i| format!("line {i}\n")).collect();
        let (p, s) = window(&big, &big);
        assert!(p.len() <= PREFIX_CHARS && s.len() <= SUFFIX_CHARS);
        assert!(p.ends_with("line 1999\n") && s.starts_with("line 0\n"));
        let m = messages("rust", "a.rs", "fn main() {\n    ", "\n}");
        assert!(
            m[1]["content"]
                .as_str()
                .unwrap()
                .contains("fn main() {\n    <|cursor|>\n}")
        );
        assert!(
            language_enabled("", "zig")
                && language_enabled("rust, nim", "nim")
                && !language_enabled("rust", "zig")
        );
    }
}
