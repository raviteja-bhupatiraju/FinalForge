//! crates.io completion in `Cargo.toml`: crate names while a dependency
//! is typed (from the crates.io search), and versions inside its quotes
//! (from the crates.io index).  Lookups run on a worker thread through the
//! IDE's HTTP client (`forge_pkg::Http`, ureq + rustls).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;

use super::*;
use crate::pkg::schema::{Shape::Array, Shape::Once, keys_of, tables_of};
use ccl::extra::{CodeEdit, CompletionEntry, CompletionEntryKind, TextPos};

/// What the caret is on in a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CargoSpot {
    /// A dependency's name being typed at the start of a line of a
    /// dependency table; `col` is where it starts.
    Name { prefix: String, col: usize },
    /// Inside the quotes of `krate`'s version; `col` is after the quote.
    Version {
        krate: String,
        prefix: String,
        col: usize,
    },
    /// A table name being typed in a header (`[`, `[[`); `col` is where the name starts.
    Table {
        prefix: String,
        col: usize,
        array: bool,
    },
    /// A key being typed at the start of a line of `table` (`[[bin]]` is `bin`).
    Key {
        prefix: String,
        col: usize,
        table: String,
    },
}

/// A crates.io lookup.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CratesQuery {
    Search(String),
    Versions(String),
}

impl CratesQuery {
    pub fn url(&self) -> String {
        match self {
            CratesQuery::Search(q) => format!(
                "https://crates.io/api/v1/crates?per_page=20&q={}",
                url_encode(q)
            ),
            CratesQuery::Versions(name) => format!("https://index.crates.io/{}", index_path(name)),
        }
    }
}

/// Fetches a query's response body (`None` on failure).
pub type CratesFetch = Arc<dyn Fn(&CratesQuery) -> Option<String> + Send + Sync>;

/// A crate from the search.
#[derive(Clone, Debug, PartialEq)]
pub struct CrateInfo {
    pub name: String,
    pub version: String,
    pub description: String,
}

#[derive(Default)]
pub struct CratesState {
    /// The newest lookup; older answers are dropped.
    generation: Arc<AtomicU64>,
    search: HashMap<String, Vec<CrateInfo>>,
    versions: HashMap<String, Vec<String>>,
    /// Replaces `curl` (tests).
    pub fetch: Option<CratesFetch>,
}

/// Whether `path` is a Cargo manifest, or a Craw project file (`craw.toml` has Cargo-style
/// `[dependencies]` tables).
pub fn is_manifest(path: &Path) -> bool {
    path.file_name().is_some_and(|n| {
        n.eq_ignore_ascii_case("Cargo.toml") || n.eq_ignore_ascii_case("craw.toml")
    })
}

/// The spot at `pos` in the manifest `lines`, if completion applies there.
pub fn cargo_spot(lines: &[String], pos: TextPos) -> Option<CargoSpot> {
    let line = lines.get(pos.line)?;
    let before: String = line.chars().take(pos.col).collect();
    if let Some(spot) = table_spot(&before) {
        return Some(spot);
    }
    // The table the line is in.
    let header = lines[..pos.line]
        .iter()
        .rev()
        .map(|l| l.trim())
        .find(|l| l.starts_with('['))?;
    let table = table_name(header);
    let (deps, named) = match table.rfind("dependencies") {
        Some(i) => {
            let rest = &table[i + "dependencies".len()..];
            match rest.strip_prefix('.') {
                Some(name) => (true, Some(name.trim_matches('"').to_string())),
                None => (rest.is_empty(), None),
            }
        }
        None => (false, None),
    };
    if !deps {
        return key_spot(
            table,
            &before,
            line.chars().skip(pos.col).collect::<String>().as_str(),
        );
    }
    // Compiled once: this runs on every keystroke in a manifest.
    const IDENT: &str = r"[A-Za-z0-9_-]+";
    static NAMED_VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^\s*version\s*=\s*"()([^"]*)$"#).unwrap());
    static VERSIONS: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        [
            Regex::new(&format!(r#"^\s*({IDENT})\s*=\s*"([^"]*)$"#)).unwrap(),
            Regex::new(&format!(
                r#"^\s*({IDENT})\s*=\s*\{{.*\bversion\s*=\s*"([^"]*)$"#
            ))
            .unwrap(),
        ]
    });
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"^(\s*)({IDENT})$")).unwrap());
    let version_in = |re: &Regex| {
        re.captures(&before).map(|c| {
            (
                c.get(1).map(|m| m.as_str().to_string()),
                c.get(2).map(|m| m.as_str().to_string()).unwrap_or_default(),
            )
        })
    };
    if let Some(krate) = named {
        let (_, prefix) = version_in(&NAMED_VERSION)?;
        let col = pos.col - prefix.chars().count();
        return Some(CargoSpot::Version { krate, prefix, col });
    }
    for re in VERSIONS.iter() {
        if let Some((Some(krate), prefix)) = version_in(re) {
            let col = pos.col - prefix.chars().count();
            return Some(CargoSpot::Version { krate, prefix, col });
        }
    }
    // A name that already has a value is not completed.
    if line.chars().skip(pos.col).any(|c| c == '=') {
        return None;
    }
    let c = NAME.captures(&before)?;
    Some(CargoSpot::Name {
        prefix: c[2].to_string(),
        col: c[1].chars().count(),
    })
}

