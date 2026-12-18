//! Manifests: reading the dependencies out of `Cargo.toml`, `pyproject.toml`
//! / `requirements.txt`, `package.json`, `go.mod`, `vcpkg.json` and Conan
//! files (with the position of each version, so a hint can sit on its line
//! and an update can replace exactly it), finding the completion spot at a
//! caret, and format-preserving edits (add a dependency, change a version).

use std::path::Path;
use std::sync::LazyLock;
use toml_edit::Item;

use regex::Regex;

use super::Eco;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ManifestKind {
    CargoToml,
    PyProject,
    Requirements,
    PackageJson,
    GoMod,
    VcpkgJson,
    ConanTxt,
    ConanPy,
}

impl ManifestKind {
    pub fn detect(path: &Path) -> Option<ManifestKind> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        Some(match name.as_str() {
            "cargo.toml" | "craw.toml" => ManifestKind::CargoToml,
            "pyproject.toml" | "pixi.toml" => ManifestKind::PyProject,
            "package.json" => ManifestKind::PackageJson,
            "go.mod" => ManifestKind::GoMod,
            "vcpkg.json" => ManifestKind::VcpkgJson,
            "conanfile.txt" => ManifestKind::ConanTxt,
            "conanfile.py" => ManifestKind::ConanPy,
            n if n.starts_with("requirements") && n.ends_with(".txt") => ManifestKind::Requirements,
            _ => return None,
        })
    }

    pub fn eco(self) -> Eco {
        match self {
            ManifestKind::CargoToml => Eco::Crates,
            ManifestKind::PyProject | ManifestKind::Requirements => Eco::PyPI,
            ManifestKind::PackageJson => Eco::Npm,
            ManifestKind::GoMod => Eco::Go,
            ManifestKind::VcpkgJson => Eco::Vcpkg,
            ManifestKind::ConanTxt | ManifestKind::ConanPy => Eco::Conan,
        }
    }

    /// The file a project of `eco` keeps its dependencies in.
    pub fn file_names(eco: Eco) -> &'static [&'static str] {
        match eco {
            Eco::Crates => &["Cargo.toml"],
            Eco::Npm => &["package.json"],
            Eco::PyPI => &["pyproject.toml", "pixi.toml", "requirements.txt"],
            Eco::Go => &["go.mod"],
            Eco::Vcpkg => &["vcpkg.json"],
            Eco::Conan => &["conanfile.txt", "conanfile.py"],
        }
    }
}

/// One declared dependency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dep {
    /// The registry's name for it.
    pub name: String,
    /// The requirement as written (`^1.2`, `>=2,<3`, `v1.8.0`); empty when none.
    pub req: String,
    pub line: usize,
    /// The requirement's character columns on `line` (`end` exclusive).
    pub start: usize,
    pub end: usize,
    /// Where it is declared (`dependencies`, `dev-dependencies`, `devDependencies`, `group:dev`...).
    pub section: String,
    /// A minimum rather than a range (Go's `require`, vcpkg's `version>=`): newer is a hint.
    pub floor: bool,
    /// Go's `// indirect`: managed by `go mod tidy`, never hinted.
    pub indirect: bool,
}

// ---- positions -------------------------------------------------------------------

/// Byte offsets to (line, character column).
pub struct LineIndex<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        LineIndex { text, starts }
    }
    pub fn pos(&self, byte: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|&s| s <= byte) - 1;
        (line, self.text[self.starts[line]..byte].chars().count())
    }
}

fn dep(index: &LineIndex, name: &str, section: &str, start: usize, end: usize, text: &str) -> Dep {
    let (line, c0) = index.pos(start);
    let (_, c1) = index.pos(end);
    Dep {
        name: name.to_string(),
        req: text[start..end].to_string(),
        line,
        start: c0,
        end: c1,
        section: section.to_string(),
        floor: false,
        indirect: false,
    }
}

// ---- parsing ---------------------------------------------------------------------

pub fn parse(kind: ManifestKind, text: &str) -> Vec<Dep> {
    match kind {
        ManifestKind::CargoToml => parse_cargo(text),
        ManifestKind::PyProject => parse_pyproject(text),
        ManifestKind::Requirements => parse_requirements(text),
        ManifestKind::PackageJson => parse_package_json(text),
        ManifestKind::GoMod => parse_go_mod(text),
        ManifestKind::VcpkgJson => parse_vcpkg(text),
        ManifestKind::ConanTxt | ManifestKind::ConanPy => parse_conan(kind, text),
    }
}

fn string_inner(span: std::ops::Range<usize>) -> (usize, usize) {
    (span.start + 1, span.end - 1)
}

fn parse_cargo(text: &str) -> Vec<Dep> {
    use toml_edit::{Document, Item, Value};
    let Ok(doc) = Document::parse(text) else {
        return Vec::new();
    };
    let index = LineIndex::new(text);
    let mut out = Vec::new();
    let mut tables: Vec<(String, &toml_edit::Table)> = Vec::new();
    let root = doc.as_table();
    for s in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(t) = root.get(s).and_then(Item::as_table) {
            tables.push((s.to_string(), t));
        }
    }
    if let Some(w) = root.get("workspace").and_then(Item::as_table)
        && let Some(t) = w.get("dependencies").and_then(Item::as_table)
    {
        tables.push(("workspace.dependencies".into(), t));
    }
    if let Some(t) = root.get("target").and_then(Item::as_table) {
        for (_, cfg) in t.iter() {
            if let Some(cfg) = cfg.as_table() {
                for s in ["dependencies", "dev-dependencies", "build-dependencies"] {
                    if let Some(d) = cfg.get(s).and_then(Item::as_table) {
                        tables.push((s.to_string(), d));
                    }
                }
            }
        }
    }
    for (section, table) in tables {
        for (key, item) in table.iter() {
            // PKG-07: path, git and alternative-registry dependencies are not on crates.io.
            let foreign = |has: &dyn Fn(&str) -> bool| {
                ["path", "git", "registry", "registry-index"]
                    .iter()
                    .any(|k| has(k))
            };
            let (version, name) = match item {
                Item::Value(Value::String(s)) => (s.span(), key.to_string()),
                Item::Value(Value::InlineTable(t)) if foreign(&|k| t.contains_key(k)) => continue,
                Item::Table(t) if foreign(&|k| t.contains_key(k)) => continue,
                Item::Value(Value::InlineTable(t)) => (
                    t.get("version").and_then(|v| v.as_str().and(v.span())),
                    t.get("package")
                        .and_then(Value::as_str)
                        .unwrap_or(key)
                        .to_string(),
                ),
                Item::Table(t) => (
                    t.get("version")
                        .and_then(Item::as_value)
                        .and_then(|v| v.as_str().and(v.span())),
                    t.get("package")
                        .and_then(Item::as_str)
                        .unwrap_or(key)
                        .to_string(),
                ),
                _ => continue,
            };
            let Some(span) = version else { continue };
            // A string may be a literal one ('..') or basic (".."): both have one quote each side.
            let (a, b) = string_inner(span);
            out.push(dep(&index, &name, &section, a, b, text));
        }
    }
    out.sort_by_key(|d| (d.line, d.start));
    out
}

/// A PEP 508 requirement: the byte range of its version specifier within `s`, and the name.
pub fn pep508(s: &str) -> Option<(String, usize, usize)> {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*([A-Za-z0-9][A-Za-z0-9._-]*)\s*(?:\[[^\]]*\])?\s*").unwrap()
    });
    let c = HEAD.captures(s)?;
    let name = c[1].to_string();
    let after = c.get(0)?.end();
    let rest = &s[after..];
    if rest.starts_with('@') {
        return None;
    }
    let spec_end = after + rest.find(';').unwrap_or(rest.len());
    let spec = &s[after..spec_end];
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Some((name, after, after));
    }
    let lead = spec.len() - spec.trim_start().len();
    let (mut a, mut b) = (after + lead, after + lead + trimmed.len());
    // Parentheses around the specifier belong to the syntax.
    if trimmed.starts_with('(') && trimmed.ends_with(')') {
        a += 1;
        b -= 1;
    }
    Some((name, a, b))
}

fn arr(i: Option<&Item>) -> Option<&toml_edit::Array> {
    i.and_then(Item::as_array)
}

