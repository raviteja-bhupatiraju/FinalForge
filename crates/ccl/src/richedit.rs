//! `RichEdit`: text with character styles (font, size, bold, italic,
//! underline, strike-out, color) and paragraph formatting (alignment,
//! indent, bullets), drawn by CCL: word wrap, the caret and selection,
//! undo, the clipboard, and RTF to load and save (`load_rtf`/`rtf`, or a
//! file).  As in Delphi, `SelAttributes` styles the selection (or what is
//! typed next), `Paragraph` the paragraphs it touches, and `Lines` is the
//! plain text.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, EditCommand, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::stdctrls::ScrollStyle;
use crate::types::*;

/// A character style (`TTextAttributes`); empty name / zero size: the
/// control's font.
#[derive(Clone, Debug, PartialEq)]
pub struct TextAttributes {
    pub name: String,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike_out: bool,
    pub color: Color,
}

impl Default for TextAttributes {
    fn default() -> Self {
        TextAttributes {
            name: String::new(),
            size: 0,
            bold: false,
            italic: false,
            underline: false,
            strike_out: false,
            color: Color::DEFAULT,
        }
    }
}

impl TextAttributes {
    /// The font this style draws with, on `base`.
    pub fn font(&self, base: &Font) -> Font {
        let mut f = base.clone();
        if !self.name.is_empty() {
            f.name = self.name.clone();
        }
        if self.size > 0 {
            f.size = self.size;
        }
        let mut styles = Vec::new();
        for (on, s) in [
            (self.bold, FontStyle::Bold),
            (self.italic, FontStyle::Italic),
            (self.underline, FontStyle::Underline),
            (self.strike_out, FontStyle::StrikeOut),
        ] {
            if on {
                styles.push(s);
            }
        }
        f.style = EnumSet::of(&styles);
        if self.color != Color::DEFAULT {
            f.color = self.color;
        }
        f
    }
}

crate::ccl_enum! {
    /// `Numbering` (`TNumberingStyle`): a paragraph's bullet or number.
    #[derive(Default)]
    pub enum NumberingStyle {
        #[default]
        None => "nsNone",
        Bullet => "nsBullet",
        Arabic => "nsArabicNumbers",
        LoLetter => "nsLoCaseLetter",
        HiLetter => "nsUpCaseLetter",
        LoRoman => "nsLoCaseRoman",
        HiRoman => "nsUpCaseRoman",
    }
}

crate::ccl_enum! {
    /// `TSearchType`: how [`RichEdit::find_text`] matches.
    pub enum SearchType {
        MatchCase => "stMatchCase",
        WholeWord => "stWholeWord",
    }
}

/// `OnLinkClick`: a detected URL was clicked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkClickArgs {
    pub url: String,
    /// Set by the handler when it opened the link.
    pub handled: bool,
}

fn roman(mut n: usize, upper: bool) -> String {
    let table = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (v, r) in table {
        while n >= v {
            out.push_str(r);
            n -= v;
        }
    }
    if upper { out.to_uppercase() } else { out }
}

impl NumberingStyle {
    /// The marker of the `n`th (from 1) numbered paragraph.
    pub fn marker(self, n: usize) -> String {
        let letter = |up: bool| {
            let c = (b'a' + ((n - 1) % 26) as u8) as char;
            if up { c.to_ascii_uppercase() } else { c }
        };
        match self {
            NumberingStyle::None => String::new(),
            NumberingStyle::Bullet => "•".into(),
            NumberingStyle::Arabic => format!("{n}."),
            NumberingStyle::LoLetter => format!("{})", letter(false)),
            NumberingStyle::HiLetter => format!("{})", letter(true)),
            NumberingStyle::LoRoman => format!("{}.", roman(n, false)),
            NumberingStyle::HiRoman => format!("{}.", roman(n, true)),
        }
    }
}

/// A paragraph's format (`TParaAttributes`).
#[derive(Clone, Debug, PartialEq)]
pub struct ParaAttributes {
    pub alignment: Alignment,
    /// Pixels: the first line's indent, the others', the right margin.
    pub first_indent: i32,
    pub left_indent: i32,
    pub right_indent: i32,
    /// `Numbering = nsBullet`.
    pub bullet: bool,
    /// `Numbering`: numbers (`nsArabicNumbers`...) count the paragraphs
    /// in a row that have the same style.
    pub numbering: NumberingStyle,
}

impl ParaAttributes {
    /// The numbering in effect (`bullet` is `nsBullet`).
    pub fn numbering_style(&self) -> NumberingStyle {
        if self.bullet && self.numbering == NumberingStyle::None {
            NumberingStyle::Bullet
        } else {
            self.numbering
        }
    }
}

