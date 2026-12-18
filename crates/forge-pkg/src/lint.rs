//! Lints `Cargo.toml` and `craw.toml` text: syntax errors, unknown tables and keys (with a
//! "did you mean" fix), wrong values and types, and missing required fields.  Pure: text in,
//! positioned findings out, so the IDE can run it on every debounced edit.
//!
//! The known names come from [`crate::schema`]; what each key may hold is the [`RULES`] table.

use std::ops::Range;
use std::path::Path;

use toml_edit::{Document, Item, TableLike, Value};

use crate::schema::{self, KeyDoc};

/// Which manifest is linted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    Cargo,
    Craw,
}

impl Flavor {
    /// `Cargo.toml` or `craw.toml` (any other file name: `None`).
    pub fn of(path: &Path) -> Option<Flavor> {
        let name = path.file_name()?.to_str()?;
        if name.eq_ignore_ascii_case("Cargo.toml") {
            Some(Flavor::Cargo)
        } else if name.eq_ignore_ascii_case("craw.toml") {
            Some(Flavor::Craw)
        } else {
            None
        }
    }

    /// The name shown as the diagnostics' source.
    pub fn source(self) -> &'static str {
        match self {
            Flavor::Cargo => "Cargo.toml",
            Flavor::Craw => "craw.toml",
        }
    }

    fn craw(self) -> bool {
        self == Flavor::Craw
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// One finding; columns count characters, `end_col` is exclusive and on `line`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestDiag {
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
    pub severity: Severity,
    /// A stable id per rule (`manifest-edition`).
    pub code: &'static str,
    pub message: String,
    /// Text to put over the range (the "did you mean" fix).
    pub fix: Option<String>,
}

/// A finding with a byte span of the text.
struct Finding {
    span: Range<usize>,
    severity: Severity,
    code: &'static str,
    message: String,
    fix: Option<String>,
}

fn found(
    span: Option<Range<usize>>,
    severity: Severity,
    code: &'static str,
    message: String,
) -> Finding {
    Finding {
        span: span.unwrap_or(0..0),
        severity,
        code,
        message,
        fix: None,
    }
}

fn error(span: Option<Range<usize>>, code: &'static str, message: String) -> Finding {
    found(span, Severity::Error, code, message)
}

fn warning(span: Option<Range<usize>>, code: &'static str, message: String) -> Finding {
    found(span, Severity::Warning, code, message)
}

/// The findings for `text`, in document order.  `dir` is the manifest's folder (for `craw.toml`'s
/// `entry`); `None` skips the checks that look at files.
pub fn lint(flavor: Flavor, text: &str, dir: Option<&Path>) -> Vec<ManifestDiag> {
    let findings = match Document::parse(text) {
        Err(e) => vec![error(e.span(), "manifest-syntax", e.message().to_string())],
        Ok(doc) => {
            let cx = Cx { flavor, dir };
            let root = doc.as_table();
            let mut all = table_findings(&cx, root, &[]);
            all.extend(required_fields(&cx, root));
            all
        }
    };
    let mut out: Vec<ManifestDiag> = findings.into_iter().map(|f| place(text, f)).collect();
    out.sort_by_key(|d| (d.line, d.col));
    out
}

/// Byte span to line and character columns.
fn place(text: &str, f: Finding) -> ManifestDiag {
    let start = f.span.start.min(text.len());
    let line = text[..start].matches('\n').count();
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_text = text[line_start..].lines().next().unwrap_or("");
    let line_len = line_text.chars().count();
    let col = text[line_start..start].chars().count().min(line_len);
    let end = f.span.end.clamp(start, line_start + line_text.len());
    let end_col = col + text[start..end].chars().count();
    // An empty range at the end of a line marks the last character instead.
    let (col, end_col) = if end_col == col && col > 0 && col == line_len {
        (col - 1, col)
    } else {
        (col, end_col)
    };
    ManifestDiag {
        line,
        col,
        end_col,
        severity: f.severity,
        code: f.code,
        message: f.message,
        fix: f.fix,
    }
}

