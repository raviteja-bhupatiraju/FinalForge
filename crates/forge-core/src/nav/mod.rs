//! Code navigation, the logic without the UI: the symbol tree of a file
//! (the Outline window and the breadcrumbs), references and problems
//! grouped by file.  Language-neutral: the symbols come from any language
//! server's `textDocument/documentSymbol`.
//!
//! The UI is in `designer/ide/features/{nav,problems}.rs`.

use std::path::{Path, PathBuf};

use ccl::extra::TextPos;

/// A symbol of a file and the symbols inside it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SymbolNode {
    pub name: String,
    /// A short word for its kind (`fn`, `struct`, `impl`, `mod`).
    pub kind: String,
    /// The server's detail (a signature), if any.
    pub detail: String,
    /// Its whole extent (`start` inclusive, `end` exclusive).
    pub start: TextPos,
    pub end: TextPos,
    /// Where its name is (where a click goes).
    pub at: TextPos,
    pub children: Vec<SymbolNode>,
}

impl SymbolNode {
    pub fn contains(&self, pos: TextPos) -> bool {
        self.start <= pos && pos < self.end
    }
    /// `kind name` (`fn main`).
    pub fn title(&self) -> String {
        // `impl Point` names its kind already.
        if self.kind.is_empty() || self.name.starts_with(&format!("{} ", self.kind)) {
            self.name.clone()
        } else {
            format!("{} {}", self.kind, self.name)
        }
    }
}

/// The chain of symbols around `pos`, outermost first, as child indexes
/// (`[2, 0]`: the first child of the third top-level symbol).
pub fn path_at(nodes: &[SymbolNode], pos: TextPos) -> Vec<usize> {
    let mut out = Vec::new();
    let mut level = nodes;
    // The innermost (smallest) symbol wins when siblings overlap.
    while let Some((i, n)) = level
        .iter()
        .enumerate()
        .filter(|(_, n)| n.contains(pos))
        .min_by_key(|(_, n)| (n.end.line - n.start.line, n.end.col))
    {
        out.push(i);
        level = &n.children;
    }
    out
}

/// The nodes along `path` ([`path_at`]).
pub fn nodes_on_path<'a>(nodes: &'a [SymbolNode], path: &[usize]) -> Vec<&'a SymbolNode> {
    let mut out = Vec::new();
    let mut level = nodes;
    for &i in path {
        let Some(n) = level.get(i) else { break };
        out.push(n);
        level = &n.children;
    }
    out
}

/// The siblings of the last node of `path` (the top level for an empty
/// path): what a breadcrumb's menu offers.
pub fn siblings<'a>(nodes: &'a [SymbolNode], path: &[usize]) -> &'a [SymbolNode] {
    let mut level = nodes;
    for &i in path.iter().take(path.len().saturating_sub(1)) {
        match level.get(i) {
            Some(n) => level = &n.children,
            None => return &[],
        }
    }
    level
}

/// The tree keeping the symbols whose name contains `filter` (any case)
/// and the symbols around them; an empty filter keeps all.
pub fn filter_tree(nodes: &[SymbolNode], filter: &str) -> Vec<SymbolNode> {
    let f = filter.trim().to_lowercase();
    if f.is_empty() {
        return nodes.to_vec();
    }
    fn walk(nodes: &[SymbolNode], f: &str) -> Vec<SymbolNode> {
        nodes
            .iter()
            .filter_map(|n| {
                let children = walk(&n.children, f);
                let hit = n.name.to_lowercase().contains(f);
                (hit || !children.is_empty()).then(|| SymbolNode {
                    children: if hit && children.is_empty() {
                        n.children.clone()
                    } else {
                        children
                    },
                    ..n.clone()
                })
            })
            .collect()
    }
    walk(nodes, &f)
}

