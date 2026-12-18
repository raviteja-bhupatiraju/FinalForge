//! [`EditorTheme`]: the colors of a [`super::CodeEdit`], with VS Code's
//! Light+ ([`EditorTheme::light`], the default) and Dark+
//! ([`EditorTheme::dark`]).

use crate::types::Color;

use super::completion::CompletionEntryKind;
use super::highlight::TokenKind;

/// How one token kind is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenStyle {
    pub color: Color,
    pub bold: bool,
    pub italic: bool,
}

impl TokenStyle {
    pub const fn plain(color: Color) -> Self {
        TokenStyle {
            color,
            bold: false,
            italic: false,
        }
    }
}

const fn rgb(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The colors of the editor and of its popups.  Translucent VS Code
/// colors are pre-blended with the background.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorTheme {
    pub background: Color,
    pub foreground: Color,
    pub gutter_background: Color,
    pub line_number: Color,
    pub line_number_active: Color,
    /// The border drawn around the caret's line.
    pub current_line: Color,
    pub selection: Color,
    pub selection_inactive: Color,
    /// Other occurrences of the selected text.
    pub selection_highlight: Color,
    pub find_match: Color,
    pub find_match_current: Color,
    /// Document highlights: plain and read references.
    pub word_highlight: Color,
    /// Document highlights: write references.
    pub word_highlight_strong: Color,
    pub bracket_match: Color,
    pub bracket_match_border: Color,
    pub indent_guide: Color,
    pub indent_guide_active: Color,
    pub error: Color,
    pub warning: Color,
    pub info: Color,
    pub hint: Color,
    /// Range marks (the ownership view): where a variable is live, borrowed shared, borrowed mutably, moved.
    /// Conflicts and related locations use `error` and `info`.
    pub mark_live: Color,
    pub mark_borrow: Color,
    pub mark_borrow_mut: Color,
    pub mark_moved: Color,
    pub inlay_foreground: Color,
    pub inlay_background: Color,
    pub popup_background: Color,
    pub popup_border: Color,
    pub popup_foreground: Color,
    pub popup_selected_background: Color,
    pub popup_selected_foreground: Color,
    /// Matched characters in the completion list.
    pub popup_match: Color,
    /// Secondary popup text (completion detail).
    pub popup_detail: Color,
    pub code_block_background: Color,
    pub link: Color,
    pub caret: Color,
    pub secondary_caret: Color,
    pub fold_marker: Color,
    pub folded_background: Color,
    pub minimap_slider: Color,
    pub overview_border: Color,
    pub overview_selection: Color,
    pub overview_find: Color,
    /// Rendered whitespace (middle dots).
    pub whitespace: Color,
    /// The sticky scroll rows at the top and the line under them.
    pub sticky_background: Color,
    pub sticky_border: Color,
    /// Bracket pair colors, by nesting level.
    pub bracket_pairs: [Color; 3],
    tokens: [TokenStyle; TokenKind::COUNT],
}

impl Default for EditorTheme {
    fn default() -> Self {
        EditorTheme::light()
    }
}