struct Cx<'a> {
    flavor: Flavor,
    dir: Option<&'a Path>,
}

// ---- what a table at a path holds ------------------------------------------------------

enum Node {
    /// The document's top level.
    Root,
    /// A table with known keys (and sub-tables named in the second list).
    Keys(&'static [KeyDoc], &'static [&'static str]),
    /// Dependencies by crate name.
    Deps,
    /// Free names, each a table of its own kind.
    Map,
    /// Nothing is checked inside.
    Free,
}

const PLATFORM_KEYS: &[KeyDoc] = &[
    ("dependencies", ""),
    ("dev-dependencies", ""),
    ("build-dependencies", ""),
    ("dev_dependencies", ""),
    ("build_dependencies", ""),
];

fn is_deps(name: &str) -> bool {
    matches!(
        name,
        "dependencies"
            | "dev-dependencies"
            | "build-dependencies"
            | "dev_dependencies"
            | "build_dependencies"
    )
}

fn node_of(flavor: Flavor, path: &[&str]) -> Node {
    let known = |table: &str| match schema::keys_of(flavor.craw(), table) {
        [] => Node::Free,
        keys => Node::Keys(keys, &[]),
    };
    match path {
        [] => Node::Root,
        [d] if is_deps(d) => Node::Deps,
        ["workspace", "dependencies"] => Node::Deps,
        ["patch", _] => Node::Deps,
        ["patch"] | ["profile"] | ["target"] | ["profile", _, "package"] => Node::Map,
        ["target", _] => Node::Keys(PLATFORM_KEYS, &[]),
        ["target", _, d] if is_deps(d) => Node::Deps,
        ["profile", _] => Node::Keys(schema::PROFILE_KEYS, &["build-override", "package"]),
        ["profile", _, "build-override"] | ["profile", _, "package", _] => {
            Node::Keys(schema::PROFILE_KEYS, &[])
        }
        ["workspace"] => Node::Keys(schema::WORKSPACE_KEYS, &[]),
        [t @ ("package" | "lib" | "bin" | "example" | "test" | "bench" | "project")] => known(t),
        ["workspace", "package"] => known("workspace.package"),
        _ => Node::Free,
    }
}

/// The tables and keys of a manifest's top level.
fn root_names(flavor: Flavor) -> Vec<&'static str> {
    let tables = schema::tables_of(flavor.craw());
    let mut names: Vec<&str> = tables
        .iter()
        .map(|(n, ..)| n.split('.').next().unwrap_or(n))
        .collect();
    names.extend(match flavor {
        Flavor::Cargo => &["cargo-features", "dev_dependencies", "build_dependencies"][..],
        // Craw reads `name` and `entry` line by line, wherever they are.
        Flavor::Craw => &["name", "entry"][..],
    });
    names.dedup();
    names
}

// ---- the walk --------------------------------------------------------------------------

/// The tables inside `item` (a table, each table of an array, an inline table).
fn child_tables(item: &Item) -> Vec<&dyn TableLike> {
    match item {
        Item::Table(t) => vec![t as &dyn TableLike],
        Item::ArrayOfTables(a) => a.iter().map(|t| t as &dyn TableLike).collect(),
        Item::Value(Value::InlineTable(t)) => vec![t as &dyn TableLike],
        _ => Vec::new(),
    }
}

fn table_findings(cx: &Cx, table: &dyn TableLike, path: &[&str]) -> Vec<Finding> {
    let node = node_of(cx.flavor, path);
    let own = match &node {
        Node::Root => unknown_keys(table, &root_names(cx.flavor), "table"),
        Node::Keys(keys, subs) => {
            let names: Vec<&str> = keys
                .iter()
                .map(|(n, _)| *n)
                .chain(subs.iter().copied())
                .collect();
            unknown_keys(table, &names, "key")
        }
        Node::Deps => table
            .iter()
            .flat_map(|(name, item)| dependency(table, name, item))
            .collect(),
        Node::Map | Node::Free => Vec::new(),
    };
    let rules = RULES
        .iter()
        .filter(|r| r.tables.iter().any(|p| path_matches(p, path)))
        .filter_map(|r| Some((r.check, table.get_key_value(r.key)?)))
        .flat_map(|(check, (key, item))| verify_one(check, key.get(), item));
    let entry = (cx.flavor.craw() && matches!(path, [] | ["project"]))
        .then(|| entry_exists(cx, table))
        .flatten();
    let inside: Vec<Finding> = match node {
        Node::Deps | Node::Free => Vec::new(),
        _ => table
            .iter()
            .flat_map(|(key, item)| {
                let child: Vec<&str> = path.iter().copied().chain([key]).collect();
                child_tables(item)
                    .into_iter()
                    .flat_map(|t| table_findings(cx, t, &child))
                    .collect::<Vec<_>>()
            })
            .collect(),
    };
    own.into_iter()
        .chain(rules)
        .chain(entry)
        .chain(inside)
        .collect()
}

/// `a.b.*` against a table path.
fn path_matches(pattern: &str, path: &[&str]) -> bool {
    let mut parts = pattern.split('.');
    path.iter()
        .all(|p| parts.next().is_some_and(|q| q == "*" || q == *p))
        && parts.next().is_none()
}

// ---- unknown names ---------------------------------------------------------------------

/// `a_b` and `a-b` are one name (Cargo takes the underscore spelling of several keys).
fn same_name(a: &str, b: &str) -> bool {
    let dash = |c: char| matches!(c, '-' | '_');
    a.chars().count() == b.chars().count()
        && a.chars()
            .zip(b.chars())
            .all(|(x, y)| x == y || (dash(x) && dash(y)))
}

fn unknown_keys(table: &dyn TableLike, allowed: &[&str], what: &str) -> Vec<Finding> {
    table
        .iter()
        .filter(|(name, _)| !allowed.iter().any(|a| same_name(a, name)))
        .map(|(name, _)| {
            let span = table.key(name).and_then(|k| k.span());
            let hint = did_you_mean(name, allowed);
            let message = match hint {
                Some(h) => format!("unknown {what} `{name}`; did you mean `{h}`?"),
                None => format!("unknown {what} `{name}`"),
            };
            Finding {
                fix: hint.map(str::to_string),
                ..warning(span, "manifest-unknown-key", message)
            }
        })
        .collect()
}

/// The closest of `names` to `name`, when it is near enough to be a typo.
fn did_you_mean<'a>(name: &str, names: &[&'a str]) -> Option<&'a str> {
    let limit = (name.chars().count() / 3).clamp(1, 3);
    names
        .iter()
        .map(|n| (distance(&name.to_lowercase(), n), *n))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| n)
}

