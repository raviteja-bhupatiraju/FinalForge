//! EditorConfig (<https://editorconfig.org>): the `.editorconfig` files
//! that tell every editor of a team how to indent, end lines and encode
//! the files of a folder.
//!
//! This module is pure: [`parse`] reads one file's text, [`Glob`] matches
//! a section's pattern, and [`resolve`] / [`resolve_with`] find the
//! properties for one source file by reading the `.editorconfig` files
//! from the file's folder up to a `root = true` one (or the top of the
//! drive); the nearest file wins, and within a file a later section wins.
//! The UI applies the result.
//!
//! Known properties: `indent_style`, `indent_size`, `tab_width`,
//! `end_of_line`, `charset`, `trim_trailing_whitespace`,
//! `insert_final_newline` and `max_line_length`; `unset` takes a property
//! back to "not set".  Names and the values of known properties are case
//! insensitive; patterns are case sensitive.  A line that cannot be read
//! is skipped, and a section whose header is malformed is skipped as a
//! whole.

mod glob;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use glob::Glob;

/// The file name.
pub const FILE_NAME: &str = ".editorconfig";

/// Limits of the specification (longer names, keys and values are
/// ignored).
const MAX_SECTION: usize = 4096;
const MAX_KEY: usize = 1024;
const MAX_VALUE: usize = 4096;
/// How many folders up a lookup goes.
const MAX_DEPTH: usize = 256;

/// One `[pattern]` section.
#[derive(Clone, Debug)]
pub struct Section {
    /// The text between the brackets.
    pub pattern: String,
    /// The pairs in file order; keys lowercased.
    pub pairs: Vec<(String, String)>,
    glob: Option<Glob>,
}

impl Section {
    /// Whether this section's pattern covers `rel` (the path relative
    /// to the `.editorconfig`, `/` separated).
    pub fn matches(&self, rel: &str) -> bool {
        self.glob.as_ref().is_some_and(|g| g.is_match(rel))
    }
}

/// One parsed `.editorconfig`.
#[derive(Clone, Debug, Default)]
pub struct EditorConfigFile {
    /// `root = true` before the first section.
    pub root: bool,
    pub sections: Vec<Section>,
}

/// Reads the text of a `.editorconfig` (a byte order mark and CRLF line
/// ends are fine).
pub fn parse(text: &str) -> EditorConfigFile {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut file = EditorConfigFile::default();
    // `None` before the first section; `Some(None)` inside a malformed
    // one (its pairs go nowhere).
    let mut current: Option<Option<Section>> = None;
    let flush = |file: &mut EditorConfigFile, s: Option<Option<Section>>| {
        if let Some(Some(s)) = s {
            file.sections.push(s);
        }
    };
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            let s = current.take();
            flush(&mut file, s);
            current = Some(section_header(line));
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
        if k.is_empty() || k.chars().count() > MAX_KEY || v.chars().count() > MAX_VALUE {
            continue;
        }
        match &mut current {
            None => {
                if k == "root" {
                    file.root = v.eq_ignore_ascii_case("true");
                }
            }
            Some(Some(s)) => s.pairs.push((k, v)),
            Some(None) => {}
        }
    }
    flush(&mut file, current);
    file
}

fn section_header(line: &str) -> Option<Section> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    if inner.is_empty() || inner.chars().count() > MAX_SECTION {
        return None;
    }
    Some(Section {
        pattern: inner.to_string(),
        pairs: Vec::new(),
        glob: Glob::new(inner),
    })
}

/// `indent_style`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentStyle {
    Tab,
    Space,
}

/// `indent_size`: a number of columns, or `tab` (the tab width).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentSize {
    Columns(usize),
    Tab,
}

/// `end_of_line`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndOfLine {
    Lf,
    Cr,
    CrLf,
}

impl EndOfLine {
    pub fn label(self) -> &'static str {
        match self {
            EndOfLine::Lf => "LF",
            EndOfLine::Cr => "CR",
            EndOfLine::CrLf => "CRLF",
        }
    }
}

/// `charset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Latin1,
    Utf8,
    Utf8Bom,
    Utf16Be,
    Utf16Le,
}

impl Charset {
    /// The property's value.
    pub fn name(self) -> &'static str {
        match self {
            Charset::Latin1 => "latin1",
            Charset::Utf8 => "utf-8",
            Charset::Utf8Bom => "utf-8-bom",
            Charset::Utf16Be => "utf-16be",
            Charset::Utf16Le => "utf-16le",
        }
    }
}

/// `max_line_length`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaxLineLength {
    Columns(usize),
    Off,
}