impl EditorTheme {
    /// VS Code's "Light+".
    pub fn light() -> Self {
        let mut t = EditorTheme {
            background: rgb(0xFFFFFF),
            foreground: rgb(0x000000),
            gutter_background: rgb(0xFFFFFF),
            line_number: rgb(0x237893),
            line_number_active: rgb(0x0B216F),
            current_line: rgb(0xEEEEEE),
            selection: rgb(0xADD6FF),
            selection_inactive: rgb(0xE5EBF1),
            selection_highlight: rgb(0xD6EBFF),
            find_match: rgb(0xF8C9AB),
            find_match_current: rgb(0xA8AC94),
            word_highlight: rgb(0xD5D5D5),
            word_highlight_strong: rgb(0xC3D8E6),
            bracket_match: rgb(0xE6EFE6),
            bracket_match_border: rgb(0xB9B9B9),
            indent_guide: rgb(0xD3D3D3),
            indent_guide_active: rgb(0x939393),
            error: rgb(0xE51400),
            warning: rgb(0xBF8803),
            info: rgb(0x1A85FF),
            hint: rgb(0x6C6C6C),
            mark_live: rgb(0x0072B2),
            mark_borrow: rgb(0x009E73),
            mark_borrow_mut: rgb(0xD55E00),
            mark_moved: rgb(0xCC79A7),
            inlay_foreground: rgb(0x969696),
            inlay_background: rgb(0xF2F2F2),
            popup_background: rgb(0xF3F3F3),
            popup_border: rgb(0xC8C8C8),
            popup_foreground: rgb(0x000000),
            popup_selected_background: rgb(0xD6EBFF),
            popup_selected_foreground: rgb(0x000000),
            popup_match: rgb(0x0066BF),
            popup_detail: rgb(0x616161),
            code_block_background: rgb(0xEAEAEA),
            link: rgb(0x006AB1),
            caret: rgb(0x000000),
            secondary_caret: rgb(0x6F6F6F),
            fold_marker: rgb(0x424242),
            folded_background: rgb(0xE8F0FB),
            minimap_slider: rgb(0xE4E4E4),
            overview_border: rgb(0xE5E5E5),
            overview_selection: rgb(0xA0A0A0),
            overview_find: rgb(0xD18616),
            whitespace: rgb(0xC6C6C6),
            sticky_background: rgb(0xF3F3F3),
            sticky_border: rgb(0xD4D4D4),
            bracket_pairs: [rgb(0x0431FA), rgb(0x319331), rgb(0x7B3814)],
            tokens: [TokenStyle::plain(rgb(0x000000)); TokenKind::COUNT],
        };
        use TokenKind::*;
        for (k, c) in [
            (Text, 0x000000),
            (Keyword, 0x0000FF),
            (Type, 0x267F99),
            (Property, 0x001080),
            (String, 0xA31515),
            (Number, 0x098658),
            (Value, 0x0070C1),
            (Symbol, 0x000000),
            (Comment, 0x008000),
            (Data, 0x808080),
            (ControlKeyword, 0xAF00DB),
            (Function, 0x795E26),
            (Method, 0x795E26),
            (Macro, 0x795E26),
            (Lifetime, 0x0000FF),
            (Attribute, 0x795E26),
            (Namespace, 0x267F99),
            (Variable, 0x001080),
            (Parameter, 0x001080),
            (Field, 0x001080),
            (EnumMember, 0x0070C1),
            (TypeParameter, 0x267F99),
            (Interface, 0x267F99),
            (Struct, 0x267F99),
            (Enum, 0x267F99),
            (Constant, 0x0070C1),
            (Operator, 0x000000),
            (Punctuation, 0x000000),
            (DocComment, 0x008000),
            (SelfKeyword, 0x0000FF),
            (Escape, 0xEE0000),
            (Label, 0x000000),
            (BuiltinType, 0x0000FF),
            (Tag, 0x800000),
            (TagAttribute, 0xE50000),
            (Heading, 0x800000),
            (Link, 0x006AB1),
            (Emphasis, 0x000000),
            (Strong, 0x000000),
            (Inserted, 0x098658),
            (Deleted, 0xA31515),
        ] {
            t.tokens[k as usize] = TokenStyle::plain(rgb(c));
        }
        t.markup_styles();
        t
    }