fn parse_pyproject(text: &str) -> Vec<Dep> {
    use toml_edit::{Document, Value};
    let Ok(doc) = Document::parse(text) else {
        return Vec::new();
    };
    let index = LineIndex::new(text);
    let mut out = Vec::new();
    let mut arrays: Vec<(String, &toml_edit::Array)> = Vec::new();
    let root = doc.as_table();
    if let Some(p) = root.get("project").and_then(Item::as_table_like) {
        if let Some(a) = arr(p.get("dependencies")) {
            arrays.push(("dependencies".into(), a));
        }
        if let Some(o) = p.get("optional-dependencies").and_then(Item::as_table_like) {
            for (k, v) in o.iter() {
                if let Some(a) = v.as_array() {
                    arrays.push((format!("extra:{k}"), a));
                }
            }
        }
    }
    if let Some(g) = root.get("dependency-groups").and_then(Item::as_table_like) {
        for (k, v) in g.iter() {
            if let Some(a) = v.as_array() {
                arrays.push((format!("group:{k}"), a));
            }
        }
    }
    if let Some(a) = root
        .get("tool")
        .and_then(Item::as_table_like)
        .and_then(|t| t.get("uv"))
        .and_then(Item::as_table_like)
        .and_then(|u| arr(u.get("dev-dependencies")))
    {
        arrays.push(("group:dev".into(), a));
    }
    for (section, a) in arrays {
        for v in a.iter() {
            let Value::String(s) = v else { continue };
            let Some(span) = s.span() else { continue };
            let (a0, b0) = string_inner(span);
            let Some((name, rs, re)) = pep508(&text[a0..b0]) else {
                continue;
            };
            out.push(dep(&index, &name, &section, a0 + rs, a0 + re, text));
        }
    }
    // pixi: `[pypi-dependencies] name = ">=1"`.
    let pixi = root
        .get("pypi-dependencies")
        .and_then(Item::as_table)
        .or_else(|| {
            root.get("tool")
                .and_then(Item::as_table_like)
                .and_then(|t| t.get("pixi"))
                .and_then(Item::as_table)
                .and_then(|p| p.get("pypi-dependencies"))
                .and_then(Item::as_table)
        });
    if let Some(t) = pixi {
        for (k, item) in t.iter() {
            if let Some(Value::String(s)) = item.as_value()
                && let Some(span) = s.span()
            {
                let (a0, b0) = string_inner(span);
                out.push(dep(&index, k, "pypi-dependencies", a0, b0, text));
            }
        }
    }
    out.sort_by_key(|d| (d.line, d.start));
    out
}

fn parse_requirements(text: &str) -> Vec<Dep> {
    let mut out = Vec::new();
    let mut offset = 0;
    let index = LineIndex::new(text);
    for raw in text.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        let code = line.split(" #").next().unwrap_or(line);
        let t = code.trim_start();
        if t.is_empty() || t.starts_with(['#', '-', '.', '/']) || t.contains("://") {
            continue;
        }
        if let Some((name, a, b)) = pep508(code) {
            out.push(dep(
                &index,
                &name,
                "dependencies",
                start + a,
                start + b,
                text,
            ));
        }
    }
    out
}

// ---- a small JSON reader with positions -------------------------------------------

#[derive(Debug, Clone)]
pub enum J {
    Str {
        start: usize,
        end: usize,
        val: String,
    },
    Obj {
        start: usize,
        end: usize,
        members: Vec<(String, usize, usize, J)>,
    },
    Arr {
        start: usize,
        end: usize,
        items: Vec<J>,
    },
    Other {
        start: usize,
        end: usize,
    },
}

impl J {
    pub fn span(&self) -> (usize, usize) {
        match self {
            J::Str { start, end, .. }
            | J::Obj { start, end, .. }
            | J::Arr { start, end, .. }
            | J::Other { start, end } => (*start, *end),
        }
    }
    pub fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj { members, .. } => members.iter().find(|m| m.0 == key).map(|m| &m.3),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            J::Str { val, .. } => Some(val),
            _ => None,
        }
    }
}

struct JReader<'a> {
    b: &'a [u8],
    t: &'a str,
    i: usize,
    depth: usize,
}

impl JReader<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() {
            match self.b[self.i] {
                b' ' | b'\t' | b'\r' | b'\n' => self.i += 1,
                // Comments (tsconfig-like files; package.json has none, harmless).
                b'/' if self.b.get(self.i + 1) == Some(&b'/') => {
                    while self.i < self.b.len() && self.b[self.i] != b'\n' {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
    }
    fn string(&mut self) -> Option<(usize, usize, String)> {
        let start = self.i;
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut val = String::new();
        let mut run = self.i;
        while self.i < self.b.len() {
            match self.b[self.i] {
                b'"' => {
                    val.push_str(&self.t[run..self.i]);
                    self.i += 1;
                    return Some((start, self.i, val));
                }
                b'\\' => {
                    val.push_str(&self.t[run..self.i]);
                    // PKG-04: decode the escaped character from the str, not the byte, so a
                    // multi-byte character never leaves `i` inside it.
                    let ch = self.t.get(self.i + 1..)?.chars().next()?;
                    match ch {
                        'n' => val.push('\n'),
                        't' => val.push('\t'),
                        'r' => val.push('\r'),
                        'b' => val.push('\u{8}'),
                        'f' => val.push('\u{c}'),
                        'u' => {
                            let hex = self.t.get(self.i + 2..self.i + 6)?;
                            val.push(
                                char::from_u32(u32::from_str_radix(hex, 16).ok()?).unwrap_or('?'),
                            );
                            self.i += 4;
                        }
                        other => val.push(other),
                    }
                    self.i += 1 + ch.len_utf8();
                    run = self.i;
                }
                _ => self.i += 1,
            }
        }
        None
    }
    /// PKG-03: nesting is bounded so a hostile file cannot overflow the stack.
    fn value(&mut self) -> Option<J> {
        if self.depth >= 128 {
            return None;
        }
        self.depth += 1;
        let r = self.value_inner();
        self.depth -= 1;
        r
    }
    fn value_inner(&mut self) -> Option<J> {
        self.ws();
        let start = self.i;
        match *self.b.get(self.i)? {
            b'"' => {
                let (s, e, v) = self.string()?;
                Some(J::Str {
                    start: s,
                    end: e,
                    val: v,
                })
            }
            b'{' => {
                self.i += 1;
                let mut members = Vec::new();
                loop {
                    self.ws();
                    match *self.b.get(self.i)? {
                        b'}' => {
                            self.i += 1;
                            return Some(J::Obj {
                                start,
                                end: self.i,
                                members,
                            });
                        }
                        b',' => self.i += 1,
                        _ => {
                            let (ks, ke, k) = self.string()?;
                            self.ws();
                            if *self.b.get(self.i)? != b':' {
                                return None;
                            }
                            self.i += 1;
                            let v = self.value()?;
                            members.push((k, ks, ke, v));
                        }
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    match *self.b.get(self.i)? {
                        b']' => {
                            self.i += 1;
                            return Some(J::Arr {
                                start,
                                end: self.i,
                                items,
                            });
                        }
                        b',' => self.i += 1,
                        _ => items.push(self.value()?),
                    }
                }
            }
            _ => {
                while self.i < self.b.len()
                    && !matches!(
                        self.b[self.i],
                        b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t'
                    )
                {
                    self.i += 1;
                }
                (self.i > start).then_some(J::Other { start, end: self.i })
            }
        }
    }
}

pub fn json_parse(text: &str) -> Option<J> {
    let mut r = JReader {
        b: text.as_bytes(),
        t: text,
        i: 0,
        depth: 0,
    };
    r.value()
}

fn parse_package_json(text: &str) -> Vec<Dep> {
    let Some(root) = json_parse(text) else {
        return Vec::new();
    };
    let index = LineIndex::new(text);
    let mut out = Vec::new();
    for section in [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ] {
        if let Some(J::Obj { members, .. }) = root.get(section) {
            for (name, _, _, v) in members {
                if let J::Str { start, end, .. } = v {
                    out.push(dep(&index, name, section, start + 1, end - 1, text));
                }
            }
        }
    }
    out.sort_by_key(|d| (d.line, d.start));
    out
}

fn parse_vcpkg(text: &str) -> Vec<Dep> {
    let Some(root) = json_parse(text) else {
        return Vec::new();
    };
    let index = LineIndex::new(text);
    let mut out = Vec::new();
    for (section, key) in [("dependencies", "version>="), ("overrides", "version")] {
        let Some(J::Arr { items, .. }) = root.get(section) else {
            continue;
        };
        for it in items {
            match it {
                J::Str { start, val, .. } if section == "dependencies" => {
                    let mut d = dep(&index, val, section, start + 1, start + 1, text);
                    d.req = String::new();
                    out.push(d);
                }
                J::Obj { .. } => {
                    let (Some(name), Some(J::Str { start, end, .. })) =
                        (it.get("name").and_then(J::as_str), it.get(key))
                    else {
                        continue;
                    };
                    let mut d = dep(&index, name, section, start + 1, end - 1, text);
                    d.floor = section == "dependencies";
                    out.push(d);
                }
                _ => {}
            }
        }
    }
    out.sort_by_key(|d| (d.line, d.start));
    out
}

fn parse_go_mod(text: &str) -> Vec<Dep> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(\s*(?:require\s+)?)(\S+)(\s+)(v\S+)(\s*//\s*indirect)?").unwrap()
    });
    let mut out = Vec::new();
    let mut in_block = false;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if in_block && t.starts_with(')') {
            in_block = false;
            continue;
        }
        let candidate = if in_block {
            !t.is_empty() && !t.starts_with("//")
        } else if t.starts_with("require") {
            if t.trim_start_matches("require")
                .trim_start()
                .starts_with('(')
            {
                in_block = true;
                continue;
            }
            true
        } else {
            false
        };
        if !candidate {
            continue;
        }
        let Some(c) = LINE.captures(line) else {
            continue;
        };
        let ver = c.get(4).unwrap();
        let start = line[..ver.start()].chars().count();
        out.push(Dep {
            name: c[2].to_string(),
            req: ver.as_str().to_string(),
            line: n,
            start,
            end: start + ver.as_str().chars().count(),
            section: "require".into(),
            floor: true,
            indirect: c.get(5).is_some(),
        });
    }
    out
}

