//! XML settings files (`TXMLConfig`, `TJvAppXMLFileStorage`): a
//! [`StorageBackend`] over a small handwritten XML reader and writer, and
//! the `XMLStorage` component.
//!
//! Folders are elements and values are attributes, as `TXMLConfig` writes
//! them:
//!
//! ```xml
//! <?xml version="1.0" encoding="utf-8"?>
//! <CONFIG>
//!   <Form1 Left="10" Top="20">
//!     <Edit1 Text="hello"/>
//!   </Form1>
//! </CONFIG>
//! ```
//!
//! A name that is not a valid XML name is written with `_xHHHH_` escapes.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::appstorage::{MemoryStorage, StorageBackend};

/// An XML file as a key/value tree.
#[derive(Debug)]
pub struct XmlFileBackend {
    pub file: PathBuf,
    mem: MemoryStorage,
    read_only: bool,
}

impl XmlFileBackend {
    /// Opens (and reads, if present) `file`.
    pub fn open(file: impl Into<PathBuf>) -> std::io::Result<Self> {
        let mut s = XmlFileBackend {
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
    /// The values as XML text.
    pub fn to_xml_string(&self) -> String {
        to_xml(&self.mem)
    }
}

/// A name usable as an XML element or attribute name.
fn xml_name(s: &str) -> String {
    if s.is_empty() {
        return "_x0000_".into();
    }
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        let ok = c.is_alphanumeric() || c == '_' || (i > 0 && matches!(c, '-' | '.'));
        let starts_escape =
            c == '_' && s[s.char_indices().nth(i).map_or(0, |(b, _)| b)..].starts_with("_x");
        if ok && !starts_escape && !(i == 0 && c.is_ascii_digit()) {
            out.push(c);
        } else {
            out.push_str(&format!("_x{:04X}_", c as u32));
        }
    }
    out
}

/// Reverses [`xml_name`].
fn plain_name(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("_x") {
        out.push_str(&rest[..i]);
        let code = rest
            .get(i + 2..i + 6)
            .filter(|_| rest.get(i + 6..i + 7) == Some("_"))
            .and_then(|h| u32::from_str_radix(h, 16).ok());
        match code {
            Some(0) => rest = &rest[i + 7..],
            Some(n) => {
                if let Some(c) = char::from_u32(n) {
                    out.push(c);
                }
                rest = &rest[i + 7..];
            }
            None => {
                out.push_str("_x");
                rest = &rest[i + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find(';') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let ent = &rest[i + 1..i + end];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&rest[i..=i + end]),
        }
        rest = &rest[i + end + 1..];
    }
    out.push_str(rest);
    out
}

/// A folder of the tree being written.
#[derive(Default)]
struct Node {
    values: Vec<(String, String)>,
    children: BTreeMap<String, Node>,
}

fn tree_of<'a>(entries: impl Iterator<Item = (&'a String, &'a String)>) -> Node {
    let mut root = Node::default();
    for (k, v) in entries {
        let parts: Vec<&str> = k.split('/').collect();
        let (folders, name) = parts.split_at(parts.len() - 1);
        let mut n = &mut root;
        for f in folders {
            n = n.children.entry(f.to_string()).or_default();
        }
        n.values.push((name[0].to_string(), v.clone()));
    }
    root
}

/// The XML text of `mem`.
pub fn to_xml(mem: &MemoryStorage) -> String {
    fn write(n: &Node, name: &str, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth);
        out.push_str(&format!("{pad}<{}", xml_name(name)));
        for (k, v) in &n.values {
            out.push_str(&format!(" {}=\"{}\"", xml_name(k), escape(v)));
        }
        if n.children.is_empty() {
            out.push_str("/>\n");
            return;
        }
        out.push_str(">\n");
        for (k, c) in &n.children {
            write(c, k, depth + 1, out);
        }
        out.push_str(&format!("{pad}</{}>\n", xml_name(name)));
    }
    let root = tree_of(mem.entries());
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    out.push_str("<CONFIG");
    for (k, v) in &root.values {
        out.push_str(&format!(" {}=\"{}\"", xml_name(k), escape(v)));
    }
    if root.children.is_empty() {
        out.push_str("/>\n");
        return out;
    }
    out.push_str(">\n");
    for (k, c) in &root.children {
        write(c, k, 1, &mut out);
    }
    out.push_str("</CONFIG>\n");
    out
}