/// Levenshtein distance.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + usize::from(ca != *cb)).min(up + 1).min(row[j] + 1);
            diag = up;
        }
    }
    row[b.len()]
}

// ---- dependencies ----------------------------------------------------------------------

fn dependency(table: &dyn TableLike, name: &str, item: &Item) -> Vec<Finding> {
    let key_span = table.key(name).and_then(|k| k.span());
    if let Some(v) = item.as_value().and_then(Value::as_str) {
        return requirement(item.span(), v).into_iter().collect();
    }
    let Some(deps) = item.as_table_like() else {
        return vec![error(
            item.span().or(key_span),
            "manifest-type",
            format!("dependency `{name}` must be a version string or a table"),
        )];
    };
    let keys: Vec<&str> = schema::DEPENDENCY_KEYS.iter().map(|(n, _)| *n).collect();
    let version = deps
        .get_key_value("version")
        .and_then(|(_, v)| v.as_value()?.as_str().map(|s| (v.span(), s)))
        .and_then(|(span, s)| requirement(span, s));
    let both = deps.contains_key("path") && deps.contains_key("git");
    unknown_keys(deps, &keys, "dependency key")
        .into_iter()
        .chain(version)
        .chain(both.then(|| {
            warning(
                key_span,
                "manifest-dep-source",
                format!("dependency `{name}` sets both `path` and `git`"),
            )
        }))
        .chain(
            ["features"]
                .iter()
                .filter_map(|k| deps.get_key_value(k))
                .flat_map(|(k, i)| verify_one(Check::StrList, k.get(), i)),
        )
        .chain(
            ["optional", "default-features", "public"]
                .iter()
                .filter_map(|k| deps.get_key_value(k))
                .flat_map(|(k, i)| verify_one(Check::Bool, k.get(), i)),
        )
        .collect()
}

