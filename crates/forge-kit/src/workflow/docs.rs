//! Documentation: where the docs of a symbol are (docs.rs for a crate's
//! item, the standard library's for `std`/`core`/`alloc`), and how each
//! language opens its own (`cargo doc --open`, `rustup doc`, `nim doc`,
//! `zig std`).

use std::path::Path;

use regex::Regex;

/// The crates of the standard library.
pub const STD_CRATES: &[&str] = &["std", "core", "alloc", "proc_macro", "test"];

/// The full path of `word` as the `use` declarations of `text` name it
/// (`Serialize` with `use serde::{Deserialize, Serialize};` is
/// `serde::Serialize`), or `word` when it is a path already
/// (`std::fs::read`).  `None` when nothing says where it comes from.
pub fn resolve_path(text: &str, word: &str) -> Option<String> {
    if word.contains("::") {
        return Some(word.trim_start_matches("::").to_string());
    }
    static USE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(?s)\buse\s+([^;]+);").unwrap());
    static AS: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\s+as\s+").unwrap());
    for c in USE.captures_iter(text) {
        let tree: String = AS.replace_all(&c[1], "@").split_whitespace().collect();
        for path in expand_use(&tree) {
            let (p, alias) = path
                .split_once('@')
                .map_or((path.as_str(), ""), |(p, a)| (p, a));
            let last = p.rsplit("::").next().unwrap_or(p);
            if last == word || alias == word {
                return Some(p.trim_start_matches("::").to_string());
            }
        }
    }
    None
}

/// The paths a `use` tree (spaces removed) brings in: `a::{b,c::{d,e}}`
/// is `a::b`, `a::c::d`, `a::c::e`.
pub fn expand_use(tree: &str) -> Vec<String> {
    let tree = tree.to_string();
    match tree.find('{') {
        None => {
            let t = tree
                .strip_suffix("::self")
                .unwrap_or(&tree)
                .trim_end_matches("::");
            if t.is_empty() || t == "self" {
                Vec::new()
            } else {
                vec![t.to_string()]
            }
        }
        Some(open) => {
            let prefix = &tree[..open];
            let inner = tree[open + 1..]
                .strip_suffix('}')
                .unwrap_or(&tree[open + 1..]);
            let mut parts = Vec::new();
            let (mut depth, mut start) = (0, 0);
            for (i, ch) in inner.char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    ',' if depth == 0 => {
                        parts.push(&inner[start..i]);
                        start = i + 1;
                    }
                    _ => {}
                }
            }
            parts.push(&inner[start..]);
            parts
                .into_iter()
                .filter(|p| !p.is_empty())
                .flat_map(|p| expand_use(&format!("{prefix}{p}")))
                .collect()
        }
    }
}

/// The web page of item `path` (`serde::Serialize`, `std::fs::read`):
/// the standard library's docs, else docs.rs (its search, which finds the
/// item whatever its kind).  `None` for a path of the project itself
/// (`crate::`, `self::`, `super::`).
pub fn web_url(path: &str) -> Option<String> {
    let mut segs: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
    let first = *segs.first()?;
    if matches!(first, "crate" | "self" | "super" | "Self") {
        return None;
    }
    let item = segs.pop()?;
    if STD_CRATES.contains(&first) {
        return Some(format!(
            "https://doc.rust-lang.org/{first}/?search={}",
            if segs.len() > 1 {
                path.to_string()
            } else {
                item.to_string()
            }
        ));
    }
    if segs.is_empty() {
        // A crate itself.
        return Some(format!("https://docs.rs/{item}"));
    }
    Some(format!(
        "https://docs.rs/{first}/latest/{first}/?search={item}"
    ))
}

/// A word with no path: the standard library's search.
pub fn std_search_url(word: &str) -> String {
    format!("https://doc.rust-lang.org/std/?search={word}")
}

/// The documentation index of a Nim symbol and of Zig's standard library.
pub fn nim_url(word: &str) -> String {
    format!("https://nim-lang.org/docs/theindex.html#{word}")
}

