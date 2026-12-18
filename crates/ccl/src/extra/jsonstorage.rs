//! JSON settings files (`TJSONPropStorage`, `TJSONConfig`): a
//! [`StorageBackend`] over a small handwritten JSON reader and writer, and
//! the `JSONStorage` component.
//!
//! Folders are objects and values are strings:
//! `{"Form1": {"Left": "10", "Edit1": {"Text": "hello"}}}`.  Numbers,
//! booleans and `null` read as text; arrays as folders `0`, `1`, ...  A
//! folder and a value of the same name: the value is the folder's `""`
//! member.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::appstorage::{MemoryStorage, StorageBackend};

/// A JSON file as a key/value tree.
#[derive(Debug)]
pub struct JsonFileBackend {
    pub file: PathBuf,
    mem: MemoryStorage,
    read_only: bool,
}

impl JsonFileBackend {
    /// Opens (and reads, if present) `file`.
    pub fn open(file: impl Into<PathBuf>) -> std::io::Result<Self> {
        let mut s = JsonFileBackend {
            file: file.into(),
            mem: MemoryStorage::new(),
            read_only: false,
        };
        s.reload()?;
        Ok(s)
    }
    pub fn read_only(mut self, v: bool) -> Self {
        self.read_only = v;
        self
    }
    pub fn to_json_string(&self) -> String {
        to_json(&self.mem)
    }
}

fn quote(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Default)]
struct Node {
    value: Option<String>,
    children: BTreeMap<String, Node>,
}

/// The JSON text of `mem` (indented by two spaces).
pub fn to_json(mem: &MemoryStorage) -> String {
    let mut root = Node::default();
    for (k, v) in mem.entries() {
        let mut n = &mut root;
        for part in k.split('/') {
            n = n.children.entry(part.to_string()).or_default();
        }
        n.value = Some(v.clone());
    }
    fn write(n: &Node, depth: usize, out: &mut String) {
        if n.children.is_empty() {
            out.push_str(&quote(n.value.as_deref().unwrap_or("")));
            return;
        }
        let pad = "  ".repeat(depth + 1);
        out.push_str("{\n");
        let mut first = true;
        if let Some(v) = &n.value {
            out.push_str(&format!("{pad}\"\": {}", quote(v)));
            first = false;
        }
        for (k, c) in &n.children {
            if !first {
                out.push_str(",\n");
            }
            first = false;
            out.push_str(&format!("{pad}{}: ", quote(k)));
            write(c, depth + 1, out);
        }
        out.push_str(&format!("\n{}}}", "  ".repeat(depth)));
    }
    if root.children.is_empty() {
        return "{}\n".into();
    }
    let mut out = String::new();
    write(&root, 0, &mut out);
    out.push('\n');
    out
}

struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at byte {}", self.i))
    }
    fn string(&mut self) -> Result<String, String> {
        if self.s.get(self.i) != Some(&b'"') {
            return self.err("expected a string");
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(&c) = self.s.get(self.i) else {
                return self.err("unterminated string");
            };
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    let e = *self.s.get(self.i + 1).ok_or("bad escape")?;
                    self.i += 2;
                    match e {
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'u' => {
                            let hex = self.text.get(self.i..self.i + 4).ok_or("bad \\u escape")?;
                            let mut n =
                                u32::from_str_radix(hex, 16).map_err(|_| "bad \\u escape")?;
                            self.i += 4;
                            // A surrogate pair.
                            if (0xD800..0xDC00).contains(&n)
                                && self.text.get(self.i..self.i + 2) == Some("\\u")
                                && let Some(lo) = self
                                    .text
                                    .get(self.i + 2..self.i + 6)
                                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                            {
                                n = 0x10000
                                    + ((n - 0xD800) << 10)
                                    + (lo.wrapping_sub(0xDC00) & 0x3FF);
                                self.i += 6;
                            }
                            out.push(char::from_u32(n).unwrap_or('\u{FFFD}'));
                        }
                        other => out.push(other as char),
                    }
                }
                _ => {
                    // A whole UTF-8 character.
                    let ch = self.text[self.i..].chars().next().ok_or("bad text")?;
                    out.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
    }
    fn value(&mut self, path: &str, mem: &mut MemoryStorage) -> Result<(), String> {
        self.ws();
        let join = |k: &str| {
            if path.is_empty() {
                k.to_string()
            } else if k.is_empty() {
                path.to_string()
            } else {
                format!("{path}/{k}")
            }
        };
        match self.s.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return self.err("expected ':'");
                    }
                    self.i += 1;
                    self.value(&join(&k), mem)?;
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        _ => return self.err("expected ',' or '}'"),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(());
                }
                let mut n = 0;
                loop {
                    self.value(&join(&n.to_string()), mem)?;
                    n += 1;
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        _ => return self.err("expected ',' or ']'"),
                    }
                }
            }
            Some(b'"') => {
                let v = self.string()?;
                mem.write_value(path, &v);
                Ok(())
            }
            Some(_) => {
                let start = self.i;
                while self.i < self.s.len()
                    && !matches!(self.s[self.i], b',' | b'}' | b']')
                    && !self.s[self.i].is_ascii_whitespace()
                {
                    self.i += 1;
                }
                let lit = &self.text[start..self.i];
                if lit.is_empty() {
                    return self.err("expected a value");
                }
                if lit != "null" {
                    mem.write_value(path, lit);
                }
                Ok(())
            }
            None => self.err("unexpected end"),
        }
    }
}

