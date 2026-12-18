//! The command bar's model, without the UI: which mode a query asks for
//! (`>` commands, `@` symbols of the file...), how a file query is read
//! (`*.rs foo`, `src/main:42:7`) and how files and other rows are ranked
//! (the file name outranks the folders, word starts and recent files lead).
//!
//! The UI is `designer/ide/features/cmdbar.rs`; the rows come from
//! `designer/ide/catalog.rs` (commands) and the file index
//! (`crate::perf::index`).

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// What the bar searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// No prefix: files.
    Files,
    /// `>`.
    Commands,
    /// `@`: the active file's symbols.
    FileSymbols,
    /// `#`: the workspace's symbols.
    WorkspaceSymbols,
    /// `:`: a line (and column) of the active file.
    Line,
    /// `%`: text in the files (Find in Files).
    Text,
    /// `?`: the modes.
    Help,
    /// `!` or `/`: recent projects.
    Recent,
    /// `~` or `+`: settings.
    Settings,
}

/// The prefixes: `(characters, mode, what, hint in the box)`.
pub const MODES: &[(&str, Mode, &str, &str)] = &[
    (
        "",
        Mode::Files,
        "Files of the project (name:line to go there, *.rs foo to filter by type)",
        "Go to file by name",
    ),
    (
        ">",
        Mode::Commands,
        "Commands: everything the menus do",
        "Run a command",
    ),
    (
        "@",
        Mode::FileSymbols,
        "Symbols of the active file",
        "Go to a symbol in the file",
    ),
    (
        "#",
        Mode::WorkspaceSymbols,
        "Symbols of the whole project",
        "Go to a symbol in the project",
    ),
    (
        ":",
        Mode::Line,
        "A line of the active file (:42 or :42:7)",
        "Go to line",
    ),
    (
        "%",
        Mode::Text,
        "Text in the project's files",
        "Search the files for text",
    ),
    (
        "!/",
        Mode::Recent,
        "Recent projects",
        "Open a recent project",
    ),
    (
        "~+",
        Mode::Settings,
        "Settings (Tools > Options)",
        "Find a setting",
    ),
    ("?", Mode::Help, "This list", "Type a prefix, or a name"),
];

impl Mode {
    /// The prefix that starts the mode (the first of its characters).
    pub fn prefix(self) -> &'static str {
        MODES
            .iter()
            .find(|m| m.1 == self)
            .map_or("", |m| &m.0[..m.0.len().min(1)])
    }
    /// What the box says when empty in this mode.
    pub fn placeholder(self) -> &'static str {
        MODES.iter().find(|m| m.1 == self).map_or("", |m| m.3)
    }
    /// A short name, for screen readers.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Files => "files",
            Mode::Commands => "commands",
            Mode::FileSymbols => "symbols in the file",
            Mode::WorkspaceSymbols => "symbols in the project",
            Mode::Line => "line",
            Mode::Text => "text in files",
            Mode::Help => "help",
            Mode::Recent => "recent projects",
            Mode::Settings => "settings",
        }
    }
}

/// The mode a query asks for and the query without its prefix.
pub fn parse_mode(query: &str) -> (Mode, &str) {
    let q = query.trim_start();
    let mut chars = q.chars();
    if let Some(c) = chars.next()
        && let Some(m) = MODES.iter().find(|m| m.0.contains(c) && !m.0.is_empty())
    {
        // A path starting with `/` or `~/` is a file query, not the recent projects or settings.
        let rest = chars.as_str();
        let is_path = (c == '/' && (rest.contains('/') || rest.contains('.')))
            || (c == '~' && rest.starts_with('/'));
        if !is_path {
            return (m.1, rest.trim_start());
        }
    }
    (Mode::Files, q)
}

/// `line[:column]` of a `:` query (1-based).
pub fn parse_line(q: &str) -> Option<(usize, usize)> {
    super::search::parse_line(q)
}

/// A file query read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileQuery {
    /// What the name or path must match (fuzzy; spaces mean all the words).
    pub pattern: String,
    /// Extensions asked for by `*.rs` words (lower case, no dot); any when empty.
    pub exts: Vec<String>,
    /// `:42` or `:42:7` after the name (1-based line and column).
    pub at: Option<(usize, usize)>,
}

