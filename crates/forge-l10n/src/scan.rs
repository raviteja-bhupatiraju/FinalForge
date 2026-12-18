//! Finds the user-visible English strings in the IDE's sources, so that the
//! `.pot` template and the "missing translations" report cover dialogs and
//! messages that are not on screen when the tool runs.
//!
//! It is a scanner, not a parser: it looks for calls of the functions that
//! take a caption, hint, title or message (a table of function name and
//! argument positions, [`CALLS`]) and keeps the arguments that are plain
//! string literals (`"Run"`, `"Run".into()`, `"Run".to_string()`).  Strings
//! built with `format!` are not found (they need `l10n::tr_args`); that is
//! the extraction's honest limit.

use std::collections::BTreeMap;
use std::path::Path;

/// (function name, whether a method call (`.name(`) or a path/free
/// function, argument positions that are user-visible text).
pub const CALLS: &[(&str, Call, &[usize])] = &[
    ("l10n::tr_args", Call::Path, &[0]),
    ("CommandSpec::new", Call::Path, &[1]),
    ("context", Call::Method, &[0]),
    ("menu", Call::Method, &[0]),
    ("tool", Call::Method, &[1]),
    ("tool", Call::Path, &[2, 4]),
    ("set_caption", Call::Method, &[0]),
    ("set_hint", Call::Method, &[0]),
    ("set_status", Call::Method, &[1]),
    ("set_label", Call::Method, &[0]),
    ("add_message", Call::Method, &[1]),
    ("quick_pick_dialog", Call::Path, &[1, 2]),
    ("group", Call::Method, &[1]),
    ("check", Call::Method, &[1]),
    ("edit", Call::Method, &[1]),
    ("edit_beside", Call::Method, &[1]),
    ("combo", Call::Method, &[1]),
    ("info", Call::Method, &[1]),
    ("read_only", Call::Method, &[1]),
    ("note", Call::Method, &[1]),
    ("text", Call::Method, &[1]),
    ("path", Call::Method, &[1]),
    ("button_beside", Call::Method, &[1]),
    ("message_box", Call::Path, &[1]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Method,
    Path,
}

/// A string found: where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub text: String,
    pub file: String,
    pub line: usize,
}

