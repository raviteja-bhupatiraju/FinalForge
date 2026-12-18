//! Mentions in the chat box: `@path/to/file.rs` and `@symbol` attach a
//! file or a definition; `#selection`, `#file`, `#problems`, `#tests`
//! (the failing ones), `#diff` (uncommitted changes) and `#output` attach
//! what the IDE shows.  The symbols are found by a quick scan of the
//! project's sources (Rust, Nim, Zig, Python, C), no language server
//! needed.

use std::path::{Path, PathBuf};

/// The `#` mentions, with what each attaches (for the completion list and
/// the chat pane's help).
pub const HASH_MENTIONS: &[(&str, &str)] = &[
    ("#selection", "the text selected in the editor"),
    ("#file", "the active file"),
    (
        "#problems",
        "the errors and warnings of the Problems window",
    ),
    ("#tests", "the failing tests and their messages"),
    ("#diff", "the uncommitted changes (git diff)"),
    ("#output", "what the program printed last"),
];

/// A mention in a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mention {
    /// `@token`: a file when one has that path, else a symbol.
    At(String),
    /// `#selection` and the others (without the `#`).
    Hash(String),
}

/// The mentions of `text`, each once, in order.
pub fn parse(text: &str) -> Vec<Mention> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start_ok = i == 0
            || chars[i - 1].is_whitespace()
            || matches!(chars[i - 1], '(' | '[' | '"' | '\'' | ',');
        if (c == '@' || c == '#') && start_ok {
            let mut j = i + 1;
            while j < chars.len()
                && (chars[j].is_alphanumeric()
                    || matches!(chars[j], '_' | '/' | '\\' | '.' | '-' | ':'))
            {
                j += 1;
            }
            let mut tok: String = chars[i + 1..j].iter().collect();
            // A sentence's full stop is not part of it.
            while tok.ends_with(['.', ':', ',']) {
                tok.pop();
            }
            if !tok.is_empty() {
                let m = if c == '@' {
                    Some(Mention::At(tok))
                } else {
                    let t = tok.to_ascii_lowercase();
                    HASH_MENTIONS
                        .iter()
                        .any(|(h, _)| h[1..] == t)
                        .then_some(Mention::Hash(t))
                };
                if let Some(m) = m
                    && !out.contains(&m)
                {
                    out.push(m);
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// A definition found in the sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// `fn`, `struct`, `enum`, `trait`, `type`, `proc`, `class`, `const`...
    pub kind: String,
    pub path: PathBuf,
    /// 0-based.
    pub line: usize,
}

/// The definitions on one line of a source file.
fn definition(line: &str, ext: &str) -> Option<(String, String)> {
    let mut t = line.trim_start();
    // `pub(crate)` and the like.
    if let Some(rest) = t.strip_prefix("pub(")
        && let Some(close) = rest.find(')')
    {
        t = &rest[close + 1..];
    }
    let words: Vec<&str> = t
        .split(|c: char| {
            c.is_whitespace()
                || c == '('
                || c == '<'
                || c == '{'
                || c == ':'
                || c == '*'
                || c == '='
                || c == '['
        })
        .filter(|w| !w.is_empty())
        .collect();
    let skip = |w: &&&str| {
        matches!(
            **w,
            "pub"
                | "pub(crate)"
                | "pub(super)"
                | "async"
                | "unsafe"
                | "const"
                | "extern"
                | "export"
                | "inline"
                | "def"
                | "static"
        )
    };
    let kinds: &[&str] = match ext {
        "rs" => &[
            "fn",
            "struct",
            "enum",
            "trait",
            "type",
            "mod",
            "macro_rules!",
            "union",
        ],
        "nim" | "nims" => &[
            "proc",
            "func",
            "method",
            "iterator",
            "template",
            "macro",
            "type",
            "converter",
        ],
        "zig" => &["fn"],
        "py" => &["def", "class"],
        "c" | "h" | "cpp" | "hpp" => &["struct", "enum", "typedef"],
        _ => return None,
    };
    // `def` (Python) is a kind and a skippable word: Python first.
    if ext == "py" {
        let mut it = words.iter().skip_while(|w| **w == "async");
        let k = *it.next()?;
        if k == "def" || k == "class" {
            return Some((
                k.to_string(),
                it.next()?.trim_end_matches(['(', ':']).to_string(),
            ));
        }
        return None;
    }
    let mut it = words.iter().skip_while(skip);
    let kind = *it.next()?;
    if !kinds.contains(&kind) {
        // Zig: `pub const Name = struct`.
        if ext == "zig" && (t.contains("= struct") || t.contains("= enum") || t.contains("= union"))
        {
            let after = t.split("const ").nth(1)?;
            let name: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            return (!name.is_empty()).then(|| ("type".to_string(), name));
        }
        return None;
    }
    let raw = *it.next()?;
    let name: String = raw
        .trim_start_matches('`')
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then(|| (kind.trim_end_matches('!').to_string(), name))
}

/// The definitions in `files` (at most `max`).
pub fn scan_symbols(files: &[PathBuf], max: usize) -> Vec<Symbol> {
    let mut out = Vec::new();
    for f in files {
        let ext = f
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "rs" | "nim" | "nims" | "zig" | "py" | "c" | "h" | "cpp" | "hpp"
        ) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (i, l) in text.lines().enumerate() {
            if let Some((kind, name)) = definition(l, &ext) {
                out.push(Symbol {
                    name,
                    kind,
                    path: f.clone(),
                    line: i,
                });
                if out.len() >= max {
                    return out;
                }
            }
        }
    }
    out
}

/// The definition at `line` of `text`: up to the end of its block (braces
/// balanced, or the indentation back to its own for Nim and Python), at
/// most `max_lines` lines.
pub fn snippet(text: &str, line: usize, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let Some(first) = lines.get(line) else {
        return String::new();
    };
    let indent = first.len() - first.trim_start().len();
    let braces = first.contains('{')
        || lines
            .get(line + 1)
            .is_some_and(|l| l.trim_start().starts_with('{'));
    let mut depth: i32 = 0;
    let mut seen_open = false;
    let mut end = line;
    for (k, l) in lines.iter().enumerate().skip(line).take(max_lines) {
        end = k;
        if braces || l.contains('{') {
            for c in l.chars() {
                match c {
                    '{' => {
                        depth += 1;
                        seen_open = true;
                    }
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            if seen_open && depth <= 0 {
                break;
            }
            // A declaration without a body (`fn f();`).
            if !seen_open && l.trim_end().ends_with(';') {
                break;
            }
        } else if k > line && !l.trim().is_empty() && l.len() - l.trim_start().len() <= indent {
            end = k - 1;
            break;
        }
    }
    lines[line..=end.max(line)].join("\n")
}

/// The innermost definition around `line` (0-based) of `text` (a file
/// with extension `ext`): its first line.  For "Generate tests for this
/// function".
pub fn enclosing_definition(text: &str, line: usize, ext: &str) -> Option<(usize, String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    for k in (0..=line.min(lines.len().saturating_sub(1))).rev() {
        if let Some((kind, name)) = definition(lines[k], ext)
            && matches!(
                kind.as_str(),
                "fn" | "proc" | "func" | "method" | "def" | "iterator"
            )
        {
            // Only if `line` is inside it.
            let body = snippet(text, k, 2000);
            if k + body.lines().count() > line {
                return Some((k, kind, name));
            }
        }
    }
    None
}

/// Whether `token` names a file of `root` (relative or absolute).
pub fn file_of(root: &Path, token: &str) -> Option<PathBuf> {
    let p = Path::new(token);
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    };
    if !full.is_file() {
        return None;
    }
    // Only files inside the project: `@../../.ssh/id_rsa`, an absolute path or a symlink that
    // leaves it must not put a secret file into a prompt that goes to a remote service.
    let (real, base) = (full.canonicalize().ok()?, root.canonicalize().ok()?);
    real.starts_with(&base).then_some(full)
}

/// What `@` offers for the project at `root`: (the row shown, the text
/// put in the chat box): its files (the first 3000), then its definitions
/// (the first 4000).  Reads the project: call it on a worker thread.
pub fn pick_list(root: &Path) -> Vec<(String, String)> {
    use crate::designer::workspace::{project_files, relative};
    let files = project_files(root);
    let mut v: Vec<(String, String)> = files
        .iter()
        .take(3000)
        .map(|f| {
            let rel = relative(root, f).replace('\\', "/");
            (rel.clone(), format!("@{rel}"))
        })
        .collect();
    for s in scan_symbols(&files, 4000) {
        let rel = relative(root, &s.path).replace('\\', "/");
        v.push((
            format!("{} {}    {rel}:{}", s.kind, s.name, s.line + 1),
            format!("@{}", s.name),
        ));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_name_only_files_inside_the_project() {
        let base = std::env::temp_dir().join(format!("ff_mention_{}", std::process::id()));
        let root = base.join("proj");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "x").unwrap();
        std::fs::write(base.join("secret.txt"), "s").unwrap();
        assert!(file_of(&root, "a.txt").is_some());
        assert!(file_of(&root, "../secret.txt").is_none());
        assert!(file_of(&root, base.join("secret.txt").to_str().unwrap()).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mentions_parse() {
        let m = parse(
            "Explain @src/main.rs and @Parser::new with #selection, #problems. Mail me@example.com #nope (@foo)",
        );
        assert_eq!(
            m,
            vec![
                Mention::At("src/main.rs".into()),
                Mention::At("Parser::new".into()),
                Mention::Hash("selection".into()),
                Mention::Hash("problems".into()),
                Mention::At("foo".into())
            ]
        );
    }

    #[test]
    fn symbols_are_found_and_cut_out() {
        let d = std::env::temp_dir().join(format!("rs_ai_syms_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let f = d.join("a.rs");
        let src = "use x;\n\npub struct Point {\n    x: i32,\n}\n\npub(crate) async fn area(r: f64) -> f64 {\n    let k = { 3.14 };\n    k * r * r\n}\nfn tail();\n";
        std::fs::write(&f, src).unwrap();
        let n = d.join("b.nim");
        std::fs::write(
            &n,
            "proc greet*(name: string) =\n  echo name\n  echo 2\n\nproc other() = discard\n",
        )
        .unwrap();
        let s = scan_symbols(&[f.clone(), n.clone()], 100);
        let names: Vec<(&str, &str)> = s
            .iter()
            .map(|s| (s.kind.as_str(), s.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("struct", "Point"),
                ("fn", "area"),
                ("fn", "tail"),
                ("proc", "greet"),
                ("proc", "other")
            ]
        );
        assert_eq!(
            snippet(src, 6, 100),
            "pub(crate) async fn area(r: f64) -> f64 {\n    let k = { 3.14 };\n    k * r * r\n}"
        );
        assert_eq!(snippet(src, 10, 100), "fn tail();");
        assert_eq!(
            snippet(&std::fs::read_to_string(&n).unwrap(), 0, 100),
            "proc greet*(name: string) =\n  echo name\n  echo 2\n"
        );
        assert_eq!(
            enclosing_definition(src, 8, "rs").map(|d| d.2),
            Some("area".to_string())
        );
        assert_eq!(enclosing_definition(src, 3, "rs"), None);
        assert_eq!(
            definition("pub const Point = struct {", "zig"),
            Some(("type".into(), "Point".into()))
        );
        assert_eq!(
            definition("    def run(self):", "py"),
            Some(("def".into(), "run".into()))
        );
        let list = pick_list(&d);
        assert!(
            list.contains(&("a.rs".to_string(), "@a.rs".to_string())),
            "{list:?}"
        );
        assert!(
            list.iter()
                .any(|(row, token)| row.starts_with("fn area    a.rs:7") && token == "@area"),
            "{list:?}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
