//! What the debugger's views show, UI agnostic: the inline values of the
//! paused function's lines, the Memory view's hex dump, and the
//! Disassembly's rows with their source lines between.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::session::Instruction;

/// Most characters of one value in an inline hint.
const VALUE_MAX: usize = 40;
/// Most characters of a line's inline hint.
const LINE_MAX: usize = 120;
/// How far up a function's start is looked for.
const FUNCTION_MAX: usize = 300;

/// The line (0-based) where the function around `line` starts: the line
/// with its `fn`/`proc`/`func` (Rust, Nim, Zig), else after the closest
/// `}` at the left margin above, else `FUNCTION_MAX` lines up.
pub fn function_start(lines: &[&str], line: usize) -> usize {
    let line = line.min(lines.len().saturating_sub(1));
    let lowest = line.saturating_sub(FUNCTION_MAX);
    for i in (lowest..=line).rev() {
        let raw = lines[i];
        let t = raw.trim_start();
        if is_function_header(t) {
            return i;
        }
        if i < line && raw.starts_with('}') {
            return i + 1;
        }
    }
    lowest
}

fn is_function_header(t: &str) -> bool {
    let mut rest = t;
    // Qualifiers before the keyword.
    loop {
        let before = rest;
        for q in [
            "pub(crate) ",
            "pub(super) ",
            "pub ",
            "async ",
            "unsafe ",
            "const ",
            "extern \"C\" ",
            "extern ",
            "export ",
            "inline ",
            "default ",
        ] {
            if let Some(r) = rest.strip_prefix(q) {
                rest = r.trim_start();
            }
        }
        if rest == before {
            break;
        }
    }
    [
        "fn ",
        "proc ",
        "func ",
        "method ",
        "iterator ",
        "converter ",
        "template ",
        "macro ",
    ]
    .iter()
    .any(|k| rest.starts_with(k))
}

