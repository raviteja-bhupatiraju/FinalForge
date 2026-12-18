//! Search Everywhere: one box over the commands, files, symbols, settings
//! and help topics (the command palette is the same box starting with
//! `>`).  A prefix narrows it: `>` commands, `/` files, `@` symbols of the
//! file, `#` symbols of the workspace, `:` a line, `%` settings, `?` help
//! topics (`?` alone lists the prefixes).

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Command,
    Symbol,
    File,
    Setting,
    Help,
    /// A row that does something with the query (go to line 42, search
    /// the workspace's symbols).
    Action,
    /// A row of the `?` list: picking it starts a search with its prefix.
    Prefix,
}

impl Kind {
    /// The word shown at the right of a row.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Command => "command",
            Kind::Symbol => "symbol",
            Kind::File => "file",
            Kind::Setting => "setting",
            Kind::Help => "help",
            Kind::Action => "",
            Kind::Prefix => "prefix",
        }
    }
}

/// A row.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    /// What is matched and shown (`File: Save`, `src/main.rs`).
    pub label: String,
    /// Shown dimmer after the label (a menu path, a folder, a kind).
    pub detail: String,
    /// Its key (`Ctrl+S`), right-aligned.
    pub key: String,
    /// Grayed (a command that cannot run now).
    pub enabled: bool,
    /// Recently used: 0 the latest.
    pub recent: Option<usize>,
    /// The caller's index of what the row stands for.
    pub data: usize,
}

impl Item {
    pub fn new(kind: Kind, label: impl Into<String>, data: usize) -> Item {
        Item {
            kind,
            label: label.into(),
            detail: String::new(),
            key: String::new(),
            enabled: true,
            recent: None,
            data,
        }
    }
    pub fn detail(mut self, d: impl Into<String>) -> Item {
        self.detail = d.into();
        self
    }
    pub fn key(mut self, k: impl Into<String>) -> Item {
        self.key = k.into();
        self
    }
}

/// What the box searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Commands,
    Files,
    FileSymbols,
    WorkspaceSymbols,
    Line,
    Settings,
    Help,
    /// `?` alone: the prefixes.
    Prefixes,
}

/// The prefixes: `(prefix, scope, what)`.
pub const PREFIXES: &[(char, Scope, &str)] = &[
    ('>', Scope::Commands, "Commands (the command palette)"),
    ('/', Scope::Files, "Files of the project"),
    ('@', Scope::FileSymbols, "Symbols of the active file"),
    (
        '#',
        Scope::WorkspaceSymbols,
        "Symbols of the whole workspace",
    ),
    (
        ':',
        Scope::Line,
        "Go to a line of the active file (:42 or :42:7)",
    ),
    ('%', Scope::Settings, "Settings (Tools > Options)"),
    (
        '?',
        Scope::Help,
        "Help topics (? alone lists these prefixes)",
    ),
];

/// The scope a query asks for and the query without its prefix.
pub fn parse(query: &str) -> (Scope, &str) {
    let q = query.trim_start();
    if q == "?" {
        return (Scope::Prefixes, "");
    }
    let mut chars = q.chars();
    match chars
        .next()
        .and_then(|c| PREFIXES.iter().find(|p| p.0 == c))
    {
        Some((_, scope, _)) => (*scope, chars.as_str().trim()),
        None => (Scope::All, q.trim()),
    }
}

/// Whether rows of `kind` show in `scope`.
pub fn shows(scope: Scope, kind: Kind) -> bool {
    match scope {
        Scope::All => matches!(
            kind,
            Kind::Command | Kind::File | Kind::Symbol | Kind::Setting | Kind::Help | Kind::Action
        ),
        Scope::Commands => kind == Kind::Command,
        Scope::Files => kind == Kind::File,
        Scope::FileSymbols => kind == Kind::Symbol,
        // The server answers these: the box offers to ask it.
        Scope::WorkspaceSymbols | Scope::Line => kind == Kind::Action,
        Scope::Settings => kind == Kind::Setting,
        Scope::Help => kind == Kind::Help,
        Scope::Prefixes => kind == Kind::Prefix,
    }
}

/// `line[:column]` of a `:` query (1-based).
pub fn parse_line(q: &str) -> Option<(usize, usize)> {
    let mut parts = q.trim().splitn(2, [':', ',']);
    let line = parts
        .next()?
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|l| *l > 0)?;
    let col = parts
        .next()
        .and_then(|c| c.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    Some((line, col))
}

