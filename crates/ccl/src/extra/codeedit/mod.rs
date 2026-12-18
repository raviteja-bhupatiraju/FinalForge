//! `CodeEdit`: a custom-drawn, VS Code-style source editor control.
//!
//! The text lives in a [`ropey::Rope`]; positions are [`TextPos`] (line and
//! column in characters).  Rust and 36 other languages are highlighted
//! through tree-sitter (parsed incrementally, queried over the visible
//! lines only; [`CodeLanguage::from_path`] picks one for a file), `.rfm`
//! files through the line-based [`RfmHighlighter`].  Painting assumes a
//! fixed-pitch font (`Consolas` by default) and keeps working on character
//! widgetsets (one character, one cell), simplified.
//!
//! The document (text, cursors, undo history, language and highlighting,
//! folds, markers, search, decorations) is a [`CodeDoc`]; a `CodeEdit` is
//! a view of it (scroll, word wrap, paint caches, popups, input), and
//! several views can show one document ([`CodeEdit::with_doc`]), each with
//! its own cursors.
//!
//! The control is language-server agnostic: an IDE feeds it diagnostics,
//! semantic tokens, inlay hints, folding ranges, document highlights,
//! completions, hovers and signature help through data-setting methods, and
//! learns what the user asks for through request events
//! (`on_completion_request`, `on_hover_request`, `on_signature_request`,
//! `on_definition_request`, ...).
//!
//! Editing follows VS Code: multiple cursors (Alt+Click, Ctrl+Alt+Up/Down,
//! Ctrl+D, Ctrl+Shift+L), auto-closing pairs with type-over, smart Enter,
//! line comments (Ctrl+/), line moves and copies (Alt / Shift+Alt +
//! Up/Down), Ctrl+Shift+K, Ctrl+Enter, Ctrl+L, Ctrl+] / Ctrl+[, folding
//! (Ctrl+Shift+[ / ]), Ctrl+Shift+\, whole-line cut/copy, edit-based undo
//! with typing coalesced, and a find/replace engine for the IDE's find bar.
//! Those keys are a key map ([`EditorKeyMap`], VS Code's unless the
//! application sets its own); keys the control does not use are left for
//! menu shortcuts.

mod buffer;
mod clipboard;
mod comments;
mod completion;
mod cursor_ops;
mod decoration_history;
mod decorations;
mod doc;
mod duplicate;
mod edit_extras;
mod editing;
mod folding;
mod haskell_indent;
mod highlight;
mod humps;
mod input;
mod keymap;
mod languages;
pub mod macros;
mod markdown;
mod ocaml_highlight;
mod pending_tint;
mod popup_requests;
mod popups;
mod postfix;
mod reindent;
mod render;
mod search;
mod smart_pairs;
mod smart_paste;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_clipboard;
#[cfg(test)]
mod tests_decorations;
#[cfg(test)]
mod tests_input;
#[cfg(test)]
mod tests_languages;
#[cfg(test)]
mod tests_large_documents;
#[cfg(test)]
mod tests_line_commands;
#[cfg(test)]
mod tests_paint;
#[cfg(test)]
mod tests_pending_tint;
#[cfg(test)]
mod tests_perf_guards;
#[cfg(test)]
mod tests_polish;
#[cfg(test)]
mod tests_range_marks;
#[cfg(test)]
mod tests_selection;
#[cfg(test)]
mod tests_smart_edit;
#[cfg(test)]
mod tests_support;
#[cfg(test)]
mod tests_wrap;
mod theme;
mod transforms;

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::time::Instant;

use ropey::Rope;

use crate::app::App;
use crate::component::Component;
use crate::controls::*;
use crate::event::Event;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

pub use buffer::{Selection, TextPos, TextRange};
pub use clipboard::{ClipboardKind, ClipboardPayload};
pub use comments::TagChip;
pub use completion::{CompletionEntry, CompletionEntryKind, Snippet, parse_snippet};
pub use decorations::GhostClickArgs;
pub use decorations::{
    Decorations, GhostText, GutterArea, GutterClickArgs, GutterDragArgs, GutterGlyph, GutterMark,
    LineBackground, MarkColor, MarkRole, MarkSegment, MarkStyle, OverviewLane, OverviewMark,
    RangeMark, RowKind, VirtualLine, VirtualLineClickArgs,
};
pub use doc::{CodeDoc, CursorMove, SharedDoc, map_pos};
pub use edit_extras::{expand_candidates, toggle_case_text};
pub use highlight::{
    Highlighter, RfmHighlighter, Token, TokenKind, semantic_is_mutable, token_kind_for_semantic,
};
pub use keymap::{EditorAction, EditorKeyMap, KeyCommandArgs};
pub use markdown::{MdLine, MdRun, MdStyle, layout_markdown};
pub use ocaml_highlight::OcamlHighlighter;
pub use pending_tint::{
    PENDING_TINT_DELAY, PENDING_TINT_FADE, PENDING_TINT_LIMIT, PENDING_TINT_STEPS, PendingTint,
};
pub use postfix::{expand_postfix, has_postfix};
pub use reindent::{bracket_language, indent_width, make_indent};
pub use smart_paste::rebase_indent;

/// The token kind of every character of `code` (per line), highlighted in
/// the language a Markdown fence names; `None` for a language without a
/// grammar in this build.
pub(crate) fn highlight_snippet(lang_tag: &str, code: &str) -> Option<Vec<Vec<TokenKind>>> {
    let language = if lang_tag.is_empty() {
        CodeLanguage::None
    } else {
        CodeLanguage::from_tag(lang_tag)
    };
    language
        .def()
        .map(|def| highlight::snippet_kinds(def, code))
}
pub use search::{SearchOptions, SearchQuery};
pub use theme::{EditorTheme, TokenStyle};
pub use transforms::{
    CaseStyle, convert_case, join_two, reverse_lines, sort_lines, split_words, unique_lines,
};

use buffer::*;
use completion::{CompletionState, SnippetSession};
use doc::{OWN_VIEW, ViewId};
use popups::{HoverState, SignatureState};

crate::ccl_enum! {
    /// The highlighter a [`CodeEdit`] uses.  Rust gets CCL's own query and
    /// rules; the other tree-sitter languages are highlighted only (no
    /// IntelliSense).  [`CodeLanguage::from_path`] maps a file name,
    /// [`CodeLanguage::name`] gives the display name.
    pub enum CodeLanguage {
        /// Plain text.
        None => "clNone",
        /// Form files (`.rfm`; Lazarus `.lfm`, Delphi `.dfm`).
        Rfm => "clRfm",
        Rust => "clRust",
        /// Shell scripts (bash, sh, zsh).
        Bash => "clBash",
        /// Windows batch files.
        Batch => "clBatch",
        C => "clC",
        Cpp => "clCpp",
        CSharp => "clCSharp",
        CMake => "clCMake",
        Css => "clCss",
        Dart => "clDart",
        Diff => "clDiff",
        Elixir => "clElixir",
        Go => "clGo",
        Haskell => "clHaskell",
        Html => "clHtml",
        Ini => "clIni",
        Java => "clJava",
        /// JavaScript, JSX included.
        JavaScript => "clJavaScript",
        Json => "clJson",
        Lua => "clLua",
        Makefile => "clMakefile",
        Markdown => "clMarkdown",
        /// Nim (highlighted with the `code-editor-nim` feature; plain text
        /// without it).
        Nim => "clNim",
        /// Object Pascal (Delphi, Free Pascal).
        Pascal => "clPascal",
        Php => "clPhp",
        PowerShell => "clPowerShell",
        Protobuf => "clProtobuf",
        Python => "clPython",
        R => "clR",
        Ruby => "clRuby",
        Scala => "clScala",
        Sql => "clSql",
        Swift => "clSwift",
        Toml => "clToml",
        TypeScript => "clTypeScript",
        /// TypeScript with JSX.
        Tsx => "clTsx",
        Xml => "clXml",
        Yaml => "clYaml",
        Zig => "clZig",
        /// OCaml implementations (`.ml`, `.mll`, `.mly`).
        OCaml => "clOCaml",
        /// OCaml interfaces (`.mli`).
        OCamlInterface => "clOCamlInterface",
    }
}

crate::ccl_enum! {
    /// How serious a diagnostic is.
    pub enum DiagnosticSeverity {
        Error => "dsError",
        Warning => "dsWarning",
        Info => "dsInfo",
        Hint => "dsHint",
    }
}

/// The comment tokens of a language: the line comment and the block comment's ends.
type CommentTokens = (Option<&'static str>, Option<(&'static str, &'static str)>);

/// A problem in the text (from a language server), drawn as a squiggle with
/// marks in the gutter and the overview ruler.  Ranges move with edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorDiagnostic {
    pub range: TextRange,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
    /// Other places it points to (rustc's secondary spans and notes); `file: None` is this document.
    pub related: Vec<RelatedInfo>,
}

/// A place a diagnostic points to besides its own range (rustc's secondary spans and notes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedInfo {
    /// The file, or `None` for the diagnostic's own document (its range then follows edits).
    pub file: Option<std::path::PathBuf>,
    pub range: TextRange,
    pub message: String,
}

/// Virtual text shown inline (a type or parameter name).  `pos` is the
/// position the label is drawn before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    pub pos: TextPos,
    pub label: String,
    pub padding_left: bool,
    pub padding_right: bool,
}

/// A semantic token: `len` characters at `line`/`start`, colored as
/// `kind` over the lexical highlighting; `underline` marks a mutable
/// binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticSpan {
    pub line: usize,
    pub start: usize,
    pub len: usize,
    pub kind: TokenKind,
    pub underline: bool,
}

/// Moves semantic tokens (sorted) through non-overlapping edits, given as
/// `(start, end, inserted text)` in the text before them and sorted, in
/// one pass: what an edit does to them one at a time (spans an edit
/// touches are dropped, later ones follow it).
fn remap_semantic(
    tokens: Vec<SemanticSpan>,
    edits: &[(TextPos, TextPos, &str)],
) -> Vec<SemanticSpan> {
    // A position at or after the end of edit `k - 1` (and before edit `k`).
    let map = |p: TextPos, k: usize, ends: &[TextPos]| -> TextPos {
        if k == 0 {
            return p;
        }
        let (ep, ne) = (edits[k - 1].1, ends[k - 1]);
        if p.line == ep.line {
            TextPos::new(ne.line, ne.col + (p.col - ep.col))
        } else {
            TextPos::new(p.line - ep.line + ne.line, p.col)
        }
    };
    // Where each edit's inserted text ends afterwards.
    let mut ends: Vec<TextPos> = Vec::with_capacity(edits.len());
    for (k, (sp, _, t)) in edits.iter().enumerate() {
        let s = map(*sp, k, &ends);
        ends.push(end_of_insert(s, t));
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut k = 0;
    for t in tokens {
        let (start, end) = (
            TextPos::new(t.line, t.start),
            TextPos::new(t.line, t.start + t.len),
        );
        while k < edits.len() && edits[k].1 <= start {
            k += 1;
        }
        if k < edits.len() && edits[k].0 < end {
            continue;
        }
        let p = map(start, k, &ends);
        out.push(SemanticSpan {
            line: p.line,
            start: p.col,
            ..t
        });
    }
    out
}

/// What a document highlight marks (LSP `DocumentHighlightKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HighlightKind {
    Text,
    Read,
    Write,
}

