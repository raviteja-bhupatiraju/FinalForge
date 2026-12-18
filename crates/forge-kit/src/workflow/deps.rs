//! Dependencies, per language:
//!
//! * Rust: `Cargo.toml`'s `[dependencies]`, `[dev-dependencies]` and
//!   `[build-dependencies]` (and their `[target.'cfg(..)'.*]` forms) read
//!   and edited in place (comments and layout kept); crates.io's search
//!   (name, description, downloads) and sparse index (versions, features,
//!   yanked); which dependencies have newer versions.
//! * Nim: `requires` of the `.nimble` file; Nimble's package list
//!   (`packages.json`) searched; versions are the git tags of a
//!   package's repository (`git ls-remote --tags`).
//! * Zig: `.dependencies` of `build.zig.zon` (added with `zig fetch
//!   --save <url>`; each one's pinned ref and hash); versions are the
//!   git tags of its repository.
//!
//! Network lookups go through the IDE's HTTP client ([`super::http_get`]) on worker
//! threads; offline, they answer `None` and nothing else breaks.

use std::path::{Path, PathBuf};

mod python;

use regex::Regex;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value, value};

/// Which table a dependency is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DepKind {
    #[default]
    Normal,
    Dev,
    Build,
}

impl DepKind {
    pub const ALL: [DepKind; 3] = [DepKind::Normal, DepKind::Dev, DepKind::Build];

    pub fn table(self) -> &'static str {
        match self {
            DepKind::Normal => "dependencies",
            DepKind::Dev => "dev-dependencies",
            DepKind::Build => "build-dependencies",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DepKind::Normal => "",
            DepKind::Dev => "dev",
            DepKind::Build => "build",
        }
    }
}

/// Where a dependency comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Registry,
    Path(String),
    Git(String),
    /// `registry = ".."` / `registry-index = ".."`: not crates.io (PKG-07).
    OtherRegistry(String),
    /// `workspace = true`.
    Workspace,
}

/// A dependency of the project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dependency {
    /// The name in the manifest (its key).
    pub name: String,
    /// The crate when renamed (`package = "..."`).
    pub package: Option<String>,
    /// The version requirement (`1.0`, `^0.4`, `>= 1.2`); empty: none.
    pub version: String,
    pub kind: DepKind,
    /// Cargo target predicate (`cfg(windows)`), when present.
    pub target: Option<String>,
    /// Distribution ecosystem and manifest group for Python projects.
    pub group: Option<String>,
    pub features: Vec<String>,
    pub default_features: bool,
    pub optional: bool,
    pub source: Source,
    /// The content hash a lock pins (Zig's `.hash`); empty: none.
    pub hash: String,
}

impl Dependency {
    /// The crate's name on crates.io.
    pub fn crate_name(&self) -> &str {
        self.package.as_deref().unwrap_or(&self.name)
    }

    /// The URL it comes from (a git or archive URL; empty for others).
    pub fn source_url(&self) -> String {
        match &self.source {
            Source::Git(u) => u.clone(),
            _ => String::new(),
        }
    }

    /// The list's row.
    pub fn row(&self) -> String {
        let mut s = format!(
            "{}  {}",
            self.name,
            if self.version.is_empty() {
                "*"
            } else {
                &self.version
            }
        );
        if self.kind != DepKind::Normal {
            s.push_str(&format!("  [{}]", self.kind.label()));
        }
        if let Some(t) = &self.target {
            s.push_str(&format!("  [{t}]"));
        }
        if let Some(group) = &self.group {
            s.push_str(&format!("  [{group}]"));
        }
        match &self.source {
            Source::Path(p) => s.push_str(&format!("  (path {p})")),
            Source::Git(g) => s.push_str(&format!("  (git {g})")),
            Source::OtherRegistry(r) => s.push_str(&format!("  (registry {r})")),
            Source::Workspace => s.push_str("  (workspace)"),
            Source::Registry => {}
        }
        if !self.features.is_empty() {
            s.push_str(&format!("  features: {}", self.features.join(", ")));
        }
        if !self.default_features {
            s.push_str("  (no default features)");
        }
        if self.optional {
            s.push_str("  (optional)");
        }
        if !self.hash.is_empty() {
            // The pinned hash, shortened (`name-ver-xxxxxxxx...`).
            let h = if self.hash.chars().count() > 28 {
                format!("{}...", self.hash.chars().take(28).collect::<String>())
            } else {
                self.hash.clone()
            };
            s.push_str(&format!("  hash {h}"));
        }
        s
    }
}

// ---- Cargo.toml -------------------------------------------------------------------------

/// The dependencies of a `Cargo.toml` text, in file order per table.
pub fn read_cargo(text: &str) -> Vec<Dependency> {
    let Ok(doc) = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<DocumentMut>()
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for kind in DepKind::ALL {
        if let Some(t) = doc.get(kind.table()).and_then(Item::as_table_like) {
            read_table(t, kind, None, &mut out);
        }
    }
    if let Some(targets) = doc.get("target").and_then(Item::as_table_like) {
        for (cfg, t) in targets.iter() {
            for kind in DepKind::ALL {
                if let Some(d) = t.get(kind.table()).and_then(Item::as_table_like) {
                    read_table(d, kind, Some(cfg.to_string()), &mut out);
                }
            }
        }
    }
    out
}

fn read_table(
    t: &dyn toml_edit::TableLike,
    kind: DepKind,
    target: Option<String>,
    out: &mut Vec<Dependency>,
) {
    for (name, item) in t.iter() {
        let mut d = Dependency {
            name: name.to_string(),
            kind,
            target: target.clone(),
            default_features: true,
            ..Default::default()
        };
        if let Some(v) = item.as_str() {
            d.version = v.to_string();
        } else if let Some(tl) = item.as_table_like() {
            let s = |k: &str| tl.get(k).and_then(|v| v.as_str()).map(str::to_string);
            d.version = s("version").unwrap_or_default();
            d.package = s("package");
            d.features = tl
                .get("features")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            d.default_features = tl
                .get("default-features")
                .or_else(|| tl.get("default_features"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            d.optional = tl
                .get("optional")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            d.source = if let Some(p) = s("path") {
                Source::Path(p)
            } else if let Some(g) = s("git") {
                Source::Git(g)
            } else if let Some(r) = s("registry").or_else(|| s("registry-index")) {
                Source::OtherRegistry(r)
            } else if tl.get("workspace").and_then(|v| v.as_bool()) == Some(true) {
                Source::Workspace
            } else {
                Source::Registry
            };
        }
        out.push(d);
    }
}

fn table_mut<'a>(
    doc: &'a mut DocumentMut,
    kind: DepKind,
    target: Option<&str>,
) -> Option<&'a mut dyn toml_edit::TableLike> {
    match target {
        None => doc.get_mut(kind.table()).and_then(Item::as_table_like_mut),
        Some(cfg) => doc
            .get_mut("target")?
            .get_mut(cfg)?
            .get_mut(kind.table())
            .and_then(Item::as_table_like_mut),
    }
}

/// Adds (or replaces) `name = "version"` with `features` in table
/// `kind` of the `Cargo.toml` text.
pub fn add_cargo(
    text: &str,
    name: &str,
    version: &str,
    kind: DepKind,
    features: &[String],
) -> Result<String, String> {
    let mut doc = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<DocumentMut>()
        .map_err(|e| e.to_string())?;
    if doc.get(kind.table()).is_none() {
        doc[kind.table()] = Item::Table(Table::new());
    }
    let t = doc[kind.table()]
        .as_table_like_mut()
        .ok_or_else(|| format!("[{}] is not a table", kind.table()))?;
    let version = version.trim();
    if features.is_empty() {
        t.insert(name, value(version));
    } else {
        let mut it = InlineTable::new();
        it.insert("version", version.into());
        it.insert(
            "features",
            Value::Array(features.iter().map(String::as_str).collect::<Array>()),
        );
        t.insert(name, value(it));
    }
    Ok(crate::codegen::toml_roundtrip(text, &doc))
}

/// Removes dependency `name` from table `kind` (of `target`).
pub fn remove_cargo(
    text: &str,
    name: &str,
    kind: DepKind,
    target: Option<&str>,
) -> Result<String, String> {
    let mut doc = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<DocumentMut>()
        .map_err(|e| e.to_string())?;
    let t = table_mut(&mut doc, kind, target)
        .ok_or_else(|| format!("There is no [{}] table.", kind.table()))?;
    t.remove(name)
        .ok_or_else(|| format!("{name} is not in [{}].", kind.table()))?;
    Ok(crate::codegen::toml_roundtrip(text, &doc))
}