fn requirement(span: Option<Range<usize>>, req: &str) -> Option<Finding> {
    semver::VersionReq::parse(req).err().map(|e| {
        error(
            span,
            "manifest-dep-version",
            format!("invalid version requirement `{req}`: {e}"),
        )
    })
}

// ---- values ----------------------------------------------------------------------------

/// What a key may hold.
#[derive(Clone, Copy)]
enum Check {
    Str,
    Bool,
    StrList,
    StrOrBool,
    BoolOrList,
    /// A SemVer version.
    Version,
    /// Crate types.
    CrateTypes,
    /// A positive integer.
    Count,
    /// One of the strings (or a bool, or one of the integers).
    Choice {
        code: &'static str,
        words: &'static [&'static str],
        bool_ok: bool,
        ints: &'static [i64],
    },
}

const EDITION: Check = Check::Choice {
    code: "manifest-edition",
    words: &["2015", "2018", "2021", "2024"],
    bool_ok: false,
    ints: &[],
};
const RESOLVER: Check = Check::Choice {
    code: "manifest-resolver",
    words: &["1", "2", "3"],
    bool_ok: false,
    ints: &[],
};
const CRATE_TYPES: &[&str] = &[
    "bin",
    "lib",
    "rlib",
    "dylib",
    "cdylib",
    "staticlib",
    "proc-macro",
];

struct Rule {
    /// Table paths (`*` for any one name).
    tables: &'static [&'static str],
    key: &'static str,
    check: Check,
}

const TARGETS: &[&str] = &["bin", "example", "test", "bench"];
const PROFILES: &[&str] = &[
    "profile.*",
    "profile.*.build-override",
    "profile.*.package.*",
];

const fn rule(tables: &'static [&'static str], key: &'static str, check: Check) -> Rule {
    Rule { tables, key, check }
}