/// The identifiers of `line` that may name variables, in order, once
/// each: not in strings or comments, not a field after `.`, not a call
/// or a macro (`f(`, `m!`), not a path segment (`a::`).
pub fn identifiers(line: &str) -> Vec<String> {
    let t = line.trim_start();
    if t.starts_with("#[") || t.starts_with("#!") || t.starts_with("//") {
        return Vec::new();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // Comments: `//` (Rust, Zig), `#` (Nim) at a word boundary.
        if (c == '/' && chars.get(i + 1) == Some(&'/'))
            || (c == '#' && chars.get(i + 1) != Some(&'['))
        {
            break;
        }
        if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                match chars[i] {
                    '\\' => i += 2,
                    // `{{` is a brace, not an argument.
                    '{' if chars.get(i + 1) == Some(&'{') => i += 2,
                    '{' => {
                        i += 1;
                        if let Some(word) = format_argument(&chars, &mut i)
                            && !out.contains(&word)
                        {
                            out.push(word);
                        }
                    }
                    _ => i += 1,
                }
            }
            i += 1;
            continue;
        }
        // A char literal ('a', '\n'), not a lifetime ('a).
        if c == '\''
            && (chars.get(i + 2) == Some(&'\'')
                || (chars.get(i + 1) == Some(&'\\') && chars.get(i + 3) == Some(&'\'')))
        {
            i += if chars.get(i + 1) == Some(&'\\') {
                4
            } else {
                3
            };
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let after = chars[i..].iter().find(|c| !c.is_whitespace()).copied();
            let field =
                start > 0 && chars[start - 1] == '.' && !(start > 1 && chars[start - 2] == '.');
            let lifetime = start > 0 && chars[start - 1] == '\'';
            let call = matches!(after, Some('(') | Some('!'));
            // A string's prefix: `fmt"..."` (Nim), `r"..."`, `b"..."`.
            let prefix = chars.get(i) == Some(&'"');
            let path = chars.get(i) == Some(&':') && chars.get(i + 1) == Some(&':');
            if !field && !lifetime && !call && !path && !prefix && !out.contains(&word) {
                out.push(word);
            }
            continue;
        }
        if c.is_ascii_digit() {
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

/// The variable a format string's `{` (just passed: `chars[*i]` is the
/// character after it) names: `{x}`, `{x:?}`, `{x:>5}` (Rust), `{x.y}`,
/// `{x}` in Nim's `fmt"..."` and `&"..."`; `None` for `{}`, `{0}`, `{:?}`.
/// `*i` moves past the name.
fn format_argument(chars: &[char], i: &mut usize) -> Option<String> {
    let start = *i;
    if !chars
        .get(start)
        .is_some_and(|c| c.is_alphabetic() || *c == '_')
    {
        return None;
    }
    while *i < chars.len() && (chars[*i].is_alphanumeric() || chars[*i] == '_') {
        *i += 1;
    }
    matches!(chars.get(*i), Some('}' | ':' | '.' | '[' | ' ' | '='))
        .then(|| chars[start..*i].iter().collect())
}

fn short(value: &str) -> String {
    let one_line: String = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= VALUE_MAX {
        one_line
    } else {
        format!(
            "{}\u{2026}",
            one_line.chars().take(VALUE_MAX - 1).collect::<String>()
        )
    }
}

/// The inline values of the function paused at `line` (0-based): for each
/// line from the function's start to `line`, the variables of `vars`
/// (name, value) it names, as `x = 42, v = Vec(3)`.
pub fn inline_values(
    lines: &[&str],
    line: usize,
    vars: &[(String, String)],
) -> Vec<(usize, String)> {
    if lines.is_empty() || vars.is_empty() {
        return Vec::new();
    }
    let line = line.min(lines.len() - 1);
    let start = function_start(lines, line);
    let mut out = Vec::new();
    for (i, text) in lines.iter().enumerate().take(line + 1).skip(start) {
        let parts: Vec<String> = identifiers(text)
            .iter()
            .filter_map(|w| vars.iter().find(|(n, _)| n == w))
            .map(|(n, v)| format!("{n} = {}", short(v)))
            .collect();
        if parts.is_empty() {
            continue;
        }
        let mut hint = parts.join(", ");
        if hint.chars().count() > LINE_MAX {
            hint = format!(
                "{}\u{2026}",
                hint.chars().take(LINE_MAX - 1).collect::<String>()
            );
        }
        out.push((i, hint));
    }
    out
}

/// The Memory view's rows: 16 bytes each, the address, the bytes in hex
/// (`??` where unreadable) and as text.
pub fn hex_dump(address: u64, data: &[u8], unreadable: u64) -> Vec<String> {
    let total = data.len() + unreadable.min(4096) as usize;
    let mut rows = Vec::new();
    let mut off = 0;
    while off < total {
        let mut hex = String::new();
        let mut text = String::new();
        for k in 0..16 {
            if k == 8 {
                hex.push(' ');
            }
            match data.get(off + k) {
                Some(b) if off + k < total => {
                    hex.push_str(&format!("{b:02X} "));
                    text.push(if (0x20..0x7f).contains(b) {
                        *b as char
                    } else {
                        '.'
                    });
                }
                _ if off + k < total => {
                    hex.push_str("?? ");
                    text.push('?');
                }
                _ => hex.push_str("   "),
            }
        }
        rows.push(format!(
            "{:016X}  {hex} {text}",
            address.wrapping_add(off as u64)
        ));
        off += 16;
    }
    rows
}

/// What the Memory view's Write dialog says to write: `0x2000: 48 65 6C`
/// (hex bytes, spaces or commas between), `0x2000: "text"` (a string, with
/// `\n`, `\t`, `\0`, `\\`, `\"` and `\xNN` escapes), or the bytes alone at
/// `default_address`.  The address may be written as the view shows it
/// (`0000000000002000`, no `0x`).
pub fn parse_memory_edit(text: &str, default_address: u64) -> Result<(u64, Vec<u8>), String> {
    let t = text.trim();
    let (address, rest) = match t.split_once(':') {
        Some((a, r)) if !a.trim_start().starts_with('"') => (
            super::session::parse_address(a).ok_or_else(|| {
                format!(
                    "{} is not an address (write it in hex: 0x7ff6...)",
                    a.trim()
                )
            })?,
            r.trim(),
        ),
        _ => (default_address, t),
    };
    let bytes = if let Some(inner) = rest.strip_prefix('"') {
        let inner = inner
            .strip_suffix('"')
            .ok_or("the text has no closing quote")?;
        let mut out = Vec::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                continue;
            }
            match chars.next() {
                Some('n') => out.push(b'\n'),
                Some('t') => out.push(b'\t'),
                Some('r') => out.push(b'\r'),
                Some('0') => out.push(0),
                Some('x') => {
                    let h: String = chars.by_ref().take(2).collect();
                    out.push(
                        u8::from_str_radix(&h, 16).map_err(|_| format!("\\x{h} is not a byte"))?,
                    );
                }
                Some(c @ ('\\' | '"' | '\'')) => out.push(c as u8),
                Some(c) => return Err(format!("unknown escape \\{c}")),
                None => return Err("the text ends with a lone \\".into()),
            }
        }
        out
    } else {
        rest.split(|c: char| c.is_whitespace() || c == ',')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let h = w
                    .strip_prefix("0x")
                    .or_else(|| w.strip_prefix("0X"))
                    .unwrap_or(w);
                if h.is_empty() || h.len() > 2 {
                    return Err(format!(
                        "{w} is not a byte (write bytes as two hex digits: 4F 2A)"
                    ));
                }
                u8::from_str_radix(h, 16).map_err(|_| {
                    format!("{w} is not a byte (write bytes as two hex digits: 4F 2A)")
                })
            })
            .collect::<Result<Vec<u8>, String>>()?
    };
    if bytes.is_empty() {
        return Err("nothing to write: type the bytes (48 65 6C) or a quoted text".into());
    }
    Ok((address, bytes))
}