/// The name of the table a header line opens (`[[bin]]` is `bin`).
fn table_name(header: &str) -> &str {
    header.trim_start_matches('[').trim_end_matches(']').trim()
}

/// A table name being typed in a header: `before` is the line up to the caret.
fn table_spot(before: &str) -> Option<CargoSpot> {
    static HEADER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^\s*(\[\[?)\s*([A-Za-z0-9_.'"()-]*)$"#).unwrap());
    let c = HEADER.captures(before)?;
    let prefix = c[2].to_string();
    Some(CargoSpot::Table {
        col: before.chars().count() - prefix.chars().count(),
        array: &c[1] == "[[",
        prefix,
    })
}

/// A key being typed in `table`: only an identifier before the caret, no `=` after it.
fn key_spot(table: &str, before: &str, rest: &str) -> Option<CargoSpot> {
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\s*)([A-Za-z0-9_-]*)$").unwrap());
    if rest.contains('=') {
        return None;
    }
    let c = KEY.captures(before)?;
    Some(CargoSpot::Key {
        prefix: c[2].to_string(),
        col: c[1].chars().count(),
        table: table.to_string(),
    })
}

/// 0 when `name` starts with `prefix`, 1 when it contains it (ignoring case); `None` otherwise.
fn match_rank(name: &str, prefix: &str) -> Option<u8> {
    let (name, prefix) = (name.to_ascii_lowercase(), prefix.to_ascii_lowercase());
    if name.starts_with(&prefix) {
        Some(0)
    } else {
        name.contains(&prefix).then_some(1)
    }
}

/// The names of the tables opened by header lines other than line `skip`.
fn headers(lines: &[String], skip: usize) -> Vec<&str> {
    lines
        .iter()
        .enumerate()
        .filter(|&(n, l)| n != skip && l.trim_start().starts_with('['))
        .map(|(_, l)| table_name(l.trim()))
        .collect()
}

/// The keys already set in the table around line `at`.
fn present_keys(lines: &[String], at: usize) -> Vec<&str> {
    let is_header = |l: &String| l.trim_start().starts_with('[');
    let start = lines[..at].iter().rposition(is_header).map_or(0, |i| i + 1);
    let end = lines[at + 1..]
        .iter()
        .position(is_header)
        .map_or(lines.len(), |i| at + 1 + i);
    (start..end)
        .filter(|&n| n != at)
        .filter_map(|n| lines[n].split_once('=').map(|(k, _)| k.trim()))
        .collect()
}

/// Static completions for a table or key spot of a Cargo.toml (`craw` false) or craw.toml.
pub fn manifest_entries(
    craw: bool,
    lines: &[String],
    pos: TextPos,
    spot: &CargoSpot,
) -> Vec<CompletionEntry> {
    let ranked = |rank: Option<u8>, n: usize| rank.map(|r| format!("{r}{n:03}"));
    match spot {
        CargoSpot::Table { prefix, array, .. } => {
            let present = headers(lines, pos.line);
            tables_of(craw)
                .iter()
                .enumerate()
                .filter(|(_, (name, _, shape))| {
                    (*shape == Array) == *array && (*shape != Once || !present.contains(name))
                })
                .filter_map(|(n, &(name, doc, _))| {
                    let sort = ranked(match_rank(name, prefix), n)?;
                    let mut entry = CompletionEntry::new(name, CompletionEntryKind::Table);
                    entry.detail = Some(doc.into());
                    entry.sort_text = Some(sort);
                    if let Some((head, tail)) = name.split_once("(...)") {
                        entry.insert_text = format!("{head}($1){tail}");
                        entry.is_snippet = true;
                        entry.filter_text = Some(name.into());
                    }
                    Some(entry)
                })
                .collect()
        }
        CargoSpot::Key { prefix, table, .. } => {
            let present = present_keys(lines, pos.line);
            let rest_empty = lines[pos.line]
                .chars()
                .skip(pos.col)
                .all(char::is_whitespace);
            keys_of(craw, table)
                .iter()
                .enumerate()
                .filter(|(_, (name, _))| !present.contains(name))
                .filter_map(|(n, &(name, doc))| {
                    let sort = ranked(match_rank(name, prefix), n)?;
                    let mut entry = CompletionEntry::new(name, CompletionEntryKind::Key);
                    entry.detail = Some(doc.into());
                    entry.sort_text = Some(sort);
                    if rest_empty {
                        entry.insert_text = format!("{name} = ");
                    }
                    Some(entry)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The crates of a crates.io search response, in its order.
pub fn parse_search(body: &str) -> Vec<CrateInfo> {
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
            CrateInfo {
                name: s(c, "name"),
                version: if stable.is_empty() {
                    s(c, "max_version")
                } else {
                    stable
                },
                description: s(c, "description").trim().to_string(),
            }
        })
        .filter(|c| !c.name.is_empty())
        .collect()
}

/// The versions in a crates.io index file, newest first: releases, then
/// (when there are none) pre-releases; yanked ones left out.
pub fn parse_versions(body: &str) -> Vec<String> {
    let mut all: Vec<String> = body
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| !v.get("yanked").and_then(|y| y.as_bool()).unwrap_or(false))
        .filter_map(|v| v.get("vers").and_then(|x| x.as_str()).map(str::to_string))
        .collect();
    let key = |v: &String| {
        let (core, pre) = v.split_once('-').unwrap_or((v, ""));
        let nums: Vec<u64> = core
            .split('.')
            .map(|n| n.split('+').next().unwrap_or("0").parse().unwrap_or(0))
            .collect();
        (nums, pre.is_empty())
    };
    all.sort_by_key(|v| std::cmp::Reverse(key(v)));
    all.dedup();
    if all.iter().any(|v| !v.contains('-')) {
        all.retain(|v| !v.contains('-'));
    }
    all.truncate(30);
    all
}

/// Where a crate's file is in the crates.io index (XCUT-18: one copy, in forge-pkg).
pub fn index_path(name: &str) -> String {
    crate::pkg::registry::crates_index_path(name)
}

pub fn url_encode(s: &str) -> String {
    crate::pkg::registry::url_encode(s)
}

/// The query through the package client: cached on disk, revalidated, retried, offline-aware.
/// The client carries the user's Packages settings (PKG-06: Offline applies here too).
pub fn fetch_via(http: crate::pkg::Http) -> CratesFetch {
    Arc::new(move |q| http.get(&q.url()).ok().map(|a| a.body))
}

impl Ide {
    /// After an edit of a manifest: crate names or versions for the spot
    /// at the caret.  `manual` (Ctrl+Space) also searches for one letter.
    pub fn crates_lookup(&mut self, app: &mut App, editor: ComponentId, manual: bool) {
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        if !is_manifest(&self.docs[i].path) {
            return;
        }
        let e = &app[self.docs[i].editor];
        let lines: Vec<String> = (0..e.line_count()).map(|l| e.line_text(l)).collect();
        let pos = e.caret();
        let craw = self.docs[i]
            .path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("craw.toml"));
        let spot = cargo_spot(&lines, pos);
        // Tables and keys come from static lists: shown at once, without a request. A bare key
        // list (empty line) only opens on Ctrl+Space.
        if let Some(spot @ (CargoSpot::Table { .. } | CargoSpot::Key { .. })) = &spot {
            let (CargoSpot::Table { prefix, col, .. } | CargoSpot::Key { prefix, col, .. }) = spot
            else {
                return;
            };
            let is_key = matches!(spot, CargoSpot::Key { .. });
            let entries = manifest_entries(craw, &lines, pos, spot);
            let wanted = (manual || !is_key || !prefix.is_empty()) && !entries.is_empty();
            if let Some(e) = app.get_mut::<CodeEdit>(editor).filter(|_| wanted) {
                e.show_completions(TextPos::new(pos.line, *col), entries);
            }
            return;
        }
        let query = match spot {
            Some(CargoSpot::Name { prefix, .. })
                if prefix.len() >= 2 || (manual && !prefix.is_empty()) =>
            {
                CratesQuery::Search(prefix)
            }
            Some(CargoSpot::Version { krate, .. }) => CratesQuery::Versions(krate),
            _ => return,
        };
        let generation = self.crates.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if self.crates_show(app, editor, &query) {
            return;
        }
        let fetch = self.crates.fetch.clone().unwrap_or_else(|| {
            fetch_via(
                super::features::packages::PkgSettings::from(&self.settings.features).http(false),
            )
        });
        let current = self.crates.generation.clone();
        let sender = app.sender();
        let me = self.me();
        std::thread::spawn(move || {
            // Typing on starts a newer lookup: only the last one is made.
            std::thread::sleep(Duration::from_millis(150));
            if current.load(Ordering::SeqCst) != generation {
                return;
            }
            let body = fetch(&query);
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.crates_arrived(app, editor, generation, query, body)
                });
            });
        });
    }

    pub fn crates_arrived(
        &mut self,
        app: &mut App,
        editor: ComponentId,
        generation: u64,
        query: CratesQuery,
        body: Option<String>,
    ) {
        let Some(body) = body else {
            let offline =
                super::features::packages::PkgSettings::from(&self.settings.features).offline;
            if !offline && self.crates.generation.load(Ordering::SeqCst) == generation {
                self.set_status(app, "crates.io could not be reached.");
            }
            return;
        };
        match &query {
            CratesQuery::Search(q) => {
                self.crates.search.insert(q.clone(), parse_search(&body));
            }
            CratesQuery::Versions(name) => {
                self.crates
                    .versions
                    .insert(name.clone(), parse_versions(&body));
            }
        }
        if self.crates.generation.load(Ordering::SeqCst) == generation {
            self.crates_show(app, editor, &query);
        }
    }

    /// Shows the cached answer to `query` at the caret, when the caret is
    /// still on a spot it answers; `false` when it is not cached.
    pub fn crates_show(&mut self, app: &mut App, editor: ComponentId, query: &CratesQuery) -> bool {
        let Some(e) = app.get_mut::<CodeEdit>(editor) else {
            return true;
        };
        let lines: Vec<String> = (0..e.line_count()).map(|l| e.line_text(l)).collect();
        let pos = e.caret();
        let spot = cargo_spot(&lines, pos);
        let rest_empty = lines
            .get(pos.line)
            .is_some_and(|l| l.chars().skip(pos.col).all(char::is_whitespace));
        match (query, spot) {
            (CratesQuery::Search(q), Some(CargoSpot::Name { prefix, col })) => {
                let Some(found) = self.crates.search.get(q) else {
                    return false;
                };
                if !prefix
                    .to_ascii_lowercase()
                    .starts_with(&q.to_ascii_lowercase())
                {
                    return true;
                }
                let entries = found
                    .iter()
                    .enumerate()
                    .map(|(n, c)| {
                        let mut entry =
                            CompletionEntry::new(c.name.clone(), CompletionEntryKind::Module);
                        entry.detail = Some(c.version.clone());
                        entry.label_detail = Some(format!(" {}", c.version));
                        entry.documentation =
                            (!c.description.is_empty()).then(|| c.description.clone());
                        if rest_empty && !c.version.is_empty() {
                            entry.insert_text = format!("{} = \"{}\"", c.name, c.version);
                        }
                        entry.sort_text = Some(format!("{n:03}"));
                        entry
                    })
                    .collect();
                e.show_completions(TextPos::new(pos.line, col), entries);
                true
            }
            (CratesQuery::Versions(name), Some(CargoSpot::Version { krate, col, .. }))
                if *name == krate =>
            {
                let Some(found) = self.crates.versions.get(name) else {
                    return false;
                };
                let entries = found
                    .iter()
                    .enumerate()
                    .map(|(n, v)| {
                        let mut entry = CompletionEntry::new(v.clone(), CompletionEntryKind::Value);
                        entry.sort_text = Some(format!("{n:03}"));
                        if n == 0 {
                            entry.detail = Some("latest".into());
                        }
                        entry
                    })
                    .collect();
                e.show_completions(TextPos::new(pos.line, col), entries);
                true
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ticket id of the original fix: pkg06
    #[test]
    fn offline_crates_lookup_makes_no_request() {
        struct Counting(std::sync::atomic::AtomicUsize);
        impl crate::pkg::http::Transport for Counting {
            fn send(
                &self,
                _: &crate::pkg::http::Request,
                _: Option<&str>,
                _: Duration,
            ) -> Result<crate::pkg::http::Response, String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err("no".into())
            }
        }
        let t = Arc::new(Counting(Default::default()));
        let http = crate::pkg::Http::new(
            t.clone(),
            crate::pkg::HttpConfig {
                offline: true,
                cache_dir: None,
                ..Default::default()
            },
        );
        let fetch = fetch_via(http);
        assert!(fetch(&CratesQuery::Search("serde".into())).is_none());
        assert!(fetch(&CratesQuery::Versions("serde".into())).is_none());
        assert_eq!(t.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn craw_toml_is_a_manifest() {
        assert!(is_manifest(Path::new("p/craw.toml")));
        assert!(is_manifest(Path::new("p/android/rust/Cargo.toml")));
        assert!(!is_manifest(Path::new("p/pyproject.toml")));
    }

    /// Real crates.io through the IDE's client (`cargo test -p forge-shell real_crates_io -- --ignored`):
    /// the User-Agent is accepted and the response shapes still parse.
    #[test]
    #[ignore = "external: needs crates.io"]
    fn real_crates_io_answers_search_and_index() {
        assert!(crate::pkg::http::USER_AGENT.starts_with("final-forge/"));
        let fetch = fetch_via(crate::pkg::Http::curl(crate::pkg::HttpConfig {
            cache_dir: None,
            ..Default::default()
        }));
        let found =
            parse_search(&fetch(&CratesQuery::Search("serde".into())).expect("search failed"));
        let serde = found
            .iter()
            .find(|c| c.name == "serde")
            .expect("serde missing from search");
        assert!(serde.version.starts_with("1."), "{}", serde.version);
        assert!(!serde.description.is_empty());
        let versions =
            parse_versions(&fetch(&CratesQuery::Versions("serde".into())).expect("index failed"));
        assert!(
            versions.len() > 5 && versions[0].starts_with("1."),
            "{versions:?}"
        );
    }

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn cargo_completion_spot_in_dependency_tables_is_a_name_or_version() {
        let m = lines(
            "[package]\nname = \"app\"\n\n[dependencies]\nser\nserde = \"1.0\nfoo = { version = \"0.\n\n[dev-dependencies]\n  tok\n\n[dependencies.regex]\nversion = \"1\n\n[target.'cfg(windows)'.dependencies]\nwin\n",
        );
        let at = |l: usize| cargo_spot(&m, TextPos::new(l, m[l].chars().count()));
        assert_eq!(at(1), None, "[package] is not a dependency table");
        assert_eq!(
            at(4),
            Some(CargoSpot::Name {
                prefix: "ser".into(),
                col: 0
            })
        );
        assert_eq!(
            at(5),
            Some(CargoSpot::Version {
                krate: "serde".into(),
                prefix: "1.0".into(),
                col: 9
            })
        );
        assert_eq!(
            at(6),
            Some(CargoSpot::Version {
                krate: "foo".into(),
                prefix: "0.".into(),
                col: 19
            })
        );
        assert_eq!(
            at(9),
            Some(CargoSpot::Name {
                prefix: "tok".into(),
                col: 2
            })
        );
        assert_eq!(
            at(12),
            Some(CargoSpot::Version {
                krate: "regex".into(),
                prefix: "1".into(),
                col: 11
            })
        );
        assert_eq!(
            at(15),
            Some(CargoSpot::Name {
                prefix: "win".into(),
                col: 0
            })
        );
        assert_eq!(
            cargo_spot(&m, TextPos::new(5, 3)),
            None,
            "inside a name that has a value"
        );
    }

    #[test]
    fn cargo_completion_spot_in_table_headers_but_not_after_bracket_or_comment() {
        let m = lines("[\n[de\n[[b\n[dependencies.\n[package] # x\n# [pa\nname = \"[x\n[ feat");
        let at = |l: usize, c: usize| cargo_spot(&m, TextPos::new(l, c));
        let table = |prefix: &str, col: usize, array: bool| {
            Some(CargoSpot::Table {
                prefix: prefix.into(),
                col,
                array,
            })
        };
        assert_eq!(at(0, 1), table("", 1, false));
        assert_eq!(at(1, 3), table("de", 1, false));
        assert_eq!(at(2, 3), table("b", 2, true));
        assert_eq!(at(3, 14), table("dependencies.", 1, false));
        assert_eq!(at(4, 9), None, "after the closing bracket");
        assert_eq!(at(5, 5), None, "in a comment");
        assert_eq!(at(6, 10), None, "after an equals sign");
        assert_eq!(at(7, 6), table("feat", 2, false));
    }

    #[test]
    fn cargo_completion_spot_on_keys_but_not_after_equals_or_comment() {
        let m = lines("[package]\nna\n\n  ver\nname = \"a\"\n[[bin]]\n# na\nx = na");
        let at = |l: usize| cargo_spot(&m, TextPos::new(l, m[l].chars().count()));
        let key = |prefix: &str, col: usize, table: &str| {
            Some(CargoSpot::Key {
                prefix: prefix.into(),
                col,
                table: table.into(),
            })
        };
        assert_eq!(at(1), key("na", 0, "package"));
        assert_eq!(at(2), key("", 0, "package"));
        assert_eq!(at(3), key("ver", 2, "package"));
        assert_eq!(at(4), None, "after an equals sign");
        assert_eq!(
            cargo_spot(&m, TextPos::new(4, 2)),
            None,
            "name already has a value"
        );
        assert_eq!(at(6), None, "in a comment");
        assert_eq!(at(7), None, "after an equals sign");
        assert_eq!(
            cargo_spot(&[String::from("na")], TextPos::new(0, 2)),
            None,
            "before any table"
        );
    }

    fn labels(craw: bool, text: &str, line: usize) -> Vec<String> {
        let m: Vec<String> = text.split('\n').map(str::to_string).collect();
        let pos = TextPos::new(line, m[line].chars().count());
        let spot = cargo_spot(&m, pos).expect("a spot");
        manifest_entries(craw, &m, pos, &spot)
            .into_iter()
            .map(|e| e.label)
            .collect()
    }

    #[test]
    fn cargo_manifest_completions_list_tables_arrays_and_keys() {
        let tables = labels(false, "[de", 0);
        assert_eq!(
            tables[..3],
            ["dependencies", "dev-dependencies", "build-dependencies"]
        );
        assert!(!tables.iter().any(|t| t == "package"), "{tables:?}");
        let arrays = labels(false, "[[", 0);
        assert_eq!(arrays, ["bin", "example", "test", "bench"]);
        let target = labels(false, "[tar", 0);
        assert_eq!(target, ["target.'cfg(...)'.dependencies"]);
        let m = lines("[tar");
        let spot = cargo_spot(&m, TextPos::new(0, 4)).unwrap();
        let entry = &manifest_entries(false, &m, TextPos::new(0, 4), &spot)[0];
        assert_eq!(
            (entry.insert_text.as_str(), entry.is_snippet),
            ("target.'cfg($1)'.dependencies", true)
        );
        let keys = labels(false, "[package]\nna", 1);
        assert_eq!(keys, ["name"]);
        let profile = labels(false, "[profile.release]\nlt", 1);
        assert_eq!(profile, ["lto"]);
        assert!(labels(false, "[[bin]]\n", 1).contains(&"required-features".to_string()));
        assert!(labels(false, "[features]\nde", 1).is_empty());
    }

    #[test]
    fn present_tables_and_keys_are_not_offered_again() {
        let tables = labels(false, "[package]\n[dependencies]\n[", 2);
        assert!(
            !tables.iter().any(|t| t == "package" || t == "dependencies"),
            "{tables:?}"
        );
        assert!(tables.iter().any(|t| t == "lib"));
        let again = labels(false, "[[bin]]\n[[", 1);
        assert!(again.iter().any(|t| t == "bin"), "arrays repeat");
        let keys = labels(
            false,
            "[package]\nname = \"a\"\nna\nversion = \"1\"\n[lib]\nname = \"x\"",
            2,
        );
        assert_eq!(keys, Vec::<String>::new());
        let keys = labels(false, "[package]\nname = \"a\"\nversion = \"1\"\ne", 3);
        assert!(
            keys.iter().all(|k| k != "name" && k != "version"),
            "{keys:?}"
        );
        assert_eq!(
            keys[0], "edition",
            "prefix matches rank before substring matches"
        );
    }

    #[test]
    fn craw_manifest_completions_offer_only_project_name_and_entry() {
        let tables = labels(true, "[", 0);
        assert_eq!(tables[0], "project");
        assert!(
            !tables
                .iter()
                .any(|t| t == "lib" || t == "workspace" || t == "bin"),
            "{tables:?}"
        );
        assert_eq!(labels(true, "[project]\n", 1), ["name", "entry"]);
        assert_eq!(labels(true, "[project]\nname = \"a\"\n", 2), ["entry"]);
        assert_eq!(labels(true, "[package]\nw", 1), ["workspace"]);
        assert!(
            labels(true, "[lib]\nn", 1).is_empty(),
            "Craw reads no [lib]"
        );
    }

    #[test]
    fn crates_io_search_and_index_responses_parse_and_urls_are_built() {
        let body = r#"{"crates":[{"name":"serde","max_version":"1.0.228","max_stable_version":"1.0.228","description":"A serialization framework\n"},{"name":"serde-x","max_version":"0.2.0-beta","max_stable_version":null,"description":null}]}"#;
        let c = parse_search(body);
        assert_eq!(
            c[0],
            CrateInfo {
                name: "serde".into(),
                version: "1.0.228".into(),
                description: "A serialization framework".into()
            }
        );
        assert_eq!(c[1].version, "0.2.0-beta");
        let index = "{\"name\":\"x\",\"vers\":\"0.9.0\",\"yanked\":false}\n{\"name\":\"x\",\"vers\":\"1.10.0\",\"yanked\":false}\n{\"name\":\"x\",\"vers\":\"1.2.0\",\"yanked\":false}\n{\"name\":\"x\",\"vers\":\"1.11.0\",\"yanked\":true}\n{\"name\":\"x\",\"vers\":\"2.0.0-rc.1\",\"yanked\":false}\n";
        assert_eq!(parse_versions(index), vec!["1.10.0", "1.2.0", "0.9.0"]);
        assert_eq!(index_path("a"), "1/a");
        assert_eq!(index_path("cc"), "2/cc");
        assert_eq!(index_path("syn"), "3/s/syn");
        assert_eq!(index_path("Serde"), "se/rd/serde");
        assert_eq!(
            CratesQuery::Search("a b".into()).url(),
            "https://crates.io/api/v1/crates?per_page=20&q=a%20b"
        );
    }
}
