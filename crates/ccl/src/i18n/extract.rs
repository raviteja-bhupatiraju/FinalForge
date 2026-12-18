//! String extraction: the texts to translate in `.rfm` files (the
//! localizable properties, with the context `Form1.Button1.Caption`) and
//! in sources (`tr!("...")`, `tr_n!("...", "...", n)`, `resourcestring!`,
//! `ResStr::new("...")`), written as a gettext template (`.pot`), a `.po`
//! for one culture, or a Fluent `.ftl` file.  Final Forge's "Extract
//! Strings" command calls [`extract_dir`] and [`to_po`]/[`to_ftl`]; a
//! build script or a small tool can do the same.

use std::path::{Path, PathBuf};

use super::catalog::{ftl_key, po_quote};
use crate::reflect::Value;

/// A text to translate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// The text (the message id).
    pub id: String,
    /// `Form1.Button1.Caption` for form strings.
    pub context: Option<String>,
    /// The plural (`tr_n!`).
    pub plural: Option<String>,
    /// Where it was found (`src/unit1.rfm`, `src/main.rs:12`).
    pub locations: Vec<String>,
}

/// The localizable strings of an `.rfm` text (`file` names it in the
/// locations).  Culture deltas give nothing (they are translations).
pub fn from_rfm(text: &str, file: &str) -> Vec<Message> {
    let Ok((form, _, list)) = crate::rfm::delta_assignments(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (comp, _, prop, value) in list {
        if !super::LOCALIZABLE_PROPERTIES
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&prop))
        {
            continue;
        }
        let context = if comp.is_empty() {
            format!("{form}.{prop}")
        } else {
            format!("{form}.{comp}.{prop}")
        };
        let texts = match value {
            Value::Str(s) => vec![s],
            Value::List(l) => l,
            _ => continue,
        };
        for t in texts.into_iter().filter(|t| is_text(t)) {
            out.push(Message {
                id: t,
                context: Some(context.clone()),
                plural: None,
                locations: vec![file.to_string()],
            });
        }
    }
    out
}

/// Whether a value is worth translating (has letters).
fn is_text(s: &str) -> bool {
    s.chars().any(char::is_alphabetic)
}

/// A Rust string literal starting at `b[i]` (`"..."`, `r"..."`,
/// `r#"..."#`): its text and the index after it.
fn literal(b: &[u8], mut i: usize) -> Option<(String, usize)> {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    if b.get(i) == Some(&b'r') {
        let mut j = i + 1;
        let mut hashes = 0;
        while b.get(j) == Some(&b'#') {
            hashes += 1;
            j += 1;
        }
        if b.get(j) != Some(&b'"') {
            return None;
        }
        let start = j + 1;
        let mut k = start;
        while k < b.len() {
            if b[k] == b'"'
                && b[k + 1..]
                    .iter()
                    .take(hashes)
                    .filter(|c| **c == b'#')
                    .count()
                    == hashes
            {
                return Some((
                    String::from_utf8_lossy(&b[start..k]).into_owned(),
                    k + 1 + hashes,
                ));
            }
            k += 1;
        }
        return None;
    }
    if b.get(i) != Some(&b'"') {
        return None;
    }
    let mut out = Vec::new();
    let mut k = i + 1;
    while k < b.len() {
        match b[k] {
            b'"' => return Some((String::from_utf8_lossy(&out).into_owned(), k + 1)),
            b'\\' => {
                k += 1;
                match b.get(k) {
                    Some(b'n') => out.push(b'\n'),
                    Some(b't') => out.push(b'\t'),
                    Some(b'r') => out.push(b'\r'),
                    Some(b'0') => out.push(0),
                    // A line continuation: the newline and the indentation go.
                    Some(b'\n') | Some(b'\r') => {
                        while k + 1 < b.len() && b[k + 1].is_ascii_whitespace() {
                            k += 1;
                        }
                    }
                    Some(c) => out.push(*c),
                    None => {}
                }
            }
            c => out.push(c),
        }
        k += 1;
    }
    None
}