/// The Write dialog's text for the 16 bytes at `address`.
pub fn memory_edit_text(address: u64, data: &[u8]) -> String {
    let hex: Vec<String> = data.iter().map(|b| format!("{b:02X}")).collect();
    format!("0x{address:X}: {}", hex.join(" "))
}

/// A row of the Disassembly view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisasmRow {
    pub text: String,
    /// The instruction's address (`None`: a source or symbol row).
    pub address: Option<u64>,
    /// A source row's file and line (1-based): double-click goes there.
    pub source: Option<(PathBuf, usize)>,
}

/// The Disassembly's rows: before the instructions of each source line,
/// that line (`main.rs:4  let x = 42;`); before a function's first
/// instruction, its symbol.  An instruction with a line and no file is in
/// the file of the one before (CodeLLDB names the file only when it
/// changes), else in `file` (the frame's).
pub fn disassembly_rows(
    instructions: &[Instruction],
    file: Option<&Path>,
    source_line: &mut dyn FnMut(&Path, usize) -> Option<String>,
) -> Vec<DisasmRow> {
    let mut rows = Vec::new();
    let mut last_src: Option<(PathBuf, usize)> = None;
    let mut last_symbol: Option<String> = None;
    let mut current: Option<PathBuf> = file.map(Path::to_path_buf);
    for ins in instructions {
        if ins.path.is_some() {
            current = ins.path.clone();
        }
        let path = ins.path.clone().or_else(|| current.clone());
        if let Some(sym) = &ins.symbol
            && last_symbol.as_ref() != Some(sym)
        {
            rows.push(DisasmRow {
                text: format!("{sym}:"),
                address: None,
                source: None,
            });
            last_symbol = Some(sym.clone());
        }
        if let (Some(p), Some(l)) = (&path, ins.line) {
            let here = (p.clone(), l);
            if last_src.as_ref() != Some(&here) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let code = source_line(p, l)
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                rows.push(DisasmRow {
                    text: format!("    {name}:{l}  {code}"),
                    address: None,
                    source: Some(here.clone()),
                });
                last_src = Some(here);
            }
        }
        let addr = ins.address_value();
        let shown = addr
            .map(|a| format!("{a:016X}"))
            .unwrap_or_else(|| ins.address.clone());
        let bytes = ins.bytes.as_deref().unwrap_or_default().trim().to_string();
        rows.push(DisasmRow {
            text: format!("  {shown}  {bytes:<24} {}", ins.text),
            address: addr,
            source: None,
        });
    }
    rows
}