    /// VS Code's "Dark+".
    pub fn dark() -> Self {
        let mut t = EditorTheme {
            background: rgb(0x1E1E1E),
            foreground: rgb(0xD4D4D4),
            gutter_background: rgb(0x1E1E1E),
            line_number: rgb(0x858585),
            line_number_active: rgb(0xC6C6C6),
            current_line: rgb(0x282828),
            selection: rgb(0x264F78),
            selection_inactive: rgb(0x3A3D41),
            selection_highlight: rgb(0x343A40),
            find_match: rgb(0x613214),
            find_match_current: rgb(0x515C6A),
            word_highlight: rgb(0x4A4A4A),
            word_highlight_strong: rgb(0x0F3F5C),
            bracket_match: rgb(0x1C2B1C),
            bracket_match_border: rgb(0x888888),
            indent_guide: rgb(0x404040),
            indent_guide_active: rgb(0x707070),
            error: rgb(0xF14C4C),
            warning: rgb(0xCCA700),
            info: rgb(0x3794FF),
            hint: rgb(0xA0A0A0),
            mark_live: rgb(0x56B4E9),
            mark_borrow: rgb(0x2FBF8F),
            mark_borrow_mut: rgb(0xE69F00),
            mark_moved: rgb(0xE08CC0),
            inlay_foreground: rgb(0x969696),
            inlay_background: rgb(0x2C2C2C),
            popup_background: rgb(0x252526),
            popup_border: rgb(0x454545),
            popup_foreground: rgb(0xCCCCCC),
            popup_selected_background: rgb(0x04395E),
            popup_selected_foreground: rgb(0xFFFFFF),
            popup_match: rgb(0x18A3FF),
            popup_detail: rgb(0x9D9D9D),
            code_block_background: rgb(0x2D2D2D),
            link: rgb(0x3794FF),
            caret: rgb(0xAEAFAD),
            secondary_caret: rgb(0x8A8A8A),
            fold_marker: rgb(0xC5C5C5),
            folded_background: rgb(0x2A2D2E),
            minimap_slider: rgb(0x333333),
            overview_border: rgb(0x2B2B2B),
            overview_selection: rgb(0x707070),
            overview_find: rgb(0xD18616),
            whitespace: rgb(0x4B4B4B),
            sticky_background: rgb(0x252526),
            sticky_border: rgb(0x3C3C3C),
            bracket_pairs: [rgb(0xFFD700), rgb(0xDA70D6), rgb(0x179FFF)],
            tokens: [TokenStyle::plain(rgb(0xD4D4D4)); TokenKind::COUNT],
        };
        use TokenKind::*;
        for (k, c) in [
            (Text, 0xD4D4D4),
            (Keyword, 0x569CD6),
            (Type, 0x4EC9B0),
            (Property, 0x9CDCFE),
            (String, 0xCE9178),
            (Number, 0xB5CEA8),
            (Value, 0x4FC1FF),
            (Symbol, 0xD4D4D4),
            (Comment, 0x6A9955),
            (Data, 0x808080),
            (ControlKeyword, 0xC586C0),
            (Function, 0xDCDCAA),
            (Method, 0xDCDCAA),
            (Macro, 0xDCDCAA),
            (Lifetime, 0x569CD6),
            (Attribute, 0xDCDCAA),
            (Namespace, 0x4EC9B0),
            (Variable, 0x9CDCFE),
            (Parameter, 0x9CDCFE),
            (Field, 0x9CDCFE),
            (EnumMember, 0x4FC1FF),
            (TypeParameter, 0x4EC9B0),
            (Interface, 0xB8D7A3),
            (Struct, 0x4EC9B0),
            (Enum, 0x4EC9B0),
            (Constant, 0x4FC1FF),
            (Operator, 0xD4D4D4),
            (Punctuation, 0xD4D4D4),
            (DocComment, 0x6A9955),
            (SelfKeyword, 0x569CD6),
            (Escape, 0xD7BA7D),
            (Label, 0xC8C8C8),
            (BuiltinType, 0x569CD6),
            (Tag, 0x569CD6),
            (TagAttribute, 0x9CDCFE),
            (Heading, 0x569CD6),
            (Link, 0x3794FF),
            (Emphasis, 0xD4D4D4),
            (Strong, 0xD4D4D4),
            (Inserted, 0xB5CEA8),
            (Deleted, 0xCE9178),
        ] {
            t.tokens[k as usize] = TokenStyle::plain(rgb(c));
        }
        t.markup_styles();
        t
    }

    /// Bold headings and strong text, italic emphasis (as VS Code draws
    /// Markdown).
    fn markup_styles(&mut self) {
        self.tokens[TokenKind::Heading as usize].bold = true;
        self.tokens[TokenKind::Strong as usize].bold = true;
        self.tokens[TokenKind::Emphasis as usize].italic = true;
    }

