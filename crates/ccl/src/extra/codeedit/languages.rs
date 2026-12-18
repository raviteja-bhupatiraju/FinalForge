//! The languages the editor highlights: one [`LanguageDef`] per language,
//! each from its published tree-sitter grammar crate and the highlights
//! query that crate ships, plus what editing needs to know (comment
//! tokens, auto-closing pairs, fold nodes).
//!
//! Queries are compiled once, on first use.  Grammar queries come in two
//! precedence styles: the older tree-sitter-highlight one (for one node the
//! earliest pattern wins) and the newer one shared with Neovim (the last
//! pattern wins, after a catch-all `(identifier) @variable` at the top);
//! `last_wins` records which.  Neovim's `#lua-match?` predicates are
//! rewritten to `#match?`; patterns with other predicates tree-sitter
//! cannot evaluate (`#has-ancestor?`, ...) are disabled rather than left
//! to match everything.
//!
//! Each grammar is its own Cargo feature (`code-editor-rust`,
//! `code-editor-python`, ...; [`CodeLanguage::cargo_feature`]): a program
//! carries only the parse tables of the languages it asked for, and a
//! language whose grammar is not compiled in is plain text
//! (its definition is `None`).  `code-editor` asks for all of them.

// Without every grammar some shared constants and helpers go unused.
#![cfg_attr(
    not(feature = "code-editor"),
    allow(dead_code, unused_imports, unused_macros)
)]

use std::path::Path;
use std::sync::OnceLock;

use tree_sitter::{Language, Query};

use super::CodeLanguage;
use super::highlight::{RUST_PREFIX, RUST_SUFFIX, TokenKind, kind_for_capture};

/// A compiled query and the token kind of each of its captures.
pub(crate) struct CompiledQuery {
    pub query: Query,
    pub kinds: Vec<Option<TokenKind>>,
}

/// One language's grammar, highlighting and editing data.
pub(crate) struct LanguageDef {
    pub name: &'static str,
    pub language: fn() -> Language,
    /// Highlights query sources, concatenated in this order.
    pub highlights: &'static [&'static str],
    /// The injections query ("" for none).
    pub injections: &'static str,
    /// For one node the last pattern wins (else the first).
    pub last_wins: bool,
    /// Control-flow words captured as `@keyword` (`if`, `return`, ...)
    /// are colored as control keywords, as VS Code does.
    pub control_words: bool,
    /// Capture names that map differently in this language (longest
    /// dotted-prefix match, before the shared table).
    pub overrides: &'static [(&'static str, TokenKind)],
    pub line_comment: Option<&'static str>,
    pub block_comment: Option<(&'static str, &'static str)>,
    /// Auto-closing pairs.
    pub pairs: &'static [(char, char)],
    /// Node kinds that fold besides bracketed and `end`-closed constructs.
    pub fold_kinds: &'static [&'static str],
    /// Node kinds that fold from the line of their previous sibling (an
    /// indented body after a `:`).
    pub body_kinds: &'static [&'static str],
    highlight_query: OnceLock<Option<CompiledQuery>>,
    injection_query: OnceLock<Option<Query>>,
}

impl std::fmt::Debug for LanguageDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

const BRACES: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];
const BRACES_TICK: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('"', '"'),
    ('\'', '\''),
    ('`', '`'),
];
const BRACES_DQ: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}'), ('"', '"')];
const C_BLOCK: Option<(&str, &str)> = Some(("/*", "*/"));
const XML_BLOCK: Option<(&str, &str)> = Some(("<!--", "-->"));

/// HTML takes JavaScript's colors: tag names like keywords, attribute names like object properties.
const HTML_OVERRIDES: &[(&str, TokenKind)] = &[
    ("tag", TokenKind::Keyword),
    ("attribute", TokenKind::Property),
];

/// CSS takes JavaScript's colors too: selectors like keywords, property and pseudo-class names like object
/// properties.  `CSS_EXTRA_QUERY` does the rest.
#[cfg(feature = "code-editor-css")]
const CSS_OVERRIDES: &[(&str, TokenKind)] = &[
    ("tag", TokenKind::Keyword),
    ("property", TokenKind::Property),
    ("attribute", TokenKind::Property),
];

/// After the stock CSS query (later patterns win; the `#` of a color is matched by itself because the stock query
/// paints it as punctuation): `.class` names are types, `#id` names constants, colors and units are numbers.
#[cfg(feature = "code-editor-css")]
const CSS_EXTRA_QUERY: &str = "(class_name) @class\n(id_name) @constant\n(color_value) @number\n(color_value \"#\" @number)\n(unit) @number\n";