const RULES: &[Rule] = &[
    rule(&["package"], "name", Check::Str),
    rule(&["package"], "version", Check::Version),
    rule(&["package"], "edition", EDITION),
    rule(&["package"], "authors", Check::StrList),
    rule(&["package"], "description", Check::Str),
    rule(&["package"], "license", Check::Str),
    rule(&["package"], "license-file", Check::Str),
    rule(&["package"], "repository", Check::Str),
    rule(&["package"], "homepage", Check::Str),
    rule(&["package"], "documentation", Check::Str),
    rule(&["package"], "readme", Check::StrOrBool),
    rule(&["package"], "keywords", Check::StrList),
    rule(&["package"], "categories", Check::StrList),
    rule(&["package"], "rust-version", Check::Str),
    rule(&["package"], "publish", Check::BoolOrList),
    rule(&["package"], "build", Check::StrOrBool),
    rule(&["package"], "exclude", Check::StrList),
    rule(&["package"], "include", Check::StrList),
    rule(&["package"], "default-run", Check::Str),
    rule(&["package"], "resolver", RESOLVER),
    rule(&["package"], "workspace", Check::Str),
    rule(&["package"], "links", Check::Str),
    rule(&["project"], "name", Check::Str),
    rule(&["project"], "entry", Check::Str),
    rule(&["workspace.package"], "version", Check::Version),
    rule(&["workspace.package"], "edition", EDITION),
    rule(&["workspace"], "members", Check::StrList),
    rule(&["workspace"], "exclude", Check::StrList),
    rule(&["workspace"], "default-members", Check::StrList),
    rule(&["workspace"], "resolver", RESOLVER),
    rule(&["lib"], "name", Check::Str),
    rule(&["lib"], "path", Check::Str),
    rule(&["lib"], "crate-type", Check::CrateTypes),
    rule(&["lib"], "crate_type", Check::CrateTypes),
    rule(&["lib"], "edition", EDITION),
    rule(&["lib"], "proc-macro", Check::Bool),
    rule(
        &["lib", "bin", "example", "test", "bench"],
        "test",
        Check::Bool,
    ),
    rule(
        &["lib", "bin", "example", "test", "bench"],
        "doctest",
        Check::Bool,
    ),
    rule(
        &["lib", "bin", "example", "test", "bench"],
        "bench",
        Check::Bool,
    ),
    rule(
        &["lib", "bin", "example", "test", "bench"],
        "doc",
        Check::Bool,
    ),
    rule(
        &["lib", "bin", "example", "test", "bench"],
        "harness",
        Check::Bool,
    ),
    rule(TARGETS, "name", Check::Str),
    rule(TARGETS, "path", Check::Str),
    rule(TARGETS, "edition", EDITION),
    rule(TARGETS, "crate-type", Check::CrateTypes),
    rule(TARGETS, "required-features", Check::StrList),
    rule(
        PROFILES,
        "opt-level",
        Check::Choice {
            code: "manifest-opt-level",
            words: &["s", "z"],
            bool_ok: false,
            ints: &[0, 1, 2, 3],
        },
    ),
    rule(
        PROFILES,
        "lto",
        Check::Choice {
            code: "manifest-lto",
            words: &["thin", "fat", "off"],
            bool_ok: true,
            ints: &[],
        },
    ),
    rule(
        PROFILES,
        "panic",
        Check::Choice {
            code: "manifest-panic",
            words: &["unwind", "abort"],
            bool_ok: false,
            ints: &[],
        },
    ),
    rule(
        PROFILES,
        "debug",
        Check::Choice {
            code: "manifest-debug",
            words: &[
                "none",
                "line-directives-only",
                "line-tables-only",
                "limited",
                "full",
            ],
            bool_ok: true,
            ints: &[0, 1, 2],
        },
    ),
    rule(
        PROFILES,
        "strip",
        Check::Choice {
            code: "manifest-strip",
            words: &["none", "debuginfo", "symbols"],
            bool_ok: true,
            ints: &[],
        },
    ),
    rule(PROFILES, "debug-assertions", Check::Bool),
    rule(PROFILES, "overflow-checks", Check::Bool),
    rule(PROFILES, "incremental", Check::Bool),
    rule(PROFILES, "rpath", Check::Bool),
    rule(PROFILES, "codegen-units", Check::Count),
    rule(PROFILES, "inherits", Check::Str),
];

fn type_error(key: &str, expected: &str, v: &Value, span: Option<Range<usize>>) -> Finding {
    error(
        span,
        "manifest-type",
        format!("`{key}` must be {expected}, found {}", v.type_name()),
    )
}