fn parse_conan(kind: ManifestKind, text: &str) -> Vec<Dep> {
    static REF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"([A-Za-z0-9_.+-]+)/(\[[^\]]*\]|[^\s@#"'\]\[,)]+)"#).unwrap()
    });
    let mut out = Vec::new();
    let mut section = String::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if kind == ManifestKind::ConanTxt {
            if t.starts_with('[') {
                section = t.trim_matches(['[', ']']).to_string();
                continue;
            }
            if section != "requires" && section != "tool_requires" && section != "build_requires"
                || t.starts_with('#')
                || t.is_empty()
            {
                continue;
            }
        } else if !(t.contains("requires") && t.contains('"')
            || t.contains("requires") && t.contains('\''))
        {
            continue;
        }
        let Some(c) = REF.captures(line) else {
            continue;
        };
        let ver = c.get(2).unwrap();
        let start = line[..ver.start()].chars().count();
        out.push(Dep {
            name: c[1].to_string(),
            req: ver.as_str().to_string(),
            line: n,
            start,
            end: start + ver.as_str().chars().count(),
            section: if section.is_empty() {
                "requires".into()
            } else {
                section.clone()
            },
            floor: false,
            indirect: false,
        });
    }
    out
}

// ---- completion spots -----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    /// A package name being typed; `col` is where it starts.
    Name { prefix: String, col: usize },
    /// A version being typed for `name`.
    Version {
        name: String,
        prefix: String,
        col: usize,
    },
}

fn chars_before(line: &str, col: usize) -> String {
    line.chars().take(col).collect()
}

/// The completion spot at line `l`, column `col` of a manifest (Cargo is `designer::ide::crates`).
pub fn spot(kind: ManifestKind, lines: &[String], l: usize, col: usize) -> Option<Spot> {
    let line = lines.get(l)?;
    let before = chars_before(line, col);
    match kind {
        ManifestKind::CargoToml => None,
        ManifestKind::PackageJson => {
            if !in_json_section(
                lines,
                l,
                &[
                    "dependencies",
                    "devDependencies",
                    "peerDependencies",
                    "optionalDependencies",
                ],
            ) {
                return None;
            }
            static VER: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r#"^\s*"([^"]+)"\s*:\s*"([^"]*)$"#).unwrap());
            static NAME: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r#"^\s*"([^"]*)$"#).unwrap());
            if let Some(c) = VER.captures(&before) {
                let prefix = c[2].to_string();
                return Some(Spot::Version {
                    name: c[1].to_string(),
                    col: col - prefix.chars().count(),
                    prefix,
                });
            }
            let c = NAME.captures(&before)?;
            Some(Spot::Name {
                prefix: c[1].to_string(),
                col: col - c[1].chars().count(),
            })
        }
        ManifestKind::VcpkgJson => {
            static VER: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r#""version(?:>=)?"\s*:\s*"([^"]*)$"#).unwrap());
            static NAME_KEY: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r#""name"\s*:\s*"([^"]+)""#).unwrap());
            if let Some(c) = VER.captures(&before) {
                let name = (l.saturating_sub(4)..=l.min(lines.len().checked_sub(1)?))
                    .rev()
                    .find_map(|i| NAME_KEY.captures(&lines[i]).map(|c| c[1].to_string()))?;
                let prefix = c[1].to_string();
                return Some(Spot::Version {
                    name,
                    col: col - prefix.chars().count(),
                    prefix,
                });
            }
            if !in_json_section(lines, l, &["dependencies"]) {
                return None;
            }
            static NAME: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r#"^\s*(?:\{\s*"name"\s*:\s*)?"([^"]*)$"#).unwrap());
            let c = NAME.captures(&before)?;
            Some(Spot::Name {
                prefix: c[1].to_string(),
                col: col - c[1].chars().count(),
            })
        }
        ManifestKind::Requirements => py_spot(&before, col),
        ManifestKind::PyProject => {
            // Inside a string of a dependency array.
            if before.matches('"').count().is_multiple_of(2)
                && before.matches('\'').count().is_multiple_of(2)
            {
                return None;
            }
            let quote = if before.matches('"').count() % 2 == 1 {
                '"'
            } else {
                '\''
            };
            let q = before.rfind(quote)?;
            let inner = &before[q + 1..];
            let head = &before[..q];
            if !head.trim_end().ends_with(['[', ',']) && !head.trim().is_empty() {
                return None;
            }
            if !in_py_dependency_array(lines, l) {
                return None;
            }
            py_spot(inner, col)
        }
        ManifestKind::GoMod => {
            static VER: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^\s*(?:require\s+)?(\S+)\s+(v?\S*)$").unwrap());
            let c = VER.captures(&before)?;
            let prefix = c[2].to_string();
            Some(Spot::Version {
                name: c[1].to_string(),
                col: col - prefix.chars().count(),
                prefix,
            })
        }
        ManifestKind::ConanTxt => {
            let section = lines[..=l]
                .iter()
                .rev()
                .map(|s| s.trim())
                .find(|s| s.starts_with('['))?;
            if section != "[requires]" && section != "[tool_requires]" {
                return None;
            }
            static VER: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^\s*([A-Za-z0-9_.+-]+)/([^\s@]*)$").unwrap());
            static NAME: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^(\s*)([A-Za-z0-9_.+-]*)$").unwrap());
            if let Some(c) = VER.captures(&before) {
                let prefix = c[2].to_string();
                return Some(Spot::Version {
                    name: c[1].to_string(),
                    col: col - prefix.chars().count(),
                    prefix,
                });
            }
            let c = NAME.captures(&before)?;
            Some(Spot::Name {
                prefix: c[2].to_string(),
                col: c[1].chars().count(),
            })
        }
        ManifestKind::ConanPy => {
            static VER: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r#"requires.*["']([A-Za-z0-9_.+-]+)/([^\s@"']*)$"#).unwrap()
            });
            let c = VER.captures(&before)?;
            let prefix = c[2].to_string();
            Some(Spot::Version {
                name: c[1].to_string(),
                col: col - prefix.chars().count(),
                prefix,
            })
        }
    }
}

/// `requests>=2.` -> a version after the operator; `req` -> a name.  `col` is the column after `inner`.
fn py_spot(inner: &str, col: usize) -> Option<Spot> {
    static VER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*([A-Za-z0-9][A-Za-z0-9._-]*)\s*(?:\[[^\]]*\])?\s*(?:===|==|~=|>=|<=|!=|>|<)\s*([0-9A-Za-z.!+*-]*)$").unwrap()
    });
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(\s*)([A-Za-z0-9][A-Za-z0-9._-]*)?$").unwrap());
    if let Some(c) = VER.captures(inner) {
        let prefix = c[2].to_string();
        return Some(Spot::Version {
            name: c[1].to_string(),
            col: col - prefix.chars().count(),
            prefix,
        });
    }
    let c = NAME.captures(inner)?;
    let prefix = c.get(2).map_or("", |m| m.as_str()).to_string();
    Some(Spot::Name {
        col: col - prefix.chars().count(),
        prefix,
    })
}

fn in_json_section(lines: &[String], l: usize, keys: &[&str]) -> bool {
    for i in (0..l).rev() {
        let t = lines[i].trim();
        if t.starts_with('}') {
            return false;
        }
        if let Some(rest) = t.strip_prefix('"') {
            let key = rest.split('"').next().unwrap_or("");
            if keys.contains(&key) && (t.ends_with('{') || t.ends_with('[')) {
                return true;
            }
        }
        if t.starts_with(']') {
            return false;
        }
    }
    false
}

fn in_py_dependency_array(lines: &[String], l: usize) -> bool {
    static OPEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*([A-Za-z0-9_.-]+)\s*=\s*\[").unwrap());
    // The line itself may open the array.
    for i in (0..=l).rev() {
        let t = lines[i].trim();
        if let Some(c) = OPEN.captures(&lines[i]) {
            let key = c[1].to_string();
            let closed_here =
                i != l && t.ends_with(']') && t.matches('[').count() <= t.matches(']').count();
            if closed_here {
                return false;
            }
            let header = lines[..i]
                .iter()
                .rev()
                .map(|s| s.trim())
                .find(|s| s.starts_with('['));
            let h = header.unwrap_or("");
            return key == "dependencies"
                && (h.is_empty() || h == "[project]" || h.contains("tool.pixi"))
                || key == "dev-dependencies"
                || h.contains("optional-dependencies")
                || h.contains("dependency-groups");
        }
        if i != l
            && (t.starts_with('[') && !t.starts_with("[\"") && !t.starts_with("['")
                || t == "]" && false)
        {
            return false;
        }
    }
    false
}

// ---- edits ------------------------------------------------------------------------

/// What to add.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddSpec {
    pub name: String,
    /// The requirement as the manifest writes it (`1.0`, `^4.17.21`, `>=2.31`, `v1.8.1`); empty: none.
    pub req: String,
    /// Where: `dependencies`, `dev-dependencies`, `build-dependencies` (Cargo);
    /// `dependencies`, `devDependencies`, `peerDependencies` (npm); `dependencies`,
    /// `extra:<name>`, `group:<name>` (Python); `dependencies` (vcpkg, Conan, Go).
    pub section: String,
    /// Cargo features, vcpkg features.
    pub features: Vec<String>,
}

/// The manifest `text` with `spec` added (or its version changed when it is already there).
pub fn add_dependency(kind: ManifestKind, text: &str, spec: &AddSpec) -> Result<String, String> {
    match kind {
        ManifestKind::CargoToml => add_cargo(text, spec),
        ManifestKind::PyProject => add_pyproject(text, spec),
        ManifestKind::Requirements => add_requirements(text, spec),
        ManifestKind::PackageJson => add_package_json(text, spec),
        ManifestKind::GoMod => add_go_mod(text, spec),
        ManifestKind::VcpkgJson => add_vcpkg(text, spec),
        ManifestKind::ConanTxt => add_conan_txt(text, spec),
        ManifestKind::ConanPy => Err("Add the reference to conanfile.py by hand: its requirements() method is code, not data.".into()),
    }
}