/// Sets the version requirement of `name` (keeping its other keys).
pub fn set_cargo_version(
    text: &str,
    name: &str,
    kind: DepKind,
    target: Option<&str>,
    version: &str,
) -> Result<String, String> {
    let mut doc = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<DocumentMut>()
        .map_err(|e| e.to_string())?;
    let t = table_mut(&mut doc, kind, target)
        .ok_or_else(|| format!("There is no [{}] table.", kind.table()))?;
    let item = t
        .get_mut(name)
        .ok_or_else(|| format!("{name} is not in [{}].", kind.table()))?;
    if item.is_str() {
        *item = value(version);
    } else if let Some(tl) = item.as_table_like_mut() {
        if tl
            .get("workspace")
            .is_some_and(|w| w.as_bool() == Some(true))
        {
            return Err(format!(
                "{name} takes its version from the workspace: change it in [workspace.dependencies] of the workspace's Cargo.toml."
            ));
        }
        tl.insert("version", value(version));
    } else {
        return Err(format!("{name}'s entry is not a version or a table."));
    }
    Ok(crate::codegen::toml_roundtrip(text, &doc))
}

/// Sets `name`'s features and `default-features` (an entry with neither
/// becomes `name = "version"` again).
pub fn set_cargo_features(
    text: &str,
    name: &str,
    kind: DepKind,
    target: Option<&str>,
    features: &[String],
    default_features: bool,
) -> Result<String, String> {
    let mut doc = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<DocumentMut>()
        .map_err(|e| e.to_string())?;
    let t = table_mut(&mut doc, kind, target)
        .ok_or_else(|| format!("There is no [{}] table.", kind.table()))?;
    let item = t
        .get_mut(name)
        .ok_or_else(|| format!("{name} is not in [{}].", kind.table()))?;
    if let Some(v) = item.as_str().map(str::to_string) {
        if features.is_empty() && default_features {
            return Ok(crate::codegen::toml_roundtrip(text, &doc));
        }
        let mut it = InlineTable::new();
        it.insert("version", v.as_str().into());
        *item = value(it);
    }
    let tl = item
        .as_table_like_mut()
        .ok_or_else(|| format!("{name}'s entry is not a version or a table."))?;
    if features.is_empty() {
        tl.remove("features");
    } else {
        tl.insert(
            "features",
            value(features.iter().map(String::as_str).collect::<Array>()),
        );
    }
    tl.remove("default_features");
    if default_features {
        tl.remove("default-features");
    } else {
        tl.insert("default-features", value(false));
    }
    // Only a version left: the short form.
    let only_version = tl.len() == 1 && tl.get("version").and_then(|v| v.as_str()).is_some();
    if only_version {
        let v = tl
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        *item = value(v);
    }
    Ok(crate::codegen::toml_roundtrip(text, &doc))
}

// ---- versions ---------------------------------------------------------------------------

/// A version of a crate in the index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexVersion {
    pub version: String,
    pub yanked: bool,
    /// Its features (`default` included when it has one), sorted.
    pub features: Vec<String>,
}

/// The versions of a sparse index file (one JSON object per line), in
/// the file's order (oldest first).
pub fn parse_index(body: &str) -> Vec<IndexVersion> {
    body.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| {
            let version = v.get("vers")?.as_str()?.to_string();
            let mut features: Vec<String> = Vec::new();
            for key in ["features", "features2"] {
                if let Some(m) = v.get(key).and_then(|f| f.as_object()) {
                    features.extend(m.keys().cloned());
                }
            }
            // Optional dependencies are features too (unless `dep:` hides them).
            if let Some(deps) = v.get("deps").and_then(|d| d.as_array()) {
                let hidden: Vec<String> = v
                    .get("features2")
                    .and_then(|f| f.as_object())
                    .map(|m| {
                        m.values()
                            .flat_map(|x| x.as_array().cloned().unwrap_or_default())
                            .filter_map(|s| {
                                s.as_str()
                                    .and_then(|s| s.strip_prefix("dep:"))
                                    .map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for d in deps {
                    if d.get("optional").and_then(|o| o.as_bool()) == Some(true)
                        && let Some(n) = d.get("name").and_then(|n| n.as_str())
                        && !hidden.iter().any(|h| h == n)
                    {
                        features.push(n.to_string());
                    }
                }
            }
            features.sort();
            features.dedup();
            Some(IndexVersion {
                version,
                yanked: v.get("yanked").and_then(|y| y.as_bool()).unwrap_or(false),
                features,
            })
        })
        .collect()
}

/// `major.minor.patch` and whether there is a pre-release part.
pub fn version_key(v: &str) -> (Vec<u64>, bool) {
    let v = v
        .trim()
        .trim_start_matches(['^', '~', '=', '>', '<', ' '])
        .trim();
    let (core, pre) = v.split_once('-').unwrap_or((v, ""));
    let core = core.split('+').next().unwrap_or(core);
    let mut nums: Vec<u64> = core
        .split('.')
        .map(|n| n.trim().parse().unwrap_or(0))
        .collect();
    nums.resize(3, 0);
    (nums, !pre.is_empty())
}

/// The newest version not yanked, releases before pre-releases.
pub fn newest(versions: &[IndexVersion]) -> Option<&IndexVersion> {
    let live: Vec<&IndexVersion> = versions.iter().filter(|v| !v.yanked).collect();
    let pick = |pre: bool| {
        live.iter()
            .filter(|v| version_key(&v.version).1 == pre)
            .max_by_key(|v| version_key(&v.version).0)
            .copied()
    };
    pick(false).or_else(|| pick(true))
}

/// How a newer version relates to a requirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    /// Within the requirement (`cargo update` takes it).
    Compatible,
    /// A new major (or 0.x minor) version: the requirement must change.
    Breaking,
}

/// Whether `latest` is newer than requirement `req` allows for: `None`
/// when `req` already reaches it (or is not a plain version).
pub fn update_kind(req: &str, latest: &str) -> Option<Update> {
    let r = req.trim();
    if r.is_empty() || r == "*" || r.contains(',') || r.starts_with('<') || r.starts_with('>') {
        return None;
    }
    let explicit = r.trim_start_matches(['^', '~', '=']).split('.').count();
    let (base, _) = version_key(r);
    let (new, pre) = version_key(latest);
    if pre || new <= base {
        return None;
    }
    // Cargo's caret rule: the first non-zero part must match.
    let caret_same = if base[0] > 0 || explicit == 1 {
        new[0] == base[0]
    } else if base[1] > 0 || explicit == 2 {
        new[0] == 0 && new[1] == base[1]
    } else {
        new[0] == 0 && new[1] == 0 && new[2] == base[2]
    };
    if r.starts_with('=') {
        return Some(Update::Breaking);
    }
    if r.starts_with('~') {
        return Some(if new[0] == base[0] && new[1] == base[1] {
            Update::Compatible
        } else {
            Update::Breaking
        });
    }
    Some(if caret_same {
        Update::Compatible
    } else {
        Update::Breaking
    })
}

/// The requirement to write for `latest` keeping `req`'s precision
/// (`1` and `2.3.0` → `2`; `0.4` and `0.5.1` → `0.5`).
pub fn bumped_requirement(req: &str, latest: &str) -> String {
    let prefix: String = req
        .trim()
        .chars()
        .take_while(|c| matches!(c, '^' | '~' | '='))
        .collect();
    let parts = req
        .trim()
        .trim_start_matches(['^', '~', '='])
        .split('.')
        .count()
        .clamp(1, 3);
    let (nums, _) = version_key(latest);
    let mut n = parts;
    // `1` → `2` is fine, but a 0.x crate needs its minor.
    if nums[0] == 0 && n < 2 {
        n = 2;
    }
    format!(
        "{prefix}{}",
        nums[..n]
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".")
    )
}

// ---- crates.io ----------------------------------------------------------------------------

/// A crate found on crates.io.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrateHit {
    pub name: String,
    pub version: String,
    pub description: String,
    pub downloads: u64,
    pub repository: String,
    pub documentation: String,
}

impl CrateHit {
    pub fn row(&self) -> String {
        format!(
            "{}  {}   {} downloads   {}",
            self.name,
            self.version,
            human_count(self.downloads),
            self.description.lines().next().unwrap_or_default()
        )
    }
}