/// `on_completion_request` arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompletionRequestArgs {
    /// The caret.
    pub pos: TextPos,
    /// The character that triggered the request (`.`, `:`, a letter).
    pub trigger: Option<char>,
    /// Ctrl+Space.
    pub manual: bool,
}

/// `on_char_typed` arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharTypedArgs {
    /// The character typed.
    pub ch: char,
    /// The caret after it.
    pub pos: TextPos,
}

/// `on_signature_request` arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignatureRequestArgs {
    /// The caret.
    pub pos: TextPos,
    /// `(` or `,`, when typed.
    pub trigger: Option<char>,
    /// Signature help is already shown (the caret moved or text was typed).
    pub retrigger: bool,
}

/// A folding range: lines `start + 1 ..= end` hide when folded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldRange {
    pub start: usize,
    pub end: usize,
    pub folded: bool,
}

/// What a mouse drag does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drag {
    /// Selecting text by characters (1), words (2) or lines (3), from the
    /// range first clicked.
    Text { unit: u8, origin: TextRange },
    /// Selecting whole lines from the line-number gutter.
    Lines { origin: usize },
    /// Moving the minimap slider; the grab offset in pixels.
    Minimap { grab: i32 },
    /// A column (box) selection from `line` at `x` (Shift+Alt+drag).
    Column { line: usize, x: f64 },
    /// Dragging a gutter mark (`CodeEdit::gutter_drag` says which).
    GutterMark,
    /// Dragging the selected text `range` to `to` (moved when the mouse
    /// goes, copied with Ctrl); a release without having moved is a click.
    MoveText {
        range: TextRange,
        from: Point,
        moved: bool,
        to: TextPos,
    },
}

/// `CodeEdit`: a view of a [`CodeDoc`].
pub struct CodeEdit {
    pub ctl: ControlBase,
    /// The document shown (shared with the other views of it).
    doc: SharedDoc,
    /// Whose cursors in the document are this view's.
    view: ViewId,
    /// The document's revision and text version this view last showed.
    seen_rev: u64,
    seen_version: u64,
    /// Esc was pressed during a sliced macro replay (FEATA-29).
    replay_cancelled: bool,
    /// The first display row shown (folded lines have no row).
    top_row: usize,
    /// Horizontal scroll, in pixels.
    left_px: i32,
    pub(crate) read_only: bool,
    pub(crate) tab_width: usize,
    /// Tabs stay tabs in the text (shown to the next tab stop), instead of
    /// becoming spaces as they load or are pasted.
    pub(crate) keep_tabs: bool,
    /// The Tab key and indenting insert spaces (not tab characters).
    pub(crate) insert_spaces: bool,
    pub(crate) show_line_numbers: bool,
    pub(crate) highlight_current_line: bool,
    pub(crate) show_minimap: bool,
    pub(crate) show_inlay_hints: bool,
    pub(crate) show_indent_guides: bool,
    pub(crate) show_folding: bool,
    pub(crate) show_whitespace: bool,
    /// Whitespace marks only at the start and end of a line (needs `show_whitespace`).
    pub(crate) whitespace_boundary: bool,
    /// The first diagnostic's message dimmed after the end of its line.
    pub(crate) error_lens: bool,
    pub(crate) sticky_scroll: bool,
    pub(crate) bracket_pair_colors: bool,
    /// Percent of the font height a row takes (125: 1.25); 0: the classic height + 3 px.
    pub(crate) line_height_pct: i32,
    /// Whether the font's programming ligatures form (only where the widgetset can shape them: GTK/Pango).
    pub(crate) ligatures: bool,
    pub(crate) word_wrap: bool,
    /// Columns where a faint vertical line is drawn (a line length limit).
    pub(crate) rulers: Vec<usize>,
    /// Points added to the font size (Ctrl+wheel).
    pub(crate) zoom: i32,
    /// Word wrap's rows: see `render::WrapIndex`.
    wrap: RefCell<render::WrapIndex>,
    /// The font the last paint drew with (before the zoom): input is
    /// measured with it, so clicks map to the text as drawn.
    paint_font: RefCell<Option<Font>>,
    pub(crate) hover_delay: u32,
    pub(crate) scroll_bar_size: i32,
    /// Token kinds of the lines last painted (view and minimap), per text version.
    kinds_cache: RefCell<Vec<render::KindsCache>>,
    theme: EditorTheme,
    /// `set_theme` was called: the theme stays whatever the style.
    theme_set: bool,
    /// Tag words (TODO, FIXME) painted as chips inside comments.
    tag_chips: comments::TagChips,
    /// The faint glyph shown in the glyph margin of the line under the
    /// mouse ("click to add a breakpoint"); see `set_gutter_hint`.
    gutter_hint: Option<GutterMark>,
    /// Where the cursors were, for Ctrl+U.
    trail: cursor_ops::CursorTrail,
    /// Camel humps, smart paste, overwrite and the state of the commands of `edit_extras`.
    extras: edit_extras::EditExtras,
    completion: Option<CompletionState>,
    /// The caret's line is tinted while a completion request is pending (`pending_tint`).
    pending_tint: Option<pending_tint::PendingTint>,
    pending_tint_enabled: bool,
    /// The strength painted last, so a repaint is asked for only when it changes.
    pending_step: u8,
    /// The user's snippets, offered with completions (`set_user_snippets`).
    user_snippets: Vec<CompletionEntry>,
    /// Characters that ask for completions wherever they are typed (a
    /// language server's trigger characters).
    completion_triggers: Vec<char>,
    /// The list shown is incomplete: typing asks for it again.
    completion_incomplete: bool,
    /// Ranges edited together (an HTML element's start and end tag
    /// names), as `set_linked_ranges` gave them and edits moved them.
    linked: Option<Vec<TextRange>>,
    matcher: Option<nucleo_matcher::Matcher>,
    /// Completion lists keep the caller's order (sort text) when filtered, not the match order.
    completion_keep_order: bool,
    hover: Option<HoverState>,
    signature: Option<SignatureState>,
    hover_request_epoch: u64,
    signature_request_epoch: u64,
    snippet: Option<SnippetSession>,
    drag: Option<Drag>,
    /// The gutter mark being dragged ([`Drag::GutterMark`]).
    gutter_drag: Option<decorations::GutterDrag>,
    /// The last mouse position over the control.
    mouse: Option<Point>,
    /// The text position the mouse rests on, since when, and whether the
    /// hover request went out.
    hover_track: Option<(TextPos, Instant, bool)>,
    /// When the hover hides unless the mouse comes back.
    hover_hide_at: Option<Instant>,
    /// The identifier under the mouse while Ctrl is held.
    link: Option<TextRange>,
    ctrl_down: bool,
    /// The last left press: when, where, and the click count.
    last_click: Option<(Instant, Point, u8)>,
    blink_epoch: Instant,
    blink_on: bool,
    /// Ctrl+Space types a space on Win32 after the key: swallow it.
    eat_space: bool,
    /// The text of a whole-line copy (pasted above the caret's line).
    line_clipboard: Option<String>,
    notified_caret: Option<TextPos>,
    notified_view: Option<(usize, usize)>,
    /// Cached longest line length, for the horizontal scroll range.
    longest: Cell<(u64, usize)>,
    char_w: Cell<i32>,
    char_wf: Cell<f64>,
    /// The advance of a character of [`render::small_font`], the virtual lines' font.
    small_wf: Cell<f64>,
    line_h: Cell<i32>,
    coarse: Cell<bool>,
    /// A grid of whole cells (the terminal): text on cell edges, the terminal's cell widths.
    whole_cells: Cell<bool>,
    /// On a grid of whole cells: the pixels from the text area's left edge to the next cell edge, where the text
    /// starts (0 on pixels).  Learned at paint time from the canvas origin.
    cell_phase: Cell<i32>,
    /// The cells (width, height) of the frame on a grid of character cells; none on pixels.
    frame_inset: Cell<(i32, i32)>,
    /// The text changed.
    pub on_change: Event<()>,
    /// The primary caret moved (by the user).
    pub on_caret_moved: Event<()>,
    /// The visible lines changed.
    pub on_viewport_changed: Event<()>,
    pub on_completion_request: Event<CompletionRequestArgs>,
    /// A character was typed (one cursor): for edits that follow typing,
    /// like HTML's closing tags.
    pub on_char_typed: Event<CharTypedArgs>,
    /// A completion entry became selected (for `completionItem/resolve`):
    /// its tag.
    pub on_completion_selected: Event<usize>,
    /// A completion entry was inserted: its tag.
    pub on_completion_accepted: Event<usize>,
    /// The mouse rested on text.
    pub on_hover_request: Event<TextPos>,
    pub on_signature_request: Event<SignatureRequestArgs>,
    /// Ctrl+Click on text.
    pub on_definition_request: Event<TextPos>,
    /// A click in the gutter (any button); see [`GutterClickArgs`].
    pub on_gutter_click: Event<GutterClickArgs>,
    /// A draggable gutter mark dropped on another line; see
    /// [`GutterDragArgs`].
    pub on_gutter_drag: Event<GutterDragArgs>,
    /// A click on a virtual line (code lens).
    pub on_virtual_line_click: Event<VirtualLineClickArgs>,
    /// A click on the ghost text after the end of a line.
    pub on_ghost_click: Event<GhostClickArgs>,
    /// Ctrl+wheel changed the zoom: the new [`zoom`](Self::zoom).
    pub on_zoom: Event<i32>,
    /// `OnPaste`: text was pasted; the range it now occupies (a language server may format it).
    pub on_paste: Event<TextRange>,
    /// A completed editor copy or cut, including whole-line paste semantics.
    pub on_copy: Event<ClipboardPayload>,
    /// A key bound to an [`EditorAction::Command`] was pressed (set
    /// `handled` when it ran).
    pub on_key_command: Event<KeyCommandArgs>,
    /// The keys of the editing actions ([`CodeEdit::set_key_map`]).
    keymap: EditorKeyMap,
}

impl std::fmt::Debug for CodeEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeEdit")
            .field("lines", &self.line_count())
            .field("caret", &self.caret())
            .field("version", &self.version())
            .finish()
    }
}