pub fn zig_std_url() -> &'static str {
    "https://ziglang.org/documentation/master/std/"
}

// ---- Nim and Zig symbols: from the language server's definition -------------------------

/// The place of the first definition in an LSP `textDocument/definition`
/// answer (a `Location`, a list of them, or `LocationLink`s): the file
/// and the 0-based line.
pub fn definition_of(answer: &serde_json::Value) -> Option<(std::path::PathBuf, usize)> {
    let first = match answer {
        serde_json::Value::Array(a) => a.first()?,
        v => v,
    };
    let uri = first
        .get("uri")
        .or_else(|| first.get("targetUri"))?
        .as_str()?;
    let range = first
        .get("range")
        .or_else(|| first.get("targetSelectionRange"))
        .or_else(|| first.get("targetRange"));
    let line = range
        .and_then(|r| r.pointer("/start/line"))
        .and_then(|l| l.as_u64())
        .unwrap_or(0) as usize;
    let path = crate::lsp::uri_to_path(&uri.parse::<lsp_types::Uri>().ok()?)?;
    Some((path, line))
}

/// Percent-encodes a URL fragment as Nim's and Zig's docs link them
/// (`split,string,set[char],int` → `split%2Cstring%2Cset%5Bchar%5D%2Cint`).
pub fn fragment(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// The page of the Nim standard library module a file is (`.../lib/pure/strutils.nim`
/// → `strutils`, `.../lib/pure/collections/tables.nim` → `tables`; the
/// files `system` includes → `system`); `None` outside Nim's `lib`.
pub fn nim_std_module(path: &Path) -> Option<String> {
    let comps: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    const AREAS: &[&str] = &[
        "pure",
        "core",
        "std",
        "system",
        "impure",
        "posix",
        "windows",
        "js",
        "packages",
        "deprecated",
        "wrappers",
        "experimental",
    ];
    let i = (0..comps.len().saturating_sub(1)).rev().find(|&i| {
        comps[i] == "lib"
            && (AREAS.contains(&comps[i + 1].as_str()) || comps[i + 1] == "system.nim")
    })?;
    let stem = Path::new(comps.last()?)
        .file_stem()?
        .to_string_lossy()
        .into_owned();
    if !comps.last()?.ends_with(".nim") {
        return None;
    }
    Some(
        if comps[i + 1] == "system" || comps[i + 1] == "system.nim" {
            "system".into()
        } else {
            stem
        },
    )
}

/// The anchor Nim's documentation gives the declaration at `line` of
/// `text` (as `nim doc` makes them): `split,string,char,int` for a routine
/// (its parameters' types without `var`, a parameter whose type is
/// inferred from its default left out), `tokenize.i,string,set[char]`
/// for an iterator (`.t` a template, `.m` a macro), `_2`, `_3`... after
/// a signature met before in the module, `name` for a type or a
/// constant.  `None` when the line declares nothing.
pub fn nim_anchor(text: &str, line: usize) -> Option<String> {
    let (base, routine) = nim_anchor_base(text, line)?;
    if !routine {
        return Some(base);
    }
    // The same signature earlier in the module (`var Table` and `Table`
    // overloads look alike).
    let earlier = text
        .lines()
        .take(line)
        .enumerate()
        .filter(|(_, l)| {
            NIM_ROUTINES
                .iter()
                .any(|(k, _)| l.trim_start().starts_with(k))
        })
        .filter(|(i, _)| nim_anchor_base(text, *i).is_some_and(|(a, r)| r && a == base))
        .count();
    Some(if earlier == 0 {
        base
    } else {
        format!("{base}_{}", earlier + 1)
    })
}

/// Nim's routine keywords and the suffix their anchors get.
const NIM_ROUTINES: &[(&str, &str)] = &[
    ("proc", ""),
    ("func", ""),
    ("iterator", ".i"),
    ("template", ".t"),
    ("macro", ".m"),
    ("method", ""),
    ("converter", ""),
];

/// [`nim_anchor`] without the overload number, and whether it is a routine's.
fn nim_anchor_base(text: &str, line: usize) -> Option<(String, bool)> {
    let rest: String = text
        .lines()
        .skip(line)
        .take(12)
        .map(|l| l.split(" #").next().unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n");
    let t = rest.trim_start();
    let routine = NIM_ROUTINES
        .iter()
        .find(|(k, _)| t.starts_with(k) && t[k.len()..].starts_with([' ', '`']));
    let ident = |s: &str| -> (String, usize) {
        let s2 = s.trim_start();
        let skipped = s.len() - s2.len();
        if let Some(r) = s2.strip_prefix('`') {
            let end = r.find('`').unwrap_or(r.len());
            return (r[..end].to_string(), skipped + end + 2);
        }
        let n: String = s2
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let len = n.len();
        (n, skipped + len)
    };
    let Some((kw, suffix)) = routine else {
        // `Name* = object`, `Name* {.pure.} = enum`, `const Name* = ...`.
        let t = t
            .strip_prefix("const ")
            .or_else(|| t.strip_prefix("let "))
            .or_else(|| t.strip_prefix("var "))
            .or_else(|| t.strip_prefix("type "))
            .unwrap_or(t);
        let (name, _) = ident(t);
        return (!name.is_empty()).then_some((name, false));
    };
    let after = &t[kw.len()..];
    let (name, used) = ident(after);
    if name.is_empty() {
        return None;
    }
    let name = format!("{name}{suffix}");
    let mut s = after[used..]
        .trim_start()
        .trim_start_matches('*')
        .trim_start();
    // Generic parameters.
    if s.starts_with('[') {
        let mut depth = 0;
        let end = s.char_indices().find(|&(_, c)| {
            match c {
                '[' => depth += 1,
                ']' => depth -= 1,
                _ => {}
            }
            depth == 0
        })?;
        s = s[end.0 + 1..].trim_start();
    }
    let Some(params) = s.strip_prefix('(') else {
        return Some((name, true));
    };
    let mut depth = 0i32;
    let mut end = None;
    for (i, c) in params.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => {
                end = Some(i);
                break;
            }
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    let types = nim_param_types(&params[..end?]);
    Some((
        if types.is_empty() {
            name
        } else {
            format!("{name},{}", types.join(","))
        },
        true,
    ))
}

/// The types of a parameter list as Nim's anchors write them (`a, b:
/// int` gives two; a literal default gives its type, `sep = ' '` a
/// `char`; a default of another kind, `leading = true`, nothing).
fn nim_param_types(params: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut depth, mut cur, mut quoted, mut escaped) = (0i32, String::new(), None::<char>, false);
    for c in params.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted.is_some() => escaped = true,
            '\'' | '"' if quoted.is_none() => quoted = Some(c),
            c if quoted == Some(c) => quoted = None,
            _ if quoted.is_some() => {}
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ';' | ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    let mut types = Vec::new();
    let mut pending = 0;
    for p in parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        // Without its default value.
        let mut depth = 0i32;
        let eq = p.char_indices().find(|&(_, c)| {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            c == '=' && depth == 0
        });
        let (decl, default) = eq.map_or((p, ""), |(i, _)| (&p[..i], p[i + 1..].trim()));
        let ty = match decl.split_once(':') {
            Some((_, ty)) => nim_anchor_type(ty.trim().strip_prefix("var ").unwrap_or(ty.trim())),
            None if default.is_empty() => {
                pending += 1;
                continue;
            }
            None => {
                // The type of a literal default.
                let d = default.trim_start_matches('-');
                let lit = if default.starts_with('\'') {
                    "char"
                } else if default.starts_with('"') {
                    "string"
                } else if d.starts_with(|c: char| c.is_ascii_digit()) {
                    if d.contains('.') { "float" } else { "int" }
                } else {
                    ""
                };
                if lit.is_empty() {
                    pending = 0;
                    continue;
                }
                lit.to_string()
            }
        };
        for _ in 0..=pending {
            types.push(ty.clone());
        }
        pending = 0;
    }
    types
}