/// Reads JSON text into a key/value tree.
pub fn from_json(text: &str) -> Result<MemoryStorage, String> {
    let mut mem = MemoryStorage::new();
    let mut p = Parser {
        s: text.as_bytes(),
        text,
        i: 0,
    };
    p.ws();
    if p.i >= p.s.len() {
        return Ok(mem);
    }
    p.value("", &mut mem)?;
    p.ws();
    if p.i < p.s.len() {
        return p.err("text after the value");
    }
    Ok(mem)
}

impl StorageBackend for JsonFileBackend {
    fn read_value(&self, path: &str) -> Option<String> {
        self.mem.read_value(path)
    }
    fn write_value(&mut self, path: &str, value: &str) {
        self.mem.write_value(path, value);
    }
    fn delete_value(&mut self, path: &str) {
        self.mem.delete_value(path);
    }
    fn delete_subtree(&mut self, path: &str) {
        self.mem.delete_subtree(path);
    }
    fn path_exists(&self, path: &str) -> bool {
        self.mem.path_exists(path)
    }
    fn folders(&self, path: &str) -> Vec<String> {
        self.mem.folders(path)
    }
    fn values(&self, path: &str) -> Vec<String> {
        self.mem.values(path)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if self.read_only {
            return Ok(());
        }
        crate::fsutil::write_atomic(&self.file, self.to_json_string().as_bytes())
    }
    fn reload(&mut self) -> std::io::Result<()> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => {
                self.mem = from_json(&text)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
    fn is_read_only(&self) -> bool {
        self.read_only
    }
}

super::appstorage::file_storage_component! {
    /// `JSONStorage` (`TJSONPropStorage`, `TJSONConfig`): settings in a
    /// JSON file.
    JsonStorage, "JSONStorage", "json", JsonFileBackend
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_with_nesting() {
        let mut m = MemoryStorage::new();
        m.write_value("Form1/Left", "10");
        m.write_value("Form1/Edit1/Text", "a \"q\" \\ é\nline");
        m.write_value("Form1", "both");
        m.write_value("Top", "");
        let text = to_json(&m);
        let back = from_json(&text).unwrap();
        assert_eq!(
            back.entries().collect::<Vec<_>>(),
            m.entries().collect::<Vec<_>>(),
            "{text}"
        );
        let other = from_json(r#"{"a": [1, true, null, {"b": "é😀"}], "c": -2.5}"#).unwrap();
        assert_eq!(other.read_value("a/0").as_deref(), Some("1"));
        assert_eq!(other.read_value("a/1").as_deref(), Some("true"));
        assert_eq!(other.read_value("a/2"), None);
        assert_eq!(other.read_value("a/3/b").as_deref(), Some("é😀"));
        assert_eq!(other.read_value("c").as_deref(), Some("-2.5"));
        assert!(from_json("{\"a\": }").is_err());
    }
}