/// Reads a file query: Windows separators become `/`, a `:line[:col]` tail
/// is taken off and `*.ext` words become the extension filter.
pub fn parse_file_query(q: &str) -> FileQuery {
    let q = q.trim().replace('\\', "/");
    let (head, at) = super::search::split_position(&q);
    let mut exts = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    for w in head.split_whitespace() {
        match w.strip_prefix("*.") {
            Some(e) if !e.is_empty() && !e.contains(['*', '/']) => exts.push(e.to_lowercase()),
            _ => words.push(w),
        }
    }
    FileQuery {
        pattern: words.join(" "),
        exts,
        at,
    }
}

/// A definition found in source text without a language server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sym {
    pub name: String,
    pub kind: String,
    /// 0-based line and column of the name.
    pub line: usize,
    pub col: usize,
    /// The type, class or module it is in.
    pub container: String,
}

/// The definitions in `text` by a line scan (`fn`, `struct`, `class`, `def`,
/// `func`...), for a file whose language server has not answered or does
/// not exist.  Indentation tells what a method is in.
pub fn scan_symbols(text: &str) -> Vec<Sym> {
    use std::sync::OnceLock;
    static DEF: OnceLock<regex::Regex> = OnceLock::new();
    static IMPL: OnceLock<regex::Regex> = OnceLock::new();
    let def = DEF.get_or_init(|| {
        regex::Regex::new(r#"^(\s*)(?:(?:pub(?:\([^)]*\))?|export|static|public|private|protected|async|unsafe|const|extern(?:\s+"[^"]*")?|abstract|final|override|default)\s+)*(fn|struct|enum|trait|union|type|mod|macro_rules!|class|interface|namespace|def|func|function|proc|template|method|iterator|converter|object|module|record|protocol|extension)\s+([A-Za-z_][A-Za-z0-9_]*)"#).unwrap()
    });
    let imp = IMPL.get_or_init(|| regex::Regex::new(r"^(\s*)impl\b(?:<[^>]*>)?\s*(?:[A-Za-z_][A-Za-z0-9_:<>, ]*?\s+for\s+)?([A-Za-z_][A-Za-z0-9_]*)").unwrap());
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.len() > 400 {
            continue;
        }
        let (indent, kind, name, at) = if let Some(c) = def.captures(line) {
            let (g1, g2, g3) = (c.get(1).unwrap(), c.get(2).unwrap(), c.get(3).unwrap());
            (
                g1.as_str().len(),
                g2.as_str().to_string(),
                g3.as_str().to_string(),
                g3.start(),
            )
        } else if let Some(c) = imp.captures(line) {
            let (g1, g2) = (c.get(1).unwrap(), c.get(2).unwrap());
            (
                g1.as_str().len(),
                "impl".to_string(),
                g2.as_str().to_string(),
                g2.start(),
            )
        } else {
            continue;
        };
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        let container = stack.last().map(|(_, n)| n.clone()).unwrap_or_default();
        if matches!(
            kind.as_str(),
            "struct"
                | "enum"
                | "trait"
                | "union"
                | "mod"
                | "class"
                | "interface"
                | "namespace"
                | "impl"
                | "object"
                | "module"
                | "record"
                | "protocol"
                | "extension"
        ) {
            stack.push((indent, name.clone()));
        }
        out.push(Sym {
            name,
            kind,
            line: n,
            col: line[..at].chars().count(),
            container,
        });
    }
    out
}

