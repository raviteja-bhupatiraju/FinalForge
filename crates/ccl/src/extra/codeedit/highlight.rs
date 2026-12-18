//! Syntax highlighting: [`TokenKind`], the line-based [`Highlighter`]
//! trait with the `.rfm` highlighter, and every other language through
//! tree-sitter (the grammar table is in `languages.rs`).
//!
//! A document is parsed once and re-parsed incrementally after every change
//! (the tree is edited with `Tree::edit`).  Painting runs the language's
//! highlights query only over the byte range of the visible lines, so the
//! cost of a repaint does not grow with the file; nested nodes paint over
//! their parents.  Injected languages (scripts and styles in HTML, inline
//! Markdown, fenced code) are parsed per region on demand, cached until the
//! next edit, and painted over their host.
//!
//! Rust's query is `tree_sitter_rust::HIGHLIGHTS_QUERY` with a few CCL
//! patterns in front (control-flow keywords, numbers, lifetimes, modules,
//! doc comments, ...) and a catch-all `(identifier) @variable` behind; for
//! one node the earliest pattern wins.

use std::cell::{Cell, RefCell};
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use ropey::Rope;
use tree_sitter::{
    InputEdit, Node, ParseOptions, ParseState, Parser, QueryCursor, StreamingIterator, Tree,
};

use super::buffer::{line_len, line_string};
use super::languages::{LanguageDef, def_for_injection};
use super::{CodeDoc, CodeLanguage, OcamlHighlighter};

/// What a piece of a line is, for coloring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Text,
    Keyword,
    /// A type name (a class name `Button` in a form file).
    Type,
    /// A property name (`Caption`, `Font.Style`).
    Property,
    String,
    Number,
    /// An identifier used as a value (`alClient`, `True`).
    Value,
    Symbol,
    Comment,
    /// Binary data (`{ 0A1B... }`).
    Data,
    /// `if`, `match`, `return`, `loop`, ...
    ControlKeyword,
    Function,
    Method,
    Macro,
    Lifetime,
    Attribute,
    Namespace,
    Variable,
    Parameter,
    Field,
    EnumMember,
    TypeParameter,
    /// A trait.
    Interface,
    Struct,
    Enum,
    Constant,
    Operator,
    Punctuation,
    DocComment,
    /// `self`, `Self`.
    SelfKeyword,
    /// An escape sequence in a string (`\n`).
    Escape,
    /// A loop label.
    Label,
    /// `i32`, `str`, `bool`, ...
    BuiltinType,
    /// A markup tag name (`div`, `Button` in XML).
    Tag,
    /// A markup attribute name (and a CSS property name).
    TagAttribute,
    /// A Markdown heading.
    Heading,
    /// A link or URL in markup.
    Link,
    /// Emphasized (italic) markup text.
    Emphasis,
    /// Strong (bold) markup text.
    Strong,
    /// An added line in a diff.
    Inserted,
    /// A removed line in a diff.
    Deleted,
}

impl TokenKind {
    /// Every kind, in declaration order (`kind as usize` indexes it).
    pub const ALL: [TokenKind; 41] = [
        TokenKind::Text,
        TokenKind::Keyword,
        TokenKind::Type,
        TokenKind::Property,
        TokenKind::String,
        TokenKind::Number,
        TokenKind::Value,
        TokenKind::Symbol,
        TokenKind::Comment,
        TokenKind::Data,
        TokenKind::ControlKeyword,
        TokenKind::Function,
        TokenKind::Method,
        TokenKind::Macro,
        TokenKind::Lifetime,
        TokenKind::Attribute,
        TokenKind::Namespace,
        TokenKind::Variable,
        TokenKind::Parameter,
        TokenKind::Field,
        TokenKind::EnumMember,
        TokenKind::TypeParameter,
        TokenKind::Interface,
        TokenKind::Struct,
        TokenKind::Enum,
        TokenKind::Constant,
        TokenKind::Operator,
        TokenKind::Punctuation,
        TokenKind::DocComment,
        TokenKind::SelfKeyword,
        TokenKind::Escape,
        TokenKind::Label,
        TokenKind::BuiltinType,
        TokenKind::Tag,
        TokenKind::TagAttribute,
        TokenKind::Heading,
        TokenKind::Link,
        TokenKind::Emphasis,
        TokenKind::Strong,
        TokenKind::Inserted,
        TokenKind::Deleted,
    ];
    /// The number of kinds.
    pub const COUNT: usize = 41;

    /// Whether the kind is a comment (no completion is requested in one).
    pub fn is_comment(self) -> bool {
        matches!(self, TokenKind::Comment | TokenKind::DocComment)
    }
}

/// A run of characters `start..end` (character indices) of one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

/// Splits lines into tokens.  `state` comes from the end of the previous
/// line (0 at the start of the text); the returned state goes to the next.
pub trait Highlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32);
}

/// `.rfm` form files: `object Name: TClass ... end`, `Prop = value`,
/// strings (`'...'`, `#13`), numbers, sets, lists, and binary `{...}` data
/// (state 1 while inside it).
#[derive(Clone, Copy, Debug, Default)]
pub struct RfmHighlighter;

