//! The pure parts of the navigation tools: which positions Next Member and Next Usage step
//! through, the recent files list, and the Type Hierarchy rows.

use std::path::{Path, PathBuf};

use ccl::extra::{TextPos, TextRange};
use lsp_types as lt;

use crate::nav::{SymbolNode, flatten};

/// Where each member (every symbol but a local `let`) of a file has its name, in order.
pub fn member_starts(symbols: &[SymbolNode]) -> Vec<TextPos> {
    let mut at: Vec<TextPos> = flatten(symbols)
        .into_iter()
        .filter(|(_, s)| s.kind != "let")
        .map(|(_, s)| s.at)
        .collect();
    at.sort();
    at.dedup();
    at
}

/// Where each range of `ranges` starts, in order, once.
pub fn range_starts(ranges: impl IntoIterator<Item = TextRange>) -> Vec<TextPos> {
    let mut at: Vec<TextPos> = ranges.into_iter().map(|r| r.start).collect();
    at.sort();
    at.dedup();
    at
}

/// The position after (or before) `from` in the sorted `starts`; with `wrap`, the first (last) one
/// when there is none further on.
pub fn step(starts: &[TextPos], from: TextPos, forward: bool, wrap: bool) -> Option<TextPos> {
    let found = if forward {
        starts.iter().find(|p| **p > from)
    } else {
        starts.iter().rev().find(|p| **p < from)
    };
    found
        .or_else(|| {
            wrap.then(|| {
                if forward {
                    starts.first()
                } else {
                    starts.last()
                }
            })
            .flatten()
        })
        .copied()
        .filter(|p| *p != from)
}

/// The files last made active, the latest first.
#[derive(Default)]
pub struct RecentFiles(Vec<PathBuf>);

const MAX_RECENT: usize = 50;

impl RecentFiles {
    pub fn touch(&mut self, path: &Path) {
        self.0.retain(|p| p != path);
        self.0.insert(0, path.to_path_buf());
        self.0.truncate(MAX_RECENT);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The list to pick from: the recent files that `exists`, then `open` ones not on it, never
    /// `current` (the file already shown).
    pub fn list(
        &self,
        current: Option<&Path>,
        open: &[PathBuf],
        exists: impl Fn(&Path) -> bool,
    ) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for p in self.0.iter().chain(open) {
            if Some(p.as_path()) != current && !out.contains(p) && exists(p) {
                out.push(p.clone());
            }
        }
        out
    }
}

/// A Type Hierarchy row: `Supertype  Shape  (trait)`.
pub fn hierarchy_label(relation: &str, item: &lt::TypeHierarchyItem) -> String {
    match item.detail.as_deref().filter(|d| !d.is_empty()) {
        Some(detail) => format!("{relation}  {}  ({detail})", item.name),
        None => format!("{relation}  {}", item.name),
    }
}