/// The properties of one file, with the rules of the specification
/// applied (`indent_style = tab` alone means `indent_size = tab`, `tab`
/// with a `tab_width` means that width, a numeric `indent_size` is the
/// default `tab_width`).  A value that is not valid for its property is
/// left out of the typed fields (it stays in `raw`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    /// Every property that is set, names lowercased (`unset` ones are gone).
    pub raw: BTreeMap<String, String>,
    pub indent_style: Option<IndentStyle>,
    pub indent_size: Option<IndentSize>,
    pub tab_width: Option<usize>,
    pub end_of_line: Option<EndOfLine>,
    pub charset: Option<Charset>,
    pub trim_trailing_whitespace: Option<bool>,
    pub insert_final_newline: Option<bool>,
    pub max_line_length: Option<MaxLineLength>,
    /// The `.editorconfig` files that set at least one property, the
    /// nearest first (the first is the one a click opens).
    pub sources: Vec<PathBuf>,
    /// Every `.editorconfig` path looked at, existing or not: when one
    /// of them changes, appears or goes, the result may differ.
    pub visited: Vec<PathBuf>,
}

impl Resolved {
    /// Whether no property is set.
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    /// The width of the indent, if the properties say: `indent_size`,
    /// or for `tab` the `tab_width`.
    pub fn indent_columns(&self) -> Option<usize> {
        match self.indent_size {
            Some(IndentSize::Columns(n)) => Some(n),
            Some(IndentSize::Tab) => self.tab_width,
            None => None,
        }
    }

    /// A line for a tooltip: `EditorConfig: 4 spaces, LF, utf-8`.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let width = self.indent_columns();
        match (self.indent_style, width) {
            (Some(IndentStyle::Tab), Some(n)) => parts.push(format!("tabs (width {n})")),
            (Some(IndentStyle::Tab), None) => parts.push("tabs".into()),
            (Some(IndentStyle::Space), Some(n)) => parts.push(format!("{n} spaces")),
            (Some(IndentStyle::Space), None) => parts.push("spaces".into()),
            (None, Some(n)) => parts.push(format!("indent {n}")),
            (None, None) => {}
        }
        if let Some(e) = self.end_of_line {
            parts.push(e.label().to_string());
        }
        if let Some(c) = self.charset {
            parts.push(c.name().to_string());
        }
        match self.trim_trailing_whitespace {
            Some(true) => parts.push("trim trailing whitespace".into()),
            Some(false) => parts.push("keep trailing whitespace".into()),
            None => {}
        }
        match self.insert_final_newline {
            Some(true) => parts.push("final newline".into()),
            Some(false) => parts.push("no final newline".into()),
            None => {}
        }
        match self.max_line_length {
            Some(MaxLineLength::Columns(n)) => parts.push(format!("max line {n}")),
            Some(MaxLineLength::Off) => parts.push("no line limit".into()),
            None => {}
        }
        if parts.is_empty() {
            "EditorConfig: no properties set".to_string()
        } else {
            format!("EditorConfig: {}", parts.join(", "))
        }
    }
}

/// Finds the properties of `file`, reading `.editorconfig` files from
/// disk (an unreadable one counts as missing).
pub fn resolve(file: &Path) -> Resolved {
    resolve_with(file, &|p| std::fs::read(p).ok())
}

/// [`resolve`] with another way to read a file (tests, a virtual file
/// system): `read` gives a `.editorconfig`'s bytes or `None`.
pub fn resolve_with(file: &Path, read: &dyn Fn(&Path) -> Option<Vec<u8>>) -> Resolved {
    // The files from the nearest folder up, until a root.
    let mut chain: Vec<(PathBuf, EditorConfigFile)> = Vec::new();
    let mut visited = Vec::new();
    let mut dir = file.parent();
    let mut depth = 0;
    while let Some(d) = dir {
        depth += 1;
        if depth > MAX_DEPTH {
            break;
        }
        let candidate = d.join(FILE_NAME);
        visited.push(candidate.clone());
        if let Some(bytes) = read(&candidate) {
            let parsed = parse(&String::from_utf8_lossy(&bytes));
            let root = parsed.root;
            chain.push((d.to_path_buf(), parsed));
            if root {
                break;
            }
        }
        dir = d.parent();
    }
    let mut props: BTreeMap<String, String> = BTreeMap::new();
    let mut sources: Vec<PathBuf> = Vec::new();
    // Far files first, so near ones overwrite.
    for (d, f) in chain.iter().rev() {
        let rel = relative(file, d);
        let mut contributed = false;
        for s in &f.sections {
            if s.matches(&rel) {
                for (k, v) in &s.pairs {
                    props.insert(k.clone(), v.clone());
                    contributed = true;
                }
            }
        }
        if contributed {
            sources.insert(0, d.join(FILE_NAME));
        }
    }
    props.retain(|_, v| !v.eq_ignore_ascii_case("unset"));
    let mut out = typed(props);
    out.sources = sources;
    out.visited = visited;
    out
}