/// A file query with a position, `main.rs:42` or `main.rs:42:7` (VS Code's
/// Quick Open): the file part and the 1-based line and column.  Without a
/// position (or without a file part) the query is returned as it is.
pub fn split_position(q: &str) -> (&str, Option<(usize, usize)>) {
    let q = q.trim();
    let Some((head, tail)) = q.rsplit_once(':') else {
        return (q, None);
    };
    let num = |s: &str| s.trim().parse::<usize>().ok().filter(|n| *n > 0);
    // `name:42:7`: the column is last.
    if let Some(col) = num(tail) {
        if let Some((name, line)) = head.rsplit_once(':')
            && let Some(line) = num(line)
            && !name.trim().is_empty()
        {
            return (name.trim(), Some((line, col)));
        }
        if !head.trim().is_empty() {
            return (head.trim(), Some((col, 1)));
        }
    }
    (q, None)
}

/// The rows of `items` for `query` (already without its prefix), best
/// first, at most `limit`.  Recently used rows rank higher; an empty query
/// lists the recent ones first, then the rest in order.
pub fn rank(query: &str, items: &[Item], limit: usize) -> Vec<usize> {
    if query.trim().is_empty() {
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&i| (items[i].recent.unwrap_or(usize::MAX), i));
        order.truncate(limit);
        return order;
    }
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(usize, u32)> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        // Action rows (go to line N) always show.
        if it.kind == Kind::Action {
            scored.push((i, u32::MAX));
            continue;
        }
        let Some(mut score) = pattern.score(Utf32Str::new(&it.label, &mut buf), &mut matcher)
        else {
            continue;
        };
        if let Some(r) = it.recent {
            score += 40u32.saturating_sub(r as u32 * 4);
        }
        scored.push((i, score));
    }
    scored.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(items[a.0].kind.cmp(&items[b.0].kind))
            .then(items[a.0].label.len().cmp(&items[b.0].label.len()))
            .then(a.0.cmp(&b.0))
    });
    scored.into_iter().take(limit).map(|(i, _)| i).collect()
}

/// Puts `id` first in the recently used list (at most `max`).
pub fn note_recent(recent: &mut Vec<String>, id: &str, max: usize) {
    recent.retain(|r| r != id);
    recent.insert(0, id.to_string());
    recent.truncate(max);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_pick_the_scope() {
        assert_eq!(parse(">save"), (Scope::Commands, "save"));
        assert_eq!(parse("> save "), (Scope::Commands, "save"));
        assert_eq!(parse("main"), (Scope::All, "main"));
        assert_eq!(parse(":42"), (Scope::Line, "42"));
        assert_eq!(parse("?"), (Scope::Prefixes, ""));
        assert_eq!(parse("?button"), (Scope::Help, "button"));
        assert_eq!(parse("@new"), (Scope::FileSymbols, "new"));
        assert_eq!(parse_line("42"), Some((42, 1)));
        assert_eq!(parse_line("42:7"), Some((42, 7)));
        assert_eq!(parse_line("x"), None);
        assert_eq!(split_position("main.rs:42"), ("main.rs", Some((42, 1))));
        assert_eq!(
            split_position("src/main.rs:42:7"),
            ("src/main.rs", Some((42, 7)))
        );
        assert_eq!(split_position("main.rs"), ("main.rs", None));
        assert_eq!(split_position("main.rs:x"), ("main.rs:x", None));
        assert_eq!(split_position(":42"), (":42", None));
        assert!(
            shows(Scope::All, Kind::File)
                && !shows(Scope::Commands, Kind::File)
                && !shows(Scope::All, Kind::Prefix)
        );
    }

    #[test]
    fn fuzzy_ranking_prefers_recent_rows() {
        let mut items = vec![
            Item::new(Kind::Command, "File: Save As", 0),
            Item::new(Kind::Command, "File: Save", 1),
            Item::new(Kind::File, "src/save.rs", 2),
            Item::new(Kind::Command, "Edit: Undo", 3),
        ];
        let r = rank("save", &items, 10);
        assert_eq!(r.len(), 3);
        assert!(!r.contains(&3));
        let at = |r: &[usize], i: usize| r.iter().position(|x| *x == i).unwrap();
        assert!(at(&r, 1) < at(&r, 0), "the shorter of equal matches first");
        items[0].recent = Some(0);
        let r = rank("save", &items, 10);
        assert!(at(&r, 0) < at(&r, 1), "recently used first");
        // Empty: recent first, then in order.
        assert_eq!(rank("", &items, 10), [0, 1, 2, 3]);
        items[3].recent = Some(1);
        assert_eq!(rank("", &items, 2), [0, 3]);
        let mut recent = vec!["a".to_string(), "b".to_string()];
        note_recent(&mut recent, "b", 2);
        assert_eq!(recent, ["b", "a"]);
        note_recent(&mut recent, "c", 2);
        assert_eq!(recent, ["c", "b"]);
    }
}