impl LanguageDef {
    #[allow(clippy::too_many_arguments)]
    const fn new(
        name: &'static str,
        language: fn() -> Language,
        highlights: &'static [&'static str],
        line_comment: Option<&'static str>,
        block_comment: Option<(&'static str, &'static str)>,
        pairs: &'static [(char, char)],
    ) -> Self {
        LanguageDef {
            name,
            language,
            highlights,
            injections: "",
            last_wins: true,
            control_words: true,
            overrides: &[],
            line_comment,
            block_comment,
            pairs,
            fold_kinds: &[],
            body_kinds: &[],
            highlight_query: OnceLock::new(),
            injection_query: OnceLock::new(),
        }
    }

    const fn injections(mut self, q: &'static str) -> Self {
        self.injections = q;
        self
    }

    const fn first_wins(mut self) -> Self {
        self.last_wins = false;
        self
    }

    const fn plain_keywords(mut self) -> Self {
        self.control_words = false;
        self
    }

    const fn overrides(mut self, o: &'static [(&'static str, TokenKind)]) -> Self {
        self.overrides = o;
        self
    }

    const fn folds(mut self, kinds: &'static [&'static str]) -> Self {
        self.fold_kinds = kinds;
        self
    }

    const fn bodies(mut self, kinds: &'static [&'static str]) -> Self {
        self.body_kinds = kinds;
        self
    }

    /// Whether this is the Rust definition (CCL's own query and rules).
    pub fn is_rust(&self) -> bool {
        #[cfg(feature = "code-editor-rust")]
        return std::ptr::eq(self, &RUST);
        #[cfg(not(feature = "code-editor-rust"))]
        false
    }

    /// The token kind of a capture name in this language.
    pub fn capture_kind(&self, name: &str) -> Option<TokenKind> {
        if self.is_rust() {
            return kind_for_capture(name);
        }
        if name.starts_with('_') {
            return None;
        }
        let mut key = name;
        loop {
            if let Some((_, k)) = self.overrides.iter().find(|(n, _)| *n == key) {
                return Some(*k);
            }
            if let Some(k) = shared_capture_kind(key) {
                return k;
            }
            key = &key[..key.rfind('.')?];
        }
    }

    /// The highlights query (`None` when it does not compile against the
    /// grammar, which the tests rule out).
    pub fn highlight_query(&self) -> Option<&CompiledQuery> {
        self.highlight_query
            .get_or_init(|| {
                let src: String = self
                    .highlights
                    .iter()
                    .map(|s| convert_lua_match(s))
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut query = Query::new(&(self.language)(), &src).ok()?;
                disable_unsupported(&mut query);
                let kinds = query
                    .capture_names()
                    .iter()
                    .map(|n| self.capture_kind(n))
                    .collect();
                Some(CompiledQuery { query, kinds })
            })
            .as_ref()
    }

    /// The injections query, if the language has one.
    pub fn injection_query(&self) -> Option<&Query> {
        self.injection_query
            .get_or_init(|| {
                if self.injections.is_empty() {
                    return None;
                }
                let mut q =
                    Query::new(&(self.language)(), &convert_lua_match(self.injections)).ok()?;
                disable_unsupported(&mut q);
                Some(q)
            })
            .as_ref()
    }
}

/// The shared capture-name table: `Some(kind)` for a known name (`kind`
/// `None`: known, but not colored), `None` for an unknown one.
fn shared_capture_kind(name: &str) -> Option<Option<TokenKind>> {
    use TokenKind::*;
    Some(Some(match name {
        "comment" => Comment,
        "comment.documentation" | "comment.doc" | "comment.block.documentation" => DocComment,
        "keyword" | "keyword.function" | "keyword.operator" | "keyword.modifier"
        | "keyword.type" | "keyword.storage" | "storageclass" | "type.qualifier" => Keyword,
        "keyword.control"
        | "keyword.conditional"
        | "keyword.repeat"
        | "keyword.return"
        | "keyword.exception"
        | "keyword.coroutine"
        | "keyword.import"
        | "keyword.directive"
        | "keyword.debug"
        | "conditional"
        | "repeat"
        | "exception"
        | "include"
        | "import"
        | "preproc" => ControlKeyword,
        "function" | "function.call" | "function.builtin" | "function.special" => Function,
        "function.method" | "method" | "method.call" => Method,
        "function.macro" | "macro" | "constant.macro" => Macro,
        "constructor" | "type" | "type.definition" | "class" => Type,
        "type.builtin" => BuiltinType,
        "type.parameter" => TypeParameter,
        "string"
        | "string.special"
        | "string.regex"
        | "string.regexp"
        | "string.special.path"
        | "character"
        | "text.literal"
        | "markup.raw" => String,
        "string.escape" | "escape" | "character.special" => Escape,
        "string.special.key" | "property" | "property.definition" => Property,
        "string.special.symbol" | "constant" => Constant,
        "number" | "float" => Number,
        "boolean" | "constant.builtin" | "punctuation.special" | "markup.list" => Keyword,
        "variable" => Variable,
        "variable.parameter" | "parameter" => Parameter,
        "variable.builtin" => SelfKeyword,
        "variable.member" | "field" => Field,
        "attribute" | "decorator" | "annotation" => Attribute,
        "label" => Label,
        "namespace" | "module" => Namespace,
        "operator" => Operator,
        "punctuation" | "delimiter" | "tag.delimiter" => Punctuation,
        "tag" => Tag,
        "tag.attribute" => TagAttribute,
        "text.title" | "markup.heading" => Heading,
        "text.uri" | "text.reference" | "markup.link" | "string.special.url" => Link,
        "text.emphasis" | "markup.italic" => Emphasis,
        "text.strong" | "markup.strong" | "markup.bold" => Strong,
        "text.quote" | "markup.quote" => Comment,
        "markup.inserted" | "text.diff.add" | "diff.plus" => Inserted,
        "markup.deleted" | "text.diff.delete" | "diff.minus" => Deleted,
        // Paints a node back to plain text (fenced code in Markdown).
        "none" => Text,
        "embedded" | "spell" | "nospell" | "error" | "text" | "markup" => return Some(None),
        _ => return None,
    }))
}