impl Highlighter for RfmHighlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        let mut state = state;
        let push = |out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind| {
            if end > start {
                out.push(Token { start, end, kind });
            }
        };
        if state == 1 {
            // Inside binary data until `}`.
            let end = chars.iter().position(|c| *c == '}').map(|p| p + 1);
            match end {
                Some(e) => {
                    push(&mut out, 0, e, TokenKind::Data);
                    i = e;
                    state = 0;
                }
                None => {
                    push(&mut out, 0, chars.len(), TokenKind::Data);
                    return (out, 1);
                }
            }
        }
        // The first word decides what the line is.
        let mut expect_property = true;
        let mut after_colon = false;
        while i < chars.len() {
            let c = chars[i];
            let start = i;
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '\'' || c == '#' {
                // A string: quoted parts and #nn character codes, joined.
                while i < chars.len() && (chars[i] == '\'' || chars[i] == '#') {
                    if chars[i] == '#' {
                        i += 1;
                        while i < chars.len()
                            && (chars[i].is_ascii_alphanumeric() || chars[i] == '$')
                        {
                            i += 1;
                        }
                    } else {
                        i += 1;
                        while i < chars.len() {
                            if chars[i] == '\'' {
                                if chars.get(i + 1) == Some(&'\'') {
                                    i += 2;
                                    continue;
                                }
                                i += 1;
                                break;
                            }
                            i += 1;
                        }
                    }
                }
                push(&mut out, start, i, TokenKind::String);
                expect_property = false;
                continue;
            }
            if c == '{' {
                match chars[i..].iter().position(|c| *c == '}') {
                    Some(p) => {
                        i += p + 1;
                        push(&mut out, start, i, TokenKind::Data);
                    }
                    None => {
                        push(&mut out, start, chars.len(), TokenKind::Data);
                        return (out, 1);
                    }
                }
                continue;
            }
            if c == '/' && chars.get(i + 1) == Some(&'/') {
                push(&mut out, start, chars.len(), TokenKind::Comment);
                break;
            }
            if c.is_ascii_digit()
                || ((c == '-' || c == '+' || c == '$')
                    && chars.get(i + 1).is_some_and(|d| d.is_ascii_hexdigit()))
            {
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_hexdigit()
                        || chars[i] == '.'
                        || chars[i] == 'e'
                        || chars[i] == 'E')
                {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Number);
                expect_property = false;
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                while i < chars.len()
                    && (chars[i].is_alphanumeric()
                        || chars[i] == '_'
                        || (chars[i] == '.' && expect_property))
                {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let lower = word.to_ascii_lowercase();
                let kind = if expect_property
                    && matches!(
                        lower.as_str(),
                        "object" | "inherited" | "inline" | "end" | "item"
                    ) {
                    TokenKind::Keyword
                } else if after_colon {
                    TokenKind::Type
                } else if expect_property
                    && chars[i..].iter().find(|c| !c.is_whitespace()) == Some(&'=')
                {
                    TokenKind::Property
                } else if expect_property
                    && out.first().is_some_and(|t| t.kind == TokenKind::Keyword)
                {
                    // The component name after `object`.
                    TokenKind::Text
                } else {
                    TokenKind::Value
                };
                if kind == TokenKind::Keyword && lower != "end" && lower != "item" {
                    // `object Name: TClass`: the name, then the class.
                    expect_property = true;
                } else if kind != TokenKind::Text {
                    expect_property = false;
                }
                after_colon = false;
                push(&mut out, start, i, kind);
                continue;
            }
            if c == ':' {
                after_colon = true;
            }
            i += 1;
            push(&mut out, start, i, TokenKind::Symbol);
            if c == '=' {
                expect_property = false;
            }
        }
        (out, state)
    }
}

/// Compresses per-character kinds into runs (whitespace joins its
/// neighbors' plain text).
pub(crate) fn kinds_to_tokens(kinds: &[TokenKind]) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for (i, k) in kinds.iter().enumerate() {
        match out.last_mut() {
            Some(t) if t.kind == *k && t.end == i => t.end = i + 1,
            _ => out.push(Token {
                start: i,
                end: i + 1,
                kind: *k,
            }),
        }
    }
    out
}

