//! Code blocks highlighted at build time, with the IDE editor's own
//! highlighters (CCL's tree-sitter grammars and queries, its `.rfm`
//! highlighter) and colors (its Light+ and Dark+ themes): static
//! `<span class="hl-...">` runs and a generated style sheet, so the pages
//! need no script.

use std::fmt::Write;
use std::sync::OnceLock;

use ccl::extra::{
    CodeLanguage, EditorTheme, Highlighter, RfmHighlighter, TokenKind, layout_markdown,
};
use ccl::types::Color;

use crate::markdown::escape;

/// How a fence's language is highlighted.
enum Lang {
    TreeSitter(String),
    Rfm,
    Plain,
}

/// The highlighter for a fence's info string (`rust`, `toml`, `rfm`...).
/// Pascal that is a form file (`object Form1: Form`) is a form file.
fn lang_of(tag: &str, code: &str) -> Lang {
    let tag = tag
        .trim()
        .split(|c: char| c.is_whitespace() || c == ',' || c == '{')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(tag.as_str(), "" | "text" | "txt" | "plain" | "plaintext") {
        return Lang::Plain;
    }
    let language = CodeLanguage::from_tag(&tag);
    let first = code
        .trim_start()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let form = matches!(first.as_str(), "object" | "inherited" | "inline");
    match language {
        CodeLanguage::Rfm => Lang::Rfm,
        CodeLanguage::Pascal if form => Lang::Rfm,
        CodeLanguage::None => Lang::Plain,
        _ => Lang::TreeSitter(tag),
    }
}

/// The kind of every character, by line (`None` when the highlighter
/// cannot be used, or does not give back the text it was given).
fn kinds(lang: &Lang, code: &str) -> Option<Vec<Vec<TokenKind>>> {
    let lines: Vec<&str> = code.split('\n').collect();
    match lang {
        Lang::Plain => None,
        Lang::Rfm => {
            let mut state = 0;
            let mut out = Vec::with_capacity(lines.len());
            for l in &lines {
                let (tokens, next) = RfmHighlighter.highlight_line(l, state);
                state = next;
                let mut k = vec![TokenKind::Text; l.chars().count()];
                for t in tokens {
                    for c in k.iter_mut().take(t.end).skip(t.start) {
                        *c = t.kind;
                    }
                }
                out.push(k);
            }
            Some(out)
        }
        Lang::TreeSitter(tag) => {
            // The hover popups' Markdown layout highlights a fenced block
            // in its language; as wide as the block, nothing wraps.
            let fence = "`".repeat(3.max(longest_run(code, '`') + 1));
            let md = format!("{fence}{tag}\n{code}\n{fence}\n");
            let laid: Vec<_> = layout_markdown(&md, 1 << 20)
                .into_iter()
                .filter(|l| l.code_block)
                .collect();
            if laid.len() != lines.len() {
                return None;
            }
            let mut out = Vec::with_capacity(lines.len());
            for (l, src) in laid.iter().zip(&lines) {
                if l.text() != *src {
                    return None;
                }
                let mut k = Vec::with_capacity(src.len());
                for r in &l.runs {
                    let kind = r.style.kind.unwrap_or(TokenKind::Text);
                    k.extend(std::iter::repeat_n(kind, r.text.chars().count()));
                }
                out.push(k);
            }
            // A grammar that knows nothing of the text leaves it plain.
            if out.iter().all(|l| l.iter().all(|k| *k == TokenKind::Text)) {
                None
            } else {
                Some(out)
            }
        }
    }
}

fn longest_run(s: &str, c: char) -> usize {
    let (mut best, mut n) = (0, 0);
    for ch in s.chars() {
        n = if ch == c { n + 1 } else { 0 };
        best = best.max(n);
    }
    best
}

/// The class of a kind's spans (`hl-keyword`), or `None` for a kind drawn
/// in the text color in both themes.
fn class_of(kind: TokenKind) -> Option<String> {
    static THEMES: OnceLock<(EditorTheme, EditorTheme)> = OnceLock::new();
    let (light, dark) = THEMES.get_or_init(|| (EditorTheme::light(), EditorTheme::dark()));
    let plain = |t: &EditorTheme| {
        let s = t.token_style(kind);
        s.color == t.foreground && !s.bold && !s.italic
    };
    if kind == TokenKind::Text || (plain(light) && plain(dark)) {
        return None;
    }
    let name = format!("{kind:?}");
    let mut class = String::from("hl-");
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            class.push('-');
        }
        class.push(c.to_ascii_lowercase());
    }
    Some(class)
}

