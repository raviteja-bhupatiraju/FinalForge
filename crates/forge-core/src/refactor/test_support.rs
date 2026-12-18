//! Shared helpers of the refactoring tests: LSP positions, edits, URIs and paths.

use std::path::{Path, PathBuf};

use lsp_types as lt;

use super::textpos;

pub(super) fn pos(line: u32, character: u32) -> lt::Position {
    lt::Position { line, character }
}
pub(super) fn te(l1: u32, c1: u32, l2: u32, c2: u32, t: &str) -> lt::TextEdit {
    lt::TextEdit {
        range: lt::Range {
            start: pos(l1, c1),
            end: pos(l2, c2),
        },
        new_text: t.to_string(),
    }
}
pub(super) fn uri(p: &str) -> lt::Uri {
    crate::lsp::path_to_uri(Path::new(p))
}
pub(super) fn p(s: &str) -> PathBuf {
    crate::lsp::uri_to_path(&uri(s)).unwrap()
}
pub(super) fn run(text: &str, mut edits: Vec<textpos::ByteEdit>) -> String {
    edits.sort_by_key(|e| (e.start, e.end, e.index));
    textpos::apply_resolved(text, &edits)
}