/// Expands tokens to per-character kinds (`len` characters).
pub(crate) fn tokens_to_kinds(tokens: &[Token], len: usize) -> Vec<TokenKind> {
    let mut out = vec![TokenKind::Text; len];
    for t in tokens {
        for k in out.iter_mut().take(t.end.min(len)).skip(t.start) {
            *k = t.kind;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Rust
// ---------------------------------------------------------------------------

/// Patterns placed before the stock Rust query: they win for the same
/// node.
pub(crate) const RUST_PREFIX: &str = r#"
(line_comment (doc_comment)) @comment.documentation
(block_comment (doc_comment)) @comment.documentation
["if" "else" "match" "loop" "while" "for" "in" "break" "continue" "return" "yield" "await"] @keyword.control
(integer_literal) @number
(float_literal) @number
(boolean_literal) @keyword
(lifetime "'" @lifetime)
(lifetime (identifier) @lifetime)
(label (identifier) @label)
(mod_item name: (identifier) @namespace)
(extern_crate_declaration name: (identifier) @namespace)
((scoped_identifier path: (identifier) @namespace) (#match? @namespace "^[a-z_]"))
((scoped_identifier path: (scoped_identifier name: (identifier) @namespace)) (#match? @namespace "^[a-z_]"))
((scoped_type_identifier path: (identifier) @namespace) (#match? @namespace "^[a-z_]"))
((scoped_type_identifier path: (scoped_identifier name: (identifier) @namespace)) (#match? @namespace "^[a-z_]"))
((scoped_use_list path: (identifier) @namespace) (#match? @namespace "^[a-z_]"))
((use_declaration argument: (identifier) @namespace) (#match? @namespace "^[a-z_]"))
(macro_definition name: (identifier) @function.macro)
(attribute (identifier) @attribute)
(attribute (scoped_identifier name: (identifier) @attribute))
(enum_variant name: (identifier) @enum_member)
(type_parameter name: (type_identifier) @type.parameter)
(const_item name: (identifier) @constant)
(static_item name: (identifier) @constant)
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(shorthand_field_identifier) @property
(metavariable) @variable.parameter
(function_item name: (identifier) @function)
(call_expression function: (field_expression field: (field_identifier) @function.method))
(generic_function function: (field_expression field: (field_identifier) @function.method))
(call_expression function: (identifier) @function)
(call_expression function: (scoped_identifier name: (identifier) @function))
["+" "-" "/" "%" "=" "==" "!=" "<=" ">=" "&&" "||" "+=" "-=" "*=" "/=" "%=" "&=" "|=" "^=" "<<=" ">>=" "<<" ">>" "^" "|" "=>" "->" ".." "..=" "..." "?"] @operator
"#;

/// Patterns after the stock query: the fallback for plain identifiers.
pub(crate) const RUST_SUFFIX: &str = r"
(identifier) @variable
";

/// The token kind for a capture name of the Rust highlights query.
pub(crate) fn kind_for_capture(name: &str) -> Option<TokenKind> {
    Some(match name {
        "comment.documentation" => TokenKind::DocComment,
        "comment" => TokenKind::Comment,
        "keyword.control" => TokenKind::ControlKeyword,
        "keyword" => TokenKind::Keyword,
        "number" | "constant.builtin" => TokenKind::Number,
        "string" => TokenKind::String,
        "escape" => TokenKind::Escape,
        "type" => TokenKind::Type,
        "type.builtin" => TokenKind::BuiltinType,
        "type.parameter" => TokenKind::TypeParameter,
        "constructor" | "enum_member" => TokenKind::EnumMember,
        "constant" => TokenKind::Constant,
        "function" => TokenKind::Function,
        "function.method" => TokenKind::Method,
        "function.macro" => TokenKind::Macro,
        "property" => TokenKind::Field,
        "variable.parameter" => TokenKind::Parameter,
        "variable.builtin" => TokenKind::SelfKeyword,
        "variable" => TokenKind::Variable,
        "label" => TokenKind::Label,
        "lifetime" => TokenKind::Lifetime,
        "attribute" => TokenKind::Attribute,
        "operator" => TokenKind::Operator,
        "punctuation.bracket" | "punctuation.delimiter" => TokenKind::Punctuation,
        "namespace" => TokenKind::Namespace,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// tree-sitter documents
// ---------------------------------------------------------------------------

/// How deep injections nest (Markdown, its HTML blocks, their scripts).
const MAX_INJECTION_DEPTH: usize = 3;
/// Cached injection trees kept between repaints.
const MAX_CACHED_INJECTIONS: usize = 512;

/// An injected region's tree, parsed over `start..end` of the document.
struct InjectedTree {
    def: &'static LanguageDef,
    start: usize,
    end: usize,
    tree: Option<Tree>,
}

/// Documents bigger than this (bytes) are plain text: a parse of that much is seconds on the UI
/// thread, and a tree of it is hundreds of megabytes.
pub const MAX_PARSE_BYTES: usize = 4 * 1024 * 1024;

/// Past this many bytes a document whose lines average more than [`MAX_AVG_LINE_BYTES`] is a minified
/// bundle or a data dump on one line, which no query can color usefully: plain text.
pub const LONG_LINE_MIN_BYTES: usize = 256 * 1024;
pub const MAX_AVG_LINE_BYTES: usize = 1000;

/// How long a parse may take before the document falls back to plain text.  The first parse of a
/// document is allowed more than the re-parse after an edit, which reuses the old tree and is
/// normally a millisecond.
pub const FULL_PARSE_BUDGET: Duration = Duration::from_millis(1000);
pub const REPARSE_BUDGET: Duration = Duration::from_millis(250);

/// Whether a document of this size and shape is parsed at all.
pub(crate) fn parse_allowed(rope: &Rope) -> bool {
    let bytes = rope.len_bytes();
    bytes <= MAX_PARSE_BYTES
        && (bytes <= LONG_LINE_MIN_BYTES || bytes / rope.len_lines().max(1) <= MAX_AVG_LINE_BYTES)
}

/// A document's parser and current tree, for one tree-sitter language.
pub(crate) struct Syntax {
    def: &'static LanguageDef,
    parser: Parser,
    /// The document is too big (or a parse too slow) to color: plain text until its text is replaced.
    plain: bool,
    tree: Option<Tree>,
    /// The tree was edited and needs a re-parse.
    stale: bool,
    /// Trees of injected regions (those an edit cannot have changed survive it).
    injected: RefCell<Vec<InjectedTree>>,
    /// Slow injected parses so far: after two, big regions stay plain (EDITOR-10).
    slow_injections: Cell<u32>,
    /// Bumped whenever the tree or the injected trees change (the colors then differ).
    rev: u64,
    /// Parses that ran out of time since the last good one (EDITOR-14).
    failed_parses: u8,
    /// When a document without a tree may try a full parse again.
    retry_after: Option<Instant>,
    /// Test hook: the next parse reports a timeout.
    #[cfg(test)]
    pub fail_next_parse: Cell<bool>,
}

/// After this many timed-out parses in a row the document stays plain.
const MAX_FAILED_PARSES: u8 = 3;
/// Injected regions bigger than this are skipped once two injected parses were slow.
const SLOW_INJECTION_BYTES: usize = 64 * 1024;

#[cfg(test)]
thread_local! {
    /// Injected-region parses made on this thread (tests).
    pub static INJECTION_PARSES: Cell<usize> = const { Cell::new(0) };
    /// `Syntax::line_kinds` calls made on this thread (tests).
    pub static LINE_KINDS_CALLS: Cell<usize> = const { Cell::new(0) };
}

impl std::fmt::Debug for Syntax {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Syntax")
            .field("language", &self.def.name)
            .field("parsed", &self.tree.is_some())
            .finish()
    }
}

/// Parses `rope` (the parser's included ranges of it), reusing `old`; `None` when `budget` runs out first.
fn parse_rope(
    parser: &mut Parser,
    rope: &Rope,
    old: Option<&Tree>,
    budget: Duration,
) -> Option<Tree> {
    let mut read = |byte: usize, _: tree_sitter::Point| -> &[u8] {
        if byte >= rope.len_bytes() {
            return &[];
        }
        let (chunk, start, _, _) = rope.chunk_at_byte(byte);
        &chunk.as_bytes()[byte - start..]
    };
    let start = Instant::now();
    let mut progress = |_: &ParseState| {
        if start.elapsed() > budget {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let tree = parser.parse_with_options(
        &mut read,
        old,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    );
    if tree.is_none() {
        // A canceled parse leaves the parser mid-way.
        parser.reset();
    }
    tree
}

impl Syntax {
    pub fn new(def: &'static LanguageDef) -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&(def.language)())
            .expect("the grammar matches the tree-sitter version");
        Syntax {
            def,
            parser,
            plain: false,
            tree: None,
            stale: true,
            injected: RefCell::new(Vec::new()),
            slow_injections: Cell::new(0),
            rev: 0,
            failed_parses: 0,
            retry_after: None,
            #[cfg(test)]
            fail_next_parse: Cell::new(false),
        }
    }

    /// Changes whenever the colors this document gives may have changed.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Whether a grammar exists but the document is shown as plain text (too big, or its
    /// parses kept timing out).
    pub fn is_suspended(&self) -> bool {
        self.plain || self.tree.is_none()
    }

    /// A document that lost its tree to a slow parse may try again.
    pub fn retry_due(&self) -> bool {
        !self.plain && self.tree.is_none() && self.retry_after.is_some_and(|t| Instant::now() >= t)
    }

    /// A full parse of `rope` (the retry after a timed-out one).
    pub fn retry(&mut self, rope: &Rope) {
        self.tree = None;
        self.stale = true;
        self.retry_after = None;
        self.injected.get_mut().clear();
        self.reparse_within(rope, FULL_PARSE_BUDGET);
    }

    /// Makes a pending retry due now (tests).
    #[cfg(test)]
    pub fn make_retry_due(&mut self) {
        if self.retry_after.is_some() {
            self.retry_after = Some(Instant::now());
        }
    }

    /// Parses `rope` from scratch.
    pub fn parse_full(&mut self, rope: &Rope) {
        self.tree = None;
        self.stale = true;
        self.injected.get_mut().clear();
        self.slow_injections.set(0);
        self.failed_parses = 0;
        self.retry_after = None;
        self.plain = !parse_allowed(rope);
        self.reparse_within(rope, FULL_PARSE_BUDGET);
    }

    /// Whether the document is shown as plain text for its size (or a parse that took too long).
    #[cfg(test)]
    pub fn is_plain(&self) -> bool {
        self.plain
    }

    /// Records an edit in the old tree (before the re-parse).
    pub fn edit(&mut self, e: &InputEdit) {
        if let Some(t) = &mut self.tree {
            t.edit(e);
        }
        // A region that ends before the edit keeps its tree and byte offsets.
        self.injected.get_mut().retain(|t| t.end < e.start_byte);
        self.stale = true;
        self.rev += 1;
    }

    /// Re-parses after edits, reusing the old tree.
    pub fn reparse(&mut self, rope: &Rope) {
        if self.stale && !self.plain && !parse_allowed(rope) {
            // It grew past the limit by typing.
            self.plain = true;
        }
        if self.tree.is_none() && self.retry_after.is_some() && !self.plain {
            // A parse timed out: not again at every key, `retry` does it when idle.
            self.rev += 1;
            return;
        }
        self.reparse_within(rope, REPARSE_BUDGET);
    }

    fn reparse_within(&mut self, rope: &Rope, budget: Duration) {
        if !self.stale {
            return;
        }
        if self.plain {
            self.tree = None;
        } else {
            #[cfg(test)]
            let forced = self.fail_next_parse.replace(false);
            #[cfg(not(test))]
            let forced = false;
            self.tree = if forced {
                None
            } else {
                parse_rope(&mut self.parser, rope, self.tree.as_ref(), budget)
            };
            if self.tree.is_some() {
                self.failed_parses = 0;
                self.retry_after = None;
            } else {
                // Too slow: plain for now, a retry when idle; plain for good after a few.
                self.failed_parses = self.failed_parses.saturating_add(1);
                if self.failed_parses >= MAX_FAILED_PARSES {
                    self.plain = true;
                    self.retry_after = None;
                } else {
                    self.retry_after =
                        Some(Instant::now() + Duration::from_secs(2 * self.failed_parses as u64));
                }
            }
        }
        self.stale = false;
        self.rev += 1;
    }

    pub fn tree(&self) -> Option<&Tree> {
        if self.stale { None } else { self.tree.as_ref() }
    }

    /// The per-character kinds of lines `first..=last` (injected languages
    /// painted over their host).
    pub fn line_kinds(
        &self,
        rope: &Rope,
        first: usize,
        last: usize,
        cursor: &mut QueryCursor,
    ) -> Vec<Vec<TokenKind>> {
        #[cfg(test)]
        LINE_KINDS_CALLS.with(|c| c.set(c.get() + 1));
        let Some(tree) = self.tree() else {
            return Vec::new();
        };
        let Some(mut lines) = VisibleLines::new(rope, first, last) else {
            return Vec::new();
        };
        let mut cache = self.injected.borrow_mut();
        paint_tree(
            self.def,
            tree,
            rope,
            &mut lines,
            cursor,
            &mut cache,
            &self.slow_injections,
            0,
        );
        if cache.len() > MAX_CACHED_INJECTIONS {
            cache.clear();
        }
        lines.kinds
    }

    /// Default folding ranges `(first line, last hidden line)`.
    pub fn fold_ranges(&self, rope: &Rope) -> Vec<(usize, usize)> {
        match self.tree() {
            Some(tree) if self.def.is_rust() => rust_fold_ranges(tree, rope),
            Some(tree) => generic_fold_ranges(self.def, tree, rope),
            None => Vec::new(),
        }
    }

    /// Whether `byte` is inside a string, character literal or comment.
    pub fn in_string_or_comment(&self, rope: &Rope, byte: usize) -> bool {
        match self.tree() {
            Some(tree) if self.def.is_rust() => rust_in_string_or_comment(tree, byte),
            Some(tree) => generic_in_string_or_comment(tree, rope, byte),
            None => false,
        }
    }
}

/// Underlined (mutable) column ranges of a line.
pub(super) type Underlines = Vec<(usize, usize)>;

impl CodeDoc {
    /// The token kind of every character of `line` (semantic tokens
    /// applied); empty past the last line.
    pub fn token_kinds(&self, line: usize) -> Vec<TokenKind> {
        if line >= self.line_count() {
            return Vec::new();
        }
        let (mut kinds, _) = self.line_kinds(line, line);
        kinds.pop().unwrap_or_default()
    }

    /// Per-character token kinds of lines `first..=last`, semantic tokens
    /// applied; plus the underlined (mutable) spans per line.
    pub(super) fn line_kinds(
        &self,
        first: usize,
        last: usize,
    ) -> (Vec<Vec<TokenKind>>, Vec<Underlines>) {
        let n = self.line_count();
        let last = last.min(n.saturating_sub(1));
        let mut kinds: Vec<Vec<TokenKind>> = if let Some(h) = &self.custom_highlighter {
            self.line_state_kinds(h.as_ref(), first, last)
        } else if let Some(s) = self.syntax.as_ref().filter(|s| s.tree().is_some()) {
            s.line_kinds(&self.rope, first, last, &mut self.query_cursor.borrow_mut())
        } else if self.language == CodeLanguage::Rfm {
            self.line_state_kinds(&RfmHighlighter, first, last)
        } else if matches!(
            self.language,
            CodeLanguage::OCaml | CodeLanguage::OCamlInterface
        ) {
            // No tree-sitter grammar built in (`code-editor-ocaml`): the line-based lexer.
            self.line_state_kinds(&OcamlHighlighter, first, last)
        } else {
            (first..=last)
                .map(|l| vec![TokenKind::Text; line_len(&self.rope, l)])
                .collect()
        };
        let mut under: Vec<Underlines> = vec![Vec::new(); kinds.len()];
        let lo = self.semantic.partition_point(|t| t.line < first);
        for t in &self.semantic[lo..] {
            if t.line > last {
                break;
            }
            let k = &mut kinds[t.line - first];
            let end = (t.start + t.len).min(k.len());
            for x in k.iter_mut().take(end).skip(t.start) {
                *x = t.kind;
            }
            if t.underline {
                under[t.line - first].push((t.start, end));
            }
        }
        (kinds, under)
    }

    /// Runs a line-state highlighter from the nearest line at or above
    /// `first` whose start state is cached, caching the states it passes.
    fn line_state_kinds(
        &self,
        h: &dyn Highlighter,
        first: usize,
        last: usize,
    ) -> Vec<Vec<TokenKind>> {
        let mut states = self.hl_states.borrow_mut();
        if states.is_empty() {
            states.push(0);
        }
        let mut l = first.min(states.len() - 1);
        let mut state = states[l];
        let mut out = Vec::with_capacity(last + 1 - first);
        while l <= last {
            let text = line_string(&self.rope, l);
            let (t, s) = h.highlight_line(&text, state);
            state = s;
            if l >= first {
                out.push(tokens_to_kinds(&t, text.chars().count()));
            }
            l += 1;
            if l == states.len() {
                states.push(state);
            }
        }
        out
    }
}

/// Lines `first..=last` being painted: their text and per-character kinds.
struct VisibleLines {
    first: usize,
    last: usize,
    lines: Vec<String>,
    ascii: Vec<bool>,
    kinds: Vec<Vec<TokenKind>>,
    start_byte: usize,
    end_byte: usize,
}

impl VisibleLines {
    fn new(rope: &Rope, first: usize, last: usize) -> Option<Self> {
        let n_lines = rope.len_lines();
        if n_lines == 0 || first >= n_lines {
            return None;
        }
        let last = last.min(n_lines - 1);
        let lines: Vec<String> = (first..=last).map(|l| line_string(rope, l)).collect();
        let ascii = lines.iter().map(|l| l.is_ascii()).collect();
        let kinds = lines
            .iter()
            .map(|l| vec![TokenKind::Text; l.chars().count()])
            .collect();
        let start_byte = rope.line_to_byte(first);
        let end_byte = if last + 1 < n_lines {
            rope.line_to_byte(last + 1)
        } else {
            rope.len_bytes()
        };
        Some(VisibleLines {
            first,
            last,
            lines,
            ascii,
            kinds,
            start_byte,
            end_byte,
        })
    }

    /// Paints `kind` from `sp` to `ep` (tree positions).
    fn paint(&mut self, kind: TokenKind, sp: tree_sitter::Point, ep: tree_sitter::Point) {
        let r0 = sp.row.max(self.first);
        let r1 = ep.row.min(self.last);
        if r0 > r1 {
            return;
        }
        for row in r0..=r1 {
            let r = row - self.first;
            let len = self.kinds[r].len();
            let a = if row == sp.row {
                byte_col_to_char(&self.lines[r], self.ascii[r], sp.column)
            } else {
                0
            };
            let b = if row == ep.row {
                byte_col_to_char(&self.lines[r], self.ascii[r], ep.column)
            } else {
                len
            };
            for k in self.kinds[r].iter_mut().take(b.min(len)).skip(a) {
                *k = kind;
            }
        }
    }
}

type Span = (
    usize,
    usize,
    usize,
    TokenKind,
    tree_sitter::Point,
    tree_sitter::Point,
);

/// Paints `tree` (of language `def`) over `lines`, then its injections.
#[allow(clippy::too_many_arguments)]
fn paint_tree(
    def: &'static LanguageDef,
    tree: &Tree,
    rope: &Rope,
    lines: &mut VisibleLines,
    cursor: &mut QueryCursor,
    cache: &mut Vec<InjectedTree>,
    slow: &Cell<u32>,
    depth: usize,
) {
    let range = lines.start_byte..lines.end_byte;
    let text = |n: Node| rope.byte_slice(n.byte_range()).chunks().map(str::as_bytes);
    if let Some(q) = def.highlight_query() {
        cursor.set_byte_range(range.clone());
        let mut spans: Vec<Span> = Vec::new();
        {
            let mut caps = cursor.captures(&q.query, tree.root_node(), text);
            while let Some((m, i)) = caps.next() {
                let c = m.captures()[*i];
                if let Some(mut kind) = q.kinds[c.index as usize] {
                    let n = c.node;
                    if kind == TokenKind::Keyword && def.control_words && is_control_word(rope, n) {
                        kind = TokenKind::ControlKeyword;
                    }
                    spans.push((
                        n.start_byte(),
                        n.end_byte(),
                        m.pattern_index,
                        kind,
                        n.start_position(),
                        n.end_position(),
                    ));
                }
            }
        }
        // Outer nodes first, inner ones paint over them; for one node the
        // winning pattern paints last.
        if def.last_wins {
            spans.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        } else {
            spans.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
        }
        for (_, _, _, kind, sp, ep) in spans {
            lines.paint(kind, sp, ep);
        }
    }
    if depth >= MAX_INJECTION_DEPTH {
        return;
    }
    let Some(iq) = def.injection_query() else {
        return;
    };
    let Some(content_ix) = iq.capture_index_for_name("injection.content") else {
        return;
    };
    let lang_ix = iq.capture_index_for_name("injection.language");
    let mut found: Vec<(&'static LanguageDef, Node)> = Vec::new();
    {
        let mut c = QueryCursor::new();
        c.set_byte_range(range);
        let mut matches = c.matches(iq, tree.root_node(), text);
        while let Some(m) = matches.next() {
            let name: Option<String> = m
                .captures()
                .iter()
                .find(|c| Some(c.index) == lang_ix)
                .map(|c| String::from(rope.byte_slice(c.node.byte_range())))
                .or_else(|| {
                    iq.property_settings(m.pattern_index)
                        .iter()
                        .find(|p| &*p.key == "injection.language")
                        .and_then(|p| p.value.as_deref().map(str::to_string))
                });
            let Some(idef) = name.as_deref().and_then(def_for_injection) else {
                continue;
            };
            for c in m.captures().iter().filter(|c| c.index == content_ix) {
                found.push((idef, c.node));
            }
        }
    }
    for (idef, node) in found {
        let (start, end) = (node.start_byte(), node.end_byte());
        let same = |t: &InjectedTree| std::ptr::eq(t.def, idef) && t.start == start && t.end == end;
        if !cache.iter().any(same) {
            let bytes = end - start;
            let rows = node.end_position().row - node.start_position().row + 1;
            // A huge region, or a data dump on few lines, is left plain; so is a big one once
            // parses of regions were slow (EDITOR-10).
            let skip = bytes > MAX_PARSE_BYTES
                || (bytes > LONG_LINE_MIN_BYTES && bytes / rows > MAX_AVG_LINE_BYTES)
                || (slow.get() >= 2 && bytes > SLOW_INJECTION_BYTES);
            #[cfg(test)]
            if !skip {
                INJECTION_PARSES.with(|c| c.set(c.get() + 1));
            }
            let tree = if skip {
                None
            } else {
                let mut parser = Parser::new();
                let tree = parser.set_language(&(idef.language)()).ok().and_then(|_| {
                    parser.set_included_ranges(&[node.range()]).ok()?;
                    parse_rope(&mut parser, rope, None, REPARSE_BUDGET)
                });
                if tree.is_none() {
                    slow.set(slow.get() + 1);
                }
                tree
            };
            cache.push(InjectedTree {
                def: idef,
                start,
                end,
                tree,
            });
        }
        // Take the tree out while painting (nested injections use the cache).
        let Some(t) = cache
            .iter_mut()
            .find(|t| same(t))
            .and_then(|e| e.tree.take())
        else {
            continue;
        };
        paint_tree(idef, &t, rope, lines, cursor, cache, slow, depth + 1);
        if let Some(e) = cache.iter_mut().find(|t| same(t)) {
            e.tree = Some(t);
        }
    }
}

/// Keywords VS Code colors as control flow (`keyword.control`); most
/// grammars capture them as plain `@keyword`.
const CONTROL_WORDS: &[&str] = &[
    "if", "else", "elif", "elsif", "elseif", "unless", "then", "fi", "for", "foreach", "while",
    "until", "do", "done", "loop", "break", "continue", "return", "yield", "await", "import",
    "from", "export", "include", "require", "try", "catch", "except", "finally", "raise", "throw",
    "switch", "case", "esac", "default", "goto", "match", "when", "with",
];

/// Whether keyword node `n` is a control-flow word.
fn is_control_word(rope: &Rope, n: Node) -> bool {
    let len = n.end_byte() - n.start_byte();
    if !(2..=8).contains(&len) {
        return false;
    }
    let word = String::from(rope.byte_slice(n.byte_range()));
    let word = word.strip_prefix('#').unwrap_or(&word).to_ascii_lowercase();
    CONTROL_WORDS.contains(&word.as_str())
}

/// Converts a byte column of `line` to a character column.
fn byte_col_to_char(line: &str, ascii: bool, byte_col: usize) -> usize {
    if ascii {
        return byte_col.min(line.len());
    }
    let b = byte_col.min(line.len());
    let mut b = b;
    while b > 0 && !line.is_char_boundary(b) {
        b -= 1;
    }
    line[..b].chars().count()
}

/// Highlights a standalone piece of code (a code block in hover text).
pub(crate) fn snippet_kinds(def: &'static LanguageDef, code: &str) -> Vec<Vec<TokenKind>> {
    let rope = Rope::from_str(code);
    let mut s = Syntax::new(def);
    s.parse_full(&rope);
    let mut cursor = QueryCursor::new();
    s.line_kinds(&rope, 0, rope.len_lines().saturating_sub(1), &mut cursor)
}

/// Node kinds that make a default fold range.
const FOLD_KINDS: &[&str] = &[
    "block",
    "declaration_list",
    "field_declaration_list",
    "ordered_field_declaration_list",
    "enum_variant_list",
    "match_block",
    "use_list",
    "arguments",
    "parameters",
    "token_tree",
    "field_initializer_list",
    "array_expression",
    "block_comment",
    "type_arguments",
    "where_clause",
];

/// Default folding ranges `(first line, last hidden line)` from the tree:
/// multi-line blocks, lists and comments.  A range ends before the line of
/// its closing bracket when that bracket starts its line.
pub(crate) fn rust_fold_ranges(tree: &Tree, rope: &Rope) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    walk_multiline(tree, |node| {
        let (sr, er) = (node.start_position().row, node.end_position().row);
        if FOLD_KINDS.contains(&node.kind()) {
            let mut end = er;
            // The closing bracket opens its line: keep that line visible.
            let line = line_string(rope, er);
            let ec = node.end_position().column;
            if line
                .get(..ec.saturating_sub(1))
                .is_some_and(|s| s.trim().is_empty())
                && node.kind() != "block_comment"
            {
                end = er - 1;
            }
            if end > sr {
                out.push((sr, end));
            }
        }
    });
    out.sort_unstable();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// Calls `f` for every node spanning more than one line (in document
/// order, parents first).
fn walk_multiline(tree: &Tree, mut f: impl FnMut(Node)) {
    let mut cursor = tree.walk();
    let mut descend = true;
    loop {
        let node = cursor.node();
        let multi = node.end_position().row > node.start_position().row;
        if descend && multi {
            f(node);
        }
        if descend && multi && cursor.goto_first_child() {
            continue;
        }
        if cursor.goto_next_sibling() {
            descend = true;
            continue;
        }
        loop {
            if !cursor.goto_parent() {
                return;
            }
            if cursor.goto_next_sibling() {
                descend = true;
                break;
            }
        }
    }
}

/// Whether a node's last child closes it (`}`, `end`, `fi`, an end tag).
fn is_closer(n: Node) -> bool {
    let k = n.kind();
    if n.is_named() {
        return k.contains("end") || k.contains("close") || k == "ETag";
    }
    matches!(k, "}" | "]" | ")" | ">" | "/>")
        || (k.len() > 1 && k.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Folding ranges for grammars without hand-picked rules: bracketed and
/// `end`-closed constructs, multi-line comments, the language's fold kinds,
/// and indented bodies (folded from the line before them).
pub(crate) fn generic_fold_ranges(
    def: &LanguageDef,
    tree: &Tree,
    rope: &Rope,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    walk_multiline(tree, |node| {
        // Indented bodies may be one line long: their parent finds them.
        if !def.body_kinds.is_empty() {
            let mut c = node.walk();
            for child in node
                .named_children(&mut c)
                .filter(|c| def.body_kinds.contains(&c.kind()))
            {
                let start = match child.prev_sibling() {
                    Some(p)
                        if p.end_position().row < child.start_position().row
                            && !p.kind().contains("comment") =>
                    {
                        p.end_position().row
                    }
                    _ => child.start_position().row,
                };
                let end = last_row(child);
                if end > start {
                    out.push((start, end));
                }
            }
        }
        let kind = node.kind();
        if !node.is_named() || node.parent().is_none() || def.body_kinds.contains(&kind) {
            return;
        }
        let sr = node.start_position().row;
        let er = last_row(node);
        let n = node.child_count();
        let first = node.child(0);
        let last = n.checked_sub(1).and_then(|i| node.child(i));
        let bracketed =
            n >= 2 && first.is_some_and(|c| !c.is_named() && matches!(c.kind(), "{" | "[" | "("));
        let closed = last.is_some_and(|c| is_closer(c) && c.start_position().row == er && er > sr);
        let comment = kind.contains("comment");
        if !(bracketed || closed || comment || def.fold_kinds.contains(&kind)) {
            return;
        }
        let mut end = er;
        if let Some(c) = last.filter(|c| !comment && is_closer(*c) && c.start_position().row == er)
        {
            // The closer opens its line: keep that line visible.
            let line = line_string(rope, er);
            if line
                .get(..c.start_position().column)
                .is_some_and(|s| s.trim().is_empty())
            {
                end = er.saturating_sub(1);
            }
        }
        if end > sr {
            out.push((sr, end));
        }
    });
    out.sort_unstable();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// The last line of `node`'s text (a node ending at a line start ends on
/// the line before).
fn last_row(node: Node) -> usize {
    let e = node.end_position();
    if e.column == 0 && e.row > node.start_position().row {
        e.row - 1
    } else {
        e.row
    }
}

/// The byte offsets of the bracket at `byte` and its partner, when the
/// leaf at `byte` is a bracket token.
pub(crate) fn bracket_pair(tree: &Tree, byte: usize) -> Option<(usize, usize)> {
    let leaf = tree.root_node().descendant_for_byte_range(byte, byte + 1)?;
    if leaf.start_byte() != byte {
        return None;
    }
    let kind = leaf.kind();
    let (open, close) = match kind {
        "(" | ")" => ("(", ")"),
        "[" | "]" => ("[", "]"),
        "{" | "}" => ("{", "}"),
        _ => return None,
    };
    let parent = leaf.parent()?;
    let n = parent.child_count();
    let first = (0..n)
        .filter_map(|i| parent.child(i))
        .find(|c| c.kind() == open)?;
    let last = (0..n)
        .rev()
        .filter_map(|i| parent.child(i))
        .find(|c| c.kind() == close && !c.is_missing())?;
    if kind == open && first.start_byte() == byte {
        Some((byte, last.start_byte()))
    } else if kind == close && last.start_byte() == byte {
        Some((byte, first.start_byte()))
    } else {
        None
    }
}

/// The bracket tokens in bytes `a..b` with their nesting levels: a
/// node's brackets are at the level of the bracketed nodes around it.
pub(crate) fn bracket_levels(tree: &Tree, a: usize, b: usize) -> Vec<(usize, usize)> {
    fn is_bracket(k: &str) -> bool {
        matches!(k, "(" | ")" | "[" | "]" | "{" | "}")
    }
    let mut out = Vec::new();
    // (node, level) to visit; deep trees are walked without recursion.
    let mut stack = vec![(tree.root_node(), 0usize)];
    while let Some((node, level)) = stack.pop() {
        if node.end_byte() <= a || node.start_byte() >= b {
            continue;
        }
        let n = node.child_count();
        if n == 0 {
            continue;
        }
        let bracketed = (0..n)
            .filter_map(|i| node.child(i))
            .any(|c| !c.is_named() && matches!(c.kind(), "(" | "[" | "{"));
        for i in (0..n).rev() {
            let Some(c) = node.child(i) else { continue };
            if c.child_count() == 0 && !c.is_named() && is_bracket(c.kind()) {
                if !c.is_missing() && c.start_byte() >= a && c.start_byte() < b {
                    out.push((c.start_byte(), level));
                }
            } else {
                stack.push((c, level + bracketed as usize));
            }
        }
    }
    out
}

/// Whether `byte` is inside a Rust string, character literal or comment.
pub(crate) fn rust_in_string_or_comment(tree: &Tree, byte: usize) -> bool {
    // The character before the position decides (at the end of the text
    // the position itself has no node).
    let at = byte.saturating_sub(1);
    let Some(mut node) = tree.root_node().descendant_for_byte_range(at, at) else {
        return false;
    };
    loop {
        match node.kind() {
            "string_literal" | "raw_string_literal" | "char_literal" | "block_comment" => {
                return node.start_byte() < byte
                    && (byte < node.end_byte() || node.has_error() || node.is_missing());
            }
            "line_comment" => return node.start_byte() < byte && byte <= node.end_byte(),
            _ => {}
        }
        match node.parent() {
            Some(p) => node = p,
            None => return false,
        }
    }
}

/// [`rust_in_string_or_comment`] for any grammar, by node kind names: the
/// outermost enclosing string, character or comment node decides
/// (interpolated code inside a string is code).
pub(crate) fn generic_in_string_or_comment(tree: &Tree, rope: &Rope, byte: usize) -> bool {
    let at = byte.saturating_sub(1);
    let Some(mut node) = tree.root_node().descendant_for_byte_range(at, at) else {
        return false;
    };
    let mut found = None;
    loop {
        let k = node.kind();
        if k.contains("interpolation") || k.contains("substitution") {
            break;
        }
        if k.contains("string")
            || k.contains("comment")
            || k == "haddock"
            || (k == "pragma"
                && rope
                    .byte_slice(node.byte_range())
                    .chars()
                    .take(3)
                    .eq("{-#".chars()))
            || k.starts_with("char")
            || k.contains("heredoc")
        {
            found = Some(node);
        }
        match node.parent() {
            Some(p) => node = p,
            None => break,
        }
    }
    let Some(n) = found else { return false };
    if (n.kind().contains("comment") || n.kind() == "haddock")
        && n.end_position().row == n.start_position().row
    {
        // A line comment runs to the end of its line, the caret there
        // included; a block comment ends at its closer.
        let text =
            String::from(rope.byte_slice(n.start_byte()..n.end_byte().min(rope.len_bytes())));
        let t = text.trim_end();
        if !["*/", "-->", "-}", "]]", "*)", "}", "#>"]
            .iter()
            .any(|c| t.ends_with(c))
        {
            return n.start_byte() < byte && byte <= n.end_byte();
        }
    }
    n.start_byte() < byte && (byte < n.end_byte() || n.has_error() || n.is_missing())
}

/// Maps an LSP semantic token type (and its modifiers) to a [`TokenKind`],
/// covering the standard types and rust-analyzer's extensions.  `None`:
/// keep the lexical color (`unresolvedReference`, `generic`, ...).
pub fn token_kind_for_semantic(token_type: &str, modifiers: &[String]) -> Option<TokenKind> {
    let has = |m: &str| modifiers.iter().any(|x| x == m);
    Some(match token_type {
        "keyword" if has("controlFlow") => TokenKind::ControlKeyword,
        "keyword" | "modifier" | "boolean" => TokenKind::Keyword,
        "selfKeyword" | "selfTypeKeyword" => TokenKind::SelfKeyword,
        "comment" if has("documentation") => TokenKind::DocComment,
        "comment" => TokenKind::Comment,
        "string" | "character" | "regexp" => TokenKind::String,
        "escapeSequence" | "formatSpecifier" | "invalidEscapeSequence" => TokenKind::Escape,
        "number" => TokenKind::Number,
        "method" | "event" => TokenKind::Method,
        "function" if has("associated") && !has("static") => TokenKind::Method,
        "function" => TokenKind::Function,
        "macro" | "procMacro" | "macroBang" => TokenKind::Macro,
        "namespace" | "toolModule" | "crateRoot" => TokenKind::Namespace,
        "struct" | "union" | "class" => TokenKind::Struct,
        "enum" => TokenKind::Enum,
        "interface" => TokenKind::Interface,
        "type" | "typeAlias" => TokenKind::Type,
        "builtinType" => TokenKind::BuiltinType,
        "typeParameter" => TokenKind::TypeParameter,
        "enumMember" => TokenKind::EnumMember,
        "const" | "constParameter" => TokenKind::Constant,
        "static" => TokenKind::Variable,
        "variable" if has("constant") => TokenKind::Constant,
        "parameter" => TokenKind::Parameter,
        "variable" => TokenKind::Variable,
        "property" => TokenKind::Field,
        "lifetime" => TokenKind::Lifetime,
        "label" => TokenKind::Label,
        "attribute" | "builtinAttribute" | "attributeBracket" | "derive" | "deriveHelper"
        | "decorator" => TokenKind::Attribute,
        "operator" | "arithmetic" | "bitwise" | "comparison" | "logical" | "negation" => {
            TokenKind::Operator
        }
        "punctuation" | "angle" | "brace" | "bracket" | "parenthesis" | "colon" | "comma"
        | "dot" | "semicolon" => TokenKind::Punctuation,
        _ => return None,
    })
}

/// Whether semantic token modifiers mark a mutable binding (drawn
/// underlined, as VS Code does for rust-analyzer's `mutable`).
pub fn semantic_is_mutable(modifiers: &[String]) -> bool {
    modifiers.iter().any(|m| m == "mutable")
}

/// Builds the `InputEdit` for replacing bytes `start..old_end` (rows and
/// byte columns given) by `inserted`.
pub(crate) fn input_edit(
    start_byte: usize,
    old_end_byte: usize,
    start: tree_sitter::Point,
    old_end: tree_sitter::Point,
    inserted: &str,
) -> InputEdit {
    let new_end = match inserted.rfind('\n') {
        Some(i) => tree_sitter::Point {
            row: start.row + inserted.matches('\n').count(),
            column: inserted.len() - i - 1,
        },
        None => tree_sitter::Point {
            row: start.row,
            column: start.column + inserted.len(),
        },
    };
    InputEdit {
        start_byte,
        old_end_byte,
        new_end_byte: start_byte + inserted.len(),
        start_position: start,
        old_end_position: old_end,
        new_end_position: new_end,
    }
}