/// A parameter type as Nim's anchors write it: no spaces, tuples
/// (`(A, B)`) and quoted operators left out, a type class (`A | B`)
/// empty, a procedure type its parameters' types (`proc (x: B): C` →
/// `proc(B)`).
fn nim_anchor_type(ty: &str) -> String {
    let t = ty.trim();
    if let Some(rest) = t
        .strip_prefix("proc")
        .filter(|r| r.trim_start().starts_with('('))
    {
        let rest = rest.trim_start();
        let mut depth = 0;
        let close = rest.char_indices().find(|&(_, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        if let Some((i, _)) = close {
            return format!("proc({})", nim_param_types(&rest[1..i]).join(","));
        }
    }
    let (mut out, mut depth, mut quoted) = (String::new(), 0, false);
    let mut top_union = false;
    for c in t.chars() {
        match c {
            '`' => quoted = !quoted,
            _ if quoted => {}
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth > 0 => {}
            '|' => top_union = !out.contains('['),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    if top_union { String::new() } else { out }
}

/// The web page of Nim module `module` at `anchor`.
pub fn nim_module_url(module: &str, anchor: Option<&str>) -> String {
    match anchor {
        Some(a) => format!("https://nim-lang.org/docs/{module}.html#{}", fragment(a)),
        None => format!("https://nim-lang.org/docs/{module}.html"),
    }
}

/// The page of the standard library declaration at `line` of `file`
/// (whose text is `text`); `None` outside the standard library.
pub fn nim_std_symbol_url(file: &Path, text: &str, line: usize) -> Option<String> {
    let module = nim_std_module(file)?;
    Some(nim_module_url(&module, nim_anchor(text, line).as_deref()))
}

/// The page `nim doc --project` made for `file` under `htmldocs`
/// (`htmldocs/<stem>.html`, at any depth).
pub fn nim_project_doc(htmldocs: &Path, file: &Path) -> Option<std::path::PathBuf> {
    let want = format!("{}.html", file.file_stem()?.to_string_lossy());
    let mut stack = vec![htmldocs.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n.to_string_lossy() == want) {
                return Some(p);
            }
        }
    }
    None
}

/// The dotted name at `col` of a Zig line (`std.mem.eql` with the caret
/// anywhere in it; what follows the caret's word is left out).
pub fn dotted_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let is = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let col = col.min(chars.len());
    let mut s = col;
    while s > 0 && is(chars[s - 1]) {
        s -= 1;
    }
    let mut e = col;
    while e < chars.len() && (chars[e].is_alphanumeric() || chars[e] == '_') {
        e += 1;
    }
    let w: String = chars[s..e].iter().collect();
    let w = w.trim_matches('.').to_string();
    (!w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit())).then_some(w)
}