/// Rewrites Neovim's `#lua-match?` (Lua patterns) into `#match?`
/// (regular expressions); the patterns used in grammar queries are simple
/// anchors, classes and repetitions.  A stray Lua `%d` in a `#match?`
/// (tree-sitter-sequel's numbers) becomes a digit class too.
fn convert_lua_match(src: &str) -> String {
    let fixed = src.replace("%d", "[0-9]");
    let src = fixed.as_str();
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find("lua-match?") {
        out.push_str(&rest[..i]);
        out.push_str("match?");
        rest = &rest[i + "lua-match?".len()..];
        // The pattern is the next string literal.
        let Some(q) = rest.find('"') else { break };
        out.push_str(&rest[..=q]);
        rest = &rest[q + 1..];
        let mut in_class = false;
        let mut chars = rest.char_indices();
        let mut end = rest.len();
        while let Some((j, c)) = chars.next() {
            match c {
                '"' => {
                    end = j;
                    break;
                }
                '\\' => {
                    out.push(c);
                    if let Some((_, n)) = chars.next() {
                        out.push(n);
                    }
                }
                '%' => {
                    let Some((_, n)) = chars.next() else { break };
                    let class = match n {
                        'a' => Some("A-Za-z"),
                        'd' => Some("0-9"),
                        'l' => Some("a-z"),
                        'u' => Some("A-Z"),
                        'w' => Some("A-Za-z0-9"),
                        'x' => Some("0-9A-Fa-f"),
                        's' => Some(" \\\\t\\\\n\\\\r"),
                        _ => None,
                    };
                    match class {
                        Some(c) if in_class => out.push_str(c),
                        Some(c) => {
                            out.push('[');
                            out.push_str(c);
                            out.push(']');
                        }
                        // `%.`: an escaped punctuation character.
                        None => {
                            out.push_str("\\\\");
                            out.push(n);
                        }
                    }
                }
                '[' => {
                    in_class = true;
                    out.push(c);
                }
                ']' => {
                    in_class = false;
                    out.push(c);
                }
                // Lua's lazy repetition.
                '-' if !in_class => out.push_str("*?"),
                _ => out.push(c),
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Disables patterns whose filter predicates tree-sitter does not evaluate
/// (they would match everything).
fn disable_unsupported(q: &mut Query) {
    for i in 0..q.pattern_count() {
        if q.general_predicates(i)
            .iter()
            .any(|p| p.operator.ends_with('?'))
        {
            q.disable_pattern(i);
        }
    }
}

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

macro_rules! lang_fn {
    ($name:ident, $value:expr) => {
        fn $name() -> Language {
            $value.into()
        }
    };
}

#[cfg(feature = "code-editor-rust")]
lang_fn!(rust_lang, tree_sitter_rust::LANGUAGE);
#[cfg(feature = "code-editor-bash")]
lang_fn!(bash_lang, tree_sitter_bash::LANGUAGE);
#[cfg(feature = "code-editor-batch")]
lang_fn!(batch_lang, tree_sitter_batch::LANGUAGE);
#[cfg(feature = "code-editor-c")]
lang_fn!(c_lang, tree_sitter_c::LANGUAGE);
#[cfg(feature = "code-editor-cpp")]
lang_fn!(cpp_lang, tree_sitter_cpp::LANGUAGE);
#[cfg(feature = "code-editor-csharp")]
lang_fn!(csharp_lang, tree_sitter_c_sharp::LANGUAGE);
#[cfg(feature = "code-editor-cmake")]
lang_fn!(cmake_lang, tree_sitter_cmake::LANGUAGE);
#[cfg(feature = "code-editor-css")]
lang_fn!(css_lang, tree_sitter_css::LANGUAGE);
#[cfg(feature = "code-editor-dart")]
lang_fn!(dart_lang, tree_sitter_dart::LANGUAGE);
#[cfg(feature = "code-editor-diff")]
lang_fn!(diff_lang, tree_sitter_diff::LANGUAGE);
#[cfg(feature = "code-editor-elixir")]
lang_fn!(elixir_lang, tree_sitter_elixir::LANGUAGE);
#[cfg(feature = "code-editor-go")]
lang_fn!(go_lang, tree_sitter_go::LANGUAGE);
#[cfg(feature = "code-editor-haskell")]
lang_fn!(haskell_lang, tree_sitter_haskell::LANGUAGE);
#[cfg(feature = "code-editor-html")]
lang_fn!(html_lang, tree_sitter_html::LANGUAGE);
#[cfg(feature = "code-editor-ini")]
lang_fn!(ini_lang, tree_sitter_ini::LANGUAGE);
#[cfg(feature = "code-editor-java")]
lang_fn!(java_lang, tree_sitter_java::LANGUAGE);
#[cfg(feature = "code-editor-javascript")]
lang_fn!(js_lang, tree_sitter_javascript::LANGUAGE);
#[cfg(feature = "code-editor-json")]
lang_fn!(json_lang, tree_sitter_json::LANGUAGE);
#[cfg(feature = "code-editor-lua")]
lang_fn!(lua_lang, tree_sitter_lua::LANGUAGE);
#[cfg(feature = "code-editor-makefile")]
lang_fn!(make_lang, tree_sitter_make::LANGUAGE);
#[cfg(feature = "code-editor-markdown")]
lang_fn!(md_lang, tree_sitter_md::LANGUAGE);
#[cfg(feature = "code-editor-markdown")]
lang_fn!(md_inline_lang, tree_sitter_md::INLINE_LANGUAGE);
#[cfg(feature = "code-editor-ocaml")]
lang_fn!(ocaml_lang, tree_sitter_ocaml::LANGUAGE_OCAML);
#[cfg(feature = "code-editor-ocaml")]
lang_fn!(
    ocaml_interface_lang,
    tree_sitter_ocaml::LANGUAGE_OCAML_INTERFACE
);
#[cfg(feature = "code-editor-pascal")]
lang_fn!(pascal_lang, tree_sitter_pascal::LANGUAGE);
#[cfg(feature = "code-editor-php")]
lang_fn!(php_lang, tree_sitter_php::LANGUAGE_PHP);
#[cfg(feature = "code-editor-powershell")]
lang_fn!(powershell_lang, tree_sitter_powershell::LANGUAGE);
#[cfg(feature = "code-editor-protobuf")]
lang_fn!(proto_lang, tree_sitter_proto::LANGUAGE);
#[cfg(feature = "code-editor-python")]
lang_fn!(python_lang, tree_sitter_python::LANGUAGE);
#[cfg(feature = "code-editor-r")]
lang_fn!(r_lang, tree_sitter_r::LANGUAGE);
#[cfg(feature = "code-editor-ruby")]
lang_fn!(ruby_lang, tree_sitter_ruby::LANGUAGE);
#[cfg(feature = "code-editor-scala")]
lang_fn!(scala_lang, tree_sitter_scala::LANGUAGE);
#[cfg(feature = "code-editor-sql")]
lang_fn!(sql_lang, tree_sitter_sequel::LANGUAGE);
#[cfg(feature = "code-editor-swift")]
lang_fn!(swift_lang, tree_sitter_swift::LANGUAGE);
#[cfg(feature = "code-editor-toml")]
lang_fn!(toml_lang, tree_sitter_toml_ng::LANGUAGE);
#[cfg(feature = "code-editor-typescript")]
lang_fn!(ts_lang, tree_sitter_typescript::LANGUAGE_TYPESCRIPT);
#[cfg(feature = "code-editor-typescript")]
lang_fn!(tsx_lang, tree_sitter_typescript::LANGUAGE_TSX);
#[cfg(feature = "code-editor-xml")]
lang_fn!(xml_lang, tree_sitter_xml::LANGUAGE_XML);
#[cfg(feature = "code-editor-yaml")]
lang_fn!(yaml_lang, tree_sitter_yaml::LANGUAGE);
#[cfg(feature = "code-editor-zig")]
lang_fn!(zig_lang, tree_sitter_zig::LANGUAGE);
#[cfg(feature = "code-editor-nim")]
lang_fn!(nim_lang, tree_sitter_nim::LANGUAGE);

#[cfg(feature = "code-editor-rust")]
pub(crate) static RUST: LanguageDef = LanguageDef::new(
    "Rust",
    rust_lang,
    &[RUST_PREFIX, tree_sitter_rust::HIGHLIGHTS_QUERY, RUST_SUFFIX],
    Some("//"),
    C_BLOCK,
    // No `'` pair: lifetimes and labels are far more common (EDITOR-15).
    BRACES_DQ,
)
.first_wins()
.plain_keywords();
#[cfg(feature = "code-editor-bash")]
static BASH: LanguageDef = LanguageDef::new(
    "Shell Script",
    bash_lang,
    &[tree_sitter_bash::HIGHLIGHT_QUERY],
    Some("#"),
    None,
    BRACES_TICK,
)
.folds(&["heredoc_body"]);
#[cfg(feature = "code-editor-batch")]
static BATCH: LanguageDef = LanguageDef::new(
    "Batch",
    batch_lang,
    &[tree_sitter_batch::HIGHLIGHTS_QUERY],
    Some("REM"),
    None,
    BRACES_DQ,
);
#[cfg(feature = "code-editor-c")]
static C: LanguageDef = LanguageDef::new(
    "C",
    c_lang,
    &[tree_sitter_c::HIGHLIGHT_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES,
);
#[cfg(feature = "code-editor-cpp")]
static CPP: LanguageDef = LanguageDef::new(
    "C++",
    cpp_lang,
    &[
        tree_sitter_c::HIGHLIGHT_QUERY,
        tree_sitter_cpp::HIGHLIGHT_QUERY,
    ],
    Some("//"),
    C_BLOCK,
    BRACES,
);
#[cfg(feature = "code-editor-csharp")]
static CSHARP: LanguageDef = LanguageDef::new(
    "C#",
    csharp_lang,
    &[tree_sitter_c_sharp::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES,
);
#[cfg(feature = "code-editor-cmake")]
static CMAKE: LanguageDef = LanguageDef::new(
    "CMake",
    cmake_lang,
    &[tree_sitter_cmake::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES_DQ,
);
#[cfg(feature = "code-editor-css")]
static CSS: LanguageDef = LanguageDef::new(
    "CSS",
    css_lang,
    &[tree_sitter_css::HIGHLIGHTS_QUERY, CSS_EXTRA_QUERY],
    None,
    C_BLOCK,
    BRACES,
)
.overrides(CSS_OVERRIDES);
#[cfg(feature = "code-editor-dart")]
static DART: LanguageDef = LanguageDef::new(
    "Dart",
    dart_lang,
    &[tree_sitter_dart::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES,
);
#[cfg(feature = "code-editor-diff")]
static DIFF: LanguageDef = LanguageDef::new(
    "Diff",
    diff_lang,
    &[tree_sitter_diff::HIGHLIGHTS_QUERY],
    None,
    None,
    &[],
)
.overrides(&[
    ("string", TokenKind::Inserted),
    ("keyword", TokenKind::Deleted),
    ("attribute", TokenKind::Heading),
]);
#[cfg(feature = "code-editor-elixir")]
static ELIXIR: LanguageDef = LanguageDef::new(
    "Elixir",
    elixir_lang,
    &[tree_sitter_elixir::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES,
);
#[cfg(feature = "code-editor-go")]
static GO: LanguageDef = LanguageDef::new(
    "Go",
    go_lang,
    &[tree_sitter_go::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES_TICK,
)
.first_wins();
#[cfg(feature = "code-editor-haskell")]
static HASKELL: LanguageDef = LanguageDef::new(
    "Haskell",
    haskell_lang,
    &[tree_sitter_haskell::HIGHLIGHTS_QUERY],
    Some("--"),
    Some(("{-", "-}")),
    BRACES_DQ,
);
#[cfg(feature = "code-editor-html")]
static HTML: LanguageDef = LanguageDef::new(
    "HTML",
    html_lang,
    &[tree_sitter_html::HIGHLIGHTS_QUERY],
    None,
    XML_BLOCK,
    BRACES,
)
.injections(tree_sitter_html::INJECTIONS_QUERY)
.overrides(HTML_OVERRIDES)
.folds(&["element", "script_element", "style_element"]);
#[cfg(feature = "code-editor-ini")]
static INI: LanguageDef = LanguageDef::new(
    "Ini",
    ini_lang,
    &[tree_sitter_ini::HIGHLIGHTS_QUERY],
    Some(";"),
    None,
    BRACES_DQ,
)
.folds(&["section"]);
#[cfg(feature = "code-editor-java")]
static JAVA: LanguageDef = LanguageDef::new(
    "Java",
    java_lang,
    &[tree_sitter_java::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES,
);
#[cfg(feature = "code-editor-javascript")]
static JAVASCRIPT: LanguageDef = LanguageDef::new(
    "JavaScript",
    js_lang,
    &[
        tree_sitter_javascript::HIGHLIGHT_QUERY,
        tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
    ],
    Some("//"),
    C_BLOCK,
    BRACES_TICK,
)
.injections(tree_sitter_javascript::INJECTIONS_QUERY)
.folds(&["jsx_element"]);
#[cfg(feature = "code-editor-json")]
static JSON: LanguageDef = LanguageDef::new(
    "JSON",
    json_lang,
    &[tree_sitter_json::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES_DQ,
)
.first_wins();
#[cfg(feature = "code-editor-lua")]
static LUA: LanguageDef = LanguageDef::new(
    "Lua",
    lua_lang,
    &[tree_sitter_lua::HIGHLIGHTS_QUERY],
    Some("--"),
    Some(("--[[", "]]")),
    BRACES,
);
#[cfg(feature = "code-editor-makefile")]
static MAKEFILE: LanguageDef = LanguageDef::new(
    "Makefile",
    make_lang,
    &[tree_sitter_make::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES,
)
.folds(&["rule"]);
#[cfg(feature = "code-editor-markdown")]
static MARKDOWN: LanguageDef = LanguageDef::new(
    "Markdown",
    md_lang,
    &[tree_sitter_md::HIGHLIGHT_QUERY_BLOCK],
    None,
    XML_BLOCK,
    &[('(', ')'), ('[', ']'), ('{', '}'), ('`', '`')],
)
.injections(tree_sitter_md::INJECTION_QUERY_BLOCK)
.folds(&[
    "section",
    "fenced_code_block",
    "list",
    "block_quote",
    "html_block",
]);
/// Inline Markdown (emphasis, links, code spans), injected into the block
/// grammar's paragraphs; not a [`CodeLanguage`] of its own.
#[cfg(feature = "code-editor-markdown")]
static MARKDOWN_INLINE: LanguageDef = LanguageDef::new(
    "Markdown",
    md_inline_lang,
    &[tree_sitter_md::HIGHLIGHT_QUERY_INLINE],
    None,
    None,
    &[],
);
#[cfg(feature = "code-editor-pascal")]
static PASCAL: LanguageDef = LanguageDef::new(
    "Pascal",
    pascal_lang,
    &[include_str!("queries/pascal.scm")],
    Some("//"),
    Some(("{", "}")),
    &[('(', ')'), ('[', ']'), ('\'', '\'')],
)
.first_wins();
#[cfg(feature = "code-editor-php")]
static PHP: LanguageDef = LanguageDef::new(
    "PHP",
    php_lang,
    &[tree_sitter_php::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES_TICK,
);
#[cfg(feature = "code-editor-powershell")]
static POWERSHELL: LanguageDef = LanguageDef::new(
    "PowerShell",
    powershell_lang,
    &[tree_sitter_powershell::HIGHLIGHTS_QUERY],
    Some("#"),
    Some(("<#", "#>")),
    BRACES,
);
#[cfg(feature = "code-editor-protobuf")]
static PROTOBUF: LanguageDef = LanguageDef::new(
    "Protocol Buffers",
    proto_lang,
    &[include_str!("queries/proto.scm")],
    Some("//"),
    C_BLOCK,
    BRACES,
)
.overrides(&[("string.special.symbol", TokenKind::String)]);
#[cfg(feature = "code-editor-python")]
static PYTHON: LanguageDef = LanguageDef::new(
    "Python",
    python_lang,
    &[tree_sitter_python::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES,
)
.folds(&["string"])
.bodies(&["block"]);
#[cfg(feature = "code-editor-r")]
static R: LanguageDef = LanguageDef::new(
    "R",
    r_lang,
    &[tree_sitter_r::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES_TICK,
);
#[cfg(feature = "code-editor-ruby")]
static RUBY: LanguageDef = LanguageDef::new(
    "Ruby",
    ruby_lang,
    &[tree_sitter_ruby::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES_TICK,
);
#[cfg(feature = "code-editor-scala")]
static SCALA: LanguageDef = LanguageDef::new(
    "Scala",
    scala_lang,
    &[tree_sitter_scala::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES,
);
#[cfg(feature = "code-editor-sql")]
static SQL: LanguageDef = LanguageDef::new(
    "SQL",
    sql_lang,
    &[tree_sitter_sequel::HIGHLIGHTS_QUERY],
    Some("--"),
    C_BLOCK,
    BRACES_TICK,
)
.plain_keywords();
#[cfg(feature = "code-editor-swift")]
static SWIFT: LanguageDef = LanguageDef::new(
    "Swift",
    swift_lang,
    &[tree_sitter_swift::HIGHLIGHTS_QUERY],
    Some("//"),
    C_BLOCK,
    BRACES_DQ,
);
/// The stock TOML query captures whole pairs as `@property`; the keys
/// themselves should be.
#[cfg(feature = "code-editor-toml")]
const TOML_KEYS: &str = "(pair (bare_key) @property)\n(pair (dotted_key (bare_key) @property))\n";
#[cfg(feature = "code-editor-toml")]
static TOML: LanguageDef = LanguageDef::new(
    "TOML",
    toml_lang,
    &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY, TOML_KEYS],
    Some("#"),
    None,
    BRACES,
)
.folds(&["table", "table_array_element"]);
#[cfg(feature = "code-editor-typescript")]
static TYPESCRIPT: LanguageDef = LanguageDef::new(
    "TypeScript",
    ts_lang,
    &[
        tree_sitter_javascript::HIGHLIGHT_QUERY,
        tree_sitter_typescript::HIGHLIGHTS_QUERY,
    ],
    Some("//"),
    C_BLOCK,
    BRACES_TICK,
)
.injections(tree_sitter_javascript::INJECTIONS_QUERY);
#[cfg(feature = "code-editor-typescript")]
static TSX: LanguageDef = LanguageDef::new(
    "TypeScript JSX",
    tsx_lang,
    &[
        tree_sitter_javascript::HIGHLIGHT_QUERY,
        tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
        tree_sitter_typescript::HIGHLIGHTS_QUERY,
    ],
    Some("//"),
    C_BLOCK,
    BRACES_TICK,
)
.injections(tree_sitter_javascript::INJECTIONS_QUERY)
.folds(&["jsx_element"]);
#[cfg(feature = "code-editor-xml")]
static XML: LanguageDef = LanguageDef::new(
    "XML",
    xml_lang,
    &[tree_sitter_xml::XML_HIGHLIGHT_QUERY],
    None,
    XML_BLOCK,
    BRACES,
)
.overrides(&[("property", TokenKind::TagAttribute)])
.folds(&["element"]);
#[cfg(feature = "code-editor-yaml")]
static YAML: LanguageDef = LanguageDef::new(
    "YAML",
    yaml_lang,
    &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
    Some("#"),
    None,
    BRACES,
)
.folds(&["block_mapping_pair", "block_sequence_item"]);
#[cfg(feature = "code-editor-zig")]
static ZIG: LanguageDef = LanguageDef::new(
    "Zig",
    zig_lang,
    &[tree_sitter_zig::HIGHLIGHTS_QUERY],
    Some("//"),
    None,
    BRACES,
);
#[cfg(feature = "code-editor-ocaml")]
static OCAML: LanguageDef = LanguageDef::new(
    "OCaml",
    ocaml_lang,
    &[tree_sitter_ocaml::HIGHLIGHTS_QUERY],
    None,
    Some(("(*", "*)")),
    BRACES_DQ,
);
#[cfg(feature = "code-editor-ocaml")]
static OCAML_INTERFACE: LanguageDef = LanguageDef::new(
    "OCaml Interface",
    ocaml_interface_lang,
    &[tree_sitter_ocaml::HIGHLIGHTS_QUERY],
    None,
    Some(("(*", "*)")),
    BRACES_DQ,
);
#[cfg(feature = "code-editor-nim")]
static NIM: LanguageDef = LanguageDef::new(
    "Nim",
    nim_lang,
    &[tree_sitter_nim::HIGHLIGHTS_QUERY],
    Some("#"),
    Some(("#[", "]#")),
    BRACES_DQ,
)
.bodies(&["statement_list"]);

impl CodeLanguage {
    /// The tree-sitter definition of the language (`None` for plain text
    /// and `.rfm`, which have line-based highlighting, and for a language
    /// whose grammar feature is not enabled: it is then plain text).
    // Every arm but plain text is behind its grammar's feature: with all
    // of them the last is unreachable, with none the `Some` is.
    #[allow(unreachable_patterns, unreachable_code)]
    pub(crate) fn def(self) -> Option<&'static LanguageDef> {
        use CodeLanguage as L;
        Some(match self {
            L::None | L::Rfm => return None,
            #[cfg(feature = "code-editor-rust")]
            L::Rust => &RUST,
            #[cfg(feature = "code-editor-bash")]
            L::Bash => &BASH,
            #[cfg(feature = "code-editor-batch")]
            L::Batch => &BATCH,
            #[cfg(feature = "code-editor-c")]
            L::C => &C,
            #[cfg(feature = "code-editor-cpp")]
            L::Cpp => &CPP,
            #[cfg(feature = "code-editor-csharp")]
            L::CSharp => &CSHARP,
            #[cfg(feature = "code-editor-cmake")]
            L::CMake => &CMAKE,
            #[cfg(feature = "code-editor-css")]
            L::Css => &CSS,
            #[cfg(feature = "code-editor-dart")]
            L::Dart => &DART,
            #[cfg(feature = "code-editor-diff")]
            L::Diff => &DIFF,
            #[cfg(feature = "code-editor-elixir")]
            L::Elixir => &ELIXIR,
            #[cfg(feature = "code-editor-go")]
            L::Go => &GO,
            #[cfg(feature = "code-editor-haskell")]
            L::Haskell => &HASKELL,
            #[cfg(feature = "code-editor-html")]
            L::Html => &HTML,
            #[cfg(feature = "code-editor-ini")]
            L::Ini => &INI,
            #[cfg(feature = "code-editor-java")]
            L::Java => &JAVA,
            #[cfg(feature = "code-editor-javascript")]
            L::JavaScript => &JAVASCRIPT,
            #[cfg(feature = "code-editor-json")]
            L::Json => &JSON,
            #[cfg(feature = "code-editor-lua")]
            L::Lua => &LUA,
            #[cfg(feature = "code-editor-makefile")]
            L::Makefile => &MAKEFILE,
            #[cfg(feature = "code-editor-markdown")]
            L::Markdown => &MARKDOWN,
            #[cfg(feature = "code-editor-nim")]
            L::Nim => &NIM,
            #[cfg(feature = "code-editor-pascal")]
            L::Pascal => &PASCAL,
            #[cfg(feature = "code-editor-php")]
            L::Php => &PHP,
            #[cfg(feature = "code-editor-powershell")]
            L::PowerShell => &POWERSHELL,
            #[cfg(feature = "code-editor-protobuf")]
            L::Protobuf => &PROTOBUF,
            #[cfg(feature = "code-editor-python")]
            L::Python => &PYTHON,
            #[cfg(feature = "code-editor-r")]
            L::R => &R,
            #[cfg(feature = "code-editor-ruby")]
            L::Ruby => &RUBY,
            #[cfg(feature = "code-editor-scala")]
            L::Scala => &SCALA,
            #[cfg(feature = "code-editor-sql")]
            L::Sql => &SQL,
            #[cfg(feature = "code-editor-swift")]
            L::Swift => &SWIFT,
            #[cfg(feature = "code-editor-toml")]
            L::Toml => &TOML,
            #[cfg(feature = "code-editor-typescript")]
            L::TypeScript => &TYPESCRIPT,
            #[cfg(feature = "code-editor-typescript")]
            L::Tsx => &TSX,
            #[cfg(feature = "code-editor-xml")]
            L::Xml => &XML,
            #[cfg(feature = "code-editor-yaml")]
            L::Yaml => &YAML,
            #[cfg(feature = "code-editor-zig")]
            L::Zig => &ZIG,
            #[cfg(feature = "code-editor-ocaml")]
            L::OCaml => &OCAML,
            #[cfg(feature = "code-editor-ocaml")]
            L::OCamlInterface => &OCAML_INTERFACE,
            _ => return None,
        })
    }

    /// The language's tree-sitter grammar when it is compiled in, for tools
    /// that read code besides the highlighting (the IDE's code model).
    pub fn tree_sitter_language(self) -> Option<tree_sitter::Language> {
        self.def().map(|d| (d.language)())
    }

    /// Whether the language is highlighted in this build: plain text and
    /// `.rfm` always are, the others when their grammar feature is enabled.
    pub fn is_available(self) -> bool {
        // OCaml has a line-based lexer when its grammar is not built in.
        matches!(
            self,
            CodeLanguage::None
                | CodeLanguage::Rfm
                | CodeLanguage::OCaml
                | CodeLanguage::OCamlInterface
        ) || self.def().is_some()
    }

    /// The CCL Cargo feature that compiles the language's grammar in
    /// (`code-editor-python` for Python; `None` for plain text and `.rfm`,
    /// which need only `code-editor-core`).  The same in every build, so a
    /// project generator can ask for the languages a form uses.
    pub fn cargo_feature(self) -> Option<&'static str> {
        use CodeLanguage as L;
        Some(match self {
            L::None | L::Rfm => return None,
            L::Rust => "code-editor-rust",
            L::Bash => "code-editor-bash",
            L::Batch => "code-editor-batch",
            L::C => "code-editor-c",
            L::Cpp => "code-editor-cpp",
            L::CSharp => "code-editor-csharp",
            L::CMake => "code-editor-cmake",
            L::Css => "code-editor-css",
            L::Dart => "code-editor-dart",
            L::Diff => "code-editor-diff",
            L::Elixir => "code-editor-elixir",
            L::Go => "code-editor-go",
            L::Haskell => "code-editor-haskell",
            L::Html => "code-editor-html",
            L::Ini => "code-editor-ini",
            L::Java => "code-editor-java",
            L::JavaScript => "code-editor-javascript",
            L::Json => "code-editor-json",
            L::Lua => "code-editor-lua",
            L::Makefile => "code-editor-makefile",
            L::Markdown => "code-editor-markdown",
            L::Nim => "code-editor-nim",
            L::Pascal => "code-editor-pascal",
            L::Php => "code-editor-php",
            L::PowerShell => "code-editor-powershell",
            L::Protobuf => "code-editor-protobuf",
            L::Python => "code-editor-python",
            L::R => "code-editor-r",
            L::Ruby => "code-editor-ruby",
            L::Scala => "code-editor-scala",
            L::Sql => "code-editor-sql",
            L::Swift => "code-editor-swift",
            L::Toml => "code-editor-toml",
            L::TypeScript => "code-editor-typescript",
            L::Tsx => "code-editor-typescript",
            L::Xml => "code-editor-xml",
            L::Yaml => "code-editor-yaml",
            L::Zig => "code-editor-zig",
            L::OCaml | L::OCamlInterface => "code-editor-ocaml",
        })
    }

    /// The display name ("Python", "C#", "Plain Text", ...), whether or not
    /// the grammar is compiled in.
    pub fn name(&self) -> &'static str {
        use CodeLanguage as L;
        match self {
            L::None => "Plain Text",
            L::Rfm => "Lazarus Form",
            L::Rust => "Rust",
            L::Bash => "Shell Script",
            L::Batch => "Batch",
            L::C => "C",
            L::Cpp => "C++",
            L::CSharp => "C#",
            L::CMake => "CMake",
            L::Css => "CSS",
            L::Dart => "Dart",
            L::Diff => "Diff",
            L::Elixir => "Elixir",
            L::Go => "Go",
            L::Haskell => "Haskell",
            L::Html => "HTML",
            L::Ini => "Ini",
            L::Java => "Java",
            L::JavaScript => "JavaScript",
            L::Json => "JSON",
            L::Lua => "Lua",
            L::Makefile => "Makefile",
            L::Markdown => "Markdown",
            L::Nim => "Nim",
            L::Pascal => "Pascal",
            L::Php => "PHP",
            L::PowerShell => "PowerShell",
            L::Protobuf => "Protocol Buffers",
            L::Python => "Python",
            L::R => "R",
            L::Ruby => "Ruby",
            L::Scala => "Scala",
            L::Sql => "SQL",
            L::Swift => "Swift",
            L::Toml => "TOML",
            L::TypeScript => "TypeScript",
            L::Tsx => "TypeScript JSX",
            L::Xml => "XML",
            L::Yaml => "YAML",
            L::Zig => "Zig",
            L::OCaml => "OCaml",
            L::OCamlInterface => "OCaml Interface",
        }
    }

    /// The language of a file, from its name or extension (ignoring case);
    /// [`CodeLanguage::None`] when unknown.
    pub fn from_path(path: &Path) -> CodeLanguage {
        use CodeLanguage as L;
        let file = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let by_name = match file.as_str() {
            "makefile" | "gnumakefile" => Some(L::Makefile),
            "cmakelists.txt" => Some(L::CMake),
            "cargo.lock" | "pipfile" | "poetry.lock" | "uv.lock" => Some(L::Toml),
            ".bashrc" | ".bash_profile" | ".bash_logout" | ".profile" | ".zshrc" | ".zprofile"
            | "pkgbuild" => Some(L::Bash),
            "gemfile" | "rakefile" | "podfile" | "vagrantfile" => Some(L::Ruby),
            ".editorconfig" | ".gitconfig" | ".gitmodules" | ".npmrc" => Some(L::Ini),
            ".babelrc" | ".eslintrc" | ".prettierrc" => Some(L::Json),
            _ => None,
        };
        if let Some(l) = by_name {
            return l;
        }
        match file.rsplit_once('.') {
            Some((_, ext)) => Self::from_extension(ext),
            None => L::None,
        }
    }

    /// The language of a file extension (without the dot, any case).
    fn from_extension(ext: &str) -> CodeLanguage {
        use CodeLanguage as L;
        match ext.to_ascii_lowercase().as_str() {
            "rs" => L::Rust,
            "rfm" | "lfm" | "dfm" | "fmx" => L::Rfm,
            "sh" | "bash" | "zsh" | "ksh" | "ebuild" => L::Bash,
            "bat" | "cmd" => L::Batch,
            "c" | "h" => L::C,
            "cpp" | "cc" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "h++" | "ipp" | "inl" | "tpp"
            | "ino" => L::Cpp,
            "cs" | "csx" => L::CSharp,
            "cmake" => L::CMake,
            "css" | "scss" | "less" => L::Css,
            "dart" => L::Dart,
            "diff" | "patch" | "rej" => L::Diff,
            "ex" | "exs" => L::Elixir,
            "go" => L::Go,
            "hs" => L::Haskell,
            "html" | "htm" | "xhtml" | "shtml" => L::Html,
            "ini" | "cfg" | "conf" | "properties" | "inf" | "desktop" => L::Ini,
            "java" => L::Java,
            "js" | "mjs" | "cjs" | "jsx" => L::JavaScript,
            "json" | "jsonc" | "json5" | "geojson" | "webmanifest" | "code-workspace" => L::Json,
            "lua" => L::Lua,
            "mk" | "mak" | "make" => L::Makefile,
            "md" | "markdown" | "mdown" | "mkd" | "mkdn" => L::Markdown,
            "nim" | "nims" | "nimble" => L::Nim,
            "pas" | "pp" | "dpr" | "dpk" | "lpr" => L::Pascal,
            "php" | "phtml" | "php3" | "php4" | "php5" | "phps" => L::Php,
            "ps1" | "psm1" | "psd1" => L::PowerShell,
            "proto" => L::Protobuf,
            "py" | "pyw" | "pyi" => L::Python,
            "r" => L::R,
            "rb" | "rake" | "gemspec" | "ru" => L::Ruby,
            "scala" | "sc" | "sbt" => L::Scala,
            "sql" => L::Sql,
            "swift" => L::Swift,
            "toml" => L::Toml,
            "ts" | "mts" | "cts" => L::TypeScript,
            "tsx" => L::Tsx,
            "xml" | "xsd" | "xsl" | "xslt" | "svg" | "plist" | "csproj" | "vbproj" | "fsproj"
            | "vcxproj" | "props" | "targets" | "resx" | "xaml" | "lpi" | "lpk" | "lps"
            | "dproj" | "groupproj" | "manifest" | "nuspec" | "rss" | "atom" | "wsdl" => L::Xml,
            "yaml" | "yml" => L::Yaml,
            "zig" | "zon" => L::Zig,
            "ml" | "mll" | "mly" => L::OCaml,
            "mli" => L::OCamlInterface,
            _ => L::None,
        }
    }

    /// The language of a Markdown code fence or injection name ("python",
    /// "js", "c++", ...): a language name or a file extension.
    pub fn from_tag(tag: &str) -> CodeLanguage {
        use CodeLanguage as L;
        let tag = tag.trim().to_ascii_lowercase();
        let tag = tag
            .split(|c: char| c.is_whitespace() || c == ',' || c == '{')
            .next()
            .unwrap_or("");
        match tag {
            "rust" => L::Rust,
            "shell" | "shellscript" | "console" | "sh-session" => L::Bash,
            "batchfile" | "dos" => L::Batch,
            "csharp" | "c#" => L::CSharp,
            "elixir" => L::Elixir,
            "golang" => L::Go,
            "haskell" => L::Haskell,
            "ocaml" => L::OCaml,
            "java" => L::Java,
            "javascript" | "node" => L::JavaScript,
            "markdown" => L::Markdown,
            "delphi" | "pascal" | "objectpascal" | "freepascal" => L::Pascal,
            "powershell" | "pwsh" | "posh" => L::PowerShell,
            "protobuf" => L::Protobuf,
            "python" | "python3" | "py3" => L::Python,
            "ruby" => L::Ruby,
            "postgres" | "postgresql" | "mysql" | "sqlite" | "tsql" => L::Sql,
            "typescript" => L::TypeScript,
            "docker" => L::None,
            "makefile" => L::Makefile,
            "lazarus" | "rfm" | "lfm" => L::Rfm,
            other => Self::from_extension(other),
        }
    }
}

/// The definition for an injection's language name (Markdown's inline
/// grammar included).
pub(crate) fn def_for_injection(name: &str) -> Option<&'static LanguageDef> {
    if name.eq_ignore_ascii_case("markdown_inline") {
        #[cfg(feature = "code-editor-markdown")]
        return Some(&MARKDOWN_INLINE);
        #[cfg(not(feature = "code-editor-markdown"))]
        return None;
    }
    CodeLanguage::from_tag(name).def()
}

#[cfg(test)]
pub(crate) fn all_defs() -> Vec<&'static LanguageDef> {
    use crate::types::EnumValue;
    let mut v: Vec<&'static LanguageDef> =
        CodeLanguage::ALL.iter().filter_map(|l| l.def()).collect();
    #[cfg(feature = "code-editor-markdown")]
    v.push(&MARKDOWN_INLINE);
    v
}