impl Default for CodeEdit {
    fn default() -> Self {
        CodeEdit::on_doc(Rc::new(RefCell::new(CodeDoc::default())), OWN_VIEW)
    }
}

impl Drop for CodeEdit {
    fn drop(&mut self) {
        // A view that goes takes its cursors along.
        if self.view != OWN_VIEW
            && let Ok(mut d) = self.doc.try_borrow_mut()
        {
            d.detach(self.view);
        }
    }
}

/// The document borrowed for a change by a view: the view's cursors are
/// the focused ones, and on release the view has seen the revisions it
/// made (when it was up to date: changes from elsewhere stay unseen).
pub(super) struct DocMut<'a> {
    doc: RefMut<'a, CodeDoc>,
    seen: &'a mut u64,
    fresh: bool,
}

impl Deref for DocMut<'_> {
    type Target = CodeDoc;
    #[inline]
    fn deref(&self) -> &CodeDoc {
        &self.doc
    }
}

impl DerefMut for DocMut<'_> {
    #[inline]
    fn deref_mut(&mut self) -> &mut CodeDoc {
        &mut self.doc
    }
}

impl Drop for DocMut<'_> {
    #[inline]
    fn drop(&mut self) {
        if self.fresh {
            *self.seen = self.doc.revision;
        }
    }
}

impl CodeEdit {
    /// A view on `doc`, showing the cursors `view`.
    fn on_doc(doc: SharedDoc, view: ViewId) -> Self {
        let (seen_rev, seen_version) = {
            let d = doc.borrow();
            (d.revision(), d.version())
        };
        let mut ctl = ControlBase::with_size(320, 200);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.cursor = Cursor::IBeam;
        ctl.set_font(Font {
            name: "Consolas".into(),
            size: 10,
            ..Font::default()
        });
        CodeEdit {
            ctl,
            doc,
            view,
            seen_rev,
            seen_version,
            replay_cancelled: false,
            top_row: 0,
            left_px: 0,
            read_only: false,
            tab_width: 2,
            keep_tabs: false,
            rulers: Vec::new(),
            insert_spaces: true,
            show_line_numbers: true,
            highlight_current_line: true,
            show_minimap: false,
            show_inlay_hints: true,
            show_indent_guides: true,
            show_folding: true,
            show_whitespace: false,
            whitespace_boundary: false,
            error_lens: false,
            sticky_scroll: false,
            bracket_pair_colors: false,
            line_height_pct: 0,
            ligatures: true,
            word_wrap: false,
            zoom: 0,
            wrap: RefCell::new(render::WrapIndex::default()),
            paint_font: RefCell::new(None),
            hover_delay: 500,
            scroll_bar_size: 17,
            kinds_cache: RefCell::new(Vec::new()),
            theme: EditorTheme::light(),
            theme_set: false,
            tag_chips: Default::default(),
            gutter_hint: None,
            completion: None,
            pending_tint: None,
            pending_tint_enabled: true,
            pending_step: 0,
            user_snippets: Vec::new(),
            completion_triggers: Vec::new(),
            completion_incomplete: false,
            linked: None,
            matcher: None,
            completion_keep_order: false,
            hover: None,
            signature: None,
            hover_request_epoch: 0,
            signature_request_epoch: 0,
            snippet: None,
            drag: None,
            gutter_drag: None,
            mouse: None,
            hover_track: None,
            hover_hide_at: None,
            link: None,
            ctrl_down: false,
            last_click: None,
            trail: cursor_ops::CursorTrail::default(),
            extras: Default::default(),
            blink_epoch: Instant::now(),
            blink_on: true,
            eat_space: false,
            line_clipboard: None,
            notified_caret: None,
            notified_view: None,
            longest: Cell::new((u64::MAX, 0)),
            char_w: Cell::new(8),
            char_wf: Cell::new(8.0),
            small_wf: Cell::new(7.2),
            line_h: Cell::new(16),
            coarse: Cell::new(false),
            whole_cells: Cell::new(false),
            cell_phase: Cell::new(0),
            frame_inset: Cell::new((0, 0)),
            on_change: Event::new(),
            on_caret_moved: Event::new(),
            on_viewport_changed: Event::new(),
            on_completion_request: Event::new(),
            on_char_typed: Event::new(),
            on_completion_selected: Event::new(),
            on_completion_accepted: Event::new(),
            on_hover_request: Event::new(),
            on_signature_request: Event::new(),
            on_definition_request: Event::new(),
            on_gutter_click: Event::new(),
            on_gutter_drag: Event::new(),
            on_virtual_line_click: Event::new(),
            on_ghost_click: Event::new(),
            on_zoom: Event::new(),
            on_paste: Event::new(),
            on_copy: Event::new(),
            on_key_command: Event::new(),
            keymap: EditorKeyMap::standard(),
        }
    }
}

impl CodeEdit {
    // ---- the document -----------------------------------------------------

    /// A view on the shared document `doc`, with cursors of its own
    /// (starting where the document's own are).  Every view of a document
    /// shows its text, folds, markers and decorations; edits in one move
    /// the others' cursors along.  Do not call a view's methods while
    /// holding a borrow of `doc`: the view borrows it too and panics.
    pub fn with_doc(doc: SharedDoc) -> CodeEdit {
        let view = doc.borrow_mut().attach();
        CodeEdit::on_doc(doc, view)
    }

    /// The document this view shows.  A borrow of it must end before any
    /// method of a view of it is called (that would panic: already borrowed).
    pub fn doc(&self) -> SharedDoc {
        self.doc.clone()
    }