/// `dotted` with its first name resolved through the file's declarations
/// (`const mem = std.mem;` makes `mem.eql` `std.mem.eql`; `const std =
/// @import("std");`), when it leads into the standard library.
pub fn zig_std_path(text: &str, dotted: &str) -> Option<String> {
    let mut path = dotted.to_string();
    for _ in 0..8 {
        let (head, tail) = path
            .split_once('.')
            .map_or((path.clone(), String::new()), |(h, t)| {
                (h.to_string(), t.to_string())
            });
        if head == "std" {
            return Some(path);
        }
        let decl = Regex::new(&format!(
            r#"(?m)^\s*(?:pub\s+)?const\s+{}\s*(?::[^=]+)?=\s*([^;]+);"#,
            regex::escape(&head)
        ))
        .ok()?;
        let value: String = decl.captures(text)?[1]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let base = if value == "@import(\"std\")" {
            "std".to_string()
        } else if !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        {
            value
        } else {
            return None;
        };
        path = if tail.is_empty() {
            base
        } else {
            format!("{base}.{tail}")
        };
    }
    None
}

/// The standard library path of a file of Zig's `std` (`.../lib/std/mem/Allocator.zig`
/// → `std.mem.Allocator`, `.../std/std.zig` → `std`); `None` elsewhere.
pub fn zig_std_module(path: &Path) -> Option<String> {
    let comps: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    // `<zig>/lib/std/...` (the archives), `/usr/lib/zig/std/...` (Linux packages).
    let i = (1..comps.len().saturating_sub(1))
        .rev()
        .find(|&i| comps[i] == "std" && matches!(comps[i - 1].as_str(), "lib" | "zig"))?;
    let file = comps.last()?;
    let stem = file.strip_suffix(".zig")?;
    let mut segs: Vec<String> = vec!["std".into()];
    segs.extend(comps[i + 1..comps.len() - 1].iter().cloned());
    if !(segs.len() == 1 && stem == "std") {
        segs.push(stem.to_string());
    }
    Some(segs.join("."))
}