/// `12.3M`, `45.6k`.
pub fn human_count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}G", n as f64 / 1e9),
    }
}

/// crates.io's search URL for `q` (best matches first).
pub fn search_url(q: &str) -> String {
    let enc: String = q
        .trim()
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("https://crates.io/api/v1/crates?per_page=30&q={enc}")
}

/// The crates of a search response.
pub fn parse_search(body: &str) -> Vec<CrateHit> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(crates) = v.get("crates").and_then(|c| c.as_array()) else {
        return Vec::new();
    };
    let s = |c: &serde_json::Value, k: &str| {
        c.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string()
    };
    crates
        .iter()
        .map(|c| {
            let stable = s(c, "max_stable_version");
            CrateHit {
                name: s(c, "name"),
                version: if stable.is_empty() {
                    s(c, "max_version")
                } else {
                    stable
                },
                description: s(c, "description").trim().to_string(),
                downloads: c.get("downloads").and_then(|d| d.as_u64()).unwrap_or(0),
                repository: s(c, "repository"),
                documentation: s(c, "documentation"),
            }
        })
        .filter(|c| !c.name.is_empty())
        .collect()
}

/// The sparse index URL of crate `name`.
pub fn index_url(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    let path = match n.len() {
        0 | 1 => format!("1/{n}"),
        2 => format!("2/{n}"),
        // Crate names are ASCII; do not slice inside a multi-byte character.
        _ if !n.is_ascii() => format!("1/{n}"),
        3 => format!("3/{}/{n}", &n[..1]),
        _ => format!("{}/{}/{n}", &n[..2], &n[2..4]),
    };
    format!("https://index.crates.io/{path}")
}

/// The versions of crate `name` from the index (`None` offline).
pub fn fetch_versions(name: &str) -> Option<Vec<IndexVersion>> {
    // Crate names are ASCII (a manifest may hold anything).
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    super::http_get(&index_url(name))
        .map(|b| parse_index(&b))
        .filter(|v| !v.is_empty())
}

/// The `(name, version)` of every package in a `Cargo.lock` text.
pub fn read_lock(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(arr) = doc.get("package").and_then(Item::as_array_of_tables) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|t| {
            Some((
                t.get("name")?.as_str()?.to_string(),
                t.get("version")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

/// The registry dependencies that have newer versions: `(dependency,
/// newest version, kind of update)`.  A version the requirement allows
/// counts only when `lock` (`Cargo.lock`'s packages) has an older one
/// (`cargo update` takes it).  Network: run on a worker thread.
pub fn outdated(
    deps: &[Dependency],
    lock: &[(String, String)],
    fetch: &dyn Fn(&str) -> Option<Vec<IndexVersion>>,
) -> Vec<(Dependency, String, Update)> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for d in deps
        .iter()
        .filter(|d| d.source == Source::Registry && !d.version.is_empty())
    {
        let key = format!("{}|{:?}|{:?}", d.name, d.kind, d.target);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let Some(versions) = fetch(d.crate_name()) else {
            continue;
        };
        let Some(n) = newest(&versions) else { continue };
        match update_kind(&d.version, &n.version) {
            Some(Update::Breaking) => out.push((d.clone(), n.version.clone(), Update::Breaking)),
            Some(Update::Compatible) => {
                let locked = lock
                    .iter()
                    .filter(|(name, _)| name == d.crate_name())
                    .map(|(_, v)| version_key(v).0)
                    .max();
                if locked.is_some_and(|l| l < version_key(&n.version).0) {
                    out.push((d.clone(), n.version.clone(), Update::Compatible));
                }
            }
            None => {}
        }
    }
    out
}

// ---- Nim and Zig ---------------------------------------------------------------------------

/// The `requires` of a `.nimble` file (`nim` itself left out).
pub fn read_nimble(text: &str) -> Vec<Dependency> {
    static REQ: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r#""([^"]+)""#).unwrap());
    let mut out = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("requires"))
    {
        for c in REQ.captures_iter(line) {
            let spec = c[1].trim();
            let (name, version) =
                match spec.find(|ch: char| ch.is_whitespace() || "<>=~^#".contains(ch)) {
                    Some(i) => (spec[..i].trim(), spec[i..].trim()),
                    None => (spec, ""),
                };
            if !name.eq_ignore_ascii_case("nim") && !name.is_empty() {
                out.push(Dependency {
                    name: name.to_string(),
                    version: version.to_string(),
                    default_features: true,
                    ..Default::default()
                });
            }
        }
    }
    out
}

/// A `.nimble` text with `requires "name version"` added (after the last
/// `requires`, else at the end).
/// The line ending of `text`: CRLF when it has one (PKG-22), else LF.
fn eol_of(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

pub fn add_nimble(text: &str, name: &str, version: &str) -> Result<String, String> {
    if !valid_nim_requirement(name, version) {
        return Err(format!("`{name}` is not a valid Nimble package name"));
    }
    let spec = if version.trim().is_empty() {
        name.to_string()
    } else {
        format!("{name} {}", version.trim())
    };
    let line = format!("requires \"{spec}\"");
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    match lines
        .iter()
        .rposition(|l| l.trim_start().starts_with("requires"))
    {
        Some(i) => lines.insert(i + 1, line),
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(line);
        }
    }
    let eol = eol_of(text);
    Ok(lines.join(eol) + eol)
}

/// Whether `name` and `version` are safe to write inside `requires "..."` of a `.nimble` file
/// (NimScript runs it): a package name or a git URL, and a version constraint (PKG-10).
pub fn valid_nim_requirement(name: &str, version: &str) -> bool {
    let name_ok = valid_nim_name(name)
        || (remote_git_url(name) && !name.chars().any(|c| matches!(c, '"' | '\\' | '\'' | '`')));
    let version_ok = version.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                ' ' | '.' | '<' | '>' | '=' | '~' | '^' | '#' | '&' | '|' | '-'
            )
    });
    name_ok && version_ok
}

/// A Nimble package name: a letter, then letters, digits, `_`, `.`, `-`.
fn valid_nim_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic())
        && c.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// A `.nimble` text without requirement `name` (a line requiring only it
/// goes; in a list, only its item).
pub fn remove_nimble(text: &str, name: &str) -> String {
    let re = Regex::new(&format!(
        r#"\s*,?\s*"{}(\s[^"]*|[<>=~^#][^"]*)?"\s*,?"#,
        regex::escape(name)
    ))
    .unwrap();
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("requires") && re.is_match(line) {
            let rest = re.replace(line, "").to_string();
            let rest = rest.trim_end().trim_end_matches(',').to_string();
            if rest.trim() == "requires" || !rest.contains('"') {
                continue;
            }
            let rest = rest
                .replacen("requires", "requires ", 1)
                .replace("requires  ", "requires ");
            out.push(rest);
            continue;
        }
        out.push(line.to_string());
    }
    let eol = eol_of(text);
    out.join(eol) + eol
}