    /// The document, to read.
    #[inline]
    fn d(&self) -> Ref<'_, CodeDoc> {
        self.doc.borrow()
    }

    /// The document, to change: this view's cursors are the focused ones.
    #[inline]
    fn dm(&mut self) -> DocMut<'_> {
        let mut doc = self.doc.borrow_mut();
        doc.focus_view(self.view);
        let fresh = self.seen_rev == doc.revision;
        DocMut {
            doc,
            seen: &mut self.seen_rev,
            fresh,
        }
    }

    /// This view's cursors, in document order.
    #[inline]
    fn sels(&self) -> Ref<'_, [Selection]> {
        let v = self.view;
        Ref::map(self.d(), |d| d.view_sels(v))
    }

    /// This view's primary cursor.
    #[inline]
    fn psel(&self) -> Selection {
        let d = self.d();
        d.view_sels(self.view)[d.view_primary(self.view)]
    }

    /// Someone else (another view, the document's owner) changed the
    /// document: this view repaints, and reports a change of the text.
    fn sync_doc(&mut self, app: &mut App) {
        let (rev, version) = {
            let d = self.d();
            (d.revision(), d.version())
        };
        if rev == self.seen_rev {
            return;
        }
        self.seen_rev = rev;
        self.top_row = self.top_row.min(self.max_top_row());
        self.ctl.invalidate();
        if version == self.seen_version {
            return;
        }
        self.seen_version = version;
        // Positions held here did not follow that edit.
        self.completion = None;
        self.hover = None;
        self.hover_track = None;
        self.snippet = None;
        self.linked = None;
        self.link = None;
        crate::fire!(self.on_change, app, self, &mut ());
    }

    // ---- text -----------------------------------------------------------

    /// The whole text, lines joined with `\n`.
    pub fn text(&self) -> String {
        self.d().text()
    }

    /// The text buffer.
    pub fn rope(&self) -> Ref<'_, Rope> {
        Ref::map(self.d(), |d| d.rope())
    }

    /// `s` as the text takes it in: line breaks `\n`, tabs spaces (unless
    /// `keep_tabs`).
    pub(crate) fn prepared<'a>(&self, s: &'a str) -> Cow<'a, str> {
        match normalize_newlines(s) {
            Cow::Borrowed(b) if self.keep_tabs => Cow::Borrowed(b),
            Cow::Borrowed(b) => expand_tabs(b, self.tab_width),
            Cow::Owned(o) if self.keep_tabs => Cow::Owned(o),
            Cow::Owned(o) => Cow::Owned(expand_tabs(&o, self.tab_width).into_owned()),
        }
    }

    /// Replaces the text (line breaks become `\n`, tabs become spaces
    /// unless `keep_tabs`); clears undo, the modified flag, markers and
    /// popups.
    pub fn set_text(&mut self, text: &str) {
        let text = self.prepared(text);
        self.dm().reset(&text);
        self.seen_version = self.version();
        self.completion = None;
        self.end_completion_pending();
        self.hover = None;
        self.signature = None;
        self.snippet = None;
        // Positions of the old text (EDITOR-18).
        self.linked = None;
        self.trail = cursor_ops::CursorTrail::default();
        self.hover_track = None;
        self.hover_hide_at = None;
        self.link = None;
        self.drag = None;
        self.gutter_drag = None;
        self.kinds_cache.get_mut().clear();
        self.top_row = self.top_row.min(self.max_top_row());
        self.ctl.invalidate();
    }

    /// The lines of the text.
    pub fn lines(&self) -> Vec<String> {
        let d = self.d();
        (0..d.line_count()).map(|i| d.line_text(i)).collect()
    }

    /// Line `i` without its line break (empty past the end).
    pub fn line_text(&self, i: usize) -> String {
        self.d().line_text(i)
    }

    /// The length of line `i` in characters.
    pub fn line_len(&self, i: usize) -> usize {
        self.d().line_len(i)
    }

    pub fn line_count(&self) -> usize {
        self.d().line_count()
    }

    /// The text of `range` (clamped).
    pub fn text_in(&self, range: TextRange) -> String {
        self.d().text_in(range)
    }

    /// Bumped on every change of the text.
    pub fn version(&self) -> u64 {
        self.d().version()
    }

    /// Whether the text differs from the last save point (undoing back to
    /// it clears the flag).
    pub fn modified(&self) -> bool {
        self.d().modified()
    }

    /// `false`: the current text is the saved one; `true`: mark it changed.
    pub fn set_modified(&mut self, v: bool) {
        self.dm().set_modified(v);
    }

    pub fn can_undo(&self) -> bool {
        !self.read_only && self.d().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        !self.read_only && self.d().can_redo()
    }

    pub fn language(&self) -> CodeLanguage {
        self.d().language()
    }

    pub fn set_language(&mut self, l: CodeLanguage) {
        if l == self.language() {
            return;
        }
        self.dm().set_language(l);
        self.kinds_cache.get_mut().clear();
        self.ctl.invalidate();
    }

    /// Whether the language has a grammar but the text is shown uncolored: it is too big, or
    /// parsing kept running out of time. A parse that timed out is retried when typing pauses.
    pub fn highlighting_suspended(&self) -> bool {
        self.d().highlighting_suspended()
    }

    /// Uses `h` instead of the built-in highlighter of `language`.
    pub fn set_highlighter(&mut self, h: Option<Box<dyn Highlighter>>) {
        self.dm().set_highlighter(h);
        self.kinds_cache.get_mut().clear();
        self.ctl.invalidate();
    }

    /// `TabWidth`: spaces per indent level (and for tabs in loaded text).
    pub fn tab_width(&self) -> usize {
        self.tab_width
    }

    pub fn set_tab_width(&mut self, v: usize) {
        self.tab_width = v;
        if self.d().tab_width != v {
            self.dm().tab_width = v;
        }
        self.ctl.mark_dirty(Dirty::PAINT);
    }

    fn set_tab_width_i32(&mut self, v: i32) {
        self.set_tab_width(v.clamp(1, 16) as usize);
    }

    pub fn theme(&self) -> &EditorTheme {
        &self.theme
    }

    /// The theme painting uses: the one set, else Light+ or, under a dark
    /// style (`ccl::styles`), Dark+.
    /// The theme actually painted: the dark one when the application is dark and no theme was set.
    pub fn effective_theme(&self) -> &EditorTheme {
        self.paint_theme()
    }

    pub(crate) fn paint_theme(&self) -> &EditorTheme {
        if !self.theme_set && crate::styles::is_dark() {
            static DARK: std::sync::OnceLock<EditorTheme> = std::sync::OnceLock::new();
            return DARK.get_or_init(EditorTheme::dark);
        }
        &self.theme
    }

    pub fn set_theme(&mut self, t: EditorTheme) {
        self.ctl.color = t.background;
        self.theme = t;
        self.theme_set = true;
        self.ctl.invalidate();
    }

    /// `WordWrap`: long lines continue on the next rows (no horizontal
    /// scrolling).
    pub fn word_wrap(&self) -> bool {
        self.word_wrap
    }

    /// The columns that get a vertical ruler line (80, 100, 120...).
    pub fn rulers(&self) -> &[usize] {
        &self.rulers
    }

    pub fn set_rulers(&mut self, mut columns: Vec<usize>) {
        columns.sort_unstable();
        columns.dedup();
        columns.retain(|c| *c > 0);
        if columns != self.rulers {
            self.rulers = columns;
            self.ctl.invalidate();
        }
    }

    pub fn set_word_wrap(&mut self, on: bool) {
        if on == self.word_wrap {
            return;
        }
        let top = self.top_line();
        self.word_wrap = on;
        self.left_px = 0;
        self.wrap.borrow_mut().clear();
        self.top_row = self.line_to_row(top).min(self.max_top_row());
        self.ctl.invalidate();
    }

    /// `Zoom`: points added to the font size (Ctrl+wheel, Ctrl+= and
    /// Ctrl+-); -8..=32.
    pub fn zoom(&self) -> i32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, z: i32) {
        let z = z.clamp(-8, 32);
        if z != self.zoom {
            let top = self.top_line();
            self.zoom = z;
            self.wrap.borrow_mut().clear();
            self.top_row = self.line_to_row(top);
            self.ctl.invalidate();
        }
    }

    crate::property! {
        /// `ReadOnly`: reject edits from the keyboard and clipboard.
        read_only, set_read_only: bool;
        /// `KeepTabs`: tab characters stay in the text (drawn to the next
        /// tab stop) instead of being expanded to spaces on load and paste.
        keep_tabs, set_keep_tabs: bool => Dirty::PAINT;
        /// `InsertSpaces`: the Tab key and indenting insert spaces (off: a
        /// tab character, with `KeepTabs`).
        insert_spaces, set_insert_spaces: bool;
        /// `ShowLineNumbers`: draw the line numbers in the gutter.
        show_line_numbers, set_show_line_numbers: bool => Dirty::PAINT;
        /// `HighlightCurrentLine`: frame the caret's line.
        highlight_current_line, set_highlight_current_line: bool => Dirty::PAINT;
        /// `ShowMinimap`: a zoomed-out view of the text at the right.
        show_minimap, set_show_minimap: bool => Dirty::PAINT;
        /// `ShowInlayHints`: draw inlay hints.
        show_inlay_hints, set_show_inlay_hints: bool => Dirty::PAINT;
        /// `ShowIndentGuides`: vertical lines at indent levels.
        show_indent_guides, set_show_indent_guides: bool => Dirty::PAINT;
        /// `ShowFolding`: fold chevrons in the gutter.
        show_folding, set_show_folding: bool => Dirty::PAINT;
        /// `ShowWhitespace`: spaces drawn as faint dots.
        show_whitespace, set_show_whitespace: bool => Dirty::PAINT;
        /// `WhitespaceBoundary`: with `ShowWhitespace`, marks only before the first and after the last word of a line.
        whitespace_boundary, set_whitespace_boundary: bool => Dirty::PAINT;
        /// `ErrorLens`: the message of a line's worst diagnostic dimmed after the line's end.
        error_lens, set_error_lens: bool => Dirty::PAINT;
        /// `StickyScroll`: the headers of the scopes the top line is in
        /// (functions, impls, modules) stay pinned at the top.
        sticky_scroll, set_sticky_scroll: bool => Dirty::PAINT;
        /// `BracketPairColors`: brackets colored by nesting level.
        bracket_pair_colors, set_bracket_pair_colors: bool => Dirty::PAINT;
        /// `LineHeightPercent`: a row's height in percent of the font's (125: 1.25); 0 keeps the classic height.
        line_height_pct, set_line_height_pct: i32 => Dirty::PAINT;
        /// `Ligatures`: form the font's programming ligatures (`->`, `!=`) where the widgetset can shape them.
        ligatures, set_ligatures: bool => Dirty::PAINT;
        /// `HoverDelay`: milliseconds the mouse rests before `on_hover_request`.
        hover_delay, set_hover_delay: u32;
        /// `ScrollBarSize`: thickness of the built-in scroll bars, in pixels.
        scroll_bar_size, set_scroll_bar_size: i32 => Dirty::PAINT;
    }

    // ---- positions and selections -----------------------------------------

    #[inline]
    fn clamp(&self, p: TextPos) -> TextPos {
        self.d().clamp(p)
    }

    #[inline]
    fn to_char(&self, p: TextPos) -> usize {
        self.d().to_char(p)
    }

    #[inline]
    fn to_pos(&self, i: usize) -> TextPos {
        self.d().to_pos(i)
    }

    /// The character at `p`, if any (`'\n'` at the end of a line).
    #[inline]
    fn char_at(&self, p: TextPos) -> Option<char> {
        self.d().char_at(p)
    }

    /// The character before `p` on its line.
    #[inline]
    fn char_before(&self, p: TextPos) -> Option<char> {
        self.d().char_before(p)
    }

    /// The primary caret.
    pub fn caret(&self) -> TextPos {
        self.psel().caret
    }

    /// All carets, in document order.
    pub fn carets(&self) -> Vec<TextPos> {
        self.sels().iter().map(|s| s.caret).collect()
    }

    /// All selections (ordered ranges), in document order.
    pub fn selections(&self) -> Vec<TextRange> {
        self.sels().iter().map(|s| s.range()).collect()
    }

    /// Replaces all cursors: `(anchor, caret)` pairs; the first is primary.
    pub fn set_selections(&mut self, sels: &[(TextPos, TextPos)]) {
        if self.dm().set_selections(sels) {
            self.cursor_moved();
        }
    }

    /// The number of cursors.
    pub fn cursor_count(&self) -> usize {
        self.sels().len()
    }

    /// Whether the last multi-cursor command stopped at the limit of cursors
    /// (the IDE can say so); cleared when the count is below it again.
    pub fn cursor_limit_reached(&self) -> bool {
        self.d().view_limit_hit(self.view)
    }

    /// Moves the caret (extending the selection when `extend`); other
    /// cursors are dropped.
    pub fn set_caret(&mut self, p: TextPos, extend: bool) {
        self.dm().set_caret(p, extend);
        self.cursor_moved();
        self.reveal_caret();
    }

    /// The caret goes to `p`, revealed in the middle of the view.
    pub fn goto(&mut self, p: TextPos) {
        self.dm().set_caret(p, false);
        self.cursor_moved();
        self.reveal(self.caret(), true);
    }

    pub fn has_selection(&self) -> bool {
        !self.psel().is_empty()
    }

    /// The primary selection, start before end.
    pub fn selection(&self) -> TextRange {
        self.psel().range()
    }

    /// Deletes the selected text of every cursor as one undo step.
    pub fn delete_selection(&mut self, app: &mut App) {
        if self.sels().iter().all(|s| s.is_empty()) {
            return;
        }
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            (me.to_char(r.start), me.to_char(r.end), String::new(), 0, 0)
        });
    }

    /// Selects `from..to` (the caret at `to`); other cursors are dropped.
    pub fn select(&mut self, from: TextPos, to: TextPos) {
        self.dm().select(from, to);
        self.cursor_moved();
        self.reveal_caret();
    }

    pub fn select_all(&mut self) {
        self.dm().select_all();
        self.cursor_moved();
    }

    /// How many characters all the selections cover (no copy of the text; for the status bar).
    pub fn selected_char_count(&self) -> usize {
        let d = self.d();
        d.selected_char_count(d.view_sels(self.view))
    }

    /// The text of the primary selection.
    pub fn selected_text(&self) -> String {
        self.text_in(self.selection())
    }

    /// The identifier-like word at (or just before) `p`.
    pub fn word_range_at(&self, p: TextPos) -> Option<TextRange> {
        self.d().word_range_at(p)
    }

    /// Sorts the cursors, merges overlapping ones and keeps the primary.
    #[inline]
    fn normalize_sels(&mut self) {
        self.dm().normalize_sels();
    }

    /// Bookkeeping after the cursors moved without an edit.
    fn cursor_moved(&mut self) {
        self.cancel_signature_request();
        {
            let mut d = self.dm();
            d.cursors_moved();
            // A caret never sits in hidden lines.
            d.unfold_carets();
        }
        self.blink_epoch = Instant::now();
        self.blink_on = true;
        self.trail_record();
        self.ctl.invalidate();
    }

    // ---- the edit machinery -----------------------------------------------

    /// Starts an undo step.
    #[inline]
    fn begin(&mut self, kind: EditKind) {
        self.dm().begin(kind);
    }

    /// Ends the undo step: records it, refreshes everything that depends on
    /// the text and fires `on_change`.  Returns whether anything changed.
    fn commit(&mut self, app: &mut App) -> bool {
        let step = self.dm().end_step();
        match step {
            None => false,
            Some(false) => {
                self.ctl.invalidate();
                false
            }
            Some(true) => {
                self.after_change();
                crate::fire!(self.on_change, app, self, &mut ());
                true
            }
        }
    }

    /// Everything that follows a change of the text.
    fn after_change(&mut self) {
        let longest = self.longest.get();
        let longest_valid = longest.0 == self.version();
        {
            let mut d = self.dm();
            d.text_changed();
            d.unfold_carets();
        }
        let version = self.version();
        self.seen_version = version;
        if longest_valid {
            self.longest.set((version, longest.1));
        }
        self.hover = None;
        self.hover_track = None;
        self.link = None;
        self.blink_epoch = Instant::now();
        self.blink_on = true;
        self.trail_sync();
        self.reveal_caret();
        self.ctl.invalidate();
    }

    /// Applies one primitive replacement of characters `s..e` by `text`
    /// (the document moves its markers and records it in the open undo
    /// step), keeping the view's own state in step.
    fn apply_primitive(&mut self, s: usize, e: usize, text: &str) {
        self.apply_recorded(s, e, text, None);
    }

    /// [`apply_primitive`](Self::apply_primitive), then the decoration
    /// snapshot of an undo or redo.
    fn apply_recorded(
        &mut self,
        s: usize,
        e: usize,
        text: &str,
        restore: Option<&decoration_history::Snapshot>,
    ) {
        let noop = s == e && text.is_empty();
        // The longest line (for the horizontal scroll range) is kept up to date from the lines this edit
        // rewrites, instead of being measured over the whole text again after every key.
        let longest_valid = !noop && self.longest.get().0 == self.version();
        let widest_before = if longest_valid {
            let (sp, ep) = {
                let d = self.d();
                (d.to_pos(s), d.to_pos(e))
            };
            (sp.line..=ep.line)
                .map(|l| self.line_width(l))
                .max()
                .unwrap_or(0)
        } else {
            0
        };
        let change = self.dm().apply_restoring(s, e, text, restore);
        let Some(c) = change else { return };
        self.kinds_cache.get_mut().clear();
        if longest_valid {
            let widest_after = (c.sp.line..=c.ne.line)
                .map(|l| self.line_width(l))
                .max()
                .unwrap_or(0);
            let (v, n) = self.longest.get();
            if widest_after >= widest_before || widest_before < n {
                self.longest.set((v, n.max(widest_after)));
            } else {
                // A line that may have been the longest got shorter: measure again when it is needed.
                self.longest.set((u64::MAX, 0));
            }
        }
        self.shift_view_markers(&c);
    }

    /// Applies non-overlapping replacements given in character offsets of
    /// the current text, in any order.  Returns where each one starts
    /// afterwards (in input order).
    fn raw_edit(&mut self, edits: &[(usize, usize, String)]) -> Vec<usize> {
        let (order, post) = doc::edit_order(edits);
        for &i in order.iter().rev() {
            let (s, e, t) = &edits[i];
            self.apply_primitive(*s, *e, t);
        }
        post
    }

    /// Moves the positions the view keeps (linked ranges, the completion
    /// anchor, the snippet) through a primitive change.
    fn shift_view_markers(&mut self, c: &doc::Change) {
        let (sp, ep, ne) = (c.sp, c.ep, c.ne);
        let map = |p: TextPos| doc::map_pos(p, sp, ep, ne);
        // A linked range grows with text typed at either of its ends.
        if let Some(ranges) = &mut self.linked {
            for r in ranges.iter_mut() {
                let start = if r.start <= sp { r.start } else { map(r.start) };
                *r = TextRange::new(start, map(r.end).max(start));
            }
        }
        if let Some(cs) = &mut self.completion {
            // Typing at the anchor extends the word: the anchor stays.
            if cs.anchor > sp {
                cs.anchor = map(cs.anchor);
            }
        }
        if let Some(sn) = &mut self.snippet {
            sn.map(c.s, c.e, c.n);
        }
    }

    /// Edits each selection: `f` returns the replacement `(start, end,
    /// text)` in character offsets and where the anchor and caret go,
    /// relative to the start of the replacement afterwards.
    fn edit_selections(
        &mut self,
        app: &mut App,
        kind: EditKind,
        mut f: impl FnMut(&Self, Selection) -> doc::Plan,
    ) -> bool {
        if self.read_only {
            return false;
        }
        self.normalize_sels();
        let plans: Vec<doc::Plan> = self.sels().iter().map(|s| f(self, *s)).collect();
        let edits = doc::trimmed_edits(&plans);
        self.dm().begin_selection_edit(kind);
        let post = self.raw_edit(&edits);
        self.dm().place_after_edit(&plans, post);
        self.commit(app)
    }

    /// Applies edits in character offsets as one step, mapping the cursors
    /// (`right`: a cursor at an insertion point moves past it).
    fn edit_mapped(
        &mut self,
        app: &mut App,
        kind: EditKind,
        edits: Vec<(usize, usize, String)>,
        right: bool,
    ) -> bool {
        if edits.is_empty() {
            return false;
        }
        let mut sorted: Vec<(usize, usize, usize)> = edits
            .iter()
            .map(|(s, e, t)| (*s, *e, t.chars().count()))
            .collect();
        sorted.sort_unstable();
        let offs = {
            let d = self.d();
            d.cursor_offsets(d.view_sels(self.view))
        };
        self.begin(kind);
        // Semantic tokens move through all the edits in one pass after
        // them, not one splice per edit (quadratic for a replace-all).
        let no_tokens = self.d().semantic.is_empty();
        let semantic = if no_tokens || edits.len() < 2 {
            None
        } else {
            let mut d = self.dm();
            let mut plan: Vec<(TextPos, TextPos, &str)> = edits
                .iter()
                .map(|(s, e, t)| (d.to_pos(*s), d.to_pos(*e), t.as_str()))
                .collect();
            plan.sort_by_key(|p| (p.0, p.1));
            Some((std::mem::take(&mut d.semantic), plan))
        };
        self.raw_edit(&edits);
        if let Some((tokens, plan)) = semantic {
            let mut d = self.dm();
            if d.semantic.is_empty() {
                d.semantic = remap_semantic(tokens, &plan);
            }
        }
        self.dm().map_cursors(offs, &sorted, right);
        self.commit(app)
    }

    /// Applies non-overlapping edits (ranges in the text before any of
    /// them) as one undo step, moving cursors and markers.  Formatting,
    /// rename and code actions come this way.  `false` when the edits
    /// overlap (nothing is changed).
    pub fn apply_edits(&mut self, app: &mut App, edits: &[(TextRange, String)]) -> bool {
        let mut v: Vec<(usize, usize, String)> = edits
            .iter()
            .map(|(r, t)| {
                let r = r.ordered();
                (
                    self.to_char(r.start),
                    self.to_char(r.end),
                    self.prepared(t).into_owned(),
                )
            })
            .collect();
        v.sort_by_key(|e| (e.0, e.1));
        if v.windows(2).any(|w| w[1].0 < w[0].1) {
            return false;
        }
        v.retain(|(s, e, t)| !(s == e && t.is_empty()));
        if v.is_empty() {
            return true;
        }
        self.dm().history.open = false;
        self.edit_mapped(app, EditKind::Other, v, false)
    }

    /// [`apply_edits`](Self::apply_edits) for changes made by someone
    /// else (the IDE writing handler stubs): the view stays on the same
    /// text, following the lines inserted or removed above it, instead of
    /// scrolling to the caret.
    pub fn apply_edits_keeping_view(
        &mut self,
        app: &mut App,
        edits: &[(TextRange, String)],
    ) -> bool {
        let (top, left) = (self.top_line(), self.left_px);
        let mut shift: isize = 0;
        for (r, t) in edits {
            let r = r.ordered();
            if r.end.line < top {
                shift += t.matches('\n').count() as isize - (r.end.line - r.start.line) as isize;
            }
        }
        if !self.apply_edits(app, edits) {
            return false;
        }
        self.scroll_to_line(top.saturating_add_signed(shift));
        self.left_px = left;
        true
    }

    /// Inserts `text` at every cursor (replacing selections) as one step.
    pub fn insert_text(&mut self, app: &mut App, text: &str) {
        let text = self.prepared(text).into_owned();
        let n = text.chars().count() as isize;
        self.dm().history.open = false;
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            (me.to_char(r.start), me.to_char(r.end), text.clone(), n, n)
        });
    }

    pub fn undo(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        let Some(g) = self.dm().take_undo() else {
            return;
        };
        for r in g.edits.iter().rev() {
            let e = r.at + r.inserted.chars().count();
            self.apply_recorded(r.at, e, &r.removed, r.decorations.as_ref().map(|d| &d.0));
        }
        self.dm().finish_undo(g);
        self.after_change();
        crate::fire!(self.on_change, app, self, &mut ());
    }

    pub fn redo(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        let Some(g) = self.dm().take_redo() else {
            return;
        };
        for r in &g.edits {
            let e = r.at + r.removed.chars().count();
            self.apply_recorded(r.at, e, &r.inserted, r.decorations.as_ref().map(|d| &d.1));
        }
        self.dm().finish_redo(g);
        self.after_change();
        crate::fire!(self.on_change, app, self, &mut ());
    }

    /// Recomputes what the last edits left stale (folds, search matches).
    fn refresh_stale(&mut self) {
        self.dm().refresh_stale();
    }

    // ---- rows (lines minus hidden ones) -------------------------------------

    /// The number of display rows (virtual lines included).
    /// The first row shown, the rows shown and all the rows (what a scroll thumb shows).
    pub fn scroll_extent(&self) -> (usize, usize, usize) {
        (self.top_row, self.visible_rows(), self.row_count())
    }

    fn row_count(&self) -> usize {
        if self.word_wrap {
            let p = self.wrap_prefix();
            let d = self.d();
            let n = d.line_count();
            let hidden: usize = d
                .hidden
                .iter()
                .map(|&(a, b)| p[(b + 1).min(n)] - p[a.min(n)])
                .sum();
            return p[n].saturating_sub(hidden).max(1) + d.virtual_rows_through(usize::MAX);
        }
        let d = self.d();
        let hidden: usize = d.hidden.iter().map(|(a, b)| b - a + 1).sum();
        d.line_count().saturating_sub(hidden).max(1) + d.virtual_rows_through(usize::MAX)
    }

    /// The display row of `line` (a hidden line maps to its fold's row),
    /// below its virtual lines.
    fn line_to_row(&self, line: usize) -> usize {
        self.base_line_to_row(line) + self.virtual_rows_through(line)
    }

    /// The line shown in display row `row` (for a virtual line, the line
    /// it stands above).
    fn row_to_line(&self, row: usize) -> usize {
        match self.row_kind(row) {
            RowKind::Line(l) => l,
            RowKind::Virtual { line, .. } => line,
        }
    }

    /// `line_to_row` without virtual lines.
    fn base_line_to_row(&self, line: usize) -> usize {
        if self.word_wrap {
            let p = self.wrap_prefix();
            let d = self.d();
            let n = d.line_count();
            let line = line.min(n.saturating_sub(1));
            let mut hidden = 0;
            for &(a, b) in &d.hidden {
                if a > line {
                    break;
                }
                if line <= b {
                    return p[a - 1] - hidden;
                }
                hidden += p[(b + 1).min(n)] - p[a];
            }
            return p[line] - hidden;
        }
        let d = self.d();
        let mut hidden = 0;
        for &(a, b) in &d.hidden {
            if a > line {
                break;
            }
            if line <= b {
                return (a - 1) - hidden;
            }
            hidden += b - a + 1;
        }
        line - hidden
    }

    /// `row_to_line` without virtual lines.
    fn base_row_to_line(&self, row: usize) -> usize {
        self.base_row_to_line_seg(row).0
    }

    /// `base_row_to_line` and the wrapped segment of the line the row shows.
    pub(crate) fn base_row_to_line_seg(&self, row: usize) -> (usize, usize) {
        if self.word_wrap {
            let p = self.wrap_prefix();
            let d = self.d();
            let n = d.line_count();
            let mut ur = row;
            for &(a, b) in &d.hidden {
                if p[a] > ur {
                    break;
                }
                ur += p[(b + 1).min(n)] - p[a];
            }
            let line = p
                .partition_point(|&x| x <= ur)
                .saturating_sub(1)
                .min(n.saturating_sub(1));
            let seg = ur.saturating_sub(p[line]).min(p[line + 1] - p[line] - 1);
            return (line, seg);
        }
        (self.base_row_to_line_plain(row), 0)
    }

    fn base_row_to_line_plain(&self, row: usize) -> usize {
        let d = self.d();
        let mut line = row;
        for &(a, b) in &d.hidden {
            if a > line {
                break;
            }
            line += b - a + 1;
        }
        line.min(d.line_count().saturating_sub(1))
    }

    /// The next visible line after `line` (or before it, `up`).
    fn next_visible(&self, line: usize, up: bool) -> Option<usize> {
        let d = self.d();
        if up {
            let mut l = line.checked_sub(1)?;
            while d.is_line_hidden(l) {
                l = l.checked_sub(1)?;
            }
            Some(l)
        } else {
            let n = d.line_count();
            let mut l = line + 1;
            while l < n && d.is_line_hidden(l) {
                l += 1;
            }
            (l < n).then_some(l)
        }
    }

    // ---- markers ------------------------------------------------------------

    /// Shows diagnostics (squiggles, gutter and ruler marks).
    pub fn set_diagnostics(&mut self, d: Vec<EditorDiagnostic>) {
        self.dm().set_diagnostics(d);
        self.ctl.invalidate();
    }

    pub fn diagnostics(&self) -> Ref<'_, [EditorDiagnostic]> {
        Ref::map(self.d(), |d| d.diagnostics())
    }

    /// The diagnostics whose range contains (or, when empty, touches) `p`.
    pub fn diagnostics_at(&self, p: TextPos) -> Vec<EditorDiagnostic> {
        self.d().diagnostics_at(p).cloned().collect()
    }

    /// Semantic tokens for text `version`; ignored (`false`) when the
    /// text has changed since.
    pub fn set_semantic_tokens(&mut self, version: u64, tokens: Vec<SemanticSpan>) -> bool {
        let set = self.dm().set_semantic_tokens(version, tokens);
        if set {
            self.ctl.invalidate();
        }
        set
    }

    pub fn semantic_tokens(&self) -> Ref<'_, [SemanticSpan]> {
        Ref::map(self.d(), |d| d.semantic.as_slice())
    }

    /// Inlay hints for text `version`; ignored (`false`) when stale.
    pub fn set_inlay_hints(&mut self, version: u64, hints: Vec<InlayHint>) -> bool {
        let set = self.dm().set_inlay_hints(version, hints);
        if set {
            self.ctl.invalidate();
        }
        set
    }

    pub fn inlay_hints(&self) -> Ref<'_, [InlayHint]> {
        Ref::map(self.d(), |d| d.inlay_hints.as_slice())
    }

    /// Document highlights (references of the symbol at the caret).
    pub fn set_highlights(&mut self, h: Vec<(TextRange, HighlightKind)>) {
        self.dm()
            .set_highlights(h.into_iter().map(|(r, k)| (r.ordered(), k)).collect());
        self.ctl.invalidate();
    }

    /// Paints these words (`TODO`) as chips (bold, on a tinted background) where they stand inside
    /// a comment; an empty list turns it off.
    pub fn set_tag_chips(&mut self, chips: Vec<TagChip>, case_sensitive: bool) {
        let new = comments::TagChips {
            chips,
            case_sensitive,
        };
        if new != self.tag_chips {
            self.tag_chips = new;
            self.ctl.invalidate();
        }
    }

    /// The words painted as chips (see [`set_tag_chips`](Self::set_tag_chips)).
    pub fn tag_chips(&self) -> &[TagChip] {
        &self.tag_chips.chips
    }

    pub fn highlights(&self) -> Ref<'_, [(TextRange, HighlightKind)]> {
        Ref::map(self.d(), |d| d.highlights.as_slice())
    }

    // ---- popups (data) --------------------------------------------------------

    /// Shows a completion list for the word starting at `anchor`; it is
    /// filtered as the user keeps typing.
    pub fn show_completions(&mut self, anchor: TextPos, mut entries: Vec<CompletionEntry>) {
        self.end_completion_pending();
        let anchor = self.clamp(anchor);
        // The user's snippets join a list for a word being typed.
        let caret = self.caret();
        if !self.user_snippets.is_empty() && caret.line == anchor.line && caret.col > anchor.col {
            entries.extend(self.user_snippets.iter().cloned());
        }
        if entries.is_empty() {
            self.completion = None;
            self.ctl.invalidate();
            return;
        }
        self.completion = Some(CompletionState {
            anchor,
            entries,
            filtered: Vec::new(),
            selected: 0,
            top: 0,
            announced: None,
            cache: Default::default(),
        });
        self.refilter_completion(true);
        self.ctl.invalidate();
    }

    /// Keeps a filtered completion list in the order of the entries' sort text (a caller that groups
    /// its entries, as the SQL editor does), instead of ranking by how well they match.
    pub fn set_completion_keep_order(&mut self, on: bool) {
        self.completion_keep_order = on;
    }

    /// Characters that ask for completions (`on_completion_request` with
    /// the character as `trigger`) wherever they are typed, in strings
    /// too and while a list is shown: a language server's trigger
    /// characters.  Without any, `.` and `::` do.
    pub fn set_completion_triggers(&mut self, chars: Vec<char>) {
        self.completion_triggers = chars;
    }

    pub fn completion_triggers(&self) -> &[char] {
        &self.completion_triggers
    }

    /// Whether the list shown is incomplete (LSP `isIncomplete`): each
    /// letter typed then asks for it again instead of only filtering it.
    pub fn set_completion_incomplete(&mut self, incomplete: bool) {
        self.completion_incomplete = incomplete;
    }

    /// Ranges edited together, as VS Code's linked editing does (an HTML
    /// element's start and end tag names): while the only caret is in
    /// one of them, typing and deleting there happen in all of them.
    /// `version` is the text's [`version`](Self::version) the ranges were
    /// computed for (other versions are ignored); an empty list ends
    /// linked editing.
    pub fn set_linked_ranges(&mut self, version: u64, ranges: Vec<TextRange>) {
        if version != self.version() {
            return;
        }
        self.linked = (ranges.len() > 1).then_some(ranges);
    }

    /// The linked ranges, moved by the edits since they were set.
    pub fn linked_ranges(&self) -> &[TextRange] {
        self.linked.as_deref().unwrap_or_default()
    }

    /// The cursors that typing or deleting at the caret becomes while it
    /// is in a linked range (one per range, at the same offset), with the
    /// index of the caret's.  `None` when the ranges no longer hold the
    /// same text.
    pub(crate) fn linked_selections(&self) -> Option<(Vec<Selection>, usize)> {
        let s = {
            let sels = self.sels();
            if sels.len() != 1 {
                return None;
            }
            sels[0]
        };
        let ranges = self.linked.as_ref()?;
        if ranges.iter().any(|r| !r.is_single_line()) {
            return None;
        }
        let sr = s.range();
        let i = ranges.iter().position(|r| {
            r.start.line == sr.start.line && r.start <= sr.start && sr.end <= r.end
        })?;
        let text = self.text_in(ranges[i]);
        if ranges.iter().any(|r| self.text_in(*r) != text) {
            return None;
        }
        let base = ranges[i].start.col;
        let sels = ranges
            .iter()
            .map(|r| {
                let m = |p: TextPos| TextPos::new(r.start.line, r.start.col + p.col - base);
                Selection::new(m(s.anchor), m(s.caret))
            })
            .collect();
        Some((sels, i))
    }

    /// Inserts LSP snippet `snippet` (`$0</div>`, `"$1"`) at the caret as
    /// one undo step: the caret goes to its first tab stop (Tab moves to
    /// the next).  `false` with several cursors.
    pub fn insert_snippet(&mut self, app: &mut App, snippet: &str) -> bool {
        if self.read_only || self.sels().len() != 1 {
            return false;
        }
        // The tabs of a snippet are indent levels of this file.
        let snippet = self.snippet_source(snippet);
        let snippet = snippet.as_str();
        let s = parse_snippet(snippet);
        let text = s.text;
        let r = self.sels()[0].range();
        let (a, b) = (self.to_char(r.start), self.to_char(r.end));
        self.dm().history.open = false;
        self.begin(EditKind::Other);
        let start = self.raw_edit(&[(a, b, text.clone())])[0];
        let len = text.chars().count();
        let mut stops: Vec<Vec<(usize, usize)>> = s
            .stops
            .into_iter()
            .map(|(_, v)| v.into_iter().map(|(x, y)| (start + x, start + y)).collect())
            .collect();
        self.snippet = None;
        if stops.is_empty() {
            let mut d = self.dm();
            d.sels = vec![Selection::at(d.to_pos(start + len))];
        } else {
            if !(snippet.contains("$0") || snippet.contains("${0")) {
                stops.push(vec![(start + len, start + len)]);
            }
            {
                let mut d = self.dm();
                d.sels = stops[0]
                    .iter()
                    .map(|(x, y)| Selection::new(d.to_pos(*x), d.to_pos(*y)))
                    .collect();
            }
            if stops.len() > 1 {
                self.snippet = Some(SnippetSession { stops, current: 0 });
            }
        }
        self.dm().primary = 0;
        self.commit(app);
        self.notified_caret = Some(self.caret());
        true
    }

    /// The user's snippets (`label`: the prefix typed, `insert_text`: an
    /// LSP snippet with `$1`, `${2:name}`, `$0` tab stops,
    /// `is_snippet` set).  They join every completion list for a word
    /// being typed, and [`show_user_snippets`](Self::show_user_snippets)
    /// lists them alone.  Their tags should not clash with the IDE's.
    pub fn set_user_snippets(&mut self, snippets: Vec<CompletionEntry>) {
        self.user_snippets = snippets;
    }

    pub fn user_snippets(&self) -> &[CompletionEntry] {
        &self.user_snippets
    }

    /// Lists the user's snippets at the caret (filtered by the word before
    /// it); `false` when there are none.
    pub fn show_user_snippets(&mut self) -> bool {
        if self.user_snippets.is_empty() {
            return false;
        }
        let caret = self.caret();
        let anchor = self
            .word_range_at(caret)
            .filter(|w| w.end == caret)
            .map_or(caret, |w| w.start);
        let entries = self.user_snippets.clone();
        self.completion = Some(CompletionState {
            anchor,
            entries,
            filtered: Vec::new(),
            selected: 0,
            top: 0,
            announced: None,
            cache: Default::default(),
        });
        self.refilter_completion(true);
        self.ctl.invalidate();
        self.completion_visible()
    }

    pub fn completion_visible(&self) -> bool {
        self.completion
            .as_ref()
            .is_some_and(|c| !c.filtered.is_empty())
    }

    pub fn hide_completions(&mut self) {
        if self.completion.take().is_some() {
            self.ctl.invalidate();
        }
    }

    /// The labels of the entries shown, best first.
    pub fn completion_labels(&self) -> Vec<String> {
        self.completion
            .as_ref()
            .map(|c| {
                c.filtered
                    .iter()
                    .map(|(i, _)| c.entries[*i].label.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The tag of the selected completion entry.
    pub fn selected_completion(&self) -> Option<usize> {
        let c = self.completion.as_ref()?;
        c.filtered.get(c.selected).map(|(i, _)| c.entries[*i].tag)
    }

    /// Fills in what `completionItem/resolve` returned for entry `tag`.
    pub fn update_completion_entry(
        &mut self,
        tag: usize,
        detail: Option<String>,
        documentation: Option<String>,
        additional_edits: Vec<(TextRange, String)>,
    ) {
        if let Some(c) = &mut self.completion
            && let Some(e) = c.entries.iter_mut().find(|e| e.tag == tag)
        {
            if detail.is_some() {
                e.detail = detail;
            }
            if documentation.is_some() {
                e.documentation = documentation;
            }
            if !additional_edits.is_empty() {
                e.additional_edits = additional_edits;
            }
            c.cache.widths.set(None);
            self.ctl.invalidate();
        }
    }

    /// The text typed since the completion anchor, or `None` when the
    /// caret left the word.
    fn completion_prefix(&self) -> Option<String> {
        let c = self.completion.as_ref()?;
        let caret = self.caret();
        if caret.line != c.anchor.line || caret.col < c.anchor.col {
            return None;
        }
        let line = self.line_text(caret.line);
        let typed: String = line
            .chars()
            .skip(c.anchor.col)
            .take(caret.col - c.anchor.col)
            .collect();
        // Crate names and versions in a manifest (`serde-json`, `1.0.2`).
        let extra = if self.language() == CodeLanguage::Toml {
            "-.+"
        } else {
            ""
        };
        typed
            .chars()
            .all(|ch| is_word(ch) || extra.contains(ch))
            .then_some(typed)
    }

    /// Filters the list again; hides it when nothing matches or the caret
    /// left the word.
    fn refilter_completion(&mut self, first: bool) {
        let Some(prefix) = self.completion_prefix() else {
            self.completion = None;
            return;
        };
        let Some(c) = &mut self.completion else {
            return;
        };
        let old = c.filtered.get(c.selected).map(|(i, _)| *i);
        c.filtered = completion::filter_entries(
            &c.entries,
            &prefix,
            &mut self.matcher,
            self.completion_keep_order,
        );
        c.cache.widths.set(None);
        if c.filtered.is_empty() {
            self.completion = None;
            return;
        }
        let pre = c.filtered.iter().position(|(i, _)| c.entries[*i].preselect);
        c.selected = if first || prefix.is_empty() {
            pre.unwrap_or(0)
        } else {
            0
        };
        if !first
            && prefix.is_empty()
            && let Some(o) = old
        {
            c.selected = c
                .filtered
                .iter()
                .position(|(i, _)| *i == o)
                .unwrap_or(c.selected);
        }
        c.top = c.selected.saturating_sub(completion::COMPLETION_ROWS - 1);
        self.ctl.invalidate();
    }

    /// Shows hover markdown for `pos` (diagnostics there are shown on top).
    pub fn show_hover(&mut self, pos: TextPos, markdown: &str) {
        let h = HoverState::new(self, pos, markdown);
        self.hover = (!h.lines.is_empty()).then_some(h);
        self.hover_hide_at = None;
        self.ctl.invalidate();
    }

    pub fn hover_visible(&self) -> bool {
        self.hover.is_some()
    }

    pub fn hide_hover(&mut self) {
        self.cancel_hover_request();
        if self.hover.take().is_some() {
            self.ctl.invalidate();
        }
        self.hover_hide_at = None;
    }

    /// The plain text of the hover's laid-out lines.
    pub fn hover_lines(&self) -> Vec<String> {
        self.hover
            .as_ref()
            .map(|h| h.lines.iter().map(|l| l.text()).collect())
            .unwrap_or_default()
    }

    /// Shows signature help above the caret: `active_param` is a character
    /// range of `label`, `overloads` is (current, count).
    pub fn show_signature(
        &mut self,
        label: &str,
        documentation: Option<&str>,
        active_param: Option<(usize, usize)>,
        overloads: (usize, usize),
    ) {
        self.signature = Some(SignatureState::new(
            label,
            documentation,
            active_param,
            overloads,
        ));
        self.ctl.invalidate();
    }

    pub fn signature_visible(&self) -> bool {
        self.signature.is_some()
    }

    pub fn hide_signature(&mut self) {
        self.cancel_signature_request();
        if self.signature.take().is_some() {
            self.ctl.invalidate();
        }
    }

    /// Whether a snippet's placeholders are being visited with Tab.
    pub fn in_snippet(&self) -> bool {
        self.snippet.is_some()
    }

    // ---- scrolling --------------------------------------------------------------

    /// Scrolls so that `p` is visible (`center`: in the middle).
    pub fn reveal(&mut self, p: TextPos, center: bool) {
        let p = self.clamp(p);
        self.unfold_line(p.line);
        let row = self.line_to_row(p.line) + self.wrap_seg_of(p);
        let vis = self.visible_rows();
        if center {
            if row < self.top_row || row >= self.top_row + vis {
                self.top_row = row.saturating_sub(vis / 2);
            }
        } else if row < self.top_row {
            // With the virtual lines above it (code lens).
            self.top_row = row.saturating_sub(self.virtual_count(p.line));
        } else if row >= self.top_row + vis {
            self.top_row = row + 1 - vis;
        }
        self.top_row = self.top_row.min(self.max_top_row());
        self.reveal_x(p);
        self.ctl.invalidate();
    }

    fn reveal_caret(&mut self) {
        let p = self.caret();
        self.reveal(p, false);
    }

    pub fn scroll_to_line(&mut self, line: usize) {
        self.top_row = self
            .line_to_row(line.min(self.line_count().saturating_sub(1)))
            .min(self.max_top_row());
        self.ctl.invalidate();
    }

    /// The first line shown.
    pub fn top_line(&self) -> usize {
        self.row_to_line(self.top_row)
    }

    /// The lines shown, from the start of the first to the end of the last.
    pub fn visible_range(&self) -> TextRange {
        let first = self.top_line();
        let last_row = (self.top_row + self.visible_rows()).min(self.row_count()) - 1;
        let last = self.row_to_line(last_row.max(self.top_row));
        TextRange::new(
            TextPos::new(first, 0),
            TextPos::new(last, self.line_len(last)),
        )
    }

    fn scroll_by_rows(&mut self, n: isize) {
        self.top_row = (self.top_row as isize + n).clamp(0, self.max_top_row() as isize) as usize;
        self.ctl.invalidate();
    }

    // ---- language helpers --------------------------------------------------------

    /// The token that starts a line comment.
    fn line_comment_token(&self) -> Option<&'static str> {
        self.d().line_comment_token()
    }

    /// The comment tokens of the language embedded at `line` of an HTML
    /// page (`None`: the page's own).
    fn embedded_comment_tokens(&self, line: usize) -> Option<CommentTokens> {
        self.d().embedded_comment_tokens(line)
    }

    /// The tokens around a block comment.
    fn block_comment_tokens(&self) -> Option<(&'static str, &'static str)> {
        self.d().block_comment_tokens()
    }

    /// Whether `p` is in a string or comment (tree-sitter languages;
    /// `false` otherwise).
    fn in_string_or_comment(&self, p: TextPos) -> bool {
        self.d().in_string_or_comment(p)
    }

    /// The bracket matching the one at `p` (the character after `p`).
    fn bracket_partner(&self, p: TextPos) -> Option<TextPos> {
        self.d().bracket_partner(p)
    }

    /// The unmatched opening bracket before character `i` (any kind).
    fn enclosing_open(&self, i: usize, limit: usize) -> Option<(usize, char)> {
        self.d().enclosing_open(i, limit)
    }

    // ---- notifications ------------------------------------------------------------

    /// Fires `on_caret_moved` / `on_viewport_changed` when they changed,
    /// and keeps the popups consistent with the caret.
    fn notify(&mut self, app: &mut App) {
        let caret = self.caret();
        if self.notified_caret != Some(caret) {
            let first = self.notified_caret.is_none();
            self.notified_caret = Some(caret);
            if !first {
                // Popups follow the caret.
                if self.completion.is_some() {
                    self.refilter_completion(false);
                }
                if let Some(sn) = &self.snippet {
                    let c = self.to_char(caret);
                    let inside = sn.stops.iter().flatten().any(|(a, b)| *a <= c && c <= *b);
                    if !inside {
                        self.snippet = None;
                    }
                }
                self.hover = None;
                let stale = {
                    let d = self.d();
                    !d.highlights.is_empty() && !d.highlights.iter().any(|(r, _)| r.touches(caret))
                };
                if stale {
                    self.dm().set_highlights(Vec::new());
                }
                if self.signature.is_some() {
                    self.update_signature(app, None);
                }
            }
            crate::fire!(self.on_caret_moved, app, self, &mut ());
        }
        let vr = self.visible_range();
        let view = (vr.start.line, vr.end.line);
        if self.notified_view != Some(view) {
            self.notified_view = Some(view);
            crate::fire!(self.on_viewport_changed, app, self, &mut ());
        }
    }

    /// While signature help shows: hide it when the caret left the
    /// parentheses, otherwise ask again.
    fn update_signature(&mut self, app: &mut App, trigger: Option<char>) {
        let caret = self.caret();
        let i = self.to_char(caret);
        let inside = self
            .enclosing_open(i, 20_000)
            .is_some_and(|(_, c)| c == '(');
        if !inside {
            self.hide_signature();
            return;
        }
        let mut args = SignatureRequestArgs {
            pos: caret,
            trigger,
            retrigger: true,
        };
        crate::fire!(self.on_signature_request, app, self, &mut args);
    }
}

/// The language's comment tokens and brackets, read off the text and its
/// syntax tree.
impl CodeDoc {
    /// The token that starts a line comment.
    pub(super) fn line_comment_token(&self) -> Option<&'static str> {
        match self.language {
            CodeLanguage::Rfm => Some("//"),
            l => {
                let d = l.def()?;
                d.line_comment
            }
        }
    }

    /// The comment tokens of the language embedded at
    /// `line` of an HTML page: JavaScript's in a `<script>` element, CSS's
    /// in a `<style>` element (`None`: the page's own).
    pub(super) fn embedded_comment_tokens(&self, line: usize) -> Option<CommentTokens> {
        if self.language != CodeLanguage::Html {
            return None;
        }
        let tree = self.syntax.as_ref()?.tree()?;
        let col = self
            .line_text(line)
            .chars()
            .take_while(|c| c.is_whitespace())
            .count();
        let byte = self
            .rope
            .char_to_byte(self.to_char(TextPos::new(line, col)));
        let mut node = tree.root_node().descendant_for_byte_range(byte, byte);
        while let Some(n) = node {
            if n.kind() == "raw_text" {
                return match n.parent()?.kind() {
                    "script_element" => Some((Some("//"), Some(("/*", "*/")))),
                    "style_element" => Some((None, Some(("/*", "*/")))),
                    _ => None,
                };
            }
            node = n.parent();
        }
        None
    }

    /// The tokens around a block comment.
    pub(super) fn block_comment_tokens(&self) -> Option<(&'static str, &'static str)> {
        let d = self.language.def()?;
        d.block_comment
    }

    /// Whether `p` is in a string or comment (tree-sitter languages;
    /// `false` otherwise).
    pub(super) fn in_string_or_comment(&self, p: TextPos) -> bool {
        let Some(s) = &self.syntax else { return false };
        let byte = self.rope.char_to_byte(self.to_char(p));
        s.in_string_or_comment(&self.rope, byte)
    }

    /// The bracket matching the one at `p` (the character after `p`).
    pub(super) fn bracket_partner(&self, p: TextPos) -> Option<TextPos> {
        let c = self.char_at(p)?;
        if !"()[]{}".contains(c) {
            return None;
        }
        if let Some(tree) = self.syntax.as_ref().and_then(|s| s.tree()) {
            let i = self.to_char(p);
            let byte = self.rope.char_to_byte(i);
            if let Some((_, other)) = highlight::bracket_pair(tree, byte) {
                return Some(self.to_pos(self.rope.byte_to_char(other)));
            }
            // Brackets that are not tokens of the grammar (Markdown text,
            // shell words) are counted, unless they are in a string.
            if self.language == CodeLanguage::Rust || self.in_string_or_comment(p) {
                return None;
            }
        }
        self.scan_bracket(self.to_char(p), c)
    }

    /// Finds the partner of the bracket `c` at character `i` by counting.
    fn scan_bracket(&self, i: usize, c: char) -> Option<TextPos> {
        let (open, close, forward) = match c {
            '(' => ('(', ')', true),
            '[' => ('[', ']', true),
            '{' => ('{', '}', true),
            ')' => ('(', ')', false),
            ']' => ('[', ']', false),
            '}' => ('{', '}', false),
            _ => return None,
        };
        let mut depth = 0i32;
        let limit = 200_000;
        if forward {
            for (k, ch) in self.rope.chars_at(i).enumerate().take(limit) {
                if ch == open {
                    depth += 1;
                } else if ch == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some(self.to_pos(i + k));
                    }
                }
            }
        } else {
            let mut it = self.rope.chars_at(i + 1);
            let mut k = i + 1;
            for _ in 0..limit {
                let Some(ch) = it.prev() else { break };
                k -= 1;
                if ch == close {
                    depth += 1;
                } else if ch == open {
                    depth -= 1;
                    if depth == 0 {
                        return Some(self.to_pos(k));
                    }
                }
            }
        }
        None
    }

    /// The unmatched opening bracket before character `i` (any kind).
    pub(super) fn enclosing_open(&self, i: usize, limit: usize) -> Option<(usize, char)> {
        let mut it = self.rope.chars_at(i);
        let mut k = i;
        let mut stack: Vec<char> = Vec::new();
        for _ in 0..limit {
            let ch = it.prev()?;
            k -= 1;
            match ch {
                ')' | ']' | '}' => stack.push(ch),
                '(' | '[' | '{' => {
                    let want = match ch {
                        '(' => ')',
                        '[' => ']',
                        _ => '}',
                    };
                    match stack.pop() {
                        Some(c) if c == want => {}
                        Some(_) => return None,
                        None => return Some((k, ch)),
                    }
                }
                _ => {}
            }
        }
        None
    }
}