/// The strings of a Rust source: `tr!`, `tr_n!`, `resourcestring!` rows
/// and `ResStr::new`.
pub fn from_source(text: &str, file: &str) -> Vec<Message> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    // Positions only move forward: count the lines since the last one.
    let seen = std::cell::Cell::new((0usize, 1usize));
    let line_of = |i: usize| {
        let (from, line) = if i >= seen.get().0 {
            seen.get()
        } else {
            (0, 1)
        };
        let line = line + b[from..i].iter().filter(|c| **c == b'\n').count();
        seen.set((i, line));
        line
    };
    let ident_before = |i: usize| i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
    let mut i = 0;
    while i < b.len() {
        // Comments and plain strings are skipped as wholes.
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i] == b'"' {
            i = literal(b, i).map_or(i + 1, |(_, e)| e);
            continue;
        }
        // A character literal (`'"'` must not start a string); a lifetime
        // (`'a`) is one quote.
        if b[i] == b'\'' {
            i += match (b.get(i + 1), b.get(i + 2), b.get(i + 3)) {
                (Some(b'\\'), Some(_), Some(b'\'')) => 4,
                (Some(c), Some(b'\''), _) if *c != b'\\' => 3,
                _ => 1,
            };
            continue;
        }
        let rest = &b[i..];
        let at = |w: &str| rest.starts_with(w.as_bytes()) && !ident_before(i);
        if at("tr_n!(") {
            if let Some((one, e)) = literal(b, i + 6) {
                let mut j = e;
                while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b',') {
                    j += 1;
                }
                let plural = literal(b, j).map(|(p, _)| p);
                out.push(Message {
                    id: one,
                    context: None,
                    plural,
                    locations: vec![format!("{file}:{}", line_of(i))],
                });
                i = e;
                continue;
            }
        } else if at("tr!(") {
            if let Some((t, e)) = literal(b, i + 4) {
                out.push(Message {
                    id: t,
                    context: None,
                    plural: None,
                    locations: vec![format!("{file}:{}", line_of(i))],
                });
                i = e;
                continue;
            }
        } else if at("ResStr::new(") {
            if let Some((t, e)) = literal(b, i + 12) {
                out.push(Message {
                    id: t,
                    context: None,
                    plural: None,
                    locations: vec![format!("{file}:{}", line_of(i))],
                });
                i = e;
                continue;
            }
        } else if at("resourcestring!") {
            // `resourcestring! { pub NAME = "text"; ... }`.
            let open = rest["resourcestring!".len()..]
                .iter()
                .position(|c| !c.is_ascii_whitespace())
                .map(|k| k + "resourcestring!".len());
            let Some(open) = open.filter(|k| rest[*k] == b'{') else {
                i += 1;
                continue;
            };
            let mut j = i + open + 1;
            while j < b.len() && b[j] != b'}' {
                if b[j] == b'='
                    && let Some((t, e)) = literal(b, j + 1)
                {
                    out.push(Message {
                        id: t,
                        context: None,
                        plural: None,
                        locations: vec![format!("{file}:{}", line_of(j))],
                    });
                    j = e;
                    continue;
                }
                if b[j] == b'"' {
                    j = literal(b, j).map_or(j + 1, |(_, e)| e);
                    continue;
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out.retain(|m| !m.id.is_empty());
    out
}

/// Merges messages with the same id and context (their locations join),
/// keeping the first-seen order.
pub fn merge(list: Vec<Message>) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::new();
    for m in list {
        match out
            .iter_mut()
            .find(|o| o.id == m.id && o.context == m.context)
        {
            Some(o) => {
                for l in m.locations {
                    if !o.locations.contains(&l) {
                        o.locations.push(l);
                    }
                }
                if o.plural.is_none() {
                    o.plural = m.plural;
                }
            }
            None => out.push(m),
        }
    }
    out
}

/// The messages of `files` (`.rfm`/`.lfm` forms and `.rs` sources; culture
/// deltas are skipped), with locations relative to `base`.
pub fn extract_files(files: &[PathBuf], base: &Path) -> Vec<Message> {
    let mut all = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let name = f
            .strip_prefix(base)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        match f
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("rfm" | "lfm") if super::delta::culture_of_file(f).is_none() => {
                all.extend(from_rfm(&text, &name))
            }
            Some("rs") => all.extend(from_source(&text, &name)),
            _ => {}
        }
    }
    merge(all)
}

/// [`extract_files`] of every form and source under `dir` (`target`,
/// hidden folders and culture deltas left out), in file name order.
pub fn extract_dir(dir: &Path) -> Vec<Message> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        // Linked folders are not followed (a link to a parent would loop).
        let mut entries: Vec<(PathBuf, bool)> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| (e.path(), e.file_type().is_ok_and(|t| t.is_dir())))
            .collect();
        entries.sort();
        for (p, is_dir) in entries {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if is_dir {
                if !name.starts_with('.') && !name.starts_with("target") && name != "node_modules" {
                    walk(&p, out);
                }
            } else if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("rs" | "rfm" | "lfm")
            ) {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    extract_files(&files, dir)
}