/// Reads XML text (attributes of nested elements below the root) into a
/// key/value tree.  Text content, comments, processing instructions and
/// `DOCTYPE`s are skipped; `Err` for text that is not well formed.
pub fn from_xml(text: &str) -> Result<MemoryStorage, String> {
    let mut mem = MemoryStorage::new();
    let mut stack: Vec<String> = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    let mut root_seen = false;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &text[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->").ok_or("unterminated comment")? + 3;
            continue;
        }
        if rest.starts_with("<?") {
            i += rest.find("?>").ok_or("unterminated declaration")? + 2;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i += rest.find("]]>").ok_or("unterminated CDATA")? + 3;
            continue;
        }
        if rest.starts_with("<!") {
            i += rest.find('>').ok_or("unterminated DOCTYPE")? + 1;
            continue;
        }
        if let Some(close) = rest.strip_prefix("</") {
            let end = close.find('>').ok_or("unterminated end tag")?;
            let name = close[..end].trim();
            match stack.pop() {
                Some(open) if open == name => {}
                Some(open) => return Err(format!("</{name}> closes <{open}>")),
                None => return Err(format!("</{name}> without an element")),
            }
            i += 2 + end + 1;
            continue;
        }
        // A start tag: name, attributes, `>` or `/>`.
        let mut j = i + 1;
        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
            j += 1;
        }
        let name = text[i + 1..j].to_string();
        if name.is_empty() {
            return Err("empty element name".into());
        }
        let folder: Vec<String> = if root_seen {
            stack
                .iter()
                .skip(1)
                .cloned()
                .chain(std::iter::once(name.clone()))
                .map(|n| plain_name(&n))
                .collect()
        } else {
            Vec::new()
        };
        loop {
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= b.len() {
                return Err("unterminated start tag".into());
            }
            if b[j] == b'>' {
                stack.push(name.clone());
                j += 1;
                break;
            }
            if b[j] == b'/' {
                if b.get(j + 1) != Some(&b'>') {
                    return Err("bad empty-element tag".into());
                }
                j += 2;
                break;
            }
            let a = j;
            while j < b.len() && b[j] != b'=' && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            let attr = text[a..j].to_string();
            while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b'=') {
                j += 1;
            }
            let q = *b.get(j).ok_or("attribute without value")?;
            if q != b'"' && q != b'\'' {
                return Err(format!("attribute {attr} without quotes"));
            }
            let end = text[j + 1..]
                .find(q as char)
                .ok_or("unterminated attribute")?;
            let value = unescape(&text[j + 1..j + 1 + end]);
            j += 1 + end + 1;
            let mut path = folder.clone();
            path.push(plain_name(&attr));
            mem.write_value(&path.join("/"), &value);
        }
        root_seen = true;
        i = j;
    }
    if let Some(open) = stack.pop() {
        return Err(format!("<{open}> is not closed"));
    }
    Ok(mem)
}

impl StorageBackend for XmlFileBackend {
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
        crate::fsutil::write_atomic(&self.file, self.to_xml_string().as_bytes())
    }
    fn reload(&mut self) -> std::io::Result<()> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => {
                self.mem = from_xml(&text)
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
    /// `XMLStorage` (`TJvAppXMLFileStorage`, `TXMLConfig`): settings in an
    /// XML file.
    XmlStorage, "XMLStorage", "xml", XmlFileBackend
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_entities() {
        assert_eq!(plain_name(&xml_name("Edit1.Text")), "Edit1.Text");
        assert_eq!(xml_name("a b"), "a_x0020_b");
        assert_eq!(plain_name(&xml_name("1st _x")), "1st _x");
        assert_eq!(unescape(&escape("<a & \"b\"\n>")), "<a & \"b\"\n>");
    }

    #[test]
    fn round_trip_with_nesting() {
        let mut m = MemoryStorage::new();
        m.write_value("Form1/Left", "10");
        m.write_value("Form1/Edit1/Text", "a <b> & \"c\"\nline 2");
        m.write_value("Top", "x");
        m.write_value("My Folder/Key 1", "v");
        let text = to_xml(&m);
        let back = from_xml(&text).unwrap();
        assert_eq!(
            back.entries().collect::<Vec<_>>(),
            m.entries().collect::<Vec<_>>(),
            "{text}"
        );
        assert!(from_xml("<CONFIG><A></CONFIG>").is_err());
        let lazarus = "<?xml version=\"1.0\"?>\n<!-- c -->\n<CONFIG>\n  <General Version='2'><Sub X=\"&#65;\"/></General>\n</CONFIG>";
        let m = from_xml(lazarus).unwrap();
        assert_eq!(m.read_value("General/Version").as_deref(), Some("2"));
        assert_eq!(m.read_value("General/Sub/X").as_deref(), Some("A"));
    }
}
