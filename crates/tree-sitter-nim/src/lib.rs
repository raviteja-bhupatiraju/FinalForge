//! The Nim grammar for tree-sitter (alaviss/tree-sitter-nim 0.6.2, MPL-2.0):
//! [`LANGUAGE`] and its [`HIGHLIGHTS_QUERY`].

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_nim() -> *const ();
}

/// The Nim language.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_nim) };

/// The grammar's highlighting query.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");