impl Default for ParaAttributes {
    fn default() -> Self {
        ParaAttributes {
            alignment: Alignment::LeftJustify,
            first_indent: 0,
            left_indent: 0,
            right_indent: 0,
            bullet: false,
            numbering: NumberingStyle::None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Para {
    /// Each char with its style (an index into `Doc::styles`).
    chars: Vec<(char, u16)>,
    attrs: ParaAttributes,
}

/// The most bytes the undo steps may hold.
const UNDO_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
struct Doc {
    paras: Vec<Para>,
    styles: Vec<TextAttributes>,
}

impl Default for Doc {
    fn default() -> Self {
        Doc {
            paras: vec![Para::default()],
            styles: vec![TextAttributes::default()],
        }
    }
}

impl Doc {
    fn style_index(&mut self, a: &TextAttributes) -> u16 {
        match self.styles.iter().position(|s| s == a) {
            Some(i) => i as u16,
            None => {
                self.styles.push(a.clone());
                (self.styles.len() - 1) as u16
            }
        }
    }
    fn plain(&self) -> String {
        self.paras
            .iter()
            .map(|p| p.chars.iter().map(|c| c.0).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// A place in the text: paragraph and char.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct RichPos {
    pub para: usize,
    pub offset: usize,
}

/// One laid-out line.
#[derive(Clone, Debug)]
struct Line {
    para: usize,
    start: usize,
    end: usize,
    y: i32,
    height: i32,
    /// Where the text starts.
    x: i32,
}

/// What an edit was, for joining keystrokes into one undo step.
#[derive(Debug, Clone, Copy, PartialEq)]
enum EditKind {
    Typing,
    Deleting,
}

/// `RichEdit`.
#[derive(Debug)]
pub struct RichEdit {
    pub(crate) ctl: ControlBase,
    doc: Doc,
    caret: RichPos,
    anchor: RichPos,
    /// The style typed text gets when there is no selection to style.
    typing: Option<TextAttributes>,
    read_only: bool,
    word_wrap: bool,
    plain_text: bool,
    scroll: i32,
    undo: Vec<(Doc, RichPos)>,
    redo: Vec<(Doc, RichPos)>,
    /// The last typing or deleting edit (where it left the caret, and
    /// when), which the next one of its kind joins in one undo step.
    last_edit: Option<(EditKind, RichPos, Instant)>,
    /// Laid-out lines (for the width and the font they were made with).
    layout: RefCell<Option<(i32, Vec<Line>)>>,
    /// The caret's rectangle as last painted (for an input method's window).
    caret_rect: Cell<Option<Rect>>,
    /// The x the caret keeps moving up and down.
    goal_x: Option<i32>,
    dragging: bool,
    pub(crate) scroll_bars: ScrollStyle,
    pub(crate) hide_selection: bool,
    pub(crate) max_length: i32,
    pub(crate) alignment: Alignment,
    pub(crate) zoom: i32,
    pub(crate) auto_url_detect: bool,
    pub on_change: Event<()>,
    pub on_selection_change: Event<()>,
    /// `OnLinkClick`: a URL was clicked (`AutoURLDetect`).
    pub on_link_click: Event<LinkClickArgs>,
}

impl Default for RichEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 89);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        RichEdit {
            ctl,
            doc: Doc::default(),
            caret: RichPos::default(),
            anchor: RichPos::default(),
            typing: None,
            read_only: false,
            word_wrap: true,
            plain_text: false,
            scroll: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            layout: RefCell::new(None),
            caret_rect: Cell::new(None),
            goal_x: None,
            dragging: false,
            scroll_bars: ScrollStyle::Vertical,
            hide_selection: true,
            max_length: 0,
            alignment: Alignment::LeftJustify,
            zoom: 100,
            auto_url_detect: false,
            on_change: Event::new(),
            on_selection_change: Event::new(),
            on_link_click: Event::new(),
        }
    }
}

const PAD: i32 = 3;
const BAR: i32 = 12;

impl RichEdit {
    crate::property! {
        /// `ReadOnly`.
        read_only, set_read_only: bool;
        /// `PlainText`: files load and save as plain text.
        plain_text, set_plain_text: bool;
    }
    pub fn word_wrap(&self) -> bool {
        self.word_wrap
    }
    pub fn set_word_wrap(&mut self, v: bool) {
        self.word_wrap = v;
        self.relayout();
    }
    fn relayout(&mut self) {
        *self.layout.borrow_mut() = None;
        self.ctl.invalidate();
    }
    /// `ScrollBars`: `ssNone`/`ssHorizontal` show no vertical bar.
    pub fn scroll_bars(&self) -> ScrollStyle {
        self.scroll_bars
    }
    pub fn set_scroll_bars(&mut self, v: ScrollStyle) {
        self.scroll_bars = v;
        self.relayout();
    }
    fn bar_width(&self) -> i32 {
        if matches!(
            self.scroll_bars,
            ScrollStyle::None | ScrollStyle::Horizontal | ScrollStyle::AutoHorizontal
        ) {
            0
        } else {
            BAR
        }
    }
    /// `HideSelection`: the selection shows only while focused.
    pub fn hide_selection(&self) -> bool {
        self.hide_selection
    }
    pub fn set_hide_selection(&mut self, v: bool) {
        self.hide_selection = v;
        self.ctl.invalidate();
    }
    /// `MaxLength`: the most characters the user can enter (0: no limit).
    pub fn max_length(&self) -> i32 {
        self.max_length
    }
    pub fn set_max_length(&mut self, v: i32) {
        self.max_length = v;
    }
    /// `Alignment`: the alignment of every paragraph.
    pub fn alignment(&self) -> Alignment {
        self.alignment
    }
    pub fn set_alignment(&mut self, a: Alignment) {
        self.alignment = a;
        for p in &mut self.doc.paras {
            p.attrs.alignment = a;
        }
        self.relayout();
    }
    /// `Zoom`: the text's scale in percent.
    pub fn zoom(&self) -> i32 {
        self.zoom
    }
    pub fn set_zoom(&mut self, z: i32) {
        self.zoom = z.clamp(10, 500);
        self.relayout();
    }
    /// `AutoURLDetect`: URLs show as links and fire `OnLinkClick`.
    pub fn auto_url_detect(&self) -> bool {
        self.auto_url_detect
    }
    pub fn set_auto_url_detect(&mut self, v: bool) {
        self.auto_url_detect = v;
        self.ctl.invalidate();
    }
    /// `DefAttributes`: the style of text without one of its own.
    pub fn def_attributes(&self) -> TextAttributes {
        self.doc.styles[0].clone()
    }
    pub fn set_def_attributes(&mut self, a: TextAttributes) {
        self.doc.styles[0] = a;
        self.relayout();
    }
    /// `SelStart := i`: the caret to `i`, nothing selected.
    pub fn set_sel_start(&mut self, i: usize) {
        self.select(i, 0);
    }
    /// `SelLength := n`.
    pub fn set_sel_length(&mut self, n: usize) {
        let s = self.sel_start();
        self.select(s, n);
    }
    /// `FindText`: where `search` first occurs in `start..start + length`
    /// of the plain text (a paragraph break counts one), or -1.
    pub fn find_text(
        &self,
        search: &str,
        start: usize,
        length: usize,
        options: EnumSet<SearchType>,
    ) -> i32 {
        let text: Vec<char> = self.text().chars().collect();
        let needle: Vec<char> = search.chars().collect();
        if needle.is_empty() {
            return -1;
        }
        let case = options.contains(SearchType::MatchCase);
        let fold = |c: char| {
            if case {
                c
            } else {
                c.to_lowercase().next().unwrap_or(c)
            }
        };
        let end = start.saturating_add(length).min(text.len());
        let is_w = |c: char| c.is_alphanumeric() || c == '_';
        let mut i = start;
        while i + needle.len() <= end {
            if text[i..i + needle.len()]
                .iter()
                .zip(&needle)
                .all(|(a, b)| fold(*a) == fold(*b))
            {
                let whole = !options.contains(SearchType::WholeWord)
                    || ((i == 0 || !is_w(text[i - 1]))
                        && text.get(i + needle.len()).is_none_or(|c| !is_w(*c)));
                if whole {
                    return i as i32;
                }
            }
            i += 1;
        }
        -1
    }
    /// The URL at `p`, if `AutoURLDetect` finds one there.
    pub fn url_at(&self, p: RichPos) -> Option<String> {
        self.urls(p.para)
            .into_iter()
            .find(|(a, b)| (*a..*b).contains(&p.offset))
            .map(|(a, b)| {
                self.doc.paras[p.para].chars[a..b]
                    .iter()
                    .map(|c| c.0)
                    .collect()
            })
    }
    /// The URLs of paragraph `pi` as char ranges.
    fn urls(&self, pi: usize) -> Vec<(usize, usize)> {
        let chars = &self.doc.paras[pi].chars;
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            if i > 0 && !chars[i - 1].0.is_whitespace() {
                i += 1;
                continue;
            }
            let rest: String = chars[i..chars.len().min(i + 8)]
                .iter()
                .map(|c| c.0.to_ascii_lowercase())
                .collect();
            if ["http://", "https://", "ftp://", "mailto:", "www."]
                .iter()
                .any(|p| rest.starts_with(p))
            {
                let mut j = i;
                while j < chars.len() && !chars[j].0.is_whitespace() {
                    j += 1;
                }
                // Trailing punctuation is not part of it.
                while j > i
                    && matches!(
                        chars[j - 1].0,
                        '.' | ',' | ';' | ':' | ')' | '!' | '?' | '"' | '\''
                    )
                {
                    j -= 1;
                }
                out.push((i, j));
                i = j;
            } else {
                i += 1;
            }
        }
        out
    }
    /// `CopyToClipboard`.
    pub fn copy_to_clipboard(&self, app: &mut App) {
        let t = self.selected_text();
        if !t.is_empty() {
            app.set_clipboard_text(&t);
        }
    }
    /// `CutToClipboard`.
    pub fn cut_to_clipboard(&mut self, app: &mut App) {
        if !self.read_only {
            self.copy_to_clipboard(app);
            self.delete_selection(app);
        }
    }
    /// `PasteFromClipboard`.
    pub fn paste_from_clipboard(&mut self, app: &mut App) {
        let t = app.clipboard_text();
        if !t.is_empty() {
            self.insert_text(app, &t);
        }
    }
    /// `ClearSelection`.
    pub fn clear_selection(&mut self, app: &mut App) {
        self.delete_selection(app);
    }
    /// `ClearUndo`.
    pub fn clear_undo(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
    }
    /// The marker (bullet or number) of paragraph `pi`.
    fn marker(&self, pi: usize) -> Option<String> {
        let style = self.doc.paras[pi].attrs.numbering_style();
        if style == NumberingStyle::None {
            return None;
        }
        let n = 1 + self.doc.paras[..pi]
            .iter()
            .rev()
            .take_while(|p| p.attrs.numbering_style() == style)
            .count();
        Some(style.marker(n))
    }
    /// `Print`: the text on the printer, in pages, titled `caption`.
    pub fn print(&self, caption: &str) -> Result<(), String> {
        crate::printers::printer(|pr| {
            pr.title = caption.to_string();
            let margin = 48;
            let (pw, ph) = (pr.page_width(), pr.page_height());
            let metrics = crate::printers::PrinterCanvas::default();
            let lines = self.layout_lines(&metrics, (pw - 2 * margin).max(50));
            pr.begin_doc();
            let mut top = 0;
            for l in &lines {
                if l.y + l.height - top > ph - 2 * margin {
                    pr.new_page();
                    top = l.y;
                }
                let c = pr.canvas();
                let y = margin + l.y - top;
                if l.start == 0
                    && let Some(m) = self.marker(l.para)
                {
                    let w = c.text_width(&format!("{m}  "), &self.ctl.font);
                    c.text_out(
                        Point::new(margin + l.x - PAD - w, y),
                        &m,
                        &self.ctl.font,
                        Color::WINDOW_TEXT,
                    );
                }
                let p = &self.doc.paras[l.para];
                let mut x = margin + l.x - PAD;
                let mut i = l.start;
                while i < l.end {
                    let st = p.chars[i].1;
                    let mut j = i;
                    while j < l.end && p.chars[j].1 == st {
                        j += 1;
                    }
                    let font = self.font_of(st);
                    let text = run_text(&p.chars[i..j]);
                    let color = if font.color == Color::DEFAULT {
                        Color::WINDOW_TEXT
                    } else {
                        font.color
                    };
                    let th = c.text_height(&font);
                    c.text_out(Point::new(x, y + l.height - th), &text, &font, color);
                    x += c.text_width(&text, &font);
                    i = j;
                }
            }
            pr.end_doc()
        })
    }

    // ---- text -----------------------------------------------------------------

    /// The plain text (paragraphs joined by `\n`).
    pub fn text(&self) -> String {
        self.doc.plain()
    }
    /// Replaces everything with plain text in the control's font.
    pub fn set_text(&mut self, t: &str) {
        let paras = t
            .replace("\r\n", "\n")
            .split('\n')
            .map(|l| Para {
                chars: l.chars().map(|c| (c, 0)).collect(),
                attrs: ParaAttributes::default(),
            })
            .collect();
        self.doc = Doc {
            paras,
            styles: vec![TextAttributes::default()],
        };
        self.caret = RichPos::default();
        self.anchor = self.caret;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.scroll = 0;
        self.relayout();
    }
    /// `Lines`: the paragraphs as plain text.
    pub fn lines(&self) -> Vec<String> {
        self.doc
            .paras
            .iter()
            .map(|p| p.chars.iter().map(|c| c.0).collect())
            .collect()
    }
    pub fn paragraph_count(&self) -> usize {
        self.doc.paras.len()
    }
    /// Offsets in the plain text (a paragraph break counts one).
    fn to_offset(&self, p: RichPos) -> usize {
        self.doc.paras[..p.para]
            .iter()
            .map(|q| q.chars.len() + 1)
            .sum::<usize>()
            + p.offset
    }
    fn pos_at_offset(&self, mut o: usize) -> RichPos {
        for (i, p) in self.doc.paras.iter().enumerate() {
            if o <= p.chars.len() {
                return RichPos { para: i, offset: o };
            }
            o -= p.chars.len() + 1;
        }
        self.end()
    }
    fn end(&self) -> RichPos {
        let last = self.doc.paras.len() - 1;
        RichPos {
            para: last,
            offset: self.doc.paras[last].chars.len(),
        }
    }
    /// `SelStart`.
    pub fn sel_start(&self) -> usize {
        self.to_offset(self.caret.min(self.anchor))
    }
    /// `SelLength`.
    pub fn sel_length(&self) -> usize {
        self.to_offset(self.caret.max(self.anchor)) - self.sel_start()
    }
    /// Selects `len` chars from `start` (the caret at the end).
    pub fn select(&mut self, start: usize, len: usize) {
        self.anchor = self.pos_at_offset(start);
        self.caret = self.pos_at_offset(start.saturating_add(len));
        self.typing = None;
        self.last_edit = None;
        self.ctl.invalidate();
    }
    pub fn select_all(&mut self) {
        self.anchor = RichPos::default();
        self.caret = self.end();
        self.last_edit = None;
        self.ctl.invalidate();
    }
    pub fn caret(&self) -> RichPos {
        self.caret
    }
    fn range(&self) -> (RichPos, RichPos) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    /// `SelText`.
    pub fn selected_text(&self) -> String {
        let (a, b) = self.range();
        let mut out = String::new();
        for (i, p) in self
            .doc
            .paras
            .iter()
            .enumerate()
            .take(b.para.saturating_add(1))
            .skip(a.para)
        {
            let from = if i == a.para { a.offset } else { 0 };
            let to = if i == b.para { b.offset } else { p.chars.len() };
            out.extend(p.chars[from..to].iter().map(|c| c.0));
            if i != b.para {
                out.push('\n');
            }
        }
        out
    }

    // ---- editing ----------------------------------------------------------------

    /// The bytes the undo steps hold (an estimate: 8 per character).
    fn undo_bytes(&self) -> usize {
        self.undo
            .iter()
            .map(|(d, _)| {
                d.paras
                    .iter()
                    .map(|p| p.chars.len() * 8 + 64)
                    .sum::<usize>()
            })
            .sum()
    }

    /// The position one grapheme cluster back / forward within `c`'s paragraph (EDITOR-12).
    fn prev_cluster(&self, c: RichPos) -> usize {
        let ch = &self.doc.paras[c.para].chars;
        crate::graphemes::prev_boundary_by(ch.len(), |i| ch[i].0, c.offset)
    }

    fn next_cluster(&self, c: RichPos) -> usize {
        let ch = &self.doc.paras[c.para].chars;
        crate::graphemes::next_boundary_by(ch.len(), |i| ch[i].0, c.offset)
    }

    fn checkpoint(&mut self) {
        self.undo.push((self.doc.clone(), self.caret));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        while self.undo.len() > 1 && self.undo_bytes() > UNDO_BYTES {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_edit = None;
    }
    /// A checkpoint for a keystroke, unless it carries on the last one:
    /// the same kind, from where that left the caret, within a second,
    /// in the same style, and (typing) not ending a word.
    fn checkpoint_for(&mut self, kind: EditKind, ch: Option<char>) {
        let (a, b) = self.range();
        let is_w = |c: char| c.is_alphanumeric() || c == '_';
        let word_end = ch.is_some_and(|c| !is_w(c))
            && a.offset > 0
            && is_w(self.doc.paras[a.para].chars[a.offset - 1].0);
        let joins = a == b
            && !word_end
            && self.typing.is_none()
            && self.last_edit.is_some_and(|(k, at, t)| {
                k == kind && at == a && t.elapsed() < Duration::from_secs(1)
            });
        if !joins {
            self.checkpoint();
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    /// Undoes the last edit. Callable by code on a read-only control (only
    /// the keyboard shortcut honors `read_only`).
    pub fn undo(&mut self) {
        if let Some((d, c)) = self.undo.pop() {
            self.redo
                .push((std::mem::replace(&mut self.doc, d), self.caret));
            self.caret = c;
            self.anchor = c;
            self.last_edit = None;
            self.relayout();
        }
    }
    /// Redoes the last undone edit (see [`undo`](Self::undo) for `read_only`).
    pub fn redo(&mut self) {
        if let Some((d, c)) = self.redo.pop() {
            self.undo
                .push((std::mem::replace(&mut self.doc, d), self.caret));
            self.caret = c;
            self.anchor = c;
            self.last_edit = None;
            self.relayout();
        }
    }
    fn delete_range(&mut self, a: RichPos, b: RichPos) {
        if a == b {
            return;
        }
        if a.para == b.para {
            self.doc.paras[a.para].chars.drain(a.offset..b.offset);
        } else {
            let tail: Vec<(char, u16)> = self.doc.paras[b.para].chars[b.offset..].to_vec();
            self.doc.paras[a.para].chars.truncate(a.offset);
            self.doc.paras[a.para].chars.extend(tail);
            self.doc.paras.drain(a.para + 1..=b.para);
        }
        self.caret = a;
        self.anchor = a;
    }
    /// The style at the caret (of the char before it).
    fn style_at(&self, p: RichPos) -> u16 {
        let para = &self.doc.paras[p.para];
        if p.offset > 0 {
            para.chars[p.offset - 1].1
        } else {
            para.chars.first().map_or(0, |c| c.1)
        }
    }
    /// Types `s` over the selection, in the typing style.
    pub fn insert_text(&mut self, app: &mut App, s: &str) {
        self.insert(app, s, false);
    }
    /// Inserts `s`; `typed` (a keystroke) joins the typing before it in
    /// one undo step, anything else is a step of its own.
    fn insert(&mut self, app: &mut App, s: &str, typed: bool) {
        if self.read_only {
            return;
        }
        if typed {
            self.checkpoint_for(EditKind::Typing, s.chars().next());
        } else {
            self.checkpoint();
        }
        let (a, b) = self.range();
        let mut s = s.replace("\r\n", "\n");
        if self.max_length > 0 {
            let room = (self.max_length as usize + (self.to_offset(b) - self.to_offset(a)))
                .saturating_sub(self.text().chars().count());
            s = s.chars().take(room).collect();
            if s.is_empty() {
                return;
            }
        }
        let s = s.as_str();
        let style = match self.typing.take() {
            Some(t) => self.doc.style_index(&t),
            None => self.style_at(a),
        };
        self.delete_range(a, b);
        let mut pos = self.caret;
        for (i, line) in s.replace("\r\n", "\n").split('\n').enumerate() {
            if i > 0 {
                let rest: Vec<(char, u16)> = self.doc.paras[pos.para].chars.split_off(pos.offset);
                let attrs = self.doc.paras[pos.para].attrs.clone();
                self.doc
                    .paras
                    .insert(pos.para + 1, Para { chars: rest, attrs });
                pos = RichPos {
                    para: pos.para + 1,
                    offset: 0,
                };
            }
            let chars: Vec<(char, u16)> = line
                .chars()
                .filter(|c| *c == '\t' || !c.is_control())
                .map(|c| (c, style))
                .collect();
            let n = chars.len();
            self.doc.paras[pos.para]
                .chars
                .splice(pos.offset..pos.offset, chars);
            pos.offset += n;
        }
        self.caret = pos;
        self.anchor = pos;
        if typed {
            self.last_edit = Some((EditKind::Typing, pos, Instant::now()));
        }
        self.changed(app);
    }
    fn changed(&mut self, app: &mut App) {
        self.relayout();
        self.goal_x = None;
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// `ClearSelection`.
    pub fn delete_selection(&mut self, app: &mut App) {
        let (a, b) = self.range();
        if a != b && !self.read_only {
            self.checkpoint();
            self.delete_range(a, b);
            self.changed(app);
        }
    }

    // ---- attributes ----------------------------------------------------------

    /// `SelAttributes`: the style at the caret (or of the selection's
    /// start).
    pub fn sel_attributes(&self) -> TextAttributes {
        if let Some(t) = &self.typing {
            return t.clone();
        }
        let (a, b) = self.range();
        let i = if a != b {
            self.doc.paras[a.para]
                .chars
                .get(a.offset)
                .map_or(self.style_at(a), |c| c.1)
        } else {
            self.style_at(a)
        };
        self.doc.styles[i as usize].clone()
    }
    /// Changes the selection's style (`SelAttributes.Style := ...`); with
    /// no selection, what is typed next.
    pub fn set_sel_attributes(&mut self, app: &mut App, change: impl Fn(&mut TextAttributes)) {
        let (a, b) = self.range();
        if a == b {
            let mut t = self.sel_attributes();
            change(&mut t);
            self.typing = Some(t);
            return;
        }
        self.checkpoint();
        for i in a.para..=b.para {
            let len = self.doc.paras[i].chars.len();
            let from = if i == a.para { a.offset } else { 0 };
            let to = if i == b.para { b.offset } else { len };
            for k in from..to {
                let mut st = self.doc.styles[self.doc.paras[i].chars[k].1 as usize].clone();
                change(&mut st);
                let idx = self.doc.style_index(&st);
                self.doc.paras[i].chars[k].1 = idx;
            }
        }
        self.changed(app);
    }
    /// `Paragraph`: the format of the caret's paragraph.
    pub fn paragraph(&self) -> ParaAttributes {
        self.doc.paras[self.caret.para].attrs.clone()
    }
    /// Changes the format of the paragraphs the selection touches (callable by code
    /// when read-only; only the keyboard shortcuts are blocked).
    pub fn set_paragraph(&mut self, app: &mut App, change: impl Fn(&mut ParaAttributes)) {
        self.checkpoint();
        let (a, b) = self.range();
        for para in &mut self.doc.paras[a.para..=b.para] {
            change(&mut para.attrs);
        }
        self.changed(app);
    }

    // ---- RTF -------------------------------------------------------------------

    /// The text as RTF.
    pub fn rtf(&self) -> String {
        let mut fonts: Vec<String> = vec![if self.ctl.font.name.is_empty()
            || self.ctl.font.name == "default"
        {
            "Segoe UI".into()
        } else {
            self.ctl.font.name.clone()
        }];
        let mut colors: Vec<(u8, u8, u8)> = Vec::new();
        for s in &self.doc.styles {
            if !s.name.is_empty() && !fonts.contains(&s.name) {
                fonts.push(s.name.clone());
            }
            if let Some(rgb) = rgb_of(s.color)
                && !colors.contains(&rgb)
            {
                colors.push(rgb);
            }
        }
        let base_size = if self.ctl.font.size > 0 {
            self.ctl.font.size
        } else {
            9
        };
        let mut out = String::from("{\\rtf1\\ansi\\deff0{\\fonttbl");
        for (i, f) in fonts.iter().enumerate() {
            out.push_str(&format!("{{\\f{i} {f};}}"));
        }
        out.push('}');
        if !colors.is_empty() {
            out.push_str("{\\colortbl ;");
            for (r, g, b) in &colors {
                out.push_str(&format!("\\red{r}\\green{g}\\blue{b};"));
            }
            out.push('}');
        }
        out.push('\n');
        for (pi, p) in self.doc.paras.iter().enumerate() {
            out.push_str("\\pard");
            match p.attrs.alignment {
                Alignment::Center => out.push_str("\\qc"),
                Alignment::RightJustify => out.push_str("\\qr"),
                Alignment::LeftJustify => {}
            }
            let tw = |px: i32| px * 15;
            if p.attrs.left_indent != 0 {
                out.push_str(&format!("\\li{}", tw(p.attrs.left_indent)));
            }
            if p.attrs.first_indent != 0 {
                out.push_str(&format!("\\fi{}", tw(p.attrs.first_indent)));
            }
            if p.attrs.right_indent != 0 {
                out.push_str(&format!("\\ri{}", tw(p.attrs.right_indent)));
            }
            match p.attrs.numbering_style() {
                NumberingStyle::None => {}
                NumberingStyle::Bullet => {
                    out.push_str("{\\pntext\\'95\\tab}{\\*\\pn\\pnlvlblt{\\pntxtb\\'95}}")
                }
                n => {
                    let kind = match n {
                        NumberingStyle::LoLetter => "pnlcltr",
                        NumberingStyle::HiLetter => "pnucltr",
                        NumberingStyle::LoRoman => "pnlcrm",
                        NumberingStyle::HiRoman => "pnucrm",
                        _ => "pndec",
                    };
                    out.push_str(&format!("{{\\*\\pn\\pnlvlbody\\{kind}}}"));
                }
            }
            // The runs start with `{`, which ends the control words.
            let mut i = 0;
            while i < p.chars.len() {
                let st = p.chars[i].1;
                let mut j = i;
                while j < p.chars.len() && p.chars[j].1 == st {
                    j += 1;
                }
                let s = &self.doc.styles[st as usize];
                let f = if s.name.is_empty() {
                    0
                } else {
                    fonts.iter().position(|n| *n == s.name).unwrap_or(0)
                };
                let size = if s.size > 0 { s.size } else { base_size };
                let cf = rgb_of(s.color)
                    .and_then(|c| colors.iter().position(|x| *x == c))
                    .map_or(0, |k| k + 1);
                out.push_str(&format!("{{\\f{f}\\fs{}", size * 2));
                for (on, w) in [
                    (s.bold, "\\b"),
                    (s.italic, "\\i"),
                    (s.underline, "\\ul"),
                    (s.strike_out, "\\strike"),
                ] {
                    if on {
                        out.push_str(w);
                    }
                }
                if cf > 0 {
                    out.push_str(&format!("\\cf{cf}"));
                }
                out.push(' ');
                for (c, _) in &p.chars[i..j] {
                    match c {
                        '\\' | '{' | '}' => {
                            out.push('\\');
                            out.push(*c);
                        }
                        '\t' => out.push_str("\\tab "),
                        c if (*c as u32) < 128 => out.push(*c),
                        c => {
                            // Unicode, with `?` for readers without.
                            let mut buf = [0u16; 2];
                            for u in c.encode_utf16(&mut buf) {
                                out.push_str(&format!("\\u{}?", *u as i16));
                            }
                        }
                    }
                }
                out.push('}');
                i = j;
            }
            if pi + 1 < self.doc.paras.len() {
                out.push_str("\\par\n");
            }
        }
        out.push('}');
        out
    }

    /// Loads RTF (the common subset: fonts, colors, sizes, bold, italic,
    /// underline, strike-out, alignment, indents, bullets, `\par`, `\line`,
    /// `\tab`, `\'hh` and `\u`).  Not RTF: as plain text.
    pub fn load_rtf(&mut self, rtf: &str) {
        // With `richtext` the fuller reader: Word's lists, tables as tab-separated
        // rows, hyperlinks (blue, underlined), special characters and code pages.
        #[cfg(feature = "richtext")]
        let parsed = crate::extra::richtext::rtf_read::parse(rtf)
            .ok()
            .map(|d| doc_from_rtf(&d, self.ctl.font.size.max(1)));
        #[cfg(not(feature = "richtext"))]
        let parsed = parse_rtf(rtf, self.ctl.font.size.max(1));
        let Some(doc) = parsed else {
            self.set_text(rtf);
            return;
        };
        self.doc = doc;
        self.caret = RichPos::default();
        self.anchor = self.caret;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.relayout();
    }

    /// `Lines.LoadFromFile`: RTF unless `PlainText` (or not RTF).
    pub fn load_from_file(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8(bytes)
            .unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect());
        if self.plain_text || !text.trim_start().starts_with("{\\rtf") {
            self.set_text(&text);
        } else {
            self.load_rtf(&text);
        }
        Ok(())
    }

    /// `Lines.SaveToFile`: RTF unless `PlainText` (or a `.txt` name).
    pub fn save_to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        let txt = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
        std::fs::write(
            path,
            if self.plain_text || txt {
                self.text()
            } else {
                self.rtf()
            },
        )
    }

    // ---- layout -------------------------------------------------------------------

    fn font_of(&self, style: u16) -> Font {
        let mut f = self.doc.styles[style as usize].font(&self.ctl.font);
        if self.zoom != 100 {
            let size = if f.size > 0 { f.size } else { 9 };
            f.size = (size * self.zoom / 100).max(1);
        }
        f
    }
    fn text_width(&self) -> i32 {
        (self.ctl.width() - 2 * PAD - self.bar_width()).max(10)
    }
    /// The width of `chars[from..to]` of paragraph `p`.
    fn span_width(&self, m: &dyn TextMetrics, p: usize, from: usize, to: usize) -> i32 {
        let chars = &self.doc.paras[p].chars;
        let mut w = 0;
        let mut i = from;
        while i < to {
            let st = chars[i].1;
            let mut j = i;
            while j < to && chars[j].1 == st {
                j += 1;
            }
            let s: String = chars[i..j]
                .iter()
                .map(|c| if c.0 == '\t' { ' ' } else { c.0 })
                .collect();
            let font = self.font_of(st);
            w += m.text_width(&s, &font)
                + chars[i..j].iter().filter(|c| c.0 == '\t').count() as i32
                    * m.text_width("    ", &font);
            i = j;
        }
        w
    }
    fn line_height(&self, m: &dyn TextMetrics, p: usize, from: usize, to: usize) -> i32 {
        let chars = &self.doc.paras[p].chars;
        let styles: Vec<u16> = if from < to {
            chars[from..to].iter().map(|c| c.1).collect()
        } else {
            vec![
                chars
                    .get(from.saturating_sub(1))
                    .or(chars.first())
                    .map_or(0, |c| c.1),
            ]
        };
        let mut h = 0;
        let mut seen = Vec::new();
        for s in styles {
            if !seen.contains(&s) {
                seen.push(s);
                h = h.max(m.text_height(&self.font_of(s)));
            }
        }
        h.max(1)
    }
    fn lines_for(&self, m: &dyn TextMetrics) -> Vec<Line> {
        let width = self.text_width();
        if let Some((w, l)) = self.layout.borrow().as_ref()
            && *w == width
        {
            return l.clone();
        }
        let out = self.layout_lines(m, width);
        *self.layout.borrow_mut() = Some((width, out.clone()));
        out
    }
    /// The lines of the text laid out in `width`.
    fn layout_lines(&self, m: &dyn TextMetrics, width: i32) -> Vec<Line> {
        let mut out = Vec::new();
        let mut y = 0;
        let bullet_w = m.text_width("•  ", &self.ctl.font);
        for (pi, p) in self.doc.paras.iter().enumerate() {
            let a = &p.attrs;
            let n = p.chars.len();
            let mut start = 0;
            let mut first = true;
            loop {
                let indent = if first {
                    a.left_indent + a.first_indent
                } else {
                    a.left_indent
                } + if a.numbering_style() != NumberingStyle::None {
                    bullet_w
                } else {
                    0
                };
                let avail = (width - indent - a.right_indent).max(10);
                let mut end = n;
                if self.word_wrap && self.span_width(m, pi, start, n) > avail {
                    // The longest run that fits (widths grow with the run:
                    // a binary search), broken after a space.
                    let (mut fit, mut over) = (start, n);
                    while over - fit > 1 {
                        let mid = fit + (over - fit) / 2;
                        if self.span_width(m, pi, start, mid) <= avail {
                            fit = mid;
                        } else {
                            over = mid;
                        }
                    }
                    let fit = fit.max(start + 1);
                    end = (start + 1..=fit)
                        .rev()
                        .find(|k| p.chars[*k - 1].0 == ' ')
                        .unwrap_or(fit);
                }
                let h = self.line_height(m, pi, start, end);
                let w = self.span_width(m, pi, start, end);
                let x = PAD
                    + indent
                    + match a.alignment {
                        Alignment::LeftJustify => 0,
                        Alignment::Center => (avail - w).max(0) / 2,
                        Alignment::RightJustify => (avail - w).max(0),
                    };
                out.push(Line {
                    para: pi,
                    start,
                    end,
                    y,
                    height: h,
                    x,
                });
                y += h;
                first = false;
                if end >= n {
                    break;
                }
                start = end;
            }
        }
        out
    }
    fn content_height(&self, m: &dyn TextMetrics) -> i32 {
        self.lines_for(m).last().map_or(0, |l| l.y + l.height) + 2 * PAD
    }
    /// The line a place is on.
    fn line_of(lines: &[Line], p: RichPos) -> usize {
        for (i, l) in lines.iter().enumerate() {
            if l.para != p.para {
                continue;
            }
            // A wrapped line ends where the next begins; the paragraph's
            // last line also holds its end.
            let last_of_para = lines.get(i + 1).is_none_or(|n| n.para != l.para);
            if p.offset >= l.start && (p.offset < l.end || last_of_para) {
                return i;
            }
        }
        0
    }
    fn pos_x(&self, m: &dyn TextMetrics, l: &Line, offset: usize) -> i32 {
        l.x + self.span_width(m, l.para, l.start, offset.clamp(l.start, l.end))
    }
    /// The place nearest the point (control coordinates).
    fn pos_at(&self, m: &dyn TextMetrics, x: i32, y: i32) -> RichPos {
        let lines = self.lines_for(m);
        let y = y + self.scroll - PAD;
        let l = lines
            .iter()
            .find(|l| y < l.y + l.height)
            .or(lines.last())
            .cloned();
        let Some(l) = l else {
            return RichPos::default();
        };
        let mut best = (l.start, i32::MAX);
        for o in l.start..=l.end {
            let d = (self.pos_x(m, &l, o) - x).abs();
            if d < best.1 {
                best = (o, d);
            }
        }
        // A wrapped line's end is the next line's start.
        let next_same = lines
            .iter()
            .any(|n| n.para == l.para && n.start == l.end && n.start > l.start);
        let off = if next_same && best.0 == l.end {
            l.end.saturating_sub(1).max(l.start)
        } else {
            best.0
        };
        RichPos {
            para: l.para,
            offset: off,
        }
    }
    fn reveal(&mut self, m: &dyn TextMetrics) {
        let lines = self.lines_for(m);
        let l = &lines[Self::line_of(&lines, self.caret).min(lines.len() - 1)];
        let view = self.ctl.height() - 2 * PAD;
        if l.y < self.scroll {
            self.scroll = l.y;
        } else if l.y + l.height > self.scroll + view {
            self.scroll = l.y + l.height - view;
        }
        self.scroll = self
            .scroll
            .clamp(0, (self.content_height(m) - self.ctl.height()).max(0));
    }
    fn move_caret(&mut self, app: &mut App, to: RichPos, extend: bool) {
        self.caret = to;
        self.last_edit = None;
        if !extend {
            self.anchor = to;
        }
        self.typing = None;
        self.reveal(app.metrics());
        self.ctl.invalidate();
        crate::fire!(self.on_selection_change, app, self, &mut ());
    }
    fn word_boundary(&self, p: RichPos, forward: bool) -> RichPos {
        let chars = &self.doc.paras[p.para].chars;
        let is_w = |i: usize| {
            chars
                .get(i)
                .is_some_and(|c| c.0.is_alphanumeric() || c.0 == '_')
        };
        let mut o = p.offset;
        if forward {
            if o >= chars.len() {
                return if p.para + 1 < self.doc.paras.len() {
                    RichPos {
                        para: p.para + 1,
                        offset: 0,
                    }
                } else {
                    p
                };
            }
            while o < chars.len() && is_w(o) {
                o += 1;
            }
            while o < chars.len() && !is_w(o) {
                o += 1;
            }
        } else {
            if o == 0 {
                return if p.para > 0 {
                    RichPos {
                        para: p.para - 1,
                        offset: self.doc.paras[p.para - 1].chars.len(),
                    }
                } else {
                    p
                };
            }
            while o > 0 && !is_w(o - 1) {
                o -= 1;
            }
            while o > 0 && is_w(o - 1) {
                o -= 1;
            }
        }
        RichPos {
            para: p.para,
            offset: o,
        }
    }
}

/// The text drawn for a run: a tab as four spaces.
fn run_text(chars: &[(char, u16)]) -> String {
    let mut s = String::with_capacity(chars.len());
    for c in chars {
        if c.0 == '\t' {
            s.push_str("    ");
        } else {
            s.push(c.0);
        }
    }
    s
}

fn rgb_of(c: Color) -> Option<(u8, u8, u8)> {
    match c {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    }
}

/// The RTF reader behind [`RichEdit::load_rtf`] (the fuller one of `richtext` replaces it when that feature is on).
#[cfg_attr(feature = "richtext", allow(dead_code))]
fn parse_rtf(rtf: &str, base_size: i32) -> Option<Doc> {
    if !rtf.trim_start().starts_with("{\\rtf") {
        return None;
    }
    #[derive(Clone)]
    struct State {
        attrs: TextAttributes,
        skip: bool,
        uc: usize,
    }
    let mut fonts: Vec<(i32, String)> = Vec::new();
    let mut colors: Vec<Color> = vec![Color::DEFAULT];
    let mut doc = Doc {
        paras: vec![Para::default()],
        styles: vec![TextAttributes::default()],
    };
    let mut stack: Vec<State> = Vec::new();
    let mut st = State {
        attrs: TextAttributes::default(),
        skip: false,
        uc: 1,
    };
    let mut para = ParaAttributes::default();
    let chars: Vec<char> = rtf.chars().collect();
    let mut i = 0;
    let mut dest: Option<&'static str> = None;
    let mut dest_depth = 0usize;
    let mut font_num = 0;
    let mut font_name = String::new();
    let (mut r, mut g, mut b) = (0u8, 0u8, 0u8);
    let mut skip_chars = 0usize;
    let push_char = |doc: &mut Doc, st: &State, c: char| {
        let idx = doc.style_index(&st.attrs);
        doc.paras.last_mut().unwrap().chars.push((c, idx));
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => {
                stack.push(st.clone());
                i += 1;
                if chars.get(i) == Some(&'\\') && chars.get(i + 1) == Some(&'*') {
                    st.skip = true;
                    i += 2;
                }
            }
            '}' => {
                if dest.is_some() && stack.len() == dest_depth {
                    if dest == Some("fonttbl") && !font_name.is_empty() {
                        fonts.push((font_num, font_name.trim_end_matches(';').trim().to_string()));
                        font_name.clear();
                    }
                    dest = None;
                }
                if let Some(s) = stack.pop() {
                    st = s;
                }
                i += 1;
            }
            '\\' => {
                i += 1;
                let Some(&n) = chars.get(i) else { break };
                if !n.is_ascii_alphabetic() {
                    i += 1;
                    match n {
                        '\'' => {
                            let hex: String = chars[i..(i + 2).min(chars.len())].iter().collect();
                            i += 2;
                            if skip_chars > 0 {
                                skip_chars -= 1;
                            } else if !st.skip
                                && dest.is_none()
                                && let Ok(v) = u8::from_str_radix(&hex, 16)
                            {
                                // Windows-1252 for the common punctuation.
                                let ch = match v {
                                    0x91 => '‘',
                                    0x92 => '’',
                                    0x93 => '“',
                                    0x94 => '”',
                                    0x95 => '•',
                                    0x96 => '–',
                                    0x97 => '—',
                                    _ => v as char,
                                };
                                push_char(&mut doc, &st, ch);
                            }
                        }
                        '\\' | '{' | '}' if !st.skip && dest.is_none() => {
                            push_char(&mut doc, &st, n)
                        }
                        '~' if !st.skip && dest.is_none() => push_char(&mut doc, &st, '\u{a0}'),
                        _ => {}
                    }
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let ns = i;
                if i < chars.len() && (chars[i] == '-' || chars[i].is_ascii_digit()) {
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let num: Option<i32> = if i > ns {
                    chars[ns..i].iter().collect::<String>().parse().ok()
                } else {
                    None
                };
                if chars.get(i) == Some(&' ') {
                    i += 1;
                }
                let on = num != Some(0);
                match word.as_str() {
                    "fonttbl" => {
                        dest = Some("fonttbl");
                        dest_depth = stack.len();
                    }
                    "colortbl" => {
                        dest = Some("colortbl");
                        dest_depth = stack.len();
                        colors = Vec::new();
                    }
                    "stylesheet" | "info" | "pict" | "object" | "header" | "footer" | "pntext"
                    | "listtable" | "listoverridetable" | "generator" => st.skip = true,
                    "f" if dest == Some("fonttbl") => font_num = num.unwrap_or(0),
                    "f" => {
                        st.attrs.name = fonts
                            .iter()
                            .find(|(n, _)| *n == num.unwrap_or(0))
                            .map(|(_, f)| f.clone())
                            .unwrap_or_default()
                    }
                    "red" => r = num.unwrap_or(0) as u8,
                    "green" => g = num.unwrap_or(0) as u8,
                    "blue" => b = num.unwrap_or(0) as u8,
                    "fs" => {
                        let s = num.unwrap_or(base_size * 2) / 2;
                        st.attrs.size = if s == base_size { 0 } else { s };
                    }
                    "b" => st.attrs.bold = on,
                    "i" => st.attrs.italic = on,
                    "ul" => st.attrs.underline = on,
                    "ulnone" => st.attrs.underline = false,
                    "strike" => st.attrs.strike_out = on,
                    "cf" => {
                        st.attrs.color = colors
                            .get(num.unwrap_or(0) as usize)
                            .copied()
                            .unwrap_or(Color::DEFAULT)
                    }
                    "plain" => st.attrs = TextAttributes::default(),
                    "pard" => para = ParaAttributes::default(),
                    "ql" => para.alignment = Alignment::LeftJustify,
                    "qc" => para.alignment = Alignment::Center,
                    "qr" => para.alignment = Alignment::RightJustify,
                    "li" => para.left_indent = num.unwrap_or(0) / 15,
                    "fi" => para.first_indent = num.unwrap_or(0) / 15,
                    "ri" => para.right_indent = num.unwrap_or(0) / 15,
                    "pnlvlblt" => para.bullet = true,
                    "pndec" => para.numbering = NumberingStyle::Arabic,
                    "pnlcltr" => para.numbering = NumberingStyle::LoLetter,
                    "pnucltr" => para.numbering = NumberingStyle::HiLetter,
                    "pnlcrm" => para.numbering = NumberingStyle::LoRoman,
                    "pnucrm" => para.numbering = NumberingStyle::HiRoman,
                    "uc" => st.uc = num.unwrap_or(1).max(0) as usize,
                    "u" if !st.skip && dest.is_none() => {
                        let v = num.unwrap_or(0);
                        let u = if v < 0 { (v + 65536) as u32 } else { v as u32 };
                        if let Some(ch) = char::from_u32(u) {
                            push_char(&mut doc, &st, ch);
                        }
                        skip_chars = st.uc;
                    }
                    "par" | "line" if !st.skip && dest.is_none() => {
                        doc.paras.last_mut().unwrap().attrs = para.clone();
                        doc.paras.push(Para {
                            chars: Vec::new(),
                            attrs: para.clone(),
                        });
                    }
                    "tab" if !st.skip && dest.is_none() => push_char(&mut doc, &st, '\t'),
                    "bullet" if !st.skip && dest.is_none() => push_char(&mut doc, &st, '•'),
                    _ => {}
                }
            }
            '\r' | '\n' => i += 1,
            ';' if dest == Some("colortbl") => {
                colors.push(if colors.is_empty() && (r, g, b) == (0, 0, 0) {
                    Color::DEFAULT
                } else {
                    Color::Rgb(r, g, b)
                });
                (r, g, b) = (0, 0, 0);
                i += 1;
            }
            _ => {
                if dest == Some("fonttbl") {
                    if c == ';' {
                        fonts.push((font_num, font_name.trim().to_string()));
                        font_name.clear();
                    } else {
                        font_name.push(c);
                    }
                } else if skip_chars > 0 {
                    skip_chars -= 1;
                } else if !st.skip && dest.is_none() {
                    push_char(&mut doc, &st, c);
                }
                i += 1;
            }
        }
    }
    doc.paras.last_mut().unwrap().attrs = para;
    // Bullets were written as text before each paragraph: one dropped.
    for p in &mut doc.paras {
        if p.attrs.bullet && p.chars.first().is_some_and(|c| c.0 == '•') {
            p.chars.remove(0);
            if p.chars.first().is_some_and(|c| c.0 == '\t') {
                p.chars.remove(0);
            }
        }
    }
    Some(doc)
}

/// A document of the `richtext` reader as this control's.
#[cfg(feature = "richtext")]
fn doc_from_rtf(d: &crate::extra::richtext::RtfDoc, base_size: i32) -> Doc {
    use crate::extra::richtext as rt;
    let mut doc = Doc {
        paras: Vec::new(),
        styles: vec![TextAttributes::default()],
    };
    let attrs_of = |s: &rt::CharStyle| TextAttributes {
        name: s.font.clone().unwrap_or_default(),
        size: if s.size > 0.0 && s.size.round() as i32 != base_size {
            s.size.round() as i32
        } else {
            0
        },
        bold: s.bold,
        italic: s.italic,
        underline: s.underline || s.link.is_some(),
        strike_out: s.strike,
        color: if s.link.is_some() {
            Color::Rgb(0, 102, 204)
        } else {
            s.color
                .map_or(Color::DEFAULT, |(r, g, b)| Color::Rgb(r, g, b))
        },
    };
    let para_attrs = |f: &rt::ParaFormat| {
        let n = match f.list.as_ref().map(|l| l.kind) {
            None => NumberingStyle::None,
            Some(rt::ListKind::Bullet) => NumberingStyle::Bullet,
            Some(rt::ListKind::Decimal) => NumberingStyle::Arabic,
            Some(rt::ListKind::LowerAlpha) => NumberingStyle::LoLetter,
            Some(rt::ListKind::UpperAlpha) => NumberingStyle::HiLetter,
            Some(rt::ListKind::LowerRoman) => NumberingStyle::LoRoman,
            Some(rt::ListKind::UpperRoman) => NumberingStyle::HiRoman,
        };
        ParaAttributes {
            alignment: match f.align {
                rt::TextAlign::Center => Alignment::Center,
                rt::TextAlign::Right => Alignment::RightJustify,
                _ => Alignment::LeftJustify,
            },
            first_indent: f.first / 15,
            left_indent: f.left / 15,
            right_indent: f.right / 15,
            bullet: n == NumberingStyle::Bullet,
            numbering: if n == NumberingStyle::Bullet {
                NumberingStyle::None
            } else {
                n
            },
        }
    };
    // A paragraph's runs; a line break starts a new paragraph, as in `parse_rtf`.
    let push_para = |doc: &mut Doc, p: &rt::Para, tab_before: Option<&mut Para>| {
        let mut cur = Para {
            chars: Vec::new(),
            attrs: para_attrs(&p.fmt),
        };
        let mut target_is_prev = tab_before;
        for r in &p.runs {
            let text = if r.picture.is_some() {
                "[image]"
            } else {
                r.text.as_str()
            };
            let idx = doc.style_index(&attrs_of(&r.style));
            for ch in text.chars() {
                if ch == '\n' && target_is_prev.is_none() {
                    doc.paras.push(std::mem::replace(
                        &mut cur,
                        Para {
                            chars: Vec::new(),
                            attrs: para_attrs(&p.fmt),
                        },
                    ));
                } else if let Some(t) = target_is_prev.as_deref_mut() {
                    t.chars.push((if ch == '\n' { ' ' } else { ch }, idx));
                } else {
                    cur.chars.push((ch, idx));
                }
            }
        }
        if target_is_prev.is_none() {
            doc.paras.push(cur);
        }
    };
    for b in &d.blocks {
        match b {
            rt::Block::Para(p) => push_para(&mut doc, p, None),
            rt::Block::Table(t) => {
                for row in &t.rows {
                    let mut line = Para::default();
                    for (ci, c) in row.cells.iter().enumerate() {
                        if ci > 0 {
                            let st = doc.style_index(&TextAttributes::default());
                            line.chars.push(('\t', st));
                        }
                        for (pi, p) in c.paras.iter().enumerate() {
                            if pi > 0 {
                                let st = doc.style_index(&TextAttributes::default());
                                line.chars.push((' ', st));
                            }
                            push_para(&mut doc, p, Some(&mut line));
                        }
                    }
                    doc.paras.push(line);
                }
            }
        }
    }
    if doc.paras.is_empty() {
        doc.paras.push(Para::default());
    }
    doc
}

crate::impl_component!(RichEdit, class = "RichEdit", control = ctl);

/// Registers the event argument types (the class itself is registered
/// with the standard classes).
pub(crate) fn register_classes(_classes: &mut crate::component::ClassRegistry) {
    crate::event::register_args_type::<LinkClickArgs>("ccl::richedit::LinkClickArgs");
}
impl Component for RichEdit {}

impl Control for RichEdit {
    fn accepts_children(&self) -> bool {
        false
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        let sel = self.sel_length() > 0;
        match cmd {
            EditCommand::Copy => sel,
            EditCommand::Cut | EditCommand::Delete => sel && !self.read_only,
            EditCommand::Paste => !self.read_only,
            EditCommand::SelectAll => !self.text().is_empty(),
            EditCommand::Undo => self.can_undo() && !self.read_only,
            EditCommand::Redo => !self.redo.is_empty() && !self.read_only,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        if !self.edit_command_enabled(cmd) {
            return false;
        }
        match cmd {
            EditCommand::Copy => self.copy_to_clipboard(app),
            EditCommand::Cut => self.cut_to_clipboard(app),
            EditCommand::Delete => self.delete_selection(app),
            EditCommand::Paste => self.paste_from_clipboard(app),
            EditCommand::SelectAll => self.select_all(),
            EditCommand::Undo | EditCommand::Redo => {
                if cmd == EditCommand::Undo {
                    self.undo();
                } else {
                    self.redo();
                }
                crate::fire!(self.on_change, app, self, &mut ());
            }
        }
        true
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        key != VirtualKey::TAB && key != VirtualKey::ESCAPE
    }
    fn resize(&mut self, app: &mut App) {
        *self.layout.borrow_mut() = None;
        crate::fire!(self.ctl.on_resize, app, self, &mut ());
    }
    fn font_changed(&mut self, _app: &mut App) {
        self.relayout();
    }
    fn text_input_rect(&self) -> Option<Rect> {
        self.caret_rect.get()
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ext = args.shift.contains(ShiftKey::Shift);
        let ctrl = args.shift.contains(ShiftKey::Ctrl) && !args.shift.contains(ShiftKey::Alt);
        let is = |c: char| key == VirtualKey::from_char(c);
        let lines = self.lines_for(app.metrics());
        let li = Self::line_of(&lines, self.caret);
        let c = self.caret;
        match key {
            VirtualKey::LEFT => {
                let to = if ctrl {
                    self.word_boundary(c, false)
                } else if c.offset > 0 {
                    RichPos {
                        offset: self.prev_cluster(c),
                        ..c
                    }
                } else if c.para > 0 {
                    RichPos {
                        para: c.para - 1,
                        offset: self.doc.paras[c.para - 1].chars.len(),
                    }
                } else {
                    c
                };
                self.goal_x = None;
                self.move_caret(app, to, ext);
            }
            VirtualKey::RIGHT => {
                let len = self.doc.paras[c.para].chars.len();
                let to = if ctrl {
                    self.word_boundary(c, true)
                } else if c.offset < len {
                    RichPos {
                        offset: self.next_cluster(c),
                        ..c
                    }
                } else if c.para + 1 < self.doc.paras.len() {
                    RichPos {
                        para: c.para + 1,
                        offset: 0,
                    }
                } else {
                    c
                };
                self.goal_x = None;
                self.move_caret(app, to, ext);
            }
            VirtualKey::UP | VirtualKey::DOWN | VirtualKey::PRIOR | VirtualKey::NEXT => {
                let m = app.metrics();
                let x = self
                    .goal_x
                    .unwrap_or_else(|| self.pos_x(m, &lines[li], c.offset));
                let page = ((self.ctl.height() / lines[li].height.max(1)) - 1).max(1) as usize;
                let target = match key {
                    VirtualKey::UP => li.checked_sub(1),
                    VirtualKey::DOWN => (li + 1 < lines.len()).then_some(li + 1),
                    VirtualKey::PRIOR => Some(li.saturating_sub(page)),
                    _ => Some((li + page).min(lines.len() - 1)),
                };
                if let Some(t) = target {
                    let l = &lines[t];
                    let to = self.pos_at(m, x, l.y - self.scroll + PAD + l.height / 2);
                    self.move_caret(app, to, ext);
                    self.goal_x = Some(x);
                }
            }
            VirtualKey::HOME => {
                let to = if ctrl {
                    RichPos::default()
                } else {
                    RichPos {
                        para: c.para,
                        offset: lines[li].start,
                    }
                };
                self.move_caret(app, to, ext);
            }
            VirtualKey::END => {
                let l = &lines[li];
                let wrapped = lines.get(li + 1).is_some_and(|n| n.para == l.para);
                let to = if ctrl {
                    self.end()
                } else {
                    RichPos {
                        para: c.para,
                        offset: if wrapped {
                            l.end.saturating_sub(1).max(l.start)
                        } else {
                            l.end
                        },
                    }
                };
                self.move_caret(app, to, ext);
            }
            VirtualKey::RETURN if !self.read_only => self.insert(app, "\n", true),
            VirtualKey::BACK | VirtualKey::DELETE if !self.read_only => {
                let (a, b) = self.range();
                if a != b {
                    self.delete_selection(app);
                } else {
                    let back = key == VirtualKey::BACK;
                    let other = if back {
                        if ctrl {
                            self.word_boundary(c, false)
                        } else if c.offset > 0 {
                            RichPos {
                                offset: self.prev_cluster(c),
                                ..c
                            }
                        } else if c.para > 0 {
                            RichPos {
                                para: c.para - 1,
                                offset: self.doc.paras[c.para - 1].chars.len(),
                            }
                        } else {
                            c
                        }
                    } else {
                        let len = self.doc.paras[c.para].chars.len();
                        if ctrl {
                            self.word_boundary(c, true)
                        } else if c.offset < len {
                            RichPos {
                                offset: self.next_cluster(c),
                                ..c
                            }
                        } else if c.para + 1 < self.doc.paras.len() {
                            RichPos {
                                para: c.para + 1,
                                offset: 0,
                            }
                        } else {
                            c
                        }
                    };
                    if other != c {
                        self.checkpoint_for(EditKind::Deleting, None);
                        self.delete_range(c.min(other), c.max(other));
                        self.last_edit = Some((EditKind::Deleting, self.caret, Instant::now()));
                        self.changed(app);
                    }
                }
            }
            _ if ctrl && is('a') => self.select_all(),
            _ if ctrl && is('c') => self.copy_to_clipboard(app),
            _ if ctrl && is('x') && !self.read_only => self.cut_to_clipboard(app),
            _ if ctrl && is('v') && !self.read_only => {
                let t = app.clipboard_text();
                self.insert_text(app, &t);
            }
            _ if ctrl && is('z') && !self.read_only => {
                if self.can_undo() {
                    self.undo();
                    crate::fire!(self.on_change, app, self, &mut ());
                }
            }
            _ if ctrl && is('y') && !self.read_only => {
                if !self.redo.is_empty() {
                    self.redo();
                    crate::fire!(self.on_change, app, self, &mut ());
                }
            }
            _ if ctrl && !self.read_only && (is('b') || is('i') || is('u')) => {
                let cur = self.sel_attributes();
                let (b, i, u) = (is('b'), is('i'), is('u'));
                self.set_sel_attributes(app, |a| {
                    if b {
                        a.bold = !cur.bold;
                    }
                    if i {
                        a.italic = !cur.italic;
                    }
                    if u {
                        a.underline = !cur.underline;
                    }
                });
            }
            _ => return,
        }
        let m = app.metrics();
        self.reveal(m);
        self.ctl.invalidate();
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if self.read_only || (ch.is_control() && ch != '\t') {
            return;
        }
        self.insert(app, &ch.to_string(), true);
        self.reveal(app.metrics());
        args.ch = None;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        let to = self.pos_at(app.metrics(), args.x, args.y);
        if self.auto_url_detect
            && !args.shift.contains(ShiftKey::Shift)
            && let Some(url) = self.url_at(to)
        {
            let mut a = LinkClickArgs {
                url,
                handled: false,
            };
            crate::fire!(self.on_link_click, app, self, &mut a);
        }
        self.dragging = true;
        self.goal_x = None;
        self.move_caret(app, to, args.shift.contains(ShiftKey::Shift));
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if self.dragging {
            let to = self.pos_at(app.metrics(), args.x, args.y);
            if to != self.caret {
                self.move_caret(app, to, true);
            }
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.dragging = false;
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        let m = app.metrics();
        let step = m.text_height(&self.ctl.font) * 3;
        let max = (self.content_height(m) - self.ctl.height()).max(0);
        self.scroll = (self.scroll - args.delta.signum() * step).clamp(0, max);
        self.ctl.invalidate();
        args.handled = true;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let cell = c.character_cell().is_some();
        let back = if info.enabled {
            info.color
        } else {
            Color::BTN_FACE
        };
        c.fill_rect(Rect::bounds(0, 0, w, h), back);
        let lines = self.lines_for(c);
        let (sa, sb) = self.range();
        let old = c.set_clip(Some(Rect::new(1, 1, w - self.bar_width(), h - 1)));
        let show_sel = info.focused || !self.hide_selection;
        let bullet_w = c.text_width("•  ", &self.ctl.font);
        let caret_line = Self::line_of(&lines, self.caret);
        for (li, l) in lines.iter().enumerate() {
            let y = PAD + l.y - self.scroll;
            if y + l.height < 0 {
                continue;
            }
            if y > h {
                break;
            }
            let p = &self.doc.paras[l.para];
            if l.start == 0
                && let Some(m) = self.marker(l.para)
            {
                c.text_out(
                    Point::new(l.x - bullet_w, y),
                    &m,
                    &self.ctl.font,
                    Color::WINDOW_TEXT,
                );
            }
            // Runs of one style.
            let mut x = l.x;
            let mut i = l.start;
            while i < l.end {
                let st = p.chars[i].1;
                let mut j = i;
                while j < l.end && p.chars[j].1 == st {
                    j += 1;
                }
                let font = self.font_of(st);
                let text = run_text(&p.chars[i..j]);
                let tw = c.text_width(&text, &font);
                let th = c.text_height(&font);
                let ty = y + l.height - th;
                // The selected part of the run.
                let here = |o: usize| RichPos {
                    para: l.para,
                    offset: o,
                };
                let (from, to) = (here(i).max(sa).min(here(j)), here(j).min(sb).max(here(i)));
                let color = if font.color == Color::DEFAULT {
                    if info.enabled {
                        Color::WINDOW_TEXT
                    } else {
                        Color::GRAY_TEXT
                    }
                } else {
                    font.color
                };
                if show_sel && from < to {
                    let x1 = x + self.span_width(c, l.para, i, from.offset);
                    let x2 = x + self.span_width(c, l.para, i, to.offset);
                    c.fill_rect(Rect::new(x1, y, x2, y + l.height), Color::HIGHLIGHT);
                }
                c.text_out(Point::new(x, ty), &text, &font, color);
                if show_sel && from < to {
                    let x1 = x + self.span_width(c, l.para, i, from.offset);
                    let sel = run_text(&p.chars[from.offset..to.offset]);
                    c.text_out(Point::new(x1, ty), &sel, &font, Color::HIGHLIGHT_TEXT);
                }
                if !cell && font.style.contains(FontStyle::Underline) {
                    c.line(
                        Point::new(x, ty + th - 1),
                        Point::new(x + tw, ty + th - 1),
                        color,
                        PenStyle::Solid,
                    );
                }
                if !cell && font.style.contains(FontStyle::StrikeOut) {
                    c.line(
                        Point::new(x, ty + th / 2),
                        Point::new(x + tw, ty + th / 2),
                        color,
                        PenStyle::Solid,
                    );
                }
                x += tw;
                i = j;
            }
            // Links: drawn again in blue, underlined.
            if self.auto_url_detect {
                for (a, b) in self.urls(l.para) {
                    let (a, b) = (a.max(l.start), b.min(l.end));
                    if a >= b {
                        continue;
                    }
                    let x1 = l.x + self.span_width(c, l.para, l.start, a);
                    let font = self.font_of(p.chars[a].1);
                    let text = run_text(&p.chars[a..b]);
                    let th = c.text_height(&font);
                    let ty = y + l.height - th;
                    let link = crate::graphics::themed_color(
                        Color::Rgb(0, 102, 204),
                        Color::System(SystemColor::HotLight),
                        Color::WINDOW_TEXT,
                        0.0,
                    );
                    c.text_out(Point::new(x1, ty), &text, &font, link);
                    if !cell {
                        let x2 = x1 + c.text_width(&text, &font);
                        c.line(
                            Point::new(x1, ty + th - 1),
                            Point::new(x2, ty + th - 1),
                            link,
                            PenStyle::Solid,
                        );
                    }
                }
            }
            // The caret.
            if caret_line == li {
                let cx = self.pos_x(c, l, self.caret.offset);
                self.caret_rect
                    .set(Some(Rect::new(cx, y, cx + 1, y + l.height)));
            }
            if info.focused && !self.read_only && caret_line == li {
                let cx = self.pos_x(c, l, self.caret.offset);
                c.line(
                    Point::new(cx, y),
                    Point::new(cx, y + l.height - 1),
                    Color::WINDOW_TEXT,
                    PenStyle::Solid,
                );
            }
        }
        c.set_clip(old);
        // The scroll bar (drawn, narrow).
        let total = self.content_height(c);
        if !cell && self.bar_width() > 0 {
            let track = Rect::new(w - BAR, 0, w, h);
            c.fill_rect(track, crate::graphics::scroll_track_color());
            if total > h {
                let th = (h * h / total).max(16);
                let top = (h - th) * self.scroll / (total - h).max(1);
                c.fill_rect(
                    Rect::new(w - BAR + 3, top + 2, w - 3, top + th - 2),
                    crate::graphics::scroll_thumb_color(false),
                );
            }
        }
        if !cell {
            c.frame_rect(
                Rect::bounds(0, 0, w, h),
                if info.focused {
                    Color::HIGHLIGHT
                } else {
                    crate::graphics::themed_color(
                        Color::Rgb(122, 122, 122),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.45,
                    )
                },
            );
        }
    }
}

crate::published! {
    impl RichEdit {
        @base ctl;
        Lines: Strings { get(s) s.lines(); set(s, v) s.set_text(&v.join("\n")); }
        ReadOnly: Bool (read_only, set_read_only);
        WordWrap: Bool { get(s) s.word_wrap; set(s, v) s.set_word_wrap(v); }
        PlainText: Bool (plain_text, set_plain_text);
        ScrollBars: Ident { get(s) s.scroll_bars; set(s, v) s.set_scroll_bars(v); }
        HideSelection: Bool { get(s) s.hide_selection; set(s, v) s.set_hide_selection(v); }
        MaxLength: Int { get(s) s.max_length; set(s, v) s.set_max_length(v); }
        Alignment: Ident { get(s) s.alignment; set(s, v) s.set_alignment(v); }
        Zoom: Int { get(s) s.zoom; set(s, v) s.set_zoom(v); }
        AutoURLDetect: Bool { get(s) s.auto_url_detect; set(s, v) s.set_auto_url_detect(v); }
        OnChange: Event (on_change);
        OnSelectionChange: Event (on_selection_change);
        OnLinkClick: Event (on_link_click);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_paragraphs_and_rtf_round_trip() {
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        app.with_taken_as::<RichEdit, _>(e, |app, r| {
            r.insert_text(app, "Hello bold world\nsecond");
            r.select(6, 4);
            r.set_sel_attributes(app, |a| {
                a.bold = true;
                a.color = Color::Rgb(200, 0, 0);
            });
            assert_eq!(r.selected_text(), "bold");
            assert!(r.sel_attributes().bold);
            r.select(17, 0);
            r.set_paragraph(app, |p| {
                p.alignment = Alignment::Center;
                p.bullet = true;
            });
        });
        let rtf = app[e].rtf();
        assert!(
            rtf.contains("\\b") && rtf.contains("\\qc") && rtf.contains("\\red200"),
            "{rtf}"
        );
        let copy = app.create::<RichEdit>(None);
        app[copy].load_rtf(&rtf);
        assert_eq!(app[copy].lines(), vec!["Hello bold world", "second"]);
        app[copy].select(6, 1);
        assert!(
            app[copy].sel_attributes().bold
                && app[copy].sel_attributes().color == Color::Rgb(200, 0, 0)
        );
        app[copy].select(17, 0);
        assert_eq!(app[copy].paragraph().alignment, Alignment::Center);
        assert!(app[copy].paragraph().bullet);
        // Editing across paragraphs, and undo.
        app.with_taken_as::<RichEdit, _>(copy, |app, r| {
            r.select(10, 8);
            r.insert_text(app, "!");
            assert_eq!(r.text(), "Hello bold!econd");
            r.undo();
            assert_eq!(r.text(), "Hello bold world\nsecond");
        });
    }

    #[test]
    fn rtf_from_elsewhere_loads() {
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        app[e].load_rtf(r"{\rtf1\ansi{\fonttbl{\f0 Arial;}{\f1 Courier New;}}{\colortbl ;\red0\green0\blue255;}\pard\qr {\f1\fs28\i Caf\'e9} \u8364? {\cf1 blue}\par next}");
        assert_eq!(app[e].lines(), vec!["Café € blue", "next"]);
        app[e].select(0, 1);
        let a = app[e].sel_attributes();
        assert!(a.italic && a.name == "Courier New" && a.size == 14);
        app[e].select(7, 1);
        assert_eq!(app[e].sel_attributes().color, Color::Rgb(0, 0, 255));
    }

    fn ctrl_key(app: &mut App, r: &mut RichEdit, c: char) {
        let mut a = KeyArgs {
            key: Some(VirtualKey::from_char(c)),
            shift: ShiftState::of(&[ShiftKey::Ctrl]),
        };
        r.key_down(app, &mut a);
    }

    // Ticket EDITOR-04.
    #[test]
    fn copy_without_a_selection_keeps_the_clipboard() {
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        app.set_clipboard_text("keep");
        app.with_taken_as::<RichEdit, _>(e, |app, r| {
            r.insert_text(app, "hello");
            r.select(2, 0);
            ctrl_key(app, r, 'c');
            ctrl_key(app, r, 'x');
            assert_eq!(r.text(), "hello");
        });
        assert_eq!(app.clipboard_text(), "keep");
    }

    // Ticket EDITOR-05.
    #[test]
    fn read_only_blocks_undo_and_format_keys() {
        use std::cell::Cell;
        use std::rc::Rc;
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        let fired = Rc::new(Cell::new(0));
        app.with_taken_as::<RichEdit, _>(e, |app, r| {
            r.insert_text(app, "hello");
            r.checkpoint();
            r.insert_text(app, " world");
            r.select(0, 5);
            r.set_read_only(true);
            let f = fired.clone();
            r.on_change.set(move |_, _, _: &mut ()| f.set(f.get() + 1));
            let (text, rtf) = (r.text(), r.rtf());
            ctrl_key(app, r, 'z');
            ctrl_key(app, r, 'y');
            ctrl_key(app, r, 'b');
            assert_eq!((r.text(), r.rtf()), (text, rtf));
        });
        assert_eq!(fired.get(), 0);
    }

    // Ticket EDITOR-20.
    #[test]
    fn undo_history_has_a_byte_budget() {
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        app.with_taken_as::<RichEdit, _>(e, |app, r| {
            r.insert_text(app, &"x".repeat(600_000));
            for _ in 0..40 {
                r.checkpoint();
            }
            assert!(r.undo_bytes() <= UNDO_BYTES, "{}", r.undo_bytes());
            assert!(r.can_undo() && r.undo.len() < 10);
        });
    }

    // Ticket EDITOR-12.
    #[test]
    fn rich_edit_steps_over_a_grapheme_cluster() {
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        app.with_taken_as::<RichEdit, _>(e, |app, r| {
            r.insert_text(app, "a\u{1F1E9}\u{1F1EA}");
            ctrl_key_plain(app, r, VirtualKey::LEFT);
            assert_eq!(r.caret.offset, 1);
            ctrl_key_plain(app, r, VirtualKey::DELETE);
            assert_eq!(r.text(), "a");
        });
    }

    fn ctrl_key_plain(app: &mut App, r: &mut RichEdit, k: VirtualKey) {
        let mut a = KeyArgs {
            key: Some(k),
            shift: ShiftState::empty(),
        };
        r.key_down(app, &mut a);
    }

    // Ticket EDITOR-23.
    #[test]
    fn select_with_huge_length_does_not_overflow() {
        let mut app = App::headless();
        let e = app.create::<RichEdit>(None);
        app.with_taken_as::<RichEdit, _>(e, |app, r| {
            r.insert_text(app, "abc");
            r.select(1, usize::MAX);
        });
    }
}