/// Whether `rel` passes the extension filter.
pub fn ext_ok(exts: &[String], rel: &str) -> bool {
    exts.is_empty()
        || rel
            .rsplit_once('.')
            .is_some_and(|(_, e)| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// A ranked row: its index in the candidates, its score and the matched
/// characters (char indices into the shown text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub score: u32,
    pub positions: Vec<u32>,
}

/// The part of `rel` after its last `/`, and the number of chars before it.
fn name_of(rel: &str) -> (&str, usize) {
    match rel.rfind('/') {
        Some(i) => (&rel[i + 1..], rel[..=i].chars().count()),
        None => (rel, 0),
    }
}

/// Candidates from which on scoring goes over several threads.
const PARALLEL_FROM: usize = 3000;

/// Ranks the files `rels` (relative paths with `/`) for `q`, best first, at
/// most `limit`.  The file name outranks the folders: a query that matches
/// inside the name scores above one that matches only along the path; an
/// exact or prefix match of the name leads; `recent(i)` (0 the latest)
/// lifts files looked at lately.  The positions are char indices into the
/// whole relative path.
pub fn rank_files(
    q: &FileQuery,
    rels: &[String],
    recent: &(dyn Fn(usize) -> Option<usize> + Sync),
    limit: usize,
) -> Vec<Hit> {
    let pattern = Pattern::parse(&q.pattern, CaseMatching::Smart, Normalization::Smart);
    let has_pattern = !q.pattern.trim().is_empty();
    let config = Config::DEFAULT.match_paths();
    let lower = q.pattern.trim().to_lowercase();
    let score_range = |range: std::ops::Range<usize>| -> Vec<(usize, u32)> {
        let mut m = Matcher::new(config.clone());
        let mut buf = Vec::new();
        let mut buf2 = Vec::new();
        let mut out = Vec::new();
        for i in range {
            let rel = &rels[i];
            if !ext_ok(&q.exts, rel) {
                continue;
            }
            let bonus = recent(i).map_or(0, |r| 60u32.saturating_sub(r as u32 * 5));
            if !has_pattern {
                out.push((i, bonus + 1));
                continue;
            }
            let Some(full) = pattern.score(Utf32Str::new(rel, &mut buf), &mut m) else {
                continue;
            };
            let (name, _) = name_of(rel);
            let mut score = full;
            if let Some(n) = pattern.score(Utf32Str::new(name, &mut buf2), &mut m) {
                // Matching inside the name beats matching along the folders.
                score = score.max(n) + n / 2 + 60;
                let nl = name.to_lowercase();
                let stem = nl.rsplit_once('.').map_or(nl.as_str(), |(s, _)| s);
                if nl == lower || stem == lower {
                    score += 200;
                } else if nl.starts_with(&lower) {
                    score += 80;
                }
            }
            out.push((i, score + bonus));
        }
        out
    };
    let threads = if rels.len() < PARALLEL_FROM {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(16)
    };
    let mut scored: Vec<(usize, u32)> = if threads == 1 {
        score_range(0..rels.len())
    } else {
        let chunk = rels.len().div_ceil(threads);
        std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|t| {
                    sc.spawn(move || {
                        score_range((t * chunk).min(rels.len())..((t + 1) * chunk).min(rels.len()))
                    })
                })
                .collect();
            hs.into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        })
    };
    let order = |a: &(usize, u32), b: &(usize, u32)| {
        if has_pattern {
            b.1.cmp(&a.1)
                .then(rels[a.0].len().cmp(&rels[b.0].len()))
                .then(a.0.cmp(&b.0))
        } else {
            b.1.cmp(&a.1).then(a.0.cmp(&b.0))
        }
    };
    if limit < scored.len() {
        scored.select_nth_unstable_by(limit, order);
        scored.truncate(limit);
    }
    scored.sort_by(order);
    let mut m = Matcher::new(config);
    let mut buf = Vec::new();
    scored
        .into_iter()
        .map(|(i, score)| {
            let rel = &rels[i];
            let mut positions = Vec::new();
            if has_pattern {
                // The highlight follows the name when the name matches.
                let (name, before) = name_of(rel);
                let mut idx = Vec::new();
                if pattern
                    .indices(Utf32Str::new(name, &mut buf), &mut m, &mut idx)
                    .is_some()
                {
                    positions = idx.into_iter().map(|p| p + before as u32).collect();
                } else {
                    pattern.indices(Utf32Str::new(rel, &mut buf), &mut m, &mut positions);
                }
                positions.sort_unstable();
                positions.dedup();
            }
            Hit {
                index: i,
                score,
                positions,
            }
        })
        .collect()
}