/// The text of `doc` in the line ends and byte order mark of `original` (KIT-02).
/// Twin: forge-kit/src/codegen.rs `toml_roundtrip` (forge-pkg cannot depend on forge-kit).
fn toml_roundtrip(original: &str, doc: &toml_edit::DocumentMut) -> String {
    let mut text = doc.to_string();
    if original.contains("\r\n") {
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if original.starts_with('\u{FEFF}') {
        text.insert(0, '\u{FEFF}');
    }
    text
}

fn add_cargo(text: &str, spec: &AddSpec) -> Result<String, String> {
    use toml_edit::{Array, DocumentMut, Item, Table, Value};
    let mut doc: DocumentMut = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse()
        .map_err(|e: toml_edit::TomlError| e.to_string())?;
    let section = if spec.section.is_empty() {
        "dependencies"
    } else {
        spec.section.as_str()
    };
    // A virtual manifest (a workspace root without a package) takes no
    // `[dependencies]`: the dependency goes to `[workspace.dependencies]` (PKG-23).
    let virtual_root = doc.get("package").is_none() && doc.get("workspace").is_some();
    let ws_table = virtual_root && section == "dependencies";
    if ws_table {
        let ws = doc["workspace"]
            .as_table_like_mut()
            .ok_or("[workspace] is not a table")?;
        if ws.get("dependencies").is_none() {
            ws.insert("dependencies", Item::Table(Table::new()));
        }
    } else if doc.get(section).is_none() {
        doc[section] = Item::Table(Table::new());
    }
    let table = if ws_table {
        doc["workspace"]["dependencies"].as_table_like_mut()
    } else {
        doc[section].as_table_like_mut()
    }
    .ok_or_else(|| format!("[{section}] is not a table"))?;
    if let Some(t) = table.get(&spec.name).and_then(|i| i.as_table_like())
        && t.get("workspace")
            .is_some_and(|w| w.as_bool() == Some(true))
    {
        return Err(format!(
            "{} takes its version from the workspace: change it in [workspace.dependencies] of the workspace's Cargo.toml.",
            spec.name
        ));
    }
    let version = if spec.req.is_empty() {
        "*".to_string()
    } else {
        spec.req.clone()
    };
    let features: Array = spec.features.iter().map(String::as_str).collect();
    match table.get_mut(&spec.name) {
        Some(existing) => {
            // Already there: the version changes in place, the rest (comments, features) stays.
            match existing {
                Item::Value(Value::String(s)) => {
                    let dec = s.decor().clone();
                    let mut v = Value::from(version.as_str());
                    *v.decor_mut() = dec;
                    if spec.features.is_empty() {
                        *existing = Item::Value(v);
                    } else {
                        let mut t = toml_edit::InlineTable::new();
                        t.insert("version", Value::from(version.as_str()));
                        t.insert("features", Value::Array(features));
                        *t.decor_mut() = v.decor().clone();
                        *existing = Item::Value(Value::InlineTable(t));
                    }
                }
                other => {
                    if let Some(t) = other.as_table_like_mut() {
                        t.insert("version", Item::Value(Value::from(version.as_str())));
                        if !spec.features.is_empty() {
                            t.insert("features", Item::Value(Value::Array(features)));
                        }
                    }
                }
            }
        }
        None => {
            if spec.features.is_empty() {
                table.insert(&spec.name, Item::Value(Value::from(version.as_str())));
            } else {
                let mut t = toml_edit::InlineTable::new();
                t.insert("version", Value::from(version.as_str()));
                t.insert("features", Value::Array(features));
                table.insert(&spec.name, Item::Value(Value::InlineTable(t)));
            }
        }
    }
    Ok(toml_roundtrip(text, &doc))
}

fn pep_line(spec: &AddSpec) -> Result<String, String> {
    let r = spec.req.trim();
    // A bare version (`2.31`) would glue onto the name: `requests2.31` (PKG-24).
    let req = match r.chars().next() {
        None => String::new(),
        Some(c) if c.is_ascii_digit() => format!("=={r}"),
        Some('=' | '<' | '>' | '~' | '!' | '@' | '(' | ';') => spec.req.clone(),
        Some(_) => {
            return Err(format!(
                "`{r}` is not a version requirement (use ==, >=, ~= ...)"
            ));
        }
    };
    let extras = if spec.features.is_empty() {
        String::new()
    } else {
        format!("[{}]", spec.features.join(","))
    };
    Ok(format!("{}{}{}", spec.name, extras, req))
}

fn add_pyproject(text: &str, spec: &AddSpec) -> Result<String, String> {
    use toml_edit::{Array, DocumentMut, Item, Table, Value};
    let mut doc: DocumentMut = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse()
        .map_err(|e: toml_edit::TomlError| e.to_string())?;
    let is_pixi = doc.get("pypi-dependencies").is_some()
        || doc.get("project").is_none() && doc.get("dependencies").is_some()
        || doc.get("workspace").is_some() && doc.get("project").is_none();
    if is_pixi {
        if doc.get("pypi-dependencies").is_none() {
            doc["pypi-dependencies"] = Item::Table(Table::new());
        }
        let t = doc["pypi-dependencies"]
            .as_table_like_mut()
            .ok_or("pypi-dependencies is not a table")?;
        let req = if spec.req.is_empty() {
            "*".to_string()
        } else {
            spec.req.clone()
        };
        t.insert(&spec.name, Item::Value(Value::from(req)));
        return Ok(toml_roundtrip(text, &doc));
    }
    let (path, key): (Vec<&str>, String) = match spec.section.as_str() {
        s if s.starts_with("extra:") => {
            (vec!["project", "optional-dependencies"], s[6..].to_string())
        }
        s if s.starts_with("group:") => (vec!["dependency-groups"], s[6..].to_string()),
        _ => (vec!["project"], "dependencies".to_string()),
    };
    let mut item: &mut Item = doc.as_item_mut();
    for p in &path {
        if item.get(p).is_none() {
            item[p] = Item::Table(Table::new());
        }
        item = &mut item[p];
    }
    if item.get(&key).is_none() {
        item[&key] = Item::Value(Value::Array(Array::new()));
    }
    let arr = item[&key]
        .as_array_mut()
        .ok_or_else(|| format!("{key} is not an array"))?;
    let want = super::registry::pypi_normalize(&spec.name);
    let new = pep_line(spec)?;
    let existing = arr.iter().position(|v| {
        v.as_str()
            .and_then(pep508)
            .is_some_and(|(n, _, _)| super::registry::pypi_normalize(&n) == want)
    });
    match existing {
        Some(i) => {
            let dec = arr.get(i).map(|v| v.decor().clone());
            let mut v = Value::from(new);
            if let Some(d) = dec {
                *v.decor_mut() = d;
            }
            arr.replace(i, v);
        }
        None => {
            let mut v = Value::from(new);
            if let Some(last) = arr.iter().last() {
                // Same layout as the last entry (one per line, indented).
                let (p, s) = (
                    last.decor()
                        .prefix()
                        .and_then(|p| p.as_str())
                        .unwrap_or(" ")
                        .to_string(),
                    last.decor()
                        .suffix()
                        .and_then(|p| p.as_str())
                        .unwrap_or("")
                        .to_string(),
                );
                v.decor_mut()
                    .set_prefix(if p.contains('\n') { p } else { " ".to_string() });
                v.decor_mut().set_suffix(s);
            }
            arr.push_formatted(v);
        }
    }
    Ok(toml_roundtrip(text, &doc))
}

fn add_requirements(text: &str, spec: &AddSpec) -> Result<String, String> {
    let want = super::registry::pypi_normalize(&spec.name);
    let new = pep_line(spec)?;
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if let Some(i) = lines.iter().position(|l| {
        pep508(l).is_some_and(|(n, _, _)| super::registry::pypi_normalize(&n) == want)
            && !l.trim_start().starts_with('#')
    }) {
        let code_len = lines[i]
            .find(" #")
            .map_or(lines[i].len(), |c| lines[i][..c].trim_end().len());
        let comment = lines[i][code_len..].to_string();
        lines[i] = format!("{new}{comment}");
    } else {
        lines.push(new);
    }
    Ok(lines.join("\n") + "\n")
}

/// The indentation unit of a JSON file (two spaces unless the file says otherwise).
fn json_indent(text: &str) -> String {
    text.lines()
        .find_map(|l| {
            let ws: String = l.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            (!ws.is_empty() && !l.trim().is_empty()).then_some(ws)
        })
        .unwrap_or_else(|| "  ".into())
}

fn line_indent_at(text: &str, byte: usize) -> String {
    let ls = text[..byte].rfind('\n').map_or(0, |i| i + 1);
    text[ls..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

/// Inserts `"key": value` into the object at `obj` (an `Obj`), keeping the members sorted
/// when they were, and the file's layout.
fn json_insert_member(text: &str, obj: &J, key: &str, value: &str, sorted: bool) -> String {
    let J::Obj {
        start,
        end,
        members,
    } = obj
    else {
        return text.to_string();
    };
    let unit = json_indent(text);
    if members.is_empty() {
        let base = line_indent_at(text, *start);
        let ins = format!("\n{base}{unit}{}: {value}\n{base}", json_str(key));
        return format!("{}{}{}", &text[..start + 1], ins, &text[*end - 1..]);
    }
    let indent = line_indent_at(text, members[0].1);
    let multiline = text[*start..members[0].1].contains('\n');
    // Before the first member whose key sorts after (when the members are sorted), else after the last.
    let is_sorted = sorted && members.windows(2).all(|w| w[0].0 <= w[1].0);
    if is_sorted && let Some(m) = members.iter().find(|m| m.0.as_str() > key) {
        let ins = if multiline {
            format!("{}: {value},\n{indent}", json_str(key))
        } else {
            format!("{}: {value}, ", json_str(key))
        };
        return format!("{}{}{}", &text[..m.1], ins, &text[m.1..]);
    }
    let last_end = members.last().unwrap().3.span().1;
    let ins = if multiline {
        format!(",\n{indent}{}: {value}", json_str(key))
    } else {
        format!(", {}: {value}", json_str(key))
    };
    format!("{}{}{}", &text[..last_end], ins, &text[last_end..])
}

fn json_push_item(text: &str, arr: &J, item: &str) -> String {
    let J::Arr { start, end, items } = arr else {
        return text.to_string();
    };
    let unit = json_indent(text);
    if items.is_empty() {
        let base = line_indent_at(text, *start);
        return format!(
            "{}\n{base}{unit}{item}\n{base}{}",
            &text[..start + 1],
            &text[*end - 1..]
        );
    }
    let first = items[0].span().0;
    let multiline = text[*start..first].contains('\n');
    let last_end = items.last().unwrap().span().1;
    let ins = if multiline {
        format!(",\n{}{item}", line_indent_at(text, first))
    } else {
        format!(", {item}")
    };
    format!("{}{}{}", &text[..last_end], ins, &text[last_end..])
}

fn add_package_json(text: &str, spec: &AddSpec) -> Result<String, String> {
    let root = json_parse(text).ok_or("package.json is not valid JSON")?;
    let section = if spec.section.is_empty() {
        "dependencies"
    } else {
        spec.section.as_str()
    };
    let req = if spec.req.is_empty() {
        "*"
    } else {
        spec.req.as_str()
    };
    match root.get(section) {
        Some(obj @ J::Obj { members, .. }) => {
            if let Some((_, _, _, J::Str { start, end, .. })) =
                members.iter().find(|m| m.0 == spec.name)
            {
                return Ok(format!(
                    "{}{}{}",
                    &text[..*start],
                    json_str(req),
                    &text[*end..]
                ));
            }
            Ok(json_insert_member(
                text,
                obj,
                &spec.name,
                &json_str(req),
                true,
            ))
        }
        Some(_) => Err(format!("\"{section}\" is not an object")),
        None => {
            let unit = json_indent(text);
            let value = format!(
                "{{\n{unit}{unit}{}: {}\n{unit}}}",
                json_str(&spec.name),
                json_str(req)
            );
            Ok(json_insert_member(text, &root, section, &value, false))
        }
    }
}

fn add_vcpkg(text: &str, spec: &AddSpec) -> Result<String, String> {
    let root = json_parse(text).ok_or("vcpkg.json is not valid JSON")?;
    let item = if spec.features.is_empty() && spec.req.is_empty() {
        json_str(&spec.name)
    } else {
        let mut parts = vec![format!("\"name\": {}", json_str(&spec.name))];
        if !spec.req.is_empty() {
            parts.push(format!("\"version>=\": {}", json_str(&spec.req)));
        }
        if !spec.features.is_empty() {
            parts.push(format!(
                "\"features\": [{}]",
                spec.features
                    .iter()
                    .map(|f| json_str(f))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        format!("{{ {} }}", parts.join(", "))
    };
    match root.get("dependencies") {
        Some(arr @ J::Arr { items, .. }) => {
            for it in items {
                let name = match it {
                    J::Str { val, .. } => Some(val.as_str()),
                    J::Obj { .. } => it.get("name").and_then(J::as_str),
                    _ => None,
                };
                if name == Some(spec.name.as_str()) {
                    let (s, e) = it.span();
                    return Ok(format!("{}{}{}", &text[..s], item, &text[e..]));
                }
            }
            Ok(json_push_item(text, arr, &item))
        }
        Some(_) => Err("\"dependencies\" is not an array".into()),
        None => Ok(json_insert_member(
            text,
            &root,
            "dependencies",
            &format!("[{item}]"),
            false,
        )),
    }
}

fn add_go_mod(text: &str, spec: &AddSpec) -> Result<String, String> {
    if spec.req.is_empty() {
        return Err("A Go module needs a version.".into());
    }
    let existing = parse_go_mod(text);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if let Some(d) = existing.iter().find(|d| d.name == spec.name) {
        let l = &lines[d.line];
        let new: String = l
            .chars()
            .take(d.start)
            .chain(spec.req.chars())
            .chain(l.chars().skip(d.end))
            .collect();
        lines[d.line] = new;
    } else if let Some(open) = lines
        .iter()
        .position(|l| l.trim().starts_with("require") && l.contains('('))
    {
        let close = lines[open..]
            .iter()
            .position(|l| l.trim().starts_with(')'))
            .map_or(lines.len(), |c| open + c);
        lines.insert(close, format!("\t{} {}", spec.name, spec.req));
    } else {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(format!("require {} {}", spec.name, spec.req));
    }
    Ok(lines.join("\n") + "\n")
}

fn add_conan_txt(text: &str, spec: &AddSpec) -> Result<String, String> {
    let entry = if spec.req.is_empty() {
        return Err("A Conan reference needs a version.".into());
    } else {
        format!("{}/{}", spec.name, spec.req)
    };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if let Some(d) = parse_conan(ManifestKind::ConanTxt, text)
        .into_iter()
        .find(|d| d.name == spec.name && d.section == "requires")
    {
        let l = &lines[d.line];
        lines[d.line] = l
            .chars()
            .take(d.start)
            .chain(spec.req.chars())
            .chain(l.chars().skip(d.end))
            .collect();
        return Ok(lines.join("\n") + "\n");
    }
    match lines.iter().position(|l| l.trim() == "[requires]") {
        Some(h) => {
            let mut at = h + 1;
            while at < lines.len() && !lines[at].trim().starts_with('[') {
                at += 1;
            }
            // After the last non-blank line of the section.
            while at > h + 1 && lines[at - 1].trim().is_empty() {
                at -= 1;
            }
            lines.insert(at, entry);
        }
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[requires]".into());
            lines.push(entry);
        }
    }
    Ok(lines.join("\n") + "\n")
}

/// The command line that makes the same change with the ecosystem's tool.
pub fn tool_command(kind: ManifestKind, spec: &AddSpec) -> Option<(String, Vec<String>)> {
    let with_ver = |sep: &str| {
        if spec.req.is_empty() {
            spec.name.clone()
        } else {
            format!("{}{}{}", spec.name, sep, spec.req)
        }
    };
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    Some(match kind {
        ManifestKind::CargoToml => {
            let mut a = s(&["add", &with_ver("@")]);
            match spec.section.as_str() {
                "dev-dependencies" => a.push("--dev".into()),
                "build-dependencies" => a.push("--build".into()),
                _ => {}
            }
            if !spec.features.is_empty() {
                a.extend(["--features".into(), spec.features.join(",")]);
            }
            ("cargo".into(), a)
        }
        ManifestKind::PackageJson => {
            let mut a = s(&["install", &with_ver("@")]);
            match spec.section.as_str() {
                "devDependencies" => a.push("--save-dev".into()),
                "peerDependencies" => a.push("--save-peer".into()),
                "optionalDependencies" => a.push("--save-optional".into()),
                _ => {}
            }
            ("npm".into(), a)
        }
        ManifestKind::PyProject => {
            let mut a = s(&["add"]);
            if let Some(g) = spec.section.strip_prefix("group:") {
                a.extend(["--group".into(), g.into()]);
            } else if let Some(e) = spec.section.strip_prefix("extra:") {
                a.extend(["--optional".into(), e.into()]);
            }
            a.push(pep_line(spec).ok()?);
            ("uv".into(), a)
        }
        ManifestKind::GoMod => ("go".into(), s(&["get", &with_ver("@")])),
        ManifestKind::VcpkgJson => ("vcpkg".into(), s(&["add", "port", &spec.name])),
        _ => return None,
    })
}

/// A unified diff (three lines of context) of the one changed region of `old` -> `new`.
pub fn diff_preview(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    if pre == a.len() && pre == b.len() {
        return "No change.".into();
    }
    let (a_end, b_end) = (a.len() - suf, b.len() - suf);
    let ctx0 = pre.saturating_sub(3);
    let mut out = format!(
        "@@ -{},{} +{},{} @@\n",
        ctx0 + 1,
        (a_end + 3).min(a.len()) - ctx0,
        ctx0 + 1,
        (b_end + 3).min(b.len()) - ctx0
    );
    for l in &a[ctx0..pre] {
        out.push_str(&format!("  {l}\n"));
    }
    for l in &a[pre..a_end] {
        out.push_str(&format!("- {l}\n"));
    }
    for l in &b[pre..b_end] {
        out.push_str(&format!("+ {l}\n"));
    }
    for l in &a[a_end..(a_end + 3).min(a.len())] {
        out.push_str(&format!("  {l}\n"));
    }
    out
}

/// The changed region of `old` -> `new` as one replacement: `(first line, lines replaced, new text of them)`.
/// Applying only this keeps the editor's undo, caret and folding intact.
pub fn minimal_edit(old: &str, new: &str) -> Option<(usize, usize, String)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if pre == a.len() && pre == b.len() {
        return None;
    }
    // The old text has no final newline and everything was appended: there
    // is no line `pre` to insert before, so replace the last line instead (PKG-31).
    let pre = if pre == a.len() && pre > 0 {
        pre - 1
    } else {
        pre
    };
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    Some((pre, a.len() - suf - pre, b[pre..b.len() - suf].join("\n")))
}

/// `text` with the requirement of `d` replaced by `new_req`.
pub fn replace_req(text: &str, d: &Dep, new_req: &str) -> String {
    let mut out = String::with_capacity(text.len() + new_req.len());
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        if n == d.line {
            out.extend(line.chars().take(d.start));
            out.push_str(new_req);
            out.extend(line.chars().skip(d.end));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// PKG-09: keeps the edits whose requirement still stands where it was computed; a stale one is
/// re-located by `(name, section, req)` when exactly one dependency matches, else dropped.
/// Returns the usable edits and how many were skipped.
pub fn revalidate_edits(
    kind: ManifestKind,
    text: &str,
    edits: &[(Dep, String)],
) -> (Vec<(Dep, String)>, usize) {
    let lines: Vec<&str> = text.split('\n').collect();
    let still_there = |d: &Dep| {
        lines.get(d.line).is_some_and(|l| {
            d.end >= d.start
                && l.chars()
                    .skip(d.start)
                    .take(d.end - d.start)
                    .collect::<String>()
                    == d.req
        })
    };
    if edits.iter().all(|(d, _)| still_there(d)) {
        return (edits.to_vec(), 0);
    }
    let fresh = parse(kind, text);
    let mut out = Vec::new();
    let mut skipped = 0;
    for (d, r) in edits {
        if still_there(d) {
            out.push((d.clone(), r.clone()));
            continue;
        }
        let mut m = fresh
            .iter()
            .filter(|f| f.name == d.name && f.section == d.section && f.req == d.req);
        match (m.next(), m.next()) {
            (Some(f), None) => out.push((f.clone(), r.clone())),
            _ => skipped += 1,
        }
    }
    (out, skipped)
}

/// Several replacements at once (one per dependency, any order).
pub fn replace_reqs(text: &str, edits: &[(Dep, String)]) -> String {
    let mut sorted: Vec<&(Dep, String)> = edits.iter().collect();
    // Later positions first, so earlier columns stay valid.
    sorted.sort_by_key(|(d, _)| std::cmp::Reverse((d.line, d.start)));
    let mut t = text.to_string();
    for (d, r) in sorted {
        t = replace_req(&t, d, r);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_json_is_refused_not_overflowed() {
        assert!(json_parse(&"[".repeat(200_000)).is_none());
        assert!(parse(ManifestKind::PackageJson, &"[".repeat(200_000)).is_empty());
        let ok = format!("{}{}", "[".repeat(100), "]".repeat(100));
        assert!(json_parse(&ok).is_some());
    }

    #[test]
    fn json_backslash_before_multibyte_char_does_not_panic() {
        let text = "{\"a\": \"x\\é\", \"dependencies\": {\"b\": \"1.0\"}}";
        assert!(json_parse(text).is_some());
        let deps = parse(ManifestKind::PackageJson, text);
        assert_eq!(deps.len(), 1);
        assert_eq!((deps[0].name.as_str(), deps[0].req.as_str()), ("b", "1.0"));
    }

    #[test]
    fn cargo_path_git_and_registry_deps_are_not_hinted() {
        let t = "[dependencies]\n\
            a = { path = \"../a\", version = \"0.1\" }\n\
            b = { git = \"https://x/b\", version = \"1\" }\n\
            c = { version = \"1\", registry = \"corp\" }\n\
            d = { version = \"1\", registry-index = \"sparse+https://x/\" }\n\
            serde = { version = \"1\", features = [\"derive\"] }\n\
            [dependencies.e]\nversion = \"2\"\npath = \"../e\"\n";
        let deps = parse(ManifestKind::CargoToml, t);
        assert_eq!(deps.len(), 1, "{deps:?}");
        assert_eq!(deps[0].name, "serde");
    }

    #[test]
    fn stale_hint_edits_are_relocated_or_dropped() {
        let old = "[dependencies]\na = \"=1.0.0\"\n";
        let dep = parse(ManifestKind::CargoToml, old).remove(0);
        let edits = vec![(dep, "=1.1.0".to_string())];
        // A line inserted above: the edit follows the dependency.
        let moved = "# new\n[dependencies]\na = \"=1.0.0\"\n";
        let (ok, skipped) = revalidate_edits(ManifestKind::CargoToml, moved, &edits);
        assert_eq!(skipped, 0);
        assert_eq!(
            replace_reqs(moved, &ok),
            "# new\n[dependencies]\na = \"=1.1.0\"\n"
        );
        // The dependency line was deleted: nothing is written.
        let gone = "[dependencies]\n";
        let (ok, skipped) = revalidate_edits(ManifestKind::CargoToml, gone, &edits);
        assert!(ok.is_empty());
        assert_eq!(skipped, 1);
        // Unchanged text passes straight through.
        let (ok, skipped) = revalidate_edits(ManifestKind::CargoToml, old, &edits);
        assert_eq!((ok.len(), skipped), (1, 0));
    }

    const CARGO: &str = r#"[package]
name = "app"
version = "0.1.0"

[dependencies]
serde = "1.0" # keep
tokio = { version = "1.2", features = ["full"] }
local = { path = "../local" }
ws = { workspace = true }
rx = { package = "regex", version = "1.5.0" }

[dev-dependencies.criterion]
version = "0.5.1"
features = ["html"]

[build-dependencies]
cc = '1.0.79'

[target.'cfg(windows)'.dependencies]
winapi = "0.3"
"#;

    fn reqs(kind: ManifestKind, text: &str) -> Vec<(String, String, usize, String)> {
        parse(kind, text)
            .into_iter()
            .map(|d| (d.name, d.req, d.line, d.section))
            .collect()
    }

    #[test]
    fn cargo_dependencies_and_positions() {
        let d = parse(ManifestKind::CargoToml, CARGO);
        let names: Vec<(&str, &str)> = d
            .iter()
            .map(|d| (d.name.as_str(), d.req.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("serde", "1.0"),
                ("tokio", "1.2"),
                ("regex", "1.5.0"),
                ("criterion", "0.5.1"),
                ("cc", "1.0.79"),
                ("winapi", "0.3")
            ]
        );
        let serde = &d[0];
        let line: String = CARGO
            .lines()
            .nth(serde.line)
            .unwrap()
            .chars()
            .skip(serde.start)
            .take(serde.end - serde.start)
            .collect();
        assert_eq!(line, "1.0");
        assert_eq!(d[3].section, "dev-dependencies");
        let updated = replace_req(CARGO, serde, "1.9");
        assert!(updated.contains("serde = \"1.9\" # keep"));
        let all = replace_reqs(
            CARGO,
            &[
                (d[0].clone(), "1.9".into()),
                (d[1].clone(), "1.40".into()),
                (d[4].clone(), "1.2.0".into()),
            ],
        );
        assert!(
            all.contains("tokio = { version = \"1.40\", features")
                && all.contains("cc = '1.2.0'")
                && all.contains("serde = \"1.9\"")
        );
    }

    #[test]
    fn cargo_add_preserves_comments() {
        let out = add_dependency(
            ManifestKind::CargoToml,
            CARGO,
            &AddSpec {
                name: "anyhow".into(),
                req: "1".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(out.contains("serde = \"1.0\" # keep") && out.contains("anyhow = \"1\""));
        assert_eq!(out.replace("anyhow = \"1\"\n", ""), CARGO);
        let out = add_dependency(
            ManifestKind::CargoToml,
            CARGO,
            &AddSpec {
                name: "clap".into(),
                req: "4".into(),
                section: "dev-dependencies".into(),
                features: vec!["derive".into()],
            },
        )
        .unwrap();
        assert!(
            out.contains("[dev-dependencies]")
                && out.contains("clap = { version = \"4\", features = [\"derive\"] }")
        );
        let out = add_dependency(
            ManifestKind::CargoToml,
            CARGO,
            &AddSpec {
                name: "serde".into(),
                req: "1.0.228".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(out.contains("serde = \"1.0.228\" # keep"));
        let out = add_dependency(
            ManifestKind::CargoToml,
            CARGO,
            &AddSpec {
                name: "tokio".into(),
                req: "1.40".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(out.contains("tokio = { version = \"1.40\", features = [\"full\"] }"));
    }

    const PYPROJECT: &str = r#"[project]
name = "app"
dependencies = [
    "requests>=2.28",   # http
    "Flask[async] == 2.0.1 ; python_version >= '3.8'",
    "numpy",
    "pkg @ https://example.com/pkg.whl",
]

[project.optional-dependencies]
cli = ["click~=8.0"]

[dependency-groups]
dev = ["pytest>=7", {include-group = "lint"}]
"#;

    #[test]
    fn pyproject_dependencies_are_read_with_group_and_line() {
        let r = reqs(ManifestKind::PyProject, PYPROJECT);
        assert_eq!(
            r[0],
            ("requests".into(), ">=2.28".into(), 3, "dependencies".into())
        );
        assert_eq!(r[1].1, "== 2.0.1");
        assert_eq!(r[2], ("numpy".into(), "".into(), 5, "dependencies".into()));
        assert_eq!(
            r[3],
            ("click".into(), "~=8.0".into(), 10, "extra:cli".into())
        );
        assert_eq!(
            r[4],
            ("pytest".into(), ">=7".into(), 13, "group:dev".into())
        );
        assert_eq!(r.len(), 5);
        let d = parse(ManifestKind::PyProject, PYPROJECT);
        let t = replace_req(PYPROJECT, &d[0], ">=2.32");
        assert!(t.contains("\"requests>=2.32\",   # http"));
        assert_eq!(
            pep508("foo (>=1.0)").unwrap().1..pep508("foo (>=1.0)").unwrap().2,
            5..10
        );
    }

    #[test]
    fn pyproject_add_keeps_layout() {
        let out = add_dependency(
            ManifestKind::PyProject,
            PYPROJECT,
            &AddSpec {
                name: "httpx".into(),
                req: ">=0.27".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(
            out.contains("    \"httpx>=0.27\"") && out.contains("\"requests>=2.28\",   # http"),
            "{out}"
        );
        let out = add_dependency(
            ManifestKind::PyProject,
            PYPROJECT,
            &AddSpec {
                name: "ruff".into(),
                req: "".into(),
                section: "group:lint".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(out.contains("lint = [\"ruff\"]"), "{out}");
        let out = add_dependency(
            ManifestKind::PyProject,
            PYPROJECT,
            &AddSpec {
                name: "Requests".into(),
                req: ">=2.32".into(),
                section: "dependencies".into(),
                features: vec!["socks".into()],
            },
        )
        .unwrap();
        assert!(
            out.contains("\"Requests[socks]>=2.32\"") && !out.contains("requests>=2.28"),
            "{out}"
        );
        let out = add_dependency(
            ManifestKind::PyProject,
            PYPROJECT,
            &AddSpec {
                name: "rich".into(),
                req: "".into(),
                section: "extra:cli".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(out.contains("cli = [\"click~=8.0\", \"rich\"]"), "{out}");
    }

    #[test]
    fn requirements_txt_skips_comments_includes_and_vcs_lines() {
        let t = "# deps\nrequests==2.28.0  # pinned\n-r base.txt\nflask>=2.0,<3\n\nnumpy\ngit+https://x/y.git\n";
        let r = reqs(ManifestKind::Requirements, t);
        assert_eq!(
            r.iter()
                .map(|x| (x.0.as_str(), x.1.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("requests", "==2.28.0"),
                ("flask", ">=2.0,<3"),
                ("numpy", "")
            ]
        );
        let out = add_dependency(
            ManifestKind::Requirements,
            t,
            &AddSpec {
                name: "Requests".into(),
                req: "==2.32.0".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            out.contains("requests==2.32.0  # pinned")
                || out.contains("Requests==2.32.0  # pinned")
        );
    }

    const PACKAGE_JSON: &str = r#"{
  "name": "app",
  "version": "1.0.0",
  "scripts": { "test": "jest" },
  "dependencies": {
    "express": "^4.18.2",
    "lodash": "~4.17.1"
  },
  "devDependencies": {
    "jest": "29.7.0"
  }
}
"#;

    #[test]
    fn package_json_dependencies_are_read_and_version_edits_keep_the_layout() {
        let r = reqs(ManifestKind::PackageJson, PACKAGE_JSON);
        assert_eq!(
            r.iter()
                .map(|x| (x.0.as_str(), x.1.as_str(), x.2))
                .collect::<Vec<_>>(),
            vec![
                ("express", "^4.18.2", 5),
                ("lodash", "~4.17.1", 6),
                ("jest", "29.7.0", 9)
            ]
        );
        // Sorted insert, same indent, valid JSON.
        let out = add_dependency(
            ManifestKind::PackageJson,
            PACKAGE_JSON,
            &AddSpec {
                name: "debug".into(),
                req: "^4.3.4".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(
            out.contains("  \"dependencies\": {\n    \"debug\": \"^4.3.4\",\n    \"express\""),
            "{out}"
        );
        serde_json::from_str::<serde_json::Value>(&out).unwrap();
        let out = add_dependency(
            ManifestKind::PackageJson,
            PACKAGE_JSON,
            &AddSpec {
                name: "zod".into(),
                req: "^3.22.0".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(
            out.contains("\"lodash\": \"~4.17.1\",\n    \"zod\": \"^3.22.0\"\n  }"),
            "{out}"
        );
        serde_json::from_str::<serde_json::Value>(&out).unwrap();
        // A new section is made at the end.
        let out = add_dependency(
            ManifestKind::PackageJson,
            PACKAGE_JSON,
            &AddSpec {
                name: "react".into(),
                req: "^18".into(),
                section: "peerDependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["peerDependencies"]["react"], "^18");
        assert_eq!(v["dependencies"]["express"], "^4.18.2");
        // Existing: replaced in place.
        let out = add_dependency(
            ManifestKind::PackageJson,
            PACKAGE_JSON,
            &AddSpec {
                name: "express".into(),
                req: "^5.0.0".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert_eq!(out.replace("^5.0.0", "^4.18.2"), PACKAGE_JSON);
        // Four-space and one-line forms.
        let out = add_dependency(
            ManifestKind::PackageJson,
            "{\n    \"name\": \"a\"\n}\n",
            &AddSpec {
                name: "x".into(),
                req: "1".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert_eq!(
            out,
            "{\n    \"name\": \"a\",\n    \"dependencies\": {\n        \"x\": \"1\"\n    }\n}\n"
        );
        let out = add_dependency(
            ManifestKind::PackageJson,
            "{\"dependencies\":{\"a\":\"1\"}}",
            &AddSpec {
                name: "b".into(),
                req: "2".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert_eq!(out, "{\"dependencies\":{\"a\":\"1\", \"b\": \"2\"}}");
        // Unsorted members keep their order: the new one goes last.
        let out = add_dependency(
            ManifestKind::PackageJson,
            "{\n  \"dependencies\": {\n    \"z\": \"1\",\n    \"a\": \"1\"\n  }\n}",
            &AddSpec {
                name: "m".into(),
                req: "2".into(),
                section: "dependencies".into(),
                features: vec![],
            },
        )
        .unwrap();
        assert!(
            out.contains("\"a\": \"1\",\n    \"m\": \"2\"\n  }"),
            "{out}"
        );
    }

    const GO_MOD: &str = "module example.com/app\n\ngo 1.22\n\nrequire (\n\tgithub.com/gorilla/mux v1.8.0\n\tgolang.org/x/text v0.14.0 // indirect\n)\n\nrequire github.com/spf13/cobra v1.7.0\n";

    #[test]
    fn go_mod_requires_are_read_with_line_and_indirect_flag() {
        let d = parse(ManifestKind::GoMod, GO_MOD);
        assert_eq!(
            d.iter()
                .map(|d| (d.name.as_str(), d.req.as_str(), d.line, d.indirect))
                .collect::<Vec<_>>(),
            vec![
                ("github.com/gorilla/mux", "v1.8.0", 5, false),
                ("golang.org/x/text", "v0.14.0", 6, true),
                ("github.com/spf13/cobra", "v1.7.0", 9, false)
            ]
        );
        let t = replace_req(GO_MOD, &d[0], "v1.8.1");
        assert!(t.contains("\tgithub.com/gorilla/mux v1.8.1\n"));
        let out = add_dependency(
            ManifestKind::GoMod,
            GO_MOD,
            &AddSpec {
                name: "github.com/rs/zerolog".into(),
                req: "v1.33.0".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            out.contains(
                "\tgolang.org/x/text v0.14.0 // indirect\n\tgithub.com/rs/zerolog v1.33.0\n)"
            ),
            "{out}"
        );
        let out = add_dependency(
            ManifestKind::GoMod,
            "module m\n\ngo 1.22\n",
            &AddSpec {
                name: "a.io/b".into(),
                req: "v1.0.0".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.ends_with("\nrequire a.io/b v1.0.0\n"), "{out}");
        let out = add_dependency(
            ManifestKind::GoMod,
            GO_MOD,
            &AddSpec {
                name: "github.com/spf13/cobra".into(),
                req: "v1.8.0".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.contains("require github.com/spf13/cobra v1.8.0\n"));
    }

    const VCPKG: &str = "{\n  \"name\": \"app\",\n  \"dependencies\": [\n    \"zlib\",\n    { \"name\": \"fmt\", \"version>=\": \"9.1.0\" }\n  ],\n  \"overrides\": [\n    { \"name\": \"zlib\", \"version\": \"1.2.13\" }\n  ]\n}\n";

    #[test]
    fn vcpkg_json_dependencies_are_read_with_their_version_floor() {
        let d = parse(ManifestKind::VcpkgJson, VCPKG);
        assert_eq!(
            d.iter()
                .map(|d| (d.name.as_str(), d.req.as_str(), d.floor))
                .collect::<Vec<_>>(),
            vec![
                ("zlib", "", false),
                ("fmt", "9.1.0", true),
                ("zlib", "1.2.13", false)
            ]
        );
        let t = replace_req(VCPKG, &d[1], "11.0.2");
        assert!(t.contains("\"version>=\": \"11.0.2\""));
        let out = add_dependency(
            ManifestKind::VcpkgJson,
            VCPKG,
            &AddSpec {
                name: "boost-asio".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            out.contains(
                "    { \"name\": \"fmt\", \"version>=\": \"9.1.0\" },\n    \"boost-asio\"\n  ]"
            ),
            "{out}"
        );
        serde_json::from_str::<serde_json::Value>(&out).unwrap();
        let out = add_dependency(
            ManifestKind::VcpkgJson,
            VCPKG,
            &AddSpec {
                name: "curl".into(),
                features: vec!["ssl".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.contains("{ \"name\": \"curl\", \"features\": [\"ssl\"] }"));
        serde_json::from_str::<serde_json::Value>(&out).unwrap();
        let out = add_dependency(
            ManifestKind::VcpkgJson,
            "{\n  \"name\": \"a\"\n}\n",
            &AddSpec {
                name: "zlib".into(),
                ..Default::default()
            },
        )
        .unwrap();
        serde_json::from_str::<serde_json::Value>(&out).unwrap();
        assert!(out.contains("\"dependencies\": [\"zlib\"]"));
        let out = add_dependency(
            ManifestKind::VcpkgJson,
            "{\n  \"dependencies\": []\n}\n",
            &AddSpec {
                name: "zlib".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(out, "{\n  \"dependencies\": [\n    \"zlib\"\n  ]\n}\n");
    }

    #[test]
    fn conan_txt_requires_are_read_and_edited() {
        let txt = "[requires]\nzlib/1.2.13\nfmt/[>=9 <11]\nboost/1.83.0@user/channel\n\n[generators]\nCMakeDeps\n";
        let d = parse(ManifestKind::ConanTxt, txt);
        assert_eq!(
            d.iter()
                .map(|d| (d.name.as_str(), d.req.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("zlib", "1.2.13"),
                ("fmt", "[>=9 <11]"),
                ("boost", "1.83.0")
            ]
        );
        let out = add_dependency(
            ManifestKind::ConanTxt,
            txt,
            &AddSpec {
                name: "openssl".into(),
                req: "3.2.0".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            out.contains("boost/1.83.0@user/channel\nopenssl/3.2.0\n\n[generators]"),
            "{out}"
        );
        let out = add_dependency(
            ManifestKind::ConanTxt,
            txt,
            &AddSpec {
                name: "zlib".into(),
                req: "1.3.1".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.contains("zlib/1.3.1\n"));
        let py = "class P(ConanFile):\n    requires = \"zlib/1.2.13\"\n    def requirements(self):\n        self.requires('fmt/10.2.1')\n";
        let d = parse(ManifestKind::ConanPy, py);
        assert_eq!(
            d.iter()
                .map(|d| (d.name.as_str(), d.req.as_str(), d.line))
                .collect::<Vec<_>>(),
            vec![("zlib", "1.2.13", 1), ("fmt", "10.2.1", 3)]
        );
        assert!(add_dependency(ManifestKind::ConanPy, py, &AddSpec::default()).is_err());
    }

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn completion_positions_are_found_in_each_manifest_kind() {
        let l = lines(
            PACKAGE_JSON
                .replace("\"lodash\": \"~4.17.1\"", "\"lod\"")
                .as_str(),
        );
        assert_eq!(
            spot(ManifestKind::PackageJson, &l, 6, 8),
            Some(Spot::Name {
                prefix: "lod".into(),
                col: 5
            })
        );
        let l = lines("{\n  \"dependencies\": {\n    \"express\": \"^4.1\n  }\n}");
        assert_eq!(
            spot(ManifestKind::PackageJson, &l, 2, 22),
            Some(Spot::Version {
                name: "express".into(),
                prefix: "^4.1".into(),
                col: 18
            })
        );
        let l = lines("{\n  \"name\": \"x\n}");
        assert_eq!(spot(ManifestKind::PackageJson, &l, 1, 11), None);
        let l = lines("requests>=2.2\nfla\n");
        assert_eq!(
            spot(ManifestKind::Requirements, &l, 0, 13),
            Some(Spot::Version {
                name: "requests".into(),
                prefix: "2.2".into(),
                col: 10
            })
        );
        assert_eq!(
            spot(ManifestKind::Requirements, &l, 1, 3),
            Some(Spot::Name {
                prefix: "fla".into(),
                col: 0
            })
        );
        let l =
            lines("[project]\nname = \"a\"\ndependencies = [\n    \"req\",\n    \"flask>=2.\n]\n");
        assert_eq!(
            spot(ManifestKind::PyProject, &l, 3, 8),
            Some(Spot::Name {
                prefix: "req".into(),
                col: 5
            })
        );
        assert_eq!(
            spot(ManifestKind::PyProject, &l, 4, 14),
            Some(Spot::Version {
                name: "flask".into(),
                prefix: "2.".into(),
                col: 12
            })
        );
        assert_eq!(
            spot(ManifestKind::PyProject, &l, 1, 9),
            None,
            "name = is not a dependency"
        );
        let l = lines("module m\nrequire (\n\tgithub.com/gorilla/mux v1.\n)\n");
        assert_eq!(
            spot(ManifestKind::GoMod, &l, 2, 28),
            Some(Spot::Version {
                name: "github.com/gorilla/mux".into(),
                prefix: "v1.".into(),
                col: 25
            })
        );
        let l = lines("[requires]\nzl\nzlib/1.\n");
        assert_eq!(
            spot(ManifestKind::ConanTxt, &l, 1, 2),
            Some(Spot::Name {
                prefix: "zl".into(),
                col: 0
            })
        );
        assert_eq!(
            spot(ManifestKind::ConanTxt, &l, 2, 7),
            Some(Spot::Version {
                name: "zlib".into(),
                prefix: "1.".into(),
                col: 5
            })
        );
        let l = lines("{\n  \"dependencies\": [\n    \"zl\n  ]\n}");
        assert_eq!(
            spot(ManifestKind::VcpkgJson, &l, 2, 7),
            Some(Spot::Name {
                prefix: "zl".into(),
                col: 5
            })
        );
    }

    #[test]
    fn manifest_kind_is_detected_from_the_file_name_and_maps_to_its_tools() {
        assert_eq!(
            ManifestKind::detect(Path::new("/p/Cargo.toml")),
            Some(ManifestKind::CargoToml)
        );
        assert_eq!(
            ManifestKind::detect(Path::new("/p/requirements-dev.txt")),
            Some(ManifestKind::Requirements)
        );
        assert_eq!(ManifestKind::detect(Path::new("/p/readme.txt")), None);
        let spec = AddSpec {
            name: "serde".into(),
            req: "1".into(),
            section: "dev-dependencies".into(),
            features: vec!["derive".into()],
        };
        assert_eq!(
            tool_command(ManifestKind::CargoToml, &spec).unwrap().1,
            vec!["add", "serde@1", "--dev", "--features", "derive"]
        );
        assert_eq!(
            tool_command(
                ManifestKind::GoMod,
                &AddSpec {
                    name: "a.io/b".into(),
                    req: "v1.0.0".into(),
                    ..Default::default()
                }
            )
            .unwrap()
            .1,
            vec!["get", "a.io/b@v1.0.0"]
        );
    }

    #[test]
    fn adding_a_dependency_yields_a_minimal_line_diff() {
        let new = add_dependency(
            ManifestKind::GoMod,
            GO_MOD,
            &AddSpec {
                name: "a.io/b".into(),
                req: "v1.0.0".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let d = diff_preview(GO_MOD, &new);
        assert!(d.contains("+ \ta.io/b v1.0.0") && d.contains("  )"), "{d}");
        assert_eq!(minimal_edit(GO_MOD, GO_MOD), None);
        let (line, n, text) = minimal_edit(GO_MOD, &new).unwrap();
        assert_eq!((line, n), (7, 0));
        assert_eq!(text, "\ta.io/b v1.0.0");
    }

    fn spec(name: &str, req: &str) -> AddSpec {
        AddSpec {
            name: name.into(),
            req: req.into(),
            ..Default::default()
        }
    }

    #[test]
    // PKG-31
    fn appending_to_a_text_without_final_newline_adds_a_blank_line_and_the_entry() {
        let old = "module x";
        let new = "module x\n\nrequire a v1\n";
        let (first, count, text) = minimal_edit(old, new).unwrap();
        assert_eq!((first, count), (0, 1));
        assert_eq!(text, new);
    }

    #[test]
    fn pep_line_adds_the_operator() {
        assert_eq!(
            pep_line(&spec("requests", "2.31")).unwrap(),
            "requests==2.31"
        );
        assert_eq!(
            pep_line(&spec("requests", ">=2,<3")).unwrap(),
            "requests>=2,<3"
        );
        assert_eq!(pep_line(&spec("requests", "")).unwrap(), "requests");
        assert!(pep_line(&spec("requests", "latest")).is_err());
    }

    #[test]
    // PKG-23
    fn adding_to_a_virtual_manifest_goes_to_workspace_dependencies() {
        let t = "[workspace]\nmembers = [\"a\"]\n";
        let new = add_dependency(ManifestKind::CargoToml, t, &spec("serde", "1")).unwrap();
        let doc: toml_edit::DocumentMut = new.parse().unwrap();
        assert!(doc.get("dependencies").is_none());
        assert_eq!(
            doc["workspace"]["dependencies"]["serde"].as_str(),
            Some("1")
        );
    }

    #[test]
    // PKG-23
    fn adding_a_workspace_inherited_dependency_is_refused() {
        let t = "[package]\nname = \"x\"\n[dependencies]\nserde = { workspace = true }\n";
        let e = add_dependency(ManifestKind::CargoToml, t, &spec("serde", "1")).unwrap_err();
        assert!(e.contains("workspace"), "{e}");
    }
}