/// Every node, depth first: `(depth, node)`.
pub fn flatten(nodes: &[SymbolNode]) -> Vec<(usize, &SymbolNode)> {
    fn walk<'a>(nodes: &'a [SymbolNode], depth: usize, out: &mut Vec<(usize, &'a SymbolNode)>) {
        for n in nodes {
            out.push((depth, n));
            walk(&n.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, 0, &mut out);
    out
}

/// Sorts every level by position (servers do not always).
pub fn sort_by_position(nodes: &mut [SymbolNode]) {
    nodes.sort_by_key(|n| n.start);
    for n in nodes {
        sort_by_position(&mut n.children);
    }
}

/// References (or any locations) of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileGroup<T> {
    pub path: PathBuf,
    pub items: Vec<T>,
}

/// `items` grouped by file: files in path order (the active file
/// `first`, when given, leads), items of a file in their order.
pub fn group_by_file<T: Clone>(
    items: &[T],
    path_of: impl Fn(&T) -> &Path,
    first: Option<&Path>,
) -> Vec<FileGroup<T>> {
    let mut out: Vec<FileGroup<T>> = Vec::new();
    for it in items {
        let p = path_of(it);
        match out.iter_mut().find(|g| g.path == p) {
            Some(g) => g.items.push(it.clone()),
            None => out.push(FileGroup {
                path: p.to_path_buf(),
                items: vec![it.clone()],
            }),
        }
    }
    out.sort_by(|a, b| {
        let fa = first.is_some_and(|f| f == a.path);
        let fb = first.is_some_and(|f| f == b.path);
        fb.cmp(&fa).then_with(|| a.path.cmp(&b.path))
    });
    out
}

/// A line of code for a preview row: trimmed, at most `max` chars.
pub fn preview(line: &str, max: usize) -> String {
    let t = line.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    let mut s: String = t.chars().take(max.saturating_sub(1)).collect();
    s.push('\u{2026}');
    s
}

/// The Problems window's severity filter: which ranks show (0 errors, 1
/// warnings, 2 information, 3 hints).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeverityFilter(pub [bool; 4]);

impl Default for SeverityFilter {
    /// Errors, warnings and information; hints stay in the editor.
    fn default() -> Self {
        SeverityFilter([true, true, true, false])
    }
}

impl SeverityFilter {
    pub fn shows(&self, rank: u8) -> bool {
        self.0.get(rank as usize).copied().unwrap_or(false)
    }
    /// As a setting (`EWI-`).
    pub fn to_setting(&self) -> String {
        "EWIH"
            .chars()
            .zip(self.0)
            .map(|(c, on)| if on { c } else { '-' })
            .collect()
    }
    pub fn from_setting(s: &str) -> SeverityFilter {
        let mut f = SeverityFilter::default();
        let ok = s.len() == 4
            && s.chars()
                .zip("EWIH".chars())
                .all(|(c, l)| c == l || c == '-');
        if ok {
            for (i, c) in s.chars().enumerate() {
                f.0[i] = c != '-';
            }
        }
        f
    }
}

/// Counts of errors, warnings, information and hints in `ranks`.
pub fn count_ranks(ranks: impl IntoIterator<Item = u8>) -> [usize; 4] {
    let mut out = [0; 4];
    for r in ranks {
        if let Some(c) = out.get_mut(r as usize) {
            *c += 1;
        }
    }
    out
}

/// The detail of a type the code declares through a macro (shown after its name).
pub const MACRO_DETAIL: &str = "declared by a macro";

/// Adds to the top-level `nodes` of a Rust file the types its macro
/// invocations declare (`bitflags!`, the project's `macro_rules!`
/// macros), which the language server's file structure does not expand.
/// A type the server already lists (same name and kind, anywhere in the
/// tree) is not added twice; the new symbols sit at the invocation.
/// Returns whether any was added.  Only files that mention a macro
/// invocation are parsed.
pub fn add_macro_types(nodes: &mut Vec<SymbolNode>, path: &Path, text: &str) -> bool {
    use forge_kit::model::{SourceFile, TypeKind, rust::parse_rust};
    if !text.contains('!') {
        return false;
    }
    let fm = parse_rust(
        &SourceFile {
            path: path.to_path_buf(),
            crate_name: "outline".into(),
            module: "outline".into(),
        },
        text,
    );
    fn has(nodes: &[SymbolNode], name: &str, kind: &str) -> bool {
        nodes
            .iter()
            .any(|n| (n.name == name && n.kind == kind) || has(&n.children, name, kind))
    }
    let mut added = false;
    for t in fm
        .types
        .iter()
        .filter(|t| t.from_macro && t.module == "outline")
    {
        let kind = match t.kind() {
            TypeKind::Struct => "struct",
            TypeKind::Enum => "enum",
            TypeKind::Trait => "trait",
            _ => continue,
        };
        if has(nodes, &t.name, kind) {
            continue;
        }
        let start = TextPos::new(t.span.start.line, t.span.start.col);
        nodes.push(SymbolNode {
            name: t.name.clone(),
            kind: kind.to_string(),
            detail: MACRO_DETAIL.to_string(),
            start,
            end: TextPos::new(t.span.end.line, t.span.end.col),
            at: start,
            children: Vec::new(),
        });
        added = true;
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_declared_types_join_the_outline() {
        let text = "macro_rules! m { ($n:ident) => { pub struct $n; }; }\nm!(Made);\nstruct Plain;\nbitflags::bitflags! { pub struct F: u8 { const A = 1; } }\n";
        let mut nodes = vec![SymbolNode {
            name: "Plain".into(),
            kind: "struct".into(),
            ..Default::default()
        }];
        assert!(add_macro_types(&mut nodes, Path::new("lib.rs"), text));
        let names: Vec<_> = nodes
            .iter()
            .map(|n| (n.name.as_str(), n.kind.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![("Plain", "struct"), ("Made", "struct"), ("F", "struct")]
        );
        assert_eq!(nodes[1].at, TextPos::new(1, 0));
        // Already listed by the server: not added again.
        assert!(!add_macro_types(&mut nodes, Path::new("lib.rs"), text));
        assert_eq!(nodes.len(), 3);
        assert!(!add_macro_types(
            &mut Vec::new(),
            Path::new("a.rs"),
            "struct A;"
        ));
    }

    fn sym(name: &str, a: usize, b: usize, children: Vec<SymbolNode>) -> SymbolNode {
        SymbolNode {
            name: name.into(),
            kind: "fn".into(),
            detail: String::new(),
            start: TextPos::new(a, 0),
            end: TextPos::new(b, 0),
            at: TextPos::new(a, 3),
            children,
        }
    }

    fn tree() -> Vec<SymbolNode> {
        vec![
            sym("Point", 0, 3, vec![]),
            sym(
                "impl Point",
                4,
                20,
                vec![
                    sym("new", 5, 8, vec![]),
                    sym("len", 9, 15, vec![sym("inner", 10, 12, vec![])]),
                ],
            ),
            sym("main", 21, 30, vec![]),
        ]
    }

    #[test]
    fn the_path_at_the_caret_and_its_siblings() {
        let t = tree();
        assert_eq!(path_at(&t, TextPos::new(11, 2)), [1, 1, 0]);
        assert_eq!(path_at(&t, TextPos::new(4, 0)), [1]);
        assert_eq!(
            path_at(&t, TextPos::new(3, 0)),
            Vec::<usize>::new(),
            "between symbols"
        );
        let names: Vec<&str> = nodes_on_path(&t, &[1, 1, 0])
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(names, ["impl Point", "len", "inner"]);
        let sib: Vec<&str> = siblings(&t, &[1, 1])
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(sib, ["new", "len"]);
        assert_eq!(siblings(&t, &[2]).len(), 3);
        assert_eq!(flatten(&t).len(), 6);
    }

    #[test]
    fn the_filter_keeps_matches_and_their_parents() {
        let t = tree();
        let f = filter_tree(&t, "INN");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].name, "impl Point");
        assert_eq!(f[0].children.len(), 1);
        assert_eq!(f[0].children[0].children[0].name, "inner");
        assert_eq!(filter_tree(&t, "").len(), 3);
        assert!(filter_tree(&t, "zzz").is_empty());
    }

    #[test]
    fn groups_by_file_with_the_active_file_first() {
        let items = vec![
            (PathBuf::from("b.rs"), 1),
            (PathBuf::from("a.rs"), 2),
            (PathBuf::from("b.rs"), 3),
            (PathBuf::from("c.rs"), 4),
        ];
        let g = group_by_file(&items, |i| i.0.as_path(), Some(Path::new("c.rs")));
        let files: Vec<&Path> = g.iter().map(|g| g.path.as_path()).collect();
        assert_eq!(
            files,
            [Path::new("c.rs"), Path::new("a.rs"), Path::new("b.rs")]
        );
        assert_eq!(g[2].items.iter().map(|i| i.1).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(preview("    let x = 1;  ", 40), "let x = 1;");
        assert_eq!(preview("abcdef", 4), "abc\u{2026}");
    }

    #[test]
    fn severity_filter_round_trips() {
        let f = SeverityFilter::default();
        assert!(f.shows(0) && f.shows(1) && !f.shows(3));
        assert_eq!(f.to_setting(), "EWI-");
        assert_eq!(
            SeverityFilter::from_setting("E---"),
            SeverityFilter([true, false, false, false])
        );
        assert_eq!(
            SeverityFilter::from_setting("junk"),
            SeverityFilter::default()
        );
        assert_eq!(count_ranks([0, 1, 1, 3]), [1, 2, 0, 1]);
    }
}