/// Ranks `labels` for `query` (fuzzy, word starts preferred), best first, at
/// most `limit`; `recent(i)` lifts recently used rows.  An empty query keeps
/// the order, recent rows first.
pub fn rank_labels(
    query: &str,
    labels: &[String],
    recent: &(dyn Fn(usize) -> Option<usize> + Sync),
    limit: usize,
) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        let mut order: Vec<usize> = (0..labels.len()).collect();
        order.sort_by_key(|&i| (recent(i).unwrap_or(usize::MAX), i));
        order.truncate(limit);
        return order
            .into_iter()
            .map(|index| Hit {
                index,
                score: 0,
                positions: Vec::new(),
            })
            .collect();
    }
    let mut m = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(q, CaseMatching::Smart, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(usize, u32)> = Vec::new();
    for (i, l) in labels.iter().enumerate() {
        let Some(mut s) = pattern.score(Utf32Str::new(l, &mut buf), &mut m) else {
            continue;
        };
        if let Some(r) = recent(i) {
            s += 40u32.saturating_sub(r as u32 * 4);
        }
        scored.push((i, s));
    }
    scored.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(labels[a.0].len().cmp(&labels[b.0].len()))
            .then(a.0.cmp(&b.0))
    });
    scored.truncate(limit);
    scored
        .into_iter()
        .map(|(i, score)| {
            let mut positions = Vec::new();
            pattern.indices(Utf32Str::new(&labels[i], &mut buf), &mut m, &mut positions);
            positions.sort_unstable();
            positions.dedup();
            Hit {
                index: i,
                score,
                positions,
            }
        })
        .collect()
}

/// The longest prefix all `labels` share (case-insensitive, as typed in the
/// first): what Tab completes.
pub fn common_prefix(labels: &[&str]) -> String {
    let Some(first) = labels.first() else {
        return String::new();
    };
    let mut n = first.chars().count();
    for l in &labels[1..] {
        n = n.min(
            first
                .chars()
                .zip(l.chars())
                .take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
                .count(),
        );
    }
    first.chars().take(n).collect()
}

/// Whether `rel` matches one of the exclude globs (`*.min.js`, `vendor/*`,
/// `docs`): `*` any text, `?` one char; a glob without `/` matches any path
/// segment or the file name.
pub fn excluded(globs: &[String], rel: &str) -> bool {
    globs.iter().any(|g| {
        let g = g.trim().trim_end_matches('/');
        if g.is_empty() {
            return false;
        }
        if g.contains('/') {
            glob_match(g, rel) || rel.starts_with(&format!("{g}/"))
        } else {
            rel.split('/').any(|seg| glob_match(g, seg))
        }
    })
}