/// The qualified name of `word` declared in `file` of the standard
/// library (`std.mem` + `eql` → `std.mem.eql`; the file's own type
/// `Allocator` in `Allocator.zig` → `std.mem.Allocator`).
pub fn zig_qualified(file: &Path, word: &str) -> Option<String> {
    let module = zig_std_module(file)?;
    if module.rsplit('.').next() == Some(word) {
        return Some(module);
    }
    Some(format!("{module}.{word}"))
}

/// The documentation version of a `zig version` output: the release
/// (`0.17.0`), `master` for a development build.
pub fn zig_docs_version(version: &str) -> String {
    let v = version.trim();
    if v.is_empty()
        || v.contains('-')
        || v.contains('+')
        || !v.starts_with(|c: char| c.is_ascii_digit())
    {
        "master".into()
    } else {
        v.to_string()
    }
}

/// The page of `qualified` (`std.mem.Allocator`) in Zig's standard
/// library docs of `version`.
pub fn zig_symbol_url(version: &str, qualified: &str) -> String {
    format!("https://ziglang.org/documentation/{version}/std/#{qualified}")
}

/// Zig's standard library docs searching for `word`.
pub fn zig_search_url(version: &str, word: &str) -> String {
    format!(
        "https://ziglang.org/documentation/{version}/std/#?{}",
        fragment(word)
    )
}

/// The URL in a rust-analyzer `experimental/externalDocs` answer: a
/// string, or `{ "web": ..., "local": ... }` (the local file when it
/// exists).
pub fn external_docs_url(answer: &serde_json::Value) -> Option<String> {
    if let Some(s) = answer.as_str() {
        return Some(s.to_string());
    }
    let local = answer.get("local").and_then(|v| v.as_str()).filter(|u| {
        u.parse::<lsp_types::Uri>()
            .ok()
            .and_then(|u| crate::lsp::uri_to_path(&u))
            .is_some_and(|p| p.is_file())
    });
    local
        .or_else(|| answer.get("web").and_then(|v| v.as_str()))
        .map(str::to_string)
}

/// The word (with its `::` path) at `col` of `line`.
pub fn path_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let is = |c: char| c.is_alphanumeric() || c == '_' || c == ':';
    let col = col.min(chars.len());
    let mut s = col;
    while s > 0 && is(chars[s - 1]) {
        s -= 1;
    }
    let mut e = col;
    while e < chars.len() && (chars[e].is_alphanumeric() || chars[e] == '_') {
        e += 1;
    }
    let w: String = chars[s..e].iter().collect();
    let w = w.trim_matches(':').to_string();
    (!w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit())).then_some(w)
}