/// A gettext template (`.pot`): every message with an empty translation.
pub fn to_pot(msgs: &[Message]) -> String {
    to_po(msgs, "", |_, _| None)
}

/// A `.po` file for `culture`, the translations from `translate(context,
/// id)` (empty when it has none).
pub fn to_po(
    msgs: &[Message],
    culture: &str,
    translate: impl Fn(Option<&str>, &str) -> Option<String>,
) -> String {
    let mut out = String::new();
    out.push_str("msgid \"\"\nmsgstr \"\"\n");
    out.push_str("\"Content-Type: text/plain; charset=UTF-8\\n\"\n");
    if !culture.is_empty() {
        out.push_str(&format!("\"Language: {culture}\\n\"\n"));
    }
    out.push_str("\"Plural-Forms: nplurals=2; plural=(n != 1);\\n\"\n");
    for m in msgs {
        out.push('\n');
        if !m.locations.is_empty() {
            out.push_str(&format!("#: {}\n", m.locations.join(" ")));
        }
        if let Some(c) = &m.context {
            out.push_str(&format!("msgctxt {}\n", po_quote(c)));
        }
        out.push_str(&format!("msgid {}\n", po_quote(&m.id)));
        let t = translate(m.context.as_deref(), &m.id).unwrap_or_default();
        match &m.plural {
            Some(p) => {
                out.push_str(&format!("msgid_plural {}\n", po_quote(p)));
                out.push_str(&format!("msgstr[0] {}\n", po_quote(&t)));
                out.push_str(&format!("msgstr[1] {}\n", po_quote(&t)));
            }
            None => out.push_str(&format!("msgstr {}\n", po_quote(&t))),
        }
    }
    out
}

/// A Fluent `.ftl` file: one message per text, its id [`ftl_key`] of the
/// context (form strings) or of the text, the value the translation
/// (else the English text, marked with a comment).
pub fn to_ftl(
    msgs: &[Message],
    translate: impl Fn(Option<&str>, &str) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut seen: Vec<String> = Vec::new();
    for m in msgs {
        let key = ftl_key(m.context.as_deref().unwrap_or(&m.id));
        if seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        if !m.locations.is_empty() {
            out.push_str(&format!("# {}\n", m.locations.join(" ")));
        }
        let t = translate(m.context.as_deref(), &m.id);
        if t.is_none() {
            out.push_str(&format!("# untranslated: {}\n", m.id.replace('\n', " ")));
        }
        let text = t.unwrap_or_else(|| m.id.clone());
        let value = match &m.plural {
            Some(p) if translate(m.context.as_deref(), &m.id).is_none() => {
                format!(
                    "{{ $n ->\n    [one] {}\n   *[other] {}\n}}",
                    ftl_placeables(&text),
                    ftl_placeables(p)
                )
            }
            _ => ftl_placeables(&text),
        };
        // Continuation lines are indented.
        let value = value.replace('\n', "\n    ");
        out.push_str(&format!("{key} = {value}\n\n"));
    }
    out
}

/// `{name}` arguments as Fluent variables, `{ $name }` (a bare `{name}`
/// is a message reference in Fluent).
fn ftl_placeables(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close)
                if close > 0
                    && after[..close]
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') =>
            {
                out.push_str("{ $");
                out.push_str(&after[..close]);
                out.push_str(" }");
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_skip_char_literals_and_count_lines() {
        let src = "let q = '\"';\nlet l: &'static str = tr!(\"One\");\nresourcestring!(x);\n// tr!(\"no\")\nlet c = '\\'';\nlet t = tr!(\"Two\");\n";
        let m = from_source(src, "a.rs");
        let got: Vec<(&str, &str)> = m
            .iter()
            .map(|m| (m.id.as_str(), m.locations[0].as_str()))
            .collect();
        assert_eq!(got, [("One", "a.rs:2"), ("Two", "a.rs:6")]);
    }

    #[test]
    fn ftl_arguments_become_variables() {
        assert_eq!(
            ftl_placeables("{n} files in {folder_name}, {x y} {}"),
            "{ $n } files in { $folder_name }, {x y} {}"
        );
    }
}