/// Splits the arguments of the call whose `(` is at `open` in `src`
/// (bytes), at top-level commas.  Returns the argument texts and the index
/// after the closing `)`.
fn split_args(src: &str, open: usize) -> Option<(Vec<&str>, usize)> {
    let b = src.as_bytes();
    let mut depth = 0i32;
    let mut args = Vec::new();
    let mut start = open + 1;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'\'' => {
                // A char literal ('x', '\n', '"'), not a lifetime.
                if b.get(i + 2) == Some(&b'\'') {
                    i += 2;
                } else if b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'') {
                    i += 3;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    args.push(&src[start..i]);
                    return Some((args, i + 1));
                }
            }
            b',' if depth == 1 => {
                args.push(&src[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The text of `arg` when it is one string literal (with `.into()`,
/// `.to_string()`, `.to_owned()` or `String::from(..)` around it).
pub fn literal(arg: &str) -> Option<String> {
    let mut a = arg.trim();
    for suffix in [".into()", ".to_string()", ".to_owned()", ".to_string"] {
        if let Some(x) = a.strip_suffix(suffix) {
            a = x.trim();
        }
    }
    if let Some(x) = a
        .strip_prefix("String::from(")
        .and_then(|x| x.strip_suffix(')'))
    {
        a = x.trim();
    }
    if let Some(x) = a.strip_prefix('&') {
        a = x.trim();
    }
    let inner = a.strip_prefix('"')?.strip_suffix('"')?;
    // One literal only: no unescaped quote inside.
    let mut out = String::new();
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return None,
            '\\' => match it.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '\n' => {
                    // A line continuation swallows the next line's indentation.
                    let rest: String = it.clone().skip_while(|c| c.is_whitespace()).collect();
                    out.push_str(&rest);
                    return Some(out).filter(|s| translatable(s));
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    Some(out).filter(|s| translatable(s))
}

/// Whether a string reads as UI text (has a letter, is not an identifier
/// like `play`, not a path, not a bare key name).
pub fn translatable(s: &str) -> bool {
    let t = s.trim();
    t.chars().any(char::is_alphabetic)
        && t != "-"
        && !t.contains("::")
        && !t.starts_with('/')
        && !t.contains(".rs")
        && (t.contains(' ') || t.chars().next().is_some_and(char::is_uppercase) || t.contains('&'))
}

/// The strings in `text` (the source of `file`).
pub fn from_source(text: &str, file: &str) -> Vec<Found> {
    let mut out = Vec::new();
    // The IDE's menu table: `("&File/Data&base", "&Save", "Ctrl+S", IdeCommand::Save),`.
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let t = line.trim_start();
        if t.starts_with("(\"")
            && t.contains("IdeCommand::")
            && let Some((args, _)) = split_args(t, 0)
        {
            let n = index + 1;
            for (i, a) in args.iter().take(2).enumerate() {
                if let Some(s) = literal(a) {
                    let parts: Vec<String> = if i == 0 {
                        s.split('/').map(str::to_string).collect()
                    } else {
                        vec![s]
                    };
                    out.extend(
                        parts
                            .into_iter()
                            .filter(|p| translatable(p))
                            .map(|text| Found {
                                text,
                                file: file.to_string(),
                                line: n,
                            }),
                    );
                }
            }
        }
    }
    // Where each line starts: a call's line by binary search, not by counting from the top.
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    for (name, kind, positions) in CALLS {
        let pat = match kind {
            Call::Method => format!(".{name}("),
            Call::Path => format!("{name}("),
        };
        let mut from = 0;
        while let Some(rel) = text[from..].find(&pat) {
            let at = from + rel;
            from = at + pat.len();
            let open = at + pat.len() - 1;
            // A free-function name must not be the tail of a longer one (`add_tool(`, `.tool(`).
            if *kind == Call::Path {
                let before = text[..at].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                    continue;
                }
                // Paths: `iconbar::tool(` is fine, `x::tool(` is too.
            }
            if *kind == Call::Path && text[..at].ends_with('.') {
                continue;
            }
            let Some((args, _)) = split_args(text, open) else {
                continue;
            };
            for p in *positions {
                if let Some(s) = args.get(*p).and_then(|a| literal(a)) {
                    let line = line_starts.partition_point(|&s| s <= at);
                    // A menu path is its levels.
                    let parts: Vec<String> = if *name == "menu" {
                        s.split('/').map(str::to_string).collect()
                    } else {
                        vec![s]
                    };
                    out.extend(
                        parts
                            .into_iter()
                            .filter(|p| translatable(p))
                            .map(|text| Found {
                                text,
                                file: file.to_string(),
                                line,
                            }),
                    );
                }
            }
        }
    }
    out
}

/// Every `.rs` file under `dir`.
pub fn from_dir(dir: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs")
                && let Ok(text) = std::fs::read_to_string(&p)
            {
                let rel = p
                    .strip_prefix(dir)
                    .unwrap_or(&p)
                    .display()
                    .to_string()
                    .replace('\\', "/");
                out.extend(from_source(&text, &rel));
            }
        }
    }
    out
}

/// Strings with where they are used, sorted.
pub fn index(found: Vec<Found>) -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in found {
        m.entry(f.text)
            .or_default()
            .push(format!("{}:{}", f.file, f.line));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_literals_in_known_calls() {
        let src = r#"
fn f() {
    let a = CommandSpec::new(DEBUG_STEP, "Step &Over").menu("&Debug");
    iconbar::tool("run", "play", "Run", "Ctrl+Alt+Enter", "Run the statement at the caret").cmd(RUN);
    page.check(app, "Word wrap (Alt+Z)", false);
    ide.set_status(app, "Saved.".to_string());
    ide.set_status(app, format!("{n} done"));
    x.set_hint("a, b (c)");
    ("&File/Data&base", "&Connect to Database...", "", IdeCommand::ConnectToDatabase),
    let spec = CommandSpec::new(X, "Theme").menu("&View/T&heme");
    let y = add_tool("not", "this one", "Nor this");
}
"#;
        let found = from_source(src, "x.rs");
        let texts: Vec<&str> = found.iter().map(|f| f.text.as_str()).collect();
        assert!(texts.contains(&"Step &Over"), "{texts:?}");
        assert!(
            texts.contains(&"Run") && texts.contains(&"Run the statement at the caret"),
            "{texts:?}"
        );
        assert!(
            !texts.contains(&"Ctrl+Alt+Enter") && !texts.contains(&"play"),
            "keys and icon names are not text: {texts:?}"
        );
        assert!(
            texts.contains(&"Word wrap (Alt+Z)")
                && texts.contains(&"Saved.")
                && texts.contains(&"a, b (c)"),
            "{texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("done") || t.contains("Nor this")),
            "{texts:?}"
        );
        assert!(
            texts.contains(&"Data&base")
                && texts.contains(&"&Connect to Database...")
                && texts.contains(&"T&heme")
                && texts.contains(&"&View"),
            "{texts:?}"
        );
        let run = found.iter().find(|f| f.text == "Run").unwrap();
        assert_eq!(run.line, 4);
    }

    #[test]
    fn parameterized_translation_extracts_only_the_template() {
        let src = r#"ide.set_status(app, l10n::tr_args("UI size {n}%.", &[("n", value)]));
other::tr("Unrelated message");"#;
        let found = from_source(src, "access.rs");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "UI size {n}%.");
        assert_eq!(found[0].line, 1);
    }

    #[test]
    fn literals_only() {
        assert_eq!(
            literal(r#" "Hello, world".into() "#).as_deref(),
            Some("Hello, world")
        );
        assert_eq!(
            literal(r#"String::from("Open File")"#).as_deref(),
            Some("Open File")
        );
        assert_eq!(literal(r#""a" + b"#), None);
        assert_eq!(literal("name"), None);
        assert_eq!(
            literal(r#""play""#),
            None,
            "an icon name, one lowercase word"
        );
    }
}