/// A code block: `<pre><code class="language-x">`, highlighted when its
/// language has a highlighter (plain otherwise).
pub fn code_block(tag: &str, code: &str) -> String {
    let code = code.strip_suffix('\n').unwrap_or(code);
    let lang = lang_of(tag, code);
    let class = if tag.trim().is_empty() {
        String::new()
    } else {
        format!(" class=\"language-{}\"", escape(tag.trim()))
    };
    let mut out = format!("<pre><code{class}>");
    match kinds(&lang, code) {
        None => out.push_str(&escape(code)),
        Some(kinds) => {
            let classes: Vec<Option<String>> =
                TokenKind::ALL.iter().map(|k| class_of(*k)).collect();
            for (i, line) in code.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                let chars: Vec<char> = line.chars().collect();
                // Spaces between two pieces of one kind (a comment's words)
                // take its class, so the run is one span; others are plain.
                let mut cls: Vec<&Option<String>> =
                    kinds[i].iter().map(|k| &classes[*k as usize]).collect();
                let mut j = 0;
                while j < chars.len() {
                    if chars[j] != ' ' {
                        j += 1;
                        continue;
                    }
                    let end = chars[j..]
                        .iter()
                        .position(|c| *c != ' ')
                        .map_or(chars.len(), |p| j + p);
                    let joined = j > 0 && end < chars.len() && cls[j - 1] == cls[end];
                    let class = if joined { cls[end] } else { &None };
                    for c in &mut cls[j..end] {
                        *c = class;
                    }
                    j = end;
                }
                let mut j = 0;
                while j < chars.len() {
                    let class = cls[j];
                    let mut e = j + 1;
                    while e < chars.len() && cls[e] == class {
                        e += 1;
                    }
                    let text: String = chars[j..e].iter().collect();
                    match class {
                        Some(c) => {
                            let _ = write!(out, "<span class=\"{c}\">{}</span>", escape(&text));
                        }
                        None => out.push_str(&escape(&text)),
                    }
                    j = e;
                }
            }
        }
    }
    out.push_str("</code></pre>\n");
    out
}

fn hex(c: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::System(_) => "inherit".into(),
    }
}

/// The token rules for `theme`, each selector prefixed with `scope`.
fn rules(theme: &EditorTheme, scope: &str, indent: &str) -> String {
    let mut css = String::new();
    for kind in TokenKind::ALL {
        let Some(class) = class_of(kind) else {
            continue;
        };
        let s = theme.token_style(kind);
        let color = if s.color == theme.foreground {
            "inherit".to_string()
        } else {
            hex(s.color)
        };
        let _ = write!(css, "{indent}{scope}.{class} {{ color: {color};");
        css.push_str(if s.bold {
            " font-weight: bold;"
        } else {
            " font-weight: normal;"
        });
        css.push_str(if s.italic {
            " font-style: italic;"
        } else {
            " font-style: normal;"
        });
        css.push_str(" }\n");
    }
    css
}

/// The web help's token colors: Light+, and Dark+ in the dark theme
/// (the system's, or the one picked with the theme button).
pub fn web_css() -> String {
    let mut css = String::from(
        "\n/* ---- code highlighting (generated: the IDE editor's Light+ and Dark+) ---- */\n",
    );
    css.push_str(&rules(&EditorTheme::light(), "", ""));
    css.push_str("@media (prefers-color-scheme: dark) {\n");
    css.push_str(&rules(
        &EditorTheme::dark(),
        ":root:not([data-theme=\"light\"]) ",
        "  ",
    ));
    css.push_str("}\n");
    css.push_str(&rules(
        &EditorTheme::dark(),
        ":root[data-theme=\"dark\"] ",
        "",
    ));
    css
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_rust_and_keeps_the_text() {
        let h = code_block("rust", "fn main() {\n    let s = \"a<b\"; // hi\n}\n");
        assert!(h.starts_with("<pre><code class=\"language-rust\">"), "{h}");
        assert!(h.contains("<span class=\"hl-keyword\">fn</span>"), "{h}");
        assert!(h.contains("hl-string\">&quot;a&lt;b&quot;</span>"), "{h}");
        assert!(h.contains("hl-comment\">// hi</span>"), "{h}");
        let (text, _) = crate::markdown::text_of(&h);
        assert!(text.contains("let s = \"a<b\"; // hi"), "{text}");
    }

    #[test]
    fn form_files_and_plain_blocks() {
        let h = code_block("pascal", "object Form1: Form\n  Caption = 'Hello'\nend");
        assert!(
            h.contains("<span class=\"hl-keyword\">object</span>"),
            "{h}"
        );
        assert!(h.contains("hl-string\">'Hello'</span>"), "{h}");
        let t = code_block("text", "a -> b");
        assert_eq!(
            t,
            "<pre><code class=\"language-text\">a -&gt; b</code></pre>\n"
        );
        assert!(code_block("toml", "[package]\nname = \"x\"").contains("hl-string"));
    }

    #[test]
    fn css_for_both_themes() {
        assert!(web_css().contains(".hl-keyword { color: #0000ff;"));
        assert!(web_css().contains(":root[data-theme=\"dark\"] .hl-keyword"));
    }
}