/// Whether `dir` has a `target/doc` built for crate `krate`.
pub fn local_crate_docs(dir: &Path, krate: &str) -> Option<std::path::PathBuf> {
    let p = dir
        .join("target")
        .join("doc")
        .join(krate.replace('-', "_"))
        .join("index.html");
    p.is_file().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_declarations_name_the_crate() {
        let text = "use std::collections::HashMap;\nuse serde::{Deserialize,\n    Serialize as Ser};\nuse tokio::{self, sync::{Mutex, mpsc}};\n";
        assert_eq!(
            resolve_path(text, "HashMap").unwrap(),
            "std::collections::HashMap"
        );
        assert_eq!(
            resolve_path(text, "Deserialize").unwrap(),
            "serde::Deserialize"
        );
        assert_eq!(resolve_path(text, "Ser").unwrap(), "serde::Serialize");
        assert_eq!(resolve_path(text, "Mutex").unwrap(), "tokio::sync::Mutex");
        assert_eq!(resolve_path(text, "tokio").unwrap(), "tokio");
        assert_eq!(
            resolve_path(text, "std::fs::read").unwrap(),
            "std::fs::read"
        );
        assert!(resolve_path(text, "Unknown").is_none());
        assert_eq!(
            expand_use("a::{b,c::{d,e}}"),
            ["a::b", "a::c::d", "a::c::e"]
        );
    }

    #[test]
    fn nim_symbols_get_their_anchor() {
        let lib = Path::new("/usr/lib/nim/lib");
        assert_eq!(
            nim_std_module(&lib.join("pure").join("strutils.nim")).as_deref(),
            Some("strutils")
        );
        assert_eq!(
            nim_std_module(&lib.join("pure").join("collections").join("tables.nim")).as_deref(),
            Some("tables")
        );
        assert_eq!(
            nim_std_module(&lib.join("system.nim")).as_deref(),
            Some("system")
        );
        assert_eq!(
            nim_std_module(&lib.join("system").join("iterators.nim")).as_deref(),
            Some("system")
        );
        assert_eq!(
            nim_std_module(&lib.join("std").join("paths.nim")).as_deref(),
            Some("paths")
        );
        assert_eq!(
            nim_std_module(Path::new("C:/nim-2.2.12/lib/pure/os.nim")).as_deref(),
            Some("os")
        );
        assert_eq!(
            nim_std_module(Path::new("/home/me/app/src/lib/thing.nim")),
            None
        );
        assert_eq!(
            nim_std_module(Path::new(
                "/home/me/.nimble/pkgs2/jester-0.6.0-abc/jester.nim"
            )),
            None
        );
        // The anchors of nim-lang.org/docs (checked against the pages).
        let src = "proc split*(s: string, sep: char, maxsplit: int = -1): seq[string] {.\n  rtl, extern: \"nsuSplitChar\".} =\n  discard\n";
        assert_eq!(nim_anchor(src, 0).as_deref(), Some("split,string,char,int"));
        assert_eq!(nim_anchor("proc split*(s: string, seps: set[char] = Whitespace,\n            maxsplit: int = -1): seq[string] =", 0).as_deref(), Some("split,string,set[char],int"));
        assert_eq!(
            nim_anchor(
                "  proc add*[T](x: var seq[T], y: sink T) {.magic: \"AppendSeqElem\".}",
                0
            )
            .as_deref(),
            Some("add,seq[T],sinkT")
        );
        assert_eq!(
            nim_anchor(
                "proc `[]=`*[A, B](t: TableRef[A, B], key: A, val: sink B) =",
                0
            )
            .as_deref(),
            Some("[]=,TableRef[A,B],A,sinkB")
        );
        assert_eq!(
            nim_anchor("proc getAppDir*(): string {.rtl.} =", 0).as_deref(),
            Some("getAppDir")
        );
        assert_eq!(
            nim_anchor(
                "proc toTable*[A, B](pairs: openArray[(A, B)]): Table[A, B] =",
                0
            )
            .as_deref(),
            Some("toTable,openArray[]")
        );
        assert_eq!(
            nim_anchor("iterator split*(s: string, sep = ' '): string =", 0).as_deref(),
            Some("split.i,string,char")
        );
        assert_eq!(nim_anchor("proc formatValue*(result: var string; value: DateTime | Time, specifier: string) =", 0).as_deref(), Some("formatValue,string,,string"));
        assert_eq!(
            nim_anchor(
                "func format*(formatstr: string, a: varargs[string, `$`]): string",
                0
            )
            .as_deref(),
            Some("format,string,varargs[string,]")
        );
        let twice = "template withValue*[A, B](t: var Table[A, B], key: A, value, body: untyped) =\n  discard\ntemplate withValue*[A, B](t: Table[A, B], key: A, value, body: untyped) =\n";
        assert_eq!(
            nim_anchor(twice, 0).as_deref(),
            Some("withValue.t,Table[A,B],A,untyped,untyped")
        );
        assert_eq!(
            nim_anchor(twice, 2).as_deref(),
            Some("withValue.t,Table[A,B],A,untyped,untyped_2")
        );
        assert_eq!(
            nim_anchor("proc cmp*(a, b: string): int", 0).as_deref(),
            Some("cmp,string,string")
        );
        assert_eq!(
            nim_anchor("x\n  SkipTable* = array[char, int]", 1).as_deref(),
            Some("SkipTable")
        );
        assert_eq!(
            nim_module_url("strutils", Some("split,string,set[char],int")),
            "https://nim-lang.org/docs/strutils.html#split%2Cstring%2Cset%5Bchar%5D%2Cint"
        );
        assert_eq!(
            nim_std_symbol_url(
                &lib.join("pure").join("os.nim"),
                "proc getAppDir*(): string =",
                0
            )
            .as_deref(),
            Some("https://nim-lang.org/docs/os.html#getAppDir")
        );
    }

    /// Every exported routine of real standard library modules against the
    /// anchors of their nim-lang.org pages: `NIM_DOCS_CHECK=<dir>` holds
    /// `<module>.nim` and `<module>.html` pairs.
    #[test]
    #[ignore = "needs the internet"]
    fn nim_anchors_match_the_published_pages() {
        let Some(dir) = std::env::var_os("NIM_DOCS_CHECK") else {
            return;
        };
        let (mut total, mut found) = (0, 0);
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "nim") {
                continue;
            }
            let Ok(html) = std::fs::read_to_string(p.with_extension("html")) else {
                continue;
            };
            let text = std::fs::read_to_string(&p).unwrap();
            for (i, l) in text.lines().enumerate() {
                let exported = ["proc ", "func ", "iterator ", "template ", "macro "]
                    .iter()
                    .any(|k| l.starts_with(k))
                    && l.split('(').next().is_some_and(|h| h.contains('*'));
                if !exported {
                    continue;
                }
                total += 1;
                let a = nim_anchor(&text, i).unwrap();
                let esc = a.replace('"', "&quot;");
                if html.contains(&format!("id=\"{esc}\"")) {
                    found += 1;
                } else {
                    println!("{}: {a}   <- {l}", p.display());
                }
            }
        }
        println!("{found} of {total} anchors found");
        assert!(total > 0 && found * 100 >= total * 90, "{found} of {total}");
    }

    #[test]
    fn zig_symbols_get_their_qualified_name() {
        assert_eq!(
            zig_std_module(Path::new("/usr/lib/zig/std/mem/Allocator.zig")).as_deref(),
            Some("std.mem.Allocator")
        );
        assert_eq!(
            zig_std_module(Path::new("C:/zig-0.17.0/lib/std/mem.zig")).as_deref(),
            Some("std.mem")
        );
        assert_eq!(
            zig_std_module(Path::new("/opt/zig/lib/std/std.zig")).as_deref(),
            Some("std")
        );
        assert_eq!(
            zig_std_module(Path::new("/home/me/app/src/std/main.zig")),
            None
        );
        assert_eq!(
            zig_qualified(Path::new("/usr/lib/zig/std/mem.zig"), "eql").as_deref(),
            Some("std.mem.eql")
        );
        assert_eq!(
            zig_qualified(Path::new("/usr/lib/zig/std/mem/Allocator.zig"), "Allocator").as_deref(),
            Some("std.mem.Allocator")
        );
        let text = "const std = @import(\"std\");\nconst mem = std.mem;\nconst Allocator = mem.Allocator;\nconst foo = @import(\"foo.zig\");\n";
        assert_eq!(
            zig_std_path(text, "std.mem.eql").as_deref(),
            Some("std.mem.eql")
        );
        assert_eq!(
            zig_std_path(text, "mem.eql").as_deref(),
            Some("std.mem.eql")
        );
        assert_eq!(
            zig_std_path(text, "Allocator").as_deref(),
            Some("std.mem.Allocator")
        );
        assert_eq!(zig_std_path(text, "foo.bar"), None);
        assert_eq!(zig_std_path(text, "local"), None);
        assert_eq!(
            dotted_at("    if (std.mem.eql(u8, a, b)) {", 17).as_deref(),
            Some("std.mem.eql")
        );
        assert_eq!(
            dotted_at("    if (std.mem.eql(u8, a, b)) {", 13).as_deref(),
            Some("std.mem")
        );
        assert_eq!(zig_docs_version("0.17.0\n"), "0.17.0");
        assert_eq!(zig_docs_version("0.18.0-dev.123+abcdef"), "master");
        assert_eq!(
            zig_symbol_url("0.17.0", "std.mem.Allocator"),
            "https://ziglang.org/documentation/0.17.0/std/#std.mem.Allocator"
        );
        assert_eq!(
            zig_search_url("master", "ArrayList"),
            "https://ziglang.org/documentation/master/std/#?ArrayList"
        );
    }

    #[test]
    fn definitions_from_the_language_server() {
        let file = std::env::temp_dir().join("rs-docs-def").join("a.nim");
        // A path goes to a server (and comes back) as the file system spells it, whatever spelling the temp folder was given in.
        let file = crate::lsp::uri_to_path(&crate::lsp::path_to_uri(&file)).unwrap();
        let uri = crate::lsp::path_to_uri(&file).as_str().to_string();
        let loc = serde_json::json!({ "uri": uri, "range": { "start": { "line": 7, "character": 5 }, "end": { "line": 7, "character": 9 } } });
        assert_eq!(definition_of(&loc), Some((file.clone(), 7)));
        assert_eq!(
            definition_of(&serde_json::json!([loc])),
            Some((file.clone(), 7))
        );
        let link = serde_json::json!([{ "targetUri": uri, "targetRange": { "start": { "line": 3, "character": 0 } }, "targetSelectionRange": { "start": { "line": 4, "character": 2 } } }]);
        assert_eq!(definition_of(&link), Some((file, 4)));
        assert_eq!(definition_of(&serde_json::Value::Null), None);
        assert_eq!(definition_of(&serde_json::json!([])), None);
    }

    #[test]
    fn docs_links_resolve_for_crates_std_and_external_docs() {
        assert_eq!(
            web_url("serde::Serialize").unwrap(),
            "https://docs.rs/serde/latest/serde/?search=Serialize"
        );
        assert_eq!(
            web_url("serde_json::Value").unwrap(),
            "https://docs.rs/serde_json/latest/serde_json/?search=Value"
        );
        assert_eq!(web_url("tokio").unwrap(), "https://docs.rs/tokio");
        assert_eq!(
            web_url("std::collections::HashMap").unwrap(),
            "https://doc.rust-lang.org/std/?search=std::collections::HashMap"
        );
        assert!(web_url("crate::app::run").is_none());
        assert_eq!(
            path_at("    let m = std::collections::HashMap::new();", 34).unwrap(),
            "std::collections::HashMap"
        );
        assert_eq!(path_at("foo(bar)", 5).unwrap(), "bar");
        assert!(path_at("  ", 1).is_none());
        assert_eq!(
            external_docs_url(&serde_json::json!({"web": "https://docs.rs/x"})).unwrap(),
            "https://docs.rs/x"
        );
        assert_eq!(
            external_docs_url(&serde_json::json!("https://docs.rs/y")).unwrap(),
            "https://docs.rs/y"
        );
    }
}