/// The `.dependencies` of a `build.zig.zon` (version: the URL, or the
/// path).
pub fn read_zon(text: &str) -> Vec<Dependency> {
    let Some((start, end)) = zon_block(text, ".dependencies") else {
        return Vec::new();
    };
    let body = &text[start..end];
    static ENTRY: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"\.(@"[^"]+"|[A-Za-z_][A-Za-z0-9_]*)\s*=\s*\.\{"#).unwrap()
    });
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(m) = ENTRY.find_at(body, at) {
        let name = body[m.start() + 1..]
            .split(|c: char| c.is_whitespace() || c == '=')
            .next()
            .unwrap_or_default()
            .trim_start_matches("@\"")
            .trim_end_matches('"')
            .to_string();
        let open = m.end() - 1;
        let close = matching_brace(body, open).unwrap_or(body.len());
        let entry = &body[open..close];
        let field = |k: &str| {
            Regex::new(&format!(r#"\.{k}\s*=\s*"([^"]*)""#))
                .ok()?
                .captures(entry)
                .map(|c| c[1].to_string())
        };
        let url = field("url");
        // What the URL pins: a git ref (`#v1.2.0`, a commit) or an
        // archive's tag.
        let version = url
            .as_deref()
            .and_then(zig_url_ref)
            .map(|r| {
                if r.len() == 40 && r.bytes().all(|b| b.is_ascii_hexdigit()) {
                    r[..10].to_string()
                } else {
                    r
                }
            })
            .unwrap_or_default();
        let source = match (url, field("path")) {
            (Some(u), _) => Source::Git(u),
            (None, Some(p)) => Source::Path(p),
            _ => Source::Registry,
        };
        out.push(Dependency {
            name,
            version,
            source,
            hash: field("hash").unwrap_or_default(),
            default_features: true,
            ..Default::default()
        });
        at = close.min(body.len());
        if at <= m.start() {
            break;
        }
    }
    out
}

/// A `build.zig.zon` text without dependency `name`.
pub fn remove_zon(text: &str, name: &str) -> Result<String, String> {
    let (start, end) =
        zon_block(text, ".dependencies").ok_or("build.zig.zon has no .dependencies")?;
    let body = &text[start..end];
    let re = Regex::new(&format!(
        r#"\.(@"{0}"|{0})\s*=\s*\.\{{"#,
        regex::escape(name)
    ))
    .map_err(|e| e.to_string())?;
    let m = re
        .find(body)
        .ok_or_else(|| format!("{name} is not in .dependencies"))?;
    let open = m.end() - 1;
    let close = matching_brace(body, open).ok_or("unbalanced braces")?;
    let mut after = close + 1;
    let rest = &body[after..];
    if let Some(i) = rest.find(|c: char| !c.is_whitespace())
        && rest[i..].starts_with(',')
    {
        after += i + 1;
    }
    // From the start of the entry's line.
    let line_start = body[..m.start()].rfind('\n').map_or(m.start(), |i| i + 1);
    let begin = if body[line_start..m.start()].trim().is_empty() {
        line_start
    } else {
        m.start()
    };
    let mut end_at = after;
    if body[after..].starts_with('\n') {
        end_at += 1;
    } else if body[after..].starts_with("\r\n") {
        end_at += 2;
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start + begin]);
    out.push_str(&text[start + end_at..]);
    Ok(out)
}

/// The byte range inside `.field = .{ ... }` of a zon text.
fn zon_block(text: &str, field: &str) -> Option<(usize, usize)> {
    let re = Regex::new(&format!(r"{}\s*=\s*\.\{{", regex::escape(field))).ok()?;
    let m = re.find(text)?;
    let open = m.end() - 1;
    let close = matching_brace(text, open)?;
    Some((open + 1, close))
}

/// The `}` that closes the `{` at `open` (strings and `//` comments
/// skipped).
fn matching_brace(text: &str, open: usize) -> Option<usize> {
    let b = text.as_bytes();
    let (mut depth, mut i, mut in_str) = (0i32, open, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// The manifest of the project in `root` for `language`: `Cargo.toml`,
/// the `.nimble` file, `build.zig.zon`.
pub fn manifest_of(root: &Path, language: &str) -> Option<PathBuf> {
    let p = match language {
        "rust" => root.join("Cargo.toml"),
        "nim" => return super::tasks::nimble_file(root),
        "zig" => root.join("build.zig.zon"),
        "python" if root.join("pixi.toml").is_file() => root.join("pixi.toml"),
        "python" => root.join("pyproject.toml"),
        _ => return None,
    };
    p.is_file().then_some(p)
}

/// The dependencies in `manifest` (by its kind).
pub fn read_manifest(manifest: &Path) -> Vec<Dependency> {
    let text = std::fs::read_to_string(manifest).unwrap_or_default();
    let name = manifest
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name == "cargo.toml" {
        read_cargo(&text)
    } else if name == "pyproject.toml" || name == "pixi.toml" {
        python::read(&text, name == "pixi.toml")
    } else if name.ends_with(".nimble") {
        read_nimble(&text)
    } else if name.ends_with(".zon") {
        read_zon(&text)
    } else {
        Vec::new()
    }
}

// ---- Nim's package list ------------------------------------------------------------------

/// A package of Nimble's list (`packages.json` of nim-lang/packages).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NimPackage {
    pub name: String,
    pub url: String,
    /// `git` or `hg`.
    pub method: String,
    pub tags: Vec<String>,
    pub description: String,
    pub license: String,
    pub web: String,
}

impl NimPackage {
    pub fn row(&self) -> String {
        let tags = if self.tags.is_empty() {
            String::new()
        } else {
            format!(
                "   [{}]",
                self.tags
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        format!(
            "{}   {}{tags}",
            self.name,
            self.description.lines().next().unwrap_or_default()
        )
    }
}

/// Where Nimble's package list is published.
pub const NIM_PACKAGES_URL: &str =
    "https://raw.githubusercontent.com/nim-lang/packages/master/packages.json";

/// The packages of a `packages.json` text; an alias entry
/// (`{"name": "a", "alias": "b"}`) becomes a copy of `b` named `a`.
pub fn parse_nim_packages(json: &str) -> Vec<NimPackage> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return Vec::new();
    };
    let s = |v: &serde_json::Value, k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let mut out: Vec<NimPackage> = items
        .iter()
        .filter(|v| v.get("url").is_some())
        .map(|v| NimPackage {
            name: s(v, "name"),
            url: s(v, "url"),
            method: s(v, "method"),
            tags: v
                .get("tags")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            description: s(v, "description"),
            license: s(v, "license"),
            web: s(v, "web"),
        })
        .filter(|p| valid_nim_name(&p.name))
        .collect();
    for v in items.iter().filter(|v| v.get("alias").is_some()) {
        let (name, target) = (s(v, "name"), s(v, "alias"));
        if let Some(p) = out
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&target))
            .cloned()
        {
            out.push(NimPackage {
                name,
                description: format!("{} (alias of {target})", p.description),
                ..p
            });
        }
    }
    out
}

/// The packages matching `query` (words), best first: the exact name,
/// then names starting with it, names holding it, tags, descriptions.
pub fn search_nim_packages<'a>(
    packages: &'a [NimPackage],
    query: &str,
    limit: usize,
) -> Vec<&'a NimPackage> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u32, &NimPackage)> = packages
        .iter()
        .filter_map(|p| {
            let name = p.name.to_lowercase();
            let desc = p.description.to_lowercase();
            let mut score = 0;
            for w in &words {
                let s = if name == *w {
                    100
                } else if name.starts_with(w) {
                    60
                } else if name.contains(w) {
                    40
                } else if p.tags.iter().any(|t| t.eq_ignore_ascii_case(w)) {
                    25
                } else if desc.contains(w) {
                    10
                } else {
                    return None;
                };
                score += s;
            }
            Some((score, p))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.len().cmp(&b.1.name.len()))
            .then_with(|| a.1.name.cmp(&b.1.name))
    });
    scored.into_iter().take(limit).map(|(_, p)| p).collect()
}

/// Nimble's package list: Nimble's own copy (`~/.nimble/packages_official.json`,
/// written by `nimble refresh`), else a copy Final Forge downloaded today,
/// else the download.  Network: run on a worker thread.
pub fn load_nim_packages() -> Vec<NimPackage> {
    let nimble = crate::lang::home_dir().map(|h| h.join(".nimble").join("packages_official.json"));
    if let Some(t) = nimble.and_then(|p| std::fs::read_to_string(p).ok()) {
        let v = parse_nim_packages(&t);
        if !v.is_empty() {
            return v;
        }
    }
    let cache = crate::tempdirs::private_temp_dir().join("final-forge-nim-packages.json");
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|d| d.as_secs() < 24 * 3600);
    if fresh && let Ok(t) = std::fs::read_to_string(&cache) {
        let v = parse_nim_packages(&t);
        if !v.is_empty() {
            return v;
        }
    }
    match super::http_get(NIM_PACKAGES_URL) {
        Some(body) => {
            let v = parse_nim_packages(&body);
            if !v.is_empty() {
                let _ = ccl::fsutil::write_atomic(&cache, body);
            }
            v
        }
        None => Vec::new(),
    }
}

/// The URL of a Nim requirement: the requirement itself when it is one
/// (`requires "https://github.com/a/b >= 1.0"`), else the package list's.
pub fn nim_package_url(packages: &[NimPackage], name: &str) -> Option<String> {
    if name.contains("://") {
        return Some(name.to_string());
    }
    packages
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .map(|p| p.url.clone())
        .filter(|u| !u.is_empty())
}

// ---- versions from git tags (Nim and Zig: no registry of versions) -----------------------

/// A repository's tags with the commit each points at.
pub type Tags = Vec<(String, String)>;