crate::impl_component!(CodeEdit, class = "CodeEdit", control = ctl);

impl Component for CodeEdit {
    fn wants_idle(&self) -> bool {
        self.ctl.focused
            || self.hover_track.is_some()
            || self.hover_hide_at.is_some()
            || self.pending_tint.is_some()
            || self.drag.is_some()
            || self.notified_caret != Some(self.caret())
            || self.notified_view.map(|v| v.0) != Some(self.top_line())
            || {
                let d = self.d();
                d.folds_stale || d.search_stale || d.revision() != self.seen_rev
            }
    }
    fn idle(&mut self, app: &mut App) {
        self.on_idle(app);
    }
}

impl Control for CodeEdit {
    /// The caret's rectangle (for an input method's composition window), `None` when the
    /// caret is scrolled out of view.
    fn text_input_rect(&self) -> Option<Rect> {
        let pt = self.pos_to_point(self.caret())?;
        let x = if self.word_wrap {
            pt.x
        } else {
            pt.x - self.left_px
        };
        Some(Rect::new(x, pt.y, x + 1, pt.y + self.line_h.get().max(1)))
    }
    /// A scroll box window: native scroll bars on Win32.
    fn native_kind(&self) -> NativeKind {
        NativeKind::ScrollBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        if key == VirtualKey::ESCAPE {
            return self.d().history.limit_suspended
                || self.completion.is_some()
                || self.pending_tint.is_some()
                || self.hover.is_some()
                || self.signature.is_some()
                || self.snippet.is_some()
                || self.sels().len() > 1
                || self.has_selection();
        }
        true
    }
    fn scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        self.native_scroll_bars()
    }
    fn scroll(&mut self, _app: &mut App, args: ScrollArgs) {
        self.on_scroll(args);
    }
    fn resize(&mut self, app: &mut App) {
        self.measure_app(app);
        self.top_row = self.top_row.min(self.max_top_row());
        crate::fire!(self.ctl.on_resize, app, self, &mut ());
    }
    fn font_changed(&mut self, app: &mut App) {
        self.measure_app(app);
        self.ctl.invalidate();
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        self.on_wheel(app, args);
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        self.on_mouse_down(app, args);
        self.notify(app);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        self.on_mouse_move(app, args);
        self.notify(app);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        let drag = self.drag.take();
        if let Some(Drag::MoveText {
            range, moved, to, ..
        }) = drag
        {
            self.finish_text_drag(app, range, moved, to, args.shift.contains(ShiftKey::Ctrl));
        }
        self.end_gutter_drag(app);
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.on_mouse_leave();
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.on_dbl_click();
        self.notify(app);
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if self.d().history.limit_suspended {
            // A sliced macro replay is running: Esc stops it, other keys wait.
            if key == VirtualKey::ESCAPE {
                self.replay_cancelled = true;
            }
            args.key = None;
            return;
        }
        self.measure_app(app);
        macros::begin_key();
        let completing = self.completion_visible();
        if self.handle_key(app, key, args.shift) {
            macros::record_key(self, key, args.shift, completing);
            args.key = None;
        }
        self.notify(app);
    }
    fn key_up(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_up, app, self, args);
        if args.key == Some(VirtualKey::CONTROL) {
            self.ctrl_down = false;
            if self.link.take().is_some() {
                self.ctl.set_cursor(Cursor::IBeam);
                self.ctl.invalidate();
            }
        }
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if std::mem::take(&mut self.eat_space) && ch == ' ' {
            args.ch = None;
            return;
        }
        if ch.is_control() {
            return;
        }
        self.measure_app(app);
        self.type_char(app, ch);
        if !self.read_only {
            macros::record_char(self, ch);
        }
        args.ch = None;
        self.notify(app);
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.completion = None;
        self.end_completion_pending();
        self.hover = None;
        self.hover_track = None;
        self.link = None;
        self.ctrl_down = false;
        self.ctl.invalidate();
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_editor(c, info);
    }
}