/// The findings for `item` held by `key` under `check`.  A table in place of a value is how a
/// key inherits from the workspace (`version.workspace = true`): nothing to check.
fn verify_one(check: Check, key: &str, item: &Item) -> Vec<Finding> {
    let Some(v) = item.as_value().filter(|v| !v.is_inline_table()) else {
        return Vec::new();
    };
    let at = v.span();
    match (check, v) {
        (Check::Str, Value::String(_)) | (Check::Bool, Value::Boolean(_)) => Vec::new(),
        (Check::Str, _) => vec![type_error(key, "a string", v, at)],
        (Check::Bool, _) => vec![type_error(key, "true or false", v, at)],
        (Check::StrOrBool, Value::String(_) | Value::Boolean(_)) => Vec::new(),
        (Check::StrOrBool, _) => vec![type_error(key, "a string or a boolean", v, at)],
        (Check::BoolOrList, Value::Boolean(_) | Value::Array(_)) => Vec::new(),
        (Check::BoolOrList, _) => vec![type_error(key, "a boolean or an array", v, at)],
        (Check::StrList, Value::Array(a)) => a
            .iter()
            .filter(|e| !e.is_str())
            .map(|e| type_error(key, "a list of strings", e, e.span()))
            .collect(),
        (Check::StrList, _) => vec![type_error(key, "an array of strings", v, at)],
        (Check::Version, Value::String(s)) => semver::Version::parse(s.value())
            .err()
            .map(|e| {
                error(
                    at,
                    "manifest-version",
                    format!("invalid version `{}`: {e}", s.value()),
                )
            })
            .into_iter()
            .collect(),
        (Check::Version, _) => vec![type_error(key, "a version string", v, at)],
        (Check::CrateTypes, Value::Array(a)) => a
            .iter()
            .filter(|e| !e.as_str().is_some_and(|s| CRATE_TYPES.contains(&s)))
            .map(|e| {
                error(
                    e.span(),
                    "manifest-crate-type",
                    format!(
                        "invalid crate type; expected one of: {}",
                        CRATE_TYPES.join(", ")
                    ),
                )
            })
            .collect(),
        (Check::CrateTypes, _) => vec![type_error(key, "an array of crate types", v, at)],
        (Check::Count, Value::Integer(i)) if *i.value() >= 1 => Vec::new(),
        (Check::Count, _) => vec![type_error(key, "a positive integer", v, at)],
        (
            Check::Choice {
                code,
                words,
                bool_ok,
                ints,
            },
            _,
        ) => {
            let ok = match v {
                Value::String(s) => words.contains(&s.value().as_str()),
                Value::Boolean(_) => bool_ok,
                Value::Integer(i) => ints.contains(i.value()),
                _ => false,
            };
            if ok {
                return Vec::new();
            }
            let options: Vec<String> = ints
                .iter()
                .map(i64::to_string)
                .chain(words.iter().map(|w| format!("\"{w}\"")))
                .chain(bool_ok.then(|| "true".to_string()))
                .chain(bool_ok.then(|| "false".to_string()))
                .collect();
            vec![error(
                at,
                code,
                format!("invalid `{key}`; expected one of: {}", options.join(", ")),
            )]
        }
    }
}

// ---- required fields and craw.toml's entry -------------------------------------------------

/// `[package]` of a `Cargo.toml` needs a name (and says so on its header).
fn required_fields(cx: &Cx, root: &dyn TableLike) -> Vec<Finding> {
    let Some((key, package)) = root
        .get_key_value("package")
        .filter(|_| cx.flavor == Flavor::Cargo)
        .and_then(|(k, i)| Some((k, i.as_table_like()?)))
    else {
        return Vec::new();
    };
    let span = key.span();
    let no_name = (!package.contains_key("name")).then(|| {
        error(
            span.clone(),
            "manifest-missing-name",
            "`[package]` needs a `name`".to_string(),
        )
    });
    // Cargo takes 0.0.0 for a package without a version, and never publishes it.
    let unpublished = package.get("publish").and_then(Item::as_bool) == Some(false);
    let no_version = (!package.contains_key("version") && !unpublished).then(|| {
        warning(
            span,
            "manifest-missing-version",
            "`[package]` has no `version` (Cargo uses 0.0.0 and cannot publish it)".to_string(),
        )
    });
    no_name.into_iter().chain(no_version).collect()
}

/// `entry` of a `craw.toml`: the file must exist in the project folder.
fn entry_exists(cx: &Cx, table: &dyn TableLike) -> Option<Finding> {
    let dir = cx.dir?;
    let (_, item) = table.get_key_value("entry")?;
    let entry = item.as_str().filter(|e| !e.is_empty())?;
    (!dir.join(entry).is_file()).then(|| {
        warning(
            item.span(),
            "craw-entry",
            format!("the entry file `{entry}` does not exist"),
        )
    })
}

#[cfg(test)]
mod tests;