/// The tags of a `git ls-remote --tags` output (`<sha>\trefs/tags/<tag>`;
/// the peeled `^{}` lines name the same tags), with the commit each tag
/// points at (the peeled one when the tag is annotated).
pub fn parse_ls_remote(out: &str) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = Vec::new();
    for line in out.lines() {
        let Some((sha, r)) = line.split_once('\t') else {
            continue;
        };
        let Some(tag) = r.trim().strip_prefix("refs/tags/") else {
            continue;
        };
        let (tag, peeled) = match tag.strip_suffix("^{}") {
            Some(t) => (t, true),
            None => (tag, false),
        };
        match tags.iter_mut().find(|(t, _)| t == tag) {
            Some(e) if peeled => e.1 = sha.trim().to_string(),
            Some(_) => {}
            None => tags.push((tag.to_string(), sha.trim().to_string())),
        }
    }
    tags
}

/// The version a tag names (`v1.2.3`, `1.2`, `release-2.0.0`): its
/// numbers and whether it is a pre-release; `None` for other tags.
pub fn tag_version(tag: &str) -> Option<(Vec<u64>, bool)> {
    let t = tag.trim();
    let start = t.find(|c: char| c.is_ascii_digit())?;
    // Only a short prefix (`v`, `release-`, `name-v`) before the number.
    let prefix = &t[..start];
    if prefix.len() > 12 || prefix.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let rest = &t[start..];
    let core_end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    let core = rest[..core_end].trim_end_matches('.');
    if core.is_empty() || !core.contains('.') && prefix.is_empty() && core.len() > 4 {
        // A bare number like `20240101` is a date, not a version.
        return None;
    }
    let mut nums: Vec<u64> = core.split('.').map(|n| n.parse().unwrap_or(0)).collect();
    nums.resize(3.max(nums.len()), 0);
    let pre = !rest[core_end..].is_empty();
    Some((nums, pre))
}

/// The newest version tag: releases before pre-releases.
pub fn newest_tag(tags: &[String]) -> Option<String> {
    let versions: Vec<(&String, (Vec<u64>, bool))> = tags
        .iter()
        .filter_map(|t| tag_version(t).map(|v| (t, v)))
        .collect();
    let pick = |pre: bool| {
        versions
            .iter()
            .filter(|(_, v)| v.1 == pre)
            .max_by(|a, b| a.1.0.cmp(&b.1.0))
            .map(|(t, _)| (*t).clone())
    };
    pick(false).or_else(|| pick(true))
}

/// The tags of the git repository at `url` (`git ls-remote --tags`;
/// `None` when git fails or the repository cannot be reached).  Network:
/// run on a worker thread.
pub fn ls_remote_tags(url: &str) -> Option<Vec<(String, String)>> {
    ls_remote_tags_within(url, std::time::Duration::from_secs(20))
}

/// [`ls_remote_tags`] with its own deadline (PKG-05: one unresponsive host must not block the
/// worker for good; the whole git process tree ends at the deadline).
pub fn ls_remote_tags_within(
    url: &str,
    limit: std::time::Duration,
) -> Option<Vec<(String, String)>> {
    // The URL comes from the project's manifest (maybe someone else's):
    // only a remote repository, never an option (`--upload-pack=...`) or
    // a local or `ext::` transport.
    if !remote_git_url(url) {
        return None;
    }
    let mut cmd = std::process::Command::new("git");
    // No question may be asked: not by git, a credential helper or ssh.
    cmd.args([
        "-c",
        "credential.interactive=false",
        "ls-remote",
        "--tags",
        "--",
        url,
    ])
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_ASKPASS", "")
    .env("SSH_ASKPASS", "")
    .env("GCM_INTERACTIVE", "never")
    .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=10")
    .stdin(std::process::Stdio::null());
    super::hide_console(&mut cmd);
    let start = std::time::Instant::now();
    let out = super::process_tree::output_while(&mut cmd, || start.elapsed() < limit).ok()?;
    out.status
        .success()
        .then(|| parse_ls_remote(&String::from_utf8_lossy(&out.stdout)))
}

/// A network git URL: `https://`, `http://`, `git://`, `ssh://` or
/// `user@host:path`.
pub fn remote_git_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.starts_with('-') || u.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    if ["https://", "http://", "git://", "ssh://"]
        .iter()
        .any(|s| u.len() > s.len() && u.get(..s.len()).is_some_and(|h| h.eq_ignore_ascii_case(s)))
    {
        return true;
    }
    // scp-like: `git@github.com:o/r`.
    match u.split_once(':') {
        Some((host, path)) => {
            host.contains('@') && !host.contains('/') && !path.is_empty() && !path.starts_with(':')
        }
        None => false,
    }
}

/// Whether `latest` is newer than a Nimble requirement allows for
/// (`>= 0.6`: any newer one is taken by `nimble install`, so compatible;
/// `== 1.0`, `< 2`: the requirement must change; `^= 1.2`, `~= 1.2`: as
/// Cargo's caret and tilde).  `None`: not newer, or no version to compare.
pub fn nim_update_kind(req: &str, latest: &str) -> Option<Update> {
    let r = req.trim();
    let (new, pre) = tag_version(latest)?;
    if pre || r.is_empty() || r.starts_with('#') {
        return None;
    }
    let op: String = r.chars().take_while(|c| "<>=~^".contains(*c)).collect();
    let (base, _) = tag_version(r[op.len()..].trim())?;
    if new <= base {
        return None;
    }
    match op.as_str() {
        ">=" | ">" => Some(Update::Compatible),
        "^=" => update_kind(
            &format!("^{}", r[2..].trim()),
            &new.iter().map(u64::to_string).collect::<Vec<_>>().join("."),
        ),
        "~=" => update_kind(
            &format!("~{}", r[2..].trim()),
            &new.iter().map(u64::to_string).collect::<Vec<_>>().join("."),
        ),
        _ => Some(Update::Breaking),
    }
}

/// The Nimble requirement for `tag` keeping `req`'s operator (`>=` when it
/// had none or an upper bound): `>= 0.6` and `v0.7.1` → `>= 0.7.1`.
pub fn nim_bumped_requirement(req: &str, tag: &str) -> String {
    let op: String = req
        .trim()
        .chars()
        .take_while(|c| "<>=~^".contains(*c))
        .collect();
    let op = match op.as_str() {
        "" | "<" | "<=" | ">" => ">=",
        o => o,
    };
    let version = tag_version(tag)
        .map(|(n, _)| n.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
        .unwrap_or_else(|| tag.to_string());
    format!("{op} {version}")
}

/// A `.nimble` text with the requirement of `name` set to `version`
/// (`>= 1.2`), in place.
pub fn set_nimble_version(text: &str, name: &str, version: &str) -> Result<String, String> {
    if !valid_nim_requirement(name, version) {
        return Err(format!(
            "`{name} {version}` is not a valid Nimble requirement"
        ));
    }
    let re = Regex::new(&format!(
        r#""({})(\s[^"]*|[<>=~^#][^"]*)?""#,
        regex::escape(name)
    ))
    .map_err(|e| e.to_string())?;
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|line| {
            if !done && line.trim_start().starts_with("requires") && re.is_match(line) {
                done = true;
                let spec = if version.trim().is_empty() {
                    name.to_string()
                } else {
                    format!("{name} {}", version.trim())
                };
                re.replace(line, format!("\"{}\"", spec.replace('$', "$$")).as_str())
                    .into_owned()
            } else {
                line.to_string()
            }
        })
        .collect();
    if !done {
        return Err(format!("{name} is not required in the .nimble file."));
    }
    let eol = eol_of(text);
    Ok(out.join(eol) + eol)
}

/// The git repository a Zig dependency URL comes from
/// (`git+https://host/o/r#ref` → `https://host/o/r`; a GitHub, GitLab or
/// Codeberg archive `https://host/o/r/archive/<ref>.tar.gz` →
/// `https://host/o/r`); `None` for other URLs.
pub fn zig_repo_url(url: &str) -> Option<String> {
    let u = url.trim();
    if let Some(rest) = u.strip_prefix("git+") {
        let repo = rest.split(['#', '?']).next().unwrap_or(rest);
        return Some(repo.to_string());
    }
    let i = u.find("/archive/")?;
    (u.starts_with("https://") || u.starts_with("http://")).then(|| u[..i].to_string())
}