/// `file` relative to `dir`, `/` separated (Windows separators too).
fn relative(file: &Path, dir: &Path) -> String {
    let rel = file.strip_prefix(dir).unwrap_or(file);
    let mut parts: Vec<String> = Vec::new();
    for c in rel.components() {
        if let std::path::Component::Normal(n) = c {
            parts.push(n.to_string_lossy().into_owned());
        }
    }
    parts.join("/")
}

const KNOWN: &[&str] = &[
    "indent_style",
    "indent_size",
    "tab_width",
    "end_of_line",
    "charset",
    "trim_trailing_whitespace",
    "insert_final_newline",
    "max_line_length",
];

/// The typed properties of the merged pairs, with the specification's
/// defaults between the indent ones.
fn typed(mut raw: BTreeMap<String, String>) -> Resolved {
    for k in KNOWN {
        if let Some(v) = raw.get_mut(*k) {
            *v = v.to_lowercase();
        }
    }
    let get = |k: &str| raw.get(k).map(String::as_str);
    let number = |k: &str| {
        get(k)
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n > 0)
    };
    let indent_style = match get("indent_style") {
        Some("tab") => Some(IndentStyle::Tab),
        Some("space") => Some(IndentStyle::Space),
        _ => None,
    };
    let mut indent_size = match get("indent_size") {
        Some("tab") => Some(IndentSize::Tab),
        _ => number("indent_size").map(IndentSize::Columns),
    };
    let mut tab_width = number("tab_width");
    if indent_size.is_none() && indent_style == Some(IndentStyle::Tab) {
        indent_size = Some(IndentSize::Tab);
    }
    if indent_size == Some(IndentSize::Tab) && tab_width.is_some() {
        indent_size = tab_width.map(IndentSize::Columns);
    }
    if let (Some(IndentSize::Columns(n)), None) = (indent_size, tab_width) {
        tab_width = Some(n);
    }
    // The defaults show in `raw` too.
    match indent_size {
        Some(IndentSize::Tab) => {
            raw.insert("indent_size".into(), "tab".into());
        }
        Some(IndentSize::Columns(n)) => {
            raw.insert("indent_size".into(), n.to_string());
        }
        None => {}
    }
    if let Some(n) = tab_width {
        raw.insert("tab_width".into(), n.to_string());
    }
    let end_of_line = match raw.get("end_of_line").map(String::as_str) {
        Some("lf") => Some(EndOfLine::Lf),
        Some("cr") => Some(EndOfLine::Cr),
        Some("crlf") => Some(EndOfLine::CrLf),
        _ => None,
    };
    let charset = match raw.get("charset").map(String::as_str) {
        Some("latin1") => Some(Charset::Latin1),
        Some("utf-8") => Some(Charset::Utf8),
        Some("utf-8-bom") => Some(Charset::Utf8Bom),
        Some("utf-16be") => Some(Charset::Utf16Be),
        Some("utf-16le") => Some(Charset::Utf16Le),
        _ => None,
    };
    let max_line_length = match raw.get("max_line_length").map(String::as_str) {
        Some("off") => Some(MaxLineLength::Off),
        Some(v) => v
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .map(MaxLineLength::Columns),
        None => None,
    };
    let trim = match raw.get("trim_trailing_whitespace").map(String::as_str) {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    };
    let final_newline = match raw.get("insert_final_newline").map(String::as_str) {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    };
    Resolved {
        raw,
        indent_style,
        indent_size,
        tab_width,
        end_of_line,
        charset,
        trim_trailing_whitespace: trim,
        insert_final_newline: final_newline,
        max_line_length,
        sources: Vec::new(),
        visited: Vec::new(),
    }
}

/// `text` (`\n` line ends) tidied for saving: trailing blanks removed
/// when `trim`, and the final line break added (`Some(true)`) or removed
/// (`Some(false)`).  An empty text stays empty.
pub fn tidy(text: &str, trim: bool, final_newline: Option<bool>) -> String {
    let mut out = if trim && text.contains([' ', '\t']) {
        let mut s = String::with_capacity(text.len());
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                s.push('\n');
            }
            s.push_str(line.trim_end_matches([' ', '\t']));
        }
        s
    } else {
        text.to_string()
    };
    match final_newline {
        Some(true) if !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
        Some(false) => {
            let kept = out.trim_end_matches('\n').len();
            out.truncate(kept);
        }
        _ => {}
    }
    out
}