crate::published! {
    impl CodeEdit {
        @base ctl;
        Lines: Strings { get(s) s.lines(); set(s, v) s.set_text(&v.join("\n")); }
        ReadOnly: Bool (read_only, set_read_only);
        Language: Ident { get(s) s.language(); set(s, v) s.set_language(v); }
        TabWidth: Int { get(s) s.tab_width as i32; set(s, v) s.set_tab_width_i32(v); }
        ShowLineNumbers: Bool (show_line_numbers, set_show_line_numbers);
        HighlightCurrentLine: Bool (highlight_current_line, set_highlight_current_line);
        ShowMinimap: Bool (show_minimap, set_show_minimap);
        ShowInlayHints: Bool (show_inlay_hints, set_show_inlay_hints);
        ShowIndentGuides: Bool (show_indent_guides, set_show_indent_guides);
        ShowFolding: Bool (show_folding, set_show_folding);
        ShowWhitespace: Bool (show_whitespace, set_show_whitespace);
        WhitespaceBoundary: Bool (whitespace_boundary, set_whitespace_boundary);
        ErrorLens: Bool (error_lens, set_error_lens);
        StickyScroll: Bool (sticky_scroll, set_sticky_scroll);
        BracketPairColors: Bool (bracket_pair_colors, set_bracket_pair_colors);
        WordWrap: Bool (word_wrap, set_word_wrap);
        OnChange: Event (on_change);
    }
}