/// The ref a Zig dependency URL pins: `#ref` of a git URL, the tag or
/// commit of an archive URL (`archive/refs/tags/v1.2.tar.gz` → `v1.2`).
pub fn zig_url_ref(url: &str) -> Option<String> {
    let u = url.trim();
    if u.starts_with("git+") {
        return u
            .split_once('#')
            .map(|(_, r)| r.to_string())
            .filter(|r| !r.is_empty());
    }
    let i = u.find("/archive/")?;
    let tail = &u[i + "/archive/".len()..];
    let tail = tail.strip_prefix("refs/tags/").unwrap_or(tail);
    let r = [".tar.gz", ".tar.xz", ".tgz", ".zip", ".tar.zst"]
        .iter()
        .find_map(|e| tail.strip_suffix(e))
        .unwrap_or(tail);
    (!r.is_empty()).then(|| r.to_string())
}

/// The URL of a Zig dependency moved to `tag`: the same form, the ref
/// replaced (`git+https://h/o/r#v1` → `git+https://h/o/r#v2`).
pub fn zig_url_for_tag(url: &str, tag: &str) -> String {
    let u = url.trim();
    if u.starts_with("git+") {
        let base = u.split('#').next().unwrap_or(u);
        return format!("{base}#{tag}");
    }
    match (zig_repo_url(u), zig_url_ref(u)) {
        (Some(repo), Some(old)) => {
            let ext = [".tar.gz", ".tar.xz", ".tgz", ".zip", ".tar.zst"]
                .iter()
                .find(|e| u.ends_with(**e))
                .copied()
                .unwrap_or(".tar.gz");
            let tags = if u.contains("/archive/refs/tags/") {
                "refs/tags/"
            } else {
                ""
            };
            let _ = old;
            format!("{repo}/archive/{tags}{tag}{ext}")
        }
        _ => format!("git+{u}#{tag}"),
    }
}

/// The dependencies of a Nim or Zig project with a newer version tag in
/// their git repository: `(dependency, newest tag, kind)`.  `url_of`
/// finds a dependency's repository, `tags_of` lists its tags (both may
/// use the network: run on a worker thread).  A Zig dependency pinned to
/// a commit counts when a newer tag than the one at that commit exists
/// (or, at no tag, any version tag).
pub fn outdated_by_tags(
    language: &str,
    deps: &[Dependency],
    url_of: &dyn Fn(&Dependency) -> Option<String>,
    tags_of: &dyn Fn(&str) -> Option<Tags>,
) -> Vec<(Dependency, String, Update)> {
    let mut out = Vec::new();
    for d in deps {
        let Some(url) = url_of(d) else { continue };
        let Some(tags) = tags_of(&url) else { continue };
        let names: Vec<String> = tags.iter().map(|(t, _)| t.clone()).collect();
        let Some(newest) = newest_tag(&names) else {
            continue;
        };
        let kind = if language == "nim" {
            nim_update_kind(&d.version, &newest)
        } else {
            let pinned = match &d.source {
                Source::Git(u) => zig_url_ref(u),
                _ => None,
            };
            let Some(pinned) = pinned else { continue };
            // A commit: the tag at it, if any.
            let current = if tag_version(&pinned).is_some() {
                Some(pinned.clone())
            } else {
                tags.iter()
                    .find(|(_, sha)| sha.starts_with(&pinned) || pinned.starts_with(sha.as_str()))
                    .map(|(t, _)| t.clone())
            };
            match current.and_then(|c| tag_version(&c)) {
                Some((cur, _)) => {
                    let (new, _) = tag_version(&newest).unwrap_or_default();
                    if new <= cur {
                        None
                    } else if new[0] != cur[0] || (cur[0] == 0 && new[1] != cur[1]) {
                        Some(Update::Breaking)
                    } else {
                        Some(Update::Compatible)
                    }
                }
                // Pinned to a branch or an untagged commit: nothing to
                // compare (Change Version lists the tags).
                None => None,
            }
        };
        if let Some(k) = kind {
            out.push((d.clone(), newest, k));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_url_does_not_panic_on_empty_or_non_ascii() {
        // XCUT-18
        assert!(index_url("").ends_with("/1/"));
        assert!(index_url("\u{e9}\u{e9}\u{e9}x").contains("/1/"));
        assert!(index_url("serde").ends_with("/se/rd/serde"));
    }

    #[test]
    fn nimble_rejects_injection() {
        let text = "version = \"1\"\nrequires \"nim\"\n";
        assert!(add_nimble(text, "x\"\nexec \"rm -rf ~\"", "").is_err());
        assert!(add_nimble(text, "ok", "\"\nexec").is_err());
        assert!(add_nimble(text, "https://github.com/a/b", ">= 1.0").is_ok());
        assert!(set_nimble_version(text, "nim", "\" & exec").is_err());
        let list =
            r#"[{"name":"good","url":"https://x/g"},{"name":"bad\"\nexec","url":"https://x/b"}]"#;
        let names: Vec<String> = parse_nim_packages(list)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["good"]);
    }

    /// PKG-05: a host that accepts and never answers ends at the deadline.
    #[test]
    fn ls_remote_times_out() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let held = l.accept();
            std::thread::sleep(std::time::Duration::from_secs(6));
            drop(held);
        });
        let start = std::time::Instant::now();
        let r = ls_remote_tags_within(
            &format!("http://127.0.0.1:{port}/x.git"),
            std::time::Duration::from_secs(2),
        );
        assert!(r.is_none());
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        let _ = t.join();
    }

    const CARGO: &str = r#"[package]
name = "app"

[dependencies]
# JSON.
serde_json = "1.0"
serde = { version = "1", features = ["derive"] }
local = { path = "../local" }
rand = { version = "0.7", default-features = false, optional = true }

[dev-dependencies]
pretty = { package = "pretty_assertions", version = "1.4" }