    /// How `kind` is drawn.
    /// The high contrast look of the light or dark colors: a pure background, full strength
    /// numbers, guides, whitespace and brackets, and a visible frame on the caret's line.
    /// The color of a range mark: its role's (conflicts and related locations as errors and information), or its own.
    pub fn mark_color(&self, c: super::MarkColor) -> Color {
        use super::{MarkColor, MarkRole};
        match c {
            MarkColor::Rgb(c) => c,
            MarkColor::Role(MarkRole::Live) => self.mark_live,
            MarkColor::Role(MarkRole::BorrowShared) => self.mark_borrow,
            MarkColor::Role(MarkRole::BorrowMut) => self.mark_borrow_mut,
            MarkColor::Role(MarkRole::Moved) => self.mark_moved,
            MarkColor::Role(MarkRole::Conflict) => self.error,
            MarkColor::Role(MarkRole::Related) => self.info,
        }
    }

    pub fn high_contrast(dark: bool) -> Self {
        let mut t = if dark { Self::dark() } else { Self::light() };
        let (bg, fg, dim, accent) = if dark {
            (rgb(0x000000), rgb(0xFFFFFF), rgb(0xBFBFBF), rgb(0xFFFF00))
        } else {
            (rgb(0xFFFFFF), rgb(0x000000), rgb(0x404040), rgb(0x0F4A85))
        };
        // Guides and marks are quieter than the numbers (still 4.5:1 or better).
        let faint = if dark { rgb(0x808080) } else { rgb(0x6A6A6A) };
        t.background = bg;
        t.foreground = fg;
        t.gutter_background = bg;
        t.line_number = dim;
        t.line_number_active = fg;
        t.current_line = accent;
        t.indent_guide = faint;
        t.indent_guide_active = accent;
        t.bracket_match = bg;
        t.bracket_match_border = accent;
        t.whitespace = faint;
        t.fold_marker = fg;
        t.caret = fg;
        t.minimap_slider = if dark { rgb(0x2A2A2A) } else { rgb(0xD8D8D8) };
        t.overview_border = dim;
        t.selection = if dark { rgb(0x264F78) } else { rgb(0xADD6FF) };
        t
    }

    /// The caret line's band on a grid of cells, where it is filled rather than framed: the theme's
    /// `current_line` when text reads on it (4.5:1), else that color faded into the background until
    /// it does (the high contrast accents are frame colors, too bright to fill under text).
    pub fn current_line_band(&self) -> Color {
        use crate::styles::design::contrast_ratio;
        let reads = |c: Color| contrast_ratio(c, self.foreground) >= 4.5;
        if reads(self.current_line) {
            return self.current_line;
        }
        [0.35, 0.25, 0.15, 0.08]
            .into_iter()
            .map(|t| crate::graphics::blend_colors(self.background, self.current_line, t))
            .find(|&c| reads(c))
            .unwrap_or(self.background)
    }

    pub fn token_style(&self, kind: TokenKind) -> TokenStyle {
        self.tokens[kind as usize]
    }

    /// Changes how `kind` is drawn.
    pub fn set_token_style(&mut self, kind: TokenKind, style: TokenStyle) {
        self.tokens[kind as usize] = style;
    }

    /// The color of a severity's squiggle, gutter and ruler marks.
    pub fn severity_color(&self, s: super::DiagnosticSeverity) -> Color {
        match s {
            super::DiagnosticSeverity::Error => self.error,
            super::DiagnosticSeverity::Warning => self.warning,
            super::DiagnosticSeverity::Info => self.info,
            super::DiagnosticSeverity::Hint => self.hint,
        }
    }

    /// The color of a completion kind's icon.
    pub fn completion_kind_color(&self, k: CompletionEntryKind) -> Color {
        let dark = matches!(self.background, crate::types::Color::Rgb(r, g, b) if (r as u32 + g as u32 + b as u32) < 384);
        use CompletionEntryKind::*;
        let (l, d) = match k {
            Method | Function | Constructor => (0x652D90, 0xB180D7),
            Field | Variable | Property | Value | Reference => (0x007ACC, 0x75BEFF),
            Class | Struct | Enum | Event | Operator | Table | View => (0xD67E00, 0xEE9D28),
            Key => (0xA67C00, 0xE0B000),
            EnumMember | Constant => (0x007ACC, 0x75BEFF),
            Interface | TypeParameter => (0x007ACC, 0x75BEFF),
            _ => (0x424242, 0xC5C5C5),
        };
        rgb(if dark { d } else { l })
    }
}