fn glob_match(g: &str, s: &str) -> bool {
    let (g, s): (Vec<char>, Vec<char>) = (
        g.to_lowercase().chars().collect(),
        s.to_lowercase().chars().collect(),
    );
    // Greedy with a return to the last `*` only: O(len(g)·len(s)), where trying every split at
    // each `*` is exponential (`*a*a*a*b` against a long name).
    let (mut gi, mut si) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while si < s.len() {
        match g.get(gi) {
            Some('*') => {
                star = Some((gi, si));
                gi += 1;
            }
            Some(&c) if c == '?' || c == s[si] => {
                gi += 1;
                si += 1;
            }
            _ => match star {
                Some((sg, ss)) => {
                    gi = sg + 1;
                    si = ss + 1;
                    star = Some((sg, ss + 1));
                }
                None => return false,
            },
        }
    }
    g[gi..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rels(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }
    fn names(hits: &[Hit], r: &[String]) -> Vec<String> {
        hits.iter().map(|h| r[h.index].clone()).collect()
    }
    fn none(_: usize) -> Option<usize> {
        None
    }

    #[test]
    fn prefixes_pick_the_mode() {
        assert_eq!(parse_mode("main"), (Mode::Files, "main"));
        assert_eq!(parse_mode(">save"), (Mode::Commands, "save"));
        assert_eq!(parse_mode("> save"), (Mode::Commands, "save"));
        assert_eq!(parse_mode("@new"), (Mode::FileSymbols, "new"));
        assert_eq!(parse_mode("#Widget"), (Mode::WorkspaceSymbols, "Widget"));
        assert_eq!(parse_mode(":42:7"), (Mode::Line, "42:7"));
        assert_eq!(parse_mode("%todo"), (Mode::Text, "todo"));
        assert_eq!(parse_mode("?"), (Mode::Help, ""));
        assert_eq!(parse_mode("!"), (Mode::Recent, ""));
        assert_eq!(parse_mode("~font"), (Mode::Settings, "font"));
        assert_eq!(parse_mode("+font"), (Mode::Settings, "font"));
        // A path is not a mode.
        assert_eq!(parse_mode("/src/main.rs"), (Mode::Files, "/src/main.rs"));
        assert_eq!(parse_mode("~/notes.md"), (Mode::Files, "~/notes.md"));
        assert_eq!(parse_mode(""), (Mode::Files, ""));
        assert_eq!(Mode::Commands.prefix(), ">");
        assert_eq!(Mode::Files.prefix(), "");
    }

    #[test]
    fn a_file_query_has_a_position_and_an_extension_filter() {
        let q = parse_file_query("main.rs:42:7");
        assert_eq!((q.pattern.as_str(), q.at), ("main.rs", Some((42, 7))));
        let q = parse_file_query("*.rs foo");
        assert_eq!(
            (q.pattern.as_str(), q.exts.clone()),
            ("foo", vec!["rs".to_string()])
        );
        let q = parse_file_query("src\\ui\\bar.craw:9");
        assert_eq!(
            (q.pattern.as_str(), q.at),
            ("src/ui/bar.craw", Some((9, 1)))
        );
        assert!(
            ext_ok(&["rs".into()], "a/b.RS")
                && !ext_ok(&["rs".into()], "a/b.rst")
                && ext_ok(&[], "x")
        );
        let q = parse_file_query("*.rs");
        assert!(q.pattern.is_empty() && q.exts == ["rs"]);
    }

    #[test]
    fn the_file_name_outranks_the_folders() {
        let r = rels(&[
            "tests/parser/mod.rs",
            "src/parser.rs",
            "docs/parser_notes/readme.md",
            "src/lib.rs",
        ]);
        let hits = rank_files(&parse_file_query("parser"), &r, &none, 10);
        let n = names(&hits, &r);
        assert_eq!(n[0], "src/parser.rs", "{n:?}");
        assert!(!n.contains(&"src/lib.rs".to_string()));
        // The highlight follows the name.
        assert_eq!(hits[0].positions, (4..10).collect::<Vec<u32>>());
    }

    #[test]
    fn word_starts_and_case_humps_count() {
        let r = rels(&[
            "src/somewhere.rs",
            "src/main_window.rs",
            "src/MainWindow.cs",
        ]);
        let hits = rank_files(&parse_file_query("mw"), &r, &none, 10);
        let n = names(&hits, &r);
        assert!(
            n[0] == "src/main_window.rs" || n[0] == "src/MainWindow.cs",
            "{n:?}"
        );
        assert!(
            n.iter()
                .position(|x| x.contains("somewhere"))
                .is_none_or(|p| p == n.len() - 1),
            "{n:?}"
        );
    }

    #[test]
    fn a_directory_and_a_file_part_match_path_segments() {
        let r = rels(&["ui/button.rs", "db/button.rs", "ui/panel.rs"]);
        let n = names(&rank_files(&parse_file_query("ui/but"), &r, &none, 10), &r);
        assert_eq!(n.first().map(String::as_str), Some("ui/button.rs"), "{n:?}");
        assert!(
            !n.contains(&"db/button.rs".to_string())
                || n.iter().position(|x| x == "db/button.rs")
                    > n.iter().position(|x| x == "ui/button.rs")
        );
    }

    #[test]
    fn an_extension_filter_narrows_the_files() {
        let r = rels(&["a/foo.rs", "a/foo.toml", "b/foo.craw", "foo.rs"]);
        let n = names(
            &rank_files(&parse_file_query("*.rs foo"), &r, &none, 10),
            &r,
        );
        assert_eq!(n.len(), 2);
        assert!(n.iter().all(|x| x.ends_with(".rs")));
        // Only the filter: every file of the type.
        assert_eq!(
            rank_files(&parse_file_query("*.craw"), &r, &none, 10).len(),
            1
        );
        // `foo.craw` is just a name.
        assert_eq!(
            names(
                &rank_files(&parse_file_query("foo.craw"), &r, &none, 10),
                &r
            )[0],
            "b/foo.craw"
        );
    }

    #[test]
    fn recent_files_come_first_without_a_query_and_lead_ties() {
        let r = rels(&["a.rs", "b.rs", "c.rs"]);
        let recent = |i: usize| (i == 2).then_some(0).or((i == 1).then_some(1));
        let n = names(&rank_files(&parse_file_query(""), &r, &recent, 10), &r);
        assert_eq!(n, ["c.rs", "b.rs", "a.rs"]);
        let n = names(&rank_files(&parse_file_query("rs"), &r, &recent, 10), &r);
        assert_eq!(n[0], "c.rs");
    }

    #[test]
    fn labels_rank_with_recency() {
        let l = rels(&[
            "File: Save",
            "File: Save All",
            "Edit: Undo",
            "File: Save As",
        ]);
        let h = rank_labels("save", &l, &none, 10);
        assert_eq!(h.len(), 3);
        assert_eq!(l[h[0].index], "File: Save");
        let recent = |i: usize| (i == 3).then_some(0);
        assert_eq!(rank_labels("save", &l, &recent, 10)[0].index, 3);
        assert_eq!(rank_labels("", &l, &recent, 10)[0].index, 3);
        assert_eq!(rank_labels("", &l, &none, 2).len(), 2);
    }

    /// 100,000 paths: a keystroke's ranking must not stall typing (debug build: a generous bound).
    #[test]
    fn ranking_a_hundred_thousand_files_is_quick() {
        let r: Vec<String> = (0..100_000)
            .map(|i| format!("crates/part{}/src/module{}/file_{}.rs", i % 97, i % 1013, i))
            .collect();
        let bound = std::time::Duration::from_millis(2500);
        // Best of three runs (stop once under the bound): a loaded machine must not fail it.
        let mut took = bound;
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let hits = rank_files(&parse_file_query("mod12 file_77"), &r, &none, 60);
            took = t.elapsed();
            assert!(!hits.is_empty());
            if took < bound {
                break;
            }
        }
        assert!(took < bound, "{took:?}");
    }

    #[test]
    fn a_line_scan_finds_the_definitions() {
        let src = "pub struct Widget;\n\nimpl Widget {\n    pub fn new() -> Self { Widget }\n    async fn run(&self) {}\n}\n\nfn main() {}\nclass Foo:\n    def bar(self):\n        pass\n";
        let s = scan_symbols(src);
        let n: Vec<(&str, &str, &str)> = s
            .iter()
            .map(|x| (x.name.as_str(), x.kind.as_str(), x.container.as_str()))
            .collect();
        assert_eq!(
            n,
            [
                ("Widget", "struct", ""),
                ("Widget", "impl", ""),
                ("new", "fn", "Widget"),
                ("run", "fn", "Widget"),
                ("main", "fn", ""),
                ("Foo", "class", ""),
                ("bar", "def", "Foo")
            ]
        );
        assert_eq!((s[2].line, s[2].col), (3, 11));
    }

    #[test]
    fn tab_completes_the_common_prefix() {
        assert_eq!(common_prefix(&["src/main.rs", "src/map.rs"]), "src/ma");
        assert_eq!(common_prefix(&["Alpha"]), "Alpha");
        assert_eq!(common_prefix(&[]), "");
    }

    #[test]
    fn exclude_globs() {
        let g = vec![
            "*.min.js".to_string(),
            "vendor".to_string(),
            "docs/gen/".to_string(),
        ];
        assert!(
            excluded(&g, "web/app.min.js")
                && excluded(&g, "a/vendor/x.rs")
                && excluded(&g, "docs/gen/a.md")
        );
        assert!(!excluded(&g, "src/app.js") && !excluded(&g, "docs/guide.md"));
        assert!(
            glob_match("a*b?d*", "aXXbcdYY")
                && glob_match("*", "")
                && glob_match("**x", "x")
                && !glob_match("a*b", "acbc")
                && !glob_match("?", "")
        );
        // Many stars against a long name answer at once (trying every split took exponential time).
        assert!(!glob_match("*a*a*a*a*a*a*a*a*b", &"a".repeat(200)));
    }
}