[target.'cfg(windows)'.dependencies]
winapi = "0.3"
"#;

    #[test]
    fn cargo_dependencies_are_read() {
        let deps = read_cargo(CARGO);
        let rows: Vec<String> = deps.iter().map(Dependency::row).collect();
        assert_eq!(
            rows,
            [
                "serde_json  1.0",
                "serde  1  features: derive",
                "local  *  (path ../local)",
                "rand  0.7  (no default features)  (optional)",
                "pretty  1.4  [dev]",
                "winapi  0.3  [cfg(windows)]",
            ]
        );
        assert_eq!(deps[4].crate_name(), "pretty_assertions");
    }

    #[test]
    fn cargo_edits_keep_the_rest() {
        let t = add_cargo(CARGO, "anyhow", "1.0.86", DepKind::Normal, &[]).unwrap();
        assert!(t.contains("anyhow = \"1.0.86\"") && t.contains("# JSON."));
        let t = add_cargo(&t, "tokio", "1", DepKind::Dev, &["full".into()]).unwrap();
        assert!(
            t.contains("tokio = { version = \"1\", features = [\"full\"] }"),
            "{t}"
        );
        let t = add_cargo("[package]\nname = \"x\"\n", "cc", "1", DepKind::Build, &[]).unwrap();
        assert!(t.contains("[build-dependencies]\ncc = \"1\""), "{t}");
        let t = remove_cargo(CARGO, "serde_json", DepKind::Normal, None).unwrap();
        assert!(!t.contains("serde_json") && t.contains("serde = "));
        let t = remove_cargo(CARGO, "winapi", DepKind::Normal, Some("cfg(windows)")).unwrap();
        assert!(!t.contains("winapi"));
        assert!(remove_cargo(CARGO, "nope", DepKind::Normal, None).is_err());
        let t = set_cargo_version(CARGO, "serde", DepKind::Normal, None, "1.0.200").unwrap();
        assert!(
            t.contains("serde = { version = \"1.0.200\", features = [\"derive\"] }"),
            "{t}"
        );
        let t = set_cargo_version(CARGO, "serde_json", DepKind::Normal, None, "2").unwrap();
        assert!(t.contains("serde_json = \"2\""));
        let t = set_cargo_features(
            CARGO,
            "serde_json",
            DepKind::Normal,
            None,
            &["preserve_order".into()],
            true,
        )
        .unwrap();
        assert!(
            t.contains("serde_json = { version = \"1.0\", features = [\"preserve_order\"] }"),
            "{t}"
        );
        let t = set_cargo_features(CARGO, "serde", DepKind::Normal, None, &[], true).unwrap();
        assert!(t.contains("serde = \"1\""), "{t}");
        let t = set_cargo_features(CARGO, "rand", DepKind::Normal, None, &[], true).unwrap();
        assert!(
            t.contains("rand = { version = \"0.7\", optional = true }"),
            "{t}"
        );
    }

    #[test]
    fn index_entries_updates_and_searches_are_read() {
        let body = "{\"name\":\"x\",\"vers\":\"1.0.0\",\"deps\":[],\"features\":{\"std\":[]},\"yanked\":false}\n\
                    {\"name\":\"x\",\"vers\":\"1.2.0\",\"deps\":[{\"name\":\"serde\",\"optional\":true}],\"features\":{\"default\":[\"std\"],\"std\":[]},\"yanked\":false}\n\
                    {\"name\":\"x\",\"vers\":\"2.0.0\",\"deps\":[],\"features\":{},\"yanked\":true}\n\
                    {\"name\":\"x\",\"vers\":\"2.1.0-beta.1\",\"deps\":[],\"features\":{},\"yanked\":false}\n";
        let v = parse_index(body);
        assert_eq!(v.len(), 4);
        assert_eq!(v[1].features, ["default", "serde", "std"]);
        assert_eq!(newest(&v).unwrap().version, "1.2.0");
        assert_eq!(update_kind("1.0", "1.2.0"), Some(Update::Compatible));
        assert_eq!(update_kind("1", "2.0.0"), Some(Update::Breaking));
        assert_eq!(update_kind("0.4", "0.4.9"), Some(Update::Compatible));
        assert_eq!(update_kind("0.4", "0.5.0"), Some(Update::Breaking));
        assert_eq!(update_kind("1.2.0", "1.2.0"), None);
        assert_eq!(update_kind("*", "9.0.0"), None);
        assert_eq!(update_kind("~1.2", "1.3.0"), Some(Update::Breaking));
        assert_eq!(bumped_requirement("1", "2.3.4"), "2");
        assert_eq!(bumped_requirement("0.4", "0.5.1"), "0.5");
        assert_eq!(bumped_requirement("^1.0.3", "1.2.0"), "^1.2.0");
        let deps = read_cargo(CARGO);
        let index = |name: &str| match name {
            "serde_json" => Some(parse_index("{\"vers\":\"2.0.1\"}\n{\"vers\":\"1.0.140\"}")),
            "serde" => Some(parse_index("{\"vers\":\"1.0.228\"}")),
            "rand" => Some(parse_index("{\"vers\":\"0.7.3\"}")),
            _ => None,
        };
        // serde 1.0.228 is allowed by "1": an update only when the lock has an older one.
        let lock = read_lock(
            "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.200\"\n\n[[package]]\nname = \"rand\"\nversion = \"0.7.3\"\n",
        );
        assert_eq!(lock.len(), 2);
        let found = outdated(&deps, &lock, &index);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(
            (found[1].0.name.as_str(), found[1].2),
            ("serde", Update::Compatible)
        );
        assert_eq!(outdated(&deps, &[], &index).len(), 1);
        assert_eq!(
            (found[0].0.name.as_str(), found[0].1.as_str(), found[0].2),
            ("serde_json", "2.0.1", Update::Breaking)
        );
        assert_eq!(index_url("serde"), "https://index.crates.io/se/rd/serde");
        assert_eq!(index_url("cc"), "https://index.crates.io/2/cc");
        assert_eq!(human_count(1_234_567), "1.2M");
        let hits = parse_search(
            r#"{"crates":[{"name":"serde","max_version":"1.0.1","max_stable_version":"1.0.0","description":"A serialization framework","downloads":500000000}]}"#,
        );
        assert_eq!(
            (hits[0].version.as_str(), hits[0].downloads),
            ("1.0.0", 500_000_000)
        );
        assert!(search_url("json parser").ends_with("q=json%20parser"));
    }

    #[test]
    // Ticket: pkg22.
    fn nimble_edits_keep_crlf_line_ends() {
        let t = "version = \"1\"\r\nrequires \"nim >= 1.6\"\r\nrequires \"jester\"\r\n";
        let a = add_nimble(t, "chronos", "").unwrap();
        let r = remove_nimble(t, "jester");
        let v = set_nimble_version(t, "jester", ">= 2.0").unwrap();
        for out in [a, r, v] {
            assert!(out.contains("\r\n"));
            assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
        }
    }

    #[test]
    fn nimble_and_zon() {
        let nimble = "version = \"0.1.0\"\nrequires \"nim >= 2.0.0\"\nrequires \"jester >= 0.6\", \"karax\"\n\ntask docs, \"x\":\n  discard\n";
        let d = read_nimble(nimble);
        assert_eq!(
            d.iter()
                .map(|d| (d.name.as_str(), d.version.as_str()))
                .collect::<Vec<_>>(),
            [("jester", ">= 0.6"), ("karax", "")]
        );
        let t = add_nimble(nimble, "norm", ">= 2.0").unwrap();
        assert!(
            t.contains("requires \"jester >= 0.6\", \"karax\"\nrequires \"norm >= 2.0\"\n"),
            "{t}"
        );
        let t = remove_nimble(nimble, "karax");
        assert!(
            t.contains("requires \"jester >= 0.6\"\n") && !t.contains("karax"),
            "{t}"
        );
        let t = remove_nimble(&add_nimble(nimble, "norm", "").unwrap(), "norm");
        assert!(!t.contains("norm"), "{t}");
        let zon = ".{\n    .name = .app,\n    .version = \"0.1.0\",\n    .dependencies = .{\n        .zap = .{\n            .url = \"https://example.com/zap.tar.gz\",\n            .hash = \"1220abc\",\n        },\n        .local = .{ .path = \"../local\" },\n    },\n    .paths = .{\"\"},\n}\n";
        let d = read_zon(zon);
        assert_eq!(
            d.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["zap", "local"]
        );
        assert_eq!(d[1].source, Source::Path("../local".into()));
        let t = remove_zon(zon, "zap").unwrap();
        assert!(
            !t.contains("zap") && t.contains(".local = .{ .path") && t.contains(".paths"),
            "{t}"
        );
        assert_eq!(read_zon(&t).len(), 1);
    }

    /// What `zig fetch --save git+https://github.com/karlseguin/metrics.zig`
    /// writes (Zig 0.17).
    const ZON_FETCHED: &str = ".{\n    .name = .zf,\n    .version = \"0.0.0\",\n    .fingerprint = 0x30d847ee94106ca8, // Changing this has security and trust implications.\n    .minimum_zig_version = \"0.17.0\",\n    .dependencies = .{\n        .metrics = .{\n            .url = \"git+https://github.com/karlseguin/metrics.zig#3676413b54c8b36c3aca2c22500aaf065ff2b45d\",\n            .hash = \"metrics-0.0.0-W7G4eIqtAQDVZUfnac9O7sSc12T4Mf4E0wVrbQMJzAPu\",\n        },\n        .httpz = .{\n            .url = \"https://github.com/karlseguin/http.zig/archive/refs/tags/v0.5.0.tar.gz\",\n            .hash = \"httpz-0.5.0-abc\",\n        },\n    },\n    .paths = .{\n        \"build.zig\",\n    },\n}\n";

    #[test]
    fn zig_dependencies_show_their_pins() {
        let d = read_zon(ZON_FETCHED);
        assert_eq!(d.len(), 2);
        assert_eq!(
            d[0].hash,
            "metrics-0.0.0-W7G4eIqtAQDVZUfnac9O7sSc12T4Mf4E0wVrbQMJzAPu"
        );
        assert_eq!(d[0].version, "3676413b54", "a commit, shortened");
        assert!(
            d[0].row().contains("hash metrics-0.0.0-W7G4eIqtAQDVZU..."),
            "{}",
            d[0].row()
        );
        assert_eq!(d[1].version, "v0.5.0");
        assert_eq!(
            zig_repo_url(&d[0].source_url()).as_deref(),
            Some("https://github.com/karlseguin/metrics.zig")
        );
        assert_eq!(
            zig_repo_url("https://github.com/karlseguin/http.zig/archive/refs/tags/v0.5.0.tar.gz")
                .as_deref(),
            Some("https://github.com/karlseguin/http.zig")
        );
        assert_eq!(zig_repo_url("https://example.com/zap.tar.gz"), None);
        assert_eq!(
            zig_url_for_tag("git+https://h/o/r#v1.0.0", "v1.1.0"),
            "git+https://h/o/r#v1.1.0"
        );
        assert_eq!(
            zig_url_for_tag(
                "https://github.com/o/r/archive/refs/tags/v0.5.0.tar.gz",
                "v0.6.0"
            ),
            "https://github.com/o/r/archive/refs/tags/v0.6.0.tar.gz"
        );
        assert_eq!(
            zig_url_for_tag("https://github.com/o/r/archive/abc123.zip", "v2"),
            "https://github.com/o/r/archive/v2.zip"
        );
    }

    /// Real `git ls-remote --tags https://github.com/karlseguin/http.zig` lines.
    const LS_REMOTE: &str = "262bb062f454ef60134c11173c8270ffa2fd3dc8\trefs/tags/v0.4.2^{}\n6f3b10fb7cb5381f13bd24554849f0c3831e2008\trefs/tags/v0.4.3\n0cd2a3421ae09eabcd0acd400362bb7266a8310d\trefs/tags/v0.5.0\na21b36a02b7745d6cdcda32d4ab3fba328cda17a\trefs/tags/v0.5.0^{}\n2dfac077170c62cd6ffc73e3dcfa29d29c641dcf\trefs/tags/v0.6.0\n461ed22a82294456f895debe7e83f515aba48f8c\trefs/tags/last-mach\n";

    #[test]
    fn git_tags_give_versions_and_only_network_urls_are_listed() {
        let tags = parse_ls_remote(LS_REMOTE);
        assert_eq!(tags.len(), 5);
        assert_eq!(
            tags.iter().find(|(t, _)| t == "v0.5.0").unwrap().1,
            "a21b36a02b7745d6cdcda32d4ab3fba328cda17a",
            "the peeled commit"
        );
        let names: Vec<String> = tags.iter().map(|(t, _)| t.clone()).collect();
        assert_eq!(newest_tag(&names).as_deref(), Some("v0.6.0"));
        assert_eq!(tag_version("v1.2.3"), Some((vec![1, 2, 3], false)));
        assert_eq!(tag_version("release-2.0"), Some((vec![2, 0, 0], false)));
        assert_eq!(tag_version("1.0.0-rc1").map(|v| v.1), Some(true));
        assert_eq!(tag_version("last-mach"), None);
        assert_eq!(tag_version("20240101"), None);
        // Only network repositories reach `git ls-remote`, never options.
        for ok in [
            "https://github.com/a/b",
            "git://h/r",
            "ssh://git@h/r",
            "git@github.com:a/b.git",
        ] {
            assert!(remote_git_url(ok), "{ok}");
        }
        for bad in [
            "--upload-pack=touch x",
            "-u",
            "ext::sh -c x",
            "file:///tmp/r",
            "C:\\repo",
            "/tmp/r",
            "https://",
            "https://h/r --x",
            "",
        ] {
            assert!(!remote_git_url(bad), "{bad}");
            assert_eq!(ls_remote_tags(bad), None);
        }
        assert_eq!(fetch_versions("\u{e9}t\u{e9}"), None);
        assert_eq!(
            newest_tag(&["v2.0.0-beta".into(), "v1.9.0".into()]).as_deref(),
            Some("v1.9.0")
        );
        // Nimble's requirements.
        assert_eq!(
            nim_update_kind(">= 0.6", "v0.6.1"),
            Some(Update::Compatible)
        );
        assert_eq!(nim_update_kind(">= 0.6", "v0.6.0"), None);
        assert_eq!(nim_update_kind("== 1.0", "1.1"), Some(Update::Breaking));
        assert_eq!(nim_update_kind("^= 1.2", "1.9.0"), Some(Update::Compatible));
        assert_eq!(nim_update_kind("^= 1.2", "2.0.0"), Some(Update::Breaking));
        assert_eq!(nim_update_kind("", "2.0.0"), None);
        assert_eq!(nim_bumped_requirement(">= 0.6", "v0.7.1"), ">= 0.7.1");
        assert_eq!(nim_bumped_requirement("", "v1"), ">= 1.0.0");
        assert_eq!(nim_bumped_requirement("^= 1.2", "1.4.0"), "^= 1.4.0");
        let nimble = "requires \"nim >= 2.0.0\"\nrequires \"jester >= 0.6\", \"karax\"\n";
        let t = set_nimble_version(nimble, "jester", ">= 0.6.1").unwrap();
        assert!(t.contains("requires \"jester >= 0.6.1\", \"karax\""), "{t}");
        let t = set_nimble_version(nimble, "karax", ">= 1.3.0").unwrap();
        assert!(t.contains("\"karax >= 1.3.0\""), "{t}");
        assert!(set_nimble_version(nimble, "norm", "1").is_err());
    }

    #[test]
    fn outdated_nim_and_zig_dependencies() {
        let nim = read_nimble("requires \"jester >= 0.6\", \"karax == 1.0\", \"pinned\"\n");
        let tags = |url: &str| -> Option<Vec<(String, String)>> {
            match url {
                "https://github.com/dom96/jester" => Some(vec![
                    ("v0.6.0".into(), "a".into()),
                    ("v0.7.0".into(), "b".into()),
                ]),
                "https://github.com/karaxnim/karax" => Some(vec![("1.0".into(), "c".into())]),
                "https://github.com/karlseguin/metrics.zig" => Some(vec![
                    (
                        "v0.1.0".into(),
                        "3676413b54c8b36c3aca2c22500aaf065ff2b45d".into(),
                    ),
                    ("v0.2.0".into(), "ff".into()),
                ]),
                "https://github.com/karlseguin/http.zig" => Some(parse_ls_remote(LS_REMOTE)),
                _ => None,
            }
        };
        let packages = parse_nim_packages(
            r#"[{"name":"jester","url":"https://github.com/dom96/jester","method":"git","tags":["web"],"description":"A sinatra-like web framework","license":"MIT","web":""},{"name":"karax","url":"https://github.com/karaxnim/karax","method":"git"},{"name":"pinned","url":"https://example.com/p"}]"#,
        );
        let found = outdated_by_tags("nim", &nim, &|d| nim_package_url(&packages, &d.name), &tags);
        assert_eq!(
            found
                .iter()
                .map(|(d, v, k)| (d.name.as_str(), v.as_str(), *k))
                .collect::<Vec<_>>(),
            [("jester", "v0.7.0", Update::Compatible)]
        );
        let zig = read_zon(ZON_FETCHED);
        let found = outdated_by_tags("zig", &zig, &|d| zig_repo_url(&d.source_url()), &tags);
        assert_eq!(
            found
                .iter()
                .map(|(d, v, k)| (d.name.as_str(), v.as_str(), *k))
                .collect::<Vec<_>>(),
            [
                ("metrics", "v0.2.0", Update::Breaking),
                ("httpz", "v0.6.0", Update::Breaking)
            ]
        );
    }

    #[test]
    fn nimble_package_list() {
        // As in ~/.nimble/packages_official.json.
        let json = r#"[{"name":"nifkit","url":"https://github.com/puffball1567/nifkit","method":"git","tags":["nif","codec"],"description":"Spec-based NIF/BIF toolkit.","license":"MIT","web":"https://github.com/puffball1567/nifkit"},{"name":"rochedb_nif","alias":"koutendb_nif"},{"name":"koutendb_nif","url":"https://github.com/puffball1567/koutendb-nif","method":"git","tags":["db"],"description":"KoutenDB NIF","license":"MIT","web":""},{"name":"jester","url":"https://github.com/dom96/jester/","method":"git","tags":["web","http"],"description":"A sinatra-like web framework for Nim.","license":"MIT","web":"https://github.com/dom96/jester"},{"name":"redissessions","url":"https://github.com/ithkuil/redissessions/","method":"git","tags":["jester","sessions"],"description":"Redis-backed sessions for jester","license":"MIT","web":""}]"#;
        let p = parse_nim_packages(json);
        assert_eq!(p.len(), 5);
        assert_eq!(p[4].name, "rochedb_nif");
        assert_eq!(p[4].url, "https://github.com/puffball1567/koutendb-nif");
        let hits: Vec<&str> = search_nim_packages(&p, "jester", 10)
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(hits, ["jester", "redissessions"]);
        assert_eq!(search_nim_packages(&p, "codec", 10)[0].name, "nifkit");
        assert!(search_nim_packages(&p, "  ", 10).is_empty());
        assert!(
            p[2].row()
                .starts_with("jester   A sinatra-like web framework for Nim.   [web, http]")
        );
        assert_eq!(
            nim_package_url(&p, "Jester").as_deref(),
            Some("https://github.com/dom96/jester/")
        );
        assert_eq!(
            nim_package_url(&p, "https://x.org/a").as_deref(),
            Some("https://x.org/a")
        );
    }
}