/// Reads source lines for the Disassembly (each file once).
#[derive(Default)]
pub struct SourceCache {
    files: HashMap<PathBuf, Option<Vec<String>>>,
}

impl SourceCache {
    /// Line `line` (1-based) of `path`.
    pub fn line(&mut self, path: &Path, line: usize) -> Option<String> {
        let lines = self.files.entry(path.to_path_buf()).or_insert_with(|| {
            std::fs::read_to_string(path)
                .ok()
                .map(|t| t.lines().map(str::to_string).collect())
        });
        lines.as_ref()?.get(line.checked_sub(1)?).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_values_name_the_variables_of_each_line() {
        let src = "use std::fmt;\n\nfn helper() {\n}\n\nfn main() {\n    let x = 42; // x is \"x\"\n    let v = vec![1, 2, 3];\n    println!(\"{x} {}\", v.len());\n    let y = x + v.len() as i32;\n    let s = \"x and v\";\n    other.x = foo(x);\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        assert_eq!(function_start(&lines, 9), 5);
        assert_eq!(function_start(&lines, 2), 2);
        let vars = vec![
            ("x".to_string(), "42".to_string()),
            ("v".to_string(), "Vec(3) [1, 2, 3]".to_string()),
            ("y".to_string(), "45".to_string()),
        ];
        let got = inline_values(&lines, 9, &vars);
        assert_eq!(
            got,
            vec![
                (6, "x = 42".to_string()),
                (7, "v = Vec(3) [1, 2, 3]".to_string()),
                (8, "x = 42, v = Vec(3) [1, 2, 3]".to_string()),
                (9, "y = 45, x = 42, v = Vec(3) [1, 2, 3]".to_string())
            ]
        );
        // Strings, fields, calls and macros are not variables; a format
        // string's arguments are.
        assert_eq!(identifiers("    let s = \"x and v\";"), ["let", "s"]);
        assert_eq!(
            identifiers(r#"    println!("{total} {s} {some:?} {:>5} {0} {{x}} {}", n);"#),
            ["total", "s", "some", "n"]
        );
        assert_eq!(
            identifiers(r#"  echo fmt"{count} items, {count.float:.2}""#),
            ["echo", "count"]
        );
        assert_eq!(
            identifiers(r#"    let t = format!("\"{name}\"");"#),
            ["let", "t", "name"]
        );
        assert_eq!(
            identifiers("    other.x = foo(x) + vec![v];"),
            ["other", "x", "v"]
        );
        assert_eq!(
            identifiers("    std::mem::swap(&mut a, &mut b); // a b c"),
            ["mut", "a", "b"]
        );
        assert_eq!(
            identifiers("    let c = 'x'; fn f<'a>(r: &'a str)"),
            ["let", "c", "fn", "f", "r", "str"]
        );
        // Nim and Zig.
        let nim = ["proc main() =", "  var count = 3", "  echo count  # count"];
        assert_eq!(
            inline_values(&nim, 2, &[("count".into(), "3".into())]),
            vec![(1, "count = 3".to_string()), (2, "count = 3".to_string())]
        );
        let zig = [
            "pub fn main() !void {",
            "    const n: u32 = 7;",
            "    std.debug.print(\"{}\", .{n});",
            "}",
        ];
        assert_eq!(inline_values(&zig, 2, &[("n".into(), "7".into())]).len(), 2);
        // Long values are cut.
        let long = "x".repeat(100);
        assert!(
            inline_values(&lines, 6, &[("x".into(), long)])[0]
                .1
                .ends_with('\u{2026}')
        );
    }

    #[test]
    fn hex_dumps_memory_edits_and_disassembly_rows_are_parsed() {
        let rows = hex_dump(0x2000, b"Hello, memory!\x00\x01", 4);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            "0000000000002000  48 65 6C 6C 6F 2C 20 6D  65 6D 6F 72 79 21 00 01  Hello, memory!.."
        );
        assert!(
            rows[1].starts_with("0000000000002010  ?? ?? ?? ??"),
            "{}",
            rows[1]
        );
        // The Write dialog.
        assert_eq!(memory_edit_text(0x2000, b"Hi\0"), "0x2000: 48 69 00");
        assert_eq!(
            parse_memory_edit("0x2000: 48 69 00", 0),
            Ok((0x2000, b"Hi\0".to_vec()))
        );
        assert_eq!(
            parse_memory_edit("0000000000002010: 4a,4B 0x4c", 0),
            Ok((0x2010, b"JKL".to_vec()))
        );
        assert_eq!(parse_memory_edit("ff 1", 0x30), Ok((0x30, vec![0xFF, 1])));
        assert_eq!(
            parse_memory_edit(r#"0x40: "a\"b\n\x7f""#, 0),
            Ok((0x40, b"a\"b\n\x7f".to_vec()))
        );
        assert_eq!(
            parse_memory_edit(r#""x: y""#, 0x50),
            Ok((0x50, b"x: y".to_vec()))
        );
        assert!(
            parse_memory_edit("0x40: 123", 0)
                .unwrap_err()
                .contains("not a byte")
        );
        assert!(
            parse_memory_edit("zz: 12", 0)
                .unwrap_err()
                .contains("not an address")
        );
        assert!(
            parse_memory_edit("0x40:", 0)
                .unwrap_err()
                .contains("nothing to write")
        );
        let ins = |a: u64, line: usize, sym: Option<&str>| Instruction {
            address: format!("0x{a:X}"),
            bytes: Some("90".into()),
            text: "nop".into(),
            symbol: sym.map(str::to_string),
            path: Some(PathBuf::from("/p/main.rs")),
            line: Some(line),
        };
        let list = [
            ins(0x1000, 2, Some("main")),
            ins(0x1004, 2, None),
            ins(0x1008, 3, None),
        ];
        let rows = disassembly_rows(&list, None, &mut |_, l| Some(format!("  line {l}")));
        let text: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text[0], "main:");
        assert_eq!(text[1], "    main.rs:2  line 2");
        assert!(text[2].starts_with("  0000000000001000  90"), "{}", text[2]);
        assert!(text[2].ends_with(" nop"));
        assert_eq!(text[4], "    main.rs:3  line 3");
        assert_eq!(rows.iter().filter(|r| r.address.is_some()).count(), 3);
        assert_eq!(rows[1].source, Some((PathBuf::from("/p/main.rs"), 2)));
        // No file named: the one before's, else the frame's.
        let bare = |a: u64, line: usize| Instruction {
            path: None,
            ..ins(a, line, None)
        };
        let rows = disassembly_rows(
            &[bare(0x1000, 7), bare(0x1004, 8)],
            Some(Path::new("/p/lib.rs")),
            &mut |_, _| None,
        );
        assert_eq!(rows[0].source, Some((PathBuf::from("/p/lib.rs"), 7)));
        assert_eq!(rows.len(), 4);
    }
}
